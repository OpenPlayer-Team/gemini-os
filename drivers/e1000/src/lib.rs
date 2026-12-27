//! Intel e1000 (82540EM) register, descriptor and helper definitions.
//!
//! The kernel drives one e1000 NIC with polled legacy RX/TX descriptor rings.
//! This crate holds the register layout, descriptor structs and pure helpers
//! so the host tests can check sizes and bit operations. Port and MMIO access
//! stay in the kernel.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

/// PCI vendor ID for Intel.
pub const PCI_VENDOR_INTEL: u16 = 0x8086;
/// PCI device ID for the e1000 82540EM (QEMU `-device e1000`).
pub const PCI_DEVICE_82540EM: u16 = 0x100E;
/// Size of the e1000 MMIO BAR in bytes (128 KiB).
pub const MMIO_SIZE: usize = 0x20000;

/// Number of RX descriptors in the ring.
pub const RX_RING_COUNT: usize = 32;
/// Number of TX descriptors in the ring.
pub const TX_RING_COUNT: usize = 16;
/// Bytes per RX buffer (one descriptor).
pub const RX_BUFFER_SIZE: usize = 2048;
/// Bytes per TX buffer (one descriptor).
pub const TX_BUFFER_SIZE: usize = 2048;
/// Maximum Ethernet frame stored in one buffer (with margin).
pub const MAX_FRAME_SIZE: usize = 1600;

// Register offsets.
/// Device control.
pub const REG_CTRL: u64 = 0x0000;
/// Device status.
pub const REG_STATUS: u64 = 0x0008;
/// EEPROM/Flash control.
pub const REG_EECD: u64 = 0x0010;
/// EEPROM read.
pub const REG_EERD: u64 = 0x0014;
/// Interrupt cause read.
pub const REG_ICR: u64 = 0x00C0;
/// Interrupt mask set.
pub const REG_IMS: u64 = 0x00D0;
/// Interrupt mask clear.
pub const REG_IMC: u64 = 0x00D8;
/// Receive control.
pub const REG_RCTL: u64 = 0x0100;
/// Transmit control.
pub const REG_TCTL: u64 = 0x0400;
/// Transmit inter-packet gap.
pub const REG_TIPG: u64 = 0x0410;
/// RX descriptor base low.
pub const REG_RDBAL: u64 = 0x2800;
/// RX descriptor base high.
pub const REG_RDBAH: u64 = 0x2804;
/// RX descriptor ring length in bytes.
pub const REG_RDLEN: u64 = 0x2808;
/// RX descriptor head.
pub const REG_RDH: u64 = 0x2810;
/// RX descriptor tail.
pub const REG_RDT: u64 = 0x2818;
/// TX descriptor base low.
pub const REG_TDBAL: u64 = 0x3800;
/// TX descriptor base high.
pub const REG_TDBAH: u64 = 0x3804;
/// TX descriptor ring length in bytes.
pub const REG_TDLEN: u64 = 0x3808;
/// TX descriptor head.
pub const REG_TDH: u64 = 0x3810;
/// TX descriptor tail.
pub const REG_TDT: u64 = 0x3818;
/// Receive address low (MAC bytes 0..3).
pub const REG_RAL: u64 = 0x5400;
/// Receive address high (MAC bytes 4..5 and Address Valid).
pub const REG_RAH: u64 = 0x5404;
/// Multicast table array base.
pub const REG_MTA: u64 = 0x5200;

// CTRL bits.
/// Device reset (self-clearing).
pub const CTRL_RST: u32 = 1 << 26;
/// Set link up.
pub const CTRL_SLU: u32 = 1 << 6;

// STATUS bits.
/// Link up.
pub const STATUS_LU: u32 = 1 << 1;

// EERD bits.
/// Start EEPROM read.
pub const EERD_START: u32 = 1 << 0;
/// EEPROM read done.
pub const EERD_DONE: u32 = 1 << 4;
/// Shift of the read data field.
pub const EERD_DATA_SHIFT: u32 = 16;
/// Shift of the EEPROM word address.
pub const EERD_ADDR_SHIFT: u32 = 8;

// RCTL bits.
/// Receiver enable.
pub const RCTL_EN: u32 = 1 << 1;
/// Store bad packets.
pub const RCTL_SBP: u32 = 1 << 2;
/// Accept broadcast packets.
pub const RCTL_BAM: u32 = 1 << 15;
/// Strip Ethernet CRC.
pub const RCTL_SECRC: u32 = 1 << 26;
/// Buffer size 2048 bytes (bits 16..17 = 00).
pub const RCTL_BSIZE_2048: u32 = 0;

// TCTL bits.
/// Transmitter enable.
pub const TCTL_EN: u32 = 1 << 1;
/// Pad short packets.
pub const TCTL_PSP: u32 = 1 << 3;
/// Collision threshold shift.
pub const TCTL_CT_SHIFT: u32 = 4;
/// Collision distance shift.
pub const TCTL_COLD_SHIFT: u32 = 12;
/// Default collision threshold.
pub const TCTL_CT: u32 = 0x10;
/// Default collision distance.
pub const TCTL_COLD: u32 = 0x40;
/// Default inter-packet gap.
pub const TIPG_DEFAULT: u32 = 10 | (8 << 10) | (6 << 20);

// Receive address high.
/// Address valid bit in RAH.
pub const RAH_AV: u32 = 1 << 31;

// Descriptor command/status bits.
/// TX command: end of packet.
pub const TX_CMD_EOP: u8 = 0x01;
/// TX command: insert FCS/CRC.
pub const TX_CMD_IFCS: u8 = 0x02;
/// TX command: report status.
pub const TX_CMD_RS: u8 = 0x08;
/// TX status: descriptor done.
pub const TX_STATUS_DD: u8 = 0x01;
/// RX status: descriptor done.
pub const RX_STATUS_DD: u8 = 0x01;
/// RX error bits mask in the errors byte.
pub const RX_ERRORS_MASK: u8 = 0x3F;

