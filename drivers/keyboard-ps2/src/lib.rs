//! PS/2 keyboard driver (i8042 controller) for GEMINI-OS.
//!
//! The driver targets the legacy PS/2 keyboard on x86_64 (ports `0x60` and
//! `0x64`). It enables the controller translation so the keyboard reports
//! scancode set 1, enables IRQ1 and turns scanning on. The pure
//! [`ScancodeDecoder`] turns set 1 make/release codes into [`KeyEvent`] values
//! and is unit-tested on the host.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::arch::asm;

/// Keyboard data port.
pub const DATA_PORT: u16 = 0x60;
/// Keyboard controller status/command port.
pub const STATUS_PORT: u16 = 0x64;

const STATUS_OUTPUT_FULL: u8 = 0x01;
const STATUS_INPUT_FULL: u8 = 0x02;
const IO_TIMEOUT: u32 = 100_000;

/// Logical key event decoded from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    /// Printable ASCII character (after Shift/Caps Lock).
    Char(char),
    /// Enter (main Return or keypad Enter).
    Enter,
    /// Backspace.
    Backspace,
    /// Forward Delete (extended keypad Delete).
    Delete,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home.
    Home,
    /// End.
    End,
    /// Escape.
    Escape,
    /// Tab.
    Tab,
    /// Alt+Tab (window cycling).
    AltTab,
    /// Alt+F4 (close focused window).
    AltF4,
}

/// Pure decoder for PS/2 scancode set 1 with Shift and Caps Lock state.
#[derive(Debug, Clone, Copy)]
pub struct ScancodeDecoder {
    shift: bool,
    caps: bool,
    extended: bool,
    alt: bool,
}

impl ScancodeDecoder {
    /// Create a decoder with no modifier pressed.
    pub const fn new() -> Self {
        Self {
            shift: false,
            caps: false,
            extended: false,
            alt: false,
        }
    }

    /// Forget all modifier state (used when the keyboard is re-initialised).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Feed one scancode byte and return a key event when the byte completes
    /// a key press that produces input.
    pub fn feed(&mut self, scancode: u8) -> Option<KeyEvent> {
        if scancode == 0xE0 {
            self.extended = true;
            return None;
        }
        let release = scancode & 0x80 != 0;
        let code = scancode & 0x7F;
        if self.extended {
            self.extended = false;
            if code == 0x38 {
                self.alt = !release;
                return None;
            }
            if release {
                return None;
            }
            if self.alt && code == 0x0F {
                return Some(KeyEvent::AltTab);
            }
            return match code {
                0x1C => Some(KeyEvent::Enter),     // keypad Enter
                0x35 => Some(KeyEvent::Char('/')), // keypad slash
                0x47 => Some(KeyEvent::Home),
                0x48 => Some(KeyEvent::Up),
                0x4B => Some(KeyEvent::Left),
                0x4D => Some(KeyEvent::Right),
                0x4F => Some(KeyEvent::End),
                0x50 => Some(KeyEvent::Down),
                0x53 => Some(KeyEvent::Delete),
                0x1D | 0x38 => None, // right Ctrl / right Alt
                _ => None,           // other extended keys
            };
        }
        match code {
            0x2A | 0x36 => {
                self.shift = !release;
                None
            }
            0x3A => {
                if !release {
                    self.caps = !self.caps;
                }
                None
            }
            0x38 => {
                self.alt = !release;
                None
            }
            0x1C if !release => Some(KeyEvent::Enter),
            0x0E if !release => Some(KeyEvent::Backspace),
            0x01 if !release => Some(KeyEvent::Escape),
            0x0F if !release => {
                if self.alt {
                    Some(KeyEvent::AltTab)
                } else {
                    Some(KeyEvent::Tab)
                }
            }
            0x3E if !release && self.alt => Some(KeyEvent::AltF4),
            // Key releases and control keys without text.
            0x1D | 0x37 => None,
            _ if release => None,
            _ => {
                let (normal, shifted) = scancode_to_ascii(code)?;
                let ch = if normal.is_ascii_alphabetic() {
                    if self.shift ^ self.caps {
                        normal.to_ascii_uppercase()
                    } else {
                        normal
                    }
                } else if self.shift {
                    shifted
                } else {
                    normal
                };
                Some(KeyEvent::Char(ch))
            }
        }
    }
}

