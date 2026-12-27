//! Desktop shell state: settings, notifications, statistics and input logic.

use core::fmt::Write as _;

use gemini_framebuffer::{Color, Framebuffer};
use gemini_fs::{DirEntry, FsError, KIND_DIR};
use gemini_keyboard::KeyEvent;

use crate::bootlog::FixedString;
use crate::design::*;
use crate::rtc::{self, DateTime};
use crate::terminal;
use crate::ui::Icon;
use crate::{console, disk, fs, input, timer};
use gemini_shell::History;

use super::apps;
use super::panels::{self, Chrome};
use super::wm::{GlassCache, Rect, Trans, WinHit, WinState, Wm};

pub const MAX_WINDOWS: usize = 6;
pub const MAX_NOTIFICATIONS: usize = 12;
pub const MAX_TOASTS: usize = 3;
pub const SETTINGS_ROWS: usize = 7;
pub const SETTINGS_SECTIONS: [(usize, &str); 3] =
    [(0, "APPEARANCE"), (3, "DESKTOP"), (6, "SYSTEM")];

/// Applications available on the desktop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum App {
    Home,
    Files,
    Monitor,
    Settings,
    Assistant,
    Terminal,
}

impl App {
    pub const ALL: [App; 6] = [
        App::Home,
        App::Files,
        App::Monitor,
        App::Settings,
        App::Assistant,
        App::Terminal,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Files => 1,
            Self::Monitor => 2,
            Self::Settings => 3,
            Self::Assistant => 4,
            Self::Terminal => 5,
        }
    }

    pub fn from_key(ch: char) -> Option<Self> {
        match ch {
            '1' => Some(Self::Home),
            '2' => Some(Self::Files),
            '3' => Some(Self::Monitor),
            '4' => Some(Self::Settings),
            '5' => Some(Self::Assistant),
            '6' => Some(Self::Terminal),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Home => "Dashboard",
            Self::Files => "Files",
            Self::Monitor => "System Monitor",
            Self::Settings => "Settings",
            Self::Assistant => "AI Assistant",
            Self::Terminal => "Terminal",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Home => "workspace overview",
            Self::Files => "GemFS local volume",
            Self::Monitor => "live kernel metrics",
            Self::Settings => "appearance and desktop",
            Self::Assistant => "provider readiness",
            Self::Terminal => "command shell",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Home => Icon::Home,
            Self::Files => Icon::Folder,
            Self::Monitor => Icon::Monitor,
            Self::Settings => Icon::Sliders,
            Self::Assistant => Icon::Sparkle,
            Self::Terminal => Icon::Terminal,
        }
    }

    pub fn accent(self) -> Color {
        match self {
            Self::Home => LIME,
            Self::Files => CYAN,
            Self::Monitor => VIOLET,
            Self::Settings => AMBER,
            Self::Assistant => VIOLET,
            Self::Terminal => LIME,
        }
    }

    pub fn key(self) -> char {
        match self {
            Self::Home => '1',
            Self::Files => '2',
            Self::Monitor => '3',
            Self::Settings => '4',
            Self::Assistant => '5',
            Self::Terminal => '6',
        }
    }

    /// Short lowercase identifier used in serial logs.
    pub fn name_id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Files => "files",
            Self::Monitor => "monitor",
            Self::Settings => "settings",
            Self::Assistant => "assistant",
            Self::Terminal => "terminal",
        }
    }
}

/// User-adjustable desktop settings (held for the current session).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub reduced: bool,
    pub show_fps: bool,
    pub use_24h: bool,
    pub dnd: bool,
    pub accent_index: usize,
    /// Glass tint opacity in percent (50..=90).
    pub glass: u8,
}

impl Settings {
    pub const ACCENTS: [Color; 4] = [LIME, VIOLET, CYAN, AMBER];
    pub const ACCENT_NAMES: [&'static str; 4] = ["LIME", "VIOLET", "CYAN", "AMBER"];
    /// Default glass opacity in percent.
    pub const DEFAULT_GLASS: u8 = 66;

    pub const fn new() -> Self {
        Self {
            reduced: false,
            show_fps: false,
            use_24h: true,
            dnd: false,
            accent_index: 0,
            glass: Self::DEFAULT_GLASS,
        }
    }

    pub fn accent(&self) -> Color {
        Self::ACCENTS[self.accent_index % Self::ACCENTS.len()]
    }
}

/// Modal overlay currently shown above the desktop.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    None,
    Launcher { sel: usize },
    Quick { sel: usize },
    Notifications { sel: usize },
    Calendar { offset: i32 },
    About,
    Power { sel: usize },
    PowerConfirm { action: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MoveMode {
    None,
    Move,
    Resize,
}

#[derive(Clone, Copy)]
pub struct Notification {
    pub title: FixedString<44>,
    pub body: FixedString<96>,
    pub time: FixedString<10>,
    pub icon: Icon,
    pub accent: Color,
}

#[derive(Clone, Copy)]
pub struct Toast {
    pub title: FixedString<44>,
    pub body: FixedString<96>,
    pub icon: Icon,
    pub accent: Color,
    pub born: u64,
    pub ttl: u64,
}

/// Filesystem view shown by the Files app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FsStatus {
    NoDisk,
    NotFormatted,
    IoError,
    Ready {
        block_count: u32,
        data_blocks: u32,
        free_blocks: u32,
        free_inodes: u32,
        inode_count: u32,
    },
}

#[derive(Clone, Copy)]
pub struct FileEntry {
    pub name: FixedString<32>,
    pub kind: u8,
    pub size: u32,
    pub mode: u16,
}

const EMPTY_ENTRY: FileEntry = FileEntry {
    name: FixedString::new(),
    kind: 0,
    size: 0,
    mode: 0,
};

pub const MAX_FILE_ROWS: usize = 24;

pub struct FilesState {
    pub path: FixedString<64>,
    pub entries: [FileEntry; MAX_FILE_ROWS],
    pub count: usize,
    pub selected: usize,
    pub scroll: usize,
    pub status: FsStatus,
    pub confirm_delete: bool,
    pub rename: bool,
    pub rename_buf: FixedString<32>,
}

impl FilesState {
    pub fn new() -> Self {
        let mut path = FixedString::new();
        let _ = path.write_str("/");
        Self {
            path,
            entries: [EMPTY_ENTRY; MAX_FILE_ROWS],
            count: 0,
            selected: 0,
            scroll: 0,
            status: FsStatus::NoDisk,
            confirm_delete: false,
            rename: false,
            rename_buf: FixedString::new(),
        }
    }

    pub fn refresh(&mut self) {
        if !disk::available() {
            self.status = FsStatus::NoDisk;
            self.count = 0;
            self.selected = 0;
            return;
        }
        let mut dir = alloc::vec![DirEntry::EMPTY; 64];
        let path = self.path;
        let result = fs::with(|fs| {
            let info = fs.info()?;
            let stats = fs.stats()?;
            let count = fs.list(path.as_str(), &mut dir)?;
            Ok((info, stats, count))
        });
        match result {
            Ok((info, stats, count)) => {
                let take = count.min(MAX_FILE_ROWS);
                for index in 0..take {
                    let entry = dir[index];
                    let mut name = FixedString::<32>::new();
                    let _ = name.write_str(entry.name());
                    self.entries[index] = FileEntry {
                        name,
                        kind: entry.kind,
                        size: entry.size,
                        mode: entry.mode,
                    };
                }
                self.count = take;
                if self.selected >= take {
                    self.selected = take.saturating_sub(1);
                }
                self.status = FsStatus::Ready {
                    block_count: info.block_count,
                    data_blocks: info.data_blocks,
                    free_blocks: stats.free_blocks,
                    free_inodes: stats.free_inodes,
                    inode_count: info.inode_count,
                };
            }
            Err(FsError::NotFormatted) => {
                self.status = FsStatus::NotFormatted;
                self.count = 0;
                self.selected = 0;
            }
            Err(_) => {
                self.status = FsStatus::IoError;
                self.count = 0;
                self.selected = 0;
            }
        }
    }

    pub fn enter_selected(&mut self) {
        if !matches!(self.status, FsStatus::Ready { .. }) || self.count == 0 {
            return;
        }
        let entry = self.entries[self.selected.min(self.count - 1)];
        if entry.kind != KIND_DIR {
            return;
        }
        let current = self.path.as_str();
        let mut next = FixedString::<64>::new();
        if current == "/" {
            let _ = write!(next, "/{}", entry.name.as_str());
        } else {
            let _ = write!(next, "{}/{}", current, entry.name.as_str());
        }
        self.path = next;
        self.selected = 0;
        self.scroll = 0;
        self.refresh();
    }

