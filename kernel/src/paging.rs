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
/// Exclusive upper bound of user virtual addresses (canonical low half).
pub const USER_ADDR_LIMIT: u64 = 0x0000_8000_0000_0000;

const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const FLAG_PRESENT: u64 = 1 << 0;
const FLAG_WRITABLE: u64 = 1 << 1;
const FLAG_USER: u64 = 1 << 2;
const FLAG_PWT: u64 = 1 << 3;
const FLAG_PCD: u64 = 1 << 4;
const FLAG_HUGE: u64 = 1 << 7;
const FLAG_NX: u64 = 1 << 63;
const MSR_EFER: u32 = 0xC000_0080;
const EFER_NXE: u64 = 1 << 11;

/// Higher-half direct map offset provided by Limine.
static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
/// Physical address of the kernel PML4 captured at boot.
static KERNEL_PML4: AtomicU64 = AtomicU64::new(0);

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

/// Store the HHDM offset found at boot and enable NX support.
pub fn init(hhdm_offset: u64) {
    HHDM_OFFSET.store(hhdm_offset, Ordering::Relaxed);
    KERNEL_PML4.store(read_cr3(), Ordering::Relaxed);
    enable_nxe();
}

/// Physical address of the kernel PML4 (boot address space).
pub fn kernel_cr3() -> u64 {
    KERNEL_PML4.load(Ordering::Relaxed)
}

/// Load a physical PML4 address into CR3 (flushes the TLB).
///
/// # Safety
///
/// `pml4_phys` must be a valid PML4 that maps the current kernel code, data
/// and stack.
pub unsafe fn write_cr3(pml4_phys: u64) {
    // SAFETY: caller guarantees a valid page table; CR3 ignores low 12 bits.
    unsafe {
        asm!("mov cr3, {}", in(reg) pml4_phys, options(nostack, preserves_flags));
    }
}

