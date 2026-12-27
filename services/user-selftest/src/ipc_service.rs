//! Ring 3 service used by the 0.6 supervisor to prove IPC end to end.
//!
//! This is a platform test service, not the AI service: it owns handle 0 of
//! the supervisor channel and answers `status` and `echo <text>` requests.
//! The real `services/ai-service/` comes with milestone 0.6-B.

#![no_std]
#![no_main]

use core::panic::PanicInfo;

use gemini_user_selftest as user;

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    let mut request = [0u8; 1024];
    let mut reply = [0u8; 1024];
    user::write(b"ipc service ready\n");
    loop {
        let size = user::ipc_wait(0, &mut request, 2000);
        if size <= 0 {
            continue;
        }
        let text = &request[..size as usize];
        let length = if text == b"status" {
            let fixed = b"ipc service ready";
            reply[..fixed.len()].copy_from_slice(fixed);
            fixed.len()
        } else {
            let prefix = b"echo: ";
            let payload = text.len().min(reply.len() - prefix.len());
            reply[..prefix.len()].copy_from_slice(prefix);
            reply[prefix.len()..prefix.len() + payload].copy_from_slice(&text[..payload]);
            prefix.len() + payload
        };
        user::ipc_send(0, &reply[..length]);
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    user::exit(96);
}
