//! x86_64 port layer: GDT/TSS, IDT, PIC and port I/O.

pub mod apic;
pub mod gdt;
pub mod idt;
pub mod pic;
pub mod port;

/// Selector of the kernel code segment.
pub const KERNEL_CS: u16 = gdt::KERNEL_CODE_SELECTOR;
