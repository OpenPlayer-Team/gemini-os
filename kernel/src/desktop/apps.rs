//! Application surfaces rendered inside glass windows: Dashboard, Files,
//! System Monitor, Settings and AI Assistant. Every value shown comes from
//! kernel state (PMM, heap, PIT, RTC, GemFS, e1000, IPC); nothing is faked.

use core::fmt::Write as _;

use gemini_framebuffer::{Color, Framebuffer, text_width};
use gemini_fs::format_mode;

use crate::bootlog::FixedString;
use crate::design::*;
use crate::net;
use crate::ui::{self, Icon};
use crate::{disk, fs, heap, ipc, pmm, proc, timer};

use super::state::{
    self, App, FilesState, FsStatus, SETTINGS_ROWS, SETTINGS_SECTIONS, Settings, Shell,
};
use super::wm::Rect;

/// Short status label shown in each window title bar.
pub fn status(shell: &Shell, app: App) -> (&'static str, Color) {
    match app {
        App::Home => ("READY", LIME),
        App::Files => match shell.files.status {
            FsStatus::NoDisk => ("NO VOLUME", AMBER),
            FsStatus::NotFormatted => ("UNFORMATTED", AMBER),
            FsStatus::IoError => ("ERROR", RED),
            FsStatus::Ready { .. } => ("VOLUME ONLINE", CYAN),
        },
        App::Monitor => ("LIVE", VIOLET),
        App::Settings => {
            let s = &shell.settings;
            if s.reduced {
                ("REDUCED EFFECTS", AMBER)
            } else if s.accent_index != 0
                || s.glass != Settings::DEFAULT_GLASS
                || s.show_fps
                || !s.use_24h
                || s.dnd
            {
                ("CUSTOM", AMBER)
            } else {
                ("DEFAULT", AMBER)
            }
        }
        App::Assistant => ("INACTIVE", AMBER),
        App::Terminal => ("READY", LIME),
    }
}

/// Draw the application content inside `area` (already clipped to the window).
pub fn draw(shell: &Shell, fb: &Framebuffer, app: App, area: Rect, focused: bool) {
    if area.w < 80 || area.h < 60 {
        return;
    }
    match app {
        App::Home => draw_home(shell, fb, area),
        App::Files => draw_files(shell, fb, area),
        App::Monitor => draw_monitor(shell, fb, area, focused),
        App::Settings => draw_settings(shell, fb, area),
        App::Assistant => draw_assistant(shell, fb, area),
        App::Terminal => draw_terminal(shell, fb, area),
    }
}

/// Pair of left label and right value inside a card row.
fn pair(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    label: &str,
    value: &str,
    value_color: Color,
) {
    let max_label = (w.saturating_sub(text_width(value, 1) + 16)) / 8;
    fb.draw_text(x, y, ui::fit_text(label, max_label), MUTED, 1);
    ui::text_right(fb, x + w as isize, y, value, value_color, 1);
}

fn fmt_kb(bytes: u64) -> FixedString<16> {
    let mut out = FixedString::new();
    let _ = write!(out, "{} KB", bytes / 1024);
    out
}

fn fmt_mb_kb(bytes: u64) -> FixedString<20> {
    let mut out = FixedString::new();
    if bytes >= 1024 * 1024 {
        let _ = write!(
            out,
            "{}.{} MB",
            bytes / (1024 * 1024),
            (bytes % (1024 * 1024)) * 10 / (1024 * 1024)
        );
    } else {
        let _ = write!(out, "{} KB", bytes / 1024);
    }
    out
}

fn fmt_ms(ms_x10: u32) -> FixedString<16> {
    let mut out = FixedString::new();
    let _ = write!(out, "{}.{} ms", ms_x10 / 10, ms_x10 % 10);
    out
}

/// Draw a card headline at scale 2, or scale 1 when the card is narrow.
fn stat_value(fb: &Framebuffer, x: isize, y: isize, max_w: usize, text: &str) {
    let scale = if text_width(text, 2) <= max_w { 2 } else { 1 };
    fb.draw_text(x, y, text, TEXT, scale);
}

/// Single caption line inside a card, truncated to the card width.
fn stat_line(fb: &Framebuffer, x: isize, y: isize, max_w: usize, text: &str, color: Color) {
    fb.draw_text(x, y, ui::fit_text(text, max_w / 8), color, 1);
}

// ---------------------------------------------------------------------------
// Dashboard (Home)
// ---------------------------------------------------------------------------

fn greeting(clock: Option<crate::rtc::DateTime>) -> &'static str {
    match clock {
        Some(c) => match c.hour {
            5..=11 => "Good morning.",
            12..=17 => "Good afternoon.",
            18..=22 => "Good evening.",
            _ => "Good night.",
        },
        None => "Welcome back.",
    }
}

