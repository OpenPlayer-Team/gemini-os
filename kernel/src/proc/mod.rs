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
pub mod supervisor;
mod uaccess;

use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::ptr;
use core::slice;
use core::sync::atomic::{AtomicU64, Ordering};

use gemini_abi::{
    CAP_CONSOLE, CAP_IPC, CAP_NET, EAGAIN, EBADF, ECONNREFUSED, ECONNRESET, EFAULT, EHOSTUNREACH,
    EINVAL, EMFILE, ENOSYS, EPERM, ETIMEDOUT, SYS_EXIT, SYS_GETPID, SYS_IPC_RECV, SYS_IPC_SEND,
    SYS_IPC_WAIT, SYS_NET_CLOSE, SYS_NET_CONNECT, SYS_NET_RECV, SYS_NET_RESOLVE, SYS_NET_SEND,
    SYS_NET_SOCKET, SYS_WRITE, SYS_YIELD,
};
use gemini_memory::pmm::PAGE_SIZE;
use gemini_net::Ipv4Addr;

use crate::arch::x86_64::KERNEL_CS;
use crate::arch::x86_64::gdt::{self, KERNEL_DATA_SELECTOR, USER_CS, USER_DS};
use crate::arch::x86_64::idt::InterruptFrame;
use crate::ipc::{self, Endpoint, MAX_HANDLES};
use crate::net::{self, DnsPoll, NetError, SocketRecv, SocketStatus};
use crate::sync::SyncUnsafeCell;
use crate::{console, paging, pmm, timer};

/// Maximum number of tasks: slot 0 is the kernel terminal task.
pub const MAX_TASKS: usize = 4;
const KERNEL_STACK_SIZE: usize = 16 * 1024;
const QUANTUM_TICKS: u32 = 2;
/// Top of the user stack (grows down; a guard page below is left unmapped).
pub const USER_STACK_TOP: u64 = 0x0000_7000_0000_0000;
/// User stack size in 4 KiB pages (32 KiB).
pub const USER_STACK_PAGES: usize = 8;
const MAX_USER_WRITE: u64 = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskState {
    Unused,
    Ready,
    Running,
    Blocked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WaitKind {
    None,
    IpcRecv { handle: u64 },
    IpcWait { handle: u64, deadline: u64 },
    NetConnect { slot: u8, deadline: u64 },
    NetRecv { slot: u8, deadline: u64 },
    NetResolve { deadline: u64 },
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
    caps: u32,
    handles: [Option<Endpoint>; MAX_HANDLES],
    socket: Option<u8>,
    wait: WaitKind,
}

const EMPTY_TASK: Task = Task {
    state: TaskState::Unused,
    kind: TaskKind::Kernel,
    pid: 0,
    pml4: 0,
    frame_rsp: 0,
    stack_top: 0,
    quantum: 0,
    caps: 0,
    handles: [None; MAX_HANDLES],
    socket: None,
    wait: WaitKind::None,
};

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
            caps: 0,
            handles: [None; MAX_HANDLES],
            socket: None,
            wait: WaitKind::None,
        };
        *CURRENT.get() = 0;
    }
    gdt::set_kernel_stack(top);
    // SAFETY: fresh interrupt frame with kernel CS and IF=1; does not return.
    unsafe { gemini_resume_frame(frame_addr) }
}

/// Queue a user process from an ELF64 image. `arg` is passed in `rdi` at the
/// entry point. `caps` are the process capabilities; `ipc_endpoint`, when
/// present, is installed as handle 1. Returns the new process id.
pub fn spawn_user(
    elf_bytes: &[u8],
    arg: u64,
    caps: u32,
    ipc_endpoint: Option<Endpoint>,
) -> Result<u32, &'static str> {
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
    let mut handles = [None; MAX_HANDLES];
    if let Some(endpoint) = ipc_endpoint {
        handles[0] = Some(endpoint);
    }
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
            caps,
            handles,
            socket: None,
            wait: WaitKind::None,
        };
    }
    Ok(pid)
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
    let (pml4, kind, handles, socket) = unsafe {
        let task = &mut (*TASKS.get())[current];
        let values = (task.pml4, task.kind, task.handles, task.socket);
        task.state = TaskState::Unused;
        task.pml4 = 0;
        task.frame_rsp = 0;
        task.caps = 0;
        task.handles = [None; MAX_HANDLES];
        task.socket = None;
        task.wait = WaitKind::None;
        values
    };
    for endpoint in handles.into_iter().flatten() {
        ipc::close(endpoint);
    }
    if let Some(slot) = socket {
        net::socket_close(slot);
    }
    if kind == TaskKind::User && pml4 != 0 {
        paging::destroy_user_address_space(pml4);
    }
    // Closing handles can make a peer readable (EOF) or send fail (EPIPE).
    wake_blocked();
    let next = pick_next(current).unwrap_or(0);
    switch_to(next, frame)
}

