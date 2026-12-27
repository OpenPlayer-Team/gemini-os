//! Network stack building blocks for GEMINI-OS (milestone 0.5).
//!
//! This crate is `no_std`, does not allocate and holds the pure packet logic:
//! Ethernet, ARP, IPv4, ICMP echo, UDP, TCP, DHCP, DNS and a small rule-based
//! firewall. The kernel supplies the device I/O and the polling loop; host
//! tests cover parsing, building, checksums and state helpers.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

pub mod arp;
pub mod dhcp;
pub mod dns;
pub mod eth;
pub mod firewall;
pub mod icmp;
pub mod ipv4;
pub mod tcp;
pub mod udp;

use core::fmt;

/// Ethernet MAC address.
pub type MacAddr = [u8; 6];
/// Broadcast MAC address `ff:ff:ff:ff:ff:ff`.
pub const BROADCAST_MAC: MacAddr = [0xFF; 6];
/// IPv4 protocol number for ICMP.
pub const IPPROTO_ICMP: u8 = 1;
/// IPv4 protocol number for TCP.
pub const IPPROTO_TCP: u8 = 6;
/// IPv4 protocol number for UDP.
pub const IPPROTO_UDP: u8 = 17;

/// True when `mac` is the broadcast address.
pub fn mac_is_broadcast(mac: &MacAddr) -> bool {
    *mac == BROADCAST_MAC
}

/// IPv4 address in network byte order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Ipv4Addr(pub [u8; 4]);

impl Ipv4Addr {
    /// `0.0.0.0`.
    pub const UNSPECIFIED: Self = Self([0, 0, 0, 0]);
    /// `255.255.255.255`.
    pub const BROADCAST: Self = Self([255, 255, 255, 255]);
    /// `255.255.255.0` (class C /24 mask, common default).
    pub const NETMASK_24: Self = Self([255, 255, 255, 0]);

    /// Build an address from four octets.
    pub const fn new(a: u8, b: u8, c: u8, d: u8) -> Self {
        Self([a, b, c, d])
    }

    /// Return the four octets.
    pub const fn octets(&self) -> [u8; 4] {
        self.0
    }

    /// Parse dotted decimal text (`10.0.2.15`).
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut octets = [0u8; 4];
        for slot in octets.iter_mut() {
            let part = parts.next()?;
            if part.is_empty() || part.len() > 3 {
                return None;
            }
            let mut value: u16 = 0;
            for byte in part.bytes() {
                if !byte.is_ascii_digit() {
                    return None;
                }
                value = value * 10 + u16::from(byte - b'0');
            }
            if value > 255 {
                return None;
            }
            *slot = value as u8;
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Self(octets))
    }

    /// True for `0.0.0.0`.
    pub fn is_unspecified(&self) -> bool {
        *self == Self::UNSPECIFIED
    }

    /// True for `255.255.255.255`.
    pub fn is_limited_broadcast(&self) -> bool {
        *self == Self::BROADCAST
    }

    /// True when the address is the broadcast of its own subnet.
    pub fn is_subnet_broadcast(&self, mask: Self) -> bool {
        let mut index = 0;
        while index < 4 {
            let host_bits = !mask.0[index];
            if self.0[index] & host_bits != host_bits {
                return false;
            }
            index += 1;
        }
        true
    }

    /// True when both addresses are in the same subnet for `mask`.
    pub fn same_subnet(&self, other: Self, mask: Self) -> bool {
        let mut index = 0;
        while index < 4 {
            if self.0[index] & mask.0[index] != other.0[index] & mask.0[index] {
                return false;
            }
            index += 1;
        }
        true
    }

    /// Number of leading one bits in a contiguous netmask.
    pub fn prefix_from_mask(mask: Self) -> Option<u8> {
        let bits = u32::from_be_bytes(mask.0);
        let prefix = bits.leading_ones() as u8;
        let expected = if prefix == 32 {
            u32::MAX
        } else if prefix == 0 {
            0
        } else {
            !((1u32 << (32 - prefix)) - 1)
        };
        if bits == expected { Some(prefix) } else { None }
    }
}

impl fmt::Display for Ipv4Addr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}.{}", self.0[0], self.0[1], self.0[2], self.0[3])
    }
}

fn fold_checksum(mut sum: u32) -> u16 {
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    sum as u16
}

fn sum_bytes(mut sum: u32, data: &[u8]) -> u32 {
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum += u32::from(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    if let Some(&last) = chunks.remainder().first() {
        sum += u32::from(last) << 8;
    }
    sum
}

/// RFC 1071 internet checksum (one's complement of the one's complement sum).
pub fn checksum(data: &[u8]) -> u16 {
    !fold_checksum(sum_bytes(0, data))
}

/// True when `data` includes a valid internet checksum.
pub fn checksum_valid(data: &[u8]) -> bool {
    fold_checksum(sum_bytes(0, data)) == 0xFFFF
}

/// Checksum for UDP/TCP over the IPv4 pseudo header and `payload`.
pub fn transport_checksum(src: Ipv4Addr, dst: Ipv4Addr, protocol: u8, payload: &[u8]) -> u16 {
    let mut sum = sum_bytes(0, &src.0);
    sum = sum_bytes(sum, &dst.0);
    sum += u32::from(protocol);
    sum += payload.len() as u32;
    sum = sum_bytes(sum, payload);
    !fold_checksum(sum)
}

#[cfg(test)]
mod tests;
