#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

const COM1: u16 = 0x3F8;

#[inline]
unsafe fn outb(port: u16, value: u8) {
    // Port I/O is only valid after the CPU has entered the kernel.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
}

#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    // Port I/O is only valid after the CPU has entered the kernel.
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
    value
}

fn serial_init() {
    unsafe {
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x80);
        outb(COM1, 0x03);
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x03);
        outb(COM1 + 2, 0xC7);
        outb(COM1 + 4, 0x0B);
    }
}

fn serial_write_byte(byte: u8) {
    // Bound the wait so a missing serial device cannot hang early boot forever.
    for _ in 0..100_000 {
        let ready = unsafe { inb(COM1 + 5) } & 0x20 != 0;
        if ready {
            unsafe { outb(COM1, byte) };
            return;
        }
        core::hint::spin_loop();
    }
}

fn serial_write(message: &str) {
    for byte in message.bytes() {
        if byte == b'\n' {
            serial_write_byte(b'\r');
        }
        serial_write_byte(byte);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    serial_init();
    serial_write("\nGEMINI-OS 0.1.0\n");
    serial_write("Rust bare-metal kernel entry reached.\n");
    serial_write("Milestone 0.1: early serial console ready.\n");
    serial_write("System halted safely; more subsystems are not implemented yet.\n");

    loop {
        // The kernel has no scheduler or interrupt setup in milestone 0.1.
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_write("\nKERNEL PANIC\n");
    loop {
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}