fn draw_home(shell: &Shell, fb: &Framebuffer, area: Rect) {
    let x = area.x as isize;
    let y = area.y as isize;
    let w = area.w;
    let accent = shell.accent();

    fb.draw_text(x, y + 2, greeting(shell.clock), TEXT, 3);
    let date = state::format_date_long(shell.clock);
    fb.draw_text(x, y + 36, date.as_str(), MUTED, 1);

    // Right cluster: online chip + uptime.
    let chip_w = text_width("SYSTEM ONLINE", 1) as isize + 18;
    ui::chip(
        fb,
        x + w as isize - chip_w,
        y + 4,
        "SYSTEM ONLINE",
        BG,
        LIME,
        28,
    );
    let up = shell.uptime_string();
    let mut up_line = FixedString::<32>::new();
    let _ = write!(up_line, "Uptime {}", up.as_str());
    ui::text_right(fb, x + w as isize, y + 34, up_line.as_str(), MUTED, 1);

    // Quick launch tiles.
    let tiles_y = y + 66;
    let gap = 12usize;
    let tile_w = (w.saturating_sub(gap * 3)) / 4;
    let tile_h = 92usize;
    let tiles = [
        ("Files", "Browse storage", App::Files),
        ("Monitor", "Live metrics", App::Monitor),
        ("Settings", "Personalize", App::Settings),
        ("Assistant", "Provider status", App::Assistant),
    ];
    for (index, (title, desc, app)) in tiles.iter().enumerate() {
        let tx = x + (index * (tile_w + gap)) as isize;
        let tile_accent = app.accent();
        ui::card(fb, tx, tiles_y, tile_w, tile_h, TILE_RADIUS);
        fb.fill_round_rect_alpha(
            tx + 1,
            tiles_y + 12,
            3,
            tile_h.saturating_sub(24),
            1,
            tile_accent,
            210,
        );
        ui::icon_tile(fb, tx + 14, tiles_y + 13, 32, app.icon(), tile_accent, 44);
        let text_x = tx + 54;
        let name_chars = tile_w.saturating_sub(64) / 8;
        fb.draw_text(
            text_x,
            tiles_y + 15,
            ui::fit_text(title, name_chars),
            TEXT,
            1,
        );
        fb.draw_text(
            text_x,
            tiles_y + 33,
            ui::fit_text(desc, name_chars),
            MUTED,
            1,
        );
        let mut key_buf = [0u8; 2];
        let key_text = app.key().encode_utf8(&mut key_buf);
        ui::keycap(fb, tx + 14, tiles_y + 60, key_text, tile_accent);
        fb.draw_text(tx + 40, tiles_y + 66, "OPEN", DIM, 1);
    }

    // Bottom cards: system status + shortcuts.
    let bottom_y = tiles_y + tile_h as isize + 14;
    let bottom_h = (area.bottom() as isize - 6) - bottom_y;
    if bottom_h < 90 {
        return;
    }
    let bh = bottom_h as usize;
    let left_w = (w.saturating_sub(12)) * 56 / 100;
    let right_w = w.saturating_sub(12 + left_w);
    let right_x = x + (left_w + 12) as isize;

    ui::card(fb, x, bottom_y, left_w, bh, CARD_RADIUS);
    ui::section_label(fb, x + 16, bottom_y + 13, "SYSTEM STATUS", accent);

    let inner_x = x + 16;
    let inner_w = left_w.saturating_sub(32);
    let mut ry = bottom_y + 36;
    let limit = bottom_y + bh as isize - 10;
    if ry + 16 < limit {
        let up = shell.uptime_string();
        pair(fb, inner_x, ry, inner_w, "Uptime", up.as_str(), TEXT);
        ry += 22;
    }
    if ry + 36 < limit {
        let pmm_stats = pmm::stats();
        let mut value = FixedString::<32>::new();
        let _ = write!(
            value,
            "{} / {} MB",
            pmm_stats.used_frames as u64 / 256,
            pmm_stats.frame_count as u64 / 256
        );
        pair(
            fb,
            inner_x,
            ry,
            inner_w,
            "Physical memory",
            value.as_str(),
            TEXT,
        );
        let pct = if pmm_stats.frame_count > 0 {
            ((pmm_stats.used_frames as u64 * 255) / pmm_stats.frame_count as u64).min(255) as u8
        } else {
            0
        };
        ui::progress(fb, inner_x, ry + 17, inner_w, 6, pct, accent);
        ry += 34;
    }
    if ry + 36 < limit {
        let hs = heap::stats();
        let value = fmt_mb_kb(hs.used_bytes as u64);
        let mut label = FixedString::<32>::new();
        let _ = write!(label, "Kernel heap ({} allocs)", hs.live_allocations);
        pair(
            fb,
            inner_x,
            ry,
            inner_w,
            label.as_str(),
            value.as_str(),
            TEXT,
        );
        let pct = if hs.total_bytes > 0 {
            ((hs.used_bytes as u64 * 255) / hs.total_bytes as u64).min(255) as u8
        } else {
            0
        };
        ui::progress(fb, inner_x, ry + 17, inner_w, 6, pct, VIOLET);
        ry += 34;
    }
    if ry + 16 < limit {
        let storage = if disk::available() {
            "ATA disk detected"
        } else {
            "No ATA disk"
        };
        pair(
            fb,
            inner_x,
            ry,
            inner_w,
            "Storage",
            storage,
            if disk::available() { TEXT } else { MUTED },
        );
        ry += 22;
    }
    if ry + 16 < limit {
        let (net_text, color) = match net::status() {
            Some(status) if status.link_up => ("e1000 link up", GREEN),
            Some(_) => ("e1000 link down", AMBER),
            None => ("No NIC detected", MUTED),
        };
        pair(fb, inner_x, ry, inner_w, "Network", net_text, color);
    }

    ui::card(fb, right_x, bottom_y, right_w, bh, CARD_RADIUS);
    ui::section_label(fb, right_x + 16, bottom_y + 13, "SHORTCUTS", accent);
    let shortcuts: [(&str, &str); 9] = [
        ("SPACE", "Apps launcher"),
        ("TAB", "Switch windows"),
        ("W", "Move window"),
        ("R", "Resize window"),
        ("M", "Maximize / restore"),
        ("Z", "Minimize window"),
        ("X", "Close window"),
        ("Q", "Quick settings"),
        ("C", "Calendar"),
    ];
    let mut sy = bottom_y + 34;
    for (key, label) in shortcuts {
        if sy + 20 >= limit {
            break;
        }
        let kw = ui::keycap(fb, right_x + 16, sy, key, accent);
        fb.draw_text(right_x + 16 + kw as isize + 8, sy + 6, label, MUTED, 1);
        sy += 24;
    }
}

// ---------------------------------------------------------------------------
// Files (real GemFS browser)
// ---------------------------------------------------------------------------

fn fmt_size(size: u32) -> FixedString<12> {
    let mut out = FixedString::new();
    if size >= 1024 * 1024 {
        let _ = write!(
            out,
            "{}.{} MB",
            size / (1024 * 1024),
            (size % (1024 * 1024)) * 10 / (1024 * 1024)
        );
    } else if size >= 1024 {
        let _ = write!(out, "{}.{} KB", size / 1024, (size % 1024) * 10 / 1024);
    } else {
        let _ = write!(out, "{} B", size);
    }
    out
}

