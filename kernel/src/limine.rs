//! Hand-written subset of the Limine boot protocol, base revision 6.
//!
//! Reference: `limine-protocol` PROTOCOL.md and `limine.h` (trunk, compatible
//! with Limine 12.12.0). Only the requests GEMINI-OS 0.1 needs are declared.
//! Every request lives in `.limine_requests` between the start and end markers
//! defined by the protocol.

// The protocol structures mirror the C layout. Many fields are read or written
// only by the bootloader, never by Rust code.
#![allow(dead_code)]

use core::cell::UnsafeCell;

use crate::paging;

/// Base revision requested from the bootloader by this kernel.
pub const REQUESTED_BASE_REVISION: u64 = 6;

/// Size of the stack requested from Limine (bytes).
pub const REQUESTED_STACK_SIZE: u64 = 128 * 1024;

/// First two words shared by every Limine request ID.
const COMMON_MAGIC: [u64; 2] = [0xc7b1dd30df4c8b88, 0x0a82e883a194f07b];

// Request-specific ID tails.
const BOOTLOADER_INFO_ID: [u64; 2] = [0xf55038d8e2a1202f, 0x279426fcf5f59740];
const EXECUTABLE_CMDLINE_ID: [u64; 2] = [0x4b161536e598651e, 0xb390ad4a2f1f303a];
const FIRMWARE_TYPE_ID: [u64; 2] = [0x8c2f75d90bef28a8, 0x7045a4688eac00c3];
const STACK_SIZE_ID: [u64; 2] = [0x224ef0460a8e8926, 0xe1cb0fc25f46ea3d];
const HHDM_ID: [u64; 2] = [0x48dcf1cb8ad2b852, 0x63984e959a98244b];
const FRAMEBUFFER_ID: [u64; 2] = [0x9d5827dcd881dd75, 0xa3148604f6fab11b];
const MEMMAP_ID: [u64; 2] = [0x67cf3d9d378a806f, 0xe304acdfc50c3c62];
const MODULE_ID: [u64; 2] = [0x3e7e279702be32af, 0xca1c4f3bd1280cee];

/// Request delimiter markers (base revision 2+ requires honoring them).
const REQUESTS_START_MARKER: [u64; 4] = [
    0xf6b8f4b39de7d1ae,
    0xfab91a6940fcb9cf,
    0x785c6ed015d3e316,
    0x181e920a7852b9d9,
];
const REQUESTS_END_MARKER: [u64; 2] = [0xadc0e0531bb10d03, 0x9572709f31764c62];

/// Base revision tag: `[magic0, magic1, requested_revision]`.
///
/// Limine replaces the requested revision with 0 when it supports it, and sets
/// the second word to the base revision actually used.
#[repr(C)]
struct BaseRevision {
    value: UnsafeCell<[u64; 3]>,
}

// SAFETY: only read by the kernel after the bootloader has finished writing.
unsafe impl Sync for BaseRevision {}

impl BaseRevision {
    const fn new() -> Self {
        Self {
            value: UnsafeCell::new([
                0xf9562b2d5c95a6c8,
                0x6a7b384944536bdc,
                REQUESTED_BASE_REVISION,
            ]),
        }
    }
}

/// A generic Limine request header (`id[4]`, `revision`, `response`).
#[repr(C)]
struct Request<T> {
    id: [u64; 4],
    revision: u64,
    response: UnsafeCell<*mut T>,
}

// SAFETY: the bootloader writes `response` before the kernel entry point runs;
// afterwards the kernel only reads it on a single CPU.
unsafe impl<T> Sync for Request<T> {}

impl<T> Request<T> {
    const fn new(id_tail: [u64; 2], revision: u64) -> Self {
        Self {
            id: [COMMON_MAGIC[0], COMMON_MAGIC[1], id_tail[0], id_tail[1]],
            revision,
            response: UnsafeCell::new(core::ptr::null_mut()),
        }
    }

    /// Return the response if the bootloader answered this request.
    fn response(&self) -> Option<&'static T> {
        // SAFETY: written once by the bootloader before entry; non-null
        // responses point to bootloader-owned memory valid for kernel lifetime.
        let ptr = unsafe { *self.response.get() };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: see above.
            Some(unsafe { &*ptr })
        }
    }
}

/// Stack size request: same header as [`Request`] plus the requested size.
#[repr(C)]
struct StackSizeRequest {
    id: [u64; 4],
    revision: u64,
    response: UnsafeCell<*mut StackSizeResponse>,
    stack_size: u64,
}

// SAFETY: same contract as `Request<T>`.
unsafe impl Sync for StackSizeRequest {}

#[repr(C)]
struct StackSizeResponse {
    _revision: u64,
}

#[repr(C)]
pub struct BootloaderInfoResponse {
    _revision: u64,
    pub name: *const u8,
    pub version: *const u8,
}

#[repr(C)]
struct ExecutableCmdlineResponse {
    _revision: u64,
    cmdline: *const u8,
}

