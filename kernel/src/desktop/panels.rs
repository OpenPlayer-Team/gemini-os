//! Desktop chrome and overlays: top bar with RTC clock, dock, toasts,
//! app launcher, quick settings, notification center, calendar and About.

use core::fmt::Write as _;

use gemini_framebuffer::{Color, Framebuffer, text_width};

use crate::bootlog::FixedString;
use crate::design::*;
use crate::ipc;
use crate::rtc;
use crate::ui::{self, Icon};

use super::glass;
use super::state::{
    App, MONTH_NAMES, Notification, Overlay, Settings, Shell, format_clock, format_date_long,
    format_date_short,
};
use super::wallpaper;
use super::wm::Rect;

/// Screen chrome geometry for the current framebuffer size.
#[derive(Clone, Copy)]
pub struct Chrome {
    pub w: usize,
    pub h: usize,
    pub compact: bool,
    pub topbar: Rect,
    pub dock: Rect,
    pub area: Rect,
}

/// Compute the layout of top bar, dock and free desktop area.
pub fn chrome(fb: &Framebuffer) -> Chrome {
    let w = fb.width();
    let h = fb.height();
    let compact = w < 1120 || h < 720;
    let margin = if compact { 8usize } else { 12 };
    let topbar = Rect::new(
        margin as i32,
        if compact { 8 } else { 10 },
        w.saturating_sub(margin * 2),
        TOPBAR_H,
    );
    let items = 7usize;
    let item_w = if compact { 40 } else { DOCK_ITEM };
    let dock_w = items * item_w + (items - 1) * 4 + 24;
    let dock_h = DOCK_H;
    let dock_x = (w as i32 - dock_w as i32) / 2;
    let dock_y = h as i32 - dock_h as i32 - if compact { 8 } else { 12 };
    let dock = Rect::new(dock_x, dock_y, dock_w, dock_h);
    let area_top = topbar.bottom() + 10;
    let area_bottom = dock.y - 8;
    let area = Rect::new(
        margin as i32 + 2,
        area_top,
        w.saturating_sub((margin + 2) * 2),
        (area_bottom - area_top).max(180) as usize,
    );
    Chrome {
        w,
        h,
        compact,
        topbar,
        dock,
        area,
    }
}

pub fn draw_background(fb: &Framebuffer) {
    wallpaper::draw(fb);
}

// ---------------------------------------------------------------------------
// Top bar
// ---------------------------------------------------------------------------

fn glass_pill_button(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    icon: Icon,
    key: &str,
    accent: Color,
    active: bool,
) -> usize {
    let w = 64usize;
    let h = 28usize;
    if active {
        fb.fill_round_rect_alpha(x, y, w, h, 14, accent, 46);
        fb.stroke_round_rect(x, y, w, h, 14, 1, accent, 170);
    } else {
        fb.fill_round_rect_alpha(x, y, w, h, 14, Color::rgb(255, 255, 255), 20);
        fb.stroke_round_rect(x, y, w, h, 14, 1, Color::rgb(240, 240, 240), 40);
    }
    ui::draw_icon(
        fb,
        icon,
        x + 9,
        y + 6,
        16,
        if active { accent } else { TEXT },
    );
    let kw = text_width(key, 1) as isize;
    fb.draw_text(
        x + w as isize - 8 - kw,
        y + 10,
        key,
        if active { accent } else { MUTED },
        1,
    );
    w
}