    pub fn go_parent(&mut self) {
        let current = self.path.as_str();
        if current == "/" || current.is_empty() {
            return;
        }
        let parent = match current.rfind('/') {
            Some(0) | None => "/",
            Some(pos) => &current[..pos],
        };
        let mut next = FixedString::<64>::new();
        let _ = next.write_str(parent);
        self.path = next;
        self.selected = 0;
        self.scroll = 0;
        self.refresh();
    }

    pub fn create_folder(&mut self) {
        if !matches!(self.status, FsStatus::Ready { .. }) {
            return;
        }
        let mut name = FixedString::<32>::new();
        let _ = name.write_str("NewFolder");
        let current = self.path.as_str();
        let mut path = FixedString::<64>::new();
        if current == "/" {
            let _ = write!(path, "/{}", name.as_str());
        } else {
            let _ = write!(path, "{}/{}", current, name.as_str());
        }
        let _ = fs::with(|fs| fs.make_dir(path.as_str(), 0o755));
        self.refresh();
    }

    pub fn request_delete(&mut self) {
        if !matches!(self.status, FsStatus::Ready { .. }) || self.count == 0 {
            return;
        }
        self.confirm_delete = true;
    }

    pub fn cancel_delete(&mut self) {
        self.confirm_delete = false;
    }

    pub fn start_rename(&mut self) {
        if !matches!(self.status, FsStatus::Ready { .. }) || self.count == 0 {
            return;
        }
        self.rename_buf = FixedString::new();
        self.rename = true;
    }

    pub fn cancel_rename(&mut self) {
        self.rename = false;
        self.rename_buf = FixedString::new();
    }

    pub fn commit_rename(&mut self) {
        if !self.rename || self.count == 0 {
            self.rename = false;
            return;
        }
        let entry = self.entries[self.selected.min(self.count - 1)];
        let old_name = entry.name.as_str();
        let new_name = self.rename_buf.as_str();
        if new_name.is_empty() || new_name == old_name {
            self.rename = false;
            self.rename_buf = FixedString::new();
            return;
        }
        let current = self.path.as_str();
        let mut old_path = FixedString::<64>::new();
        let mut new_path = FixedString::<64>::new();
        if current == "/" {
            let _ = write!(old_path, "/{}", old_name);
            let _ = write!(new_path, "/{}", new_name);
        } else {
            let _ = write!(old_path, "{}/{}", current, old_name);
            let _ = write!(new_path, "{}/{}", current, new_name);
        }
        if entry.kind == KIND_DIR {
            // Directories: not supported without recursive move; skip.
            self.rename = false;
            self.rename_buf = FixedString::new();
            return;
        }
        let mut buf = [0u8; 4096];
        let read = fs::with(|fs| fs.read_file(old_path.as_str(), &mut buf));
        if let Ok(size) = read {
            let write = fs::with(|fs| fs.write_file(new_path.as_str(), &buf[..size]));
            if write.is_ok() {
                let _ = fs::with(|fs| fs.remove_file(old_path.as_str()));
            }
        }
        self.rename = false;
        self.rename_buf = FixedString::new();
        self.refresh();
    }

    pub fn confirm_delete_selected(&mut self) {
        if !self.confirm_delete || self.count == 0 {
            self.confirm_delete = false;
            return;
        }
        let entry = self.entries[self.selected.min(self.count - 1)];
        let current = self.path.as_str();
        let mut path = FixedString::<64>::new();
        if current == "/" {
            let _ = write!(path, "/{}", entry.name.as_str());
        } else {
            let _ = write!(path, "{}/{}", current, entry.name.as_str());
        }
        let _ = fs::with(|fs| {
            if entry.kind == KIND_DIR {
                fs.remove_dir(path.as_str())
            } else {
                fs.remove_file(path.as_str())
            }
        });
        self.confirm_delete = false;
        self.refresh();
    }
}

// ---------------------------------------------------------------------------
// Clock and calendar helpers
// ---------------------------------------------------------------------------

pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const WEEKDAY_LONG: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn format_clock(clock: Option<DateTime>, use_24h: bool) -> FixedString<12> {
    let mut out = FixedString::new();
    let Some(clock) = clock else {
        let _ = out.write_str("--:--");
        return out;
    };
    if use_24h {
        let _ = write!(out, "{:02}:{:02}", clock.hour, clock.minute);
    } else {
        let pm = clock.hour >= 12;
        let hour = clock.hour % 12;
        let hour = if hour == 0 { 12 } else { hour };
        let _ = write!(
            out,
            "{}:{:02} {}",
            hour,
            clock.minute,
            if pm { "PM" } else { "AM" }
        );
    }
    out
}

pub fn format_date_short(clock: Option<DateTime>) -> FixedString<20> {
    let mut out = FixedString::new();
    let Some(clock) = clock else {
        let _ = out.write_str("RTC unavailable");
        return out;
    };
    let wd = rtc::weekday(clock.year, clock.month, clock.day) as usize;
    let _ = write!(
        out,
        "{} {} {}",
        WEEKDAY_SHORT[wd % 7],
        clock.day,
        MONTH_NAMES[(clock.month as usize).saturating_sub(1) % 12]
    );
    out
}

pub fn format_date_long(clock: Option<DateTime>) -> FixedString<36> {
    let mut out = FixedString::new();
    let Some(clock) = clock else {
        let _ = out.write_str("Clock not available");
        return out;
    };
    let wd = rtc::weekday(clock.year, clock.month, clock.day) as usize;
    let _ = write!(
        out,
        "{}, {} {} {}",
        WEEKDAY_LONG[wd % 7],
        clock.day,
        MONTH_NAMES[(clock.month as usize).saturating_sub(1) % 12],
        clock.year
    );
    out
}

// ---------------------------------------------------------------------------
// Render statistics
// ---------------------------------------------------------------------------

pub fn rdtsc() -> u64 {
    // SAFETY: RDTSC is available on every x86_64 CPU and has no side effects.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// RAM back buffer for double-buffered frames (largest supported screen).
const BACK_PIXELS: usize = 1280 * 800;
static BACK: crate::sync::SyncUnsafeCell<[u32; BACK_PIXELS]> =
    crate::sync::SyncUnsafeCell::new([0; BACK_PIXELS]);

/// Measured frame statistics for the current desktop session.
pub struct Stats {
    pub cycles_per_ms: u64,
    pub tsc_ok: bool,
    pub frames: u64,
    pub last_frame_cycles: u64,
    pub sum_frame_cycles: u64,
    pub fps_frames: u32,
    pub fps_start_tick: u64,
    pub fps: u32,
    pub fps_cap: u32,
    pub last_frame_ms_x10: u32,
    pub avg_frame_ms_x10: u32,
    pub cpu_pct: u32,
    pub duty_cycles: u64,
    pub history: [u16; 48],
    pub history_len: usize,
    pub history_pos: usize,
}

impl Stats {
    fn calibrate() -> Self {
        // Wait for a PIT tick edge so the next measurement spans whole ticks.
        let mut guard = 0u32;
        let tick = timer::ticks();
        while tick == timer::ticks() && guard < 40_000_000 {
            core::hint::spin_loop();
            guard += 1;
        }
        let start_tick = timer::ticks();
        let start = rdtsc();
        guard = 0;
        let mut now_tick = start_tick;
        while now_tick == start_tick && guard < 40_000_000 {
            core::hint::spin_loop();
            now_tick = timer::ticks();
            guard += 1;
        }
        let end = rdtsc();
        let dt = now_tick.saturating_sub(start_tick).max(1);
        let cycles = end.saturating_sub(start);
        let per_ms = if now_tick == start_tick {
            0
        } else {
            cycles / (dt * 10)
        };
        let tsc_ok = per_ms > 10_000;
        let cycles_per_ms = if tsc_ok { per_ms } else { 1_000_000 };
        Self {
            cycles_per_ms,
            tsc_ok,
            frames: 0,
            last_frame_cycles: 0,
            sum_frame_cycles: 0,
            fps_frames: 0,
            fps_start_tick: 0,
            fps: 0,
            fps_cap: 0,
            last_frame_ms_x10: 0,
            avg_frame_ms_x10: 0,
            cpu_pct: 0,
            duty_cycles: 0,
            history: [0; 48],
            history_len: 0,
            history_pos: 0,
        }
    }

    pub fn record_frame(&mut self, cycles: u64, ticks_now: u64) {
        self.frames = self.frames.saturating_add(1);
        self.last_frame_cycles = cycles;
        self.sum_frame_cycles = self.sum_frame_cycles.saturating_add(cycles);
        let per_ms = self.cycles_per_ms.max(1);
        let ms_x10 = (cycles.saturating_mul(10) / per_ms).min(60_000) as u32;
        self.last_frame_ms_x10 = ms_x10;
        self.avg_frame_ms_x10 =
            (self.sum_frame_cycles.saturating_mul(10) / per_ms / self.frames.max(1)) as u32;
        self.fps_cap = 10_000u32.checked_div(ms_x10).unwrap_or(100);
        self.history[self.history_pos] = ms_x10.min(60_000) as u16;
        self.history_pos = (self.history_pos + 1) % self.history.len();
        if self.history_len < self.history.len() {
            self.history_len += 1;
        }
        if self.fps_start_tick == 0 {
            self.fps_start_tick = ticks_now;
        }
        self.fps_frames += 1;
        self.duty_cycles = self.duty_cycles.saturating_add(cycles);
        let elapsed = ticks_now.saturating_sub(self.fps_start_tick);
        if elapsed >= 100 {
            self.fps = ((u64::from(self.fps_frames) * 100) / elapsed) as u32;
            let window_cycles = elapsed
                .saturating_mul(10)
                .saturating_mul(self.cycles_per_ms.max(1));
            self.cpu_pct = ((self.duty_cycles * 100) / window_cycles.max(1)).min(100) as u32;
            self.fps_frames = 0;
            self.duty_cycles = 0;
            self.fps_start_tick = ticks_now;
        }
    }

    /// History value `k` steps back (0 = newest).
    pub fn history_back(&self, back: usize) -> u16 {
        if back >= self.history_len {
            return 0;
        }
        let len = self.history.len();
        let idx = (self.history_pos + len - 1 - back) % len;
        self.history[idx]
    }

    pub fn history_peak(&self) -> u16 {
        let mut peak = 0u16;
        for back in 0..self.history_len {
            peak = peak.max(self.history_back(back));
        }
        peak
    }
}

// ---------------------------------------------------------------------------
// Desktop shell
// ---------------------------------------------------------------------------

pub struct Shell {
    pub settings: Settings,
    pub last_settings: Settings,
    pub wm: Wm,
    pub glass_cache: alloc::vec::Vec<Option<GlassCache>>,
    pub overlay: Overlay,
    pub overlay_anim: u8,
    pub move_mode: MoveMode,
    pub notifications: [Option<Notification>; MAX_NOTIFICATIONS],
    pub notif_count: usize,
    pub unseen: u32,
    pub toasts: [Option<Toast>; MAX_TOASTS],
    pub files: FilesState,
    pub settings_sel: usize,
    pub monitor_tab: usize,
    pub clock: Option<DateTime>,
    pub last_clock_tick: u64,
    pub stats: Stats,
    pub dirty: bool,
    pub last_tick: u64,
    pub spinner_phase: u8,
    pub last_periodic_tick: u64,
    pub last_toast_tick: u64,
    pub last_fps_tick: u64,
    pub exit_requested: bool,
    pub redraw_reason: &'static str,
    pub pointer: Pointer,
    pub drag: Option<Drag>,
    pub last_click_ticks: u64,
    pub last_click_x: i32,
    pub last_click_y: i32,
    pub last_click_app: Option<App>,
    pub mouse_seq: u64,
    pub terminal_input: FixedString<69>,
    pub terminal_cursor: usize,
    pub terminal_history: History,
    pub terminal_output: alloc::vec::Vec<FixedString<160>>,
}

/// Mouse pointer position (hotspot) and button mask as seen by the desktop.
#[derive(Clone, Copy)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
    pub buttons: u8,
    pub visible: bool,
}

/// Window drag in progress: title-bar move or corner resize.
#[derive(Clone, Copy)]
pub struct Drag {
    pub app: App,
    pub resize: bool,
    pub start: Rect,
    pub pointer_x: i32,
    pub pointer_y: i32,
}

impl Shell {
    pub fn new() -> Self {
        let now = timer::ticks();
        let mut shell = Self {
            settings: Settings::new(),
            last_settings: Settings::new(),
            wm: Wm::new(),
            glass_cache: alloc::vec![None; MAX_WINDOWS],
            overlay: Overlay::None,
            overlay_anim: 0,
            move_mode: MoveMode::None,
            notifications: [None; MAX_NOTIFICATIONS],
            notif_count: 0,
            unseen: 0,
            toasts: [None; MAX_TOASTS],
            files: FilesState::new(),
            settings_sel: 0,
            monitor_tab: 0,
            clock: rtc::read(),
            last_clock_tick: now,
            stats: Stats::calibrate(),
            dirty: true,
            last_tick: now,
            spinner_phase: 0,
            last_periodic_tick: now,
            last_toast_tick: now,
            last_fps_tick: now,
            exit_requested: false,
            redraw_reason: "init",
            pointer: Pointer {
                x: 640,
                y: 400,
                buttons: 0,
                visible: true,
            },
            drag: None,
            last_click_ticks: 0,
            last_click_x: 0,
            last_click_y: 0,
            last_click_app: None,
            mouse_seq: 0,
            terminal_input: FixedString::new(),
            terminal_cursor: 0,
            terminal_history: History::new(),
            terminal_output: alloc::vec::Vec::new(),
        };
        shell.notify(
            "Desktop ready",
            "Liquid Glass shell online. Press SPACE.",
            Icon::Sparkle,
            LIME,
            true,
            timer::ticks(),
        );
        shell
    }

