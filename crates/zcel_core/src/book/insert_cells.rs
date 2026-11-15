//! Inserting cells in some columns and moving those below them down, as
//! Excel's Insert Cells does and as a table does when it gains a header,
//! totals or data row: what follows the cells besides the cells themselves.
//!
//! The cells move by a cut and paste, which carries their formulas, styles,
//! merges, validation, notes and sparklines, and makes formulas reading
//! them follow. [`Book::plan_insert_cells`] works out the rest: formulas
//! whose ranges reach into the inserted cells grow, and defined names,
//! conditional formats and tables in the moving columns move or grow.

use super::table_edit::BookInputs;
use super::{Addr, Book};
use crate::formula;
use crate::{
    Axis, CellRange, CellRef, ConditionalRule, LineEdit, MAX_ROWS, SheetId, Table, TableError,
};

/// What inserting cells changes besides the cells, from
/// [`Book::plan_insert_cells`].
#[derive(Debug, Clone, Default)]
pub struct InsertCells {
    /// The cells to cut and paste the inserted cells' height lower: the
    /// columns, from the inserted cells to the last row with anything in
    /// them. `None` when nothing is there.
    pub block: Option<CellRange>,
    /// Formulas reading the moving cells that the cut leaves as they are:
    /// ranges starting above the inserted cells and reaching them grow,
    /// and those reaching past the cut cells move.
    pub inputs: BookInputs,
    /// Names whose definitions read moved cells: name, scope, definition.
    pub names: Vec<(String, Option<SheetId>, String)>,
    /// The sheet's conditional formats, when any moved.
    pub conditional: Option<Vec<ConditionalRule>>,
    /// Every table, when one on the sheet moved or grew.
    pub tables: Option<Vec<Table>>,
}

/// `range` after `rows` rows of cells were inserted at row `at` in the
/// columns `lanes`, as Excel moves a conditional format's cells: the part
/// outside the lanes stays, the part in them moves down, and a part across
/// the inserted row is split around the new cells.
fn split_for_insert(range: CellRange, lanes: (u32, u32), at: u32, rows: u32) -> Vec<CellRange> {
    let (lo, hi) = lanes;
    if range.end.row < at || range.end.col < lo || range.start.col > hi {
        return vec![range];
    }
    let mut out = Vec::new();
    let cols = |a: u32, b: u32| {
        CellRange::new(
            CellRef::new(range.start.row, a),
            CellRef::new(range.end.row, b),
        )
    };
    if range.start.col < lo {
        out.push(cols(range.start.col, lo - 1));
    }
    let (a, b) = (range.start.col.max(lo), range.end.col.min(hi));
    let rows_of = |r0: u32, r1: u32| CellRange::new(CellRef::new(r0, a), CellRef::new(r1, b));
    if range.start.row >= at {
        out.push(rows_of(range.start.row + rows, range.end.row + rows));
    } else {
        out.push(rows_of(range.start.row, at - 1));
        out.push(rows_of(at + rows, range.end.row + rows));
    }
    if range.end.col > hi {
        out.push(cols(hi + 1, range.end.col));
    }
    out
}

