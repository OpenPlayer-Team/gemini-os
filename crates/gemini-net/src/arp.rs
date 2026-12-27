//! ARP for IPv4 over Ethernet.

use crate::{Ipv4Addr, MacAddr};

/// Length of an ARP packet for Ethernet/IPv4.
pub const ARP_PACKET_LEN: usize = 28;
/// ARP opcode: request.
pub const OP_REQUEST: u16 = 1;
/// ARP opcode: reply.
pub const OP_REPLY: u16 = 2;
/// Maximum number of entries in the ARP cache.
pub const ARP_TABLE_CAPACITY: usize = 8;

/// Parsed ARP packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArpPacket {
    /// Opcode (request or reply).
    pub op: u16,
    /// Sender hardware address.
    pub sender_mac: MacAddr,
    /// Sender protocol address.
    pub sender_ip: Ipv4Addr,
    /// Target hardware address.
    pub target_mac: MacAddr,
    /// Target protocol address.
    pub target_ip: Ipv4Addr,
}

/// Parse an ARP packet for Ethernet and IPv4.
pub fn parse(payload: &[u8]) -> Option<ArpPacket> {
    if payload.len() < ARP_PACKET_LEN {
        return None;
    }
    let htype = u16::from_be_bytes([payload[0], payload[1]]);
    let ptype = u16::from_be_bytes([payload[2], payload[3]]);
    if htype != 1 || ptype != 0x0800 || payload[4] != 6 || payload[5] != 4 {
        return None;
    }
    let op = u16::from_be_bytes([payload[6], payload[7]]);
    if op != OP_REQUEST && op != OP_REPLY {
        return None;
    }
    let mut sender_mac = [0u8; 6];
    let mut target_mac = [0u8; 6];
    sender_mac.copy_from_slice(&payload[8..14]);
    target_mac.copy_from_slice(&payload[18..24]);
    Some(ArpPacket {
        op,
        sender_mac,
        sender_ip: Ipv4Addr([payload[14], payload[15], payload[16], payload[17]]),
        target_mac,
        target_ip: Ipv4Addr([payload[24], payload[25], payload[26], payload[27]]),
    })
}

/// Build an ARP packet into `out`.
pub fn build(
    out: &mut [u8],
    op: u16,
    sender_mac: MacAddr,
    sender_ip: Ipv4Addr,
    target_mac: MacAddr,
    target_ip: Ipv4Addr,
) -> Option<usize> {
    if out.len() < ARP_PACKET_LEN {
        return None;
    }
    out[..ARP_PACKET_LEN].fill(0);
    out[0..2].copy_from_slice(&1u16.to_be_bytes());
    out[2..4].copy_from_slice(&0x0800u16.to_be_bytes());
    out[4] = 6;
    out[5] = 4;
    out[6..8].copy_from_slice(&op.to_be_bytes());
    out[8..14].copy_from_slice(&sender_mac);
    out[14..18].copy_from_slice(&sender_ip.0);
    out[18..24].copy_from_slice(&target_mac);
    out[24..28].copy_from_slice(&target_ip.0);
    Some(ARP_PACKET_LEN)
}

/// Fixed-size ARP cache.
#[derive(Clone, Copy)]
struct ArpEntry {
    valid: bool,
    ip: Ipv4Addr,
    mac: MacAddr,
}

const EMPTY_ENTRY: ArpEntry = ArpEntry {
    valid: false,
    ip: Ipv4Addr::UNSPECIFIED,
    mac: [0; 6],
};

/// Small ARP table with linear lookup and round-robin replacement.
pub struct ArpTable {
    entries: [ArpEntry; ARP_TABLE_CAPACITY],
    next: usize,
}

impl ArpTable {
    /// Empty table.
    pub const fn new() -> Self {
        Self {
            entries: [EMPTY_ENTRY; ARP_TABLE_CAPACITY],
            next: 0,
        }
    }

    /// Remove all entries.
    pub fn clear(&mut self) {
        self.entries = [EMPTY_ENTRY; ARP_TABLE_CAPACITY];
        self.next = 0;
    }

    /// Insert or refresh the MAC for `ip`.
    pub fn insert(&mut self, ip: Ipv4Addr, mac: MacAddr) {
        if ip.is_unspecified() || ip.is_limited_broadcast() {
            return;
        }
        for entry in self.entries.iter_mut() {
            if entry.valid && entry.ip == ip {
                entry.mac = mac;
                return;
            }
        }
        for entry in self.entries.iter_mut() {
            if !entry.valid {
                *entry = ArpEntry {
                    valid: true,
                    ip,
                    mac,
                };
                return;
            }
        }
        let slot = self.next % ARP_TABLE_CAPACITY;
        self.entries[slot] = ArpEntry {
            valid: true,
            ip,
            mac,
        };
        self.next = (slot + 1) % ARP_TABLE_CAPACITY;
    }

    /// Look up the MAC for `ip`.
    pub fn lookup(&self, ip: Ipv4Addr) -> Option<MacAddr> {
        for entry in self.entries.iter() {
            if entry.valid && entry.ip == ip {
                return Some(entry.mac);
            }
        }
        None
    }

    /// Number of valid entries.
    pub fn len(&self) -> usize {
        self.entries.iter().filter(|entry| entry.valid).count()
    }

    /// True when the table has no entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for ArpTable {
    fn default() -> Self {
        Self::new()
    }
}
