//! Keyboard input: the IRQ1 handler decodes scancodes into a fixed ring
//! buffer; the main loop consumes key events and updates the console.

use gemini_keyboard::{KeyEvent, Ps2Keyboard, ScancodeDecoder};

use crate::sync::{SyncUnsafeCell, without_interrupts};

/// Maximum number of key events waiting for the main loop.
const QUEUE_LEN: usize = 64;
/// Upper bound of bytes read from the controller per IRQ.
const MAX_BYTES_PER_IRQ: usize = 32;

struct InputState {
    keyboard: Ps2Keyboard,
    decoder: ScancodeDecoder,
    queue: [Option<KeyEvent>; QUEUE_LEN],
    head: usize,
    tail: usize,
    len: usize,
    dropped: u64,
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
}

static INPUT: SyncUnsafeCell<InputState> = SyncUnsafeCell::new(InputState::new());

/// Initialise the PS/2 keyboard controller and reset decoder state.
///
/// Returns `true` when the keyboard acknowledged the enable command.
pub fn init() -> bool {
    // SAFETY: called once during boot before IRQ1 is unmasked.
    let state = unsafe { &mut *INPUT.get() };
    state.decoder.reset();
    state.keyboard.init()
}

/// Called from the IRQ1 handler: drain scancodes and queue key events.
pub fn on_irq() {
    // SAFETY: called from an interrupt gate (IF = 0) on the single CPU.
    let state = unsafe { &mut *INPUT.get() };
    for _ in 0..MAX_BYTES_PER_IRQ {
        let Some(scancode) = state.keyboard.try_read() else {
            break;
        };
        if let Some(event) = state.decoder.feed(scancode) {
            state.push(event);
        }
    }
}

/// Pop the next key event, if any. Safe to call with interrupts enabled.
pub fn pop() -> Option<KeyEvent> {
    without_interrupts(|| {
        // SAFETY: interrupts disabled; single CPU.
        let state = unsafe { &mut *INPUT.get() };
        state.pop()
    })
}
