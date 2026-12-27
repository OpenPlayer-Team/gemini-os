//! Minimal Local APIC access: legacy PIC pass-through on LINT0.
//!
//! Firmware or the bootloader can leave the Local APIC enabled with LINT0
//! masked. In that state the 8259 PIC raises IRQ lines but the CPU never
//! receives them. When the APIC is enabled, milestone 0.2 unmasks LINT0 in
//! ExtINT delivery mode so PIC interrupts reach the CPU through the APIC
//! virtual wire. No APIC timer, IPI or I/O APIC programming is done here.

use core::arch::asm;
use core::ptr;

const MSR_APIC_BASE: u32 = 0x1B;
const APIC_BASE_ENABLE: u64 = 1 << 11;
const LVT_LINT0_OFFSET: u64 = 0x350;
const LVT_MASK_BIT: u32 = 1 << 16;
const DELIVERY_EXTINT: u32 = 0x700;

fn read_msr(msr: u32) -> (u32, u32) {
    let lo: u32;
    let hi: u32;
    // SAFETY: rdmsr from ring 0 with a constant MSR index.
    unsafe {
        asm!(
            "rdmsr",
            in("ecx") msr,
            out("eax") lo,
            out("edx") hi,
            options(nomem, nostack)
        );
    }
    (lo, hi)
}

/// Make 8259 PIC interrupts reach the CPU when the Local APIC is enabled.
///
/// Returns `Ok(0)` when the APIC is disabled (PIC INTR goes directly to the
/// CPU) or `Ok(value)` with the new LINT0 register value when LINT0 was
/// unmasked in ExtINT mode.
pub fn enable_pic_passthrough() -> Result<u32, &'static str> {
    let (lo, hi) = read_msr(MSR_APIC_BASE);
    let base_msr = (u64::from(hi) << 32) | u64::from(lo);
    if base_msr & APIC_BASE_ENABLE == 0 {
        return Ok(0);
    }
    let phys_base = base_msr & 0x000F_FFFF_FFFF_F000;
    // The HHDM does not necessarily cover MMIO holes, so map the APIC page
    // into the kernel's own virtual window with uncached page flags.
    crate::paging::map_mmio_page(crate::paging::APIC_VIRT_BASE, phys_base)
        .map_err(|_| "cannot map the APIC MMIO page")?;
    let regs = crate::paging::APIC_VIRT_BASE as usize as *mut u8;
    // SAFETY: the APIC register page is mapped above; LINT0 is a 32-bit
    // register at offset 0x350.
    let lint0 = unsafe { regs.add(LVT_LINT0_OFFSET as usize).cast::<u32>() };
    // SAFETY: volatile MMIO access to the LVT LINT0 register.
    let previous = unsafe { ptr::read_volatile(lint0) };
    let updated = (previous & !(LVT_MASK_BIT | DELIVERY_EXTINT)) | DELIVERY_EXTINT;
    // SAFETY: volatile MMIO write to the LVT LINT0 register.
    unsafe {
        ptr::write_volatile(lint0, updated);
    }
    // SAFETY: read back to confirm the register accepted the new value.
    let current = unsafe { ptr::read_volatile(lint0) };
    if current & LVT_MASK_BIT != 0 || current & 0x700 != DELIVERY_EXTINT {
        return Err("LINT0 did not accept ExtINT mode");
    }
    Ok(current)
}
