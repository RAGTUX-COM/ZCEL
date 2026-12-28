//! Remove Duplicates: the rows of a list whose chosen columns repeat an
//! earlier row go, and the rows after them move up.
//!
//! What Excel does (Excel 365, run over the cases of
//! `tests/fixtures/remove-duplicates.txt` and by hand):
//!
//! - Two numbers are the same when the values are equal and are shown
//!   alike: 1 and 1.00 differ, as do 1.001 and 1.002 both shown as 1.00.
//!   Two texts are the same when they differ only in case, or in letters
//!   Windows takes for one another (ß and ss, æ and ae). A boolean is the
//!   same as the text TRUE or FALSE, an error is not the same as its
//!   text, and an empty cell is the same as another but not as a formula
//!   giving empty text. Spaces count.
//! - The rows kept move up as a sort moves them, formulas written as if
//!   copied there, with their formats, links and notes; the cells left at
//!   the end are emptied of contents, formats and links. Nothing outside
//!   the list moves and no reference to it changes. Row heights, data
//!   validation and hidden rows stay where they are.
//! - A table, or the sheet's filter, ends that many rows sooner, and the
//!   filter is applied again. In a table the whole of its rows go,
//!   whichever of its cells are selected, and its total row moves up.
//! - A list with grouped rows is refused, as are merged cells that are
//!   not alike in every row.

use std::collections::{HashMap, HashSet};
use std::fmt;

use super::filter::FilterSnapshot;
use super::sort::SortUndo;
use super::{Addr, Book, SheetEdit, Table};
use crate::conditional::ConditionalRule;
use crate::{
    CellRange, CellRef, CellValue, DataTableError, FilterScope, NumberFormat, SheetId, SortError,
    StylePatch,
};

/// What Remove Duplicates does to a list.
#[derive(Debug, Clone, PartialEq)]
pub struct Duplicates {
    pub edits: Vec<SheetEdit>,
    /// How many rows go, and how many are left.
    pub removed: u32,
    pub remain: u32,
}

/// Why duplicates cannot be looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicatesError {
    NoColumns,
    /// Some of the list's rows are grouped.
    Outlined,
    MergedCells,
    DataTable,
    /// An array in the list takes in more than the cells of one row.
    PartOfArray,
}

impl fmt::Display for DuplicatesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoColumns => "Choose at least one column that contains duplicates.",
            Self::Outlined => {
                "You cannot remove duplicate information when the range has an outline. To \
                 remove duplicates, clear the outline and perform the remove duplicates \
                 operation again."
            }
            Self::MergedCells => "To do this, all the merged cells need to be the same size.",
            Self::DataTable => DataTableError::PartOfDataTable.message(),
            Self::PartOfArray => SortError::PartOfArray.message(),
        })
    }
}

impl std::error::Error for DuplicatesError {}

/// What a cell is compared by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Empty,
    /// A number's bits and the text it shows.
    Number(u64, String),
    Text(String),
    Error(String),
}

/// What [`Book::undo_batch`] needs to put removed rows back.
#[derive(Debug, Clone)]
pub(super) struct KeepUndo {
    rows: CellRange,
    keep: Vec<u32>,
    moved: SortUndo,
    conditional: Vec<ConditionalRule>,
    filter: FilterSnapshot,
    /// Every table as it was, when one was shortened.
    tables: Option<Vec<Table>>,
}

/// `text` with case and the letters Windows compares as equal folded.
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ﬁ' => out.push_str("fi"),
            'ς' => out.push('σ'),
            c => out.push(c),
        }
    }
    out
}

impl Book {
    /// The rows Remove Duplicates works on in `list`: without its headings
    /// when `header`, and in a table the table's own rows.
    fn duplicate_rows(&self, sheet: SheetId, list: CellRange, header: bool) -> Option<CellRange> {
        if let Some(table) = self.table_at(sheet, list.start) {
            return table.data_range();
        }
        let first = list.start.row + u32::from(header);
        (first <= list.end.row)
            .then(|| CellRange::new(CellRef::new(first, list.start.col), list.end))
    }