#[repr(C)]
struct FirmwareTypeResponse {
    _revision: u64,
    firmware_type: u64,
}

#[repr(C)]
struct HhdmResponse {
    _revision: u64,
    offset: u64,
}

/// Limine framebuffer description (response revision 0 fields).
#[repr(C)]
pub struct FramebufferInfo {
    pub address: *mut u8,
    pub width: u64,
    pub height: u64,
    pub pitch: u64,
    pub bpp: u16,
    pub memory_model: u8,
    pub red_mask_size: u8,
    pub red_mask_shift: u8,
    pub green_mask_size: u8,
    pub green_mask_shift: u8,
    pub blue_mask_size: u8,
    pub blue_mask_shift: u8,
    _unused: [u8; 7],
    _edid_size: u64,
    _edid: *const u8,
}

#[repr(C)]
struct FramebufferResponse {
    _revision: u64,
    framebuffer_count: u64,
    framebuffers: *const *const FramebufferInfo,
}

/// Limine memory-map response (fields are private; use the accessors).
#[repr(C)]
pub struct MemmapResponse {
    _revision: u64,
    entry_count: u64,
    entries: *const *const MemmapEntry,
}

#[repr(C)]
pub struct MemmapEntry {
    pub base: u64,
    pub length: u64,
    pub kind: u64,
}

/// Limine file description (modules and other bootloader files).
#[repr(C)]
pub struct LimineFile {
    pub revision: u64,
    pub address: u64,
    pub size: u64,
    pub path: *const u8,
    pub string: *const u8,
    pub media_type: u32,
    pub unused: u32,
    pub tftp_ipv4: [u8; 4],
    pub tftp_port: u32,
    pub partition_index: u32,
    pub mbr_disk_id: u32,
    pub gpt_disk_uuid: [u8; 16],
    pub gpt_part_uuid: [u8; 16],
    pub part_uuid: [u8; 16],
}

#[repr(C)]
struct ModuleResponse {
    _revision: u64,
    module_count: u64,
    modules: *const *const LimineFile,
}

/// Maximum number of Limine modules the kernel will look at.
pub const MAX_MODULES: usize = 8;

// ---------------------------------------------------------------------------
// Request instances. The linker keeps them, in order, between the markers.
// ---------------------------------------------------------------------------

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static REQUESTS_START: [u64; 4] = REQUESTS_START_MARKER;

