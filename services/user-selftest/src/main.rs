//! GEMINI-OS Ring 3 self-test process.
//!
//! Loaded from a Limine module by the kernel and started in Ring 3 with a
//! mode argument in `rdi`:
//! - mode 0: print a line through the SYS_WRITE syscall, check SYS_GETPID and
//!   exit with code 42.
//! - mode 1: deliberately read a kernel address; the kernel must kill only
//!   this process (no kernel panic).
//! - mode 2 (IPC + socket service, started by the supervisor): blocks on
//!   handle 1, expects `ping`, replies `pong`, checks an `ipc_wait` timeout,
//!   then uses the socket syscalls (CAP_NET) to fetch `/index.html` from
//!   `10.0.2.2:39001` over TCP and exits with code 44.

#![no_std]
#![no_main]

use core::arch::global_asm;

use gemini_abi::SYS_EXIT;

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "xor rbp, rbp",
    // `rdi` carries the mode argument set by the kernel; pass it through.
    "call user_main",
    "mov rdi, rax",
    "mov rax, {exit}",
    "int 0x80",
    "ud2",
    exit = const SYS_EXIT,
);

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    let msg = b"user-selftest: panic\n";
    // SAFETY: static buffer, valid pointer.
    unsafe {
        let _ = gemini_abi::write(2, msg.as_ptr(), msg.len() as u64);
        gemini_abi::exit(101);
    }
}

fn write_line(text: &[u8]) {
    // SAFETY: `text` is a valid byte slice in user memory.
    unsafe {
        let _ = gemini_abi::write(1, text.as_ptr(), text.len() as u64);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn user_main(mode: u64) -> i64 {
    if mode == 2 {
        let mut buffer = [0u8; 64];
        // SAFETY: valid writable buffer in user memory, handle 1 granted by
        // the supervisor with CAP_IPC.
        let received = unsafe { gemini_abi::ipc_recv(1, buffer.as_mut_ptr(), buffer.len() as u64) };
        if received != 4 || buffer[..4] != b"ping"[..] {
            write_line(b"ipc-selftest: bad ping\n");
            return 96;
        }
        write_line(b"ipc-selftest: received ping\n");
        // SAFETY: `pong` is a valid static buffer.
        let sent = unsafe { gemini_abi::ipc_send(1, b"pong".as_ptr(), 4) };
        if sent != 4 {
            write_line(b"ipc-selftest: send pong failed\n");
            return 95;
        }
        let waited = gemini_abi::ipc_wait(1, 30);
        if waited != 0 {
            write_line(b"ipc-selftest: expected wait timeout\n");
            return 94;
        }
        write_line(b"ipc-selftest: wait timeout ok\n");

        // Network self-test through the socket syscalls (CAP_NET).
        let fd = gemini_abi::net_socket();
        if fd != 1 {
            write_line(b"net-selftest: socket failed\n");
            return 90;
        }
        let mut ip = [0u8; 4];
        let name = b"10.0.2.2";
        let resolved =
            unsafe { gemini_abi::net_resolve(name.as_ptr(), name.len() as u64, ip.as_mut_ptr()) };
        if resolved != 0 || ip != [10, 0, 2, 2] {
            write_line(b"net-selftest: resolve failed\n");
            return 89;
        }
        let host_ip = u32::from_be_bytes(ip);
        let connected = gemini_abi::net_connect(1, host_ip, 39001, 3000);
        if connected != 0 {
            write_line(b"net-selftest: connect failed\n");
            return 88;
        }
        let request = b"GET /index.html HTTP/1.0\r\nHost: 10.0.2.2\r\nConnection: close\r\n\r\n";
        let sent = unsafe { gemini_abi::net_send(1, request.as_ptr(), request.len() as u64) };
        if sent != request.len() as i64 {
            write_line(b"net-selftest: send failed\n");
            return 87;
        }
        let mut response = [0u8; 512];
        let mut total = 0usize;
        loop {
            if total >= response.len() {
                break;
            }
            let received = unsafe {
                gemini_abi::net_recv(
                    1,
                    response.as_mut_ptr().add(total),
                    (response.len() - total) as u64,
                    3000,
                )
            };
            if received < 0 {
                write_line(b"net-selftest: recv failed\n");
                return 86;
            }
            if received == 0 {
                break;
            }
            total += received as usize;
        }
        gemini_abi::net_close(1);
        let body = &response[..total];
        let has_status = body.starts_with(b"HTTP/1.0 200 OK");
        let payload = b"GEMINI-OS fetch test payload 0.5.0";
        let has_payload = body.windows(payload.len()).any(|window| window == payload);
        if !has_status || !has_payload {
            write_line(b"net-selftest: bad response\n");
            return 85;
        }
        write_line(b"net-selftest: HTTP/1.0 200 OK from 10.0.2.2:39001\n");
        return 44;
    }
    if mode == 1 {
        // Read from the kernel higher half (supervisor-only pages). This must
        // raise a page fault that kills this process, not the kernel.
        let ptr = 0xffff_ffff_8000_0000 as *const u64;
        // SAFETY: deliberately invalid access for the isolation test.
        let value = unsafe { core::ptr::read_volatile(ptr) };
        write_line(b"user-selftest: FAIL isolation read returned\n");
        return 99 + (value & 1) as i64;
    }

    let pid = gemini_abi::getpid();
    if pid <= 0 {
        write_line(b"user-selftest: bad pid\n");
        return 97;
    }
    write_line(b"user-selftest: hello from ring 3\n");
    42
}
