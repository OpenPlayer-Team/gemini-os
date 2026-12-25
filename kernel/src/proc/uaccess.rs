//! Validation of user pointers before the kernel touches user memory.

use crate::paging;
use crate::proc;

/// True when `[ptr, ptr + len)` is entirely mapped as user-accessible in the
/// current process address space. The kernel never dereferences a user pointer
/// without this check.
pub fn valid_current(ptr: u64, len: u64) -> bool {
    paging::user_range_mapped(proc::current_pml4(), ptr, len)
}

/// True when `[ptr, ptr + len)` is entirely mapped as user-writable in the
/// current process address space.
pub fn writable_current(ptr: u64, len: u64) -> bool {
    paging::user_range_writable(proc::current_pml4(), ptr, len)
}
