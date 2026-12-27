//! PS/2 mouse driver (i8042 auxiliary port) for GEMINI-OS.
//!
//! The mouse shares the i8042 controller (ports `0x60` and `0x64`) with the
//! keyboard. `Ps2Mouse::init` enables the auxiliary port, turns on IRQ12 and
//! enables 3-byte data reporting. Status bit 5 tells which device sent a byte,
//! so the input layer routes every byte to the keyboard or mouse decoder.
//! The pure [`PacketDecoder`] is unit-tested on the host.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::arch::asm;

/// Keyboard controller data port.
pub const DATA_PORT: u16 = 0x60;
/// Keyboard controller status/command port.
pub const STATUS_PORT: u16 = 0x64;

const STATUS_OUTPUT_FULL: u8 = 0x01;
const STATUS_INPUT_FULL: u8 = 0x02;
/// Status bit 5: the pending output byte came from the auxiliary (mouse) port.
pub const STATUS_AUX_DATA: u8 = 0x20;
const IO_TIMEOUT: u32 = 100_000;

/// One decoded PS/2 mouse packet in screen coordinates: `x` grows to the
/// right and `y` grows downwards (the PS/2 packet reports y upwards).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MousePacket {
    /// Horizontal movement in counts (right is positive).
    pub dx: i32,
    /// Vertical movement in counts (down is positive).
    pub dy: i32,
    /// Button bit mask: bit 0 left, bit 1 right, bit 2 middle.
    pub buttons: u8,
}

impl MousePacket {
    /// True when the left button is held.
    pub const fn left(&self) -> bool {
        self.buttons & 0x01 != 0
    }

    /// True when the right button is held.
    pub const fn right(&self) -> bool {
        self.buttons & 0x02 != 0
    }

    /// True when the middle button is held.
    pub const fn middle(&self) -> bool {
        self.buttons & 0x04 != 0
    }
}

/// Pure decoder for the standard 3-byte PS/2 mouse packet format.
///
/// Byte 0: `Y overflow | X overflow | Y sign | X sign | always 1 | middle |
/// right | left`. Bytes 1 and 2 are the X and Y movement, with the sign bits
/// supplied by byte 0. A first byte without the "always 1" bit is dropped so
/// the decoder resynchronises after lost bytes.
#[derive(Debug, Clone, Copy)]
pub struct PacketDecoder {
    bytes: [u8; 3],
    index: u8,
    dropped: u32,
}

impl PacketDecoder {
    /// Create a decoder waiting for the first byte of a packet.
    pub const fn new() -> Self {
        Self {
            bytes: [0; 3],
            index: 0,
            dropped: 0,
        }
    }

    /// Drop any partial packet and restart from the first byte.
    pub fn reset(&mut self) {
        self.index = 0;
    }

    /// Number of bytes or packets discarded since the last reset.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Feed one byte from the auxiliary port. Returns a packet when the byte
    /// completes a valid 3-byte packet.
    pub fn feed(&mut self, byte: u8) -> Option<MousePacket> {
        if self.index == 0 {
            // Bit 3 must always be set in the first byte; otherwise resync.
            if byte & 0x08 == 0 {
                self.dropped = self.dropped.saturating_add(1);
                return None;
            }
            self.bytes[0] = byte;
            self.index = 1;
            return None;
        }
        self.bytes[self.index as usize] = byte;
        self.index += 1;
        if self.index < 3 {
            return None;
        }
        self.index = 0;
        let flags = self.bytes[0];
        // Overflowed movement is unreliable: drop the whole packet.
        if flags & 0xC0 != 0 {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        }
        let dx = i32::from(self.bytes[1]) - if flags & 0x10 != 0 { 256 } else { 0 };
        let dy_raw = i32::from(self.bytes[2]) - if flags & 0x20 != 0 { 256 } else { 0 };
        Some(MousePacket {
            dx,
            dy: -dy_raw,
            buttons: flags & 0x07,
        })
    }
}

impl Default for PacketDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute the i8042 command byte with the auxiliary port and IRQ12 enabled.
///
/// Bit 1 enables IRQ12, bit 5 (auxiliary clock disable) is cleared and the
/// keyboard bits (bit 0 IRQ1, bit 4 keyboard clock, bit 6 translation) stay
/// unchanged.
pub const fn controller_config(current: u8) -> u8 {
    (current & !0x20) | 0x02
}

/// i8042 PS/2 mouse controller driver.
#[derive(Debug)]
pub struct Ps2Mouse;

impl Ps2Mouse {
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

    /// Send one command byte to the auxiliary (mouse) device.
    fn write_aux(&mut self, command: u8) -> bool {
        self.write_command(0xD4) && self.write_data(command)
    }

    /// Wait for the `0xFA` acknowledge from the mouse, skipping stale bytes.
    fn wait_ack(&mut self) -> bool {
        for _ in 0..16 {
            match self.read_data() {
                Some(0xFA) => return true,
                Some(_) => continue,
                None => break,
            }
        }
        false
    }

