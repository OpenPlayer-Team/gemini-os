//! Kernel heap: global allocator backed by the [`FreeListHeap`] crate.
//!
//! The heap lives in the virtual range mapped by `kernel/src/paging.rs`.
//! Every allocator call runs with interrupts disabled on the single CPU, so
//! the IRQ handlers and the main loop can never re-enter the allocator.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr;

use gemini_alloc::{FreeListHeap, HeapStats};

use crate::sync::{SyncUnsafeCell, without_interrupts};

struct KernelAllocator {
    heap: SyncUnsafeCell<Option<FreeListHeap>>,
}

// SAFETY: single boot CPU. Every access to `heap` goes through
// `without_interrupts`, which makes each call a non-reentrant critical
// section. No IRQ handler allocates memory.
unsafe impl Sync for KernelAllocator {}

#[global_allocator]
static ALLOCATOR: KernelAllocator = KernelAllocator {
    heap: SyncUnsafeCell::new(None),
};

/// Initialise the global heap over `[base, base + size)`.
///
/// Must be called once during boot before the first allocation.
pub fn init(base: *mut u8, size: usize) -> bool {
    // SAFETY: called once with an exclusively owned, mapped heap region.
    let heap = unsafe { FreeListHeap::new(base, size) };
    let ok = heap.is_some();
    // SAFETY: boot CPU, interrupts still disabled, no allocation has run yet.
    unsafe {
        *ALLOCATOR.heap.get() = heap;
    }
    ok
}

/// Current heap usage counters (all zero before initialisation).
pub fn stats() -> HeapStats {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU.
        let slot = unsafe { &*ALLOCATOR.heap.get() };
        slot.as_ref().map_or(
            HeapStats {
                total_bytes: 0,
                free_bytes: 0,
                used_bytes: 0,
                live_allocations: 0,
            },
            FreeListHeap::stats,
        )
    })
}

/// Exercise the global allocator with `Vec` and `Box` and check that all
/// memory comes back. Returns the checksum (5050) on success.
pub fn selftest() -> Option<u64> {
    use alloc::boxed::Box;
    use alloc::vec::Vec;

    let mut values: Vec<u32> = Vec::new();
    for n in 1..=100u32 {
        values.push(core::hint::black_box(n));
    }
    let sum: u32 = values.iter().map(|&v| core::hint::black_box(v)).sum();
    if sum != 5050 || values.len() != 100 {
        return None;
    }

    let mut boxed = Box::new([0u8; 1024]);
    for (index, byte) in boxed.iter_mut().enumerate() {
        *byte = (index & 0xFF) as u8;
    }
    let box_ok = boxed
        .iter()
        .enumerate()
        .all(|(index, &byte)| byte == (index & 0xFF) as u8);
    drop(boxed);
    drop(values);

    let stats = stats();
    if !box_ok || stats.live_allocations != 0 || stats.used_bytes != 0 {
        return None;
    }
    Some(u64::from(core::hint::black_box(sum)))
}

// SAFETY: the global allocator returns valid blocks from the free-list heap
// and tolerates a null result as out-of-memory. Calls are serialised by
// `without_interrupts` on the single boot CPU.
unsafe impl GlobalAlloc for KernelAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        without_interrupts(|| {
            // SAFETY: interrupts disabled; exclusive access to the heap.
            let slot = unsafe { &mut *self.heap.get() };
            slot.as_mut().map_or(ptr::null_mut(), |heap| {
                heap.alloc(layout.size(), layout.align())
            })
        })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        without_interrupts(|| {
            // SAFETY: interrupts disabled; exclusive access to the heap.
            let slot = unsafe { &mut *self.heap.get() };
            if let Some(heap) = slot.as_mut() {
                let _ = heap.dealloc(ptr);
            }
        });
    }
}
