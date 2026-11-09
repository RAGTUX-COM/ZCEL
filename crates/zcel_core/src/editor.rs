//! A text buffer with a caret and a selection, used while editing a cell
//! and in the window's text fields.
//!
//! Offsets are bytes that always sit on `char` boundaries. The caret is
//! the moving end of the selection; the anchor, when there is one, is
//! the end that stays put. Text may hold `\n`: Home, End and the line
//! moves work within lines.

use std::ops::Range;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextBuffer {
    text: String,
    cursor: usize,
    /// The fixed end of the selection, when text is selected.
    anchor: Option<usize>,
}

/// What kind of character a word boundary separates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Space,
    Other,
}

fn class_of(c: char) -> CharClass {
    if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else if c.is_whitespace() {
        CharClass::Space
    } else {
        CharClass::Other
    }
}

impl TextBuffer {
    /// A buffer holding `text`, with the caret at the end.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            anchor: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The text split at the caret.
    pub fn split_at_cursor(&self) -> (&str, &str) {
        self.text.split_at(self.cursor)
    }

    /// The selected bytes, in order, when any are selected.
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            return None;
        }
        Some(anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    /// The fixed end of the selection, or the caret without one.
    pub fn anchor(&self) -> usize {
        self.anchor.unwrap_or(self.cursor)
    }

    pub fn selected_text(&self) -> &str {
        self.selection().map_or("", |r| &self.text[r])
    }

    /// Puts the caret at `pos`, or with `extend` keeps the far end of the
    /// selection where it is and moves this end.
    pub fn move_to(&mut self, pos: usize, extend: bool) {
        let pos = self.boundary(pos);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = pos;
    }

    /// Selects `range`, with the caret at its end.
    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = Some(self.boundary(range.start));
        self.cursor = self.boundary(range.end);
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.len();
    }

    /// Selects the word around `pos` (a double-click): a run of letters,
    /// digits and underscores, or of other characters.
    pub fn select_word_at(&mut self, pos: usize) {
        self.select(self.word_at(pos));
    }

    /// The word around `pos`.
    pub fn word_at(&self, pos: usize) -> Range<usize> {
        let pos = self.boundary(pos);
        let Some(c) = self.text[pos..]
            .chars()
            .next()
            .or_else(|| self.text[..pos].chars().next_back())
        else {
            return 0..0;
        };
        let class = class_of(c);
        let start = self.text[..pos]
            .char_indices()
            .rev()
            .take_while(|(_, c)| class_of(*c) == class)
            .last()
            .map_or(pos, |(i, _)| i);
        let end = self.text[pos..]
            .char_indices()
            .find(|(_, c)| class_of(*c) != class)
            .map_or(self.text.len(), |(i, _)| pos + i);
        start..end
    }

    /// Inserts `s` at the caret, in place of the selection.
    pub fn insert(&mut self, s: &str) {
        let range = self.selection().unwrap_or(self.cursor..self.cursor);
        self.replace(range, s);
    }

    /// Replaces the bytes in `range` with `s` and puts the caret after it.
    ///
    /// # Panics
    /// If `range` does not lie on `char` boundaries within the text.
    pub fn replace(&mut self, range: Range<usize>, s: &str) {
        self.text.replace_range(range.clone(), s);
        self.cursor = range.start + s.len();
        self.anchor = None;
    }

    /// Deletes the selection, or the character before the caret.
    pub fn backspace(&mut self) {
        if let Some(range) = self.selection() {
            self.replace(range, "");
            return;
        }
        let prev = self.prev_boundary();
        self.text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
    }

    /// Deletes the selection, or the character after the caret.
    pub fn delete(&mut self) {
        if let Some(range) = self.selection() {
            self.replace(range, "");
            return;
        }
        let next = self.next_boundary();
        self.text.replace_range(self.cursor..next, "");
    }

    /// Deletes the selection, or back to the start of the word before the
    /// caret.
    pub fn delete_word_back(&mut self) {
        if let Some(range) = self.selection() {
            self.replace(range, "");
            return;
        }
        let start = self.word_boundary_left();
        self.replace(start..self.cursor, "");
    }

    /// Left: to the start of the selection, or one character back.
    pub fn move_left(&mut self) {
        match self.selection() {
            Some(r) => self.move_to(r.start, false),
            None => self.move_to(self.prev_boundary(), false),
        }
    }

    /// Right: to the end of the selection, or one character on.
    pub fn move_right(&mut self) {
        match self.selection() {
            Some(r) => self.move_to(r.end, false),
            None => self.move_to(self.next_boundary(), false),
        }
    }

    pub fn select_left(&mut self) {
        self.move_to(self.prev_boundary(), true);
    }

    pub fn select_right(&mut self) {
        self.move_to(self.next_boundary(), true);
    }

    /// Home: the start of the caret's line.
    pub fn move_home(&mut self) {
        self.move_to(self.line_start(self.cursor), false);
    }

    /// End: the end of the caret's line.
    pub fn move_end(&mut self) {
        self.move_to(self.line_end(self.cursor), false);
    }

    pub fn select_home(&mut self) {
        self.move_to(self.line_start(self.cursor), true);
    }

    pub fn select_end(&mut self) {
        self.move_to(self.line_end(self.cursor), true);
    }

    /// To the start or end of all the text.
    pub fn move_to_edge(&mut self, end: bool, extend: bool) {
        self.move_to(if end { self.text.len() } else { 0 }, extend);
    }

    /// Moves by a word: back to the start of the word before the caret,
    /// or on to the end of the word after it.
    pub fn move_word(&mut self, forward: bool, extend: bool) {
        let to = if forward {
            self.word_boundary_right()
        } else {
            self.word_boundary_left()
        };
        self.move_to(to, extend);
    }

    /// Moves to the line above or below, keeping the column as far as it
    /// goes. Returns `false` when there is no such line.
    pub fn move_line(&mut self, up: bool, extend: bool) -> bool {
        let start = self.line_start(self.cursor);
        let column = self.text[start..self.cursor].chars().count();
        let target_start = if up {
            if start == 0 {
                return false;
            }
            self.line_start(start - 1)
        } else {
            let end = self.line_end(self.cursor);
            if end == self.text.len() {
                return false;
            }
            end + 1
        };
        let target_end = self.line_end(target_start);
        let to = self.text[target_start..target_end]
            .char_indices()
            .nth(column)
            .map_or(target_end, |(i, _)| target_start + i);
        self.move_to(to, extend);
        true
    }

    /// The number of lines the text has.
    pub fn line_count(&self) -> usize {
        self.text.split('\n').count()
    }

    /// Where the line holding `pos` starts.
    pub fn line_start(&self, pos: usize) -> usize {
        self.text[..pos].rfind('\n').map_or(0, |i| i + 1)
    }

    /// Where the line holding `pos` ends (at its `\n`, or the text's end).
    pub fn line_end(&self, pos: usize) -> usize {
        self.text[pos..]
            .find('\n')
            .map_or(self.text.len(), |i| pos + i)
    }

    /// `pos` moved back onto a `char` boundary and into the text.
    fn boundary(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.text.len());
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    fn word_boundary_left(&self) -> usize {
        let before = &self.text[..self.cursor];
        let trimmed = before.trim_end_matches(|c: char| c.is_whitespace() && c != '\n');
        let Some(last) = trimmed.chars().next_back() else {
            return trimmed.len();
        };
        if last == '\n' {
            return trimmed.len() - 1;
        }
        let class = class_of(last);
        trimmed
            .char_indices()
            .rev()
            .take_while(|(_, c)| class_of(*c) == class)
            .last()
            .map_or(trimmed.len(), |(i, _)| i)
    }

    fn word_boundary_right(&self) -> usize {
        let after = &self.text[self.cursor..];
        let skipped = after.len()
            - after
                .trim_start_matches(|c: char| c.is_whitespace() && c != '\n')
                .len();
        let rest = &after[skipped..];
        let Some(first) = rest.chars().next() else {
            return self.text.len();
        };
        if first == '\n' {
            return self.cursor + skipped + 1;
        }
        let class = class_of(first);
        let run = rest
            .char_indices()
            .find(|(_, c)| class_of(*c) != class)
            .map_or(rest.len(), |(i, _)| i);
        self.cursor + skipped + run
    }

    fn prev_boundary(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next_boundary(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }

    // ---- UTF-16 offsets, as input methods count them ----------------------

    /// The byte offset of the UTF-16 offset `offset`, clamped to the text.
    pub fn byte_of_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.text.char_indices() {
            if units >= offset {
                return i;
            }
            units += c.len_utf16();
        }
        self.text.len()
    }

    /// The UTF-16 offset of byte offset `byte`.
    pub fn utf16_of_byte(&self, byte: usize) -> usize {
        self.text[..self.boundary(byte)]
            .chars()
            .map(char::len_utf16)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_around_caret() {
        let mut b = TextBuffer::new("ac");
        b.move_left();
        b.insert("b");
        assert_eq!(b.split_at_cursor(), ("ab", "c"));
        b.backspace();
        b.delete();
        assert_eq!(b.text(), "a");
        b.move_home();
        b.backspace(); // no-op at start
        b.move_end();
        b.delete(); // no-op at end
        assert_eq!((b.text(), b.cursor()), ("a", 1));
    }

    #[test]
    fn replace_moves_caret_after_insertion() {
        let mut b = TextBuffer::new("=A1+B2");
        b.replace(4..6, "C3:D4");
        assert_eq!(b.split_at_cursor(), ("=A1+C3:D4", ""));
        b.replace(1..3, "Z9");
        assert_eq!(b.split_at_cursor(), ("=Z9", "+C3:D4"));
    }

    #[test]
    fn respects_multibyte_chars() {
        let mut b = TextBuffer::new("héllo→");
        b.backspace();
        assert_eq!(b.text(), "héllo");
        b.move_home();
        b.move_right();
        b.move_right();
        assert_eq!(b.split_at_cursor(), ("hé", "llo"));
        b.backspace();
        assert_eq!(b.text(), "hllo");
    }

    #[test]
    fn shift_moves_select_and_typing_replaces() {
        let mut b = TextBuffer::new("hello world");
        b.move_home();
        b.select_right();
        b.select_right();
        assert_eq!(b.selection(), Some(0..2));
        assert_eq!(b.selected_text(), "he");
        b.insert("J");
        assert_eq!(b.text(), "Jllo world");
        assert_eq!(b.selection(), None);
        b.select_end();
        assert_eq!(b.selected_text(), "llo world");
        b.backspace();
        assert_eq!(b.text(), "J");
    }

    #[test]
    fn plain_moves_collapse_the_selection_to_its_side() {
        let mut b = TextBuffer::new("abcdef");
        b.move_to(1, false);
        b.move_to(4, true);
        b.move_left();
        assert_eq!((b.cursor(), b.selection()), (1, None));
        b.move_to(4, true);
        b.move_right();
        assert_eq!((b.cursor(), b.selection()), (4, None));
        b.select_all();
        assert_eq!(b.selection(), Some(0..6));
        b.delete();
        assert_eq!(b.text(), "");
    }

    #[test]
    fn word_moves_and_double_click() {
        let mut b = TextBuffer::new("=SUM(A1:B2) + foo_bar");
        b.move_home();
        b.move_word(true, false);
        assert_eq!(b.cursor(), 1); // past the '='
        b.move_word(true, false);
        assert_eq!(b.cursor(), 4); // after SUM
        b.move_end();
        b.move_word(false, false);
        assert_eq!(b.split_at_cursor().1, "foo_bar");
        b.move_word(false, true);
        assert_eq!(b.selected_text(), "+ ");
        b.delete_word_back();
        assert_eq!(b.text(), "=SUM(A1:B2) foo_bar");
        b.move_end();
        b.delete_word_back();
        assert_eq!(b.text(), "=SUM(A1:B2) ");
        assert_eq!(b.word_at(2), 1..4);
        b.select_word_at(6);
        assert_eq!(b.selected_text(), "A1");
        assert_eq!(b.word_at(4), 4..5);
    }

    #[test]
    fn lines_have_their_own_home_and_end_and_moves_keep_the_column() {
        let mut b = TextBuffer::new("first\nsecond line\nx");
        b.move_to(8, false); // "se|cond"
        b.move_home();
        assert_eq!(b.cursor(), 6);
        b.move_end();
        assert_eq!(b.cursor(), 17);
        b.move_to(8, false);
        assert!(b.move_line(true, false));
        assert_eq!(b.cursor(), 2);
        assert!(!b.move_line(true, false));
        assert!(b.move_line(false, false));
        assert_eq!(b.cursor(), 8);
        assert!(b.move_line(false, false));
        assert_eq!(b.cursor(), 19); // "x" is shorter: its end
        assert!(!b.move_line(false, false));
        assert_eq!(b.line_count(), 3);
        b.move_to(6, false);
        b.move_word(false, false);
        assert_eq!(b.cursor(), 5); // just the newline
    }

    #[test]
    fn utf16_offsets_round_trip() {
        let b = TextBuffer::new("a😀b");
        assert_eq!(b.utf16_of_byte(5), 3);
        assert_eq!(b.byte_of_utf16(3), 5);
        assert_eq!(b.byte_of_utf16(1), 1);
        assert_eq!(b.byte_of_utf16(99), 6);
        assert_eq!(b.utf16_of_byte(6), 4);
    }
}
