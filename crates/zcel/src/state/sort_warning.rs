//! What a sort and Remove Duplicates work on, and when Excel asks first
//! whether to take in the data beside the selection: its Sort Warning. All
//! of it was watched in Excel 365 by
//! `tools/oracle/windows/sort-warning.ps1`.
//!
//! Excel asks when the cells selected are more than one, in a single
//! column or a single row, and the block of data around the active cell
//! goes on beside them. Two columns of three are sorted by themselves
//! without a word, and so are the rows of a selection that takes in the
//! block's whole width. In a table there is nothing to ask: the whole table
//! is sorted.

use super::GridState;
use zcel_core::{CellRange, CellRef};

/// The cells a sort or Remove Duplicates works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortScope {
    /// The cells, the row of headings among them.
    pub range: CellRange,
    /// Whether the first row is headings.
    pub header: bool,
    /// The headings are over the cells selected and not among them.
    pub above: bool,
}

impl SortScope {
    fn new(range: CellRange, header: bool) -> Self {
        Self {
            range,
            header,
            above: false,
        }
    }

    /// The rows under the headings, when there are any.
    pub fn data(&self) -> Option<CellRange> {
        if !self.header {
            return Some(self.range);
        }
        let start = CellRef::new(self.range.start.row + 1, self.range.start.col);
        (self.range.rows() > 1).then(|| CellRange::new(start, self.range.end))
    }
}

/// Why cells of a table and cells beside it are not sorted together: the
/// table's rows would be torn apart. Excel has its commands grey there.
pub(super) const PARTLY_IN_A_TABLE: &str =
    "The selection is partly in a table. Select cells in the table only, or beside it only.";

impl GridState {
    /// Whether a sort or Remove Duplicates would leave out data beside the
    /// cells selected, which Excel asks about first.
    pub fn leaves_data_beside(&self) -> bool {
        if self.several_areas()
            || self.selection_is_cell()
            || self.book.table_at(self.sheet, self.active).is_some()
        {
            return false;
        }
        let selection = self.selection();
        if self.partly_in_a_table(selection) {
            return false;
        }
        let region = self.region_beside_tables();
        let column = selection.cols() == 1
            && (region.start.col < selection.start.col || region.end.col > selection.end.col);
        let row = selection.rows() == 1
            && (region.start.row < selection.start.row || region.end.row > selection.end.row);
        column || row
    }

    /// Whether `selection` has cells of a table and cells outside it.
    fn partly_in_a_table(&self, selection: CellRange) -> bool {
        self.book.tables_on(self.sheet).any(|t| {
            let shared = t.range.intersection(&selection);
            shared.is_some_and(|shared| shared != selection)
        })
    }

    /// The block of data around the active cell, which is in no table, up
    /// to the tables next to it: they are lists of their own.
    fn region_beside_tables(&self) -> CellRange {
        let (at, mut region) = (
            self.active,
            self.book.current_region(self.sheet, self.active),
        );
        for t in self.book.tables_on(self.sheet) {
            let t = t.range;
            if t.intersection(&region).is_none() || t.contains(at) {
                continue;
            }
            if t.start.col > at.col {
                region.end.col = t.start.col - 1;
            } else if t.end.col < at.col {
                region.start.col = t.end.col + 1;
            } else if t.start.row > at.row {
                region.end.row = t.start.row - 1;
            } else {
                region.start.row = t.end.row + 1;
            }
        }
        region
    }

