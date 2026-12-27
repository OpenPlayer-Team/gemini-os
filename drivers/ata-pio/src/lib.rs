//! ATA PIO driver for the primary master disk on x86_64 PCs.
//!
//! The driver uses programmed I/O on the legacy primary ATA bus (`0x1F0`),
//! LBA28 addressing and 512-byte sectors. It targets one disk: the primary
//! master. `IDENTIFY` parsing and taskfile register helpers are pure and
//! unit-tested on the host; the port I/O functions are used only in the kernel.
//!
//! Limits: one sector per command, no DMA, no interrupts (IRQ14 is not used),
//! no ATAPI/CD-ROM, no LBA48 (disks up to 128 GiB are addressable, but the
//! GemFS layer caps itself far below that).

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::arch::asm;

/// Size of one ATA sector in bytes.
pub const SECTOR_SIZE: usize = 512;
/// Highest sector addressable with LBA28.
pub const MAX_LBA28: u32 = 0x0FFF_FFFF;

/// Primary bus data register.
pub const DATA_PORT: u16 = 0x1F0;
/// Primary bus error/features register.
pub const ERROR_PORT: u16 = 0x1F1;
/// Primary bus sector count register.
pub const SECTOR_COUNT_PORT: u16 = 0x1F2;
/// Primary bus LBA low register.
pub const LBA_LOW_PORT: u16 = 0x1F3;
/// Primary bus LBA mid register.
pub const LBA_MID_PORT: u16 = 0x1F4;
/// Primary bus LBA high register.
pub const LBA_HIGH_PORT: u16 = 0x1F5;
/// Primary bus drive/head select register.
pub const DRIVE_SELECT_PORT: u16 = 0x1F6;
/// Primary bus status/command register.
pub const STATUS_COMMAND_PORT: u16 = 0x1F7;
/// Primary bus alternate status/control register (does not clear IRQ).
pub const ALT_STATUS_PORT: u16 = 0x3F6;

const STATUS_ERR: u8 = 0x01;
const STATUS_DRQ: u8 = 0x08;
const STATUS_DF: u8 = 0x20;
const STATUS_BSY: u8 = 0x80;
const CMD_READ_SECTORS: u8 = 0x20;
const CMD_WRITE_SECTORS: u8 = 0x30;
const CMD_FLUSH_CACHE: u8 = 0xE7;
const CMD_IDENTIFY: u8 = 0xEC;
/// Upper bound of status polls before a command is declared timed out.
const POLL_LIMIT: u32 = 20_000_000;

/// Errors reported by the ATA driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtaError {
    /// No usable ATA drive answered.
    NoDevice,
    /// The drive did not clear BSY or set DRQ in time.
    Timeout,
    /// The drive reported ERR or DF in its status register.
    DeviceFault,
    /// The request is outside the device or LBA28 range.
    Unsupported,
}

/// Facts read from the `IDENTIFY` response.
#[derive(Debug, Clone, Copy)]
pub struct AtaInfo {
    model: [u8; 40],
    model_len: usize,
    /// Total number of 28-bit LBA sectors reported in words 60-61.
    pub sectors: u32,
    /// Word 49 bit 9: the drive supports LBA.
    pub lba_supported: bool,
}

impl AtaInfo {
    /// Model string reported by the drive (ASCII, trimmed).
    pub fn model(&self) -> &str {
        core::str::from_utf8(&self.model[..self.model_len]).unwrap_or("ATA disk")
    }
}

/// Taskfile values for one LBA28 sector access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lba28Regs {
    /// Value for the drive/head select register (master, LBA mode).
    pub drive: u8,
    /// Bits 0-7 of the sector address.
    pub lba_low: u8,
    /// Bits 8-15 of the sector address.
    pub lba_mid: u8,
    /// Bits 16-23 of the sector address.
    pub lba_high: u8,
}

/// Compute the taskfile values for an LBA28 access, or `None` when the
/// address does not fit in 28 bits.
pub fn lba28_registers(lba: u32) -> Option<Lba28Regs> {
    if lba > MAX_LBA28 {
        return None;
    }
    Some(Lba28Regs {
        drive: 0xE0 | ((lba >> 24) & 0x0F) as u8,
        lba_low: lba as u8,
        lba_mid: (lba >> 8) as u8,
        lba_high: (lba >> 16) as u8,
    })
}

