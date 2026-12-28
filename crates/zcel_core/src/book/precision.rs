//! Precision as displayed: Excel's "Set precision as displayed" option,
//! `fullPrecision="0"` in a file. While it is on, a number is stored as
//! its cell's number format shows it: 1.24 in a cell formatted `0.0` is
//! 1.2 from then on, and a formula's result is rounded the same way
//! before anything reads it. General keeps fifteen digits; date and text
//! formats leave numbers alone (see [`NumberFormat::as_displayed`]).
//!
//! Turning it on rounds the numbers already typed, for good: turning it
//! off again does not bring their digits back. What they were is handed
//! back so that the change can be undone.

use std::collections::HashMap;

use super::{Addr, Book, Cell, CellInput, Content};
use crate::formula::Spilled;
use crate::{CellRange, CellRef, CellValue, NumberFormat, SheetId};

impl Book {
    /// Whether numbers are stored as their formats show them.
    pub fn precision_as_displayed(&self) -> bool {
        self.precision_as_displayed
    }

    /// Turns precision as displayed on or off. Turning it on rounds every
    /// typed number to its cell's format and recalculates every formula;
    /// the cells that changed are returned with what they held, for
    /// [`Book::restore_precision`] to put back.
    /// Turning it off recalculates the formulas at full precision and
    /// returns nothing.
    pub fn set_precision_as_displayed(&mut self, on: bool) -> Vec<(SheetId, CellRef, CellInput)> {
        if self.precision_as_displayed == on {
            return Vec::new();
        }
        self.precision_as_displayed = on;
        let mut before = Vec::new();
        if on {
            let numbers: Vec<Addr> = self
                .sheets
                .iter()
                .flat_map(|s| {
                    s.grid
                        .cells
                        .iter()
                        .filter(|(_, c)| matches!(c.content, Content::Value(CellValue::Number(_))))
                        .map(move |(at, _)| Addr { sheet: s.id, at })
                })
                .collect();
            for addr in numbers {
                let Some(old) = self.cell(addr).map(Cell::to_input) else {
                    continue;
                };
                if self.store_as_displayed(addr) {
                    before.push((addr.sheet, addr.at, old));
                }
            }
        }
        self.calculate_all();
        before
    }

    /// Says that numbers are stored as displayed, as a file being read
    /// does. The formulas are calculated so; the numbers stand as the
    /// file has them, even those it did not round, as in Excel.
    pub fn read_precision_as_displayed(&mut self) {
        self.precision_as_displayed = true;
        self.calculate_all();
    }

    /// Puts back cells as they were, for undo and redo: [`Book::apply_inputs`]
    /// without rounding any number. One may have more digits than its cell
    /// shows though precision is as displayed, from a file or a paste.
    pub fn restore_inputs(
        &mut self,
        edits: &[(SheetId, CellRef, CellInput)],
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let stood = std::mem::replace(&mut self.digits_stand, true);
        let before = self.apply_inputs(edits);
        self.digits_stand = stood;
        before
    }

    /// Undoes or redoes [`Book::set_precision_as_displayed`]: the setting
    /// as it was, and `numbers` as they were. What those cells held is
    /// returned, to go the other way.
    pub fn restore_precision(
        &mut self,
        on: bool,
        numbers: &[(SheetId, CellRef, CellInput)],
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let before = self.restore_inputs(numbers);
        if self.precision_as_displayed != on {
            self.precision_as_displayed = on;
            self.calculate_all();
        }
        before
    }

    /// Undoes or redoes [`Book::round_to_formats`] once the formats of
    /// `areas` are back.
    pub fn restore_rounded(
        &mut self,
        sheet: SheetId,
        areas: &[CellRange],
        numbers: &[(SheetId, CellRef, CellInput)],
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let before = self.restore_inputs(numbers);
        let formulas: Vec<Addr> = (self.grid(sheet).into_iter())
            .flat_map(|grid| grid.cells.iter())
            .filter(|(at, cell)| cell.formula().is_some() && areas.iter().any(|a| a.contains(*at)))
            .map(|(at, _)| Addr { sheet, at })
            .collect();
        self.recalculate(&formulas);
        before
    }

    /// The formats of the numbers typed in `areas`, to know after a change
    /// of formats which of them have another. None are listed while
    /// precision is not as displayed.
    pub fn formats_of_numbers(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
    ) -> HashMap<CellRef, Option<NumberFormat>> {
        (self.grid(sheet).filter(|_| self.precision_as_displayed))
            .into_iter()
            .flat_map(|grid| grid.cells.iter())
            .filter(|(at, cell)| {
                matches!(cell.content, Content::Value(CellValue::Number(_)))
                    && areas.iter().any(|a| a.contains(*at))
            })
            .map(|(at, _)| (at, self.format_at(sheet, at).cloned()))
            .collect()
    }

