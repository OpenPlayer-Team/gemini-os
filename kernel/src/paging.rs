//! Page-table mapping for the kernel heap range.
//!
//! Limine leaves its own 4-level page tables active: CR3 points to a PML4
//! where the kernel lives in slot 511 and the HHDM starts in slot 256. The
//! PMM allocates frames and the page tables are edited through the HHDM.
//! Milestone 0.2 maps the heap in a dedicated, initially empty PML4 slot
//! (index 510, virtual base `0xffffff0000000000`) with 4 KiB pages.

use core::arch::asm;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

use gemini_memory::pmm::PAGE_SIZE;
use gemini_memory::table::{is_canonical, pd_index, pdpt_index, pml4_index, pt_index};

use crate::sync::without_interrupts;

/// Virtual base of the kernel heap range (PML4 index 510).
pub const HEAP_VIRT_BASE: u64 = 0xffff_ff00_0000_0000;
/// Virtual window used to map the Local APIC MMIO page (256 MiB above heap).
pub const APIC_VIRT_BASE: u64 = HEAP_VIRT_BASE + 0x1000_0000;

const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const FLAG_PRESENT: u64 = 1 << 0;
const FLAG_WRITABLE: u64 = 1 << 1;
const FLAG_PWT: u64 = 1 << 3;
const FLAG_PCD: u64 = 1 << 4;
const FLAG_HUGE: u64 = 1 << 7;
const FLAG_USER: u64 = 1 << 2;
const FLAG_NX: u64 = 1 << 63;

/// Higher-half direct map offset provided by Limine.
static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);

/// Reasons why a page mapping can fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapError {
    /// The HHDM offset is missing, so page tables are unreachable.
    NoHhdm,
    /// Virtual or physical address is not 4 KiB aligned.
    Misaligned,
    /// The target page already has a present entry.
    AlreadyMapped,
    /// A 2 MiB or 1 GiB huge page already covers the target range.
    HugePageConflict,
    /// The PMM has no free frame for a new page table.
    OutOfMemory,
}

/// Store the HHDM offset found at boot.
pub fn init(hhdm_offset: u64) {
    HHDM_OFFSET.store(hhdm_offset, Ordering::Relaxed);
}

/// HHDM offset, if Limine provided one.
pub fn hhdm() -> Option<u64> {
    let offset = HHDM_OFFSET.load(Ordering::Relaxed);
    if offset == 0 { None } else { Some(offset) }
}

/// Translate a physical address to its HHDM virtual alias.
pub fn phys_to_virt(phys: u64) -> Option<*mut u8> {
    let hhdm = hhdm()?;
    let addr = hhdm.checked_add(phys)?;
    if !is_canonical(addr) {
        return None;
    }
    Some(addr as *mut u8)
}

pub fn read_cr3() -> u64 {
    let value: u64;
    // SAFETY: reading CR3 is allowed in ring 0.
    unsafe {
        asm!("mov {}, cr3", out(reg) value, options(nomem, nostack, preserves_flags));
    }
    value & !0xFFF
}

fn invlpg(addr: u64) {
    // SAFETY: invlpg only discards the TLB entry for `addr`.
    unsafe {
        asm!("invlpg [{}]", in(reg) addr, options(nostack, preserves_flags));
    }
}

/// True when the PML4 entry covering `virt` is still empty.
pub fn is_slot_free(virt: u64) -> bool {
    if phys_to_virt(read_cr3()).is_none() {
        return false;
    }
    let Some(pml4) = phys_to_virt(read_cr3()) else {
        return false;
    };
    let entry = unsafe { *(pml4.cast::<u64>().add(pml4_index(virt))) };
    entry & FLAG_PRESENT == 0
}

/// Physical address of the active top-level page table.
pub fn current_pml4() -> u64 {
    read_cr3()
}

/// Reload CR3 (and flush the TLB) with a process PML4.
pub fn load_pml4(phys: u64) {
    // SAFETY: `phys` is a 4 KiB aligned physical page table in ring 0.
    unsafe {
        asm!("mov cr3, {}", in(reg) phys, options(nomem, nostack, preserves_flags));
    }
}

/// Enable the No-Execute bit (EFER.NXE) for all page tables.
pub fn enable_nx() {
    const EFER: u32 = 0xC000_0080;
    const NXE: u64 = 1 << 11;
    let lo: u32;
    let hi: u32;
    // SAFETY: EFER is a known MSR; reading/writing it is ring 0 only.
    unsafe {
        asm!("rdmsr", in("ecx") EFER, out("eax") lo, out("edx") hi, options(nomem));
    }
    let mut value = ((hi as u64) << 32) | lo as u64;
    if value & NXE == 0 {
        value |= NXE;
        // SAFETY: setting NXE is architecturally defined and does not change
        // the meaning of already-present pages (NX defaults to 0).
        unsafe {
            asm!(
                "wrmsr",
                in("ecx") EFER,
                in("eax") value as u32,
                in("edx") (value >> 32) as u32,
                options(nomem),
            );
        }
    }
}

/// Map a writable user page (U/S=1, NX unless executable).
pub fn map_user_page(pml4: u64, virt: u64, phys: u64, executable: bool) -> Result<(), MapError> {
    let flags = FLAG_PRESENT | FLAG_WRITABLE | FLAG_USER | if executable { 0 } else { FLAG_NX };
    map_page_in(pml4, virt, phys, flags)
}