#[used]
#[unsafe(link_section = ".limine_requests")]
static BASE_REVISION: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".limine_requests")]
static BOOTLOADER_INFO_REQUEST: Request<BootloaderInfoResponse> =
    Request::new(BOOTLOADER_INFO_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static EXECUTABLE_CMDLINE_REQUEST: Request<ExecutableCmdlineResponse> =
    Request::new(EXECUTABLE_CMDLINE_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static FIRMWARE_TYPE_REQUEST: Request<FirmwareTypeResponse> = Request::new(FIRMWARE_TYPE_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static STACK_SIZE_REQUEST: StackSizeRequest = StackSizeRequest {
    id: [
        COMMON_MAGIC[0],
        COMMON_MAGIC[1],
        STACK_SIZE_ID[0],
        STACK_SIZE_ID[1],
    ],
    revision: 0,
    response: UnsafeCell::new(core::ptr::null_mut()),
    stack_size: REQUESTED_STACK_SIZE,
};

#[used]
#[unsafe(link_section = ".limine_requests")]
static HHDM_REQUEST: Request<HhdmResponse> = Request::new(HHDM_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static FRAMEBUFFER_REQUEST: Request<FramebufferResponse> = Request::new(FRAMEBUFFER_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static MEMMAP_REQUEST: Request<MemmapResponse> = Request::new(MEMMAP_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
static MODULE_REQUEST: Request<ModuleResponse> = Request::new(MODULE_ID, 0);

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static REQUESTS_END: [u64; 2] = REQUESTS_END_MARKER;

// ---------------------------------------------------------------------------
// Safe accessors used by the kernel.
// ---------------------------------------------------------------------------

/// True when Limine understood the requested base revision.
pub fn base_revision_supported() -> bool {
    // SAFETY: the tag is written by the bootloader before kernel entry.
    let value = unsafe { *BASE_REVISION.value.get() };
    value[2] == 0
}

/// Base revision that Limine actually used to load this executable.
pub fn loaded_base_revision() -> u64 {
    // SAFETY: see `base_revision_supported`; word 1 holds the loaded revision.
    unsafe { (*BASE_REVISION.value.get())[1] }
}

/// Bootloader name and version, if Limine answered the request.
pub fn bootloader_info() -> Option<&'static BootloaderInfoResponse> {
    BOOTLOADER_INFO_REQUEST.response()
}

/// Firmware type reported by Limine (0 = x86 BIOS, 1 = EFI32, 2 = EFI64, 3 = SBI).
pub fn firmware_type() -> Option<u64> {
    FIRMWARE_TYPE_REQUEST.response().map(|r| r.firmware_type)
}

/// Kernel command line, if the bootloader provided one.
pub fn cmdline() -> Option<&'static str> {
    let response = EXECUTABLE_CMDLINE_REQUEST.response()?;
    // SAFETY: response pointers are valid and NUL-terminated per protocol.
    unsafe { cstr_to_str(response.cmdline) }
}

/// Higher-half direct map offset, if Limine answered the request.
pub fn hhdm_offset() -> Option<u64> {
    HHDM_REQUEST.response().map(|r| r.offset)
}

/// Primary framebuffer, if Limine provided one.
pub fn framebuffer() -> Option<&'static FramebufferInfo> {
    let response = FRAMEBUFFER_REQUEST.response()?;
    if response.framebuffer_count == 0 || response.framebuffers.is_null() {
        return None;
    }
    // Limine never reports a huge framebuffer count; cap defensively anyway.
    if response.framebuffer_count > 16 {
        return None;
    }
    // SAFETY: Limine guarantees an array of `framebuffer_count` pointers.
    let ptr = unsafe { *response.framebuffers };
    if ptr.is_null() {
        None
    } else {
        // SAFETY: pointer provided by Limine, valid for kernel lifetime.
        Some(unsafe { &*ptr })
    }
}

/// Memory map response, if Limine answered the request.
pub fn memmap() -> Option<&'static MemmapResponse> {
    MEMMAP_REQUEST.response()
}

/// Number of external modules provided by the bootloader (capped).
pub fn module_count() -> usize {
    let Some(response) = MODULE_REQUEST.response() else {
        return 0;
    };
    usize::try_from(response.module_count)
        .unwrap_or(0)
        .min(MAX_MODULES)
}

/// External module `index`, if present.
pub fn module(index: usize) -> Option<&'static LimineFile> {
    let response = MODULE_REQUEST.response()?;
    if index >= module_count() || response.modules.is_null() {
        return None;
    }
    // SAFETY: index is below the count reported by Limine; the array holds
    // `module_count` pointers to `limine_file` structures.
    let file = unsafe { *response.modules.add(index) };
    if file.is_null() {
        None
    } else {
        // SAFETY: non-null entry provided by the bootloader.
        Some(unsafe { &*file })
    }
}

impl LimineFile {
    /// Bytes of the file, if the address and size are usable.
    ///
    /// Limine base revision 6 reports a virtual address (HHDM); older layouts
    /// used a physical address. Both are accepted.
    pub fn bytes(&self) -> Option<&'static [u8]> {
        if self.address == 0 || self.size == 0 || self.size > 512 * 1024 {
            return None;
        }
        let hhdm = paging::hhdm()?;
        let addr = if self.address >= hhdm {
            self.address
        } else {
            paging::phys_to_virt(self.address)? as u64
        };
        // SAFETY: the bootloader keeps module contents in memory for the
        // lifetime of the kernel; size is capped above.
        Some(unsafe { core::slice::from_raw_parts(addr as *const u8, self.size as usize) })
    }

    /// Module path reported by Limine, if valid UTF-8.
    pub fn path(&self) -> Option<&'static str> {
        // SAFETY: protocol guarantees a NUL-terminated string or null.
        unsafe { cstr_to_str(self.path) }
    }
}

/// Maximum number of memory-map entries the kernel is willing to walk.
pub const MAX_MEMMAP_ENTRIES: u64 = 4096;

impl MemmapResponse {
    /// Number of entries in the response (capped at [`MAX_MEMMAP_ENTRIES`]).
    pub fn capped_entry_count(&self) -> u64 {
        self.entry_count.min(MAX_MEMMAP_ENTRIES)
    }

    /// Raw entry count reported by Limine.
    pub fn raw_entry_count(&self) -> u64 {
        self.entry_count
    }

    /// Get entry `index`, checking pointer validity.
    pub fn entry(&self, index: u64) -> Option<&'static MemmapEntry> {
        if index >= self.capped_entry_count() || self.entries.is_null() {
            return None;
        }
        let index = usize::try_from(index).ok()?;
        // SAFETY: index is below the number of entries Limine provided.
        let entry = unsafe { *self.entries.add(index) };
        if entry.is_null() {
            None
        } else {
            // SAFETY: entry pointer provided by Limine.
            Some(unsafe { &*entry })
        }
    }
}

/// Convert a NUL-terminated ASCII/UTF-8 string from the bootloader to `&str`.
///
/// # Safety
///
/// `ptr` must be null or point to a NUL-terminated string valid for `'a`.
pub unsafe fn cstr_to_str<'a>(ptr: *const u8) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    // Cap the scan so a corrupt pointer without a terminator cannot run away.
    while len < 4096 {
        // SAFETY: caller guarantees a valid NUL-terminated string.
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    if len == 4096 {
        return None;
    }
    // SAFETY: bytes up to the terminator are valid for `len` bytes.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    core::str::from_utf8(bytes).ok()
}