impl Default for ScancodeDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Map a set 1 make code to `(unshifted, shifted)` ASCII characters.
fn scancode_to_ascii(code: u8) -> Option<(char, char)> {
    let pair = match code {
        0x02 => ('1', '!'),
        0x03 => ('2', '@'),
        0x04 => ('3', '#'),
        0x05 => ('4', '$'),
        0x06 => ('5', '%'),
        0x07 => ('6', '^'),
        0x08 => ('7', '&'),
        0x09 => ('8', '*'),
        0x0A => ('9', '('),
        0x0B => ('0', ')'),
        0x0C => ('-', '_'),
        0x0D => ('=', '+'),
        0x10 => ('q', 'Q'),
        0x11 => ('w', 'W'),
        0x12 => ('e', 'E'),
        0x13 => ('r', 'R'),
        0x14 => ('t', 'T'),
        0x15 => ('y', 'Y'),
        0x16 => ('u', 'U'),
        0x17 => ('i', 'I'),
        0x18 => ('o', 'O'),
        0x19 => ('p', 'P'),
        0x1A => ('[', '{'),
        0x1B => (']', '}'),
        0x1E => ('a', 'A'),
        0x1F => ('s', 'S'),
        0x20 => ('d', 'D'),
        0x21 => ('f', 'F'),
        0x22 => ('g', 'G'),
        0x23 => ('h', 'H'),
        0x24 => ('j', 'J'),
        0x25 => ('k', 'K'),
        0x26 => ('l', 'L'),
        0x27 => (';', ':'),
        0x28 => ('\'', '"'),
        0x29 => ('`', '~'),
        0x2B => ('\\', '|'),
        0x2C => ('z', 'Z'),
        0x2D => ('x', 'X'),
        0x2E => ('c', 'C'),
        0x2F => ('v', 'V'),
        0x30 => ('b', 'B'),
        0x31 => ('n', 'N'),
        0x32 => ('m', 'M'),
        0x33 => (',', '<'),
        0x34 => ('.', '>'),
        0x35 => ('/', '?'),
        0x39 => (' ', ' '),
        _ => return None,
    };
    Some(pair)
}

/// Compute the i8042 controller command byte used by [`Ps2Keyboard::init`].
///
/// Bit 0 enables IRQ1, bit 1 disables IRQ12, bit 4 (keyboard clock disable)
/// stays clear, bit 5 (auxiliary clock disable) is set and bit 6 enables
/// scancode set 2 to set 1 translation.
pub const fn controller_config(current: u8) -> u8 {
    (current & !0x33) | 0x61
}

/// i8042 PS/2 keyboard controller driver.
#[derive(Debug)]
pub struct Ps2Keyboard;

impl Ps2Keyboard {
    /// Create a driver handle.
    pub const fn new() -> Self {
        Self
    }

    fn status(&self) -> u8 {
        // SAFETY: port 0x64 is the i8042 status register on x86_64 PCs.
        unsafe { inb(STATUS_PORT) }
    }