/// Timer preemption among user tasks. Task 0 is never preempted by the timer.
pub fn on_timer(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    wake_blocked();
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
    wake_blocked();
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
    let (number, a1, a2, a3, a4, kind, state, pid, caps) = unsafe {
        let f = &*frame;
        let task = &(*TASKS.get())[current];
        (
            f.rax, f.rdi, f.rsi, f.rdx, f.r10, task.kind, task.state, task.pid, task.caps,
        )
    };
    if kind != TaskKind::User || state != TaskState::Running {
        // SAFETY: frame is writable; report ENOSYS for unexpected calls.
        unsafe {
            (*frame).rax = ENOSYS as u64;
        }
        return frame;
    }
    let required_cap = match number {
        SYS_WRITE => Some(CAP_CONSOLE),
        SYS_IPC_SEND | SYS_IPC_RECV | SYS_IPC_WAIT => Some(CAP_IPC),
        SYS_NET_SOCKET | SYS_NET_CONNECT | SYS_NET_SEND | SYS_NET_RECV | SYS_NET_CLOSE
        | SYS_NET_RESOLVE => Some(CAP_NET),
        _ => None,
    };
    if let Some(cap) = required_cap {
        if caps & cap == 0 {
            // SAFETY: frame is writable.
            unsafe {
                (*frame).rax = EPERM as u64;
            }
            return frame;
        }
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
        SYS_IPC_SEND => sys_ipc_send(current, a1, a2, a3),
        SYS_IPC_RECV => match sys_ipc_recv(current, frame, a1, a2, a3) {
            Ok(value) => value,
            Err(next_frame) => return next_frame,
        },
        SYS_IPC_WAIT => match sys_ipc_wait(current, frame, a1, a2) {
            Ok(value) => value,
            Err(next_frame) => return next_frame,
        },
        SYS_NET_SOCKET => sys_net_socket(current),
        SYS_NET_CONNECT => match sys_net_connect(current, frame, a1, a2, a3, a4) {
            Ok(value) => value,
            Err(next_frame) => return next_frame,
        },
        SYS_NET_SEND => sys_net_send(current, a1, a2, a3),
        SYS_NET_RECV => match sys_net_recv(current, frame, a1, a2, a3, a4) {
            Ok(value) => value,
            Err(next_frame) => return next_frame,
        },
        SYS_NET_CLOSE => sys_net_close(current, a1),
        SYS_NET_RESOLVE => match sys_net_resolve(current, frame, a1, a2, a3) {
            Ok(value) => value,
            Err(next_frame) => return next_frame,
        },
        _ => ENOSYS,
    };
    // SAFETY: frame and task are writable; a completed IPC syscall clears
    // any previous wait condition.
    unsafe {
        (*frame).rax = result as u64;
        (*TASKS.get())[current].wait = WaitKind::None;
    }
    frame
}

fn endpoint_for_handle(current: usize, handle: u64) -> Option<Endpoint> {
    if handle == 0 || handle > MAX_HANDLES as u64 {
        return None;
    }
    // SAFETY: single CPU; current and handle are in range.
    unsafe { (*TASKS.get())[current].handles[(handle - 1) as usize] }
}

fn handle_from_task(task: &Task, handle: u64) -> Option<Endpoint> {
    if handle == 0 || handle > MAX_HANDLES as u64 {
        return None;
    }
    task.handles[(handle - 1) as usize]
}

