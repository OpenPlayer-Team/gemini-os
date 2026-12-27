//! Free-list heap allocator for the GEMINI-OS kernel.
//!
//! The heap is a contiguous memory region split into blocks. Every block has
//! a [`BlockHeader`] (64 bytes) placed directly before the payload it serves.
//! Blocks are kept in an address-ordered doubly linked list. Free blocks are
//! split on allocation and coalesced with their neighbours on deallocation.
//!
//! The allocator itself performs no locking. The kernel serialises calls to
//! [`FreeListHeap`] (interrupts disabled on the single boot CPU) and exposes it
//! through `core::alloc::GlobalAlloc` in `kernel/src/heap.rs`.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::ptr::{self, null_mut};

/// Size of one block header in bytes.
pub const HEADER_SIZE: usize = 64;
/// Every block starts and ends on a 16-byte boundary.
const BLOCK_ALIGN: usize = 16;
/// Smallest payload a block can hold. Splits never create smaller blocks.
const MIN_PAYLOAD: usize = 16;
/// Magic value stored in every live block header.
const MAGIC: u64 = 0x4745_4D49_4E49_4845; // "GEMINIHE"

const _: () = assert!(core::mem::size_of::<BlockHeader>() == HEADER_SIZE);
const _: () = assert!(HEADER_SIZE % BLOCK_ALIGN == 0);
const _: () = assert!(MIN_PAYLOAD % BLOCK_ALIGN == 0);

#[repr(C)]
struct BlockHeader {
    /// Address of the first byte of the block (16-byte aligned).
    base: usize,
    /// Total block size in bytes, including header and alignment padding.
    size: usize,
    /// Next block in address order, or null for the last block.
    next: *mut BlockHeader,
    /// Previous block in address order, or null for the first block.
    prev: *mut BlockHeader,
    /// 1 when the block is free, 0 when it serves an allocation.
    free: usize,
    /// Magic marker used to validate headers on deallocation.
    magic: u64,
    _pad: [u64; 2],
}

/// Usage snapshot of a [`FreeListHeap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapStats {
    /// Total size of the heap region in bytes.
    pub total_bytes: usize,
    /// Bytes currently covered by free blocks (headers included).
    pub free_bytes: usize,
    /// Bytes currently covered by allocated blocks.
    pub used_bytes: usize,
    /// Number of live allocations.
    pub live_allocations: usize,
}

/// A first-fit free-list heap over a caller-provided memory region.
pub struct FreeListHeap {
    head: *mut BlockHeader,
    base: usize,
    size: usize,
    live_allocations: usize,
}

fn align_up_checked(value: usize, align: usize) -> Option<usize> {
    debug_assert!(align.is_power_of_two());
    let mask = align - 1;
    value.checked_add(mask).map(|rounded| rounded & !mask)
}

impl FreeListHeap {
    /// Initialise the heap over `[base, base + size)`.
    ///
    /// `base` must be 16-byte aligned and the region must be writable for
    /// `size` bytes. The size is rounded down to a 16-byte boundary.
    ///
    /// # Safety
    ///
    /// The caller must guarantee that the memory region stays mapped, writable
    /// and unused by anything else for the lifetime of the returned value.
    pub unsafe fn new(base: *mut u8, size: usize) -> Option<Self> {
        let base_addr = base as usize;
        if base.is_null() || base_addr % BLOCK_ALIGN != 0 {
            return None;
        }
        let size = size & !(BLOCK_ALIGN - 1);
        if size < HEADER_SIZE + MIN_PAYLOAD || base_addr.checked_add(size).is_none() {
            return None;
        }
        let head = base.cast::<BlockHeader>();
        // SAFETY: caller guarantees `base` is writable for `size` bytes and
        // `size` is large enough for one header.
        unsafe {
            ptr::write(
                head,
                BlockHeader {
                    base: base_addr,
                    size,
                    next: null_mut(),
                    prev: null_mut(),
                    free: 1,
                    magic: MAGIC,
                    _pad: [0, 0],
                },
            );
        }
        Some(Self {
            head,
            base: base_addr,
            size,
            live_allocations: 0,
        })
    }