    pub fn glass_opacity(&self) -> u8 {
        ((u32::from(self.settings.glass) * 255) / 100).clamp(96, 236) as u8
    }

    pub fn accent(&self) -> Color {
        self.settings.accent()
    }

    pub fn is_focused(&self, app: App) -> bool {
        self.wm.focused_app() == Some(app)
    }

    fn clock_label(&self) -> FixedString<10> {
        let mut out = FixedString::new();
        match self.clock {
            Some(clock) => {
                let _ = write!(out, "{:02}:{:02}", clock.hour, clock.minute);
            }
            None => {
                let _ = out.write_str("--:--");
            }
        }
        out
    }

    /// Add a notification to the center and optionally show a toast.
    pub fn notify(
        &mut self,
        title: &str,
        body: &str,
        icon: Icon,
        accent: Color,
        toast: bool,
        now: u64,
    ) {
        let mut n_title = FixedString::new();
        let _ = n_title.write_str(title);
        let mut n_body = FixedString::new();
        let _ = n_body.write_str(body);
        if self.notif_count >= MAX_NOTIFICATIONS {
            for index in 0..MAX_NOTIFICATIONS - 1 {
                self.notifications[index] = self.notifications[index + 1];
            }
            self.notif_count = MAX_NOTIFICATIONS - 1;
        }
        let time = self.clock_label();
        self.notifications[self.notif_count] = Some(Notification {
            title: n_title,
            body: n_body,
            time,
            icon,
            accent,
        });
        self.notif_count += 1;
        self.unseen = self.unseen.saturating_add(1).min(99);
        if toast && !self.settings.dnd {
            let slot = self.toasts.iter().position(|t| t.is_none()).unwrap_or(0);
            self.toasts[slot] = Some(Toast {
                title: n_title,
                body: n_body,
                icon,
                accent,
                born: now,
                ttl: if toast { 220 } else { 360 },
            });
        }
        self.dirty = true;
    }

    fn toast(&mut self, title: &str, body: &str, icon: Icon, now: u64) {
        let accent = self.accent();
        self.notify(title, body, icon, accent, true, now);
    }

    pub fn dismiss_notification(&mut self, index: usize) {
        if index >= self.notif_count {
            return;
        }
        for i in index..self.notif_count - 1 {
            self.notifications[i] = self.notifications[i + 1];
        }
        self.notif_count -= 1;
        self.notifications[self.notif_count] = None;
    }

    pub fn clear_notifications(&mut self) {
        for slot in self.notifications.iter_mut() {
            *slot = None;
        }
        self.notif_count = 0;
        self.unseen = 0;
    }

    fn close_overlay(&mut self) {
        self.overlay = Overlay::None;
        self.overlay_anim = 0;
    }

    fn open_overlay(&mut self, overlay: Overlay) {
        if self.overlay == overlay {
            self.close_overlay();
            return;
        }
        if matches!(overlay, Overlay::Notifications { .. }) {
            self.unseen = 0;
        }
        self.overlay = overlay;
        self.overlay_anim = 0;
        self.dirty = true;
    }

    fn open_app(&mut self, app: App, chrome: &Chrome) {
        let anim = !self.settings.reduced;
        self.wm.open(app, chrome.area, anim);
        if app == App::Files {
            self.files.refresh();
        }
        self.close_overlay();
        if let Some(win) = self.wm.window(app) {
            let r = win.rect;
            console::println_fmt(format_args!(
                "GEMINI-OS:DESKTOP_WINDOW app={} x={} y={} w={} h={}",
                app.name_id(),
                r.x,
                r.y,
                r.w,
                r.h
            ));
        }
        self.dirty = true;
    }

