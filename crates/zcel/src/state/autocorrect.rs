//! AutoCorrect and AutoFormat As You Type in the grid
//! ([`zcel_core::autocorrect`]): a word is put right as the key after it
//! is typed or the entry is made, an address becomes a link, and a list
//! hands its format and formulas on to the entry after it.

use zcel_core::autocorrect::{AutoCorrect, typed_address};
use zcel_core::{CellRange, CellRef, Hyperlink, NumberFormat, SheetId, StylePatch};

use super::links::LinkStep;
use super::styling::FormatLayers;
use super::{FormatStep, GridState};

impl GridState {
    /// What is corrected and done as entries are typed.
    pub fn autocorrect(&self) -> &AutoCorrect {
        &self.autocorrect
    }

    pub fn set_autocorrect(&mut self, options: AutoCorrect) {
        self.autocorrect = options;
    }

    /// Puts the word before the caret right, `next` being what is typed
    /// after it: nothing when the entry is made. A completion offered
    /// after the caret is left alone then, being what is entered.
    pub fn correct_word(&mut self, next: Option<char>) {
        let Some(e) = &mut self.editor else {
            return;
        };
        let selection = e.buffer.selection();
        if next.is_none() && selection.is_some() {
            return;
        }
        let caret = selection.map_or(e.buffer.cursor(), |s| s.start);
        let text = &e.buffer.text()[..caret];
        // The `'` that keeps an entry text is no part of its first word.
        let skipped = usize::from(text.starts_with('\''));
        if let Some((range, to)) = self.autocorrect.correction(&text[skipped..], next) {
            let rest = e.buffer.selection();
            let (start, end) = (range.start + skipped, range.end + skipped);
            e.buffer.replace(start..end, &to);
            if let Some(rest) = rest {
                let at = start + to.len();
                e.buffer.select(at..at + rest.len());
            }
        }
    }

    /// [`GridState::correct_word`] as the entry is made: the last word,
    /// when something was typed into the cell.
    pub(super) fn correct_entry(&mut self) {
        let Some(e) = &self.editor else {
            return;
        };
        let text = e.buffer.text();
        let after = text[e.buffer.cursor()..].chars().next();
        if after.is_none_or(|c| !c.is_alphanumeric())
            && self.book.input(e.home.0, e.home.1).as_deref() != Some(text)
        {
            self.correct_word(None);
        }
    }

    /// Whether an entry on `sheet` may bring more with it: not on a
    /// protected sheet, nor while sheets are grouped, each of which would
    /// need its own.
    fn alone_and_free(&self, sheet: SheetId) -> bool {
        self.book.active_protection(sheet).is_none() && !self.is_grouped()
    }

    /// Gives the cell `at`, about to take `text`, the format of the list
    /// it goes on, and returns the formats as they were for the step that
    /// undoes the entry. As in Excel, only a plain number takes the
    /// list's number format, and one from 1 up is then a percentage in a
    /// list of percentages, which `text` becomes.
    pub(super) fn extend_format(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        text: &mut String,
    ) -> Option<FormatLayers> {
        if !self.autocorrect.extend || !self.alone_and_free(sheet) {
            return None;
        }
        let from = self.book.format_to_extend(sheet, at)?;
        let before = FormatLayers::capture(&self.book, sheet);
        self.take_style(sheet, from, at);
        if let Ok(n) = text.parse::<f64>() {
            self.take_number_format(sheet, from, at);
            let percent = self.book.format_at(sheet, at);
            if n.abs() >= 1. && percent.is_some_and(NumberFormat::is_percent) {
                text.push('%');
            }
        }
        Some(before)
    }

    fn take_style(&mut self, sheet: SheetId, from: CellRef, to: CellRef) {
        let style = self.book.style_at(sheet, from);
        if !style.is_default() {
            self.book
                .set_style(sheet, CellRange::single(to), StylePatch::from_style(style));
        }
    }

