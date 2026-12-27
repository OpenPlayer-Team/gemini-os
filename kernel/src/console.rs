//! Early serial console for the GEMINI-OS kernel.
//!
//! COM1 is initialised first during boot. Every line of the boot report goes
//! to the serial port, which gives the automated QEMU test a stable channel.

use core::fmt;

use gemini_serial::{DEFAULT_BAUD, InitReport, Serial16550};

use crate::sync::SyncUnsafeCell;

static SERIAL: SyncUnsafeCell<Serial16550> = SyncUnsafeCell::new(Serial16550::com1());

/// Initialise COM1. Must be called once before any other function here.
pub fn init_serial() -> InitReport {
    // SAFETY: called once from `_start` on the boot CPU before any output.
    unsafe { (*SERIAL.get()).init(DEFAULT_BAUD) }
}

/// Write a string to COM1, expanding newlines to CRLF.
pub fn write_str(text: &str) {
    // SAFETY: single boot CPU; the UART driver only performs port I/O.
    unsafe {
        (*SERIAL.get()).write_str(text);
    }
}

/// Format and write to COM1.
pub fn write_fmt(args: fmt::Arguments<'_>) {
    let _ = fmt::write(&mut SerialWriter, args);
}

/// Format and write one line (adds LF, which the driver turns into CRLF).
pub fn println_fmt(args: fmt::Arguments<'_>) {
    write_fmt(args);
    write_str("\n");
}

struct SerialWriter;

impl fmt::Write for SerialWriter {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        crate::console::write_str(text);
        Ok(())
    }
}