fn draw_files(shell: &Shell, fb: &Framebuffer, area: Rect) {
    let x = area.x as isize;
    let y = area.y as isize;
    let w = area.w;
    let bottom = area.bottom() as isize - 6;
    let files = &shell.files;

    // Path field + volume chip.
    let field_w = w.saturating_sub(180);
    ui::input_field(fb, x, y, field_w, files.path.as_str(), CYAN, false);
    let (tag, tag_color) = match files.status {
        FsStatus::Ready { .. } => ("GEMFS V1", CYAN),
        FsStatus::NoDisk => ("NO DISK", AMBER),
        FsStatus::NotFormatted => ("UNFORMATTED", AMBER),
        FsStatus::IoError => ("ERROR", RED),
    };
    let tag_w = text_width(tag, 1) as isize + 18;
    ui::chip(fb, x + w as isize - tag_w, y + 6, tag, BG, tag_color, 26);

    let table_y = y + 44;
    let header_h = 24usize;
    let footer_h = 26usize;
    let body_y = table_y + header_h as isize + 4;
    let body_h = (bottom - footer_h as isize - body_y).max(40) as usize;

    // Table header.
    fb.draw_text(x + 14, table_y + 6, "NAME", DIM, 1);
    ui::text_right(fb, x + w as isize - 150, table_y + 6, "SIZE", DIM, 1);
    ui::text_right(fb, x + w as isize - 12, table_y + 6, "MODE", DIM, 1);
    fb.fill_round_rect_alpha(
        x,
        table_y + header_h as isize,
        w,
        1,
        0,
        Color::rgb(255, 255, 255),
        30,
    );

    match files.status {
        FsStatus::Ready {
            free_blocks,
            data_blocks,
            free_inodes,
            inode_count,
            ..
        } => {
            ui::card(
                fb,
                x,
                body_y,
                w,
                body_h.min((area.h.saturating_sub(104)).max(60)),
                CARD_RADIUS,
            );
            let row_h = 28usize;
            let visible = ((body_h.saturating_sub(16)) / row_h).max(1);
            let scroll = if files.selected >= visible {
                files.selected + 1 - visible
            } else {
                0
            };
            if files.count == 0 {
                ui::text_center(
                    fb,
                    x + (w / 2) as isize,
                    body_y + 28,
                    "Empty directory",
                    MUTED,
                    1,
                );
            }
            for row in 0..files.count.min(visible) {
                let index = scroll + row;
                if index >= files.count {
                    break;
                }
                let entry = files.entries[index];
                let ry = body_y + 8 + (row * row_h) as isize;
                let selected = index == files.selected;
                ui::row_highlight(
                    fb,
                    x + 8,
                    ry,
                    w.saturating_sub(16),
                    row_h - 2,
                    CYAN,
                    selected,
                );
                let is_dir = entry.kind == gemini_fs::KIND_DIR;
                let icon = if is_dir { Icon::Folder } else { Icon::File };
                ui::draw_icon(
                    fb,
                    icon,
                    x + 20,
                    ry + 6,
                    16,
                    if is_dir { CYAN } else { VIOLET },
                );
                let name_cap = (w.saturating_sub(360)) / 8;
                fb.draw_text(
                    x + 44,
                    ry + 9,
                    ui::fit_text(entry.name.as_str(), name_cap.max(4)),
                    if selected { TEXT } else { MUTED },
                    1,
                );
                let size = if is_dir {
                    let mut dir_label = FixedString::<12>::new();
                    let _ = dir_label.write_str("<DIR>");
                    dir_label
                } else {
                    fmt_size(entry.size)
                };
                ui::text_right(
                    fb,
                    x + w as isize - 150,
                    ry + 9,
                    size.as_str(),
                    if is_dir { CYAN } else { MUTED },
                    1,
                );
                let mode = format_mode(entry.kind, entry.mode);
                let mode_text = core::str::from_utf8(&mode).unwrap_or("?");
                ui::text_right(fb, x + w as isize - 12, ry + 9, mode_text, DIM, 1);
            }
            // Footer: volume facts + key hints.
            let fy = bottom - footer_h as isize;
            let mut info = FixedString::<72>::new();
            let _ = write!(
                info,
                "{} items  |  {} / {} blocks free  |  {} / {} inodes free",
                files.count, free_blocks, data_blocks, free_inodes, inode_count
            );
            fb.draw_text(x, fy + 8, ui::fit_text(info.as_str(), w / 8), MUTED, 1);
        }
        other => {
            let banner_h = body_h.clamp(180, 300);
            let (title, line1, line2, accent) = match other {
                FsStatus::NoDisk => (
                    "No ATA drive detected",
                    "GemFS needs an ATA disk on the primary master.",
                    "Attach a disk, then press T to open the terminal and run 'format'.",
                    AMBER,
                ),
                FsStatus::NotFormatted => (
                    "Volume is not formatted",
                    "The ATA disk has no GemFS volume yet.",
                    "Press T to open the terminal, then run 'format'.",
                    AMBER,
                ),
                _ => (
                    "Filesystem read error",
                    "GemFS could not read the current directory.",
                    "Check the disk, then reopen the Files window.",
                    RED,
                ),
            };
            ui::error_banner(fb, x, body_y, w, banner_h, title, line1, line2, accent);
            let fy = bottom - footer_h as isize;
            fb.draw_text(
                x,
                fy + 8,
                "Press T for the terminal: format, ls, cat, write, mkdir and rm.",
                DIM,
                1,
            );
        }
    }

    // Delete confirmation overlay.
    if files.confirm_delete && matches!(files.status, FsStatus::Ready { .. }) {
        let fy = bottom - footer_h as isize - 34;
        ui::card_tinted(fb, x, fy, w, 30, 8, RED, 40, 180);
        let name = files.entries[files.selected.min(files.count.saturating_sub(1))]
            .name
            .as_str();
        let mut msg = FixedString::<64>::new();
        let _ = write!(msg, "Delete {}?  Y/ENTER confirm, N/ESC cancel", name);
        fb.draw_text(
            x + 12,
            fy + 9,
            ui::fit_text(msg.as_str(), (w.saturating_sub(24)) / 8),
            TEXT,
            1,
        );
    }

    // Rename input.
    if files.rename && matches!(files.status, FsStatus::Ready { .. }) {
        let fy = bottom - footer_h as isize - 34;
        ui::card_tinted(fb, x, fy, w, 30, 8, CYAN, 40, 180);
        ui::input_field(
            fb,
            x + 8,
            fy + 2,
            w.saturating_sub(16),
            files.rename_buf.as_str(),
            CYAN,
            true,
        );
    }

    // Key hints (right side of the footer when a volume is mounted).
    if matches!(files.status, FsStatus::Ready { .. }) {
        let fy = bottom - footer_h as isize;
        let mut hx = x + w as isize;
        for (key, label) in [
            ("BS", "up"),
            ("ENTER", "open"),
            ("DEL", "delete"),
            ("M", "new folder"),
            ("R", "rename"),
        ] {
            let lw = text_width(label, 1) as isize;
            hx -= lw;
            fb.draw_text(hx, fy + 8, label, MUTED, 1);
            hx -= 6;
            let kw = ui::keycap(fb, hx, fy + 2, key, CYAN) as isize;
            hx -= kw + 12;
        }
    }
}

// ---------------------------------------------------------------------------
// System Monitor
// ---------------------------------------------------------------------------

fn draw_monitor(shell: &Shell, fb: &Framebuffer, area: Rect, focused: bool) {
    let x = area.x as isize;
    let y = area.y as isize;
    let w = area.w;
    let accent = shell.accent();
    let tabs = ["OVERVIEW", "NETWORK", "STORAGE"];
    let total = ui::tabs(fb, x, y, &tabs, shell.monitor_tab % 3, accent) as isize;
    // Live activity spinner.
    if !shell.settings.reduced {
        ui::spinner(
            fb,
            x as f32 + total as f32 + 22.0,
            y as f32 + 16.0,
            7.5,
            shell.spinner_phase,
            accent,
        );
    }
    fb.draw_text(
        x + total + 38,
        y + 12,
        "LIVE",
        if focused { accent } else { MUTED },
        1,
    );
    ui::text_right(fb, x + w as isize, y + 12, "LEFT/RIGHT switch tab", DIM, 1);

    let body_y = y + 46;
    let body_h = (area.bottom() as isize - 8 - body_y).max(80) as usize;
    match shell.monitor_tab % 3 {
        1 => draw_monitor_network(fb, x, body_y, w, body_h),
        2 => draw_monitor_storage(shell, fb, x, body_y, w, body_h),
        _ => draw_monitor_overview(shell, fb, x, body_y, w, body_h),
    }
}

fn stat_card(fb: &Framebuffer, x: isize, y: isize, w: usize, h: usize, title: &str, accent: Color) {
    ui::card(fb, x, y, w, h, CARD_RADIUS);
    ui::section_label(fb, x + 14, y + 12, title, accent);
    fb.fill_round_rect_alpha(x + 14, y + 25, 24, 2, 1, accent, 200);
}

