/// A single-line text buffer with a caret, used while editing a cell.
///
/// The caret is a byte offset that always sits on a `char` boundary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextBuffer {
    text: String,
    cursor: usize,
}

impl TextBuffer {
    /// A buffer holding `text`, with the caret at the end.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self { text, cursor }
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

    pub fn insert(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    /// Replaces the bytes in `range` with `s` and puts the caret after it.
    ///
    /// # Panics
    /// If `range` does not lie on `char` boundaries within the text.
    pub fn replace(&mut self, range: std::ops::Range<usize>, s: &str) {
        self.text.replace_range(range.clone(), s);
        self.cursor = range.start + s.len();
    }

    pub fn backspace(&mut self) {
        let prev = self.prev_boundary();
        self.text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
    }

    pub fn delete(&mut self) {
        let next = self.next_boundary();
        self.text.replace_range(self.cursor..next, "");
    }

    pub fn move_left(&mut self) {
        self.cursor = self.prev_boundary();
    }

    pub fn move_right(&mut self) {
        self.cursor = self.next_boundary();
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor = self.text.len();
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
}
