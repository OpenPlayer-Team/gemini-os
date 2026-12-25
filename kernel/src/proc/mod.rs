//! Minimal preemptive user processes, scheduler and syscalls (milestone 0.6-A1).
//!
//! Task 0 is the kernel terminal task. User tasks run in Ring 3 with their own
//! PML4, kernel stack and user stack. User tasks are preempted by the PIT
//! (IRQ0) and enter the kernel through `int 0x80`; the kernel task yields to
//! runnable user tasks with `int 0x81` and is never asynchronously preempted.
//!
//! Context switches happen inside the interrupt dispatcher: `isr_common`
//! passes the current interrupt frame and restores the frame pointer returned
//! by the dispatcher (`rax`). Every switch writes CR3 and the TSS `rsp0`.

pub mod elf;
mod uaccess;

use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::ptr;
use core::slice;
use core::sync::atomic::{AtomicU64, Ordering};

use gemini_abi::{
    EAGAIN, EFAULT, EINVAL, ENOSYS, SYS_EXIT, SYS_GETPID, SYS_IPC_RECV, SYS_IPC_SEND, SYS_IPC_WAIT,
    SYS_WRITE, SYS_YIELD,
};
use gemini_memory::pmm::PAGE_SIZE;

use crate::arch::x86_64::KERNEL_CS;
use crate::arch::x86_64::gdt::{self, KERNEL_DATA_SELECTOR, USER_CS, USER_DS};
use crate::arch::x86_64::idt::InterruptFrame;
use crate::sync::SyncUnsafeCell;
use crate::{console, paging, pmm};

/// Maximum number of tasks: slot 0 is the kernel terminal task.
pub const MAX_TASKS: usize = 4;
const KERNEL_STACK_SIZE: usize = 16 * 1024;
const QUANTUM_TICKS: u32 = 2;
/// Top of the user stack (grows down; a guard page below is left unmapped).
pub const USER_STACK_TOP: u64 = 0x0000_7000_0000_0000;
/// User stack size in 4 KiB pages (32 KiB).
pub const USER_STACK_PAGES: usize = 8;
const MAX_USER_WRITE: u64 = 512;
const IPC_CHANNELS: usize = 4;
const IPC_ENDPOINTS: usize = 8;
const IPC_CAPACITY: usize = 8 * 1024;
const IPC_HANDLE_NONE: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskState {
    Unused,
    Ready,
    Running,
    Blocked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    Kernel,
    User,
}

#[derive(Clone, Copy)]
struct Task {
    state: TaskState,
    kind: TaskKind,
    pid: u32,
    pml4: u64,
    frame_rsp: u64,
    stack_top: u64,
    quantum: u32,
    ipc_handles: [u32; 4],
}

const EMPTY_TASK: Task = Task {
    state: TaskState::Unused,
    kind: TaskKind::Kernel,
    pid: 0,
    pml4: 0,
    frame_rsp: 0,
    stack_top: 0,
    quantum: 0,
    ipc_handles: [IPC_HANDLE_NONE; 4],
};

#[derive(Clone, Copy)]
struct IpcEndpoint {
    used: bool,
    channel: usize,
    send: bool,
    owner: u32,
}

const EMPTY_ENDPOINT: IpcEndpoint = IpcEndpoint {
    used: false,
    channel: 0,
    send: false,
    owner: 0,
};

#[derive(Clone, Copy)]
struct IpcChannel {
    used: bool,
    buffer: [u8; IPC_CAPACITY],
    read: usize,
    write: usize,
    len: usize,
    waiting_pid: u32,
}

impl IpcChannel {
    const fn empty() -> Self {
        Self {
            used: false,
            buffer: [0; IPC_CAPACITY],
            read: 0,
            write: 0,
            len: 0,
            waiting_pid: 0,
        }
    }
}

static IPC_ENDPOINT_TABLE: SyncUnsafeCell<[IpcEndpoint; IPC_ENDPOINTS]> =
    SyncUnsafeCell::new([EMPTY_ENDPOINT; IPC_ENDPOINTS]);
static IPC_CHANNEL_TABLE: SyncUnsafeCell<[IpcChannel; IPC_CHANNELS]> =
    SyncUnsafeCell::new([IpcChannel::empty(); IPC_CHANNELS]);