    fn take_number_format(&mut self, sheet: SheetId, from: CellRef, to: CellRef) {
        if let Some(format) = self.book.format_at(sheet, from).cloned() {
            self.book.set_format(sheet, CellRange::single(to), format);
        }
    }

    /// After `at` was typed into: the formulas of the list it goes on
    /// are carried on in its row, as part of the entry's undo step.
    pub(super) fn extend_formulas(&mut self, sheet: SheetId, at: CellRef) {
        if !self.autocorrect.extend
            || !self.alone_and_free(sheet)
            || !self.book.is_occupied(sheet, at)
        {
            return;
        }
        let formulas = self.book.formulas_to_extend(sheet, at);
        if formulas.is_empty() {
            return;
        }
        let before = FormatLayers::capture(&self.book, sheet);
        for (to, _) in &formulas {
            if let Some(from) = self.book.format_to_extend(sheet, *to) {
                self.take_style(sheet, from, *to);
                self.take_number_format(sheet, from, *to);
            }
        }
        let edits: Vec<_> = formulas.into_iter().map(|(c, i)| (sheet, c, i)).collect();
        let mut inverse = self.book.apply(&edits);
        self.revision += 1;
        if let Some(change) = self.undo.last_mut() {
            inverse.append(&mut change.edits);
            change.edits = inverse;
            change.formats.get_or_insert(FormatStep::Layers(before));
        }
    }

