//! Ethernet II framing.

use crate::{MacAddr, mac_is_broadcast};

/// Length of an Ethernet II header in bytes.
pub const ETH_HEADER_LEN: usize = 14;
/// EtherType for IPv4.
pub const ETHERTYPE_IPV4: u16 = 0x0800;
/// EtherType for ARP.
pub const ETHERTYPE_ARP: u16 = 0x0806;
/// Minimum frame length sent on the wire without FCS (padded by the sender).
pub const ETH_MIN_FRAME: usize = 60;

/// Parsed Ethernet II header and payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EthFrame<'a> {
    /// Destination MAC.
    pub dst: MacAddr,
    /// Source MAC.
    pub src: MacAddr,
    /// EtherType (ARP or IPv4).
    pub ethertype: u16,
    /// Bytes after the 14-byte header.
    pub payload: &'a [u8],
}

/// Parse an Ethernet II frame.
pub fn parse(frame: &[u8]) -> Option<EthFrame<'_>> {
    if frame.len() < ETH_HEADER_LEN {
        return None;
    }
    let mut dst = [0u8; 6];
    let mut src = [0u8; 6];
    dst.copy_from_slice(&frame[0..6]);
    src.copy_from_slice(&frame[6..12]);
    let ethertype = u16::from_be_bytes([frame[12], frame[13]]);
    Some(EthFrame {
        dst,
        src,
        ethertype,
        payload: &frame[ETH_HEADER_LEN..],
    })
}

/// Write an Ethernet II header into `out`.
pub fn write_header(out: &mut [u8], dst: MacAddr, src: MacAddr, ethertype: u16) -> Option<usize> {
    if out.len() < ETH_HEADER_LEN {
        return None;
    }
    out[0..6].copy_from_slice(&dst);
    out[6..12].copy_from_slice(&src);
    out[12..14].copy_from_slice(&ethertype.to_be_bytes());
    Some(ETH_HEADER_LEN)
}

/// True when the frame is a broadcast frame.
pub fn is_broadcast(frame: &EthFrame<'_>) -> bool {
    mac_is_broadcast(&frame.dst)
}
