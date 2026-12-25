//! Minimal supervisor (0.6-A2): loads a service ELF from a Limine module,
//! creates an IPC channel, grants capabilities and starts the user process.
//!
//! In 0.6 the supervisor is a kernel thread (trusted computing base); it will
//! become a user-space `init` process in 0.7. The AI service ELF will be
//! loaded through this same path in phase 0.6-B.

use gemini_abi::{CAP_CONSOLE, CAP_IPC, CAP_NET};

use crate::ipc::{self, Endpoint};
use crate::proc;
use crate::sync::SyncUnsafeCell;
use crate::{console, limine};

const PHASE_IDLE: u8 = 0;
const PHASE_WAIT_BLOCKED: u8 = 1;
const PHASE_PING_SENT: u8 = 2;
const PHASE_DONE: u8 = 3;

#[derive(Clone, Copy)]
struct State {
    phase: u8,
    pid: u32,
    endpoint: Option<Endpoint>,
}

static STATE: SyncUnsafeCell<State> = SyncUnsafeCell::new(State {
    phase: PHASE_IDLE,
    pid: 0,
    endpoint: None,
});

/// Outcome reported to callers of [`start`].
pub struct Started {
    pub pid: u32,
    pub bytes: usize,
}

/// Start the IPC self-test service (module 0, `user-selftest` mode 2).
///
/// The supervisor creates the channel, passes one endpoint to the process as
/// handle 1 and keeps the other endpoint for the terminal task. Capabilities
/// granted: `CAP_CONSOLE | CAP_IPC | CAP_NET` (client sockets only).
pub fn start_ipc_selftest() -> Result<Started, &'static str> {
    let file = limine::module(0).ok_or("module 0 missing")?;
    let bytes = file.bytes().ok_or("module 0 unreadable")?;
    let (terminal_ep, service_ep) = ipc::create_channel().ok_or("no free IPC channel")?;
    let caps = CAP_CONSOLE | CAP_IPC | CAP_NET;
    match proc::spawn_user(bytes, 2, caps, Some(service_ep)) {
        Ok(pid) => {
            // SAFETY: single CPU, called during boot before the terminal task.
            unsafe {
                *STATE.get() = State {
                    phase: PHASE_WAIT_BLOCKED,
                    pid,
                    endpoint: Some(terminal_ep),
                };
            }
            Ok(Started {
                pid,
                bytes: bytes.len(),
            })
        }
        Err(reason) => {
            ipc::close(terminal_ep);
            ipc::close(service_ep);
            Err(reason)
        }
    }
}

/// Called by the terminal task every loop before/after yielding to users.
///
/// State machine:
/// 1. wait until the service blocks on `ipc_recv`, then send `ping`;
/// 2. wait for the `pong` reply and log it;
/// 3. afterward only count bytes.
pub fn on_terminal_tick() {
    // SAFETY: single CPU; only the terminal task calls this function.
    let state = unsafe { &mut *STATE.get() };
    match state.phase {
        PHASE_WAIT_BLOCKED => {
            if proc::pid_blocked(state.pid) {
                if let Some(endpoint) = state.endpoint {
                    match ipc::send(endpoint, b"ping") {
                        Ok(sent) => {
                            state.phase = PHASE_PING_SENT;
                            console::println_fmt(format_args!(
                                "[gemini] IPC: sent {sent} bytes \"ping\" to blocked pid {}",
                                state.pid
                            ));
                        }
                        Err(error) => console::println_fmt(format_args!(
                            "[gemini] IPC: send to pid {} failed (error {error})",
                            state.pid
                        )),
                    }
                }
            }
        }
        PHASE_PING_SENT => {
            if let Some(endpoint) = state.endpoint {
                let mut buffer = [0u8; 16];
                if let Ok(received) = ipc::recv(endpoint, &mut buffer[..]) {
                    if received > 0 {
                        state.phase = PHASE_DONE;
                        match core::str::from_utf8(&buffer[..received]) {
                            Ok("pong") => console::println_fmt(format_args!(
                                "[gemini] IPC: pid {} replied \"pong\" ({received} bytes)",
                                state.pid
                            )),
                            Ok(other) => console::println_fmt(format_args!(
                                "[gemini] IPC: pid {} replied \"{other}\" ({received} bytes)",
                                state.pid
                            )),
                            Err(_) => console::println_fmt(format_args!(
                                "[gemini] IPC: pid {} replied {received} binary bytes",
                                state.pid
                            )),
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
