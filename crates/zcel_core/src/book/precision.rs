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

use super::{Addr, Book, Cell, CellInput, Content};
use crate::formula::Spilled;
use crate::{CellRef, CellValue, NumberFormat, SheetId};

impl Book {
    /// Whether numbers are stored as their formats show them.
    pub fn precision_as_displayed(&self) -> bool {
        self.precision_as_displayed
    }

    /// Turns precision as displayed on or off. Turning it on rounds every
    /// typed number to its cell's format and recalculates every formula;
    /// the cells that changed are returned with what they held, for
    /// [`Book::apply_inputs`] to put back once the setting is off again.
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