/// Parse a 256-word `IDENTIFY` buffer.
///
/// Returns `None` for an all-zero buffer or a floating bus (`0xFFFF`).
pub fn parse_identify(words: &[u16; 256]) -> Option<AtaInfo> {
    if words[0] == 0 || words[0] == 0xFFFF {
        return None;
    }
    let lba_supported = words[49] & (1 << 9) != 0;
    let sectors = u32::from(words[60]) | (u32::from(words[61]) << 16);
    // Words 27..=46 hold the model as 20 big-endian 16-bit words.
    let mut raw = [0u8; 40];
    for (index, word) in words[27..47].iter().enumerate() {
        raw[index * 2] = (word >> 8) as u8;
        raw[index * 2 + 1] = (word & 0xFF) as u8;
    }
    let mut end = raw.len();
    while end > 0 && (raw[end - 1] == b' ' || raw[end - 1] == 0) {
        end -= 1;
    }
    let mut start = 0;
    while start < end && raw[start] == b' ' {
        start += 1;
    }
    let mut model = [0u8; 40];
    let len = end - start;
    model[..len].copy_from_slice(&raw[start..end]);
    Some(AtaInfo {
        model,
        model_len: len,
        sectors,
        lba_supported,
    })
}

#[cfg(test)]
mod tests;

/// ATA PIO drive handle for the primary master.
#[derive(Debug, Clone, Copy)]
pub struct AtaDrive;

impl AtaDrive {
    /// Create a handle for the primary master disk.
    pub const fn new() -> Self {
        Self
    }

    fn alt_status(&self) -> u8 {
        // SAFETY: 0x3F6 is the primary bus alternate status register.
        unsafe { inb(ALT_STATUS_PORT) }
    }

    fn delay_400ns(&self) {
        for _ in 0..4 {
            let _ = self.alt_status();
        }
    }

    fn wait_not_busy(&self) -> Result<u8, AtaError> {
        for _ in 0..POLL_LIMIT {
            let status = self.alt_status();
            if status & STATUS_BSY == 0 {
                return Ok(status);
            }
            core::hint::spin_loop();
        }
        Err(AtaError::Timeout)
    }

    fn check_errors(status: u8) -> Result<(), AtaError> {
        if status & (STATUS_ERR | STATUS_DF) != 0 {
            Err(AtaError::DeviceFault)
        } else {
            Ok(())
        }
    }

    fn wait_drq(&self) -> Result<(), AtaError> {
        for _ in 0..POLL_LIMIT {
            let status = self.alt_status();
            if status & STATUS_BSY == 0 {
                Self::check_errors(status)?;
                if status & STATUS_DRQ != 0 {
                    return Ok(());
                }
            }
            core::hint::spin_loop();
        }
        Err(AtaError::Timeout)
    }

    /// Probe the primary master with `IDENTIFY`.
    ///
    /// Returns the drive facts only for an ATA drive that supports LBA and
    /// reports at least one sector. IRQ14 is disabled through the control
    /// register because the driver polls the status register.
    pub fn probe(&mut self) -> Option<AtaInfo> {
        // SAFETY: primary bus control register; bit 1 disables device IRQs.
        unsafe {
            outb(ALT_STATUS_PORT, 0x02);
            outb(DRIVE_SELECT_PORT, 0xA0);
        }
        self.delay_400ns();
        // Floating bus reads as 0xFF when no drive is attached.
        if self.alt_status() == 0xFF {
            return None;
        }
        // SAFETY: zero the taskfile registers before IDENTIFY.
        unsafe {
            outb(SECTOR_COUNT_PORT, 0);
            outb(LBA_LOW_PORT, 0);
            outb(LBA_MID_PORT, 0);
            outb(LBA_HIGH_PORT, 0);
            outb(STATUS_COMMAND_PORT, CMD_IDENTIFY);
        }
        self.delay_400ns();
        if self.alt_status() == 0 {
            return None;
        }
        if self.wait_not_busy().is_err() {
            return None;
        }
        // SAFETY: read the LBA mid/high registers for the ATAPI/SATA signature.
        let (mid, high) = unsafe { (inb(LBA_MID_PORT), inb(LBA_HIGH_PORT)) };
        if mid != 0 || high != 0 {
            // ATAPI (for example a CD-ROM) or non-ATA signature: not a disk.
            return None;
        }
        if self.wait_drq().is_err() {
            return None;
        }
        let mut words = [0u16; 256];
        for word in words.iter_mut() {
            // SAFETY: the drive signalled DRQ for the 256-word identify block.
            *word = unsafe { inw(DATA_PORT) };
        }
        let info = parse_identify(&words)?;
        if !info.lba_supported || info.sectors == 0 {
            return None;
        }
        Some(info)
    }

