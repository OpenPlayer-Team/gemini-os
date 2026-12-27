//! UDP datagrams over IPv4.

use crate::{Ipv4Addr, transport_checksum};

/// Length of a UDP header.
pub const UDP_HEADER_LEN: usize = 8;

/// Parsed UDP datagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UdpDatagram<'a> {
    /// Source port.
    pub src_port: u16,
    /// Destination port.
    pub dst_port: u16,
    /// Payload after the 8-byte header.
    pub payload: &'a [u8],
}

/// Parse and validate a UDP datagram. A checksum of zero means "not computed"
/// and is accepted for IPv4.
pub fn parse<'a>(src: Ipv4Addr, dst: Ipv4Addr, packet: &'a [u8]) -> Option<UdpDatagram<'a>> {
    if packet.len() < UDP_HEADER_LEN {
        return None;
    }
    let src_port = u16::from_be_bytes([packet[0], packet[1]]);
    let dst_port = u16::from_be_bytes([packet[2], packet[3]]);
    let length = usize::from(u16::from_be_bytes([packet[4], packet[5]]));
    let checksum = u16::from_be_bytes([packet[6], packet[7]]);
    if length < UDP_HEADER_LEN || length > packet.len() {
        return None;
    }
    if checksum != 0 {
        let data = &packet[..length];
        let sum = transport_checksum(src, dst, crate::IPPROTO_UDP, data);
        if sum != 0 {
            return None;
        }
    }
    Some(UdpDatagram {
        src_port,
        dst_port,
        payload: &packet[UDP_HEADER_LEN..length],
    })
}

/// Build a UDP datagram (header + payload) with a valid checksum.
pub fn build(
    out: &mut [u8],
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Option<usize> {
    let length = UDP_HEADER_LEN + payload.len();
    if length > u16::MAX as usize || out.len() < length {
        return None;
    }
    out[..length].fill(0);
    out[0..2].copy_from_slice(&src_port.to_be_bytes());
    out[2..4].copy_from_slice(&dst_port.to_be_bytes());
    out[4..6].copy_from_slice(&(length as u16).to_be_bytes());
    out[8..length].copy_from_slice(payload);
    let mut sum = transport_checksum(src_ip, dst_ip, crate::IPPROTO_UDP, &out[..length]);
    if sum == 0 {
        // A transmitted zero checksum means "no checksum" in IPv4 UDP.
        sum = 0xFFFF;
    }
    out[6..8].copy_from_slice(&sum.to_be_bytes());
    Some(length)
}