    /// Initialise the auxiliary port: enable the mouse port and IRQ12, keep
    /// keyboard settings, select the default 3-byte reporting and enable
    /// data reporting. Returns `true` when the mouse acknowledged every
    /// command.
    pub fn init(&mut self) -> bool {
        self.flush();
        // Enable the auxiliary (mouse) port.
        if !self.write_command(0xA8) {
            return false;
        }
        // Read, patch and write the controller configuration byte.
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
        // Set defaults (sample rate 100 Hz, resolution 4 counts/mm, scaling 1:1).
        if !self.write_aux(0xF6) || !self.wait_ack() {
            return false;
        }
        // Enable data reporting: the mouse now sends 3-byte packets.
        if !self.write_aux(0xF4) || !self.wait_ack() {
            return false;
        }
        self.flush();
        true
    }
}

impl Default for Ps2Mouse {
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

    fn packet(decoder: &mut PacketDecoder, bytes: [u8; 3]) -> Option<MousePacket> {
        assert_eq!(decoder.feed(bytes[0]), None);
        assert_eq!(decoder.feed(bytes[1]), None);
        decoder.feed(bytes[2])
    }

    #[test]
    fn decodes_positive_movement_and_buttons() {
        let mut decoder = PacketDecoder::new();
        let p = packet(&mut decoder, [0x09, 10, 5]).unwrap();
        assert_eq!(p.dx, 10);
        assert_eq!(p.dy, -5, "PS/2 y grows up, screen y grows down");
        assert!(p.left());
        assert!(!p.right());
        assert!(!p.middle());

        let p = packet(&mut decoder, [0x0A, 0, 0]).unwrap();
        assert_eq!(p.buttons, 0x02);
        assert!(p.right());
        let p = packet(&mut decoder, [0x0C, 0, 0]).unwrap();
        assert_eq!(p.buttons, 0x04);
        assert!(p.middle());
    }

    #[test]
    fn sign_bits_extend_movement() {
        let mut decoder = PacketDecoder::new();
        // X sign set with raw 0xF6 = -10; Y sign set with raw 0xFF = -1 (up).
        let p = packet(&mut decoder, [0x39, 0xF6, 0xFF]).unwrap();
        assert_eq!(p.dx, -10);
        assert_eq!(p.dy, 1);

        // Both signs set: X raw 0x80 = -128, Y raw 0x80 = -128 (down 128).
        let p = packet(&mut decoder, [0x38, 0x80, 0x80]).unwrap();
        assert_eq!(p.dx, -128);
        assert_eq!(p.dy, 128);

        // Sign bit clear keeps values positive up to 127.
        let p = packet(&mut decoder, [0x08, 0x7F, 0x7F]).unwrap();
        assert_eq!(p.dx, 127);
        assert_eq!(p.dy, -127);
    }

    #[test]
    fn resyncs_after_bytes_without_sync_bit() {
        let mut decoder = PacketDecoder::new();
        assert_eq!(decoder.feed(0x00), None);
        assert_eq!(decoder.dropped(), 1);
        // A stale byte (sync bit clear) followed by a valid packet decodes.
        assert_eq!(decoder.feed(0x00), None);
        assert_eq!(decoder.dropped(), 2);
        let p = packet(&mut decoder, [0x08, 3, 4]).unwrap();
        assert_eq!(p.dx, 3);
        assert_eq!(p.dy, -4);

        // Two bytes of a packet followed by a new first byte: the decoder
        // treats all three as one packet and resyncs on the next one.
        assert_eq!(decoder.feed(0x08), None);
        assert_eq!(decoder.feed(0x01), None);
        let p = decoder.feed(0x08).unwrap();
        assert_eq!(p.dx, 1);
        assert_eq!(p.dy, -8);
        let p = packet(&mut decoder, [0x08, 1, 1]).unwrap();
        assert_eq!(p.dx, 1);
        assert_eq!(p.dy, -1);
        assert_eq!(decoder.dropped(), 2);
    }

    #[test]
    fn drops_overflow_packets() {
        let mut decoder = PacketDecoder::new();
        assert_eq!(packet(&mut decoder, [0x48, 1, 1]), None); // X overflow
        assert_eq!(decoder.dropped(), 1);
        assert_eq!(packet(&mut decoder, [0x88, 1, 1]), None); // Y overflow
        assert_eq!(decoder.dropped(), 2);
        assert_eq!(packet(&mut decoder, [0xC8, 1, 1]), None); // both
        let p = packet(&mut decoder, [0x08, 2, 2]).unwrap();
        assert_eq!(p.dx, 2);
        assert_eq!(p.dy, -2);
    }

    #[test]
    fn reset_discards_partial_packet() {
        let mut decoder = PacketDecoder::new();
        assert_eq!(decoder.feed(0x08), None);
        decoder.reset();
        let p = packet(&mut decoder, [0x08, 5, 1]).unwrap();
        assert_eq!(p.dx, 5);
        assert_eq!(p.dy, -1);
    }

    #[test]
    fn controller_config_enables_irq12_and_aux_clock() {
        assert_eq!(controller_config(0x61), 0x43);
        for current in [0x00u8, 0x61, 0xFF] {
            let config = controller_config(current);
            assert_ne!(config & 0x02, 0, "IRQ12 enabled");
            assert_eq!(config & 0x20, 0, "aux clock enabled");
            assert_eq!(config & 0x40, current & 0x40, "translation unchanged");
            assert_eq!(config & 0x01, current & 0x01, "IRQ1 unchanged");
        }
    }
}
