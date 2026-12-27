//! Minimal DNS client: A query builder and A-record response parser.

use crate::Ipv4Addr;

/// DNS server port.
pub const DNS_PORT: u16 = 53;
/// DNS header length.
pub const DNS_HEADER_LEN: usize = 12;
/// Maximum length of a DNS name in text form.
pub const MAX_NAME_LEN: usize = 253;

/// Build a recursive A query for `name` (for example `example.com`).
pub fn build_query(out: &mut [u8], id: u16, name: &str) -> Option<usize> {
    if name.is_empty() || name.len() > MAX_NAME_LEN || out.len() < DNS_HEADER_LEN + 5 {
        return None;
    }
    out[..DNS_HEADER_LEN].fill(0);
    out[0..2].copy_from_slice(&id.to_be_bytes());
    out[2..4].copy_from_slice(&0x0100u16.to_be_bytes()); // recursion desired
    out[4..6].copy_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    let mut pos = DNS_HEADER_LEN;
    let trimmed = name.strip_suffix('.').unwrap_or(name);
    for label in trimmed.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            return None;
        }
        for &byte in bytes {
            if !(byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
                return None;
            }
        }
        if pos + 1 + bytes.len() >= out.len() {
            return None;
        }
        out[pos] = bytes.len() as u8;
        out[pos + 1..pos + 1 + bytes.len()].copy_from_slice(bytes);
        pos += 1 + bytes.len();
    }
    if pos + 5 > out.len() {
        return None;
    }
    out[pos] = 0; // root label
    out[pos + 1..pos + 3].copy_from_slice(&1u16.to_be_bytes()); // QTYPE A
    out[pos + 3..pos + 5].copy_from_slice(&1u16.to_be_bytes()); // QCLASS IN
    Some(pos + 5)
}

/// Parsed A record answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DnsAnswer {
    /// IPv4 address.
    pub ip: Ipv4Addr,
    /// Time to live in seconds.
    pub ttl: u32,
}

fn be16(data: &[u8], offset: usize) -> Option<u16> {
    let hi = *data.get(offset)?;
    let lo = *data.get(offset + 1)?;
    Some(u16::from_be_bytes([hi, lo]))
}

fn skip_name(data: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        let len = *data.get(pos)?;
        match len & 0xC0 {
            0x00 => {
                pos += 1;
                if len == 0 {
                    return Some(pos);
                }
                pos += usize::from(len);
                if pos > data.len() {
                    return None;
                }
            }
            0xC0 => {
                if pos + 2 > data.len() {
                    return None;
                }
                return Some(pos + 2);
            }
            _ => return None,
        }
    }
}

/// Parse a DNS response to an A query with transaction `id`.
///
/// Returns the first A record when the response has no error.
pub fn parse_a_response(packet: &[u8], id: u16) -> Option<DnsAnswer> {
    if packet.len() < DNS_HEADER_LEN {
        return None;
    }
    if u16::from_be_bytes([packet[0], packet[1]]) != id {
        return None;
    }
    let flags = u16::from_be_bytes([packet[2], packet[3]]);
    if flags & 0x8000 == 0 || flags & 0x000F != 0 {
        return None;
    }
    let qdcount = usize::from(be16(packet, 4)?);
    let ancount = usize::from(be16(packet, 6)?);
    let mut pos = DNS_HEADER_LEN;
    for _ in 0..qdcount {
        pos = skip_name(packet, pos)?;
        pos += 4; // QTYPE + QCLASS
        if pos > packet.len() {
            return None;
        }
    }
    for _ in 0..ancount {
        pos = skip_name(packet, pos)?;
        let rtype = be16(packet, pos)?;
        let rclass = be16(packet, pos + 2)?;
        let ttl = u32::from_be_bytes([
            *packet.get(pos + 4)?,
            *packet.get(pos + 5)?,
            *packet.get(pos + 6)?,
            *packet.get(pos + 7)?,
        ]);
        let rdlen = usize::from(be16(packet, pos + 8)?);
        let rdata = pos + 10;
        if rdata + rdlen > packet.len() {
            return None;
        }
        if rtype == 1 && rclass == 1 && rdlen == 4 {
            return Some(DnsAnswer {
                ip: Ipv4Addr([
                    packet[rdata],
                    packet[rdata + 1],
                    packet[rdata + 2],
                    packet[rdata + 3],
                ]),
                ttl,
            });
        }
        pos = rdata + rdlen;
    }
    None
}
