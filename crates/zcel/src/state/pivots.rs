//! Pivot tables in the grid: refreshing the one at the active cell or
//! all of them, making one from the selected data, rearranging its
//! fields, grouping them, adding calculated fields, setting how values
//! are shown, and taking it away, each as one undoable step.

use zcel_core::{
    Aggregate, BaseItem, CellRange, CellRef, CellValue, DataField, FieldLayout, Grouping, PivotDim,
    PivotField, PivotLayout, PivotLine, PivotSnapshot, PivotSource, PivotSubtotals, PivotTable,
    ShowAs,
};

use super::{Change, GridState};

/// A change to how a pivot table is laid out, as Excel's PivotTable
/// Design tab offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotDesign {
    Layout(PivotLayout),
    Subtotals(PivotSubtotals),
    /// The grand total column (a total of each row) and row.
    GrandTotals {
        rows: bool,
        cols: bool,
    },
    RepeatLabels(bool),
    BlankRows(bool),
}

impl PivotDesign {
    fn apply(self, pivot: &mut PivotTable) {
        match self {
            Self::Layout(layout) => pivot.set_layout(layout),
            Self::Subtotals(subtotals) => pivot.set_subtotals(subtotals),
            Self::GrandTotals { rows, cols } => {
                pivot.row_grand_totals = rows;
                pivot.col_grand_totals = cols;
            }
            Self::RepeatLabels(on) => pivot.set_repeat_labels(on),
            Self::BlankRows(on) => pivot.set_blank_rows(on),
        }
    }

    /// Whether `pivot` is laid out as this says already.
    pub fn is_set(self, pivot: &PivotTable) -> bool {
        match self {
            Self::Layout(layout) => pivot.layout() == Some(layout),
            Self::Subtotals(subtotals) => pivot.subtotals() == Some(subtotals),
            Self::GrandTotals { rows, cols } => {
                pivot.row_grand_totals == rows && pivot.col_grand_totals == cols
            }
            Self::RepeatLabels(on) => pivot.repeats_labels() == on,
            Self::BlankRows(on) => pivot.blank_rows() == on,
        }
    }
}

/// Pivot tables to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct PivotStep(PivotSnapshot);

impl PivotStep {
    /// Puts these pivot tables back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        Self(book.restore_pivots(self.0))
    }
}

impl GridState {
    /// The pivot table the active cell is in, by index.
    pub fn active_pivot(&self) -> Option<usize> {
        self.book.pivot_at(self.sheet, self.active)
    }

    /// The pivot table a change to `range` on the current sheet would
    /// write into, by name: its cells are its own to fill.
    pub fn pivot_in_the_way(&self, range: CellRange) -> Option<&str> {
        let index = self.book.pivot_in(self.sheet, range)?;
        Some(self.book.pivot_tables()[index].name.as_str())
    }

    /// Works out again the pivot tables `which` picks, as one undoable
    /// step. Returns how many were refreshed; the first that cannot be
    /// stops it, undone, with its reason.
    fn refresh_pivots(&mut self, which: Vec<usize>) -> Result<usize, String> {
        if !self.commit() {
            return Ok(0);
        }
        let snapshot = self.book.pivot_snapshot();
        let mut undo = Vec::new();
        for &index in &which {
            match self.book.refresh_pivot(index) {
                Ok(before) => undo.push(before),
                Err(e) => {
                    // Back to where it started: later ones first.
                    for before in undo.iter().rev() {
                        self.book.apply_inputs(before);
                    }
                    self.book.restore_pivots(snapshot);
                    return Err(e.to_string());
                }
            }
        }
        // The cells as they were before the first refresh touched them.
        let mut edits = Vec::new();
        for before in undo.into_iter().rev() {
            edits.extend(before);
        }
        self.record_pivots(snapshot, edits, self.undo.len());
        Ok(which.len())
    }

    /// Refreshes the pivot table at the active cell.
    pub fn refresh_pivot(&mut self) -> Result<usize, String> {
        match self.active_pivot() {
            Some(index) => self.refresh_pivots(vec![index]),
            None => Err("Select a cell in a PivotTable to refresh it".to_owned()),
        }
    }

    /// Refreshes every pivot table in the book.
    pub fn refresh_all_pivots(&mut self) -> Result<usize, String> {
        self.refresh_pivots((0..self.book.pivot_tables().len()).collect())
    }

    /// Makes a pivot table of the selected data (or the block of data
    /// around the active cell) on a new sheet: its first column of text
    /// down the side and its first column of numbers summed. One
    /// undoable step, which leaves the new table selected.
    pub fn insert_pivot_table(&mut self) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let source = if self.selection_is_cell() {
            self.data_region()
        } else {
            Some(self.selection())
        }
        .filter(|r| r.rows() >= 2)
        .ok_or("Select the data to summarise, with its row of headings, first")?;
        let source_sheet = self.sheet;
        let header = |col: u32| {
            self.book
                .display(source_sheet, CellRef::new(source.start.row, col))
                .unwrap_or_default()
        };
        let fields: Vec<PivotField> = (source.start.col..=source.end.col)
            .map(|col| PivotField {
                name: header(col),
                subtotal: true,
                ..PivotField::default()
            })
            .collect();
        if let Some(blank) = fields.iter().position(|f| f.name.trim().is_empty()) {
            return Err(format!(
                "Every column of the data needs a heading; the {} one has none",
                ordinal(blank + 1)
            ));
        }
        // What the first record holds says which columns are numbers.
        let numeric = |col: u32| {
            matches!(
                self.book
                    .get(source_sheet, CellRef::new(source.start.row + 1, col)),
                Some(CellValue::Number(_))
            )
        };
        let cols: Vec<u32> = (source.start.col..=source.end.col).collect();
        let row_field = cols.iter().position(|c| !numeric(*c)).unwrap_or(0);
        let data_field = cols
            .iter()
            .position(|c| numeric(*c))
            .filter(|f| *f != row_field)
            .ok_or("The data has no column of numbers to sum")?;
        let source_name = self.book.sheet_name(source_sheet).to_owned();

