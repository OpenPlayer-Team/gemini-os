//! Global GemFS instance on the ATA disk (milestone 0.4).
//!
//! The filesystem stores no cache: every operation reads and writes blocks
//! through [`crate::disk::KernelDisk`] and flushes the drive cache after
//! modifications. Access happens only from the terminal main loop.

use gemini_fs::{FsError, GemFs};

use crate::disk::{self, KernelDisk};
use crate::sync::SyncUnsafeCell;

type KernelFs = GemFs<KernelDisk>;

static FS: SyncUnsafeCell<KernelFs> = SyncUnsafeCell::new(GemFs::new(KernelDisk));

/// Run `f` with the global filesystem.
///
/// Returns [`FsError::IoError`] when no disk was detected at boot.
pub fn with<R>(f: impl FnOnce(&mut KernelFs) -> Result<R, FsError>) -> Result<R, FsError> {
    if !disk::available() {
        return Err(FsError::IoError);
    }
    // SAFETY: single boot CPU; terminal commands run only from the main loop
    // and disk I/O inside GemFS runs with interrupts disabled.
    let fs = unsafe { &mut *FS.get() };
    f(fs)
}
