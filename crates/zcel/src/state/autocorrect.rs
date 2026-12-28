//! AutoCorrect and AutoFormat As You Type in the grid
//! ([`zcel_core::autocorrect`]): a word is put right as the key after it
//! is typed or the entry is made, an address becomes a link, and a list
//! hands its format and formulas on to the entry after it.

use std::ops::Range;

use zcel_core::autocorrect::{AutoCorrect, typed_address};
use zcel_core::{CellRange, CellRef, CellValue, Hyperlink, NumberFormat, SheetId, StylePatch};

use super::links::LinkStep;
use super::styling::FormatLayers;
use super::{EditKind, Editor, FormatStep, GridState};

impl Editor {
    /// Whether `typed` is the `%` an entry of a percentage already has
    /// ahead of the caret, which then only moves past it.
    pub(super) fn steps_over_percent(&mut self, typed: &str) -> bool {
        let steps = typed == "%"
            && self.kind == EditKind::Enter
            && self.buffer.selection().is_none()
            && self.buffer.split_at_cursor().1 == "%";
        if steps {
            self.buffer.move_end();
        }
        steps
    }
}

impl GridState {
    /// What is corrected and done as entries are typed.
    pub fn autocorrect(&self) -> &AutoCorrect {
        &self.autocorrect
    }

    pub fn set_autocorrect(&mut self, options: AutoCorrect) {
        self.autocorrect = options;
    }

    /// What puts the word before the caret right, `next` being what is
    /// typed after it: nothing when the entry is made. A completion
    /// offered after the caret is left alone then, being what is entered.
    pub(super) fn correction(&self, next: Option<char>) -> Option<(Range<usize>, String)> {
        let e = self.editor.as_ref()?;
        let selection = e.buffer.selection();
        if next.is_none() && selection.is_some() {
            return None;
        }
        let caret = selection.map_or(e.buffer.cursor(), |s| s.start);
        let text = &e.buffer.text()[..caret];
        // The `'` that keeps an entry text is no part of its first word.
        let skipped = usize::from(text.starts_with('\''));
        let (range, to) = self.autocorrect.correction(&text[skipped..], next)?;
        // In what may be a formula only words are put right, as in Excel:
        // `(e)` is a name in brackets there. After an `@` nothing is.
        let word = text[skipped..][range.clone()].starts_with(char::is_alphabetic);
        if text.starts_with('@') || e.may_be_formula() && !word {
            return None;
        }
        Some((range.start + skipped..range.end + skipped, to))
    }

    /// [`GridState::correction`] as the entry is made: of the last word,
    /// when something was typed into the cell.
    pub(super) fn correct_entry(&mut self) {
        let Some(e) = &self.editor else {
            return;
        };
        let text = e.buffer.text();
        let after = text[e.buffer.cursor()..].chars().next();
        // Entered again as it was, nothing in it was typed.
        let held = self.book.edit_text(e.home.0, e.home.1).unwrap_or_default();
        if after.is_none_or(|c| !c.is_alphanumeric()) && self.shown_input(&held, e.home.1) != text {
            let correction = self.correction(None);
            if let (Some((range, to)), Some(e)) = (correction, &mut self.editor) {
                e.buffer.correct(range, &to);
            }
        }
    }

    /// Whether an entry on `sheet` may bring more with it: not on a
    /// protected sheet, nor while sheets are grouped, each of which would
    /// need its own.
    fn alone_and_free(&self, sheet: SheetId) -> bool {
        self.book.active_protection(sheet).is_none() && !self.is_grouped()
    }

    /// After `typed` went into the entry: a number begun in a cell that
    /// shows percentages gets its `%`, ahead of the caret, as Excel's
    /// automatic percent entry gives it. The first digit brings it, alone
    /// or after a sign, so `9` is 9% and `0.5` is 0.5%, while `.5`, a
    /// formula and an entry begun with F2 are left as they are typed.
    pub(super) fn enter_percent(&mut self, typed: &str) {
        let Some(e) = self.editor.as_ref().filter(|e| e.kind == EditKind::Enter) else {
            return;
        };
        let (sheet, at) = e.home;
        let begun = e.buffer.text().strip_suffix(typed);
        if !matches!(begun, Some("" | "+" | "-"))
            || typed.ends_with('%')
            || !e
                .buffer
                .text()
                .trim_start_matches(['+', '-'])
                .starts_with(|c: char| c.is_ascii_digit())
            || !self
                .book
                .format_at(sheet, at)
                .is_some_and(NumberFormat::is_percent)
        {
            return;
        }
        if let Some(e) = &mut self.editor {
            e.buffer.insert_after("%");
        }
    }

    /// `text` typed into the cell `at`, where a fraction with a `%`
    /// (`1/2%`, which elsewhere is text) is a percentage if the cell
    /// shows one: it is given the whole number a fraction is entered with.
    pub(super) fn percent_fraction(&self, sheet: SheetId, at: CellRef, text: &str) -> String {
        /// The most a part of a fraction may be, as in Excel.
        const MOST: u32 = 32_767;
        let part = |s: &str| {
            let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            digits && s.parse::<u32>().is_ok_and(|n| n <= MOST)
        };
        let unsigned = text.trim().trim_start_matches(['+', '-']);
        let fraction = unsigned.strip_suffix('%').map(str::trim_end);
        let is_one = fraction
            .and_then(|f| f.split_once('/'))
            .is_some_and(|(n, d)| part(n) && part(d) && d.bytes().any(|b| b != b'0'));
        let percent = |sheet, at| {
            let format = self.book.format_at(sheet, at);
            format.is_some_and(NumberFormat::is_percent)
        };
        if !is_one || !percent(sheet, at) {
            return text.to_owned();
        }
        let sign = if text.trim().starts_with('-') {
            "-"
        } else {
            ""
        };
        format!("{sign}0 {unsigned}")
    }