fn draw_monitor_overview(shell: &Shell, fb: &Framebuffer, x: isize, y: isize, w: usize, h: usize) {
    let gap = 12usize;
    let card_w = (w.saturating_sub(gap * 2)) / 3;
    let card_h = (h.saturating_sub(gap)) / 2;
    let stats = &shell.stats;
    let accent = shell.accent();
    let pmm_stats = pmm::stats();
    let heap_stats = heap::stats();

    let text_w = card_w.saturating_sub(28);

    // 1. Frame time.
    stat_card(fb, x, y, card_w, card_h, "FRAME TIME", LIME);
    let avg = fmt_ms(stats.avg_frame_ms_x10);
    stat_value(fb, x + 14, y + 38, text_w, avg.as_str());
    let last = fmt_ms(stats.last_frame_ms_x10);
    let mut line = FixedString::<40>::new();
    let _ = write!(line, "last {}", last.as_str());
    stat_line(fb, x + 14, y + 66, text_w, line.as_str(), MUTED);
    let mut line = FixedString::<40>::new();
    let _ = write!(
        line,
        "ceiling {} fps",
        10_000u32.checked_div(stats.avg_frame_ms_x10).unwrap_or(0)
    );
    stat_line(fb, x + 14, y + 82, text_w, line.as_str(), MUTED);
    let mut line = FixedString::<48>::new();
    let _ = write!(
        line,
        "TSC {}",
        if stats.tsc_ok {
            "calibrated"
        } else {
            "fallback"
        }
    );
    stat_line(fb, x + 14, y + 98, text_w, line.as_str(), DIM);

    // 2. Render rate.
    let x2 = x + (card_w + gap) as isize;
    stat_card(fb, x2, y, card_w, card_h, "RENDER RATE", CYAN);
    let mut fps = FixedString::<24>::new();
    if stats.fps == 0 {
        let _ = fps.write_str("-- fps");
    } else {
        let _ = write!(fps, "{} fps", stats.fps);
    }
    stat_value(fb, x2 + 14, y + 38, text_w, fps.as_str());
    let mut line = FixedString::<40>::new();
    let _ = write!(line, "ceiling {} fps", stats.fps_cap);
    stat_line(fb, x2 + 14, y + 66, text_w, line.as_str(), MUTED);
    let mut line = FixedString::<40>::new();
    let _ = write!(line, "GUI CPU load {}%", stats.cpu_pct);
    stat_line(fb, x2 + 14, y + 82, text_w, line.as_str(), MUTED);
    let mut line = FixedString::<40>::new();
    let _ = write!(line, "{} frames drawn", stats.frames);
    stat_line(fb, x2 + 14, y + 98, text_w, line.as_str(), DIM);

    // 3. Memory.
    let x3 = x + ((card_w + gap) * 2) as isize;
    stat_card(fb, x3, y, card_w, card_h, "MEMORY", VIOLET);
    let mut mem = FixedString::<32>::new();
    let _ = write!(
        mem,
        "{} / {} MB",
        pmm_stats.used_frames as u64 / 256,
        pmm_stats.frame_count as u64 / 256
    );
    stat_value(fb, x3 + 14, y + 38, text_w, mem.as_str());
    let pct = if pmm_stats.frame_count > 0 {
        ((pmm_stats.used_frames as u64 * 255) / pmm_stats.frame_count as u64).min(255) as u8
    } else {
        0
    };
    if card_w > 60 {
        ui::progress(fb, x3 + 14, y + 66, card_w - 28, 8, pct, VIOLET);
    }
    let mut line = FixedString::<40>::new();
    let _ = write!(line, "{} free frames", pmm_stats.free_frames);
    stat_line(fb, x3 + 14, y + 82, text_w, line.as_str(), MUTED);
    stat_line(fb, x3 + 14, y + 98, text_w, "4 KiB frames, bitmap PMM", DIM);

    // 4. Frame history graph.
    let y2 = y + (card_h + gap) as isize;
    stat_card(fb, x, y2, card_w, card_h, "FRAME HISTORY", accent);
    let graph_x = x + 14;
    let graph_y = y2 + 38;
    let graph_w = card_w.saturating_sub(28);
    let graph_h = card_h.saturating_sub(74);
    if graph_w > 20 && graph_h > 14 {
        fb.fill_round_rect_alpha(
            graph_x,
            graph_y,
            graph_w,
            graph_h,
            6,
            Color::rgb(0, 0, 0),
            60,
        );
        let peak = stats.history_peak().max(600) as u32;
        let slots = stats.history.len();
        let bar_w = (graph_w / slots).max(1);
        let len = stats.history_len;
        for back in 0..len {
            let value = u32::from(stats.history_back(back));
            let bar_h = ((value * graph_h as u32) / peak).max(1) as usize;
            let bx = graph_x + graph_w as isize - ((back as isize + 1) * bar_w as isize);
            if bx < graph_x {
                break;
            }
            let by = graph_y + graph_h as isize - bar_h as isize;
            let color = if back == 0 {
                accent
            } else {
                lerp_color(accent, GLASS_TINT, 90)
            };
            fb.fill_round_rect(bx, by, bar_w.saturating_sub(1).max(1), bar_h, 1, color);
        }
        // 60 fps reference line (16.6 ms).
        let ref_y = graph_y + graph_h as isize
            - ((167 * graph_h as isize) / peak as isize).min(graph_h as isize);
        fb.fill_round_rect_alpha(graph_x, ref_y, graph_w, 1, 0, Color::rgb(255, 255, 255), 46);
    }
    let mut line = FixedString::<48>::new();
    let peak_ms = fmt_ms(stats.history_peak() as u32);
    let _ = write!(
        line,
        "peak {} over {} frames",
        peak_ms.as_str(),
        stats.history_len
    );
    stat_line(
        fb,
        x + 14,
        y2 + card_h as isize - 20,
        text_w,
        line.as_str(),
        DIM,
    );

    // 5. Kernel.
    stat_card(fb, x2, y2, card_w, card_h, "KERNEL", accent);
    let mut ry = y2 + 38;
    let row_h = 17;
    let up = shell.uptime_string();
    pair(
        fb,
        x2 + 14,
        ry,
        card_w.saturating_sub(28),
        "Clock",
        up.as_str(),
        TEXT,
    );
    ry += row_h;
    let mut ticks = FixedString::<32>::new();
    let _ = write!(ticks, "{} ticks (100 Hz)", timer::ticks());
    pair(
        fb,
        x2 + 14,
        ry,
        card_w.saturating_sub(28),
        "PIT",
        ticks.as_str(),
        TEXT,
    );
    ry += row_h;
    let mut tsc = FixedString::<32>::new();
    let _ = write!(tsc, "{} MHz", stats.cycles_per_ms / 1000);
    pair(
        fb,
        x2 + 14,
        ry,
        card_w.saturating_sub(28),
        "TSC",
        tsc.as_str(),
        TEXT,
    );
    ry += row_h;
    let hk = fmt_kb(heap_stats.used_bytes as u64);
    let mut ht = FixedString::<24>::new();
    let _ = write!(
        ht,
        "{} / {} KB",
        hk.as_str().trim_end_matches(" KB"),
        heap_stats.total_bytes as u64 / 1024
    );
    pair(
        fb,
        x2 + 14,
        ry,
        card_w.saturating_sub(28),
        "Heap",
        ht.as_str(),
        TEXT,
    );
    ry += row_h;
    let mut line = FixedString::<40>::new();
    let _ = write!(
        line,
        "avg frame {}",
        fmt_ms(stats.avg_frame_ms_x10).as_str()
    );
    pair(
        fb,
        x2 + 14,
        ry,
        card_w.saturating_sub(28),
        "Frame",
        line.as_str(),
        MUTED,
    );

    // 6. Pipeline / session.
    let x3b = x3;
    stat_card(fb, x3b, y2, card_w, card_h, "PIPELINE", accent);
    let mut ry = y2 + 38;
    let mode = if shell.settings.reduced {
        "Reduced effects"
    } else {
        "Liquid Glass"
    };
    pair(
        fb,
        x3b + 14,
        ry,
        card_w.saturating_sub(28),
        "Mode",
        mode,
        TEXT,
    );
    ry += row_h;
    pair(
        fb,
        x3b + 14,
        ry,
        card_w.saturating_sub(28),
        "Backdrop",
        if shell.settings.reduced {
            "off"
        } else {
            "blur on"
        },
        TEXT,
    );
    ry += row_h;
    pair(
        fb,
        x3b + 14,
        ry,
        card_w.saturating_sub(28),
        "Shadows",
        if shell.settings.reduced {
            "off"
        } else {
            "soft"
        },
        TEXT,
    );
    ry += row_h;
    let mut line = FixedString::<32>::new();
    let _ = write!(line, "{}%", shell.settings.glass);
    pair(
        fb,
        x3b + 14,
        ry,
        card_w.saturating_sub(28),
        "Glass opacity",
        line.as_str(),
        TEXT,
    );
    ry += row_h;
    pair(
        fb,
        x3b + 14,
        ry,
        card_w.saturating_sub(28),
        "Accent",
        Settings::ACCENT_NAMES[shell.settings.accent_index % 4],
        MUTED,
    );
    ry += row_h;
    let open = App::ALL.iter().filter(|a| shell.wm.is_open(**a)).count();
    let mut line = FixedString::<32>::new();
    let _ = write!(line, "{} open", open);
    pair(
        fb,
        x3b + 14,
        ry,
        card_w.saturating_sub(28),
        "Windows",
        line.as_str(),
        MUTED,
    );
}