/// Copy the supervisor half of the current PML4 into a new process PML4.
///
/// Entries 256..512 (HHDM, kernel, heap and MMIO windows) are copied with
/// U/S=0; the lower half stays empty for the process image and stack.
pub fn copy_kernel_slots(new_pml4: u64) -> Result<(), MapError> {
    let source = phys_to_virt(read_cr3()).ok_or(MapError::NoHhdm)?;
    let target = phys_to_virt(new_pml4).ok_or(MapError::NoHhdm)?;
    // SAFETY: both PML4s are 512-entry tables reachable through the HHDM and
    // the new table is owned exclusively by this caller.
    unsafe {
        for index in 256..512 {
            let entry = *source.cast::<u64>().add(index);
            *target.cast::<u64>().add(index) = entry & !FLAG_USER;
        }
    }
    Ok(())
}

/// Map `virt` to `phys` with a fresh 4 KiB writable page (write-back).
///
/// Intermediate page tables are allocated from the PMM and zeroed through the
/// HHDM when missing.
pub fn map_page(virt: u64, phys: u64) -> Result<(), MapError> {
    map_page_in(read_cr3(), virt, phys, FLAG_PRESENT | FLAG_WRITABLE)
}

/// Map an MMIO page (uncached, write-through + cache-disable).
pub fn map_mmio_page(virt: u64, phys: u64) -> Result<(), MapError> {
    map_page_in(
        read_cr3(),
        virt,
        phys,
        FLAG_PRESENT | FLAG_WRITABLE | FLAG_PWT | FLAG_PCD,
    )
}

fn map_page_in(pml4_phys: u64, virt: u64, phys: u64, flags: u64) -> Result<(), MapError> {
    if virt % PAGE_SIZE != 0 || phys % PAGE_SIZE != 0 {
        return Err(MapError::Misaligned);
    }
    if pml4_phys % PAGE_SIZE != 0 {
        return Err(MapError::Misaligned);
    }
    if hhdm().is_none() {
        return Err(MapError::NoHhdm);
    }
    let Some(pml4) = phys_to_virt(pml4_phys) else {
        return Err(MapError::NoHhdm);
    };
    let pml4 = pml4.cast::<u64>();
    // SAFETY: pml4 points to the active PML4 via the HHDM; each index is in
    // range and each next_table call validates the entry before use.
    unsafe {
        let user = flags & FLAG_USER != 0;
        let pdpt = next_table(pml4, pml4_index(virt), user)?;
        let pd = next_table(pdpt, pdpt_index(virt), user)?;
        let pt = next_table(pd, pd_index(virt), user)?;
        let slot = &mut *pt.add(pt_index(virt));
        if *slot & FLAG_PRESENT != 0 {
            return Err(MapError::AlreadyMapped);
        }
        *slot = phys | flags;
    }
    if pml4_phys == read_cr3() {
        invlpg(virt);
    }
    Ok(())
}

/// Return the next-level page table, allocating and zeroing it if needed.
///
/// # Safety
///
/// `table` must point to a valid 512-entry page table reachable through the
/// HHDM and `index` must be below 512. `user` must be true when the final
/// mapping is accessible from Ring 3: every level needs U/S=1.
unsafe fn next_table(table: *mut u64, index: usize, user: bool) -> Result<*mut u64, MapError> {
    if index >= 512 {
        return Err(MapError::Misaligned);
    }
    // SAFETY: caller guarantees `table` is a valid page table.
    let entry = unsafe { &mut *table.add(index) };
    if *entry & FLAG_PRESENT == 0 {
        let frame = crate::pmm::alloc_frame().ok_or(MapError::OutOfMemory)?;
        let Some(ptr) = phys_to_virt(frame) else {
            return Err(MapError::NoHhdm);
        };
        // SAFETY: the frame is 4 KiB and not used by anything else; zeroing
        // it clears every new page-table entry.
        unsafe {
            ptr::write_bytes(ptr, 0, PAGE_SIZE as usize);
        }
        *entry = frame | FLAG_PRESENT | FLAG_WRITABLE | if user { FLAG_USER } else { 0 };
    } else if *entry & FLAG_HUGE != 0 {
        return Err(MapError::HugePageConflict);
    }
    let next_phys = *entry & ADDR_MASK;
    phys_to_virt(next_phys)
        .map(|ptr| ptr.cast::<u64>())
        .ok_or(MapError::NoHhdm)
}

/// Self-test for a mapping: write through the virtual address, read the same
/// bytes through the physical HHDM alias and back.
pub fn verify_mapping(virt: u64, phys: u64) -> bool {
    let Some(alias) = phys_to_virt(phys) else {
        return false;
    };
    without_interrupts(|| {
        let via_virt = virt as *mut u64;
        // SAFETY: both addresses refer to the same freshly mapped 4 KiB frame.
        unsafe {
            ptr::write_volatile(via_virt, 0xDEAD_BEEF_CAFE_BABE);
            let through_phys = ptr::read_volatile(alias.cast::<u64>());
            ptr::write_volatile(alias.cast::<u64>(), 0x1122_3344_5566_7788);
            let through_virt = ptr::read_volatile(via_virt);
            through_phys == 0xDEAD_BEEF_CAFE_BABE && through_virt == 0x1122_3344_5566_7788
        }
    })
}
