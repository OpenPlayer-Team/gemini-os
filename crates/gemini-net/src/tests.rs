use super::*;
use crate::arp::{ArpTable, OP_REPLY, OP_REQUEST};
use crate::dhcp::{DHCP_MIN_MESSAGE, MSG_ACK, MSG_DISCOVER, MSG_OFFER, MSG_REQUEST};
use crate::dns::{self, DNS_HEADER_LEN};
use crate::eth::{ETH_MIN_FRAME, ETHERTYPE_ARP, ETHERTYPE_IPV4};
use crate::firewall::{Firewall, MAX_RULES};
use crate::icmp::{ECHO_REPLY, ECHO_REQUEST};
use crate::tcp::{FLAG_ACK, FLAG_FIN, FLAG_PSH, FLAG_SYN};
use std::format;
use std::vec::Vec;

const A: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
const B: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);

#[test]
fn parses_and_formats_ipv4_addresses() {
    assert_eq!(Ipv4Addr::parse("10.0.2.15"), Some(A));
    assert_eq!(
        Ipv4Addr::parse("255.255.255.255"),
        Some(Ipv4Addr::BROADCAST)
    );
    assert_eq!(Ipv4Addr::parse("0.0.0.0"), Some(Ipv4Addr::UNSPECIFIED));
    assert_eq!(format!("{A}"), "10.0.2.15");
    assert_eq!(Ipv4Addr::parse("256.0.0.1"), None);
    assert_eq!(Ipv4Addr::parse("10.0.2"), None);
    assert_eq!(Ipv4Addr::parse("10.0.2.15.1"), None);
    assert_eq!(Ipv4Addr::parse("10.0.2."), None);
    assert_eq!(Ipv4Addr::parse("a.b.c.d"), None);
    assert_eq!(Ipv4Addr::parse(""), None);
    assert_eq!(A.octets(), [10, 0, 2, 15]);
}

#[test]
fn subnet_helpers_and_masks() {
    let mask = Ipv4Addr::NETMASK_24;
    assert_eq!(Ipv4Addr::prefix_from_mask(mask), Some(24));
    assert_eq!(Ipv4Addr::prefix_from_mask(Ipv4Addr::BROADCAST), Some(32));
    assert_eq!(Ipv4Addr::prefix_from_mask(Ipv4Addr::UNSPECIFIED), Some(0));
    assert_eq!(
        Ipv4Addr::prefix_from_mask(Ipv4Addr::new(255, 0, 255, 0)),
        None
    );
    assert!(A.same_subnet(B, mask));
    assert!(Ipv4Addr::new(10, 0, 2, 255).is_subnet_broadcast(mask));
    assert!(!A.is_subnet_broadcast(mask));
    assert!(Ipv4Addr::new(255, 255, 255, 255).is_limited_broadcast());
    assert!(Ipv4Addr::UNSPECIFIED.is_unspecified());
}

#[test]
fn computes_and_validates_internet_checksums() {
    // Classic IPv4 header example (checksum field zeroed).
    let header = [
        0x45, 0x00, 0x00, 0x73, 0x00, 0x00, 0x40, 0x00, 0x40, 0x11, 0x00, 0x00, 0xc0, 0xa8, 0x00,
        0x01, 0xc0, 0xa8, 0x00, 0xc7,
    ];
    let sum = checksum(&header);
    assert_eq!(sum, 0xB861);
    let mut with_sum = header;
    with_sum[10..12].copy_from_slice(&sum.to_be_bytes());
    assert!(checksum_valid(&with_sum));
    // Odd length data.
    let odd = [0x01u8, 0x02, 0x03];
    let sum = checksum(&odd);
    let mut padded = [0u8; 6];
    padded[..3].copy_from_slice(&odd);
    padded[4..6].copy_from_slice(&sum.to_be_bytes());
    assert!(checksum_valid(&padded));
}

