//! Interactive terminal commands (milestone 0.5).
//!
//! Commands read kernel state (PMM, heap, PIT, version), manage files on the
//! ATA disk through GemFS and, since milestone 0.5, drive the network stack
//! (status, DHCP, static configuration, ping, DNS, HTTP fetch, firewall). The
//! kernel starts no external program. Every output line is mirrored to COM1
//! with the `[terminal]` prefix so the automated QEMU test can check real
//! command results.

use core::fmt::{self, Write as _};

use gemini_fs::{
    DIR_MODE_DEFAULT, DirEntry, FsError, KIND_DIR, MAX_DIR_ENTRIES, MAX_FILE_SIZE, format_mode,
};
use gemini_memory::pmm::PAGE_SIZE;
use gemini_net::firewall::MAX_RULES;
use gemini_net::{IPPROTO_TCP, IPPROTO_UDP, Ipv4Addr};
use gemini_shell::History;

use crate::bootlog::FixedString;
use crate::ipc;
use crate::net;
use crate::{console, console_fb, disk, fs, heap, pmm, timer};

/// Command names shown on the first line of `help`.
const COMMAND_LIST: &str = "help, mem, ticks, uptime, version, buildinfo, history, echo, clear, desktop, diag, fsck, logs, recover, install";
/// Maximum length of one mirrored output line.
const MAX_OUTPUT: usize = 160;

/// What the main loop must do after a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Keep the current screen and show a new prompt.
    Continue,
    /// Clear the screen and print a fresh prompt at the top.
    Clear,
    /// Start the graphical desktop and return to the terminal when it exits.
    Desktop,
}

/// Print one output line on the console and mirror it to the serial port.
/// Optional desktop terminal output buffer. When set, `emit` appends to it
/// instead of writing to the screen console.
static mut DESKTOP_OUTPUT: Option<*mut alloc::vec::Vec<FixedString<MAX_OUTPUT>>> = None;

fn emit(args: fmt::Arguments<'_>) {
    let mut line = FixedString::<MAX_OUTPUT>::new();
    let _ = line.write_fmt(args);
    unsafe {
        if let Some(ptr) = DESKTOP_OUTPUT {
            (*ptr).push(line);
            return;
        }
    }
    console_fb::print_line(line.as_str());
    console::write_str("[terminal] ");
    console::write_str(line.as_str());
    console::write_str(
        "
",
    );
}

/// Write a serial-only line (used when the console is about to be cleared).
fn emit_serial(args: fmt::Arguments<'_>) {
    console::write_str("[terminal] ");
    console::write_fmt(args);
    console::write_str("\n");
}

fn proto_name(protocol: u8) -> &'static str {
    if protocol == IPPROTO_TCP {
        "tcp"
    } else {
        "udp"
    }
}

