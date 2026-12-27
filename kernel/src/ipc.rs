//! Capability-based IPC channels for the 0.6 supervisor (0.6-A2).
//!
//! A channel has two bounded 8 KiB queues, one per endpoint. Handles are
//! process-local indices: a process never receives a global address or an
//! endpoint owned by another process. Every operation checks both the
//! `CAP_IPC` capability and the per-handle send/receive permissions.
//!
//! Blocking waits are managed by the scheduler: `IpcWait` returns `EAGAIN`
//! after registering the caller as blocked on a channel, so the userspace
//! wrapper can `yield`. The process is not run again until a message arrives
//! or the deadline expires.

use core::sync::atomic::{AtomicU64, Ordering};

use gemini_abi::{
    CAP_IPC, E2BIG, EAGAIN, EBADF, EFAULT, EINVAL, EPERM, IPC_PERM_RECV, IPC_PERM_SEND,
    IPC_QUEUE_SIZE, MAX_IPC_HANDLES, MAX_IPC_MESSAGE,
};

use crate::sync::SyncUnsafeCell;
use crate::{console, proc, sync};

/// Number of statically allocated channels (one supervisor channel + spare).
pub const CHANNELS: usize = 2;

/// Process-local handle. The channel/endpoint pair is kernel-owned data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle {
    pub channel: u8,
    pub endpoint: u8,
    pub perms: u8,
}

#[derive(Debug, Clone, Copy)]
struct Queue {
    data: [u8; IPC_QUEUE_SIZE],
    head: usize,
    len: usize,
}

impl Queue {
    const EMPTY: Self = Self {
        data: [0; IPC_QUEUE_SIZE],
        head: 0,
        len: 0,
    };

    fn push(&mut self, message: &[u8]) -> Result<(), i64> {
        if message.is_empty() || message.len() > MAX_IPC_MESSAGE {
            return Err(EINVAL);
        }
        let total = 2 + message.len();
        if self.len + total > IPC_QUEUE_SIZE {
            return Err(EAGAIN);
        }
        let mut offset = (self.head + self.len) % IPC_QUEUE_SIZE;
        let prefix = (message.len() as u16).to_le_bytes();
        for byte in prefix.into_iter().chain(message.iter().copied()) {
            self.data[offset] = byte;
            offset = (offset + 1) % IPC_QUEUE_SIZE;
        }
        self.len += total;
        Ok(())
    }

    fn pop(&mut self, out: &mut [u8]) -> Result<usize, i64> {
        if self.len < 2 {
            return Err(EAGAIN);
        }
        let prefix_offset = self.head;
        let size = u16::from_le_bytes([
            self.data[prefix_offset],
            self.data[(prefix_offset + 1) % IPC_QUEUE_SIZE],
        ]) as usize;
        if size == 0 || size > MAX_IPC_MESSAGE {
            return Err(EINVAL);
        }
        if size > out.len() {
            return Err(E2BIG);
        }
        if self.len < 2 + size {
            return Err(EAGAIN);
        }
        for index in 0..size {
            out[index] = self.data[(prefix_offset + 2 + index) % IPC_QUEUE_SIZE];
        }
        self.head = (self.head + 2 + size) % IPC_QUEUE_SIZE;
        self.len -= 2 + size;
        Ok(size)
    }
}

#[derive(Debug, Clone, Copy)]
struct Channel {
    queues: [Queue; 2],
    open: bool,
}

impl Channel {
    const CLOSED: Self = Self {
        queues: [Queue::EMPTY; 2],
        open: false,
    };
}

static CHANNEL_TABLE: SyncUnsafeCell<[Channel; CHANNELS]> =
    SyncUnsafeCell::new([Channel::CLOSED; CHANNELS]);
static SERVICE_PID: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
static RECEIVED: AtomicU64 = AtomicU64::new(0);
static WAITS: AtomicU64 = AtomicU64::new(0);
static WAKES: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);

/// Initialise the static channel table. Called before any process is spawned.
pub fn init() {
    sync::without_interrupts(|| {
        // SAFETY: boot CPU, interrupts masked, no process exists yet.
        unsafe {
            *CHANNEL_TABLE.get() = [Channel::CLOSED; CHANNELS];
        }
    });
    SERVICE_PID.store(0, Ordering::Relaxed);
}

