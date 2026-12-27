//! Reusable Liquid Glass UI components and vector icons.
//!
//! All components draw with the framebuffer primitives (anti-aliased rounded
//! rectangles, circles, lines) and the design tokens. The desktop composes
//! them inside frosted glass surfaces. Text is ASCII only because the kernel

#![allow(clippy::too_many_arguments)]
//! font covers printable ASCII.

use gemini_framebuffer::{Color, Framebuffer, text_width};

use crate::design::*;

/// Vector icon set, drawn in a 24x24 design box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Grid,
    Home,
    Folder,
    Monitor,
    Sliders,
    Sparkle,
    #[allow(dead_code)]
    Terminal,
    Bell,
    Calendar,
    Layers,
    ChevronRight,
    Check,
    Close,
    Minus,
    Square,
    Clock,
    Info,
    Alert,
    Palette,
    File,
}

/// Draw an icon in the 24x24 box starting at `(x, y)` scaled to `size` pixels.
pub fn draw_icon(fb: &Framebuffer, icon: Icon, x: isize, y: isize, size: usize, color: Color) {
    draw_icon_alpha(fb, icon, x, y, size, color, 255);
}

/// Draw an icon with an explicit alpha (0..=255).
pub fn draw_icon_alpha(
    fb: &Framebuffer,
    icon: Icon,
    x: isize,
    y: isize,
    size: usize,
    color: Color,
    alpha: u8,
) {
    let k = size as f32 / 24.0;
    let px = |v: f32| x as f32 + v * k;
    let py = |v: f32| y as f32 + v * k;
    let lw = (2.1 * k).max(1.2);
    let line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        fb.draw_line(px(x0), py(y0), px(x1), py(y1), lw, color, alpha);
    };
    let dot = |cx: f32, cy: f32, r: f32| {
        fb.fill_circle(px(cx), py(cy), r * k, color, alpha);
    };
    let fill_rr = |rx: f32, ry: f32, rw: f32, rh: f32, rr: f32| {
        fb.fill_round_rect_alpha(
            px(rx) as isize,
            py(ry) as isize,
            (rw * k) as usize,
            (rh * k) as usize,
            (rr * k) as usize,
            color,
            alpha,
        );
    };
    let stroke_rr = |rx: f32, ry: f32, rw: f32, rh: f32, rr: f32| {
        fb.stroke_round_rect(
            px(rx) as isize,
            py(ry) as isize,
            (rw * k) as usize,
            (rh * k) as usize,
            (rr * k) as usize,
            (lw as usize).max(1),
            color,
            alpha,
        );
    };
    let ring = |cx: f32, cy: f32, r: f32| {
        fb.stroke_circle(px(cx), py(cy), r * k, lw, color, alpha);
    };

    match icon {
        Icon::Grid => {
            fill_rr(3.0, 3.0, 7.5, 7.5, 2.2);
            fill_rr(13.5, 3.0, 7.5, 7.5, 2.2);
            fill_rr(3.0, 13.5, 7.5, 7.5, 2.2);
            fill_rr(13.5, 13.5, 7.5, 7.5, 2.2);
        }
        Icon::Home => {
            line(2.5, 11.5, 12.0, 3.2);
            line(12.0, 3.2, 21.5, 11.5);
            line(5.2, 9.6, 5.2, 20.0);
            line(18.8, 9.6, 18.8, 20.0);
            line(5.2, 20.0, 18.8, 20.0);
            line(9.8, 20.0, 9.8, 14.2);
            line(9.8, 14.2, 14.2, 14.2);
            line(14.2, 14.2, 14.2, 20.0);
        }
        Icon::Folder => {
            line(3.0, 19.2, 3.0, 5.6);
            line(3.0, 5.6, 9.2, 5.6);
            line(9.2, 5.6, 11.6, 8.6);
            line(11.6, 8.6, 21.0, 8.6);
            line(21.0, 8.6, 21.0, 19.2);
            line(21.0, 19.2, 3.0, 19.2);
        }
        Icon::Monitor => {
            stroke_rr(3.0, 4.0, 18.0, 12.0, 2.4);
            line(6.0, 12.6, 9.6, 8.6);
            line(9.6, 8.6, 12.6, 11.6);
            line(12.6, 11.6, 17.4, 7.2);
            line(12.0, 16.2, 12.0, 19.6);
            line(8.0, 19.8, 16.0, 19.8);
        }
        Icon::Sliders => {
            line(3.4, 6.4, 20.6, 6.4);
            line(3.4, 12.0, 20.6, 12.0);
            line(3.4, 17.6, 20.6, 17.6);
            dot(8.6, 6.4, 3.1);
            dot(15.4, 12.0, 3.1);
            dot(7.2, 17.6, 3.1);
        }
        Icon::Sparkle => {
            let thin = lw * 0.82;
            let star = |a: f32, b: f32, c: f32, d: f32| {
                fb.draw_line(px(a), py(b), px(c), py(d), thin, color, alpha);
            };
            star(12.0, 2.4, 14.3, 9.7);
            star(14.3, 9.7, 21.6, 12.0);
            star(21.6, 12.0, 14.3, 14.3);
            star(14.3, 14.3, 12.0, 21.6);
            star(12.0, 21.6, 9.7, 14.3);
            star(9.7, 14.3, 2.4, 12.0);
            star(2.4, 12.0, 9.7, 9.7);
            star(9.7, 9.7, 12.0, 2.4);
            dot(18.6, 5.6, 1.45);
            dot(5.4, 18.6, 1.1);
        }
        Icon::Terminal => {
            stroke_rr(3.0, 4.2, 18.0, 15.6, 3.0);
            line(6.8, 9.0, 10.2, 12.0);
            line(10.2, 12.0, 6.8, 15.0);
            line(12.4, 15.4, 17.2, 15.4);
        }
        Icon::Bell => {
            dot(12.0, 4.6, 1.55);
            dot(12.0, 10.4, 5.3);
            fill_rr(6.7, 10.2, 10.6, 7.0, 1.4);
            fill_rr(4.2, 16.2, 15.6, 2.4, 1.2);
            dot(12.0, 20.4, 1.65);
        }
        Icon::Calendar => {
            stroke_rr(3.0, 5.2, 18.0, 15.8, 2.8);
            line(3.4, 9.6, 20.6, 9.6);
            line(8.0, 3.2, 8.0, 7.0);
            line(16.0, 3.2, 16.0, 7.0);
            dot(8.0, 13.4, 1.2);
            dot(12.0, 13.4, 1.2);
            dot(16.0, 13.4, 1.2);
            dot(8.0, 17.0, 1.15);
            dot(12.0, 17.0, 1.15);
        }
        Icon::Layers => {
            stroke_rr(3.6, 3.6, 12.4, 12.4, 3.0);
            stroke_rr(8.0, 8.0, 12.4, 12.4, 3.0);
            dot(12.0, 12.0, 1.3);
        }
        Icon::ChevronRight => {
            line(9.0, 5.4, 15.8, 12.0);
            line(15.8, 12.0, 9.0, 18.6);
        }
        Icon::Check => {
            line(4.8, 12.6, 9.8, 17.6);
            line(9.8, 17.6, 19.2, 7.0);
        }
        Icon::Close => {
            line(6.2, 6.2, 17.8, 17.8);
            line(17.8, 6.2, 6.2, 17.8);
        }
        Icon::Minus => {
            line(5.4, 12.0, 18.6, 12.0);
        }
        Icon::Square => {
            stroke_rr(5.2, 5.2, 13.6, 13.6, 2.4);
        }
        Icon::Clock => {
            ring(12.0, 12.0, 8.8);
            line(12.0, 12.0, 12.0, 6.8);
            line(12.0, 12.0, 15.8, 14.2);
        }
        Icon::Info => {
            ring(12.0, 12.0, 8.8);
            line(12.0, 11.0, 12.0, 17.2);
            dot(12.0, 7.6, 1.4);
        }
        Icon::Alert => {
            line(12.0, 4.2, 21.0, 19.4);
            line(21.0, 19.4, 3.0, 19.4);
            line(3.0, 19.4, 12.0, 4.2);
            line(12.0, 10.0, 12.0, 14.0);
            dot(12.0, 17.0, 1.25);
        }
        Icon::Palette => {
            ring(12.0, 12.0, 8.8);
            dot(8.4, 8.8, 1.5);
            dot(15.2, 8.2, 1.5);
            dot(16.6, 13.4, 1.5);
            dot(9.2, 15.4, 1.5);
        }
        Icon::File => {
            line(6.0, 3.0, 6.0, 21.0);
            line(6.0, 21.0, 18.6, 21.0);
            line(18.6, 21.0, 18.6, 8.2);
            line(18.6, 8.2, 13.4, 3.0);
            line(13.4, 3.0, 6.0, 3.0);
            line(13.4, 3.0, 13.4, 8.2);
            line(13.4, 8.2, 18.6, 8.2);
            line(9.4, 12.4, 15.2, 12.4);
            line(9.4, 15.6, 15.2, 15.6);
            line(9.4, 18.4, 13.2, 18.4);
        }
    }
}