static TASKS: SyncUnsafeCell<[Task; MAX_TASKS]> = SyncUnsafeCell::new([EMPTY_TASK; MAX_TASKS]);
static KERNEL_STACKS: SyncUnsafeCell<[[u8; KERNEL_STACK_SIZE]; MAX_TASKS]> =
    SyncUnsafeCell::new([[0; KERNEL_STACK_SIZE]; MAX_TASKS]);
static CURRENT: SyncUnsafeCell<usize> = SyncUnsafeCell::new(usize::MAX);
static NEXT_PID: SyncUnsafeCell<u32> = SyncUnsafeCell::new(1);
static KERNEL_ENTRY: AtomicU64 = AtomicU64::new(0);

global_asm!(
    ".global gemini_resume_frame",
    "gemini_resume_frame:",
    "mov rsp, rdi",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rbp",
    "pop rdi",
    "pop rsi",
    "pop rdx",
    "pop rcx",
    "pop rbx",
    "pop rax",
    "add rsp, 16",
    "iretq",
    ".global gemini_kernel_task_stub",
    "gemini_kernel_task_stub:",
    "and rsp, -16",
    "call gemini_kernel_task_bootstrap",
    "ud2",
);

unsafe extern "C" {
    fn gemini_resume_frame(frame: u64) -> !;
    fn gemini_kernel_task_stub();
}

