//! A text buffer with a caret and a selection, used while editing a cell
//! and in the window's text fields.
//!
//! Offsets are bytes that always sit on `char` boundaries. The caret is
//! the moving end of the selection; the anchor, when there is one, is
//! the end that stays put. Text may hold `\n`: Home, End and the line
//! moves work within lines.
//!
//! A cell's text may also carry fonts in runs, as rich text does: then
//! every edit keeps the runs around it, typed text taking the font of the
//! character before it (or of the first it replaces), as in Excel.
//!
//! A buffer remembers what it held before each run of typing or deleting,
//! for undo and redo inside the entry, until it is dropped.

use std::ops::Range;
use std::sync::Arc;

use crate::rich::{RichText, RunFont, TextRun};

/// A run of the text: its length in bytes and its font, `None` being the
/// cell's.
type Span = (usize, Option<RunFont>);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextBuffer {
    text: String,
    cursor: usize,
    /// The fixed end of the selection, when text is selected.
    anchor: Option<usize>,
    /// The text's fonts in runs that add up to its length, once it has
    /// been given any; `None` for plain text.
    runs: Option<Vec<Span>>,
    /// The font the next text typed takes, set by a font change with
    /// nothing selected; moving the caret drops it.
    typing: Option<Option<RunFont>>,
    history: History,
}

/// The most steps an entry can be taken back.
const MAX_STEPS: usize = 200;

/// The most bytes of text the steps may hold together, as each holds all of
/// what the buffer held; the last step is kept however long it is.
const MAX_HELD: usize = 32 << 20;

/// What a buffer held at some moment, to go back to.
#[derive(Debug)]
struct Moment {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
    runs: Option<Vec<Span>>,
}

/// What the next change to the text does to the step before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Run {
    /// It is a step of its own.
    #[default]
    Ended,
    /// Typing goes into the same step.
    Typing,
    /// Deleting with Backspace does.
    Deleting,
}

/// The steps a buffer can be taken back and forward. It is no part of
/// what the buffer holds: two buffers are equal whatever was done to them.
#[derive(Debug, Clone, Default)]
struct History {
    undo: Vec<Arc<Moment>>,
    redo: Vec<Arc<Moment>>,
    run: Run,
    /// Whether typing and Backspace after each other are one step.
    joined: bool,
}

