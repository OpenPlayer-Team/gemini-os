//! GemFS v1: a small original block filesystem for GEMINI-OS.
//!
//! GemFS runs on any [`BlockDevice`] with 512-byte blocks. The crate is
//! `no_std`, does not allocate and is unit-tested on the host with an
//! in-memory block device.
//!
//! On-disk layout (all integers little-endian):
//!
//! | Blocks | Contents |
//! |---|---|
//! | 0 | superblock: magic `GEMIFS01`, version 1, geometry |
//! | 1..16 | inode table: 64 inodes of 128 bytes, 4 per block |
//! | 17 | data block bitmap: bit `i` set means data block `i` is in use |
//! | 18.. | data blocks for files and directories |
//!
//! Inode 0 is the root directory. Each inode has 8 direct block pointers, so a
//! file holds at most 4096 bytes and a directory at most 128 entries. Names
//! are 1..=29 characters from `A-Z a-z 0-9 . _ -`. Permissions use the lower
//! nine mode bits (Unix style, for example `0o644`); the only user is root
//! (uid 0), so the owner bits (`0o700`) are enforced. There is no journal and
//! no cache: every operation reads and writes blocks through the device.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

use core::fmt;

/// Size of one filesystem block in bytes (same as an ATA sector).
pub const BLOCK_SIZE: usize = 512;
/// Superblock magic bytes.
pub const MAGIC: [u8; 8] = *b"GEMIFS01";
/// On-disk format version.
pub const VERSION: u32 = 1;
/// Total number of inodes (0 is the root directory).
pub const INODE_COUNT: usize = 64;
/// Size of one inode in bytes.
pub const INODE_SIZE: usize = 128;
/// Inodes per block.
pub const INODES_PER_BLOCK: usize = 4;
/// First block of the inode table.
pub const INODE_TABLE_START: u32 = 1;
/// Number of blocks used by the inode table.
pub const INODE_TABLE_BLOCKS: u32 = 16;
/// Block that holds the data block bitmap.
pub const BITMAP_START: u32 = 17;
/// Number of blocks used by the bitmap.
pub const BITMAP_BLOCKS: u32 = 1;
/// First data block.
pub const DATA_START: u32 = INODE_TABLE_START + INODE_TABLE_BLOCKS + BITMAP_BLOCKS;
/// Maximum number of blocks: one 512-byte bitmap covers 4096 bits.
pub const MAX_BLOCKS: u32 = 4096;
/// Minimum formatted size in blocks (metadata plus 14 data blocks).
pub const MIN_BLOCKS: u32 = DATA_START + 14;
/// Direct block pointers per inode.
pub const MAX_FILE_BLOCKS: usize = 8;
/// Maximum file size in bytes (8 direct blocks).
pub const MAX_FILE_SIZE: usize = MAX_FILE_BLOCKS * BLOCK_SIZE;
/// Maximum length of a file or directory name.
pub const MAX_NAME: usize = 29;
/// Size of one directory entry in bytes.
pub const DIR_ENTRY_SIZE: usize = 32;
/// Directory entries per block.
pub const ENTRIES_PER_BLOCK: usize = BLOCK_SIZE / DIR_ENTRY_SIZE;
/// Maximum number of entries in one directory.
pub const MAX_DIR_ENTRIES: usize = MAX_FILE_BLOCKS * ENTRIES_PER_BLOCK;
/// Maximum number of path components below the root.
pub const PATH_MAX_DEPTH: usize = 4;
/// Inode number of the root directory.
pub const ROOT_INODE: u16 = 0;
/// Inode kind: regular file.
pub const KIND_FILE: u8 = 1;
/// Inode kind: directory.
pub const KIND_DIR: u8 = 2;
/// Owner read permission bit.
pub const MODE_READ: u16 = 0o400;
/// Owner write permission bit.
pub const MODE_WRITE: u16 = 0o200;
/// Owner execute/traverse permission bit.
pub const MODE_EXEC: u16 = 0o100;
/// Permission bits kept by `chmod` (nine bits: owner, group, other).
pub const MODE_MASK: u16 = 0o777;
/// Mode of a new file.
pub const FILE_MODE_DEFAULT: u16 = 0o644;
/// Mode of a new directory.
pub const DIR_MODE_DEFAULT: u16 = 0o755;

/// Errors returned by GemFS and by block devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsError {
    /// The superblock magic is missing or wrong.
    NotFormatted,
    /// On-disk metadata failed a consistency check.
    Corrupt,
    /// The block device reported an error or is missing.
    IoError,
    /// The device is too small for GemFS.
    TooSmall,
    /// No free data block or inode is available.
    NoSpace,
    /// The path or entry does not exist.
    NotFound,
    /// The entry already exists.
    AlreadyExists,
    /// A path component is not a directory.
    NotADirectory,
    /// The entry is a directory, not a file.
    IsADirectory,
    /// The directory is not empty.
    NotEmpty,
    /// The owner permission bits deny the operation.
    PermissionDenied,
    /// A name or path contains invalid characters or empty parts.
    InvalidName,
    /// A name is longer than [`MAX_NAME`] characters.
    NameTooLong,
    /// The path has more than [`PATH_MAX_DEPTH`] components.
    PathTooDeep,
    /// The data is larger than [`MAX_FILE_SIZE`] bytes.
    FileTooLarge,
    /// The caller buffer is too small for the result.
    BufferTooSmall,
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::NotFormatted => "filesystem not formatted",
            Self::Corrupt => "filesystem corrupted",
            Self::IoError => "I/O error",
            Self::TooSmall => "disk too small",
            Self::NoSpace => "no space left on device",
            Self::NotFound => "not found",
            Self::AlreadyExists => "already exists",
            Self::NotADirectory => "not a directory",
            Self::IsADirectory => "is a directory",
            Self::NotEmpty => "directory not empty",
            Self::PermissionDenied => "permission denied",
            Self::InvalidName => "invalid name or path",
            Self::NameTooLong => "name too long",
            Self::PathTooDeep => "path too deep",
            Self::FileTooLarge => "file too large (max 4096 bytes)",
            Self::BufferTooSmall => "buffer too small",
        };
        f.write_str(message)
    }
}

/// A device made of 512-byte blocks.
pub trait BlockDevice {
    /// Number of 512-byte blocks on the device.
    fn block_count(&mut self) -> u32;
    /// Read block `lba` into `out`.
    fn read_block(&mut self, lba: u32, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError>;
    /// Write `data` to block `lba`.
    fn write_block(&mut self, lba: u32, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError>;
    /// Flush pending writes to the medium. The default does nothing.
    fn flush(&mut self) -> Result<(), FsError> {
        Ok(())
    }
}

/// Validated superblock facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsInfo {
    /// Format version (1).
    pub version: u32,
    /// Total blocks in the filesystem.
    pub block_count: u32,
    /// Blocks available for data and directories.
    pub data_blocks: u32,
    /// Total number of inodes.
    pub inode_count: u32,
}

/// Usage counters of a mounted filesystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsStats {
    /// Data blocks in the filesystem.
    pub data_blocks: u32,
    /// Data blocks currently free.
    pub free_blocks: u32,
    /// Total inodes.
    pub inode_count: u32,
    /// Inodes currently unused.
    pub free_inodes: u32,
}