fn enable_nxe() {
    let lo: u32;
    let hi: u32;
    // SAFETY: EFER is a kernel MSR; NX is supported by every x86_64 CPU that
    // runs this kernel (page-table NX bit support is part of long mode).
    unsafe {
        asm!("rdmsr", in("ecx") MSR_EFER, out("eax") lo, out("edx") hi, options(nomem, nostack));
        let value = ((u64::from(hi) << 32) | u64::from(lo)) | EFER_NXE;
        asm!(
            "wrmsr",
            in("ecx") MSR_EFER,
            in("eax") value as u32,
            in("edx") (value >> 32) as u32,
            options(nomem, nostack)
        );
    }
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

fn read_cr3() -> u64 {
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

/// Map `virt` to `phys` with a fresh 4 KiB writable, non-executable page.
///
/// Intermediate page tables are allocated from the PMM and zeroed through the
/// HHDM when missing.
pub fn map_page(virt: u64, phys: u64) -> Result<(), MapError> {
    map_page_with_flags(virt, phys, FLAG_PRESENT | FLAG_WRITABLE | FLAG_NX)
}

/// Map an MMIO page (uncached, write-through + cache-disable, no execute).
pub fn map_mmio_page(virt: u64, phys: u64) -> Result<(), MapError> {
    map_page_with_flags(
        virt,
        phys,
        FLAG_PRESENT | FLAG_WRITABLE | FLAG_PWT | FLAG_PCD | FLAG_NX,
    )
}

fn map_page_with_flags(virt: u64, phys: u64, flags: u64) -> Result<(), MapError> {
    if virt % PAGE_SIZE != 0 || phys % PAGE_SIZE != 0 {
        return Err(MapError::Misaligned);
    }
    if hhdm().is_none() {
        return Err(MapError::NoHhdm);
    }
    let Some(pml4) = phys_to_virt(read_cr3()) else {
        return Err(MapError::NoHhdm);
    };
    let pml4 = pml4.cast::<u64>();
    // SAFETY: pml4 points to the active PML4 via the HHDM; each index is in
    // range and each next_table call validates the entry before use.
    unsafe {
        let pdpt = next_table(pml4, pml4_index(virt))?;
        let pd = next_table(pdpt, pdpt_index(virt))?;
        let pt = next_table(pd, pd_index(virt))?;
        let slot = &mut *pt.add(pt_index(virt));
        if *slot & FLAG_PRESENT != 0 {
            return Err(MapError::AlreadyMapped);
        }
        *slot = phys | flags;
    }
    invlpg(virt);
    Ok(())
}

/// Return the next-level page table, allocating and zeroing it if needed.
///
/// # Safety
///
/// `table` must point to a valid 512-entry page table reachable through the
/// HHDM and `index` must be below 512.
unsafe fn next_table(table: *mut u64, index: usize) -> Result<*mut u64, MapError> {
    // SAFETY: forwarded from `map_page_with_flags`, which guarantees a valid
    // table pointer and index.
    unsafe { next_table_flags(table, index, 0) }
}

/// Create a new user address space: a PML4 that shares the kernel slots
/// (indices 256..512) with the kernel PML4 and has empty user slots.
pub fn new_user_address_space() -> Result<u64, MapError> {
    let frame = crate::pmm::alloc_frame().ok_or(MapError::OutOfMemory)?;
    let Some(ptr) = phys_to_virt(frame) else {
        crate::pmm::free_frame(frame);
        return Err(MapError::NoHhdm);
    };
    let Some(kernel) = phys_to_virt(kernel_cr3()) else {
        crate::pmm::free_frame(frame);
        return Err(MapError::NoHhdm);
    };
    // SAFETY: both pointers are valid 4 KiB frames reachable through the HHDM.
    unsafe {
        ptr::write_bytes(ptr, 0, PAGE_SIZE as usize);
        let dst = ptr.cast::<u64>();
        let src = kernel.cast::<u64>();
        for index in 256..512 {
            *dst.add(index) = *src.add(index);
        }
    }
    Ok(frame)
}

/// Map one 4 KiB user page in the address space `pml4_phys`.
///
/// All intermediate entries and the leaf get the U/S bit. Pages are
/// non-executable unless `executable` is true; `writable` sets RW. The TLB is
/// flushed only when `pml4_phys` is the active address space.
pub fn map_user_page(
    pml4_phys: u64,
    virt: u64,
    phys: u64,
    writable: bool,
    executable: bool,
) -> Result<(), MapError> {
    if virt % PAGE_SIZE != 0 || phys % PAGE_SIZE != 0 {
        return Err(MapError::Misaligned);
    }
    if virt >= USER_ADDR_LIMIT {
        return Err(MapError::Misaligned);
    }
    let Some(pml4) = phys_to_virt(pml4_phys) else {
        return Err(MapError::NoHhdm);
    };
    let mut leaf_flags = FLAG_PRESENT | FLAG_USER;
    if writable {
        leaf_flags |= FLAG_WRITABLE;
    }
    if !executable {
        leaf_flags |= FLAG_NX;
    }
    // SAFETY: pml4 points to a valid PML4 frame; each table helper validates
    // the entry and allocates zeroed intermediate tables as needed.
    unsafe {
        let pdpt = next_table_flags(pml4.cast::<u64>(), pml4_index(virt), FLAG_USER)?;
        let pd = next_table_flags(pdpt, pdpt_index(virt), FLAG_USER)?;
        let pt = next_table_flags(pd, pd_index(virt), FLAG_USER)?;
        let slot = &mut *pt.add(pt_index(virt));
        if *slot & FLAG_PRESENT != 0 {
            return Err(MapError::AlreadyMapped);
        }
        *slot = phys | leaf_flags;
    }
    if pml4_phys == read_cr3() {
        invlpg(virt);
    }
    Ok(())
}

/// Free every user frame, page table and the PML4 of an address space created
/// by [`new_user_address_space`]. Kernel slots (indices 256..512) are shared
/// with the kernel PML4 and are never freed here.
pub fn destroy_user_address_space(pml4_phys: u64) {
    let Some(pml4) = phys_to_virt(pml4_phys) else {
        return;
    };
    // SAFETY: walks only user slots (0..256); every present entry was created
    // by `map_user_page`, which allocates 4 KiB page tables and leaf frames.
    unsafe {
        let pml4_ptr = pml4.cast::<u64>();
        for pml4_i in 0..256 {
            let pml4e = *pml4_ptr.add(pml4_i);
            if pml4e & FLAG_PRESENT == 0 || pml4e & FLAG_HUGE != 0 {
                continue;
            }
            let Some(pdpt) = phys_to_virt(pml4e & ADDR_MASK) else {
                continue;
            };
            let pdpt_ptr = pdpt.cast::<u64>();
            for pdpt_i in 0..512 {
                let pdpte = *pdpt_ptr.add(pdpt_i);
                if pdpte & FLAG_PRESENT == 0 || pdpte & FLAG_HUGE != 0 {
                    continue;
                }
                let Some(pd) = phys_to_virt(pdpte & ADDR_MASK) else {
                    continue;
                };
                let pd_ptr = pd.cast::<u64>();
                for pd_i in 0..512 {
                    let pde = *pd_ptr.add(pd_i);
                    if pde & FLAG_PRESENT == 0 || pde & FLAG_HUGE != 0 {
                        continue;
                    }
                    let Some(pt) = phys_to_virt(pde & ADDR_MASK) else {
                        continue;
                    };
                    let pt_ptr = pt.cast::<u64>();
                    for pt_i in 0..512 {
                        let pte = *pt_ptr.add(pt_i);
                        if pte & FLAG_PRESENT != 0 {
                            crate::pmm::free_frame(pte & ADDR_MASK);
                        }
                    }
                    crate::pmm::free_frame(pde & ADDR_MASK);
                }
                crate::pmm::free_frame(pdpte & ADDR_MASK);
            }
            crate::pmm::free_frame(pml4e & ADDR_MASK);
        }
    }
    crate::pmm::free_frame(pml4_phys);
}

/// True when every byte in `[ptr, ptr + len)` is mapped as user-accessible
/// (present + U/S at every level) in `pml4_phys`.
pub fn user_range_mapped(pml4_phys: u64, ptr: u64, len: u64) -> bool {
    user_range_checked(pml4_phys, ptr, len, 0)
}

/// True when every byte in `[ptr, ptr + len)` is mapped user-writable
/// (present + U/S at every level, writable at the leaf) in `pml4_phys`.
pub fn user_range_writable(pml4_phys: u64, ptr: u64, len: u64) -> bool {
    user_range_checked(pml4_phys, ptr, len, FLAG_WRITABLE)
}

fn user_range_checked(pml4_phys: u64, ptr: u64, len: u64, leaf_extra: u64) -> bool {
    if len == 0 {
        return true;
    }
    let Some(end) = ptr.checked_add(len) else {
        return false;
    };
    if ptr < PAGE_SIZE || end > USER_ADDR_LIMIT {
        return false;
    }
    let Some(pml4) = phys_to_virt(pml4_phys) else {
        return false;
    };
    let mut page = ptr & !(PAGE_SIZE - 1);
    let last = (end - 1) & !(PAGE_SIZE - 1);
    let need = FLAG_PRESENT | FLAG_USER;
    let leaf_need = need | leaf_extra;
    loop {
        // SAFETY: pml4 is a valid PML4 frame; every table pointer is derived
        // from present entries and checked against the HHDM mapping.
        unsafe {
            let pml4e = *pml4.cast::<u64>().add(pml4_index(page));
            if pml4e & need != need {
                return false;
            }
            let Some(pdpt) = phys_to_virt(pml4e & ADDR_MASK) else {
                return false;
            };
            let pdpte = *pdpt.cast::<u64>().add(pdpt_index(page));
            if pdpte & need != need || pdpte & FLAG_HUGE != 0 {
                return false;
            }
            let Some(pd) = phys_to_virt(pdpte & ADDR_MASK) else {
                return false;
            };
            let pde = *pd.cast::<u64>().add(pd_index(page));
            if pde & (need | FLAG_HUGE) != need {
                return false;
            }
            let Some(pt) = phys_to_virt(pde & ADDR_MASK) else {
                return false;
            };
            let pte = *pt.cast::<u64>().add(pt_index(page));
            if pte & leaf_need != leaf_need {
                return false;
            }
        }
        if page == last {
            break;
        }
        page += PAGE_SIZE;
    }
    true
}

/// Return the next-level page table, allocating and zeroing it if needed.
///
/// # Safety
///
/// `table` must point to a valid 512-entry page table reachable through the
/// HHDM and `index` must be below 512.
unsafe fn next_table_flags(
    table: *mut u64,
    index: usize,
    flags: u64,
) -> Result<*mut u64, MapError> {
    if index >= 512 {
        return Err(MapError::Misaligned);
    }
    // SAFETY: caller guarantees `table` is a valid page table.
    let entry = unsafe { &mut *table.add(index) };
    if *entry & FLAG_PRESENT == 0 {
        let frame = crate::pmm::alloc_frame().ok_or(MapError::OutOfMemory)?;
        let Some(ptr) = phys_to_virt(frame) else {
            crate::pmm::free_frame(frame);
            return Err(MapError::NoHhdm);
        };
        // SAFETY: the frame is 4 KiB and not used by anything else; zeroing
        // it clears every new page-table entry.
        unsafe {
            ptr::write_bytes(ptr, 0, PAGE_SIZE as usize);
        }
        *entry = frame | FLAG_PRESENT | FLAG_WRITABLE | flags;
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