/// Legacy RX descriptor (16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RxDesc {
    /// Physical address of the receive buffer.
    pub addr: u64,
    /// Length of the received packet.
    pub length: u16,
    /// Packet checksum.
    pub checksum: u16,
    /// Descriptor status bits.
    pub status: u8,
    /// Descriptor error bits.
    pub errors: u8,
    /// Special field.
    pub special: u16,
}

/// Legacy TX descriptor (16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TxDesc {
    /// Physical address of the transmit buffer.
    pub addr: u64,
    /// Length of the packet.
    pub length: u16,
    /// Checksum offset.
    pub cso: u8,
    /// Command bits.
    pub cmd: u8,
    /// Status bits.
    pub status: u8,
    /// Checksum start.
    pub css: u8,
    /// Special field.
    pub special: u16,
}

/// Convert the three EEPROM words of the MAC address into six bytes.
pub fn mac_from_eeprom_words(words: [u16; 3]) -> [u8; 6] {
    [
        words[0] as u8,
        (words[0] >> 8) as u8,
        words[1] as u8,
        (words[1] >> 8) as u8,
        words[2] as u8,
        (words[2] >> 8) as u8,
    ]
}

/// True when the MAC address is usable: not all zero, not all ones and not
/// multicast.
pub fn mac_is_valid(mac: &[u8; 6]) -> bool {
    if *mac == [0; 6] || *mac == [0xFF; 6] {
        return false;
    }
    mac[0] & 0x01 == 0
}

/// Convert a MAC address to the RAL/RAH register values.
pub fn mac_to_ral_rah(mac: [u8; 6]) -> (u32, u32) {
    let ral = u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]);
    let rah = u32::from_le_bytes([mac[4], mac[5], 0, 0]) | RAH_AV;
    (ral, rah)
}

/// Receive control value used by the driver.
pub fn default_rctl() -> u32 {
    RCTL_EN | RCTL_BAM | RCTL_SECRC | RCTL_BSIZE_2048
}

/// Transmit control value used by the driver.
pub fn default_tctl() -> u32 {
    TCTL_EN | TCTL_PSP | (TCTL_CT << TCTL_CT_SHIFT) | (TCTL_COLD << TCTL_COLD_SHIFT)
}

/// TX command bits used for every frame.
pub fn tx_command() -> u8 {
    TX_CMD_EOP | TX_CMD_IFCS | TX_CMD_RS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_sizes_are_sixteen_bytes() {
        assert_eq!(core::mem::size_of::<RxDesc>(), 16);
        assert_eq!(core::mem::size_of::<TxDesc>(), 16);
        assert_eq!(RX_RING_COUNT * core::mem::size_of::<RxDesc>(), 512);
        assert_eq!(TX_RING_COUNT * core::mem::size_of::<TxDesc>(), 256);
    }

    #[test]
    fn converts_eeprom_words_to_mac_bytes() {
        let words = [0x5452u16, 0x1200, 0x5634];
        assert_eq!(
            mac_from_eeprom_words(words),
            [0x52, 0x54, 0x00, 0x12, 0x34, 0x56]
        );
    }

    #[test]
    fn validates_mac_addresses() {
        assert!(mac_is_valid(&[0x52, 0x54, 0x00, 0x12, 0x34, 0x56]));
        assert!(!mac_is_valid(&[0; 6]));
        assert!(!mac_is_valid(&[0xFF; 6]));
        assert!(!mac_is_valid(&[0x01, 0, 0, 0, 0, 1]));
    }

    #[test]
    fn encodes_ral_and_rah() {
        let (ral, rah) = mac_to_ral_rah([0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
        assert_eq!(ral, 0x1200_5452);
        assert_eq!(rah, 0x8000_5634);
        assert_eq!(rah & RAH_AV, RAH_AV);
    }

    #[test]
    fn builds_control_register_values() {
        let rctl = default_rctl();
        assert_eq!(rctl & RCTL_EN, RCTL_EN);
        assert_eq!(rctl & RCTL_BAM, RCTL_BAM);
        assert_eq!(rctl & RCTL_SECRC, RCTL_SECRC);
        let tctl = default_tctl();
        assert_eq!(tctl & TCTL_EN, TCTL_EN);
        assert_eq!(tctl & TCTL_PSP, TCTL_PSP);
        assert_eq!((tctl >> TCTL_CT_SHIFT) & 0xFF, TCTL_CT);
        assert_eq!((tctl >> TCTL_COLD_SHIFT) & 0x3FF, TCTL_COLD);
        assert_eq!(tx_command(), 0x0B);
        assert_eq!(TIPG_DEFAULT, 0x0060_200A);
    }

    #[test]
    fn register_offsets_do_not_overlap_ring_buffers() {
        let rdb = core::hint::black_box(REG_RDBAL);
        let rdt = core::hint::black_box(REG_RDT);
        let tdb = core::hint::black_box(REG_TDBAL);
        let tdt = core::hint::black_box(REG_TDT);
        let ral = core::hint::black_box(REG_RAL);
        let mta = core::hint::black_box(REG_MTA);
        let mmio = core::hint::black_box(MMIO_SIZE);
        assert!(rdb < rdt);
        assert!(tdb < tdt);
        assert!(tdt < ral);
        assert!(mta < ral);
        assert!(mta as usize + 128 * 4 <= mmio);
        assert!(mmio * 2 >= 0x40000);
    }
}