#[test]
fn ethernet_roundtrip_and_broadcast() {
    let src = [0x02, 0, 0, 0, 0, 1];
    let dst = [0x02, 0, 0, 0, 0, 2];
    let mut frame = [0u8; ETH_MIN_FRAME];
    assert_eq!(
        eth::write_header(&mut frame, dst, src, ETHERTYPE_IPV4),
        Some(14)
    );
    frame[14..18].copy_from_slice(&[1, 2, 3, 4]);
    let parsed = eth::parse(&frame).expect("parse");
    assert_eq!(parsed.dst, dst);
    assert_eq!(parsed.src, src);
    assert_eq!(parsed.ethertype, ETHERTYPE_IPV4);
    assert_eq!(&parsed.payload[..4], &[1, 2, 3, 4]);
    assert!(!eth::is_broadcast(&parsed));
    assert!(eth::parse(&[0u8; 13]).is_none());
    let mut frame = [0xFFu8; 14];
    frame[12..14].copy_from_slice(&ETHERTYPE_ARP.to_be_bytes());
    let parsed = eth::parse(&frame).expect("parse broadcast");
    assert!(eth::is_broadcast(&parsed));
    assert!(mac_is_broadcast(&BROADCAST_MAC));
    assert!(!mac_is_broadcast(&src));
    assert_eq!(
        eth::write_header(&mut [0u8; 5], dst, src, ETHERTYPE_ARP),
        None
    );
}

#[test]
fn ipv4_build_parse_roundtrip_and_rejections() {
    let payload = [0xAAu8; 20];
    let mut packet = [0u8; 64];
    let len = ipv4::build(&mut packet, IPPROTO_UDP, A, B, 64, 0x1234, &payload).expect("build");
    assert_eq!(len, 40);
    let header = ipv4::parse(&packet[..len]).expect("parse");
    assert_eq!(header.protocol, IPPROTO_UDP);
    assert_eq!(header.src, A);
    assert_eq!(header.dst, B);
    assert_eq!(header.ttl, 64);
    assert_eq!(header.identification, 0x1234);
    assert_eq!(header.total_len, 40);
    assert_eq!(header.header_len, 20);
    assert_eq!(ipv4::payload(&packet[..len], &header), &payload);
    // Bad header checksum.
    let mut corrupted = packet;
    corrupted[10] ^= 0x01;
    assert!(ipv4::parse(&corrupted[..len]).is_none());
    // Unsupported version.
    let mut wrong_version = packet;
    wrong_version[0] = 0x65;
    // Recompute checksum so only the version is wrong.
    wrong_version[10] = 0;
    wrong_version[11] = 0;
    let sum = checksum(&wrong_version[..20]);
    wrong_version[10..12].copy_from_slice(&sum.to_be_bytes());
    assert!(ipv4::parse(&wrong_version[..len]).is_none());
    // Fragmented packets are rejected.
    let mut fragmented = packet;
    fragmented[6..8].copy_from_slice(&0x2000u16.to_be_bytes());
    fragmented[10] = 0;
    fragmented[11] = 0;
    let sum = checksum(&fragmented[..20]);
    fragmented[10..12].copy_from_slice(&sum.to_be_bytes());
    assert!(ipv4::parse(&fragmented[..len]).is_none());
    // Truncated total length.
    let mut short = packet;
    short[2..4].copy_from_slice(&60u16.to_be_bytes());
    short[10] = 0;
    short[11] = 0;
    let sum = checksum(&short[..20]);
    short[10..12].copy_from_slice(&sum.to_be_bytes());
    assert!(ipv4::parse(&short[..len]).is_none());
    assert!(ipv4::parse(&packet[..19]).is_none());
}