    fn toggle_reduced(&mut self, now: u64) {
        self.settings.reduced = !self.settings.reduced;
        if self.settings.reduced {
            for slot in self.toasts.iter_mut() {
                *slot = None;
            }
        }
        let body = if self.settings.reduced {
            "Blur, shadows and motion disabled"
        } else {
            "Blur, shadows and motion enabled"
        };
        self.toast("Appearance", body, Icon::Sliders, now);
    }

    fn cycle_accent(&mut self, dir: i32, now: u64) {
        let count = Settings::ACCENTS.len() as i32;
        let next = (self.settings.accent_index as i32 + dir).rem_euclid(count) as usize;
        self.settings.accent_index = next;
        let mut body = FixedString::<48>::new();
        let _ = write!(body, "Accent: {}", Settings::ACCENT_NAMES[next]);
        self.toast("Appearance", body.as_str(), Icon::Palette, now);
    }

    fn adjust_glass(&mut self, dir: i32) {
        let next = (i32::from(self.settings.glass) + dir * 4).clamp(50, 90);
        self.settings.glass = next as u8;
    }

    fn toggle_setting(&mut self, row: usize, now: u64) {
        match row {
            2 => self.toggle_reduced(now),
            3 => {
                self.settings.show_fps = !self.settings.show_fps;
                let body = if self.settings.show_fps {
                    "FPS overlay visible in the top bar"
                } else {
                    "FPS overlay hidden"
                };
                self.toast("Desktop", body, Icon::Monitor, now);
            }
            4 => {
                self.settings.use_24h = !self.settings.use_24h;
                let body = if self.settings.use_24h {
                    "Clock set to 24-hour format"
                } else {
                    "Clock set to 12-hour format"
                };
                self.toast("Desktop", body, Icon::Clock, now);
            }
            5 => {
                self.settings.dnd = !self.settings.dnd;
                if self.settings.dnd {
                    for slot in self.toasts.iter_mut() {
                        *slot = None;
                    }
                }
                let body = if self.settings.dnd {
                    "Toasts muted; notifications stay in the center"
                } else {
                    "Toasts enabled"
                };
                self.toast("Notifications", body, Icon::Bell, now);
            }
            _ => {}
        }
    }

    fn adjust_setting(&mut self, row: usize, dir: i32, now: u64) {
        match row {
            0 => self.cycle_accent(dir, now),
            1 => self.adjust_glass(dir),
            _ => self.toggle_setting(row, now),
        }
    }

    fn begin_move(&mut self, resize: bool) {
        if let Some(win) = self.wm.focused() {
            if win.state == WinState::Normal && win.trans == Trans::None {
                self.move_mode = if resize {
                    MoveMode::Resize
                } else {
                    MoveMode::Move
                };
            }
        }
    }

    fn minimize_focused(&mut self) {
        let anim = !self.settings.reduced;
        self.wm.minimize_focused(anim);
        if self.move_mode != MoveMode::None && self.wm.focused_app().is_none() {
            self.move_mode = MoveMode::None;
        }
    }

    fn close_focused(&mut self) {
        let anim = !self.settings.reduced;
        self.wm.close_focused(anim);
        self.move_mode = MoveMode::None;
    }

    // -----------------------------------------------------------------------
    // Mouse
    // -----------------------------------------------------------------------

    fn log_click(&self, target: &str, detail: &str, x: i32, y: i32) {
        console::println_fmt(format_args!(
            "GEMINI-OS:DESKTOP_MOUSE event=click target={} detail={} x={} y={}",
            target, detail, x, y
        ));
    }

    /// Apply mouse movement and button edges from the PS/2 driver. The
    /// pointer is clamped to the framebuffer; a held left button drags the
    /// title bar (move) or the corner grip (resize) of a normal window.
    pub fn handle_mouse(&mut self, fb: &Framebuffer, mouse: input::MouseState) {
        if mouse.seq == self.mouse_seq && mouse.buttons == self.pointer.buttons {
            return;
        }
        self.mouse_seq = mouse.seq;
        let max_x = (fb.width() as i32 - 12).max(0);
        let max_y = (fb.height() as i32 - 18).max(0);
        let left_before = self.pointer.buttons & 1 != 0;
        let new_x = (self.pointer.x + mouse.dx).clamp(0, max_x);
        let new_y = (self.pointer.y + mouse.dy).clamp(0, max_y);
        let moved = new_x != self.pointer.x || new_y != self.pointer.y;
        let buttons_changed = mouse.buttons != self.pointer.buttons;
        self.pointer.x = new_x;
        self.pointer.y = new_y;
        self.pointer.buttons = mouse.buttons;
        let left_now = mouse.buttons & 1 != 0;
        if (mouse.dx != 0 || mouse.dy != 0) && self.drag.is_some() {
            self.update_drag(fb);
        }
        if left_now && !left_before {
            self.mouse_press(fb);
        } else if !left_now && left_before {
            self.mouse_release();
        }
        if moved || buttons_changed || self.drag.is_some() {
            self.dirty = true;
        }
    }

    fn update_drag(&mut self, fb: &Framebuffer) {
        let Some(drag) = self.drag else { return };
        let chrome = panels::chrome(fb);
        let dx = self.pointer.x - drag.pointer_x;
        let dy = self.pointer.y - drag.pointer_y;
        if drag.resize {
            self.wm
                .drag_resize(drag.app, drag.start, dx, dy, chrome.area);
        } else {
            self.wm.drag_move(drag.app, drag.start, dx, dy, chrome.area);
        }
        self.redraw_reason = "drag";
    }

    fn mouse_release(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        let Some(win) = self.wm.window(drag.app) else {
            return;
        };
        let r = win.rect;
        console::println_fmt(format_args!(
            "GEMINI-OS:DESKTOP_MOUSE event=drag_end target={} app={} x={} y={} w={} h={}",
            if drag.resize { "resize" } else { "move" },
            drag.app.name_id(),
            r.x,
            r.y,
            r.w,
            r.h
        ));
    }

    fn mouse_press(&mut self, fb: &Framebuffer) {
        let chrome = panels::chrome(fb);
        let now = timer::ticks();
        let x = self.pointer.x;
        let y = self.pointer.y;
        if self.overlay != Overlay::None {
            let name = self.overlay_name();
            self.mouse_overlay_press(&chrome, x, y, now);
            self.log_click("overlay", name, x, y);
            return;
        }
        // Top bar pills.
        let (quick, bell, power) = panels::topbar_hits(&chrome);
        if quick.contains(x, y) {
            self.open_overlay(Overlay::Quick { sel: 0 });
            self.log_click("quick_button", "topbar", x, y);
            return;
        }
        if bell.contains(x, y) {
            self.open_overlay(Overlay::Notifications { sel: 0 });
            self.log_click("notifications_button", "topbar", x, y);
            return;
        }
        if power.contains(x, y) {
            self.open_overlay(Overlay::Power { sel: 0 });
            self.log_click("power_button", "topbar", x, y);
            return;
        }
        // Dock.
        if let Some(hit) = panels::dock_hit(&chrome, x, y) {
            match hit {
                panels::DockHit::Apps => {
                    self.open_overlay(Overlay::Launcher { sel: 0 });
                    self.log_click("apps_button", "dock", x, y);
                }
                panels::DockHit::App(app) => {
                    let _ = now;
                    self.open_app(app, &chrome);
                    self.log_click("dock_app", app.name_id(), x, y);
                }
            }
            return;
        }
        // Windows, topmost first.
        match self.wm.hit(x, y) {
            WinHit::None => {
                self.drag = None;
                self.log_click("desktop", "none", x, y);
            }
            WinHit::Close(app) => {
                self.wm.focus(app);
                self.close_focused();
                self.log_click("close", app.name_id(), x, y);
            }
            WinHit::Minimize(app) => {
                self.wm.focus(app);
                self.minimize_focused();
                self.log_click("minimize", app.name_id(), x, y);
            }
            WinHit::Maximize(app) => {
                self.wm.focus(app);
                let anim = !self.settings.reduced;
                self.wm.toggle_maximize(chrome.area, anim);
                self.log_click("maximize", app.name_id(), x, y);
            }
            WinHit::Title(app) => {
                self.wm.focus(app);
                let now = timer::ticks();
                let is_double = self.last_click_app == Some(app)
                    && now.saturating_sub(self.last_click_ticks) <= 25
                    && (x - self.last_click_x).abs() <= 6
                    && (y - self.last_click_y).abs() <= 6;
                self.last_click_ticks = now;
                self.last_click_x = x;
                self.last_click_y = y;
                self.last_click_app = Some(app);
                if is_double {
                    let anim = !self.settings.reduced;
                    self.wm.toggle_maximize(chrome.area, anim);
                    self.log_click("double_click_maximize", app.name_id(), x, y);
                } else if let Some(win) = self.wm.window(app) {
                    if win.state == WinState::Normal && win.trans == Trans::None {
                        self.drag = Some(Drag {
                            app,
                            resize: false,
                            start: win.rect,
                            pointer_x: x,
                            pointer_y: y,
                        });
                        self.log_click("drag_start", app.name_id(), x, y);
                    }
                }
            }
            WinHit::Resize(app) => {
                self.wm.focus(app);
                if let Some(win) = self.wm.window(app) {
                    if win.state == WinState::Normal && win.trans == Trans::None {
                        self.drag = Some(Drag {
                            app,
                            resize: true,
                            start: win.rect,
                            pointer_x: x,
                            pointer_y: y,
                        });
                        self.log_click("resize_start", app.name_id(), x, y);
                    }
                }
            }
            WinHit::Content(app) => {
                self.wm.focus(app);
                self.mouse_content_press(&chrome, app, x, y, now);
                self.log_click("content", app.name_id(), x, y);
            }
        }
    }

