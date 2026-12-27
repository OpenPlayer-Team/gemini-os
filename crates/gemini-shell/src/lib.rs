//! Terminal line editor, command history and parser for GEMINI-OS.
//!
//! The crate is `no_std` and has no hardware access: the kernel feeds logical
//! key presses into [`LineEditor`] and draws the resulting text and cursor.
//! Every rule (editing, history browsing, command parsing) is unit-tested on
//! the host.
//!
//! Limits: the input line holds at most [`LINE_MAX`] printable ASCII
//! characters, and the in-memory history keeps the last [`HISTORY_CAPACITY`]
//! non-empty commands.

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
extern crate std;

/// Maximum number of characters in one input line.
///
/// The 78-column console prints the 8-character prompt `gemini> `, so 69
/// characters leave one spare cell and the edited line never wraps.
pub const LINE_MAX: usize = 69;
/// Number of commands kept in the in-memory history.
pub const HISTORY_CAPACITY: usize = 16;

#[derive(Clone, Copy)]
struct Buffer {
    bytes: [u8; LINE_MAX],
    len: usize,
}

impl Buffer {
    const fn new() -> Self {
        Self {
            bytes: [0; LINE_MAX],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        // Only printable ASCII bytes and spaces are ever stored.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    /// Replace the contents with the printable ASCII characters of `text`,
    /// truncated to [`LINE_MAX`].
    fn set_ascii(&mut self, text: &str) {
        self.len = 0;
        for byte in text.bytes() {
            if self.len >= LINE_MAX {
                break;
            }
            if byte.is_ascii_graphic() || byte == b' ' {
                self.bytes[self.len] = byte;
                self.len += 1;
            }
        }
    }

    fn is_blank(&self) -> bool {
        self.bytes[..self.len].iter().all(|&byte| byte == b' ')
    }
}

/// In-memory command history, oldest entry first.
#[derive(Clone, Copy)]
pub struct History {
    entries: [Buffer; HISTORY_CAPACITY],
    start: usize,
    len: usize,
}

impl History {
    /// Create an empty history.
    pub const fn new() -> Self {
        Self {
            entries: [Buffer::new(); HISTORY_CAPACITY],
            start: 0,
            len: 0,
        }
    }

    /// Number of stored entries.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when no command is stored.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Entry at `index`, where `0` is the oldest stored command.
    pub fn get(&self, index: usize) -> Option<&str> {
        if index >= self.len {
            return None;
        }
        Some(self.entries[(self.start + index) % HISTORY_CAPACITY].as_str())
    }

    /// Append a command unless it is blank or equal to the newest entry.
    ///
    /// Non-ASCII bytes are dropped and the command is truncated to
    /// [`LINE_MAX`] characters. When the history is full the oldest entry is
    /// discarded. Returns `true` when an entry was stored.
    pub fn push(&mut self, line: &str) -> bool {
        let mut buffer = Buffer::new();
        buffer.set_ascii(line);
        if buffer.is_blank() {
            return false;
        }
        if self.len > 0 && self.get(self.len - 1) == Some(buffer.as_str()) {
            return false;
        }
        if self.len < HISTORY_CAPACITY {
            let slot = (self.start + self.len) % HISTORY_CAPACITY;
            self.entries[slot] = buffer;
            self.len += 1;
        } else {
            self.entries[self.start] = buffer;
            self.start = (self.start + 1) % HISTORY_CAPACITY;
        }
        true
    }
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

/// Copy of a submitted input line, owned by the caller.
#[derive(Clone, Copy)]
pub struct SubmittedLine {
    bytes: [u8; LINE_MAX],
    len: usize,
}

impl SubmittedLine {
    /// The submitted text.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }

    /// Number of characters in the submitted line.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True for an empty line.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Interactive line editor with a cursor and history browsing.
#[derive(Clone, Copy)]
pub struct LineEditor {
    line: Buffer,
    cursor: usize,
    history: History,
    browsing: Option<usize>,
    draft: Buffer,
    draft_cursor: usize,
}

impl LineEditor {
    /// Create an editor with an empty line and an empty history.
    pub const fn new() -> Self {
        Self {
            line: Buffer::new(),
            cursor: 0,
            history: History::new(),
            browsing: None,
            draft: Buffer::new(),
            draft_cursor: 0,
        }
    }

    /// Current line text.
    pub fn text(&self) -> &str {
        self.line.as_str()
    }

    /// Cursor position in characters (`0` is before the first character).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Number of characters in the current line.
    pub fn len(&self) -> usize {
        self.line.len
    }

    /// True when the current line is empty.
    pub fn is_empty(&self) -> bool {
        self.line.len == 0
    }

    /// Read-only access to the command history.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Insert one printable ASCII character at the cursor.
    ///
    /// Returns `false` when the character is not printable ASCII or the line
    /// is full. Editing a recalled history entry stops history browsing.
    pub fn insert(&mut self, ch: char) -> bool {
        if self.line.len >= LINE_MAX || !(ch.is_ascii_graphic() || ch == ' ') {
            return false;
        }
        let mut index = self.line.len;
        while index > self.cursor {
            self.line.bytes[index] = self.line.bytes[index - 1];
            index -= 1;
        }
        self.line.bytes[self.cursor] = ch as u8;
        self.line.len += 1;
        self.cursor += 1;
        self.browsing = None;
        true
    }

    /// Delete the character before the cursor.
    pub fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let remove = self.cursor - 1;
        for index in remove..self.line.len - 1 {
            self.line.bytes[index] = self.line.bytes[index + 1];
        }
        self.line.len -= 1;
        self.cursor -= 1;
        self.browsing = None;
        true
    }

    /// Delete the character at the cursor (forward delete).
    pub fn delete(&mut self) -> bool {
        if self.cursor >= self.line.len {
            return false;
        }
        for index in self.cursor..self.line.len - 1 {
            self.line.bytes[index] = self.line.bytes[index + 1];
        }
        self.line.len -= 1;
        self.browsing = None;
        true
    }

    /// Move the cursor one character to the left.
    pub fn move_left(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        true
    }

    /// Move the cursor one character to the right.
    pub fn move_right(&mut self) -> bool {
        if self.cursor >= self.line.len {
            return false;
        }
        self.cursor += 1;
        true
    }

    /// Move the cursor to the start of the line.
    pub fn move_home(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor = 0;
        true
    }

    /// Move the cursor to the end of the line.
    pub fn move_end(&mut self) -> bool {
        if self.cursor >= self.line.len {
            return false;
        }
        self.cursor = self.line.len;
        true
    }

    /// Show the previous (older) history entry in the line.
    ///
    /// The first call saves the current line as a draft. Returns `false` when
    /// the history is empty or already at the oldest entry.
    pub fn history_prev(&mut self) -> bool {
        if self.history.is_empty() {
            return false;
        }
        match self.browsing {
            None => {
                self.draft.set_ascii(self.line.as_str());
                self.draft_cursor = self.cursor;
                let newest = self.history.len() - 1;
                self.load_history(newest)
            }
            Some(0) => false,
            Some(index) => self.load_history(index - 1),
        }
    }

    /// Show the next (newer) history entry, or restore the saved draft after
    /// the newest entry. Returns `false` when not browsing history.
    pub fn history_next(&mut self) -> bool {
        match self.browsing {
            None => false,
            Some(index) if index + 1 < self.history.len() => self.load_history(index + 1),
            Some(_) => {
                self.line = self.draft;
                self.cursor = self.draft_cursor;
                self.browsing = None;
                true
            }
        }
    }

    fn load_history(&mut self, index: usize) -> bool {
        let Some(entry) = self.history.get(index) else {
            return false;
        };
        self.line.set_ascii(entry);
        self.cursor = self.line.len;
        self.browsing = Some(index);
        true
    }

    /// Submit the current line.
    ///
    /// A non-blank line is appended to the history (consecutive duplicates
    /// are skipped). The editor is then reset for the next prompt. The
    /// returned copy is independent from the editor.
    pub fn accept(&mut self) -> SubmittedLine {
        let mut out = SubmittedLine {
            bytes: [0; LINE_MAX],
            len: self.line.len,
        };
        out.bytes[..self.line.len].copy_from_slice(&self.line.bytes[..self.line.len]);
        let _ = self.history.push(out.as_str());
        self.line.clear();
        self.cursor = 0;
        self.browsing = None;
        self.draft.clear();
        self.draft_cursor = 0;
        out
    }
}

impl Default for LineEditor {
    fn default() -> Self {
        Self::new()
    }
}

/// A parsed command line: the command name and the trimmed argument text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// First word of the line.
    pub name: &'a str,
    /// Remainder of the line with leading and trailing spaces removed.
    pub args: &'a str,
}

/// Split a line into command name and arguments.
///
/// Returns `None` for an empty or whitespace-only line. Arguments keep their
/// internal spacing; only the spaces around them are removed.
pub fn parse_command(line: &str) -> Option<Command<'_>> {
    let trimmed = line.trim_matches([' ', '\t']);
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find([' ', '\t']) {
        Some(index) => Some(Command {
            name: &trimmed[..index],
            args: trimmed[index..].trim_matches([' ', '\t']),
        }),
        None => Some(Command {
            name: trimmed,
            args: "",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::String;

    fn count(history: &History) -> usize {
        history.len()
    }

    #[test]
    fn history_keeps_chronological_order() {
        let mut history = History::new();
        assert!(history.is_empty());
        assert_eq!(count(&history), 0);
        assert_eq!(history.get(0), None);
        assert!(history.push("help"));
        assert!(history.push("mem"));
        assert_eq!(count(&history), 2);
        assert_eq!(history.get(0), Some("help"));
        assert_eq!(history.get(1), Some("mem"));
        assert_eq!(history.get(2), None);
    }

    #[test]
    fn history_skips_blank_and_consecutive_duplicates() {
        let mut history = History::new();
        assert!(!history.push(""));
        assert!(!history.push("   "));
        assert!(history.push("help"));
        assert!(!history.push("help"));
        assert!(history.push("mem"));
        assert!(history.push("help"), "a non-consecutive repeat is stored");
        let entries: std::vec::Vec<&str> = (0..count(&history))
            .filter_map(|i| history.get(i))
            .collect();
        assert_eq!(entries, ["help", "mem", "help"]);
    }

    #[test]
    fn history_evicts_oldest_entries_when_full() {
        let mut history = History::new();
        let mut text = String::new();
        for index in 0..HISTORY_CAPACITY {
            text.clear();
            use core::fmt::Write as _;
            let _ = write!(text, "cmd{index}");
            assert!(history.push(&text));
        }
        assert_eq!(count(&history), HISTORY_CAPACITY);
        assert!(history.push("newest"));
        assert_eq!(count(&history), HISTORY_CAPACITY);
        assert_eq!(history.get(0), Some("cmd1"));
        assert_eq!(history.get(HISTORY_CAPACITY - 1), Some("newest"));
        assert_eq!(history.get(HISTORY_CAPACITY), None);
    }

    #[test]
    fn history_sanitises_and_truncates_entries() {
        let mut history = History::new();
        let mut long = String::new();
        for _ in 0..(LINE_MAX + 20) {
            long.push('a');
        }
        assert!(history.push(&long));
        let stored = history.get(0).unwrap_or("");
        assert_eq!(stored.len(), LINE_MAX);
        assert!(stored.bytes().all(|b| b == b'a'));
        // Non-ASCII characters are dropped.
        assert!(history.push("caf\u{00E8} ok"));
        assert_eq!(history.get(1), Some("caf ok"));
    }

    #[test]
    fn insert_places_characters_at_the_cursor() {
        let mut editor = LineEditor::new();
        assert!(editor.is_empty());
        for ch in "hlp".chars() {
            assert!(editor.insert(ch));
        }
        assert!(editor.move_left());
        assert!(editor.move_left());
        assert_eq!(editor.cursor(), 1);
        assert!(editor.insert('e'));
        assert_eq!(editor.text(), "help");
        assert_eq!(editor.cursor(), 2);
        assert!(editor.move_home());
        assert!(editor.insert('X'));
        assert_eq!(editor.text(), "Xhelp");
        assert_eq!(editor.cursor(), 1);
    }

    #[test]
    fn rejects_non_printable_characters_and_respects_line_limit() {
        let mut editor = LineEditor::new();
        assert!(!editor.insert('\n'));
        assert!(!editor.insert('\t'));
        assert!(!editor.insert('\u{00E8}'));
        for _ in 0..LINE_MAX {
            assert!(editor.insert('x'));
        }
        assert_eq!(editor.len(), LINE_MAX);
        assert!(!editor.insert('y'));
        assert!(!editor.delete());
        assert!(editor.move_home());
        assert!(!editor.insert('z'));
    }

    #[test]
    fn backspace_and_delete_edit_around_the_cursor() {
        let mut editor = LineEditor::new();
        for ch in "helo".chars() {
            editor.insert(ch);
        }
        assert!(editor.backspace());
        assert_eq!(editor.text(), "hel");
        assert!(editor.insert('l'));
        assert!(editor.insert('o'));
        assert_eq!(editor.text(), "hello");
        assert!(editor.move_left());
        assert!(editor.move_left());
        assert_eq!(editor.cursor(), 3);
        assert!(editor.backspace());
        assert_eq!(editor.text(), "helo");
        assert_eq!(editor.cursor(), 2);
        assert!(editor.delete());
        assert_eq!(editor.text(), "heo");
        assert_eq!(editor.cursor(), 2);
        assert!(editor.delete());
        assert_eq!(editor.text(), "he");
        assert!(!editor.delete());
        for _ in 0..10 {
            editor.backspace();
        }
        assert!(editor.is_empty());
        assert!(!editor.backspace());
    }

    #[test]
    fn cursor_navigation_stops_at_both_ends() {
        let mut editor = LineEditor::new();
        assert!(!editor.move_left());
        assert!(!editor.move_right());
        assert!(!editor.move_home());
        assert!(!editor.move_end());
        for ch in "abc".chars() {
            editor.insert(ch);
        }
        assert!(!editor.move_right());
        assert!(!editor.move_end());
        assert!(editor.move_left());
        assert!(editor.move_left());
        assert_eq!(editor.cursor(), 1);
        assert!(editor.move_home());
        assert_eq!(editor.cursor(), 0);
        assert!(!editor.move_home());
        assert!(editor.move_right());
        assert_eq!(editor.cursor(), 1);
        assert!(editor.move_end());
        assert_eq!(editor.cursor(), 3);
    }

    #[test]
    fn history_prev_and_next_restore_the_draft() {
        let mut editor = LineEditor::new();
        assert!(!editor.history_prev());
        assert!(!editor.history_next());
        for ch in "help".chars() {
            editor.insert(ch);
        }
        let _ = editor.accept();
        for ch in "mem".chars() {
            editor.insert(ch);
        }
        let _ = editor.accept();
        for ch in "dr".chars() {
            editor.insert(ch);
        }
        assert!(editor.history_prev());
        assert_eq!(editor.text(), "mem");
        assert!(editor.history_prev());
        assert_eq!(editor.text(), "help");
        assert!(!editor.history_prev(), "oldest entry reached");
        assert_eq!(editor.text(), "help");
        assert!(editor.history_next());
        assert_eq!(editor.text(), "mem");
        assert!(editor.history_next());
        assert_eq!(editor.text(), "dr", "draft restored");
        assert!(!editor.history_next());
        assert_eq!(editor.text(), "dr");
    }

    #[test]
    fn editing_a_recalled_command_leaves_history_browsing() {
        let mut editor = LineEditor::new();
        for ch in "help".chars() {
            editor.insert(ch);
        }
        let _ = editor.accept();
        assert!(editor.history_prev());
        assert_eq!(editor.text(), "help");
        assert!(editor.insert('s'));
        assert_eq!(editor.text(), "helps");
        assert!(!editor.history_next());
    }

    #[test]
    fn accept_stores_history_and_resets_the_editor() {
        let mut editor = LineEditor::new();
        for ch in "echo hi".chars() {
            editor.insert(ch);
        }
        assert!(editor.move_home());
        let submitted = editor.accept();
        assert_eq!(submitted.as_str(), "echo hi");
        assert_eq!(submitted.len(), 7);
        assert!(!submitted.is_empty());
        assert!(editor.is_empty());
        assert_eq!(editor.cursor(), 0);
        assert_eq!(editor.history().len(), 1);
        assert_eq!(editor.history().get(0), Some("echo hi"));

        // Empty and blank lines are not recorded.
        let empty = editor.accept();
        assert!(empty.is_empty());
        assert!(empty.as_str().is_empty());
        for _ in 0..3 {
            editor.insert(' ');
        }
        let blank = editor.accept();
        assert_eq!(blank.as_str(), "   ");
        assert_eq!(editor.history().len(), 1);
    }

    #[test]
    fn submitted_line_is_independent_from_later_edits() {
        let mut editor = LineEditor::new();
        for ch in "ticks".chars() {
            editor.insert(ch);
        }
        let submitted = editor.accept();
        for ch in "clear".chars() {
            editor.insert(ch);
        }
        assert_eq!(submitted.as_str(), "ticks");
        assert_eq!(editor.text(), "clear");
    }

    #[test]
    fn parses_simple_commands_and_arguments() {
        assert_eq!(
            parse_command("help"),
            Some(Command {
                name: "help",
                args: ""
            })
        );
        assert_eq!(
            parse_command("echo hello"),
            Some(Command {
                name: "echo",
                args: "hello"
            })
        );
        assert_eq!(
            parse_command("  echo   hello  world  "),
            Some(Command {
                name: "echo",
                args: "hello  world"
            })
        );
        assert_eq!(
            parse_command("\techo\ttext"),
            Some(Command {
                name: "echo",
                args: "text"
            })
        );
    }

    #[test]
    fn rejects_empty_and_whitespace_lines() {
        assert_eq!(parse_command(""), None);
        assert_eq!(parse_command("   "), None);
        assert_eq!(parse_command(" \t  "), None);
    }

    #[test]
    fn arguments_are_optional_and_keep_unknown_words() {
        assert_eq!(
            parse_command("no-such-command arg1 arg2"),
            Some(Command {
                name: "no-such-command",
                args: "arg1 arg2"
            })
        );
        assert_eq!(
            parse_command("echo "),
            Some(Command {
                name: "echo",
                args: ""
            })
        );
    }
}