    /// Plans Remove Duplicates over `list`: of the rows alike in `columns`
    /// (counted from the list's first, from 0) the first is kept. The
    /// first row is left out when `header`.
    pub fn remove_duplicates_edits(
        &self,
        sheet: SheetId,
        list: CellRange,
        columns: &[u32],
        header: bool,
    ) -> Result<Duplicates, DuplicatesError> {
        if columns.is_empty() {
            return Err(DuplicatesError::NoColumns);
        }
        let none = Duplicates {
            edits: Vec::new(),
            removed: 0,
            remain: 0,
        };
        let Some(rows) = self.duplicate_rows(sheet, list, header) else {
            return Ok(none);
        };
        let Some(grid) = self.grid(sheet) else {
            return Ok(none);
        };
        if grid.outline.has_rows_in(rows.start.row..=rows.end.row) {
            return Err(DuplicatesError::Outlined);
        }
        self.check_sort_merges(sheet, rows).map_err(|e| match e {
            SortError::DataTable => DuplicatesError::DataTable,
            _ => DuplicatesError::MergedCells,
        })?;
        if grid
            .data_tables
            .iter()
            .any(|t| t.range.intersection(&rows).is_some())
        {
            return Err(DuplicatesError::DataTable);
        }
        self.check_sort_arrays(sheet, rows)
            .map_err(|_| DuplicatesError::PartOfArray)?;
        let mut seen: HashSet<Vec<Key>> = HashSet::new();
        let mut keep: Vec<u32> = (rows.start.row..=rows.end.row)
            .filter(|row| {
                let key = columns
                    .iter()
                    .map(|col| self.duplicate_key(sheet, CellRef::new(*row, list.start.col + col)))
                    .collect();
                seen.insert(key)
            })
            .collect();
        let remain = keep.len() as u32;
        let removed = rows.rows() - remain;
        if removed == 0 {
            return Ok(Duplicates { remain, ..none });
        }
        // A table's total row moves up after its data.
        let mut whole = rows;
        if let Some(totals) = self
            .table_at(sheet, rows.start)
            .and_then(|t| t.totals_range())
        {
            whole.end.row = totals.end.row;
            keep.extend(totals.start.row..=totals.end.row);
        }
        Ok(Duplicates {
            edits: vec![SheetEdit::KeepRows { rows: whole, keep }],
            removed,
            remain,
        })
    }

    fn duplicate_key(&self, sheet: SheetId, at: CellRef) -> Key {
        match self.get(sheet, at) {
            None => Key::Empty,
            Some(CellValue::Number(n)) => {
                let n = if *n == 0. { 0. } else { *n };
                Key::Number(n.to_bits(), self.display(sheet, at).unwrap_or_default())
            }
            Some(CellValue::Text(text)) => Key::Text(fold(text)),
            Some(CellValue::Bool(b)) => Key::Text(b.to_string()),
            Some(CellValue::Picture(p)) => Key::Text(fold(p.label())),
            Some(error @ CellValue::Error(_)) => Key::Error(error.to_string()),
        }
    }

