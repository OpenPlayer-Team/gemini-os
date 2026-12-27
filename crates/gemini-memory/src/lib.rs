//! Boot memory-map helpers shared by the GEMINI-OS kernel and host tests.
//!
//! The types in this crate describe the memory map handed over by the
//! bootloader. They do not allocate and do not touch hardware, so the same
//! logic runs in the bare-metal kernel and in host unit tests.

#![no_std]
#![forbid(unsafe_code)]

pub mod pmm;
pub mod table;

/// Region types defined by the Limine boot protocol (base revision 4+).
pub const MEMMAP_USABLE: u32 = 0;
pub const MEMMAP_RESERVED: u32 = 1;
pub const MEMMAP_ACPI_RECLAIMABLE: u32 = 2;
pub const MEMMAP_ACPI_NVS: u32 = 3;
pub const MEMMAP_BAD_MEMORY: u32 = 4;
pub const MEMMAP_BOOTLOADER_RECLAIMABLE: u32 = 5;
pub const MEMMAP_EXECUTABLE_AND_MODULES: u32 = 6;
pub const MEMMAP_FRAMEBUFFER: u32 = 7;
pub const MEMMAP_RESERVED_MAPPED: u32 = 8;

/// One physical memory region reported by the bootloader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryRegion {
    /// First physical address of the region.
    pub base: u64,
    /// Size of the region in bytes.
    pub length: u64,
    /// Region type, for example [`MEMMAP_USABLE`].
    pub kind: u32,
}

impl MemoryRegion {
    /// Create a region from raw bootloader values.
    pub const fn new(base: u64, length: u64, kind: u32) -> Self {
        Self { base, length, kind }
    }

    /// One past the last byte of the region, saturating at `u64::MAX`.
    pub const fn end(&self) -> u64 {
        self.base.saturating_add(self.length)
    }

    /// True when the region is available RAM (type `USABLE`).
    pub const fn is_usable(&self) -> bool {
        self.kind == MEMMAP_USABLE
    }
}

/// Summary of the usable memory found in a boot memory map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemorySummary {
    /// Number of regions in the map, of every type.
    pub region_count: usize,
    /// Number of usable regions.
    pub usable_regions: usize,
    /// Total usable memory in bytes.
    pub usable_bytes: u64,
    /// Highest usable end address seen.
    pub highest_usable_end: u64,
    /// Base address of the largest usable region.
    pub largest_usable_base: u64,
    /// Length of the largest usable region.
    pub largest_usable_len: u64,
}

impl MemorySummary {
    /// Total usable memory in mebibytes (MiB), rounded down.
    pub const fn usable_mib(&self) -> u64 {
        self.usable_bytes / (1024 * 1024)
    }

    /// Total usable memory in kibibytes (KiB), rounded down.
    pub const fn usable_kib(&self) -> u64 {
        self.usable_bytes / 1024
    }
}

/// Incremental collector for [`MemorySummary`] without allocations.
#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryAccumulator {
    summary: MemorySummary,
}

impl MemoryAccumulator {
    /// Create an empty accumulator.
    pub const fn new() -> Self {
        Self {
            summary: MemorySummary {
                region_count: 0,
                usable_regions: 0,
                usable_bytes: 0,
                highest_usable_end: 0,
                largest_usable_base: 0,
                largest_usable_len: 0,
            },
        }
    }

    /// Add one region to the summary.
    pub fn add(&mut self, region: MemoryRegion) {
        self.summary.region_count = self.summary.region_count.saturating_add(1);
        if !region.is_usable() || region.length == 0 {
            return;
        }
        self.summary.usable_regions = self.summary.usable_regions.saturating_add(1);
        self.summary.usable_bytes = self.summary.usable_bytes.saturating_add(region.length);
        self.summary.highest_usable_end = self.summary.highest_usable_end.max(region.end());
        if region.length > self.summary.largest_usable_len {
            self.summary.largest_usable_len = region.length;
            self.summary.largest_usable_base = region.base;
        }
    }

    /// Return the collected summary.
    pub const fn summary(&self) -> MemorySummary {
        self.summary
    }
}

/// Summarise a slice of regions in one call.
pub fn summarize(regions: &[MemoryRegion]) -> MemorySummary {
    let mut acc = MemoryAccumulator::new();
    for region in regions {
        acc.add(*region);
    }
    acc.summary()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_map_is_all_zero() {
        let summary = summarize(&[]);
        assert_eq!(summary, MemorySummary::default());
        assert_eq!(summary.usable_mib(), 0);
    }

    #[test]
    fn counts_only_usable_regions_as_usable() {
        let regions = [
            MemoryRegion::new(0, 0x1000, MEMMAP_RESERVED),
            MemoryRegion::new(0x1000, 3 * 1024 * 1024, MEMMAP_USABLE),
            MemoryRegion::new(0x400000, 1024 * 1024, MEMMAP_ACPI_RECLAIMABLE),
            MemoryRegion::new(0x500000, 2 * 1024 * 1024, MEMMAP_BOOTLOADER_RECLAIMABLE),
            MemoryRegion::new(0x800000, 4 * 1024 * 1024, MEMMAP_USABLE),
        ];
        let summary = summarize(&regions);
        assert_eq!(summary.region_count, 5);
        assert_eq!(summary.usable_regions, 2);
        assert_eq!(summary.usable_bytes, 7 * 1024 * 1024);
        assert_eq!(summary.usable_mib(), 7);
        assert_eq!(summary.highest_usable_end, 12 * 1024 * 1024);
        assert_eq!(summary.largest_usable_base, 0x800000);
        assert_eq!(summary.largest_usable_len, 4 * 1024 * 1024);
    }

    #[test]
    fn accumulator_matches_summarize() {
        let regions = [
            MemoryRegion::new(0x100000, 0x200000, MEMMAP_USABLE),
            MemoryRegion::new(0x400000, 0x1000, MEMMAP_FRAMEBUFFER),
            MemoryRegion::new(0x500000, 0x400000, MEMMAP_USABLE),
        ];
        let mut acc = MemoryAccumulator::new();
        for region in regions {
            acc.add(region);
        }
        assert_eq!(acc.summary(), summarize(&regions));
    }

    #[test]
    fn zero_length_usable_region_is_ignored() {
        let summary = summarize(&[MemoryRegion::new(0x1000, 0, MEMMAP_USABLE)]);
        assert_eq!(summary.region_count, 1);
        assert_eq!(summary.usable_regions, 0);
        assert_eq!(summary.usable_bytes, 0);
        assert_eq!(summary.highest_usable_end, 0);
    }

    #[test]
    fn saturating_arithmetic_handles_hostile_values() {
        let regions = [
            MemoryRegion::new(u64::MAX - 0xFFF, 0x2000, MEMMAP_USABLE),
            MemoryRegion::new(0x1000, u64::MAX, MEMMAP_USABLE),
        ];
        let summary = summarize(&regions);
        assert_eq!(summary.highest_usable_end, u64::MAX);
        assert_eq!(summary.usable_bytes, u64::MAX);
    }

    #[test]
    fn region_helpers() {
        let region = MemoryRegion::new(0x1000, 0x2000, MEMMAP_USABLE);
        assert_eq!(region.end(), 0x3000);
        assert!(region.is_usable());
        assert!(!MemoryRegion::new(0, 1, MEMMAP_RESERVED).is_usable());
    }
}