pub fn draw_topbar(shell: &Shell, fb: &Framebuffer, _now: u64) {
    let c = chrome(fb);
    let tb = c.topbar;
    let reduced = shell.settings.reduced;
    let accent = shell.accent();
    let x = tb.x as isize;
    let y = tb.y as isize;
    let w = tb.w;
    let right = tb.right() as isize - 12;
    glass::floater(
        fb,
        x,
        y,
        w,
        tb.h,
        tb.h / 2,
        GLASS_TINT,
        shell.glass_opacity().saturating_sub(12),
        reduced,
        110,
    );

    // Left: logo tile, product name, version, mode chip.
    let logo = 26usize;
    let ly = y + ((tb.h - logo) / 2) as isize;
    fb.fill_round_rect_gradient(x + 10, ly, logo, logo, 8, lighten(accent, 20), VIOLET, 255);
    fb.draw_text(x + 10 + 5, ly + 5, "G", BG, 2);
    let name_x = x + 10 + logo as isize + 10;
    let name_y = y + ((tb.h - 16) / 2) as isize;
    let end = fb.draw_text(name_x, name_y, "GEMINI-OS", TEXT, 2);
    if !c.compact {
        let mut v = FixedString::<16>::new();
        let _ = write!(v, "v{}", env!("CARGO_PKG_VERSION"));
        let vend = fb.draw_text(end + 8, y + ((tb.h - 8) / 2) as isize, v.as_str(), DIM, 1);
        let mode = if reduced { "REDUCED" } else { "LIQUID GLASS" };
        ui::chip(
            fb,
            vend + 12,
            y + ((tb.h as isize - 20) / 2),
            mode,
            if reduced { MUTED } else { VIOLET },
            if reduced { MUTED } else { VIOLET },
            26,
        );
    }

    // Center: RTC clock + short date.
    let clock = format_clock(shell.clock, shell.settings.use_24h);
    let date = format_date_short(shell.clock);
    let clock_w = text_width(clock.as_str(), 2);
    let date_w = text_width(date.as_str(), 1);
    let center_w = clock_w + 12 + date_w;
    let cx = tb.x as isize + ((tb.w.saturating_sub(center_w)) / 2) as isize;
    let cal_active = matches!(shell.overlay, Overlay::Calendar { .. });
    let clock_color = if cal_active { accent } else { TEXT };
    fb.draw_text(
        cx,
        y + ((tb.h - 16) / 2) as isize,
        clock.as_str(),
        clock_color,
        2,
    );
    fb.draw_text(
        cx + clock_w as isize + 12,
        y + ((tb.h - 8) / 2) as isize,
        date.as_str(),
        if shell.clock.is_some() { MUTED } else { AMBER },
        1,
    );

    // Right cluster, right to left: quick settings, notifications, FPS chip.
    let py = y + ((tb.h - 28) / 2) as isize;
    let quick_active = matches!(shell.overlay, Overlay::Quick { .. });
    let mut rx = right;
    rx -= glass_pill_button(fb, rx - 64, py, Icon::Sliders, "Q", accent, quick_active) as isize;
    rx -= 8;
    let bell_x = rx - 64;
    glass_pill_button(
        fb,
        bell_x,
        py,
        Icon::Bell,
        "N",
        accent,
        matches!(shell.overlay, Overlay::Notifications { .. }),
    );
    if shell.unseen > 0 {
        // Count bubble on the top-right corner of the bell pill.
        ui::badge(fb, bell_x + 60, py - 4, shell.unseen, accent);
    }
    rx -= 64 + 8;
    let power_active = matches!(
        shell.overlay,
        Overlay::Power { .. } | Overlay::PowerConfirm { .. }
    );
    rx -= glass_pill_button(fb, rx - 64, py, Icon::Alert, "P", accent, power_active) as isize;
    rx -= 8;
    if shell.settings.show_fps {
        let mut label = FixedString::<40>::new();
        let avg = shell.stats.avg_frame_ms_x10;
        let _ = write!(
            label,
            "{} FPS  {}.{} MS",
            shell.stats.fps,
            avg / 10,
            avg % 10
        );
        let cw = text_width(label.as_str(), 1) + 18;
        if rx - cw as isize > name_x + 300 {
            ui::chip(
                fb,
                rx - cw as isize,
                py + 4,
                label.as_str(),
                accent,
                accent,
                26,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

pub fn draw_dock(shell: &Shell, fb: &Framebuffer, _now: u64) {
    let c = chrome(fb);
    let d = c.dock;
    let reduced = shell.settings.reduced;
    let accent = shell.accent();
    glass::floater(
        fb,
        d.x as isize,
        d.y as isize,
        d.w,
        d.h,
        DOCK_RADIUS,
        GLASS_TINT,
        shell.glass_opacity(),
        reduced,
        120,
    );

    let items = 7usize;
    let item_w = if c.compact { 40 } else { DOCK_ITEM };
    let gap = 4usize;
    let total = items * item_w + (items - 1) * gap;
    let start_x = d.x as isize + ((d.w as isize - total as isize) / 2);
    let tile = if c.compact { 34 } else { 40 };
    let tile_y = d.y as isize + 8;
    let mut tooltip: Option<(isize, &'static str, Color)> = None;

    for i in 0..items {
        let ix = start_x + (i * (item_w + gap)) as isize;
        let tile_x = ix + ((item_w - tile) / 2) as isize;
        let (icon, key, item_accent, active, open, minimized, tip) = if i == 0 {
            (
                Icon::Grid,
                "APPS",
                accent,
                matches!(shell.overlay, Overlay::Launcher { .. }),
                false,
                false,
                "Applications",
            )
        } else {
            let app = App::ALL[i - 1];
            let focused = shell.wm.focused_app() == Some(app) && shell.overlay == Overlay::None;
            let (open, minimized) = match shell.wm.window(app) {
                Some(win) => (
                    shell.wm.is_open(app),
                    win.state == super::wm::WinState::Minimized,
                ),
                None => (false, false),
            };
            let key = ["1", "2", "3", "4", "5", "6"][i - 1];
            (
                app.icon(),
                key,
                app.accent(),
                focused,
                open,
                minimized,
                app.title(),
            )
        };

        if active {
            fb.fill_round_rect_alpha(tile_x, tile_y, tile, tile, 12, item_accent, 46);
            fb.stroke_round_rect(tile_x, tile_y, tile, tile, 12, 1, item_accent, 170);
        } else if minimized {
            fb.fill_round_rect_alpha(
                tile_x,
                tile_y,
                tile,
                tile,
                12,
                Color::rgb(255, 255, 255),
                10,
            );
        }
        let icon_size = if tile >= 40 { 24 } else { 20 };
        let icon_off = ((tile - icon_size) / 2) as isize;
        ui::draw_icon(
            fb,
            icon,
            tile_x + icon_off,
            tile_y + icon_off,
            icon_size,
            if active {
                item_accent
            } else if open {
                TEXT
            } else {
                MUTED
            },
        );
        if open && !active {
            fb.fill_circle(
                tile_x as f32 + tile as f32 - 4.0,
                tile_y as f32 + 4.0,
                2.6,
                item_accent,
                if minimized { 130 } else { 240 },
            );
        }
        // Key / role label under the tile.
        ui::text_center(
            fb,
            ix + (item_w / 2) as isize,
            tile_y + tile as isize + 4,
            key,
            if active { item_accent } else { DIM },
            1,
        );
        if active {
            tooltip = Some((ix + (item_w / 2) as isize, tip, item_accent));
        }
    }

    if let Some((cx, text, color)) = tooltip {
        ui::tooltip(fb, cx, d.y as isize, text, color);
    }
}

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

pub fn draw_toasts(shell: &Shell, fb: &Framebuffer, now: u64) {
    if shell.settings.dnd {
        return;
    }
    let c = chrome(fb);
    let tw = 424usize.min(c.w.saturating_sub(24));
    let th = 70usize;
    let mut stack_y = c.dock.y as isize - 14;
    let mut drawn = 0usize;
    for slot in shell.toasts.iter() {
        let Some(t) = slot else { continue };
        let elapsed = now.saturating_sub(t.born);
        if elapsed >= t.ttl {
            continue;
        }
        let remaining_ticks = t.ttl - elapsed;
        let remaining = ((remaining_ticks * 255) / t.ttl) as u8;
        let appear = (elapsed.min(10) * 255 / 10) as u8;
        let hide = (remaining_ticks.min(8) * 255 / 8).min(255) as u8;
        let vis = appear.min(hide);
        let slide = ((255u16 - u16::from(vis)) * 24 / 255) as isize;
        let x = (c.w.saturating_sub(tw + 14)) as isize + slide;
        stack_y -= th as isize;
        ui::toast(
            fb,
            x,
            stack_y,
            tw,
            th,
            t.icon,
            t.accent,
            t.title.as_str(),
            t.body.as_str(),
            remaining,
        );
        stack_y -= 8;
        drawn += 1;
        if drawn >= 3 {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Overlays
// ---------------------------------------------------------------------------

fn draw_hints(fb: &Framebuffer, cx: isize, y: isize, items: &[(&str, &str)], accent: Color) {
    let mut total = 0usize;
    for (key, label) in items {
        total += (text_width(key, 1) + 12).max(20) + 6 + text_width(label, 1) + 14;
    }
    total = total.saturating_sub(14);
    let mut x = cx - (total / 2) as isize;
    for (key, label) in items {
        let kw = ui::keycap(fb, x, y, key, accent) as isize;
        x += kw + 6;
        fb.draw_text(x, y + 6, label, MUTED, 1);
        x += text_width(label, 1) as isize + 14;
    }
}

pub fn draw_overlay(shell: &Shell, fb: &Framebuffer, _now: u64) {
    let c = chrome(fb);
    let e = ease_out(shell.overlay_anim);
    let slide = ((255 - i32::from(e)) * 14 / 255) as isize;
    let reduced = shell.settings.reduced;
    let accent = shell.accent();

    match shell.overlay {
        Overlay::None => {}
        Overlay::Launcher { sel } => {
            glass::dim(fb);
            let w = 600usize.min(c.w.saturating_sub(24));
            let h = 332usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as isize - (w / 2) as isize;
            let py = c.area.y as isize + ((c.area.h.saturating_sub(h)) / 2) as isize + slide;
            glass::floater(fb, px, py, w, h, 22, GLASS_TINT_DEEP, 214, reduced, 150);
            ui::section_label(fb, px + 22, py + 18, "APPLICATIONS", accent);
            ui::text_right(fb, px + w as isize - 22, py + 18, "SPACE toggles", DIM, 1);

            let items: [(&str, &str, Icon, Color, &str); 5] = [
                ("Dashboard", "Workspace view", Icon::Home, LIME, "1"),
                ("Files", "Browse GemFS", Icon::Folder, CYAN, "2"),
                ("Monitor", "Live metrics", Icon::Monitor, VIOLET, "3"),
                ("Settings", "Personalize", Icon::Sliders, AMBER, "4"),
                ("Assistant", "AI status", Icon::Sparkle, VIOLET, "5"),
            ];
            let pad = 22usize;
            let gap = 12usize;
            let cols = 3usize;
            let tile_w = (w.saturating_sub(pad * 2 + gap * (cols - 1))) / cols;
            let tile_h = 108usize;
            let grid_y = py + 50;
            for (index, (title, desc, icon, color, key)) in items.iter().enumerate() {
                let col = index % cols;
                let row = index / cols;
                let tx = px + pad as isize + (col * (tile_w + gap)) as isize;
                let ty = grid_y + (row * (tile_h + gap)) as isize;
                let selected = index == sel;
                if selected {
                    ui::card_tinted(fb, tx, ty, tile_w, tile_h, TILE_RADIUS, *color, 34, 150);
                } else {
                    ui::card(fb, tx, ty, tile_w, tile_h, TILE_RADIUS);
                }
                ui::icon_tile(
                    fb,
                    tx + 12,
                    ty + 12,
                    36,
                    *icon,
                    *color,
                    if selected { 56 } else { 36 },
                );
                fb.draw_text(
                    tx + 56,
                    ty + 14,
                    ui::fit_text(title, (tile_w - 64) / 8),
                    TEXT,
                    1,
                );
                fb.draw_text(
                    tx + 56,
                    ty + 32,
                    ui::fit_text(desc, (tile_w - 64) / 8),
                    MUTED,
                    1,
                );
                ui::keycap(fb, tx + 12, ty + 74, key, *color);
                fb.draw_text(
                    tx + 12 + 26,
                    ty + 80,
                    if selected { "OPEN" } else { "" },
                    DIM,
                    1,
                );
            }
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 32,
                &[("ARROWS", "navigate"), ("ENTER", "open"), ("ESC", "close")],
                accent,
            );
        }
        Overlay::Quick { sel } => {
            let w = 408usize.min(c.w.saturating_sub(16));
            let h = 372usize;
            let px = (c.topbar.right() as isize - w as isize - 4).max(8);
            let py = c.topbar.bottom() as isize + 8 + slide;
            glass::floater(fb, px, py, w, h, 18, GLASS_TINT_DEEP, 220, reduced, 140);
            ui::section_label(fb, px + 18, py + 16, "QUICK SETTINGS", accent);
            ui::text_right(fb, px + w as isize - 18, py + 16, "Q or ESC closes", DIM, 1);
            fb.fill_round_rect_alpha(
                px + 14,
                py + 34,
                w.saturating_sub(28),
                1,
                0,
                Color::rgb(255, 255, 255),
                26,
            );

            let row_x = px + 10;
            let row_w = w.saturating_sub(20);
            let mut ry = py + 42;
            let row_h = 40usize;
            let rows: [(&str, &str); 4] = [
                ("Reduced effects", "No blur, shadows or motion"),
                ("Show FPS overlay", "Live stats in the top bar"),
                ("24-hour clock", "Clock and notification times"),
                ("Do not disturb", "Mute toast popups"),
            ];
            for (index, (title, desc)) in rows.iter().enumerate() {
                let selected = sel == index;
                ui::row_highlight(fb, row_x, ry, row_w, row_h - 2, accent, selected);
                fb.draw_text(
                    px + 22,
                    ry + 6,
                    title,
                    if selected { TEXT } else { MUTED },
                    1,
                );
                fb.draw_text(px + 22, ry + 21, desc, DIM, 1);
                let on = match index {
                    0 => shell.settings.reduced,
                    1 => shell.settings.show_fps,
                    2 => shell.settings.use_24h,
                    _ => shell.settings.dnd,
                };
                ui::toggle(
                    fb,
                    px + w as isize - 22 - 44,
                    ry + 7,
                    if on { 255 } else { 0 },
                    accent,
                    selected,
                );
                ry += row_h as isize;
            }
            // Accent row.
            {
                let selected = sel == 4;
                ui::row_highlight(fb, row_x, ry, row_w, row_h - 2, accent, selected);
                fb.draw_text(
                    px + 22,
                    ry + 6,
                    "Accent color",
                    if selected { TEXT } else { MUTED },
                    1,
                );
                fb.draw_text(px + 22, ry + 21, "< > cycle accents", DIM, 1);
                let sw = 16usize;
                let gap = 6usize;
                let total = 4 * sw + 3 * gap;
                let sx = px + w as isize - 22 - total as isize;
                for (i, color) in Settings::ACCENTS.iter().enumerate() {
                    let cx = sx + (i * (sw + gap)) as isize;
                    fb.fill_round_rect(cx, ry + 12, sw, sw, 5, *color);
                    if i == shell.settings.accent_index % 4 {
                        fb.stroke_round_rect(cx - 2, ry + 10, sw + 4, sw + 4, 7, 2, *color, 230);
                    }
                }
                ry += row_h as isize;
            }
            // Glass opacity row.
            {
                let selected = sel == 5;
                ui::row_highlight(fb, row_x, ry, row_w, row_h - 2, accent, selected);
                fb.draw_text(
                    px + 22,
                    ry + 6,
                    "Glass opacity",
                    if selected { TEXT } else { MUTED },
                    1,
                );
                fb.draw_text(px + 22, ry + 21, "< > 50% to 90%", DIM, 1);
                let value = (((shell.settings.glass.clamp(50, 90) - 50) as u32) * 255 / 40) as u8;
                let slider_w = 120usize;
                let sx = px + w as isize - 22 - 40 - slider_w as isize;
                ui::slider(fb, sx, ry + 8, slider_w, value, accent, selected);
                let mut pct = FixedString::<8>::new();
                let _ = write!(pct, "{}%", shell.settings.glass);
                ui::text_right(fb, px + w as isize - 22, ry + 16, pct.as_str(), TEXT, 1);
                ry += row_h as isize;
            }
            // Open settings action.
            ui::button(
                fb,
                px + 16,
                ry + 6,
                w.saturating_sub(32),
                34,
                "OPEN SETTINGS",
                accent,
                sel == 6,
                sel == 6,
            );
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 30,
                &[
                    ("UP/DOWN", "select"),
                    ("ENTER", "toggle"),
                    ("< >", "adjust"),
                ],
                accent,
            );
        }
        Overlay::Notifications { sel } => {
            let count = shell.notif_count;
            let w = 424usize.min(c.w.saturating_sub(16));
            let rows_total = count + 1;
            let visible = rows_total.min(6);
            let h = 58 + visible * 58 + 34 + 20;
            let px = (c.topbar.right() as isize - w as isize - 4).max(8);
            let py = c.topbar.bottom() as isize + 8 + slide;
            glass::floater(fb, px, py, w, h, 18, GLASS_TINT_DEEP, 220, reduced, 140);
            ui::section_label(fb, px + 18, py + 16, "NOTIFICATIONS", accent);
            let mut head = FixedString::<24>::new();
            let _ = write!(head, "{} total", count);
            ui::text_right(fb, px + w as isize - 18, py + 16, head.as_str(), DIM, 1);
            fb.fill_round_rect_alpha(
                px + 14,
                py + 34,
                w.saturating_sub(28),
                1,
                0,
                Color::rgb(255, 255, 255),
                26,
            );

            let list_y = py + 44;
            if count == 0 {
                ui::icon_tile(fb, px + 18, list_y + 12, 36, Icon::Bell, accent, 36);
                fb.draw_text(px + 66, list_y + 14, "No notifications", TEXT, 1);
                fb.draw_text(
                    px + 66,
                    list_y + 32,
                    "Events and alerts appear here.",
                    MUTED,
                    1,
                );
            } else {
                let sel = sel.min(rows_total - 1);
                let start = (sel + 1).saturating_sub(visible);
                let mut ry = list_y;
                for (index, stored) in shell
                    .notifications
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(rows_total.min(start + visible).saturating_sub(start))
                {
                    if index < count {
                        let n = stored.unwrap_or(Notification {
                            title: FixedString::new(),
                            body: FixedString::new(),
                            time: FixedString::new(),
                            icon: Icon::Bell,
                            accent,
                        });
                        let selected = index == sel;
                        ui::row_highlight(
                            fb,
                            px + 8,
                            ry,
                            w.saturating_sub(16),
                            54,
                            accent,
                            selected,
                        );
                        ui::icon_tile(fb, px + 16, ry + 10, 32, n.icon, n.accent, 42);
                        let title_cap = w.saturating_sub(52 + 16 + 44) / 8;
                        fb.draw_text(
                            px + 56,
                            ry + 9,
                            ui::fit_text(n.title.as_str(), title_cap.max(6)),
                            TEXT,
                            1,
                        );
                        fb.draw_text(
                            px + 56,
                            ry + 26,
                            ui::fit_text(n.body.as_str(), (w.saturating_sub(72)) / 8),
                            MUTED,
                            1,
                        );
                        ui::text_right(fb, px + w as isize - 16, ry + 9, n.time.as_str(), DIM, 1);
                    } else {
                        let selected = index == sel;
                        ui::row_highlight(
                            fb,
                            px + 8,
                            ry,
                            w.saturating_sub(16),
                            36,
                            accent,
                            selected,
                        );
                        ui::draw_icon(
                            fb,
                            Icon::Close,
                            px + 22,
                            ry + 10,
                            16,
                            if selected { RED } else { MUTED },
                        );
                        fb.draw_text(
                            px + 46,
                            ry + 14,
                            "Clear all notifications",
                            if selected { TEXT } else { MUTED },
                            1,
                        );
                    }
                    ry += 58;
                }
            }
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 28,
                &[
                    ("UP/DOWN", "select"),
                    ("ENTER", "dismiss"),
                    ("ESC", "close"),
                ],
                accent,
            );
        }
        Overlay::Calendar { offset } => {
            let w = 364usize.min(c.w.saturating_sub(16));
            let h = 330usize;
            let px = (c.topbar.right() as isize - w as isize - 4).max(8);
            let py = c.topbar.bottom() as isize + 8 + slide;
            glass::floater(fb, px, py, w, h, 18, GLASS_TINT_DEEP, 220, reduced, 140);
            let Some(clock) = shell.clock else {
                ui::section_label(fb, px + 18, py + 16, "CALENDAR", accent);
                ui::icon_tile(fb, px + 18, py + 60, 40, Icon::Calendar, AMBER, 36);
                fb.draw_text(px + 68, py + 64, "RTC clock not available", AMBER, 1);
                fb.draw_text(px + 68, py + 82, "Calendar needs the CMOS clock.", MUTED, 1);
                draw_hints(
                    fb,
                    px + (w / 2) as isize,
                    py + h as isize - 28,
                    &[("ESC", "close")],
                    accent,
                );
                return;
            };
            let base = i32::from(clock.year) * 12 + i32::from(clock.month) - 1 + offset;
            let year = (base.div_euclid(12)) as u16;
            let month = (base.rem_euclid(12) + 1) as u8;
            let mut title = FixedString::<24>::new();
            let _ = write!(title, "{} {}", MONTH_NAMES[(month as usize - 1) % 12], year);
            fb.draw_text(px + 18, py + 14, title.as_str(), TEXT, 2);
            let mut nav = FixedString::<20>::new();
            let _ = write!(nav, "< >  UP/DOWN");
            ui::text_right(fb, px + w as isize - 18, py + 18, nav.as_str(), DIM, 1);

            let col_w = 44usize;
            let grid_w = col_w * 7;
            let gx = px + ((w - grid_w) / 2) as isize;
            let week_y = py + 48;
            for (col, day) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
                ui::text_center(
                    fb,
                    gx + (col * col_w + col_w / 2) as isize,
                    week_y,
                    day,
                    DIM,
                    1,
                );
            }
            fb.fill_round_rect_alpha(gx, week_y + 14, grid_w, 1, 0, Color::rgb(255, 255, 255), 24);
            let first_wd = rtc::weekday(year, month, 1) as i32;
            let days = i32::from(rtc::days_in_month(year, month));
            let grid_y = week_y + 24;
            for cell in 0..42i32 {
                let day = cell - first_wd + 1;
                if day < 1 || day > days {
                    continue;
                }
                let col = (cell % 7) as usize;
                let row = (cell / 7) as usize;
                let cx = gx + (col * col_w) as isize;
                let cy = grid_y + (row * 31) as isize;
                let is_today = year == clock.year && month == clock.month && day as u8 == clock.day;
                let mut label = FixedString::<4>::new();
                let _ = write!(label, "{}", day);
                if is_today {
                    fb.fill_round_rect(cx + 8, cy, 28, 26, 8, accent);
                    ui::text_center(fb, cx + 22, cy + 9, label.as_str(), BG, 1);
                } else {
                    let color = if col == 0 || col == 6 { DIM } else { TEXT };
                    ui::text_center(fb, cx + 22, cy + 9, label.as_str(), color, 1);
                }
            }
            let today = format_date_long(Some(clock));
            let mut line = FixedString::<56>::new();
            let _ = write!(line, "Today: {}", today.as_str());
            fb.draw_text(px + 18, py + h as isize - 58, line.as_str(), MUTED, 1);
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 30,
                &[("ENTER", "today"), ("ESC", "close")],
                accent,
            );
        }
        Overlay::About => {
            glass::dim(fb);
            let w = 580usize.min(c.w.saturating_sub(24));
            let h = 376usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as isize - (w / 2) as isize;
            let py = c.area.y as isize + ((c.area.h.saturating_sub(h)) / 2) as isize + slide;
            glass::floater(fb, px, py, w, h, 22, GLASS_TINT_DEEP, 222, reduced, 160);
            let logo = 44usize;
            fb.fill_round_rect_gradient(
                px + 24,
                py + 22,
                logo,
                logo,
                13,
                lighten(accent, 20),
                VIOLET,
                255,
            );
            fb.draw_text(px + 24 + 10, py + 22 + 10, "G", BG, 3);
            fb.draw_text(px + 82, py + 22, "GEMINI-OS", TEXT, 2);
            ui::chip(
                fb,
                px + 82,
                py + 46,
                "DESKTOP 0.7 - LIQUID GLASS",
                accent,
                accent,
                28,
            );
            ui::text_right(fb, px + w as isize - 24, py + 30, "About", MUTED, 1);
            fb.fill_round_rect_alpha(
                px + 20,
                py + 82,
                w.saturating_sub(40),
                1,
                0,
                Color::rgb(255, 255, 255),
                28,
            );

            let heap_stats = crate::heap::stats();
            let pmm_stats = crate::pmm::stats();
            let pid = ipc::service_pid();
            let mut facts: [FixedString<64>; 6] = [
                FixedString::new(),
                FixedString::new(),
                FixedString::new(),
                FixedString::new(),
                FixedString::new(),
                FixedString::new(),
            ];
            let _ = write!(
                facts[0],
                "Version {} - x86_64 bare-metal, no_std",
                env!("CARGO_PKG_VERSION")
            );
            let _ = write!(
                facts[1],
                "Display {} x {} - 32 bpp RGB framebuffer",
                c.w, c.h
            );
            let _ = write!(facts[2], "Software blit + quarter-res blur cache");
            let _ = write!(
                facts[3],
                "Memory {} / {} MB physical - heap {} KB used",
                pmm_stats.used_frames as u64 / 256,
                pmm_stats.frame_count as u64 / 256,
                heap_stats.used_bytes as u64 / 1024
            );
            let _ = write!(facts[4], "Services ai-service pid {} - IPC channel 0", pid);
            let _ = write!(
                facts[5],
                "Effects {} - accent {} - glass {}%",
                if reduced { "reduced" } else { "full" },
                Settings::ACCENT_NAMES[shell.settings.accent_index % 4],
                shell.settings.glass
            );
            let labels = [
                "Kernel", "Display", "Renderer", "Memory", "Services", "Theme",
            ];
            let mut ry = py + 98;
            for (label, fact) in labels.iter().zip(facts.iter()) {
                fb.draw_text(px + 26, ry, label, accent, 1);
                fb.draw_text(
                    px + 118,
                    ry,
                    ui::fit_text(fact.as_str(), (w.saturating_sub(140)) / 8),
                    TEXT,
                    1,
                );
                ry += 24;
            }
            ui::button(
                fb,
                px + (w / 2) as isize - 70,
                py + h as isize - 86,
                140,
                32,
                "CLOSE",
                accent,
                true,
                true,
            );
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 38,
                &[("ENTER", "close"), ("ESC", "close")],
                accent,
            );
        }
        Overlay::Power { sel } => {
            glass::dim(fb);
            let w = 360usize.min(c.w.saturating_sub(24));
            let h = 260usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as isize - (w / 2) as isize;
            let py = c.area.y as isize + ((c.area.h.saturating_sub(h)) / 2) as isize + slide;
            glass::floater(fb, px, py, w, h, 22, GLASS_TINT_DEEP, 222, reduced, 160);
            ui::section_label(fb, px + 22, py + 18, "POWER", accent);
            let items = ["Shutdown", "Restart", "Standby", "Reset OS"];
            let mut ry = py + 56;
            for (i, label) in items.iter().enumerate() {
                let selected = i == sel;
                if selected {
                    ui::card_tinted(
                        fb,
                        px + 20,
                        ry,
                        w.saturating_sub(40),
                        30,
                        12,
                        accent,
                        34,
                        150,
                    );
                } else {
                    ui::card(fb, px + 20, ry, w.saturating_sub(40), 30, 12);
                }
                fb.draw_text(
                    px + 32,
                    ry + 8,
                    label,
                    if selected { accent } else { TEXT },
                    1,
                );
                ry += 38;
            }
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 30,
                &[
                    ("ARROWS", "navigate"),
                    ("ENTER", "select"),
                    ("ESC", "close"),
                ],
                accent,
            );
        }
        Overlay::PowerConfirm { action } => {
            glass::dim(fb);
            let w = 420usize.min(c.w.saturating_sub(24));
            let h = 170usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as isize - (w / 2) as isize;
            let py = c.area.y as isize + ((c.area.h.saturating_sub(h)) / 2) as isize + slide;
            glass::floater(fb, px, py, w, h, 22, GLASS_TINT_DEEP, 222, reduced, 160);
            ui::section_label(fb, px + 22, py + 18, "CONFIRM", accent);
            let msg = match action {
                3 => "Vuoi veramente resettare l'OS?",
                _ => "Confirm this action?",
            };
            fb.draw_text(px + 22, py + 58, msg, TEXT, 1);
            ui::button(
                fb,
                px + 40,
                py + h as isize - 62,
                120,
                32,
                "SI",
                accent,
                true,
                true,
            );
            ui::button(
                fb,
                px + w as isize - 160,
                py + h as isize - 62,
                120,
                32,
                "NO",
                MUTED,
                false,
                true,
            );
            draw_hints(
                fb,
                px + (w / 2) as isize,
                py + h as isize - 24,
                &[("Y/S", "si"), ("N", "no"), ("ESC", "cancel")],
                accent,
            );
        }
    }
}

/// Floating hint shown while a window is in move or resize mode.
pub fn draw_hint(shell: &Shell, fb: &Framebuffer) {
    let text = match shell.move_mode {
        super::state::MoveMode::None => return,
        super::state::MoveMode::Move => "MOVE WINDOW - arrows move, ENTER done",
        super::state::MoveMode::Resize => "RESIZE WINDOW - < > width, UP/DOWN height, ENTER done",
    };
    let c = chrome(fb);
    let w = text_width(text, 1) + 44;
    let h = 32usize;
    let x = (c.w / 2) as isize - (w / 2) as isize;
    let y = c.dock.y as isize - h as isize - 16;
    let accent = shell.accent();
    fb.soft_shadow(x, y, w, h, 16, 16.0, 6.0, 110);
    fb.fill_round_rect_alpha(x, y, w, h, 16, Color::rgb(10, 14, 26), 238);
    fb.stroke_round_rect(x, y, w, h, 16, 1, accent, 170);
    ui::text_center(fb, c.w as isize / 2, y + 12, text, TEXT, 1);
}

// ---------------------------------------------------------------------------
// Mouse hit testing and pointer
// ---------------------------------------------------------------------------

/// Top bar right cluster: rectangle of the quick-settings pill and of the
/// notifications pill.
pub fn topbar_hits(c: &Chrome) -> (Rect, Rect, Rect) {
    let py = c.topbar.y + ((c.topbar.h as i32 - 28) / 2);
    let right = c.topbar.right() - 12;
    let quick = Rect::new(right - 64, py, 64, 28);
    let bell = Rect::new(quick.x - 8 - 64, py, 64, 28);
    let power = Rect::new(bell.x - 8 - 64, py, 64, 28);
    (quick, bell, power)
}

/// Dock item under a screen point.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DockHit {
    Apps,
    App(App),
}

