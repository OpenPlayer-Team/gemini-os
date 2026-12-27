//! Scrollable fixed-size ASCII text grid.
//!
//! The grid stores characters and a style index per cell. It handles wrapping,
//! newlines, tabs, backspace and scrolling without knowing about pixels; the
//! kernel renders the cells on the framebuffer with its own colour palette.
//! Pure logic, unit-tested on the host.

/// Style index used for plain cells.
pub const STYLE_DEFAULT: u8 = 0;

/// One character cell of a [`TextGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// ASCII byte stored in the cell (`0x20..=0x7E`).
    pub ch: u8,
    /// Colour/style index chosen by the caller.
    pub style: u8,
}

impl Cell {
    /// A blank cell with the default style.
    pub const fn blank() -> Self {
        Self {
            ch: b' ',
            style: STYLE_DEFAULT,
        }
    }
}

/// A fixed-size text grid with an automatic scrolling cursor.
#[derive(Debug, Clone)]
pub struct TextGrid<const COLS: usize, const ROWS: usize> {
    cells: [[Cell; COLS]; ROWS],
    row: usize,
    col: usize,
}

impl<const COLS: usize, const ROWS: usize> TextGrid<COLS, ROWS> {
    /// Create an empty grid with the cursor at the top-left cell.
    pub const fn new() -> Self {
        Self {
            cells: [[Cell::blank(); COLS]; ROWS],
            row: 0,
            col: 0,
        }
    }

    /// Erase every cell and move the cursor to the top-left cell.
    pub fn clear(&mut self) {
        for row in self.cells.iter_mut() {
            for cell in row.iter_mut() {
                *cell = Cell::blank();
            }
        }
        self.row = 0;
        self.col = 0;
    }

    /// Cursor row (0-based).
    pub fn row(&self) -> usize {
        self.row
    }

    /// Cursor column (0-based).
    pub fn col(&self) -> usize {
        self.col
    }

    /// Move the cursor to `(row, col)`, clamped to the grid bounds.
    ///
    /// A zero-sized grid keeps the cursor at `(0, 0)`. Moving the cursor does
    /// not change any cell.
    pub fn set_cursor(&mut self, row: usize, col: usize) {
        if ROWS == 0 || COLS == 0 {
            self.row = 0;
            self.col = 0;
            return;
        }
        self.row = row.min(ROWS - 1);
        self.col = col.min(COLS - 1);
    }

    /// All rows of the grid.
    pub fn cells(&self) -> &[[Cell; COLS]; ROWS] {
        &self.cells
    }

    /// Read one cell, or `None` when the coordinates are out of range.
    pub fn cell(&self, row: usize, col: usize) -> Option<Cell> {
        self.cells.get(row)?.get(col).copied()
    }

    /// Scroll every row up by one and clear the last row.
    pub fn scroll_up(&mut self) {
        if ROWS == 0 {
            return;
        }
        for row in 1..ROWS {
            self.cells[row - 1] = self.cells[row];
        }
        self.cells[ROWS - 1] = [Cell::blank(); COLS];
        self.row = ROWS - 1;
    }

    /// Move the cursor to column 0 of the next line, scrolling if needed.
    pub fn newline(&mut self) {
        if ROWS == 0 {
            return;
        }
        self.col = 0;
        if self.row + 1 >= ROWS {
            self.scroll_up();
        } else {
            self.row += 1;
        }
    }

    /// Erase the character before the cursor, if any.
    pub fn backspace(&mut self) {
        if COLS == 0 || ROWS == 0 {
            return;
        }
        if self.col > 0 {
            self.col -= 1;
            self.cells[self.row][self.col] = Cell::blank();
        }
    }

    /// Write one ASCII byte with `style`, honouring control characters.
    ///
    /// `\n` starts a new line, `\r` returns to column 0, `\x08` is backspace
    /// and `\t` advances to the next multiple of four columns. Bytes outside
    /// printable ASCII are stored as `?`.
    pub fn put_char(&mut self, ch: u8, style: u8) {
        if COLS == 0 || ROWS == 0 {
            return;
        }
        match ch {
            b'\n' => self.newline(),
            b'\r' => self.col = 0,
            0x08 => self.backspace(),
            b'\t' => {
                let spaces = 4 - (self.col % 4);
                for _ in 0..spaces {
                    self.put_char(b' ', style);
                }
            }
            0x20..=0x7E => {
                if self.col >= COLS {
                    self.newline();
                }
                self.cells[self.row][self.col] = Cell { ch, style };
                self.col += 1;
                if self.col >= COLS {
                    self.newline();
                }
            }
            _ => self.put_char(b'?', style),
        }
    }

    /// Write a string (one character per cell) with `style`.
    pub fn write_str(&mut self, text: &str, style: u8) {
        for ch in text.chars() {
            let byte = if ch.is_ascii() { ch as u8 } else { b'?' };
            self.put_char(byte, style);
        }
    }
}

