//! ELF loading and address-space setup for Ring 3 processes.

use core::ptr;

use gemini_abi::elf;
use gemini_abi::{
    MAX_CONTEXTS, MAX_IPC_HANDLES, USER_CS, USER_DS, USER_IMAGE_BASE, USER_STACK_SIZE,
    USER_STACK_TOP,
};
use gemini_memory::pmm::PAGE_SIZE;

use super::{Context, KSTACK_SIZE, KSTACK_VIRT_BASE, Process, SPAWNED, State};
use crate::arch::x86_64::idt::InterruptFrame;
use crate::proc::uaccess::UserRanges;
use crate::{paging, pmm, sync};

fn zero_frame(phys: u64) -> Result<(), &'static str> {
    let ptr = paging::phys_to_virt(phys).ok_or("HHDM missing for frame")?;
    // SAFETY: `phys` is a fresh PMM frame and the HHDM alias is writable.
    unsafe { ptr::write_bytes(ptr, 0, PAGE_SIZE as usize) };
    Ok(())
}

fn map_file_segment(
    pml4: u64,
    bytes: &[u8],
    segment: elf::Segment,
) -> Result<(u64, u64), &'static str> {
    let start = segment.vaddr & !(PAGE_SIZE - 1);
    let end = segment
        .vaddr
        .checked_add(segment.memsz)
        .ok_or("segment overflow")?
        .checked_add(PAGE_SIZE - 1)
        .ok_or("segment overflow")?
        & !(PAGE_SIZE - 1);
    let file_end = segment.vaddr + segment.filesz;
    let mut virt = start;
    while virt < end {
        let phys = pmm::alloc_frame().ok_or("out of frames for image")?;
        zero_frame(phys)?;
        paging::map_user_page(pml4, virt, phys, segment.executable())
            .map_err(|_| "user page mapping failed")?;
        let lo = virt.max(segment.vaddr);
        let hi = (virt + PAGE_SIZE).min(segment.vaddr + segment.memsz);
        if lo < hi && lo < file_end {
            let copy_end = hi.min(file_end);
            let file_offset = (segment.offset + lo - segment.vaddr) as usize;
            let length = (copy_end - lo) as usize;
            let source = bytes
                .get(file_offset..file_offset + length)
                .ok_or("segment outside module")?;
            let alias = paging::phys_to_virt(phys).ok_or("HHDM missing for image")?;
            // SAFETY: `alias` points at a freshly zeroed 4 KiB frame and
            // `source` is inside the validated module byte slice.
            unsafe {
                ptr::copy_nonoverlapping(source.as_ptr(), alias.add((lo - virt) as usize), length);
            }
        }
        virt += PAGE_SIZE;
    }
    Ok((start, end))
}

fn map_user_stack(pml4: u64) -> Result<u64, &'static str> {
    let guard_start = USER_STACK_TOP - USER_STACK_SIZE;
    let usable_start = guard_start + PAGE_SIZE;
    let mut virt = usable_start;
    while virt < USER_STACK_TOP {
        let phys = pmm::alloc_frame().ok_or("out of frames for stack")?;
        zero_frame(phys)?;
        paging::map_user_page(pml4, virt, phys, false).map_err(|_| "user stack mapping failed")?;
        virt += PAGE_SIZE;
    }
    Ok(usable_start)
}

pub(super) fn spawn(bytes: &'static [u8]) -> Result<u64, &'static str> {
    sync::without_interrupts(|| {
        let image = elf::parse(bytes).map_err(|_| "invalid ELF64 image")?;
        // SAFETY: interrupts are masked by `without_interrupts`; only boot and
        // syscall paths call this function on the single CPU.
        let slot = unsafe {
            let procs = super::procs();
            procs
                .iter()
                .position(|entry| entry.is_none())
                .ok_or("process table full")?
        };
        if slot == 0 {
            return Err("kernel context reserved");
        }

        // Kernel stacks are mapped into the shared kernel PML4 slot 510 so
        // they are reachable both in the kernel and in the process PML4.
        let kstack_base = KSTACK_VIRT_BASE + slot as u64 * KSTACK_SIZE;
        for page in 0..KSTACK_SIZE / PAGE_SIZE {
            let phys = pmm::alloc_frame().ok_or("out of frames for kernel stack")?;
            zero_frame(phys)?;
            paging::map_page(kstack_base + page * PAGE_SIZE, phys)
                .map_err(|_| "kernel stack mapping failed")?;
        }

        let pml4 = pmm::alloc_frame().ok_or("out of frames for PML4")?;
        zero_frame(pml4)?;
        paging::copy_kernel_slots(pml4).map_err(|_| "kernel slot copy failed")?;

        let mut image_start = USER_IMAGE_BASE;
        let mut image_end = USER_IMAGE_BASE;
        for index in 0..image.segment_count {
            let segment = image.segments[index].ok_or("missing program header")?;
            let (start, end) = map_file_segment(pml4, image.bytes, segment)?;
            if index == 0 {
                image_start = start;
            }
            image_end = image_end.max(end);
        }
        let stack_start = map_user_stack(pml4)?;

        let entry = InterruptFrame {
            rip: image.entry,
            cs: USER_CS as u64,
            rflags: 0x202, // IF=1 for the user process
            rsp: USER_STACK_TOP - 16,
            ss: USER_DS as u64,
            ..InterruptFrame::EMPTY
        };
        let process = Process {
            pid: slot as u64,
            state: State::Ready,
            ctx: Context {
                frame: entry,
                cr3: pml4,
            },
            kstack_top: kstack_base + KSTACK_SIZE,
            ranges: UserRanges {
                image_start,
                image_end,
                stack_start,
                stack_end: USER_STACK_TOP,
            },
            caps: 0,
            handles: [None; MAX_IPC_HANDLES],
            wait: super::Wait::NONE,
        };
        // SAFETY: interrupts are masked and `slot` was found empty above.
        unsafe {
            super::procs()[slot] = Some(process);
        }
        let pid = slot as u64;
        SPAWNED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        debug_assert!(pid < MAX_CONTEXTS as u64);
        Ok(pid)
    })
}
