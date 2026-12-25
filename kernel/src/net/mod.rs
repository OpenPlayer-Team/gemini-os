//! Networking subsystem (milestone 0.5).
//!
//! One Intel e1000 82540EM NIC driven by [`e1000`], a small IPv4 stack built
//! on the `gemini-net` crate (ARP, ICMP echo, UDP, TCP, DHCP, DNS, firewall)
//! and two services: an HTTP/1.0 server on TCP port 8080 and HTTP/1.0 client
//! downloads through `fetch`. Everything runs in kernel mode with polling:
//! the main loop calls [`poll`] on every timer wakeup and terminal commands
//! poll the NIC while they wait for replies.

mod e1000;

use core::fmt::{self, Write as _};

use gemini_net::arp::{self, ArpTable, OP_REPLY, OP_REQUEST};
use gemini_net::dhcp::{self, DhcpMessage};
use gemini_net::dns::{self, DnsAnswer};
use gemini_net::eth::{self, ETHERTYPE_ARP, ETHERTYPE_IPV4};
use gemini_net::firewall::{Firewall, FirewallRule, MAX_RULES};
use gemini_net::icmp;
use gemini_net::ipv4::{self, DEFAULT_TTL, Ipv4Header};
use gemini_net::tcp::{self, FLAG_ACK, FLAG_FIN, FLAG_PSH, FLAG_RST, FLAG_SYN, TcpSegment};
use gemini_net::udp;
use gemini_net::{BROADCAST_MAC, IPPROTO_ICMP, IPPROTO_TCP, IPPROTO_UDP, Ipv4Addr};

use crate::bootlog::FixedString;
use crate::pci;
use crate::sync::SyncUnsafeCell;
use crate::{console, timer};

/// TCP port of the in-guest HTTP service.
pub const SERVER_PORT: u16 = 8080;

const RX_BUFFER: usize = 2048;
const ARP_TIMEOUT_TICKS: u64 = 200;
const PING_TIMEOUT_TICKS: u64 = 100;
const DNS_TIMEOUT_TICKS: u64 = 150;
const DHPC_BOOT_TIMEOUT_TICKS: u64 = 200;
const CLIENT_DATA_MAX: usize = 2048;
const CLIENT_PORT_BASE: u16 = 49152;
const DNS_LOCAL_PORT: u16 = 53053;
const SERVER_REQUEST_MAX: usize = 512;
const PING_ID: u16 = 0x4745;
const PING_DATA: &[u8] = b"GEMINI-OS ping payload!!";
const RECENT_TICKS: u64 = 50;
const SOCKET_RX: usize = 16 * 1024;
const SOCKET_MSS: usize = 1200;
const SOCKET_SYN_RTO_TICKS: u64 = 20;
const SOCKET_SYN_MAX_RETRIES: u8 = 5;
const SOCKET_PORT_BASE: u16 = 50000;
/// Maximum number of client TCP sockets in the kernel pool.
pub const MAX_SOCKETS: usize = 2;

/// Result of the boot-time NIC initialisation.
pub struct NetInfo {
    /// MAC address read from the NIC.
    pub mac: [u8; 6],
    /// True when the NIC reports link up.
    pub link_up: bool,
}

/// Address lease obtained from DHCP (or configured statically).
#[derive(Clone, Copy, Debug)]
pub struct LeaseInfo {
    /// IPv4 address.
    pub ip: Ipv4Addr,
    /// Subnet mask.
    pub mask: Ipv4Addr,
    /// Default gateway.
    pub gateway: Ipv4Addr,
    /// DNS server.
    pub dns: Ipv4Addr,
    /// Lease time in seconds (0 for static configuration).
    pub lease: u32,
}

/// Errors reported by the network commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    /// No e1000 NIC is available.
    NoNic,
    /// The IPv4 configuration is missing.
    NotConfigured,
    /// No DNS server is configured.
    NoDns,
    /// The name cannot be encoded as a DNS query.
    BadName,
    /// The address is not usable as a unicast target.
    BadAddress,
    /// The HTTP path is empty or does not start with `/`.
    BadPath,
    /// The request does not fit in one packet.
    TooLong,
    /// ARP resolution timed out.
    ArpTimeout,
    /// A reply did not arrive before the timeout.
    Timeout,
    /// The peer refused the TCP connection.
    ConnectionRefused,
    /// The peer reset the TCP connection.
    ConnectionReset,
    /// The DNS server returned an error or no A record.
    DnsFailed,
    /// The HTTP response is malformed.
    BadResponse,
    /// The socket is not in a valid state for the operation.
    BadSocket,
}

impl NetError {
    /// Short human-readable description.
    pub fn text(self) -> &'static str {
        match self {
            Self::NoNic => "no e1000 NIC",
            Self::NotConfigured => "network not configured",
            Self::NoDns => "no DNS server configured",
            Self::BadName => "invalid DNS name",
            Self::BadAddress => "invalid target address",
            Self::BadPath => "path must start with / (max 160 chars)",
            Self::TooLong => "request too long",
            Self::ArpTimeout => "ARP resolution timed out",
            Self::Timeout => "timed out",
            Self::ConnectionRefused => "connection refused",
            Self::ConnectionReset => "connection reset by peer",
            Self::DnsFailed => "DNS lookup failed",
            Self::BadResponse => "malformed HTTP response",
            Self::BadSocket => "invalid socket state",
        }
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

/// Result of one DNS A lookup.
#[derive(Clone, Copy, Debug)]
pub struct DnsLookup {
    /// Resolved IPv4 address.
    pub ip: Ipv4Addr,
    /// Record time to live in seconds.
    pub ttl: u32,
    /// DNS server that answered.
    pub server: Ipv4Addr,
}

/// Result of one ICMP echo exchange.
#[derive(Clone, Copy, Debug)]
pub struct PingPacket {
    /// Echo sequence number (1-based).
    pub seq: u16,
    /// True when a matching reply arrived.
    pub ok: bool,
    /// TTL of the reply.
    pub ttl: u8,
    /// Round-trip time in PIT ticks (10 ms each); 0 means under one tick.
    pub rtt_ticks: u64,
}

/// Report of a `ping` run.
#[derive(Clone, Copy)]
pub struct PingReport {
    /// Target address after optional DNS resolution.
    pub target: Ipv4Addr,
    /// Number of echo requests sent.
    pub sent: u8,
    /// Number of echo replies received.
    pub received: u8,
    /// Number of valid entries in `results`.
    pub count: u8,
    /// Per-packet results in send order.
    pub results: [PingPacket; 10],
}

impl PingReport {
    fn new(target: Ipv4Addr) -> Self {
        Self {
            target,
            sent: 0,
            received: 0,
            count: 0,
            results: [PingPacket {
                seq: 0,
                ok: false,
                ttl: 0,
                rtt_ticks: 0,
            }; 10],
        }
    }
}

/// Downloaded HTTP response returned by [`fetch`].
pub struct FetchOutput {
    /// Status line bytes (for example `HTTP/1.0 200 OK`).
    pub status: [u8; 80],
    /// Number of valid bytes in `status`.
    pub status_len: usize,
    /// Numeric status code parsed from the status line.
    pub status_code: u16,
    /// First bytes of the response body (up to 600).
    pub body: [u8; 600],
    /// Number of valid bytes in `body`.
    pub body_len: usize,
    /// Total response bytes received over TCP (headers + body).
    pub received_bytes: u32,
    /// Number of TCP data segments received.
    pub segments: u32,
}

impl FetchOutput {
    /// Empty output buffer.
    pub const fn new() -> Self {
        Self {
            status: [0; 80],
            status_len: 0,
            status_code: 0,
            body: [0; 600],
            body_len: 0,
            received_bytes: 0,
            segments: 0,
        }
    }

    /// Status line as text (empty if not valid UTF-8).
    pub fn status_str(&self) -> &str {
        core::str::from_utf8(&self.status[..self.status_len]).unwrap_or("")
    }

