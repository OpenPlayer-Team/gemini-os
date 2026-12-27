//! Interrupt Descriptor Table, exception and IRQ dispatch.
//!
//! The assembly stubs live in `arch/x86_64/isr.S` and are embedded with
//! `global_asm!`. Vectors 0..31 are CPU exceptions, 32..47 are PIC IRQs and
//! every remaining vector points to a shared reserved stub. Interrupt gates
//! (`0x8E`) clear IF on entry, so handlers never nest on the single CPU.

use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use super::gdt::KERNEL_CODE_SELECTOR;
use super::pic;
use crate::sync::SyncUnsafeCell;
use crate::{input, proc, timer};

global_asm!(include_str!("../../../../arch/x86_64/isr.S"));

unsafe extern "C" {
    static isr_stub_table: [u64; 48];
    fn isr_reserved_stub();
    fn isr_syscall_stub();
}

/// Saved integer registers and interrupt frame, in stack order.
///
/// The field order matches the pushes in `isr_common`: `r15` is at the lowest
/// address, followed by the other registers, the vector, the error code and
/// the frame pushed by the CPU. `rsp`/`ss` are present only for interrupts
/// from Ring 3 and are ignored for Ring 0 frames.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct InterruptFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    /// User stack pointer (only valid when `cs & 3 == 3`).
    pub rsp: u64,
    /// User stack selector (only valid when `cs & 3 == 3`).
    pub ss: u64,
}

impl InterruptFrame {
    /// All-zero frame used to initialise idle/kernel contexts.
    pub const EMPTY: Self = Self {
        r15: 0,
        r14: 0,
        r13: 0,
        r12: 0,
        r11: 0,
        r10: 0,
        r9: 0,
        r8: 0,
        rbp: 0,
        rdi: 0,
        rsi: 0,
        rdx: 0,
        rcx: 0,
        rbx: 0,
        rax: 0,
        vector: 0,
        error_code: 0,
        rip: 0,
        cs: 0,
        rflags: 0,
        rsp: 0,
        ss: 0,
    };
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    _zero: u32,
}

impl IdtEntry {
    const EMPTY: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        type_attr: 0,
        offset_mid: 0,
        offset_high: 0,
        _zero: 0,
    };

    fn new(handler: u64, ist: u8) -> Self {
        Self::with_dpl(handler, ist, 0)
    }

    /// Interrupt gate reachable with `int` from Ring 3 (DPL 3).
    fn user(handler: u64) -> Self {
        Self::with_dpl(handler, 0, 3)
    }

    fn with_dpl(handler: u64, ist: u8, dpl: u8) -> Self {
        Self {
            offset_low: handler as u16,
            selector: KERNEL_CODE_SELECTOR,
            ist: ist & 0x7,
            type_attr: 0x8E | ((dpl & 3) << 5), // present, 64-bit interrupt gate
            offset_mid: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            _zero: 0,
        }
    }
}

#[repr(C, packed)]
struct IdtPointer {
    limit: u16,
    base: u64,
}

static IDT: SyncUnsafeCell<[IdtEntry; 256]> = SyncUnsafeCell::new([IdtEntry::EMPTY; 256]);
static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);

/// Build and load the IDT with gates for exceptions, PIC IRQs and reserved
/// vectors. Must run after `gdt::init`.
pub fn init() {
    let table = isr_reserved_stub as *const () as usize as u64;
    // SAFETY: single boot CPU, interrupts disabled; IDT is written once.
    let idt = unsafe { &mut *IDT.get() };
    for (vector, entry) in idt.iter_mut().enumerate() {
        if vector as u8 == gemini_abi::SYSCALL_VECTOR {
            // SAFETY: the assembly stub is defined in `isr.S`.
            *entry = IdtEntry::user(isr_syscall_stub as *const () as usize as u64);
            continue;
        }
        let handler = if vector < 48 {
            // SAFETY: the assembly table holds 48 entries (vectors 0..47).
            unsafe { isr_stub_table[vector] }
        } else {
            table
        };
        let ist = match vector {
            2 => 2, // NMI -> IST2
            8 => 1, // double fault -> IST1
            _ => 0,
        };
        *entry = IdtEntry::new(handler, ist);
    }
    let pointer = IdtPointer {
        limit: (size_of::<[IdtEntry; 256]>() - 1) as u16,
        base: idt.as_ptr() as u64,
    };
    // SAFETY: pointer references the static IDT loaded above.
    unsafe {
        asm!("lidt [{}]", in(reg) &pointer, options(readonly, nostack));
    }
}

/// Address of the static IDT used by [`init`].
pub fn base() -> u64 {
    IDT.get() as u64
}

/// Read IDTR back to prove the IDT is loaded.
pub fn loaded() -> (u64, u16) {
    let mut pointer = IdtPointer { limit: 0, base: 0 };
    // SAFETY: `sidt` writes 10 bytes into the local pointer.
    unsafe {
        asm!("sidt [{}]", in(reg) &mut pointer, options(nostack));
    }
    let limit = pointer.limit;
    let base = pointer.base;
    (base, limit)
}

/// Number of breakpoint exceptions (`#BP`) handled since boot.
pub fn breakpoints() -> u64 {
    BREAKPOINTS.load(Ordering::Relaxed)
}

/// Rust side of the common interrupt path called from `isr_common`.
#[unsafe(no_mangle)]
pub extern "C" fn gemini_interrupt_dispatch(frame: &mut InterruptFrame) {
    match frame.vector {
        // Breakpoint: trap that can resume after the `int3` instruction.
        3 => {
            BREAKPOINTS.fetch_add(1, Ordering::Relaxed);
        }
        32 => {
            timer::on_irq();
            proc::on_timer(frame);
            pic::eoi(0);
        }
        0x80 => proc::on_syscall(frame),
        33 => {
            input::on_irq();
            pic::eoi(1);
        }
        44 => {
            input::on_mouse_irq();
            pic::eoi(12);
        }
        34..=47 => {
            // Unexpected PIC IRQ: mask that line so it cannot storm.
            let irq = (frame.vector - 32) as u8;
            pic::mask(irq);
            pic::eoi(irq);
        }
        _ if frame.cs & 3 == 3 => proc::on_user_exception(frame),
        _ => fatal_exception(frame),
    }
}

fn fatal_exception(frame: &InterruptFrame) -> ! {
    panic!(
        "CPU exception vector={} error=0x{:x} rip=0x{:x} cs=0x{:x} rflags=0x{:x}",
        frame.vector, frame.error_code, frame.rip, frame.cs, frame.rflags
    );
}
