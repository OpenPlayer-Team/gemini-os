#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;
use core::ptr;

const COM1: u16 = 0x3F8;

// Limine request delimiters + base revision 3.
// The bootloader changes element 6 to zero when it supports this revision.
#[used]
#[unsafe(link_section = ".data.limine_requests")]
static mut LIMINE_REQUESTS: [u64; 9] = [
    0xf6b8f4b39de7d1ae,
    0xfab91a6940fcb9cf,
    0x785c6ed015d3e316,
    0x181e920a7852b9d9,
    0xf9562b2d5c95a6c8,
    0x6a7b384944536bdc,
    3,
    0xadc0e0531bb10d03,
    0x9572709f31764c62,
];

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

fn halt() -> ! {
    loop {
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    serial_init();
    serial_write("\nGEMINI-OS 0.1.0\n");

    let base_revision_supported =
        unsafe { ptr::read_volatile(ptr::addr_of!(LIMINE_REQUESTS[6])) == 0 };

    if !base_revision_supported {
        serial_write("ERROR: Limine base revision 3 is not supported.\n");
        halt();
    }

    serial_write("Limine protocol base revision 3 accepted.\n");
    serial_write("Rust bare-metal kernel entry reached.\n");
    serial_write("Milestone 0.2: boot protocol handshake ready.\n");
    serial_write("Kernel halted safely; memory and devices are next.\n");
    halt();
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_write("\nKERNEL PANIC\n");
    halt();
}
