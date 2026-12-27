//! PS/2 input: IRQ1 (keyboard) and IRQ12 (mouse) handlers drain the i8042
//! controller, route each byte by the AUX status bit, decode it and keep the
//! results in fixed buffers for the main loop.

use gemini_keyboard::{KeyEvent, Ps2Keyboard, ScancodeDecoder};
use gemini_mouse::{MousePacket, PacketDecoder, Ps2Mouse};

use crate::sync::{SyncUnsafeCell, without_interrupts};

/// Maximum number of key events waiting for the main loop.
const QUEUE_LEN: usize = 64;
/// Upper bound of bytes read from the controller per IRQ.
const MAX_BYTES_PER_IRQ: usize = 32;
/// Clamp for accumulated pointer movement between two main-loop polls.
const MAX_MOUSE_DELTA: i32 = 4096;

struct InputState {
    keyboard: Ps2Keyboard,
    decoder: ScancodeDecoder,
    queue: [Option<KeyEvent>; QUEUE_LEN],
    head: usize,
    tail: usize,
    len: usize,
    dropped: u64,
    mouse: Ps2Mouse,
    mouse_decoder: PacketDecoder,
    mouse_dx: i32,
    mouse_dy: i32,
    mouse_buttons: u8,
    mouse_seq: u64,
}

impl InputState {
    const fn new() -> Self {
        Self {
            keyboard: Ps2Keyboard::new(),
            decoder: ScancodeDecoder::new(),
            queue: [None; QUEUE_LEN],
            head: 0,
            tail: 0,
            len: 0,
            dropped: 0,
            mouse: Ps2Mouse::new(),
            mouse_decoder: PacketDecoder::new(),
            mouse_dx: 0,
            mouse_dy: 0,
            mouse_buttons: 0,
            mouse_seq: 0,
        }
    }

    fn push(&mut self, event: KeyEvent) {
        if self.len >= QUEUE_LEN {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.queue[self.tail] = Some(event);
        self.tail = (self.tail + 1) % QUEUE_LEN;
        self.len += 1;
    }

    fn pop(&mut self) -> Option<KeyEvent> {
        if self.len == 0 {
            return None;
        }
        let event = self.queue[self.head].take();
        self.head = (self.head + 1) % QUEUE_LEN;
        self.len -= 1;
        event
    }

    fn push_mouse(&mut self, packet: MousePacket) {
        self.mouse_dx = (self.mouse_dx + packet.dx).clamp(-MAX_MOUSE_DELTA, MAX_MOUSE_DELTA);
        self.mouse_dy = (self.mouse_dy + packet.dy).clamp(-MAX_MOUSE_DELTA, MAX_MOUSE_DELTA);
        self.mouse_buttons = packet.buttons;
        self.mouse_seq = self.mouse_seq.wrapping_add(1);
    }

    /// Drain controller bytes and route each one to the keyboard or mouse.
    fn drain(&mut self) {
        for _ in 0..MAX_BYTES_PER_IRQ {
            let Some((byte, from_aux)) = self.keyboard.try_read_source() else {
                break;
            };
            if from_aux {
                if let Some(packet) = self.mouse_decoder.feed(byte) {
                    self.push_mouse(packet);
                }
            } else if let Some(event) = self.decoder.feed(byte) {
                self.push(event);
            }
        }
    }
}

static INPUT: SyncUnsafeCell<InputState> = SyncUnsafeCell::new(InputState::new());

/// Accumulated mouse state returned to the main loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseState {
    /// Horizontal movement since the previous call (right positive).
    pub dx: i32,
    /// Vertical movement since the previous call (down positive).
    pub dy: i32,
    /// Current button mask: bit 0 left, bit 1 right, bit 2 middle.
    pub buttons: u8,
    /// Sequence number incremented on every received mouse packet.
    pub seq: u64,
}

/// Initialise the PS/2 keyboard controller and reset decoder state.
///
/// Returns `true` when the keyboard acknowledged the enable command.
pub fn init() -> bool {
    // SAFETY: called once during boot before IRQ1 is unmasked.
    let state = unsafe { &mut *INPUT.get() };
    state.decoder.reset();
    state.keyboard.init()
}

/// Initialise the PS/2 mouse (auxiliary port, IRQ12, data reporting).
///
/// Call after [`init`], because the keyboard setup disables the aux clock.
/// Returns `true` when the mouse acknowledged every command.
pub fn init_mouse() -> bool {
    // SAFETY: called once during boot before IRQ12 is unmasked.
    let state = unsafe { &mut *INPUT.get() };
    state.mouse_decoder.reset();
    state.mouse_dx = 0;
    state.mouse_dy = 0;
    state.mouse_buttons = 0;
    state.mouse.init()
}

/// Called from the IRQ1 handler: drain scancodes and queue key events.
pub fn on_irq() {
    // SAFETY: called from an interrupt gate (IF = 0) on the single CPU.
    let state = unsafe { &mut *INPUT.get() };
    state.drain();
}

/// Called from the IRQ12 handler: drain the controller. Bytes from the
/// keyboard or the mouse are routed by the AUX status bit.
pub fn on_mouse_irq() {
    // SAFETY: called from an interrupt gate (IF = 0) on the single CPU.
    let state = unsafe { &mut *INPUT.get() };
    state.drain();
}

/// Pop the next key event, if any. Safe to call with interrupts enabled.
pub fn pop() -> Option<KeyEvent> {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU.
        let state = unsafe { &mut *INPUT.get() };
        state.pop()
    })
}

/// Take the mouse movement accumulated since the previous call together with
/// the current button mask. Safe to call with interrupts enabled.
pub fn mouse_take() -> MouseState {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU.
        let state = unsafe { &mut *INPUT.get() };
        let out = MouseState {
            dx: state.mouse_dx,
            dy: state.mouse_dy,
            buttons: state.mouse_buttons,
            seq: state.mouse_seq,
        };
        state.mouse_dx = 0;
        state.mouse_dy = 0;
        out
    })
}
