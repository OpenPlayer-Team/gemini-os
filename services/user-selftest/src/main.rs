//! GEMINI-OS Ring 3 self-test process.
//!
//! Loaded from a Limine module by the kernel and started in Ring 3 with a
//! mode argument in `rdi`:
//! - mode 0: print a line through the SYS_WRITE syscall, check SYS_GETPID and
//!   exit with code 42.
//! - mode 1: deliberately read a kernel address; the kernel must kill only
//!   this process (no kernel panic).

#![no_std]
#![no_main]

use core::arch::global_asm;

use gemini_abi::SYS_EXIT;

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "xor rbp, rbp",
    // `rdi` carries the mode argument set by the kernel; pass it through.
    "call user_main",
    "mov rdi, rax",
    "mov rax, {exit}",
    "int 0x80",
    "ud2",
    exit = const SYS_EXIT,
);

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    let msg = b"user-selftest: panic\n";
    // SAFETY: static buffer, valid pointer.
    unsafe {
        let _ = gemini_abi::write(2, msg.as_ptr(), msg.len() as u64);
        gemini_abi::exit(101);
    }
}

fn write_line(text: &[u8]) {
    // SAFETY: `text` is a valid byte slice in user memory.
    unsafe {
        let _ = gemini_abi::write(1, text.as_ptr(), text.len() as u64);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn user_main(mode: u64) -> i64 {
    if mode == 1 {
        // Read from the kernel higher half (supervisor-only pages). This must
        // raise a page fault that kills this process, not the kernel.
        let ptr = 0xffff_ffff_8000_0000 as *const u64;
        // SAFETY: deliberately invalid access for the isolation test.
        let value = unsafe { core::ptr::read_volatile(ptr) };
        write_line(b"user-selftest: FAIL isolation read returned\n");
        return 99 + (value & 1) as i64;
    }

    let pid = gemini_abi::getpid();
    if pid <= 0 {
        write_line(b"user-selftest: bad pid\n");
        return 97;
    }
    write_line(b"user-selftest: hello from ring 3\n");
    42
}