    /// Response body as text (empty if the body is binary or empty).
    pub fn body_str(&self) -> &str {
        core::str::from_utf8(&self.body[..self.body_len]).unwrap_or("")
    }
}

/// Snapshot of the network state for the `net` command.
pub struct NetStatus {
    /// NIC MAC address.
    pub mac: [u8; 6],
    /// Link state.
    pub link_up: bool,
    /// IPv4 address.
    pub ip: Ipv4Addr,
    /// Subnet mask.
    pub mask: Ipv4Addr,
    /// Default gateway.
    pub gateway: Ipv4Addr,
    /// DNS server.
    pub dns: Ipv4Addr,
    /// True when IPv4 is configured.
    pub configured: bool,
    /// True when the address came from DHCP.
    pub dhcp: bool,
    /// Lease time in seconds.
    pub lease: u32,
    /// Number of ARP cache entries.
    pub arp_entries: usize,
    /// Received Ethernet frames.
    pub rx_frames: u32,
    /// Transmitted Ethernet frames.
    pub tx_frames: u32,
    /// Received frame bytes.
    pub rx_bytes: u32,
    /// Transmitted frame bytes.
    pub tx_bytes: u32,
    /// Dropped frames.
    pub dropped: u32,
    /// ARP packets received.
    pub arp_rx: u32,
    /// ARP packets sent.
    pub arp_tx: u32,
    /// ICMP messages received.
    pub icmp_rx: u32,
    /// ICMP messages sent.
    pub icmp_tx: u32,
    /// UDP datagrams received.
    pub udp_rx: u32,
    /// UDP datagrams sent.
    pub udp_tx: u32,
    /// TCP segments received.
    pub tcp_rx: u32,
    /// TCP segments sent.
    pub tcp_tx: u32,
    /// Firewall rule count.
    pub fw_rules: usize,
    /// Firewall allowed checks.
    pub fw_allowed: u32,
    /// Firewall blocked checks.
    pub fw_blocked: u32,
    /// HTTP requests answered by the service.
    pub tcp_served: u32,
}

/// Firewall rules and counters for the `fw` command.
pub struct FwInfo {
    /// Active rules in order.
    pub rules: [FirewallRule; MAX_RULES],
    /// Number of active rules.
    pub count: usize,
    /// Firewall allowed checks.
    pub allowed: u32,
    /// Firewall blocked checks.
    pub blocked: u32,
}

#[derive(Clone, Copy)]
struct NetConfig {
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Ipv4Addr,
    dns: Ipv4Addr,
    configured: bool,
    dhcp: bool,
    lease: u32,
}

#[derive(Clone, Copy, Default)]
struct NetStats {
    rx_frames: u32,
    tx_frames: u32,
    rx_bytes: u32,
    tx_bytes: u32,
    dropped: u32,
    arp_rx: u32,
    arp_tx: u32,
    icmp_rx: u32,
    icmp_tx: u32,
    udp_rx: u32,
    udp_tx: u32,
    tcp_rx: u32,
    tcp_tx: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DhcpPhase {
    Idle,
    Discovering,
    Requesting,
    Bound,
}

#[derive(Clone, Copy)]
struct DhcpState {
    phase: DhcpPhase,
    xid: u32,
    offered_ip: Ipv4Addr,
    server_id: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Ipv4Addr,
    dns: Ipv4Addr,
    lease: u32,
}

#[derive(Clone, Copy)]
struct DnsWait {
    id: u16,
    local_port: u16,
    server: Ipv4Addr,
    done: bool,
    answer: Option<DnsAnswer>,
}

#[derive(Clone, Copy)]
struct PingWait {
    id: u16,
    seq: u16,
    got: bool,
    ttl: u8,
    tick: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClientPhase {
    Idle,
    SynSent,
    Established,
    Done,
}

struct ClientConn {
    phase: ClientPhase,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    local_port: u16,
    our_seq: u32,
    their_seq: u32,
    data: [u8; CLIENT_DATA_MAX],
    data_len: usize,
    syn_ack: bool,
    fin_received: bool,
    rst_received: bool,
    segments: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ServerPhase {
    Closed,
    SynReceived,
    Established,
    Closing,
}

struct ServerConn {
    phase: ServerPhase,
    client_ip: Ipv4Addr,
    client_port: u16,
    our_seq: u32,
    their_seq: u32,
    request: [u8; SERVER_REQUEST_MAX],
    request_len: usize,
    last_tick: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SockState {
    Free,
    Idle,
    SynSent,
    Established,
    Failed,
}

struct Socket {
    state: SockState,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    local_port: u16,
    our_seq: u32,
    their_seq: u32,
    rx: [u8; SOCKET_RX],
    rx_head: usize,
    rx_len: usize,
    rx_closed: bool,
    syn_last: u64,
    syn_rto: u64,
    syn_retries: u8,
}

#[allow(clippy::large_const_arrays)]
const EMPTY_SOCKET: Socket = Socket {
    state: SockState::Free,
    remote_ip: Ipv4Addr::UNSPECIFIED,
    remote_port: 0,
    local_port: 0,
    our_seq: 0,
    their_seq: 0,
    rx: [0; SOCKET_RX],
    rx_head: 0,
    rx_len: 0,
    rx_closed: false,
    syn_last: 0,
    syn_rto: 0,
    syn_retries: 0,
};

struct NetState {
    sockets: [Socket; MAX_SOCKETS],
    nic: e1000::E1000,
    mac: [u8; 6],
    config: NetConfig,
    arp: ArpTable,
    fw: Firewall,
    stats: NetStats,
    ip_id: u16,
    dhcp: DhcpState,
    ping_wait: Option<PingWait>,
    dns_wait: Option<DnsWait>,
    client: ClientConn,
    server: ServerConn,
    tcp_served: u32,
    tcp_conn_counter: u32,
    initial_seq: u32,
}

static STATE: SyncUnsafeCell<Option<NetState>> = SyncUnsafeCell::new(None);

fn now() -> u64 {
    timer::ticks()
}

fn state_mut() -> Option<&'static mut NetState> {
    // SAFETY: single boot CPU; accesses happen in the boot path, the main
    // loop or terminal commands, never in an interrupt handler, and each
    // command releases its borrow before returning to the main loop.
    unsafe { (*STATE.get()).as_mut() }
}

/// Initialise the e1000 NIC found on the PCI bus.
///
/// Returns `None` when no supported NIC is present or bring-up fails.
pub fn init() -> Option<NetInfo> {
    let device = pci::find_e1000()?;
    let nic = e1000::E1000::init(&device)?;
    let info = NetInfo {
        mac: nic.mac(),
        link_up: nic.link_up(),
    };
    let state = NetState {
        sockets: [EMPTY_SOCKET; MAX_SOCKETS],
        mac: info.mac,
        nic,
        config: NetConfig {
            ip: Ipv4Addr::UNSPECIFIED,
            mask: Ipv4Addr::NETMASK_24,
            gateway: Ipv4Addr::UNSPECIFIED,
            dns: Ipv4Addr::UNSPECIFIED,
            configured: false,
            dhcp: false,
            lease: 0,
        },
        arp: ArpTable::new(),
        fw: Firewall::new(),
        stats: NetStats::default(),
        ip_id: 1,
        dhcp: DhcpState {
            phase: DhcpPhase::Idle,
            xid: 0,
            offered_ip: Ipv4Addr::UNSPECIFIED,
            server_id: Ipv4Addr::UNSPECIFIED,
            mask: Ipv4Addr::NETMASK_24,
            gateway: Ipv4Addr::UNSPECIFIED,
            dns: Ipv4Addr::UNSPECIFIED,
            lease: 0,
        },
        ping_wait: None,
        dns_wait: None,
        client: ClientConn {
            phase: ClientPhase::Idle,
            remote_ip: Ipv4Addr::UNSPECIFIED,
            remote_port: 0,
            local_port: 0,
            our_seq: 0,
            their_seq: 0,
            data: [0; CLIENT_DATA_MAX],
            data_len: 0,
            syn_ack: false,
            fin_received: false,
            rst_received: false,
            segments: 0,
        },
        server: ServerConn {
            phase: ServerPhase::Closed,
            client_ip: Ipv4Addr::UNSPECIFIED,
            client_port: 0,
            our_seq: 0,
            their_seq: 0,
            request: [0; SERVER_REQUEST_MAX],
            request_len: 0,
            last_tick: 0,
        },
        tcp_served: 0,
        tcp_conn_counter: 0,
        initial_seq: 0x2000_0000,
    };
    // SAFETY: boot CPU, interrupts disabled; the state is written once here
    // and read afterwards only through `state_mut`.
    unsafe {
        *STATE.get() = Some(state);
    }
    Some(info)
}

/// True when the NIC was initialised successfully.
pub fn available() -> bool {
    state_mut().is_some()
}

/// Drain the RX ring and dispatch up to 16 frames. Called from the main loop
/// on every timer wakeup and from the waiting loops of network commands.
pub fn poll() {
    if let Some(net) = state_mut() {
        net.poll_rx();
        net.poll_sockets();
    }
}

/// Current network status snapshot, or `None` without a NIC.
pub fn status() -> Option<NetStatus> {
    let net = state_mut()?;
    Some(NetStatus {
        mac: net.mac,
        link_up: net.nic.link_up(),
        ip: net.config.ip,
        mask: net.config.mask,
        gateway: net.config.gateway,
        dns: net.config.dns,
        configured: net.config.configured,
        dhcp: net.config.dhcp,
        lease: net.config.lease,
        arp_entries: net.arp.len(),
        rx_frames: net.stats.rx_frames,
        tx_frames: net.stats.tx_frames,
        rx_bytes: net.stats.rx_bytes,
        tx_bytes: net.stats.tx_bytes,
        dropped: net.stats.dropped,
        arp_rx: net.stats.arp_rx,
        arp_tx: net.stats.arp_tx,
        icmp_rx: net.stats.icmp_rx,
        icmp_tx: net.stats.icmp_tx,
        udp_rx: net.stats.udp_rx,
        udp_tx: net.stats.udp_tx,
        tcp_rx: net.stats.tcp_rx,
        tcp_tx: net.stats.tcp_tx,
        fw_rules: net.fw.rules().len(),
        fw_allowed: net.fw.allowed,
        fw_blocked: net.fw.blocked,
        tcp_served: net.tcp_served,
    })
}

/// Firewall rules and counters, or `None` without a NIC.
pub fn fw_info() -> Option<FwInfo> {
    let net = state_mut()?;
    let mut rules = [FirewallRule {
        protocol: 0,
        port: 0,
        allow: true,
    }; MAX_RULES];
    let active = net.fw.rules();
    for (slot, rule) in rules.iter_mut().zip(active.iter()) {
        *slot = *rule;
    }
    Some(FwInfo {
        rules,
        count: active.len(),
        allowed: net.fw.allowed,
        blocked: net.fw.blocked,
    })
}

/// Add or replace a firewall rule. `None` without a NIC; `Some(false)` when
/// the rule table is full.
pub fn fw_set(protocol: u8, port: u16, allow: bool) -> Option<bool> {
    let net = state_mut()?;
    Some(net.fw.add_rule(protocol, port, allow))
}

/// Remove a firewall rule. `None` without a NIC; `Some(false)` when no rule
/// matched.
pub fn fw_remove(protocol: u8, port: u16) -> Option<bool> {
    let net = state_mut()?;
    Some(net.fw.remove_rule(protocol, port))
}

/// Run a DHCP DISCOVER/OFFER/REQUEST/ACK exchange and apply the lease.
pub fn dhcp() -> Result<LeaseInfo, &'static str> {
    let net = state_mut().ok_or("no e1000 NIC")?;
    net.dhcp_run(DHPC_BOOT_TIMEOUT_TICKS)
}

/// Configure IPv4 statically.
pub fn netconfig(
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Ipv4Addr,
    dns: Ipv4Addr,
) -> Result<(), &'static str> {
    let net = state_mut().ok_or("no e1000 NIC")?;
    if ip.is_unspecified() || ip.is_limited_broadcast() {
        return Err("invalid IP address");
    }
    if Ipv4Addr::prefix_from_mask(mask).is_none() {
        return Err("invalid subnet mask");
    }
    if gateway.is_limited_broadcast() || dns.is_limited_broadcast() {
        return Err("invalid gateway or DNS address");
    }
    net.config = NetConfig {
        ip,
        mask,
        gateway,
        dns,
        configured: true,
        dhcp: false,
        lease: 0,
    };
    net.arp.clear();
    net.client.phase = ClientPhase::Idle;
    net.server.phase = ServerPhase::Closed;
    Ok(())
}

/// Resolve `host` (dotted IPv4 or DNS name) and send ICMP echo requests.
pub fn ping(host: &str, count: u8) -> Result<PingReport, NetError> {
    let net = state_mut().ok_or(NetError::NoNic)?;
    net.ping_impl(host, count)
}

/// Resolve a name to an IPv4 address with the configured DNS server.
pub fn dns(host: &str) -> Result<DnsLookup, NetError> {
    let net = state_mut().ok_or(NetError::NoNic)?;
    let (ip, ttl, server) = net.dns_resolve(host)?;
    Ok(DnsLookup { ip, ttl, server })
}

/// Download `path` from `host:port` with HTTP/1.0 over TCP.
pub fn fetch(host: &str, port: u16, path: &str) -> Result<FetchOutput, NetError> {
    let net = state_mut().ok_or(NetError::NoNic)?;
    let mut out = FetchOutput::new();
    net.fetch_impl(host, port, path, &mut out)?;
    Ok(out)
}

/// Connection status of a kernel socket.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SocketStatus {
    Pending,
    Established,
    Failed,
}

/// Result of a non-blocking socket receive.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SocketRecv {
    Data(usize),
    WouldBlock,
    Eof,
    Reset,
}

