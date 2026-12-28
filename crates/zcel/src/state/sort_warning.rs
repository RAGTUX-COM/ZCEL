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
        let region = self.book.current_region(self.sheet, self.active);
        let column = selection.cols() == 1
            && (region.start.col < selection.start.col || region.end.col > selection.end.col);
        let row = selection.rows() == 1
            && (region.start.row < selection.start.row || region.end.row > selection.end.row);
        column || row
    }

    /// What a sort works on: the table, the filter or the block of data
    /// around the active cell for one cell selected, or with `expand`, as
    /// the Sort Warning offers; else the part of the selection in use.
    /// In a table it is the table whatever is selected of it.
    pub fn sort_scope(&self, expand: bool) -> Option<SortScope> {
        let selection = self.selection();
        let whole = expand || self.selection_is_cell();
        if let Some(table) = self.book.table_at(self.sheet, self.active)
            && (whole || table.range.intersection(&selection) == Some(selection))
        {
            return Some(SortScope::new(table.filter_range(), table.header_rows > 0));
        }
        let filter = self
            .auto_filter()
            .filter(|f| f.range.contains(self.active))
            .map(|f| f.range);
        if whole {
            if let Some(range) = filter {
                return Some(SortScope::new(range, true));
            }
            let region = self.data_region()?;
            let col = self.sort_column(region);
            let header = self.book.has_header_row(self.sheet, region, col);
            return Some(SortScope::new(region, header));
        }
        let range = self.used_part(selection)?;
        // Whether there are headings is seen in all of the block, and
        // headings just over the cells still name their columns.
        let region = filter.unwrap_or_else(|| self.book.current_region(self.sheet, self.active));
        let col = self.sort_column(region);
        let headed = filter.is_some() || self.book.has_header_row(self.sheet, region, col);
        if range.rows() == 1 {
            return Some(SortScope::new(range, false));
        }
        if region.start.row == range.start.row {
            return Some(SortScope::new(range, headed));
        }
        if headed && region.start.row + 1 == range.start.row {
            let start = CellRef::new(region.start.row, range.start.col);
            return Some(SortScope {
                range: CellRange::new(start, range.end),
                header: true,
                above: true,
            });
        }
        let header =
            !region.contains(range.start) && self.book.has_header_row(self.sheet, range, col);
        Some(SortScope::new(range, header))
    }

    /// The column a sort of `range` goes by: the active cell's, or the
    /// first when that is beside the data.
    pub fn sort_column(&self, range: CellRange) -> u32 {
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
    use super::super::tests::state;
    use super::*;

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