impl<const COLS: usize, const ROWS: usize> Default for TextGrid<COLS, ROWS> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_text<const COLS: usize, const ROWS: usize>(
        grid: &TextGrid<COLS, ROWS>,
        row: usize,
    ) -> std::string::String {
        grid.cells()[row]
            .iter()
            .map(|cell| cell.ch as char)
            .collect()
    }

    #[test]
    fn writes_characters_with_styles() {
        let mut grid = TextGrid::<8, 3>::new();
        grid.write_str("AB", 2);
        assert_eq!(grid.cell(0, 0), Some(Cell { ch: b'A', style: 2 }));
        assert_eq!(grid.cell(0, 1), Some(Cell { ch: b'B', style: 2 }));
        assert_eq!(grid.cell(0, 2), Some(Cell::blank()));
        assert_eq!(grid.row(), 0);
        assert_eq!(grid.col(), 2);
        assert_eq!(grid.cell(5, 0), None);
        assert_eq!(grid.cell(0, 8), None);
    }

    #[test]
    fn wraps_at_column_end() {
        let mut grid = TextGrid::<4, 3>::new();
        grid.write_str("abcde", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 0), "abcd");
        assert_eq!(grid.cell(1, 0).unwrap().ch, b'e');
        assert_eq!(grid.row(), 1);
        assert_eq!(grid.col(), 1);
    }

    #[test]
    fn newline_scrolls_when_at_bottom() {
        let mut grid = TextGrid::<4, 2>::new();
        grid.write_str("a\nb\nc", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 0), "b   ");
        assert_eq!(row_text(&grid, 1), "c   ");
        assert_eq!(grid.row(), 1);
        assert_eq!(grid.col(), 1);
    }

    #[test]
    fn scroll_up_moves_rows_and_clears_last() {
        let mut grid = TextGrid::<4, 3>::new();
        grid.write_str("1\n2\n3\n", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 0), "2   ");
        assert_eq!(row_text(&grid, 1), "3   ");
        assert_eq!(row_text(&grid, 2), "    ");
        assert_eq!(grid.row(), 2);
        assert_eq!(grid.col(), 0);
    }

    #[test]
    fn backspace_erases_previous_cell_only() {
        let mut grid = TextGrid::<8, 2>::new();
        grid.write_str("ab", STYLE_DEFAULT);
        grid.backspace();
        assert_eq!(grid.col(), 1);
        assert_eq!(grid.cell(0, 1), Some(Cell::blank()));
        grid.backspace();
        grid.backspace(); // at column 0: no-op, prompt is not erased
        assert_eq!(grid.col(), 0);
        grid.write_str("z", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 0), "z       ");
    }

    #[test]
    fn tabs_advance_to_next_multiple_of_four() {
        let mut grid = TextGrid::<8, 1>::new();
        grid.write_str("\tx", STYLE_DEFAULT);
        assert_eq!(grid.cell(0, 4).unwrap().ch, b'x');
        grid.clear();
        grid.write_str("ab\tc", STYLE_DEFAULT);
        assert_eq!(grid.cell(0, 4).unwrap().ch, b'c');
    }

    #[test]
    fn non_printable_and_non_ascii_become_question_marks() {
        let mut grid = TextGrid::<8, 2>::new();
        grid.put_char(0x7F, STYLE_DEFAULT);
        grid.write_str("\u{00E8}", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 0), "??      ");
        grid.write_str("\r\nX", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 1), "X       ");
    }

    #[test]
    fn clear_resets_cells_cursor_and_styles() {
        let mut grid = TextGrid::<4, 2>::new();
        grid.write_str("ab", 3);
        grid.newline();
        grid.clear();
        assert_eq!(grid.row(), 0);
        assert_eq!(grid.col(), 0);
        assert_eq!(grid.cell(0, 0), Some(Cell::blank()));
    }

    #[test]
    fn set_cursor_moves_and_clamps_without_changing_cells() {
        let mut grid = TextGrid::<6, 3>::new();
        grid.write_str("ab", STYLE_DEFAULT);
        grid.set_cursor(2, 4);
        assert_eq!(grid.row(), 2);
        assert_eq!(grid.col(), 4);
        grid.set_cursor(99, 99);
        assert_eq!(grid.row(), 2);
        assert_eq!(grid.col(), 5);
        grid.set_cursor(0, 1);
        grid.write_str("Z", STYLE_DEFAULT);
        assert_eq!(row_text(&grid, 0), "aZ    ");
        assert_eq!(grid.row(), 0);
        assert_eq!(grid.col(), 2);
        assert_eq!(grid.cell(2, 4), Some(Cell::blank()));
        let mut empty = TextGrid::<0, 0>::new();
        empty.set_cursor(5, 5);
        assert_eq!(empty.row(), 0);
        assert_eq!(empty.col(), 0);
    }

    #[test]
    fn zero_sized_grid_accepts_input_without_panicking() {
        let mut grid = TextGrid::<0, 0>::new();
        grid.write_str("ignored", 1);
        grid.backspace();
        grid.newline();
        assert_eq!(grid.row(), 0);
        assert_eq!(grid.col(), 0);
    }
}
