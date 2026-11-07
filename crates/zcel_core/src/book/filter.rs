//! Hidden rows and AutoFilter: a header row whose columns can each limit
//! the rows below it to chosen values.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::sort::SortValue;
use super::{Book, Grid};
use crate::{Axis, CellRange, CellRef, LineEdit, MAX_ROWS, SheetId};

/// Which values a filtered column shows, matched against what cells
/// display, ignoring case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnFilter {
    pub values: Vec<String>,
    /// Whether empty cells show.
    pub blanks: bool,
}

impl ColumnFilter {
    fn matcher(&self) -> impl Fn(Option<&str>) -> bool + '_ {
        let values: HashSet<String> = self.values.iter().map(|v| v.to_lowercase()).collect();
        move |shown| match shown {
            None | Some("") => self.blanks,
            Some(text) => values.contains(&text.to_lowercase()),
        }
    }

    /// Whether a cell showing `shown` (`None`: empty) passes.
    pub fn matches(&self, shown: Option<&str>) -> bool {
        self.matcher()(shown)
    }
}

/// A filter over a block of data. Its first row holds the headings; rows
/// below that fail any column's filter are hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoFilter {
    /// Headings and data.
    pub range: CellRange,
    /// Filters by sheet column; columns without one show every row.
    pub columns: BTreeMap<u32, ColumnFilter>,
}

impl AutoFilter {
    pub fn new(range: CellRange) -> Self {
        Self {
            range,
            columns: BTreeMap::new(),
        }
    }

    pub fn header_row(&self) -> u32 {
        self.range.start.row
    }

    /// The rows below the headings, or `None` if there are none.
    pub fn data(&self) -> Option<CellRange> {
        let r = self.range;
        (r.end.row > r.start.row)
            .then(|| CellRange::new(CellRef::new(r.start.row + 1, r.start.col), r.end))
    }
}

/// A sheet's filter and hidden rows, to undo changing them.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterSnapshot {
    filter: Option<AutoFilter>,
    hidden_rows: BTreeSet<u32>,
}

impl Book {
    // ---- Hidden rows -----------------------------------------------------