/// Shorten `text` to at most `max_chars` characters.
pub fn fit_text(text: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    let mut end = 0usize;
    for (count, (index, ch)) in text.char_indices().enumerate() {
        if count >= max_chars {
            break;
        }
        end = index + ch.len_utf8();
    }
    &text[..end]
}

/// Draw right-aligned text ending at `right`.
pub fn text_right(
    fb: &Framebuffer,
    right: isize,
    y: isize,
    text: &str,
    color: Color,
    scale: usize,
) {
    let w = text_width(text, scale) as isize;
    fb.draw_text(right - w, y, text, color, scale);
}

/// Draw text centered on `cx`.
pub fn text_center(fb: &Framebuffer, cx: isize, y: isize, text: &str, color: Color, scale: usize) {
    let w = text_width(text, scale) as isize;
    fb.draw_text(cx - w / 2, y, text, color, scale);
}

/// Hairline border plus specular top/left highlight for a glass surface.
pub fn glass_edge(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    alpha: u8,
) {
    fb.stroke_round_rect(x, y, w, h, radius, 1, Color::rgb(255, 255, 255), alpha);
    if w > radius * 2 + 12 {
        fb.fill_round_rect_alpha(
            x + radius as isize,
            y,
            w - radius * 2,
            1,
            0,
            Color::rgb(255, 255, 255),
            alpha.saturating_add(22),
        );
    }
    if h > radius * 2 + 12 {
        fb.fill_round_rect_alpha(
            x,
            y + radius as isize,
            1,
            (h - radius * 2) / 2,
            0,
            Color::rgb(255, 255, 255),
            alpha.saturating_sub(18),
        );
    }
}

