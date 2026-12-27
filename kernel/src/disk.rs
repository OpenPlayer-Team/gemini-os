//! Disk bring-up for the ATA PIO primary master (milestone 0.4).
//!
//! [`init`] probes the primary master once during boot and stores the drive in
//! static state. GemFS uses the disk through [`KernelDisk`]. Every block
//! access runs with interrupts disabled so PIT and keyboard IRQs cannot delay
//! the PIO polling loops; the ATA driver also disables IRQ14 and polls.

use core::fmt::Write as _;

use gemini_ata::{AtaDrive, AtaInfo};
use gemini_fs::{BLOCK_SIZE, BlockDevice, FsError};

use crate::bootlog::FixedString;
use crate::sync::{SyncUnsafeCell, without_interrupts};

struct DiskState {
    info: AtaInfo,
    drive: AtaDrive,
}

static DISK: SyncUnsafeCell<Option<DiskState>> = SyncUnsafeCell::new(None);

/// Probe the primary master ATA disk. Call once during boot.
///
/// Returns the drive facts when a usable ATA disk with LBA support answers,
/// otherwise `None` and no disk is registered.
pub fn init() -> Option<AtaInfo> {
    let mut drive = AtaDrive::new();
    let info = drive.probe()?;
    // SAFETY: called once during boot on the single CPU before IRQs are
    // unmasked; no other access to DISK exists yet.
    unsafe {
        *DISK.get() = Some(DiskState { info, drive });
    }
    Some(info)
}

/// True when a disk was detected at boot.
pub fn available() -> bool {
    // SAFETY: single boot CPU; reads state written once during boot.
    unsafe { (*DISK.get()).is_some() }
}

/// Facts of the detected disk, if any.
pub fn info() -> Option<AtaInfo> {
    // SAFETY: single boot CPU; reads state written once during boot.
    unsafe { (*DISK.get()).as_ref().map(|state| state.info) }
}

/// One-line disk summary for the `disk` terminal command.
pub fn summary() -> FixedString<128> {
    let mut line = FixedString::<128>::new();
    match info() {
        Some(info) => {
            let _ = write!(
                line,
                "ATA PIO primary master: {}, {} sectors ({} KiB)",
                info.model(),
                info.sectors,
                u64::from(info.sectors) / 2
            );
        }
        None => {
            let _ = write!(line, "No ATA disk detected on the primary master");
        }
    }
    line
}

/// GemFS block device backed by the detected ATA disk.
pub struct KernelDisk;

impl BlockDevice for KernelDisk {
    fn block_count(&mut self) -> u32 {
        // SAFETY: single boot CPU; reads state written once during boot.
        match unsafe { (*DISK.get()).as_ref() } {
            Some(state) => state.info.sectors,
            None => 0,
        }
    }

    fn read_block(&mut self, lba: u32, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        without_interrupts(|| {
            // SAFETY: single boot CPU; the state is written once at boot.
            let state = unsafe { (*DISK.get()).as_ref() }.ok_or(FsError::IoError)?;
            state
                .drive
                .read_sector(lba, out)
                .map_err(|_| FsError::IoError)
        })
    }

    fn write_block(&mut self, lba: u32, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        without_interrupts(|| {
            // SAFETY: single boot CPU; the state is written once at boot.
            let state = unsafe { (*DISK.get()).as_ref() }.ok_or(FsError::IoError)?;
            state
                .drive
                .write_sector(lba, data)
                .map_err(|_| FsError::IoError)
        })
    }

    fn flush(&mut self) -> Result<(), FsError> {
        without_interrupts(|| {
            // SAFETY: single boot CPU; the state is written once at boot.
            let state = unsafe { (*DISK.get()).as_ref() }.ok_or(FsError::IoError)?;
            state.drive.flush_cache().map_err(|_| FsError::IoError)
        })
    }
}