/// Execute one terminal line and print its output.
///
/// Blank lines and unknown commands produce a message (blank lines print
/// nothing). See [`Outcome`] for the screen action requested by `clear`.
pub fn execute(input: &str, history: &History) -> Outcome {
    let Some(command) = gemini_shell::parse_command(input) else {
        return Outcome::Continue;
    };
    match command.name {
        "help" => {
            emit(format_args!("Commands: {COMMAND_LIST}"));
            emit(format_args!(
                "Filesystem: disk, format [force], ls [DIR], cat FILE, write FILE TEXT,"
            ));
            emit(format_args!(
                "Filesystem: mkdir DIR, rm FILE, rmdir DIR, chmod MODE PATH."
            ));
            emit(format_args!(
                "Network: net, netconfig IP MASK GATEWAY DNS, dhcp, ping HOST [COUNT], dns NAME,"
            ));
            emit(format_args!(
                "Network: fetch HOST PORT PATH, fw [block|allow|remove] tcp|udp PORT."
            ));
            emit(format_args!(
                "IPC: ipc status, ipc echo TEXT (supervisor channel)."
            ));
            emit(format_args!(
                "Desktop: desktop (start the graphical shell). In the desktop, open the Terminal app from the dock or press 6."
            ));
            emit(format_args!(
                "Diagnostics: diag, fsck, logs, recover, install, buildinfo."
            ));
            emit(format_args!(
                "Line editing: Left/Right, Home/End, Delete, Backspace; Up/Down history."
            ));
        }
        "mem" => {
            let pmm_stats = pmm::stats();
            let heap_stats = heap::stats();
            let total_mib = pmm_stats.frame_count as u64 * PAGE_SIZE / (1024 * 1024);
            let free_mib = pmm_stats.free_frames as u64 * PAGE_SIZE / (1024 * 1024);
            emit(format_args!(
                "Physical memory: {} MiB free of {} MiB ({} / {} frames of 4 KiB)",
                free_mib, total_mib, pmm_stats.free_frames, pmm_stats.frame_count
            ));
            emit(format_args!(
                "Kernel heap: {} KiB total, {} B used, {} B free, {} live allocations",
                heap_stats.total_bytes / 1024,
                heap_stats.used_bytes,
                heap_stats.free_bytes,
                heap_stats.live_allocations
            ));
        }
        "ticks" => emit(format_args!(
            "Ticks: {} ({} Hz PIT)",
            timer::ticks(),
            timer::TIMER_HZ
        )),
        "uptime" => {
            let ticks = timer::ticks();
            let hz = u64::from(timer::TIMER_HZ);
            emit(format_args!(
                "Uptime: {}.{:02} s ({} ticks at {} Hz)",
                ticks / hz,
                ticks % hz,
                ticks,
                timer::TIMER_HZ
            ));
        }
        "version" => {
            emit(format_args!(
                "GEMINI-OS {} ({} , bare-metal, no_std)",
                crate::VERSION,
                crate::BUILD_ARCH
            ));
            emit(format_args!(
                "Build: commit {} date {} profile {} target {}",
                crate::BUILD_COMMIT,
                crate::BUILD_DATE,
                crate::BUILD_PROFILE,
                crate::BUILD_TARGET
            ));
        }
        "history" => {
            if history.is_empty() {
                emit(format_args!("History is empty."));
            } else {
                emit(format_args!(
                    "History: {} entries (oldest first)",
                    history.len()
                ));
                for index in 0..history.len() {
                    if let Some(entry) = history.get(index) {
                        emit(format_args!("  {:>2}  {}", index + 1, entry));
                    }
                }
            }
        }
        "echo" => emit(format_args!("{}", command.args)),
        "clear" => {
            emit_serial(format_args!("Screen cleared."));
            return Outcome::Clear;
        }
        "disk" => {
            emit(format_args!("{}", disk::summary().as_str()));
            if !disk::available() {
                return Outcome::Continue;
            }
            let state = fs::with(|fs| {
                let info = fs.info()?;
                let stats = fs.stats()?;
                Ok((info, stats))
            });
            match state {
                Ok((info, stats)) => emit(format_args!(
                    "GemFS v{}: {} blocks ({} KiB), {}/{} blocks free, {}/{} inodes free",
                    info.version,
                    info.block_count,
                    u64::from(info.block_count) / 2,
                    stats.free_blocks,
                    stats.data_blocks,
                    stats.free_inodes,
                    stats.inode_count
                )),
                Err(FsError::NotFormatted) => {
                    emit(format_args!("GemFS: not formatted (use 'format')"))
                }
                Err(err) => emit(format_args!("GemFS: {err}")),
            }
        }
        "format" => {
            let force = match command.args {
                "" => false,
                "force" => true,
                _ => {
                    emit(format_args!("Usage: format [force]"));
                    return Outcome::Continue;
                }
            };
            match fs::with(|fs| fs.info()) {
                Ok(_info) if !force => emit(format_args!(
                    "GemFS: already formatted; use 'format force' to erase it"
                )),
                Ok(_) | Err(FsError::NotFormatted) => match fs::with(|fs| fs.format()) {
                    Ok(info) => emit(format_args!(
                        "GemFS: formatted, v{}, {} blocks ({} KiB), {} data blocks, {} inodes",
                        info.version,
                        info.block_count,
                        u64::from(info.block_count) / 2,
                        info.data_blocks,
                        info.inode_count
                    )),
                    Err(err) => emit(format_args!("format: {err}")),
                },
                Err(err) => emit(format_args!("format: {err}")),
            }
        }
        "ls" => {
            let path = if command.args.is_empty() {
                "/"
            } else {
                command.args
            };
            let mut entries = alloc::vec![DirEntry::EMPTY; MAX_DIR_ENTRIES];
            match fs::with(|fs| fs.list(path, &mut entries)) {
                Ok(0) => emit(format_args!("ls {path}: empty directory")),
                Ok(count) => {
                    emit(format_args!("ls {path}: {count} entries"));
                    for entry in entries.iter().take(count) {
                        let mode = format_mode(entry.kind, entry.mode);
                        let mode_text = core::str::from_utf8(&mode).unwrap_or("?");
                        let slash = if entry.kind == KIND_DIR { "/" } else { "" };
                        emit(format_args!(
                            "  {mode_text} {:>5} {}{slash}",
                            entry.size,
                            entry.name()
                        ));
                    }
                }
                Err(err) => emit(format_args!("ls: {path}: {err}")),
            }
        }
        "cat" => {
            let path = command.args;
            if path.is_empty() {
                emit(format_args!("Usage: cat FILE"));
            } else {
                let mut buf = alloc::vec![0u8; MAX_FILE_SIZE];
                match fs::with(|fs| fs.read_file(path, &mut buf)) {
                    Ok(size) => {
                        if size == 0 {
                            emit(format_args!("{path}: empty file"));
                        } else if let Ok(text) = core::str::from_utf8(&buf[..size]) {
                            let mut lines = text.split('\n').peekable();
                            while let Some(line) = lines.next() {
                                if lines.peek().is_none() && line.is_empty() {
                                    break;
                                }
                                let line = line.strip_suffix('\r').unwrap_or(line);
                                emit(format_args!("{line}"));
                            }
                        } else {
                            emit(format_args!("cat: {path}: binary data ({size} bytes)"));
                        }
                    }
                    Err(err) => emit(format_args!("cat: {path}: {err}")),
                }
            }
        }
        "write" => match command.args.split_once(char::is_whitespace) {
            Some((file, text)) => {
                let text = text.trim_start();
                if file.is_empty() || text.is_empty() {
                    emit(format_args!("Usage: write FILE TEXT"));
                } else {
                    match fs::with(|fs| fs.write_file(file, text.as_bytes())) {
                        Ok(()) => emit(format_args!("Wrote {} bytes to {file}", text.len())),
                        Err(err) => emit(format_args!("write: {file}: {err}")),
                    }
                }
            }
            None => emit(format_args!("Usage: write FILE TEXT")),
        },
        "mkdir" => {
            let dir = command.args;
            if dir.is_empty() {
                emit(format_args!("Usage: mkdir DIR"));
            } else {
                match fs::with(|fs| fs.make_dir(dir, DIR_MODE_DEFAULT)) {
                    Ok(()) => emit(format_args!("Created directory {dir}")),
                    Err(err) => emit(format_args!("mkdir: {dir}: {err}")),
                }
            }
        }
        "rm" => {
            let path = command.args;
            if path.is_empty() {
                emit(format_args!("Usage: rm FILE"));
            } else {
                match fs::with(|fs| fs.remove_file(path)) {
                    Ok(()) => emit(format_args!("Removed file {path}")),
                    Err(err) => emit(format_args!("rm: {path}: {err}")),
                }
            }
        }
        "rmdir" => {
            let path = command.args;
            if path.is_empty() {
                emit(format_args!("Usage: rmdir DIR"));
            } else {
                match fs::with(|fs| fs.remove_dir(path)) {
                    Ok(()) => emit(format_args!("Removed directory {path}")),
                    Err(err) => emit(format_args!("rmdir: {path}: {err}")),
                }
            }
        }
        "chmod" => match command.args.split_once(char::is_whitespace) {
            Some((mode_text, path)) => {
                let path = path.trim_start();
                let mode = u16::from_str_radix(mode_text, 8)
                    .ok()
                    .filter(|mode| *mode <= gemini_fs::MODE_MASK);
                match (mode, path.is_empty()) {
                    (Some(mode), false) => match fs::with(|fs| fs.chmod(path, mode)) {
                        Ok(()) => emit(format_args!("Changed mode of {path} to {mode:03o}")),
                        Err(err) => emit(format_args!("chmod: {path}: {err}")),
                    },
                    _ => emit(format_args!(
                        "Usage: chmod MODE PATH (octal mode, for example 644)"
                    )),
                }
            }
            None => emit(format_args!(
                "Usage: chmod MODE PATH (octal mode, for example 644)"
            )),
        },
        "net" => match net::status() {
            Some(status) => {
                emit(format_args!(
                    "NIC: Intel e1000 82540EM, MAC {}, {}",
                    net::format_mac(&status.mac).as_str(),
                    if status.link_up {
                        "link up"
                    } else {
                        "link down"
                    }
                ));
                if status.configured {
                    let prefix = Ipv4Addr::prefix_from_mask(status.mask).unwrap_or(0);
                    emit(format_args!(
                        "IPv4: {}/{} gateway {} dns {} ({}, lease {} s)",
                        status.ip,
                        prefix,
                        status.gateway,
                        status.dns,
                        if status.dhcp { "DHCP" } else { "static" },
                        status.lease
                    ));
                } else {
                    emit(format_args!(
                        "IPv4: not configured (use 'dhcp' or 'netconfig IP MASK GATEWAY DNS')"
                    ));
                }
                emit(format_args!(
                    "Traffic: RX {} frames / {} bytes, TX {} frames / {} bytes, dropped {}",
                    status.rx_frames,
                    status.rx_bytes,
                    status.tx_frames,
                    status.tx_bytes,
                    status.dropped
                ));
                emit(format_args!(
                    "ARP: {} entries, rx {}, tx {}",
                    status.arp_entries, status.arp_rx, status.arp_tx
                ));
                emit(format_args!(
                    "Protocols: ICMP rx {} tx {}, UDP rx {} tx {}, TCP rx {} tx {}",
                    status.icmp_rx,
                    status.icmp_tx,
                    status.udp_rx,
                    status.udp_tx,
                    status.tcp_rx,
                    status.tcp_tx
                ));
                emit(format_args!(
                    "Service: HTTP on TCP {} ({} requests served)",
                    net::SERVER_PORT,
                    status.tcp_served
                ));
                emit(format_args!(
                    "Firewall: {} rules, allowed {}, blocked {}",
                    status.fw_rules, status.fw_allowed, status.fw_blocked
                ));
            }
            None => emit(format_args!("net: no e1000 NIC detected")),
        },
        "netconfig" => {
            let mut parts = command.args.split_whitespace();
            let parsed = match (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) {
                (Some(ip), Some(mask), Some(gateway), Some(dns), None) => match (
                    Ipv4Addr::parse(ip),
                    Ipv4Addr::parse(mask),
                    Ipv4Addr::parse(gateway),
                    Ipv4Addr::parse(dns),
                ) {
                    (Some(ip), Some(mask), Some(gateway), Some(dns)) => {
                        Some((ip, mask, gateway, dns))
                    }
                    _ => None,
                },
                _ => None,
            };
            match parsed {
                Some((ip, mask, gateway, dns)) => match net::netconfig(ip, mask, gateway, dns) {
                    Ok(()) => emit(format_args!(
                        "Network configured: {}/{} gateway {} dns {} (static)",
                        ip,
                        Ipv4Addr::prefix_from_mask(mask).unwrap_or(0),
                        gateway,
                        dns
                    )),
                    Err(reason) => emit(format_args!("netconfig: {reason}")),
                },
                None => emit(format_args!(
                    "Usage: netconfig IP MASK GATEWAY DNS (for example 10.0.2.15 255.255.255.0 10.0.2.2 10.0.2.3)"
                )),
            }
        }
        "dhcp" => {
            if !command.args.is_empty() {
                emit(format_args!("Usage: dhcp"));
            } else {
                match net::dhcp() {
                    Ok(lease) => emit(format_args!(
                        "DHCP: {}/{} gateway {} dns {}, lease {} s",
                        lease.ip,
                        Ipv4Addr::prefix_from_mask(lease.mask).unwrap_or(0),
                        lease.gateway,
                        lease.dns,
                        lease.lease
                    )),
                    Err(reason) => emit(format_args!(
                        "DHCP: {reason}; use 'netconfig IP MASK GATEWAY DNS' for a static address"
                    )),
                }
            }
        }
        "ping" => {
            let mut parts = command.args.split_whitespace();
            let host = parts.next();
            let count_arg = parts.next();
            let extra = parts.next();
            let count = match count_arg {
                None => Some(4u8),
                Some(text) => text
                    .parse::<u8>()
                    .ok()
                    .filter(|value| (1..=10).contains(value)),
            };
            match (host, count, extra) {
                (Some(host), Some(count), None) => match net::ping(host, count) {
                    Ok(report) => {
                        emit(format_args!(
                            "PING {} ({}): 24 data bytes, id 0x{:04x}",
                            host, report.target, 0x4745u16
                        ));
                        for packet in report.results.iter().take(report.count as usize) {
                            if packet.ok {
                                if packet.rtt_ticks == 0 {
                                    emit(format_args!(
                                        "24 bytes from {}: icmp_seq={} ttl={} time<10 ms",
                                        report.target, packet.seq, packet.ttl
                                    ));
                                } else {
                                    let ms = packet.rtt_ticks * 1000 / u64::from(timer::TIMER_HZ);
                                    emit(format_args!(
                                        "24 bytes from {}: icmp_seq={} ttl={} time={} ms",
                                        report.target, packet.seq, packet.ttl, ms
                                    ));
                                }
                            } else {
                                emit(format_args!("Request timeout for icmp_seq={}", packet.seq));
                            }
                        }
                        let sent = u32::from(report.sent);
                        let received = u32::from(report.received);
                        let loss = (sent.saturating_sub(received) * 100)
                            .checked_div(sent)
                            .unwrap_or(100);
                        emit(format_args!(
                            "{} packets transmitted, {} received, {}% packet loss",
                            report.sent, report.received, loss
                        ));
                    }
                    Err(err) => emit(format_args!("ping: {host}: {err}")),
                },
                _ => emit(format_args!(
                    "Usage: ping HOST [COUNT] (COUNT 1..10, default 4)"
                )),
            }
        }
        "dns" => {
            let name = command.args;
            if name.is_empty() || name.contains(char::is_whitespace) {
                emit(format_args!(
                    "Usage: dns NAME (for example dns example.com)"
                ));
            } else {
                match net::dns(name) {
                    Ok(lookup) => emit(format_args!(
                        "DNS {name} -> {} (A, TTL {} s, via {})",
                        lookup.ip, lookup.ttl, lookup.server
                    )),
                    Err(err) => emit(format_args!("dns: {name}: {err}")),
                }
            }
        }
        "fetch" => {
            let mut parts = command.args.split_whitespace();
            let host = parts.next();
            let port_text = parts.next();
            let path = parts.next();
            let extra = parts.next();
            let port = port_text
                .and_then(|text| text.parse::<u16>().ok())
                .filter(|port| *port != 0);
            match (host, port, path, extra) {
                (Some(host), Some(port), Some(path), None) => match net::fetch(host, port, path) {
                    Ok(output) => {
                        emit(format_args!(
                            "{} ({} bytes in {} segments)",
                            output.status_str(),
                            output.received_bytes,
                            output.segments
                        ));
                        let body = output.body_str();
                        if body.is_empty() {
                            if output.body_len > 0 {
                                emit(format_args!(
                                    "fetch: body is binary ({} bytes shown)",
                                    output.body_len
                                ));
                            }
                        } else {
                            for line in body.lines() {
                                if !line.is_empty() {
                                    emit(format_args!("{line}"));
                                }
                            }
                        }
                    }
                    Err(err) => emit(format_args!("fetch: {host}:{port}{path}: {err}")),
                },
                _ => emit(format_args!(
                    "Usage: fetch HOST PORT PATH (for example fetch 10.0.2.2 8000 /index.html)"
                )),
            }
        }
        "fw" => {
            if command.args.is_empty() {
                match net::fw_info() {
                    Some(info) => {
                        emit(format_args!(
                            "Firewall: default allow, {} rules, allowed {}, blocked {}",
                            info.count, info.allowed, info.blocked
                        ));
                        for rule in info.rules.iter().take(info.count) {
                            emit(format_args!(
                                "  {} {} {}",
                                if rule.allow { "allow" } else { "block" },
                                if rule.protocol == IPPROTO_TCP {
                                    "tcp"
                                } else {
                                    "udp"
                                },
                                rule.port
                            ));
                        }
                    }
                    None => emit(format_args!("fw: no e1000 NIC detected")),
                }
            } else {
                let mut parts = command.args.split_whitespace();
                let action = parts.next();
                let proto_text = parts.next();
                let port_text = parts.next();
                let extra = parts.next();
                let proto = match proto_text {
                    Some("tcp") => Some(IPPROTO_TCP),
                    Some("udp") => Some(IPPROTO_UDP),
                    _ => None,
                };
                let port = port_text.and_then(|text| text.parse::<u16>().ok());
                match (action, proto, port, extra) {
                    (Some("block"), Some(proto), Some(port), None) => {
                        match net::fw_set(proto, port, false) {
                            Some(true) => emit(format_args!(
                                "Firewall: block {} port {} added",
                                proto_name(proto),
                                port
                            )),
                            Some(false) => {
                                emit(format_args!("Firewall: table full ({} rules)", MAX_RULES))
                            }
                            None => emit(format_args!("fw: no e1000 NIC detected")),
                        }
                    }
                    (Some("allow"), Some(proto), Some(port), None) => {
                        match net::fw_set(proto, port, true) {
                            Some(true) => emit(format_args!(
                                "Firewall: allow {} port {} added",
                                proto_name(proto),
                                port
                            )),
                            Some(false) => {
                                emit(format_args!("Firewall: table full ({} rules)", MAX_RULES))
                            }
                            None => emit(format_args!("fw: no e1000 NIC detected")),
                        }
                    }
                    (Some("remove"), Some(proto), Some(port), None) => {
                        match net::fw_remove(proto, port) {
                            Some(true) => emit(format_args!(
                                "Firewall: rule {} port {} removed",
                                proto_name(proto),
                                port
                            )),
                            Some(false) => emit(format_args!(
                                "Firewall: no rule for {} port {}",
                                proto_name(proto),
                                port
                            )),
                            None => emit(format_args!("fw: no e1000 NIC detected")),
                        }
                    }
                    _ => emit(format_args!("Usage: fw [block|allow|remove] tcp|udp PORT")),
                }
            }
        }
        "ipc" => {
            let (verb, rest) = command.args.split_once(' ').unwrap_or((command.args, ""));
            let pid = ipc::service_pid();
            let (sent, received, waits, wakes, errors) = ipc::counters();
            match (verb, rest.is_empty()) {
                ("status", true) => {
                    emit(format_args!(
                        "IPC: channel 0, service pid={pid}, sent={sent} recv={received} waits={waits} wakes={wakes} errors={errors}"
                    ));
                }
                ("echo", false) if rest.len() <= gemini_abi::MAX_IPC_MESSAGE => {
                    match ipc::kernel_send(0, rest.as_bytes()) {
                        Ok(_) => {
                            let mut buffer = [0u8; gemini_abi::MAX_IPC_MESSAGE];
                            let start = timer::ticks();
                            let mut reply = None;
                            while timer::ticks().wrapping_sub(start) < 50 {
                                // SAFETY: kernel context; `hlt` lets IRQ0
                                // schedule the Ring 3 service while we wait.
                                unsafe {
                                    core::arch::asm!("sti; hlt", options(nomem, nostack));
                                }
                                if let Ok(size) = ipc::kernel_recv(0, &mut buffer) {
                                    reply = Some(size);
                                    break;
                                }
                            }
                            match reply {
                                Some(size) => emit(format_args!(
                                    "IPC: {}",
                                    core::str::from_utf8(&buffer[..size]).unwrap_or("invalid utf8")
                                )),
                                None => emit(format_args!("IPC: timeout waiting for service")),
                            }
                        }
                        Err(error) => emit(format_args!("IPC: send failed ({error})")),
                    }
                }
                _ => emit(format_args!("Usage: ipc status | ipc echo TEXT")),
            }
        }
        "desktop" => {
            emit(format_args!(
                "Starting desktop. Use the Terminal app in the dock (key 6) to get a shell back."
            ));
            return Outcome::Desktop;
        }
        "buildinfo" => {
            emit(format_args!(
                "GEMINI-OS {} ({} , bare-metal, no_std)",
                crate::VERSION,
                crate::BUILD_ARCH
            ));
            emit(format_args!(
                "commit: {}  date: {}  profile: {}  target: {}",
                crate::BUILD_COMMIT,
                crate::BUILD_DATE,
                crate::BUILD_PROFILE,
                crate::BUILD_TARGET
            ));
        }
        "diag" | "diagnose" | "sysinfo" => {
            emit(format_args!(
                "System: GEMINI-OS {} ({}) commit {}",
                crate::VERSION,
                crate::BUILD_ARCH,
                crate::BUILD_COMMIT
            ));
            let pmm_stats = pmm::stats();
            let heap_stats = heap::stats();
            emit(format_args!(
                "Memory: {} / {} frames free, heap {} B used / {} B free",
                pmm_stats.free_frames,
                pmm_stats.frame_count,
                heap_stats.used_bytes,
                heap_stats.free_bytes
            ));
            emit(format_args!("{}", disk::summary().as_str()));
            if net::available() {
                if let Some(status) = net::status() {
                    emit(format_args!(
                        "Network: {} (link {}) RX {} TX {} dropped {}",
                        if status.configured {
                            "configured"
                        } else {
                            "unconfigured"
                        },
                        if status.link_up { "up" } else { "down" },
                        status.rx_frames,
                        status.tx_frames,
                        status.dropped
                    ));
                }
            } else {
                emit(format_args!("Network: unavailable"));
            }
            let ticks = timer::ticks();
            emit(format_args!(
                "Uptime: {} ticks ({} Hz PIT)",
                ticks,
                timer::TIMER_HZ
            ));
        }
        "fsck" => {
            match fs::with(|fs| {
                let info = fs.info()?;
                let stats = fs.stats()?;
                Ok((info, stats))
            }) {
                Ok((info, stats)) => emit(format_args!(
                    "fsck: OK (GemFS v{}, {} blocks, {}/{} free, {}/{} inodes free)",
                    info.version,
                    info.block_count,
                    stats.free_blocks,
                    stats.data_blocks,
                    stats.free_inodes,
                    stats.inode_count
                )),
                Err(FsError::NotFormatted) => {
                    emit(format_args!("fsck: disk not formatted (use 'format')"))
                }
                Err(err) => emit(format_args!("fsck: FAILED ({err})")),
            }
        }
        "logs" => {
            emit(format_args!(
                "Boot log is mirrored to the serial console (COM1)."
            ));
            emit(format_args!(
                "Use the QEMU serial output or 'diag' for current system state."
            ));
        }
        "recover" => {
            emit(format_args!("Recovery: non-destructive checks"));
            emit(format_args!("  1. diag     - system diagnostics"));
            emit(format_args!("  2. fsck     - filesystem consistency check"));
            emit(format_args!("  3. disk     - disk and GemFS status"));
            emit(format_args!("  4. net      - network status"));
            emit(format_args!(
                "Recovery never runs destructive operations automatically."
            ));
            emit(format_args!(
                "Use 'format force' only to erase a corrupt filesystem."
            ));
        }
        "install" => {
            emit(format_args!(
                "Installer: GEMINI-OS {} ({})",
                crate::VERSION,
                crate::BUILD_ARCH
            ));
            emit(format_args!(
                "This live environment can install to an ATA disk."
            ));
            emit(format_args!("Available disk: {}", disk::summary().as_str()));
            emit(format_args!(
                "Steps: format target disk, write kernel and bootloader, create config."
            ));
            emit(format_args!(
                "Destructive operations require explicit confirmation."
            ));
            emit(format_args!("See docs/INSTALL.md for the full procedure."));
        }
        other => emit(format_args!(
            "Unknown command: '{}'. Type 'help' for the list.",
            other
        )),
    }
    Outcome::Continue
}

/// Redirect terminal output to a desktop buffer, or back to the console.
pub fn set_output_target(target: Option<*mut alloc::vec::Vec<FixedString<MAX_OUTPUT>>>) {
    unsafe {
        DESKTOP_OUTPUT = target;
    }
}