        let snapshot = self.book.pivot_snapshot();
        let undo_len = self.undo.len();
        self.add_sheet();
        if self.undo.len() == undo_len {
            return Err("A sheet for the PivotTable could not be added".to_owned());
        }
        let mut pivot =
            PivotTable::new(self.book.fresh_pivot_name(), self.sheet, CellRef::new(2, 0));
        pivot.source = PivotSource {
            sheet: Some(source_name),
            range: Some(source),
            name: None,
        };
        pivot.data = vec![DataField {
            field: data_field,
            name: format!("Sum of {}", fields[data_field].name),
            function: Aggregate::Sum,
            num_fmt: None,
            ..Default::default()
        }];
        pivot.rows = vec![row_field];
        pivot.fields = fields;
        let index = self.book.add_pivot_table(pivot);
        let edits = self.book.refresh_pivot(index).map_err(|e| {
            // The sheet goes with the table that could not be made.
            self.book.restore_pivots(snapshot.clone());
            self.undo();
            e.to_string()
        })?;
        self.record_pivots(snapshot, edits, undo_len);
        self.select(CellRef::new(2, 0), false);
        Ok(())
    }

    /// Rearranges the pivot table `index` with `change` and works it out
    /// again, as one undoable step. A layout that cannot be worked out is
    /// refused, the table left as it was.
    pub fn arrange_pivot(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut PivotTable),
    ) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let snapshot = self.book.pivot_snapshot();
        self.book.arrange_pivot(index, change);
        match self.book.refresh_pivot(index) {
            Ok(edits) => {
                self.record_pivots(snapshot, edits, self.undo.len());
                Ok(())
            }
            Err(e) => {
                self.book.restore_pivots(snapshot);
                Err(e.to_string())
            }
        }
    }

    /// Changes pivot table `index` through the book with `change` (a
    /// grouping, a calculated field) and works it out again, as one
    /// undoable step; refused, the table left as it was, when `change` or
    /// the refresh is.
    pub(super) fn change_pivot(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut zcel_core::Book) -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let snapshot = self.book.pivot_snapshot();
        if let Err(e) = change(&mut self.book) {
            self.book.restore_pivots(snapshot);
            return Err(e);
        }
        // Tables reading the same cache that the change reached (a field
        // added to or taken from the cache is every such table's) are
        // worked out again with it.
        let others: Vec<usize> = self
            .book
            .pivots_sharing_cache(index)
            .into_iter()
            .filter(|i| snapshot.tables().get(*i) != self.book.pivot_tables().get(*i))
            .collect();
        let mut undo = Vec::new();
        for at in std::iter::once(index).chain(others) {
            match self.book.refresh_pivot(at) {
                Ok(before) => undo.push(before),
                Err(e) => {
                    for before in undo.iter().rev() {
                        self.book.apply_inputs(before);
                    }
                    self.book.restore_pivots(snapshot);
                    if at == index {
                        return Err(e.to_string());
                    }
                    let name = &self.book.pivot_tables()[at].name;
                    return Err(format!(
                        "The PivotTable \u{201c}{name}\u{201d} reads the same data and cannot \
                         take the change: {e}"
                    ));
                }
            }
        }
        // The cells as they were before the first refresh touched them.
        let mut edits = Vec::new();
        for before in undo.into_iter().rev() {
            edits.extend(before);
        }
        self.record_pivots(snapshot, edits, self.undo.len());
        Ok(())
    }

    /// Groups field `field` of pivot table `index` as `grouping` says
    /// (Excel's Group…).
    pub fn group_pivot_field(
        &mut self,
        index: usize,
        field: usize,
        grouping: &Grouping,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| book.group_pivot_field(index, field, grouping))
    }

    /// Takes the grouping of field `field` of pivot table `index` away
    /// (Excel's Ungroup).
    pub fn ungroup_pivot_field(&mut self, index: usize, field: usize) -> Result<(), String> {
        self.change_pivot(index, |book| book.ungroup_pivot_field(index, field))
    }

    /// The pivot table at the active cell with the items whose labels
    /// the selection holds, each by its field, in the order met: what
    /// Excel's Group Selection and Ungroup work on.
    pub fn selected_pivot_labels(&self) -> Option<(usize, Vec<(usize, String)>)> {
        let index = self.active_pivot()?;
        let picks = self.book.pivot_labels_in(index, self.selection());
        Some((index, picks))
    }

    /// Excel's Group Selection (Alt+Shift+Right): the items whose labels
    /// are selected go into a group, as one undoable step. With one label
    /// or none there is nothing to put together: the table and the field
    /// at the active cell are handed back for the Grouping dialog, which
    /// groups dates and numbers by what it asks; for a field grouping
    /// dates or numbers, the field of the dates or numbers.
    pub fn group_pivot_selection(&mut self) -> Result<Option<(usize, usize)>, String> {
        if !self.commit() {
            return Ok(None);
        }
        let Some((index, picks)) = self.selected_pivot_labels() else {
            return Err("Select labels of a PivotTable to group them".to_owned());
        };
        if picks.len() < 2 {
            let field = picks.first().map(|(f, _)| *f);
            // A label of a field grouping dates or numbers ("Jan") opens
            // the dialog on the dates or numbers, as Excel's does.
            return field
                .or_else(|| self.active_pivot_field().map(|(_, f)| f))
                .map(|f| Some((index, self.book.pivot_grouped_field(index, f))))
                .ok_or_else(|| "Select labels of a PivotTable to group them".to_owned());
        }
        self.change_pivot(index, |book| book.group_pivot_items(index, &picks))?;
        Ok(None)
    }

    /// Excel's Ungroup (Alt+Shift+Left): the groups whose labels are
    /// selected come apart, as one undoable step; on a field grouped by
    /// dates or in ranges, or on its heading, the grouping goes. Where
    /// nothing is grouped it does nothing, as in Excel.
    pub fn ungroup_pivot_selection(&mut self) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let Some((index, picks)) = self.selected_pivot_labels() else {
            return Err("Select labels of a PivotTable to ungroup them".to_owned());
        };
        if !picks.is_empty() {
            let mut changed = true;
            let result = self.change_pivot(index, |book| {
                changed = book.ungroup_pivot_items(index, &picks)?;
                // Nothing to undo: the table is put back as it was.
                if changed { Ok(()) } else { Err(String::new()) }
            });
            return if changed { result } else { Ok(()) };
        }
        // A heading: the field at the cell, or the one grouping it.
        let Some((_, field)) = self.active_pivot_field() else {
            return Err("Select labels of a PivotTable to ungroup them".to_owned());
        };
        let pivot = &self.book.pivot_tables()[index];
        let grouped = (0..pivot.fields.len()).rev().find(|f| {
            pivot.fields[*f]
                .group
                .as_ref()
                .is_some_and(|g| *f == field || g.base == field)
        });
        match grouped {
            Some(grouped) => self.ungroup_pivot_field(index, grouped),
            None => Ok(()),
        }
    }

    /// A name typed over the label at the active cell of a pivot table:
    /// the item is shown under it from then on (a group "Group1" as
    /// "Coast"), as one undoable step. `None` when the cell is not an
    /// item's label, which cannot be typed over.
    pub(super) fn rename_pivot_label(&mut self, text: &str) -> Option<Result<(), String>> {
        let index = self.active_pivot()?;
        let (field, item) = self.book.pivot_label_at(index, self.active)?;
        // The entry is this step's, not one to commit first.
        let editor = self.editor.take();
        let result = self.change_pivot(index, |book| {
            book.rename_pivot_item(index, field, &item, text)
        });
        if result.is_err() {
            self.editor = editor;
        }
        Some(result)
    }

    /// Adds a calculated field to pivot table `index` and sums it in the
    /// values (Excel's Insert Calculated Field).
    pub fn add_pivot_calculated_field(
        &mut self,
        index: usize,
        name: &str,
        formula: &str,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| {
            book.add_calculated_field(index, name, formula).map(|_| ())
        })
    }

    /// Gives calculated field `field` of pivot table `index` a new formula
    /// (Modify in Insert Calculated Field).
    pub fn change_pivot_calculated_field(
        &mut self,
        index: usize,
        field: usize,
        formula: &str,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| {
            book.change_calculated_field(index, field, formula)
        })
    }

    /// Takes calculated field `field` away from pivot table `index`, with
    /// its value fields (Delete in Insert Calculated Field).
    pub fn remove_pivot_calculated_field(
        &mut self,
        index: usize,
        field: usize,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| book.remove_calculated_field(index, field))
    }

    /// Adds to field `field` of pivot table `index` an item worked out
    /// from its other items (Excel's Insert Calculated Item).
    pub fn add_pivot_calculated_item(
        &mut self,
        index: usize,
        field: usize,
        name: &str,
        formula: &str,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| {
            book.add_calculated_item(index, field, name, formula)
        })
    }

    /// Gives calculated item `name` of field `field` a new formula
    /// (Modify in Insert Calculated Item).
    pub fn change_pivot_calculated_item(
        &mut self,
        index: usize,
        field: usize,
        name: &str,
        formula: &str,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| {
            book.change_calculated_item(index, field, name, formula)
        })
    }

    /// Takes calculated item `name` away from field `field` (Delete in
    /// Insert Calculated Item).
    pub fn remove_pivot_calculated_item(
        &mut self,
        index: usize,
        field: usize,
        name: &str,
    ) -> Result<(), String> {
        self.change_pivot(index, |book| {
            book.remove_calculated_item(index, field, name)
        })
    }

    /// Sets value field `data` of pivot table `index` as Value Field
    /// Settings does: how it sums up its records, and how it shows them,
    /// by the base field and item where that needs them. A field named
    /// for its function ("Sum of Amount") is named for the new one.
    pub fn set_pivot_value_field(
        &mut self,
        index: usize,
        data: usize,
        function: Aggregate,
        show_as: (ShowAs, usize, BaseItem),
    ) -> Result<(), String> {
        let pivot = self
            .book
            .pivot_tables()
            .get(index)
            .ok_or("There is no such PivotTable")?;
        let field = pivot.data.get(data).ok_or("There is no such value field")?;
        let source = pivot
            .fields
            .get(field.field)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        if show_as.0.needs_field() && pivot.fields.get(show_as.1).is_none() {
            return Err("Pick the base field".to_owned());
        }
        let named_for = |a: Aggregate| format!("{} of {source}", a.label());
        let renamed = (field.name == named_for(field.function)).then(|| named_for(function));
        self.arrange_pivot(index, |p| {
            let d = &mut p.data[data];
            d.function = function;
            if let Some(name) = renamed {
                d.name = name;
            }
            d.set_show_as(show_as.0, show_as.1, show_as.2);
        })
    }

    /// Lays the pivot table at the active cell out as `design` says and
    /// works it out again, as one undoable step.
    pub fn design_pivot(&mut self, design: PivotDesign) -> Result<(), String> {
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        self.arrange_pivot(index, |p| design.apply(p))
    }

    /// The field of the pivot table at the active cell whose label or
    /// heading the cell holds (by table and field), as Excel's Field
    /// Settings takes it; elsewhere in the table, its first row or column
    /// field.
    pub fn active_pivot_field(&self) -> Option<(usize, usize)> {
        let index = self.active_pivot()?;
        let pivot = &self.book.pivot_tables()[index];
        let at = self.active;
        let start = pivot.range.start;
        let (row, col) = (at.row - start.row, at.col - start.col);
        let field = |dim: Option<&PivotDim>| match dim {
            Some(PivotDim::Field(f)) => Some(*f),
            _ => None,
        };
        let (rows, cols) = (pivot.row_dims(), pivot.col_dims());
        let level_in = |col: u32| {
            (0..rows.len()).find(|l| pivot.label_place(*l).is_some_and(|(c, _)| c == col))
        };
        let found = if col < pivot.label_cols {
            if row >= pivot.header_rows {
                // A label down the side: the level of its line, or of the
                // first in its column.
                match pivot.lines.get((row - pivot.header_rows) as usize) {
                    Some(PivotLine::Item { level } | PivotLine::Subtotal { level })
                        if pivot.label_place(usize::from(*level)).map(|(c, _)| c) == Some(col) =>
                    {
                        field(rows.get(usize::from(*level)))
                    }
                    _ => level_in(col).and_then(|l| field(rows.get(l))),
                }
            } else {
                level_in(col).and_then(|l| field(rows.get(l)))
            }
        } else if row == 0 && pivot.header_rows > 1 {
            // The fields' names across the top, outside the compact form.
            field(cols.get((col - pivot.label_cols) as usize)).or_else(|| field(cols.first()))
        } else if row > 0 && row < pivot.header_rows {
            field(cols.get(row as usize - 1))
        } else {
            None
        };
        let first = || pivot.rows.first().or(pivot.cols.first()).copied();
        Some((index, found.or_else(first)?))
    }

    /// Lays out the field `field` of the pivot table `index` as `layout`
    /// says and works the table out again, as one undoable step.
    pub fn set_pivot_field_layout(
        &mut self,
        index: usize,
        field: usize,
        layout: FieldLayout,
    ) -> Result<(), String> {
        if self
            .book
            .pivot_tables()
            .get(index)
            .is_none_or(|p| p.fields.len() <= field)
        {
            return Err("There is no such PivotTable field".to_owned());
        }
        self.arrange_pivot(index, |p| p.fields[field].set_field_layout(layout))
    }

    /// Whether the pivot table at the active cell is laid out as `design`
    /// says; `None` away from one.
    pub fn pivot_design_is(&self, design: PivotDesign) -> Option<bool> {
        let index = self.active_pivot()?;
        Some(design.is_set(&self.book.pivot_tables()[index]))
    }

    /// Takes away the pivot table at the active cell, leaving its cells
    /// as plain values. One undoable step.
    pub fn remove_pivot(&mut self) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        let snapshot = self.book.pivot_snapshot();
        self.book.remove_pivot_table(index);
        self.record_pivots(snapshot, Vec::new(), self.undo.len());
        Ok(())
    }

    /// Makes a change to pivot tables (from `before`, with the cells to
    /// put back) undoable: as part of the step pushed since the undo
    /// stack was `undo_len` long, or as a step of its own.
    fn record_pivots(
        &mut self,
        before: PivotSnapshot,
        edits: Vec<(zcel_core::SheetId, CellRef, zcel_core::CellInput)>,
        undo_len: usize,
    ) {
        if self.book.pivot_snapshot() == before && edits.is_empty() {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.pivots = Some(PivotStep(before));
            change.edits.extend(edits);
            return;
        }
        self.revision += 1;
        self.push_change(Change {
            edits,
            pivots: Some(PivotStep(before)),
            ..Change::at(self.view())
        });
    }
}

