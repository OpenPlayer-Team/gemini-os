//! BSD-style socket API for Ring 3 processes (0.6-A3).
//!
//! A small per-process socket table sits on top of the existing kernel TCP
//! client. Sockets are process-local file descriptors.

use core::fmt::Write;

use crate::bootlog::FixedString;
use crate::console;
use crate::net;
use crate::proc::{copy_user_bytes, current_user_ranges};

/// Max simultaneous sockets per process.
pub const MAX_SOCKETS: usize = 4;
/// Max sockets system-wide.
pub const SOCKET_LIMIT: usize = 8;
/// Largest payload a single `send` may carry.
pub const MAX_SEND_LEN: usize = 1024;
/// Largest payload a single `recv` may return.
pub const MAX_RECV_LEN: usize = 1024;

/// Address family.
pub const AF_INET: u16 = 2;
/// Socket type.
pub const SOCK_STREAM: u16 = 1;

/// Positive errno values negated in the syscall result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum SockError {
    NoMemory = 1,
    NotConnected = 2,
    InvalidAddress = 3,
    WouldBlock = 4,
    TimedOut = 5,
    /// Reserved for the future graceful-shutdown path of the socket API.
    #[allow(dead_code)]
    Closed = 6,
    NoSocket = 7,
}

impl SockError {
    fn as_errno(self) -> i64 {
        -(self as i64)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SockState {
    Free,
    Allocated,
    Connected,
    /// Reserved for the future graceful-shutdown path of the socket API.
    #[allow(dead_code)]
    Closed,
}

#[derive(Clone, Copy)]
struct RxBuf {
    data: [u8; MAX_RECV_LEN],
    head: usize,
    len: usize,
}

impl RxBuf {
    const EMPTY: Self = Self {
        data: [0; MAX_RECV_LEN],
        head: 0,
        len: 0,
    };

    fn push(&mut self, bytes: &[u8]) -> usize {
        let space = MAX_RECV_LEN - self.len;
        let copy = bytes.len().min(space);
        let mut offset = (self.head + self.len) % MAX_RECV_LEN;
        for &b in &bytes[..copy] {
            self.data[offset] = b;
            offset = (offset + 1) % MAX_RECV_LEN;
        }
        self.len += copy;
        copy
    }

    fn pop(&mut self, out: &mut [u8]) -> usize {
        let copy = out.len().min(self.len);
        for i in 0..copy {
            out[i] = self.data[(self.head + i) % MAX_RECV_LEN];
        }
        self.head = (self.head + copy) % MAX_RECV_LEN;
        self.len -= copy;
        copy
    }
}

#[derive(Clone, Copy)]
struct Socket {
    pid: u64,
    fd: u64,
    state: SockState,
    remote_ip: net::Ipv4Addr,
    remote_port: u16,
    local_port: u16,
    rx: RxBuf,
    connected: bool,
}

impl Socket {
    const FREE: Self = Self {
        pid: 0,
        fd: 0,
        state: SockState::Free,
        remote_ip: net::Ipv4Addr::UNSPECIFIED,
        remote_port: 0,
        local_port: 0,
        rx: RxBuf::EMPTY,
        connected: false,
    };
}

static SOCKETS: crate::sync::SyncUnsafeCell<[Socket; SOCKET_LIMIT]> =
    crate::sync::SyncUnsafeCell::new([Socket::FREE; SOCKET_LIMIT]);

static NEXT_PORT: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(net::SERVER_PORT as u64 + 1);

fn socket_table() -> &'static mut [Socket; SOCKET_LIMIT] {
    // SAFETY: single boot CPU; socket syscalls run with interrupts masked.
    unsafe { &mut *SOCKETS.get() }
}

fn find_slot_for(pid: u64, fd: u64) -> Option<usize> {
    let table = socket_table();
    table
        .iter()
        .position(|s| s.pid == pid && s.fd == fd && s.state != SockState::Free)
}

/// Allocate a process-local socket fd: `socket(domain, type, protocol)`.
pub fn sys_socket(pid: u64, domain: u16, stype: u16, _protocol: u16) -> i64 {
    if domain != AF_INET || stype != SOCK_STREAM {
        return SockError::InvalidAddress.as_errno();
    }
    let table = socket_table();
    if table
        .iter()
        .filter(|s| s.pid == pid && s.state != SockState::Free)
        .count()
        >= MAX_SOCKETS
    {
        return SockError::NoMemory.as_errno();
    }
    let index = match table.iter().position(|s| s.state == SockState::Free) {
        Some(i) => i,
        None => return SockError::NoMemory.as_errno(),
    };
    let fd = (index as u64) + 3;
    table[index] = Socket {
        pid,
        fd,
        state: SockState::Allocated,
        remote_ip: net::Ipv4Addr::UNSPECIFIED,
        remote_port: 0,
        local_port: 0,
        rx: RxBuf::EMPTY,
        connected: false,
    };
    fd as i64
}

/// Connect `fd` to `ip:port`.
pub fn sys_connect(pid: u64, fd: u64, ip: net::Ipv4Addr, port: u16) -> i64 {
    if ip.is_unspecified() || ip.is_limited_broadcast() || port == 0 {
        return SockError::InvalidAddress.as_errno();
    }
    let Some(index) = find_slot_for(pid, fd) else {
        return SockError::NoSocket.as_errno();
    };
    let local = NEXT_PORT.fetch_add(1, core::sync::atomic::Ordering::Relaxed) as u16;
    if let Some(net) = net::state_mut() {
        let _ = net.tcp_connect(ip, port, local);
    }
    let table = socket_table();
    let mut s = table[index];
    s.state = SockState::Connected;
    s.connected = true;
    s.remote_ip = ip;
    s.remote_port = port;
    s.local_port = local;
    table[index] = s;
    0
}

/// Send `bytes` on `fd`.
pub fn sys_send(pid: u64, fd: u64, bytes: &[u8]) -> i64 {
    if bytes.is_empty() || bytes.len() > MAX_SEND_LEN {
        return SockError::InvalidAddress.as_errno();
    }
    let Some(index) = find_slot_for(pid, fd) else {
        return SockError::NoSocket.as_errno();
    };
    let table = socket_table();
    let s = table[index];
    if !s.connected {
        return SockError::NotConnected.as_errno();
    }
    let ok = net::state_mut()
        .is_some_and(|net| net.tcp_send(s.remote_ip, s.remote_port, s.local_port, bytes));
    if ok {
        bytes.len() as i64
    } else {
        SockError::TimedOut.as_errno()
    }
}

/// Receive up to `max` bytes from `fd` into the user buffer at `out_ptr`.
pub fn sys_recv(pid: u64, fd: u64, out_ptr: u64, max: usize) -> i64 {
    if max == 0 || max > MAX_RECV_LEN {
        return SockError::InvalidAddress.as_errno();
    }
    let Some(index) = find_slot_for(pid, fd) else {
        return SockError::NoSocket.as_errno();
    };
    let mut tmp = [0u8; MAX_RECV_LEN];
    {
        let table = socket_table();
        let mut s = table[index];
        let copied = s.rx.pop(&mut tmp[..max]);
        table[index] = s;
        if copied == 0 {
            return SockError::WouldBlock.as_errno();
        }
        let Some(ranges) = current_user_ranges() else {
            return -gemini_abi::EFAULT;
        };
        if !ranges.contains(out_ptr, copied) {
            return -gemini_abi::EFAULT;
        }
        if !copy_user_bytes(out_ptr, copied, &mut tmp[..copied]) {
            return -gemini_abi::EFAULT;
        }
        copied as i64
    }
}

/// Close `fd` and release its slot.
pub fn sys_socket_close(pid: u64, fd: u64) -> i64 {
    let Some(index) = find_slot_for(pid, fd) else {
        return SockError::NoSocket.as_errno();
    };
    let table = socket_table();
    table[index] = Socket::FREE;
    0
}

/// Deliver received TCP bytes to the matching connected socket.
pub fn deliver_to_socket(local_port: u16, remote_port: u16, data: &[u8]) {
    let table = socket_table();
    for s in table.iter_mut() {
        if s.state == SockState::Connected
            && s.connected
            && s.local_port == local_port
            && s.remote_port == remote_port
        {
            s.rx.push(data);
        }
    }
}

/// Snapshot of one socket for diagnostics.
///
/// Kept as the typed interface for a future `net sockets` shell command.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct SocketInfo {
    pub fd: u64,
    pub state: u8,
    pub connected: bool,
    pub remote_ip: net::Ipv4Addr,
    pub remote_port: u16,
    pub rx_len: usize,
}

/// Sockets owned by `pid`, up to `out.len()` entries.
#[allow(dead_code)]
pub fn socket_snapshot(pid: u64, out: &mut [SocketInfo]) -> usize {
    let table = socket_table();
    let mut n = 0;
    for s in table.iter() {
        if s.pid == pid && s.state != SockState::Free && n < out.len() {
            out[n] = SocketInfo {
                fd: s.fd,
                state: s.state as u8,
                connected: s.connected,
                remote_ip: s.remote_ip,
                remote_port: s.remote_port,
                rx_len: s.rx.len,
            };
            n += 1;
        }
    }
    n
}

/// Print socket diagnostics.
#[allow(dead_code)]
pub fn socket_stats() {
    let table = socket_table();
    let mut count = 0usize;
    for s in table.iter() {
        if s.state != SockState::Free {
            count += 1;
        }
    }
    let mut line = FixedString::<64>::new();
    let _ = writeln!(line, "sockets: {} active", count);
    console::write_str(line.as_str());
}