/// Inner glass card (used inside windows and panels).
pub fn card(fb: &Framebuffer, x: isize, y: isize, w: usize, h: usize, radius: usize) {
    fb.fill_round_rect_alpha(x, y, w, h, radius, Color::rgb(255, 255, 255), 12);
    fb.stroke_round_rect(x, y, w, h, radius, 1, Color::rgb(255, 255, 255), 26);
}

/// Inner card with an accent tint (selected rows, stat tiles).
pub fn card_tinted(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    radius: usize,
    accent: Color,
    tint: u8,
    border: u8,
) {
    fb.fill_round_rect_alpha(x, y, w, h, radius, accent, tint);
    fb.fill_round_rect_alpha(x, y, w, h, radius, Color::rgb(255, 255, 255), 10);
    fb.stroke_round_rect(x, y, w, h, radius, 1, accent, border);
}

/// Rounded square icon tile with a tinted background.
pub fn icon_tile(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    size: usize,
    icon: Icon,
    accent: Color,
    tint: u8,
) {
    fb.fill_round_rect_alpha(x, y, size, size, (size / 3).max(4), accent, tint);
    fb.stroke_round_rect(
        x,
        y,
        size,
        size,
        (size / 3).max(4),
        1,
        accent,
        tint.saturating_add(70),
    );
    let inset = (size / 5).max(3);
    draw_icon(
        fb,
        icon,
        x + inset as isize,
        y + inset as isize,
        size - inset * 2,
        accent,
    );
}

/// Small uppercase section label.
pub fn section_label(fb: &Framebuffer, x: isize, y: isize, text: &str, accent: Color) {
    fb.draw_text(x, y, text, accent, 1);
}

/// Pill-shaped label. Returns the total width.
pub fn chip(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    text: &str,
    fg: Color,
    bg: Color,
    bg_alpha: u8,
) -> usize {
    let w = text_width(text, 1) + 18;
    fb.fill_round_rect_alpha(x, y, w, 20, 10, bg, bg_alpha);
    fb.stroke_round_rect(x, y, w, 20, 10, 1, fg, 80);
    fb.draw_text(x + 9, y + 6, text, fg, 1);
    w
}

