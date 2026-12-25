//! Memory bring-up: PMM frames mapped into the heap range, then the heap.

use gemini_memory::pmm::PAGE_SIZE;

use crate::{heap, paging, pmm};

/// Number of 4 KiB pages mapped for the kernel heap.
pub const HEAP_PAGES: usize = 64;
/// Kernel heap size in bytes (256 KiB).
pub const HEAP_SIZE: usize = HEAP_PAGES * PAGE_SIZE as usize;

/// Facts collected by [`setup_heap`] for the boot log.
pub struct HeapReport {
    /// Virtual base of the heap mapping.
    pub base: u64,
    /// Number of 4 KiB pages mapped.
    pub pages: usize,
    /// Heap size in bytes.
    pub bytes: usize,
    /// Checksum returned by the allocator self-test.
    pub checksum: u64,
}

/// Allocate heap frames from the PMM, map them with own page tables, verify
/// the mapping and bring the global allocator online.
pub fn setup_heap() -> Result<HeapReport, &'static str> {
    if paging::hhdm().is_none() {
        return Err("HHDM offset missing");
    }
    if !paging::is_slot_free(paging::HEAP_VIRT_BASE) {
        return Err("heap virtual slot busy");
    }
    let mut frames = [0u64; HEAP_PAGES];
    for frame in frames.iter_mut() {
        *frame = pmm::alloc_frame().ok_or("out of physical frames")?;
    }
    for (index, &phys) in frames.iter().enumerate() {
        let virt = paging::HEAP_VIRT_BASE + index as u64 * PAGE_SIZE;
        paging::map_page(virt, phys).map_err(|_| "mapping failed")?;
    }
    let last_virt = paging::HEAP_VIRT_BASE + (HEAP_PAGES as u64 - 1) * PAGE_SIZE;
    if !paging::verify_mapping(paging::HEAP_VIRT_BASE, frames[0])
        || !paging::verify_mapping(last_virt, frames[HEAP_PAGES - 1])
    {
        return Err("mapping self-test failed");
    }
    if !heap::init(paging::HEAP_VIRT_BASE as usize as *mut u8, HEAP_SIZE) {
        return Err("heap init failed");
    }
    let checksum = heap::selftest().ok_or("heap self-test failed")?;
    Ok(HeapReport {
        base: paging::HEAP_VIRT_BASE,
        pages: HEAP_PAGES,
        bytes: HEAP_SIZE,
        checksum,
    })
}
