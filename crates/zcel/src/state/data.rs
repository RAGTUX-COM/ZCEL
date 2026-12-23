//! Sorting and filtering the current sheet, each as one undoable step.

use zcel_core::{
    AutoFilter, CellRange, CellRef, CellValue, Color, ColumnFilter, FilterScope, FilterSnapshot,
    NumberFormat, SheetId, SortError, SortKey, SortUndo, column_name,
};

/// What a filtered column mostly holds, which decides the conditions its
/// menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Number,
    Text,
    Date,
}

use super::{Change, GridState};

/// Reversing a sort or a filter change.
#[derive(Debug, Clone)]
pub(super) enum DataStep {
    /// Put the rows back as they were before the sort.
    UndoSort(SortUndo),
    /// Sort again.
    RedoSort(SheetId, CellRange, Vec<SortKey>),
    /// Put back the sheet's filter and hidden rows.
    Filter(SheetId, FilterSnapshot),
    /// Put back the book's tables, and a sheet's filter and hidden rows.
    Tables(Box<super::tables::TablesUndo>),
}

impl GridState {
    /// The current sheet's AutoFilter, if it has one.
    pub fn auto_filter(&self) -> Option<&AutoFilter> {
        self.book.auto_filter(self.sheet)
    }

    /// The filter `scope` names on the current sheet.
    pub fn filter_in(&self, scope: &FilterScope) -> Option<&AutoFilter> {
        self.book.filter_in(self.sheet, scope)
    }

    /// Every filter on the current sheet with header buttons: its own and
    /// its tables'.
    pub fn filters_on_sheet(&self) -> Vec<(FilterScope, &AutoFilter)> {
        self.book.filters_on(self.sheet)
    }

    /// The filter covering `at` on the current sheet, if any.
    pub fn filter_at(&self, at: CellRef) -> Option<(FilterScope, &AutoFilter)> {
        self.book.filter_at(self.sheet, at)
    }

