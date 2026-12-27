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

/// Read one 32-bit value from an I/O port.
///
/// # Safety
///
/// The port must be valid for the platform and the read must not conflict
/// with another device driver.
#[inline]
pub unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    // SAFETY: caller guarantees the port and access are valid.
    unsafe {
        asm!(
            "in eax, dx",
            out("eax") value,
            in("dx") port,
            options(nostack, preserves_flags)
        );
    }
    value
}

/// Write one 32-bit value to an I/O port.
///
/// # Safety
///
/// The port must be valid for the platform and the write must not conflict
/// with another device driver.
#[inline]
pub unsafe fn outl(port: u16, value: u32) {
    // SAFETY: caller guarantees the port and access are valid.
    unsafe {
        asm!(
            "out dx, eax",
            in("dx") port,
            in("eax") value,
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
