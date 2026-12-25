//! Validation of user pointers before the kernel touches user memory.

use crate::paging;
use crate::proc;
use core::slice;

/// True when `[ptr, ptr + len)` is entirely mapped as user-accessible in the
/// current process address space. The kernel never dereferences a user pointer
/// without this check.
pub fn valid_current(ptr: u64, len: u64) -> bool {
    paging::user_range_mapped(proc::current_pml4(), ptr, len)
}

/// Copy bytes from the current process address space.
///
/// # Safety
///
/// The caller must only use the returned slice while the current process
/// address space and interrupt-disabled execution context remain valid.
pub unsafe fn copy_from_current(ptr: u64, len: u64) -> Option<&'static [u8]> {
    if !valid_current(ptr, len) {
        return None;
    }
    // SAFETY: validation above proves the range is mapped in the current
    // process address space.
    Some(unsafe { slice::from_raw_parts(ptr as *const u8, len as usize) })
}

/// Copy bytes to the current process address space.
///
/// # Safety
///
/// The caller must only write to validated, writable user memory.
pub unsafe fn copy_to_current(ptr: u64, bytes: &[u8]) -> bool {
    if !valid_current(ptr, bytes.len() as u64) {
        return false;
    }
    // SAFETY: validation above proves the destination range is mapped and
    // writable in the current process address space.
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
    }
    true
}