    fn mouse_content_press(&mut self, chrome: &Chrome, app: App, x: i32, y: i32, now: u64) {
        let Some(win) = self.wm.window(app) else {
            return;
        };
        if win.trans != Trans::None {
            return;
        }
        let area = Wm::content_rect(win.rect);
        match app {
            App::Settings => {
                let Some(click) = apps::settings_click(area, x, y) else {
                    return;
                };
                match click {
                    apps::SettingsClick::Accent(index) => {
                        self.settings.accent_index = index.min(Settings::ACCENTS.len() - 1);
                        let mut body = FixedString::<48>::new();
                        let _ = write!(
                            body,
                            "Accent: {}",
                            Settings::ACCENT_NAMES[self.settings.accent_index]
                        );
                        self.toast("Appearance", body.as_str(), Icon::Palette, now);
                        self.log_click("settings_accent", "row", x, y);
                    }
                    apps::SettingsClick::Glass(value) => {
                        self.settings.glass = value.clamp(50, 90);
                        self.log_click("settings_glass", "row", x, y);
                    }
                    apps::SettingsClick::Row(row) => {
                        self.settings_sel = row;
                        match row {
                            0 => self.cycle_accent(1, now),
                            1 => self.adjust_glass(1),
                            2..=5 => self.toggle_setting(row, now),
                            _ => {
                                self.overlay = Overlay::About;
                                self.overlay_anim = 0;
                            }
                        }
                        console::println_fmt(format_args!(
                            "GEMINI-OS:DESKTOP_MOUSE event=settings_row row={} x={} y={}",
                            row, x, y
                        ));
                    }
                }
            }
            App::Monitor => {
                if let Some(tab) = apps::monitor_tab_at(area, x, y) {
                    self.monitor_tab = tab;
                    console::println_fmt(format_args!(
                        "GEMINI-OS:DESKTOP_MOUSE event=monitor_tab tab={} x={} y={}",
                        tab, x, y
                    ));
                }
            }
            App::Files => {
                if let Some(row) = apps::files_row_at(&self.files, area, y) {
                    if self.files.selected == row {
                        self.files.enter_selected();
                    } else {
                        self.files.selected = row;
                    }
                }
            }
            App::Home => {
                if let Some(target) = apps::home_tile_at(area, x, y) {
                    let _ = now;
                    self.open_app(target, chrome);
                }
            }
            App::Assistant | App::Terminal => {}
        }
    }

    fn mouse_overlay_press(&mut self, chrome: &Chrome, x: i32, y: i32, now: u64) {
        let inside = panels::overlay_panel(self, chrome).is_some_and(|r| r.contains(x, y));
        match self.overlay {
            Overlay::Launcher { .. } => {
                if let Some(index) = panels::launcher_item_at(chrome, x, y) {
                    let app = App::ALL[index.min(App::ALL.len() - 1)];
                    let _ = now;
                    self.open_app(app, chrome);
                    self.log_click("launcher_app", app.name_id(), x, y);
                } else if !inside {
                    self.close_overlay();
                }
            }
            Overlay::Quick { .. } => {
                if let Some(row) = panels::quick_row_at(chrome, x, y) {
                    match row {
                        4 => {
                            if let Some(index) = panels::quick_swatch_at(chrome, x) {
                                self.settings.accent_index = index;
                            } else {
                                self.cycle_accent(1, now);
                            }
                        }
                        5 => {
                            if let Some(value) = panels::quick_slider_value(chrome, x) {
                                self.settings.glass = value;
                            } else {
                                self.adjust_glass(-1);
                            }
                        }
                        6 => {
                            self.close_overlay();
                            let _ = now;
                            self.open_app(App::Settings, chrome);
                        }
                        other => self.adjust_quick(other, 1, now),
                    }
                    console::println_fmt(format_args!(
                        "GEMINI-OS:DESKTOP_MOUSE event=quick_row row={} x={} y={}",
                        row, x, y
                    ));
                } else if !inside {
                    self.close_overlay();
                }
            }
            Overlay::Notifications { .. } => {
                if let Some(index) = panels::notifications_row_at(self, chrome, x, y) {
                    if index < self.notif_count {
                        self.dismiss_notification(index);
                        let total = self.notif_count + 1;
                        self.overlay = Overlay::Notifications {
                            sel: index.min(total - 1),
                        };
                    } else {
                        self.clear_notifications();
                        self.overlay = Overlay::Notifications { sel: 0 };
                    }
                    console::println_fmt(format_args!(
                        "GEMINI-OS:DESKTOP_MOUSE event=notification_row row={} x={} y={}",
                        index, x, y
                    ));
                } else if !inside {
                    self.close_overlay();
                }
            }
            Overlay::Calendar { .. } => {
                if !inside {
                    self.close_overlay();
                }
            }
            Overlay::About => {
                if panels::about_close_rect(chrome).contains(x, y) || !inside {
                    self.close_overlay();
                    self.log_click("about_close", "about", x, y);
                }
            }
            Overlay::Power { sel: _ } => {
                if !inside {
                    self.close_overlay();
                } else if let Some(r) = panels::overlay_panel(self, chrome) {
                    // Row click.
                    let row_h = 38i32;
                    let first_y = r.y + 56;
                    let idx = ((y - first_y) / row_h) as usize;
                    if idx < 4 && x >= r.x + 20 && x <= r.x + (r.w as i32) - 20 {
                        self.power_activate(idx);
                    }
                }
            }
            Overlay::PowerConfirm { action } => {
                if !inside {
                    self.close_overlay();
                } else if let Some(r) = panels::overlay_panel(self, chrome) {
                    let btn_y = r.y + (r.h as i32) - 62;
                    if y >= btn_y && y <= btn_y + 32 {
                        if x >= r.x + 40 && x <= r.x + 160 {
                            self.power_confirm(action);
                        } else if x >= r.x + (r.w as i32) - 160 && x <= r.x + (r.w as i32) - 40 {
                            self.close_overlay();
                        }
                    }
                }
            }
            Overlay::None => {}
        }
    }

    // -----------------------------------------------------------------------
    // Input
    // -----------------------------------------------------------------------

