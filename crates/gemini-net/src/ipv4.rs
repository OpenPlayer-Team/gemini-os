//! IPv4 packet header parsing and building (no options, no fragmentation).

use crate::{Ipv4Addr, checksum, checksum_valid};

/// Length of an IPv4 header without options.
pub const IPV4_HEADER_LEN: usize = 20;
/// Default time to live for packets sent by the kernel.
pub const DEFAULT_TTL: u8 = 64;

/// Parsed IPv4 header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv4Header {
    /// Protocol number (ICMP, UDP, TCP).
    pub protocol: u8,
    /// Source address.
    pub src: Ipv4Addr,
    /// Destination address.
    pub dst: Ipv4Addr,
    /// Time to live.
    pub ttl: u8,
    /// Identification field.
    pub identification: u16,
    /// Total length from the header.
    pub total_len: usize,
    /// Header length (>= 20, multiple of 4).
    pub header_len: usize,
}

/// Parse and validate an IPv4 packet. Fragments are rejected (`None`).
pub fn parse(packet: &[u8]) -> Option<Ipv4Header> {
    if packet.len() < IPV4_HEADER_LEN {
        return None;
    }
    let version_ihl = packet[0];
    if version_ihl >> 4 != 4 {
        return None;
    }
    let header_len = usize::from(version_ihl & 0x0F) * 4;
    if header_len < IPV4_HEADER_LEN || packet.len() < header_len {
        return None;
    }
    let total_len = usize::from(u16::from_be_bytes([packet[2], packet[3]]));
    if total_len < header_len || total_len > packet.len() {
        return None;
    }
    if !checksum_valid(&packet[..header_len]) {
        return None;
    }
    let flags_fragment = u16::from_be_bytes([packet[6], packet[7]]);
    // Reject More Fragments and non-zero fragment offsets.
    if flags_fragment & 0x2000 != 0 || flags_fragment & 0x1FFF != 0 {
        return None;
    }
    let ttl = packet[8];
    if ttl == 0 {
        return None;
    }
    Some(Ipv4Header {
        protocol: packet[9],
        src: Ipv4Addr([packet[12], packet[13], packet[14], packet[15]]),
        dst: Ipv4Addr([packet[16], packet[17], packet[18], packet[19]]),
        ttl,
        identification: u16::from_be_bytes([packet[4], packet[5]]),
        total_len,
        header_len,
    })
}

/// Payload bytes of a packet accepted by [`parse`].
pub fn payload<'a>(packet: &'a [u8], header: &Ipv4Header) -> &'a [u8] {
    &packet[header.header_len..header.total_len]
}

/// Build an IPv4 packet with a 20-byte header and `payload`.
///
/// Returns the total packet length (header + payload).
pub fn build(
    out: &mut [u8],
    protocol: u8,
    src: Ipv4Addr,
    dst: Ipv4Addr,
    ttl: u8,
    identification: u16,
    payload: &[u8],
) -> Option<usize> {
    let total_len = IPV4_HEADER_LEN + payload.len();
    if total_len > u16::MAX as usize || out.len() < total_len {
        return None;
    }
    out[..total_len].fill(0);
    out[0] = 0x45;
    out[1] = 0;
    out[2..4].copy_from_slice(&(total_len as u16).to_be_bytes());
    out[4..6].copy_from_slice(&identification.to_be_bytes());
    // Don't fragment.
    out[6..8].copy_from_slice(&0x4000u16.to_be_bytes());
    out[8] = ttl;
    out[9] = protocol;
    out[12..16].copy_from_slice(&src.0);
    out[16..20].copy_from_slice(&dst.0);
    let header_checksum = checksum(&out[..IPV4_HEADER_LEN]);
    out[10..12].copy_from_slice(&header_checksum.to_be_bytes());
    out[IPV4_HEADER_LEN..total_len].copy_from_slice(payload);
    Some(total_len)
}
