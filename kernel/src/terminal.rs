//! Interactive terminal commands (milestone 0.4).
//!
//! Commands read kernel state (PMM, heap, PIT, version), print text and, since
//! milestone 0.4, manage files on the ATA disk through GemFS. The kernel starts
//! no external program and touches no network. Every output line is mirrored
//! to COM1 with the `[terminal]` prefix so the automated QEMU test can check
//! real command results.

use core::fmt::{self, Write as _};

use gemini_fs::{
    DIR_MODE_DEFAULT, DirEntry, FsError, KIND_DIR, MAX_DIR_ENTRIES, MAX_FILE_SIZE, format_mode,
};
use gemini_memory::pmm::PAGE_SIZE;
use gemini_shell::History;

use crate::bootlog::FixedString;
use crate::{console, console_fb, disk, fs, heap, pmm, timer};

/// Command names shown on the first line of `help`.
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
                "Filesystem: disk, format [force], ls [DIR], cat FILE, write FILE TEXT,"
            ));
            emit(format_args!(
                "Filesystem: mkdir DIR, rm FILE, rmdir DIR, chmod MODE PATH."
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
        other => emit(format_args!(
            "Unknown command: '{}'. Type 'help' for the list.",
            other
        )),
    }
    Outcome::Continue
}
