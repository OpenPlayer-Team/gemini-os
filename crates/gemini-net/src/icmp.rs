//! ICMP echo request and reply.

use crate::checksum;

/// ICMP type: echo reply.
pub const ECHO_REPLY: u8 = 0;
/// ICMP type: echo request.
pub const ECHO_REQUEST: u8 = 8;
/// Length of the ICMP echo header.
pub const ICMP_HEADER_LEN: usize = 8;

/// Parsed ICMP echo message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcmpEcho {
    /// Type (0 reply, 8 request).
    pub kind: u8,
    /// Identifier.
    pub id: u16,
    /// Sequence number.
    pub seq: u16,
    /// Data bytes after the 8-byte header.
    pub data_len: usize,
}

/// Build an ICMP echo request or reply with `data`.
pub fn build_echo(out: &mut [u8], kind: u8, id: u16, seq: u16, data: &[u8]) -> Option<usize> {
    let len = ICMP_HEADER_LEN + data.len();
    if out.len() < len {
        return None;
    }
    out[..len].fill(0);
    out[0] = kind;
    out[1] = 0;
    out[4..6].copy_from_slice(&id.to_be_bytes());
    out[6..8].copy_from_slice(&seq.to_be_bytes());
    out[ICMP_HEADER_LEN..len].copy_from_slice(data);
    let sum = checksum(&out[..len]);
    out[2..4].copy_from_slice(&sum.to_be_bytes());
    Some(len)
}

/// Parse an ICMP echo request or reply with a valid checksum.
pub fn parse_echo(packet: &[u8]) -> Option<IcmpEcho> {
    if packet.len() < ICMP_HEADER_LEN {
        return None;
    }
    let kind = packet[0];
    if kind != ECHO_REPLY && kind != ECHO_REQUEST {
        return None;
    }
    if packet[1] != 0 || !crate::checksum_valid(packet) {
        return None;
    }
    Some(IcmpEcho {
        kind,
        id: u16::from_be_bytes([packet[4], packet[5]]),
        seq: u16::from_be_bytes([packet[6], packet[7]]),
        data_len: packet.len() - ICMP_HEADER_LEN,
    })
}