impl PartialEq for History {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for History {}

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
            runs: None,
            typing: None,
            history: History::default(),
        }
    }

    /// A buffer for a cell's entry that holds `text`, typed in place of
    /// all of `held`, which undo brings back.
    pub fn typed_over(mut held: Self, text: &str) -> Self {
        let mut b = Self::new(text).joining();
        // Brought back, it is selected, as in Excel.
        held.select_all();
        b.history.undo.push(Arc::new(held.moment()));
        b.history.run = Run::Typing;
        b
    }

    /// The buffer with typing and Backspace in turn as one step, as Excel
    /// has it in a cell; in the fields of its dialogs each is a step.
    pub fn joining(mut self) -> Self {
        self.history.joined = true;
        self
    }

    /// A buffer holding `rich`'s text in its runs, with the caret at the
    /// end. Phonetic guides are not carried.
    pub fn rich(rich: &RichText) -> Self {
        let mut b = Self::new(rich.text());
        let mut runs: Vec<Span> = rich
            .runs
            .iter()
            .map(|r| (r.text.len(), r.font.clone()))
            .collect();
        normalize(&mut runs);
        b.runs = Some(runs);
        b
    }

    // ---- Undo ------------------------------------------------------------

    fn moment(&self) -> Moment {
        Moment {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
            runs: self.runs.clone(),
        }
    }

    /// Takes the buffer to `moment` and gives the one it was in.
    fn go_to(&mut self, moment: &Moment) -> Arc<Moment> {
        let now = Arc::new(self.moment());
        self.text.clone_from(&moment.text);
        self.cursor = moment.cursor;
        self.anchor = moment.anchor;
        self.runs.clone_from(&moment.runs);
        self.typing = None;
        self.history.run = Run::Ended;
        now
    }

    /// Notes what the buffer holds before a change of the kind `run`,
    /// unless the change goes on with the last.
    fn before_change(&mut self, run: Run) {
        let last = self.history.run;
        let goes_on = last != Run::Ended && (last == run || self.history.joined);
        self.history.run = run;
        self.history.redo.clear();
        if goes_on {
            return;
        }
        if self.history.undo.len() == MAX_STEPS {
            self.history.undo.remove(0);
        }
        let now = self.moment();
        let steps = &mut self.history.undo;
        let mut held = now.text.len() + steps.iter().map(|m| m.text.len()).sum::<usize>();
        while held > MAX_HELD && !steps.is_empty() {
            held -= steps.remove(0).text.len();
        }
        steps.push(Arc::new(now));
    }

    /// Makes the next change a step of its own, whatever came before it.
    /// Moving the caret does so too.
    pub fn end_step(&mut self) {
        self.history.run = Run::Ended;
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// Takes back the last run of typing or deleting, the last text pasted
    /// or whatever else changed the text. Says whether there was any.
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.history.undo.pop() else {
            return false;
        };
        let now = self.go_to(&step);
        self.history.redo.push(now);
        true
    }

    /// Does again what [`TextBuffer::undo`] took back last.
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.history.redo.pop() else {
            return false;
        };
        let now = self.go_to(&step);
        self.history.undo.push(now);
        true
    }

    /// Whether the text carries fonts in runs.
    pub fn is_rich(&self) -> bool {
        self.runs.is_some()
    }

    /// The text in its runs, when it carries any: neighbours in the same
    /// font joined, empty runs left out.
    pub fn rich_text(&self) -> Option<RichText> {
        let runs = self.runs.as_ref()?;
        let mut at = 0;
        let runs = runs
            .iter()
            .map(|(len, font)| {
                let text = self.text[at..at + len].to_owned();
                at += len;
                TextRun {
                    text,
                    font: font.clone(),
                }
            })
            .collect();
        Some(RichText {
            runs,
            phonetic: String::new(),
        })
    }

    /// The runs with their byte ranges; none for plain text.
    pub fn spans(&self) -> Vec<(Range<usize>, Option<&RunFont>)> {
        let mut at = 0;
        self.runs
            .iter()
            .flatten()
            .map(|(len, font)| {
                let range = at..at + len;
                at = range.end;
                (range, font.as_ref())
            })
            .collect()
    }

    /// The font of the character starting at byte `pos` (`None`: the
    /// cell's, or past the end).
    pub fn font_at(&self, pos: usize) -> Option<&RunFont> {
        let mut at = 0;
        for (len, font) in self.runs.iter().flatten() {
            if pos < at + len {
                return font.as_ref();
            }
            at += len;
        }
        None
    }

    /// The font text put in at `range` takes: that of the first character
    /// it replaces, or with nothing replaced that of the character before
    /// it (of the first, at the start), as Excel types.
    fn font_for(&self, range: &Range<usize>) -> Option<RunFont> {
        if let Some(font) = &self.typing {
            return font.clone();
        }
        let pos = if range.is_empty() && range.start > 0 {
            self.text[..range.start]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        } else {
            range.start
        };
        self.font_at(pos).cloned()
    }

    /// The font typing would put in now, which a font change starts from:
    /// the first selected character's, else the one typing at the caret
    /// takes. `None` is the cell's.
    pub fn typing_font(&self) -> Option<RunFont> {
        let range = self.selection().unwrap_or(self.cursor..self.cursor);
        self.font_for(&range)
    }

    /// Changes the fonts of the selected text with `f`, which is given
    /// each run's font (`None`: the cell's) and returns the new one. With
    /// nothing selected it changes the font the next typing takes. Either
    /// way the text carries runs from now on.
    pub fn restyle(&mut self, f: impl Fn(Option<&RunFont>) -> Option<RunFont>) {
        if self.selection().is_some() {
            self.end_step();
            self.before_change(Run::Ended);
        }
        let len = self.text.len();
        if self.runs.is_none() {
            self.runs = Some(if len == 0 {
                Vec::new()
            } else {
                vec![(len, None)]
            });
        }
        let Some(range) = self.selection() else {
            let font = f(self.typing_font().as_ref());
            self.typing = Some(font);
            return;
        };
        let runs = self.runs.as_mut().expect("rich");
        let start = split(runs, range.start);
        let end = split(runs, range.end);
        for span in &mut runs[start..end] {
            span.1 = f(span.1.as_ref());
        }
        normalize(runs);
    }

    /// Replaces the bytes in `range` with `s`, keeping the runs around
    /// them; `s` takes the font typing there takes.
    fn splice(&mut self, range: Range<usize>, s: &str) {
        if range.is_empty() && s.is_empty() {
            return;
        }
        self.before_change(if s.is_empty() {
            Run::Deleting
        } else {
            Run::Typing
        });
        let font = self.runs.is_some().then(|| self.font_for(&range));
        let emptied = s.is_empty() && !range.is_empty() && range == (0..self.text.len());
        if let (Some(font), Some(runs)) = (font, &mut self.runs) {
            let start = split(runs, range.start);
            let end = split(runs, range.end);
            runs.splice(start..end, [(s.len(), font.clone())]);
            normalize(runs);
            // Text typed after all of it is deleted takes its font.
            self.typing = emptied.then_some(font);
        }
        self.text.replace_range(range, s);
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
        self.typing = None;
        self.end_step();
    }

    /// Selects `range`, with the caret at its end.
    pub fn select(&mut self, range: Range<usize>) {
        self.end_step();
        self.anchor = Some(self.boundary(range.start));
        self.cursor = self.boundary(range.end);
        self.typing = None;
    }

    pub fn select_all(&mut self) {
        self.end_step();
        self.anchor = Some(0);
        self.cursor = self.text.len();
        self.typing = None;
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

    /// Puts `s` after the caret, which stays, as part of what is typed.
    pub fn insert_after(&mut self, s: &str) {
        self.splice(self.cursor..self.cursor, s);
    }

    /// Inserts `s` as pasting does: a step of its own.
    pub fn paste(&mut self, s: &str) {
        self.end_step();
        self.insert(s);
        self.end_step();
    }

    /// Offers `rest` after the caret, selected, so that typing goes over
    /// it: a step of its own, as Excel has a suggestion.
    pub fn suggest(&mut self, rest: &str) {
        let start = self.cursor;
        self.end_step();
        self.insert(rest);
        self.select(start..self.cursor);
    }

    /// Puts `s` in place of `range`, away from the caret, which stays in
    /// the text it is in: a correction, and a step of its own.
    pub fn correct(&mut self, range: Range<usize>, s: &str) {
        let moved = |pos: usize| {
            if pos >= range.end {
                pos - range.len() + s.len()
            } else {
                pos.min(range.start)
            }
        };
        let (cursor, anchor) = (moved(self.cursor), self.anchor.map(moved));
        self.end_step();
        self.splice(range.clone(), s);
        (self.cursor, self.anchor) = (cursor, anchor);
        self.end_step();
    }

    /// Puts `text` in place of all there is, with the caret at `caret`, as
    /// a step of its own. The text is plain from then on.
    pub fn rewrite(&mut self, text: String, caret: usize) {
        if self.text != text {
            self.end_step();
            self.before_change(Run::Ended);
            self.text = text;
            self.runs = None;
        }
        self.move_to(caret, false);
    }

    /// [`TextBuffer::select`] for an input method, which goes on
    /// composing what it selects: the step it is in goes on too.
    pub fn select_composed(&mut self, range: Range<usize>) {
        let run = self.history.run;
        self.select(range);
        self.history.run = run;
    }

    /// Replaces the bytes in `range` with `s` and puts the caret after it.
    ///
    /// # Panics
    /// If `range` does not lie on `char` boundaries within the text.
    pub fn replace(&mut self, range: Range<usize>, s: &str) {
        self.splice(range.clone(), s);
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
        self.splice(prev..self.cursor, "");
        self.cursor = prev;
        // A selection made and taken back leaves its fixed end behind.
        self.anchor = None;
    }

    /// Deletes the selection, or the character after the caret.
    pub fn delete(&mut self) {
        // Each press is a step in Excel.
        self.end_step();
        if let Some(range) = self.selection() {
            self.replace(range, "");
        } else {
            // Undo brings the character back selected, as in Excel.
            let at = self.cursor;
            let next = self.next_boundary();
            if next > at {
                (self.anchor, self.cursor) = (Some(at), next);
                self.replace(at..next, "");
            }
            self.anchor = None;
        }
        self.end_step();
    }

    /// Deletes the selection, or back to the start of the word before the
    /// caret.
    pub fn delete_word_back(&mut self) {
        self.end_step();
        let start = self.word_boundary_left();
        let range = self.selection().unwrap_or(start..self.cursor);
        self.replace(range, "");
        self.end_step();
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

/// Makes `pos` a boundary between runs, and returns the index of the run
/// starting there (the runs' count at the end).
fn split(runs: &mut Vec<Span>, pos: usize) -> usize {
    let mut at = 0;
    for i in 0..runs.len() {
        if at == pos {
            return i;
        }
        let len = runs[i].0;
        if pos < at + len {
            let font = runs[i].1.clone();
            runs[i].0 = pos - at;
            runs.insert(i + 1, (at + len - pos, font));
            return i + 1;
        }
        at += len;
    }
    runs.len()
}

/// Drops empty runs and joins neighbours in the same font.
fn normalize(runs: &mut Vec<Span>) {
    runs.retain(|(len, _)| *len > 0);
    runs.dedup_by(|next, prev| {
        if next.1 == prev.1 {
            prev.0 += next.0;
            true
        } else {
            false
        }
    });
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

    /// A selection made and taken back is none: Backspace and Delete after
    /// it leave nothing selected, least of all past the end.
    #[test]
    fn nothing_is_selected_after_a_selection_taken_back() {
        for key in [TextBuffer::backspace, TextBuffer::delete] {
            let mut b = TextBuffer::new("abc");
            b.move_left();
            b.select_left();
            b.select_right();
            key(&mut b);
            assert_eq!(b.selection(), None);
            b.backspace();
            b.insert("x");
            assert_eq!(b.selection(), None);
        }
        let mut b = TextBuffer::new("ab");
        b.select_left();
        b.select_right();
        b.backspace();
        b.insert("x");
        assert_eq!((b.text(), b.cursor()), ("ax", 2));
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

    fn bold() -> Option<RunFont> {
        Some(RunFont {
            bold: true,
            ..RunFont::default()
        })
    }

    fn runs(b: &TextBuffer) -> Vec<(String, bool)> {
        b.rich_text()
            .unwrap()
            .runs
            .into_iter()
            .map(|r| (r.text, r.font.is_some_and(|f| f.bold)))
            .collect()
    }

    fn pairs(v: &[(&str, bool)]) -> Vec<(String, bool)> {
        v.iter().map(|(t, b)| ((*t).to_owned(), *b)).collect()
    }

    #[test]
    fn a_font_change_applies_to_the_selection_only() {
        let mut b = TextBuffer::new("Hello world");
        assert!(!b.is_rich());
        b.select(0..5);
        b.restyle(|_| bold());
        assert_eq!(runs(&b), pairs(&[("Hello", true), (" world", false)]));
        // Unbolding part of the bold run splits it; unbolding the rest joins
        // the runs again.
        b.select(2..5);
        b.restyle(|_| None);
        assert_eq!(runs(&b), pairs(&[("He", true), ("llo world", false)]));
        b.select(0..2);
        b.restyle(|_| None);
        assert_eq!(runs(&b), pairs(&[("Hello world", false)]));
    }

    #[test]
    fn typing_takes_the_font_of_the_character_before_as_in_excel() {
        // Excel's Characters(3, 0).Insert("XY") in a bold "Hello" is bold,
        // as is "!" after it; ">" at the start takes the first character's
        // font; "Bye" over the bold "Hello" is bold.
        let mut b = TextBuffer::new("Hello world");
        b.select(0..5);
        b.restyle(|_| bold());
        b.move_to(2, false);
        b.insert("XY");
        b.move_to(7, false);
        b.insert("!");
        assert_eq!(runs(&b), pairs(&[("HeXYllo!", true), (" world", false)]));
        b.move_to(0, false);
        b.insert(">");
        assert_eq!(runs(&b), pairs(&[(">HeXYllo!", true), (" world", false)]));
        b.select(0..9);
        b.insert("Bye");
        assert_eq!(runs(&b), pairs(&[("Bye", true), (" world", false)]));
        // After the plain space, typing is plain.
        b.move_to(4, false);
        b.insert("big ");
        assert_eq!(runs(&b), pairs(&[("Bye", true), (" big world", false)]));
    }

    #[test]
    fn a_font_change_with_nothing_selected_is_what_typing_takes_until_the_caret_moves() {
        let mut b = TextBuffer::new("ab");
        b.restyle(|_| bold());
        assert_eq!(b.typing_font(), bold());
        b.insert("C");
        b.insert("D");
        assert_eq!(runs(&b), pairs(&[("ab", false), ("CD", true)]));
        b.restyle(|_| None);
        b.move_left();
        b.move_right();
        b.insert("e");
        assert_eq!(runs(&b), pairs(&[("ab", false), ("CDe", true)]));
        // Deleting everything keeps the font for what is typed next.
        b.select_all();
        b.backspace();
        b.insert("x");
        assert_eq!(runs(&b), pairs(&[("x", false)]));
        assert_eq!(b.spans().len(), 1);
    }

    #[test]
    fn deleting_keeps_the_runs_around_it() {
        let mut b = TextBuffer::rich(&RichText {
            runs: vec![
                TextRun {
                    text: "H".into(),
                    font: None,
                },
                TextRun {
                    text: "2".into(),
                    font: bold(),
                },
                TextRun {
                    text: "O".into(),
                    font: None,
                },
            ],
            phonetic: String::new(),
        });
        b.move_to(2, false);
        b.backspace();
        assert_eq!(runs(&b), pairs(&[("HO", false)]));
        assert_eq!(b.text(), "HO");
        let mut b = TextBuffer::rich(&RichText {
            runs: vec![
                TextRun {
                    text: "ab".into(),
                    font: bold(),
                },
                TextRun {
                    text: "cd".into(),
                    font: None,
                },
            ],
            phonetic: String::new(),
        });
        b.move_to(1, false);
        b.delete();
        b.delete();
        assert_eq!(runs(&b), pairs(&[("a", true), ("d", false)]));
        assert_eq!(b.font_at(0), bold().as_ref());
        assert_eq!(b.font_at(1), None);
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

    #[test]
    fn undo_goes_back_by_runs_and_redo_forward() {
        let typed = |b: &mut TextBuffer, s: &str| {
            for c in s.chars() {
                b.insert(&c.to_string());
            }
        };
        // A dialog's field: typing and Backspace are apart.
        let mut b = TextBuffer::new("");
        typed(&mut b, "abc");
        b.backspace();
        b.backspace();
        typed(&mut b, "x");
        for left in ["a", "abc", ""] {
            assert!(b.undo());
            assert_eq!(b.text(), left);
        }
        assert!(!b.undo() && b.can_redo());
        assert!(b.redo());
        assert_eq!((b.text(), b.cursor()), ("abc", 3));
        // Typing drops what could be done again.
        typed(&mut b, "d");
        assert!(!b.redo());
        // A cell's entry: they are one step, and what it held is under it.
        let mut b = TextBuffer::typed_over(TextBuffer::new("held"), "a");
        typed(&mut b, "bc");
        b.backspace();
        typed(&mut b, "d");
        assert!(b.undo());
        assert_eq!(b.text(), "held");
        assert!(!b.undo());
        assert!(b.redo());
        assert_eq!(b.text(), "abd");
        // The steps are no part of what a buffer holds.
        assert_eq!(b, TextBuffer::new("abd"));
    }

    #[test]
    fn a_step_brings_back_the_selection_and_the_fonts() {
        let mut b = TextBuffer::new("one two");
        b.select(0..3);
        b.restyle(|_| {
            Some(RunFont {
                bold: true,
                ..RunFont::default()
            })
        });
        b.insert("1");
        assert!(b.undo());
        assert_eq!((b.text(), b.selection()), ("one two", Some(0..3)));
        assert!(b.is_rich());
        assert!(b.undo());
        assert!(!b.is_rich());
        // Putting a word right before the caret leaves the caret there.
        let mut b = TextBuffer::new("teh cat");
        b.correct(0..3, "that");
        assert_eq!((b.text(), b.cursor()), ("that cat", 8));
        assert!(b.undo());
        assert_eq!((b.text(), b.cursor()), ("teh cat", 7));
    }

    #[test]
    fn no_more_steps_are_kept_than_the_most() {
        let mut b = TextBuffer::new("");
        for _ in 0..MAX_STEPS + 50 {
            b.paste("x");
        }
        let mut undone = 0;
        while b.undo() {
            undone += 1;
        }
        assert_eq!((undone, b.text().len()), (MAX_STEPS, 50));
    }

    #[test]
    fn long_text_is_kept_in_fewer_steps() {
        // Each step holds the whole text: 200 of these were 2 GB.
        let mut b = TextBuffer::new("x".repeat(10 << 20));
        for _ in 0..20 {
            b.paste("y");
        }
        let held: usize = b.history.undo.iter().map(|m| m.text.len()).sum();
        assert!(held <= MAX_HELD);
        assert!(b.undo() && b.undo());
        assert_eq!(b.text().len(), (10 << 20) + 18);
        // What a cell can hold has all its steps.
        let mut b = TextBuffer::new("\u{732b}".repeat(32_767));
        for _ in 0..MAX_STEPS {
            b.paste("y");
        }
        assert_eq!(b.history.undo.len(), MAX_STEPS);
    }
}