/// Keyboard keycap. Returns the total width.
pub fn keycap(fb: &Framebuffer, x: isize, y: isize, label: &str, accent: Color) -> usize {
    let w = (text_width(label, 1) + 12).max(20);
    fb.fill_round_rect_alpha(x, y, w, 20, 6, Color::rgb(255, 255, 255), 18);
    fb.stroke_round_rect(x, y, w, 20, 6, 1, accent, 150);
    fb.draw_text(
        x + ((w - text_width(label, 1)) / 2) as isize,
        y + 6,
        label,
        accent,
        1,
    );
    w
}

/// Toggle switch. `position` 0 = off, 255 = on.
pub fn toggle(fb: &Framebuffer, x: isize, y: isize, position: u8, accent: Color, focused: bool) {
    let (w, h) = (44usize, 24usize);
    let off = Color::rgb(88, 98, 122);
    let track = lerp_color(off, accent, position);
    let top = lighten(track, 40);
    let bottom = darken(track, 30);
    fb.fill_round_rect_gradient(x, y, w, h, h / 2, top, bottom, 255);
    if focused {
        fb.stroke_round_rect(x - 3, y - 3, w + 6, h + 6, h / 2 + 3, 2, accent, 140);
    }
    let travel = (w - h) as i32;
    let kx = x as f32 + (h / 2) as f32 + (travel * i32::from(position) / 255) as f32;
    let ky = y as f32 + (h / 2) as f32;
    fb.fill_circle(
        kx + 0.5,
        ky + 1.5,
        (h / 2 - 3) as f32,
        Color::rgb(0, 0, 0),
        50,
    );
    fb.fill_circle(kx, ky, (h / 2 - 3) as f32, Color::rgb(255, 255, 255), 255);
}

/// Horizontal slider. `value` 0..=255.
pub fn slider(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    value: u8,
    accent: Color,
    focused: bool,
) {
    let cy = y as f32 + 11.0;
    fb.fill_round_rect_alpha(x, y + 8, w, 6, 3, Color::rgb(255, 255, 255), 34);
    let fill_w = ((w as u32 * u32::from(value)) / 255).max(6) as usize;
    let top = lighten(accent, 35);
    fb.fill_round_rect_gradient(x, y + 8, fill_w.min(w), 6, 3, top, accent, 255);
    let kx = x as f32 + (w as u32 * u32::from(value)) as f32 / 255.0;
    if focused {
        fb.stroke_circle(kx, cy, 11.0, 2.0, accent, 150);
    }
    fb.fill_circle(kx, cy, 8.0, Color::rgb(255, 255, 255), 255);
    fb.stroke_circle(kx, cy, 8.0, 2.0, accent, 255);
}

/// Pill button. `primary` uses an accent gradient; otherwise a glass button.
pub fn button(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    label: &str,
    accent: Color,
    primary: bool,
    focused: bool,
) {
    let r = h / 2;
    if primary {
        fb.fill_round_rect_gradient(x, y, w, h, r, lighten(accent, 30), darken(accent, 12), 255);
        text_center(
            fb,
            x + (w / 2) as isize,
            y + ((h - 8) / 2) as isize,
            label,
            BG,
            1,
        );
    } else {
        fb.fill_round_rect_alpha(x, y, w, h, r, Color::rgb(255, 255, 255), 22);
        fb.stroke_round_rect(x, y, w, h, r, 1, Color::rgb(255, 255, 255), 46);
        text_center(
            fb,
            x + (w / 2) as isize,
            y + ((h - 8) / 2) as isize,
            label,
            TEXT,
            1,
        );
    }
    if focused {
        fb.stroke_round_rect(x - 3, y - 3, w + 6, h + 6, r + 3, 2, accent, 170);
    }
}