#[unsafe(no_mangle)]
extern "C" fn gemini_kernel_task_bootstrap() -> ! {
    let entry = KERNEL_ENTRY.load(Ordering::Relaxed);
    if entry != 0 {
        // SAFETY: the kernel stored the address of a valid `extern "C" fn() -> !`.
        let func: extern "C" fn() -> ! = unsafe { core::mem::transmute(entry) };
        func();
    }
    loop {
        // SAFETY: fallback idle loop; `cli; hlt` is valid in Ring 0.
        unsafe {
            asm!("cli; hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

fn current_index() -> usize {
    // SAFETY: single CPU; read during interrupt-disabled paths.
    unsafe { *CURRENT.get() }
}

/// PML4 of the current task (kernel PML4 when no task is running).
pub fn current_pml4() -> u64 {
    let index = current_index();
    if index >= MAX_TASKS {
        return paging::kernel_cr3();
    }
    // SAFETY: single CPU; index checked above.
    let pml4 = unsafe { (*TASKS.get())[index].pml4 };
    if pml4 == 0 {
        paging::kernel_cr3()
    } else {
        pml4
    }
}

fn stack_top(index: usize) -> u64 {
    let stacks = KERNEL_STACKS.get();
    // SAFETY: index < MAX_TASKS at every call site.
    let base = unsafe { (&mut (*stacks)[index] as *mut [u8; KERNEL_STACK_SIZE]) as u64 };
    (base + KERNEL_STACK_SIZE as u64) & !0xF
}

fn push_initial_frame(top: u64, user: bool, entry: u64, arg: u64, user_rsp: u64) -> u64 {
    let frame_addr = top - size_of::<InterruptFrame>() as u64;
    // SAFETY: frame_addr lies inside the task's kernel stack and is 16-byte
    // aligned; the frame is consumed by iretq when the task resumes.
    let frame = unsafe { &mut *(frame_addr as *mut InterruptFrame) };
    *frame = InterruptFrame {
        r15: 0,
        r14: 0,
        r13: 0,
        r12: 0,
        r11: 0,
        r10: 0,
        r9: 0,
        r8: 0,
        rbp: 0,
        rdi: arg,
        rsi: 0,
        rdx: 0,
        rcx: 0,
        rbx: 0,
        rax: 0,
        vector: 0,
        error_code: 0,
        rip: entry,
        cs: if user {
            u64::from(USER_CS)
        } else {
            u64::from(KERNEL_CS)
        },
        rflags: 0x202,
        // In long mode iretq always pops RSP and SS, even for Ring 0 frames.
        rsp: if user { user_rsp } else { top - 16 },
        ss: if user {
            u64::from(USER_DS)
        } else {
            u64::from(KERNEL_DATA_SELECTOR)
        },
    };
    frame_addr
}

/// Start the kernel terminal task (slot 0) and enter the scheduler.
///
/// Never returns: task 0 runs `entry` on its own kernel stack and yields to
/// user tasks with `int 0x81`.
pub fn start_terminal(entry: extern "C" fn() -> !) -> ! {
    KERNEL_ENTRY.store(entry as usize as u64, Ordering::Relaxed);
    // SAFETY: disable interrupts while building the first task frame.
    unsafe {
        asm!("cli", options(nomem, nostack, preserves_flags));
    }
    let top = stack_top(0);
    let stub = gemini_kernel_task_stub as *const () as usize as u64;
    let frame_addr = push_initial_frame(top, false, stub, 0, 0);
    // SAFETY: single CPU, interrupts disabled; slot 0 is unused.
    unsafe {
        (*TASKS.get())[0] = Task {
            state: TaskState::Running,
            kind: TaskKind::Kernel,
            pid: 0,
            pml4: paging::kernel_cr3(),
            frame_rsp: frame_addr,
            stack_top: top,
            quantum: u32::MAX,
            ipc_handles: [IPC_HANDLE_NONE; 4],
        };
        *CURRENT.get() = 0;
    }
    gdt::set_kernel_stack(top);
    // SAFETY: fresh interrupt frame with kernel CS and IF=1; does not return.
    unsafe { gemini_resume_frame(frame_addr) }
}

/// Queue a user process from an ELF64 image. `arg` is passed in `rdi` at the
/// entry point. Returns the new process id.
pub fn spawn_user(elf_bytes: &[u8], arg: u64) -> Result<u32, &'static str> {
    let slot = (1..MAX_TASKS)
        .find(|&index| unsafe { (*TASKS.get())[index].state == TaskState::Unused })
        .ok_or("no free task slot")?;
    let pml4 = paging::new_user_address_space().map_err(|_| "cannot create address space")?;
    let entry = match elf::load(pml4, elf_bytes) {
        Ok(entry) => entry,
        Err(reason) => {
            paging::destroy_user_address_space(pml4);
            return Err(reason);
        }
    };
    if let Err(reason) = map_user_stack(pml4) {
        paging::destroy_user_address_space(pml4);
        return Err(reason);
    }
    let top = stack_top(slot);
    let frame_addr = push_initial_frame(top, true, entry, arg, USER_STACK_TOP);
    let pid = unsafe {
        let value = *NEXT_PID.get();
        *NEXT_PID.get() = value + 1;
        value
    };
    // SAFETY: single CPU; slot is unused and only the scheduler may run it.
    unsafe {
        (*TASKS.get())[slot] = Task {
            state: TaskState::Ready,
            kind: TaskKind::User,
            pid,
            pml4,
            frame_rsp: frame_addr,
            stack_top: top,
            quantum: QUANTUM_TICKS,
            ipc_handles: [IPC_HANDLE_NONE; 4],
        };
    }
    Ok(pid)
}

/// Create a one-way IPC pair and assign its send/receive endpoints to two
/// user processes. The sender and receiver each receive handle 0.
pub fn create_ipc_pair(sender_pid: u32, receiver_pid: u32) -> Result<(), &'static str> {
    let channel =
        (0..IPC_CHANNELS).find(|&index| unsafe { !(*IPC_CHANNEL_TABLE.get())[index].used });
    let channel = channel.ok_or("no free IPC channel")?;
    let endpoint_slots = unsafe { &mut *IPC_ENDPOINT_TABLE.get() };
    let send_endpoint = (0..IPC_ENDPOINTS).find(|&index| !endpoint_slots[index].used);
    let send_endpoint = send_endpoint.ok_or("no free IPC endpoint")?;
    let recv_endpoint =
        (send_endpoint + 1..IPC_ENDPOINTS).find(|&index| !endpoint_slots[index].used);
    let recv_endpoint = recv_endpoint.ok_or("no free IPC endpoint")?;

    // SAFETY: single CPU, interrupt-disabled setup called by the kernel task.
    unsafe {
        (*IPC_CHANNEL_TABLE.get())[channel] = IpcChannel {
            used: true,
            buffer: [0; IPC_CAPACITY],
            read: 0,
            write: 0,
            len: 0,
            waiting_pid: 0,
        };
        endpoint_slots[send_endpoint] = IpcEndpoint {
            used: true,
            channel,
            send: true,
            owner: sender_pid,
        };
        endpoint_slots[recv_endpoint] = IpcEndpoint {
            used: true,
            channel,
            send: false,
            owner: receiver_pid,
        };
    }

    let tasks = unsafe { &mut *TASKS.get() };
    let mut assigned = 0;
    for task in &mut tasks[1..] {
        if task.pid == sender_pid || task.pid == receiver_pid {
            task.ipc_handles[0] = if task.pid == sender_pid {
                send_endpoint as u32
            } else {
                recv_endpoint as u32
            };
            assigned += 1;
        }
    }
    if assigned != 2 {
        return Err("IPC process not found");
    }
    Ok(())
}

fn task_index_by_pid(pid: u32) -> Option<usize> {
    (1..MAX_TASKS).find(|&index| unsafe { (*TASKS.get())[index].pid == pid })
}

fn map_user_stack(pml4: u64) -> Result<(), &'static str> {
    for index in 0..USER_STACK_PAGES {
        let Some(frame) = pmm::alloc_frame() else {
            return Err("out of memory");
        };
        let Some(alias) = paging::phys_to_virt(frame) else {
            pmm::free_frame(frame);
            return Err("HHDM unavailable");
        };
        // SAFETY: fresh 4 KiB frame accessible through the HHDM.
        unsafe {
            ptr::write_bytes(alias, 0, PAGE_SIZE as usize);
        }
        let virt = USER_STACK_TOP - PAGE_SIZE * (index as u64 + 1);
        if paging::map_user_page(pml4, virt, frame, true, false).is_err() {
            pmm::free_frame(frame);
            return Err("stack mapping failed");
        }
    }
    Ok(())
}

/// Called from the kernel terminal task to give runnable user tasks a turn.
/// Returns when no user task is runnable anymore or when the timer preempts
/// the running user task back to task 0.
pub fn yield_to_users() {
    // SAFETY: vector 129 is a DPL 0 interrupt gate; registers are restored by
    // the interrupt return path.
    unsafe {
        asm!("int 0x81");
    }
}

fn pick_next(from: usize) -> Option<usize> {
    for offset in 1..=MAX_TASKS {
        let index = (from + offset) % MAX_TASKS;
        // SAFETY: index < MAX_TASKS.
        if unsafe { (*TASKS.get())[index].state == TaskState::Ready } {
            return Some(index);
        }
    }
    None
}

fn switch_to(next: usize, current_frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let current = current_index();
    // SAFETY: single CPU, interrupts disabled inside the dispatcher; indexes
    // are below MAX_TASKS.
    unsafe {
        if current < MAX_TASKS {
            (*TASKS.get())[current].frame_rsp = current_frame as u64;
        }
        let task = &mut (*TASKS.get())[next];
        task.state = TaskState::Running;
        task.quantum = QUANTUM_TICKS;
        let pml4 = task.pml4;
        let top = task.stack_top;
        let rsp = task.frame_rsp as *mut InterruptFrame;
        *CURRENT.get() = next;
        paging::write_cr3(pml4);
        gdt::set_kernel_stack(top);
        rsp
    }
}

/// Finish the current user task and switch to the next runnable task.
fn finish_task(current: usize, frame: *mut InterruptFrame) -> *mut InterruptFrame {
    // SAFETY: single CPU, interrupts disabled.
    let (pml4, kind) = unsafe {
        let task = &mut (*TASKS.get())[current];
        let values = (task.pml4, task.kind);
        task.state = TaskState::Unused;
        task.pml4 = 0;
        task.frame_rsp = 0;
        values
    };
    if kind == TaskKind::User && pml4 != 0 {
        paging::destroy_user_address_space(pml4);
    }
    let next = pick_next(current).unwrap_or(0);
    switch_to(next, frame)
}

/// Timer preemption among user tasks. Task 0 is never preempted by the timer.
pub fn on_timer(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let current = current_index();
    if current == 0 || current >= MAX_TASKS {
        return frame;
    }
    // SAFETY: single CPU, interrupts disabled.
    unsafe {
        let task = &mut (*TASKS.get())[current];
        if task.kind != TaskKind::User || task.state != TaskState::Running {
            return frame;
        }
        if task.quantum > 0 {
            task.quantum -= 1;
        }
        if task.quantum > 0 {
            return frame;
        }
        task.state = TaskState::Ready;
        task.quantum = QUANTUM_TICKS;
    }
    match pick_next(current) {
        Some(next) => switch_to(next, frame),
        None => {
            // SAFETY: single CPU.
            unsafe {
                (*TASKS.get())[current].state = TaskState::Running;
            }
            frame
        }
    }
}

/// Kernel yield gate `int 0x81`: task 0 gives control to a ready user task.
pub fn on_yield(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    if current_index() != 0 {
        return frame;
    }
    match pick_next(0) {
        Some(next) => {
            // SAFETY: single CPU, interrupts disabled.
            unsafe {
                (*TASKS.get())[0].state = TaskState::Ready;
            }
            switch_to(next, frame)
        }
        None => frame,
    }
}

/// Syscall entry (`int 0x80`).
pub fn on_syscall(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let current = current_index();
    if current == 0 || current >= MAX_TASKS {
        // SAFETY: a user gate reached without a user task is a kernel bug.
        panic!("syscall outside a user task");
    }
    // SAFETY: frame and task are valid while interrupts are disabled.
    let (number, a1, a2, a3, kind, state, pid) = unsafe {
        let f = &*frame;
        let task = &(*TASKS.get())[current];
        (f.rax, f.rdi, f.rsi, f.rdx, task.kind, task.state, task.pid)
    };
    if kind != TaskKind::User || state != TaskState::Running {
        // SAFETY: frame is writable; report ENOSYS for unexpected calls.
        unsafe {
            (*frame).rax = ENOSYS as u64;
        }
        return frame;
    }
    let result: i64 = match number {
        SYS_EXIT => {
            console::println_fmt(format_args!(
                "[gemini] User: pid {pid} exited with code {}",
                a1 as i64
            ));
            return finish_task(current, frame);
        }
        SYS_WRITE => sys_write(a1, a2, a3),
        SYS_GETPID => i64::from(pid),
        SYS_IPC_SEND => sys_ipc_send(current, a1, a2, a3),
        SYS_IPC_RECV => return sys_ipc_recv(current, frame, a1, a2, a3),
        SYS_IPC_WAIT => return sys_ipc_wait(current, frame, a1),
        SYS_YIELD => {
            // SAFETY: single CPU.
            unsafe {
                (*TASKS.get())[current].state = TaskState::Ready;
                (*TASKS.get())[current].quantum = QUANTUM_TICKS;
                (*frame).rax = 0;
            }
            if let Some(next) = pick_next(current) {
                return switch_to(next, frame);
            }
            // SAFETY: single CPU.
            unsafe {
                (*TASKS.get())[current].state = TaskState::Running;
            }
            return frame;
        }
        _ => ENOSYS,
    };
    // SAFETY: frame is writable.
    unsafe {
        (*frame).rax = result as u64;
    }
    frame
}

fn ipc_endpoint(current: usize, handle: u64) -> Option<(usize, IpcEndpoint)> {
    if handle as usize >= 4 {
        return None;
    }
    let endpoint_index = unsafe { (*TASKS.get())[current].ipc_handles[handle as usize] };
    if endpoint_index == IPC_HANDLE_NONE {
        return None;
    }
    let endpoint = unsafe { (*IPC_ENDPOINT_TABLE.get())[endpoint_index as usize] };
    if !endpoint.used {
        return None;
    }
    Some((endpoint_index as usize, endpoint))
}

fn sys_ipc_send(current: usize, handle: u64, ptr: u64, len: u64) -> i64 {
    let Some((_, endpoint)) = ipc_endpoint(current, handle) else {
        return EINVAL;
    };
    if !endpoint.send || len == 0 || len > IPC_CAPACITY as u64 {
        return EINVAL;
    }
    // SAFETY: only the current process address space is inspected.
    let Some(bytes) = (unsafe { uaccess::copy_from_current(ptr, len) }) else {
        return EFAULT;
    };
    // SAFETY: single CPU, interrupt-disabled kernel IPC path.
    unsafe {
        let channel = &mut (*IPC_CHANNEL_TABLE.get())[endpoint.channel];
        if !channel.used || channel.len.saturating_add(bytes.len()) > IPC_CAPACITY {
            return EAGAIN;
        }
        for &byte in bytes {
            channel.buffer[channel.write] = byte;
            channel.write = (channel.write + 1) % IPC_CAPACITY;
            channel.len += 1;
        }
        if channel.waiting_pid != 0 {
            let waiter = channel.waiting_pid;
            channel.waiting_pid = 0;
            if let Some(index) = task_index_by_pid(waiter) {
                (*TASKS.get())[index].state = TaskState::Ready;
            }
        }
    }
    len as i64
}

fn sys_ipc_recv(
    current: usize,
    frame: *mut InterruptFrame,
    handle: u64,
    ptr: u64,
    max_len: u64,
) -> *mut InterruptFrame {
    let Some((_, endpoint)) = ipc_endpoint(current, handle) else {
        // SAFETY: frame is writable.
        unsafe {
            (*frame).rax = EINVAL as u64;
        }
        return frame;
    };
    if endpoint.send || max_len == 0 || max_len > IPC_CAPACITY as u64 {
        unsafe {
            (*frame).rax = EINVAL as u64;
        }
        return frame;
    }
    // SAFETY: single CPU, interrupt-disabled kernel IPC path.
    unsafe {
        let channel = &mut (*IPC_CHANNEL_TABLE.get())[endpoint.channel];
        if channel.len == 0 {
            channel.waiting_pid = endpoint.owner;
            (*TASKS.get())[current].state = TaskState::Blocked;
            (*frame).rax = 0;
            if let Some(next) = pick_next(current) {
                return switch_to(next, frame);
            }
            (*TASKS.get())[current].state = TaskState::Running;
            return frame;
        }
        let count = channel.len.min(max_len as usize);
        let mut bytes = [0u8; IPC_CAPACITY];
        for byte in &mut bytes[..count] {
            *byte = channel.buffer[channel.read];
            channel.read = (channel.read + 1) % IPC_CAPACITY;
        }
        channel.len -= count;
        // SAFETY: copy destination is validated before kernel memory access.
        if !uaccess::copy_to_current(ptr, &bytes[..count]) {
            (*frame).rax = EFAULT as u64;
        } else {
            (*frame).rax = count as u64;
        }
    }
    frame
}

fn sys_ipc_wait(current: usize, frame: *mut InterruptFrame, handle: u64) -> *mut InterruptFrame {
    let Some((_, endpoint)) = ipc_endpoint(current, handle) else {
        unsafe {
            (*frame).rax = EINVAL as u64;
        }
        return frame;
    };
    // SAFETY: single CPU, interrupt-disabled kernel IPC path.
    unsafe {
        let channel = &mut (*IPC_CHANNEL_TABLE.get())[endpoint.channel];
        if channel.len == 0 {
            channel.waiting_pid = endpoint.owner;
            (*TASKS.get())[current].state = TaskState::Blocked;
            (*frame).rax = 0;
            if let Some(next) = pick_next(current) {
                return switch_to(next, frame);
            }
            (*TASKS.get())[current].state = TaskState::Running;
            return frame;
        }
        (*frame).rax = 0;
    }
    frame
}

fn sys_write(fd: u64, ptr: u64, len: u64) -> i64 {
    if fd != 1 && fd != 2 {
        return EINVAL;
    }
    if len > MAX_USER_WRITE {
        return EINVAL;
    }
    if !uaccess::valid_current(ptr, len) {
        return EFAULT;
    }
    // SAFETY: `uaccess` proved that [ptr, ptr + len) is user-mapped and the
    // kernel runs in the current process address space.
    let bytes = unsafe { slice::from_raw_parts(ptr as *const u8, len as usize) };
    match core::str::from_utf8(bytes) {
        Ok(text) => {
            console::write_str("[user] ");
            console::write_str(text);
            if !text.ends_with('\n') {
                console::write_str("\n");
            }
        }
        Err(_) => {
            console::write_str("[user] <binary>\n");
        }
    }
    len as i64
}

/// Fault raised while the CPU was in Ring 3: kill only that process.
pub fn on_user_exception(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let current = current_index();
    if current == 0 || current >= MAX_TASKS {
        panic!("user exception without a user task");
    }
    // SAFETY: frame and task are valid while interrupts are disabled.
    let (pid, vector, error, rip) = unsafe {
        let f = &*frame;
        let task = &(*TASKS.get())[current];
        (task.pid, f.vector, f.error_code, f.rip)
    };
    console::println_fmt(format_args!(
        "[gemini] User: pid {pid} killed by CPU exception vector={vector} error=0x{error:x} rip=0x{rip:x}"
    ));
    finish_task(current, frame)
}
