//! Framebuffer text console with scrolling, boot log and editable input line.
//!
//! GEMINI-OS 0.3 renders a fixed 78x45 ASCII grid with the 8x8 font (scale 2 on
//! 1280x800). Boot lines, terminal output and the editable input line scroll
//! when the grid is full. The input line never wraps: the prompt takes 8 cells
//! and the line holds at most 69 characters. The console is a kernel terminal,
//! not a desktop environment.

use gemini_framebuffer::{Color, Framebuffer, GLYPH_HEIGHT, GLYPH_WIDTH, TextGrid, text_width};
use gemini_shell::LINE_MAX;

use crate::bootlog::Level;
use crate::sync::SyncUnsafeCell;

/// Grid columns (78 chars * 16 px = 1248 px at scale 2).
pub const COLS: usize = 78;
/// Grid rows (45 rows * 16 px = 720 px at scale 2).
pub const ROWS: usize = 45;

const STYLE_TEXT: u8 = 0;
const STYLE_LIME: u8 = 1;
const STYLE_LILAC: u8 = 2;
const STYLE_AMBER: u8 = 3;
const STYLE_DIM: u8 = 4;

const BG: Color = Color::rgb(8, 10, 16);
const PANEL: Color = Color::rgb(13, 16, 25);
const BORDER: Color = Color::rgb(38, 44, 62);
const TEXT: Color = Color::rgb(236, 240, 249);
const MUTED: Color = Color::rgb(138, 146, 168);
const DIM: Color = Color::rgb(92, 100, 122);
const LIME: Color = Color::rgb(180, 242, 74);
const PURPLE: Color = Color::rgb(139, 92, 246);
const LILAC: Color = Color::rgb(196, 181, 253);
const AMBER: Color = Color::rgb(251, 191, 36);
const PROMPT: &str = "gemini> ";

struct ConsoleState {
    fb: Option<Framebuffer>,
    grid: TextGrid<COLS, ROWS>,
    scale: usize,
    active: bool,
    /// Grid row that holds the prompt of the editable input line.
    line_row: usize,
    /// Grid column where the editable input text starts (after the prompt).
    line_col: usize,
}

const fn new_state() -> ConsoleState {
    ConsoleState {
        fb: None,
        grid: TextGrid::new(),
        scale: 1,
        active: false,
        line_row: 0,
        line_col: 0,
    }
}

static CONSOLE: SyncUnsafeCell<ConsoleState> = SyncUnsafeCell::new(new_state());

fn state() -> &'static mut ConsoleState {
    // SAFETY: accesses happen only in the boot path or the main loop, never
    // inside an interrupt handler, on the single boot CPU.
    unsafe { &mut *CONSOLE.get() }
}

fn style_color(style: u8) -> Color {
    match style {
        STYLE_LIME => LIME,
        STYLE_LILAC => LILAC,
        STYLE_AMBER => AMBER,
        STYLE_DIM => DIM,
        _ => TEXT,
    }
}

fn draw_border(fb: &Framebuffer, x: usize, y: usize, w: usize, h: usize, color: Color) {
    if w < 2 || h < 2 {
        return;
    }
    fb.fill_rect(x as isize, y as isize, w, 1, color);
    fb.fill_rect(x as isize, (y + h - 1) as isize, w, 1, color);
    fb.fill_rect(x as isize, y as isize, 1, h, color);
    fb.fill_rect((x + w - 1) as isize, y as isize, 1, h, color);
}

/// Start the console on `fb` and draw the frame.
///
/// The console needs at least 78 columns and 45 rows of 8x8 glyphs; it uses
/// scale 2 when the framebuffer is large enough (1280x800), otherwise 1.
pub fn init(fb: Framebuffer) {
    let double_w = COLS * GLYPH_WIDTH * 2;
    let double_h = 60 + ROWS * GLYPH_HEIGHT * 2;
    let single_w = COLS * GLYPH_WIDTH;
    let single_h = 60 + ROWS * GLYPH_HEIGHT;
    let scale = if fb.width() >= double_w && fb.height() >= double_h {
        2
    } else if fb.width() >= single_w && fb.height() >= single_h {
        1
    } else {
        0
    };
    let console = state();
    console.fb = Some(fb);
    console.grid.clear();
    console.scale = scale.max(1);
    console.active = scale > 0;
    console.line_row = 0;
    console.line_col = 0;
    if console.active {
        console
            .grid
            .write_str("GEMINI-OS terminal - boot log", STYLE_DIM);
        console.grid.newline();
    }
}

/// Append one boot report line to the grid (no redraw; call [`redraw`]).
pub fn log_line(level: Level, text: &str) {
    let console = state();
    if !console.active {
        return;
    }
    let (tag, style) = match level {
        Level::Ok => ("[ OK ] ", STYLE_LIME),
        Level::Info => ("[INFO] ", STYLE_LILAC),
        Level::Warn => ("[WARN] ", STYLE_AMBER),
    };
    console.grid.write_str(tag, style);
    console.grid.write_str(text, STYLE_TEXT);
    console.grid.newline();
}

/// Write the terminal prompt and remember where the input text starts.
///
/// Does not redraw; call [`redraw`] afterwards or use [`update_input`].
pub fn prompt() {
    let console = state();
    if !console.active {
        return;
    }
    console.grid.write_str(PROMPT, STYLE_LIME);
    console.line_row = console.grid.row();
    console.line_col = console.grid.col();
}