impl Book {
    /// What inserting the cells of `band` on `sheet` changes, the cells
    /// below in its columns moving down by its height. Refused, as Excel
    /// refuses it, when a merged cell or another table lies across the
    /// columns' edges below, or cells would be pushed off the sheet. A
    /// table in the columns moves down, or grows when the inserted cells
    /// are in it.
    pub fn plan_insert_cells(
        &self,
        sheet: SheetId,
        band: CellRange,
    ) -> Result<InsertCells, TableError> {
        if !self.contains_sheet(sheet) {
            return Err(TableError::NoSuchSheet);
        }
        let (at, rows) = (band.start.row, band.rows());
        let lanes = (band.start.col, band.end.col);
        let within = |r: &CellRange| lanes.0 <= r.start.col && r.end.col <= lanes.1;
        let below = CellRange::new(
            CellRef::new(at, lanes.0),
            CellRef::new(MAX_ROWS - 1, lanes.1),
        );
        if rows >= MAX_ROWS - at {
            return Err(TableError::NoRoom);
        }
        let last = CellRange::new(
            CellRef::new(MAX_ROWS - rows, lanes.0),
            CellRef::new(MAX_ROWS - 1, lanes.1),
        );
        if !self.inputs_in(sheet, last).is_empty() {
            return Err(TableError::NoRoom);
        }
        if self
            .merges_in(sheet, below)
            .any(|m| m.start.row < at || !within(&m))
        {
            return Err(TableError::Merged);
        }
        // The last row the cut must take: cells, merges, tables and
        // validation in the columns.
        let last = self
            .inputs_in(sheet, below)
            .last()
            .map(|(at, _)| at.row)
            .into_iter()
            .chain(self.merges_in(sheet, below).map(|m| m.end.row))
            .chain(
                self.tables_on(sheet)
                    .filter(|t| t.range.intersection(&below).is_some())
                    .map(|t| t.range.end.row),
            )
            .chain(
                self.validations_in(sheet, below)
                    .iter()
                    .flat_map(|v| v.ranges().iter().map(|r| r.end.row)),
            )
            .chain(
                self.notes_in(sheet, below)
                    .into_iter()
                    .map(|(at, _)| at.row),
            )
            .max();
        let block = last.map(|row| CellRange::new(band.start, CellRef::new(row, lanes.1)));
        let cut = Some(last.unwrap_or(at));
        let mut tables = self.tables.clone();
        let mut moved = false;
        for t in tables.iter_mut().filter(|t| t.sheet == sheet) {
            if t.range.intersection(&below).is_none() {
                continue;
            }
            if !within(&t.range) {
                return Err(TableError::Overlaps);
            }
            if t.range.end.row + rows >= MAX_ROWS {
                return Err(TableError::NoRoom);
            }
            if t.range.start.row >= at {
                t.range.start.row += rows;
            }
            t.range.end.row += rows;
            t.sync_filter();
            moved = true;
        }

        let edit = LineEdit::insert(Axis::Rows, at, rows);
        let on_sheet_of = |own: Option<SheetId>| {
            move |name: Option<&str>| match name {
                None => own == Some(sheet),
                Some(name) => self.sheet_by_name(name) == Some(sheet),
            }
        };
        let mut inputs = Vec::new();
        for addr in self.formulas_reading(sheet) {
            let Some(cell) = self.cell(addr) else {
                continue;
            };
            let input = cell.input();
            let src = input.strip_prefix('=').unwrap_or(&input);
            let on_sheet = on_sheet_of(Some(addr.sheet));
            let text = formula::insert_cells_references(src, &edit, &on_sheet, lanes, cut);
            if text != src {
                let Addr { sheet, at } = addr;
                inputs.push((sheet, at, format!("={text}")));
            }
        }
        // Kept formulas too, as text for `Book::rewritten_input` to keep.
        inputs.extend(self.kept_after_insert_cells(sheet, &edit, lanes, cut));
        let names = self
            .names
            .iter()
            .filter(|n| !n.is_opaque())
            .filter_map(|n| {
                let on_sheet = on_sheet_of(n.scope());
                let text =
                    formula::insert_cells_references(n.formula(), &edit, &on_sheet, lanes, None);
                (text != n.formula()).then(|| (n.name().to_owned(), n.scope(), text))
            })
            .collect();

        let rules = self.conditional_rules(sheet);
        let on_sheet = on_sheet_of(Some(sheet));
        let mut changed = false;
        let conditional: Vec<ConditionalRule> = rules
            .iter()
            .map(|rule| {
                let mut rule = rule.clone();
                let ranges: Vec<CellRange> = rule
                    .ranges
                    .iter()
                    .flat_map(|r| split_for_insert(*r, lanes, at, rows))
                    .collect();
                if ranges == rule.ranges {
                    return rule;
                }
                changed = true;
                let old = rule.anchor();
                rule.ranges = ranges;
                let new = rule.anchor();
                // The cell the new anchor was before the insert, from which
                // its formulas read as they did.
                let moved_down = (lanes.0..=lanes.1).contains(&new.col) && new.row >= at + rows;
                let was = if moved_down {
                    CellRef::new(new.row - rows, new.col)
                } else {
                    new
                };
                for f in rule.rule.formulas_mut() {
                    let there = shifted(f, old, was);
                    *f = formula::insert_cells_references(&there, &edit, &on_sheet, lanes, None);
                }
                rule
            })
            .collect();
        Ok(InsertCells {
            block,
            inputs,
            names,
            conditional: changed.then_some(conditional),
            tables: moved.then_some(tables),
        })
    }
}

