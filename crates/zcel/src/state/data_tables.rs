//! Data tables in the grid (Excel's Data > What-If Analysis > Data
//! Table). zcel keeps the tables a file has and does not compute them
//! yet: their results are cells holding the values the file had. What
//! the grid does is keep each table whole, as Excel does: a step that
//! writes over some of a table's results and not all of them is put back
//! and refused (in [`GridState::push_change`], where every step passes),
//! one that writes over all of them ends the table, and a cut or a shift
//! of cells takes a whole table along (see
//! [`zcel_core::Book::check_data_table_move`]).

use std::collections::{BTreeMap, BTreeSet};

use zcel_core::{Book, CellRef, DataTable, DataTableError, DataTableInput, SheetId};

use super::{Change, GridState};

/// A sheet's data tables as they were, to put back.
#[derive(Debug, Clone)]
pub(super) struct DataTablesStep(Vec<(SheetId, Vec<DataTable>)>);

impl DataTablesStep {
    pub(super) fn capture(book: &Book, sheet: SheetId) -> Self {
        Self(vec![(sheet, book.data_tables(sheet).to_vec())])
    }

    /// Puts the tables back and returns the step that reverses that.
    pub(super) fn restore(self, book: &mut Book) -> Self {
        let mut now = Vec::new();
        for (sheet, tables) in self.0 {
            if book.contains_sheet(sheet) {
                now.push((sheet, book.set_data_tables(sheet, tables)));
            }
        }
        Self(now)
    }
}

/// What the formula bar shows for a result of `table`, as Excel shows
/// it: `{=TABLE(A1,B1)}`, the row's input cell first.
pub(super) fn formula_text(table: &DataTable) -> String {
    let input = |input: Option<DataTableInput>| match input {
        Some(i) if i.deleted => "#REF!".to_owned(),
        Some(i) => i.cell.to_string(),
        None => String::new(),
    };
    format!(
        "{{=TABLE({},{})}}",
        input(table.row_input),
        input(table.col_input)
    )
}

impl GridState {
    /// Whether entering `text` in the active cell would change one result
    /// of a data table that has others.
    pub(super) fn breaks_data_table(&self, text: &str) -> bool {
        self.book
            .data_table_at(self.sheet, self.active)
            .is_some_and(|t| !t.range.is_single())
            && self.input(self.active).unwrap_or_default() != text
    }

    /// Checks `change`, just made, against the data tables: an error when
    /// its edits reach some of a table's results only. A table all of
    /// whose results they wrote over ends, which the step then undoes.
    pub(super) fn keep_data_tables_whole(
        &mut self,
        change: &mut Change,
    ) -> Result<(), DataTableError> {
        // A step that moved the tables itself has seen to them.
        if change.data_tables.is_some() || change.edits.is_empty() {
            return Ok(());
        }
        let mut written: BTreeMap<SheetId, BTreeSet<CellRef>> = BTreeMap::new();
        for (sheet, at, _) in &change.edits {
            if !self.book.data_tables(*sheet).is_empty() {
                written.entry(*sheet).or_default().insert(*at);
            }
        }
        let mut ended = Vec::new();
        for (sheet, cells) in &written {
            let tables = self.book.data_tables_written(*sheet, cells)?;
            if !tables.is_empty() {
                ended.push((*sheet, tables));
            }
        }
        if ended.is_empty() {
            return Ok(());
        }
        let mut before = Vec::new();
        for (sheet, tables) in ended {
            before.push((sheet, self.book.data_tables(sheet).to_vec()));
            self.book.end_data_tables(sheet, &tables);
        }
        change.data_tables = Some(DataTablesStep(before));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Axis, CellRange, SortKey};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn fixture(file: &str) -> Book {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle")
            .join(file);
        zcel_io::load(&path).unwrap().book
    }