/// Result of polling a blocked DNS resolve.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DnsPoll {
    Pending,
    Resolved(Ipv4Addr),
    Failed,
}

/// Allocate a free socket slot for the current process.
pub fn socket_alloc() -> Option<u8> {
    let net = state_mut()?;
    if !net.config.configured {
        return None;
    }
    let index = net
        .sockets
        .iter()
        .position(|socket| socket.state == SockState::Free)?;
    net.sockets[index] = Socket {
        state: SockState::Idle,
        ..EMPTY_SOCKET
    };
    Some(index as u8)
}

/// Start a TCP connect on `slot` to `ip` (octets packed big-endian) and
/// `port`. Sends the SYN and returns; progress is driven by [`poll`].
pub fn socket_connect_start(slot: u8, ip: u32, port: u16) -> Result<(), NetError> {
    let net = state_mut().ok_or(NetError::NoNic)?;
    if !net.config.configured {
        return Err(NetError::NotConfigured);
    }
    if port == 0 {
        return Err(NetError::BadAddress);
    }
    let target = Ipv4Addr::new(
        (ip >> 24) as u8,
        (ip >> 16) as u8,
        (ip >> 8) as u8,
        ip as u8,
    );
    if target.is_unspecified()
        || target.is_limited_broadcast()
        || target.is_subnet_broadcast(net.config.mask)
    {
        return Err(NetError::BadAddress);
    }
    let index = slot as usize;
    if index >= MAX_SOCKETS || net.sockets[index].state != SockState::Idle {
        return Err(NetError::BadSocket);
    }
    let next_hop = net.next_hop(target);
    let dst_mac = net.resolve_arp(next_hop)?;
    let local_port = SOCKET_PORT_BASE + (net.tcp_conn_counter as u16 % 1000);
    net.tcp_conn_counter = net.tcp_conn_counter.wrapping_add(1);
    let initial = net.next_initial_seq();
    let tick = now();
    {
        let socket = &mut net.sockets[index];
        socket.state = SockState::SynSent;
        socket.remote_ip = target;
        socket.remote_port = port;
        socket.local_port = local_port;
        socket.our_seq = initial;
        socket.their_seq = 0;
        socket.rx_head = 0;
        socket.rx_len = 0;
        socket.rx_closed = false;
        socket.syn_last = tick;
        socket.syn_rto = SOCKET_SYN_RTO_TICKS;
        socket.syn_retries = 0;
    }
    if !net.send_tcp(target, dst_mac, local_port, port, initial, 0, FLAG_SYN, &[]) {
        net.sockets[index].state = SockState::Idle;
        return Err(NetError::BadSocket);
    }
    Ok(())
}

/// Status of a socket connect attempt.
pub fn socket_connect_status(slot: u8) -> SocketStatus {
    let Some(net) = state_mut() else {
        return SocketStatus::Failed;
    };
    let Some(socket) = net.sockets.get(slot as usize) else {
        return SocketStatus::Failed;
    };
    match socket.state {
        SockState::SynSent | SockState::Idle => SocketStatus::Pending,
        SockState::Established => SocketStatus::Established,
        _ => SocketStatus::Failed,
    }
}

/// True when a socket receive would not return `WouldBlock`.
pub fn socket_readable(slot: u8) -> bool {
    let Some(net) = state_mut() else {
        return true;
    };
    let Some(socket) = net.sockets.get(slot as usize) else {
        return true;
    };
    socket.rx_len > 0
        || socket.rx_closed
        || matches!(socket.state, SockState::Failed | SockState::Free)
}

/// Non-blocking receive from a socket.
pub fn socket_recv(slot: u8, out: &mut [u8]) -> SocketRecv {
    let Some(net) = state_mut() else {
        return SocketRecv::Reset;
    };
    let Some(socket) = net.sockets.get_mut(slot as usize) else {
        return SocketRecv::Reset;
    };
    if socket.rx_len > 0 {
        let count = out.len().min(socket.rx_len);
        out[..count].copy_from_slice(&socket.rx[socket.rx_head..socket.rx_head + count]);
        socket.rx_head += count;
        socket.rx_len -= count;
        if socket.rx_len == 0 {
            socket.rx_head = 0;
        }
        return SocketRecv::Data(count);
    }
    if socket.state == SockState::Failed {
        return SocketRecv::Reset;
    }
    if socket.rx_closed || matches!(socket.state, SockState::Free) {
        return SocketRecv::Eof;
    }
    SocketRecv::WouldBlock
}