fn draw_monitor_network(fb: &Framebuffer, x: isize, y: isize, w: usize, h: usize) {
    let Some(status) = net::status() else {
        let banner_h = h.clamp(180, 300);
        ui::error_banner(
            fb,
            x,
            y,
            w,
            banner_h,
            "No Intel e1000 NIC detected",
            "Network metrics need the e1000 device (QEMU: -device e1000).",
            "The rest of the desktop works without a NIC.",
            AMBER,
        );
        return;
    };
    let gap = 12usize;
    let col_w = (w.saturating_sub(gap)) / 2;
    let card_h = h.clamp(140, 360);
    let accent = LIME;

    ui::card(fb, x, y, col_w, card_h, CARD_RADIUS);
    ui::section_label(fb, x + 14, y + 12, "INTERFACE", accent);
    let mut ry = y + 40;
    let row_h = 22;
    let iw = col_w.saturating_sub(28);
    pair(fb, x + 14, ry, iw, "Adapter", "Intel e1000 82540EM", TEXT);
    ry += row_h;
    let mac = net::format_mac(&status.mac);
    pair(fb, x + 14, ry, iw, "MAC", mac.as_str(), TEXT);
    ry += row_h;
    pair(
        fb,
        x + 14,
        ry,
        iw,
        "Link",
        if status.link_up { "up" } else { "down" },
        if status.link_up { GREEN } else { AMBER },
    );
    ry += row_h;
    if status.configured {
        let prefix = gemini_net::Ipv4Addr::prefix_from_mask(status.mask).unwrap_or(0);
        let mut ip = FixedString::<40>::new();
        let _ = write!(ip, "{}/{}", status.ip, prefix);
        pair(fb, x + 14, ry, iw, "IPv4", ip.as_str(), TEXT);
        ry += row_h;
        let mut gw = FixedString::<40>::new();
        let _ = write!(gw, "{}", status.gateway);
        pair(fb, x + 14, ry, iw, "Gateway", gw.as_str(), TEXT);
        ry += row_h;
        let mut dns = FixedString::<40>::new();
        let _ = write!(dns, "{}", status.dns);
        pair(fb, x + 14, ry, iw, "DNS", dns.as_str(), TEXT);
        ry += row_h;
        let mut cfg = FixedString::<40>::new();
        let _ = write!(
            cfg,
            "{} lease {} s",
            if status.dhcp { "DHCP" } else { "static" },
            status.lease
        );
        pair(fb, x + 14, ry, iw, "Config", cfg.as_str(), TEXT);
    } else if ry + 16 < y + card_h as isize - 10 {
        fb.draw_text(x + 14, ry, "IPv4 not configured", AMBER, 1);
    }

    let x2 = x + (col_w + gap) as isize;
    ui::card(fb, x2, y, col_w, card_h, CARD_RADIUS);
    ui::section_label(fb, x2 + 14, y + 12, "TRAFFIC", CYAN);
    let mut ry = y + 40;
    let iw = col_w.saturating_sub(28);
    let mut line = FixedString::<44>::new();
    let _ = write!(line, "{} f / {} B", status.rx_frames, status.rx_bytes);
    pair(fb, x2 + 14, ry, iw, "RX", line.as_str(), TEXT);
    ry += row_h;
    let mut line = FixedString::<44>::new();
    let _ = write!(line, "{} f / {} B", status.tx_frames, status.tx_bytes);
    pair(fb, x2 + 14, ry, iw, "TX", line.as_str(), TEXT);
    ry += row_h;
    let mut line = FixedString::<32>::new();
    let _ = write!(line, "{} dropped", status.dropped);
    pair(
        fb,
        x2 + 14,
        ry,
        iw,
        "Queue",
        line.as_str(),
        if status.dropped > 0 { AMBER } else { MUTED },
    );
    ry += row_h;
    let mut line = FixedString::<44>::new();
    let _ = write!(line, "rx {} tx {}", status.arp_rx, status.arp_tx);
    pair(fb, x2 + 14, ry, iw, "ARP", line.as_str(), TEXT);
    ry += row_h;
    let mut line = FixedString::<44>::new();
    let _ = write!(
        line,
        "icmp {} udp {} tcp {}",
        status.icmp_rx + status.icmp_tx,
        status.udp_rx + status.udp_tx,
        status.tcp_rx + status.tcp_tx
    );
    pair(fb, x2 + 14, ry, iw, "Protocols", line.as_str(), TEXT);
    ry += row_h;
    let mut line = FixedString::<44>::new();
    let _ = write!(
        line,
        "port {} - {} served",
        net::SERVER_PORT,
        status.tcp_served
    );
    pair(fb, x2 + 14, ry, iw, "HTTP", line.as_str(), TEXT);
    ry += row_h;
    let mut line = FixedString::<44>::new();
    let _ = write!(
        line,
        "{} rules, {} ok, {} blocked",
        status.fw_rules, status.fw_allowed, status.fw_blocked
    );
    pair(fb, x2 + 14, ry, iw, "Firewall", line.as_str(), TEXT);
}

