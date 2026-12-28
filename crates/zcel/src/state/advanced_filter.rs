//! Data > Sort & Filter on the current sheet beyond the filter buttons:
//! Advanced (`zcel_core`'s `advanced_filter.rs` works it out), and Clear
//! and Reapply, each as one undoable step.

use zcel_core::{
    AdvancedFilterEdits, AdvancedFilterOptions, CRITERIA_NAME, CellRange, EXTRACT_NAME,
    FilterScope, SheetId,
};

use super::GridState;
use super::data::DataStep;

/// What Excel says of text that is no reference.
pub const BAD_REFERENCE: &str = "Reference isn't valid.";

impl GridState {
    /// The cells `text` stands for, a reference or a name of some, or
    /// what is wrong with it.
    pub fn cells_named(&self, text: &str) -> Result<(SheetId, CellRange), String> {
        let text = text.trim();
        self.reference_target(text.strip_prefix('=').unwrap_or(text))
            .1
            .ok_or_else(|| BAD_REFERENCE.to_owned())
    }

    /// The cells `text` names, when they are of the sheet shown.
    pub fn range_here(&self, text: &str) -> Option<CellRange> {
        let (sheet, range) = self.cells_named(text).ok()?;
        (sheet == self.sheet).then_some(range)
    }

    /// What the Advanced Filter dialog starts with: the list the selection
    /// is in, or else the one filtered last, the sheet's criteria and
    /// where it last copied to.
    pub fn advanced_filter_ranges(&self) -> Result<[Option<CellRange>; 3], &'static str> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        let list = Some(self.tool_list())
            .filter(|list| list.rows() > 1 && !self.book.inputs_in(self.sheet, *list).is_empty())
            .or_else(|| self.book.advanced_filter(self.sheet).map(|f| f.range));
        let named = |name| {
            // The sheet's own name, on the sheet still.
            self.book.name_formula(name, Some(self.sheet))?;
            let (sheet, range) = self.book.name_target(self.sheet, name)?;
            (sheet == self.sheet).then_some(range)
        };
        Ok([list, named(CRITERIA_NAME), named(EXTRACT_NAME)])
    }

    /// What an advanced filter would do on the current sheet.
    pub fn plan_advanced_filter(
        &self,
        options: &AdvancedFilterOptions,
    ) -> Result<AdvancedFilterEdits, String> {
        self.book
            .advanced_filter_edits(self.sheet, options)
            .map_err(|e| e.to_string())
    }

    /// Runs an advanced filter as planned.
    pub fn run_advanced_filter(&mut self, plan: AdvancedFilterEdits) -> Result<(), String> {
        self.run_batch(plan.edits)?;
        // The top of the view stays on a row that shows.
        self.origin = self.clamp_origin(self.origin);
        Ok(())
    }

    /// The filter Clear and Reapply act on: that of the table the active
    /// cell is in, or the sheet's. Only one that filters by something.
    fn filter_to_apply(&self) -> Option<FilterScope> {
        let scope = match self.book.table_at(self.sheet, self.active) {
            Some(table) => FilterScope::Table(table.name.clone()),
            None => FilterScope::Sheet,
        };
        self.filter_in(&scope)
            .is_some_and(|f| !f.columns.is_empty())
            .then_some(scope)
    }

    /// Whether Reapply has a filter to run.
    pub fn can_reapply_filter(&self) -> bool {
        self.filter_to_apply().is_some()
    }

    /// Whether Clear has rows to show.
    pub fn can_clear_filter(&self) -> bool {
        self.can_reapply_filter()
            || self
                .book
                .advanced_filter(self.sheet)
                .is_some_and(|f| f.active)
    }

    /// Clear: the filter's criteria go and its rows show; its buttons
    /// stay.
    pub fn clear_filter(&mut self) {
        if !self.commit() {
            return;
        }
        let (sheet, view) = (self.sheet, self.view());
        let Some(scope) = self.filter_to_apply() else {
            let before = self.book.filter_snapshot(sheet);
            if self.book.clear_advanced_filter(sheet).is_some() {
                self.record(DataStep::Filter(sheet, before), view);
            }
            return;
        };
        let step = self.filter_step(&scope);
        if let Some(mut filter) = self.filter_in(&scope).cloned() {
            filter.columns.clear();
            filter.sort_state = None;
            self.book.set_filter_in(sheet, &scope, Some(filter));
            self.book.filter_rows_in(sheet, &scope);
        }
        self.record(step, view);
    }

    /// Reapply: the filter runs again over the cells as they are now.
    pub fn reapply_filter(&mut self) {
        if !self.commit() {
            return;
        }
        let Some(scope) = self.filter_to_apply() else {
            return;
        };
        let (sheet, view) = (self.sheet, self.view());
        let step = self.filter_step(&scope);
        self.book.filter_rows_in(sheet, &scope);
        self.record(step, view);
    }

    /// What undoes a change to the filter `scope` names.
    pub(super) fn filter_step(&self, scope: &FilterScope) -> DataStep {
        match scope {
            FilterScope::Sheet => {
                DataStep::Filter(self.sheet, self.book.filter_snapshot(self.sheet))
            }
            FilterScope::Table(_) => DataStep::Tables(Box::new(self.tables_undo())),
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, ColumnFilter};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let cells = [
            ("A1", "Fruit"),
            ("A2", "apple"),
            ("A3", "pear"),
            ("A4", "apple"),
            ("C1", "Fruit"),
            ("C2", "pear"),
        ];
        for (cell, input) in cells {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        GridState::new(book)
    }

    fn hidden(s: &GridState) -> Vec<u32> {
        s.book.hidden_rows(s.sheet()).map(|r| r + 1).collect()
    }

    #[test]
    fn an_advanced_filter_is_one_step_and_clears() {
        let mut s = state();
        let options = AdvancedFilterOptions {
            list: s.cells_named("A1:A4").unwrap(),
            criteria: Some(s.cells_named("C1:C2").unwrap()),
            copy_to: None,
            unique: false,
        };
        assert!(!s.can_clear_filter());
        let plan = s.plan_advanced_filter(&options).unwrap();
        assert_eq!(plan.found, (1, 3));
        s.run_advanced_filter(plan).unwrap();
        assert_eq!(hidden(&s), [2, 4]);
        assert!(s.can_clear_filter() && !s.can_reapply_filter());
        // The dialog finds the criteria again.
        let ranges = s.advanced_filter_ranges().unwrap();
        let ranges = ranges.map(|r| r.map(|r| r.to_string()));
        assert_eq!(ranges, [Some("A1:A4".into()), Some("C1:C2".into()), None]);
        s.clear_filter();
        assert_eq!(hidden(&s), [0u32; 0]);
        assert!(!s.can_clear_filter());
        s.undo();
        assert_eq!(hidden(&s), [2, 4]);
        assert!(s.can_clear_filter());
        // Filter buttons take its place, and all rows show.
        s.toggle_filter().unwrap();
        assert_eq!(hidden(&s), [0u32; 0]);
        s.undo();
        s.undo();
        assert_eq!(hidden(&s), [0u32; 0]);
        assert!(!s.can_undo());
        assert_eq!(s.book.names().len(), 0);
        s.redo();
        assert_eq!(hidden(&s), [2, 4]);
    }

    #[test]
    fn a_filter_is_run_again_and_cleared() {
        let mut s = state();
        s.toggle_filter().unwrap();
        assert!(!s.can_reapply_filter(), "buttons alone filter nothing");
        let pears = ColumnFilter::values(vec!["pear".into()], false);
        s.set_column_filter(0, Some(pears));
        assert_eq!(hidden(&s), [2, 4]);
        s.set_cell(at("A2"), "pear").unwrap();
        assert_eq!(hidden(&s), [2, 4]);
        s.reapply_filter();
        assert_eq!(hidden(&s), [4]);
        s.undo();
        assert_eq!(hidden(&s), [2, 4]);
        s.clear_filter();
        assert_eq!(hidden(&s), [0u32; 0]);
        assert!(s.auto_filter().is_some() && !s.can_clear_filter());
        s.undo();
        assert_eq!(hidden(&s), [2, 4]);
    }

    #[test]
    fn a_table_is_cleared_from_inside_it() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("A4"), true);
        s.insert_table(s.selection(), true).unwrap();
        let scope = s.filter_at(at("A1")).unwrap().0;
        let pears = ColumnFilter::values(vec!["pear".into()], false);
        s.set_column_filter_in(&scope, 0, Some(pears));
        s.select(at("F20"), false);
        assert!(!s.can_clear_filter());
        s.select(at("A3"), false);
        s.clear_filter();
        assert_eq!(hidden(&s), [0u32; 0]);
        s.undo();
        assert_eq!(hidden(&s), [2, 4]);
    }
}