fn sys_ipc_send(current: usize, handle: u64, ptr: u64, len: u64) -> i64 {
    if !ipc::valid_message_len(len) {
        return EINVAL;
    }
    let Some(endpoint) = endpoint_for_handle(current, handle) else {
        return EINVAL;
    };
    if !uaccess::valid_current(ptr, len) {
        return EFAULT;
    }
    // SAFETY: `uaccess` proved the range is user-mapped and readable; the
    // kernel is running in the current process address space.
    let bytes = unsafe { slice::from_raw_parts(ptr as *const u8, len as usize) };
    match ipc::send(endpoint, bytes) {
        Ok(sent) => sent as i64,
        Err(error) => error,
    }
}

fn sys_ipc_recv(
    current: usize,
    frame: *mut InterruptFrame,
    handle: u64,
    ptr: u64,
    max_len: u64,
) -> Result<i64, *mut InterruptFrame> {
    if max_len == 0 || max_len > gemini_ipc::MAX_MESSAGE as u64 {
        return Ok(EINVAL);
    }
    let Some(endpoint) = endpoint_for_handle(current, handle) else {
        return Ok(EINVAL);
    };
    if !uaccess::writable_current(ptr, max_len) {
        return Ok(EFAULT);
    }
    if !ipc::readable(endpoint) {
        return Err(block_current(current, frame, WaitKind::IpcRecv { handle }));
    }
    let mut buffer = [0u8; gemini_ipc::MAX_MESSAGE];
    match ipc::recv(endpoint, &mut buffer[..max_len as usize]) {
        Ok(0) => Ok(0),
        Ok(len) => {
            // SAFETY: writable range validated above; `len <= max_len`.
            unsafe {
                ptr::copy_nonoverlapping(buffer.as_ptr(), ptr as *mut u8, len);
            }
            Ok(len as i64)
        }
        Err(EAGAIN) => Err(block_current(current, frame, WaitKind::IpcRecv { handle })),
        Err(error) => Ok(error),
    }
}

fn sys_ipc_wait(
    current: usize,
    frame: *mut InterruptFrame,
    handle: u64,
    timeout_ms: u64,
) -> Result<i64, *mut InterruptFrame> {
    let Some(endpoint) = endpoint_for_handle(current, handle) else {
        return Ok(EINVAL);
    };
    if ipc::readable(endpoint) {
        return Ok(1);
    }
    let now = timer::ticks();
    // SAFETY: single CPU; current is in range.
    let previous = unsafe { (*TASKS.get())[current].wait };
    let deadline = match previous {
        WaitKind::IpcWait {
            handle: waited_handle,
            deadline,
        } if waited_handle == handle => deadline,
        _ => {
            if timeout_ms == 0 {
                return Ok(0);
            }
            let wait_ticks = timeout_ms.saturating_add(9) / 10;
            now.saturating_add(wait_ticks)
        }
    };
    if matches!(previous, WaitKind::IpcWait { .. }) && now >= deadline {
        return Ok(0);
    }
    Err(block_current(
        current,
        frame,
        WaitKind::IpcWait { handle, deadline },
    ))
}

/// Block the current task inside a syscall. The instruction pointer is rewound
/// to the `int 0x80` instruction (2 bytes) so the syscall runs again when the
/// task wakes up and the wait condition is re-checked.
fn block_current(
    current: usize,
    frame: *mut InterruptFrame,
    wait: WaitKind,
) -> *mut InterruptFrame {
    // SAFETY: single CPU, interrupts disabled; frame is writable.
    unsafe {
        let task = &mut (*TASKS.get())[current];
        task.state = TaskState::Blocked;
        task.wait = wait;
        (*frame).rip = (*frame).rip.wrapping_sub(2);
    }
    let next = pick_next(current).unwrap_or(0);
    switch_to(next, frame)
}