pub fn dock_hit(c: &Chrome, x: i32, y: i32) -> Option<DockHit> {
    let d = c.dock;
    if !d.contains(x, y) {
        return None;
    }
    let items = 7usize;
    let item_w = if c.compact { 40 } else { DOCK_ITEM };
    let gap = 4usize;
    let total = items * item_w + (items - 1) * gap;
    let start_x = d.x as isize + ((d.w as isize - total as isize) / 2);
    let rel = (x as isize - start_x).max(0) as usize;
    let slot = rel / (item_w + gap);
    if slot >= items || rel % (item_w + gap) >= item_w {
        return None;
    }
    if slot == 0 {
        Some(DockHit::Apps)
    } else {
        Some(DockHit::App(App::ALL[slot - 1]))
    }
}

/// Panel rectangle of the current overlay (ignores the opening slide).
pub fn overlay_panel(shell: &Shell, c: &Chrome) -> Option<Rect> {
    match shell.overlay {
        Overlay::None => None,
        Overlay::Launcher { .. } => {
            let w = 600usize.min(c.w.saturating_sub(24));
            let h = 332usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as i32 - (w / 2) as i32;
            let py = c.area.y + ((c.area.h.saturating_sub(h)) / 2) as i32;
            Some(Rect::new(px, py, w, h))
        }
        Overlay::Quick { .. } => {
            let w = 408usize.min(c.w.saturating_sub(16));
            let px = (c.topbar.right() - w as i32 - 4).max(8);
            let py = c.topbar.bottom() + 8;
            Some(Rect::new(px, py, w, 372))
        }
        Overlay::Notifications { .. } => {
            let rows_total = shell.notif_count + 1;
            let visible = rows_total.min(6);
            let w = 424usize.min(c.w.saturating_sub(16));
            let h = 58 + visible * 58 + 34 + 20;
            let px = (c.topbar.right() - w as i32 - 4).max(8);
            let py = c.topbar.bottom() + 8;
            Some(Rect::new(px, py, w, h))
        }
        Overlay::Calendar { .. } => {
            let w = 364usize.min(c.w.saturating_sub(16));
            let px = (c.topbar.right() - w as i32 - 4).max(8);
            let py = c.topbar.bottom() + 8;
            Some(Rect::new(px, py, w, 330))
        }
        Overlay::About => {
            let w = 580usize.min(c.w.saturating_sub(24));
            let h = 376usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as i32 - (w / 2) as i32;
            let py = c.area.y + ((c.area.h.saturating_sub(h)) / 2) as i32;
            Some(Rect::new(px, py, w, h))
        }
        Overlay::Power { .. } => {
            let w = 360usize.min(c.w.saturating_sub(24));
            let h = 260usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as i32 - (w / 2) as i32;
            let py = c.area.y + ((c.area.h.saturating_sub(h)) / 2) as i32;
            Some(Rect::new(px, py, w, h))
        }
        Overlay::PowerConfirm { .. } => {
            let w = 420usize.min(c.w.saturating_sub(24));
            let h = 170usize.min(c.h.saturating_sub(24));
            let px = (c.w / 2) as i32 - (w / 2) as i32;
            let py = c.area.y + ((c.area.h.saturating_sub(h)) / 2) as i32;
            Some(Rect::new(px, py, w, h))
        }
    }
}

