//! Ring 3 AI service (0.6-A2): separate ELF started by the supervisor.
//! Uses blocking IPC over the supervisor capability channel (handle 0).
//! The service answers `status` and `echo <text>` requests until the kernel
//! terminates it (the supervisor channel is single-service in this milestone).

#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

use gemini_abi::{
    EAGAIN, FD_STDOUT, MAX_IPC_MESSAGE, SYS_EXIT, SYS_IPC_SEND, SYS_IPC_WAIT, SYS_WRITE, SYS_YIELD,
};

/// Entry point: announce readiness, then serve blocking IPC requests forever.
#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    write(b"ai service ready\n");
    let mut request = [0u8; 1024];
    let mut reply = [0u8; 1024];
    loop {
        let size = ipc_wait(0, &mut request, 5000);
        if size <= 0 {
            continue;
        }
        let text = &request[..size as usize];
        let length = if text == b"status" {
            let fixed = b"ai service ready";
            reply[..fixed.len()].copy_from_slice(fixed);
            fixed.len()
        } else {
            let prefix = b"echo: ";
            let payload = text.len().min(reply.len() - prefix.len());
            reply[..prefix.len()].copy_from_slice(prefix);
            reply[prefix.len()..prefix.len() + payload].copy_from_slice(&text[..payload]);
            prefix.len() + payload
        };
        let _ = ipc_send(0, &reply[..length]);
    }
}

/// Write `bytes` to stdout (fd 1).
fn write(bytes: &[u8]) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_WRITE as i64 => result,
            in("rdi") FD_STDOUT,
            in("rsi") bytes.as_ptr() as u64,
            in("rdx") bytes.len() as u64,
            options(nostack),
        );
    }
    result
}

/// Send a message through process-local IPC handle `handle`.
fn ipc_send(handle: usize, bytes: &[u8]) -> i64 {
    let result: i64;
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

/// Receive with scheduler-managed blocking wait and `timeout_ms` deadline.
fn ipc_wait(handle: usize, buffer: &mut [u8], timeout_ms: u64) -> i64 {
    loop {
        let result: i64;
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

/// Give up the rest of the current time slice.
fn yield_now() {
    let _result: i64;
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") SYS_YIELD as i64 => _result,
            options(nostack),
        );
    }
}

/// Terminate with `code` (unreachable: the service loops forever).
pub fn exit(code: i64) -> ! {
    unsafe {
        asm!(
            "int 0x80",
            in("rax") SYS_EXIT as i64,
            in("rdi") code,
            options(noreturn, nostack),
        );
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    exit(96);
}