/// Segmented tabs. Returns the total width.
pub fn tabs(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    labels: &[&str],
    active: usize,
    accent: Color,
) -> usize {
    let mut total = 6usize;
    for label in labels {
        total += text_width(label, 1) + 24;
    }
    fb.fill_round_rect_alpha(x, y, total, 32, 16, Color::rgb(255, 255, 255), 16);
    fb.stroke_round_rect(x, y, total, 32, 16, 1, Color::rgb(255, 255, 255), 34);
    let mut cx = x + 4;
    for (index, label) in labels.iter().enumerate() {
        let w = text_width(label, 1) + 20;
        let selected = index == active;
        if selected {
            fb.fill_round_rect_gradient(
                cx,
                y + 4,
                w,
                24,
                12,
                lighten(accent, 20),
                darken(accent, 10),
                245,
            );
        }
        text_center(
            fb,
            cx + (w / 2) as isize,
            y + 12,
            label,
            if selected { BG } else { MUTED },
            1,
        );
        cx += (w + 4) as isize;
    }
    total
}

/// Text input / path field. Returns the inner text capacity in characters.
pub fn input_field(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    text: &str,
    accent: Color,
    focused: bool,
) -> usize {
    let h = 32usize;
    fb.fill_round_rect_alpha(x, y, w, h, 10, Color::rgb(0, 0, 0), 46);
    fb.stroke_round_rect(
        x,
        y,
        w,
        h,
        10,
        1,
        if focused {
            accent
        } else {
            Color::rgb(255, 255, 255)
        },
        if focused { 190 } else { 40 },
    );
    let max_chars = w.saturating_sub(24) / 8;
    fb.draw_text(x + 12, y + 12, fit_text(text, max_chars), TEXT, 1);
    max_chars
}

/// Row highlight used by lists and settings.
pub fn row_highlight(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    accent: Color,
    selected: bool,
) {
    if selected {
        fb.fill_round_rect_alpha(x, y, w, h, 10, accent, 34);
        fb.stroke_round_rect(x, y, w, h, 10, 1, accent, 130);
        fb.fill_round_rect_alpha(x + 3, y + 8, 3, h.saturating_sub(16), 1, accent, 230);
    }
}

/// Small glass tooltip anchored above `y`, centered on `cx`.
pub fn tooltip(fb: &Framebuffer, cx: isize, y: isize, text: &str, accent: Color) -> usize {
    let w = text_width(text, 1) + 24;
    let h = 26usize;
    let x = cx - (w / 2) as isize;
    let top = (y - h as isize - 8).max(4);
    fb.soft_shadow(x, top, w, h, 13, 10.0, 4.0, 90);
    fb.fill_round_rect_alpha(x, top, w, h, 13, Color::rgb(10, 14, 26), 238);
    fb.stroke_round_rect(x, top, w, h, 13, 1, accent, 120);
    text_center(fb, cx, top + 9, text, TEXT, 1);
    w
}

/// Busy/activity spinner made of fading arc segments. `phase` 0..=11.
pub fn spinner(fb: &Framebuffer, cx: f32, cy: f32, radius: f32, phase: u8, accent: Color) {
    const POINTS: [(f32, f32); 12] = [
        (1.0, 0.0),
        (0.866, 0.5),
        (0.5, 0.866),
        (0.0, 1.0),
        (-0.5, 0.866),
        (-0.866, 0.5),
        (-1.0, 0.0),
        (-0.866, -0.5),
        (-0.5, -0.866),
        (0.0, -1.0),
        (0.5, -0.866),
        (0.866, -0.5),
    ];
    let head = (phase as usize) % 12;
    let thickness = (radius * 0.34).max(1.6);
    for step in 0..9usize {
        let a = (head + 12 - step) % 12;
        let b = (a + 1) % 12;
        let alpha = ((9 - step) * 255 / 9) as u8;
        fb.draw_line(
            cx + POINTS[a].0 * radius,
            cy + POINTS[a].1 * radius,
            cx + POINTS[b].0 * radius,
            cy + POINTS[b].1 * radius,
            thickness,
            accent,
            alpha,
        );
    }
}

/// Progress bar, `value` 0..=255. Returns nothing; draws a rounded track.
pub fn progress(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    value: u8,
    accent: Color,
) {
    let r = h / 2;
    fb.fill_round_rect_alpha(x, y, w, h, r, Color::rgb(255, 255, 255), 26);
    let fill = ((w as u32 * u32::from(value)) / 255).max(h as u32) as usize;
    if value > 0 {
        fb.fill_round_rect_gradient(x, y, fill.min(w), h, r, lighten(accent, 35), accent, 255);
    }
}

