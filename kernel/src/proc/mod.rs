//! Processes, preemptive scheduler and syscall entry points (0.6-A1/A2).
//!
//! The kernel is context 0. Ring 3 processes get their own PML4, kernel stack
//! and saved interrupt frame. Preemption reuses the interrupt frame pushed by
//! IRQ0: the outgoing context is saved there and the incoming one is written
//! back before `iretq`, so no separate assembly switch is needed.

mod spawn;
pub(crate) mod uaccess;

use core::sync::atomic::{AtomicU64, Ordering};

use gemini_abi::{MAX_CONTEXTS, MAX_IPC_HANDLES, USER_CS, USER_DS};

use crate::arch::x86_64::gdt;
use crate::arch::x86_64::idt::InterruptFrame;
use crate::ipc::Handle;
use crate::net::socket;
use crate::{console, ipc, paging, timer};

use uaccess::UserRanges;

/// Preemption quantum in PIT ticks (2 ticks at 100 Hz = 20 ms).
pub const QUANTUM_TICKS: u64 = 2;

/// Virtual window for per-process kernel stacks (PML4 slot 510, PDPT 12).
pub const KSTACK_VIRT_BASE: u64 = paging::HEAP_VIRT_BASE + 0x3000_0000;
/// Kernel stack size for one Ring 3 process.
pub const KSTACK_SIZE: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Kernel,
    Ready,
    Running,
    /// Not schedulable until IPC data arrives or the wait deadline expires.
    Blocked,
    Zombie,
}

#[derive(Debug, Clone, Copy)]
struct Wait {
    active: bool,
    channel: usize,
    endpoint: usize,
    until_tick: u64,
}

impl Wait {
    const NONE: Self = Self {
        active: false,
        channel: 0,
        endpoint: 0,
        until_tick: 0,
    };
}

#[derive(Debug, Clone, Copy)]
struct Context {
    frame: InterruptFrame,
    cr3: u64,
}

