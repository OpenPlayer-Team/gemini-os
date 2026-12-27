//! DHCP client message building and parsing (IPv4, broadcast).

use crate::{Ipv4Addr, MacAddr};

/// BOOTP fixed header length.
pub const BOOTP_FIXED_LEN: usize = 236;
/// DHCP magic cookie.
pub const MAGIC_COOKIE: [u8; 4] = [99, 130, 83, 99];
/// Minimal DHCP message length sent by the client (padded).
pub const DHCP_MIN_MESSAGE: usize = 300;
/// DHCP message type: DISCOVER.
pub const MSG_DISCOVER: u8 = 1;
/// DHCP message type: OFFER.
pub const MSG_OFFER: u8 = 2;
/// DHCP message type: REQUEST.
pub const MSG_REQUEST: u8 = 3;
/// DHCP message type: ACK.
pub const MSG_ACK: u8 = 5;
/// DHCP message type: NAK.
pub const MSG_NAK: u8 = 6;
/// Client UDP port.
pub const CLIENT_PORT: u16 = 68;
/// Server UDP port.
pub const SERVER_PORT: u16 = 67;

/// Parsed DHCP message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DhcpMessage {
    /// BOOTP opcode (2 = reply).
    pub op: u8,
    /// Transaction identifier.
    pub xid: u32,
    /// Your IP address (offered or assigned).
    pub yiaddr: Ipv4Addr,
    /// Client hardware address.
    pub chaddr: MacAddr,
    /// Server IP address.
    pub siaddr: Ipv4Addr,
    /// Option 53: message type.
    pub msg_type: Option<u8>,
    /// Option 54: server identifier.
    pub server_id: Option<Ipv4Addr>,
    /// Option 1: subnet mask.
    pub subnet: Option<Ipv4Addr>,
    /// Option 3: router.
    pub router: Option<Ipv4Addr>,
    /// Option 6: DNS server.
    pub dns: Option<Ipv4Addr>,
    /// Option 51: lease time in seconds.
    pub lease: Option<u32>,
}

fn option_ip(data: &[u8]) -> Ipv4Addr {
    Ipv4Addr([data[0], data[1], data[2], data[3]])
}

/// Build a DHCP DISCOVER or REQUEST message into `out`.
///
/// The message uses broadcast flags and asks for options 1 (subnet), 3
/// (router) and 6 (DNS). `requested_ip` and `server_id` are sent in REQUEST.
pub fn build(
    out: &mut [u8],
    msg_type: u8,
    xid: u32,
    mac: MacAddr,
    requested_ip: Option<Ipv4Addr>,
    server_id: Option<Ipv4Addr>,
) -> Option<usize> {
    if out.len() < DHCP_MIN_MESSAGE {
        return None;
    }
    out[..DHCP_MIN_MESSAGE].fill(0);
    out[0] = 1; // BOOTREQUEST
    out[1] = 1; // Ethernet
    out[2] = 6; // hardware address length
    out[3] = 0;
    out[4..8].copy_from_slice(&xid.to_be_bytes());
    out[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // broadcast
    out[28..34].copy_from_slice(&mac);
    out[BOOTP_FIXED_LEN..BOOTP_FIXED_LEN + 4].copy_from_slice(&MAGIC_COOKIE);
    let mut pos = BOOTP_FIXED_LEN + 4;
    out[pos] = 53;
    out[pos + 1] = 1;
    out[pos + 2] = msg_type;
    pos += 3;
    if let Some(ip) = requested_ip {
        out[pos] = 50;
        out[pos + 1] = 4;
        out[pos + 2..pos + 6].copy_from_slice(&ip.0);
        pos += 6;
    }
    if let Some(ip) = server_id {
        out[pos] = 54;
        out[pos + 1] = 4;
        out[pos + 2..pos + 6].copy_from_slice(&ip.0);
        pos += 6;
    }
    out[pos] = 55;
    out[pos + 1] = 3;
    out[pos + 2] = 1;
    out[pos + 3] = 3;
    out[pos + 4] = 6;
    pos += 5;
    out[pos] = 255;
    // Remaining bytes stay zero (padding to DHCP_MIN_MESSAGE).
    Some(DHCP_MIN_MESSAGE)
}

/// Parse a DHCP reply message. Returns `None` for malformed input.
pub fn parse(packet: &[u8]) -> Option<DhcpMessage> {
    if packet.len() < BOOTP_FIXED_LEN + 4 {
        return None;
    }
    if packet[0] != 2 {
        return None;
    }
    if packet[BOOTP_FIXED_LEN..BOOTP_FIXED_LEN + 4] != MAGIC_COOKIE {
        return None;
    }
    let mut chaddr = [0u8; 6];
    chaddr.copy_from_slice(&packet[28..34]);
    let mut message = DhcpMessage {
        op: packet[0],
        xid: u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]),
        yiaddr: Ipv4Addr([packet[16], packet[17], packet[18], packet[19]]),
        chaddr,
        siaddr: Ipv4Addr([packet[20], packet[21], packet[22], packet[23]]),
        msg_type: None,
        server_id: None,
        subnet: None,
        router: None,
        dns: None,
        lease: None,
    };
    let mut pos = BOOTP_FIXED_LEN + 4;
    while pos < packet.len() {
        let code = packet[pos];
        pos += 1;
        match code {
            0 => continue,
            255 => break,
            _ => {}
        }
        if pos >= packet.len() {
            return None;
        }
        let len = packet[pos] as usize;
        pos += 1;
        if pos + len > packet.len() {
            return None;
        }
        let value = &packet[pos..pos + len];
        match code {
            53 if len == 1 => message.msg_type = Some(value[0]),
            54 if len == 4 => message.server_id = Some(option_ip(value)),
            1 if len == 4 => message.subnet = Some(option_ip(value)),
            3 if len >= 4 => message.router = Some(option_ip(value)),
            6 if len >= 4 => message.dns = Some(option_ip(value)),
            51 if len == 4 => {
                message.lease = Some(u32::from_be_bytes([value[0], value[1], value[2], value[3]]));
            }
            _ => {}
        }
        pos += len;
    }
    Some(message)
}