/// Formula text written for `from`, rewritten for `to`.
fn shifted(text: &str, from: CellRef, to: CellRef) -> String {
    let dr = i64::from(to.row) - i64::from(from.row);
    let dc = i64::from(to.col) - i64::from(from.col);
    if (dr, dc) == (0, 0) {
        text.to_owned()
    } else {
        formula::shift_references(text, dr, dc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rule, StylePatch};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    #[test]
    fn conditional_formats_split_around_inserted_cells_as_in_excel() {
        let lanes = (1, 2);
        // B3:C8 with cells inserted at B6:C6: Excel makes it B3:C5,B7:C9.
        assert_eq!(
            split_for_insert(range("B3", "C8"), lanes, 5, 1),
            [range("B3", "C5"), range("B7", "C9")]
        );
        // A7:D7: Excel makes it A7,D7,B8:C8.
        assert_eq!(
            split_for_insert(range("A7", "D7"), lanes, 5, 1),
            [range("A7", "A7"), range("B8", "C8"), range("D7", "D7")]
        );
        assert_eq!(
            split_for_insert(range("B2", "C5"), lanes, 5, 1),
            [range("B2", "C5")]
        );
    }

    /// Ranges, names, rules and tables after inserting cells at B6:C6, as
    /// Excel 365 for Windows rewrote them when a table over B2:C5 showed its
    /// totals row.
    #[test]
    fn what_reads_the_moving_cells_follows_them_as_in_excel() {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("F1", "=SUM(C3:C10)"),
            ("F2", "=SUM(B6:B6)"),
            ("F3", "=SUM(A3:D10)"),
            ("F4", "=SUM(B2:C5)"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.define_name("Span", None, "Sheet1!$C$3:$C$10").unwrap();
        book.define_name("Wide", None, "Sheet1!$A$6:$D$6").unwrap();
        book.define_name("Moved", None, "Sheet1!$B$6").unwrap();
        book.add_conditional_rule(
            s,
            ConditionalRule::new(
                vec![range("B6", "C6")],
                Rule::Expression("B6>0".into()),
                StylePatch::default(),
            ),
        )
        .unwrap();
        book.set_input(s, at("B7"), "x").unwrap();
        let plan = book.plan_insert_cells(s, range("B6", "C6")).unwrap();
        assert_eq!(plan.block, Some(range("B6", "C7")));
        // Ranges wholly in the cut cells are the cut's to move.
        assert_eq!(plan.inputs, [(s, at("F1"), "=SUM(C3:C11)".to_owned())]);
        let mut names = plan.names.clone();
        names.sort();
        assert_eq!(
            names,
            [
                ("Moved".to_owned(), None, "Sheet1!$B$7".to_owned()),
                ("Span".to_owned(), None, "Sheet1!$C$3:$C$11".to_owned()),
            ]
        );
        let rules = plan.conditional.unwrap();
        assert_eq!(rules[0].ranges, [range("B7", "C7")]);
        assert_eq!(rules[0].rule, Rule::Expression("B7>0".into()));
        assert!(plan.tables.is_none());
    }

    #[test]
    fn tables_and_merges_across_the_columns_refuse_it() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let (t, _) = book.plan_table(s, range("A9", "B10"), true).unwrap();
        book.add_table(t).unwrap();
        assert_eq!(
            book.plan_insert_cells(s, range("B6", "C6")).unwrap_err(),
            TableError::Overlaps
        );
        // A table within the columns moves down.
        let plan = book.plan_insert_cells(s, range("A6", "B6")).unwrap();
        assert_eq!(plan.tables.unwrap()[0].range, range("A10", "B11"));
        // A merge across them refuses it, one within moves with the cut.
        book.merge(s, range("C9", "D9")).unwrap();
        assert_eq!(
            book.plan_insert_cells(s, range("C6", "C6")).unwrap_err(),
            TableError::Merged
        );
        assert!(book.plan_insert_cells(s, range("C6", "D6")).is_ok());
        // Nothing may go off the sheet's end.
        book.set_input(s, CellRef::new(MAX_ROWS - 1, 5), "x")
            .unwrap();
        assert_eq!(
            book.plan_insert_cells(s, range("F6", "F6")).unwrap_err(),
            TableError::NoRoom
        );
    }

    #[test]
    fn kept_formulas_reaching_into_inserted_cells_grow_and_stay_kept() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let kept = crate::KeptFormula {
            formula: "SUM(A1:A8:B8)".to_owned(),
            value: crate::CellValue::Number(4.),
            array: None,
            dynamic: false,
        };
        book.apply_inputs(&[(s, at("D1"), crate::CellInput::Kept(kept.clone()))]);
        let plan = book.plan_insert_cells(s, range("A6", "B6")).unwrap();
        let (_, _, text) = plan
            .inputs
            .iter()
            .find(|(_, cell, _)| *cell == at("D1"))
            .expect("rewritten")
            .clone();
        assert_eq!(text, "=SUM(A1:A9:B9)");
        // The caller writes it back as a kept formula with its value.
        assert_eq!(
            book.rewritten_input(s, at("D1"), text),
            crate::CellInput::Kept(crate::KeptFormula {
                formula: "SUM(A1:A9:B9)".to_owned(),
                ..kept
            })
        );
    }
}
