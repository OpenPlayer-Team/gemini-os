//! Physical frame allocator based on a bitmap.
//!
//! The logic is pure (no I/O, no unsafe) so it runs in the kernel and in host
//! tests. The kernel owns the bitmap storage and feeds the bootloader memory
//! map into [`BitmapAllocator`]. A set bit means "frame in use", a clear bit
//! means "frame free".

/// Size of one physical frame managed by the allocator.
pub const PAGE_SIZE: u64 = 4096;

/// Round `value` down to a multiple of `align` (a power of two).
pub fn align_down(value: u64, align: u64) -> u64 {
    if align == 0 || !align.is_power_of_two() {
        return value;
    }
    value & !(align - 1)
}

/// Round `value` up to a multiple of `align` (a power of two), saturating.
pub fn align_up(value: u64, align: u64) -> u64 {
    if align == 0 || !align.is_power_of_two() {
        return value;
    }
    let mask = align - 1;
    match value.checked_add(mask) {
        Some(rounded) => rounded & !mask,
        None => !mask,
    }
}

/// Page-aligned frame range inside `[base, base + length)`.
///
/// Returns `(first_frame, frame_count)`. Partial pages at both edges are
/// excluded. Empty or overflowing ranges return `(0, 0)`.
pub fn frame_range(base: u64, length: u64) -> (u64, u64) {
    if length == 0 {
        return (0, 0);
    }
    let Some(end) = base.checked_add(length) else {
        return (0, 0);
    };
    let start = align_up(base, PAGE_SIZE);
    let aligned_end = align_down(end, PAGE_SIZE);
    if aligned_end <= start {
        return (0, 0);
    }
    (start / PAGE_SIZE, (aligned_end - start) / PAGE_SIZE)
}

/// Usage counters of a [`BitmapAllocator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllocatorStats {
    /// Number of frames represented by the allocator.
    pub frame_count: usize,
    /// Number of frames currently free.
    pub free_frames: usize,
    /// Number of frames currently in use.
    pub used_frames: usize,
}

/// Bitmap physical frame allocator over a caller-provided bitmap slice.
///
/// The allocator starts with every frame marked as used. The caller releases
/// the usable ranges reported by the bootloader with [`release_range`] and
/// reserves anything that must stay untouched (for example the first MiB).
///
/// [`release_range`]: BitmapAllocator::release_range
pub struct BitmapAllocator<'a> {
    bitmap: &'a mut [u8],
    frame_count: usize,
    next_hint: usize,
    free_frames: usize,
}

impl<'a> BitmapAllocator<'a> {
    /// Create an allocator that treats every frame as used.
    ///
    /// `frame_count` is capped to the number of bits in `bitmap`; any extra
    /// bits are kept set (used) and are never handed out.
    pub fn new(bitmap: &'a mut [u8], frame_count: usize) -> Self {
        let frame_count = frame_count.min(bitmap.len() * 8);
        for byte in bitmap.iter_mut() {
            *byte = 0xFF;
        }
        Self {
            bitmap,
            frame_count,
            next_hint: 0,
            free_frames: 0,
        }
    }

    /// Number of frames represented by the allocator.
    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    /// Number of free frames.
    pub fn free_frames(&self) -> usize {
        self.free_frames
    }

    /// Return a snapshot of the usage counters.
    pub fn stats(&self) -> AllocatorStats {
        AllocatorStats {
            frame_count: self.frame_count,
            free_frames: self.free_frames,
            used_frames: self.frame_count - self.free_frames,
        }
    }

    /// True when `frame` is marked as used. Frames outside the managed range
    /// count as used so a corrupt index can never be allocated or freed.
    pub fn is_used(&self, frame: usize) -> bool {
        if frame >= self.frame_count {
            return true;
        }
        self.bitmap[frame / 8] & (1 << (frame % 8)) != 0
    }

