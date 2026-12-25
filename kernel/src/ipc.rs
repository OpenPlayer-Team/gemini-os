//! IPC channels and per-process handles (milestone 0.6-A2).
//!
//! A channel has two endpoints (side 0 and side 1). Each side owns one
//! outgoing [`Ring`]; data written by side `s` is read by side `1 - s`.
//! Endpoints are capabilities: a user task reaches one only through a handle
//! in its own handle table. Closing an endpoint closes its outgoing ring
//! (peer sees EOF after pending messages) and its incoming ring for writing
//! (peer sends return `EPIPE`).

use gemini_abi::{EAGAIN, EINVAL, EPIPE};
use gemini_ipc::{MAX_MESSAGE, PopOutcome, PushError, Ring};

use crate::sync::SyncUnsafeCell;

/// Number of channels in the kernel pool.
pub const MAX_CHANNELS: usize = 4;
/// Maximum number of IPC handles per process (handles are 1..=4).
pub const MAX_HANDLES: usize = 4;

/// One endpoint of a channel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    channel: u8,
    side: u8,
}

struct Channel {
    used: bool,
    /// `rings[s]` carries messages sent by side `s` to side `1 - s`.
    rings: [Ring; 2],
    /// True while side `s` can still receive (its endpoint is open).
    receiver_open: [bool; 2],
}

#[allow(clippy::large_const_arrays)]
const EMPTY_CHANNEL: Channel = Channel {
    used: false,
    rings: [Ring::new(), Ring::new()],
    receiver_open: [false, false],
};

static CHANNELS: SyncUnsafeCell<[Channel; MAX_CHANNELS]> =
    SyncUnsafeCell::new([EMPTY_CHANNEL; MAX_CHANNELS]);

/// Create a channel and return its two endpoints.
pub fn create_channel() -> Option<(Endpoint, Endpoint)> {
    // SAFETY: single CPU, called with interrupts disabled during boot.
    let channels = unsafe { &mut *CHANNELS.get() };
    for (index, channel) in channels.iter_mut().enumerate() {
        if channel.used {
            continue;
        }
        channel.used = true;
        channel.rings = [Ring::new(), Ring::new()];
        channel.receiver_open = [true, true];
        let a = Endpoint {
            channel: index as u8,
            side: 0,
        };
        let b = Endpoint {
            channel: index as u8,
            side: 1,
        };
        return Some((a, b));
    }
    None
}

fn channel_mut(endpoint: Endpoint) -> Option<&'static mut Channel> {
    // SAFETY: single CPU; index checked below; callers are serialised by the
    // single-core scheduler (interrupts disabled or no concurrent access).
    let channels = unsafe { &mut *CHANNELS.get() };
    channels
        .get_mut(endpoint.channel as usize)
        .filter(|c| c.used)
}

/// Close an endpoint. Idempotent.
pub fn close(endpoint: Endpoint) {
    if let Some(channel) = channel_mut(endpoint) {
        let side = endpoint.side as usize;
        channel.receiver_open[side] = false;
        channel.rings[side].close();
    }
}

/// True when a message or EOF is available on this endpoint.
pub fn readable(endpoint: Endpoint) -> bool {
    let Some(channel) = channel_mut(endpoint) else {
        return true;
    };
    if !channel.used {
        return true;
    }
    channel.rings[1 - endpoint.side as usize].can_read()
}

/// Send one message (max [`MAX_MESSAGE`] bytes). Returns bytes sent.
pub fn send(endpoint: Endpoint, data: &[u8]) -> Result<usize, i64> {
    let Some(channel) = channel_mut(endpoint) else {
        return Err(EPIPE);
    };
    if !channel.used || !channel.receiver_open[endpoint.side as usize] {
        return Err(EPIPE);
    }
    match channel.rings[endpoint.side as usize].push(data) {
        Ok(()) => Ok(data.len()),
        Err(PushError::Full) => Err(EAGAIN),
        Err(PushError::Closed) => Err(EPIPE),
        Err(PushError::Invalid) => Err(EINVAL),
    }
}

/// Receive one message into `out` without blocking.
///
/// Returns `Ok(n)` for a message, `Ok(0)` on EOF (peer closed, no pending
/// messages), `Err(EAGAIN)` when nothing is available yet.
pub fn recv(endpoint: Endpoint, out: &mut [u8]) -> Result<usize, i64> {
    let Some(channel) = channel_mut(endpoint) else {
        return Ok(0);
    };
    if !channel.used {
        return Ok(0);
    }
    let ring = &mut channel.rings[1 - endpoint.side as usize];
    match ring.pop_into(out) {
        PopOutcome::Message(len) => Ok(len),
        PopOutcome::WouldBlock => Err(EAGAIN),
        PopOutcome::Closed => Ok(0),
        PopOutcome::TooSmall => Err(EINVAL),
    }
}

/// True if `data` fits the single-message limit.
pub fn valid_message_len(len: u64) -> bool {
    len > 0 && len <= MAX_MESSAGE as u64
}
