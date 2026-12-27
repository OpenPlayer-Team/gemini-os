//! Minimal driver for a 16550-compatible UART on x86 port I/O.
//!
//! The driver targets COM1 (`0x3F8`) on x86_64. It configures the UART for
//! 115200 8N1 by default, runs the standard internal loopback self-test and
//! provides polled writes. Interrupt-driven reception is planned for a later
//! milestone.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::arch::asm;

/// Base port address of COM1.
pub const COM1_BASE: u16 = 0x3F8;
/// Reference clock of the 16550 baud generator: 1.8432 MHz / 16.
pub const UART_CLOCK_DIVISOR: u32 = 115_200;
/// Default line speed used by GEMINI-OS.
pub const DEFAULT_BAUD: u32 = 115_200;

// Register offsets from the base port.
const REG_DATA: u16 = 0;
const REG_IER: u16 = 1;
const REG_FCR: u16 = 2;
const REG_LCR: u16 = 3;
const REG_MCR: u16 = 4;
const REG_LSR: u16 = 5;

const LSR_THR_EMPTY: u8 = 0x20;
const MCR_DTR_RTS_OUT2: u8 = 0x0B;
const MCR_LOOPBACK: u8 = 0x1E;

/// Compute the 16-bit divisor latch for a baud rate.
///
/// Returns `None` when the rate is zero, above 115200, or does not divide the
/// 115200 Hz reference exactly.
pub fn divisor_for(baud: u32) -> Option<u16> {
    if baud == 0 || baud > UART_CLOCK_DIVISOR {
        return None;
    }
    if UART_CLOCK_DIVISOR % baud != 0 {
        return None;
    }
    let divisor = UART_CLOCK_DIVISOR / baud;
    if divisor == 0 || divisor > u16::MAX as u32 {
        None
    } else {
        Some(divisor as u16)
    }
}

/// Expand newlines to CRLF before sending a string to a serial terminal.
///
/// This is a pure helper so it can be unit-tested on the host.
pub fn expand_newlines(text: &str, mut emit: impl FnMut(u8)) {
    for byte in text.bytes() {
        if byte == b'\n' {
            emit(b'\r');
        }
        emit(byte);
    }
}

/// Result of [`Serial16550::init`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InitReport {
    /// Divisor latch that was programmed.
    pub divisor: u16,
    /// True when the internal loopback test passed.
    pub loopback_ok: bool,
}

/// A 16550-compatible UART accessed through port I/O.
#[derive(Debug)]
pub struct Serial16550 {
    base: u16,
}

impl Serial16550 {
    /// Create a driver instance for a UART at `base`.
    pub const fn new(base: u16) -> Self {
        Self { base }
    }

    /// Create a driver instance for COM1.
    pub const fn com1() -> Self {
        Self::new(COM1_BASE)
    }

    /// Initialise the UART and run the internal loopback self-test.
    ///
    /// Unsupported baud rates fall back to 115200. Interrupts from the UART
    /// stay disabled; transmission and reception are polled.
    pub fn init(&mut self, baud: u32) -> InitReport {
        let divisor = divisor_for(baud).unwrap_or(1);
        let lo = (divisor & 0xFF) as u8;
        let hi = (divisor >> 8) as u8;

        // SAFETY: COMx port ranges are reserved for the UART on x86.
        unsafe {
            outb(self.base + REG_IER, 0x00); // disable UART interrupts
            outb(self.base + REG_LCR, 0x80); // DLAB on
            outb(self.base + REG_DATA, lo);
            outb(self.base + REG_IER, hi);
            outb(self.base + REG_LCR, 0x03); // 8 data bits, no parity, 1 stop bit
            outb(self.base + REG_FCR, 0xC7); // FIFO on, clear RX/TX, 14-byte trigger
            outb(self.base + REG_MCR, MCR_DTR_RTS_OUT2);

            // Internal loopback: TX must be received back on RX.
            outb(self.base + REG_MCR, MCR_LOOPBACK);
            outb(self.base + REG_DATA, 0xAE);
            let loopback_ok = inb(self.base + REG_DATA) == 0xAE;
            outb(self.base + REG_MCR, MCR_DTR_RTS_OUT2);

            InitReport {
                divisor,
                loopback_ok,
            }
        }
    }

    /// Send one byte, waiting a bounded time for the transmitter to be ready.
    pub fn write_byte(&mut self, byte: u8) {
        let mut spins = 0u32;
        while spins < 100_000 {
            // SAFETY: reading the line status register of our UART.
            if unsafe { inb(self.base + REG_LSR) } & LSR_THR_EMPTY != 0 {
                break;
            }
            spins += 1;
        }
        // SAFETY: write to the UART transmit register.
        unsafe {
            outb(self.base + REG_DATA, byte);
        }
    }

    /// Send a string, converting `\n` to CRLF.
    pub fn write_str(&mut self, text: &str) {
        expand_newlines(text, |byte| self.write_byte(byte));
    }
}

// SAFETY: `outb` writes one byte to an x86 I/O port.
#[inline]
unsafe fn outb(port: u16, value: u8) {
    // SAFETY: requires a valid 8-bit port; callers only use UART ports.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nostack, preserves_flags)
        );
    }
}

// SAFETY: `inb` reads one byte from an x86 I/O port.
#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: requires a valid 8-bit port; callers only use UART ports.
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nostack, preserves_flags)
        );
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_baud_rates_produce_divisors() {
        assert_eq!(divisor_for(115_200), Some(1));
        assert_eq!(divisor_for(57_600), Some(2));
        assert_eq!(divisor_for(38_400), Some(3));
        assert_eq!(divisor_for(9600), Some(12));
        assert_eq!(divisor_for(1200), Some(96));
    }

    #[test]
    fn invalid_baud_rates_are_rejected() {
        assert_eq!(divisor_for(0), None);
        assert_eq!(divisor_for(230_400), None);
        assert_eq!(divisor_for(50_000), None);
    }

    #[test]
    fn newline_expansion_inserts_carriage_returns() {
        let mut bytes = std::vec::Vec::new();
        expand_newlines("a\nb\r\nc", |b| bytes.push(b));
        assert_eq!(bytes, b"a\r\nb\r\r\nc");
    }
}
