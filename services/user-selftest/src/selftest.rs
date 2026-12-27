//! Ring 3 process that proves the syscall ABI works end to end.

#![no_std]
#![no_main]

use core::panic::PanicInfo;

use gemini_user_selftest as user;

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    user::write(b"hello from ring 3\n");
    user::write(b"selftest pid=");
    user::write_number(user::getpid().max(0) as u64);
    user::write(b"\n");
    user::yield_now();
    user::write(b"selftest yielding done\n");
    user::exit(42);
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    user::exit(95);
}