/// Launcher tile index (0..=4) under a screen point.
pub fn launcher_item_at(c: &Chrome, x: i32, y: i32) -> Option<usize> {
    let w = 600usize.min(c.w.saturating_sub(24));
    let h = 332usize.min(c.h.saturating_sub(24));
    let px = (c.w / 2) as i32 - (w / 2) as i32;
    let py = c.area.y + ((c.area.h.saturating_sub(h)) / 2) as i32;
    let pad = 22usize;
    let gap = 12usize;
    let cols = 3usize;
    let tile_w = (w.saturating_sub(pad * 2 + gap * (cols - 1))) / cols;
    let tile_h = 108usize;
    let grid_y = py + 50;
    let left = px + pad as i32;
    if x < left || y < grid_y {
        return None;
    }
    let rel_x = (x - left) as usize;
    let rel_y = (y - grid_y) as usize;
    let col = rel_x / (tile_w + gap);
    let row = rel_y / (tile_h + gap);
    if col >= cols || rel_x % (tile_w + gap) >= tile_w || rel_y % (tile_h + gap) >= tile_h {
        return None;
    }
    let index = row * cols + col;
    if index < 5 { Some(index) } else { None }
}

/// Quick settings row (0..=6) under a screen point. Row 6 is the
/// "OPEN SETTINGS" button.
pub fn quick_row_at(c: &Chrome, x: i32, y: i32) -> Option<usize> {
    let w = 408usize.min(c.w.saturating_sub(16));
    let px = (c.topbar.right() - w as i32 - 4).max(8);
    let py = c.topbar.bottom() + 8;
    let row_x = px + 10;
    let row_w = (w - 20) as i32;
    if x < row_x || x >= row_x + row_w {
        return None;
    }
    let rel = y - (py + 42);
    if rel < 0 {
        return None;
    }
    let row = (rel / 40) as usize;
    if row > 6 {
        return None;
    }
    if row == 6 {
        let btn_y = py + 42 + 6 * 40 + 6;
        if y < btn_y || y >= btn_y + 34 {
            return None;
        }
    }
    Some(row)
}

