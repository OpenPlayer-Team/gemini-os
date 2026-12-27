//! Panic screen rendered on the framebuffer.
//!
//! Called from the panic handler, so it must not allocate, lock or panic.
//! Restyled with Liquid Glass aesthetics: dark graphite background, red accent
//! edge, rounded message panel, glass surface.

use gemini_framebuffer::Color;
use gemini_framebuffer::Framebuffer;
use gemini_framebuffer::text_height;

use crate::design::*;

/// Render a panic screen with the panic message.
pub fn render_panic(fb: &Framebuffer, message: &str) {
    let w = fb.width();
    let h = fb.height();

    // Background gradient.
    fb.fill_gradient_rect(0, 0, w, h, Color::rgb(18, 8, 12), Color::rgb(30, 14, 20));

    // Top accent band.
    fb.fill_rect(0, 0, w, 6, RED);
    fb.fill_rect(0, 6, w, 2, Color::rgb(120, 50, 50));

    let compact = w < 1000 || h < 640;
    let margin: usize = if compact { 24 } else { 56 };
    let title_scale = if w >= 760 { 3 } else { 2 };
    let body_scale = if compact { 1 } else { 2 };
    let mut y = (margin + 20) as isize;

    // Title with drop shadow.
    fb.draw_text(
        margin as isize + 1,
        y + 1,
        "KERNEL PANIC",
        Color::rgb(0, 0, 0),
        title_scale,
    );
    fb.draw_text(margin as isize, y, "KERNEL PANIC", TEXT, title_scale);
    y += text_height(title_scale) as isize + 24;

    // Message card: glass surface with rounded corners.
    let card_w = w.saturating_sub(margin * 2);
    let card_h = ((h as isize - y - margin as isize - 40).max(80)) as usize;
    let card_x = margin as isize;
    let card_y = y;
    draw_card(fb, card_x, card_y, card_w, card_h, RADIUS);

    let max_chars = (w.saturating_sub(margin * 2 + 40) / (8 * body_scale)).max(8);
    let line_h = text_height(body_scale) as isize + 8;
    let available = (h as isize - y - card_h as isize - margin as isize - 30).max(0);
    let max_lines = (available / line_h).max(1);

    let mut rest = message.trim();
    let mut lines = 0isize;
    let msg_x = card_x + 20;
    let msg_y = card_y + 16;
    let mut dy = msg_y;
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
        fb.draw_text(msg_x, dy, &rest[..split], TEXT, body_scale);
        rest = &rest[split..];
        dy += line_h;
        lines += 1;
    }

    // Footer: serial marker.
    fb.draw_text(
        margin as isize,
        (h.saturating_sub(margin + 14)) as isize,
        "Serial marker: GEMINI-OS:PANIC",
        MUTED,
        1,
    );
}
