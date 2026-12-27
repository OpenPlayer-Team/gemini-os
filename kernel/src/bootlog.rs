//! Boot report collected during kernel start-up.
//!
//! Every fact is printed to the serial console as it is recorded, kept in a
//! fixed-size buffer for the framebuffer console replay and, once the console
//! is active, appended to the text grid. No heap is needed.

use core::fmt::{self, Write};

use crate::console;

/// Maximum number of lines kept for the framebuffer replay.
pub const MAX_ENTRIES: usize = 32;
/// Maximum length of one report line in bytes (UTF-8).
const LINE_CAPACITY: usize = 112;

/// Severity of a boot report line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// A boot step completed as expected.
    Ok,
    /// Informational state, neither a check nor a problem.
    Info,
    /// A boot step completed with a degraded or missing feature.
    Warn,
}

/// Small fixed-capacity UTF-8 string buffer.
#[derive(Clone, Copy)]
pub struct FixedString<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> FixedString<N> {
    /// Create an empty string.
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    /// Borrow the contents. Only whole UTF-8 characters are stored, so the
    /// conversion cannot fail; an empty string is returned defensively.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> fmt::Write for FixedString<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for ch in text.chars() {
            let mut encoded = [0u8; 4];
            let bytes = ch.encode_utf8(&mut encoded).as_bytes();
            if self.len + bytes.len() > N {
                break;
            }
            self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
            self.len += bytes.len();
        }
        Ok(())
    }
}

/// One line of the boot report.
#[derive(Clone, Copy)]
pub struct LogEntry {
    /// Line severity.
    pub level: Level,
    /// Formatted text (without the serial `[gemini]` prefix).
    pub text: FixedString<LINE_CAPACITY>,
}

const EMPTY_ENTRY: LogEntry = LogEntry {
    level: Level::Ok,
    text: FixedString::new(),
};

/// Boot report buffer.
pub struct BootLog {
    entries: [LogEntry; MAX_ENTRIES],
    len: usize,
}

impl BootLog {
    /// Create an empty boot report.
    pub const fn new() -> Self {
        Self {
            entries: [EMPTY_ENTRY; MAX_ENTRIES],
            len: 0,
        }
    }

    /// Record a successful boot step.
    pub fn ok(&mut self, args: fmt::Arguments<'_>) {
        self.push(Level::Ok, args);
    }

    /// Record an informational boot line.
    pub fn info(&mut self, args: fmt::Arguments<'_>) {
        self.push(Level::Info, args);
    }

    /// Record a boot step that completed with a warning.
    pub fn warn(&mut self, args: fmt::Arguments<'_>) {
        self.push(Level::Warn, args);
    }

    fn push(&mut self, level: Level, args: fmt::Arguments<'_>) {
        // Serial console first, so every recorded fact is externally visible.
        console::write_str("[gemini] ");
        if level == Level::Warn {
            console::write_str("WARN: ");
        }
        console::write_fmt(args);
        console::write_str("\n");

        if self.len < MAX_ENTRIES {
            let mut text = FixedString::new();
            let _ = text.write_fmt(args);
            crate::console_fb::log_line(level, text.as_str());
            self.entries[self.len] = LogEntry { level, text };
            self.len += 1;
        }
    }

    /// Recorded lines in order.
    pub fn entries(&self) -> &[LogEntry] {
        &self.entries[..self.len]
    }
}