/// Accent swatch (0..=3) under the pointer on quick settings row 4.
pub fn quick_swatch_at(c: &Chrome, x: i32) -> Option<usize> {
    let w = 408usize.min(c.w.saturating_sub(16));
    let px = (c.topbar.right() - w as i32 - 4).max(8);
    let total = 4 * 16 + 3 * 6;
    let sx = px + w as i32 - 22 - total;
    if x < sx || x >= sx + total {
        return None;
    }
    Some(((x - sx) as usize / 22).min(3))
}

/// Glass opacity (50..=90) for a click on the quick settings slider.
pub fn quick_slider_value(c: &Chrome, x: i32) -> Option<u8> {
    let w = 408usize.min(c.w.saturating_sub(16));
    let px = (c.topbar.right() - w as i32 - 4).max(8);
    let sx = px + w as i32 - 22 - 40 - 120;
    if x < sx - 8 || x > sx + 128 {
        return None;
    }
    let rel = (x - sx).clamp(0, 120) as u32;
    Some((50 + (rel * 40 + 60) / 120) as u8)
}

/// Visible row index in the notification center: `0..count` is a
/// notification, `count` is the "clear all" row.
pub fn notifications_row_at(shell: &Shell, c: &Chrome, x: i32, y: i32) -> Option<usize> {
    let count = shell.notif_count;
    let rows_total = count + 1;
    let visible = rows_total.min(6);
    let w = 424usize.min(c.w.saturating_sub(16));
    let px = (c.topbar.right() - w as i32 - 4).max(8);
    let py = c.topbar.bottom() + 8;
    if x < px + 8 || x >= px + w as i32 - 8 {
        return None;
    }
    let sel = match shell.overlay {
        Overlay::Notifications { sel } => sel.min(rows_total - 1),
        _ => 0,
    };
    let start = (sel + 1).saturating_sub(visible);
    let rel = y - (py + 44);
    if rel < 0 {
        return None;
    }
    let row = (rel / 58) as usize;
    if row >= visible {
        return None;
    }
    let index = start + row;
    if index >= rows_total {
        return None;
    }
    if index == count && rel % 58 >= 36 {
        return None;
    }
    Some(index)
}