/// Metadata of one inode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    /// Inode number.
    pub inode: u16,
    /// [`KIND_FILE`] or [`KIND_DIR`].
    pub kind: u8,
    /// Nine permission bits.
    pub mode: u16,
    /// File size in bytes (directory: high-water mark of entry slots).
    pub size: u32,
}

/// One directory entry returned by [`GemFs::list`].
#[derive(Clone, Copy)]
pub struct DirEntry {
    /// Inode number of the entry.
    pub inode: u16,
    /// Kind of the entry ([`KIND_FILE`] or [`KIND_DIR`]).
    pub kind: u8,
    /// Permission bits of the entry.
    pub mode: u16,
    /// Size of the entry in bytes.
    pub size: u32,
    name: [u8; MAX_NAME],
    name_len: u8,
}

impl DirEntry {
    /// Empty placeholder used to initialise caller buffers.
    pub const EMPTY: Self = Self {
        inode: 0,
        kind: 0,
        mode: 0,
        size: 0,
        name: [0; MAX_NAME],
        name_len: 0,
    };

    /// Entry name.
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }
}

/// Format a kind and mode as a 10-character string such as `-rw-r--r--`.
pub fn format_mode(kind: u8, mode: u16) -> [u8; 10] {
    const BITS: [u16; 9] = [
        0o400, 0o200, 0o100, 0o040, 0o020, 0o010, 0o004, 0o002, 0o001,
    ];
    const CHARS: [u8; 9] = *b"rwxrwxrwx";
    let mut out = [b'-'; 10];
    out[0] = if kind == KIND_DIR { b'd' } else { b'-' };
    let mut index = 0;
    while index < BITS.len() {
        if mode & BITS[index] != 0 {
            out[index + 1] = CHARS[index];
        }
        index += 1;
    }
    out
}

#[derive(Clone, Copy)]
struct Inode {
    used: u8,
    kind: u8,
    mode: u16,
    uid: u16,
    links: u16,
    size: u32,
    blocks: [u32; MAX_FILE_BLOCKS],
}

impl Inode {
    const EMPTY: Self = Self {
        used: 0,
        kind: 0,
        mode: 0,
        uid: 0,
        links: 0,
        size: 0,
        blocks: [0; MAX_FILE_BLOCKS],
    };

    fn parse(bytes: &[u8]) -> Self {
        let mut blocks = [0u32; MAX_FILE_BLOCKS];
        let mut index = 0;
        while index < MAX_FILE_BLOCKS {
            blocks[index] = le32(bytes, 12 + index * 4);
            index += 1;
        }
        Self {
            used: bytes[0],
            kind: bytes[1],
            mode: le16(bytes, 2),
            uid: le16(bytes, 4),
            links: le16(bytes, 6),
            size: le32(bytes, 8),
            blocks,
        }
    }

    fn encode(&self, out: &mut [u8]) {
        out[..INODE_SIZE].fill(0);
        out[0] = self.used;
        out[1] = self.kind;
        put16(out, 2, self.mode);
        put16(out, 4, self.uid);
        put16(out, 6, self.links);
        put32(out, 8, self.size);
        let mut index = 0;
        while index < MAX_FILE_BLOCKS {
            put32(out, 12 + index * 4, self.blocks[index]);
            index += 1;
        }
    }
}

fn le16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn le32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn put16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn name_bytes(name: &str) -> Result<&[u8], FsError> {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return Err(FsError::InvalidName);
    }
    if bytes.len() > MAX_NAME {
        return Err(FsError::NameTooLong);
    }
    for &byte in bytes {
        if !(byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'_' || byte == b'-') {
            return Err(FsError::InvalidName);
        }
    }
    Ok(bytes)
}

struct PathIter<'a> {
    rest: &'a str,
}

impl<'a> PathIter<'a> {
    fn next(&mut self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        match self.rest.find('/') {
            Some(index) => {
                let part = &self.rest[..index];
                self.rest = &self.rest[index + 1..];
                Some(part)
            }
            None => {
                let part = self.rest;
                self.rest = "";
                Some(part)
            }
        }
    }
}

/// Split a path into an iterator and the number of components.
///
/// Leading and trailing slashes are ignored; `""` and `"/"` are the root
/// directory (zero components). Empty components such as `a//b` are rejected.
fn split_path(path: &str) -> Result<(PathIter<'_>, usize), FsError> {
    let core = path.trim_matches('/');
    if core.is_empty() {
        return Ok((PathIter { rest: "" }, 0));
    }
    let mut count = 0usize;
    for component in core.split('/') {
        if component.is_empty() {
            return Err(FsError::InvalidName);
        }
        count += 1;
    }
    if count > PATH_MAX_DEPTH {
        return Err(FsError::PathTooDeep);
    }
    Ok((PathIter { rest: core }, count))
}

/// GemFS filesystem handle over a block device.
pub struct GemFs<D: BlockDevice> {
    device: D,
}

impl<D: BlockDevice> GemFs<D> {
    /// Wrap a block device.
    pub const fn new(device: D) -> Self {
        Self { device }
    }

    /// Borrow the underlying device.
    pub fn device(&self) -> &D {
        &self.device
    }

    /// Return the underlying device.
    pub fn into_device(self) -> D {
        self.device
    }

    fn read_block(&mut self, lba: u32) -> Result<[u8; BLOCK_SIZE], FsError> {
        let mut block = [0u8; BLOCK_SIZE];
        self.device.read_block(lba, &mut block)?;
        Ok(block)
    }

    fn write_block(&mut self, lba: u32, block: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        self.device.write_block(lba, block)
    }

    /// Create a fresh GemFS on the device, overwriting existing metadata.
    ///
    /// The usable size is the device block count capped to [`MAX_BLOCKS`].
    pub fn format(&mut self) -> Result<FsInfo, FsError> {
        let total = self.device.block_count().min(MAX_BLOCKS);
        if total < MIN_BLOCKS {
            return Err(FsError::TooSmall);
        }
        let zero = [0u8; BLOCK_SIZE];
        for lba in INODE_TABLE_START..(DATA_START) {
            self.write_block(lba, &zero)?;
        }
        let root = Inode {
            used: 1,
            kind: KIND_DIR,
            mode: DIR_MODE_DEFAULT,
            uid: 0,
            links: 1,
            size: 0,
            blocks: [0; MAX_FILE_BLOCKS],
        };
        self.write_inode(ROOT_INODE, &root)?;
        let mut sb = [0u8; BLOCK_SIZE];
        sb[..8].copy_from_slice(&MAGIC);
        put32(&mut sb, 8, VERSION);
        put32(&mut sb, 12, BLOCK_SIZE as u32);
        put32(&mut sb, 16, total);
        put32(&mut sb, 20, INODE_COUNT as u32);
        put32(&mut sb, 24, INODE_TABLE_START);
        put32(&mut sb, 28, INODE_TABLE_BLOCKS);
        put32(&mut sb, 32, BITMAP_START);
        put32(&mut sb, 36, BITMAP_BLOCKS);
        put32(&mut sb, 40, DATA_START);
        put32(&mut sb, 44, total - DATA_START);
        put32(&mut sb, 48, MAX_FILE_BLOCKS as u32);
        // The superblock is written last: an interrupted format stays unmounted.
        self.write_block(0, &sb)?;
        self.device.flush()?;
        Ok(FsInfo {
            version: VERSION,
            block_count: total,
            data_blocks: total - DATA_START,
            inode_count: INODE_COUNT as u32,
        })
    }