/// PID of the supervisor-started service, or 0 while it is not running.
pub fn service_pid() -> u64 {
    SERVICE_PID.load(Ordering::Relaxed)
}

/// IPC counters for diagnostics: (sent, received, waits, wakes, errors).
pub fn counters() -> (u64, u64, u64, u64, u64) {
    (
        SENT.load(Ordering::Relaxed),
        RECEIVED.load(Ordering::Relaxed),
        WAITS.load(Ordering::Relaxed),
        WAKES.load(Ordering::Relaxed),
        ERRORS.load(Ordering::Relaxed),
    )
}

/// True when a message is queued for `endpoint` of `channel`.
pub fn has_message(channel: usize, endpoint: usize) -> bool {
    if channel >= CHANNELS || endpoint >= 2 {
        return false;
    }
    sync::without_interrupts(|| {
        // SAFETY: single CPU, interrupts masked for the read.
        unsafe { (*CHANNEL_TABLE.get())[channel].queues[endpoint].len >= 2 }
    })
}

fn resolve(index: usize, need: u8) -> Result<(usize, usize), i64> {
    if index >= MAX_IPC_HANDLES {
        ERRORS.fetch_add(1, Ordering::Relaxed);
        return Err(EBADF);
    }
    let handle = proc::current_handle(index).ok_or(EBADF)?;
    if proc::current_caps() & CAP_IPC == 0 || handle.perms & need != need {
        ERRORS.fetch_add(1, Ordering::Relaxed);
        return Err(EPERM);
    }
    Ok((handle.channel as usize, handle.endpoint as usize))
}

fn deliver(channel: usize, endpoint: usize, bytes: &[u8]) -> Result<usize, i64> {
    if channel >= CHANNELS || endpoint >= 2 {
        ERRORS.fetch_add(1, Ordering::Relaxed);
        return Err(EINVAL);
    }
    let peer = 1 - endpoint;
    let result = sync::without_interrupts(|| {
        // SAFETY: single CPU, interrupts masked for the queue access.
        unsafe {
            if !(*CHANNEL_TABLE.get())[channel].open {
                return Err(EINVAL);
            }
            (*CHANNEL_TABLE.get())[channel].queues[peer].push(bytes)?;
            Ok(())
        }
    });
    result?;
    SENT.fetch_add(1, Ordering::Relaxed);
    proc::wake_endpoint(channel, peer);
    Ok(bytes.len())
}

fn take(channel: usize, endpoint: usize, out: &mut [u8]) -> Result<usize, i64> {
    if channel >= CHANNELS || endpoint >= 2 {
        ERRORS.fetch_add(1, Ordering::Relaxed);
        return Err(EINVAL);
    }
    let result = sync::without_interrupts(|| {
        // SAFETY: single CPU, interrupts masked for the queue access.
        unsafe { (*CHANNEL_TABLE.get())[channel].queues[endpoint].pop(out) }
    });
    match result {
        Ok(size) => {
            RECEIVED.fetch_add(1, Ordering::Relaxed);
            Ok(size)
        }
        Err(error) => {
            if error != EAGAIN {
                ERRORS.fetch_add(1, Ordering::Relaxed);
            }
            Err(error)
        }
    }
}

/// Send a kernel-owned byte slice through a kernel handle.
pub fn kernel_send(handle_index: usize, bytes: &[u8]) -> Result<usize, i64> {
    let (channel, endpoint) = resolve(handle_index, IPC_PERM_SEND)?;
    deliver(channel, endpoint, bytes)
}

/// Receive into a kernel-owned buffer through a kernel handle.
pub fn kernel_recv(handle_index: usize, out: &mut [u8]) -> Result<usize, i64> {
    let (channel, endpoint) = resolve(handle_index, IPC_PERM_RECV)?;
    take(channel, endpoint, out)
}