/// "CLOSE" button of the About dialog.
pub fn about_close_rect(c: &Chrome) -> Rect {
    let w = 580usize.min(c.w.saturating_sub(24));
    let h = 376usize.min(c.h.saturating_sub(24));
    let px = (c.w / 2) as i32 - (w / 2) as i32;
    let py = c.area.y + ((c.area.h.saturating_sub(h)) / 2) as i32;
    Rect::new(px + (w / 2) as i32 - 70, py + h as i32 - 86, 140, 32)
}

/// Pointer bitmap: `#` is the white body, `.` the dark outline, space clear.
const CURSOR_ROWS: [&str; 18] = [
    "##          ",
    "#.#         ",
    "#..#        ",
    "#...#       ",
    "#....#      ",
    "#.....#     ",
    "#......#    ",
    "#.......#   ",
    "#........#  ",
    "#.........# ",
    "#.....#....#",
    "#..#..#     ",
    "#..##.#     ",
    "#.#  #.#    ",
    "#.#  #.#    ",
    "##   #.#    ",
    "#     #.#   ",
    "       ##   ",
];

/// Draw the mouse pointer with its hotspot at the top-left corner `(x, y)`.
pub fn draw_cursor(fb: &Framebuffer, x: i32, y: i32) {
    let max_x = (fb.width() as i32 - CURSOR_ROWS[10].len() as i32).max(0);
    let max_y = (fb.height() as i32 - CURSOR_ROWS.len() as i32).max(0);
    let x = x.clamp(0, max_x) as isize;
    let y = y.clamp(0, max_y) as isize;
    for (row, line) in CURSOR_ROWS.iter().enumerate() {
        let bytes = line.as_bytes();
        let mut col = 0;
        while col < bytes.len() {
            let c = bytes[col];
            if c == b' ' {
                col += 1;
                continue;
            }
            let start = col;
            while col < bytes.len() && bytes[col] == c {
                col += 1;
            }
            let color = if c == b'#' {
                Color::rgb(248, 250, 255)
            } else {
                Color::rgb(10, 12, 22)
            };
            fb.fill_rect(x + start as isize, y + row as isize, col - start, 1, color);
        }
    }
}