    /// Gives the cell `at`, about to take `text`, the format of the list
    /// it goes on, and returns the formats as they were for the step that
    /// undoes the entry. As in Excel, only a plain number takes the
    /// list's number format, and one from 1 up is then a percentage in a
    /// list of percentages, which `text` becomes. A list of cells formatted
    /// as Text hands that on to text too, and keeps a number as text.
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
        } else if self.book.keeps_text(sheet, from)
            && !text.starts_with('=')
            && matches!(CellValue::parse_input(text), Some(CellValue::Text(_)))
        {
            self.take_number_format(sheet, from, at);
        }
        if self.book.keeps_text(sheet, at) && !text.starts_with('\'') {
            text.insert(0, '\'');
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
        // They look as the formulas above them do, whatever these would
        // give their cells if typed, as in Excel.
        let edits: Vec<_> = formulas
            .into_iter()
            .map(|(to, input)| {
                let from = CellRef::new(at.row - 1, to.col);
                (sheet, to, self.book.carried_on(sheet, from, input))
            })
            .collect();
        let mut inverse = self.book.apply_inputs(&edits);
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

    /// What Excel 365 made of each key typed into an empty cell with the
    /// format 0%, with "Enable automatic percent entry" on, as it is
    /// (keys posted to its window, 2026-12-24). `<` is Backspace, and an
    /// entry that begins with `F` is begun with F2.
    #[test]
    fn a_number_typed_into_a_percentage_gets_its_sign() {
        for (keys, bar, entered) in [
            ("9", "9%", "9%"),
            ("95", "95%", "95%"),
            (".5", ".5", "50%"),
            ("0.5", "0.5%", "0.5%"),
            ("0", "0%", "0%"),
            ("-3", "-3%", "-3%"),
            ("-.5", "-.5", "-50%"),
            ("+5", "+5%", "5%"),
            ("(3)", "(3)", "-300%"),
            ("1,000", "1,000%", "1000%"),
            ("1/2", "1/2%", "0.5%"),
            ("-1/8", "-1/8%", "-0.125%"),
            ("1/0", "1/0%", "1/0%"),
            ("1/40000", "1/40000%", "1/40000%"),
            ("1 1/2", "1 1/2%", "1.5%"),
            ("12:30", "12:30%", "12:30%"),
            ("5 a", "5 a%", "5 a%"),
            ("a5", "a5", "a5"),
            ("5%", "5%", "5%"),
            (" 5", " 5", "500%"),
            ("=5", "=5", "=5"),
            ("5<", "%", "%"),
            ("5<6", "6%", "6%"),
            ("F7", "7", "700%"),
        ] {
            let mut s = GridState::new(Book::new());
            s.select(at("B2"), false);
            s.set_number_format(NumberFormat::new("0%"));
            for key in keys.chars() {
                match key {
                    'F' => s.toggle_edit(),
                    '<' => s.backspace(),
                    c => s.type_text(&c.to_string()),
                }
            }
            assert_eq!(s.editor().unwrap().buffer.text(), bar, "{keys}");
            s.confirm(true);
            assert_eq!(input(&s, "B2"), entered, "{keys}");
        }
        // One keystroke of an input method may bring it all.
        let mut s = GridState::new(Book::new());
        s.set_number_format(NumberFormat::new("0.00%"));
        s.type_text("12.5");
        s.confirm(true);
        assert_eq!(s.display(at("A1")).as_deref(), Some("12.50%"));
        // A format that shows no percentage leaves the number alone.
        s.select(at("C1"), false);
        s.type_text("9");
        s.confirm(true);
        assert_eq!(s.display(at("C1")).as_deref(), Some("9"));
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

    /// Typed into cells formatted 0.00% in Excel 365: what each entry
    /// leaves.
    #[test]
    fn entries_in_percent_cells_read_as_excels() {
        let numbers = [
            ("1,234", 12.34),
            ("(5)", -5.),
            ("$5", 5.),
            ("1e3", 10.),
            ("+7", 0.07),
            ("1 1/2", 0.015),
            ("0", 0.),
            ("00.5", 0.005),
            ("-.5", -0.5),
            ("-0.5", -0.005),
            ("5 %", 0.05),
            ("1.5e2", 1.5),
        ];
        let texts = [
            "1/2/2026", "10:30", "5 apples", "5-3", "12abc", "2pm", "5e", "3 jan",
        ];
        let entered = |text: &str| {
            let mut s = GridState::new(Book::new());
            let format = NumberFormat::new("0.00%");
            s.book
                .set_format(s.sheet(), CellRange::single(at("B2")), format);
            typed(&mut s, "B2", text);
            s.value(at("B2")).cloned()
        };
        for (text, n) in numbers {
            let got = entered(text);
            assert!(
                matches!(&got, Some(zcel_core::CellValue::Number(v)) if (v - n).abs() < 1e-12),
                "{text}: {got:?}"
            );
        }
        for text in texts {
            let got = entered(text);
            let with_sign = format!("{text}%");
            assert!(
                matches!(&got, Some(zcel_core::CellValue::Text(t)) if **t == *with_sign),
                "{text}: {got:?}"
            );
        }
    }
}