#[test]
fn arp_roundtrip_and_cache() {
    let src = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
    let target = [0x52, 0x55, 0x0A, 0x00, 0x02, 0x02];
    let mut payload = [0u8; 28];
    let len = arp::build(&mut payload, OP_REQUEST, src, A, [0; 6], B).expect("build");
    assert_eq!(len, 28);
    let parsed = arp::parse(&payload).expect("parse");
    assert_eq!(parsed.op, OP_REQUEST);
    assert_eq!(parsed.sender_mac, src);
    assert_eq!(parsed.sender_ip, A);
    assert_eq!(parsed.target_mac, [0; 6]);
    assert_eq!(parsed.target_ip, B);
    let mut reply = [0u8; 28];
    arp::build(&mut reply, OP_REPLY, target, B, src, A).expect("build reply");
    let parsed = arp::parse(&reply).expect("parse reply");
    assert_eq!(parsed.op, OP_REPLY);
    assert_eq!(parsed.sender_mac, target);
    let mut bad = reply;
    bad[0] = 2;
    assert!(arp::parse(&bad).is_none());
    assert!(arp::parse(&reply[..27]).is_none());
    let mut table = ArpTable::new();
    assert!(table.is_empty());
    table.insert(A, src);
    table.insert(B, target);
    assert_eq!(table.len(), 2);
    assert_eq!(table.lookup(A), Some(src));
    table.insert(A, target);
    assert_eq!(table.lookup(A), Some(target));
    assert_eq!(table.len(), 2);
    table.insert(Ipv4Addr::UNSPECIFIED, src);
    table.insert(Ipv4Addr::BROADCAST, src);
    assert_eq!(table.len(), 2);
    for index in 0..12u8 {
        table.insert(Ipv4Addr::new(192, 168, 0, index + 1), src);
    }
    assert_eq!(table.len(), 8);
    // Round-robin replacement evicts the oldest entries first.
    assert_eq!(table.lookup(Ipv4Addr::new(192, 168, 0, 12)), Some(src));
    assert_eq!(table.lookup(A), None);
    assert_eq!(table.lookup(B), None);
    table.clear();
    assert!(table.is_empty());
}

#[test]
fn icmp_echo_roundtrip() {
    let data = *b"gemini-os-ping-data";
    let mut packet = [0u8; 64];
    let len = icmp::build_echo(&mut packet, ECHO_REQUEST, 0x4745, 7, &data).expect("build");
    assert_eq!(len, 8 + data.len());
    let parsed = icmp::parse_echo(&packet[..len]).expect("parse");
    assert_eq!(parsed.kind, ECHO_REQUEST);
    assert_eq!(parsed.id, 0x4745);
    assert_eq!(parsed.seq, 7);
    assert_eq!(parsed.data_len, data.len());
    let mut corrupted = packet;
    corrupted[10] ^= 0x80;
    assert!(icmp::parse_echo(&corrupted[..len]).is_none());
    let mut reply = [0u8; 64];
    let len = icmp::build_echo(&mut reply, ECHO_REPLY, 0x4745, 7, &data).expect("build reply");
    let parsed = icmp::parse_echo(&reply[..len]).expect("parse reply");
    assert_eq!(parsed.kind, ECHO_REPLY);
    let wrong = [1u8, 0, 0, 0, 0, 0, 0, 0];
    assert!(icmp::parse_echo(&wrong).is_none());
}

#[test]
fn udp_roundtrip_and_checksum_checks() {
    let payload = b"hello udp";
    let mut datagram = [0u8; 64];
    let len = udp::build(&mut datagram, A, B, 53000, 53, payload).expect("build");
    assert_eq!(len, 8 + payload.len());
    let parsed = udp::parse(A, B, &datagram[..len]).expect("parse");
    assert_eq!(parsed.src_port, 53000);
    assert_eq!(parsed.dst_port, 53);
    assert_eq!(parsed.payload, payload);
    let mut corrupted = datagram;
    corrupted[8] ^= 0x40;
    assert!(udp::parse(A, B, &corrupted[..len]).is_none());
    // Different source address invalidates the pseudo-header checksum.
    assert!(udp::parse(B, B, &datagram[..len]).is_none());
    // Checksum zero means "not computed" and is accepted.
    let mut zero = datagram;
    zero[6] = 0;
    zero[7] = 0;
    assert!(udp::parse(A, B, &zero[..len]).is_some());
    // Length field larger than the packet is rejected.
    let mut bad_len = datagram;
    bad_len[4] = 0x01;
    bad_len[5] = 0x00;
    assert!(udp::parse(A, B, &bad_len[..len]).is_none());
    assert!(udp::parse(A, B, &datagram[..7]).is_none());
}

