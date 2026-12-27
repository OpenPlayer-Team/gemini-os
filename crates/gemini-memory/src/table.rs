//! Index helpers for 4-level x86_64 page tables.
//!
//! Pure arithmetic, shared between the kernel page-table code and host tests.

/// Number of entries in one page table (4 KiB / 8 bytes).
pub const ENTRIES_PER_TABLE: usize = 512;

/// PML4 index (bits 47..39) of a virtual address.
pub fn pml4_index(addr: u64) -> usize {
    ((addr >> 39) & 0x1FF) as usize
}

/// Page-directory-pointer-table index (bits 38..30).
pub fn pdpt_index(addr: u64) -> usize {
    ((addr >> 30) & 0x1FF) as usize
}

/// Page-directory index (bits 29..21).
pub fn pd_index(addr: u64) -> usize {
    ((addr >> 21) & 0x1FF) as usize
}

/// Page-table index (bits 20..12).
pub fn pt_index(addr: u64) -> usize {
    ((addr >> 12) & 0x1FF) as usize
}

/// Offset inside a 4 KiB page (bits 11..0).
pub fn page_offset(addr: u64) -> u64 {
    addr & 0xFFF
}

/// True when `addr` is a canonical 48-bit x86_64 virtual address.
pub fn is_canonical(addr: u64) -> bool {
    let top = addr >> 47;
    top == 0 || top == 0x1FFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_higher_half_addresses() {
        // Limine HHDM base.
        assert_eq!(pml4_index(0xffff_8000_0000_0000), 256);
        // GEMINI-OS kernel heap range used by milestone 0.2.
        assert_eq!(pml4_index(0xffff_ff00_0000_0000), 510);
        // Limine kernel mapping.
        assert_eq!(pml4_index(0xffff_ffff_8000_0000), 511);
        assert_eq!(pdpt_index(0xffff_ffff_8000_0000), 510);
        assert_eq!(pd_index(0xffff_ffff_8000_0000), 0);
        assert_eq!(pt_index(0xffff_ffff_8000_0000), 0);
        assert_eq!(page_offset(0xffff_ffff_8000_0000), 0);
    }

    #[test]
    fn extracts_each_level_and_offset() {
        let addr = 0x0000_1234_5678_9abc;
        assert_eq!(pml4_index(addr), 0x24);
        assert_eq!(pdpt_index(addr), 0xD1);
        assert_eq!(pd_index(addr), 0x0B3);
        assert_eq!(pt_index(addr), 0x189);
        assert_eq!(page_offset(addr), 0xabc);
        assert!(pml4_index(addr) < ENTRIES_PER_TABLE);
    }

    #[test]
    fn canonical_address_check() {
        assert!(is_canonical(0));
        assert!(is_canonical(0x0000_7FFF_FFFF_FFFF));
        assert!(is_canonical(0xffff_8000_0000_0000));
        assert!(is_canonical(0xffff_ffff_ffff_ffff));
        assert!(!is_canonical(0x0000_8000_0000_0000));
        assert!(!is_canonical(0xffff_7fff_ffff_ffff));
    }
}
