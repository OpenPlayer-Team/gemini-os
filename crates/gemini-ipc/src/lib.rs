//! Bounded message ring for GEMINI-OS IPC channels (0.6-A2).
//!
//! One `Ring` carries messages in one direction: the writer pushes framed
//! messages (`u32` little-endian length + payload), the reader pops whole
//! messages. The buffer is a fixed 8 KiB ring with no allocation. Message
//! boundaries are preserved; a message larger than [`MAX_MESSAGE`] is
//! rejected. Closing the writer lets the reader drain pending messages and
//! then observe EOF.

#![no_std]
#![forbid(unsafe_code)]

/// Total ring capacity in bytes.
pub const CAPACITY: usize = 8 * 1024;
/// Maximum payload size of one message in bytes.
pub const MAX_MESSAGE: usize = 4096;
/// Length prefix in bytes (`u32` little-endian).
pub const PREFIX: usize = 4;

/// Errors from pushing a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushError {
    /// The message is empty or larger than [`MAX_MESSAGE`].
    Invalid,
    /// Not enough free bytes for the prefix and the payload.
    Full,
    /// The writer side is closed.
    Closed,
}

/// Result of popping a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopOutcome {
    /// A message of `n` bytes was copied into the output buffer.
    Message(usize),
    /// No message is available and the writer is still open.
    WouldBlock,
    /// The writer is closed and no message remains.
    Closed,
    /// The output buffer is smaller than the next message (nothing consumed).
    TooSmall,
}

/// One-directional message ring (writer -> reader).
#[derive(Clone, Copy)]
pub struct Ring {
    buf: [u8; CAPACITY],
    head: usize,
    len: usize,
    closed: bool,
}

impl Ring {
    /// Create an empty open ring.
    pub const fn new() -> Self {
        Self {
            buf: [0; CAPACITY],
            head: 0,
            len: 0,
            closed: false,
        }
    }

    /// Free bytes in the ring.
    pub const fn free(&self) -> usize {
        CAPACITY - self.len
    }

    /// Stored bytes (prefixes included).
    pub const fn stored(&self) -> usize {
        self.len
    }

    /// True when the writer side has been closed.
    pub const fn is_closed(&self) -> bool {
        self.closed
    }

    /// True when a read would not return [`PopOutcome::WouldBlock`].
    /// Closed with an empty buffer counts as readable (EOF).
    pub const fn can_read(&self) -> bool {
        self.len > 0 || self.closed
    }

    /// Close the writer side. Pending messages stay readable.
    pub fn close(&mut self) {
        self.closed = true;
    }

    fn write_byte(&mut self, value: u8) {
        let tail = (self.head + self.len) % CAPACITY;
        self.buf[tail] = value;
        self.len += 1;
    }

    fn read_at(&self, offset: usize) -> u8 {
        self.buf[(self.head + offset) % CAPACITY]
    }

    fn consume(&mut self, count: usize) {
        self.head = (self.head + count) % CAPACITY;
        self.len -= count;
    }

    /// Push one message. On error the ring is unchanged.
    pub fn push(&mut self, data: &[u8]) -> Result<(), PushError> {
        if self.closed {
            return Err(PushError::Closed);
        }
        if data.is_empty() || data.len() > MAX_MESSAGE {
            return Err(PushError::Invalid);
        }
        let need = PREFIX + data.len();
        if self.free() < need {
            return Err(PushError::Full);
        }
        for byte in (data.len() as u32).to_le_bytes() {
            self.write_byte(byte);
        }
        for &byte in data {
            self.write_byte(byte);
        }
        Ok(())
    }

    /// Pop one message into `out`.
    pub fn pop_into(&mut self, out: &mut [u8]) -> PopOutcome {
        if self.len == 0 {
            return if self.closed {
                PopOutcome::Closed
            } else {
                PopOutcome::WouldBlock
            };
        }
        if self.len < PREFIX {
            return PopOutcome::Closed;
        }
        let mut prefix = [0u8; PREFIX];
        for (index, slot) in prefix.iter_mut().enumerate() {
            *slot = self.read_at(index);
        }
        let message_len = u32::from_le_bytes(prefix) as usize;
        if message_len == 0 || message_len > MAX_MESSAGE || PREFIX + message_len > self.len {
            // Corrupted frame: drop everything to avoid an infinite loop.
            self.consume(self.len);
            return PopOutcome::Closed;
        }
        if out.len() < message_len {
            return PopOutcome::TooSmall;
        }
        for (index, slot) in out.iter_mut().enumerate().take(message_len) {
            *slot = self.read_at(PREFIX + index);
        }
        self.consume(PREFIX + message_len);
        PopOutcome::Message(message_len)
    }
}

impl Default for Ring {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_single_message() {
        let mut ring = Ring::new();
        ring.push(b"ping").unwrap();
        let mut out = [0u8; 16];
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(4));
        assert_eq!(&out[..4], b"ping");
        assert_eq!(ring.pop_into(&mut out), PopOutcome::WouldBlock);
    }

    #[test]
    fn preserves_message_boundaries() {
        let mut ring = Ring::new();
        ring.push(b"one").unwrap();
        ring.push(b"second").unwrap();
        let mut out = [0u8; 16];
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(3));
        assert_eq!(&out[..3], b"one");
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(6));
        assert_eq!(&out[..6], b"second");
    }

    #[test]
    fn wraps_around_without_allocating() {
        let mut ring = Ring::new();
        let payload = [0xA5u8; 1000];
        let mut out = [0u8; 1000];
        for _ in 0..20 {
            ring.push(&payload).unwrap();
            assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(1000));
            assert_eq!(out, payload);
        }
        assert_eq!(ring.stored(), 0);
    }

    #[test]
    fn full_ring_rejects_and_keeps_state() {
        let mut ring = Ring::new();
        let max = [7u8; MAX_MESSAGE];
        ring.push(&max).unwrap();
        assert_eq!(ring.push(&max), Err(PushError::Full));
        assert_eq!(ring.stored(), PREFIX + MAX_MESSAGE);
        let mut out = [0u8; MAX_MESSAGE];
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(MAX_MESSAGE));
    }

    #[test]
    fn rejects_empty_oversized_and_zero_buffer() {
        let mut ring = Ring::new();
        assert_eq!(ring.push(&[]), Err(PushError::Invalid));
        let too_big = [0u8; MAX_MESSAGE + 1];
        assert_eq!(ring.push(&too_big), Err(PushError::Invalid));
        ring.push(b"abc").unwrap();
        let mut tiny = [0u8; 2];
        assert_eq!(ring.pop_into(&mut tiny), PopOutcome::TooSmall);
        // The message is still there.
        let mut out = [0u8; 4];
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(3));
    }

    #[test]
    fn close_drains_then_reports_eof() {
        let mut ring = Ring::new();
        ring.push(b"last").unwrap();
        ring.close();
        assert_eq!(ring.push(b"more"), Err(PushError::Closed));
        assert!(ring.can_read());
        let mut out = [0u8; 8];
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Message(4));
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Closed);
    }

    #[test]
    fn closed_empty_ring_reads_eof() {
        let mut ring = Ring::new();
        ring.close();
        assert!(ring.can_read());
        let mut out = [0u8; 4];
        assert_eq!(ring.pop_into(&mut out), PopOutcome::Closed);
    }
}