    /// Allocate `size` bytes aligned to `align` (a power of two).
    ///
    /// Returns a null pointer when no free block is large enough or when
    /// `align` is not a power of two. A zero-sized request allocates one byte.
    pub fn alloc(&mut self, size: usize, align: usize) -> *mut u8 {
        if align == 0 || !align.is_power_of_two() {
            return null_mut();
        }
        let payload_size = size.max(1);
        let mut current = self.head;
        while !current.is_null() {
            // SAFETY: every list node is a block header inside the heap.
            let (is_free, next) = unsafe { ((*current).free == 1, (*current).next) };
            if is_free {
                // SAFETY: `current` is a valid free block header.
                let ptr = unsafe { self.allocate_in(current, payload_size, align) };
                if !ptr.is_null() {
                    return ptr;
                }
            }
            current = next;
        }
        null_mut()
    }

    /// # Safety
    ///
    /// `block_ptr` must point to a valid, free block header of this heap.
    unsafe fn allocate_in(
        &mut self,
        block_ptr: *mut BlockHeader,
        payload_size: usize,
        align: usize,
    ) -> *mut u8 {
        // SAFETY: caller guarantees a valid block header; fields are copied
        // out before any write because the header can move inside the block.
        let (base, size, old_next, old_prev) = unsafe {
            (
                (*block_ptr).base,
                (*block_ptr).size,
                (*block_ptr).next,
                (*block_ptr).prev,
            )
        };
        let Some(end) = base.checked_add(size) else {
            return null_mut();
        };
        let Some(payload) = align_up_checked(base + HEADER_SIZE, align) else {
            return null_mut();
        };
        let Some(payload_end) = payload.checked_add(payload_size) else {
            return null_mut();
        };
        if payload_end > end {
            return null_mut();
        }
        let header_addr = payload - HEADER_SIZE;
        let front_gap = header_addr - base;

        if front_gap >= HEADER_SIZE + MIN_PAYLOAD {
            // Keep the leading gap as a free block in place of the old one.
            let Some(alloc_min) = align_up_checked(HEADER_SIZE + payload_size, BLOCK_ALIGN) else {
                return null_mut();
            };
            if front_gap + alloc_min > size {
                return null_mut();
            }
            let (alloc_size, next_ptr) =
                if size - front_gap - alloc_min >= HEADER_SIZE + MIN_PAYLOAD {
                    let tail_addr = header_addr + alloc_min;
                    let tail_ptr = tail_addr as *mut BlockHeader;
                    // SAFETY: tail region lies inside the block and is large
                    // enough for one header plus MIN_PAYLOAD.
                    unsafe {
                        ptr::write(
                            tail_ptr,
                            BlockHeader {
                                base: tail_addr,
                                size: size - front_gap - alloc_min,
                                next: old_next,
                                prev: header_addr as *mut BlockHeader,
                                free: 1,
                                magic: MAGIC,
                                _pad: [0, 0],
                            },
                        );
                        if !old_next.is_null() {
                            (*old_next).prev = tail_ptr;
                        }
                    }
                    (alloc_min, tail_ptr)
                } else {
                    if !old_next.is_null() {
                        // SAFETY: `old_next` is a live block header.
                        unsafe {
                            (*old_next).prev = header_addr as *mut BlockHeader;
                        }
                    }
                    (size - front_gap, old_next)
                };
            // The old header stays in place as the leading free block.
            // SAFETY: block pointer is valid and not yet overwritten.
            unsafe {
                (*block_ptr).size = front_gap;
                (*block_ptr).next = header_addr as *mut BlockHeader;
                ptr::write(
                    header_addr as *mut BlockHeader,
                    BlockHeader {
                        base: header_addr,
                        size: alloc_size,
                        next: next_ptr,
                        prev: block_ptr,
                        free: 0,
                        magic: MAGIC,
                        _pad: [0, 0],
                    },
                );
            }
            self.live_allocations += 1;
            payload as *mut u8
        } else {
            // The header sits inside the block (alignment padding stays part
            // of the allocation).
            let Some(alloc_min) = align_up_checked(payload_end - base, BLOCK_ALIGN) else {
                return null_mut();
            };
            if alloc_min > size {
                return null_mut();
            }
            let (alloc_size, next_ptr) = if size - alloc_min >= HEADER_SIZE + MIN_PAYLOAD {
                let tail_addr = base + alloc_min;
                let tail_ptr = tail_addr as *mut BlockHeader;
                // SAFETY: tail region lies inside the block.
                unsafe {
                    ptr::write(
                        tail_ptr,
                        BlockHeader {
                            base: tail_addr,
                            size: size - alloc_min,
                            next: old_next,
                            prev: header_addr as *mut BlockHeader,
                            free: 1,
                            magic: MAGIC,
                            _pad: [0, 0],
                        },
                    );
                    if !old_next.is_null() {
                        (*old_next).prev = tail_ptr;
                    }
                }
                (alloc_min, tail_ptr)
            } else {
                if !old_next.is_null() {
                    // SAFETY: `old_next` is a live block header.
                    unsafe {
                        (*old_next).prev = header_addr as *mut BlockHeader;
                    }
                }
                (size, old_next)
            };
            let alloc_ptr = header_addr as *mut BlockHeader;
            if old_prev.is_null() {
                self.head = alloc_ptr;
            } else {
                // SAFETY: `old_prev` is a live block header.
                unsafe {
                    (*old_prev).next = alloc_ptr;
                }
            }
            // SAFETY: `alloc_ptr` lies inside the block and does not overlap
            // the tail header; all old fields were copied out above.
            unsafe {
                ptr::write(
                    alloc_ptr,
                    BlockHeader {
                        base,
                        size: alloc_size,
                        next: next_ptr,
                        prev: old_prev,
                        free: 0,
                        magic: MAGIC,
                        _pad: [0, 0],
                    },
                );
            }
            self.live_allocations += 1;
            payload as *mut u8
        }
    }