    pub fn is_row_hidden(&self, sheet: SheetId, row: u32) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.hidden_rows.contains(&row))
    }

    /// Hides or shows a row, as files record them; filters hide rows too.
    pub fn set_row_hidden(&mut self, sheet: SheetId, row: u32, hidden: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            if hidden {
                grid.hidden_rows.insert(row);
            } else {
                grid.hidden_rows.remove(&row);
            }
        }
    }

    /// Every hidden row, in order.
    pub fn hidden_rows(&self, sheet: SheetId) -> impl Iterator<Item = u32> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.hidden_rows.iter().copied())
    }

    /// How many rows of `rows` are hidden.
    pub fn hidden_rows_in(&self, sheet: SheetId, rows: std::ops::Range<u32>) -> u32 {
        self.grid(sheet).map_or(0, |g| {
            // At most MAX_ROWS of them, which fits in a u32.
            g.hidden_rows.range(rows).count() as u32
        })
    }

    /// The row `count` visible rows down (or up, for a negative count) from
    /// `row`, stopping at the last visible row in that direction. From a
    /// hidden row, a count of zero finds the next visible row down, or else
    /// the one above.
    pub fn step_visible_rows(&self, sheet: SheetId, row: u32, count: i64) -> u32 {
        let hidden = |r: u32| self.is_row_hidden(sheet, r);
        let next = |r: u32, down: bool| -> Option<u32> {
            let mut r = r;
            loop {
                r = if down {
                    Some(r + 1).filter(|r| *r < MAX_ROWS)?
                } else {
                    r.checked_sub(1)?
                };
                if !hidden(r) {
                    return Some(r);
                }
            }
        };
        let mut at = row;
        if hidden(at) {
            match next(at, true).or_else(|| next(at, false)) {
                Some(r) => at = r,
                None => return row,
            }
        }
        // Skipping a long hidden run row by row is still quick, but a
        // count of millions should not walk visible rows one at a time
        // when there are no hidden rows in the way.
        let down = count > 0;
        let mut left = count.unsigned_abs();
        while left > 0 {
            let plain = if down {
                let end = self
                    .grid(sheet)
                    .and_then(|g| g.hidden_rows.range(at + 1..).next().copied());
                u64::from(end.unwrap_or(MAX_ROWS) - at - 1)
            } else {
                let start = self
                    .grid(sheet)
                    .and_then(|g| g.hidden_rows.range(..at).next_back().copied());
                u64::from(at - start.map_or(0, |s| s + 1))
            };
            if plain > 0 {
                // `plain` is a row distance, so it fits in a u32.
                let step = plain.min(left) as u32;
                at = if down { at + step } else { at - step };
                left -= u64::from(step);
                continue;
            }
            match next(at, down) {
                Some(r) => {
                    at = r;
                    left -= 1;
                }
                None => break,
            }
        }
        at
    }

    // ---- AutoFilter ------------------------------------------------------

    pub fn auto_filter(&self, sheet: SheetId) -> Option<&AutoFilter> {
        self.grid(sheet)?.filter.as_ref()
    }

    /// Stores a filter as files record it, without hiding or showing rows.
    pub fn set_auto_filter(&mut self, sheet: SheetId, filter: Option<AutoFilter>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.filter = filter;
        }
    }

    /// Puts a filter's headings on `range` and shows every row.
    pub fn add_auto_filter(&mut self, sheet: SheetId, range: CellRange) {
        self.remove_auto_filter(sheet);
        self.set_auto_filter(sheet, Some(AutoFilter::new(range)));
    }

    /// Removes the sheet's filter, showing the rows it hid.
    pub fn remove_auto_filter(&mut self, sheet: SheetId) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        if let Some(data) = grid.filter.take().and_then(|f| f.data()) {
            let rows: Vec<u32> = grid
                .hidden_rows
                .range(data.start.row..=data.end.row)
                .copied()
                .collect();
            for row in rows {
                grid.hidden_rows.remove(&row);
            }
        }
    }

    /// Sets (or with `None`, clears) the filter of one column of the
    /// sheet's AutoFilter, then hides the rows that fail it.
    pub fn set_column_filter(&mut self, sheet: SheetId, col: u32, filter: Option<ColumnFilter>) {
        let Some(auto) = self.grid_mut(sheet).and_then(|g| g.filter.as_mut()) else {
            return;
        };
        if !auto.range.contains_col(col) {
            return;
        }
        match filter {
            Some(f) => auto.columns.insert(col, f),
            None => auto.columns.remove(&col),
        };
        self.filter_rows(sheet);
    }

    /// Hides the rows the sheet's filter rejects and shows the others,
    /// first growing the filter over data added just below it.
    pub fn filter_rows(&mut self, sheet: SheetId) {
        let Some(grid) = self.grid(sheet) else {
            return;
        };
        let Some(filter) = &grid.filter else {
            return;
        };
        let mut filter = filter.clone();
        filter.range.end.row = data_end(grid, filter.range);
        let Some(data) = filter.data() else {
            self.set_auto_filter(sheet, Some(filter));
            return;
        };
        let hidden: Vec<(u32, bool)> = {
            let matchers: Vec<(u32, _)> = filter
                .columns
                .iter()
                .map(|(col, f)| (*col, f.matcher()))
                .collect();
            (data.start.row..=data.end.row)
                .map(|row| {
                    let shows = matchers.iter().all(|(col, matches)| {
                        matches(self.display(sheet, CellRef::new(row, *col)).as_deref())
                    });
                    (row, !shows)
                })
                .collect()
        };
        for (row, hide) in hidden {
            self.set_row_hidden(sheet, row, hide);
        }
        self.set_auto_filter(sheet, Some(filter));
    }

    /// The distinct values shown in column `col` below the filter's
    /// headings, in sort order (ignoring case), and whether any of those
    /// cells are empty.
    pub fn filter_values(&self, sheet: SheetId, col: u32) -> (Vec<String>, bool) {
        let Some(grid) = self.grid(sheet) else {
            return (Vec::new(), false);
        };
        let Some(filter) = &grid.filter else {
            return (Vec::new(), false);
        };
        let mut range = filter.range;
        range.end.row = data_end(grid, range);
        let first = range.start.row + 1;
        if first > range.end.row {
            return (Vec::new(), false);
        }
        let mut blanks = false;
        let mut seen: HashMap<String, (SortValue, String)> = HashMap::new();
        for row in first..=range.end.row {
            let at = CellRef::new(row, col);
            match (self.get(sheet, at), self.display(sheet, at)) {
                (Some(value), Some(shown)) if !shown.is_empty() => {
                    seen.entry(shown.to_lowercase())
                        .or_insert_with(|| (SortValue::of(value), shown));
                }
                _ => blanks = true,
            }
        }
        let mut values: Vec<(SortValue, String)> = seen.into_values().collect();
        values.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        (values.into_iter().map(|(_, s)| s).collect(), blanks)
    }

    /// The sheet's filter and hidden rows, to put back with
    /// [`Book::restore_filter`].
    pub fn filter_snapshot(&self, sheet: SheetId) -> FilterSnapshot {
        let grid = self.grid(sheet);
        FilterSnapshot {
            filter: grid.and_then(|g| g.filter.clone()),
            hidden_rows: grid.map(|g| g.hidden_rows.clone()).unwrap_or_default(),
        }
    }

    pub fn restore_filter(&mut self, sheet: SheetId, snapshot: FilterSnapshot) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.filter = snapshot.filter;
            grid.hidden_rows = snapshot.hidden_rows;
        }
    }
}

