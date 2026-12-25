//! Framebuffer boot report rendered by GEMINI-OS 0.1.
//!
//! This is the kernel boot console, not a desktop environment. It shows the
//! facts collected in [`BootLog`] during start-up. Desktop, terminal, settings
//! and AI applications belong to later milestones.

use gemini_framebuffer::{Color, Framebuffer, text_height, text_width};

use crate::bootlog::{BootLog, Level};

// Dark theme with lime and purple accents.
const BG: Color = Color::rgb(8, 10, 16);
const PANEL: Color = Color::rgb(16, 19, 28);
const BORDER: Color = Color::rgb(38, 44, 62);
const TEXT: Color = Color::rgb(240, 243, 250);
const MUTED: Color = Color::rgb(138, 146, 168);
const DIM: Color = Color::rgb(92, 100, 122);
const LIME: Color = Color::rgb(180, 242, 74);
const PURPLE: Color = Color::rgb(139, 92, 246);
const LILAC: Color = Color::rgb(196, 181, 253);
const AMBER: Color = Color::rgb(251, 191, 36);
const PANIC_BG: Color = Color::rgb(26, 10, 14);
const RED: Color = Color::rgb(248, 113, 113);

/// Slice `text` to at most `max_chars` characters.
fn fit_chars(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

/// Draw a 1-pixel rectangular outline.
fn draw_border(fb: &Framebuffer, x: usize, y: usize, w: usize, h: usize, color: Color) {
    if w < 2 || h < 2 {
        return;
    }
    fb.fill_rect(x as isize, y as isize, w, 1, color);
    fb.fill_rect(x as isize, (y + h - 1) as isize, w, 1, color);
    fb.fill_rect(x as isize, y as isize, 1, h, color);
    fb.fill_rect((x + w - 1) as isize, y as isize, 1, h, color);
}

/// Render the boot report on the framebuffer.
pub fn render(fb: &Framebuffer, log: &BootLog) {
    let w = fb.width();
    let h = fb.height();
    fb.clear(BG);

    // Two-colour accent bar along the top edge.
    let split = w * 58 / 100;
    fb.fill_rect(0, 0, split, 5, LIME);
    fb.fill_rect(split as isize, 0, w - split, 5, PURPLE);

    let compact = w < 1000 || h < 640;
    let margin: usize = if compact { 24 } else { 56 };
    let title_scale = if w >= 760 { 3 } else { 2 };
    let body_scale = if compact { 1 } else { 2 };

    // Logo tile with the letter G.
    let logo_size = if compact { 36 } else { 48 };
    let logo_x = margin;
    let logo_y = margin;
    fb.fill_rect(logo_x as isize, logo_y as isize, logo_size, logo_size, LIME);
    let glyph_scale = if compact { 3 } else { 4 };
    let glyph_size = text_height(glyph_scale);
    let glyph_off = (logo_size - glyph_size) / 2;
    fb.draw_text(
        (logo_x + glyph_off) as isize,
        (logo_y + glyph_off) as isize,
        "G",
        BG,
        glyph_scale,
    );

    // Title and subtitle.
    let title_x = logo_x + logo_size + if compact { 12 } else { 20 };
    let title_y = logo_y + 2;
    let subtitle_y = title_y + text_height(title_scale) + if compact { 5 } else { 8 };
    fb.draw_text(
        title_x as isize,
        title_y as isize,
        "GEMINI-OS",
        TEXT,
        title_scale,
    );
    fb.draw_text(
        title_x as isize,
        subtitle_y as isize,
        "Bare-metal x86_64 kernel | Limine protocol | Milestone 0.1",
        MUTED,
        1,
    );

    // Purple version pill in the top-right corner.
    let version_label = concat!("v", env!("CARGO_PKG_VERSION"));
    let pill_scale = if compact { 1 } else { 2 };
    let pill_pad_x = if compact { 10 } else { 16 };
    let pill_pad_y = if compact { 6 } else { 9 };
    let pill_w = text_width(version_label, pill_scale) + 2 * pill_pad_x;
    let pill_h = text_height(pill_scale) + 2 * pill_pad_y;
    if w >= margin * 2 + pill_w {
        let pill_x = w - margin - pill_w;
        fb.fill_rect(pill_x as isize, logo_y as isize, pill_w, pill_h, PURPLE);
        fb.draw_text(
            (pill_x + pill_pad_x) as isize,
            (logo_y + pill_pad_y) as isize,
            version_label,
            TEXT,
            pill_scale,
        );
    }

    // Header divider.
    let header_bottom = logo_y + logo_size + if compact { 14 } else { 20 };
    fb.fill_rect(
        margin as isize,
        header_bottom as isize,
        w.saturating_sub(margin * 2),
        1,
        BORDER,
    );

    // Boot report card geometry.
    let card_x = margin;
    let card_y = header_bottom + if compact { 12 } else { 20 };
    let card_w = w.saturating_sub(margin * 2);
    let footer_y = h.saturating_sub(margin + text_height(1) + 6);
    let card_bottom = footer_y.saturating_sub(if compact { 10 } else { 18 });

    if card_w >= 240 && card_bottom > card_y + 80 {
        let card_h = card_bottom - card_y;
        fb.fill_rect(card_x as isize, card_y as isize, card_w, card_h, PANEL);
        draw_border(fb, card_x, card_y, card_w, card_h, BORDER);

        let card_pad = if compact { 14 } else { 24 };
        let card_header_h = if compact { 30 } else { 44 };
        let header_text_y = card_y + (card_header_h - text_height(1)) / 2;

        fb.fill_rect(
            (card_x + card_pad) as isize,
            header_text_y as isize,
            8,
            8,
            LIME,
        );
        fb.draw_text(
            (card_x + card_pad + 18) as isize,
            header_text_y as isize,
            "BOOT REPORT",
            LILAC,
            1,
        );

        let (status, status_color) = if log.has_warnings() {
            ("BOOT COMPLETED WITH WARNINGS", AMBER)
        } else {
            ("BOOT SEQUENCE COMPLETE", LIME)
        };
        let status_w = text_width(status, 1);
        if card_w > card_pad * 2 + status_w + 180 {
            fb.draw_text(
                (card_x + card_w - card_pad - status_w) as isize,
                header_text_y as isize,
                status,
                status_color,
                1,
            );
        }
        fb.fill_rect(
            (card_x + card_pad) as isize,
            (card_y + card_header_h - 1) as isize,
            card_w - card_pad * 2,
            1,
            BORDER,
        );

        // Report rows. The bottom of the card holds a roadmap strip when there
        // is enough height for it.
        let row_text_h = text_height(body_scale);
        let row_h = row_text_h + if compact { 8 } else { 14 };
        let rows_top = card_y + card_header_h + if compact { 10 } else { 16 };
        let next_block_h: usize = if compact { 64 } else { 96 };
        let show_next = card_h > card_header_h + next_block_h + row_h * 3;
        let strip_top = card_y + card_h - next_block_h;
        let rows_bottom = if show_next {
            strip_top.saturating_sub(if compact { 8 } else { 14 })
        } else {
            (card_y + card_h).saturating_sub(if compact { 8 } else { 12 })
        };
        let max_rows = rows_bottom.saturating_sub(rows_top) / row_h;
        let entries = log.entries();
        let shown = entries.len().min(max_rows);

        let chip_x = card_x + card_pad;
        let label_gap = 16usize;
        let status_col_w = text_width("WARN", body_scale) + label_gap;
        let label_x = chip_x + status_col_w;
        let label_px = card_w.saturating_sub(card_pad * 2 + status_col_w);
        let max_chars = (label_px / (8 * body_scale)).max(1);

        for (index, entry) in entries.iter().take(shown).enumerate() {
            let row_y = rows_top + index * row_h;
            let text_y = (row_y + (row_h - row_text_h) / 2) as isize;
            let (chip, chip_color) = match entry.level {
                Level::Ok => ("OK", LIME),
                Level::Info => ("INFO", LILAC),
                Level::Warn => ("WARN", AMBER),
            };
            fb.draw_text(chip_x as isize, text_y, chip, chip_color, body_scale);
            fb.draw_text(
                label_x as isize,
                text_y,
                fit_chars(entry.text.as_str(), max_chars),
                TEXT,
                body_scale,
            );
        }

        if show_next {
            let inner_w = card_w.saturating_sub(card_pad * 2);
            let max_chars = (inner_w / 8).max(1);
            fb.fill_rect(
                (card_x + card_pad) as isize,
                strip_top as isize,
                inner_w,
                1,
                BORDER,
            );
            let base_y = strip_top + if compact { 10 } else { 16 };
            let line_gap = if compact { 15 } else { 18 };
            fb.fill_rect((card_x + card_pad) as isize, base_y as isize, 8, 8, PURPLE);
            fb.draw_text(
                (card_x + card_pad + 18) as isize,
                base_y as isize,
                "NEXT: MILESTONE 0.2",
                LILAC,
                1,
            );
            fb.draw_text(
                (card_x + card_pad) as isize,
                (base_y + line_gap) as isize,
                fit_chars(
                    "Memory allocator, GDT/IDT, timer, keyboard input.",
                    max_chars,
                ),
                MUTED,
                1,
            );
            fb.draw_text(
                (card_x + card_pad) as isize,
                (base_y + line_gap * 2) as isize,
                fit_chars(
                    "This 0.1 build covers the verified boot path only. No desktop, storage, network or AI yet.",
                    max_chars,
                ),
                DIM,
                1,
            );
        }
    }

    // Footer outside the card.
    let footer = "GEMINI-OS 0.1.0 | bare-metal x86_64 kernel | experimental";
    let fit = (w.saturating_sub(margin * 2) / 8).max(1);
    let footer_shown = fit_chars(footer, fit);
    fb.draw_text(margin as isize, footer_y as isize, footer_shown, MUTED, 1);

    let right = "QEMU x86_64 | Limine 12";
    let right_w = text_width(right, 1);
    let left_w = text_width(footer_shown, 1);
    if margin * 2 + left_w + 24 + right_w <= w {
        fb.draw_text(
            (w - margin - right_w) as isize,
            footer_y as isize,
            right,
            DIM,
            1,
        );
    }
}

/// Render a panic screen. Called from the panic handler, so it must not
/// allocate, lock or panic.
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
