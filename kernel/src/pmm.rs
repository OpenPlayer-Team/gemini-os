//! Kernel physical memory manager: a static bitmap fed by the Limine map.
//!
//! The bitmap covers up to 4 GiB of physical RAM (1,048,576 frames of 4 KiB).
//! All frames start as used; usable regions from the bootloader memory map
//! are released and the first MiB stays reserved. Non-usable regions
//! (kernel image, bootloader data, framebuffer, ACPI) stay marked as used
//! because they are never released.

use gemini_memory::pmm::{AllocatorStats, BitmapAllocator, PAGE_SIZE};
use gemini_memory::{MEMMAP_USABLE, MemoryAccumulator, MemoryRegion};

use crate::limine::MemmapResponse;
use crate::sync::{SyncUnsafeCell, without_interrupts};

/// Maximum number of 4 KiB frames managed: 4 GiB of physical memory.
const MAX_FRAMES: usize = 1 << 20;
const BITMAP_BYTES: usize = MAX_FRAMES / 8;

static BITMAP: SyncUnsafeCell<[u8; BITMAP_BYTES]> = SyncUnsafeCell::new([0; BITMAP_BYTES]);
static ALLOCATOR: SyncUnsafeCell<Option<BitmapAllocator<'static>>> = SyncUnsafeCell::new(None);

/// Initialise the PMM from the bootloader memory map.
///
/// Returns the allocator counters, or `None` when the map has no usable RAM.
pub fn init(map: &MemmapResponse) -> Option<AllocatorStats> {
    let mut summary = MemoryAccumulator::new();
    for index in 0..map.capped_entry_count() {
        if let Some(entry) = map.entry(index) {
            summary.add(MemoryRegion::new(
                entry.base,
                entry.length,
                u32::try_from(entry.kind).unwrap_or(u32::MAX),
            ));
        }
    }
    let summary = summary.summary();
    if summary.highest_usable_end == 0 {
        return None;
    }
    let frames = summary.highest_usable_end.saturating_add(PAGE_SIZE - 1) / PAGE_SIZE;
    let frame_count = usize::try_from(frames)
        .unwrap_or(MAX_FRAMES)
        .min(MAX_FRAMES);

    // SAFETY: boot CPU, interrupts disabled; the allocator exclusively owns
    // the static bitmap from this point on.
    let bitmap: &'static mut [u8] = unsafe { &mut *BITMAP.get() };
    let mut allocator = BitmapAllocator::new(bitmap, frame_count);
    for index in 0..map.capped_entry_count() {
        if let Some(entry) = map.entry(index) {
            if entry.kind == u64::from(MEMMAP_USABLE) {
                allocator.release_range(entry.base, entry.length);
            }
        }
    }
    // Keep the first MiB reserved: real-mode data, BIOS structures, null guard.
    allocator.reserve_range(0, 1024 * 1024);
    let stats = allocator.stats();

    // SAFETY: boot CPU; store the allocator for later single-CPU use.
    unsafe {
        *ALLOCATOR.get() = Some(allocator);
    }
    Some(stats)
}

/// Current frame counters (all zero before initialisation).
pub fn stats() -> AllocatorStats {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU; read-only access to the
        // allocator set up during boot.
        let slot = unsafe { &*ALLOCATOR.get() };
        slot.as_ref().map_or(
            AllocatorStats {
                frame_count: 0,
                free_frames: 0,
                used_frames: 0,
            },
            BitmapAllocator::stats,
        )
    })
}

/// Allocate one zeroed 4 KiB physical frame? Frames are NOT zeroed here;
/// callers that need zeroed memory (page tables) zero it through the HHDM.
pub fn alloc_frame() -> Option<u64> {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU; the allocator was set up
        // during boot before any caller runs.
        let slot = unsafe { &mut *ALLOCATOR.get() };
        slot.as_mut().and_then(BitmapAllocator::alloc_frame)
    })
}

/// Free a 4 KiB physical frame previously returned by [`alloc_frame`].
///
/// Returns `false` for misaligned addresses, frames outside the managed range
/// and frames that are already free.
pub fn free_frame(phys: u64) -> bool {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU; the allocator was set up
        // during boot before any caller runs.
        let slot = unsafe { &mut *ALLOCATOR.get() };
        slot.as_mut()
            .is_some_and(|allocator| allocator.free_frame(phys))
    })
}