    /// Sorts by the active cell's column, as one undoable step. Inside a
    /// filter this sorts the filter's rows. A single selected cell sorts
    /// the block of data around it, leaving out a first row that looks
    /// like headings; a larger selection sorts just its rows.
    pub fn sort_by_active(&mut self, descending: bool) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        let col = self.active.col;
        let (selection, single) = (self.selection(), self.selection_is_cell());
        let in_filter = self
            .book
            .table_at(self.sheet, self.active)
            .filter(|_| single)
            .map(|t| t.data_range())
            .or_else(|| {
                self.auto_filter()
                    .filter(|f| single && f.range.contains(self.active))
                    .map(|f| f.data())
            });
        let range = match in_filter {
            Some(data) => data.ok_or("There are no rows under the headings to sort")?,
            None if single => {
                let region = self
                    .data_region()
                    .ok_or("Select a cell in the data to sort")?;
                if self.book.has_header_row(self.sheet, region, col) {
                    CellRange::new(
                        CellRef::new(region.start.row + 1, region.start.col),
                        region.end,
                    )
                } else {
                    region
                }
            }
            None => self
                .used_part(selection)
                .ok_or("There is nothing to sort there")?,
        };
        self.sort_range(range, vec![sort_key(col, descending)])
    }

    /// What the Sort dialog works on: the block of data around the active
    /// cell (the filter's block inside a filter, the selection's used part
    /// when more than a cell is selected), and whether its first row looks
    /// like headings.
    pub fn sort_scope(&self) -> Option<(CellRange, bool)> {
        let (selection, single) = (self.selection(), self.selection_is_cell());
        if let Some(table) = self
            .book
            .table_at(self.sheet, self.active)
            .filter(|_| single)
        {
            return Some((table.filter_range(), table.header_rows > 0));
        }
        if let Some(filter) = self
            .auto_filter()
            .filter(|f| single && f.range.contains(self.active))
        {
            return Some((filter.range, true));
        }
        let range = if single {
            self.data_region()?
        } else {
            self.used_part(selection)?
        };
        let header = self.book.has_header_row(self.sheet, range, self.active.col);
        Some((range, header))
    }

    /// What the Sort dialog calls a column of `range`: its heading when
    /// `header`, else its letter.
    pub fn sort_column_label(&self, range: CellRange, col: u32, header: bool) -> String {
        let heading = header
            .then(|| self.display(CellRef::new(range.start.row, col)))
            .flatten()
            .filter(|t| !t.is_empty());
        match heading {
            Some(h) => format!("{h} ({})", column_name(col)),
            None => format!("Column {}", column_name(col)),
        }
    }

    /// Whether the first value in `col` of `range`'s data rows is a number:
    /// the Sort dialog then names the orders "Smallest to Largest" and
    /// "Largest to Smallest", as Excel does, and "A to Z" otherwise.
    pub fn sort_column_is_numeric(&self, range: CellRange, col: u32, header: bool) -> bool {
        let first = range.start.row + u32::from(header);
        let column = CellRange::new(
            CellRef::new(first.min(range.end.row), col),
            CellRef::new(range.end.row, col),
        );
        if header && range.rows() < 2 {
            return false;
        }
        self.book
            .values_in(self.sheet, column)
            .min_by_key(|(at, _)| at.row)
            .is_some_and(|(_, v)| matches!(v, zcel_core::CellValue::Number(_)))
    }

    /// The fill colours used in `col` of `range`'s data rows, for sorting
    /// by colour.
    pub fn sort_colors(&self, range: CellRange, col: u32, header: bool) -> Vec<Color> {
        let first = if header {
            range.start.row + 1
        } else {
            range.start.row
        };
        let mut out: Vec<Color> = Vec::new();
        for row in first..=range.end.row.min(first + 10_000) {
            let style = self.style_at(CellRef::new(row, col));
            if let Some(fill) = style.shown_fill()
                && !out.iter().any(|c| c.to_rgb() == fill.to_rgb())
            {
                out.push(fill);
            }
        }
        out
    }

    /// Sorts `range` by `keys` (the first deciding first), leaving out
    /// its first row when `header`, as one undoable step.
    pub fn sort_with_keys(
        &mut self,
        range: CellRange,
        header: bool,
        keys: Vec<SortKey>,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let range = if header {
            if range.rows() < 2 {
                return Err("There are no rows under the headings to sort");
            }
            CellRange::new(
                CellRef::new(range.start.row + 1, range.start.col),
                range.end,
            )
        } else {
            range
        };
        self.sort_range(range, keys)
    }

    /// Sorts the filter's rows by `col`, from its heading's menu.
    #[cfg(test)]
    pub fn sort_filter_column(&mut self, col: u32, descending: bool) -> Result<(), &'static str> {
        self.sort_filter_column_in(&FilterScope::Sheet, col, descending)
    }

    /// `Self::sort_filter_column` for the filter `scope` names.
    pub fn sort_filter_column_in(
        &mut self,
        scope: &FilterScope,
        col: u32,
        descending: bool,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let data = self
            .filter_in(scope)
            .and_then(AutoFilter::data)
            .ok_or("There are no rows under the headings to sort")?;
        self.sort_range(data, vec![sort_key(col, descending)])?;
        // Files remember the sort for the sort dialog.
        if let Some(mut filter) = self.filter_in(scope).cloned() {
            let key = CellRange::new(
                CellRef::new(data.start.row, col),
                CellRef::new(data.end.row, col),
            );
            filter.sort_state = Some(zcel_core::SortState {
                range: data,
                keys: vec![(key, descending)],
            });
            self.book.set_filter_in(self.sheet, scope, Some(filter));
        }
        Ok(())
    }

    fn sort_range(&mut self, range: CellRange, keys: Vec<SortKey>) -> Result<(), &'static str> {
        let view = self.view();
        let undo = self
            .book
            .sort(self.sheet, range, &keys)
            .map_err(|e| match e {
                SortError::MergedCells | SortError::DataTable => e.message(),
                _ => "Those rows cannot be sorted",
            })?;
        // The marked cells may have moved.
        self.clip = None;
        self.record(DataStep::UndoSort(undo), view);
        Ok(())
    }

    /// Turns the sheet's AutoFilter on (over the data around the active
    /// cell, or the selection) or off, as one undoable step. In a table
    /// this shows or hides the table's filter buttons.
    pub fn toggle_filter(&mut self) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        if self.book.table_at(self.sheet, self.active).is_some() {
            return self.toggle_table_option(super::TableOption::FilterButtons);
        }
        let (sheet, view) = (self.sheet, self.view());
        let before = self.book.filter_snapshot(sheet);
        if self.auto_filter().is_some() {
            self.book.remove_auto_filter(sheet);
        } else {
            let selection = self.selection();
            let range = if self.selection_is_cell() {
                self.data_region()
            } else {
                self.used_part(selection)
            };
            let range = range.ok_or("Select a cell in the data to filter")?;
            self.book.add_auto_filter(sheet, range);
        }
        self.record(DataStep::Filter(sheet, before), view);
        Ok(())
    }

    /// The values a filter column can show, and whether it has blanks.
    #[cfg(test)]
    pub fn filter_values(&self, col: u32) -> (Vec<String>, bool) {
        self.book.filter_values(self.sheet, col)
    }

    /// `Self::filter_values` for the filter `scope` names.
    pub fn filter_values_in(&self, scope: &FilterScope, col: u32) -> (Vec<String>, bool) {
        self.book.filter_values_in(self.sheet, scope, col)
    }

    /// The fill colours, font colours and icons the column's cells show,
    /// for Filter by Color.
    pub fn filter_colors_in(&self, scope: &FilterScope, col: u32) -> zcel_core::FilterColors {
        self.book.filter_colors_in(self.sheet, scope, col)
    }

    /// What `col` of the filter mostly holds: dates when most of its
    /// numbers show as dates, numbers, or text.
    #[cfg(test)]
    pub fn filter_column_kind(&self, col: u32) -> FilterKind {
        self.filter_column_kind_in(&FilterScope::Sheet, col)
    }

    /// `Self::filter_column_kind` for the filter `scope` names.
    pub fn filter_column_kind_in(&self, scope: &FilterScope, col: u32) -> FilterKind {
        let Some(data) = self.filter_in(scope).and_then(AutoFilter::data) else {
            return FilterKind::Text;
        };
        let (mut numbers, mut dates, mut texts) = (0usize, 0usize, 0usize);
        for row in data.start.row..=data.end.row.min(data.start.row + 10_000) {
            let at = CellRef::new(row, col);
            match self.value(at) {
                Some(CellValue::Number(_)) => {
                    numbers += 1;
                    if self.format_at(at).is_some_and(NumberFormat::is_date) {
                        dates += 1;
                    }
                }
                Some(CellValue::Text(_)) => texts += 1,
                _ => {}
            }
        }
        if numbers > texts {
            if dates * 2 > numbers {
                FilterKind::Date
            } else {
                FilterKind::Number
            }
        } else {
            FilterKind::Text
        }
    }

    /// Filters a column of the AutoFilter (or with `None` shows all its
    /// values), as one undoable step.
    #[cfg(test)]
    pub fn set_column_filter(&mut self, col: u32, filter: Option<ColumnFilter>) {
        self.set_column_filter_in(&FilterScope::Sheet, col, filter);
    }

    /// `Self::set_column_filter` for the filter `scope` names.
    pub fn set_column_filter_in(
        &mut self,
        scope: &FilterScope,
        col: u32,
        filter: Option<ColumnFilter>,
    ) {
        if !self.commit() {
            return;
        }
        let (sheet, view) = (self.sheet, self.view());
        let step = match scope {
            FilterScope::Sheet => DataStep::Filter(sheet, self.book.filter_snapshot(sheet)),
            FilterScope::Table(_) => DataStep::Tables(Box::new(self.tables_undo())),
        };
        self.book.set_column_filter_in(sheet, scope, col, filter);
        self.record(step, view);
    }

    /// The data around the active cell, or `None` when it and its
    /// neighbours are empty.
    pub(super) fn data_region(&self) -> Option<CellRange> {
        let region = self.book.current_region(self.sheet, self.active);
        (!region.is_single() || self.is_occupied(self.active)).then_some(region)
    }

    /// `range` cut down to the sheet's used rows and columns, so whole
    /// columns do not mean a million rows.
    fn used_part(&self, range: CellRange) -> Option<CellRange> {
        let used = self.book.used_range(self.sheet)?;
        let end = CellRef::new(
            range.end.row.min(used.end.row),
            range.end.col.min(used.end.col),
        );
        (end.row >= range.start.row && end.col >= range.start.col)
            .then(|| CellRange::new(range.start, end))
    }

    pub(super) fn record(&mut self, step: DataStep, view: super::View) {
        self.revision += 1;
        // Keep the top of the view on a row that shows.
        self.origin = self.clamp_origin(self.origin);
        self.push_change(Change {
            data: Some(step),
            ..Change::at(view)
        });
    }

    /// Applies a step and returns the one that reverses it.
    pub(super) fn revert_data(&mut self, step: DataStep) -> Option<DataStep> {
        match step {
            DataStep::UndoSort(undo) => {
                let (sheet, range, keys) = self.book.undo_sort(undo);
                Some(DataStep::RedoSort(sheet, range, keys))
            }
            // The book is as it was when the sort first worked, so it works again.
            DataStep::RedoSort(sheet, range, keys) => self
                .book
                .sort(sheet, range, &keys)
                .ok()
                .map(DataStep::UndoSort),
            DataStep::Filter(sheet, snapshot) => {
                let current = self.book.filter_snapshot(sheet);
                self.book.restore_filter(sheet, snapshot);
                Some(DataStep::Filter(sheet, current))
            }
            DataStep::Tables(undo) => Some(DataStep::Tables(Box::new(self.restore_tables(*undo)))),
        }
    }
}

