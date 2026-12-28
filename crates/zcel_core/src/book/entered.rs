//! What an entry puts in the cell it is made in, which is not always what
//! it reads as by itself: a cell in the Text format keeps it as text, and
//! one begun with a sign may be a formula.

use std::borrow::Cow;

use super::rich::text_input;
use super::{Book, Content};
use crate::formula::{Mended, mend};
use crate::{CellRef, CellValue, NumberFormat, SheetId};

impl Book {
    /// Whether what is entered in a cell stays text: its format is Text,
    /// chosen for it or taken from the cells its formula reads.
    pub fn keeps_text(&self, sheet: SheetId, at: CellRef) -> bool {
        self.format_at(sheet, at).is_some_and(NumberFormat::is_text)
    }

    /// The input for [`Book::apply_inputs`] that `text` makes when it is
    /// typed into a cell. In the Text format it is text whatever it looks
    /// like (`007`, `1-2`, `=1+1`), and elsewhere an entry begun with a
    /// sign may be a formula (see [`Book::signed_formula`]).
    pub fn typed_into(&self, sheet: SheetId, at: CellRef, text: &str) -> String {
        if self.keeps_text(sheet, at) {
            return self.placed_into(sheet, at, text);
        }
        self.signed_formula(text).unwrap_or_else(|| text.to_owned())
    }

    /// [`Book::typed_into`] for data nobody typed, pasted or filled in: a
    /// sign makes no formula of it.
    pub fn placed_into(&self, sheet: SheetId, at: CellRef, text: &str) -> String {
        if self.keeps_text(sheet, at) && !text.starts_with('\'') {
            text_input(text)
        } else {
            text.to_owned()
        }
    }

    /// Whether entering `input` leaves the cell as it is: it holds what
    /// `input` puts there, or in the Text format the same text.
    pub fn holds_input(&self, sheet: SheetId, at: CellRef, input: &str) -> bool {
        self.input(sheet, at).unwrap_or_default() == input
            || self.keeps_text(sheet, at)
                && !self.is_formula(sheet, at)
                && matches!(self.get(sheet, at), Some(CellValue::Text(t))
                    if t == input.strip_prefix('\'').unwrap_or(input))
    }

    /// What `src`, a formula without its `=` that
    /// [`Book::check_formula`] refuses, was likely meant to be.
    pub fn mend_formula(&self, src: &str) -> Option<Mended> {
        let good = |src: &str| self.check_formula(src).is_ok();
        if good(src) {
            return None;
        }
        mend(src, &good)
    }

    /// The text of a cell without the `'` that zcel keeps it text by, where
    /// the cell's format does that already and Excel shows none.
    pub(super) fn bare_text<'a>(
        &self,
        sheet: SheetId,
        at: CellRef,
        content: &Content,
        input: Cow<'a, str>,
    ) -> Cow<'a, str> {
        let text = match content {
            Content::Value(CellValue::Text(t)) => t.as_str(),
            Content::Rich(r) => match &r.value {
                CellValue::Text(t) => t.as_str(),
                _ => return input,
            },
            _ => return input,
        };
        let quoted = input.strip_prefix('\'') == Some(text);
        // Text that begins with a `'` would lose it when entered again.
        if quoted && !text.starts_with('\'') && self.keeps_text(sheet, at) {
            Cow::Owned(text.to_owned())
        } else {
            input
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CellRange;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// What Excel 365 kept of each entry typed into a cell formatted as
    /// Text (keys posted to its window, 2026-12-27): all of it.
    #[test]
    fn a_text_cell_takes_every_entry_as_text() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let cell = at("B2");
        book.set_format(s, CellRange::single(cell), NumberFormat::new("@"));
        for entry in [
            "007",
            "1-2",
            "1/2",
            "TRUE",
            "=1+1",
            "1234567890123456789",
            "5%",
            "+A1",
            "@SUM(A1)",
            "#N/A",
            " 5",
            "$5",
            "12:30",
            "abc",
        ] {
            let input = book.typed_into(s, cell, entry);
            book.apply(&[(s, cell, input)]);
            assert_eq!(book.get(s, cell), Some(&CellValue::Text(entry.into())));
            assert_eq!(book.edit_text(s, cell).as_deref(), Some(entry));
        }
        assert_eq!(book.typed_into(s, cell, "'007"), "'007");
        assert_eq!(book.typed_into(s, cell, ""), "");
        // Text that begins with a `'` keeps the one before it.
        book.apply(&[(s, cell, "''x".into())]);
        assert_eq!(book.edit_text(s, cell).as_deref(), Some("''x"));
        // Elsewhere the text shows what keeps it text.
        book.apply(&[(s, at("A1"), "'007".into())]);
        assert_eq!(book.edit_text(s, at("A1")).as_deref(), Some("'007"));
        assert_eq!(book.typed_into(s, at("A1"), "+A1*2"), "=+A1*2");
        assert_eq!(book.placed_into(s, at("A1"), "+A1*2"), "+A1*2");
    }
}
