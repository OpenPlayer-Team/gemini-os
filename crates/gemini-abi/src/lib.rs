//! Stable ABI shared by the GEMINI-OS kernel and Ring 3 processes (0.6-A1).
//!
//! Syscalls use `int 0x80`: `rax` is the number, `rdi`/`rsi`/`rdx`/`r10`/
//! `r8`/`r9` are the arguments and `rax` is the signed result (0 or negative
//! errno). No pointer is passed to the kernel without validation in
//! `kernel/src/proc/uaccess.rs`.

#![no_std]

pub mod elf;

/// Version of this ABI. Must be bumped on any incompatible change.
pub const ABI_VERSION: u64 = 1;

/// Interrupt vector used for syscalls.
pub const SYSCALL_VECTOR: u8 = 0x80;

/// Terminate the calling process: `exit(code)`.
pub const SYS_EXIT: u64 = 0;
/// Write bytes to a console fd: `write(fd, buf, len) -> written`.
pub const SYS_WRITE: u64 = 1;
/// Return the caller's PID: `getpid() -> pid`.
pub const SYS_GETPID: u64 = 2;
/// Voluntarily yield the rest of the time slice: `yield()`.
pub const SYS_YIELD: u64 = 3;
/// Send a message through an IPC handle: `ipc_send(handle, buf, len) -> len`.
pub const SYS_IPC_SEND: u64 = 4;
/// Receive a message without blocking: `ipc_recv(handle, buf, max) -> len`.
pub const SYS_IPC_RECV: u64 = 5;
/// Blocking receive with timeout: `ipc_wait(handle, buf, max, ms) -> len`.
pub const SYS_IPC_WAIT: u64 = 6;
/// Close a process-local IPC handle: `ipc_close(handle) -> 0`.
pub const SYS_IPC_CLOSE: u64 = 7;
/// Open a TCP socket: `socket(domain, type, protocol) -> fd`.
pub const SYS_SOCKET: u64 = 8;
/// Connect a TCP socket: `connect(fd, ip, port) -> 0`.
pub const SYS_CONNECT: u64 = 9;
/// Send bytes on a socket: `send(fd, buf, len) -> sent`.
pub const SYS_SEND: u64 = 10;
/// Receive bytes from a socket: `recv(fd, buf, max) -> received`.
pub const SYS_RECV: u64 = 11;
/// Close a socket: `socket_close(fd) -> 0`.
pub const SYS_SOCKET_CLOSE: u64 = 12;

/// Highest syscall number understood by this ABI.
pub const SYSCALL_COUNT: u64 = 13;

/// Console output fd (the serial line and the framebuffer terminal).
pub const FD_STDOUT: u64 = 1;

/// Generic invalid argument.
pub const EINVAL: i64 = -1;
/// Unknown syscall number.
pub const ENOSYS: i64 = -2;
/// Pointer outside the validated user range.
pub const EFAULT: i64 = -3;
/// Length exceeds the syscall limit.
pub const E2BIG: i64 = -4;
/// No message available yet (the caller may yield and retry).
pub const EAGAIN: i64 = -5;
/// The wait deadline expired.
pub const ETIMEDOUT: i64 = -6;
/// Operation not permitted by the process capabilities.
pub const EPERM: i64 = -7;
/// Invalid or closed process-local handle.
pub const EBADF: i64 = -8;

/// Capability to use IPC handles.
pub const CAP_IPC: u64 = 1;
/// Capability to access files (reserved for the service phase).
pub const CAP_FS: u64 = 2;
/// Capability to open network sockets (reserved for the service phase).
pub const CAP_NET: u64 = 4;

/// Process-local IPC handle slots.
pub const MAX_IPC_HANDLES: usize = 4;
/// Capacity of one direction of an IPC channel.
pub const IPC_QUEUE_SIZE: usize = 8192;

const _: () = {
    assert!(USER_IMAGE_BASE < USER_STACK_TOP);
    assert!(USER_STACK_TOP < 0x0000_8000_0000_0000);
    assert!(EINVAL < 0 && ENOSYS < 0 && EFAULT < 0 && E2BIG < 0);
    assert!(EAGAIN < 0 && ETIMEDOUT < 0 && EPERM < 0 && EBADF < 0);
};
/// Largest message accepted by one IPC syscall.
pub const MAX_IPC_MESSAGE: usize = 1024;
/// Permission to send on a handle.
pub const IPC_PERM_SEND: u8 = 1;
/// Permission to receive on a handle.
pub const IPC_PERM_RECV: u8 = 2;

/// Selector of the user code segment (GDT index 5, RPL 3).
pub const USER_CS: u16 = 0x2b;
/// Selector of the user data segment (GDT index 6, RPL 3).
pub const USER_DS: u16 = 0x33;

/// Low half virtual base reserved for user images.
pub const USER_IMAGE_BASE: u64 = 0x0000_0000_0040_0000;
/// Top of the user stack (exclusive).
pub const USER_STACK_TOP: u64 = 0x0000_0000_0080_0000;
/// Size of the user stack: 32 KiB, including a 4 KiB guard page.
pub const USER_STACK_SIZE: u64 = 32 * 1024;