    /// Each table of a sheet as its results and inputs (the row's, then
    /// the column's), `!` after a deleted one, in order of place.
    fn tables(book: &Book, sheet: SheetId) -> Vec<String> {
        let input = |i: Option<DataTableInput>| {
            i.map_or("-".to_owned(), |i| {
                format!("{}{}", i.cell, if i.deleted { "!" } else { "" })
            })
        };
        let mut all: Vec<(CellRef, String)> = book
            .data_tables(sheet)
            .iter()
            .map(|t| {
                let text = format!(
                    "{}:{} {} {}",
                    t.range.start,
                    t.range.end,
                    input(t.row_input),
                    input(t.col_input)
                );
                (t.range.start, text)
            })
            .collect();
        all.sort();
        all.into_iter().map(|(_, text)| text).collect()
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once('.').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    /// Runs one command of `make-data-table.ps1` as that script runs it
    /// in Excel. `false` when zcel refuses it.
    fn run(s: &mut GridState, command: &str) -> bool {
        let words: Vec<&str> = command.split_whitespace().collect();
        let _ = s.take_refusal();
        let done = match words[0] {
            "ins" | "del" => {
                let (axis, lines) = match words[1].split_at(1) {
                    ("r", lines) => (Axis::Rows, lines),
                    (_, lines) => (Axis::Cols, lines),
                };
                let (a, b) = lines.split_once('-').unwrap();
                let (a, b): (u32, u32) = (a.parse().unwrap(), b.parse().unwrap());
                match axis {
                    Axis::Rows => {
                        s.select_rows(a - 1, false);
                        s.select_rows(b - 1, true);
                    }
                    Axis::Cols => {
                        s.select_columns(a - 1, false);
                        s.select_columns(b - 1, true);
                    }
                }
                if words[0] == "ins" {
                    s.insert_lines(axis).is_ok()
                } else {
                    s.delete_lines(axis).is_ok()
                }
            }
            "clr" => {
                select(s, words[1]);
                s.delete();
                true
            }
            "typ" => {
                select(s, words[1]);
                s.type_text("5");
                let done = s.commit();
                s.cancel();
                done
            }
            "sort" => {
                let (a, b) = words[1].split_once('.').unwrap();
                let range = CellRange::new(at(a), at(b));
                s.sort_with_keys(range, false, vec![SortKey::descending(range.start.col)])
                    .is_ok()
            }
            "cut" | "cpy" => {
                select(s, words[1]);
                s.copy(words[0] == "cut");
                select(s, words[2]);
                s.try_paste(None).is_ok()
            }
            "insc" | "delc" => {
                select(s, words[1]);
                let axis = match words[2] {
                    "d" | "u" => Axis::Rows,
                    _ => Axis::Cols,
                };
                s.shift_cells(words[0] == "insc", axis).is_ok()
            }
            other => panic!("unknown command {other}"),
        };
        done && s.take_refusal().is_none()
    }

    /// The cases where zcel and Excel differ, and how.
    const DIFFERENT: &[(&str, &str)] = &[
        // Excel saved this table a row short (results B15:E17 under
        // values in row 13), which it does at times to a table not yet
        // recalculated; zcel moves all four rows.
        ("ins r2-3", "B7:B10 - A1|E7:H7 A1 -|B14:E17 A1 B1"),
    ];

    /// Each case of `data-table-ops.xlsx` (see
    /// `tools/oracle/windows/make-data-table.ps1`) done in the grid: zcel
    /// refuses what Excel refuses, leaves the tables where Excel leaves
    /// them, and undo puts everything back.
    #[test]
    fn data_tables_change_as_excel_changes_them() {
        let excel = fixture("data-table-ops.xlsx");
        let mut failures = Vec::new();
        let mut different = 0;
        for case_sheet in excel.sheet_ids() {
            let case = excel.sheet_name(case_sheet).to_owned();
            let mut s = GridState::new(fixture("data-table-src.xlsx"));
            let sheet = s.sheet();
            let before = tables(&s.book, sheet);
            let cells = |book: &Book| -> Vec<Option<String>> {
                (0..30)
                    .flat_map(|row| (0..16).map(move |col| CellRef::new(row, col)))
                    .map(|c| book.input(sheet, c).map(|i| i.into_owned()))
                    .collect()
            };
            let cells_before = cells(&s.book);
            let undo_len = s.undo_len();
            let done = case.split(',').all(|command| run(&mut s, command));
            let excel_done = excel.display(case_sheet, at("Z1")).as_deref() != Some("refused");
            if done != excel_done {
                failures.push(format!("{case}: zcel did it {done}, Excel {excel_done}"));
                continue;
            }
            let ours = tables(&s.book, sheet).join("|");
            let expected = match DIFFERENT.iter().find(|(name, _)| *name == case) {
                Some((_, ours)) => {
                    different += 1;
                    (*ours).to_owned()
                }
                None => tables(&excel, case_sheet).join("|"),
            };
            if ours != expected {
                failures.push(format!("{case}:\n  zcel  {ours}\n  Excel {expected}"));
            }
            if !done {
                // A refusal leaves everything as it was.
                if cells(&s.book) != cells_before || tables(&s.book, sheet) != before {
                    failures.push(format!("{case}: refused, but something changed"));
                }
                continue;
            }
            while s.undo_len() > undo_len {
                s.undo();
            }
            if cells(&s.book) != cells_before || tables(&s.book, sheet) != before {
                failures.push(format!(
                    "{case}: undo left {}",
                    tables(&s.book, sheet).join("|")
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert_eq!(
            different,
            DIFFERENT.len(),
            "a listed case is not in the file"
        );
    }

    #[test]
    fn a_result_shows_its_table_and_takes_no_entry_of_its_own() {
        let mut s = GridState::new(fixture("data-table-src.xlsx"));
        s.select(at("B6"), false);
        assert_eq!(s.formula_text(), "{=TABLE(,A1)}");
        s.select(at("F5"), false);
        assert_eq!(s.formula_text(), "{=TABLE(A1,)}");
        s.select(at("C13"), false);
        assert_eq!(s.formula_text(), "{=TABLE(A1,B1)}");
        s.type_text("7");
        assert!(!s.commit(), "the entry stays open");
        assert_eq!(s.error(), Some("Can\u{2019}t change part of a data table."));
        s.cancel();
        assert_eq!(s.book.display(s.sheet(), at("C13")).as_deref(), Some("400"));
        // The values beside the results are plain cells.
        s.select(at("A13"), false);
        s.type_text("7");
        assert!(s.commit());
        // Clearing every result ends the table, and undo brings it back.
        s.select(at("B12"), false);
        s.select(at("E15"), true);
        s.delete();
        assert_eq!(s.book.data_tables(s.sheet()).len(), 2);
        s.select(at("C13"), false);
        assert_eq!(s.formula_text(), "");
        s.undo();
        assert_eq!(s.book.data_tables(s.sheet()).len(), 3);
        assert_eq!(s.formula_text(), "{=TABLE(A1,B1)}");
        s.redo();
        assert_eq!(s.book.data_tables(s.sheet()).len(), 2);
    }
}
