//! GEMINI-OS 0.1.0 kernel entry point.
//!
//! Bare-metal x86_64 kernel loaded by Limine (protocol base revision 6). The
//! kernel initialises COM1, validates the boot handoff, builds a boot report
//! from real bootloader data, renders it on the framebuffer and prints a
//! machine-readable completion marker on the serial console.

#![no_std]
#![no_main]
#![forbid(unsafe_op_in_unsafe_fn)]

mod bootlog;
mod bootui;
mod console;
mod limine;
mod sync;

use core::fmt::Write as _;
use core::panic::PanicInfo;

use gemini_framebuffer::{Framebuffer, FramebufferConfig};
use gemini_memory::{MemoryAccumulator, MemoryRegion};
use gemini_serial::DEFAULT_BAUD;

use crate::bootlog::{BootLog, FixedString};
use crate::sync::SyncUnsafeCell;

/// Kernel version reported at boot.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Framebuffer handle used by the panic handler. Set once during boot.
static FRAMEBUFFER: SyncUnsafeCell<Option<Framebuffer>> = SyncUnsafeCell::new(None);

fn framebuffer() -> Option<Framebuffer> {
    // SAFETY: single boot CPU; reads a Copy handle left by `_start`.
    unsafe { *FRAMEBUFFER.get() }
}

/// Mask interrupts and halt forever.
fn halt_forever() -> ! {
    loop {
        // SAFETY: no IDT is installed in 0.1, so interrupts must stay masked.
        // `hlt` parks the CPU until the next interrupt (NMI/SMI/reset).
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // Limine enters with interrupts disabled. Keep them masked in 0.1 because
    // GDT/IDT, timer and scheduler arrive in milestone 0.2.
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
                        "Framebuffer: {}x{}, pitch {}, 32 bpp RGB",
                        fb.width(),
                        fb.height(),
                        fb.pitch()
                    ));
                    screen = Some(fb);
                }
                Err(err) => log.warn(format_args!(
                    "Framebuffer: unusable ({err}); mode {}x{} pitch {} bpp {} model {}",
                    info.width, info.height, info.pitch, info.bpp, info.memory_model
                )),
            }
        }
        None => log.warn(format_args!(
            "Framebuffer: not provided by the bootloader; serial log only"
        )),
    }

    // Higher-half direct map.
    match limine::hhdm_offset() {
        Some(offset) => log.ok(format_args!("HHDM: direct map offset 0x{offset:016x}")),
        None => log.warn(format_args!("HHDM: offset not provided by the bootloader")),
    }

    // Memory map summary.
    match limine::memmap() {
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

    log.ok(format_args!(
        "Kernel: GEMINI-OS {VERSION} x86_64, panic handler active"
    ));
    log.info(format_args!(
        "Interrupts: masked; IDT, timer and scheduler in milestone 0.2"
    ));

    if let Some(fb) = screen {
        // SAFETY: single boot CPU, no other access to FRAMEBUFFER exists yet.
        unsafe {
            *FRAMEBUFFER.get() = Some(fb);
        }
        bootui::render(&fb, &log);
    }

    console::println_fmt(format_args!(
        "GEMINI-OS:BOOT_OK version={VERSION} arch=x86_64 mode=console"
    ));
    halt_forever();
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