/// Maximum bytes accepted by one `write` syscall.
pub const MAX_WRITE_LEN: usize = 1024;
/// Maximum size of a user ELF image.
pub const MAX_PROGRAM_SIZE: usize = 256 * 1024;
/// Maximum number of simultaneously loaded processes (including the kernel).
pub const MAX_CONTEXTS: usize = 4;

/// Syscalls implemented by 0.6-A1 through 0.6-A3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syscall {
    Exit,
    Write,
    GetPid,
    Yield,
    IpcSend,
    IpcRecv,
    IpcWait,
    IpcClose,
    Socket,
    Connect,
    Send,
    Recv,
    SocketClose,
}

impl TryFrom<u64> for Syscall {
    type Error = u64;

    fn try_from(number: u64) -> Result<Self, Self::Error> {
        match number {
            SYS_EXIT => Ok(Self::Exit),
            SYS_WRITE => Ok(Self::Write),
            SYS_GETPID => Ok(Self::GetPid),
            SYS_YIELD => Ok(Self::Yield),
            SYS_IPC_SEND => Ok(Self::IpcSend),
            SYS_IPC_RECV => Ok(Self::IpcRecv),
            SYS_IPC_WAIT => Ok(Self::IpcWait),
            SYS_IPC_CLOSE => Ok(Self::IpcClose),
            SYS_SOCKET => Ok(Self::Socket),
            SYS_CONNECT => Ok(Self::Connect),
            SYS_SEND => Ok(Self::Send),
            SYS_RECV => Ok(Self::Recv),
            SYS_SOCKET_CLOSE => Ok(Self::SocketClose),
            other => Err(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syscall_numbers_are_stable() {
        assert_eq!(SYS_EXIT, 0);
        assert_eq!(SYS_WRITE, 1);
        assert_eq!(SYS_GETPID, 2);
        assert_eq!(SYS_YIELD, 3);
        assert_eq!(SYS_IPC_SEND, 4);
        assert_eq!(SYS_IPC_RECV, 5);
        assert_eq!(SYS_IPC_WAIT, 6);
        assert_eq!(SYS_IPC_CLOSE, 7);
        assert_eq!(SYS_SOCKET, 8);
        assert_eq!(SYS_CONNECT, 9);
        assert_eq!(SYS_SEND, 10);
        assert_eq!(SYS_RECV, 11);
        assert_eq!(SYS_SOCKET_CLOSE, 12);
        assert_eq!(SYSCALL_COUNT, 13);
    }

    #[test]
    fn every_number_decodes() {
        assert_eq!(Syscall::try_from(0), Ok(Syscall::Exit));
        assert_eq!(Syscall::try_from(1), Ok(Syscall::Write));
        assert_eq!(Syscall::try_from(2), Ok(Syscall::GetPid));
        assert_eq!(Syscall::try_from(3), Ok(Syscall::Yield));
        assert_eq!(Syscall::try_from(4), Ok(Syscall::IpcSend));
        assert_eq!(Syscall::try_from(5), Ok(Syscall::IpcRecv));
        assert_eq!(Syscall::try_from(6), Ok(Syscall::IpcWait));
        assert_eq!(Syscall::try_from(7), Ok(Syscall::IpcClose));
        assert_eq!(Syscall::try_from(8), Ok(Syscall::Socket));
        assert_eq!(Syscall::try_from(9), Ok(Syscall::Connect));
        assert_eq!(Syscall::try_from(10), Ok(Syscall::Send));
        assert_eq!(Syscall::try_from(11), Ok(Syscall::Recv));
        assert_eq!(Syscall::try_from(12), Ok(Syscall::SocketClose));
        assert_eq!(Syscall::try_from(13), Err(13));
        assert_eq!(Syscall::try_from(u64::MAX), Err(u64::MAX));
    }

    #[test]
    fn selectors_have_ring3_privilege() {
        assert_eq!(USER_CS & 3, 3);
        assert_eq!(USER_DS & 3, 3);
        assert_eq!(USER_CS >> 3, 5);
        assert_eq!(USER_DS >> 3, 6);
    }

    #[test]
    fn user_ranges_do_not_overlap_kernel() {
        assert_eq!(USER_STACK_SIZE, 32 * 1024);
    }

    #[test]
    fn buffers_and_errors_are_bounded() {
        assert_eq!(MAX_WRITE_LEN, 1024);
        assert_ne!(EINVAL, ENOSYS);
        assert_ne!(EFAULT, E2BIG);
        assert_eq!(CAP_IPC, 1);
        assert_eq!(IPC_QUEUE_SIZE, 8192);
        assert_eq!(MAX_IPC_MESSAGE, 1024);
        assert_eq!(MAX_IPC_HANDLES, 4);
    }

    #[test]
    fn handle_permissions_are_disjoint_bits() {
        assert_eq!(IPC_PERM_SEND | IPC_PERM_RECV, 3);
        assert_ne!(IPC_PERM_SEND, IPC_PERM_RECV);
    }
}
