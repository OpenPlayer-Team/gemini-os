//! Minimal ELF64 static executable loader for Ring 3 processes.
//!
//! Accepts only `ET_EXEC` x86_64 binaries with `PT_LOAD` segments in user
//! space. W^X is enforced: a segment cannot be writable and executable at the
//! same time. Every page is allocated from the PMM, zeroed, filled from the
//! file image and mapped user-accessible with NX for non-executable segments.

use gemini_memory::pmm::PAGE_SIZE;

use crate::paging;
use crate::pmm;

const ELF_HEADER_LEN: usize = 64;
const PROGRAM_HEADER_LEN: usize = 56;
const ET_EXEC: u16 = 2;
const EM_X86_64: u16 = 62;
const PT_LOAD: u32 = 1;
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const MAX_PROGRAM_HEADERS: u64 = 32;
const MAX_USER_PAGES: usize = 512;

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    let bytes: [u8; 2] = data.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn u64_at(data: &[u8], offset: usize) -> Option<u64> {
    let bytes: [u8; 8] = data.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

/// Load `elf` into the user address space `pml4` and return the entry point.
///
/// On error the caller is responsible for destroying `pml4` (which frees all
/// frames that were already mapped).
pub fn load(pml4: u64, elf: &[u8]) -> Result<u64, &'static str> {
    if elf.len() < ELF_HEADER_LEN {
        return Err("ELF too small");
    }
    if &elf[0..4] != b"\x7fELF" {
        return Err("not an ELF file");
    }
    if elf[4] != 2 || elf[5] != 1 || elf[6] != 1 {
        return Err("unsupported ELF class or encoding");
    }
    if u16_at(elf, 16) != Some(ET_EXEC) || u16_at(elf, 18) != Some(EM_X86_64) {
        return Err("not an x86_64 static executable");
    }
    if u32_at(elf, 20) != Some(1) {
        return Err("unsupported ELF version");
    }
    let entry = u64_at(elf, 24).ok_or("bad ELF header")?;
    let phoff = u64_at(elf, 32).ok_or("bad ELF header")?;
    let phentsize = u64::from(u16_at(elf, 54).ok_or("bad ELF header")?);
    let phnum = u64::from(u16_at(elf, 56).ok_or("bad ELF header")?);
    if phentsize < PROGRAM_HEADER_LEN as u64 || phnum == 0 || phnum > MAX_PROGRAM_HEADERS {
        return Err("bad program headers");
    }
    let table_size = phentsize.checked_mul(phnum).ok_or("bad program headers")?;
    let table_end = phoff.checked_add(table_size).ok_or("bad program headers")?;
    if table_end > elf.len() as u64 {
        return Err("program headers out of range");
    }

    let mut entry_ok = false;
    let mut pages = 0usize;
    for index in 0..phnum {
        let ph = (phoff + index * phentsize) as usize;
        let p_type = u32_at(elf, ph).ok_or("bad program header")?;
        if p_type != PT_LOAD {
            continue;
        }
        let p_flags = u32_at(elf, ph + 4).ok_or("bad program header")?;
        let p_offset = u64_at(elf, ph + 8).ok_or("bad program header")?;
        let p_vaddr = u64_at(elf, ph + 16).ok_or("bad program header")?;
        let p_filesz = u64_at(elf, ph + 32).ok_or("bad program header")?;
        let p_memsz = u64_at(elf, ph + 40).ok_or("bad program header")?;
        if p_memsz == 0 {
            continue;
        }
        if p_filesz > p_memsz {
            return Err("segment file size exceeds memory size");
        }
        let file_end = p_offset
            .checked_add(p_filesz)
            .ok_or("segment out of range")?;
        if file_end > elf.len() as u64 {
            return Err("segment out of range");
        }
        let seg_end = p_vaddr.checked_add(p_memsz).ok_or("segment out of range")?;
        if p_vaddr < PAGE_SIZE || seg_end > paging::USER_ADDR_LIMIT {
            return Err("segment outside user space");
        }
        let writable = p_flags & PF_W != 0;
        let executable = p_flags & PF_X != 0;
        if writable && executable {
            return Err("W^X violation");
        }
        if executable && entry >= p_vaddr && entry < seg_end {
            entry_ok = true;
        }
        let start = p_vaddr & !(PAGE_SIZE - 1);
        let end = (seg_end + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
        let mut page = start;
        while page < end {
            pages += 1;
            if pages > MAX_USER_PAGES {
                return Err("ELF image too large");
            }
            let Some(frame) = pmm::alloc_frame() else {
                return Err("out of physical memory");
            };
            let Some(alias) = paging::phys_to_virt(frame) else {
                pmm::free_frame(frame);
                return Err("HHDM unavailable");
            };
            // SAFETY: `alias` is the HHDM alias of the freshly allocated 4 KiB
            // frame, not used by anything else.
            unsafe {
                core::ptr::write_bytes(alias, 0, PAGE_SIZE as usize);
            }
            let page_end = page + PAGE_SIZE;
            let copy_start = page.max(p_vaddr);
            let copy_end = page_end.min(p_vaddr + p_filesz);
            if copy_start < copy_end {
                let dst_offset = (copy_start - page) as usize;
                let src_offset = (p_offset + (copy_start - p_vaddr)) as usize;
                let count = (copy_end - copy_start) as usize;
                // SAFETY: source range was bounds-checked against `elf`;
                // destination range fits in the zeroed 4 KiB frame.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        elf.as_ptr().add(src_offset),
                        alias.add(dst_offset),
                        count,
                    );
                }
            }
            if paging::map_user_page(pml4, page, frame, writable, executable).is_err() {
                pmm::free_frame(frame);
                return Err("segment mapping failed");
            }
            page = page_end;
        }
    }
    if !entry_ok {
        return Err("entry point not in an executable segment");
    }
    Ok(entry)
}