    /// Read and validate the superblock.
    pub fn info(&mut self) -> Result<FsInfo, FsError> {
        let sb = self.read_block(0)?;
        if sb[..8] != MAGIC[..] {
            return Err(FsError::NotFormatted);
        }
        let version = le32(&sb, 8);
        let block_size = le32(&sb, 12);
        let block_count = le32(&sb, 16);
        let inode_count = le32(&sb, 20);
        let device_blocks = self.device.block_count();
        let geometry_ok = version == VERSION
            && block_size == BLOCK_SIZE as u32
            && inode_count == INODE_COUNT as u32
            && le32(&sb, 24) == INODE_TABLE_START
            && le32(&sb, 28) == INODE_TABLE_BLOCKS
            && le32(&sb, 32) == BITMAP_START
            && le32(&sb, 36) == BITMAP_BLOCKS
            && le32(&sb, 40) == DATA_START
            && le32(&sb, 48) == MAX_FILE_BLOCKS as u32
            && (MIN_BLOCKS..=MAX_BLOCKS).contains(&block_count)
            && block_count <= device_blocks
            && le32(&sb, 44) == block_count - DATA_START;
        if !geometry_ok {
            return Err(FsError::Corrupt);
        }
        Ok(FsInfo {
            version,
            block_count,
            data_blocks: block_count - DATA_START,
            inode_count,
        })
    }

    fn read_inode(&mut self, inode: u16) -> Result<Inode, FsError> {
        let index = inode as usize;
        if index >= INODE_COUNT {
            return Err(FsError::Corrupt);
        }
        let block_lba = INODE_TABLE_START + (index / INODES_PER_BLOCK) as u32;
        let block = self.read_block(block_lba)?;
        let offset = (index % INODES_PER_BLOCK) * INODE_SIZE;
        Ok(Inode::parse(&block[offset..offset + INODE_SIZE]))
    }

    fn write_inode(&mut self, inode: u16, value: &Inode) -> Result<(), FsError> {
        let index = inode as usize;
        if index >= INODE_COUNT {
            return Err(FsError::Corrupt);
        }
        let block_lba = INODE_TABLE_START + (index / INODES_PER_BLOCK) as u32;
        let mut block = self.read_block(block_lba)?;
        let offset = (index % INODES_PER_BLOCK) * INODE_SIZE;
        value.encode(&mut block[offset..offset + INODE_SIZE]);
        self.write_block(block_lba, &block)
    }

    fn alloc_inode(&mut self) -> Result<u16, FsError> {
        for index in (ROOT_INODE as usize + 1)..INODE_COUNT {
            let inode = self.read_inode(index as u16)?;
            if inode.used == 0 {
                return Ok(index as u16);
            }
        }
        Err(FsError::NoSpace)
    }

    fn data_blocks(&mut self) -> Result<u32, FsError> {
        Ok(self.info()?.data_blocks)
    }

    fn alloc_block(&mut self) -> Result<u32, FsError> {
        let data_blocks = self.data_blocks()?;
        let mut bitmap = self.read_block(BITMAP_START)?;
        let mut bit = 0u32;
        while bit < data_blocks {
            let byte = (bit / 8) as usize;
            let mask = 1u8 << (bit % 8);
            if bitmap[byte] & mask == 0 {
                bitmap[byte] |= mask;
                self.write_block(BITMAP_START, &bitmap)?;
                return Ok(DATA_START + bit);
            }
            bit += 1;
        }
        Err(FsError::NoSpace)
    }

    fn free_block(&mut self, lba: u32) -> Result<(), FsError> {
        let data_blocks = self.data_blocks()?;
        if lba < DATA_START || lba >= DATA_START + data_blocks {
            return Err(FsError::Corrupt);
        }
        let bit = lba - DATA_START;
        let mut bitmap = self.read_block(BITMAP_START)?;
        let byte = (bit / 8) as usize;
        let mask = 1u8 << (bit % 8);
        bitmap[byte] &= !mask;
        self.write_block(BITMAP_START, &bitmap)
    }

    fn check_perm(inode: &Inode, bits: u16) -> Result<(), FsError> {
        if inode.used == 0 {
            return Err(FsError::Corrupt);
        }
        if inode.mode & bits != bits {
            return Err(FsError::PermissionDenied);
        }
        Ok(())
    }

    /// Resolve a full path to an inode number.
    ///
    /// Every intermediate directory needs the execute bit. Root (`""` or
    /// `"/"`) resolves to [`ROOT_INODE`].
    fn resolve(&mut self, path: &str) -> Result<u16, FsError> {
        let (mut iter, count) = split_path(path)?;
        let mut current = ROOT_INODE;
        for _ in 0..count {
            let component = iter.next().ok_or(FsError::InvalidName)?;
            let dir = self.read_inode(current)?;
            if dir.used == 0 {
                return Err(FsError::Corrupt);
            }
            if dir.kind != KIND_DIR {
                return Err(FsError::NotADirectory);
            }
            if dir.mode & MODE_EXEC == 0 {
                return Err(FsError::PermissionDenied);
            }
            match self.dir_lookup(current, component)? {
                Some(next) => current = next,
                None => return Err(FsError::NotFound),
            }
        }
        Ok(current)
    }

