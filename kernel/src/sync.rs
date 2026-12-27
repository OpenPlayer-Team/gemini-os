//! Minimal synchronisation helpers for the single-CPU kernel.
//!
//! GEMINI-OS 0.2 runs on one CPU. Critical sections are protected by disabling
//! interrupts instead of spin locks, so they cannot deadlock or nest badly.

use core::cell::UnsafeCell;

/// A cell that is `Sync` by construction.
///
/// Access to a value inside this cell must stay on the boot CPU and must not
/// overlap with another access unless serialised by [`without_interrupts`].
pub struct SyncUnsafeCell<T> {
    value: UnsafeCell<T>,
}

// SAFETY: see the type-level contract; all kernel users are single-CPU.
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

/// True when the CPU has interrupts enabled (RFLAGS.IF).
pub fn interrupts_enabled() -> bool {
    let flags: u64;
    // SAFETY: reading RFLAGS has no side effects; push/pop are balanced.
    unsafe {
        core::arch::asm!("pushfq; pop {}", out(reg) flags, options(nomem));
    }
    flags & (1 << 9) != 0
}

/// Run `f` with interrupts disabled and restore the previous IF state.
///
/// This is the locking primitive used by the heap and the PMM on the single
/// boot CPU: while interrupts are off no IRQ handler can re-enter the section.
pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R {
    let enabled = interrupts_enabled();
    if enabled {
        // SAFETY: `cli` is valid in ring 0.
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
        }
    }
    let result = f();
    if enabled {
        // SAFETY: re-enable interrupts only if they were on before.
        unsafe {
            core::arch::asm!("sti", options(nomem, nostack, preserves_flags));
        }
    }
    result
}