    /// Read one 512-byte sector at `lba`.
    pub fn read_sector(&self, lba: u32, out: &mut [u8; SECTOR_SIZE]) -> Result<(), AtaError> {
        let regs = lba28_registers(lba).ok_or(AtaError::Unsupported)?;
        let status = self.wait_not_busy()?;
        Self::check_errors(status)?;
        // SAFETY: program the primary master taskfile for a one-sector read.
        unsafe {
            outb(DRIVE_SELECT_PORT, regs.drive);
        }
        self.delay_400ns();
        unsafe {
            outb(SECTOR_COUNT_PORT, 1);
            outb(LBA_LOW_PORT, regs.lba_low);
            outb(LBA_MID_PORT, regs.lba_mid);
            outb(LBA_HIGH_PORT, regs.lba_high);
            outb(STATUS_COMMAND_PORT, CMD_READ_SECTORS);
        }
        self.delay_400ns();
        self.wait_drq()?;
        for chunk in out.chunks_exact_mut(2) {
            // SAFETY: DRQ is set and the drive expects 256 word reads.
            let word = unsafe { inw(DATA_PORT) };
            chunk[0] = word as u8;
            chunk[1] = (word >> 8) as u8;
        }
        Ok(())
    }

    /// Write one 512-byte sector at `lba`.
    pub fn write_sector(&self, lba: u32, data: &[u8; SECTOR_SIZE]) -> Result<(), AtaError> {
        let regs = lba28_registers(lba).ok_or(AtaError::Unsupported)?;
        let status = self.wait_not_busy()?;
        Self::check_errors(status)?;
        // SAFETY: program the primary master taskfile for a one-sector write.
        unsafe {
            outb(DRIVE_SELECT_PORT, regs.drive);
        }
        self.delay_400ns();
        unsafe {
            outb(SECTOR_COUNT_PORT, 1);
            outb(LBA_LOW_PORT, regs.lba_low);
            outb(LBA_MID_PORT, regs.lba_mid);
            outb(LBA_HIGH_PORT, regs.lba_high);
            outb(STATUS_COMMAND_PORT, CMD_WRITE_SECTORS);
        }
        self.delay_400ns();
        self.wait_drq()?;
        for chunk in data.chunks_exact(2) {
            // SAFETY: DRQ is set and the drive expects 256 word writes.
            let word = u16::from_le_bytes([chunk[0], chunk[1]]);
            unsafe {
                outw(DATA_PORT, word);
            }
        }
        self.delay_400ns();
        let status = self.wait_not_busy()?;
        Self::check_errors(status)
    }

    /// Flush the drive write cache so completed writes reach the medium.
    pub fn flush_cache(&self) -> Result<(), AtaError> {
        let status = self.wait_not_busy()?;
        Self::check_errors(status)?;
        // SAFETY: send FLUSH CACHE to the primary master.
        unsafe {
            outb(DRIVE_SELECT_PORT, 0xE0);
        }
        self.delay_400ns();
        unsafe {
            outb(STATUS_COMMAND_PORT, CMD_FLUSH_CACHE);
        }
        self.delay_400ns();
        let status = self.wait_not_busy()?;
        Self::check_errors(status)
    }
}

impl Default for AtaDrive {
    fn default() -> Self {
        Self::new()
    }
}

// SAFETY: `inb` reads one byte from an x86 I/O port.
#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: callers only use primary ATA bus ports.
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nostack, preserves_flags)
        );
    }
    value
}

// SAFETY: `outb` writes one byte to an x86 I/O port.
#[inline]
unsafe fn outb(port: u16, value: u8) {
    // SAFETY: callers only use primary ATA bus ports.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nostack, preserves_flags)
        );
    }
}

// SAFETY: `inw` reads one 16-bit word from an x86 I/O port.
#[inline]
unsafe fn inw(port: u16) -> u16 {
    let value: u16;
    // SAFETY: callers only use the primary ATA data port.
    unsafe {
        asm!(
            "in ax, dx",
            in("dx") port,
            out("ax") value,
            options(nostack, preserves_flags)
        );
    }
    value
}

// SAFETY: `outw` writes one 16-bit word to an x86 I/O port.
#[inline]
unsafe fn outw(port: u16, value: u16) {
    // SAFETY: callers only use the primary ATA data port.
    unsafe {
        asm!(
            "out dx, ax",
            in("dx") port,
            in("ax") value,
            options(nostack, preserves_flags)
        );
    }
}
