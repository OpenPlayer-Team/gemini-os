//! x86 port I/O helpers.

use core::arch::asm;

/// Write one byte to an I/O port.
///
/// # Safety
///
/// The port must be valid for the platform and the write must not conflict
/// with another device driver.
#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    // SAFETY: caller guarantees the port and access are valid.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nostack, preserves_flags)
        );
    }
}

/// Short I/O delay used between PIC command writes.
#[inline]
pub fn io_wait() {
    // SAFETY: port 0x80 is the legacy POST/delay port; writing it has no
    // side effects beyond the delay on x86 PCs.
    unsafe {
        outb(0x80, 0);
    }
}