    /// Handle one key event. Returns `true` when the desktop must exit to the
    /// interactive terminal.
    pub fn handle_key(&mut self, fb: &Framebuffer, event: KeyEvent) -> bool {
        let chrome = panels::chrome(fb);
        let now = timer::ticks();
        // 'T' no longer exits the desktop; use the launcher or key '6'.
        self.dirty = true;
        if self.overlay != Overlay::None {
            return self.handle_overlay_key(&chrome, event, now);
        }
        if self.move_mode != MoveMode::None {
            self.handle_move_key(&chrome, event);
            return false;
        }
        if let Some(app) = self.wm.focused_app() {
            match app {
                App::Files => {
                    if self.handle_files_key(event) {
                        return false;
                    }
                }
                App::Settings => {
                    if self.handle_settings_key(event, now) {
                        return self.exit_requested;
                    }
                }
                App::Monitor => {
                    if self.handle_monitor_key(event) {
                        return false;
                    }
                }
                App::Terminal => {
                    if self.handle_terminal_key(event) {
                        return false;
                    }
                }
                _ => {}
            }
        }
        match event {
            KeyEvent::Char(ch) => match ch.to_ascii_lowercase() {
                '1'..='6' => {
                    if let Some(app) = App::from_key(ch) {
                        self.open_app(app, &chrome);
                    }
                }
                ' ' => self.open_overlay(Overlay::Launcher { sel: 0 }),
                'q' => self.open_overlay(Overlay::Quick { sel: 0 }),
                'n' => self.open_overlay(Overlay::Notifications { sel: 0 }),
                'c' => self.open_overlay(Overlay::Calendar { offset: 0 }),
                'i' => self.open_overlay(Overlay::About),
                'p' => self.open_overlay(Overlay::Power { sel: 0 }),
                'f' => {
                    self.settings.show_fps = !self.settings.show_fps;
                    let body = if self.settings.show_fps {
                        "FPS overlay visible in the top bar"
                    } else {
                        "FPS overlay hidden"
                    };
                    self.toast("Desktop", body, Icon::Monitor, now);
                }
                'm' => self.wm.toggle_maximize(chrome.area, !self.settings.reduced),
                'z' => self.minimize_focused(),
                'x' => self.close_focused(),
                'w' => self.begin_move(false),
                'r' => self.begin_move(true),
                _ => {}
            },
            KeyEvent::Enter => self.open_app(App::Home, &chrome),
            KeyEvent::Tab => self.wm.cycle(1),
            KeyEvent::AltTab => self.wm.cycle(1),
            KeyEvent::AltF4 => self.close_focused(),
            KeyEvent::Left => self.wm.cycle(-1),
            KeyEvent::Right => self.wm.cycle(1),
            _ => {}
        }
        false
    }

    fn handle_move_key(&mut self, chrome: &Chrome, event: KeyEvent) {
        let move_step = 12;
        let size_step = 24;
        match event {
            KeyEvent::Left => {
                if self.move_mode == MoveMode::Resize {
                    self.wm.resize_focused(-size_step, 0, chrome.area);
                } else {
                    self.wm.move_focused(-move_step, 0, chrome.area);
                }
            }
            KeyEvent::Right => {
                if self.move_mode == MoveMode::Resize {
                    self.wm.resize_focused(size_step, 0, chrome.area);
                } else {
                    self.wm.move_focused(move_step, 0, chrome.area);
                }
            }
            KeyEvent::Up => {
                if self.move_mode == MoveMode::Resize {
                    self.wm.resize_focused(0, size_step, chrome.area);
                } else {
                    self.wm.move_focused(0, -move_step, chrome.area);
                }
            }
            KeyEvent::Down => {
                if self.move_mode == MoveMode::Resize {
                    self.wm.resize_focused(0, -size_step, chrome.area);
                } else {
                    self.wm.move_focused(0, move_step, chrome.area);
                }
            }
            KeyEvent::Enter | KeyEvent::Escape => {
                self.move_mode = MoveMode::None;
                self.wm.normalize_focused(chrome.area);
            }
            KeyEvent::Tab => {
                self.move_mode = MoveMode::None;
                self.wm.cycle(1);
            }
            _ => {}
        }
    }

    fn handle_files_key(&mut self, event: KeyEvent) -> bool {
        if self.files.rename {
            match event {
                KeyEvent::Enter => self.files.commit_rename(),
                KeyEvent::Escape => self.files.cancel_rename(),
                KeyEvent::Backspace => {
                    let cur = self.files.rename_buf.as_str();
                    if let Some((idx, _)) = cur.char_indices().last() {
                        let mut tmp = FixedString::<32>::new();
                        let _ = tmp.write_str(&cur[..idx]);
                        self.files.rename_buf = tmp;
                    }
                }
                KeyEvent::Char(ch) if self.files.rename_buf.as_str().len() < 29 => {
                    let cur = self.files.rename_buf.as_str();
                    let mut tmp = FixedString::<32>::new();
                    let _ = write!(tmp, "{}{}", cur, ch);
                    self.files.rename_buf = tmp;
                }
                _ => {}
            }
            return true;
        }
        if self.files.confirm_delete {
            match event {
                KeyEvent::Enter | KeyEvent::Char('y') | KeyEvent::Char('Y') => {
                    self.files.confirm_delete_selected();
                }
                KeyEvent::Escape | KeyEvent::Char('n') | KeyEvent::Char('N') => {
                    self.files.cancel_delete();
                }
                _ => {}
            }
            return true;
        }
        match event {
            KeyEvent::Up => {
                if self.files.selected > 0 {
                    self.files.selected -= 1;
                }
                true
            }
            KeyEvent::Down => {
                if self.files.selected + 1 < self.files.count {
                    self.files.selected += 1;
                }
                true
            }
            KeyEvent::Home => {
                self.files.selected = 0;
                true
            }
            KeyEvent::End => {
                self.files.selected = self.files.count.saturating_sub(1);
                true
            }
            KeyEvent::Enter => {
                self.files.enter_selected();
                true
            }
            KeyEvent::Backspace => {
                self.files.go_parent();
                true
            }
            KeyEvent::Delete => {
                self.files.request_delete();
                true
            }
            KeyEvent::Char('r') | KeyEvent::Char('R') => {
                self.files.start_rename();
                true
            }
            KeyEvent::Char('m') | KeyEvent::Char('M') => {
                self.files.create_folder();
                true
            }
            _ => false,
        }
    }

    fn handle_settings_key(&mut self, event: KeyEvent, now: u64) -> bool {
        match event {
            KeyEvent::Up => {
                self.settings_sel = if self.settings_sel == 0 {
                    SETTINGS_ROWS - 1
                } else {
                    self.settings_sel - 1
                };
                true
            }
            KeyEvent::Down => {
                self.settings_sel = (self.settings_sel + 1) % SETTINGS_ROWS;
                true
            }
            KeyEvent::Left => {
                self.adjust_setting(self.settings_sel, -1, now);
                true
            }
            KeyEvent::Right => {
                self.adjust_setting(self.settings_sel, 1, now);
                true
            }
            KeyEvent::Enter | KeyEvent::Char(' ') => {
                match self.settings_sel {
                    0 => self.cycle_accent(1, now),
                    1 => self.adjust_glass(1),
                    2..=5 => self.toggle_setting(self.settings_sel, now),
                    6 => {
                        self.overlay = Overlay::About;
                        self.overlay_anim = 0;
                    }
                    _ => {}
                }
                true
            }
            _ => false,
        }
    }

    fn handle_terminal_key(&mut self, event: KeyEvent) -> bool {
        match event {
            KeyEvent::Char(ch) if ch == '\n' || ch == '\r' => {}
            KeyEvent::Enter => {
                let cmd = self.terminal_input;
                let text = cmd.as_str();
                if !text.trim().is_empty() {
                    // Echo the command.
                    let mut echo = FixedString::<160>::new();
                    let _ = write!(echo, "gemini> {}", text);
                    self.terminal_output.push(echo);
                    // Run it, capturing output.
                    terminal::set_output_target(Some(&mut self.terminal_output));
                    let outcome = terminal::execute(text, &self.terminal_history);
                    terminal::set_output_target(None);
                    match outcome {
                        terminal::Outcome::Clear => self.terminal_output.clear(),
                        terminal::Outcome::Desktop => {
                            let mut msg = FixedString::<160>::new();
                            let _ = msg.write_str("Already in desktop mode.");
                            self.terminal_output.push(msg);
                        }
                        terminal::Outcome::Continue => {}
                    }
                    let _ = self.terminal_history.push(text);
                }
                self.terminal_input = FixedString::new();
                self.terminal_cursor = 0;
                self.dirty = true;
                return true;
            }
            KeyEvent::Backspace => {
                // Remove last char.
                let s = self.terminal_input.as_str();
                if !s.is_empty() {
                    let mut new = FixedString::<69>::new();
                    let _ = new.write_str(&s[..s.len().saturating_sub(1)]);
                    self.terminal_input = new;
                }
                self.dirty = true;
                return true;
            }
            KeyEvent::Char(ch) if (ch.is_ascii_graphic() || ch == ' ') => {
                if self.terminal_input.as_str().len() < 68 {
                    let _ = write!(self.terminal_input, "{}", ch);
                }
                self.dirty = true;
                return true;
            }
            _ => {}
        }
        false
    }

    fn handle_monitor_key(&mut self, event: KeyEvent) -> bool {
        match event {
            KeyEvent::Left | KeyEvent::Up => {
                self.monitor_tab = (self.monitor_tab + 2) % 3;
                true
            }
            KeyEvent::Right | KeyEvent::Down => {
                self.monitor_tab = (self.monitor_tab + 1) % 3;
                true
            }
            _ => false,
        }
    }

