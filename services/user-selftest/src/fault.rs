//! Ring 3 process that deliberately faults; the kernel must isolate it.

#![no_std]
#![no_main]

use core::panic::PanicInfo;

use gemini_user_selftest as user;

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    user::write(b"fault test: invalid user access\n");
    // SAFETY: this is intentional. The address is unmapped in the process
    // PML4, so the write raises #PF in Ring 3 and the kernel kills only this
    // process instead of panicking.
    unsafe {
        core::ptr::write_volatile(0x0000_7000_dead_0000usize as *mut u8, 0x5a);
    }
    user::exit(0);
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    user::exit(96);
}
