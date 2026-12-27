//! Global Descriptor Table and Task State Segment for x86_64.
//!
//! Limine enters the kernel with interrupts disabled and its own descriptor
//! tables. Milestone 0.2 installs a GDT owned by GEMINI-OS (null, kernel code,
//! kernel data, 16-byte TSS descriptor) and a 64-bit TSS with two interrupt
//! stacks: IST1 for double fault and IST2 for NMI.

use core::arch::asm;
use core::mem::size_of;

use crate::sync::SyncUnsafeCell;

/// Kernel code selector (`0x08`).
pub const KERNEL_CODE_SELECTOR: u16 = 0x08;
/// TSS selector (`0x18`).
pub const TSS_SELECTOR: u16 = 0x18;
/// User code selector, RPL 0; Ring 3 code uses `0x2b` (`gemini_abi::USER_CS`).
#[allow(dead_code)]
pub const USER_CODE_SELECTOR: u16 = 0x28;
/// User data selector, RPL 0; Ring 3 data uses `0x33` (`gemini_abi::USER_DS`).
#[allow(dead_code)]
pub const USER_DATA_SELECTOR: u16 = 0x30;

const GDT_ENTRIES: usize = 7;
const TSS_SIZE: usize = 104;
const DOUBLE_FAULT_STACK_SIZE: usize = 16 * 1024;
const NMI_STACK_SIZE: usize = 8 * 1024;

/// 64-bit TSS stored as raw bytes because its fields are not naturally aligned.
#[repr(C, align(16))]
struct Tss {
    bytes: [u8; TSS_SIZE],
}

impl Tss {
    const fn new() -> Self {
        Self {
            bytes: [0; TSS_SIZE],
        }
    }

    /// Write `rsp0`, the stack used when Ring 3 enters an interrupt.
    fn set_rsp0(&mut self, stack_top: u64) {
        // SAFETY: bytes 4..12 are inside the TSS buffer.
        unsafe {
            core::ptr::write_unaligned(self.bytes.as_mut_ptr().add(4).cast::<u64>(), stack_top);
        }
    }

    /// Write the IST stack pointer `index` (0-based) at byte offset 36 + 8*i.
    fn set_ist(&mut self, index: usize, stack_top: u64) {
        debug_assert!(index < 7);
        let offset = 36 + index * 8;
        // SAFETY: `offset + 8 <= TSS_SIZE` for index < 7 and the buffer is
        // writable; write_unaligned handles the packed TSS layout.
        unsafe {
            core::ptr::write_unaligned(
                self.bytes.as_mut_ptr().add(offset).cast::<u64>(),
                stack_top,
            );
        }
    }

    fn set_iomap_base(&mut self, offset: u16) {
        // SAFETY: bytes 102..104 are inside the TSS buffer.
        unsafe {
            core::ptr::write_unaligned(self.bytes.as_mut_ptr().add(102).cast::<u16>(), offset);
        }
    }
}

#[repr(C, align(16))]
struct KernelStack([u8; DOUBLE_FAULT_STACK_SIZE]);

static DOUBLE_FAULT_STACK: SyncUnsafeCell<KernelStack> =
    SyncUnsafeCell::new(KernelStack([0; DOUBLE_FAULT_STACK_SIZE]));
static NMI_STACK: SyncUnsafeCell<[u8; NMI_STACK_SIZE]> = SyncUnsafeCell::new([0; NMI_STACK_SIZE]);

static TSS: SyncUnsafeCell<Tss> = SyncUnsafeCell::new(Tss::new());
static GDT: SyncUnsafeCell<[u64; GDT_ENTRIES]> = SyncUnsafeCell::new([0; GDT_ENTRIES]);

#[repr(C, packed)]
struct GdtPointer {
    limit: u16,
    base: u64,
}

/// Selectors observed after loading the new GDT and TSS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loaded {
    /// Current code segment selector (`cs`).
    pub cs: u16,
    /// Current task register selector (`tr`).
    pub tr: u16,
}

/// Build and load the GDT, then load the TSS into the task register.
///
/// Must be called once during boot with interrupts disabled.
pub fn init() {
    // SAFETY: single boot CPU, interrupts disabled; each static is touched
    // only here and exclusively for the duration of this call.
    unsafe {
        let tss = &mut *TSS.get();
        let df_base = DOUBLE_FAULT_STACK.get() as u64;
        let nmi_base = NMI_STACK.get() as u64;
        let df_top = (df_base + DOUBLE_FAULT_STACK_SIZE as u64) & !0xF;
        let nmi_top = (nmi_base + NMI_STACK_SIZE as u64) & !0xF;
        tss.set_ist(0, df_top); // IST1: #DF
        tss.set_ist(1, nmi_top); // IST2: NMI
        tss.set_iomap_base(TSS_SIZE as u16);

        let tss_base = TSS.get() as u64;
        let tss_limit = (TSS_SIZE - 1) as u64;
        let access: u64 = 0x89; // present, DPL 0, available 64-bit TSS
        let low = (tss_limit & 0xFFFF)
            | ((tss_base & 0xFF_FFFF) << 16)
            | (access << 40)
            | (((tss_limit >> 16) & 0xF) << 48)
            | (((tss_base >> 24) & 0xFF) << 56);
        let high = tss_base >> 32;

        let gdt = &mut *GDT.get();
        gdt[0] = 0; // null descriptor
        gdt[1] = 0x00AF_9A00_0000_FFFF; // kernel code, 64-bit (L=1, G=1)
        gdt[2] = 0x00CF_9200_0000_FFFF; // kernel data, flat (D/B=1, G=1)
        gdt[3] = low;
        gdt[4] = high;
        gdt[5] = 0x00AF_FA00_0000_FFFF; // user code, 64-bit, DPL 3
        gdt[6] = 0x00CF_F200_0000_FFFF; // user data, flat, DPL 3

        let pointer = GdtPointer {
            limit: (GDT_ENTRIES * size_of::<u64>() - 1) as u16,
            base: gdt.as_ptr() as u64,
        };
        asm!("lgdt [{}]", in(reg) &pointer, options(readonly, nostack, preserves_flags));
        // Reload CS with a far return, then reload the data segments.
        asm!(
            "push 0x08",
            "lea rax, [rip + 2f]",
            "push rax",
            ".byte 0x48, 0xCB", // REX.W + RETF: far return in 64-bit mode
            "2:",
            "mov ax, 0x10",
            "mov ds, ax",
            "mov es, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ss, ax",
            out("rax") _,
            options(nostack)
        );
        asm!("ltr ax", in("ax") TSS_SELECTOR, options(nostack));
    }
}

/// Point `TSS.rsp0` at the kernel stack of the currently running Ring 3
/// process. Called on every context switch; interrupts must be disabled.
pub fn set_rsp0(stack_top: u64) {
    // SAFETY: single CPU, interrupts disabled by callers; the TSS is only
    // modified here after `init` installed it.
    unsafe {
        (*TSS.get()).set_rsp0(stack_top & !0xF);
    }
}

/// Read back `cs` and `tr` to prove the new tables are active.
pub fn loaded() -> Loaded {
    let cs: u16;
    let tr: u16;
    // SAFETY: reading segment selectors is always allowed in ring 0.
    unsafe {
        asm!("mov ax, cs", out("ax") cs, options(nomem, nostack, preserves_flags));
        asm!("str ax", out("ax") tr, options(nomem, nostack, preserves_flags));
    }
    Loaded { cs, tr }
}
