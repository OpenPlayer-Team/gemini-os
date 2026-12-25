#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;
use core::ptr;

mod memory;

const COM1: u16 = 0x3F8;
const LIMINE_COMMON_MAGIC_0: u64 = 0xc7b1dd30df4c8b88;
const LIMINE_COMMON_MAGIC_1: u64 = 0x0a82e883a194f07b;

#[repr(C)]
struct HhdmResponse {
    revision: u64,
    offset: u64,
}

#[repr(C)]
struct HhdmRequest {
    id: [u64; 4],
    revision: u64,
    response: *mut HhdmResponse,
}

#[repr(C)]
struct MemmapEntry {
    base: u64,
    length: u64,
    kind: u64,
}

#[repr(C)]
struct MemmapResponse {
    revision: u64,
    entry_count: u64,
    entries: *mut *mut MemmapEntry,
}

#[repr(C)]
struct MemmapRequest {
    id: [u64; 4],
    revision: u64,
    response: *mut MemmapResponse,
}

#[repr(C)]
struct Framebuffer {
    address: *mut u8,
    width: u64,
    height: u64,
    pitch: u64,
    bpp: u16,
    memory_model: u8,
    red_mask_size: u8,
    red_mask_shift: u8,
    green_mask_size: u8,
    green_mask_shift: u8,
    blue_mask_size: u8,
    blue_mask_shift: u8,
    unused: [u8; 7],
    edid_size: u64,
    edid: *mut u8,
    mode_count: u64,
    modes: *mut *mut u8,
    upright_rotation: u64,
}

#[repr(C)]
struct FramebufferResponse {
    revision: u64,
    framebuffer_count: u64,
    framebuffers: *mut *mut Framebuffer,
}

#[repr(C)]
struct FramebufferRequest {
    id: [u64; 4],
    revision: u64,
    response: *mut FramebufferResponse,
}

// Limine request markers and base revision 3.
#[used]
#[unsafe(link_section = ".limine_requests_start")]
static LIMINE_REQUESTS_START: [u64; 4] = [
    0xf6b8f4b39de7d1ae,
    0xfab91a6940fcb9cf,
    0x785c6ed015d3e316,
    0x181e920a7852b9d9,
];

#[used]
#[unsafe(link_section = ".limine_requests")]
static LIMINE_BASE_REVISION: [u64; 3] = [0xf9562b2d5c95a6c8, 0x6a7b384944536bdc, 3];

#[used]
#[unsafe(link_section = ".limine_requests")]
static mut HHDM_REQUEST: HhdmRequest = HhdmRequest {
    id: [
        LIMINE_COMMON_MAGIC_0,
        LIMINE_COMMON_MAGIC_1,
        0x48dcf1cb8ad2b852,
        0x63984e959a98244b,
    ],
    revision: 0,
    response: ptr::null_mut(),
};

#[used]
#[unsafe(link_section = ".limine_requests")]
static mut MEMMAP_REQUEST: MemmapRequest = MemmapRequest {
    id: [
        LIMINE_COMMON_MAGIC_0,
        LIMINE_COMMON_MAGIC_1,
        0x67cf3d9d378a806f,
        0xe304acdfc50c3c62,
    ],
    revision: 0,
    response: ptr::null_mut(),
};

#[used]
#[unsafe(link_section = ".limine_requests")]
static mut FRAMEBUFFER_REQUEST: FramebufferRequest = FramebufferRequest {
    id: [
        LIMINE_COMMON_MAGIC_0,
        LIMINE_COMMON_MAGIC_1,
        0x9d5827dcd881dd75,
        0xa3148604f6fab11b,
    ],
    revision: 0,
    response: ptr::null_mut(),
};

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static LIMINE_REQUESTS_END: [u64; 2] = [0xadc0e0531bb10d03, 0x9572709f31764c62];

#[inline]
unsafe fn outb(port: u16, value: u8) {
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
}

#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
    value
}

fn serial_init() {
    unsafe {
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x80);
        outb(COM1, 0x03);
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x03);
        outb(COM1 + 2, 0xC7);
        outb(COM1 + 4, 0x0B);
    }
}

fn serial_write_byte(byte: u8) {
    for _ in 0..100_000 {
        if unsafe { inb(COM1 + 5) } & 0x20 != 0 {
            unsafe { outb(COM1, byte) };
            return;
        }
        core::hint::spin_loop();
    }
}

fn serial_write(message: &str) {
    for byte in message.bytes() {
        if byte == b'\n' {
            serial_write_byte(b'\r');
        }
        serial_write_byte(byte);
    }
}

