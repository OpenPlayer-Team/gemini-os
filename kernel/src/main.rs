//! GEMINI-OS 0.5.0 kernel entry point.
//!
//! Bare-metal x86_64 kernel loaded by Limine (protocol base revision 6).
//! Milestone 0.5 adds networking: Intel e1000 82540EM driver (polled DMA
//! rings), IPv4 stack (ARP, ICMP, UDP, TCP, DHCP, DNS), firewall rules,
//! HTTP/1.0 service on port 8080 and terminal network commands.
//! Milestone 0.4 added disk storage (ATA PIO + GemFS v1). Milestone 0.3
//! provides the interactive terminal (editable input line, history, built-in
//! commands). Milestone 0.2 provides memory management, own GDT/TSS and IDT,
//! PIC remapping, PIT timer, PS/2 keyboard on IRQ1 and the framebuffer
//! text console.

#![no_std]
#![no_main]
#![forbid(unsafe_op_in_unsafe_fn)]

extern crate alloc;

mod arch;
mod bootlog;
mod bootui;
mod console;
mod console_fb;
mod design;
mod desktop;
mod disk;
mod fs;
mod heap;
mod input;
mod ipc;
mod limine;
mod memory;
mod net;
mod paging;
mod pci;
mod pmm;
mod proc;
mod rtc;
mod sync;
mod terminal;
mod timer;
mod ui;

use core::fmt::Write as _;
use core::panic::PanicInfo;

use gemini_framebuffer::{Framebuffer, FramebufferConfig};
use gemini_keyboard::KeyEvent;
use gemini_memory::pmm::PAGE_SIZE;
use gemini_memory::{MemoryAccumulator, MemoryRegion};
use gemini_serial::DEFAULT_BAUD;
use gemini_shell::LineEditor;

use crate::bootlog::{BootLog, FixedString};
use crate::sync::SyncUnsafeCell;

/// Kernel version reported at boot.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Build metadata captured at compile time (see kernel/build.rs).
const BUILD_COMMIT: &str = env!("GEMINI_BUILD_COMMIT");
#[allow(dead_code)]
const BUILD_COMMIT_FULL: &str = env!("GEMINI_BUILD_COMMIT_FULL");
const BUILD_DATE: &str = env!("GEMINI_BUILD_DATE");
const BUILD_PROFILE: &str = env!("GEMINI_BUILD_PROFILE");
const BUILD_ARCH: &str = env!("GEMINI_BUILD_ARCH");
const BUILD_TARGET: &str = env!("GEMINI_BUILD_TARGET");

/// Framebuffer handle used by the panic handler. Set once during boot.
static FRAMEBUFFER: SyncUnsafeCell<Option<Framebuffer>> = SyncUnsafeCell::new(None);

fn framebuffer() -> Option<Framebuffer> {
    // SAFETY: single boot CPU; reads a Copy handle left by `_start`.
    unsafe { *FRAMEBUFFER.get() }
}