    /// Resolve the parent directory of a path and return `(parent, name)`.
    fn resolve_parent<'a>(&mut self, path: &'a str) -> Result<(u16, &'a str), FsError> {
        let (mut iter, count) = split_path(path)?;
        if count == 0 {
            return Err(FsError::IsADirectory);
        }
        let mut current = ROOT_INODE;
        for index in 0..count {
            let component = iter.next().ok_or(FsError::InvalidName)?;
            let dir = self.read_inode(current)?;
            if dir.used == 0 {
                return Err(FsError::Corrupt);
            }
            if dir.kind != KIND_DIR {
                return Err(FsError::NotADirectory);
            }
            if index + 1 == count {
                name_bytes(component)?;
                return Ok((current, component));
            }
            if dir.mode & MODE_EXEC == 0 {
                return Err(FsError::PermissionDenied);
            }
            match self.dir_lookup(current, component)? {
                Some(next) => current = next,
                None => return Err(FsError::NotFound),
            }
        }
        Err(FsError::InvalidName)
    }

    fn dir_check(&self, dir: &Inode) -> Result<(), FsError> {
        if dir.used == 0 {
            return Err(FsError::Corrupt);
        }
        if dir.kind != KIND_DIR {
            return Err(FsError::NotADirectory);
        }
        if dir.size as usize % DIR_ENTRY_SIZE != 0 {
            return Err(FsError::Corrupt);
        }
        Ok(())
    }

    fn dir_lookup(&mut self, dir_ino: u16, name: &str) -> Result<Option<u16>, FsError> {
        let dir = self.read_inode(dir_ino)?;
        self.dir_check(&dir)?;
        let wanted = name_bytes(name)?;
        let slots = dir.size as usize / DIR_ENTRY_SIZE;
        let mut block_index = 0usize;
        while block_index < MAX_FILE_BLOCKS {
            let lba = dir.blocks[block_index];
            if lba != 0 {
                let data = self.read_block(lba)?;
                let mut slot = 0usize;
                while slot < ENTRIES_PER_BLOCK {
                    let index = block_index * ENTRIES_PER_BLOCK + slot;
                    if index >= slots {
                        break;
                    }
                    let offset = slot * DIR_ENTRY_SIZE;
                    let inode = le16(&data, offset);
                    if inode != 0 {
                        let len = data[offset + 2] as usize;
                        if len == 0 || len > MAX_NAME {
                            return Err(FsError::Corrupt);
                        }
                        if (inode as usize) >= INODE_COUNT {
                            return Err(FsError::Corrupt);
                        }
                        if &data[offset + 3..offset + 3 + len] == wanted {
                            return Ok(Some(inode));
                        }
                    }
                    slot += 1;
                }
            }
            block_index += 1;
        }
        Ok(None)
    }

    fn dir_add_entry(&mut self, dir_ino: u16, name: &str, child: u16) -> Result<(), FsError> {
        let mut dir = self.read_inode(dir_ino)?;
        self.dir_check(&dir)?;
        let entry_name = name_bytes(name)?;
        let slots = dir.size as usize / DIR_ENTRY_SIZE;
        // Reuse the first tombstone (inode 0).
        let mut block_index = 0usize;
        while block_index < MAX_FILE_BLOCKS {
            let lba = dir.blocks[block_index];
            if lba != 0 {
                let mut data = self.read_block(lba)?;
                let mut slot = 0usize;
                while slot < ENTRIES_PER_BLOCK {
                    let index = block_index * ENTRIES_PER_BLOCK + slot;
                    if index >= slots {
                        break;
                    }
                    let offset = slot * DIR_ENTRY_SIZE;
                    if le16(&data, offset) == 0 {
                        write_dir_entry(&mut data, offset, child, entry_name);
                        self.write_block(lba, &data)?;
                        return Ok(());
                    }
                    slot += 1;
                }
            }
            block_index += 1;
        }
        if slots >= MAX_DIR_ENTRIES {
            return Err(FsError::NoSpace);
        }
        let block_index = slots / ENTRIES_PER_BLOCK;
        let slot = slots % ENTRIES_PER_BLOCK;
        if dir.blocks[block_index] == 0 {
            let lba = self.alloc_block()?;
            self.write_block(lba, &[0u8; BLOCK_SIZE])?;
            dir.blocks[block_index] = lba;
        }
        let lba = dir.blocks[block_index];
        let mut data = self.read_block(lba)?;
        write_dir_entry(&mut data, slot * DIR_ENTRY_SIZE, child, entry_name);
        self.write_block(lba, &data)?;
        dir.size += DIR_ENTRY_SIZE as u32;
        self.write_inode(dir_ino, &dir)
    }

    fn dir_remove_entry(&mut self, dir_ino: u16, name: &str) -> Result<(), FsError> {
        let dir = self.read_inode(dir_ino)?;
        self.dir_check(&dir)?;
        let wanted = name_bytes(name)?;
        let slots = dir.size as usize / DIR_ENTRY_SIZE;
        let mut block_index = 0usize;
        while block_index < MAX_FILE_BLOCKS {
            let lba = dir.blocks[block_index];
            if lba != 0 {
                let mut data = self.read_block(lba)?;
                let mut slot = 0usize;
                while slot < ENTRIES_PER_BLOCK {
                    let index = block_index * ENTRIES_PER_BLOCK + slot;
                    if index >= slots {
                        break;
                    }
                    let offset = slot * DIR_ENTRY_SIZE;
                    let inode = le16(&data, offset);
                    if inode != 0 {
                        let len = data[offset + 2] as usize;
                        if len == 0 || len > MAX_NAME {
                            return Err(FsError::Corrupt);
                        }
                        if &data[offset + 3..offset + 3 + len] == wanted {
                            put16(&mut data, offset, 0);
                            data[offset + 2] = 0;
                            data[offset + 3..offset + 3 + MAX_NAME].fill(0);
                            self.write_block(lba, &data)?;
                            return Ok(());
                        }
                    }
                    slot += 1;
                }
            }
            block_index += 1;
        }
        Err(FsError::NotFound)
    }

    fn dir_is_empty(&mut self, dir: &Inode) -> Result<bool, FsError> {
        let slots = dir.size as usize / DIR_ENTRY_SIZE;
        let mut block_index = 0usize;
        while block_index < MAX_FILE_BLOCKS {
            let lba = dir.blocks[block_index];
            if lba != 0 {
                let data = self.read_block(lba)?;
                let mut slot = 0usize;
                while slot < ENTRIES_PER_BLOCK {
                    let index = block_index * ENTRIES_PER_BLOCK + slot;
                    if index >= slots {
                        break;
                    }
                    if le16(&data, slot * DIR_ENTRY_SIZE) != 0 {
                        return Ok(false);
                    }
                    slot += 1;
                }
            }
            block_index += 1;
        }
        Ok(true)
    }

    /// Allocate and fill data blocks for `inode`; frees partial blocks on error.
    fn fill_content(&mut self, inode: &mut Inode, data: &[u8]) -> Result<(), FsError> {
        inode.blocks = [0; MAX_FILE_BLOCKS];
        inode.size = 0;
        let mut result = Ok(());
        let mut index = 0usize;
        let mut offset = 0usize;
        while offset < data.len() {
            let end = (offset + BLOCK_SIZE).min(data.len());
            match self.alloc_block() {
                Ok(lba) => {
                    let mut block = [0u8; BLOCK_SIZE];
                    block[..end - offset].copy_from_slice(&data[offset..end]);
                    if let Err(err) = self.write_block(lba, &block) {
                        let _ = self.free_block(lba);
                        result = Err(err);
                        break;
                    }
                    inode.blocks[index] = lba;
                    inode.size += (end - offset) as u32;
                    index += 1;
                    offset = end;
                }
                Err(err) => {
                    result = Err(err);
                    break;
                }
            }
        }
        if result.is_err() {
            for &lba in inode.blocks.iter() {
                if lba != 0 {
                    let _ = self.free_block(lba);
                }
            }
            inode.blocks = [0; MAX_FILE_BLOCKS];
            inode.size = 0;
        }
        result
    }

    fn free_inode_blocks(&mut self, inode: &Inode) -> Result<(), FsError> {
        for &lba in inode.blocks.iter() {
            if lba != 0 {
                self.free_block(lba)?;
            }
        }
        Ok(())
    }

    /// Metadata of the entry at `path`.
    pub fn stat(&mut self, path: &str) -> Result<Stat, FsError> {
        self.info()?;
        let inode = self.resolve(path)?;
        let data = self.read_inode(inode)?;
        if data.used == 0 {
            return Err(FsError::Corrupt);
        }
        Ok(Stat {
            inode,
            kind: data.kind,
            mode: data.mode,
            size: data.size,
        })
    }

    /// Filesystem usage counters.
    pub fn stats(&mut self) -> Result<FsStats, FsError> {
        let info = self.info()?;
        let bitmap = self.read_block(BITMAP_START)?;
        let mut free_blocks = 0u32;
        let mut bit = 0u32;
        while bit < info.data_blocks {
            let byte = (bit / 8) as usize;
            let mask = 1u8 << (bit % 8);
            if bitmap[byte] & mask == 0 {
                free_blocks += 1;
            }
            bit += 1;
        }
        let mut free_inodes = 0u32;
        let mut block_lba = INODE_TABLE_START;
        while block_lba < INODE_TABLE_START + INODE_TABLE_BLOCKS {
            let block = self.read_block(block_lba)?;
            let mut slot = 0usize;
            while slot < INODES_PER_BLOCK {
                let offset = slot * INODE_SIZE;
                if block[offset] == 0 {
                    free_inodes += 1;
                }
                slot += 1;
            }
            block_lba += 1;
        }
        Ok(FsStats {
            data_blocks: info.data_blocks,
            free_blocks,
            inode_count: info.inode_count,
            free_inodes,
        })
    }

    /// List a directory. Returns the number of entries copied into `out`.
    pub fn list(&mut self, path: &str, out: &mut [DirEntry]) -> Result<usize, FsError> {
        let info = self.info()?;
        let inode = self.resolve(path)?;
        let dir = self.read_inode(inode)?;
        self.dir_check(&dir)?;
        Self::check_perm(&dir, MODE_READ)?;
        let slots = dir.size as usize / DIR_ENTRY_SIZE;
        let mut count = 0usize;
        let mut block_index = 0usize;
        while block_index < MAX_FILE_BLOCKS {
            let lba = dir.blocks[block_index];
            if lba != 0 {
                if lba < DATA_START || lba >= DATA_START + info.data_blocks {
                    return Err(FsError::Corrupt);
                }
                let data = self.read_block(lba)?;
                let mut slot = 0usize;
                while slot < ENTRIES_PER_BLOCK {
                    let index = block_index * ENTRIES_PER_BLOCK + slot;
                    if index >= slots {
                        break;
                    }
                    let offset = slot * DIR_ENTRY_SIZE;
                    let child_ino = le16(&data, offset);
                    if child_ino != 0 {
                        if (child_ino as usize) >= INODE_COUNT {
                            return Err(FsError::Corrupt);
                        }
                        let child = self.read_inode(child_ino)?;
                        if child.used == 0 {
                            return Err(FsError::Corrupt);
                        }
                        let len = data[offset + 2] as usize;
                        if len == 0 || len > MAX_NAME {
                            return Err(FsError::Corrupt);
                        }
                        if count >= out.len() {
                            return Err(FsError::BufferTooSmall);
                        }
                        let mut name = [0u8; MAX_NAME];
                        name[..len].copy_from_slice(&data[offset + 3..offset + 3 + len]);
                        out[count] = DirEntry {
                            inode: child_ino,
                            kind: child.kind,
                            mode: child.mode,
                            size: child.size,
                            name,
                            name_len: len as u8,
                        };
                        count += 1;
                    }
                    slot += 1;
                }
            }
            block_index += 1;
        }
        Ok(count)
    }

    /// Read a file into `out`. Returns the number of bytes read.
    pub fn read_file(&mut self, path: &str, out: &mut [u8]) -> Result<usize, FsError> {
        let info = self.info()?;
        let inode = self.resolve(path)?;
        let file = self.read_inode(inode)?;
        if file.used == 0 {
            return Err(FsError::Corrupt);
        }
        if file.kind != KIND_FILE {
            return Err(FsError::IsADirectory);
        }
        Self::check_perm(&file, MODE_READ)?;
        let size = file.size as usize;
        if size > MAX_FILE_SIZE {
            return Err(FsError::Corrupt);
        }
        if out.len() < size {
            return Err(FsError::BufferTooSmall);
        }
        let mut copied = 0usize;
        for &lba in file.blocks.iter() {
            if copied >= size {
                break;
            }
            if lba == 0 {
                return Err(FsError::Corrupt);
            }
            if lba < DATA_START || lba >= DATA_START + info.data_blocks {
                return Err(FsError::Corrupt);
            }
            let chunk = (size - copied).min(BLOCK_SIZE);
            let data = self.read_block(lba)?;
            out[copied..copied + chunk].copy_from_slice(&data[..chunk]);
            copied += chunk;
        }
        if copied != size {
            return Err(FsError::Corrupt);
        }
        Ok(size)
    }

    /// Create a file or replace the content of an existing file.
    ///
    /// New files get mode [`FILE_MODE_DEFAULT`]; overwriting keeps the mode.
    /// The caller needs write permission on the existing file or write and
    /// execute permission on the parent directory for a new file.
    pub fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), FsError> {
        if data.len() > MAX_FILE_SIZE {
            return Err(FsError::FileTooLarge);
        }
        self.info()?;
        let (parent_ino, name) = self.resolve_parent(path)?;
        let parent = self.read_inode(parent_ino)?;
        self.dir_check(&parent)?;
        match self.dir_lookup(parent_ino, name)? {
            Some(inode_no) => {
                let mut inode = self.read_inode(inode_no)?;
                if inode.used == 0 {
                    return Err(FsError::Corrupt);
                }
                if inode.kind != KIND_FILE {
                    return Err(FsError::IsADirectory);
                }
                Self::check_perm(&parent, MODE_EXEC)?;
                Self::check_perm(&inode, MODE_WRITE)?;
                self.free_inode_blocks(&inode)?;
                let result = self.fill_content(&mut inode, data);
                if result.is_err() {
                    inode.blocks = [0; MAX_FILE_BLOCKS];
                    inode.size = 0;
                }
                self.write_inode(inode_no, &inode)?;
                result?;
            }
            None => {
                Self::check_perm(&parent, MODE_WRITE | MODE_EXEC)?;
                let inode_no = self.alloc_inode()?;
                let mut inode = Inode {
                    used: 1,
                    kind: KIND_FILE,
                    mode: FILE_MODE_DEFAULT,
                    uid: 0,
                    links: 1,
                    size: 0,
                    blocks: [0; MAX_FILE_BLOCKS],
                };
                if let Err(err) = self.fill_content(&mut inode, data) {
                    let _ = self.write_inode(inode_no, &Inode::EMPTY);
                    return Err(err);
                }
                self.write_inode(inode_no, &inode)?;
                if let Err(err) = self.dir_add_entry(parent_ino, name, inode_no) {
                    let _ = self.free_inode_blocks(&inode);
                    let _ = self.write_inode(inode_no, &Inode::EMPTY);
                    return Err(err);
                }
            }
        }
        self.device.flush()
    }

    /// Create a directory with `mode` (masked to [`MODE_MASK`]).
    pub fn make_dir(&mut self, path: &str, mode: u16) -> Result<(), FsError> {
        self.info()?;
        let (parent_ino, name) = self.resolve_parent(path)?;
        let parent = self.read_inode(parent_ino)?;
        self.dir_check(&parent)?;
        Self::check_perm(&parent, MODE_WRITE | MODE_EXEC)?;
        if self.dir_lookup(parent_ino, name)?.is_some() {
            return Err(FsError::AlreadyExists);
        }
        let inode_no = self.alloc_inode()?;
        let dir = Inode {
            used: 1,
            kind: KIND_DIR,
            mode: mode & MODE_MASK,
            uid: 0,
            links: 1,
            size: 0,
            blocks: [0; MAX_FILE_BLOCKS],
        };
        self.write_inode(inode_no, &dir)?;
        if let Err(err) = self.dir_add_entry(parent_ino, name, inode_no) {
            let _ = self.write_inode(inode_no, &Inode::EMPTY);
            return Err(err);
        }
        self.device.flush()
    }

    /// Remove a file.
    pub fn remove_file(&mut self, path: &str) -> Result<(), FsError> {
        self.info()?;
        let (parent_ino, name) = self.resolve_parent(path)?;
        let parent = self.read_inode(parent_ino)?;
        self.dir_check(&parent)?;
        Self::check_perm(&parent, MODE_WRITE | MODE_EXEC)?;
        let inode_no = self
            .dir_lookup(parent_ino, name)?
            .ok_or(FsError::NotFound)?;
        let inode = self.read_inode(inode_no)?;
        if inode.used == 0 {
            return Err(FsError::Corrupt);
        }
        if inode.kind == KIND_DIR {
            return Err(FsError::IsADirectory);
        }
        if inode.kind != KIND_FILE {
            return Err(FsError::Corrupt);
        }
        self.free_inode_blocks(&inode)?;
        self.write_inode(inode_no, &Inode::EMPTY)?;
        self.dir_remove_entry(parent_ino, name)?;
        self.device.flush()
    }

    /// Remove an empty directory.
    pub fn remove_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.info()?;
        let (parent_ino, name) = self.resolve_parent(path)?;
        let parent = self.read_inode(parent_ino)?;
        self.dir_check(&parent)?;
        Self::check_perm(&parent, MODE_WRITE | MODE_EXEC)?;
        let inode_no = self
            .dir_lookup(parent_ino, name)?
            .ok_or(FsError::NotFound)?;
        let dir = self.read_inode(inode_no)?;
        self.dir_check(&dir)?;
        if !self.dir_is_empty(&dir)? {
            return Err(FsError::NotEmpty);
        }
        let info = self.info()?;
        for &lba in dir.blocks.iter() {
            if lba != 0 {
                if lba < DATA_START || lba >= DATA_START + info.data_blocks {
                    return Err(FsError::Corrupt);
                }
                self.free_block(lba)?;
            }
        }
        self.write_inode(inode_no, &Inode::EMPTY)?;
        self.dir_remove_entry(parent_ino, name)?;
        self.device.flush()
    }

    /// Change the nine permission bits of an entry (root owns everything).
    pub fn chmod(&mut self, path: &str, mode: u16) -> Result<(), FsError> {
        self.info()?;
        let inode_no = self.resolve(path)?;
        let mut inode = self.read_inode(inode_no)?;
        if inode.used == 0 {
            return Err(FsError::NotFound);
        }
        inode.mode = mode & MODE_MASK;
        self.write_inode(inode_no, &inode)?;
        self.device.flush()
    }
}

