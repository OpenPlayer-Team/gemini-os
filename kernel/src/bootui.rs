//! Panic screen rendered on the framebuffer.
//!
//! Called from the panic handler, so it must not allocate, lock or panic.
//! The normal boot screen is the text console in `console_fb.rs`.

use gemini_framebuffer::{Color, Framebuffer, text_height};

const TEXT: Color = Color::rgb(240, 243, 250);
const MUTED: Color = Color::rgb(138, 146, 168);
const DIM: Color = Color::rgb(92, 100, 122);
const PANIC_BG: Color = Color::rgb(26, 10, 14);
const RED: Color = Color::rgb(248, 113, 113);

/// Render a panic screen with the panic message.
pub fn render_panic(fb: &Framebuffer, message: &str) {
    let w = fb.width();
    let h = fb.height();
    fb.clear(PANIC_BG);
    fb.fill_rect(0, 0, w, 6, RED);

    let compact = w < 1000 || h < 640;
    let margin: usize = if compact { 24 } else { 56 };
    let title_scale = if w >= 760 { 3 } else { 2 };
    let body_scale = if compact { 1 } else { 2 };
    let mut y = (margin + 24) as isize;

    fb.draw_text(margin as isize, y, "KERNEL PANIC", TEXT, title_scale);
    y += text_height(title_scale) as isize + 20;
    fb.draw_text(
        margin as isize,
        y,
        "GEMINI-OS stopped. Reboot the machine and read the serial log.",
        MUTED,
        1,
    );
    y += 30;

    let max_chars = (w.saturating_sub(margin * 2) / (8 * body_scale)).max(8);
    let line_h = text_height(body_scale) as isize + 8;
    let available = (h as isize - y - margin as isize - 30).max(0);
    let max_lines = (available / line_h).max(1);

    let mut rest = message.trim();
    let mut lines = 0isize;
    while !rest.is_empty() && lines < max_lines {
        let mut split = 0usize;
        for (count, (index, ch)) in rest.char_indices().enumerate() {
            if count == max_chars {
                break;
            }
            split = index + ch.len_utf8();
        }
        if split == 0 {
            break;
        }
        fb.draw_text(margin as isize, y, &rest[..split], TEXT, body_scale);
        rest = &rest[split..];
        y += line_h;
        lines += 1;
    }

    fb.draw_text(
        margin as isize,
        h.saturating_sub(margin + 16) as isize,
        "Serial marker: GEMINI-OS:PANIC",
        DIM,
        1,
    );
}
