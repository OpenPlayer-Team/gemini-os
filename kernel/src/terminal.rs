//! Interactive terminal commands (milestone 0.3).
//!
//! Commands only read kernel state (PMM, heap, PIT, version) or print text.
//! The kernel starts no external program and touches no disk or network.
//! Every output line is mirrored to COM1 with the `[terminal]` prefix so the
//! automated QEMU test can check real command results.

use core::fmt::{self, Write as _};

use gemini_memory::pmm::PAGE_SIZE;
use gemini_shell::History;

use crate::bootlog::FixedString;
use crate::{console, console_fb, heap, pmm, timer};

/// Command names shown by `help`.
const COMMAND_LIST: &str = "help, mem, ticks, uptime, version, history, echo, clear";
/// Maximum length of one mirrored output line.
const MAX_OUTPUT: usize = 160;

/// What the main loop must do after a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Keep the current screen and show a new prompt.
    Continue,
    /// Clear the screen and print a fresh prompt at the top.
    Clear,
}

/// Print one output line on the console and mirror it to the serial port.
fn emit(args: fmt::Arguments<'_>) {
    let mut line = FixedString::<MAX_OUTPUT>::new();
    let _ = line.write_fmt(args);
    console_fb::print_line(line.as_str());
    console::write_str("[terminal] ");
    console::write_str(line.as_str());
    console::write_str("\n");
}

/// Write a serial-only line (used when the console is about to be cleared).
fn emit_serial(args: fmt::Arguments<'_>) {
    console::write_str("[terminal] ");
    console::write_fmt(args);
    console::write_str("\n");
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
        "version" => emit(format_args!(
            "GEMINI-OS {} (x86_64, bare-metal, no_std)",
            crate::VERSION
        )),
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
        other => emit(format_args!(
            "Unknown command: '{}'. Type 'help' for the list.",
            other
        )),
    }
    Outcome::Continue
}