/// The last row of a filter over `range`, grown over rows just below it
/// that hold something in its columns, as data typed under a list is.
fn data_end(grid: &Grid, range: CellRange) -> u32 {
    let mut end = range.end.row;
    let filled = |row: u32| {
        (range.start.col..=range.end.col)
            .any(|col| grid.cells.contains_key(&CellRef::new(row, col)))
    };
    while end + 1 < MAX_ROWS && filled(end + 1) {
        end += 1;
    }
    end
}

/// Moves hidden rows and the filter for rows or columns inserted or
/// deleted. A filter whose cells are all deleted goes, showing its rows.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    if edit.axis == Axis::Rows {
        grid.hidden_rows = std::mem::take(&mut grid.hidden_rows)
            .into_iter()
            .filter_map(|row| edit.map_line(row))
            .collect();
    }
    let Some(filter) = grid.filter.take() else {
        return;
    };
    match edit.map_range(filter.range) {
        Some(range) => {
            let columns = match edit.axis {
                Axis::Rows => filter.columns,
                Axis::Cols => filter
                    .columns
                    .into_iter()
                    .filter_map(|(col, f)| Some((edit.map_line(col)?, f)))
                    .collect(),
            };
            grid.filter = Some(AutoFilter { range, columns });
        }
        // Deleted rows took their hidden rows with them; deleted columns
        // leave the rows, which should show again.
        None if edit.axis == Axis::Cols => {
            if let Some(data) = filter.data() {
                let rows: Vec<u32> = grid
                    .hidden_rows
                    .range(data.start.row..=data.end.row)
                    .copied()
                    .collect();
                for row in rows {
                    grid.hidden_rows.remove(&row);
                }
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LineEdit, SortKey};

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    /// A list of fruit and amounts under headings in A1:B1.
    fn fruit() -> Book {
        let mut book = Book::new();
        for (cell, input) in [
            ("A1", "Fruit"),
            ("B1", "Qty"),
            ("A2", "Apple"),
            ("B2", "3"),
            ("A3", "pear"),
            ("B3", "5"),
            ("A4", "apple"),
            ("B4", "1"),
            ("B5", "2"),
            ("A6", "Fig"),
            ("B6", "4"),
        ] {
            book.set_input(S, at(cell), input).unwrap();
        }
        book.add_auto_filter(S, range("A1:B6"));
        book
    }

    fn hidden(book: &Book) -> Vec<u32> {
        book.hidden_rows(S).map(|r| r + 1).collect()
    }

    fn only(values: &[&str]) -> ColumnFilter {
        ColumnFilter {
            values: values.iter().map(|v| (*v).to_owned()).collect(),
            blanks: false,
        }
    }

    #[test]
    fn filters_hide_rows_that_fail_any_column() {
        let mut book = fruit();
        assert_eq!(
            book.filter_values(S, 0),
            (vec!["Apple".into(), "Fig".into(), "pear".into()], true)
        );
        book.set_column_filter(S, 0, Some(only(&["APPLE", "fig"])));
        assert_eq!(hidden(&book), [3, 5], "case is ignored; blanks fail");
        book.set_column_filter(S, 1, Some(only(&["1", "4"])));
        assert_eq!(hidden(&book), [2, 3, 5]);
        book.set_column_filter(S, 0, None);
        assert_eq!(hidden(&book), [2, 3, 5]);
    }

    #[test]
    fn blanks_and_displayed_values_match() {
        let mut book = fruit();
        book.set_input(S, at("B2"), "50%").unwrap();
        book.set_column_filter(
            S,
            0,
            Some(ColumnFilter {
                values: Vec::new(),
                blanks: true,
            }),
        );
        assert_eq!(hidden(&book), [2, 3, 4, 6]);
        book.set_column_filter(S, 0, None);
        book.set_column_filter(S, 1, Some(only(&["50%"])));
        assert_eq!(hidden(&book), [3, 4, 5, 6]);
    }

    #[test]
    fn removing_the_filter_shows_its_rows_and_undo_restores_it() {
        let mut book = fruit();
        book.set_row_hidden(S, 20, true);
        let before = book.filter_snapshot(S);
        book.set_column_filter(S, 0, Some(only(&["pear"])));
        assert_eq!(hidden(&book), [2, 4, 5, 6, 21]);
        let filtered = book.filter_snapshot(S);
        book.remove_auto_filter(S);
        assert_eq!(book.auto_filter(S), None);
        assert_eq!(hidden(&book), [21], "rows outside the filter stay hidden");
        book.restore_filter(S, filtered);
        assert_eq!(hidden(&book), [2, 4, 5, 6, 21]);
        book.restore_filter(S, before);
        assert_eq!(hidden(&book), [21]);
        assert!(book.auto_filter(S).unwrap().columns.is_empty());
    }

    #[test]
    fn filters_grow_over_data_typed_below() {
        let mut book = fruit();
        book.set_input(S, at("A7"), "pear").unwrap();
        book.set_column_filter(S, 0, Some(only(&["Fig"])));
        assert_eq!(hidden(&book), [2, 3, 4, 5, 7]);
        assert_eq!(book.auto_filter(S).unwrap().range, range("A1:B7"));
    }

    #[test]
    fn filters_and_hidden_rows_follow_inserted_and_deleted_lines() {
        let mut book = fruit();
        book.set_column_filter(S, 1, Some(only(&["5"])));
        assert_eq!(hidden(&book), [2, 4, 5, 6]);
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 2, 2))
            .unwrap();
        let filter = book.auto_filter(S).unwrap();
        assert_eq!(filter.range, range("A1:B8"));
        assert_eq!(hidden(&book), [2, 6, 7, 8], "new rows show");
        book.undo_lines(undo);
        assert_eq!(hidden(&book), [2, 4, 5, 6]);

        book.edit_lines(S, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        let filter = book.auto_filter(S).unwrap();
        assert_eq!(filter.range, range("B1:C6"));
        assert_eq!(filter.columns.keys().copied().collect::<Vec<_>>(), [2]);
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 2, 1))
            .unwrap();
        let filter = book.auto_filter(S).unwrap();
        assert_eq!(filter.range, range("B1:B6"));
        assert!(filter.columns.is_empty(), "its column went");
        // Deleting every filtered column removes the filter and its hiding.
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 1, 1))
            .unwrap();
        assert_eq!(book.auto_filter(S), None);
        assert_eq!(hidden(&book), Vec::<u32>::new());
    }

    #[test]
    fn deleting_filtered_rows_drops_them_from_the_hidden_set() {
        let mut book = fruit();
        book.set_column_filter(S, 1, Some(only(&["5"])));
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 1, 2))
            .unwrap();
        assert_eq!(book.auto_filter(S).unwrap().range, range("A1:B4"));
        assert_eq!(hidden(&book), [2, 3, 4]);
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 0, 4))
            .unwrap();
        assert_eq!(book.auto_filter(S), None);
        assert!(hidden(&book).is_empty());
    }

    #[test]
    fn sorting_a_filtered_list_moves_only_visible_rows() {
        let mut book = fruit();
        book.set_column_filter(S, 0, Some(only(&["apple", "fig"])));
        let data = book.auto_filter(S).unwrap().data().unwrap();
        book.sort(S, data, &[SortKey::descending(1)]).unwrap();
        let col = |c: &str| {
            (1..=6)
                .map(|r| book.display(S, at(&format!("{c}{r}"))).unwrap_or_default())
                .collect::<Vec<_>>()
        };
        assert_eq!(col("A"), ["Fruit", "Fig", "pear", "Apple", "", "apple"]);
        assert_eq!(col("B"), ["Qty", "4", "5", "3", "2", "1"]);
        assert_eq!(hidden(&book), [3, 5]);
    }

    #[test]
    fn stepping_skips_hidden_rows() {
        let mut book = Book::new();
        for row in [1, 2, 3, 7] {
            book.set_row_hidden(S, row, true);
        }
        assert_eq!(book.step_visible_rows(S, 0, 1), 4);
        assert_eq!(book.step_visible_rows(S, 4, -1), 0);
        assert_eq!(book.step_visible_rows(S, 4, 3), 8);
        assert_eq!(book.step_visible_rows(S, 8, -4), 0);
        assert_eq!(book.step_visible_rows(S, 0, -1), 0, "stops at the top");
        assert_eq!(book.step_visible_rows(S, 2, 0), 4, "off a hidden row");
        assert_eq!(
            book.step_visible_rows(S, 0, i64::from(MAX_ROWS)),
            MAX_ROWS - 1
        );
        assert_eq!(book.step_visible_rows(S, 10, 100), 110);
        assert_eq!(book.hidden_rows_in(S, 0..7), 3);
        book.set_row_hidden(S, MAX_ROWS - 1, true);
        assert_eq!(book.step_visible_rows(S, MAX_ROWS - 1, 0), MAX_ROWS - 2);
    }
}