    /// Makes [`SheetEdit::KeepRows`]. `keep` is in order and inside `rows`.
    pub(super) fn keep_rows(
        &mut self,
        sheet: SheetId,
        rows: CellRange,
        keep: Vec<u32>,
    ) -> KeepUndo {
        let kept: HashSet<u32> = keep.iter().copied().collect();
        let gone = (rows.start.row..=rows.end.row).filter(|row| !kept.contains(row));
        // The rows that go trade places with those kept, and are emptied
        // there; one that stays in place is named too, for the undo.
        let dest: HashMap<u32, u32> = keep
            .iter()
            .copied()
            .chain(gone)
            .zip(rows.start.row..)
            .filter(|(from, to)| from != to || !kept.contains(from))
            .collect();
        let grid = self.grid(sheet);
        let conditional = grid.map(|g| g.conditional.to_vec()).unwrap_or_default();
        let filter = self.filter_snapshot(sheet);
        let table = self
            .table_at(sheet, rows.start)
            .filter(|t| t.range.contains(rows.end))
            .cloned();
        let tables = table.is_some().then(|| self.tables().to_vec());
        let moved = self.move_rows(sheet, rows, &[], &dest, false, false);

        let left = keep.len() as u32;
        let removed = rows.rows() - left;
        if removed > 0 {
            let tail = CellRange::new(
                CellRef::new(rows.start.row + left, rows.start.col),
                rows.end,
            );
            let emptied: Vec<Addr> = self
                .inputs_in(sheet, tail)
                .into_iter()
                .map(|(at, _)| Addr { sheet, at })
                .collect();
            for addr in &emptied {
                self.remove(*addr);
            }
            self.set_style(sheet, tail, StylePatch::clear());
            self.set_format(sheet, tail, NumberFormat::general());
            self.clear_conditional_rules(sheet, Some(tail));
            self.clear_hyperlink(sheet, tail);
            self.recalculate(&emptied);
            match table {
                Some(mut table) => {
                    table.range.end.row -= removed;
                    let name = table.name.clone();
                    // The same table, shorter: nothing it could clash with.
                    let _ = self.replace_table(&name, table);
                    let scope = FilterScope::Table(name);
                    if self
                        .filter_in(sheet, &scope)
                        .is_some_and(|f| !f.columns.is_empty())
                    {
                        self.filter_rows_in(sheet, &scope);
                        self.show_rows(sheet, tail);
                    }
                }
                None => {
                    let shorter = self.auto_filter(sheet).and_then(|f| {
                        let data = f.data()?;
                        let mut f = f.clone();
                        f.range.end.row -= removed;
                        (data.start.row <= rows.start.row
                            && rows.end.row == data.end.row
                            && data.intersection(&rows).is_some())
                        .then_some(f)
                    });
                    if let Some(filter) = shorter {
                        let applied = !filter.columns.is_empty();
                        self.set_auto_filter(sheet, Some(filter));
                        if applied {
                            self.filter_rows(sheet);
                            self.show_rows(sheet, tail);
                        }
                    }
                }
            }
        }
        KeepUndo {
            rows,
            keep,
            moved,
            conditional,
            filter,
            tables,
        }
    }

    /// Shows the rows of `range`, which a filter no longer reaches.
    fn show_rows(&mut self, sheet: SheetId, range: CellRange) {
        let rows: Vec<u32> = (range.start.row..=range.end.row).collect();
        self.set_lines_hidden(sheet, crate::Axis::Rows, rows, false);
    }