    /// Release the page-aligned frames fully inside `[base, base + length)`.
    ///
    /// Returns how many frames changed from used to free.
    pub fn release_range(&mut self, base: u64, length: u64) -> u64 {
        let (first, count) = frame_range(base, length);
        let end = first.saturating_add(count).min(self.frame_count as u64);
        let mut released = 0u64;
        let mut frame = first;
        while frame < end {
            let index = frame as usize;
            let mask = 1u8 << (index % 8);
            let byte = &mut self.bitmap[index / 8];
            if *byte & mask != 0 {
                *byte &= !mask;
                self.free_frames += 1;
                released += 1;
            }
            frame += 1;
        }
        released
    }

    /// Reserve the page-aligned frames fully inside `[base, base + length)`.
    ///
    /// Returns how many frames changed from free to used.
    pub fn reserve_range(&mut self, base: u64, length: u64) -> u64 {
        let (first, count) = frame_range(base, length);
        let end = first.saturating_add(count).min(self.frame_count as u64);
        let mut reserved = 0u64;
        let mut frame = first;
        while frame < end {
            let index = frame as usize;
            let mask = 1u8 << (index % 8);
            let byte = &mut self.bitmap[index / 8];
            if *byte & mask == 0 {
                *byte |= mask;
                self.free_frames -= 1;
                reserved += 1;
            }
            frame += 1;
        }
        reserved
    }

    /// Allocate one 4 KiB frame and return its physical base address.
    ///
    /// The search starts at the last hint and wraps around once, so freed
    /// frames are reused.
    pub fn alloc_frame(&mut self) -> Option<u64> {
        if self.free_frames == 0 || self.frame_count == 0 {
            return None;
        }
        let hint = if self.next_hint < self.frame_count {
            self.next_hint
        } else {
            0
        };
        let frame = self
            .find_free(hint, self.frame_count)
            .or_else(|| self.find_free(0, hint))?;
        self.bitmap[frame / 8] |= 1u8 << (frame % 8);
        self.free_frames -= 1;
        self.next_hint = if frame + 1 < self.frame_count {
            frame + 1
        } else {
            0
        };
        Some(frame as u64 * PAGE_SIZE)
    }

    fn find_free(&self, start: usize, end: usize) -> Option<usize> {
        let mut frame = start;
        while frame < end {
            // Skip whole bytes that only contain used frames.
            if frame % 8 == 0 && frame + 8 <= end && self.bitmap[frame / 8] == 0xFF {
                frame += 8;
                continue;
            }
            if !self.is_used(frame) {
                return Some(frame);
            }
            frame += 1;
        }
        None
    }

