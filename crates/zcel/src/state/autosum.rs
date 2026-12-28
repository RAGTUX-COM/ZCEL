//! AutoSum on the grid: what [`zcel_core::autosum`] works out from the
//! selection is either proposed in the active cell's entry, with its
//! range pointed at so the arrows and the mouse change it and Enter
//! takes it, or written at once as one undoable step.

use zcel_core::CellInput;
use zcel_core::autosum::{AutoSum, AutoSumFunction, auto_sum};
use zcel_core::{CellRange, CellRef};

use super::{EditKind, Editor, GridState, Point, protection};

impl GridState {
    /// AutoSum with `function` on the selection (Alt+=, and the AutoSum
    /// button's list). While a cell is being edited it does nothing but
    /// propose over the entry, as in Excel.
    pub fn auto_sum(&mut self, function: AutoSumFunction) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        if self.several_areas() {
            return self.auto_sum_areas(function);
        }
        let selection = if self.selection_is_cell() {
            CellRange::single(self.active)
        } else {
            self.selection()
        };
        match auto_sum(&self.book, self.sheet, selection, self.active, function) {
            AutoSum::Propose {
                at,
                formula,
                arguments,
                range,
            } => {
                if at != self.active {
                    self.active = at;
                }
                if self.refuse_entry(protection::AfterUnlock::Type(formula.clone())) {
                    return Ok(());
                }
                let reference = self.in_style(&formula[arguments.clone()], at).len();
                let text = self.in_style(&formula, at);
                let text = self.formula_locale.localize_input(&text).into_owned();
                // The arguments keep their place from the end, whatever
                // the function is called in the formula language.
                let end = text.len() - (formula.len() - arguments.end);
                let start = end - reference;
                let buffer = zcel_core::TextBuffer::typed_over(self.held_buffer(), &text);
                let mut editor = Editor::with_buffer(buffer, EditKind::Enter, (self.sheet, at));
                editor.buffer.select(start..end);
                editor.point = range.map(|r| Point {
                    start,
                    end,
                    anchor: r.start,
                    extent: r.end,
                    sheet: self.sheet,
                });
                self.editor = Some(editor);
                self.scroll_into_view(at);
                Ok(())
            }
            AutoSum::Write { cells, selection } => {
                // Of sheets grouped each gets the formulas of the one
                // shown, as it gets what is typed.
                self.apply_grouped(cells);
                // The active cell stays, as far as the selection still
                // holds it.
                let active = if selection.contains(self.active) {
                    self.active
                } else {
                    selection.start
                };
                self.anchor = selection.start;
                self.extent = selection.end;
                self.active = active;
                Ok(())
            }
            AutoSum::Total {
                table,
                column,
                function,
            } => self.total_table_column(&table, column, function),
        }
    }

    /// AutoSum over several areas, as Excel does it: each area gets what
    /// it would get selected alone, but that a formula for one cell is
    /// written at once and not proposed. One undoable step; the areas
    /// stay selected, each grown over the totals put under or beside it.
    fn auto_sum_areas(&mut self, function: AutoSumFunction) -> Result<(), &'static str> {
        let (sheet, active) = (self.sheet, self.active);
        let mut edits: Vec<(CellRef, String)> = Vec::new();
        let mut selected = Vec::new();
        for area in self.areas() {
            let first = self.merge_anchor(area.start);
            match auto_sum(&self.book, sheet, area, first, function) {
                AutoSum::Propose { at, formula, .. } => {
                    edits.push((at, formula));
                    selected.push(area);
                }
                AutoSum::Write { cells, selection } => {
                    edits.extend(cells);
                    selected.push(selection);
                }
                AutoSum::Total { .. } => return Err(super::MULTIPLE_SELECTIONS),
            }
        }
        let refusals = self.refusal_count();
        self.apply_grouped(edits);
        if self.refusal_count() == refusals {
            self.select_areas(selected, active);
        }
        Ok(())
    }

    /// Writes `cells` on the sheet shown and on those grouped with it, as
    /// one undoable step.
    fn apply_grouped(&mut self, cells: Vec<(CellRef, String)>) {
        let mut sheets = self.group_others();
        sheets.push(self.sheet);
        let edits = sheets.into_iter().flat_map(|sheet| {
            let cells = cells.iter();
            cells.map(move |(at, formula)| (sheet, *at, CellInput::Typed(formula.clone())))
        });
        let edits = edits.collect();
        self.apply_formulas(edits, None);
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, Direction};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)]) -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    fn input(s: &GridState, cell: &str) -> String {
        s.input(at(cell)).unwrap_or_default().into_owned()
    }

    #[test]
    fn one_cell_is_proposed_a_sum_with_its_range_pointed_at() {
        let mut s = state(&[("B1", "5"), ("B2", "6"), ("B3", "7")]);
        select(&mut s, "B4");
        s.auto_sum(AutoSumFunction::Sum).unwrap();
        let e = s.editor().unwrap();
        assert_eq!(e.buffer.text(), "=SUM(B1:B3)");
        assert_eq!(e.buffer.selected_text(), "B1:B3");
        assert_eq!(s.mode_label(), "Point");
        assert_eq!(s.point_range().unwrap().to_string(), "B1:B3");
        // Nothing is written until the entry is confirmed.
        assert_eq!(input(&s, "B4"), "");
        s.confirm(true);
        assert_eq!(input(&s, "B4"), "=SUM(B1:B3)");
        assert_eq!(s.value(at("B4")), Some(&zcel_core::CellValue::Number(18.)));
        s.undo();
        assert_eq!(input(&s, "B4"), "");
    }

    #[test]
    fn the_arrows_point_the_proposed_range_elsewhere_and_escape_drops_it() {
        let mut s = state(&[("B1", "5"), ("B2", "6"), ("A3", "1")]);
        select(&mut s, "B3");
        s.auto_sum(AutoSumFunction::Average).unwrap();
        assert_eq!(s.editor().unwrap().buffer.text(), "=AVERAGE(B1:B2)");
        s.arrow(Direction::Left, false);
        assert_eq!(s.editor().unwrap().buffer.text(), "=AVERAGE(A2)");
        s.cancel();
        assert!(s.editor().is_none());
        assert_eq!(input(&s, "B3"), "");
    }

    #[test]
    fn typing_replaces_the_proposed_range() {
        let mut s = state(&[("B1", "5")]);
        select(&mut s, "B2");
        s.auto_sum(AutoSumFunction::Max).unwrap();
        s.type_text("A1:A9");
        assert_eq!(s.editor().unwrap().buffer.text(), "=MAX(A1:A9)");
    }

    #[test]
    fn nothing_to_add_up_leaves_the_caret_between_the_parentheses() {
        let mut s = state(&[]);
        select(&mut s, "C5");
        s.auto_sum(AutoSumFunction::Count).unwrap();
        let e = s.editor().unwrap();
        assert_eq!(e.buffer.text(), "=COUNT()");
        assert_eq!(e.buffer.cursor(), "=COUNT(".len());
        assert_eq!(s.mode_label(), "Enter");
    }

    #[test]
    fn several_cells_get_their_totals_at_once_as_one_step() {
        let mut s = state(&[("A1", "1"), ("B1", "2"), ("A2", "3"), ("B2", "4")]);
        select(&mut s, "A1:C3");
        s.auto_sum(AutoSumFunction::Sum).unwrap();
        assert!(s.editor().is_none());
        assert_eq!(input(&s, "C1"), "=SUM(A1:B1)");
        assert_eq!(input(&s, "C2"), "=SUM(A2:B2)");
        assert_eq!(input(&s, "A3"), "=SUM(A1:A2)");
        assert_eq!(input(&s, "B3"), "=SUM(B1:B2)");
        assert_eq!(input(&s, "C3"), "=SUM(A3:B3)");
        assert_eq!(s.value(at("C3")), Some(&zcel_core::CellValue::Number(10.)));
        s.undo();
        for cell in ["C1", "C2", "A3", "B3", "C3"] {
            assert_eq!(input(&s, cell), "", "{cell}");
        }
    }

    #[test]
    fn a_full_selection_grows_by_the_row_of_totals() {
        let mut s = state(&[("B1", "5"), ("B2", "6"), ("B3", "7")]);
        select(&mut s, "B1:B3");
        s.auto_sum(AutoSumFunction::Sum).unwrap();
        assert_eq!(input(&s, "B4"), "=SUM(B1:B3)");
        assert_eq!(s.selection().to_string(), "B1:B4");
        assert_eq!(s.active(), at("B1"));
    }

    #[test]
    fn under_a_table_the_totals_row_is_turned_on() {
        let mut s = state(&[
            ("A1", "Item"),
            ("B1", "Cost"),
            ("A2", "a"),
            ("B2", "1"),
            ("A3", "b"),
            ("B3", "2"),
        ]);
        select(&mut s, "A1:B3");
        s.insert_table(s.selection(), true).unwrap();
        let name = s.book.tables()[0].name.clone();
        select(&mut s, "B4");
        s.auto_sum(AutoSumFunction::Average).unwrap();
        let t = s.book.table_named(&name).unwrap();
        assert_eq!(t.totals_rows, 1);
        assert_eq!(t.range.to_string(), "A1:B4");
        assert_eq!(input(&s, "A4"), "Total");
        assert_eq!(input(&s, "B4"), "=SUBTOTAL(101,[Cost])");
        assert_eq!(s.active(), at("B4"));
        s.undo();
        assert_eq!(s.book.table_named(&name).unwrap().totals_rows, 0);
        assert_eq!(input(&s, "B4"), "");
    }

    #[test]
    fn several_areas_each_get_their_totals_at_once() {
        // Excel's, by `ExecuteMso("AutoSum")` on a block of numbers in
        // A1:E4 with the cells named selected.
        let block = || {
            let mut s = GridState::new(Book::new());
            for row in 1..=4 {
                for (i, col) in ["A", "B", "C", "D", "E"].iter().enumerate() {
                    let value = (row * 10 + i + 1).to_string();
                    s.set_cell(at(&format!("{col}{row}")), &value).unwrap();
                }
            }
            s
        };
        type Case = (
            &'static str,
            &'static [(&'static str, &'static str)],
            &'static str,
        );
        let cases: [Case; 5] = [
            (
                "A5,C5",
                &[("A5", "=SUM(A1:A4)"), ("C5", "=SUM(C1:C4)")],
                "A5,C5",
            ),
            (
                "A5:B5,D5",
                &[
                    ("A5", "=SUM(A1:A4)"),
                    ("B5", "=SUM(B1:B4)"),
                    ("D5", "=SUM(D1:D4)"),
                ],
                "A5:B5,D5",
            ),
            (
                "A1:A4,C1:C4",
                &[("A5", "=SUM(A1:A4)"), ("C5", "=SUM(C1:C4)")],
                "A1:A5,C1:C5",
            ),
            (
                "F1,F3",
                &[("F1", "=SUM(A1:E1)"), ("F3", "=SUM(A3:E3)")],
                "F1,F3",
            ),
            (
                "A5,F2",
                &[("A5", "=SUM(A1:A4)"), ("F2", "=SUM(A2:E2)")],
                "A5,F2",
            ),
        ];
        for (selection, formulas, after) in cases {
            let mut s = block();
            crate::state::areas::tests::selecting(&mut s, selection);
            let steps = s.undo_len();
            s.auto_sum(AutoSumFunction::Sum).unwrap();
            assert!(s.editor().is_none(), "{selection}: nothing is proposed");
            for (cell, formula) in formulas {
                assert_eq!(input(&s, cell), *formula, "{selection}");
            }
            assert_eq!(crate::state::areas::tests::shown(&s), after, "{selection}");
            assert_eq!(s.undo_len(), steps + 1, "{selection}: one step");
            s.undo();
            for (cell, _) in formulas {
                assert_eq!(input(&s, cell), "", "{selection}");
            }
            assert_eq!(
                crate::state::areas::tests::shown(&s),
                selection,
                "{selection}: undo selects the areas again"
            );
        }
    }
}
