//! Thin `int 0x80` wrappers shared by the Ring 3 test processes.

#![no_std]

use core::arch::asm;

use gemini_abi::{
    EAGAIN, MAX_IPC_MESSAGE, SYS_EXIT, SYS_GETPID, SYS_IPC_CLOSE, SYS_IPC_RECV, SYS_IPC_SEND,
    SYS_IPC_WAIT, SYS_WRITE, SYS_YIELD,
};

/// Write `bytes` to stdout. Returns the number of bytes written or a negative
/// errno from the kernel.
pub fn write(bytes: &[u8]) -> i64 {
    let result: i64;
    // SAFETY: the kernel validates (fd=1, buffer, length) before reading the
    // bytes; `bytes` is a normal Rust slice owned by this process.
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_WRITE as i64 => result,
            in("rdi") gemini_abi::FD_STDOUT,
            in("rsi") bytes.as_ptr() as u64,
            in("rdx") bytes.len() as u64,
            options(nostack),
        );
    }
    result
}

/// Return the PID assigned by the kernel.
pub fn getpid() -> i64 {
    let result: i64;
    // SAFETY: `getpid` takes no pointer arguments.
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_GETPID as i64 => result,
            options(nostack),
        );
    }
    result
}

/// Give up the rest of the current time slice.
pub fn yield_now() {
    let result: i64;
    // SAFETY: `yield` takes no pointer arguments.
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_YIELD as i64 => result,
            options(nostack),
        );
    }
    let _ = result;
}

/// Terminate the process with `code` through the syscall ABI.
pub fn exit(code: i64) -> ! {
    // SAFETY: `exit` never returns; the kernel switches to another context.
    unsafe {
        asm!(
            "int 0x80",
            in("rax") SYS_EXIT as i64,
            in("rdi") code,
            options(noreturn),
        );
    }
}

/// Send a message through a process-local IPC handle.
pub fn ipc_send(handle: usize, bytes: &[u8]) -> i64 {
    let result: i64;
    // SAFETY: the kernel copies only after validating the user range.
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_IPC_SEND as i64 => result,
            in("rdi") handle as u64,
            in("rsi") bytes.as_ptr() as u64,
            in("rdx") bytes.len() as u64,
            options(nostack),
        );
    }
    result
}

/// Try to receive a message without waiting.
pub fn ipc_recv(handle: usize, buffer: &mut [u8]) -> i64 {
    let result: i64;
    // SAFETY: the kernel copies only after validating the user range.
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_IPC_RECV as i64 => result,
            in("rdi") handle as u64,
            in("rsi") buffer.as_mut_ptr() as u64,
            in("rdx") buffer.len().min(MAX_IPC_MESSAGE) as u64,
            options(nostack),
        );
    }
    result
}

/// Receive with a scheduler-managed blocking wait and a timeout in ms.
///
/// The kernel marks the process blocked and will not schedule it again until
/// a message arrives or the deadline expires. The loop only resumes the
/// syscall after the wake-up.
pub fn ipc_wait(handle: usize, buffer: &mut [u8], timeout_ms: u64) -> i64 {
    loop {
        let result: i64;
        // SAFETY: the kernel copies only after validating the user range.
        unsafe {
            asm!(
                "int 0x80",
                inlateout("rax") SYS_IPC_WAIT as i64 => result,
                in("rdi") handle as u64,
                in("rsi") buffer.as_mut_ptr() as u64,
                in("rdx") buffer.len().min(MAX_IPC_MESSAGE) as u64,
                in("r10") timeout_ms,
                options(nostack),
            );
        }
        if result != EAGAIN {
            return result;
        }
        yield_now();
    }
}

/// Close a process-local IPC handle.
pub fn ipc_close(handle: usize) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_IPC_CLOSE as i64 => result,
            in("rdi") handle as u64,
            options(nostack),
        );
    }
    result
}

/// Write a small unsigned number without a formatter (keeps the ELF tiny).
pub fn write_number(mut value: u64) {
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    if value == 0 {
        digits[0] = b'0';
        len = 1;
    }
    while value > 0 {
        digits[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        write(core::slice::from_ref(&digits[len]));
    }
}