fn serial_write_u64(mut value: u64) {
    let mut buffer = [0u8; 20];
    let mut cursor = buffer.len();
    if value == 0 {
        serial_write_byte(b'0');
        return;
    }
    while value != 0 {
        cursor -= 1;
        buffer[cursor] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    for byte in &buffer[cursor..] {
        serial_write_byte(*byte);
    }
}

fn halt() -> ! {
    loop {
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}

fn report_hhdm() {
    let response = unsafe { ptr::read_volatile(ptr::addr_of!(HHDM_REQUEST.response)) };
    if response.is_null() {
        serial_write("ERROR: Limine did not return an HHDM response.\n");
        return;
    }
    let offset = unsafe { ptr::read_volatile(ptr::addr_of!((*response).offset)) };
    serial_write("HHDM offset: 0x");
    serial_write_hex(offset);
    serial_write("\n");
}

fn serial_write_hex(value: u64) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    serial_write("0x");
    let mut started = false;
    for shift in (0..16).rev() {
        let digit = ((value >> (shift * 4)) & 0xf) as usize;
        if digit != 0 || started || shift == 0 {
            started = true;
            serial_write_byte(HEX[digit]);
        }
    }
}

fn report_memmap() {
    let response = unsafe { ptr::read_volatile(ptr::addr_of!(MEMMAP_REQUEST.response)) };
    if response.is_null() {
        serial_write("ERROR: Limine did not return a memory map.\n");
        return;
    }

    let count = unsafe { ptr::read_volatile(ptr::addr_of!((*response).entry_count)) };
    let entries = unsafe { ptr::read_volatile(ptr::addr_of!((*response).entries)) };
    if entries.is_null() || count > 4096 {
        serial_write("ERROR: Invalid memory map response.\n");
        return;
    }

    let mut usable_bytes = 0u64;
    let mut usable_regions = 0u64;
    for index in 0..count as usize {
        let entry = unsafe { ptr::read_volatile(entries.add(index)) };
        if entry.is_null() {
            continue;
        }
        let kind = unsafe { ptr::read_volatile(ptr::addr_of!((*entry).kind)) };
        let length = unsafe { ptr::read_volatile(ptr::addr_of!((*entry).length)) };
        if kind == 0 {
            usable_regions += 1;
            usable_bytes = usable_bytes.saturating_add(length);
        }
    }

    serial_write("Memory map entries: ");
    serial_write_u64(count);
    serial_write("\nUsable regions: ");
    serial_write_u64(usable_regions);
    serial_write("\nUsable memory (bytes): ");
    serial_write_u64(usable_bytes);
    serial_write("\n");
}

fn report_allocator() {
    let response = unsafe { ptr::read_volatile(ptr::addr_of!(MEMMAP_REQUEST.response)) };
    if response.is_null() {
        serial_write("Physical frame allocator: memory map unavailable\\n");
        return;
    }

    let count = unsafe { ptr::read_volatile(ptr::addr_of!((*response).entry_count)) };
    let entries = unsafe { ptr::read_volatile(ptr::addr_of!((*response).entries)) };
    if entries.is_null() || count == 0 || count > 4096 {
        serial_write("Physical frame allocator: invalid memory map\\n");
        return;
    }

    let mut allocator = memory::FrameAllocator::new(entries.cast(), count as usize);
    serial_write("First free physical frames: ");
    let mut found = 0;
    while found < 3 {
        let Some(frame) = (unsafe { allocator.next_frame() }) else {
            break;
        };
        if found != 0 {
            serial_write(", ");
        }
        serial_write_hex(frame);
        found += 1;
    }
    if found == 0 {
        serial_write("none");
    }
    serial_write("\\n");
}

fn report_framebuffer() {
    let response = unsafe { ptr::read_volatile(ptr::addr_of!(FRAMEBUFFER_REQUEST.response)) };
    if response.is_null() {
        serial_write("Framebuffer: unavailable\n");
        return;
    }

    let count = unsafe { ptr::read_volatile(ptr::addr_of!((*response).framebuffer_count)) };
    let framebuffers = unsafe { ptr::read_volatile(ptr::addr_of!((*response).framebuffers)) };
    if count == 0 || framebuffers.is_null() {
        serial_write("Framebuffer: unavailable\n");
        return;
    }

    let framebuffer = unsafe { ptr::read_volatile(framebuffers) };
    if framebuffer.is_null() {
        serial_write("Framebuffer: invalid response\n");
        return;
    }

    let width = unsafe { ptr::read_volatile(ptr::addr_of!((*framebuffer).width)) };
    let height = unsafe { ptr::read_volatile(ptr::addr_of!((*framebuffer).height)) };
    let bpp = unsafe { ptr::read_volatile(ptr::addr_of!((*framebuffer).bpp)) };
    let address = unsafe { ptr::read_volatile(ptr::addr_of!((*framebuffer).address)) };

    serial_write("Framebuffer: ");
    serial_write_u64(width);
    serial_write("x");
    serial_write_u64(height);
    serial_write(" @ ");
    serial_write_u64(bpp as u64);
    serial_write(" bpp\n");

    if address.is_null() || width == 0 || height == 0 {
        serial_write("Framebuffer validation: failed\n");
    } else {
        serial_write("Framebuffer validation: address and dimensions present\n");
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    serial_init();
    serial_write("\nGEMINI-OS 0.3.0\n");

    let base_revision_supported =
        unsafe { ptr::read_volatile(ptr::addr_of!(LIMINE_BASE_REVISION[2])) == 0 };
    if !base_revision_supported {
        serial_write("ERROR: Limine base revision 3 is not supported.\n");
        halt();
    }

    serial_write("Limine protocol base revision 3 accepted.\n");
    serial_write("Rust bare-metal kernel entry reached.\n");
    report_hhdm();
    report_memmap();
    report_allocator();
    report_framebuffer();
    serial_write("Milestone 0.3: boot information inspected; allocator not initialized.\n");
    serial_write("Kernel halted safely.\n");
    halt();
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_write("\nKERNEL PANIC\n");
    halt();
}