fn draw_monitor_storage(shell: &Shell, fb: &Framebuffer, x: isize, y: isize, w: usize, h: usize) {
    let gap = 12usize;
    let col_w = (w.saturating_sub(gap)) / 2;
    let top_h = ((h.saturating_sub(gap)) / 2).clamp(120, 220);
    let accent = shell.accent();

    // Disk card.
    ui::card(fb, x, y, col_w, top_h, CARD_RADIUS);
    ui::section_label(fb, x + 14, y + 12, "ATA PIO - PRIMARY MASTER", accent);
    match disk::info() {
        Some(info) => {
            let mut ry = y + 40;
            pair(
                fb,
                x + 14,
                ry,
                col_w.saturating_sub(28),
                "Model",
                info.model(),
                TEXT,
            );
            ry += 22;
            let mut sectors = FixedString::<32>::new();
            let _ = write!(sectors, "{} sectors", info.sectors);
            pair(
                fb,
                x + 14,
                ry,
                col_w.saturating_sub(28),
                "Capacity",
                sectors.as_str(),
                TEXT,
            );
            ry += 22;
            let mut kib = FixedString::<32>::new();
            let _ = write!(kib, "{} KiB", u64::from(info.sectors) / 2);
            pair(
                fb,
                x + 14,
                ry,
                col_w.saturating_sub(28),
                "Size",
                kib.as_str(),
                TEXT,
            );
        }
        None => {
            fb.draw_text(
                x + 14,
                y + 44,
                "No ATA drive on the primary master.",
                AMBER,
                1,
            );
            fb.draw_text(x + 14, y + 64, "Attach a disk to enable GemFS.", MUTED, 1);
        }
    }

    // GemFS card.
    let x2 = x + (col_w + gap) as isize;
    ui::card(fb, x2, y, col_w, top_h, CARD_RADIUS);
    ui::section_label(fb, x2 + 14, y + 12, "GEMFS VOLUME", CYAN);
    let fs_result = if disk::available() {
        fs::with(|fs| {
            let info = fs.info()?;
            let stats = fs.stats()?;
            Ok((info, stats))
        })
    } else {
        Err(gemini_fs::FsError::IoError)
    };
    match fs_result {
        Ok((info, stats)) => {
            let mut ry = y + 40;
            let iw = col_w.saturating_sub(28);
            let mut line = FixedString::<40>::new();
            let _ = write!(line, "v{} - {} blocks", info.version, info.block_count);
            pair(fb, x2 + 14, ry, iw, "Superblock", line.as_str(), TEXT);
            ry += 22;
            let mut line = FixedString::<40>::new();
            let _ = write!(line, "{} / {}", stats.free_blocks, stats.data_blocks);
            pair(fb, x2 + 14, ry, iw, "Free blocks", line.as_str(), TEXT);
            ry += 18;
            let pct = if stats.data_blocks > 0 {
                ((stats.free_blocks as u64 * 255) / stats.data_blocks as u64).min(255) as u8
            } else {
                0
            };
            ui::progress(fb, x2 + 14, ry, iw, 8, pct, CYAN);
            ry += 22;
            let mut line = FixedString::<40>::new();
            let _ = write!(line, "{} / {}", stats.free_inodes, stats.inode_count);
            pair(fb, x2 + 14, ry, iw, "Free inodes", line.as_str(), TEXT);
        }
        Err(gemini_fs::FsError::NotFormatted) => {
            fb.draw_text(x2 + 14, y + 44, "Volume not formatted.", AMBER, 1);
            fb.draw_text(
                x2 + 14,
                y + 64,
                "Press T to open the terminal, then run 'format'.",
                MUTED,
                1,
            );
        }
        Err(_) => {
            fb.draw_text(x2 + 14, y + 44, "No readable GemFS volume.", AMBER, 1);
            fb.draw_text(x2 + 14, y + 64, "Attach and format an ATA disk.", MUTED, 1);
        }
    }

    // Bottom: Ring 3 services / IPC.
    let y2 = y + (top_h + gap) as isize;
    let bottom_h = (y + h as isize - y2).max(80) as usize;
    ui::card(fb, x, y2, w, bottom_h, CARD_RADIUS);
    ui::section_label(fb, x + 14, y2 + 12, "RING 3 SERVICES AND IPC", VIOLET);
    let pid = ipc::service_pid();
    let (sent, received, waits, wakes, errors) = ipc::counters();
    let mut ry = y2 + 40;
    let iw = w.saturating_sub(28);
    if ry + 16 < y2 + bottom_h as isize - 8 {
        let mut line = FixedString::<44>::new();
        let _ = write!(
            line,
            "pid {} ({})",
            pid,
            if pid != 0 { "loaded" } else { "absent" }
        );
        pair(
            fb,
            x + 14,
            ry,
            iw,
            "ai-service ELF",
            line.as_str(),
            if pid != 0 { GREEN } else { AMBER },
        );
        ry += 22;
    }
    let mut line = FixedString::<64>::new();
    let _ = write!(
        line,
        "sent {} recv {} waits {} wakes {} errors {}",
        sent, received, waits, wakes, errors
    );
    pair(fb, x + 14, ry, iw, "Channel 0", line.as_str(), TEXT);
    ry += 22;
    if ry + 16 < y2 + bottom_h as isize - 8 {
        let mut line = FixedString::<44>::new();
        let _ = write!(line, "{} Ring 3 process(es) loaded", proc::spawned());
        pair(fb, x + 14, ry, iw, "Process table", line.as_str(), TEXT);
    }
}

// ---------------------------------------------------------------------------
// Settings (interactive)
// ---------------------------------------------------------------------------