#[test]
fn tcp_segment_roundtrip_and_sequence_helpers() {
    let payload = b"GET / HTTP/1.0\r\n\r\n";
    let mut segment = [0u8; 128];
    let len = tcp::build(
        &mut segment,
        A,
        B,
        49152,
        8080,
        1000,
        2000,
        FLAG_PSH | FLAG_ACK,
        tcp::DEFAULT_WINDOW,
        payload,
    )
    .expect("build");
    assert_eq!(len, 20 + payload.len());
    let parsed = tcp::parse(A, B, &segment[..len]).expect("parse");
    assert_eq!(parsed.src_port, 49152);
    assert_eq!(parsed.dst_port, 8080);
    assert_eq!(parsed.seq, 1000);
    assert_eq!(parsed.ack, 2000);
    assert_eq!(parsed.flags, FLAG_PSH | FLAG_ACK);
    assert_eq!(parsed.window, tcp::DEFAULT_WINDOW);
    assert_eq!(parsed.payload, payload);
    let mut corrupted = segment;
    corrupted[0] ^= 0xFF;
    assert!(tcp::parse(A, B, &corrupted[..len]).is_none());
    // SYN and FIN without payload.
    let mut syn = [0u8; 32];
    let len = tcp::build(&mut syn, A, B, 1, 2, 5, 0, FLAG_SYN, 4096, &[]).expect("syn");
    assert_eq!(len, 20);
    let parsed = tcp::parse(A, B, &syn[..len]).expect("parse syn");
    assert_eq!(parsed.flags, FLAG_SYN);
    assert_eq!(parsed.payload.len(), 0);
    let mut fin = [0u8; 32];
    tcp::build(&mut fin, A, B, 1, 2, 6, 3, FLAG_FIN | FLAG_ACK, 4096, &[]).expect("fin");
    let parsed = tcp::parse(A, B, &fin[..20]).expect("parse fin");
    assert_eq!(parsed.flags, FLAG_FIN | FLAG_ACK);
    // 32-bit sequence wraparound.
    assert!(tcp::seq_before(0xFFFF_FFFE, 0xFFFF_FFFF));
    assert!(tcp::seq_before(0xFFFF_FFFF, 0));
    assert!(!tcp::seq_before(0, 0xFFFF_FFFF));
    assert!(tcp::seq_before_eq(10, 10));
    assert!(!tcp::seq_before_eq(11, 10));
}

#[test]
fn dhcp_discover_and_request_building() {
    let mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
    let mut packet = [0u8; DHCP_MIN_MESSAGE];
    let len = dhcp::build(&mut packet, MSG_DISCOVER, 0x1122_3344, mac, None, None).expect("build");
    assert_eq!(len, DHCP_MIN_MESSAGE);
    assert_eq!(packet[0], 1);
    assert_eq!(packet[1], 1);
    assert_eq!(packet[2], 6);
    assert_eq!(&packet[4..8], &0x1122_3344u32.to_be_bytes());
    assert_eq!(&packet[10..12], &0x8000u16.to_be_bytes());
    assert_eq!(&packet[28..34], &mac);
    assert_eq!(&packet[236..240], &dhcp::MAGIC_COOKIE);
    assert_eq!(&packet[240..243], &[53, 1, MSG_DISCOVER]);
    let tail = &packet[243..];
    assert!(tail.contains(&255));
    let mut request = [0u8; DHCP_MIN_MESSAGE];
    let len = dhcp::build(
        &mut request,
        MSG_REQUEST,
        0x1122_3344,
        mac,
        Some(A),
        Some(B),
    )
    .expect("build request");
    assert_eq!(len, DHCP_MIN_MESSAGE);
    assert_eq!(&request[240..243], &[53, 1, MSG_REQUEST]);
    assert_eq!(&request[243..249], &[50, 4, 10, 0, 2, 15]);
    assert_eq!(&request[249..255], &[54, 4, 10, 0, 2, 2]);
    assert_eq!(&request[255..260], &[55, 3, 1, 3, 6]);
    assert_eq!(request[260], 255);
    assert!(dhcp::build(&mut [0u8; 100], MSG_DISCOVER, 1, mac, None, None).is_none());
}