/// Send bytes on an established socket, in MSS-sized segments.
pub fn socket_send(slot: u8, data: &[u8]) -> Result<usize, NetError> {
    let net = state_mut().ok_or(NetError::NoNic)?;
    let index = slot as usize;
    if index >= MAX_SOCKETS || net.sockets[index].state != SockState::Established {
        return Err(NetError::BadSocket);
    }
    if data.is_empty() {
        return Ok(0);
    }
    let target = net.sockets[index].remote_ip;
    let next_hop = net.next_hop(target);
    let dst_mac = net.resolve_arp(next_hop)?;
    let mut sent = 0usize;
    while sent < data.len() {
        let chunk = (data.len() - sent).min(SOCKET_MSS);
        let (local_port, remote_port, seq, ack) = {
            let socket = &net.sockets[index];
            (
                socket.local_port,
                socket.remote_port,
                socket.our_seq,
                socket.their_seq,
            )
        };
        if !net.send_tcp(
            target,
            dst_mac,
            local_port,
            remote_port,
            seq,
            ack,
            FLAG_PSH | FLAG_ACK,
            &data[sent..sent + chunk],
        ) {
            return Err(NetError::TooLong);
        }
        net.sockets[index].our_seq = seq.wrapping_add(chunk as u32);
        sent += chunk;
    }
    Ok(sent)
}

/// Close a socket: send FIN when established and return the slot to the pool.
pub fn socket_close(slot: u8) {
    let Some(net) = state_mut() else {
        return;
    };
    let index = slot as usize;
    if index >= MAX_SOCKETS {
        return;
    }
    let (state, target, local_port, remote_port, seq, ack) = {
        let socket = &net.sockets[index];
        (
            socket.state,
            socket.remote_ip,
            socket.local_port,
            socket.remote_port,
            socket.our_seq,
            socket.their_seq,
        )
    };
    if state == SockState::Established {
        let next_hop = net.next_hop(target);
        if let Some(dst_mac) = net.arp.lookup(next_hop) {
            net.send_tcp(
                target,
                dst_mac,
                local_port,
                remote_port,
                seq,
                ack,
                FLAG_FIN | FLAG_ACK,
                &[],
            );
        }
    }
    net.sockets[index] = EMPTY_SOCKET;
}

/// Abort a pending connect (timeout): mark it failed and wake readers.
pub fn socket_abort(slot: u8) {
    if let Some(net) = state_mut() {
        if let Some(socket) = net.sockets.get_mut(slot as usize) {
            if socket.state != SockState::Free {
                socket.state = SockState::Failed;
                socket.rx_closed = true;
            }
        }
    }
}

/// Start an asynchronous DNS A lookup; progress is driven by [`poll`].
pub fn socket_dns_start(name: &str) -> Result<(), NetError> {
    let net = state_mut().ok_or(NetError::NoNic)?;
    if !net.config.configured {
        return Err(NetError::NotConfigured);
    }
    if net.config.dns.is_unspecified() {
        return Err(NetError::NoDns);
    }
    let server = net.config.dns;
    let next_hop = net.next_hop(server);
    net.resolve_arp(next_hop)?;
    let id = (net.ip_id ^ 0x534F).wrapping_add(now() as u16);
    let local_port = DNS_LOCAL_PORT.wrapping_add(1);
    let mut query = [0u8; 512];
    let Some(qlen) = dns::build_query(&mut query, id, name) else {
        return Err(NetError::BadName);
    };
    let mut datagram = [0u8; 512];
    let Some(ulen) = udp::build(
        &mut datagram,
        net.config.ip,
        server,
        local_port,
        dns::DNS_PORT,
        &query[..qlen],
    ) else {
        return Err(NetError::TooLong);
    };
    net.dns_wait = Some(DnsWait {
        id,
        local_port,
        server,
        done: false,
        answer: None,
    });
    let dst_mac = net.arp.lookup(next_hop).unwrap_or(BROADCAST_MAC);
    if !net.send_ipv4(
        dst_mac,
        net.config.ip,
        server,
        IPPROTO_UDP,
        &datagram[..ulen],
    ) {
        net.dns_wait = None;
        return Err(NetError::TooLong);
    }
    net.stats.udp_tx = net.stats.udp_tx.wrapping_add(1);
    Ok(())
}

/// Poll the asynchronous DNS lookup.
pub fn socket_dns_poll() -> DnsPoll {
    let Some(net) = state_mut() else {
        return DnsPoll::Failed;
    };
    match net.dns_wait {
        Some(wait) if wait.done => match wait.answer {
            Some(answer) => DnsPoll::Resolved(answer.ip),
            None => DnsPoll::Failed,
        },
        _ => DnsPoll::Pending,
    }
}

/// True when the DNS lookup finished (resolved or failed).
pub fn socket_dns_finished() -> bool {
    socket_dns_poll() != DnsPoll::Pending
}

