//! Minimal interior-mutability helper for kernel globals.

use core::cell::UnsafeCell;

/// A cell that is `Sync` by construction.
///
/// GEMINI-OS 0.1 runs on a single CPU with interrupts disabled. Access to a
/// value inside this cell must stay on that CPU and must not overlap with
/// another access.
pub struct SyncUnsafeCell<T> {
    value: UnsafeCell<T>,
}

// SAFETY: see the type-level contract; all kernel users are single-CPU and
// non-reentrant.
unsafe impl<T> Sync for SyncUnsafeCell<T> {}

impl<T> SyncUnsafeCell<T> {
    /// Wrap a value.
    pub const fn new(value: T) -> Self {
        Self {
            value: UnsafeCell::new(value),
        }
    }

    /// Get a mutable pointer to the wrapped value.
    pub fn get(&self) -> *mut T {
        self.value.get()
    }
}