    /// Reverses [`Book::keep_rows`], returning what makes it again.
    pub(super) fn undo_keep_rows(
        &mut self,
        sheet: SheetId,
        undo: KeepUndo,
    ) -> (CellRange, Vec<u32>) {
        self.undo_sort(undo.moved);
        if let Some(grid) = self.grid_mut(sheet) {
            grid.conditional = undo.conditional.into();
        }
        if let Some(tables) = undo.tables {
            self.set_tables(tables);
        }
        self.restore_filter(sheet, undo.filter);
        (undo.rows, undo.keep)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tool_cases::{S, check, range};
    use super::*;

    fn run(book: &mut Book, on: &str, words: &[&str]) -> Result<crate::BatchUndo, String> {
        assert_eq!(words[0], "RemoveDuplicates");
        let list = range(on);
        let columns: Vec<u32> = words[1]
            .split(',')
            .map(|c| c.parse::<u32>().unwrap() - 1)
            .collect();
        // Excel refuses a column the range does not have; zcel's dialog
        // cannot ask for one.
        if columns.iter().any(|c| *c >= list.cols()) {
            return Err("Value does not fall within the expected range.".into());
        }
        let header = match words[2] {
            "0" => book.has_header_row(S, list, list.start.col),
            yes_or_no => yes_or_no == "1",
        };
        let found = book
            .remove_duplicates_edits(S, list, &columns, header)
            .map_err(|e| e.to_string())?;
        Ok(book.apply_batch(S, found.edits).unwrap())
    }

    #[test]
    fn the_rows_left_are_the_ones_excel_leaves() {
        let fixture = include_str!("../../tests/fixtures/remove-duplicates.txt");
        assert_eq!(check(fixture, run), 36);
    }

    fn book(column: &[&str]) -> Book {
        let mut book = Book::new();
        for (row, text) in (0u32..).zip(column) {
            for (col, text) in [(0, (*text).to_owned()), (1, (row + 1).to_string())] {
                book.set_input(S, CellRef::new(row, col), &text).unwrap();
            }
        }
        book
    }

    fn texts(book: &Book, cells: &str) -> Vec<String> {
        let cells = range(cells);
        (cells.start.row..=cells.end.row)
            .map(|row| {
                book.display(S, CellRef::new(row, cells.start.col))
                    .unwrap_or_default()
            })
            .collect()
    }

    /// As a table in Excel: it ends sooner, its total row moves up, and
    /// the cells under it and beside it stay.
    #[test]
    fn a_table_is_shortened_whichever_cells_were_selected() {
        let mut book = book(&["h", "a", "a", "b", "c"]);
        for (at, text) in [("A6", "Total"), ("A8", "below"), ("C5", "side")] {
            book.set_input(S, at.parse().unwrap(), text).unwrap();
        }
        let columns = ["h", "1"]
            .map(|name| crate::TableColumn {
                name: name.into(),
                ..Default::default()
            })
            .into();
        let mut table = Table::new(S, "T", range("A1:B6"), columns);
        table.totals_rows = 1;
        book.add_table(table).unwrap();
        let found = book
            .remove_duplicates_edits(S, range("A2:A4"), &[0], false)
            .unwrap();
        assert_eq!((found.removed, found.remain), (1, 3));
        let undo = book.apply_batch(S, found.edits).unwrap();
        let now = ["h", "a", "b", "c", "Total", "", "", "below"];
        assert_eq!(texts(&book, "A1:A8"), now);
        assert_eq!(texts(&book, "C5:C5"), ["side"]);
        assert_eq!(book.tables()[0].range, range("A1:B5"));
        let redo = book.undo_batch(undo);
        let before = ["h", "a", "a", "b", "c", "Total", "", "below"];
        assert_eq!(texts(&book, "A1:A8"), before);
        assert_eq!(book.tables()[0].range, range("A1:B6"));
        book.undo_batch(redo);
        assert_eq!(texts(&book, "A1:A8"), now);
    }

    /// Excel 365: a list filtered to `b` at rows 1 to 6 keeps rows 2 and 4
    /// hidden and shows those under the shorter filter.
    #[test]
    fn a_filter_ends_sooner_and_is_applied_again() {
        let mut book = book(&["h", "a", "b", "a", "c", "c"]);
        book.add_auto_filter(S, range("A1:B6"));
        let only_b = crate::ColumnFilter::values(vec!["b".into()], false);
        book.set_column_filter(S, 0, Some(only_b));
        let hidden = |book: &Book| -> Vec<u32> {
            (0..8)
                .filter(|row| book.is_row_hidden(S, *row))
                .map(|row| row + 1)
                .collect()
        };
        assert_eq!(hidden(&book), [2, 4, 5, 6]);
        let found = book
            .remove_duplicates_edits(S, range("A1:B6"), &[0], true)
            .unwrap();
        let undo = book.apply_batch(S, found.edits).unwrap();
        assert_eq!(texts(&book, "A1:A6"), ["h", "a", "b", "c", "", ""]);
        assert_eq!(book.auto_filter(S).unwrap().range, range("A1:B4"));
        assert_eq!(hidden(&book), [2, 4]);
        book.undo_batch(undo);
        assert_eq!(book.auto_filter(S).unwrap().range, range("A1:B6"));
        assert_eq!(hidden(&book), [2, 4, 5, 6]);
    }

    #[test]
    fn merged_cells_unlike_one_another_are_refused() {
        let mut book = book(&["a", "a", "b"]);
        book.merge(S, range("A2:A3")).unwrap();
        assert_eq!(
            book.remove_duplicates_edits(S, range("A1:B3"), &[0], false),
            Err(DuplicatesError::MergedCells)
        );
    }
}
