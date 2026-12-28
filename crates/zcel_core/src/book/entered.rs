//! What an entry puts in the cell it is made in, which is not always what
//! it reads as by itself: a cell in the Text format keeps it as text, and
//! one begun with a sign may be a formula.

use super::{Book, CellInput};
use crate::formula::{Mended, mend};
use crate::{CellRef, NumberFormat, SheetId};

impl Book {
    /// Whether what is entered in a cell stays text: its format is Text,
    /// chosen for it or taken from the cells its formula reads.
    pub fn keeps_text(&self, sheet: SheetId, at: CellRef) -> bool {
        self.format_at(sheet, at).is_some_and(NumberFormat::is_text)
    }

    /// The input for [`Book::apply_inputs`] that `text` makes when it is
    /// typed into a cell. In the Text format it is text whatever it looks
    /// like (`007`, `1-2`, `=1+1`), marked as typed after an apostrophe only
    /// when it was, and elsewhere an entry begun with a
    /// sign may be a formula (see [`Book::signed_formula`]).
    pub fn typed_into(&self, sheet: SheetId, at: CellRef, text: &str) -> CellInput {
        if self.keeps_text(sheet, at) {
            return self.placed_into(sheet, at, text);
        }
        self.signed_formula(text)
            .unwrap_or_else(|| text.to_owned())
            .into()
    }

    /// [`Book::typed_into`] for data nobody typed, pasted or filled in: a
    /// sign makes no formula of it.
    pub fn placed_into(&self, sheet: SheetId, at: CellRef, text: &str) -> CellInput {
        if self.keeps_text(sheet, at) && !text.starts_with('\'') {
            CellInput::text(text)
        } else {
            CellInput::Typed(text.to_owned())
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CellRange, CellValue};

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
            book.apply_inputs(&[(s, cell, input)]);
            assert_eq!(book.get(s, cell), Some(&CellValue::Text(entry.into())));
            assert_eq!(book.edit_text(s, cell).as_deref(), Some(entry));
            assert!(!book.is_quoted(s, cell), "{entry}: nobody typed one");
            assert!(book.holds_entry(s, cell, entry));
        }
        assert_eq!(book.typed_into(s, cell, "'007"), "'007".to_owned().into());
        assert_eq!(book.typed_into(s, cell, ""), String::new().into());
        // An apostrophe typed is there again, as in Excel.
        book.apply(&[(s, cell, "'007".into())]);
        assert_eq!(book.edit_text(s, cell).as_deref(), Some("'007"));
        // A number made Text afterwards is text once it is entered again.
        book.apply(&[(s, cell, "7".into())]);
        assert!(!book.holds_entry(s, cell, "7"));
        // Text that begins with a `'` keeps the one before it.
        book.apply(&[(s, cell, "''x".into())]);
        assert_eq!(book.edit_text(s, cell).as_deref(), Some("''x"));
        // Elsewhere the text shows what keeps it text.
        book.apply(&[(s, at("A1"), "'007".into())]);
        assert_eq!(book.edit_text(s, at("A1")).as_deref(), Some("'007"));
        assert_eq!(
            book.typed_into(s, at("A1"), "+A1*2"),
            "=+A1*2".to_owned().into()
        );
        assert_eq!(
            book.placed_into(s, at("A1"), "+A1*2"),
            "+A1*2".to_owned().into()
        );
    }
}
