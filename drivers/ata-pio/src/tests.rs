use super::*;

fn identify_words(model: &[u8], sectors: u32, lba: bool) -> [u16; 256] {
    let mut words = [0u16; 256];
    words[0] = 0x0040;
    for (index, pair) in model.chunks(2).take(20).enumerate() {
        let hi = pair[0];
        let lo = if pair.len() > 1 { pair[1] } else { b' ' };
        words[27 + index] = u16::from_be_bytes([hi, lo]);
    }
    words[49] = if lba { 1 << 9 } else { 0 };
    words[60] = sectors as u16;
    words[61] = (sectors >> 16) as u16;
    words
}

#[test]
fn parses_model_and_sector_count() {
    let words = identify_words(b"QEMU HARDDISK", 2048, true);
    let info = parse_identify(&words).expect("identify");
    assert_eq!(info.model(), "QEMU HARDDISK");
    assert_eq!(info.sectors, 2048);
    assert!(info.lba_supported);
}

#[test]
fn trims_padding_and_spaces_around_model() {
    let words = identify_words(b"  MY DISK  ", 0x0012_3456, true);
    let info = parse_identify(&words).expect("identify");
    assert_eq!(info.model(), "MY DISK");
    assert_eq!(info.sectors, 0x0012_3456);
}

#[test]
fn rejects_zero_and_floating_bus_buffers() {
    let zeros = [0u16; 256];
    assert!(parse_identify(&zeros).is_none());
    let mut floating = [0xFFFFu16; 256];
    assert!(parse_identify(&floating).is_none());
    floating[0] = 0x0040;
    assert!(parse_identify(&floating).is_some());
}

#[test]
fn reports_missing_lba_support() {
    let words = identify_words(b"OLD DISK", 1024, false);
    let info = parse_identify(&words).expect("identify");
    assert!(!info.lba_supported);
}

#[test]
fn empty_model_is_empty_string() {
    let words = identify_words(b"", 1024, true);
    let info = parse_identify(&words).expect("identify");
    assert_eq!(info.model(), "");
}

#[test]
fn lba28_registers_split_the_address() {
    let regs = lba28_registers(0x0A_BC_DE_F0).expect("valid LBA");
    assert_eq!(regs.drive, 0xEA);
    assert_eq!(regs.lba_low, 0xF0);
    assert_eq!(regs.lba_mid, 0xDE);
    assert_eq!(regs.lba_high, 0xBC);
    let zero = lba28_registers(0).expect("valid LBA");
    assert_eq!(
        (zero.drive, zero.lba_low, zero.lba_mid, zero.lba_high),
        (0xE0, 0, 0, 0)
    );
    let last = lba28_registers(MAX_LBA28).expect("valid LBA");
    assert_eq!(last.drive, 0xEF);
    assert!(lba28_registers(MAX_LBA28 + 1).is_none());
    assert!(lba28_registers(u32::MAX).is_none());
}