impl Context {
    fn from_frame(frame: &InterruptFrame) -> Self {
        Self {
            frame: *frame,
            cr3: paging::read_cr3(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Process {
    pid: u64,
    state: State,
    ctx: Context,
    kstack_top: u64,
    ranges: UserRanges,
    /// Capability bitmask checked by every privileged syscall.
    caps: u64,
    /// Process-local IPC handles (indices passed to `int 0x80`).
    handles: [Option<Handle>; MAX_IPC_HANDLES],
    wait: Wait,
}

static PROCS: crate::sync::SyncUnsafeCell<[Option<Process>; MAX_CONTEXTS]> =
    crate::sync::SyncUnsafeCell::new([None, None, None, None]);
static CURRENT: crate::sync::SyncUnsafeCell<usize> = crate::sync::SyncUnsafeCell::new(0);
static SPAWNED: AtomicU64 = AtomicU64::new(0);
static EXITS: AtomicU64 = AtomicU64::new(0);
static FAULTS: AtomicU64 = AtomicU64::new(0);
static SYSCALLS: AtomicU64 = AtomicU64::new(0);
static SWITCHES: AtomicU64 = AtomicU64::new(0);
static WAKES: AtomicU64 = AtomicU64::new(0);

/// Install the kernel context (pid 0). Must run after the heap and paging are
/// ready and before any user process is spawned.
pub fn init() {
    let kernel = Process {
        pid: 0,
        state: State::Kernel,
        ctx: Context {
            frame: InterruptFrame::EMPTY,
            cr3: paging::current_pml4(),
        },
        kstack_top: 0,
        ranges: UserRanges {
            image_start: 0,
            image_end: 0,
            stack_start: 0,
            stack_end: 0,
        },
        caps: u64::MAX,
        handles: [None; MAX_IPC_HANDLES],
        wait: Wait::NONE,
    };
    // SAFETY: boot CPU, interrupts disabled; no process exists yet.
    unsafe {
        *PROCS.get() = [Some(kernel), None, None, None];
        *CURRENT.get() = 0;
    }
    ipc::init();
}

/// Load a user ELF from a Limine module. Returns the assigned PID.
pub fn spawn(bytes: &'static [u8]) -> Result<u64, &'static str> {
    spawn::spawn(bytes)
}

/// Number of successfully loaded Ring 3 processes.
#[allow(dead_code)]
pub fn spawned() -> u64 {
    SPAWNED.load(Ordering::Relaxed)
}

/// PID currently owning the CPU (0 = kernel context).
pub fn current_pid() -> u64 {
    // SAFETY: single CPU; the value is a plain usize written atomically enough
    // for diagnostics (all writes happen with interrupts disabled).
    let index = unsafe { *CURRENT.get() };
    process(index).map_or(0, |p| p.pid)
}

/// Counter tuple for the boot report and automated tests: (exits, faults,
/// syscalls, context switches).
#[allow(dead_code)]
pub fn counters() -> (u64, u64, u64, u64) {
    (
        EXITS.load(Ordering::Relaxed),
        FAULTS.load(Ordering::Relaxed),
        SYSCALLS.load(Ordering::Relaxed),
        SWITCHES.load(Ordering::Relaxed),
    )
}

unsafe fn procs() -> &'static mut [Option<Process>; MAX_CONTEXTS] {
    // SAFETY: callers run on the boot CPU with interrupts disabled.
    unsafe { &mut *PROCS.get() }
}

fn process(index: usize) -> Option<&'static Process> {
    // SAFETY: single CPU; reads happen in interrupt handlers or boot code.
    unsafe { (*PROCS.get())[index].as_ref() }
}

fn current_index() -> usize {
    // SAFETY: single CPU; see `process`.
    unsafe { *CURRENT.get() }
}

fn next_runnable(from: usize) -> usize {
    for step in 1..=MAX_CONTEXTS {
        let index = (from + step) % MAX_CONTEXTS;
        if let Some(p) = process(index) {
            if matches!(p.state, State::Kernel | State::Ready) {
                return index;
            }
        }
    }
    from
}

fn write_frame(ctx: &Context, frame: &mut InterruptFrame, user: bool) {
    let source = &ctx.frame;
    frame.r15 = source.r15;
    frame.r14 = source.r14;
    frame.r13 = source.r13;
    frame.r12 = source.r12;
    frame.r11 = source.r11;
    frame.r10 = source.r10;
    frame.r9 = source.r9;
    frame.r8 = source.r8;
    frame.rbp = source.rbp;
    frame.rdi = source.rdi;
    frame.rsi = source.rsi;
    frame.rdx = source.rdx;
    frame.rcx = source.rcx;
    frame.rbx = source.rbx;
    frame.rax = source.rax;
    frame.rip = source.rip;
    frame.cs = if user { USER_CS as u64 } else { 0x08 };
    frame.rflags = source.rflags;
    // In 64-bit mode IRETQ pops SS:RSP unconditionally, also for a return
    // to Ring 0. Both slots are part of the CPU frame and must be restored.
    frame.rsp = source.rsp;
    frame.ss = if user { USER_DS as u64 } else { source.ss };
}

/// Switch away from the context described by `frame` to the next runnable one.
fn switch_from(frame: &mut InterruptFrame, terminate: bool) {
    // SAFETY: syscall, timer and exception handlers run with interrupts
    // masked; the process table is touched only from those paths.
    let (next, cr3, kstack_top) = unsafe {
        let procs = procs();
        let index = *CURRENT.get();
        let user = process(index).is_some_and(|p| p.pid != 0);
        let saved = Context::from_frame(frame);
        if let Some(p) = procs[index].as_mut() {
            p.ctx = saved;
            if terminate {
                p.state = State::Zombie;
            } else if user && p.state != State::Blocked {
                p.state = State::Ready;
            }
        }
        let next = next_runnable(index);
        let p = procs[next].unwrap();
        *CURRENT.get() = next;
        let user = p.pid != 0;
        if user && p.state == State::Ready {
            procs[next].as_mut().unwrap().state = State::Running;
        }
        (next, p.ctx.cr3, p.kstack_top)
    };
    let user = next != 0;
    if user {
        gdt::set_rsp0(kstack_top);
    } else {
        // No Ring 3 interrupt is in flight on the kernel context.
        gdt::set_rsp0(0);
    }
    paging::load_pml4(cr3);
    let ctx = process(next).unwrap().ctx;
    write_frame(&ctx, frame, user);
    SWITCHES.fetch_add(1, Ordering::Relaxed);
}

/// Called from IRQ0 every timer tick; switches contexts every
/// [`QUANTUM_TICKS`] ticks.
pub fn on_timer(frame: &mut InterruptFrame) {
    wake_blocked(timer::ticks());
    if timer::ticks() % QUANTUM_TICKS != 0 {
        return;
    }
    switch_from(frame, false);
}

/// Wake a process blocked on `endpoint` when a message is queued for it.
pub fn wake_endpoint(channel: usize, endpoint: usize) {
    // SAFETY: single CPU; called from syscalls with interrupts masked.
    let procs = unsafe { procs() };
    for p in procs.iter_mut().flatten() {
        if p.state == State::Blocked
            && p.wait.active
            && p.wait.channel == channel
            && p.wait.endpoint == endpoint
        {
            p.state = State::Ready;
            p.wait = Wait::NONE;
            WAKES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn wake_blocked(now: u64) {
    // SAFETY: called from IRQ0 with interrupts masked.
    let procs = unsafe { procs() };
    for p in procs.iter_mut().flatten() {
        if p.state == State::Blocked && p.wait.active {
            let arrived = ipc::has_message(p.wait.channel, p.wait.endpoint);
            if arrived || now.wrapping_sub(p.wait.until_tick) < u64::MAX / 2 {
                p.state = State::Ready;
                p.wait = Wait::NONE;
                if arrived {
                    WAKES.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

/// Mark the current Ring 3 process as blocked on an IPC endpoint.
pub fn block_on(channel: usize, endpoint: usize, timeout_ms: u64) {
    let ticks = u64::from(timer::TIMER_HZ) * timeout_ms / 1000;
    // SAFETY: syscall path, interrupts masked; single CPU.
    if let Some(p) = unsafe { procs()[current_index()].as_mut() } {
        if p.pid != 0 {
            p.state = State::Blocked;
            p.wait = Wait {
                active: true,
                channel,
                endpoint,
                until_tick: timer::ticks().wrapping_add(ticks.max(1)),
            };
        }
    }
}

/// Capability mask of the currently running context.
pub fn current_caps() -> u64 {
    process(current_index()).map_or(0, |p| p.caps)
}

/// Process-local IPC handle of the currently running context.
pub fn current_handle(index: usize) -> Option<Handle> {
    process(current_index()).and_then(|p| p.handles.get(index).copied().flatten())
}

/// User pointer ranges of the current process (`None` for the kernel context).
pub fn current_user_ranges() -> Option<UserRanges> {
    process(current_index())
        .filter(|p| p.pid != 0)
        .map(|p| p.ranges)
}

/// Copy bytes from an already validated user pointer into a kernel buffer.
pub fn copy_user_bytes(ptr: u64, len: usize, dst: &mut [u8]) -> bool {
    let Some(ranges) = current_user_ranges() else {
        return false;
    };
    uaccess::copy_from_user(&ranges, ptr, len, dst)
}

/// Copy kernel bytes into an already validated user buffer.
pub fn write_user_bytes(ptr: u64, src: &[u8]) {
    // SAFETY: caller validated the whole slice with `UserRanges::contains`
    // in the current process address space.
    unsafe {
        core::ptr::copy_nonoverlapping(src.as_ptr(), ptr as *mut u8, src.len());
    }
}

/// Grant a process-local IPC handle. Returns its index.
pub fn grant_handle(pid: u64, channel: usize, endpoint: usize, perms: u8) -> Option<usize> {
    // SAFETY: supervisor runs on the boot CPU before interrupts are enabled.
    let procs = unsafe { procs() };
    let index = procs.iter().position(|p| p.is_some_and(|p| p.pid == pid))?;
    let p = procs[index].as_mut()?;
    let slot = p.handles.iter().position(|h| h.is_none())?;
    p.handles[slot] = Some(Handle {
        channel: channel as u8,
        endpoint: endpoint as u8,
        perms,
    });
    Some(slot)
}

/// Set the capability mask of a process (only widening is allowed).
pub fn set_caps(pid: u64, caps: u64) {
    // SAFETY: supervisor runs on the boot CPU before interrupts are enabled.
    let procs = unsafe { procs() };
    if let Some(p) = procs.iter_mut().flatten().find(|p| p.pid == pid) {
        p.caps |= caps;
    }
}

/// Close a process-local IPC handle.
pub fn close_handle(index: usize) {
    // SAFETY: syscall path, interrupts masked; single CPU.
    if let Some(p) = unsafe { procs()[current_index()].as_mut() } {
        if index < MAX_IPC_HANDLES {
            p.handles[index] = None;
        }
    }
}

/// Voluntary reschedule from `sys_yield`.
pub fn on_yield(frame: &mut InterruptFrame) {
    switch_from(frame, false);
}

/// Handle `int 0x80` from Ring 3. Unknown syscalls return `ENOSYS` and never
/// touch the supplied pointers.
pub fn on_syscall(frame: &mut InterruptFrame) {
    SYSCALLS.fetch_add(1, Ordering::Relaxed);
    if frame.cs & 3 != 3 {
        return;
    }
    // The CPU already pushed the address after `int 0x80`; do not skip any
    // instruction here.
    let number = frame.rax;
    let pid = current_pid();
    match gemini_abi::Syscall::try_from(number) {
        Ok(gemini_abi::Syscall::Exit) => {
            let code = frame.rdi as i64;
            EXITS.fetch_add(1, Ordering::Relaxed);
            console::println_fmt(format_args!("[user:{pid}] exit code={code}"));
            switch_from(frame, true);
        }
        Ok(gemini_abi::Syscall::Write) => {
            let fd = frame.rdi;
            let ptr = frame.rsi;
            let len = frame.rdx as usize;
            if fd != gemini_abi::FD_STDOUT {
                frame.rax = gemini_abi::EINVAL as u64;
                return;
            }
            if len > gemini_abi::MAX_WRITE_LEN {
                frame.rax = gemini_abi::E2BIG as u64;
                return;
            }
            let mut buffer = [0u8; gemini_abi::MAX_WRITE_LEN];
            let ranges = process(current_index()).map_or(
                UserRanges {
                    image_start: 0,
                    image_end: 0,
                    stack_start: 0,
                    stack_end: 0,
                },
                |p| p.ranges,
            );
            if !uaccess::copy_from_user(&ranges, ptr, len, &mut buffer) {
                frame.rax = gemini_abi::EFAULT as u64;
                return;
            }
            match core::str::from_utf8(&buffer[..len]) {
                Ok(text) => {
                    console::write_fmt(format_args!("[user:{pid}] "));
                    console::write_str(text);
                }
                Err(_) => frame.rax = gemini_abi::EINVAL as u64,
            }
            if frame.rax != gemini_abi::EINVAL as u64 {
                frame.rax = len as u64;
            }
        }
        Ok(gemini_abi::Syscall::GetPid) => frame.rax = pid,
        Ok(gemini_abi::Syscall::Yield) => {
            on_yield(frame);
            frame.rax = 0;
        }
        Ok(gemini_abi::Syscall::IpcSend) => {
            frame.rax = match ipc::syscall_send(frame.rdi as usize, frame.rsi, frame.rdx as usize) {
                Ok(size) => size as u64,
                Err(error) => error as u64,
            };
        }
        Ok(gemini_abi::Syscall::IpcRecv) => {
            frame.rax = match ipc::syscall_recv(
                frame.rdi as usize,
                frame.rsi,
                frame.rdx as usize,
                false,
                0,
            ) {
                Ok(size) => size as u64,
                Err(error) => error as u64,
            };
        }
        Ok(gemini_abi::Syscall::IpcWait) => {
            frame.rax = match ipc::syscall_recv(
                frame.rdi as usize,
                frame.rsi,
                frame.rdx as usize,
                true,
                frame.r10,
            ) {
                Ok(size) => size as u64,
                Err(error) => error as u64,
            };
        }
        Ok(gemini_abi::Syscall::IpcClose) => {
            frame.rax = match ipc::close(frame.rdi as usize) {
                Ok(()) => 0,
                Err(error) => error as u64,
            };
        }
        Ok(gemini_abi::Syscall::Socket) => {
            let domain = frame.rdi as u16;
            let stype = frame.rsi as u16;
            let protocol = frame.rdx as u16;
            frame.rax = socket::sys_socket(pid, domain, stype, protocol) as u64;
        }
        Ok(gemini_abi::Syscall::Connect) => {
            let fd = frame.rdi;
            let ip_bits = frame.rsi as u32;
            let ip = crate::net::Ipv4Addr([
                (ip_bits >> 24) as u8,
                (ip_bits >> 16) as u8,
                (ip_bits >> 8) as u8,
                ip_bits as u8,
            ]);
            let port = frame.rdx as u16;
            frame.rax = socket::sys_connect(pid, fd, ip, port) as u64;
        }
        Ok(gemini_abi::Syscall::Send) => {
            let fd = frame.rdi;
            let ptr = frame.rsi;
            let len = frame.rdx as usize;
            let mut buffer = [0u8; socket::MAX_SEND_LEN];
            let ranges = process(current_index()).map_or(
                UserRanges {
                    image_start: 0,
                    image_end: 0,
                    stack_start: 0,
                    stack_end: 0,
                },
                |p| p.ranges,
            );
            if len > socket::MAX_SEND_LEN
                || !uaccess::copy_from_user(&ranges, ptr, len, &mut buffer)
            {
                frame.rax = gemini_abi::EFAULT as u64;
            } else {
                frame.rax = socket::sys_send(pid, fd, &buffer[..len]) as u64;
            }
        }
        Ok(gemini_abi::Syscall::Recv) => {
            let fd = frame.rdi;
            let ptr = frame.rsi;
            let max = frame.rdx as usize;
            frame.rax = socket::sys_recv(pid, fd, ptr, max) as u64;
        }
        Ok(gemini_abi::Syscall::SocketClose) => {
            let fd = frame.rdi;
            frame.rax = socket::sys_socket_close(pid, fd) as u64;
        }
        Err(_) => frame.rax = gemini_abi::ENOSYS as u64,
    }
}

/// A fault in Ring 3 terminates only the offending process. The kernel
/// context is written back into the frame so `iretq` resumes the kernel.
pub fn on_user_exception(frame: &mut InterruptFrame) {
    let pid = current_pid();
    FAULTS.fetch_add(1, Ordering::Relaxed);
    console::println_fmt(format_args!(
        "[user:{pid}] fault vector={} error=0x{:x} rip=0x{:x}; process terminated",
        frame.vector, frame.error_code, frame.rip
    ));
    switch_from(frame, true);
}