fn sort_key(col: u32, descending: bool) -> SortKey {
    if descending {
        SortKey::descending(col)
    } else {
        SortKey::ascending(col)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;
    use zcel_core::Direction;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn column(s: &GridState, col: &str, rows: std::ops::RangeInclusive<u32>) -> Vec<String> {
        rows.map(|r| s.display(at(&format!("{col}{r}"))).unwrap_or_default())
            .collect()
    }

    /// Headings in B2:C2 over three rows, and a note far away.
    fn list() -> GridState {
        let mut s = state();
        for (cell, input) in [
            ("B2", "Name"),
            ("C2", "Score"),
            ("B3", "cat"),
            ("C3", "7"),
            ("B4", "Ant"),
            ("C4", "9"),
            ("B5", "bee"),
            ("C5", "8"),
            ("E9", "elsewhere"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    #[test]
    fn sorting_a_cell_sorts_its_data_under_the_headings() {
        let mut s = list();
        s.select(at("C4"), false);
        s.sort_by_active(true).unwrap();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "Ant", "bee", "cat"]);
        assert_eq!(column(&s, "C", 2..=5), ["Score", "9", "8", "7"]);
        assert_eq!(s.input(at("E9")).as_deref(), Some("elsewhere"));

        // By text, the headings are still found from the other column.
        s.select(at("B3"), false);
        s.sort_by_active(false).unwrap();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "Ant", "bee", "cat"]);
        s.sort_by_active(true).unwrap();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "cat", "bee", "Ant"]);

        // Each sort is one step to undo and redo.
        s.undo();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "Ant", "bee", "cat"]);
        s.undo();
        s.undo();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "cat", "Ant", "bee"]);
        s.redo();
        assert_eq!(column(&s, "C", 2..=5), ["Score", "9", "8", "7"]);

        s.select(at("H20"), false);
        assert!(s.sort_by_active(false).is_err(), "no data there");
    }

    #[test]
    fn the_sort_dialog_sorts_by_several_keys_case_and_colour() {
        let mut s = list();
        s.set_cell(at("C4"), "7").unwrap(); // Ant 7, cat 7, bee 8
        s.set_cell(at("B6"), "ant").unwrap();
        s.set_cell(at("C6"), "7").unwrap();
        s.select(at("B3"), false);
        let (range, header) = s.sort_scope().unwrap();
        assert_eq!((range.to_string().as_str(), header), ("B2:C6", true));
        assert_eq!(s.sort_column_label(range, 1, true), "Name (B)");
        assert_eq!(s.sort_column_label(range, 1, false), "Column B");
        // By score, then by name, case-sensitive: lower case first.
        let keys = vec![SortKey::ascending(2), SortKey::ascending(1).with_case(true)];
        s.sort_with_keys(range, header, keys).unwrap();
        assert_eq!(column(&s, "B", 2..=6), ["Name", "ant", "Ant", "cat", "bee"]);
        s.undo();
        assert_eq!(column(&s, "B", 2..=6), ["Name", "cat", "Ant", "bee", "ant"]);
        // By colour: the filled rows first.
        s.select(at("B5"), false);
        s.set_fill(Some(Color::rgb(0xFFFF00)));
        s.select(at("B3"), false);
        assert_eq!(s.sort_colors(range, 1, true), [Color::rgb(0xFFFF00)]);
        let keys = vec![SortKey::ascending(1).by_color(Color::rgb(0xFFFF00))];
        s.sort_with_keys(range, header, keys).unwrap();
        assert_eq!(column(&s, "B", 2..=6), ["Name", "bee", "cat", "Ant", "ant"]);
    }

    #[test]
    fn a_selection_sorts_just_its_rows() {
        let mut s = list();
        s.select(at("C3"), false);
        s.select(at("B4"), true);
        s.sort_by_active(false).unwrap();
        assert_eq!(column(&s, "C", 2..=5), ["Score", "7", "9", "8"]);
        // Whole columns sort the used rows, headings included.
        s.select_columns(2, false);
        s.sort_by_active(true).unwrap();
        assert_eq!(column(&s, "C", 2..=5), ["9", "8", "7", ""]);
        assert_eq!(s.input(at("C1048576")), None);
    }

    #[test]
    fn filtering_hides_rows_from_navigation_and_view() {
        let mut s = list();
        s.select(at("B3"), false);
        s.toggle_filter().unwrap();
        let filter = s.auto_filter().unwrap().clone();
        assert_eq!(filter.range.to_string(), "B2:C5");
        assert_eq!(
            s.filter_values(1),
            (vec!["Ant".into(), "bee".into(), "cat".into()], false)
        );
        s.set_column_filter(
            1,
            Some(ColumnFilter {
                values: vec!["cat".into(), "bee".into()],
                blanks: false,
                criteria: None,
                bounds: None,
            }),
        );
        assert!(s.is_row_hidden(3));
        assert_eq!(
            s.rows_on_screen(4. * crate::state::DEFAULT_ROW_H),
            [0, 1, 2, 4]
        );
        assert_eq!(s.row_offset(4), 3. * crate::state::DEFAULT_ROW_H);

        s.select(at("B3"), false);
        s.arrow(Direction::Down, false);
        assert_eq!(s.active(), at("B5"), "row 4 is skipped");
        s.arrow(Direction::Up, false);
        assert_eq!(s.active(), at("B3"));
        s.confirm(true);
        assert_eq!(s.active(), at("B5"));

        // Sorting from a heading moves the visible rows only.
        s.sort_filter_column(2, true).unwrap();
        assert_eq!(column(&s, "B", 3..=5), ["bee", "Ant", "cat"]);

        s.undo();
        s.undo();
        assert!(!s.is_row_hidden(3));
        s.toggle_filter().unwrap();
        assert_eq!(s.auto_filter(), None);
        s.undo();
        assert_eq!(s.auto_filter(), Some(&filter));
        s.redo();
        assert_eq!(s.auto_filter(), None, "redo turns it off again");
    }

    #[test]
    fn a_filter_column_knows_what_it_holds() {
        let mut s = list();
        s.select(at("B3"), false);
        s.toggle_filter().unwrap();
        assert_eq!(s.filter_column_kind(1), FilterKind::Text);
        assert_eq!(s.filter_column_kind(2), FilterKind::Number);
        s.select(at("C3"), false);
        s.select(at("C5"), true);
        s.set_number_format(zcel_core::NumberFormat::new("yyyy-mm-dd"));
        assert_eq!(s.filter_column_kind(2), FilterKind::Date);
    }

    #[test]
    fn scrolling_counts_only_visible_rows() {
        let mut s = state(); // 10 rows visible
        for row in 2..=50 {
            s.book.set_row_hidden(s.sheet(), row, true);
        }
        s.select(CellRef::new(55, 0), false);
        // Rows 1, 2 and 52 to 56 fit with room to spare.
        assert_eq!(s.origin().row, 0);
        s.select(CellRef::new(60, 0), false);
        assert_eq!(s.origin().row, 51, "ten visible rows, ending at row 61");
        s.scroll_by(-1, 0);
        assert_eq!(s.origin().row, 1);
        s.scroll_by(1, 0);
        assert_eq!(s.origin().row, 51);
        s.page(false, false);
        assert_eq!((s.origin().row, s.active().row), (0, 1));
    }
}
