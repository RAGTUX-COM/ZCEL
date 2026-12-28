//! The Data tab's tools over the grid: each works its edits out in
//! `zcel_core` and makes them here as one undoable step.

use zcel_core::{
    BatchUndo, CellRange, CellRef, CellValue, SheetEdit, Subtotal, SubtotalError, TextToColumns,
};

use super::protection::DATA_TOOL;
use super::sort_warning::{PARTLY_IN_A_TABLE, SortScope};
use super::{Change, GridState};

/// What Excel says where a tool needs a list and the selection has none.
const NO_LIST: &str = "This can't be applied to the selected range. Select a single cell in a \
                       range and try again.";

/// Subtotal in a table, where the ribbon greys it as Excel's does.
const IN_TABLE: &str = "Subtotals can't be added to a table. Convert it to a range first.";

impl GridState {
    /// The list a data tool works on: the cells selected, or around a
    /// single one the block of filled cells it is in.
    pub(super) fn tool_list(&self) -> CellRange {
        let selection = self.selection();
        let region = self.book.current_region(self.sheet, self.active);
        if selection.is_single() {
            return region;
        }
        // Whole columns or rows mean their filled part.
        self.book
            .used_range(self.sheet)
            .and_then(|used| used.intersection(&selection))
            .unwrap_or(selection)
    }