    /// Free a pointer returned by [`alloc`](FreeListHeap::alloc).
    ///
    /// Returns `true` when the block was freed. Invalid pointers, pointers
    /// outside the heap and double frees return `false` without touching the
    /// block list.
    pub fn dealloc(&mut self, ptr: *mut u8) -> bool {
        let addr = ptr as usize;
        if ptr.is_null()
            || addr % 8 != 0
            || addr < self.base + HEADER_SIZE
            || addr >= self.base + self.size
        {
            return false;
        }
        let header_addr = addr - HEADER_SIZE;
        if header_addr < self.base || header_addr + HEADER_SIZE > self.base + self.size {
            return false;
        }
        let header = header_addr as *mut BlockHeader;
        // SAFETY: header lies inside the heap and is 8-byte aligned.
        let (base, size, next, prev, free, magic) = unsafe {
            (
                (*header).base,
                (*header).size,
                (*header).next,
                (*header).prev,
                (*header).free,
                (*header).magic,
            )
        };
        if magic != MAGIC || free != 0 {
            return false;
        }
        let Some(end) = base.checked_add(size) else {
            return false;
        };
        if base < self.base
            || end > self.base + self.size
            || (base - self.base) % BLOCK_ALIGN != 0
            || size % BLOCK_ALIGN != 0
            || header_addr < base
            || header_addr + HEADER_SIZE > end
        {
            return false;
        }
        // SAFETY: the header is validated and inside the heap.
        unsafe {
            (*header).free = 1;
        }
        // Coalesce with the next block when it is free and adjacent.
        if !next.is_null() {
            // SAFETY: next is a block header linked from this block.
            let (next_base, next_size, next_next, next_free, next_magic) = unsafe {
                (
                    (*next).base,
                    (*next).size,
                    (*next).next,
                    (*next).free,
                    (*next).magic,
                )
            };
            if next_magic == MAGIC && next_free == 1 && next_base == end {
                // SAFETY: both headers are valid and inside the heap.
                unsafe {
                    (*header).size = size + next_size;
                    (*header).next = next_next;
                    if !next_next.is_null() {
                        (*next_next).prev = header;
                    }
                    (*next).magic = 0;
                    (*next).free = 0;
                }
            }
        }
        // Coalesce with the previous block when it is free and adjacent.
        if !prev.is_null() {
            // SAFETY: prev is a block header linked from this block.
            let (prev_base, prev_size, prev_free, prev_magic) =
                unsafe { ((*prev).base, (*prev).size, (*prev).free, (*prev).magic) };
            if prev_magic == MAGIC && prev_free == 1 && prev_base + prev_size == base {
                // SAFETY: both headers are valid and inside the heap.
                unsafe {
                    (*prev).size = prev_size + (*header).size;
                    (*prev).next = (*header).next;
                    if !(*header).next.is_null() {
                        (*(*header).next).prev = prev;
                    }
                    (*header).magic = 0;
                    (*header).free = 0;
                }
            }
        }
        self.live_allocations = self.live_allocations.saturating_sub(1);
        true
    }

