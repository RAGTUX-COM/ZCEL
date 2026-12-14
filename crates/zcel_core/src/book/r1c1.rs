//! The workbook's reference style, and its formulas in R1C1 (see
//! `formula/r1c1.rs` for the text itself).

use std::borrow::Cow;

use super::Book;
use crate::formula::{self, FormulaError};
use crate::{CellRef, RefStyle, SheetId};

impl Book {
    /// How the workbook's formulas are shown and typed: Excel's "R1C1
    /// reference style" option, `refMode` in a file. The formulas are
    /// kept in A1 either way; this is for whoever shows them.
    pub fn reference_style(&self) -> RefStyle {
        self.ref_style
    }

    pub fn set_reference_style(&mut self, style: RefStyle) {
        self.ref_style = style;
    }

    /// What [`Book::input`] gives for the cell, a formula written in
    /// R1C1: Excel's `Range.FormulaR1C1`. Anything else is as typed.
    pub fn input_r1c1(&self, sheet: SheetId, at: CellRef) -> Option<Cow<'_, str>> {
        let input = self.input(sheet, at)?;
        if input.starts_with('=') {
            Some(Cow::Owned(formula::to_r1c1(&input, at)))
        } else {
            Some(input)
        }
    }

    /// [`Book::set_input`] for input whose formula is written in R1C1.
    pub fn set_input_r1c1(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        input: &str,
    ) -> Result<(), FormulaError> {
        if input.starts_with('=') {
            self.set_input(sheet, at, &formula::from_r1c1(input, at))
        } else {
            self.set_input(sheet, at, input)
        }
    }

    /// The cell's input in the workbook's reference style: what the
    /// formula bar shows.
    pub fn input_in_style(&self, sheet: SheetId, at: CellRef) -> Option<Cow<'_, str>> {
        match self.ref_style {
            RefStyle::A1 => self.input(sheet, at),
            RefStyle::R1C1 => self.input_r1c1(sheet, at),
        }
    }

    /// Sets a cell from input typed in the workbook's reference style.
    pub fn set_input_in_style(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        input: &str,
    ) -> Result<(), FormulaError> {
        match self.ref_style {
            RefStyle::A1 => self.set_input(sheet, at, input),
            RefStyle::R1C1 => self.set_input_r1c1(sheet, at, input),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Book, CellRef, CellValue, RefStyle};

    #[test]
    fn a_formula_is_typed_and_shown_in_the_workbook_s_style() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |c: &str| c.parse::<CellRef>().unwrap();
        book.set_input(s, at("A1"), "4").unwrap();
        book.set_input(s, at("B2"), "=A1*2+$A$1").unwrap();
        assert_eq!(book.reference_style(), RefStyle::A1);
        assert_eq!(
            book.input_in_style(s, at("B2")).as_deref(),
            Some("=A1*2+$A$1")
        );
        book.set_reference_style(RefStyle::R1C1);
        assert_eq!(
            book.input_in_style(s, at("B2")).as_deref(),
            Some("=R[-1]C[-1]*2+R1C1")
        );
        assert_eq!(book.input_in_style(s, at("A1")).as_deref(), Some("4"));
        book.set_input_in_style(s, at("C3"), "=R[-1]C[-1]+RC1")
            .unwrap();
        assert_eq!(book.input(s, at("C3")).as_deref(), Some("=B2+$A3"));
        assert_eq!(book.get(s, at("C3")), Some(&CellValue::Number(12.)));
        book.set_input_in_style(s, at("C4"), "R1C1").unwrap();
        assert_eq!(book.input(s, at("C4")).as_deref(), Some("R1C1"));
    }
}