/// Send a validated user buffer through a process handle.
pub fn syscall_send(handle_index: usize, ptr: u64, len: usize) -> Result<usize, i64> {
    let (channel, endpoint) = resolve(handle_index, IPC_PERM_SEND)?;
    if len > MAX_IPC_MESSAGE || len == 0 {
        return Err(EINVAL);
    }
    let Some(ranges) = proc::current_user_ranges() else {
        return Err(EPERM);
    };
    let mut bytes = [0u8; MAX_IPC_MESSAGE];
    if !ranges.contains(ptr, len) || !crate::proc::copy_user_bytes(ptr, len, &mut bytes) {
        ERRORS.fetch_add(1, Ordering::Relaxed);
        return Err(EFAULT);
    }
    deliver(channel, endpoint, &bytes[..len])
}

/// Receive into a validated user buffer. The `wait` flag registers a blocked
/// wait when no message is queued instead of returning immediately.
pub fn syscall_recv(
    handle_index: usize,
    ptr: u64,
    max: usize,
    wait: bool,
    timeout_ms: u64,
) -> Result<usize, i64> {
    let (channel, endpoint) = resolve(handle_index, IPC_PERM_RECV)?;
    if max == 0 || max > MAX_IPC_MESSAGE {
        return Err(EINVAL);
    }
    let Some(ranges) = proc::current_user_ranges() else {
        return Err(EPERM);
    };
    if !ranges.contains(ptr, max) {
        ERRORS.fetch_add(1, Ordering::Relaxed);
        return Err(EFAULT);
    }
    let mut bytes = [0u8; MAX_IPC_MESSAGE];
    match take(channel, endpoint, &mut bytes[..max]) {
        Ok(size) => {
            crate::proc::write_user_bytes(ptr, &bytes[..size]);
            Ok(size)
        }
        Err(EAGAIN) if wait => {
            WAITS.fetch_add(1, Ordering::Relaxed);
            proc::block_on(channel, endpoint, timeout_ms);
            Err(EAGAIN)
        }
        Err(error) => Err(error),
    }
}

/// Close a process-local handle. Handles of a blocked process are released.
pub fn close(index: usize) -> Result<(), i64> {
    if index >= MAX_IPC_HANDLES || proc::current_handle(index).is_none() {
        return Err(EBADF);
    }
    proc::close_handle(index);
    Ok(())
}

/// Supervisor: create the terminal/service channel and grant capabilities.
/// The service ELF receives handle 0 with `CAP_IPC`; the kernel terminal uses
/// its own handle 0 with full capabilities.
pub fn supervisor_start(pid: u64) {
    sync::without_interrupts(|| {
        // SAFETY: boot CPU, interrupts masked, processes already exist.
        let channels = unsafe { &mut *CHANNEL_TABLE.get() };
        let Some(index) = channels.iter().position(|c| !c.open) else {
            console::println_fmt(format_args!("[gemini] IPC: no free channel for supervisor"));
            return;
        };
        channels[index] = Channel {
            queues: [Queue::EMPTY; 2],
            open: true,
        };
        let perms = IPC_PERM_SEND | IPC_PERM_RECV;
        let kernel_index = proc::grant_handle(0, index, 1, perms);
        let service_index = proc::grant_handle(pid, index, 0, perms);
        if let (Some(kernel_index), Some(service_index)) = (kernel_index, service_index) {
            proc::set_caps(pid, CAP_IPC);
            SERVICE_PID.store(pid, Ordering::Relaxed);
            WAKES.fetch_add(1, Ordering::Relaxed);
            console::println_fmt(format_args!(
                "[gemini] IPC: channel {index} created, kernel handle {kernel_index} <-> pid={pid} handle {service_index}"
            ));
            console::println_fmt(format_args!(
                "[gemini] IPC: supervisor granted CAP_IPC to pid={pid} (service endpoint 0)"
            ));
            console::println_fmt(format_args!(
                "[gemini] IPC: channel capacity {} B per direction, max message {} B",
                IPC_QUEUE_SIZE, MAX_IPC_MESSAGE
            ));
        } else {
            ERRORS.fetch_add(1, Ordering::Relaxed);
            console::println_fmt(format_args!(
                "[gemini] IPC: handle table full, channel not granted"
            ));
        }
    });
}
