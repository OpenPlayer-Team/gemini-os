//! Minimal physical page-frame allocator for the early kernel.
//!
//! It yields 4 KiB frames from Limine memory-map entries of type "usable".
//! The first MiB is excluded as a conservative low-memory reservation.
//! This allocator does not yet zero pages or manage allocated-frame ownership.

use core::ptr;

const PAGE_SIZE: u64 = 4096;
const LOW_MEMORY_LIMIT: u64 = 0x10_0000;

#[repr(C)]
pub struct MemoryMapEntry {
    pub base: u64,
    pub length: u64,
    pub kind: u64,
}

/// A monotonic iterator over usable physical page frames.
///
/// The caller must pass the entries pointer and count returned by Limine.
/// The backing memory-map response must remain valid while this allocator is used.
pub struct FrameAllocator {
    entries: *mut *mut MemoryMapEntry,
    count: usize,
    index: usize,
    next_frame: u64,
    region_end: u64,
}

impl FrameAllocator {
    pub const fn new(entries: *mut *mut MemoryMapEntry, count: usize) -> Self {
        Self {
            entries,
            count,
            index: 0,
            next_frame: 0,
            region_end: 0,
        }
    }

    /// Returns the next usable, 4 KiB-aligned physical frame.
    ///
    /// # Safety
    /// The entries pointer must refer to a valid Limine memory-map pointer array
    /// containing at least `count` elements, and each non-null element must
    /// point to a readable `MemoryMapEntry`.
    pub unsafe fn next_frame(&mut self) -> Option<u64> {
        loop {
            if self.next_frame < self.region_end {
                let frame = self.next_frame;
                self.next_frame = self.next_frame.checked_add(PAGE_SIZE)?;
                return Some(frame);
            }

            if self.index >= self.count || self.entries.is_null() {
                return None;
            }

            let entry_ptr = unsafe { ptr::read_volatile(self.entries.add(self.index)) };
            self.index += 1;
            if entry_ptr.is_null() {
                continue;
            }

            let entry = unsafe { ptr::read_volatile(entry_ptr) };
            if entry.kind != 0 {
                continue;
            }

            let start = entry.base.max(LOW_MEMORY_LIMIT);
            let end = entry.base.checked_add(entry.length)?;
            let aligned_start = start.checked_add(PAGE_SIZE - 1)? & !(PAGE_SIZE - 1);
            let aligned_end = end & !(PAGE_SIZE - 1);

            if aligned_start < aligned_end {
                self.next_frame = aligned_start;
                self.region_end = aligned_end;
            }
        }
    }
}

/// Converts a physical address into its HHDM virtual address.
pub fn physical_to_virtual(hhdm_offset: u64, physical: u64) -> Option<usize> {
    usize::try_from(hhdm_offset.checked_add(physical)?).ok()
}

/// Converts an HHDM virtual address into a physical address.
pub fn virtual_to_physical(hhdm_offset: u64, virtual_address: usize) -> Option<u64> {
    u64::try_from(virtual_address)
        .ok()?
        .checked_sub(hhdm_offset)
}
