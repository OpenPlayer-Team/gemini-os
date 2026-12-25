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
use crate::{input, timer};

global_asm!(include_str!("../../../../arch/x86_64/isr.S"));

unsafe extern "C" {
    static isr_stub_table: [u64; 48];
    fn isr_reserved_stub();
    fn isr_syscall_stub();
    fn isr_yield_stub();
}

/// Saved integer registers and interrupt frame, in stack order.
///
/// The field order matches the pushes in `isr_common`: `r15` is at the lowest
/// address, followed by the other registers, the vector, the error code and
/// the frame pushed by the CPU. `rsp` and `ss` exist only when the CPU came
/// from Ring 3 (privilege change); for Ring 0 frames they are not valid.
#[repr(C)]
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
    pub rsp: u64,
    pub ss: u64,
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
        Self::with_attr(handler, ist, 0x8E)
    }

    /// Build a 64-bit interrupt gate with an explicit type/attribute byte
    /// (`0x8E` = present, DPL 0; `0xEE` = present, DPL 3).
    fn with_attr(handler: u64, ist: u8, type_attr: u8) -> Self {
        Self {
            offset_low: handler as u16,
            selector: KERNEL_CODE_SELECTOR,
            ist: ist & 0x7,
            type_attr,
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
    // Syscall gate (vector 128, DPL 3) and kernel yield (vector 129, DPL 0).
    idt[128] = IdtEntry::with_attr(isr_syscall_stub as *const () as usize as u64, 0, 0xEE);
    idt[129] = IdtEntry::new(isr_yield_stub as *const () as usize as u64, 0);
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
///
/// Returns the frame to resume: the same pointer, or the saved frame of
/// another task after a context switch (scheduler in `crate::proc`).
#[unsafe(no_mangle)]
pub extern "C" fn gemini_interrupt_dispatch(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    // SAFETY: `isr_common` passes a valid pointer to the frame on the current
    // kernel stack; interrupts are disabled in the interrupt gate.
    let vector = unsafe { (*frame).vector };
    match vector {
        // Breakpoint: trap that can resume after the `int3` instruction.
        3 => {
            BREAKPOINTS.fetch_add(1, Ordering::Relaxed);
            frame
        }
        32 => {
            timer::on_irq();
            pic::eoi(0);
            crate::proc::on_timer(frame)
        }
        33 => {
            input::on_irq();
            pic::eoi(1);
            frame
        }
        128 => crate::proc::on_syscall(frame),
        129 => crate::proc::on_yield(frame),
        34..=47 => {
            // Unexpected PIC IRQ: mask that line so it cannot storm.
            let irq = (vector - 32) as u8;
            pic::mask(irq);
            pic::eoi(irq);
            frame
        }
        _ => {
            // A fault raised in Ring 3 kills only the current process; a fault
            // in Ring 0 is fatal for the kernel.
            if unsafe { (*frame).cs & 3 } == 3 {
                crate::proc::on_user_exception(frame)
            } else {
                // SAFETY: frame is valid for the duration of the handler.
                fatal_exception(unsafe { &*frame })
            }
        }
    }
}

fn fatal_exception(frame: &InterruptFrame) -> ! {
    panic!(
        "CPU exception vector={} error=0x{:x} rip=0x{:x} cs=0x{:x} rflags=0x{:x}",
        frame.vector, frame.error_code, frame.rip, frame.cs, frame.rflags
    );
}
