//! Filling a book from a file. Reading a file gives each constant as a
//! value already, so there is no need to parse the text it would be typed
//! as, which is most of what storing a million of them costs.

use super::{Addr, Book, Content};
use crate::{CellRef, CellValue, SheetId};

impl Book {
    /// Stores a constant read from a file: `input` is the text that types
    /// it, as [`Book::apply_inputs`] would store it, and `value` what
    /// typing `input` gives, except that a number is kept to its last bit
    /// as the file has it, where typing keeps fifteen significant digits.
    /// The input must imply no number format (no `12%`, `$5` or dates),
    /// since none is stored.
    ///
    /// Nothing is recalculated, so this is for filling a book before its
    /// formulas go in: enter them afterwards with [`Book::apply_inputs`],
    /// which computes them from the values stored here. A cell on a sheet
    /// that does not exist is skipped.
    pub fn load_value(&mut self, sheet: SheetId, at: CellRef, input: &str, value: CellValue) {
        if !self.contains_sheet(sheet) {
            return;
        }
        debug_assert!(
            match value {
                // A file can hold numbers that cannot be typed.
                CellValue::Number(n) => input.parse() == Ok(n),
                _ =>
                    CellValue::parse_input_in(input, self.date_system)
                        == Some((value.clone(), None)),
            },
            "{input:?} does not type {value:?}"
        );
        self.write(
            Addr { sheet, at },
            input,
            Some((Content::Value(value), None)),
        );
    }

    /// Says whether the entry of a cell was typed after an apostrophe, as a
    /// file has it of its own. Text typed again has the apostrophe then.
    pub fn set_quoted(&mut self, sheet: SheetId, at: CellRef, quoted: bool) {
        self.set_quoted_at(Addr { sheet, at }, quoted);
    }

    pub(super) fn set_quoted_at(&mut self, addr: Addr, quoted: bool) {
        let Some(cell) = self.cell_mut(addr) else {
            return;
        };
        let is_text = matches!(cell.value(), CellValue::Text(_))
            && matches!(cell.content, Content::Value(_) | Content::Rich(_));
        if quoted && is_text && !cell.text.starts_with('\'') {
            cell.text = format!("'{}", cell.text).into();
        }
        cell.quoted = quoted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, CellInput, LineEdit};

    #[test]
    fn a_number_too_large_to_type_is_one_all_the_same() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let at = CellRef::new(0, 0);
        let n = 1.75e308;
        book.load_value(sheet, at, &n.to_string(), CellValue::Number(n));
        assert_eq!(book.get(sheet, at), Some(&CellValue::Number(n)));
    }

    #[test]
    fn stored_values_read_like_typed_ones() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        book.load_value(sheet, at("A1"), "2", CellValue::Number(2.));
        book.load_value(
            sheet,
            at("A2"),
            "0.30000000000000004",
            CellValue::Number(0.1 + 0.2),
        );
        book.load_value(sheet, at("A3"), "'=x", CellValue::Text("=x".into()));
        book.load_value(sheet, at("A4"), "TRUE", CellValue::Bool(true));
        book.apply_inputs(&[(sheet, at("B1"), CellInput::Typed("=A1*3+A2".into()))]);
        assert_eq!(
            book.get(sheet, at("A2")),
            Some(&CellValue::Number(0.1 + 0.2))
        );
        assert_eq!(book.input(sheet, at("A3")).as_deref(), Some("'=x"));
        assert_eq!(
            book.get(sheet, at("B1")),
            Some(&CellValue::Number(6. + (0.1 + 0.2)))
        );
        assert_eq!(book.format_at(sheet, at("A1")), None);
    }

    /// Measured in Excel 365 (2026-12-24): `Range.Value2` gives the
    /// file's 0.6395900407788697 back, and typing the same digits gives
    /// 0.639590040778869.
    #[test]
    fn a_stored_number_keeps_the_digits_typing_would_cut() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let (stored, typed) = (CellRef::new(0, 0), CellRef::new(1, 0));
        let n = 0.6395900407788697;
        book.load_value(sheet, stored, "0.6395900407788697", CellValue::Number(n));
        book.set_input(sheet, typed, "0.6395900407788697").unwrap();
        let cut = CellValue::Number(0.639590040778869);
        assert_eq!(book.get(sheet, stored), Some(&CellValue::Number(n)));
        assert_eq!(book.get(sheet, typed), Some(&cut));
        assert_eq!(
            book.edit_text(sheet, stored).as_deref(),
            Some("0.63959004077887")
        );

        // Clearing the cell and undoing that, and rows moving, keep it.
        let undo = book.apply_inputs(&[(sheet, stored, CellInput::Typed(String::new()))]);
        book.apply_inputs(&undo);
        assert_eq!(book.get(sheet, stored), Some(&CellValue::Number(n)));
        book.edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(
            book.get(sheet, CellRef::new(2, 0)),
            Some(&CellValue::Number(n))
        );
    }
}
