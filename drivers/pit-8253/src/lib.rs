//! Intel 8253/8254 Programmable Interval Timer on channel 0.
//!
//! Channel 0 fires IRQ0 at a fixed frequency. The divisor math is a pure
//! function tested on the host; [`Pit::init`] programs the hardware through
//! port I/O.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::arch::asm;

/// Input clock of the PIT: 1.193182 MHz.
pub const PIT_INPUT_HZ: u32 = 1_193_182;
/// Data port of channel 0.
pub const CHANNEL0_PORT: u16 = 0x40;
/// Mode/command register.
pub const COMMAND_PORT: u16 = 0x43;
/// Command: channel 0, access lobyte/hibyte, mode 3 (square wave), binary.
const CMD_CHANNEL0_MODE3: u8 = 0x36;

/// Compute the 16-bit divisor for a target frequency in hertz.
///
/// The divisor is rounded to the nearest integer. Returns `None` when the
/// frequency cannot be produced with a 16-bit divisor (below ~18.2 Hz or
/// above 1.193182 MHz) or is zero.
pub fn divisor_for(hz: u32) -> Option<u16> {
    if hz == 0 || hz > PIT_INPUT_HZ {
        return None;
    }
    let hz = u64::from(hz);
    let divisor = (u64::from(PIT_INPUT_HZ) + hz / 2) / hz;
    if divisor == 0 || divisor > u64::from(u16::MAX) {
        None
    } else {
        Some(divisor as u16)
    }
}

/// Actual frequency produced by `divisor`, in millihertz.
pub fn actual_millihz(divisor: u16) -> u64 {
    if divisor == 0 {
        return 0;
    }
    u64::from(PIT_INPUT_HZ) * 1000 / u64::from(divisor)
}

/// Channel 0 timer driver.
#[derive(Debug, Clone, Copy)]
pub struct Pit;

impl Pit {
    /// Create a driver handle.
    pub const fn new() -> Self {
        Self
    }

    /// Program channel 0 in mode 3 at `hz`.
    ///
    /// Returns the divisor written to the hardware, or `None` when `hz` is
    /// out of range (nothing is written in that case).
    pub fn init(&mut self, hz: u32) -> Option<u16> {
        let divisor = divisor_for(hz)?;
        let lo = (divisor & 0xFF) as u8;
        let hi = (divisor >> 8) as u8;
        // SAFETY: ports 0x43 and 0x40 belong to the PIT on x86 PCs.
        unsafe {
            outb(COMMAND_PORT, CMD_CHANNEL0_MODE3);
            outb(CHANNEL0_PORT, lo);
            outb(CHANNEL0_PORT, hi);
        }
        Some(divisor)
    }
}

impl Default for Pit {
    fn default() -> Self {
        Self::new()
    }
}

// SAFETY: `outb` writes one byte to an x86 I/O port.
#[inline]
unsafe fn outb(port: u16, value: u8) {
    // SAFETY: callers only use PIT ports.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nostack, preserves_flags)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_standard_divisors() {
        assert_eq!(divisor_for(100), Some(11_932));
        assert_eq!(divisor_for(1000), Some(1_193));
        assert_eq!(divisor_for(50), Some(23_864));
        assert_eq!(divisor_for(PIT_INPUT_HZ), Some(1));
        assert_eq!(divisor_for(20), Some(59_659));
    }

    #[test]
    fn rejects_out_of_range_frequencies() {
        assert_eq!(divisor_for(0), None);
        assert_eq!(divisor_for(18), None);
        assert_eq!(divisor_for(2_000_000), None);
    }

    #[test]
    fn reports_actual_frequency_close_to_target() {
        let divisor = divisor_for(100).unwrap();
        let millihz = actual_millihz(divisor);
        assert!(millihz > 99_900 && millihz < 100_100, "{millihz}");
        assert_eq!(actual_millihz(0), 0);
    }
}