    /// Free the frame starting at physical address `base`.
    ///
    /// Returns `false` for misaligned addresses, frames outside the managed
    /// range and frames that are already free.
    pub fn free_frame(&mut self, base: u64) -> bool {
        if base % PAGE_SIZE != 0 {
            return false;
        }
        let Ok(frame) = usize::try_from(base / PAGE_SIZE) else {
            return false;
        };
        if frame >= self.frame_count || !self.is_used(frame) {
            return false;
        }
        self.bitmap[frame / 8] &= !(1u8 << (frame % 8));
        self.free_frames += 1;
        if frame < self.next_hint {
            self.next_hint = frame;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_and_frame_range_helpers() {
        assert_eq!(align_up(0x1001, PAGE_SIZE), 0x2000);
        assert_eq!(align_down(0x1FFF, PAGE_SIZE), 0x1000);
        assert_eq!(align_up(0x1000, PAGE_SIZE), 0x1000);
        assert_eq!(align_up(123, 0), 123);
        assert_eq!(align_up(u64::MAX, PAGE_SIZE), !(PAGE_SIZE - 1));

        assert_eq!(frame_range(0x1000, 3 * PAGE_SIZE), (1, 3));
        // Partial pages at both ends are excluded.
        assert_eq!(frame_range(0x1800, 0x2800), (2, 2));
        assert_eq!(frame_range(0x1FFF, 2), (0, 0));
        assert_eq!(frame_range(0, 0), (0, 0));
        assert_eq!(frame_range(u64::MAX - 16, 64), (0, 0));
    }

    #[test]
    fn starts_fully_used_and_releases_ranges() {
        let mut bitmap = [0u8; 4];
        let mut allocator = BitmapAllocator::new(&mut bitmap, 16);
        assert_eq!(
            allocator.stats(),
            AllocatorStats {
                frame_count: 16,
                free_frames: 0,
                used_frames: 16
            }
        );
        assert!(allocator.alloc_frame().is_none());

        assert_eq!(allocator.release_range(0, 8 * PAGE_SIZE), 8);
        assert_eq!(allocator.release_range(0, 8 * PAGE_SIZE), 0);
        assert_eq!(allocator.free_frames(), 8);
        assert!(!allocator.is_used(7));
        assert!(allocator.is_used(8));
        assert!(allocator.is_used(100));
    }

    #[test]
    fn allocates_in_order_and_reuses_freed_frames() {
        let mut bitmap = [0u8; 4];
        let mut allocator = BitmapAllocator::new(&mut bitmap, 8);
        allocator.release_range(0, 4 * PAGE_SIZE);

        assert_eq!(allocator.alloc_frame(), Some(0));
        assert_eq!(allocator.alloc_frame(), Some(0x1000));
        assert_eq!(allocator.alloc_frame(), Some(0x2000));
        assert_eq!(allocator.alloc_frame(), Some(0x3000));
        assert_eq!(allocator.alloc_frame(), None);

        assert!(allocator.free_frame(0x1000));
        assert_eq!(allocator.free_frames(), 1);
        assert_eq!(allocator.alloc_frame(), Some(0x1000));

        // Freeing the frame just before the hint pulls the hint back.
        assert!(allocator.free_frame(0x2000));
        assert_eq!(allocator.free_frames(), 1);
        assert_eq!(allocator.alloc_frame(), Some(0x2000));
    }

    #[test]
    fn rejects_bad_frees_and_double_frees() {
        let mut bitmap = [0u8; 4];
        let mut allocator = BitmapAllocator::new(&mut bitmap, 8);
        allocator.release_range(0, 2 * PAGE_SIZE);

        assert!(!allocator.free_frame(0xA000)); // never allocated
        assert!(allocator.alloc_frame() == Some(0));
        assert!(!allocator.free_frame(1)); // misaligned
        assert!(!allocator.free_frame(0x100000)); // out of range
        assert!(allocator.free_frame(0));
        assert!(!allocator.free_frame(0)); // double free
        assert_eq!(allocator.free_frames(), 2);
    }

    #[test]
    fn reserve_range_marks_frames_used() {
        let mut bitmap = [0u8; 4];
        let mut allocator = BitmapAllocator::new(&mut bitmap, 16);
        allocator.release_range(0, 16 * PAGE_SIZE);

        assert_eq!(allocator.reserve_range(0, PAGE_SIZE), 1);
        assert_eq!(allocator.reserve_range(0, PAGE_SIZE), 0);
        assert_eq!(allocator.reserve_range(0, 100 * PAGE_SIZE), 15);
        assert_eq!(allocator.free_frames(), 0);
        assert!(allocator.alloc_frame().is_none());
    }

    #[test]
    fn caps_frame_count_to_bitmap_capacity() {
        let mut bitmap = [0u8; 1];
        let mut allocator = BitmapAllocator::new(&mut bitmap, 100);
        assert_eq!(allocator.frame_count(), 8);
        allocator.release_range(0, 1000 * PAGE_SIZE);
        assert_eq!(allocator.free_frames(), 8);
        assert_eq!(allocator.alloc_frame(), Some(0));
        assert!(allocator.is_used(8));
        assert!(!allocator.free_frame(8 * PAGE_SIZE));
    }

    #[test]
    fn hostile_ranges_do_not_panic() {
        let mut bitmap = [0u8; 2];
        let mut allocator = BitmapAllocator::new(&mut bitmap, 16);
        assert_eq!(allocator.release_range(u64::MAX - 1, u64::MAX), 0);
        assert_eq!(allocator.reserve_range(u64::MAX - 1, u64::MAX), 0);
        assert_eq!(allocator.free_frames(), 0);
    }
}