/// Wake blocked tasks whose IPC handle is readable or whose timeout expired.
fn wake_blocked() {
    let now = timer::ticks();
    // SAFETY: single CPU, interrupts disabled.
    unsafe {
        for index in 1..MAX_TASKS {
            let task = &mut (*TASKS.get())[index];
            if task.state != TaskState::Blocked {
                continue;
            }
            let ready = match task.wait {
                WaitKind::None => true,
                WaitKind::IpcRecv { handle } => match handle_from_task(task, handle) {
                    Some(endpoint) => ipc::readable(endpoint),
                    None => true,
                },
                WaitKind::IpcWait { handle, deadline } => {
                    let readable = match handle_from_task(task, handle) {
                        Some(endpoint) => ipc::readable(endpoint),
                        None => true,
                    };
                    readable || now >= deadline
                }
                WaitKind::NetConnect { slot, deadline } => {
                    net::socket_connect_status(slot) != SocketStatus::Pending || now >= deadline
                }
                WaitKind::NetRecv { slot, deadline } => {
                    net::socket_readable(slot) || now >= deadline
                }
                WaitKind::NetResolve { deadline } => net::socket_dns_finished() || now >= deadline,
            };
            if ready {
                task.state = TaskState::Ready;
            }
        }
    }
}

fn socket_slot(current: usize, fd: u64) -> Option<u8> {
    if fd != 1 {
        return None;
    }
    // SAFETY: single CPU; current is in range.
    unsafe { (*TASKS.get())[current].socket }
}

fn net_error(error: NetError) -> i64 {
    match error {
        NetError::Timeout | NetError::ArpTimeout => ETIMEDOUT,
        NetError::ConnectionRefused => ECONNREFUSED,
        NetError::ConnectionReset => ECONNRESET,
        NetError::NoDns | NetError::DnsFailed => EHOSTUNREACH,
        _ => EINVAL,
    }
}

fn sys_net_socket(current: usize) -> i64 {
    // SAFETY: single CPU; current is in range.
    if unsafe { (*TASKS.get())[current].socket.is_some() } {
        return EMFILE;
    }
    match net::socket_alloc() {
        Some(slot) => {
            // SAFETY: single CPU.
            unsafe {
                (*TASKS.get())[current].socket = Some(slot);
            }
            1
        }
        None => EMFILE,
    }
}

fn sys_net_connect(
    current: usize,
    frame: *mut InterruptFrame,
    fd: u64,
    ip: u64,
    port: u64,
    timeout_ms: u64,
) -> Result<i64, *mut InterruptFrame> {
    let Some(slot) = socket_slot(current, fd) else {
        return Ok(EBADF);
    };
    let now = timer::ticks();
    // SAFETY: single CPU; current is in range.
    let previous = unsafe { (*TASKS.get())[current].wait };
    let deadline = match previous {
        WaitKind::NetConnect {
            slot: waited_slot,
            deadline,
        } if waited_slot == slot => deadline,
        _ => {
            if let Err(error) = net::socket_connect_start(slot, ip as u32, port as u16) {
                return Ok(net_error(error));
            }
            let wait_ticks = timeout_ms.max(1).saturating_add(9) / 10;
            now.saturating_add(wait_ticks)
        }
    };
    match net::socket_connect_status(slot) {
        SocketStatus::Established => Ok(0),
        SocketStatus::Failed => Ok(ECONNREFUSED),
        SocketStatus::Pending => {
            if now >= deadline {
                net::socket_abort(slot);
                return Ok(ETIMEDOUT);
            }
            Err(block_current(
                current,
                frame,
                WaitKind::NetConnect { slot, deadline },
            ))
        }
    }
}

fn sys_net_send(current: usize, fd: u64, ptr: u64, len: u64) -> i64 {
    let Some(slot) = socket_slot(current, fd) else {
        return EBADF;
    };
    if len == 0 || len > 16 * 1024 {
        return EINVAL;
    }
    if !uaccess::valid_current(ptr, len) {
        return EFAULT;
    }
    // SAFETY: validated user-readable range in the current address space.
    let bytes = unsafe { slice::from_raw_parts(ptr as *const u8, len as usize) };
    match net::socket_send(slot, bytes) {
        Ok(sent) => sent as i64,
        Err(error) => net_error(error),
    }
}

