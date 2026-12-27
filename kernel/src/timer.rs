//! PIT timer tick source (IRQ0).
//!
//! Channel 0 of the 8253/8254 PIT is programmed at [`TIMER_HZ`]. Every IRQ0
//! increments the tick counter; the interrupt dispatch in `arch/x86_64/idt.rs`
//! sends the PIC EOI.

use core::sync::atomic::{AtomicU64, Ordering};

use gemini_pit::Pit;

/// Timer tick frequency in hertz.
pub const TIMER_HZ: u32 = 100;

static TICKS: AtomicU64 = AtomicU64::new(0);

/// Program PIT channel 0 at [`TIMER_HZ`]. Returns the divisor written.
pub fn init() -> Option<u16> {
    Pit::new().init(TIMER_HZ)
}

/// Called from the IRQ0 handler for every timer tick.
pub fn on_irq() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

/// Number of timer ticks since boot.
pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}
