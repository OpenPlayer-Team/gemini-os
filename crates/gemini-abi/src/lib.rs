//! Syscall ABI shared by the GEMINI-OS kernel and user processes (0.6).
//!
//! User processes run in Ring 3 and call the kernel with `int 0x80`
//! (vector 128, DPL 3). Arguments: `rax` = number, `rdi`, `rsi`, `rdx`.
//! Return value: `rax` (0 or positive on success, negative error on failure).

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

/// Terminate the current process with an exit code.
pub const SYS_EXIT: u64 = 0;
/// Write a UTF-8 buffer to the kernel debug channel: `(fd, ptr, len)`.
pub const SYS_WRITE: u64 = 1;
/// Yield the CPU to another runnable process.
pub const SYS_YIELD: u64 = 2;
/// Return the process id.
pub const SYS_GETPID: u64 = 3;
/// Send bytes through an IPC endpoint: `(handle, ptr, len)`.
pub const SYS_IPC_SEND: u64 = 4;
/// Receive bytes from an IPC endpoint: `(handle, ptr, max_len)`.
pub const SYS_IPC_RECV: u64 = 5;
/// Block until an IPC endpoint has data: `(handle, timeout_ms, 0)`.
pub const SYS_IPC_WAIT: u64 = 6;

/// Invalid argument.
pub const EINVAL: i64 = -22;
/// Bad user pointer.
pub const EFAULT: i64 = -14;
/// Unknown syscall.
pub const ENOSYS: i64 = -38;
/// Resource temporarily unavailable.
pub const EAGAIN: i64 = -11;

/// Raw three-argument syscall.
///
/// # Safety
///
/// The kernel validates user pointers and lengths, but the caller must still
/// pass values that are valid for the requested syscall.
#[inline]
pub unsafe fn syscall3(number: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let result: i64;
    // SAFETY: `int 0x80` transfers control to the kernel syscall gate; the
    // kernel saves and restores every register except `rax` (return value).
    unsafe {
        core::arch::asm!(
            "int 0x80",
            inout("rax") number as i64 => result,
            in("rdi") a1,
            in("rsi") a2,
            in("rdx") a3,
            out("rcx") _,
            out("r11") _,
        );
    }
    result
}

/// Terminate the process; does not return.
///
/// # Safety
///
/// Always valid in a user process.
#[inline]
pub unsafe fn exit(code: i64) -> ! {
    // SAFETY: forwarding to `syscall3`; the kernel never returns to the
    // caller of SYS_EXIT.
    unsafe {
        let _ = syscall3(SYS_EXIT, code as u64, 0, 0);
    }
    // SAFETY: `ud2` traps if the kernel ever returned from SYS_EXIT.
    unsafe {
        core::arch::asm!("ud2", options(noreturn));
    }
}

/// Write `len` bytes at `ptr` to the kernel debug channel (`fd` 1 = user log,
/// 2 = user error). Returns the number of bytes written or a negative error.
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes in the caller's address space.
#[inline]
pub unsafe fn write(fd: u64, ptr: *const u8, len: u64) -> i64 {
    // SAFETY: caller guarantees the buffer is readable by this process.
    unsafe { syscall3(SYS_WRITE, fd, ptr as u64, len) }
}

/// Return the current process id.
#[inline]
pub fn getpid() -> i64 {
    // SAFETY: no arguments, no pointers.
    unsafe { syscall3(SYS_GETPID, 0, 0, 0) }
}

/// Cooperative yield to another runnable process.
#[inline]
pub fn yield_now() -> i64 {
    // SAFETY: no arguments, no pointers.
    unsafe { syscall3(SYS_YIELD, 0, 0, 0) }
}

/// Send `len` bytes through IPC `handle`.
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes in the caller's address space.
#[inline]
pub unsafe fn ipc_send(handle: u64, ptr: *const u8, len: u64) -> i64 {
    unsafe { syscall3(SYS_IPC_SEND, handle, ptr as u64, len) }
}

/// Receive at most `max_len` bytes from IPC `handle`.
///
/// # Safety
///
/// `ptr` must point to `max_len` writable bytes in the caller's address space.
#[inline]
pub unsafe fn ipc_recv(handle: u64, ptr: *mut u8, max_len: u64) -> i64 {
    unsafe { syscall3(SYS_IPC_RECV, handle, ptr as u64, max_len) }
}

/// Cooperative blocking wait for IPC `handle`.
#[inline]
pub fn ipc_wait(handle: u64, timeout_ms: u64) -> i64 {
    unsafe { syscall3(SYS_IPC_WAIT, handle, timeout_ms, 0) }
}