    fn wait_input_clear(&self) -> bool {
        for _ in 0..IO_TIMEOUT {
            if self.status() & STATUS_INPUT_FULL == 0 {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn wait_output_full(&self) -> bool {
        for _ in 0..IO_TIMEOUT {
            if self.status() & STATUS_OUTPUT_FULL != 0 {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn write_command(&mut self, command: u8) -> bool {
        if !self.wait_input_clear() {
            return false;
        }
        // SAFETY: writing the i8042 command register.
        unsafe { outb(STATUS_PORT, command) };
        true
    }

    fn write_data(&mut self, data: u8) -> bool {
        if !self.wait_input_clear() {
            return false;
        }
        // SAFETY: writing the i8042 data register.
        unsafe { outb(DATA_PORT, data) };
        true
    }

    fn read_data(&mut self) -> Option<u8> {
        if self.wait_output_full() {
            // SAFETY: reading the i8042 data register.
            Some(unsafe { inb(DATA_PORT) })
        } else {
            None
        }
    }

    /// Drop any bytes already pending in the controller output buffer.
    pub fn flush(&mut self) {
        for _ in 0..64 {
            if self.status() & STATUS_OUTPUT_FULL == 0 {
                break;
            }
            // SAFETY: draining the i8042 data register.
            let _ = unsafe { inb(DATA_PORT) };
        }
    }

    /// Initialise the controller: enable IRQ1, force scancode set 1
    /// translation, enable the keyboard port and turn scanning on.
    ///
    /// Returns `true` when the keyboard acknowledged the enable command.
    pub fn init(&mut self) -> bool {
        self.flush();

        if !self.write_command(0x20) {
            return false;
        }
        let Some(current) = self.read_data() else {
            return false;
        };
        let config = controller_config(current);
        if !self.write_command(0x60) || !self.write_data(config) {
            return false;
        }
        if !self.write_command(0xAE) {
            // Enable the keyboard port (ignore failure on controllers without
            // a separate port enable command).
        }
        if !self.write_data(0xF4) {
            return false;
        }
        // Wait for the ACK byte (0xFA), skipping any stale bytes.
        let mut ack = false;
        for _ in 0..16 {
            match self.read_data() {
                Some(0xFA) => {
                    ack = true;
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }
        self.flush();
        ack
    }

    /// Read one scancode if the controller has a byte ready.
    pub fn try_read(&mut self) -> Option<u8> {
        self.try_read_source().map(|(byte, _)| byte)
    }

    /// Read one controller byte together with its source.
    ///
    /// Returns `Some((byte, from_aux))` when the output buffer is full; the
    /// flag is status bit 5 (set for bytes from the auxiliary mouse port).
    pub fn try_read_source(&mut self) -> Option<(u8, bool)> {
        let status = self.status();
        if status & STATUS_OUTPUT_FULL == 0 {
            return None;
        }
        // SAFETY: reading the i8042 data register.
        let byte = unsafe { inb(DATA_PORT) };
        Some((byte, status & 0x20 != 0))
    }
}

impl Default for Ps2Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

// SAFETY: `outb` writes one byte to an x86 I/O port.
#[inline]
unsafe fn outb(port: u16, value: u8) {
    // SAFETY: callers only use i8042 ports.
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nostack, preserves_flags)
        );
    }
}

// SAFETY: `inb` reads one byte from an x86 I/O port.
#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: callers only use i8042 ports.
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nostack, preserves_flags)
        );
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(decoder: &mut ScancodeDecoder, code: u8) -> Option<KeyEvent> {
        let event = decoder.feed(code);
        assert_eq!(decoder.feed(code | 0x80), None, "release produces no event");
        event
    }

    #[test]
    fn decodes_letters_digits_and_symbols() {
        let mut decoder = ScancodeDecoder::new();
        assert_eq!(press(&mut decoder, 0x22), Some(KeyEvent::Char('g')));
        assert_eq!(press(&mut decoder, 0x12), Some(KeyEvent::Char('e')));
        assert_eq!(press(&mut decoder, 0x32), Some(KeyEvent::Char('m')));
        assert_eq!(press(&mut decoder, 0x17), Some(KeyEvent::Char('i')));
        assert_eq!(press(&mut decoder, 0x31), Some(KeyEvent::Char('n')));
        assert_eq!(press(&mut decoder, 0x02), Some(KeyEvent::Char('1')));
        assert_eq!(press(&mut decoder, 0x0C), Some(KeyEvent::Char('-')));
        assert_eq!(press(&mut decoder, 0x39), Some(KeyEvent::Char(' ')));
        assert_eq!(press(&mut decoder, 0x1C), Some(KeyEvent::Enter));
        assert_eq!(press(&mut decoder, 0x0E), Some(KeyEvent::Backspace));
    }

    #[test]
    fn shift_selects_upper_case_and_symbols() {
        let mut decoder = ScancodeDecoder::new();
        // Hold left Shift, type 'g' and '1', release Shift.
        assert_eq!(decoder.feed(0x2A), None);
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('G')));
        assert_eq!(decoder.feed(0x02), Some(KeyEvent::Char('!')));
        assert_eq!(decoder.feed(0xAA), None);
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('g')));
        assert_eq!(decoder.feed(0x02), Some(KeyEvent::Char('1')));

        // Right Shift behaves the same.
        assert_eq!(decoder.feed(0x36), None);
        assert_eq!(decoder.feed(0x35), Some(KeyEvent::Char('?')));
        assert_eq!(decoder.feed(0xB6), None);
        assert_eq!(decoder.feed(0x35), Some(KeyEvent::Char('/')));
    }

    #[test]
    fn caps_lock_applies_to_letters_only() {
        let mut decoder = ScancodeDecoder::new();
        assert_eq!(decoder.feed(0x3A), None); // caps on
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('G')));
        assert_eq!(decoder.feed(0x02), Some(KeyEvent::Char('1')));
        // Shift with caps on gives lower case letters.
        assert_eq!(decoder.feed(0x2A), None);
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('g')));
        assert_eq!(decoder.feed(0x02), Some(KeyEvent::Char('!')));
        assert_eq!(decoder.feed(0xAA), None);
        // Press Caps Lock again (make code) to switch it off.
        assert_eq!(decoder.feed(0x3A), None);
        assert_eq!(decoder.feed(0xBA), None); // release: no toggle
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('g')));
    }

    #[test]
    fn extended_keys_decode_navigation_and_enter() {
        let mut decoder = ScancodeDecoder::new();
        assert_eq!(decoder.feed(0xE0), None);
        assert_eq!(decoder.feed(0x1C), Some(KeyEvent::Enter)); // keypad Enter
        let extended = [
            (0x4B, KeyEvent::Left),
            (0x4D, KeyEvent::Right),
            (0x48, KeyEvent::Up),
            (0x50, KeyEvent::Down),
            (0x47, KeyEvent::Home),
            (0x4F, KeyEvent::End),
            (0x53, KeyEvent::Delete),
        ];
        for (code, expected) in extended {
            assert_eq!(decoder.feed(0xE0), None);
            assert_eq!(decoder.feed(code), Some(expected));
            assert_eq!(decoder.feed(0xE0), None);
            assert_eq!(decoder.feed(code | 0x80), None, "release code ignored");
        }
        // The prefix must not leak into the next normal key.
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('g')));
    }

    #[test]
    fn unknown_extended_codes_are_ignored() {
        let mut decoder = ScancodeDecoder::new();
        assert_eq!(decoder.feed(0xE0), None);
        assert_eq!(decoder.feed(0x1D), None); // right Ctrl
        assert_eq!(decoder.feed(0xE0), None);
        assert_eq!(decoder.feed(0x38), None); // right Alt
        assert_eq!(decoder.feed(0xE0), None);
        assert_eq!(decoder.feed(0x1C | 0x80), None);
        assert_eq!(decoder.feed(0xE0), None);
        assert_eq!(decoder.feed(0x99), None);
        assert_eq!(decoder.feed(0x22), Some(KeyEvent::Char('g')));
    }

    #[test]
    fn unknown_and_control_codes_produce_nothing() {
        let mut decoder = ScancodeDecoder::new();
        for code in [0x1Du8, 0x38, 0x37, 0x41, 0x53, 0x7F] {
            assert_eq!(decoder.feed(code), None, "code {code:#x}");
            assert_eq!(decoder.feed(code | 0x80), None);
        }
        // Escape and Tab produce dedicated events; F1 stays ignored.
        assert_eq!(press(&mut decoder, 0x01), Some(KeyEvent::Escape));
        assert_eq!(press(&mut decoder, 0x0F), Some(KeyEvent::Tab));
        assert_eq!(press(&mut decoder, 0x3B), None);
    }

    #[test]
    fn controller_config_enables_irq1_and_translation() {
        assert_eq!(controller_config(0x00), 0x61);
        assert_eq!(controller_config(0xFF), 0xED);
        for current in [0x00u8, 0x45, 0xFF] {
            let config = controller_config(current);
            assert_ne!(config & 0x01, 0, "IRQ1 enabled");
            assert_eq!(config & 0x02, 0, "IRQ12 disabled");
            assert_eq!(config & 0x10, 0, "keyboard clock enabled");
            assert_ne!(config & 0x20, 0, "aux clock disabled");
            assert_ne!(config & 0x40, 0, "translation enabled");
        }
    }
}
