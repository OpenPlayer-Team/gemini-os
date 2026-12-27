//! 8259A dual Programmable Interrupt Controller on x86_64.
//!
//! The PIC is remapped so IRQ0..15 arrive on vectors 32..47. Milestone 0.2
//! keeps the legacy PIC; an APIC/IOAPIC driver can replace it later.
//!
//! The interrupt mask is kept in software: reading port `0x21`/`0xA1` returns
//! the IRR, not the IMR, so masks cannot be read back safely.

use core::sync::atomic::{AtomicU8, Ordering};

use super::port::{io_wait, outb};

const MASTER_CMD: u16 = 0x20;
const MASTER_DATA: u16 = 0x21;
const SLAVE_CMD: u16 = 0xA0;
const SLAVE_DATA: u16 = 0xA1;

/// First vector used for IRQ lines (IRQ0 = vector 32).
pub const VECTOR_BASE: u8 = 32;
/// Number of IRQ lines on a dual PIC.
pub const IRQ_COUNT: u8 = 16;

static MASTER_MASK: AtomicU8 = AtomicU8::new(0xFF);
static SLAVE_MASK: AtomicU8 = AtomicU8::new(0xFF);

/// Remap both PICs to vectors `offset..offset + 16` and mask every IRQ.
///
/// # Safety
///
/// No other code may rely on the previous PIC vector mapping.
pub fn remap(offset: u8) {
    // SAFETY: PIC ports are reserved on x86 PCs.
    unsafe {
        outb(MASTER_CMD, 0x11); // ICW1: init + ICW4 needed
        io_wait();
        outb(SLAVE_CMD, 0x11);
        io_wait();
        outb(MASTER_DATA, offset); // ICW2: vector offsets
        io_wait();
        outb(SLAVE_DATA, offset + 8);
        io_wait();
        outb(MASTER_DATA, 0x04); // ICW3: slave on IRQ2
        io_wait();
        outb(SLAVE_DATA, 0x02);
        io_wait();
        outb(MASTER_DATA, 0x01); // ICW4: 8086 mode
        io_wait();
        outb(SLAVE_DATA, 0x01);
        io_wait();
        outb(MASTER_DATA, 0xFF); // mask all master IRQs
        outb(SLAVE_DATA, 0xFF); // mask all slave IRQs
    }
    MASTER_MASK.store(0xFF, Ordering::Relaxed);
    SLAVE_MASK.store(0xFF, Ordering::Relaxed);
}

fn write_mask(line: u8, mask: u8) {
    let port = if line < 8 { MASTER_DATA } else { SLAVE_DATA };
    // SAFETY: PIC data port is reserved on x86 PCs.
    unsafe {
        outb(port, mask);
    }
}

/// Unmask one IRQ line.
pub fn unmask(irq: u8) {
    if irq >= IRQ_COUNT {
        return;
    }
    let bit = 1u8 << (irq & 7);
    if irq < 8 {
        let mask = MASTER_MASK.fetch_and(!bit, Ordering::Relaxed) & !bit;
        write_mask(0, mask);
    } else {
        let mask = SLAVE_MASK.fetch_and(!bit, Ordering::Relaxed) & !bit;
        write_mask(8, mask);
    }
}

/// Mask one IRQ line.
pub fn mask(irq: u8) {
    if irq >= IRQ_COUNT {
        return;
    }
    let bit = 1u8 << (irq & 7);
    if irq < 8 {
        let mask = MASTER_MASK.fetch_or(bit, Ordering::Relaxed) | bit;
        write_mask(0, mask);
    } else {
        let mask = SLAVE_MASK.fetch_or(bit, Ordering::Relaxed) | bit;
        write_mask(8, mask);
    }
}

/// Send the end-of-interrupt command for `irq`.
pub fn eoi(irq: u8) {
    // SAFETY: PIC ports are reserved on x86 PCs.
    unsafe {
        if irq >= 8 {
            outb(SLAVE_CMD, 0x20);
        }
        outb(MASTER_CMD, 0x20);
    }
}