/// Notification badge with a count.
pub fn badge(fb: &Framebuffer, cx: isize, cy: isize, count: u32, accent: Color) {
    let mut digit = [b'0'; 1];
    let label: &str = if count > 9 {
        "9+"
    } else {
        digit[0] = b'0' + count as u8;
        core::str::from_utf8(&digit).unwrap_or("0")
    };
    let w = (text_width(label, 1) + 10).max(18);
    let x = cx - (w / 2) as isize;
    let y = cy - 9;
    fb.fill_round_rect(x, y, w, 18, 9, accent);
    text_center(fb, cx, y + 5, label, BG, 1);
}

/// Window title-bar control dots (minimize, maximize, close).
pub fn window_controls(fb: &Framebuffer, right: isize, cy: isize, active: bool) {
    let dim = if active { 255 } else { 120 };
    let dots = [
        (Color::rgb(255, 196, 87), Icon::Minus),
        (Color::rgb(104, 222, 140), Icon::Square),
        (Color::rgb(255, 107, 107), Icon::Close),
    ];
    for (index, (color, icon)) in dots.iter().enumerate() {
        let cx = right - 14 - (2 - index as isize) * 22;
        fb.fill_circle(cx as f32, cy as f32, 7.0, *color, dim);
        draw_icon_alpha(fb, *icon, cx - 5, cy - 5, 10, Color::rgb(14, 18, 28), dim);
    }
}

/// Error / empty-state panel with icon, title and two explanation lines.
pub fn error_banner(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    title: &str,
    line1: &str,
    line2: &str,
    accent: Color,
) {
    card(fb, x, y, w, h, CARD_RADIUS);
    let cx = x + (w / 2) as isize;
    let icon_size = 44usize;
    let icon_y = y + 26;
    fb.fill_round_rect_alpha(
        cx - (icon_size / 2) as isize,
        icon_y,
        icon_size,
        icon_size,
        icon_size / 3,
        accent,
        36,
    );
    fb.stroke_round_rect(
        cx - (icon_size / 2) as isize,
        icon_y,
        icon_size,
        icon_size,
        icon_size / 3,
        1,
        accent,
        140,
    );
    draw_icon(fb, Icon::Alert, cx - 12, icon_y + 10, 24, accent);
    text_center(fb, cx, icon_y + icon_size as isize + 18, title, TEXT, 2);
    let max_chars = w.saturating_sub(48) / 8;
    text_center(
        fb,
        cx,
        icon_y + icon_size as isize + 50,
        fit_text(line1, max_chars),
        MUTED,
        1,
    );
    text_center(
        fb,
        cx,
        icon_y + icon_size as isize + 70,
        fit_text(line2, max_chars),
        DIM,
        1,
    );
}

/// Toast card: icon tile, title, body and a remaining-time progress line.
#[allow(clippy::too_many_arguments)]
pub fn toast(
    fb: &Framebuffer,
    x: isize,
    y: isize,
    w: usize,
    h: usize,
    icon: Icon,
    accent: Color,
    title: &str,
    body: &str,
    remaining: u8,
) {
    fb.fill_round_rect_alpha(x, y, w, h, 16, Color::rgb(10, 14, 28), 236);
    fb.stroke_round_rect(x, y, w, h, 16, 1, accent, 120);
    fb.fill_round_rect_alpha(x + 3, y + 12, 3, h.saturating_sub(24), 1, accent, 230);
    icon_tile(fb, x + 16, y + (h as isize - 34) / 2, 34, icon, accent, 42);
    fb.draw_text(
        x + 62,
        y + 14,
        fit_text(title, (w.saturating_sub(84)) / 8),
        TEXT,
        1,
    );
    fb.draw_text(
        x + 62,
        y + 32,
        fit_text(body, (w.saturating_sub(84)) / 8),
        MUTED,
        1,
    );
    let track = w.saturating_sub(32);
    fb.fill_round_rect_alpha(
        x + 16,
        y + h as isize - 9,
        track,
        2,
        1,
        Color::rgb(255, 255, 255),
        22,
    );
    let done = (track as u32 * u32::from(remaining) / 255) as usize;
    if done > 1 {
        fb.fill_round_rect(x + 16, y + h as isize - 9, done, 2, 1, accent);
    }
}