    fn handle_overlay_key(&mut self, chrome: &Chrome, event: KeyEvent, now: u64) -> bool {
        match self.overlay {
            Overlay::None => false,
            Overlay::Launcher { sel } => {
                const ITEMS: usize = 5;
                match event {
                    KeyEvent::Escape | KeyEvent::Char(' ') => self.close_overlay(),
                    KeyEvent::Left => {
                        self.overlay = Overlay::Launcher {
                            sel: if sel == 0 { ITEMS - 1 } else { sel - 1 },
                        }
                    }
                    KeyEvent::Right => {
                        self.overlay = Overlay::Launcher {
                            sel: (sel + 1) % ITEMS,
                        }
                    }
                    KeyEvent::Up => {
                        if sel >= 3 {
                            self.overlay = Overlay::Launcher { sel: sel - 3 };
                        }
                    }
                    KeyEvent::Down => {
                        if sel + 3 < ITEMS {
                            self.overlay = Overlay::Launcher { sel: sel + 3 };
                        }
                    }
                    KeyEvent::Enter if sel < App::ALL.len() => {
                        let app = App::ALL[sel];
                        self.open_app(app, chrome);
                    }
                    _ => {}
                }
                false
            }
            Overlay::Quick { sel } => {
                const ROWS: usize = 7;
                match event {
                    KeyEvent::Escape
                    | KeyEvent::Char('q')
                    | KeyEvent::Char('Q')
                    | KeyEvent::Char(' ') => {
                        if matches!(event, KeyEvent::Char(' ')) {
                            self.quick_activate(sel, chrome, now);
                        } else {
                            self.close_overlay();
                        }
                    }
                    KeyEvent::Up => {
                        self.overlay = Overlay::Quick {
                            sel: (sel + ROWS - 1) % ROWS,
                        }
                    }
                    KeyEvent::Down => {
                        self.overlay = Overlay::Quick {
                            sel: (sel + 1) % ROWS,
                        }
                    }
                    KeyEvent::Left => self.adjust_quick(sel, -1, now),
                    KeyEvent::Right => self.adjust_quick(sel, 1, now),
                    KeyEvent::Enter => self.quick_activate(sel, chrome, now),
                    KeyEvent::Char('n') => self.open_overlay(Overlay::Notifications { sel: 0 }),
                    KeyEvent::Char('c') => self.open_overlay(Overlay::Calendar { offset: 0 }),
                    _ => {}
                }
                false
            }
            Overlay::Notifications { sel } => {
                let total = self.notif_count + 1;
                let sel = sel.min(total - 1);
                match event {
                    KeyEvent::Escape | KeyEvent::Char('n') | KeyEvent::Char('N') => {
                        self.close_overlay()
                    }
                    KeyEvent::Up => {
                        self.overlay = Overlay::Notifications {
                            sel: (sel + total - 1) % total,
                        };
                    }
                    KeyEvent::Down => {
                        self.overlay = Overlay::Notifications {
                            sel: (sel + 1) % total,
                        };
                    }
                    KeyEvent::Enter | KeyEvent::Delete => {
                        if self.notif_count == 0 {
                            return false;
                        }
                        if sel < self.notif_count {
                            self.dismiss_notification(sel);
                            let total = self.notif_count + 1;
                            self.overlay = Overlay::Notifications {
                                sel: sel.min(total - 1),
                            };
                        } else {
                            self.clear_notifications();
                            self.overlay = Overlay::Notifications { sel: 0 };
                        }
                    }
                    _ => {}
                }
                false
            }
            Overlay::Calendar { offset } => {
                match event {
                    KeyEvent::Escape | KeyEvent::Char('c') | KeyEvent::Char('C') => {
                        self.close_overlay()
                    }
                    KeyEvent::Left => {
                        self.overlay = Overlay::Calendar {
                            offset: (offset - 1).max(-240),
                        }
                    }
                    KeyEvent::Right => {
                        self.overlay = Overlay::Calendar {
                            offset: (offset + 1).min(240),
                        }
                    }
                    KeyEvent::Up => {
                        self.overlay = Overlay::Calendar {
                            offset: (offset - 12).max(-240),
                        }
                    }
                    KeyEvent::Down => {
                        self.overlay = Overlay::Calendar {
                            offset: (offset + 12).min(240),
                        }
                    }
                    KeyEvent::Enter | KeyEvent::Char(' ') | KeyEvent::Home => {
                        self.overlay = Overlay::Calendar { offset: 0 }
                    }
                    _ => {}
                }
                false
            }
            Overlay::About => {
                if matches!(
                    event,
                    KeyEvent::Escape | KeyEvent::Enter | KeyEvent::Char('i') | KeyEvent::Char(' ')
                ) {
                    self.close_overlay();
                }
                false
            }
            Overlay::Power { sel } => {
                const ITEMS: usize = 4;
                match event {
                    KeyEvent::Escape
                    | KeyEvent::Char('p')
                    | KeyEvent::Char('P')
                    | KeyEvent::Char(' ') => {
                        self.close_overlay();
                    }
                    KeyEvent::Up => {
                        self.overlay = Overlay::Power {
                            sel: (sel + ITEMS - 1) % ITEMS,
                        };
                    }
                    KeyEvent::Down => {
                        self.overlay = Overlay::Power {
                            sel: (sel + 1) % ITEMS,
                        };
                    }
                    KeyEvent::Enter => {
                        self.power_activate(sel);
                    }
                    _ => {}
                }
                false
            }
            Overlay::PowerConfirm { action } => {
                match event {
                    KeyEvent::Escape | KeyEvent::Char('n') | KeyEvent::Char('N') => {
                        self.close_overlay();
                    }
                    KeyEvent::Enter
                    | KeyEvent::Char('y')
                    | KeyEvent::Char('Y')
                    | KeyEvent::Char('s')
                    | KeyEvent::Char('S') => {
                        self.power_confirm(action);
                    }
                    _ => {}
                }
                false
            }
        }
    }

    fn power_activate(&mut self, sel: usize) {
        match sel {
            0 => self.power_confirm(0),
            1 => self.power_confirm(1),
            2 => self.power_confirm(2),
            3 => self.overlay = Overlay::PowerConfirm { action: 3 },
            _ => self.close_overlay(),
        }
    }

    fn power_confirm(&mut self, action: usize) {
        match action {
            0 => {
                self.close_overlay();
                unsafe {
                    core::arch::asm!("cli; hlt", options(nostack, preserves_flags));
                }
                loop {
                    core::hint::spin_loop();
                }
            }
            1 => {
                unsafe {
                    core::arch::asm!("out 0x64, al", in("al") 0xFEu8, options(nostack, preserves_flags));
                }
                loop {
                    unsafe {
                        core::arch::asm!("cli; hlt", options(nostack, preserves_flags));
                    }
                }
            }
            2 => {
                self.close_overlay();
            }
            3 => {
                let _ = fs::with(|fs| {
                    let _ = fs.format();
                    Ok(())
                });
                unsafe {
                    core::arch::asm!("out 0x64, al", in("al") 0xFEu8, options(nostack, preserves_flags));
                }
                loop {
                    unsafe {
                        core::arch::asm!("cli; hlt", options(nostack, preserves_flags));
                    }
                }
            }
            _ => self.close_overlay(),
        }
    }

    fn quick_activate(&mut self, row: usize, chrome: &Chrome, now: u64) {
        match row {
            0..=3 => self.adjust_quick(row, 1, now),
            4 => self.cycle_accent(1, now),
            5 => self.adjust_glass(1),
            6 => {
                self.close_overlay();
                self.open_app(App::Settings, chrome);
            }
            _ => {}
        }
    }