    /// What a sort works on: the table, the filter or the block of data
    /// around the active cell for one cell selected, or with `expand`, as
    /// the Sort Warning offers; else the part of the selection in use.
    /// In a table it is the table whatever is selected of it.
    pub fn sort_scope(&self, expand: bool) -> Result<SortScope, &'static str> {
        let selection = self.selection();
        let whole = expand || self.selection_is_cell();
        if let Some(table) = self.book.table_at(self.sheet, self.active)
            && (whole || table.range.intersection(&selection) == Some(selection))
        {
            return Ok(SortScope::new(table.filter_range(), table.header_rows > 0));
        }
        if self.partly_in_a_table(selection) {
            return Err(PARTLY_IN_A_TABLE);
        }
        let filter = self
            .auto_filter()
            .filter(|f| f.range.contains(self.active))
            .map(|f| f.range);
        if whole {
            if let Some(range) = filter {
                return Ok(SortScope::new(range, true));
            }
            let region = self.region_beside_tables();
            if region.is_single() && !self.is_occupied(self.active) {
                return Err("Select a cell in the data to sort");
            }
            let col = self.heading_column(region);
            let header = self.book.has_header_row(self.sheet, region, col);
            return Ok(SortScope::new(region, header));
        }
        let range = self
            .used_part(selection)
            .ok_or("There is nothing to sort there")?;
        // Whether there are headings is seen in all of the block, and
        // headings just over the cells still name their columns.
        let region = filter.unwrap_or_else(|| self.region_beside_tables());
        let col = self.heading_column(region);
        let headed = filter.is_some() || self.book.has_header_row(self.sheet, region, col);
        if range.rows() == 1 {
            return Ok(SortScope::new(range, false));
        }
        if region.start.row == range.start.row {
            return Ok(SortScope::new(range, headed));
        }
        if headed && region.start.row + 1 == range.start.row {
            let start = CellRef::new(region.start.row, range.start.col);
            return Ok(SortScope {
                range: CellRange::new(start, range.end),
                header: true,
                above: true,
            });
        }
        let header =
            !region.contains(range.start) && self.book.has_header_row(self.sheet, range, col);
        Ok(SortScope::new(range, header))
    }

    /// The column a sort of `range` goes by: the active cell's, or the
    /// first when that is beside the data. An empty column of a table or a
    /// filter is not beside it: the rows stay as they are.
    pub fn sort_column(&self, range: CellRange) -> u32 {
        let in_list = self.book.filter_at(self.sheet, self.active).is_some()
            || self.book.table_at(self.sheet, self.active).is_some();
        if in_list && range.contains_col(self.active.col) {
            self.active.col
        } else {
            self.heading_column(range)
        }
    }

    /// The column of `range` to tell its headings by: the active cell's if
    /// there is anything in it.
    fn heading_column(&self, range: CellRange) -> u32 {
        let col = self.active.col;
        let column = CellRange::new(
            CellRef::new(range.start.row, col),
            CellRef::new(range.end.row, col),
        );
        if self.book.inputs_in(self.sheet, column).is_empty() {
            range.start.col
        } else {
            col
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::data::FilterKind;
    use super::super::tests::state;
    use super::*;
    use zcel_core::NumberFormat;

    /// The rows given, a letter to a cell and `.` for an empty one, from
    /// A1, with `select` selected from its first corner.
    fn list(rows: &[&str], select: &str) -> GridState {
        let mut s = state();
        for (row, text) in (0..).zip(rows) {
            for (col, c) in (0..).zip(text.chars()) {
                if c != '.' {
                    s.set_cell(CellRef::new(row, col), &c.to_string()).unwrap();
                }
            }
        }
        pick(&mut s, select);
        s
    }

    fn pick(s: &mut GridState, select: &str) {
        let (a, b) = select.split_once(':').unwrap_or((select, select));
        s.select(a.parse().unwrap(), false);
        s.select(b.parse().unwrap(), true);
    }

    const LIST: [&str; 6] = ["NSC", "d1v", "b2w", "e3x", "a4y", "c5z"];

    fn cells(s: &GridState) -> String {
        let row = |row| {
            (0..3)
                .map(|col| s.display(CellRef::new(row, col)).unwrap_or(".".into()))
                .collect::<String>()
        };
        (0..6).map(row).collect::<Vec<_>>().join(" ")
    }

    /// Each as Excel 365 did it.
    #[test]
    fn excel_asks_for_one_column_or_row_with_data_beside_it() {
        for (select, asks) in [
            ("A2:A6", true),
            ("A1:A6", true),
            ("B2:B6", true),
            ("C2:C6", true),
            ("A2:A4", true),
            ("B4:B5", true),
            ("A3:C3", true),
            ("A3:B3", true),
            ("A2:A9", true),
            ("D2:D6", true),
            ("A2:B6", false),
            ("A2:B4", false),
            ("B2:C6", false),
            ("A1:C6", false),
            ("A2:C4", false),
            ("A2:D6", false),
            ("A3", false),
            // From under the list.
            ("A9:A2", false),
        ] {
            assert_eq!(list(&LIST, select).leaves_data_beside(), asks, "{select}");
        }
        let one = ["N", "d", "b", "e", "a", "c"];
        assert!(!list(&one, "A3:A5").leaves_data_beside());
        assert!(!list(&["dba"], "A1:B1").leaves_data_beside());
        assert!(list(&["dba", "312"], "A1:B1").leaves_data_beside());
        assert!(!list(&["N.C", "d.v", "b.w"], "A2:A3").leaves_data_beside());
        // Whole columns and rows.
        for (select, asks) in [("A1:A1048576", true), ("A1:B1048576", false)] {
            assert_eq!(list(&LIST, select).leaves_data_beside(), asks, "{select}");
        }
    }

    #[test]
    fn a_column_is_sorted_with_its_rows_or_alone() {
        let mut s = list(&LIST, "A2:A4");
        let steps = s.undo_len();
        s.sort_by_active(false, true).unwrap();
        assert_eq!(s.undo_len(), steps + 1);
        assert_eq!(cells(&s), "NSC a4y b2w c5z d1v e3x");
        // What was selected still is, and it is one step.
        assert_eq!(s.selection().to_string(), "A2:A4");
        s.undo();
        assert_eq!(cells(&s), "NSC d1v b2w e3x a4y c5z");
        s.sort_by_active(false, false).unwrap();
        assert_eq!(cells(&s), "NSC b1v d2w e3x a4y c5z");
        // The heading stays where it is when it is selected too.
        for select in ["A1:A6", "A1:A1048576"] {
            let mut s = list(&LIST, select);
            s.sort_by_active(true, false).unwrap();
            assert_eq!(cells(&s), "NSC e1v d2w c3x b4y a5z", "{select}");
        }
        let mut s = list(&LIST, "A1:B6");
        s.sort_by_active(false, false).unwrap();
        assert_eq!(cells(&s), "NSC a4v b2w c5x d1y e3z");
        // From beside the list it is the first column that counts.
        let mut s = list(&LIST, "D2:D6");
        s.sort_by_active(false, true).unwrap();
        assert_eq!(cells(&s), "NSC a4y b2w c5z d1v e3x");
    }

    #[test]
    fn a_table_is_sorted_whole_and_a_filter_asks() {
        let mut s = list(&LIST, "A1:C6");
        s.insert_table(s.selection(), true).unwrap();
        for select in ["A2:A6", "A1:A6", "A2:A4", "A2:B6"] {
            pick(&mut s, select);
            assert!(!s.leaves_data_beside(), "{select}");
            s.sort_by_active(false, false).unwrap();
            assert_eq!(cells(&s), "NSC a4y b2w c5z d1v e3x", "{select}");
            s.undo();
        }
        let mut s = list(&LIST, "A1");
        s.toggle_filter().unwrap();
        pick(&mut s, "A2:A4");
        assert!(s.leaves_data_beside());
        s.sort_by_active(false, true).unwrap();
        assert_eq!(cells(&s), "NSC a4y b2w c5z d1v e3x");
        s.undo();
        s.sort_by_active(false, false).unwrap();
        assert_eq!(cells(&s), "NSC b1v d2w e3x a4y c5z");
    }

    /// Excel has its sort commands grey for them.
    #[test]
    fn a_selection_across_a_tables_edge_does_not_tear_its_rows() {
        let beside = |select: &str| {
            let mut s = list(&LIST, "B1:C6");
            s.insert_table(s.selection(), true).unwrap();
            pick(&mut s, select);
            s
        };
        for select in ["A2:B6", "B6:A2", "A1:C6", "C6:A1", "A2:B2"] {
            let mut s = beside(select);
            assert!(!s.leaves_data_beside(), "{select}");
            assert_eq!(s.sort_by_active(false, false), Err(PARTLY_IN_A_TABLE));
            assert_eq!(s.duplicates_list(false).err(), Some(PARTLY_IN_A_TABLE));
            assert_eq!(cells(&s), "NSC d1v b2w e3x a4y c5z", "{select}");
        }
        // The table is not data the column beside it goes with.
        for select in ["A2:A6", "A3", "A1:A6"] {
            let mut s = list(&["NSC", "4dv", "2bw", "5ex", "1ay", "3cz"], "B1:C6");
            s.insert_table(s.selection(), true).unwrap();
            pick(&mut s, select);
            assert!(!s.leaves_data_beside(), "{select}");
            s.sort_by_active(false, false).unwrap();
            assert_eq!(cells(&s), "NSC 1dv 2bw 3ex 4ay 5cz", "{select}");
        }
        // Above and below it.
        let mut s = list(&["b1.", "a2.", "NSC", "d1v", "c2w", "e3x"], "A3:C5");
        s.insert_table(s.selection(), true).unwrap();
        pick(&mut s, "A1");
        s.sort_by_active(false, false).unwrap();
        assert_eq!(cells(&s), "a2. b1. NSC d1v c2w e3x");
        pick(&mut s, "A6");
        s.sort_by_active(false, false).unwrap();
        assert_eq!(cells(&s), "a2. b1. NSC d1v c2w e3x");
    }

    #[test]
    fn a_sort_by_an_empty_column_of_a_table_leaves_its_rows() {
        let hollow = ["NSC", "d.v", "b.w", "e.x", "a.y", "c.z"];
        let mut s = list(&hollow, "A1:C6");
        s.insert_table(s.selection(), true).unwrap();
        pick(&mut s, "B3");
        s.sort_by_active(false, false).unwrap();
        assert_eq!(cells(&s), hollow.join(" "));
    }

    /// The Order box of Excel's Sort dialog, for the cells under a heading.
    #[test]
    fn the_orders_are_named_by_what_most_cells_are() {
        for (cells, kind) in [
            (["d9", "d5", "d7", "d4"], FilterKind::Date),
            (["d5", "d7", "d4", "y"], FilterKind::Date),
            (["d5", "d7", "4", "3"], FilterKind::Number),
            (["3", "4", "1", "2"], FilterKind::Number),
            (["c", "b", "a", "d1"], FilterKind::Text),
            (["", "d7", "d4", "d5"], FilterKind::Date),
            (["t0.5", "t0.25", "t0.1", "t0.2"], FilterKind::Number),
        ] {
            let mut s = state();
            s.set_cell(CellRef::new(0, 0), "N").unwrap();
            for (row, cell) in (1..).zip(cells) {
                let at = CellRef::new(row, 0);
                let format = match cell.chars().next() {
                    Some('d') if cell.len() > 1 => Some("yyyy-mm-dd"),
                    Some('t') => Some("h:mm"),
                    _ => None,
                };
                s.set_cell(at, cell.trim_start_matches(['d', 't'])).unwrap();
                if let Some(format) = format {
                    s.select(at, false);
                    s.set_number_format(NumberFormat::new(format));
                }
            }
            let range = CellRange::new(CellRef::new(0, 0), CellRef::new(4, 0));
            assert_eq!(s.sort_column_kind(range, 0, true, false), kind, "{cells:?}");
        }
    }

    #[test]
    fn headings_over_the_selection_name_its_columns() {
        let scope = |select: &str, expand| {
            let s = list(&LIST, select).sort_scope(expand).unwrap();
            (s.range.to_string(), s.header, s.above)
        };
        assert_eq!(scope("A2:A4", false), ("A1:A4".into(), true, true));
        assert_eq!(scope("A1:A6", false), ("A1:A6".into(), true, false));
        assert_eq!(scope("B4:B5", false), ("B4:B5".into(), false, false));
        assert_eq!(scope("A3:C3", false), ("A3:C3".into(), false, false));
        assert_eq!(scope("B4:B5", true), ("A1:C6".into(), true, false));
    }
}