/// Replace the editable input line with `text` and place the cursor at
/// character offset `cursor` after the prompt, then redraw.
///
/// The whole input area (prompt end to column [`LINE_MAX`]) is cleared first
/// so the line never wraps and editing in the middle leaves no stale cells.
pub fn update_input(text: &str, cursor: usize) {
    let console = state();
    if !console.active {
        return;
    }
    let row = console.line_row.min(ROWS - 1);
    let col = console.line_col.min(COLS - 1);
    console.grid.set_cursor(row, col);
    for _ in 0..LINE_MAX {
        console.grid.put_char(b' ', STYLE_TEXT);
    }
    console.grid.set_cursor(row, col);
    console.grid.write_str(text, STYLE_TEXT);
    let cursor_col = (col + cursor).min(COLS - 1);
    console.grid.set_cursor(row, cursor_col);
    redraw();
}

/// Finish the input line: move to the next row (scrolling when needed).
///
/// Does not redraw; terminal output or a new prompt follows.
pub fn end_line() {
    let console = state();
    if !console.active {
        return;
    }
    console.grid.newline();
}

/// Print one output line on the console and redraw.
pub fn print_line(text: &str) {
    let console = state();
    if !console.active {
        return;
    }
    console.grid.write_str(text, STYLE_TEXT);
    console.grid.newline();
    redraw();
}

/// Clear the grid, print the terminal banner and a fresh prompt, redraw.
pub fn clear_screen() {
    let console = state();
    if !console.active {
        return;
    }
    console.grid.clear();
    console
        .grid
        .write_str("GEMINI-OS terminal - type 'help' for commands", STYLE_DIM);
    console.grid.newline();
    prompt();
    redraw();
}

/// Render the whole grid, header, footer and cursor on the framebuffer.
pub fn redraw() {
    let console = state();
    let Some(fb) = console.fb else {
        return;
    };
    if !console.active {
        return;
    }
    let scale = console.scale.max(1);
    let w = fb.width();
    let h = fb.height();
    let glyph_w = GLYPH_WIDTH * scale;
    let glyph_h = GLYPH_HEIGHT * scale;
    let grid_w = COLS * glyph_w;
    let grid_h = ROWS * glyph_h;
    let grid_x = w.saturating_sub(grid_w) / 2;
    let header_scale = if w >= 800 { 2 } else { 1 };
    let divider_y = if header_scale == 2 { 34 } else { 26 };
    let grid_y = divider_y + if scale == 2 { 12 } else { 8 };

    fb.clear(BG);
    let split = w * 58 / 100;
    fb.fill_rect(0, 0, split, 5, LIME);
    fb.fill_rect(split as isize, 0, w - split, 5, PURPLE);

    // Header: logo tile, product name, version, role.
    let logo = if header_scale == 2 { 22 } else { 14 };
    fb.fill_rect(16, 9, logo, logo, LIME);
    let glyph_scale = if header_scale == 2 { 2 } else { 1 };
    let glyph_size = GLYPH_HEIGHT * glyph_scale;
    let glyph_off = (logo - glyph_size) / 2;
    fb.draw_char(
        (16 + glyph_off) as isize,
        (9 + glyph_off) as isize,
        'G',
        BG,
        glyph_scale,
    );
    let title_x = 16 + logo + 10;
    let title_y = (9 + glyph_off) as isize;
    let end = fb.draw_text(title_x as isize, title_y, "GEMINI-OS", TEXT, header_scale);
    fb.draw_text(
        end + 10,
        title_y,
        concat!("v", env!("CARGO_PKG_VERSION")),
        LIME,
        header_scale,
    );
    let right = "TERMINAL | x86_64";
    let right_w = text_width(right, 1);
    if w > title_x + right_w + 60 {
        fb.draw_text(
            (w - 16 - right_w) as isize,
            (9 + (logo - GLYPH_HEIGHT) / 2) as isize,
            right,
            MUTED,
            1,
        );
    }
    fb.fill_rect(16, divider_y as isize, w.saturating_sub(32), 1, BORDER);

    // Console panel.
    fb.fill_rect(
        (grid_x as isize) - 6,
        (grid_y as isize) - 6,
        grid_w + 12,
        grid_h + 12,
        PANEL,
    );
    draw_border(
        &fb,
        grid_x - 6,
        grid_y - 6,
        grid_w + 12,
        grid_h + 12,
        BORDER,
    );

    for (row_index, row) in console.grid.cells().iter().enumerate() {
        let y = (grid_y + row_index * glyph_h) as isize;
        for (col_index, cell) in row.iter().enumerate() {
            if cell.ch == b' ' {
                continue;
            }
            let x = (grid_x + col_index * glyph_w) as isize;
            fb.draw_char(x, y, cell.ch as char, style_color(cell.style), scale);
        }
    }

    // Cursor: filled lime cell, glyph (if any) drawn in panel colour.
    let cursor_row = console.grid.row().min(ROWS - 1);
    let cursor_col = console.grid.col().min(COLS - 1);
    let cursor_x = grid_x + cursor_col * glyph_w;
    let cursor_y = grid_y + cursor_row * glyph_h;
    fb.fill_rect(cursor_x as isize, cursor_y as isize, glyph_w, glyph_h, LIME);
    if let Some(cell) = console.grid.cell(cursor_row, cursor_col) {
        if cell.ch != b' ' {
            fb.draw_char(
                cursor_x as isize,
                cursor_y as isize,
                cell.ch as char,
                PANEL,
                scale,
            );
        }
    }

    // Footer.
    let footer_y = h.saturating_sub(20);
    fb.draw_text(
        16,
        footer_y as isize,
        "Milestone 0.3 | terminal | line editor | history | PIT 100 Hz | PS/2 IRQ1",
        MUTED,
        1,
    );
    let tag = "experimental";
    let tag_w = text_width(tag, 1);
    if w > 16 + tag_w + 40 {
        fb.draw_text((w - 16 - tag_w) as isize, footer_y as isize, tag, DIM, 1);
    }
}