#[test]
fn dhcp_parses_offer_and_ack_options() {
    let mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
    let mut reply = [0u8; DHCP_MIN_MESSAGE];
    reply[0] = 2;
    reply[1] = 1;
    reply[2] = 6;
    reply[4..8].copy_from_slice(&0x5566_7788u32.to_be_bytes());
    reply[16..20].copy_from_slice(&A.0);
    reply[20..24].copy_from_slice(&B.0);
    reply[28..34].copy_from_slice(&mac);
    reply[236..240].copy_from_slice(&dhcp::MAGIC_COOKIE);
    let options: &[u8] = &[
        53, 1, MSG_OFFER, 54, 4, 10, 0, 2, 2, 1, 4, 255, 255, 255, 0, 3, 4, 10, 0, 2, 2, 6, 4, 10,
        0, 2, 3, 51, 4, 0, 0, 0x51, 0x80, 255,
    ];
    reply[240..240 + options.len()].copy_from_slice(options);
    let parsed = dhcp::parse(&reply).expect("parse offer");
    assert_eq!(parsed.op, 2);
    assert_eq!(parsed.xid, 0x5566_7788);
    assert_eq!(parsed.yiaddr, A);
    assert_eq!(parsed.chaddr, mac);
    assert_eq!(parsed.siaddr, B);
    assert_eq!(parsed.msg_type, Some(MSG_OFFER));
    assert_eq!(parsed.server_id, Some(B));
    assert_eq!(parsed.subnet, Some(Ipv4Addr::NETMASK_24));
    assert_eq!(parsed.router, Some(B));
    assert_eq!(parsed.dns, Some(Ipv4Addr::new(10, 0, 2, 3)));
    assert_eq!(parsed.lease, Some(0x5180));
    // Change the message type to ACK.
    let ack_pos = 240 + 2;
    reply[ack_pos] = MSG_ACK;
    assert_eq!(
        dhcp::parse(&reply).expect("parse ack").msg_type,
        Some(MSG_ACK)
    );
    // Wrong BOOTP opcode, bad cookie, truncated option.
    let mut bad = reply;
    bad[0] = 1;
    assert!(dhcp::parse(&bad).is_none());
    let mut bad = reply;
    bad[236] = 0;
    assert!(dhcp::parse(&bad).is_none());
    let mut truncated = [0u8; 244];
    truncated[..240].copy_from_slice(&reply[..240]);
    truncated[240] = 53;
    truncated[241] = 5;
    truncated[242] = MSG_OFFER;
    assert!(dhcp::parse(&truncated).is_none());
    assert!(dhcp::parse(&reply[..239]).is_none());
}

#[test]
fn builds_and_parses_dns_queries() {
    let mut query = [0u8; 128];
    let len = dns::build_query(&mut query, 0x1234, "example.com").expect("query");
    assert_eq!(&query[0..2], &0x1234u16.to_be_bytes());
    assert_eq!(&query[2..4], &0x0100u16.to_be_bytes());
    assert_eq!(&query[4..6], &1u16.to_be_bytes());
    assert_eq!(&query[6..12], &[0, 0, 0, 0, 0, 0]);
    let expected = [
        7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1,
    ];
    assert_eq!(&query[DNS_HEADER_LEN..len], &expected);
    assert_eq!(len, DNS_HEADER_LEN + expected.len());
    let mut trailing = [0u8; 128];
    let len2 = dns::build_query(&mut trailing, 1, "example.com.").expect("trailing dot");
    assert_eq!(&trailing[DNS_HEADER_LEN..len2], &expected);
    assert!(dns::build_query(&mut query, 1, "").is_none());
    assert!(dns::build_query(&mut query, 1, "bad name.com").is_none());
    assert!(dns::build_query(&mut query, 1, "a..b").is_none());
    assert!(dns::build_query(&mut query, 1, ".example.com").is_none());
    assert!(dns::build_query(&mut [0u8; 20], 1, "example.com").is_none());
}

