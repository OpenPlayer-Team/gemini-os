//! User-pointer validation for syscalls.
//!
//! No syscall may dereference a pointer supplied by Ring 3 without passing
//! through this module. Ranges come from the ELF loader, so an unmapped or
//! kernel address is rejected before any copy happens.

use gemini_abi::{USER_IMAGE_BASE, USER_STACK_TOP};

/// Address ranges that a given process is allowed to touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserRanges {
    pub image_start: u64,
    pub image_end: u64,
    pub stack_start: u64,
    pub stack_end: u64,
}

impl UserRanges {
    /// True when `len` bytes starting at `ptr` stay inside one allowed range.
    pub fn contains(&self, ptr: u64, len: usize) -> bool {
        if !(USER_IMAGE_BASE..USER_STACK_TOP).contains(&ptr) {
            return false;
        }
        let end = match ptr.checked_add(len as u64) {
            Some(end) => end,
            None => return false,
        };
        (ptr >= self.image_start && end <= self.image_end)
            || (ptr >= self.stack_start && end <= self.stack_end)
    }
}

/// Copy `len` bytes from a validated user pointer into a kernel buffer.
///
/// Returns `false` without touching memory when the range is invalid.
pub fn copy_from_user(ranges: &UserRanges, src: u64, len: usize, dst: &mut [u8]) -> bool {
    if len > dst.len() || !ranges.contains(src, len) {
        return false;
    }
    if len == 0 {
        return true;
    }
    // SAFETY: `contains` guarantees the whole range is mapped user memory in
    // the current process and `dst` is a kernel-owned slice of at least len.
    unsafe {
        core::ptr::copy_nonoverlapping(src as *const u8, dst.as_mut_ptr(), len);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGES: UserRanges = UserRanges {
        image_start: 0x40_0000,
        image_end: 0x41_0000,
        stack_start: 0x7e_0000,
        stack_end: 0x80_0000,
    };

    #[test]
    fn accepts_image_and_stack_ranges() {
        assert!(RANGES.contains(0x40_0ff0, 16));
        assert!(RANGES.contains(0x7f_0000, 4096));
    }

    #[test]
    fn rejects_kernel_and_cross_range_accesses() {
        assert!(!RANGES.contains(0xffff_8000_0000_0000, 1));
        assert!(!RANGES.contains(0x40_0ff0, 32));
        assert!(!RANGES.contains(0, 1));
        assert!(!RANGES.contains(u64::MAX, 2));
    }

    #[test]
    fn copy_is_bounded_by_destination() {
        let mut out = [0u8; 4];
        assert!(!copy_from_user(&RANGES, 0x40_0000, 5, &mut out));
    }
}