/// Mask interrupts and halt forever.
fn halt_forever() -> ! {
    loop {
        // SAFETY: no return path; `cli` and `hlt` are valid in ring 0.
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // Limine enters with interrupts disabled. Keep them masked until the GDT,
    // IDT, PIC, PIT and keyboard are ready (milestone 0.2).
    // SAFETY: `cli` is always valid in ring 0.
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
    }

    let serial = console::init_serial();
    let mut log = BootLog::new();

    if serial.loopback_ok {
        log.ok(format_args!(
            "Serial COM1: 16550 UART, {DEFAULT_BAUD} 8N1, loopback passed"
        ));
    } else {
        log.warn(format_args!(
            "Serial COM1: 16550 UART, {DEFAULT_BAUD} 8N1, loopback FAILED"
        ));
    }

    if !limine::base_revision_supported() {
        console::println_fmt(format_args!(
            "GEMINI-OS:BOOT_FAIL reason=unsupported_limine_base_revision"
        ));
        halt_forever();
    }
    let base_revision = limine::loaded_base_revision();

    match limine::bootloader_info() {
        Some(info) => {
            // SAFETY: Limine returns valid NUL-terminated strings; the helper
            // checks for null and caps the scan.
            let name = unsafe { limine::cstr_to_str(info.name) }.unwrap_or("unknown");
            let version = unsafe { limine::cstr_to_str(info.version) }.unwrap_or("unknown");
            log.ok(format_args!(
                "Limine handoff: {name} {version}, protocol base revision {base_revision}"
            ));
        }
        None => log.warn(format_args!(
            "Limine handoff: bootloader info missing (protocol base revision {base_revision})"
        )),
    }

    match limine::cmdline() {
        Some(cmdline) if !cmdline.is_empty() => {
            log.info(format_args!("Kernel cmdline: {cmdline}"));
        }
        _ => log.info(format_args!("Kernel cmdline: (empty)")),
    }

    match limine::firmware_type() {
        Some(0) => log.ok(format_args!("Firmware: x86 BIOS")),
        Some(1) => log.ok(format_args!("Firmware: EFI32")),
        Some(2) => log.ok(format_args!("Firmware: EFI64")),
        Some(other) => log.warn(format_args!("Firmware: unknown type {other}")),
        None => log.warn(format_args!(
            "Firmware: type not provided by the bootloader"
        )),
    }

    // Framebuffer handoff.
    let mut screen: Option<Framebuffer> = None;
    match limine::framebuffer() {
        Some(info) => {
            let config = FramebufferConfig {
                address: info.address,
                width: usize::try_from(info.width).unwrap_or(0),
                height: usize::try_from(info.height).unwrap_or(0),
                pitch: usize::try_from(info.pitch).unwrap_or(0),
                bpp: info.bpp,
                memory_model: info.memory_model,
                red_mask_size: info.red_mask_size,
                red_mask_shift: info.red_mask_shift,
                green_mask_size: info.green_mask_size,
                green_mask_shift: info.green_mask_shift,
                blue_mask_size: info.blue_mask_size,
                blue_mask_shift: info.blue_mask_shift,
            };
            // SAFETY: Limine reports a mapped framebuffer at `address` with
            // `pitch * height` bytes; the driver validates the geometry.
            match unsafe { Framebuffer::new(config) } {
                Ok(fb) => {
                    log.ok(format_args!(
                        "Framebuffer: {}x{}, pitch {}, 32 bpp RGB at 0x{:x}",
                        fb.width(),
                        fb.height(),
                        fb.pitch(),
                        info.address as u64
                    ));
                    screen = Some(fb);
                }
                Err(err) => log.warn(format_args!(
                    "Framebuffer: unusable ({err}); serial log only"
                )),
            }
        }
        None => log.warn(format_args!(
            "Framebuffer: not provided by the bootloader; serial log only"
        )),
    }

    if let Some(fb) = screen {
        // SAFETY: single boot CPU, no other access to FRAMEBUFFER exists yet.
        unsafe {
            *FRAMEBUFFER.get() = Some(fb);
        }
        console_fb::init(fb);
        for entry in log.entries() {
            console_fb::log_line(entry.level, entry.text.as_str());
        }
    }

    // Higher-half direct map.
    match limine::hhdm_offset() {
        Some(offset) => {
            paging::init(offset);
            log.ok(format_args!("HHDM: direct map offset 0x{offset:016x}"));
        }
        None => log.warn(format_args!("HHDM: offset not provided by the bootloader")),
    }

    // Memory map summary (also used by the PMM below).
    let memmap = limine::memmap();
    match memmap {
        Some(map) if map.raw_entry_count() > 0 => {
            let mut memory = MemoryAccumulator::new();
            for index in 0..map.capped_entry_count() {
                if let Some(entry) = map.entry(index) {
                    memory.add(MemoryRegion::new(
                        entry.base,
                        entry.length,
                        u32::try_from(entry.kind).unwrap_or(u32::MAX),
                    ));
                }
            }
            let summary = memory.summary();
            log.ok(format_args!(
                "Memory map: {} regions, {} MiB usable in {} ranges",
                summary.region_count,
                summary.usable_mib(),
                summary.usable_regions
            ));
            if map.raw_entry_count() > limine::MAX_MEMMAP_ENTRIES {
                log.warn(format_args!(
                    "Memory map: truncated {} entries to {}",
                    map.raw_entry_count(),
                    limine::MAX_MEMMAP_ENTRIES
                ));
            }
        }
        _ => log.warn(format_args!("Memory map: not provided by the bootloader")),
    }

    // Own GDT and TSS (interrupt stacks for #DF and NMI).
    arch::x86_64::gdt::init();
    let descriptors = arch::x86_64::gdt::loaded();
    if descriptors.cs == arch::x86_64::KERNEL_CS
        && descriptors.tr == arch::x86_64::gdt::TSS_SELECTOR
    {
        log.ok(format_args!(
            "CPU: GDT loaded (CS=0x{:x}), TSS active (TR=0x{:x})",
            descriptors.cs, descriptors.tr
        ));
    } else {
        log.warn(format_args!(
            "CPU: descriptor reload failed (CS=0x{:x}, TR=0x{:x})",
            descriptors.cs, descriptors.tr
        ));
    }

    // Own IDT (exceptions 0..31, PIC IRQs 32..47) and PIC remap.
    arch::x86_64::idt::init();
    let (idt_base, idt_limit) = arch::x86_64::idt::loaded();
    if idt_base == arch::x86_64::idt::base() && idt_limit == 256 * 16 - 1 {
        log.ok(format_args!(
            "CPU: IDT loaded (256 vectors, limit {idt_limit})"
        ));
    } else {
        log.warn(format_args!(
            "CPU: IDT check failed (base 0x{idt_base:016x}, limit {idt_limit})"
        ));
    }
    arch::x86_64::pic::remap(arch::x86_64::pic::VECTOR_BASE);
    log.ok(format_args!("PIC: 8259 remapped to vectors 32-47"));

    // Physical memory manager from the Limine memory map.
    match memmap {
        Some(map) => match pmm::init(map) {
            Some(stats) => {
                let free_mib = stats.free_frames as u64 * PAGE_SIZE / (1024 * 1024);
                log.ok(format_args!(
                    "PMM: bitmap, {} of {} frames free ({} MiB)",
                    stats.free_frames, stats.frame_count, free_mib
                ));
            }
            None => log.warn(format_args!("PMM: no usable memory in the memory map")),
        },
        None => log.warn(format_args!("PMM: memory map unavailable")),
    }

    // Own page tables for the heap range + free-list heap + self-test.
    match memory::setup_heap() {
        Ok(report) => {
            log.ok(format_args!(
                "Paging: {} pages mapped at 0x{:016x} (own PT)",
                report.pages, report.base
            ));
            log.ok(format_args!(
                "Heap: {} KiB free-list, Vec/Box self-test OK (sum {}, leaked 0 B)",
                report.bytes / 1024,
                report.checksum
            ));
        }
        Err(reason) => log.warn(format_args!("Heap: not available ({reason})")),
    }

    // Ring 3 prerequisites: NX and the process table (0.6-A1).
    paging::enable_nx();
    proc::init();
    let mut loaded_processes = 0u64;
    let mut service_pid = 0u64;
    if let Some(modules) = limine::modules() {
        for index in 0..modules.count() {
            let Some(module) = modules.module(index) else {
                continue;
            };
            let label = module.label().unwrap_or("unknown");
            log.info(format_args!("Module: {label} ({} bytes)", module.size));
            match module.bytes() {
                Some(bytes) => match proc::spawn(bytes) {
                    Ok(pid) => {
                        loaded_processes += 1;
                        log.ok(format_args!(
                            "Process: pid={pid} label={label} loaded as Ring 3 ELF"
                        ));
                        if label == "ai-service" {
                            service_pid = pid;
                        }
                    }
                    Err(reason) => {
                        log.warn(format_args!("Process: {label} not started ({reason})"))
                    }
                },
                None => log.warn(format_args!("Module: {label} has no readable data")),
            }
        }
    }
    log.ok(format_args!(
        "Scheduler: round-robin, quantum {} ticks, {} Ring 3 processes ready",
        proc::QUANTUM_TICKS,
        loaded_processes
    ));
    if service_pid != 0 {
        log.ok(format_args!(
            "Supervisor: starting service pid={service_pid} as separate ELF"
        ));
        ipc::supervisor_start(service_pid);
    } else {
        log.warn(format_args!("Supervisor: ipc-service module missing"));
    }

    // Local APIC pass-through for PIC interrupts (needs the PMM and paging).
    match arch::x86_64::apic::enable_pic_passthrough() {
        Ok(0) => log.ok(format_args!(
            "APIC: disabled, PIC INTR goes directly to CPU"
        )),
        Ok(value) => log.ok(format_args!(
            "APIC: LINT0 ExtINT unmasked (0x{value:08x}) for PIC pass-through"
        )),
        Err(reason) => log.warn(format_args!("APIC: PIC pass-through failed ({reason})")),
    }

    // Timer and keyboard, then unmask IRQ0 and IRQ1.
    match timer::init() {
        Some(divisor) => log.ok(format_args!(
            "Timer: PIT channel 0 at {} Hz armed (divisor {})",
            timer::TIMER_HZ,
            divisor
        )),
        None => log.warn(format_args!("Timer: PIT setup failed")),
    }
    if input::init() {
        log.ok(format_args!(
            "Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok"
        ));
    } else {
        log.warn(format_args!("Keyboard: PS/2 enable did not get an ACK"));
    }
    if input::init_mouse() {
        log.ok(format_args!(
            "Mouse: PS/2 enabled on IRQ12, 3-byte packets, ACK ok"
        ));
    } else {
        log.info(format_args!(
            "Mouse: PS/2 not acknowledged; pointer stays disabled"
        ));
    }
    match disk::init() {
        Some(info) => log.ok(format_args!(
            "Disk: ATA PIO primary master, {}, {} sectors ({} KiB)",
            info.model(),
            info.sectors,
            u64::from(info.sectors) / 2
        )),
        None => log.info(format_args!(
            "Disk: no ATA drive on primary master; filesystem commands unavailable"
        )),
    }
    match net::init() {
        Some(info) => {
            let mac = net::format_mac(&info.mac);
            if info.link_up {
                log.ok(format_args!(
                    "Net: Intel e1000 82540EM, MAC {}, link up",
                    mac.as_str()
                ));
            } else {
                log.warn(format_args!(
                    "Net: Intel e1000 82540EM, MAC {}, link down",
                    mac.as_str()
                ));
            }
        }
        None => log.info(format_args!(
            "Net: no e1000 NIC found; networking commands unavailable"
        )),
    }
    arch::x86_64::pic::unmask(0);
    arch::x86_64::pic::unmask(1);
    // IRQ12 (PS/2 mouse) arrives through the slave PIC cascade on IRQ2.
    arch::x86_64::pic::unmask(2);
    arch::x86_64::pic::unmask(12);

    // Interrupts on from here on.
    // SAFETY: GDT, IDT, PIC and PIT are set up; the CPU can take IRQs.
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
    }
    let irq_enabled = sync::interrupts_enabled();

    // Controlled fault self-test: `int3` must trap and resume after iretq.
    let before = arch::x86_64::idt::breakpoints();
    // SAFETY: vector 3 is handled by the IDT and returns after `int3`.
    unsafe {
        core::arch::asm!("int3", options(nomem, nostack));
    }
    let after = arch::x86_64::idt::breakpoints();
    if after == before + 1 && irq_enabled {
        log.ok(format_args!(
            "Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel"
        ));
    } else {
        log.warn(format_args!(
            "Interrupts: self-test failed (IF={}, {} -> {})",
            irq_enabled, before, after
        ));
    }

    // Timer self-test: wait for 10 PIT ticks (100 ms nominal).
    let start_ticks = timer::ticks();
    let mut spins: u64 = 0;
    while timer::ticks().wrapping_sub(start_ticks) < 10 && spins < 400_000_000 {
        core::hint::spin_loop();
        spins += 1;
    }
    let elapsed = timer::ticks().wrapping_sub(start_ticks);
    if elapsed >= 10 {
        log.ok(format_args!(
            "Timer: tick self-test passed ({} IRQ0 ticks)",
            elapsed
        ));
    } else {
        log.warn(format_args!(
            "Timer: tick self-test FAILED ({} ticks in {} spins)",
            elapsed, spins
        ));
    }

    if net::available() {
        match net::dhcp() {
            Ok(lease) => {
                let prefix = gemini_net::Ipv4Addr::prefix_from_mask(lease.mask).unwrap_or(0);
                log.ok(format_args!(
                    "Net: DHCP {}/{} gateway {} dns {}, lease {} s",
                    lease.ip, prefix, lease.gateway, lease.dns, lease.lease
                ));
            }
            Err(reason) => log.info(format_args!(
                "Net: DHCP failed ({reason}); use 'netconfig IP MASK GATEWAY DNS'"
            )),
        }
    }

    log.ok(format_args!(
        "Terminal: line editor ready (max {} chars, history {} entries)",
        gemini_shell::LINE_MAX,
        gemini_shell::HISTORY_CAPACITY
    ));
    log.ok(format_args!(
        "Kernel: GEMINI-OS {VERSION} x86_64, interrupts active"
    ));

    // Boot policy: the graphical desktop is the default operating environment.
    // The serial/terminal shell is only started when the kernel command line
    // explicitly asks for it (`gemini.mode=terminal`), which is used for
    // diagnostics and automated keyboard tests. Graphical failures never fall
    // back to a terminal-first boot: a missing framebuffer logs a controlled
    // recovery marker and stops, and a desktop session that ends is restarted.
    let cmdline = limine::cmdline().unwrap_or("");
    let mode = if cmdline.contains("gemini.mode=terminal") {
        "terminal"
    } else if cmdline.contains("gemini.mode=recovery") {
        "recovery"
    } else if cmdline.contains("gemini.mode=install") {
        "install"
    } else if cmdline.contains("gemini.mode=live-terminal") {
        "live-terminal"
    } else {
        "desktop"
    };
    let terminal_mode = mode != "desktop";
    if !terminal_mode {
        let Some(fb) = framebuffer() else {
            // Nothing can be drawn without a framebuffer: report on the
            // serial line and stop instead of dropping into a text terminal.
            console::println_fmt(format_args!(
                "GEMINI-OS:GRAPHICS_FAIL reason=no_framebuffer recovery=halt"
            ));
            halt_forever();
        };
        if let Some(why) = desktop::graphics_preflight(&fb) {
            console::println_fmt(format_args!(
                "GEMINI-OS:GRAPHICS_FAIL reason={why} recovery=halt"
            ));
            bootui::render_panic(
                &fb,
                "Graphics initialisation failed: the framebuffer geometry is not usable.\nSerial log: GEMINI-OS:GRAPHICS_FAIL",
            );
            halt_forever();
        }
        loop {
            console::println_fmt(format_args!("GEMINI-OS:DESKTOP_START version={VERSION}"));
            desktop::run(fb);
            console::println_fmt(format_args!(
                "GEMINI-OS:DESKTOP_EXIT target=desktop_restart"
            ));
        }
    }

    console_fb::print_line("Type 'help' for commands. Line editing and history are active.");
    console_fb::prompt();
    console_fb::redraw();
    console::println_fmt(format_args!(
        "GEMINI-OS:BOOT_OK version={VERSION} arch=x86_64 mode={mode}"
    ));

    // Interactive terminal loop: wake on IRQ0/IRQ1 and consume key events.
    let mut editor = LineEditor::new();
    loop {
        // SAFETY: interrupts are enabled; hlt wakes on the next IRQ.
        unsafe {
            core::arch::asm!("sti; hlt", options(nomem, nostack));
        }
        net::poll();
        while let Some(event) = input::pop() {
            let redraw = match event {
                KeyEvent::Char(ch) => editor.insert(ch),
                KeyEvent::Backspace => editor.backspace(),
                KeyEvent::Delete => editor.delete(),
                KeyEvent::Left => editor.move_left(),
                KeyEvent::Right => editor.move_right(),
                KeyEvent::Home => editor.move_home(),
                KeyEvent::End => editor.move_end(),
                KeyEvent::Up => editor.history_prev(),
                KeyEvent::Down => editor.history_next(),
                KeyEvent::Escape | KeyEvent::Tab | KeyEvent::AltTab | KeyEvent::AltF4 => false,
                KeyEvent::Enter => {
                    let submitted = editor.accept();
                    console::println_fmt(format_args!(
                        "[gemini] Console input: \"{}\"",
                        submitted.as_str()
                    ));
                    console_fb::end_line();
                    match terminal::execute(submitted.as_str(), editor.history()) {
                        terminal::Outcome::Continue => {
                            console_fb::prompt();
                            console_fb::redraw();
                        }
                        terminal::Outcome::Clear => console_fb::clear_screen(),
                        terminal::Outcome::Desktop => {
                            if let Some(fb) = framebuffer() {
                                console::println_fmt(format_args!(
                                    "GEMINI-OS:DESKTOP_START version={VERSION}"
                                ));
                                desktop::run(fb);
                                console::println_fmt(format_args!(
                                    "GEMINI-OS:DESKTOP_EXIT target=terminal"
                                ));
                            } else {
                                console_fb::print_line("Desktop unavailable: no framebuffer.");
                            }
                            console_fb::print_line(
                                "Type 'help' for commands. Line editing and history are active.",
                            );
                            console_fb::prompt();
                            console_fb::redraw();
                        }
                    }
                    false
                }
            };
            if redraw {
                console_fb::update_input(editor.text(), editor.cursor());
            }
        }
    }
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    // Best effort only: no locks, no allocation, no panicking calls.
    // SAFETY: `cli` is always valid in ring 0.
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
    }
    console::write_str("\nGEMINI-OS:PANIC ");
    console::write_fmt(format_args!("{info}"));
    console::write_str("\n");

    if let Some(fb) = framebuffer() {
        let mut message = FixedString::<160>::new();
        let _ = write!(message, "{info}");
        bootui::render_panic(&fb, message.as_str());
    }
    halt_forever();
}