fn draw_settings(shell: &Shell, fb: &Framebuffer, area: Rect) {
    // Clip to the content area so scrolled rows never paint over window chrome.
    let clipped = fb.with_clip(area.x as isize, area.y as isize, area.w, area.h);
    let fb = &clipped;
    let x = area.x as isize;
    let w = area.w;
    let accent = shell.accent();
    let max_y = area.bottom() as isize - 4;

    // Scroll the list so the selected row stays visible in short windows.
    let offset = settings_scroll_offset(area, shell.settings_sel);
    let mut y = area.y as isize - offset;

    for row in 0..SETTINGS_ROWS {
        if let Some((_, label)) = SETTINGS_SECTIONS.iter().find(|(start, _)| *start == row) {
            if y + 20 > max_y {
                break;
            }
            ui::section_label(fb, x + 2, y + 2, label, accent);
            fb.fill_round_rect_alpha(
                x + 2,
                y + 14,
                w.saturating_sub(4),
                1,
                0,
                Color::rgb(255, 255, 255),
                18,
            );
            y += 22;
        }
        let selected = row == shell.settings_sel;
        let row_h = 46usize;
        if y + row_h as isize > max_y {
            break;
        }
        ui::row_highlight(fb, x, y, w, row_h - 2, accent, selected);
        let (title, desc, icon) = match row {
            0 => (
                "Accent color",
                "Lime, Violet, Cyan or Amber highlights",
                Icon::Palette,
            ),
            1 => (
                "Glass opacity",
                "Tint strength over the frosted backdrop",
                Icon::Layers,
            ),
            2 => (
                "Reduced effects",
                "Disable blur, shadows and motion",
                Icon::Sparkle,
            ),
            3 => (
                "Show FPS overlay",
                "Live FPS and frame time in the top bar",
                Icon::Monitor,
            ),
            4 => (
                "24-hour clock",
                "Top bar and notification timestamps",
                Icon::Clock,
            ),
            5 => (
                "Do not disturb",
                "Mute toasts, keep the notification center",
                Icon::Bell,
            ),
            _ => (
                "About GEMINI-OS",
                "Version, display, memory and services",
                Icon::Info,
            ),
        };
        ui::icon_tile(
            fb,
            x + 14,
            y + 8,
            28,
            icon,
            if selected { accent } else { MUTED },
            if selected { 44 } else { 20 },
        );
        let text_x = x + 54;
        let right_edge = x + w as isize - 16;
        let control_w: usize = match row {
            0 => 120,
            1 => 210,
            _ => 64,
        };
        let title_cap = (w.saturating_sub(54 + control_w + 24)) / 8;
        fb.draw_text(
            text_x,
            y + 8,
            ui::fit_text(title, title_cap.max(6)),
            if selected { TEXT } else { MUTED },
            1,
        );
        fb.draw_text(text_x, y + 25, ui::fit_text(desc, title_cap.max(6)), DIM, 1);

        match row {
            0 => {
                // Accent swatches.
                let sw = 18usize;
                let gap = 8usize;
                let total = 4 * sw + 3 * gap;
                let sx = right_edge - total as isize;
                for (i, color) in Settings::ACCENTS.iter().enumerate() {
                    let cx = sx + (i * (sw + gap)) as isize;
                    fb.fill_round_rect(cx, y + 13, sw, sw, 6, *color);
                    if i == shell.settings.accent_index % 4 {
                        fb.stroke_round_rect(cx - 3, y + 10, sw + 6, sw + 6, 8, 2, *color, 230);
                        fb.fill_circle(cx as f32 + 9.0, y as f32 + 22.0, 2.5, BG, 230);
                    }
                }
            }
            1 => {
                // Glass slider + percentage.
                let value = (((shell.settings.glass.clamp(50, 90) - 50) as u32) * 255 / 40) as u8;
                let mut pct = FixedString::<8>::new();
                let _ = write!(pct, "{}%", shell.settings.glass);
                let slider_w = 150usize;
                let sx = right_edge - 44 - slider_w as isize;
                ui::slider(fb, sx, y + 10, slider_w, value, accent, selected);
                ui::text_right(fb, right_edge, y + 15, pct.as_str(), TEXT, 1);
            }
            2..=5 => {
                let on = match row {
                    2 => shell.settings.reduced,
                    3 => shell.settings.show_fps,
                    4 => shell.settings.use_24h,
                    _ => shell.settings.dnd,
                };
                ui::toggle(
                    fb,
                    right_edge - 44,
                    y + 10,
                    if on { 255 } else { 0 },
                    accent,
                    selected,
                );
            }
            _ => {
                ui::draw_icon(
                    fb,
                    Icon::ChevronRight,
                    right_edge - 18,
                    y + 13,
                    18,
                    if selected { accent } else { MUTED },
                );
            }
        }
        y += row_h as isize;
    }
}

// ---------------------------------------------------------------------------
// AI Assistant
// ---------------------------------------------------------------------------

fn draw_assistant(_shell: &Shell, fb: &Framebuffer, area: Rect) {
    let x = area.x as isize;
    let y = area.y as isize;
    let w = area.w;
    let bottom = area.bottom() as isize - 8;
    let accent = VIOLET;

    // Status banner.
    let banner_h = 84usize;
    ui::card(fb, x, y, w, banner_h, CARD_RADIUS);
    ui::icon_tile(fb, x + 18, y + 18, 48, Icon::Sparkle, accent, 46);
    fb.draw_text(x + 82, y + 14, "AI Assistant", TEXT, 2);
    fb.draw_text(
        x + 82,
        y + 40,
        "Provider integration is not active in this build.",
        MUTED,
        1,
    );
    let chip_w = text_width("BACKEND INACTIVE", 1) as isize + 18;
    ui::chip(
        fb,
        x + w as isize - 18 - chip_w,
        y + 16,
        "BACKEND INACTIVE",
        BG,
        AMBER,
        28,
    );

    // Local Ring 3 service facts.
    let svc_y = y + banner_h as isize + 10;
    let svc_h = 78usize;
    if svc_y + 60 < bottom {
        ui::card(fb, x, svc_y, w, svc_h, CARD_RADIUS);
        ui::section_label(fb, x + 16, svc_y + 10, "LOCAL SERVICE", LIME);
        let pid = ipc::service_pid();
        let (sent, received, waits, wakes, errors) = ipc::counters();
        let mut line = FixedString::<48>::new();
        let _ = write!(
            line,
            "ai-service pid {} - {}",
            pid,
            if pid != 0 {
                "loaded as Ring 3 ELF"
            } else {
                "not loaded"
            }
        );
        fb.draw_text(
            x + 16,
            svc_y + 30,
            ui::fit_text(line.as_str(), w.saturating_sub(32) / 8),
            if pid != 0 { TEXT } else { AMBER },
            1,
        );
        let mut line = FixedString::<78>::new();
        let _ = write!(
            line,
            "IPC channel 0: sent {} recv {} waits {} wakes {} errors {}",
            sent, received, waits, wakes, errors
        );
        fb.draw_text(
            x + 16,
            svc_y + 50,
            ui::fit_text(line.as_str(), w.saturating_sub(32) / 8),
            MUTED,
            1,
        );
    }

    // Providers.
    let prov_y = svc_y + svc_h as isize + 10;
    let prov_h = 78usize;
    if prov_y + 60 < bottom {
        ui::card(fb, x, prov_y, w, prov_h, CARD_RADIUS);
        ui::section_label(fb, x + 16, prov_y + 10, "PLANNED PROVIDERS", LIME);
        let mut px = x + 16;
        for (name, color) in [("GEMINI", VIOLET), ("OLLAMA", CYAN), ("AUTOMATIC", AMBER)] {
            let cw = ui::chip(fb, px, prov_y + 28, name, BG, color, 26) as isize;
            px += cw + 10;
        }
        fb.draw_text(
            x + 16,
            prov_y + 56,
            ui::fit_text(
                "Gemini and Ollama APIs over HTTPS; automatic selection is planned.",
                w.saturating_sub(32) / 8,
            ),
            DIM,
            1,
        );
    }

    // Readiness checklist fills the remaining height (footer note below).
    let ready_y = prov_y + prov_h as isize + 10;
    let ready_h = (bottom - 24 - ready_y).max(0) as usize;
    if ready_h >= 90 {
        ui::card(fb, x, ready_y, w, ready_h, CARD_RADIUS);
        ui::section_label(fb, x + 16, ready_y + 10, "READINESS CHECKLIST", CYAN);
        let checks: [(&str, bool); 5] = [
            ("Process isolation: Ring 3 ELF processes, syscalls", true),
            ("Network stack: e1000, IPv4, ARP, ICMP, UDP, TCP", true),
            ("TLS with certificate verification", false),
            ("Credential storage for provider keys", false),
            ("Provider client for Gemini and Ollama", false),
        ];
        let mut ry = ready_y + 32;
        for (label, ok) in checks {
            if ry + 16 > ready_y + ready_h as isize - 6 {
                break;
            }
            let (icon, color, state_text) = if ok {
                (Icon::Check, LIME, "READY")
            } else {
                (Icon::Alert, AMBER, "PLANNED")
            };
            ui::draw_icon(fb, icon, x + 18, ry, 16, color);
            fb.draw_text(
                x + 42,
                ry + 4,
                ui::fit_text(label, w.saturating_sub(210) / 8),
                if ok { TEXT } else { MUTED },
                1,
            );
            ui::text_right(fb, x + w as isize - 18, ry + 4, state_text, color, 1);
            ry += 24;
        }
    }

    // Privacy note pinned to the bottom, below the cards.
    let note = "No API key is requested or stored by this preview.";
    fb.draw_text(x, bottom - 12, ui::fit_text(note, w / 8), DIM, 1);
}

