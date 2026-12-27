//! TCP segment header parsing and building over IPv4 (no options).

use crate::{Ipv4Addr, transport_checksum};

/// Length of a TCP header without options.
pub const TCP_HEADER_LEN: usize = 20;
/// FIN flag.
pub const FLAG_FIN: u8 = 0x01;
/// SYN flag.
pub const FLAG_SYN: u8 = 0x02;
/// RST flag.
pub const FLAG_RST: u8 = 0x04;
/// PSH flag.
pub const FLAG_PSH: u8 = 0x08;
/// ACK flag.
pub const FLAG_ACK: u8 = 0x10;
/// Default receive window advertised by the kernel stack.
pub const DEFAULT_WINDOW: u16 = 4096;

/// Parsed TCP segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpSegment<'a> {
    /// Source port.
    pub src_port: u16,
    /// Destination port.
    pub dst_port: u16,
    /// Sequence number.
    pub seq: u32,
    /// Acknowledgment number.
    pub ack: u32,
    /// Control flags.
    pub flags: u8,
    /// Advertised window.
    pub window: u16,
    /// Payload after the header.
    pub payload: &'a [u8],
}

/// True when `seq` is before `other` in 32-bit sequence space.
pub fn seq_before(seq: u32, other: u32) -> bool {
    (other.wrapping_sub(seq) as i32) > 0
}

/// True when `seq` is before or equal to `other`.
pub fn seq_before_eq(seq: u32, other: u32) -> bool {
    seq == other || seq_before(seq, other)
}

/// Parse and validate a TCP segment (checksum included).
pub fn parse<'a>(src: Ipv4Addr, dst: Ipv4Addr, packet: &'a [u8]) -> Option<TcpSegment<'a>> {
    if packet.len() < TCP_HEADER_LEN {
        return None;
    }
    let header_len = usize::from(packet[12] >> 4) * 4;
    if header_len < TCP_HEADER_LEN || header_len > packet.len() {
        return None;
    }
    if transport_checksum(src, dst, crate::IPPROTO_TCP, packet) != 0 {
        return None;
    }
    Some(TcpSegment {
        src_port: u16::from_be_bytes([packet[0], packet[1]]),
        dst_port: u16::from_be_bytes([packet[2], packet[3]]),
        seq: u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]),
        ack: u32::from_be_bytes([packet[8], packet[9], packet[10], packet[11]]),
        flags: packet[13],
        window: u16::from_be_bytes([packet[14], packet[15]]),
        payload: &packet[header_len..],
    })
}

/// Build a TCP segment with a 20-byte header and `payload`.
#[allow(clippy::too_many_arguments)]
pub fn build(
    out: &mut [u8],
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    window: u16,
    payload: &[u8],
) -> Option<usize> {
    let len = TCP_HEADER_LEN + payload.len();
    if len > u16::MAX as usize || out.len() < len {
        return None;
    }
    out[..len].fill(0);
    out[0..2].copy_from_slice(&src_port.to_be_bytes());
    out[2..4].copy_from_slice(&dst_port.to_be_bytes());
    out[4..8].copy_from_slice(&seq.to_be_bytes());
    out[8..12].copy_from_slice(&ack.to_be_bytes());
    out[12] = 5 << 4;
    out[13] = flags;
    out[14..16].copy_from_slice(&window.to_be_bytes());
    out[TCP_HEADER_LEN..len].copy_from_slice(payload);
    let sum = transport_checksum(src_ip, dst_ip, crate::IPPROTO_TCP, &out[..len]);
    out[16..18].copy_from_slice(&sum.to_be_bytes());
    Some(len)
}