fn sys_net_recv(
    current: usize,
    frame: *mut InterruptFrame,
    fd: u64,
    ptr: u64,
    max_len: u64,
    timeout_ms: u64,
) -> Result<i64, *mut InterruptFrame> {
    let Some(slot) = socket_slot(current, fd) else {
        return Ok(EBADF);
    };
    if max_len == 0 || max_len > 16 * 1024 {
        return Ok(EINVAL);
    }
    if !uaccess::writable_current(ptr, max_len) {
        return Ok(EFAULT);
    }
    let now = timer::ticks();
    // SAFETY: single CPU; current is in range.
    let previous = unsafe { (*TASKS.get())[current].wait };
    let deadline = match previous {
        WaitKind::NetRecv {
            slot: waited_slot,
            deadline,
        } if waited_slot == slot => deadline,
        _ => {
            if timeout_ms == 0 {
                return Ok(EAGAIN);
            }
            let wait_ticks = timeout_ms.saturating_add(9) / 10;
            now.saturating_add(wait_ticks)
        }
    };
    // SAFETY: writable range validated above in the current address space.
    let out = unsafe { slice::from_raw_parts_mut(ptr as *mut u8, max_len as usize) };
    match net::socket_recv(slot, out) {
        SocketRecv::Data(received) => Ok(received as i64),
        SocketRecv::Eof => Ok(0),
        SocketRecv::Reset => Ok(ECONNRESET),
        SocketRecv::WouldBlock => {
            if now >= deadline {
                Ok(ETIMEDOUT)
            } else {
                Err(block_current(
                    current,
                    frame,
                    WaitKind::NetRecv { slot, deadline },
                ))
            }
        }
    }
}

fn sys_net_close(current: usize, fd: u64) -> i64 {
    let Some(slot) = socket_slot(current, fd) else {
        return EBADF;
    };
    net::socket_close(slot);
    // SAFETY: single CPU.
    unsafe {
        (*TASKS.get())[current].socket = None;
    }
    0
}

fn sys_net_resolve(
    current: usize,
    frame: *mut InterruptFrame,
    name_ptr: u64,
    name_len: u64,
    out_ptr: u64,
) -> Result<i64, *mut InterruptFrame> {
    if name_len == 0 || name_len > 253 {
        return Ok(EINVAL);
    }
    if !uaccess::valid_current(name_ptr, name_len) || !uaccess::writable_current(out_ptr, 4) {
        return Ok(EFAULT);
    }
    // SAFETY: validated user-readable range in the current address space.
    let name_bytes = unsafe { slice::from_raw_parts(name_ptr as *const u8, name_len as usize) };
    let Ok(name) = core::str::from_utf8(name_bytes) else {
        return Ok(EINVAL);
    };
    if let Some(ip) = Ipv4Addr::parse(name) {
        // SAFETY: validated 4-byte writable user range.
        unsafe {
            ptr::copy_nonoverlapping(ip.0.as_ptr(), out_ptr as *mut u8, 4);
        }
        return Ok(0);
    }
    let now = timer::ticks();
    // SAFETY: single CPU; current is in range.
    let previous = unsafe { (*TASKS.get())[current].wait };
    let deadline = match previous {
        WaitKind::NetResolve { deadline } => deadline,
        _ => {
            if let Err(error) = net::socket_dns_start(name) {
                return Ok(net_error(error));
            }
            now.saturating_add(300)
        }
    };
    match net::socket_dns_poll() {
        DnsPoll::Resolved(ip) => {
            net::socket_dns_reset();
            // SAFETY: validated 4-byte writable user range.
            unsafe {
                ptr::copy_nonoverlapping(ip.0.as_ptr(), out_ptr as *mut u8, 4);
            }
            Ok(0)
        }
        DnsPoll::Failed => {
            net::socket_dns_reset();
            Ok(EHOSTUNREACH)
        }
        DnsPoll::Pending => {
            if now >= deadline {
                net::socket_dns_reset();
                Ok(ETIMEDOUT)
            } else {
                Err(block_current(
                    current,
                    frame,
                    WaitKind::NetResolve { deadline },
                ))
            }
        }
    }
}

/// True when the task with `pid` is waiting inside a blocking syscall.
pub fn pid_blocked(pid: u32) -> bool {
    // SAFETY: single CPU.
    unsafe {
        for index in 1..MAX_TASKS {
            let task = &(*TASKS.get())[index];
            if task.kind == TaskKind::User && task.pid == pid {
                return task.state == TaskState::Blocked;
            }
        }
    }
    true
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
