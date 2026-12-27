//! Minimal, defensive ELF64 parser for Ring 3 `ET_EXEC` images.
//!
//! Only `PT_LOAD` segments are described. Every offset, size and address is
//! checked before use, and code+write segments are rejected to keep W^X true.

use super::{MAX_PROGRAM_SIZE, USER_IMAGE_BASE, USER_STACK_SIZE, USER_STACK_TOP};

const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const ET_EXEC: u16 = 2;
const EM_X86_64: u16 = 62;
const EV_CURRENT: u32 = 1;
const PT_LOAD: u32 = 1;
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PROGRAM_HEADER_SIZE: usize = 56;
const MAX_SEGMENTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElfError {
    TooShort,
    BadMagic,
    UnsupportedClass,
    UnsupportedEncoding,
    UnsupportedVersion,
    NotExecutable,
    WrongMachine,
    BadProgramHeaders,
    TooManySegments,
    BadSegment,
    WritableCode,
    OutsideUserRange,
    TooLarge,
    EntryNotExecutable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub flags: u32,
}

impl Segment {
    pub fn executable(&self) -> bool {
        self.flags & PF_X != 0
    }

    pub fn writable(&self) -> bool {
        self.flags & PF_W != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElfImage<'a> {
    pub bytes: &'a [u8],
    pub entry: u64,
    pub segments: [Option<Segment>; MAX_SEGMENTS],
    pub segment_count: usize,
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, ElfError> {
    let slice = bytes.get(offset..offset + 2).ok_or(ElfError::TooShort)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, ElfError> {
    let slice = bytes.get(offset..offset + 4).ok_or(ElfError::TooShort)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, ElfError> {
    let slice = bytes.get(offset..offset + 8).ok_or(ElfError::TooShort)?;
    let mut value = [0u8; 8];
    value.copy_from_slice(&slice[..8]);
    Ok(u64::from_le_bytes(value))
}

/// Parse and validate an ELF64 image intended for Ring 3.
pub fn parse(bytes: &[u8]) -> Result<ElfImage<'_>, ElfError> {
    if bytes.len() < 64 {
        return Err(ElfError::TooShort);
    }
    if bytes[0..4] != ELF_MAGIC {
        return Err(ElfError::BadMagic);
    }
    if bytes[4] != 2 {
        return Err(ElfError::UnsupportedClass);
    }
    if bytes[5] != 1 {
        return Err(ElfError::UnsupportedEncoding);
    }
    if bytes[6] != 1 {
        return Err(ElfError::UnsupportedVersion);
    }
    if u16_at(bytes, 16)? != ET_EXEC {
        return Err(ElfError::NotExecutable);
    }
    if u16_at(bytes, 18)? != EM_X86_64 {
        return Err(ElfError::WrongMachine);
    }
    if u32_at(bytes, 20)? != EV_CURRENT {
        return Err(ElfError::UnsupportedVersion);
    }
    let entry = u64_at(bytes, 24)?;
    let phoff = u64_at(bytes, 32)?;
    let phentsize = u16_at(bytes, 54)?;
    let phnum = u16_at(bytes, 56)? as usize;
    if phentsize as usize != PROGRAM_HEADER_SIZE || phnum == 0 {
        return Err(ElfError::BadProgramHeaders);
    }
    if phnum > MAX_SEGMENTS {
        return Err(ElfError::TooManySegments);
    }
    let phoff = usize::try_from(phoff).map_err(|_| ElfError::BadProgramHeaders)?;
    let table_end = phoff
        .checked_add(phnum * PROGRAM_HEADER_SIZE)
        .ok_or(ElfError::BadProgramHeaders)?;
    if table_end > bytes.len() {
        return Err(ElfError::BadProgramHeaders);
    }

    let mut segments = [None; MAX_SEGMENTS];
    let mut segment_count = 0usize;
    let mut entry_executable = false;
    for index in 0..phnum {
        let base = phoff + index * PROGRAM_HEADER_SIZE;
        if u32_at(bytes, base)? != PT_LOAD {
            continue;
        }
        let flags = u32_at(bytes, base + 4)?;
        let offset = u64_at(bytes, base + 8)?;
        let vaddr = u64_at(bytes, base + 16)?;
        let filesz = u64_at(bytes, base + 32)?;
        let memsz = u64_at(bytes, base + 40)?;
        let align = u64_at(bytes, base + 48)?;
        if flags & PF_W != 0 && flags & PF_X != 0 {
            return Err(ElfError::WritableCode);
        }
        if filesz > memsz || align > 4096 || memsz == 0 {
            return Err(ElfError::BadSegment);
        }
        if memsz as usize > MAX_PROGRAM_SIZE {
            return Err(ElfError::TooLarge);
        }
        let offset_end = offset.checked_add(filesz).ok_or(ElfError::BadSegment)?;
        if offset_end > bytes.len() as u64 {
            return Err(ElfError::BadSegment);
        }
        let vaddr_end = vaddr.checked_add(memsz).ok_or(ElfError::BadSegment)?;
        if vaddr < USER_IMAGE_BASE || vaddr_end > USER_STACK_TOP - USER_STACK_SIZE {
            return Err(ElfError::OutsideUserRange);
        }
        if vaddr % 4096 != offset % 4096 {
            return Err(ElfError::BadSegment);
        }
        if flags & PF_X != 0 && entry >= vaddr && entry < vaddr_end {
            entry_executable = true;
        }
        segments[segment_count] = Some(Segment {
            offset,
            vaddr,
            filesz,
            memsz,
            flags,
        });
        segment_count += 1;
    }
    if segment_count == 0 || !entry_executable {
        return Err(ElfError::EntryNotExecutable);
    }
    Ok(ElfImage {
        bytes,
        entry,
        segments,
        segment_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(flags: u32, ph_type: u32) -> [u8; 120] {
        let mut bytes = [0u8; 120];
        bytes[0..4].copy_from_slice(&ELF_MAGIC);
        bytes[4] = 2;
        bytes[5] = 1;
        bytes[6] = 1;
        bytes[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        bytes[18..20].copy_from_slice(&EM_X86_64.to_le_bytes());
        bytes[20..24].copy_from_slice(&EV_CURRENT.to_le_bytes());
        bytes[24..32].copy_from_slice(&USER_IMAGE_BASE.to_le_bytes());
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[54..56].copy_from_slice(&(PROGRAM_HEADER_SIZE as u16).to_le_bytes());
        bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        let p = 64;
        bytes[p..p + 4].copy_from_slice(&ph_type.to_le_bytes());
        bytes[p + 4..p + 8].copy_from_slice(&flags.to_le_bytes());
        bytes[p + 8..p + 16].copy_from_slice(&0u64.to_le_bytes());
        bytes[p + 16..p + 24].copy_from_slice(&USER_IMAGE_BASE.to_le_bytes());
        bytes[p + 32..p + 40].copy_from_slice(&8u64.to_le_bytes());
        bytes[p + 40..p + 48].copy_from_slice(&8u64.to_le_bytes());
        bytes[p + 48..p + 56].copy_from_slice(&4096u64.to_le_bytes());
        bytes
    }

    #[test]
    fn accepts_a_valid_executable() {
        let bytes = image(1, PT_LOAD);
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.entry, USER_IMAGE_BASE);
        assert_eq!(parsed.segment_count, 1);
        let segment = parsed.segments[0].unwrap();
        assert!(segment.executable());
        assert!(!segment.writable());
    }

    #[test]
    fn rejects_writable_code() {
        assert_eq!(parse(&image(3, PT_LOAD)), Err(ElfError::WritableCode));
    }

    #[test]
    fn rejects_non_executable_and_wrong_machine() {
        let mut bytes = image(1, PT_LOAD);
        bytes[16..18].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(parse(&bytes), Err(ElfError::NotExecutable));
        let mut bytes = image(1, PT_LOAD);
        bytes[18..20].copy_from_slice(&3u16.to_le_bytes());
        assert_eq!(parse(&bytes), Err(ElfError::WrongMachine));
        assert_eq!(parse(&image(2, PT_LOAD)), Err(ElfError::EntryNotExecutable));
    }

    #[test]
    fn rejects_truncated_and_corrupt_headers() {
        assert_eq!(parse(&[0u8; 10]), Err(ElfError::TooShort));
        let mut bytes = image(1, PT_LOAD);
        bytes[0] = 0;
        assert_eq!(parse(&bytes), Err(ElfError::BadMagic));
        bytes = image(1, PT_LOAD);
        bytes[56..58].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(parse(&bytes), Err(ElfError::BadProgramHeaders));
    }

    #[test]
    fn rejects_segments_outside_user_range() {
        let mut bytes = image(1, PT_LOAD);
        bytes[80..88].copy_from_slice(&0xffff_8000_0000_0000u64.to_le_bytes());
        assert_eq!(parse(&bytes), Err(ElfError::OutsideUserRange));
    }

    #[test]
    fn rejects_oversized_segments() {
        let mut bytes = image(1, PT_LOAD);
        bytes[104..112].copy_from_slice(&((MAX_PROGRAM_SIZE as u64) + 1).to_le_bytes());
        assert_eq!(parse(&bytes), Err(ElfError::TooLarge));
    }
}