/// Clear the asynchronous DNS lookup state.
pub fn socket_dns_reset() {
    if let Some(net) = state_mut() {
        net.dns_wait = None;
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_http_response(data: &[u8], out: &mut FetchOutput) -> bool {
    let Some(header_end) = find_bytes(data, b"\r\n\r\n") else {
        return false;
    };
    let header = &data[..header_end];
    let line_end = find_bytes(header, b"\r\n").unwrap_or(header.len());
    let status_line = &header[..line_end];
    if !status_line.starts_with(b"HTTP/") {
        return false;
    }
    let space = status_line
        .iter()
        .position(|&b| b == b' ')
        .unwrap_or(status_line.len());
    let code_bytes = &status_line[space..];
    let mut digits = 0usize;
    let mut code: u16 = 0;
    for &byte in code_bytes {
        if byte == b' ' {
            continue;
        }
        if byte.is_ascii_digit() {
            code = code * 10 + u16::from(byte - b'0');
            digits += 1;
            if digits == 3 {
                break;
            }
        } else {
            return false;
        }
    }
    if digits != 3 {
        return false;
    }
    out.status_code = code;
    out.status_len = status_line.len().min(out.status.len());
    out.status[..out.status_len].copy_from_slice(&status_line[..out.status_len]);
    let body = &data[header_end + 4..];
    out.body_len = body.len().min(out.body.len());
    out.body[..out.body_len].copy_from_slice(&body[..out.body_len]);
    out.received_bytes = data.len() as u32;
    true
}

/// Format a MAC address into a small fixed string.
pub fn format_mac(mac: &[u8; 6]) -> FixedString<18> {
    let mut out = FixedString::<18>::new();
    let _ = write!(
        out,
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    );
    out
}

impl NetState {
    fn poll_rx(&mut self) {
        let mut frame = [0u8; RX_BUFFER];
        for _ in 0..16 {
            let length = self.nic.receive(&mut frame);
            let Some(length) = length else {
                break;
            };
            self.stats.rx_frames = self.stats.rx_frames.wrapping_add(1);
            self.stats.rx_bytes = self.stats.rx_bytes.wrapping_add(length as u32);
            self.handle_frame(&frame[..length]);
        }
        if self.server.phase != ServerPhase::Closed
            && now().wrapping_sub(self.server.last_tick) > 500
        {
            self.server.phase = ServerPhase::Closed;
        }
    }

    fn handle_frame(&mut self, frame: &[u8]) {
        let Some(eth) = eth::parse(frame) else {
            self.stats.dropped = self.stats.dropped.wrapping_add(1);
            return;
        };
        if eth.dst != self.mac && !gemini_net::mac_is_broadcast(&eth.dst) {
            self.stats.dropped = self.stats.dropped.wrapping_add(1);
            return;
        }
        match eth.ethertype {
            ETHERTYPE_ARP => self.handle_arp(eth.payload),
            ETHERTYPE_IPV4 => self.handle_ipv4(eth.src, eth.payload),
            _ => {}
        }
    }

    fn send_frame_raw(&mut self, dst: [u8; 6], ethertype: u16, payload: &[u8]) -> bool {
        let mut frame = [0u8; 128];
        if payload.len() + eth::ETH_HEADER_LEN > frame.len() {
            return false;
        }
        let Some(header) = eth::write_header(&mut frame, dst, self.mac, ethertype) else {
            return false;
        };
        frame[header..header + payload.len()].copy_from_slice(payload);
        let total = header + payload.len();
        if self.nic.transmit(&frame[..total]) {
            self.stats.tx_frames = self.stats.tx_frames.wrapping_add(1);
            self.stats.tx_bytes = self.stats.tx_bytes.wrapping_add(total as u32);
            true
        } else {
            false
        }
    }

    fn send_ipv4(
        &mut self,
        dst_mac: [u8; 6],
        src: Ipv4Addr,
        dst: Ipv4Addr,
        protocol: u8,
        payload: &[u8],
    ) -> bool {
        let mut frame = [0u8; 1600];
        let Some(header) = eth::write_header(&mut frame, dst_mac, self.mac, ETHERTYPE_IPV4) else {
            return false;
        };
        let Some(ip_len) = ipv4::build(
            &mut frame[header..],
            protocol,
            src,
            dst,
            DEFAULT_TTL,
            self.ip_id,
            payload,
        ) else {
            return false;
        };
        self.ip_id = self.ip_id.wrapping_add(1);
        let total = header + ip_len;
        if self.nic.transmit(&frame[..total]) {
            self.stats.tx_frames = self.stats.tx_frames.wrapping_add(1);
            self.stats.tx_bytes = self.stats.tx_bytes.wrapping_add(total as u32);
            true
        } else {
            false
        }
    }

    fn send_arp_request(&mut self, target: Ipv4Addr) {
        let mut payload = [0u8; arp::ARP_PACKET_LEN];
        let sender_ip = if self.config.configured {
            self.config.ip
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let Some(len) = arp::build(
            &mut payload,
            OP_REQUEST,
            self.mac,
            sender_ip,
            [0; 6],
            target,
        ) else {
            return;
        };
        if self.send_frame_raw(BROADCAST_MAC, ETHERTYPE_ARP, &payload[..len]) {
            self.stats.arp_tx = self.stats.arp_tx.wrapping_add(1);
        }
    }

    fn next_hop(&self, target: Ipv4Addr) -> Ipv4Addr {
        if !self.config.configured
            || target.same_subnet(self.config.ip, self.config.mask)
            || self.config.gateway.is_unspecified()
        {
            target
        } else {
            self.config.gateway
        }
    }

    fn resolve_arp(&mut self, ip: Ipv4Addr) -> Result<[u8; 6], NetError> {
        if let Some(mac) = self.arp.lookup(ip) {
            return Ok(mac);
        }
        let deadline = now().wrapping_add(ARP_TIMEOUT_TICKS);
        let mut next_send = now();
        let mut spins: u32 = 0;
        loop {
            spins = spins.wrapping_add(1);
            if now() >= deadline || spins > 200_000_000 {
                return Err(NetError::ArpTimeout);
            }
            if now() >= next_send {
                self.send_arp_request(ip);
                next_send = now().wrapping_add(RECENT_TICKS);
            }
            self.poll_rx();
            if let Some(mac) = self.arp.lookup(ip) {
                return Ok(mac);
            }
            core::hint::spin_loop();
        }
    }

    fn handle_arp(&mut self, payload: &[u8]) {
        let Some(packet) = arp::parse(payload) else {
            return;
        };
        self.stats.arp_rx = self.stats.arp_rx.wrapping_add(1);
        if !packet.sender_ip.is_unspecified()
            && !packet.sender_ip.is_limited_broadcast()
            && (!self.config.configured
                || packet
                    .sender_ip
                    .same_subnet(self.config.ip, self.config.mask)
                || packet.sender_ip == self.config.gateway)
        {
            self.arp.insert(packet.sender_ip, packet.sender_mac);
        }
        if packet.op == OP_REQUEST && self.config.configured && packet.target_ip == self.config.ip {
            let mut reply = [0u8; arp::ARP_PACKET_LEN];
            let Some(len) = arp::build(
                &mut reply,
                OP_REPLY,
                self.mac,
                self.config.ip,
                packet.sender_mac,
                packet.sender_ip,
            ) else {
                return;
            };
            if self.send_frame_raw(packet.sender_mac, ETHERTYPE_ARP, &reply[..len]) {
                self.stats.arp_tx = self.stats.arp_tx.wrapping_add(1);
            }
        }
    }

    fn handle_ipv4(&mut self, src_mac: [u8; 6], packet: &[u8]) {
        let Some(header) = ipv4::parse(packet) else {
            self.stats.dropped = self.stats.dropped.wrapping_add(1);
            return;
        };
        let for_us = !self.config.configured
            || header.dst == self.config.ip
            || header.dst.is_limited_broadcast()
            || header.dst.is_subnet_broadcast(self.config.mask);
        if !for_us {
            self.stats.dropped = self.stats.dropped.wrapping_add(1);
            return;
        }
        let payload = ipv4::payload(packet, &header);
        match header.protocol {
            IPPROTO_ICMP => self.handle_icmp(&header, payload, src_mac),
            IPPROTO_UDP => self.handle_udp(&header, payload),
            IPPROTO_TCP => self.handle_tcp(&header, payload, src_mac),
            _ => {}
        }
    }

    fn handle_icmp(&mut self, header: &Ipv4Header, payload: &[u8], src_mac: [u8; 6]) {
        let Some(echo) = icmp::parse_echo(payload) else {
            return;
        };
        self.stats.icmp_rx = self.stats.icmp_rx.wrapping_add(1);
        if echo.kind == icmp::ECHO_REQUEST && self.config.configured && header.dst == self.config.ip
        {
            let end = payload.len().min(icmp::ICMP_HEADER_LEN + 64);
            let data = &payload[icmp::ICMP_HEADER_LEN..end];
            let mut reply = [0u8; 128];
            let Some(len) = icmp::build_echo(&mut reply, icmp::ECHO_REPLY, echo.id, echo.seq, data)
            else {
                return;
            };
            let dst_mac = self.arp.lookup(header.src).unwrap_or(src_mac);
            if self.send_ipv4(
                dst_mac,
                self.config.ip,
                header.src,
                IPPROTO_ICMP,
                &reply[..len],
            ) {
                self.stats.icmp_tx = self.stats.icmp_tx.wrapping_add(1);
            }
            return;
        }
        if echo.kind == icmp::ECHO_REPLY {
            if let Some(wait) = self.ping_wait {
                if !wait.got && echo.id == wait.id && echo.seq == wait.seq {
                    self.ping_wait = Some(PingWait {
                        got: true,
                        ttl: header.ttl,
                        tick: now(),
                        ..wait
                    });
                }
            }
        }
    }

    fn handle_udp(&mut self, header: &Ipv4Header, payload: &[u8]) {
        let Some(datagram) = udp::parse(header.src, header.dst, payload) else {
            return;
        };
        self.stats.udp_rx = self.stats.udp_rx.wrapping_add(1);
        if datagram.dst_port == dhcp::CLIENT_PORT && datagram.src_port == dhcp::SERVER_PORT {
            self.handle_dhcp(datagram.payload);
            return;
        }
        let Some(wait) = self.dns_wait else {
            return;
        };
        if !wait.done
            && datagram.dst_port == wait.local_port
            && datagram.src_port == dns::DNS_PORT
            && header.src == wait.server
            && datagram.payload.len() >= 2
            && u16::from_be_bytes([datagram.payload[0], datagram.payload[1]]) == wait.id
        {
            let answer = dns::parse_a_response(datagram.payload, wait.id);
            self.dns_wait = Some(DnsWait {
                done: true,
                answer,
                ..wait
            });
        }
    }

    fn handle_dhcp(&mut self, payload: &[u8]) {
        let Some(message): Option<DhcpMessage> = dhcp::parse(payload) else {
            return;
        };
        if message.xid != self.dhcp.xid || message.chaddr != self.mac {
            return;
        }
        let msg_type = message.msg_type;
        match (msg_type, self.dhcp.phase) {
            (Some(dhcp::MSG_OFFER), DhcpPhase::Discovering) => {
                if message.yiaddr.is_unspecified() || message.yiaddr.is_limited_broadcast() {
                    return;
                }
                let server_id = message.server_id.unwrap_or(message.siaddr);
                self.dhcp.offered_ip = message.yiaddr;
                self.dhcp.server_id = server_id;
                self.dhcp.mask = message.subnet.unwrap_or(Ipv4Addr::NETMASK_24);
                self.dhcp.gateway = message.router.unwrap_or(server_id);
                self.dhcp.dns = message.dns.unwrap_or(server_id);
                self.dhcp.lease = message.lease.unwrap_or(3600);
                self.dhcp.phase = DhcpPhase::Requesting;
                self.send_dhcp(dhcp::MSG_REQUEST, Some(message.yiaddr), Some(server_id));
            }
            (Some(dhcp::MSG_ACK), DhcpPhase::Requesting) => {
                let offered = self.dhcp.offered_ip;
                self.config.ip = if message.yiaddr.is_unspecified() {
                    offered
                } else {
                    message.yiaddr
                };
                self.config.mask = message.subnet.unwrap_or(self.dhcp.mask);
                self.config.gateway = message.router.unwrap_or(self.dhcp.gateway);
                self.config.dns = message.dns.unwrap_or(self.dhcp.dns);
                self.config.lease = message.lease.unwrap_or(self.dhcp.lease);
                self.config.configured = true;
                self.config.dhcp = true;
                self.dhcp.phase = DhcpPhase::Bound;
                self.arp.clear();
            }
            (Some(dhcp::MSG_NAK), DhcpPhase::Requesting) => {
                self.dhcp.phase = DhcpPhase::Idle;
            }
            _ => {}
        }
    }

    fn send_dhcp(
        &mut self,
        msg_type: u8,
        requested: Option<Ipv4Addr>,
        server_id: Option<Ipv4Addr>,
    ) {
        let mut bootp = [0u8; dhcp::DHCP_MIN_MESSAGE];
        let Some(len) = dhcp::build(
            &mut bootp,
            msg_type,
            self.dhcp.xid,
            self.mac,
            requested,
            server_id,
        ) else {
            return;
        };
        let mut datagram = [0u8; 400];
        let Some(ulen) = udp::build(
            &mut datagram,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            dhcp::CLIENT_PORT,
            dhcp::SERVER_PORT,
            &bootp[..len],
        ) else {
            return;
        };
        if self.send_ipv4(
            BROADCAST_MAC,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            IPPROTO_UDP,
            &datagram[..ulen],
        ) {
            self.stats.udp_tx = self.stats.udp_tx.wrapping_add(1);
        }
    }

    fn dhcp_run(&mut self, timeout_ticks: u64) -> Result<LeaseInfo, &'static str> {
        let xid = 0x4745_0000u32 ^ (now() as u32).wrapping_mul(0x9E37_79B9);
        self.dhcp = DhcpState {
            phase: DhcpPhase::Discovering,
            xid,
            offered_ip: Ipv4Addr::UNSPECIFIED,
            server_id: Ipv4Addr::UNSPECIFIED,
            mask: Ipv4Addr::NETMASK_24,
            gateway: Ipv4Addr::UNSPECIFIED,
            dns: Ipv4Addr::UNSPECIFIED,
            lease: 0,
        };
        self.send_dhcp(dhcp::MSG_DISCOVER, None, None);
        let deadline = now().wrapping_add(timeout_ticks);
        let mut next_tx = now().wrapping_add(RECENT_TICKS);
        while now() < deadline {
            self.poll_rx();
            match self.dhcp.phase {
                DhcpPhase::Bound => {
                    return Ok(LeaseInfo {
                        ip: self.config.ip,
                        mask: self.config.mask,
                        gateway: self.config.gateway,
                        dns: self.config.dns,
                        lease: self.config.lease,
                    });
                }
                DhcpPhase::Idle => return Err("server rejected the request (NAK)"),
                _ => {}
            }
            if now() >= next_tx {
                match self.dhcp.phase {
                    DhcpPhase::Discovering => {
                        self.send_dhcp(dhcp::MSG_DISCOVER, None, None);
                    }
                    DhcpPhase::Requesting => {
                        let ip = self.dhcp.offered_ip;
                        let server = self.dhcp.server_id;
                        self.send_dhcp(dhcp::MSG_REQUEST, Some(ip), Some(server));
                    }
                    _ => {}
                }
                next_tx = now().wrapping_add(RECENT_TICKS);
            }
            core::hint::spin_loop();
        }
        self.dhcp.phase = DhcpPhase::Idle;
        Err("timeout")
    }

    #[allow(clippy::too_many_arguments)]
    fn send_tcp(
        &mut self,
        dst_ip: Ipv4Addr,
        dst_mac: [u8; 6],
        src_port: u16,
        dst_port: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        data: &[u8],
    ) -> bool {
        if data.len() > 1200 {
            return false;
        }
        let mut segment = [0u8; 1300];
        let Some(len) = tcp::build(
            &mut segment,
            self.config.ip,
            dst_ip,
            src_port,
            dst_port,
            seq,
            ack,
            flags,
            tcp::DEFAULT_WINDOW,
            data,
        ) else {
            return false;
        };
        if !self.send_ipv4(
            dst_mac,
            self.config.ip,
            dst_ip,
            IPPROTO_TCP,
            &segment[..len],
        ) {
            return false;
        }
        self.stats.tcp_tx = self.stats.tcp_tx.wrapping_add(1);
        true
    }

    fn handle_tcp(&mut self, header: &Ipv4Header, payload: &[u8], src_mac: [u8; 6]) {
        let Some(segment) = tcp::parse(header.src, header.dst, payload) else {
            return;
        };
        self.stats.tcp_rx = self.stats.tcp_rx.wrapping_add(1);
        if !self.config.configured || header.dst != self.config.ip {
            return;
        }
        if self.client.phase != ClientPhase::Idle
            && segment.dst_port == self.client.local_port
            && segment.src_port == self.client.remote_port
            && header.src == self.client.remote_ip
        {
            self.handle_tcp_client(header, &segment, src_mac);
            return;
        }
        for index in 0..MAX_SOCKETS {
            let socket = &self.sockets[index];
            if socket.state != SockState::Free
                && socket.state != SockState::Idle
                && segment.dst_port == socket.local_port
                && segment.src_port == socket.remote_port
                && header.src == socket.remote_ip
            {
                self.handle_tcp_socket(index, header, &segment, src_mac);
                return;
            }
        }
        if segment.dst_port == SERVER_PORT {
            self.handle_tcp_server(header, &segment, src_mac);
        }
    }

    fn handle_tcp_client(
        &mut self,
        header: &Ipv4Header,
        segment: &TcpSegment<'_>,
        src_mac: [u8; 6],
    ) {
        let dst_mac = self.arp.lookup(header.src).unwrap_or(src_mac);
        let local_port = self.client.local_port;
        let remote_port = self.client.remote_port;
        if segment.flags & FLAG_RST != 0 {
            self.client.rst_received = true;
            self.client.phase = ClientPhase::Done;
            return;
        }
        if segment.flags & FLAG_SYN != 0 && segment.flags & FLAG_ACK != 0 {
            if self.client.phase == ClientPhase::SynSent
                && segment.ack == self.client.our_seq.wrapping_add(1)
            {
                self.client.their_seq = segment.seq.wrapping_add(1);
                self.client.our_seq = self.client.our_seq.wrapping_add(1);
                self.client.syn_ack = true;
                self.client.phase = ClientPhase::Established;
                let seq = self.client.our_seq;
                let ack = self.client.their_seq;
                self.send_tcp(
                    header.src,
                    dst_mac,
                    local_port,
                    remote_port,
                    seq,
                    ack,
                    FLAG_ACK,
                    &[],
                );
            }
            return;
        }
        if self.client.phase != ClientPhase::Established {
            return;
        }
        let mut need_ack = false;
        let data = segment.payload;
        if !data.is_empty() {
            let expected = self.client.their_seq;
            if segment.seq == expected {
                let space = CLIENT_DATA_MAX - self.client.data_len;
                let copy_len = data.len().min(space);
                let start = self.client.data_len;
                self.client.data[start..start + copy_len].copy_from_slice(&data[..copy_len]);
                self.client.data_len += copy_len;
                self.client.their_seq = expected.wrapping_add(data.len() as u32);
                self.client.segments = self.client.segments.wrapping_add(1);
                need_ack = true;
            } else if tcp::seq_before(segment.seq, expected) {
                need_ack = true;
            }
        }
        if segment.flags & FLAG_FIN != 0 {
            let fin_seq = segment.seq.wrapping_add(data.len() as u32);
            if fin_seq == self.client.their_seq {
                self.client.their_seq = self.client.their_seq.wrapping_add(1);
                self.client.fin_received = true;
                self.client.phase = ClientPhase::Done;
                need_ack = true;
            }
        }
        if need_ack {
            let seq = self.client.our_seq;
            let ack = self.client.their_seq;
            self.send_tcp(
                header.src,
                dst_mac,
                local_port,
                remote_port,
                seq,
                ack,
                FLAG_ACK,
                &[],
            );
        }
    }

    fn request_complete(&self) -> bool {
        let request = &self.server.request[..self.server.request_len];
        find_bytes(request, b"\r\n\r\n").is_some()
    }

    fn handle_tcp_socket(
        &mut self,
        index: usize,
        header: &Ipv4Header,
        segment: &TcpSegment<'_>,
        src_mac: [u8; 6],
    ) {
        let dst_mac = self.arp.lookup(header.src).unwrap_or(src_mac);
        let mut reply: Option<(u32, u32, u8)> = None;
        {
            let socket = &mut self.sockets[index];
            match socket.state {
                SockState::SynSent => {
                    if segment.flags & FLAG_RST != 0 {
                        socket.state = SockState::Failed;
                        socket.rx_closed = true;
                    } else if segment.flags & FLAG_SYN != 0
                        && segment.flags & FLAG_ACK != 0
                        && segment.ack == socket.our_seq.wrapping_add(1)
                    {
                        socket.their_seq = segment.seq.wrapping_add(1);
                        socket.our_seq = socket.our_seq.wrapping_add(1);
                        socket.state = SockState::Established;
                        socket.rx_closed = false;
                        reply = Some((socket.our_seq, socket.their_seq, FLAG_ACK));
                    }
                }
                SockState::Established => {
                    if segment.flags & FLAG_RST != 0 {
                        socket.state = SockState::Failed;
                        socket.rx_closed = true;
                    } else {
                        let mut need_ack = false;
                        let data = segment.payload;
                        if !data.is_empty() {
                            if segment.seq == socket.their_seq {
                                if socket.rx_head > 0
                                    && socket.rx_head + socket.rx_len + data.len() > SOCKET_RX
                                {
                                    socket.rx.copy_within(
                                        socket.rx_head..socket.rx_head + socket.rx_len,
                                        0,
                                    );
                                    socket.rx_head = 0;
                                }
                                if socket.rx_len + data.len() <= SOCKET_RX {
                                    let start = socket.rx_head + socket.rx_len;
                                    socket.rx[start..start + data.len()].copy_from_slice(data);
                                    socket.rx_len += data.len();
                                    socket.their_seq =
                                        socket.their_seq.wrapping_add(data.len() as u32);
                                }
                            }
                            need_ack = true;
                        }
                        if segment.flags & FLAG_FIN != 0 {
                            let fin_seq = segment.seq.wrapping_add(data.len() as u32);
                            if fin_seq == socket.their_seq {
                                socket.their_seq = socket.their_seq.wrapping_add(1);
                                socket.rx_closed = true;
                                need_ack = true;
                            }
                        }
                        if need_ack {
                            reply = Some((socket.our_seq, socket.their_seq, FLAG_ACK));
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((seq, ack, flags)) = reply {
            let local_port = self.sockets[index].local_port;
            let remote_port = self.sockets[index].remote_port;
            self.send_tcp(
                header.src,
                dst_mac,
                local_port,
                remote_port,
                seq,
                ack,
                flags,
                &[],
            );
        }
    }

    fn poll_sockets(&mut self) {
        let now = now();
        for index in 0..MAX_SOCKETS {
            if self.sockets[index].state != SockState::SynSent {
                continue;
            }
            if now
                < self.sockets[index]
                    .syn_last
                    .wrapping_add(self.sockets[index].syn_rto)
            {
                continue;
            }
            if self.sockets[index].syn_retries >= SOCKET_SYN_MAX_RETRIES {
                self.sockets[index].state = SockState::Failed;
                self.sockets[index].rx_closed = true;
                continue;
            }
            let target = self.sockets[index].remote_ip;
            let next_hop = self.next_hop(target);
            let Some(dst_mac) = self.arp.lookup(next_hop) else {
                continue;
            };
            let local_port = self.sockets[index].local_port;
            let remote_port = self.sockets[index].remote_port;
            let seq = self.sockets[index].our_seq;
            self.sockets[index].syn_retries = self.sockets[index].syn_retries.wrapping_add(1);
            self.sockets[index].syn_rto = (self.sockets[index].syn_rto * 2).min(80);
            self.sockets[index].syn_last = now;
            self.send_tcp(
                target,
                dst_mac,
                local_port,
                remote_port,
                seq,
                0,
                FLAG_SYN,
                &[],
            );
        }
    }

    fn next_initial_seq(&mut self) -> u32 {
        self.initial_seq = self
            .initial_seq
            .wrapping_add(0x0001_0001)
            .wrapping_add((now() as u32).rotate_left(3) & 0xFFFF);
        self.initial_seq
    }

    fn handle_tcp_server(
        &mut self,
        header: &Ipv4Header,
        segment: &TcpSegment<'_>,
        src_mac: [u8; 6],
    ) {
        let dst_mac = self.arp.lookup(header.src).unwrap_or(src_mac);
        if segment.flags & FLAG_SYN != 0 && segment.flags & FLAG_ACK == 0 {
            if !self.fw.check(IPPROTO_TCP, SERVER_PORT) {
                self.stats.dropped = self.stats.dropped.wrapping_add(1);
                return;
            }
            let initial = self.next_initial_seq();
            let their_seq = segment.seq.wrapping_add(1);
            let peer_ip = header.src;
            let peer_port = segment.src_port;
            self.server = ServerConn {
                phase: ServerPhase::SynReceived,
                client_ip: peer_ip,
                client_port: peer_port,
                our_seq: initial.wrapping_add(1),
                their_seq,
                request: [0; SERVER_REQUEST_MAX],
                request_len: 0,
                last_tick: now(),
            };
            self.send_tcp(
                peer_ip,
                dst_mac,
                SERVER_PORT,
                peer_port,
                initial,
                their_seq,
                FLAG_SYN | FLAG_ACK,
                &[],
            );
            return;
        }
        if self.server.phase == ServerPhase::Closed
            || header.src != self.server.client_ip
            || segment.src_port != self.server.client_port
        {
            return;
        }
        self.server.last_tick = now();
        if segment.flags & FLAG_RST != 0 {
            self.server.phase = ServerPhase::Closed;
            return;
        }
        if self.server.phase == ServerPhase::SynReceived {
            if segment.flags & FLAG_ACK == 0 || segment.ack != self.server.our_seq {
                return;
            }
            self.server.phase = ServerPhase::Established;
        }
        if self.server.phase == ServerPhase::Established
            && !segment.payload.is_empty()
            && segment.flags & FLAG_ACK != 0
        {
            if segment.seq == self.server.their_seq {
                let space = SERVER_REQUEST_MAX - self.server.request_len;
                let copy_len = segment.payload.len().min(space);
                let start = self.server.request_len;
                self.server.request[start..start + copy_len]
                    .copy_from_slice(&segment.payload[..copy_len]);
                self.server.request_len += copy_len;
                self.server.their_seq = self
                    .server
                    .their_seq
                    .wrapping_add(segment.payload.len() as u32);
                let (ip, port, seq, ack) = (
                    self.server.client_ip,
                    self.server.client_port,
                    self.server.our_seq,
                    self.server.their_seq,
                );
                self.send_tcp(ip, dst_mac, SERVER_PORT, port, seq, ack, FLAG_ACK, &[]);
                if self.request_complete() {
                    self.send_server_response(dst_mac);
                }
            } else if tcp::seq_before(segment.seq, self.server.their_seq) {
                let (ip, port, seq, ack) = (
                    self.server.client_ip,
                    self.server.client_port,
                    self.server.our_seq,
                    self.server.their_seq,
                );
                self.send_tcp(ip, dst_mac, SERVER_PORT, port, seq, ack, FLAG_ACK, &[]);
            }
        }
        if segment.flags & FLAG_FIN != 0
            && matches!(
                self.server.phase,
                ServerPhase::Established | ServerPhase::Closing
            )
        {
            let fin_seq = segment.seq.wrapping_add(segment.payload.len() as u32);
            if fin_seq == self.server.their_seq {
                self.server.their_seq = self.server.their_seq.wrapping_add(1);
            }
            let (ip, port, seq, ack) = (
                self.server.client_ip,
                self.server.client_port,
                self.server.our_seq,
                self.server.their_seq,
            );
            self.send_tcp(ip, dst_mac, SERVER_PORT, port, seq, ack, FLAG_ACK, &[]);
            self.server.phase = ServerPhase::Closed;
        }
    }

    fn send_server_response(&mut self, dst_mac: [u8; 6]) {
        let mut body = FixedString::<400>::new();
        let prefix = Ipv4Addr::prefix_from_mask(self.config.mask).unwrap_or(0);
        let _ = write!(
            body,
            "GEMINI-OS {} net service\nmac={}\nip={}/{} gateway={} dns={}\nrx_frames={} tx_frames={} http_requests={}\n",
            crate::VERSION,
            format_mac(&self.mac).as_str(),
            self.config.ip,
            prefix,
            self.config.gateway,
            self.config.dns,
            self.stats.rx_frames,
            self.stats.tx_frames,
            self.tcp_served.wrapping_add(1)
        );
        let mut response = FixedString::<900>::new();
        let _ = write!(
            response,
            "HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.as_str().len(),
            body.as_str()
        );
        let bytes = response.as_str().as_bytes();
        let (ip, port, seq, ack) = (
            self.server.client_ip,
            self.server.client_port,
            self.server.our_seq,
            self.server.their_seq,
        );
        if self.send_tcp(
            ip,
            dst_mac,
            SERVER_PORT,
            port,
            seq,
            ack,
            FLAG_PSH | FLAG_ACK,
            bytes,
        ) {
            self.server.our_seq = seq.wrapping_add(bytes.len() as u32);
            self.tcp_served = self.tcp_served.wrapping_add(1);
            console::println_fmt(format_args!(
                "[net] HTTP service: {} bytes sent to {}:{}",
                bytes.len(),
                ip,
                port
            ));
        }
        let fin_seq = self.server.our_seq;
        let ack = self.server.their_seq;
        let (ip, port) = (self.server.client_ip, self.server.client_port);
        self.send_tcp(
            ip,
            dst_mac,
            SERVER_PORT,
            port,
            fin_seq,
            ack,
            FLAG_FIN | FLAG_ACK,
            &[],
        );
        self.server.our_seq = fin_seq.wrapping_add(1);
        self.server.phase = ServerPhase::Closing;
    }

    fn ping_impl(&mut self, host: &str, count: u8) -> Result<PingReport, NetError> {
        if !self.config.configured {
            return Err(NetError::NotConfigured);
        }
        let target = self.resolve_name(host)?;
        if target.is_unspecified()
            || target.is_limited_broadcast()
            || target.is_subnet_broadcast(self.config.mask)
        {
            return Err(NetError::BadAddress);
        }
        let next_hop = self.next_hop(target);
        self.resolve_arp(next_hop)?;
        let mut report = PingReport::new(target);
        let count = count.clamp(1, 10);
        for seq in 1..=u16::from(count) {
            let dst_mac = self.arp.lookup(next_hop).unwrap_or(BROADCAST_MAC);
            self.ping_wait = Some(PingWait {
                id: PING_ID,
                seq,
                got: false,
                ttl: 0,
                tick: 0,
            });
            let mut packet = [0u8; 64];
            let Some(len) =
                icmp::build_echo(&mut packet, icmp::ECHO_REQUEST, PING_ID, seq, PING_DATA)
            else {
                break;
            };
            let start = now();
            if self.send_ipv4(
                dst_mac,
                self.config.ip,
                target,
                IPPROTO_ICMP,
                &packet[..len],
            ) {
                self.stats.icmp_tx = self.stats.icmp_tx.wrapping_add(1);
            }
            let deadline = start.wrapping_add(PING_TIMEOUT_TICKS);
            while now() < deadline {
                self.poll_rx();
                if let Some(wait) = self.ping_wait {
                    if wait.got {
                        break;
                    }
                }
                core::hint::spin_loop();
            }
            let wait = self.ping_wait.take().unwrap_or(PingWait {
                id: PING_ID,
                seq,
                got: false,
                ttl: 0,
                tick: start,
            });
            report.sent = report.sent.wrapping_add(1);
            let index = report.count as usize;
            if wait.got {
                report.received = report.received.wrapping_add(1);
                report.results[index] = PingPacket {
                    seq,
                    ok: true,
                    ttl: wait.ttl,
                    rtt_ticks: wait.tick.wrapping_sub(start),
                };
            } else {
                report.results[index] = PingPacket {
                    seq,
                    ok: false,
                    ttl: 0,
                    rtt_ticks: 0,
                };
            }
            report.count = report.count.wrapping_add(1);
            if seq != u16::from(count) {
                let pause = now().wrapping_add(10);
                while now() < pause {
                    self.poll_rx();
                    core::hint::spin_loop();
                }
            }
        }
        Ok(report)
    }

    fn dns_resolve(&mut self, name: &str) -> Result<(Ipv4Addr, u32, Ipv4Addr), NetError> {
        if !self.config.configured {
            return Err(NetError::NotConfigured);
        }
        if self.config.dns.is_unspecified() {
            return Err(NetError::NoDns);
        }
        let server = self.config.dns;
        let next_hop = self.next_hop(server);
        self.resolve_arp(next_hop)?;
        let id = (self.ip_id ^ 0x4D49).wrapping_add(now() as u16);
        let local_port = DNS_LOCAL_PORT;
        for _attempt in 0..2 {
            let mut query = [0u8; 512];
            let Some(qlen) = dns::build_query(&mut query, id, name) else {
                return Err(NetError::BadName);
            };
            let mut datagram = [0u8; 512];
            let Some(ulen) = udp::build(
                &mut datagram,
                self.config.ip,
                server,
                local_port,
                dns::DNS_PORT,
                &query[..qlen],
            ) else {
                return Err(NetError::TooLong);
            };
            self.dns_wait = Some(DnsWait {
                id,
                local_port,
                server,
                done: false,
                answer: None,
            });
            let dst_mac = self.arp.lookup(next_hop).unwrap_or(BROADCAST_MAC);
            if self.send_ipv4(
                dst_mac,
                self.config.ip,
                server,
                IPPROTO_UDP,
                &datagram[..ulen],
            ) {
                self.stats.udp_tx = self.stats.udp_tx.wrapping_add(1);
            }
            let deadline = now().wrapping_add(DNS_TIMEOUT_TICKS);
            while now() < deadline {
                self.poll_rx();
                if let Some(wait) = self.dns_wait {
                    if wait.done {
                        break;
                    }
                }
                core::hint::spin_loop();
            }
            if let Some(wait) = self.dns_wait.take() {
                if wait.done {
                    return match wait.answer {
                        Some(answer) => Ok((answer.ip, answer.ttl, server)),
                        None => Err(NetError::DnsFailed),
                    };
                }
            }
        }
        Err(NetError::Timeout)
    }

    fn resolve_name(&mut self, host: &str) -> Result<Ipv4Addr, NetError> {
        if let Some(ip) = Ipv4Addr::parse(host) {
            return Ok(ip);
        }
        let (ip, _, _) = self.dns_resolve(host)?;
        Ok(ip)
    }

    fn fetch_impl(
        &mut self,
        host: &str,
        port: u16,
        path: &str,
        out: &mut FetchOutput,
    ) -> Result<(), NetError> {
        if !self.config.configured {
            return Err(NetError::NotConfigured);
        }
        if port == 0 {
            return Err(NetError::BadAddress);
        }
        if !path.starts_with('/') || path.len() > 160 {
            return Err(NetError::BadPath);
        }
        let target = self.resolve_name(host)?;
        if target.is_unspecified()
            || target.is_limited_broadcast()
            || target.is_subnet_broadcast(self.config.mask)
        {
            return Err(NetError::BadAddress);
        }
        let next_hop = self.next_hop(target);
        let dst_mac = self.resolve_arp(next_hop)?;
        let local_port = CLIENT_PORT_BASE + (self.tcp_conn_counter as u16 % 2000);
        self.tcp_conn_counter = self.tcp_conn_counter.wrapping_add(1);
        let initial = self.next_initial_seq();

        self.client.phase = ClientPhase::SynSent;
        self.client.remote_ip = target;
        self.client.remote_port = port;
        self.client.local_port = local_port;
        self.client.our_seq = initial;
        self.client.their_seq = 0;
        self.client.data_len = 0;
        self.client.syn_ack = false;
        self.client.fin_received = false;
        self.client.rst_received = false;
        self.client.segments = 0;

        self.send_tcp(target, dst_mac, local_port, port, initial, 0, FLAG_SYN, &[]);
        let connect_deadline = now().wrapping_add(300);
        let mut syn_deadline = now().wrapping_add(100);
        let mut retransmits = 0u8;
        loop {
            self.poll_rx();
            if self.client.rst_received {
                self.client.phase = ClientPhase::Idle;
                return Err(NetError::ConnectionRefused);
            }
            if self.client.syn_ack && self.client.phase != ClientPhase::SynSent {
                break;
            }
            if now() >= connect_deadline {
                self.client.phase = ClientPhase::Idle;
                return Err(NetError::Timeout);
            }
            if now() >= syn_deadline && retransmits < 3 {
                self.send_tcp(target, dst_mac, local_port, port, initial, 0, FLAG_SYN, &[]);
                retransmits += 1;
                syn_deadline = now().wrapping_add(100);
            }
            core::hint::spin_loop();
        }

        let mut request = FixedString::<256>::new();
        let _ = write!(
            request,
            "GET {path} HTTP/1.0\r\nHost: {target}\r\nUser-Agent: gemini-os/{}\r\nConnection: close\r\n\r\n",
            crate::VERSION
        );
        let request_bytes = request.as_str().as_bytes();
        let (seq, ack) = (self.client.our_seq, self.client.their_seq);
        if !self.send_tcp(
            target,
            dst_mac,
            local_port,
            port,
            seq,
            ack,
            FLAG_PSH | FLAG_ACK,
            request_bytes,
        ) {
            self.client.phase = ClientPhase::Idle;
            return Err(NetError::TooLong);
        }
        self.client.our_seq = seq.wrapping_add(request_bytes.len() as u32);

        let deadline = now().wrapping_add(400);
        while now() < deadline {
            self.poll_rx();
            if self.client.fin_received || self.client.phase == ClientPhase::Done {
                break;
            }
            core::hint::spin_loop();
        }
        let finished = self.client.fin_received;
        let reset = self.client.rst_received;
        let data_len = self.client.data_len;
        out.segments = self.client.segments;
        let parsed = if finished && !reset {
            parse_http_response(&self.client.data[..data_len], out)
        } else {
            false
        };
        self.client.phase = ClientPhase::Idle;
        if reset {
            return Err(NetError::ConnectionReset);
        }
        if !finished {
            return Err(NetError::Timeout);
        }
        if !parsed {
            return Err(NetError::BadResponse);
        }
        Ok(())
    }
}