fn ordinal(n: usize) -> String {
    match n {
        1 => "first".to_owned(),
        2 => "second".to_owned(),
        3 => "third".to_owned(),
        n => format!("{n}th"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, DateUnit, PivotLayout};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut state = GridState::new(Book::new());
        for (cell, text) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("C1", "Units"),
            ("A2", "North"),
            ("B2", "10"),
            ("C2", "1"),
            ("A3", "South"),
            ("B3", "20"),
            ("C3", "2"),
            ("A4", "North"),
            ("B4", "5"),
            ("C4", "3"),
        ] {
            state.select(at(cell), false);
            state.type_text(text);
            state.commit();
        }
        state
    }

    fn shown(state: &GridState, cell: &str) -> String {
        state
            .book
            .display(state.sheet(), at(cell))
            .unwrap_or_default()
    }

    #[test]
    fn a_table_is_made_refreshed_rearranged_and_removed_with_undo() {
        let mut state = state();
        let data = state.sheet();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        assert_ne!(state.sheet(), data, "on a sheet of its own");
        assert_eq!(state.active_pivot(), Some(0));
        assert_eq!(shown(&state, "A3"), "Row Labels");
        assert_eq!(shown(&state, "B3"), "Sum of Amount");
        assert_eq!(
            (shown(&state, "A4"), shown(&state, "B4")),
            ("North".into(), "15".into())
        );
        assert_eq!(shown(&state, "B6"), "35");
        assert_eq!(
            state.pivot_in_the_way(CellRange::single(at("B5"))),
            Some("PivotTable1")
        );
        assert_eq!(state.pivot_in_the_way(CellRange::single(at("D5"))), None);
        let pivot_sheet = state.sheet();

        // The data changes; the table follows on a refresh, and back.
        state.switch_sheet(data);
        state.select(at("B2"), false);
        state.type_text("100");
        state.commit();
        state.switch_sheet(pivot_sheet);
        state.select(at("A4"), false);
        assert_eq!(state.refresh_pivot(), Ok(1));
        assert_eq!(shown(&state, "B4"), "105");
        state.undo();
        assert_eq!(shown(&state, "B4"), "15");
        state.redo();
        assert_eq!(shown(&state, "B4"), "105");
        assert_eq!(state.refresh_all_pivots(), Ok(1));

        // Counting units instead; a layout zcel cannot work out is
        // refused and leaves the table alone.
        state
            .arrange_pivot(0, |p| {
                p.data[0] = DataField {
                    field: 2,
                    name: "Count of Units".to_owned(),
                    function: Aggregate::Count,
                    num_fmt: None,
                    ..Default::default()
                };
            })
            .unwrap();
        assert_eq!(
            (shown(&state, "B3"), shown(&state, "B4")),
            ("Count of Units".into(), "2".into())
        );
        // A layout that cannot be worked out is refused.
        assert!(
            state
                .arrange_pivot(0, |p| p.unsupported = Some("it is classic"))
                .is_err()
        );
        assert_eq!(shown(&state, "B4"), "2");
        assert_eq!(state.book.pivot_tables()[0].unsupported, None);
        state.undo();
        assert_eq!(shown(&state, "B3"), "Sum of Amount");

        // Typing into the table is refused; beside it is fine.
        state.select(at("B4"), false);
        state.type_text("9");
        assert!(!state.commit());
        assert!(state.error().is_some_and(|e| e.contains("PivotTable")));
        state.cancel();
        assert_eq!(shown(&state, "B4"), "105");
        state.select(at("D4"), false);
        state.type_text("9");
        assert!(state.commit());
        // Clearing and pasting over the table are refused whole, the
        // cells beside it left as they were too.
        state.select(at("B4"), false);
        state.select(at("D5"), true);
        state.delete();
        assert!(
            state
                .take_refusal()
                .is_some_and(|r| r.contains("PivotTable"))
        );
        assert_eq!(
            (shown(&state, "B4"), shown(&state, "D4")),
            ("105".into(), "9".into())
        );
        state.select(at("D4"), false);
        let text = state.copy(false);
        state.select(at("B5"), false);
        state.paste(text.as_deref());
        assert!(state.take_refusal().is_some());
        assert_ne!(shown(&state, "B5"), "9");
        state.cancel();
        state.undo();
        assert_eq!(shown(&state, "D4"), "");
        state.select(at("A4"), false);

        // Removing leaves the cells; undoing brings the table back.
        state.remove_pivot().unwrap();
        assert!(state.book.pivot_tables().is_empty());
        assert_eq!(shown(&state, "B4"), "105");
        assert!(state.refresh_pivot().is_err());
        state.undo();
        assert_eq!(state.book.pivot_tables().len(), 1);

        // Undoing the making takes table and sheet away together.
        while state.book.pivot_tables().len() == 1 {
            state.undo();
        }
        assert_eq!(state.book.sheet_count(), 1);
    }

    #[test]
    fn the_layout_changes_from_the_active_cell_and_undoes() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let tabular = PivotDesign::Layout(PivotLayout::Tabular);
        assert_eq!(state.pivot_design_is(tabular), Some(false));
        assert_eq!(
            state.pivot_design_is(PivotDesign::Layout(PivotLayout::Compact)),
            Some(true)
        );
        state.design_pivot(tabular).unwrap();
        assert_eq!(shown(&state, "A3"), "Region");
        assert_eq!(state.pivot_design_is(tabular), Some(true));
        assert!(!state.book.pivot_tables()[0].rearranged);
        state
            .design_pivot(PivotDesign::GrandTotals {
                rows: true,
                cols: false,
            })
            .unwrap();
        assert_eq!(shown(&state, "A6"), "");
        assert_eq!(state.book.pivot_tables()[0].range.to_string(), "A3:B5");
        state.undo();
        assert_eq!(shown(&state, "A6"), "Grand Total");
        state.undo();
        assert_eq!(shown(&state, "A3"), "Row Labels");
        assert_eq!(state.pivot_design_is(tabular), Some(false));
        state.redo();
        assert_eq!(shown(&state, "A3"), "Region");
        // Away from a table there is nothing to lay out.
        state.select(at("F9"), false);
        assert!(state.design_pivot(tabular).is_err());
        assert_eq!(state.pivot_design_is(tabular), None);
    }

    /// Sales by region and product, a pivot table of them on a new sheet
    /// with both down the side.
    fn sales() -> GridState {
        let mut state = GridState::new(Book::new());
        let rows = [
            ["Region", "Product", "Amount"],
            ["North", "Apples", "10"],
            ["North", "Pears", "20"],
            ["South", "Apples", "5"],
        ];
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                state.select(CellRef::new(r as u32, c as u32), false);
                state.type_text(text);
                state.commit();
            }
        }
        state.select(at("A2"), false);
        state.insert_pivot_table().unwrap();
        state.arrange_pivot(0, |p| p.rows = vec![0, 1]).unwrap();
        state
    }

    fn column(state: &GridState, col: char, rows: std::ops::RangeInclusive<u32>) -> Vec<String> {
        rows.map(|r| shown(state, &format!("{col}{r}"))).collect()
    }

    #[test]
    fn a_fields_layout_is_set_from_its_label_and_undoes() {
        let mut state = sales();
        assert_eq!(
            column(&state, 'A', 3..=9),
            [
                "Row Labels",
                "North",
                "Apples",
                "Pears",
                "South",
                "Apples",
                "Grand Total"
            ]
        );
        // The label picks its field; the heading and the values pick the
        // first.
        state.select(at("A5"), false);
        assert_eq!(state.active_pivot_field(), Some((0, 1)));
        state.select(at("A4"), false);
        assert_eq!(state.active_pivot_field(), Some((0, 0)));
        state.select(at("B5"), false);
        assert_eq!(state.active_pivot_field(), Some((0, 0)));
        state.select(at("H9"), false);
        assert_eq!(state.active_pivot_field(), None);

        // Region in the tabular form, its labels repeated, a blank line
        // and its totals under each group.
        let layout = FieldLayout {
            form: PivotLayout::Tabular,
            subtotals: PivotSubtotals::Bottom,
            blank_row: true,
            repeat_labels: true,
            show_all: false,
        };
        state.set_pivot_field_layout(0, 0, layout).unwrap();
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(pivot.fields[0].field_layout(), layout);
        assert_eq!(
            column(&state, 'A', 3..=10),
            [
                "Row Labels",
                "North",
                "North",
                "North Total",
                "",
                "South",
                "South Total",
                ""
            ]
        );
        assert_eq!(
            column(&state, 'B', 3..=6),
            ["Product", "Apples", "Pears", ""]
        );
        assert_eq!(shown(&state, "C6"), "30");
        // Its items with no data too: South shows Pears, empty.
        state
            .set_pivot_field_layout(
                0,
                1,
                FieldLayout {
                    show_all: true,
                    ..state.book.pivot_tables()[0].fields[1].field_layout()
                },
            )
            .unwrap();
        assert_eq!(column(&state, 'B', 8..=9), ["Apples", "Pears"]);
        assert_eq!(shown(&state, "C9"), "");
        state.undo();
        assert_eq!(column(&state, 'B', 8..=9), ["Apples", ""]);
        state.undo();
        assert_eq!(shown(&state, "A5"), "Apples");
        assert!(state.set_pivot_field_layout(0, 9, layout).is_err());
    }

    #[test]
    fn labels_selected_are_grouped_ungrouped_and_typed_over_a_step_each() {
        let mut state = sales();
        // North, Apples, Pears, South, Apples: the two products under
        // North selected, and grouped.
        state.select(at("A5"), false);
        state.select(at("A6"), true);
        assert_eq!(
            state.selected_pivot_labels(),
            Some((0, vec![(1, "Apples".to_owned()), (1, "Pears".to_owned())]))
        );
        assert_eq!(state.group_pivot_selection(), Ok(None));
        assert_eq!(state.book.pivot_tables()[0].fields[3].name, "Product2");
        assert_eq!(
            column(&state, 'A', 4..=10),
            [
                "North", "Group1", "Apples", "Pears", "South", "Group1", "Apples"
            ]
        );
        // A name typed over the group's label is what it shows.
        state.select(at("A5"), false);
        state.type_text("Fruit");
        assert!(state.commit());
        assert_eq!(
            column(&state, 'A', 4..=9),
            ["North", "Fruit", "Apples", "Pears", "South", "Fruit"]
        );
        // Not another item's name, nor anything over a summary.
        state.select(at("A6"), false);
        state.type_text("Pears");
        assert!(!state.commit());
        assert!(state.error.is_some());
        state.cancel();
        state.select(at("B6"), false);
        state.type_text("7");
        assert!(!state.commit());
        state.cancel();
        assert_eq!(shown(&state, "A6"), "Apples");
        // One label is not grouped: it is the Grouping dialog's, with
        // its table and field.
        state.select(at("A4"), false);
        assert_eq!(state.group_pivot_selection(), Ok(Some((0, 0))));
        // Labels of fields that have nothing to do with each other.
        state.select(at("A4"), false);
        state.select(at("A6"), true);
        let steps = state.undo.len();
        assert!(state.group_pivot_selection().is_err());
        assert_eq!(state.undo.len(), steps);
        // An item on its own is in no group, nor is a value or a heading
        // of a field not grouped: nothing happens, no step taken, as in
        // Excel. The group comes apart, and its field goes with it.
        let steps = state.undo.len();
        for cell in ["A4", "B4", "A3"] {
            state.select(at(cell), false);
            assert_eq!(state.ungroup_pivot_selection(), Ok(()), "{cell}");
            assert_eq!(state.undo.len(), steps, "{cell}");
            assert_eq!(state.book.pivot_tables()[0].fields.len(), 4, "{cell}");
        }
        state.select(at("A5"), false);
        state.ungroup_pivot_selection().unwrap();
        assert_eq!(state.book.pivot_tables()[0].fields.len(), 3);
        assert_eq!(
            column(&state, 'A', 4..=8),
            ["North", "Apples", "Pears", "South", "Apples"]
        );
        // Back a step each: grouped under its name, under "Group1", not
        // grouped.
        state.undo();
        assert_eq!(shown(&state, "A5"), "Fruit");
        state.undo();
        assert_eq!(shown(&state, "A5"), "Group1");
        state.undo();
        assert_eq!(shown(&state, "A5"), "Apples");
        assert_eq!(state.book.pivot_tables()[0].fields.len(), 3);
        state.redo();
        assert_eq!(shown(&state, "A5"), "Group1");
        // Away from a table there is nothing to group.
        state.select(at("H9"), false);
        assert!(state.group_pivot_selection().is_err());
        assert!(state.ungroup_pivot_selection().is_err());
    }

    /// Amounts by date, in a table by Date grouped by months and years.
    fn by_months() -> GridState {
        let mut state = GridState::new(Book::new());
        let rows = [
            ["Region", "Amount", "Date"],
            ["North", "10", "1/15/2024"],
            ["North", "20", "2/20/2024"],
            ["South", "5", "1/9/2025"],
        ];
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                state.select(CellRef::new(r as u32, c as u32), false);
                state.type_text(text);
                state.commit();
            }
        }
        state.select(at("A2"), false);
        state.insert_pivot_table().unwrap();
        state.arrange_pivot(0, |p| p.rows = vec![2]).unwrap();
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Years],
            start: None,
            end: None,
            days: 1.,
        };
        state.group_pivot_field(0, 2, &by).unwrap();
        state
    }

    #[test]
    fn one_label_of_grouped_dates_opens_the_grouping_of_the_dates() {
        let mut state = by_months();
        assert_eq!(
            column(&state, 'A', 4..=8),
            ["2024", "Jan", "Feb", "2025", "Jan"]
        );
        // "Jan", of "Months (Date)": the Grouping dialog is the dates'.
        state.select(at("A5"), false);
        assert_eq!(
            state.selected_pivot_labels(),
            Some((0, vec![(3, "Jan".to_owned())]))
        );
        assert_eq!(state.group_pivot_selection(), Ok(Some((0, 2))));
        // "2024", of "Years (Date)", too.
        state.select(at("A4"), false);
        assert_eq!(state.group_pivot_selection(), Ok(Some((0, 2))));
        // Grouped again from there, by quarters: one step, the months and
        // years making way.
        let steps = state.undo.len();
        let quarters = Grouping::Dates {
            units: vec![DateUnit::Quarters],
            start: None,
            end: None,
            days: 1.,
        };
        state.group_pivot_field(0, 2, &quarters).unwrap();
        assert_eq!(state.undo.len(), steps + 1);
        assert_eq!(column(&state, 'A', 4..=5), ["Qtr1", "Grand Total"]);
        assert_eq!(state.book.pivot_tables()[0].fields.len(), 4);
        state.undo();
        assert_eq!(shown(&state, "A5"), "Jan");
    }

    #[test]
    fn a_group_reaches_every_table_of_the_cache_in_one_step() {
        let mut state = sales();
        // A second table by Region at F3 reading the same cache, as Excel
        // makes one from the first's data.
        let cache = Some("xl/pivotCache/pivotCacheDefinition1.xml".to_owned());
        state
            .book
            .arrange_pivot(0, |p| p.cache_part.clone_from(&cache));
        let mut other = state.book.pivot_tables()[0].clone();
        other.name = "Other".to_owned();
        other.range = CellRange::single(at("F3"));
        other.rows = vec![0];
        let other = state.book.add_pivot_table(other);
        state.refresh_all_pivots().unwrap();
        assert_eq!(
            column(&state, 'F', 4..=6),
            ["North", "South", "Grand Total"]
        );
        let steps = state.undo.len();
        state.select(at("A5"), false);
        state.select(at("A6"), true);
        assert_eq!(state.group_pivot_selection(), Ok(None));
        assert_eq!(state.undo.len(), steps + 1);
        let names = |state: &GridState, index: usize| -> Vec<String> {
            state.book.pivot_tables()[index]
                .fields
                .iter()
                .map(|f| f.name.clone())
                .collect()
        };
        assert_eq!(names(&state, other), names(&state, 0));
        assert_eq!(names(&state, other)[3], "Product2");
        assert_eq!(state.book.pivot_tables()[other].rows, vec![0]);
        // Worked out again with it, and shown as before.
        assert_eq!(
            column(&state, 'F', 4..=6),
            ["North", "South", "Grand Total"]
        );
        // One step back takes it from both.
        state.undo();
        assert_eq!(names(&state, other).len(), 3);
        assert_eq!(names(&state, 0).len(), 3);
        // A table zcel cannot work out keeps the change from both.
        state.book.arrange_pivot(other, |p| {
            p.unsupported = Some("it is in the classic layout")
        });
        let before = state.book.pivot_tables().to_vec();
        let steps = state.undo.len();
        state.select(at("A5"), false);
        state.select(at("A6"), true);
        let refused = state.group_pivot_selection().unwrap_err();
        assert!(refused.contains("\u{201c}Other\u{201d}"), "{refused}");
        assert_eq!(state.book.pivot_tables(), &before[..]);
        assert_eq!(state.undo.len(), steps);
        assert_eq!(shown(&state, "A5"), "Apples");
    }

    #[test]
    fn values_shown_otherwise_groups_and_calculated_fields_are_one_step_each() {
        let mut state = sales();
        // Amount as a share of the grand total, then as it was.
        state
            .set_pivot_value_field(
                0,
                0,
                Aggregate::Sum,
                (ShowAs::PercentOfTotal, 0, BaseItem::default()),
            )
            .unwrap();
        assert_eq!(shown(&state, "B4"), "85.71%");
        assert_eq!(column(&state, 'B', 9..=9), ["100.00%"]);
        // Counting renames the field; a base field must be there.
        state
            .set_pivot_value_field(
                0,
                0,
                Aggregate::Count,
                (ShowAs::Normal, 0, BaseItem::default()),
            )
            .unwrap();
        assert_eq!(shown(&state, "B3"), "Count of Amount");
        assert_eq!(shown(&state, "B4"), "2");
        assert!(
            state
                .set_pivot_value_field(
                    0,
                    0,
                    Aggregate::Sum,
                    (ShowAs::RunningTotal, 9, BaseItem::default())
                )
                .is_err()
        );
        state.undo();
        assert_eq!(shown(&state, "B4"), "85.71%");
        state.undo();
        assert_eq!(shown(&state, "B4"), "30");

        // Apples and Pears into a group of their own, outside the products.
        state
            .group_pivot_field(
                0,
                1,
                &Grouping::Items(vec!["Apples".into(), "Pears".into()]),
            )
            .unwrap();
        assert_eq!(
            column(&state, 'A', 4..=7),
            ["North", "Group1", "Apples", "Pears"]
        );
        state.ungroup_pivot_field(0, 3).unwrap();
        assert_eq!(column(&state, 'A', 4..=5), ["North", "Apples"]);
        state.undo();
        state.undo();
        assert_eq!(state.book.pivot_tables()[0].fields.len(), 3);
        assert!(
            state
                .group_pivot_field(
                    0,
                    0,
                    &Grouping::Numbers {
                        start: None,
                        end: None,
                        by: 2.
                    }
                )
                .is_err()
        );
        assert_eq!(state.book.pivot_tables()[0].fields.len(), 3);

        // A calculated field, summed beside Amount.
        state
            .add_pivot_calculated_field(0, "Double", "=Amount*2")
            .unwrap();
        assert_eq!(shown(&state, "C3"), "Sum of Double");
        assert_eq!(shown(&state, "C4"), "60");
        assert!(state.add_pivot_calculated_field(0, "Double", "=1").is_err());
        // Changed, then taken away, a step each.
        state
            .change_pivot_calculated_field(0, 3, "=Amount*3")
            .unwrap();
        assert_eq!(shown(&state, "C4"), "90");
        state.remove_pivot_calculated_field(0, 3).unwrap();
        assert_eq!(state.book.pivot_tables()[0].fields.len(), 3);
        state.undo();
        assert_eq!(shown(&state, "C4"), "90");
        state.undo();
        state.undo();
        assert_eq!(state.book.pivot_tables()[0].data.len(), 1);
    }

    #[test]
    fn calculated_items_are_added_changed_and_taken_away_a_step_each() {
        let mut state = sales();
        state
            .add_pivot_calculated_item(0, 1, "Both", "=Apples+Pears")
            .unwrap();
        // Each region's total takes the item in, as Excel's does.
        assert_eq!(
            column(&state, 'A', 4..=11),
            [
                "North",
                "Apples",
                "Pears",
                "Both",
                "South",
                "Apples",
                "Both",
                "Grand Total"
            ]
        );
        assert_eq!(
            column(&state, 'B', 4..=11),
            ["60", "10", "20", "30", "10", "5", "5", "70"]
        );
        assert!(
            state
                .add_pivot_calculated_item(0, 1, "Odd", "=Kiwis")
                .is_err()
        );
        state
            .change_pivot_calculated_item(0, 1, "Both", "=Apples*2")
            .unwrap();
        assert_eq!(shown(&state, "B7"), "20");
        state.remove_pivot_calculated_item(0, 1, "Both").unwrap();
        assert_eq!(column(&state, 'A', 7..=8), ["South", "Apples"]);
        state.undo();
        assert_eq!(shown(&state, "B7"), "20");
        state.undo();
        state.undo();
        assert_eq!(shown(&state, "A7"), "South");
        assert!(
            state.book.pivot_tables()[0].fields[1]
                .calculated_items
                .is_empty()
        );
    }

    #[test]
    fn data_without_headings_or_numbers_is_refused() {
        let mut state = state();
        state.select(at("A1"), false);
        state.type_text("");
        state.commit();
        state.select(at("A1"), false);
        state.select(at("C4"), true);
        let refused = state.insert_pivot_table().unwrap_err();
        assert!(refused.contains("first"), "{refused}");
        assert_eq!(state.book.sheet_count(), 1);
        state.select(at("A2"), false);
        state.select(at("A4"), true);
        assert!(state.insert_pivot_table().unwrap_err().contains("numbers"));
        assert!(state.book.pivot_tables().is_empty());
    }
}