    /// Collect usage counters by walking the block list.
    pub fn stats(&self) -> HeapStats {
        let mut free_bytes = 0usize;
        let mut current = self.head;
        while !current.is_null() {
            // SAFETY: list nodes are block headers inside the heap.
            let (block_size, is_free, next) =
                unsafe { ((*current).size, (*current).free == 1, (*current).next) };
            if is_free {
                free_bytes = free_bytes.saturating_add(block_size);
            }
            current = next;
        }
        HeapStats {
            total_bytes: self.size,
            free_bytes,
            used_bytes: self.size.saturating_sub(free_bytes),
            live_allocations: self.live_allocations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::boxed::Box;
    use std::vec::Vec;

    #[repr(align(16))]
    struct Arena([u8; 16 * 1024]);

    fn with_heap<R>(size: usize, f: impl FnOnce(&mut FreeListHeap) -> R) -> R {
        let mut arena = Box::new(Arena([0u8; 16 * 1024]));
        // SAFETY: arena is 16-byte aligned and exclusively borrowed here.
        let mut heap = unsafe { FreeListHeap::new(arena.0.as_mut_ptr(), size) }.expect("heap");
        f(&mut heap)
    }

    #[test]
    fn rejects_invalid_initialisation() {
        // SAFETY: the function only inspects the pointer value and alignment.
        assert!(unsafe { FreeListHeap::new(null_mut(), 4096) }.is_none());
        let mut unaligned = [0u8; 4096];
        // SAFETY: only the alignment check fails; memory is never written.
        assert!(
            unsafe { FreeListHeap::new(unaligned.as_mut_ptr().wrapping_add(1), 4096) }.is_none()
        );
        let mut arena = Box::new(Arena([0u8; 16 * 1024]));
        // SAFETY: valid aligned region, but too small for one header.
        assert!(unsafe { FreeListHeap::new(arena.0.as_mut_ptr(), 32) }.is_none());
    }

    #[test]
    fn allocates_writes_and_frees() {
        with_heap(4096, |heap| {
            assert_eq!(heap.stats().used_bytes, 0);
            let ptr = heap.alloc(100, 8);
            assert!(!ptr.is_null());
            assert_eq!(ptr as usize % 8, 0);
            // SAFETY: 100 bytes were allocated at `ptr`.
            unsafe {
                ptr::write_bytes(ptr, 0xA5, 100);
                assert_eq!(*ptr, 0xA5);
                assert_eq!(*ptr.add(99), 0xA5);
            }
            let stats = heap.stats();
            assert_eq!(stats.live_allocations, 1);
            assert!(stats.used_bytes >= HEADER_SIZE + 100);
            assert!(stats.free_bytes > 0);

            assert!(heap.dealloc(ptr));
            let stats = heap.stats();
            assert_eq!(stats.live_allocations, 0);
            assert_eq!(stats.used_bytes, 0);
            assert_eq!(stats.free_bytes, stats.total_bytes);
        });
    }

    #[test]
    fn respects_requested_alignment() {
        with_heap(8192, |heap| {
            let mut pointers = Vec::new();
            for (index, align) in [1usize, 2, 4, 8, 16, 32, 64, 128, 256, 512]
                .into_iter()
                .enumerate()
            {
                let ptr = heap.alloc(24 + index, align);
                assert!(!ptr.is_null(), "allocation with align {align}");
                assert_eq!(ptr as usize % align, 0, "align {align}");
                // SAFETY: allocated block holds 24 + index bytes.
                unsafe {
                    ptr::write_bytes(ptr, index as u8, 24 + index);
                    assert_eq!(*ptr.add(23 + index), index as u8);
                }
                pointers.push(ptr);
            }
            for ptr in pointers {
                assert!(heap.dealloc(ptr));
            }
            assert_eq!(heap.stats().used_bytes, 0);
            assert_eq!(heap.stats().live_allocations, 0);
        });
    }

    #[test]
    fn splits_blocks_and_reuses_freed_space() {
        with_heap(4096, |heap| {
            let a = heap.alloc(64, 8);
            let b = heap.alloc(64, 8);
            let c = heap.alloc(64, 8);
            assert!(!a.is_null() && !b.is_null() && !c.is_null());
            assert!(heap.dealloc(b));
            let b2 = heap.alloc(48, 8);
            assert_eq!(b2, b, "freed block should be reused first-fit");
            assert!(heap.dealloc(a));
            assert!(heap.dealloc(b2));
            assert!(heap.dealloc(c));
            assert_eq!(heap.stats().used_bytes, 0);
        });
    }

    #[test]
    fn coalesces_free_neighbours() {
        with_heap(4096, |heap| {
            let a = heap.alloc(512, 8);
            let b = heap.alloc(512, 8);
            let c = heap.alloc(512, 8);
            assert!(!a.is_null() && !b.is_null() && !c.is_null());
            assert!(heap.dealloc(a));
            assert!(heap.dealloc(b));
            assert!(heap.dealloc(c));
            assert_eq!(heap.stats().used_bytes, 0);

            // Only possible if the three blocks merged back into one.
            let big = heap.alloc(3500, 8);
            assert!(!big.is_null());
            assert!(heap.dealloc(big));
            assert_eq!(heap.stats().used_bytes, 0);

            // Freeing in reverse order must coalesce as well.
            let a = heap.alloc(400, 8);
            let b = heap.alloc(400, 8);
            assert!(heap.dealloc(b));
            assert!(heap.dealloc(a));
            let big = heap.alloc(3500, 8);
            assert!(!big.is_null());
            assert!(heap.dealloc(big));
        });
    }

    #[test]
    fn rejects_oversized_requests_and_recovers_from_exhaustion() {
        with_heap(1024, |heap| {
            assert!(heap.alloc(2048, 8).is_null());
            assert!(heap.alloc(64, 3).is_null()); // not a power of two
            let mut pointers = Vec::new();
            loop {
                let ptr = heap.alloc(64, 8);
                if ptr.is_null() {
                    break;
                }
                // SAFETY: 64 bytes allocated.
                unsafe { ptr::write_bytes(ptr, 0x5A, 64) };
                pointers.push(ptr);
            }
            assert!(pointers.len() >= 4);
            for ptr in pointers {
                assert!(heap.dealloc(ptr));
            }
            assert_eq!(heap.stats().used_bytes, 0);
            let ptr = heap.alloc(512, 8);
            assert!(!ptr.is_null());
            assert!(heap.dealloc(ptr));
        });
    }

    #[test]
    fn rejects_invalid_and_double_frees() {
        with_heap(2048, |heap| {
            let ptr = heap.alloc(128, 8);
            assert!(!ptr.is_null());
            // SAFETY: null is always invalid.
            assert!(!heap.dealloc(null_mut()));
            // SAFETY: pointer arithmetic outside the allocation never
            // dereferences memory; dealloc validates it first.
            assert!(!heap.dealloc(ptr.wrapping_add(1)));
            assert!(!heap.dealloc(ptr.wrapping_sub(4096)));
            assert!(heap.dealloc(ptr));
            assert!(!heap.dealloc(ptr));
            assert_eq!(heap.stats().live_allocations, 0);
            assert_eq!(heap.stats().used_bytes, 0);
        });
    }

    #[test]
    fn deterministic_stress_sequence() {
        with_heap(16 * 1024 - 512, |heap| {
            let mut slots: [Option<(usize, usize, usize, u8)>; 32] = [None; 32];
            let mut state = 0x1234_5678_9ABC_DEF0u64;
            let mut next_random = || {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 33) as usize
            };
            for round in 0..2000u32 {
                let slot = next_random() % slots.len();
                if let Some((ptr, size, _align, tag)) = slots[slot].take() {
                    // Verify the payload pattern before freeing it.
                    // SAFETY: slot holds a live allocation of `size` bytes.
                    unsafe {
                        let bytes = core::slice::from_raw_parts(ptr as *const u8, size);
                        assert!(bytes.iter().all(|&b| b == tag), "corrupted block");
                    }
                    assert!(heap.dealloc(ptr as *mut u8));
                } else {
                    let align = [8usize, 16, 32, 64][next_random() % 4];
                    let size = 1 + next_random() % 300;
                    let ptr = heap.alloc(size, align);
                    if ptr.is_null() {
                        continue;
                    }
                    assert_eq!(ptr as usize % align, 0);
                    let tag = (round & 0xFF) as u8;
                    // SAFETY: `size` bytes were allocated at `ptr`.
                    unsafe { ptr::write_bytes(ptr, tag, size) };
                    slots[slot] = Some((ptr as usize, size, align, tag));
                }
            }
            for (ptr, size, _align, tag) in slots.into_iter().flatten() {
                // SAFETY: live allocation from the loop above.
                unsafe {
                    let bytes = core::slice::from_raw_parts(ptr as *const u8, size);
                    assert!(bytes.iter().all(|&b| b == tag));
                }
                assert!(heap.dealloc(ptr as *mut u8));
            }
            let stats = heap.stats();
            assert_eq!(stats.live_allocations, 0);
            assert_eq!(stats.used_bytes, 0);
            assert_eq!(stats.free_bytes, stats.total_bytes);
        });
    }
}