    /// After the number formats of `areas` changed: with precision as
    /// displayed, rounds the numbers typed there to them and calculates
    /// the formulas there again, as Excel does at once. A number whose
    /// format is the one it had, as `formats` has it, is left as it is. The
    /// cells it rounded are returned with what they held.
    pub fn round_to_formats(
        &mut self,
        sheet: SheetId,
        areas: &[CellRange],
        formats: &HashMap<CellRef, Option<NumberFormat>>,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let mut before = Vec::new();
        if !self.precision_as_displayed {
            return before;
        }
        let Some(grid) = self.grid(sheet) else {
            return before;
        };
        let mut changed = Vec::new();
        for (at, cell) in grid.cells.iter() {
            if !areas.iter().any(|a| a.contains(at)) {
                continue;
            }
            match cell.content {
                Content::Value(CellValue::Number(_))
                    if formats
                        .get(&at)
                        .is_some_and(|f| f.as_ref() == self.format_at(sheet, at)) => {}
                Content::Value(CellValue::Number(_)) => before.push((sheet, at, cell.to_input())),
                _ if cell.formula().is_some() => changed.push(Addr { sheet, at }),
                _ => {}
            }
        }
        before.retain(|(sheet, at, _)| {
            let addr = Addr {
                sheet: *sheet,
                at: *at,
            };
            let rounded = self.store_as_displayed(addr);
            if rounded {
                changed.push(addr);
            }
            rounded
        });
        self.recalculate(&changed);
        before
    }

    /// Rounds the number typed in `addr` to the cell's format. Returns
    /// whether that changed it.
    pub(super) fn store_as_displayed(&mut self, addr: Addr) -> bool {
        let Some(Cell {
            content: Content::Value(CellValue::Number(n)),
            ..
        }) = self.cell(addr)
        else {
            return false;
        };
        let n = *n;
        let shown = match self.format_at(addr.sheet, addr.at) {
            Some(format) => format.as_displayed(n),
            None => NumberFormat::general().as_displayed(n),
        };
        if shown.to_bits() == n.to_bits() {
            return false;
        }
        if let Some(cell) = self.cell_mut(addr) {
            cell.content = Content::Value(CellValue::Number(shown));
            cell.text = shown.to_string().into();
        }
        self.lookups.invalidate(addr.sheet, addr.at);
        true
    }

    /// A formula's result, and the array it spills, as the formats of the
    /// cells they show in have them, when precision is as displayed.
    pub(super) fn results_as_displayed(
        &self,
        anchor: Addr,
        value: CellValue,
        spill: Option<Spilled>,
    ) -> (CellValue, Option<Spilled>) {
        if !self.precision_as_displayed {
            return (value, spill);
        }
        let shown = |at: CellRef, value: CellValue| match value {
            CellValue::Number(n) => CellValue::Number(match self.format_at(anchor.sheet, at) {
                Some(format) => format.as_displayed(n),
                None => NumberFormat::general().as_displayed(n),
            }),
            other => other,
        };
        let value = shown(anchor.at, value);
        let spill = spill.map(|s| {
            let cols = s.cols.max(1);
            let values = s
                .values
                .into_iter()
                .zip(0u32..)
                .map(|(v, i)| {
                    shown(
                        anchor.at.offset(i64::from(i / cols), i64::from(i % cols)),
                        v,
                    )
                })
                .collect();
            Spilled { values, ..s }
        });
        (value, spill)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Book, CellRange, CellRef, CellValue, NumberFormat, SheetId};

    fn number(book: &Book, sheet: SheetId, at: &str) -> f64 {
        match book.get(sheet, at.parse::<CellRef>().unwrap()) {
            Some(CellValue::Number(n)) => *n,
            other => panic!("{at}: {other:?}"),
        }
    }

    /// Watched in Excel 16: a file that says so keeps the numbers it did
    /// not round, and its formulas are rounded once calculated.
    #[test]
    fn a_file_s_numbers_stand_and_its_formulas_are_rounded() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |c: &str| c.parse::<CellRef>().unwrap();
        let one = |c: &str| CellRange::single(at(c));
        for (cell, input) in [("A1", "1.26"), ("A2", "1.26"), ("A3", "=A1+A2")] {
            book.set_input(s, at(cell), input).unwrap();
        }
        for cell in ["A1", "A3"] {
            book.set_format(s, one(cell), NumberFormat::new("0.0"));
        }
        book.read_precision_as_displayed();
        assert_eq!(number(&book, s, "A1"), 1.26);
        assert_eq!(number(&book, s, "A3"), 2.5);

        // A new format rounds what is typed at once, and what reads it.
        book.set_format(s, one("A2"), NumberFormat::new("0"));
        let before = book.round_to_formats(s, &[one("A2")], &Default::default());
        assert_eq!(before.len(), 1);
        assert_eq!(number(&book, s, "A2"), 1.);
        assert_eq!(number(&book, s, "A3"), 2.3);
        // And a formula in it is worked out again.
        book.set_format(s, one("A3"), NumberFormat::new("0"));
        let before = book.round_to_formats(s, &[one("A3")], &Default::default());
        assert!(before.is_empty());
        assert_eq!(number(&book, s, "A3"), 2.);
    }
}