#[test]
fn parses_dns_a_response_with_compression_and_cname() {
    let mut response: Vec<u8> = Vec::new();
    response.extend_from_slice(&0x1234u16.to_be_bytes());
    response.extend_from_slice(&0x8180u16.to_be_bytes());
    response.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    response.extend_from_slice(&2u16.to_be_bytes()); // ANCOUNT
    response.extend_from_slice(&[0, 0, 0, 0]);
    response.extend_from_slice(&[
        7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1,
    ]);
    // Answer 1: CNAME pointing to the question name (compression pointer).
    response.extend_from_slice(&[0xC0, 0x0C]);
    response.extend_from_slice(&5u16.to_be_bytes());
    response.extend_from_slice(&1u16.to_be_bytes());
    response.extend_from_slice(&60u32.to_be_bytes());
    response.extend_from_slice(&2u16.to_be_bytes());
    response.extend_from_slice(&[0xC0, 0x0C]);
    // Answer 2: A record 93.184.216.34.
    response.extend_from_slice(&[0xC0, 0x0C]);
    response.extend_from_slice(&1u16.to_be_bytes());
    response.extend_from_slice(&1u16.to_be_bytes());
    response.extend_from_slice(&90u32.to_be_bytes());
    response.extend_from_slice(&4u16.to_be_bytes());
    response.extend_from_slice(&[93, 184, 216, 34]);
    let answer = dns::parse_a_response(&response, 0x1234).expect("parse dns");
    assert_eq!(answer.ip, Ipv4Addr::new(93, 184, 216, 34));
    assert_eq!(answer.ttl, 90);
    assert!(dns::parse_a_response(&response, 0x9999).is_none());
    // NXDOMAIN (RCODE 3).
    let mut nxdomain = response.clone();
    nxdomain[3] = 0x83;
    assert!(dns::parse_a_response(&nxdomain, 0x1234).is_none());
    // Not a response.
    let mut question = response.clone();
    question[2] = 0x01;
    assert!(dns::parse_a_response(&question, 0x1234).is_none());
    // Truncated record.
    assert!(dns::parse_a_response(&response[..response.len() - 1], 0x1234).is_none());
    // Response without A records.
    let mut empty: Vec<u8> = Vec::new();
    empty.extend_from_slice(&1u16.to_be_bytes());
    empty.extend_from_slice(&0x8180u16.to_be_bytes());
    empty.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]);
    assert!(dns::parse_a_response(&empty, 1).is_none());
}

#[test]
fn firewall_rules_order_counters_and_capacity() {
    let mut fw = Firewall::new();
    assert!(fw.rules().is_empty());
    assert!(fw.check(IPPROTO_TCP, 8080));
    assert_eq!(fw.allowed, 1);
    assert_eq!(fw.blocked, 0);
    assert!(fw.add_rule(IPPROTO_TCP, 8080, false));
    assert!(!fw.check(IPPROTO_TCP, 8080));
    assert_eq!(fw.blocked, 1);
    assert!(fw.check(IPPROTO_TCP, 22));
    assert!(fw.check(IPPROTO_UDP, 8080));
    assert!(fw.check(IPPROTO_ICMP, 0));
    // Replacing a rule keeps its position.
    assert!(fw.add_rule(IPPROTO_TCP, 8080, true));
    assert_eq!(fw.rules().len(), 1);
    assert!(fw.check(IPPROTO_TCP, 8080));
    assert!(fw.remove_rule(IPPROTO_TCP, 8080));
    assert!(!fw.remove_rule(IPPROTO_TCP, 8080));
    for index in 0..MAX_RULES {
        assert!(fw.add_rule(IPPROTO_TCP, 1000 + index as u16, false));
    }
    assert!(!fw.add_rule(IPPROTO_TCP, 9999, false));
    assert_eq!(fw.rules().len(), MAX_RULES);
    let before = fw.blocked;
    assert!(!fw.check(IPPROTO_TCP, 1000));
    assert_eq!(fw.blocked, before + 1);
    assert!(fw.add_rule(IPPROTO_TCP, 1000, true));
    assert_eq!(fw.rules().len(), MAX_RULES);
    assert!(fw.check(IPPROTO_TCP, 1000));
}