    /// The list Subtotal would work on, and whether its first row reads
    /// as headings: text in every column, as Excel wants before it goes on
    /// without asking.
    pub fn subtotal_list(&self) -> Result<(CellRange, bool), &'static str> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        if self.active_table().is_some() {
            return Err(IN_TABLE);
        }
        let list = self.tool_list();
        if list.rows() < 2 {
            return Err(NO_LIST);
        }
        let first = CellRange::new(list.start, CellRef::new(list.start.row, list.end.col));
        let headed = (first.start.col..=first.end.col).all(|col| {
            let at = CellRef::new(first.start.row, col);
            self.display(at).is_some_and(|text| !text.trim().is_empty())
                && matches!(self.book.get(self.sheet, at), Some(CellValue::Text(_)))
        });
        Ok((list, headed))
    }

    /// What the column `col` of a list is called in a tool's dialog: its
    /// heading, or where that is empty (or is data) "Column B".
    pub fn tool_column(&self, list: CellRange, col: u32, headed: bool) -> String {
        headed
            .then(|| self.display(CellRef::new(list.start.row, col)))
            .flatten()
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| format!("Column {}", zcel_core::column_name(col)))
    }

    /// Whether the first row under `list`'s headings has a number in its
    /// last column: Subtotal then starts on Sum, and on Count otherwise.
    pub fn list_ends_in_numbers(&self, list: CellRange) -> bool {
        let at = CellRef::new(list.start.row + 1, list.end.col);
        matches!(self.book.get(self.sheet, at), Some(CellValue::Number(_)))
    }

    /// Data > Subtotal over `list`.
    pub fn subtotal(&mut self, list: CellRange, options: &Subtotal) -> Result<(), String> {
        let edits = self
            .book
            .subtotal_edits(self.sheet, list, options)
            .map_err(|e: SubtotalError| e.to_string())?;
        self.run_batch(edits)
    }

    /// Remove All of the Subtotal dialog.
    pub fn remove_subtotals(&mut self, list: CellRange) -> Result<(), String> {
        let edits = self.book.remove_subtotal_edits(self.sheet, list);
        self.run_batch(edits)
    }

    /// The list Remove Duplicates would work on (a table without its total
    /// row, whichever of its cells are selected), as
    /// [`GridState::sort_scope`] finds it, with its headings.
    pub fn duplicates_list(&self, expand: bool) -> Result<SortScope, &'static str> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        match self.sort_scope(expand) {
            Ok(s) if !self.book.inputs_in(self.sheet, s.range).is_empty() => Ok(s),
            Err(PARTLY_IN_A_TABLE) => Err(PARTLY_IN_A_TABLE),
            _ => Err(NO_LIST),
        }
    }

    /// Data > Remove Duplicates over `list`: how many rows went, and how
    /// many remain.
    pub fn remove_duplicates(
        &mut self,
        list: CellRange,
        columns: &[u32],
        headed: bool,
    ) -> Result<(u32, u32), String> {
        let found = self
            .book
            .remove_duplicates_edits(self.sheet, list, columns, headed)
            .map_err(|e| e.to_string())?;
        self.run_batch(found.edits)?;
        Ok((found.removed, found.remain))
    }

    /// The column of cells Text to Columns would split.
    pub fn text_to_columns_source(&self) -> Result<CellRange, String> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS.to_owned());
        }
        self.book
            .text_to_columns_source(self.sheet, self.selection())
            .map_err(|e| e.to_string())
    }

    /// The texts of the first `count` cells of `source`, as they are split.
    pub fn splitting_texts(&self, source: CellRange, count: u32) -> Vec<String> {
        (source.start.row..=source.end.row)
            .take(count as usize)
            .map(|row| {
                self.book
                    .splitting_text(self.sheet, CellRef::new(row, source.start.col))
            })
            .collect()
    }

    /// Whether splitting `source` would write over cells with something
    /// in them, other than those it splits.
    pub fn text_to_columns_replaces(
        &self,
        source: CellRange,
        options: &TextToColumns,
    ) -> Result<bool, String> {
        let (written, _) = self
            .book
            .text_to_columns_edits(self.sheet, source, options)
            .map_err(|e| e.to_string())?;
        Ok(self.values_in(written).any(|(at, _)| !source.contains(at)))
    }

    /// Data > Text to Columns over `source`.
    pub fn text_to_columns(
        &mut self,
        source: CellRange,
        options: &TextToColumns,
    ) -> Result<(), String> {
        let (_, edits) = self
            .book
            .text_to_columns_edits(self.sheet, source, options)
            .map_err(|e| e.to_string())?;
        self.run_batch(edits)
    }

    /// Makes `edits` on the current sheet as one step, or none of them.
    pub(super) fn run_batch(&mut self, edits: Vec<SheetEdit>) -> Result<(), String> {
        if edits.is_empty() || !self.commit() {
            return Ok(());
        }
        // Refused before it is made, so the caller's dialog can say why.
        if self.sheet_protection().is_some() {
            return Err(DATA_TOOL.to_owned());
        }
        let view = self.view();
        let frozen = self.frozen();
        let undo = self
            .book
            .apply_batch(self.sheet, edits)
            .map_err(|e| e.to_string())?;
        self.revision += 1;
        self.follow_split(frozen);
        self.active = self.merge_anchor(self.active);
        self.clip = None;
        self.push_change(Change {
            batch: Some(undo),
            ..Change::at(view)
        });
        Ok(())
    }

    pub(super) fn revert_batch(&mut self, undo: BatchUndo) -> BatchUndo {
        self.book.undo_batch(undo)
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Axis, Book, SubtotalFunction};

    use super::*;

    fn state() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, input) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("A2", "East"),
            ("B2", "1"),
            ("A3", "East"),
            ("B3", "2"),
            ("A4", "West"),
            ("B4", "4"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
        GridState::new(book)
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    const SUM: Subtotal = Subtotal {
        group_by: 0,
        function: SubtotalFunction::Sum,
        totals: Vec::new(),
        replace: true,
        page_breaks: false,
        below: true,
    };

    #[test]
    fn subtotals_are_one_step_to_undo_and_redo() {
        let mut s = state();
        s.select(at("B3"), false);
        let (list, headed) = s.subtotal_list().unwrap();
        assert_eq!((list.to_string().as_str(), headed), ("A1:B4", true));
        assert!(s.list_ends_in_numbers(list));
        let options = Subtotal {
            totals: vec![1],
            ..SUM
        };
        s.subtotal(list, &options).unwrap();
        assert_eq!(s.display(at("A7")).as_deref(), Some("Grand Total"));
        assert_eq!(s.display(at("B7")).as_deref(), Some("7"));
        assert_eq!(s.active(), at("B3"), "the selection stays");
        s.undo();
        assert_eq!(s.display(at("A4")).as_deref(), Some("West"));
        assert_eq!(s.book.outline_depth(s.sheet(), Axis::Rows), 0);
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(s.display(at("B4")).as_deref(), Some("3"));
        let (list, _) = s.subtotal_list().unwrap();
        s.remove_subtotals(list).unwrap();
        assert_eq!(s.display(at("A4")).as_deref(), Some("West"));
        assert_eq!(s.display(at("A5")), None);
    }

    #[test]
    fn removed_duplicates_come_back_with_one_undo() {
        let mut s = state();
        s.select(at("A2"), false);
        let scope = s.duplicates_list(false).unwrap();
        let (list, headed) = (scope.range, scope.header);
        assert_eq!((list.to_string().as_str(), headed), ("A1:B4", true));
        assert_eq!(s.remove_duplicates(list, &[0], headed), Ok((1, 2)));
        assert_eq!(s.display(at("B3")).as_deref(), Some("4"));
        assert_eq!(s.display(at("A4")), None);
        assert_eq!(s.remove_duplicates(list, &[0], headed), Ok((0, 3)));
        s.undo();
        assert_eq!(s.display(at("B4")).as_deref(), Some("4"));
        assert!(!s.can_undo(), "finding none is no step");
    }

    #[test]
    fn a_protected_sheet_keeps_its_rows() {
        let mut s = state();
        let scope = s.duplicates_list(false).unwrap();
        let (list, headed) = (scope.range, scope.header);
        s.protect_sheet(Default::default(), "");
        assert!(s.remove_duplicates(list, &[0], headed).is_err());
        assert_eq!(s.display(at("A3")).as_deref(), Some("East"));
        assert_eq!(s.display(at("B4")).as_deref(), Some("4"));
    }

    #[test]
    fn a_list_needs_rows_and_text_for_headings() {
        let mut s = state();
        s.select(at("H20"), false);
        assert!(s.subtotal_list().is_err());
        s.select(at("A2"), false);
        s.select(at("B4"), true);
        let (list, headed) = s.subtotal_list().unwrap();
        assert_eq!((list.to_string().as_str(), headed), ("A2:B4", false));
        assert_eq!(s.tool_column(list, 1, headed), "Column B");
    }
}