fn write_dir_entry(block: &mut [u8; BLOCK_SIZE], offset: usize, inode: u16, name: &[u8]) {
    put16(block, offset, inode);
    block[offset + 2] = name.len() as u8;
    block[offset + 3..offset + 3 + MAX_NAME].fill(0);
    block[offset + 3..offset + 3 + name.len()].copy_from_slice(name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;
    use std::string::String;
    use std::vec;
    use std::vec::Vec;

    struct MemDisk {
        blocks: Vec<[u8; BLOCK_SIZE]>,
    }

    impl MemDisk {
        fn new(count: usize) -> Self {
            Self {
                blocks: vec![[0u8; BLOCK_SIZE]; count],
            }
        }
    }

    impl BlockDevice for MemDisk {
        fn block_count(&mut self) -> u32 {
            self.blocks.len() as u32
        }

        fn read_block(&mut self, lba: u32, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
            let block = self.blocks.get(lba as usize).ok_or(FsError::IoError)?;
            *out = *block;
            Ok(())
        }

        fn write_block(&mut self, lba: u32, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
            let block = self.blocks.get_mut(lba as usize).ok_or(FsError::IoError)?;
            *block = *data;
            Ok(())
        }
    }

    fn formatted(blocks: usize) -> GemFs<MemDisk> {
        let mut fs = GemFs::new(MemDisk::new(blocks));
        fs.format().expect("format");
        fs
    }

    fn expect_names(fs: &mut GemFs<MemDisk>, path: &str, expected: &[&str]) {
        let mut entries = [DirEntry::EMPTY; MAX_DIR_ENTRIES];
        let count = fs.list(path, &mut entries).expect("list");
        let got: Vec<&str> = entries[..count].iter().map(DirEntry::name).collect();
        assert_eq!(got, expected, "entries of {path}");
    }

    #[test]
    fn format_and_info() {
        let mut fs = GemFs::new(MemDisk::new(256));
        assert_eq!(fs.info(), Err(FsError::NotFormatted));
        let info = fs.format().expect("format");
        assert_eq!(
            info,
            FsInfo {
                version: VERSION,
                block_count: 256,
                data_blocks: 256 - DATA_START,
                inode_count: INODE_COUNT as u32,
            }
        );
        assert_eq!(fs.info(), Ok(info));
        let root = fs.stat("/").expect("stat root");
        assert_eq!(root.inode, ROOT_INODE);
        assert_eq!(root.kind, KIND_DIR);
        assert_eq!(root.mode, DIR_MODE_DEFAULT);
        assert_eq!(root.size, 0);
        let stats = fs.stats().expect("stats");
        assert_eq!(stats.free_blocks, info.data_blocks);
        assert_eq!(stats.free_inodes, (INODE_COUNT - 1) as u32);
    }

    #[test]
    fn format_checks_minimum_and_caps_large_devices() {
        let mut small = GemFs::new(MemDisk::new((MIN_BLOCKS - 1) as usize));
        assert_eq!(small.format(), Err(FsError::TooSmall));
        let mut edge = GemFs::new(MemDisk::new(MIN_BLOCKS as usize));
        assert_eq!(edge.format().expect("format").block_count, MIN_BLOCKS);
        let mut large = GemFs::new(MemDisk::new(5000));
        let info = large.format().expect("format");
        assert_eq!(info.block_count, MAX_BLOCKS);
        assert_eq!(info.data_blocks, MAX_BLOCKS - DATA_START);
    }

    #[test]
    fn writes_reads_and_lists_a_file() {
        let mut fs = formatted(128);
        fs.write_file("/note.txt", b"hello gemini-os")
            .expect("write");
        let stat = fs.stat("note.txt").expect("stat");
        assert_eq!(stat.kind, KIND_FILE);
        assert_eq!(stat.mode, FILE_MODE_DEFAULT);
        assert_eq!(stat.size, 15);
        let mut buf = [0u8; MAX_FILE_SIZE];
        let read = fs.read_file("note.txt", &mut buf).expect("read");
        assert_eq!(read, 15);
        assert_eq!(&buf[..read], b"hello gemini-os");
        expect_names(&mut fs, "/", &["note.txt"]);
        let mut tiny = [0u8; 4];
        assert_eq!(
            fs.read_file("note.txt", &mut tiny),
            Err(FsError::BufferTooSmall)
        );
    }

    #[test]
    fn overwrite_replaces_content_and_frees_blocks() {
        let mut fs = formatted(128);
        let free0 = fs.stats().expect("stats").free_blocks;
        fs.write_file("big.bin", &[0xAB; 1024]).expect("write");
        // One block for the root directory entry plus two file blocks.
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 3);
        fs.write_file("big.bin", b"x").expect("overwrite");
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 2);
        let mut buf = [0u8; 16];
        let read = fs.read_file("big.bin", &mut buf).expect("read");
        assert_eq!(&buf[..read], b"x");
        fs.write_file("big.bin", b"").expect("empty");
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 1);
        assert_eq!(fs.stat("big.bin").expect("stat").size, 0);
        expect_names(&mut fs, "/", &["big.bin"]);
    }

    #[test]
    fn enforces_file_size_and_free_space_without_leaks() {
        let mut fs = formatted(32);
        assert_eq!(
            fs.write_file("too.big", &[1u8; MAX_FILE_SIZE + 1]),
            Err(FsError::FileTooLarge)
        );
        let data = [0x5A; MAX_FILE_SIZE];
        fs.write_file("first", &data).expect("first");
        let stats = fs.stats().expect("stats");
        let data_blocks = stats.data_blocks;
        // Root directory block plus the 8 file blocks.
        assert_eq!(stats.free_blocks, data_blocks - 9);
        assert_eq!(fs.write_file("second", &data), Err(FsError::NoSpace));
        let after = fs.stats().expect("stats");
        assert_eq!(after.free_blocks, stats.free_blocks, "no leaked blocks");
        assert_eq!(after.free_inodes, stats.free_inodes, "no leaked inode");
        assert_eq!(fs.stat("second"), Err(FsError::NotFound));
        let mut buf = [0u8; MAX_FILE_SIZE];
        assert_eq!(fs.read_file("first", &mut buf), Ok(MAX_FILE_SIZE));
        assert!(buf.iter().all(|&byte| byte == 0x5A));
    }

    #[test]
    fn supports_directories_and_nested_paths() {
        let mut fs = formatted(128);
        fs.make_dir("/docs", DIR_MODE_DEFAULT).expect("mkdir docs");
        fs.make_dir("docs/guides", 0o750).expect("mkdir guides");
        fs.write_file("/docs/guides/note.txt", b"nested")
            .expect("write nested");
        assert_eq!(fs.stat("docs").expect("stat docs").kind, KIND_DIR);
        assert_eq!(fs.stat("/docs/guides").expect("stat guides").mode, 0o750);
        let mut buf = [0u8; 32];
        let read = fs
            .read_file("docs/guides/note.txt", &mut buf)
            .expect("read");
        assert_eq!(&buf[..read], b"nested");
        expect_names(&mut fs, "/", &["docs"]);
        expect_names(&mut fs, "/docs/", &["guides"]);
        expect_names(&mut fs, "docs/guides", &["note.txt"]);
        assert_eq!(
            fs.list("docs/guides/note.txt", &mut [DirEntry::EMPTY; 4]),
            Err(FsError::NotADirectory)
        );
        assert_eq!(fs.read_file("docs", &mut buf), Err(FsError::IsADirectory));
    }

    #[test]
    fn rejects_invalid_names_paths_and_operations_on_root() {
        let mut fs = formatted(128);
        fs.write_file("a", b"1").expect("write a");
        assert_eq!(fs.write_file("", b"x"), Err(FsError::IsADirectory));
        assert_eq!(fs.write_file("/", b"x"), Err(FsError::IsADirectory));
        assert_eq!(fs.make_dir("a", 0o755), Err(FsError::AlreadyExists));
        assert_eq!(fs.make_dir("a/sub", 0o755), Err(FsError::NotADirectory));
        assert_eq!(fs.write_file("a/b", b"x"), Err(FsError::NotADirectory));
        assert_eq!(fs.write_file("a b", b"x"), Err(FsError::InvalidName));
        assert_eq!(fs.write_file("a//b", b"x"), Err(FsError::InvalidName));
        assert_eq!(
            fs.write_file("a/", b"x"),
            Ok(()),
            "trailing slash names 'a'"
        );
        let too_long = "x".repeat(MAX_NAME + 1);
        assert_eq!(fs.write_file(&too_long, b"x"), Err(FsError::NameTooLong));
        let exact = "n".repeat(MAX_NAME);
        fs.write_file(&exact, b"ok").expect("max length name");
        assert_eq!(fs.stat(&exact).expect("stat").size, 2);
        assert_eq!(
            fs.make_dir("d1/d2/d3/d4/d5", 0o755),
            Err(FsError::PathTooDeep)
        );
        assert_eq!(
            fs.read_file("missing", &mut [0u8; 8]),
            Err(FsError::NotFound)
        );
        assert_eq!(
            fs.list("missing", &mut [DirEntry::EMPTY; 4]),
            Err(FsError::NotFound)
        );
    }

    #[test]
    fn removes_files_and_empty_directories() {
        let mut fs = formatted(128);
        let free0 = fs.stats().expect("stats").free_blocks;
        fs.make_dir("docs", 0o755).expect("mkdir");
        fs.write_file("docs/a.txt", &[7u8; 1024]).expect("write");
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 4);
        assert_eq!(fs.remove_dir("docs"), Err(FsError::NotEmpty));
        assert_eq!(fs.remove_file("docs"), Err(FsError::IsADirectory));
        assert_eq!(fs.remove_dir("docs/a.txt"), Err(FsError::NotADirectory));
        assert_eq!(fs.remove_file("docs/a.txt"), Ok(()));
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 2);
        assert_eq!(
            fs.read_file("docs/a.txt", &mut [0u8; 8]),
            Err(FsError::NotFound)
        );
        assert_eq!(fs.remove_file("docs/a.txt"), Err(FsError::NotFound));
        fs.remove_dir("docs").expect("rmdir");
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 1);
        expect_names(&mut fs, "/", &[]);
        assert_eq!(fs.remove_dir("/"), Err(FsError::IsADirectory));
        assert_eq!(fs.remove_file("/"), Err(FsError::IsADirectory));
    }

    #[test]
    fn file_permissions_are_enforced_and_survive_overwrite() {
        let mut fs = formatted(128);
        fs.write_file("secret.txt", b"top secret").expect("write");
        assert_eq!(fs.stat("secret.txt").expect("stat").mode, 0o644);
        fs.chmod("secret.txt", 0o400).expect("chmod 400");
        assert_eq!(
            fs.write_file("secret.txt", b"changed"),
            Err(FsError::PermissionDenied)
        );
        let mut buf = [0u8; 32];
        let read = fs.read_file("secret.txt", &mut buf).expect("read");
        assert_eq!(&buf[..read], b"top secret");
        fs.chmod("secret.txt", 0).expect("chmod 000");
        assert_eq!(
            fs.read_file("secret.txt", &mut buf),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(fs.stat("secret.txt").expect("stat").kind, KIND_FILE);
        fs.chmod("secret.txt", 0o600).expect("chmod 600");
        fs.write_file("secret.txt", b"new").expect("overwrite");
        assert_eq!(fs.stat("secret.txt").expect("stat").mode, 0o600);
    }

    #[test]
    fn directory_permissions_guard_traversal_listing_and_creation() {
        let mut fs = formatted(128);
        fs.make_dir("locked", 0o755).expect("mkdir");
        fs.write_file("locked/data.txt", b"x").expect("write");
        fs.chmod("locked", 0o000).expect("chmod 000");
        assert_eq!(
            fs.list("locked", &mut [DirEntry::EMPTY; 4]),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(
            fs.read_file("locked/data.txt", &mut [0u8; 4]),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(
            fs.write_file("locked/new.txt", b"x"),
            Err(FsError::PermissionDenied)
        );
        fs.chmod("locked", 0o500).expect("chmod 500");
        assert_eq!(fs.list("locked", &mut [DirEntry::EMPTY; 4]), Ok(1));
        assert_eq!(
            fs.write_file("locked/new.txt", b"x"),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(fs.write_file("locked/data.txt", b"y"), Ok(()));
        fs.chmod("locked", 0o600).expect("chmod 600");
        assert_eq!(
            fs.chmod("locked/data.txt", 0o400),
            Err(FsError::PermissionDenied)
        );
        fs.chmod("locked", 0o755).expect("chmod 755");
        fs.make_dir("locked/sub", 0o755).expect("mkdir sub");
        expect_names(&mut fs, "locked", &["data.txt", "sub"]);
        fs.chmod("/", 0o600).expect("chmod root 600");
        assert_eq!(
            fs.read_file("locked/data.txt", &mut [0u8; 4]),
            Err(FsError::PermissionDenied)
        );
        fs.chmod("/", 0o755).expect("chmod root 755");
    }

    #[test]
    fn root_permissions_control_listing_and_traversal() {
        let mut fs = formatted(128);
        fs.write_file("a", b"1").expect("write");
        fs.chmod("/", 0o000).expect("chmod root 000");
        assert_eq!(
            fs.list("/", &mut [DirEntry::EMPTY; 4]),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(
            fs.read_file("a", &mut [0u8; 4]),
            Err(FsError::PermissionDenied)
        );
        fs.chmod("/", DIR_MODE_DEFAULT).expect("chmod root 755");
        expect_names(&mut fs, "/", &["a"]);
    }

    #[test]
    fn state_persists_across_a_remount() {
        let mut fs = formatted(128);
        fs.make_dir("docs", 0o755).expect("mkdir");
        fs.write_file("docs/note.txt", b"persisted").expect("write");
        fs.write_file("locked.txt", b"secret").expect("write");
        fs.chmod("locked.txt", 0).expect("chmod");
        fs.chmod("docs/note.txt", 0o400).expect("chmod");
        let stats_before = fs.stats().expect("stats");
        let disk = fs.into_device();
        let mut fs = GemFs::new(disk);
        assert_eq!(fs.info().expect("info").block_count, 128);
        expect_names(&mut fs, "/", &["docs", "locked.txt"]);
        expect_names(&mut fs, "docs", &["note.txt"]);
        let mut buf = [0u8; 32];
        let read = fs.read_file("docs/note.txt", &mut buf).expect("read");
        assert_eq!(&buf[..read], b"persisted");
        assert_eq!(fs.stat("locked.txt").expect("stat").mode, 0);
        assert_eq!(fs.stat("docs/note.txt").expect("stat").mode, 0o400);
        assert_eq!(
            fs.read_file("locked.txt", &mut buf),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(
            fs.write_file("docs/note.txt", b"no"),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(fs.stats().expect("stats"), stats_before);
    }

    #[test]
    fn detects_unformatted_and_corrupt_superblocks() {
        let mut fs = GemFs::new(MemDisk::new(128));
        assert_eq!(fs.info(), Err(FsError::NotFormatted));
        assert_eq!(
            fs.list("/", &mut [DirEntry::EMPTY; 4]),
            Err(FsError::NotFormatted)
        );
        assert_eq!(fs.write_file("x", b"1"), Err(FsError::NotFormatted));
        assert_eq!(fs.stats(), Err(FsError::NotFormatted));
        let mut fs = formatted(128);
        fs.write_file("x", b"1").expect("write");
        fs.device.blocks[0][0] = b'X';
        assert_eq!(fs.info(), Err(FsError::NotFormatted));
        let mut fs = formatted(128);
        fs.device.blocks[0][9] = 9;
        assert_eq!(fs.info(), Err(FsError::Corrupt));
        assert_eq!(
            fs.list("/", &mut [DirEntry::EMPTY; 4]),
            Err(FsError::Corrupt)
        );
        let mut smaller = fs.into_device();
        smaller.blocks.truncate(64);
        let mut fs = GemFs::new(smaller);
        assert_eq!(fs.info(), Err(FsError::Corrupt));
    }

    #[test]
    fn detects_corrupt_block_pointers() {
        let mut fs = formatted(128);
        fs.write_file("f", b"data").expect("write");
        let inode = fs.stat("f").expect("stat").inode as usize;
        let table_block = INODE_TABLE_START as usize + inode / INODES_PER_BLOCK;
        let offset = (inode % INODES_PER_BLOCK) * INODE_SIZE;
        let mut bytes = fs.device.blocks[table_block];
        bytes[offset + 12..offset + 16].copy_from_slice(&1u32.to_le_bytes());
        fs.device.blocks[table_block] = bytes;
        assert_eq!(fs.read_file("f", &mut [0u8; 16]), Err(FsError::Corrupt));
    }

    #[test]
    fn formats_mode_strings() {
        assert_eq!(&format_mode(KIND_FILE, 0o644), b"-rw-r--r--");
        assert_eq!(&format_mode(KIND_DIR, 0o755), b"drwxr-xr-x");
        assert_eq!(&format_mode(KIND_FILE, 0), b"----------");
        assert_eq!(&format_mode(KIND_FILE, 0o400), b"-r--------");
        assert_eq!(&format_mode(KIND_DIR, 0o700), b"drwx------");
        assert_eq!(&format_mode(KIND_FILE, 0o777), b"-rwxrwxrwx");
    }

    #[test]
    fn enforces_inode_limit_and_reuses_freed_inodes() {
        let mut fs = formatted(256);
        for index in 0..(INODE_COUNT - 1) {
            let name = format!("f{index}");
            fs.write_file(&name, b"x").expect("create");
        }
        assert_eq!(fs.stats().expect("stats").free_inodes, 0);
        assert_eq!(fs.write_file("overflow", b"x"), Err(FsError::NoSpace));
        assert_eq!(fs.make_dir("dir", 0o755), Err(FsError::NoSpace));
        fs.remove_file("f0").expect("remove");
        assert_eq!(fs.stats().expect("stats").free_inodes, 1);
        fs.write_file("f0", b"again").expect("reuse inode");
    }

    #[test]
    fn reuses_directory_tombstones_and_spans_blocks() {
        let mut fs = formatted(128);
        fs.make_dir("a", 0o755).expect("mkdir a");
        fs.make_dir("b", 0o755).expect("mkdir b");
        fs.make_dir("c", 0o755).expect("mkdir c");
        fs.remove_dir("b").expect("rmdir b");
        expect_names(&mut fs, "/", &["a", "c"]);
        fs.make_dir("d", 0o755).expect("mkdir d");
        expect_names(&mut fs, "/", &["a", "d", "c"]);

        let mut fs = formatted(128);
        let free0 = fs.stats().expect("stats").free_blocks;
        for index in 0..20 {
            let name = format!("f{index:02}");
            fs.write_file(&name, b"x").expect("create");
        }
        let expected: Vec<String> = (0..20).map(|index| format!("f{index:02}")).collect();
        let mut entries = [DirEntry::EMPTY; MAX_DIR_ENTRIES];
        let count = fs.list("/", &mut entries).expect("list");
        let got: Vec<String> = entries[..count]
            .iter()
            .map(|entry| String::from(entry.name()))
            .collect();
        assert_eq!(got, expected);
        assert_eq!(fs.stats().expect("stats").free_blocks, free0 - 22);
        assert_eq!(entries[17].kind, KIND_FILE);
        assert_eq!(entries[17].size, 1);
    }
}