    /// After `text` was typed into `at`: an address becomes a link, as a
    /// step of its own, so that Undo takes the link off and leaves the
    /// text, as in Excel.
    pub(super) fn link_typed_address(&mut self, sheet: SheetId, at: CellRef, text: &str) {
        if !self.autocorrect.links
            || !self.alone_and_free(sheet)
            || self.book.hyperlink_at(sheet, at).is_some()
        {
            return;
        }
        let Some(address) = typed_address(text) else {
            return;
        };
        let before = LinkStep::capture(self);
        self.book
            .set_hyperlink(sheet, CellRange::single(at), Hyperlink::to(&address));
        self.record_links(before, self.undo.len());
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Types `text` into `cell` key by key, then Enter.
    fn typed(s: &mut GridState, cell: &str, text: &str) {
        s.select(at(cell), false);
        for c in text.chars() {
            s.type_text(&c.to_string());
        }
        s.confirm(true);
    }

    fn input(s: &GridState, cell: &str) -> String {
        s.input(at(cell)).unwrap_or_default().into_owned()
    }

    #[test]
    fn words_are_put_right_as_they_are_typed_and_on_enter() {
        let mut s = GridState::new(Book::new());
        for (text, cell) in [
            ("teh cat and teh", "the cat and the"),
            ("(c) THis one. two", "\u{a9} This one. Two"),
            ("'teh", "'the"),
            ("=\"teh \"&1", "=\"the \"&1"),
        ] {
            typed(&mut s, "A1", text);
            assert_eq!(input(&s, "A1"), cell, "{text}");
        }
        // An entry that is only looked at stays as it is, and so does
        // one put in without being typed.
        s.set_cell(at("B1"), "teh").unwrap();
        s.select(at("B1"), false);
        s.begin_edit();
        s.confirm(true);
        assert_eq!(input(&s, "B1"), "teh");
        // What AutoComplete offers is entered as it is.
        s.set_cell(at("C1"), "teh end").unwrap();
        s.select(at("C2"), false);
        s.type_text("teh");
        s.confirm(true);
        assert_eq!(input(&s, "C2"), "teh end");
        let off = AutoCorrect {
            replace: false,
            ..AutoCorrect::default()
        };
        s.set_autocorrect(off);
        typed(&mut s, "D1", "teh cat");
        assert_eq!(input(&s, "D1"), "teh cat");
    }

    #[test]
    fn an_address_becomes_a_link_that_undo_takes_off_first() {
        let mut s = GridState::new(Book::new());
        typed(&mut s, "A1", "www.example.com");
        let address = |s: &GridState| match s.link_target(at("A1")) {
            Some(zcel_core::LinkTarget::Url(url)) => Some(url),
            _ => None,
        };
        assert_eq!(address(&s).as_deref(), Some("http://www.example.com"));
        s.undo();
        assert_eq!(address(&s), None);
        assert_eq!(input(&s, "A1"), "www.example.com");
        s.undo();
        assert_eq!(input(&s, "A1"), "");
        s.set_autocorrect(AutoCorrect {
            links: false,
            ..AutoCorrect::default()
        });
        typed(&mut s, "A1", "www.example.com");
        assert_eq!(address(&s), None);
    }

    /// Five rows of a percentage in bold and a formula that reads it.
    fn list() -> GridState {
        let mut book = Book::new();
        let s = book.first_sheet();
        for row in 1..=5 {
            for (cell, input) in [
                (format!("A{row}"), format!("{row}%")),
                (format!("B{row}"), format!("=A{row}*2")),
            ] {
                book.set_input(s, at(&cell), &input).unwrap();
            }
        }
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        book.set_style(s, CellRange::new(at("A1"), at("A5")), bold);
        GridState::new(book)
    }

    #[test]
    fn a_list_hands_its_format_and_formulas_on_in_one_step() {
        let mut s = list();
        typed(&mut s, "A6", "9");
        assert_eq!(s.display(at("A6")).as_deref(), Some("9%"));
        assert!(s.style_at(at("A6")).bold);
        assert_eq!(input(&s, "B6"), "=A6*2");
        s.undo();
        assert_eq!(input(&s, "A6"), "");
        assert_eq!(input(&s, "B6"), "");
        assert!(!s.style_at(at("A6")).bold);
        assert!(s.format_at(at("A6")).is_none());
        s.redo();
        assert_eq!(s.display(at("A6")).as_deref(), Some("9%"));
        assert_eq!(input(&s, "B6"), "=A6*2");
        s.undo();
        s.set_autocorrect(AutoCorrect {
            extend: false,
            ..AutoCorrect::default()
        });
        typed(&mut s, "A6", "9");
        assert_eq!(s.display(at("A6")).as_deref(), Some("9"));
        assert_eq!(input(&s, "B6"), "");
    }

    #[test]
    fn only_plain_numbers_take_the_number_format() {
        for (text, cell, format) in [
            ("1.25", "1.25%", Some("0%")),
            ("-3", "-3%", Some("0%")),
            ("0.5", "50%", Some("0%")),
            ("x", "x", None),
            ("=9", "=9", None),
        ] {
            let mut s = list();
            typed(&mut s, "A6", text);
            assert_eq!(input(&s, "A6"), cell);
            assert_eq!(s.format_at(at("A6")).map(|f| f.code()), format, "{text}");
            assert!(s.style_at(at("A6")).bold);
        }
    }

    #[test]
    fn an_entry_in_grouped_sheets_brings_nothing_with_it() {
        let mut s = list();
        let first = s.sheet();
        s.add_sheet();
        let second = s.sheet();
        s.ctrl_click_sheet(first);
        assert!(s.is_grouped());
        typed(&mut s, "A6", "teh");
        assert_eq!(s.book.input(first, at("A6")).as_deref(), Some("the"));
        assert_eq!(s.book.input(second, at("A6")).as_deref(), Some("the"));
        assert_eq!(s.book.input(first, at("B6")), None);
    }

    #[test]
    fn an_entry_with_line_breaks_keeps_one_step_with_the_lists_format() {
        let mut s = list();
        typed(&mut s, "A6", "a\nb");
        assert!(s.style_at(at("A6")).bold && s.style_at(at("A6")).wraps());
        s.undo();
        assert!(!s.style_at(at("A6")).bold && !s.style_at(at("A6")).wraps());
    }
}