// ---------------------------------------------------------------------------
// Mouse hit testing inside app content
// ---------------------------------------------------------------------------

/// Mouse target inside the Settings content area.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsClick {
    Accent(usize),
    Glass(u8),
    Row(usize),
}

/// Vertical scroll applied to the Settings list so `selected` stays visible.
fn settings_scroll_offset(area: Rect, selected: usize) -> isize {
    let mut selected_bottom = 0isize;
    let mut total = 0isize;
    for row in 0..SETTINGS_ROWS {
        if SETTINGS_SECTIONS.iter().any(|(start, _)| *start == row) {
            total += 22;
        }
        total += 46;
        if row == selected {
            selected_bottom = total;
        }
    }
    (selected_bottom - (area.h as isize - 4)).max(0)
}

/// Which Settings control is under `(x, y)`, using the same layout (including
/// the scroll offset) as [`draw_settings`].
pub fn settings_click(area: Rect, x: i32, y: i32, selected: usize) -> Option<SettingsClick> {
    let x0 = area.x as isize;
    let w = area.w;
    let offset = settings_scroll_offset(area, selected);
    let mut ry = area.y as isize - offset;
    let max_y = area.bottom() as isize - 4;
    for row in 0..SETTINGS_ROWS {
        if SETTINGS_SECTIONS.iter().any(|(start, _)| *start == row) {
            if ry + 20 > max_y {
                break;
            }
            ry += 22;
        }
        let row_h = 46usize;
        if ry + row_h as isize > max_y {
            break;
        }
        let inside = x >= x0 as i32
            && x < (x0 + w as isize) as i32
            && y >= ry as i32
            && y < (ry + row_h as isize - 2) as i32;
        if inside {
            let right_edge = x0 + w as isize - 16;
            return Some(match row {
                0 => {
                    let total = 4 * 18 + 3 * 8;
                    let sx = right_edge - total;
                    let px = x as isize;
                    if px >= sx && px < sx + total {
                        let index = ((px - sx) / 26).clamp(0, 3) as usize;
                        SettingsClick::Accent(index)
                    } else {
                        SettingsClick::Row(row)
                    }
                }
                1 => {
                    let slider_w = 150usize;
                    let sx = right_edge - 44 - slider_w as isize;
                    let px = x as isize;
                    if px >= sx && px < sx + slider_w as isize {
                        let rel = (px - sx) as u32;
                        let glass = 50 + (rel * 40 + (slider_w as u32) / 2) / slider_w as u32;
                        SettingsClick::Glass(glass as u8)
                    } else {
                        SettingsClick::Row(row)
                    }
                }
                _ => SettingsClick::Row(row),
            });
        }
        ry += row_h as isize;
    }
    None
}

/// Monitor tab (0 Overview, 1 Network, 2 Storage) under `(x, y)`.
pub fn monitor_tab_at(area: Rect, x: i32, y: i32) -> Option<usize> {
    let labels = ["OVERVIEW", "NETWORK", "STORAGE"];
    let x0 = area.x as isize;
    let y0 = area.y as isize;
    if y < y0 as i32 || y >= y0 as i32 + 32 || x < x0 as i32 {
        return None;
    }
    let mut cx = x0 + 4;
    for (i, label) in labels.iter().enumerate() {
        let w = text_width(label, 1) + 20;
        if (x as isize) >= cx && (x as isize) < cx + w as isize {
            return Some(i);
        }
        cx += w as isize + 4;
    }
    None
}

/// Visible Files row (index into the entry list) under the pointer.
pub fn files_row_at(files: &FilesState, area: Rect, y: i32) -> Option<usize> {
    if !matches!(files.status, FsStatus::Ready { .. }) {
        return None;
    }
    let y0 = area.y as isize;
    let bottom = area.bottom() as isize - 6;
    let table_y = y0 + 44;
    let body_y = table_y + 24 + 4;
    let footer_h = 26usize;
    let body_h = (bottom - footer_h as isize - body_y).max(40) as usize;
    let row_h = 28usize;
    let visible = ((body_h.saturating_sub(16)) / row_h).max(1);
    let scroll = if files.selected >= visible {
        files.selected + 1 - visible
    } else {
        0
    };
    let top = body_y + 8;
    if (y as isize) < top {
        return None;
    }
    let row = ((y as isize - top) / row_h as isize) as usize;
    if row >= visible {
        return None;
    }
    let index = scroll + row;
    if index < files.count {
        Some(index)
    } else {
        None
    }
}

/// Dashboard quick-launch tile (Files, Monitor, Settings, Assistant).
pub fn home_tile_at(area: Rect, x: i32, y: i32) -> Option<App> {
    let x0 = area.x as isize;
    let tiles_y = area.y as isize + 66;
    let gap = 12usize;
    let tile_w = (area.w.saturating_sub(gap * 3)) / 4;
    let tile_h = 92usize;
    if (y as isize) < tiles_y || (y as isize) >= tiles_y + tile_h as isize {
        return None;
    }
    for (index, app) in [App::Files, App::Monitor, App::Settings, App::Assistant]
        .into_iter()
        .enumerate()
    {
        let tx = x0 + (index * (tile_w + gap)) as isize;
        if (x as isize) >= tx && (x as isize) < tx + tile_w as isize {
            return Some(app);
        }
    }
    None
}

fn draw_terminal(shell: &Shell, fb: &Framebuffer, area: Rect) {
    let x = area.x as isize;
    let y = area.y as isize;
    let h = area.h;
    let line_h = 16isize;
    let max_lines = (h as isize / line_h).max(1) as usize;
    // Reserve last line for input.
    let out_lines = max_lines.saturating_sub(1);
    let start = if shell.terminal_output.len() > out_lines {
        shell.terminal_output.len() - out_lines
    } else {
        0
    };
    for (i, line) in shell.terminal_output[start..].iter().enumerate() {
        fb.draw_text(x + 4, y + (i as isize) * line_h, line.as_str(), TEXT, 1);
    }
    // Input prompt.
    let prompt_y = y + (out_lines as isize) * line_h;
    fb.draw_text(x + 4, prompt_y, "gemini> ", LIME, 1);
    let pw = text_width("gemini> ", 1) as isize;
    let input = shell.terminal_input.as_str();
    fb.draw_text(x + 4 + pw, prompt_y, input, TEXT, 1);
    // Draw a block cursor at the end of the current input.
    let cursor_x = x + 4 + pw + text_width(input, 1) as isize;
    fb.draw_text(cursor_x, prompt_y, "_", LIME, 1);
}