    fn adjust_quick(&mut self, row: usize, dir: i32, now: u64) {
        match row {
            0 => self.toggle_reduced(now),
            1 => self.toggle_setting(3, now),
            2 => self.toggle_setting(4, now),
            3 => self.toggle_setting(5, now),
            4 => self.cycle_accent(dir, now),
            5 => self.adjust_glass(dir),
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Per-tick update and rendering
    // -----------------------------------------------------------------------

    /// Advance timers, animations and periodic app refreshes.
    pub fn update(&mut self, now: u64) {
        if now.saturating_sub(self.last_clock_tick) >= 25 {
            self.last_clock_tick = now;
            let fresh = rtc::read();
            if fresh != self.clock {
                self.clock = fresh;
                self.dirty = true;
            }
        }
        let delta = now.saturating_sub(self.last_tick).clamp(1, 10);
        self.last_tick = now;
        if self.wm.update(delta) {
            self.dirty = true;
            self.redraw_reason = "wm_anim";
        }
        if self.overlay != Overlay::None && self.overlay_anim < 255 {
            let step = ((delta * 255) / 12).clamp(1, 255) as u8;
            self.overlay_anim = self.overlay_anim.saturating_add(step);
            self.dirty = true;
            self.redraw_reason = "overlay_anim";
        }
        // Remove finished toasts.
        for slot in self.toasts.iter_mut() {
            if let Some(toast) = slot {
                if now.saturating_sub(toast.born) >= toast.ttl {
                    *slot = None;
                }
            }
        }
        if self.is_focused(App::Monitor) {
            self.spinner_phase = ((now / 2) % 12) as u8;
            if now.saturating_sub(self.last_periodic_tick) >= 12 {
                self.last_periodic_tick = now;
                self.dirty = true;
                self.redraw_reason = "monitor";
            }
        }
        if self.settings.show_fps && now.saturating_sub(self.last_fps_tick) >= 20 {
            self.last_fps_tick = now;
            self.dirty = true;
            self.redraw_reason = "fps";
        }
    }

    /// True when the shell needs to draw another frame.
    pub fn wants_redraw(&mut self, now: u64) -> bool {
        if self.dirty {
            return true;
        }
        if self.overlay != Overlay::None && self.overlay_anim < 255 {
            self.redraw_reason = "overlay_anim";
            return true;
        }
        if !self.settings.dnd
            && self.toasts.iter().any(|t| t.is_some())
            && now.saturating_sub(self.last_toast_tick) >= 6
        {
            self.last_toast_tick = now;
            self.redraw_reason = "toast";
            return true;
        }
        false
    }

    /// Draw managed windows in z-order. This is a Shell method so window
    /// rendering can reuse per-window glass caches owned by the shell.
    fn draw_windows(&mut self, fb: &Framebuffer) {
        // Drop glass caches for windows that no longer exist.
        for app in App::ALL {
            if self.wm.window(app).is_none() {
                self.glass_cache[app.index()] = None;
            }
        }
        let mut order: [(u32, Option<App>); MAX_WINDOWS] = [(0, None); MAX_WINDOWS];
        for (slot, app) in order.iter_mut().zip(App::ALL) {
            slot.1 = Some(app);
            slot.0 = self.wm.window(app).map_or(0, |w| w.z);
        }
        for i in 1..order.len() {
            let mut j = i;
            while j > 0 && order[j - 1].0 > order[j].0 {
                order.swap(j - 1, j);
                j -= 1;
            }
        }
        let focused = self.wm.focused_app();
        for (_, app) in order {
            let Some(app) = app else { continue };
            let Some(win) = self.wm.window(app).copied() else {
                continue;
            };
            let Some(visual) = win.visual() else { continue };
            super::wm::draw_window(self, fb, &win, &visual, focused == Some(app));
        }
    }

    /// Path of the persisted desktop settings file on GemFS.
    const SETTINGS_PATH: &'static str = "/.desktop.settings";

    /// Load settings from GemFS if a valid file exists. Silently keeps
    /// defaults when there is no disk or the file is missing/corrupt.
    pub fn load_settings(&mut self) {
        let mut buf = alloc::vec![0u8; 64];
        let read = fs::with(|fs| fs.read_file(Self::SETTINGS_PATH, &mut buf));
        let Ok(size) = read else { return };
        if size < 11 {
            return;
        }
        if &buf[0..4] != b"GDS1" {
            return;
        }
        if buf[4] != 1 {
            return;
        }
        self.settings.reduced = buf[5] != 0;
        self.settings.show_fps = buf[6] != 0;
        self.settings.use_24h = buf[7] != 0;
        self.settings.dnd = buf[8] != 0;
        self.settings.accent_index = (buf[9] as usize).min(Settings::ACCENTS.len() - 1);
        self.settings.glass = buf[10].clamp(50, 90);
        self.last_settings = self.settings;
    }

    /// Save current settings to GemFS. Silently ignored without a disk.
    pub fn save_settings(&self) {
        let mut data = [0u8; 11];
        data[0..4].copy_from_slice(b"GDS1");
        data[4] = 1;
        data[5] = if self.settings.reduced { 1 } else { 0 };
        data[6] = if self.settings.show_fps { 1 } else { 0 };
        data[7] = if self.settings.use_24h { 1 } else { 0 };
        data[8] = if self.settings.dnd { 1 } else { 0 };
        data[9] = self.settings.accent_index.min(Settings::ACCENTS.len() - 1) as u8;
        data[10] = self.settings.glass.clamp(50, 90);
        let _ = fs::with(|fs| fs.write_file(Self::SETTINGS_PATH, &data));
    }

    pub fn render(&mut self, fb: &Framebuffer, now: u64) {
        use core::sync::atomic::Ordering;
        super::glass::PANEL_CYCLES.store(0, Ordering::Relaxed);
        super::glass::SHADOW_CYCLES.store(0, Ordering::Relaxed);
        super::wm::TITLE_CYCLES.store(0, Ordering::Relaxed);
        super::wm::CONTENT_CYCLES.store(0, Ordering::Relaxed);
        // Double buffering: compose into the RAM back buffer when the screen
        // fits, then present the finished frame in one row-by-row copy.
        let pixels = fb.width().saturating_mul(fb.height());
        let back = if pixels > 0 && pixels <= BACK_PIXELS {
            // SAFETY: single boot CPU; BACK is a static buffer sized for the
            // largest supported screen and is only used inside render().
            Some(unsafe { fb.with_backing((*BACK.get()).as_mut_ptr().cast::<u8>()) })
        } else {
            None
        };
        let target: &Framebuffer = back.as_ref().unwrap_or(fb);
        let start = rdtsc();
        panels::draw_background(target);
        let t_bg = rdtsc();
        self.draw_windows(target);
        let t_wm = rdtsc();
        panels::draw_topbar(self, target, now);
        let t_top = rdtsc();
        panels::draw_dock(self, target, now);
        let t_dock = rdtsc();
        panels::draw_toasts(self, target, now);
        let t_toast = rdtsc();
        panels::draw_overlay(self, target, now);
        let t_ov = rdtsc();
        panels::draw_hint(self, target);
        if self.pointer.visible {
            panels::draw_cursor(target, self.pointer.x, self.pointer.y);
        }
        if let Some(back_fb) = &back {
            fb.present_from(back_fb);
        }
        let end = rdtsc();
        let cycles = end.saturating_sub(start);
        self.stats.record_frame(cycles, now);
        self.dirty = false;
        let s = &self.stats;
        if s.frames <= 48 || s.frames % 8 == 0 {
            console::println_fmt(format_args!(
                "GEMINI-OS:DESKTOP_FRAME n={} ms_x10={} avg_ms_x10={} fps={} cpu_pct={} mode={} overlay={} reason={}",
                s.frames,
                s.last_frame_ms_x10,
                s.avg_frame_ms_x10,
                s.fps,
                s.cpu_pct,
                if self.settings.reduced {
                    "reduced"
                } else {
                    "full"
                },
                self.overlay_name(),
                self.redraw_reason
            ));
        }
        if s.frames <= 6 {
            let per = s.cycles_per_ms.max(1);
            let ms_x10 = |c: u64| c.saturating_mul(10) / per;
            console::println_fmt(format_args!(
                "GEMINI-OS:DESKTOP_PROFILE n={} bg={} wm={} top={} dock={} toast={} overlay={} hint={} gpanel={} gshadow={} wtitle={} wcontent={}",
                s.frames,
                ms_x10(t_bg - start),
                ms_x10(t_wm - t_bg),
                ms_x10(t_top - t_wm),
                ms_x10(t_dock - t_top),
                ms_x10(t_toast - t_dock),
                ms_x10(t_ov - t_toast),
                ms_x10(end - t_ov),
                ms_x10(super::glass::PANEL_CYCLES.load(Ordering::Relaxed)),
                ms_x10(super::glass::SHADOW_CYCLES.load(Ordering::Relaxed)),
                ms_x10(super::wm::TITLE_CYCLES.load(Ordering::Relaxed)),
                ms_x10(super::wm::CONTENT_CYCLES.load(Ordering::Relaxed))
            ));
        }
    }

    fn overlay_name(&self) -> &'static str {
        match self.overlay {
            Overlay::None => "none",
            Overlay::Launcher { .. } => "launcher",
            Overlay::Quick { .. } => "quick",
            Overlay::Notifications { .. } => "notifications",
            Overlay::Calendar { .. } => "calendar",
            Overlay::About => "about",
            Overlay::Power { .. } => "power",
            Overlay::PowerConfirm { .. } => "power",
        }
    }

    pub fn uptime_string(&self) -> FixedString<10> {
        let mut out = FixedString::new();
        let mut buf = [0u8; 8];
        let text = fmt_uptime(timer::ticks(), &mut buf);
        let _ = out.write_str(text);
        out
    }
}
