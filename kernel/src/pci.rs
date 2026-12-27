//! Minimal PCI configuration-space access for device discovery.
//!
//! Uses the legacy configuration mechanism #1 (ports 0xCF8/0xCFC) to scan
//! PCI buses 0..15 for the Intel e1000 82540EM NIC and enable memory space
//! plus bus mastering.

use crate::arch::x86_64::port::{inl, outl};

const CONFIG_ADDRESS: u16 = 0xCF8;
const CONFIG_DATA: u16 = 0xCFC;
const PCI_VENDOR_INTEL: u16 = 0x8086;
const PCI_DEVICE_E1000_82540EM: u16 = 0x100E;
const COMMAND_MEMORY_SPACE: u32 = 1 << 1;
const COMMAND_BUS_MASTER: u32 = 1 << 2;

/// A PCI function found during the scan.
#[derive(Debug, Clone, Copy)]
pub struct PciDevice {
    /// Base address register 0, physical address (4 KiB aligned).
    pub bar0: u64,
}

fn config_address(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    0x8000_0000
        | (u32::from(bus) << 16)
        | (u32::from(device) << 11)
        | (u32::from(function) << 8)
        | u32::from(offset & 0xFC)
}

fn read_u32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let address = config_address(bus, device, function, offset);
    // SAFETY: ports 0xCF8/0xCFC are the PCI configuration mechanism #1 and
    // are only used by this module during boot.
    unsafe {
        outl(CONFIG_ADDRESS, address);
        inl(CONFIG_DATA)
    }
}

fn write_u32(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    let address = config_address(bus, device, function, offset);
    // SAFETY: see `read_u32`; writing the command register only enables the
    // memory space and bus master bits of the matched NIC.
    unsafe {
        outl(CONFIG_ADDRESS, address);
        outl(CONFIG_DATA, value);
    }
}

/// Find the first Intel e1000 82540EM NIC on PCI buses 0..15.
///
/// Enables memory space and bus mastering and returns BAR0 (physical base).
pub fn find_e1000() -> Option<PciDevice> {
    for bus in 0..16u8 {
        for device in 0..32u8 {
            for function in 0..8u8 {
                let id = read_u32(bus, device, function, 0x00);
                let vendor = (id & 0xFFFF) as u16;
                if vendor == 0xFFFF {
                    continue;
                }
                let device_id = (id >> 16) as u16;
                if vendor != PCI_VENDOR_INTEL || device_id != PCI_DEVICE_E1000_82540EM {
                    continue;
                }
                let command = read_u32(bus, device, function, 0x04);
                write_u32(
                    bus,
                    device,
                    function,
                    0x04,
                    command | COMMAND_MEMORY_SPACE | COMMAND_BUS_MASTER,
                );
                let bar0_low = read_u32(bus, device, function, 0x10);
                if bar0_low & 0x01 != 0 {
                    // I/O space BAR: the driver needs the memory BAR.
                    return None;
                }
                let mut bar0 = u64::from(bar0_low & !0xF);
                if bar0_low & 0x06 == 0x04 {
                    // 64-bit memory BAR: combine with the upper 32 bits.
                    let bar0_high = read_u32(bus, device, function, 0x14);
                    bar0 |= u64::from(bar0_high) << 32;
                }
                return Some(PciDevice { bar0 });
            }
        }
    }
    None
}
