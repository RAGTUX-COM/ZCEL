//! Pivot tables in the grid: refreshing the one at the active cell or
//! all of them, making one from the selected data, rearranging its
//! fields, grouping them, adding calculated fields, setting how values
//! are shown, and taking it away, each as one undoable step.

use std::collections::{BTreeMap, VecDeque};

use zcel_core::{
    Aggregate, BaseItem, CellRange, CellRef, CellStyle, ColWidth, FieldLayout, Grouping, PivotDim,
    PivotField, PivotLayout, PivotLine, PivotNumFmt, PivotOptions, PivotPart, PivotSnapshot,
    PivotSource, PivotStyleInfo, PivotSubtotals, PivotTable, SheetId, ShowAs,
};

use super::drawings::DrawingStep;
use super::{Change, GridState};

/// What Value Field Settings sets a value field to.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueSettings {
    pub name: String,
    pub function: Aggregate,
    /// The calculation, its base field and its base item.
    pub show_as: (ShowAs, usize, BaseItem),
    /// The code of the number format chosen, if one was.
    pub format: Option<String>,
}

/// What Excel calls a value field of `source` summed up by `function`,
/// until it is given a name of its own: "Sum of Amount".
pub fn value_field_name(function: Aggregate, source: &str) -> String {
    format!("{} of {source}", function.label())
}

/// What a report filter lets through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterChoice {
    All,
    One(String),
    /// Every item but these ("Select Multiple Items").
    Several {
        hidden: Vec<String>,
    },
}

/// A name of a pivot table: a field's, or a value field's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PivotName {
    Field(usize),
    Value(usize),
}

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

/// The PivotTable Style Options of Excel's Design tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotStyleOption {
    RowHeaders,
    ColumnHeaders,
    BandedRows,
    BandedColumns,
}

impl PivotStyleOption {
    fn of(self, style: &mut PivotStyleInfo) -> &mut bool {
        match self {
            Self::RowHeaders => &mut style.row_headers,
            Self::ColumnHeaders => &mut style.col_headers,
            Self::BandedRows => &mut style.row_stripes,
            Self::BandedColumns => &mut style.col_stripes,
        }
    }
}

/// The room Excel leaves in a column for the button beside a field's
/// heading, in pixels at 100 %.
pub(super) const HEADING_BUTTON: f32 = 18.;

/// How far one indent moves a label, in pixels at 100 %.
const INDENT: f32 = 9.;

/// Pivot tables to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct PivotStep {
    tables: PivotSnapshot,
    /// Widths of columns fitted to the tables, as they were.
    widths: Vec<(SheetId, u32, Option<ColWidth>)>,
}

impl PivotStep {
    /// Puts these pivot tables back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        let widths = self
            .widths
            .into_iter()
            .map(|(sheet, col, width)| {
                let now = book.col_width_setting(sheet, col);
                book.put_col_width(sheet, col, width);
                (sheet, col, now)
            })
            .collect();
        Self {
            tables: book.restore_pivots(self.tables),
            widths,
        }
    }
}

/// What PivotTable Options sets of a table besides its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotChoices {
    pub row_totals: bool,
    pub col_totals: bool,
    pub autofit: bool,
    /// Several filters on one field at once.
    pub several_filters: bool,
    pub buttons: bool,
    pub headers: bool,
    pub classic: bool,
    pub values_row: bool,
    pub refresh_on_open: bool,
    /// What goes beyond the layout: merged labels, the filters' places,
    /// what stands for empty cells and errors, printing, the alt text.
    pub more: PivotOptions,
}

impl PivotChoices {
    pub fn of(pivot: &PivotTable) -> Self {
        Self {
            row_totals: pivot.row_grand_totals,
            col_totals: pivot.col_grand_totals,
            autofit: pivot.autofit,
            several_filters: pivot.several_filters,
            buttons: pivot.show_buttons,
            headers: pivot.show_headers,
            classic: pivot.classic,
            values_row: pivot.values_row,
            refresh_on_open: pivot.refresh_on_open,
            more: pivot.options.clone(),
        }
    }

    fn put_on(self, p: &mut PivotTable) {
        p.row_grand_totals = self.row_totals;
        p.col_grand_totals = self.col_totals;
        p.autofit = self.autofit;
        p.several_filters = self.several_filters;
        p.show_buttons = self.buttons;
        p.show_headers = self.headers;
        p.values_row = self.values_row;
        p.refresh_on_open = self.refresh_on_open;
        // The classic layout, as it is chosen, has a column for each field.
        if self.classic && !p.classic && p.layout() == Some(PivotLayout::Compact) {
            p.set_layout(PivotLayout::Tabular);
        }
        p.classic = self.classic;
        p.options = self.more;
    }
}

impl GridState {
    /// The pivot table the active cell is in, by index: its own cells,
    /// and the name and choice of each report filter above them. The
    /// line between is neither, as in Excel. None while sheets are
    /// grouped, when Excel takes the PivotTable tabs away and leaves none
    /// of their commands on.
    pub fn active_pivot(&self) -> Option<usize> {
        if self.is_grouped() {
            return None;
        }
        let at = self.active;
        self.book.pivot_at(self.sheet, at).or_else(|| {
            self.book.pivot_tables().iter().position(|p| {
                let named =
                    |c: CellRef| c.row == at.row && (c.col == at.col || c.col == at.col + 1);
                p.sheet == self.sheet && p.filter_cells().iter().any(|(c, _)| named(*c))
            })
        })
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
        let drawings = DrawingStep::capture(self);
        let mut undo = Vec::new();
        // The tables of a timeline whose field holds no more dates alone
        // lose it, and are worked out once more.
        let mut waiting: VecDeque<usize> = which.iter().copied().collect();
        while let Some(index) = waiting.pop_front() {
            match self.book.refresh_pivot(index) {
                Ok(before) => {
                    undo.push(before);
                    waiting.extend(self.book.drop_timelines_without_dates(index));
                }
                Err(e) => {
                    // Back to where it started: later ones first.
                    for before in undo.iter().rev() {
                        self.book.restore_inputs(before);
                    }
                    self.book.restore_pivots(snapshot);
                    drawings.restore(&mut self.book);
                    return Err(e.to_string());
                }
            }
        }
        // The cells as they were before the first refresh touched them.
        let mut edits = Vec::new();
        for before in undo.into_iter().rev() {
            edits.extend(before);
        }
        let (count, steps) = (which.len(), self.undo.len());
        let refusals = self.refusal_count();
        self.record_pivots(snapshot, edits, steps, which);
        if self.refusal_count() == refusals {
            self.record_drawings_since(drawings, steps);
        } else {
            drawings.restore(&mut self.book);
        }
        Ok(count)
    }

    /// Refreshes the pivot table at the active cell, and with it every
    /// other reading its cache, as Excel refreshes them. One of those zcel
    /// does not work out is left as it is.
    pub fn refresh_pivot(&mut self) -> Result<usize, String> {
        match self.pivot_in_hand() {
            Some(index) => {
                self.pivot_cache_open(index)?;
                let mut which = vec![index];
                which.extend(self.book.pivots_sharing_cache(index));
                which.retain(|i| *i == index || self.book.pivot_tables()[*i].unsupported.is_none());
                self.refresh_pivots(which)
            }
            None => Err("Select a cell in a PivotTable to refresh it".to_owned()),
        }
    }

    /// Refuses a change to the cache of pivot table `index` (a refresh,
    /// fields added to it or cleared) while a table reading it is on a
    /// protected sheet, even one that lets pivot tables be used, as Excel
    /// does.
    fn pivot_cache_open(&self, index: usize) -> Result<(), String> {
        let mut tables = self.book.pivots_sharing_cache(index);
        tables.push(index);
        let tables = tables
            .into_iter()
            .filter_map(|i| self.book.pivot_tables().get(i));
        for pivot in tables {
            if self.book.active_protection(pivot.sheet).is_some() {
                return Err(
                    "That command cannot be performed while a protected sheet contains a \
                     PivotTable report based on the same source data."
                        .to_owned(),
                );
            }
        }
        Ok(())
    }

    /// Refreshes the pivot tables set to be when their file opens, right
    /// after it is read: no step to undo and nothing to save, as in Excel.
    /// Returns what kept a table from it, naming the table.
    pub fn refresh_pivots_on_open(&mut self) -> Vec<String> {
        let mut kept = Vec::new();
        for index in 0..self.book.pivot_tables().len() {
            let pivot = &self.book.pivot_tables()[index];
            // One zcel cannot work out stays as the file shows it.
            if !pivot.refresh_on_open || pivot.unsupported.is_some() {
                continue;
            }
            let name = pivot.name.clone();
            let result = self.pivot_cache_open(index).and_then(|()| {
                let refreshed = self.book.refresh_pivot(index);
                for other in self.book.drop_timelines_without_dates(index) {
                    // It stays as the file shows it where it cannot be.
                    let _ = self.book.refresh_pivot(other);
                }
                refreshed.map_err(|e| e.to_string())
            });
            match result {
                Ok(_) => self.pivots_to_fit.push(index),
                Err(e) => kept.push(format!(
                    "\u{201c}{name}\u{201d} was not refreshed on opening: {e}"
                )),
            }
        }
        kept
    }

    /// Refreshes every pivot table in the book but those protection keeps
    /// from it, which stay as they are, as in Excel.
    pub fn refresh_all_pivots(&mut self) -> Result<usize, String> {
        let all = 0..self.book.pivot_tables().len();
        self.refresh_pivots(all.filter(|i| self.pivot_cache_open(*i).is_ok()).collect())
    }

    /// What Create PivotTable proposes: the table at the active cell by
    /// name, or the cells selected (one cell stands for the block of data
    /// around it). Nothing where there is no data.
    pub fn pivot_source_text(&self) -> String {
        let range = if self.selection_is_cell() {
            if let Some(table) = self.active_table() {
                return table.name.clone();
            }
            self.data_region()
        } else {
            Some(self.selection())
        };
        range.map_or_else(String::new, |r| self.written_range(self.sheet, r))
    }

    /// `range` as a dialog writes it: `Sheet1!$A$1:$E$8`.
    pub(super) fn written_range(&self, sheet: SheetId, range: CellRange) -> String {
        self.shown_reference(&format!(
            "{}!{}",
            zcel_core::formula::quote_sheet_name(self.book.sheet_name(sheet)),
            zcel_core::print::absolute_range(range)
        ))
    }

    /// Where Create PivotTable proposes an existing worksheet's table:
    /// the active cell.
    pub fn pivot_place_text(&self) -> String {
        self.written_range(self.sheet, CellRange::single(self.active))
    }

    /// The sheet and cells `text` names, with or without its sheet.
    fn range_named(&self, text: &str) -> Option<(SheetId, CellRange)> {
        let text = self.typed_reference(text.trim().trim_start_matches('=').trim());
        let (sheet, range) = match zcel_core::print::sheet_prefix(&text) {
            Some((name, rest)) => (self.book.sheet_by_name(&name)?, rest),
            None => (self.sheet, text.as_str()),
        };
        Some((sheet, zcel_core::print::parse_range(range)?))
    }

    /// Makes a pivot table with no fields on it yet, as Excel does, of
    /// the data `source` names: a range, a table or a defined name. It
    /// goes to the cell `place` names, or with none to a new sheet before
    /// the one shown. One undoable step, which leaves the new table
    /// selected.
    pub fn create_pivot_table(&mut self, source: &str, place: Option<&str>) -> Result<(), String> {
        self.make_pivot_table(source, place, |_| ())
    }

    /// [`Self::create_pivot_table`], the new table laid out by `arrange`.
    pub(super) fn make_pivot_table(
        &mut self,
        source: &str,
        place: Option<&str>,
        arrange: impl FnOnce(&mut PivotTable),
    ) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let source = self.source_named(source);
        let fields: Vec<PivotField> = self
            .book
            .pivot_source_fields(&source, self.sheet)?
            .into_iter()
            .map(|name| PivotField {
                name,
                ..PivotField::default()
            })
            .collect();
        let place = match place {
            Some(text) => {
                let (sheet, range) = self
                    .range_named(text)
                    .ok_or("The location of the PivotTable is not a cell.")?;
                if self.book.active_protection(sheet).is_some() {
                    return Err("The sheet the PivotTable goes to is protected.".to_owned());
                }
                Some((sheet, range.start))
            }
            None => None,
        };

        let snapshot = self.book.pivot_snapshot();
        let undo_len = self.undo.len();
        let from = self.sheet;
        let (sheet, at) = match place {
            Some(place) => place,
            None => {
                self.as_part(Self::add_sheet);
                if self.undo.len() == undo_len {
                    return Err("A sheet for the PivotTable could not be added".to_owned());
                }
                // Excel puts it before the sheet it was made from.
                if let Some(at) = self.book.sheet_ids().iter().position(|s| *s == from) {
                    self.book.move_sheet(self.sheet, at);
                }
                (self.sheet, CellRef::new(2, 0))
            }
        };
        let mut pivot = PivotTable::new(self.book.fresh_pivot_name(), sheet, at);
        pivot.style.name = Some(self.book.default_pivot_style().to_owned());
        pivot.source = source;
        pivot.fields = fields;
        arrange(&mut pivot);
        let index = self.book.add_pivot_table(pivot);
        let edits = match self.book.refresh_pivot(index) {
            Ok(edits) => edits,
            Err(e) => {
                self.book.restore_pivots(snapshot);
                if place.is_none() {
                    // The sheet goes with the table that could not be made.
                    self.undo();
                }
                return Err(e.to_string());
            }
        };
        self.switch_sheet(sheet);
        self.record_pivots(snapshot, edits, undo_len, vec![index]);
        self.select_alone(at);
        Ok(())
    }

    /// A pivot table of the selected data (or the block around the active
    /// cell) on a new sheet, its first column of text on the rows and its
    /// first of numbers summed, for the tests that need one laid out.
    #[cfg(test)]
    pub fn insert_pivot_table(&mut self) -> Result<(), String> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS.to_owned());
        }
        let source = self.pivot_source_text();
        use zcel_core::{CellValue, DataField};
        let numeric: Vec<bool> = match self.range_named(&source) {
            Some((sheet, r)) => (r.start.col..=r.end.col)
                .map(|col| {
                    matches!(
                        self.book.get(sheet, CellRef::new(r.start.row + 1, col)),
                        Some(CellValue::Number(_))
                    )
                })
                .collect(),
            None => Vec::new(),
        };
        let row = numeric.iter().position(|n| !n).unwrap_or(0);
        let value = numeric.iter().enumerate().position(|(i, n)| *n && i != row);
        self.make_pivot_table(&source, None, |p| {
            p.rows = vec![row];
            p.data = value
                .map(|field| DataField {
                    field,
                    name: format!("Sum of {}", p.fields[field].name),
                    function: Aggregate::Sum,
                    ..Default::default()
                })
                .into_iter()
                .collect();
        })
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
        self.work_out_with_timelines(snapshot, vec![index])
    }

    /// Works out the pivot tables `which` again after a change to the first,
    /// with those that share its timelines, whose dates follow it, as one
    /// undoable step since `snapshot`. Refused, everything is as it was.
    fn work_out_with_timelines(
        &mut self,
        snapshot: PivotSnapshot,
        mut which: Vec<usize>,
    ) -> Result<(), String> {
        let index = which[0];
        if let Some(before) = snapshot.tables().get(index).cloned() {
            for other in self.book.follow_timelines(index, &before) {
                if !which.contains(&other) {
                    which.push(other);
                }
            }
        }
        if which.len() > 1 && !self.pivots_open(&which[1..]) {
            self.book.restore_pivots(snapshot);
            return Ok(());
        }
        let mut undo = Vec::new();
        for &at in &which {
            match self.book.refresh_pivot(at) {
                Ok(before) => undo.push(before),
                Err(e) => {
                    for before in undo.iter().rev() {
                        self.book.restore_inputs(before);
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
        self.record_pivots(snapshot, edits, self.undo.len(), which);
        Ok(())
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
        if !others.is_empty()
            && let Err(e) = self.pivot_cache_open(index)
        {
            self.book.restore_pivots(snapshot);
            return Err(e);
        }
        let which = std::iter::once(index).chain(others).collect();
        self.work_out_with_timelines(snapshot, which)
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
        // Labels picked with Ctrl+click are several areas.
        let mut picks = Vec::new();
        for area in self.areas() {
            for pick in self.book.pivot_labels_in(index, area) {
                if !picks.contains(&pick) {
                    picks.push(pick);
                }
            }
        }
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

    /// The value field the active cell shows a value of, by table and by
    /// place among its value fields; elsewhere in the table, its first.
    pub fn active_pivot_value(&self) -> Option<(usize, usize)> {
        let index = self.active_pivot()?;
        let pivot = &self.book.pivot_tables()[index];
        if pivot.data.is_empty() {
            return None;
        }
        let start = pivot.range.start;
        let body = zcel_core::formula::PivotBody {
            lines: &pivot.lines,
            columns: &pivot.columns,
            line_keys: &pivot.line_keys,
            column_keys: &pivot.column_keys,
        };
        let line = self.active.row.checked_sub(start.row + pivot.header_rows);
        let column = self.active.col.checked_sub(start.col + pivot.label_cols);
        let at = line.zip(column).and_then(|(l, c)| {
            zcel_core::formula::pivot_data_at(pivot, &body, l as usize, c as usize)
        });
        Some((index, at.unwrap_or(0)))
    }

    /// Why `name` cannot be what pivot table `index` calls a field, when
    /// another of its fields has that name already (`but` is the place
    /// among them of the one being named).
    fn pivot_name_taken(&self, index: usize, name: &str, but: PivotName) -> Result<(), String> {
        let pivot = &self.book.pivot_tables()[index];
        if name.trim().is_empty() {
            return Err("The PivotTable field name is not valid.".to_owned());
        }
        let same = |other: &str| other.trim().eq_ignore_ascii_case(name.trim());
        let field =
            pivot.fields.iter().enumerate().any(|(i, f)| {
                but != PivotName::Field(i) && (same(f.shown_name()) || same(&f.name))
            });
        let value = pivot
            .data
            .iter()
            .enumerate()
            .any(|(i, d)| but != PivotName::Value(i) && same(&d.name));
        if field || value {
            return Err("PivotTable field name already exists.".to_owned());
        }
        Ok(())
    }

    /// Sets a value field up as Value Field Settings has it: its name,
    /// how it sums up and shows its records, and the number format they
    /// show in, in one step.
    pub fn set_pivot_value(
        &mut self,
        index: usize,
        data: usize,
        set: ValueSettings,
    ) -> Result<(), String> {
        let pivot = self
            .book
            .pivot_tables()
            .get(index)
            .ok_or("There is no such PivotTable")?;
        let field = pivot.data.get(data).ok_or("There is no such value field")?;
        if set.show_as.0.needs_field() && pivot.fields.get(set.show_as.1).is_none() {
            return Err("Pick the base field".to_owned());
        }
        let name = set.name.trim().to_owned();
        if name != field.name {
            self.pivot_name_taken(index, &name, PivotName::Value(data))?;
        }
        self.arrange_pivot(index, |p| {
            let d = &mut p.data[data];
            d.function = set.function;
            d.name = name;
            let (show_as, base_field, base_item) = set.show_as;
            d.set_show_as(show_as, base_field, base_item);
            if let Some(code) = set.format {
                let general = code.trim().is_empty() || code.eq_ignore_ascii_case("general");
                // The file's own id for the code is found when it is saved.
                d.num_fmt = (!general).then_some(PivotNumFmt {
                    id: 164,
                    code: Some(code),
                });
            }
        })
    }

    /// Lets through filter field `field` of pivot table `index` what
    /// `choice` says, as one undoable step.
    pub fn set_pivot_filter(
        &mut self,
        index: usize,
        field: usize,
        choice: FilterChoice,
    ) -> Result<(), String> {
        let listed = self
            .book
            .pivot_tables()
            .get(index)
            .is_some_and(|p| p.filters.iter().any(|(f, _)| *f == field));
        if !listed {
            return Err("There is no such report filter".to_owned());
        }
        self.arrange_pivot(index, |p| {
            let (item, multiple, hidden) = match choice {
                FilterChoice::All => (None, false, Vec::new()),
                FilterChoice::One(item) => (Some(item), false, Vec::new()),
                FilterChoice::Several { hidden } => (None, true, hidden),
            };
            if let Some(filter) = p.filters.iter_mut().find(|(f, _)| *f == field) {
                filter.1 = item;
            }
            let f = &mut p.fields[field];
            (f.multiple, f.hidden) = (multiple, hidden);
        })
    }

    /// PivotTable Options: the table's name and what `options` says, in
    /// one step.
    pub fn set_pivot_options(
        &mut self,
        index: usize,
        name: &str,
        options: PivotChoices,
    ) -> Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err("PivotTable report name is not valid.".to_owned());
        }
        let tables = self.book.pivot_tables();
        let sheet = tables
            .get(index)
            .ok_or("There is no such PivotTable")?
            .sheet;
        // A sheet's tables each have a name of their own, as in Excel.
        let taken = tables
            .iter()
            .enumerate()
            .any(|(i, p)| i != index && p.sheet == sheet && p.name.eq_ignore_ascii_case(&name));
        if taken {
            return Err(
                "A PivotTable report with that name already exists on the destination sheet."
                    .to_owned(),
            );
        }
        let pivot = &self.book.pivot_tables()[index];
        if pivot.name == name && PivotChoices::of(pivot) == options {
            return Ok(());
        }
        if options.more.print_titles
            && !pivot.options.print_titles
            && self.book.pivot_titles_taken(index)
        {
            return Err(
                "Another PivotTable on this sheet already sets its print titles.".to_owned(),
            );
        }
        // Whether the data is saved with the file is not changed while a
        // table of it is on a protected sheet, as in Excel.
        if options.more.save_data != pivot.options.save_data {
            self.pivot_cache_open(index)?;
        }
        self.change_pivot(index, |book| {
            // When its cache is refreshed, and what it keeps, is every
            // table's reading it.
            for other in book.pivots_sharing_cache(index) {
                let p = &book.pivot_tables()[other];
                let more = p.options.with_cache_of(&options.more);
                if p.refresh_on_open != options.refresh_on_open || p.options != more {
                    book.arrange_pivot(other, |p| {
                        p.refresh_on_open = options.refresh_on_open;
                        p.options = more;
                    });
                }
            }
            book.arrange_pivot(index, |p| {
                p.name = name;
                options.put_on(p);
            });
            Ok(())
        })
    }

    /// Clears the pivot table at the active cell (Clear All): its fields
    /// come off it, as one undoable step.
    pub fn clear_pivot(&mut self) -> Result<(), String> {
        let of_chart = self.chart_pivot().is_some();
        let index = self
            .pivot_in_hand()
            .ok_or("Select a cell in a PivotTable first")?;
        self.pivot_cache_open(index)?;
        self.change_pivot(index, |book| {
            book.clear_pivot(index);
            Ok(())
        })?;
        // The active cell may have been on a filter that went.
        if !of_chart && self.active_pivot() != Some(index) {
            self.select_alone(self.book.pivot_tables()[index].range.start);
        }
        Ok(())
    }

    /// Takes the filters of the pivot table at the active cell off (Clear
    /// Filters), as one undoable step.
    pub fn clear_pivot_filters(&mut self) -> Result<(), String> {
        let index = self
            .pivot_in_hand()
            .ok_or("Select a cell in a PivotTable first")?;
        self.change_pivot(index, |book| {
            book.clear_pivot_filters(index);
            Ok(())
        })
    }

    /// Selects `part` of the pivot table at the active cell.
    pub fn select_pivot_part(&mut self, part: PivotPart) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        let areas = self.book.pivot_tables()[index].part_areas(part);
        if let Some(area) = areas.last() {
            self.select_areas(areas.clone(), area.start);
        }
        Ok(())
    }

    /// Where Move PivotTable proposes the table stays: its first cell.
    pub fn pivot_location_text(&self, index: usize) -> String {
        let pivot = &self.book.pivot_tables()[index];
        self.written_range(pivot.sheet, CellRange::single(pivot.range.start))
    }

    /// Moves pivot table `index` to the cell `place` names, or with none
    /// to a new sheet before its own, as one undoable step that leaves it
    /// selected.
    pub fn move_pivot(&mut self, index: usize, place: Option<&str>) -> Result<(), String> {
        const BAD: &str = "Reference isn\u{2019}t valid.";
        if !self.commit() {
            return Ok(());
        }
        let from = self
            .book
            .pivot_tables()
            .get(index)
            .ok_or("There is no such PivotTable")?
            .sheet;
        let place = match place {
            Some(text) => {
                let (sheet, range) = self.range_named(text).ok_or(BAD)?;
                Some((sheet, range.start))
            }
            None => None,
        };
        let sheets = [Some(from), place.map(|(sheet, _)| sheet)];
        if (sheets.iter().flatten()).any(|s| self.book.active_protection(*s).is_some()) {
            return Err("The sheet is protected.".to_owned());
        }
        let (undo_len, shown) = (self.undo.len(), self.sheet);
        let (sheet, at) = match place {
            Some(place) => place,
            None => {
                self.switch_sheet(from);
                self.as_part(Self::add_sheet);
                if self.undo.len() == undo_len {
                    self.switch_sheet(shown);
                    return Err("A sheet for the PivotTable could not be added".to_owned());
                }
                if let Some(at) = self.book.sheet_ids().iter().position(|s| *s == from) {
                    self.book.move_sheet(self.sheet, at);
                }
                (self.sheet, CellRef::new(2, 0))
            }
        };
        let snapshot = self.book.pivot_snapshot_with(sheet);
        let edits = match self.book.move_pivot(index, sheet, at) {
            Ok(edits) => edits,
            Err(e) => {
                if place.is_none() {
                    self.undo();
                }
                return Err(e.to_string());
            }
        };
        self.switch_sheet(sheet);
        // Its columns keep their widths, as in Excel.
        self.record_pivots(snapshot, edits, undo_len, Vec::new());
        self.select_pivot_whole(index);
        Ok(())
    }

    fn select_pivot_whole(&mut self, index: usize) {
        let areas = self.book.pivot_tables()[index].part_areas(PivotPart::Entire);
        if let Some(first) = areas.first() {
            self.select_areas(areas.clone(), first.start);
        }
    }

    /// The data pivot table `index` reads, as Change PivotTable Data
    /// Source writes it.
    pub fn pivot_data_text(&self, index: usize) -> String {
        let pivot = &self.book.pivot_tables()[index];
        if let Some(book) = &pivot.source.book {
            let sheet = pivot.source.sheet.as_deref().unwrap_or_default();
            return match (&pivot.source.name, pivot.source.range) {
                (None, Some(range)) => format!("'[{book}]{sheet}'!{range}"),
                (name, _) => format!("'{book}'!{}", name.as_deref().unwrap_or_default()),
            };
        }
        if let Some(name) = &pivot.source.name {
            return name.clone();
        }
        match self.book.pivot_source_cells(&pivot.source, pivot.sheet) {
            Some((sheet, range)) => self.written_range(sheet, range),
            None => String::new(),
        }
    }

    /// Has pivot table `index` read the data `source` names, a range, a
    /// table or a defined name, as one undoable step.
    pub fn change_pivot_source(&mut self, index: usize, source: &str) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        if index < self.book.pivot_tables().len() && source == self.pivot_data_text(index) {
            return Ok(());
        }
        let source = self.source_named(source);
        let pivot = self
            .book
            .pivot_tables()
            .get(index)
            .ok_or("There is no such PivotTable")?;
        // The same data again is no change, and leaves the cache.
        let cells = |s: &PivotSource| self.book.pivot_source_cells(s, pivot.sheet);
        if cells(&source).is_some()
            && cells(&source) == cells(&pivot.source)
            && source.name.is_none() == pivot.source.name.is_none()
        {
            return Ok(());
        }
        self.change_pivot(index, |book| book.change_pivot_source(index, source))
    }

    /// The source `text` names.
    pub(super) fn source_named(&self, text: &str) -> PivotSource {
        match self.range_named(text) {
            Some((sheet, range)) => PivotSource {
                book: None,
                sheet: Some(self.book.sheet_name(sheet).to_owned()),
                range: Some(range),
                name: None,
            },
            None => PivotSource {
                book: None,
                sheet: None,
                range: None,
                name: Some(text.trim().trim_start_matches('=').to_owned()),
            },
        }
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
        // On a report filter above the table, its field.
        let named = |c: CellRef| c.row == at.row && (c.col == at.col || c.col == at.col + 1);
        let filters = pivot.filter_cells();
        if let Some((_, field)) = filters.iter().find(|(c, _)| named(*c)) {
            return Some((index, *field));
        }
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
                    Some(PivotLine::Item { level } | PivotLine::Subtotal { level, .. })
                        if pivot.label_place(usize::from(*level)).map(|(c, _)| c) == Some(col) =>
                    {
                        field(rows.get(usize::from(*level)))
                    }
                    _ => level_in(col).and_then(|l| field(rows.get(l))),
                }
            } else {
                level_in(col).and_then(|l| field(rows.get(l)))
            }
        } else if row < pivot.caption_rows() && pivot.header_rows > 1 {
            // The fields' names across the top, outside the compact form.
            field(cols.get((col - pivot.label_cols) as usize)).or_else(|| field(cols.first()))
        } else if row >= pivot.caption_rows() && row < pivot.header_rows {
            field(cols.get((row - pivot.caption_rows()) as usize))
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
        name: Option<&str>,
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
        let name = name.map(str::trim);
        if let Some(name) = name
            && name != self.book.pivot_tables()[index].fields[field].shown_name()
        {
            self.pivot_name_taken(index, name, PivotName::Field(field))?;
        }
        self.arrange_pivot(index, |p| {
            let f = &mut p.fields[field];
            if let Some(name) = name {
                f.caption = (name != f.name).then(|| name.to_owned());
            }
            f.set_field_layout(layout);
        })
    }

    /// Whether the pivot table at the active cell has `option` of its
    /// style on; `None` away from one.
    pub fn pivot_style_option(&self, option: PivotStyleOption) -> Option<bool> {
        let index = self.active_pivot()?;
        let mut style = self.book.pivot_tables()[index].style.clone();
        Some(*option.of(&mut style))
    }

    /// Turns an option of the style of the pivot table at the active cell
    /// on or off, as one undoable step.
    pub fn toggle_pivot_style_option(&mut self, option: PivotStyleOption) -> Result<(), String> {
        self.restyle_pivot(|style| *option.of(style) ^= true)
    }

    /// Gives the pivot table at the active cell the style `name`, or none,
    /// as one undoable step.
    pub fn set_pivot_style(&mut self, name: Option<&str>) -> Result<(), String> {
        self.restyle_pivot(|style| style.name = name.map(str::to_owned))
    }

    /// Changes how the pivot table at the active cell is styled. Its cells
    /// are not worked out again, as in Excel.
    fn restyle_pivot(&mut self, change: impl FnOnce(&mut PivotStyleInfo)) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        let protection = self.book.active_protection(self.sheet);
        if protection.is_some_and(|p| !p.pivot_tables) {
            return Err("The sheet is protected.".to_owned());
        }
        let mut style = self.book.pivot_tables()[index].style.clone();
        change(&mut style);
        let snapshot = self.book.pivot_snapshot();
        if self.book.set_pivot_style(index, style) {
            self.record_pivots(snapshot, Vec::new(), self.undo.len(), Vec::new());
        }
        Ok(())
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
        let (drawings, steps) = (DrawingStep::capture(self), self.undo.len());
        let refusals = self.refusal_count();
        self.book.remove_pivot_table(index);
        self.record_pivots(snapshot, Vec::new(), steps, Vec::new());
        if self.refusal_count() == refusals {
            // What its slicers keep showing goes back with it.
            self.record_drawings_since(drawings, steps);
        } else {
            drawings.restore(&mut self.book);
        }
        Ok(())
    }

    /// The step that puts the pivot tables back as in `before`, if they
    /// have changed.
    pub(super) fn pivot_step_from(&self, before: PivotSnapshot) -> Option<PivotStep> {
        (self.book.pivot_snapshot() != before).then(|| PivotStep {
            tables: before,
            widths: Vec::new(),
        })
    }

    /// Makes a change to pivot tables (from `before`, with the cells to
    /// put back) undoable: as part of the step pushed since the undo
    /// stack was `undo_len` long, or as a step of its own. The columns of
    /// the tables `refreshed` are fitted next (see
    /// [`GridState::fit_pivots`]).
    pub(super) fn record_pivots(
        &mut self,
        before: PivotSnapshot,
        edits: Vec<(zcel_core::SheetId, CellRef, zcel_core::CellInput)>,
        undo_len: usize,
        refreshed: Vec<usize>,
    ) {
        if self.book.pivot_snapshot() == before && edits.is_empty() {
            return;
        }
        let step = PivotStep {
            tables: before,
            widths: Vec::new(),
        };
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.pivots = Some(step);
            change.edits.extend(edits);
            self.pivots_to_fit = refreshed;
            return;
        }
        self.revision += 1;
        let steps = self.undo.len();
        self.push_change(Change {
            edits,
            pivots: Some(step),
            ..Change::at(self.view())
        });
        // A change protection refused was put back: there is nothing to
        // fit, and the last step is another's.
        if self.undo.len() > steps {
            self.pivots_to_fit = refreshed;
        }
    }

    /// Fits the columns of the pivot tables just worked out to what they
    /// show, wider or narrower, as Excel does unless a table's options
    /// say not to; text above or below a table does not count. `measure`
    /// gives a text's width in pixels in a style. The widths join the
    /// table's own undo step. Returns whether there were any to fit.
    pub fn fit_pivots(&mut self, mut measure: impl FnMut(&str, &CellStyle) -> f32) -> bool {
        let details = self.fit_details(&mut measure);
        let tables = self.book.pivot_tables();
        let mut widths: BTreeMap<(SheetId, u32), f32> = BTreeMap::new();
        for index in std::mem::take(&mut self.pivots_to_fit) {
            let Some(p) = tables.get(index).filter(|p| p.autofit) else {
                continue;
            };
            if p.rows.is_empty() && p.cols.is_empty() && p.data.is_empty() {
                continue;
            }
            let filters = p.filter_cells();
            let names = filters
                .iter()
                .map(|(at, _)| CellRef::new(at.row, at.col - 1));
            let cells = self.book.values_in(p.sheet, p.range).map(|(at, _)| at);
            let mut buttons = p.heading_cells();
            buttons.extend(filters.iter().map(|(at, _)| *at));
            for at in cells.chain(names).chain(filters.iter().map(|(at, _)| *at)) {
                let Some(text) = self.book.display(p.sheet, at).filter(|t| !t.is_empty()) else {
                    continue;
                };
                let mut style = self.book.style_at(p.sheet, at);
                if let Some(look) = self.book.pivot_look(p.sheet, at) {
                    zcel_core::under_pivot_look(&mut style, &look);
                }
                let button = match buttons.contains(&at) {
                    true => HEADING_BUTTON * self.zoom,
                    false => 0.,
                };
                let moved = f32::from(style.indent) * INDENT + f32::from(p.button_room(at));
                let width = measure(&text, &style).ceil()
                    + super::CELL_CHROME
                    + 1.
                    + button
                    + moved * self.zoom;
                let widest = widths.entry((p.sheet, at.col)).or_default();
                *widest = widest.max(width);
            }
        }
        if widths.is_empty() {
            return details;
        }
        let mut before = Vec::with_capacity(widths.len());
        for ((sheet, col), width) in widths {
            // The table may be on another sheet than the one shown, which
            // alone may show formulas.
            let width = width * self.formula_widening() / self.book.formula_widening(sheet);
            let chars = self.pixels_to_chars(width.max(super::MIN_COL_WIDTH));
            before.push((sheet, col, self.book.col_width_setting(sheet, col)));
            self.book
                .put_col_width(sheet, col, Some(ColWidth::fitted(chars)));
        }
        if let Some(step) = self.undo.last_mut().and_then(|c| c.pivots.as_mut()) {
            step.widths = before;
        }
        self.resizes += 1;
        self.revision += 1;
        self.origin = self.clamp_origin(self.origin);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, DataField, DateUnit, PivotLayout};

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
    fn page_layout_view_breaks_the_page_after_an_item_that_asks() {
        use zcel_core::{Axis, SheetViewMode};
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        state.book.arrange_pivot(0, |p| {
            p.rows = vec![0, 2];
            p.fields[0].page_break = true;
        });
        state.book.refresh_pivot(0).unwrap();
        let breaks = state.book.pivot_page_breaks(state.sheet());
        assert_eq!(breaks.len(), 1);
        state.set_view_mode(SheetViewMode::PageLayout);
        let axes = state.page_axes().unwrap();
        let second = axes.axis(Axis::Rows).page(1).unwrap();
        assert_eq!(second.first, breaks[0]);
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
    fn a_table_is_styled_a_step_at_a_time() {
        use PivotStyleOption::{BandedRows, RowHeaders};
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        state.select(at("Z99"), false);
        assert_eq!(state.pivot_style_option(BandedRows), None);
        assert!(state.set_pivot_style(None).is_err());
        let i = state.book.pivot_tables()[0].clone();
        state.switch_sheet(i.sheet);
        state.select(i.range.start, false);
        let steps = state.undo.len();
        state.toggle_pivot_style_option(BandedRows).unwrap();
        state.toggle_pivot_style_option(RowHeaders).unwrap();
        state.set_pivot_style(Some("PivotStyleDark3")).unwrap();
        state.set_pivot_style(Some("PivotStyleDark3")).unwrap();
        assert_eq!(state.undo.len(), steps + 3, "the same style is no step");
        let style = |s: &GridState| s.book.pivot_tables()[0].style.clone();
        assert_eq!(style(&state).name.as_deref(), Some("PivotStyleDark3"));
        assert_eq!(state.pivot_style_option(BandedRows), Some(true));
        assert_eq!(state.pivot_style_option(RowHeaders), Some(false));
        for _ in 0..3 {
            state.undo();
        }
        assert_eq!(style(&state), i.style);
        state.redo();
        assert_eq!(state.pivot_style_option(BandedRows), Some(true));
        state.set_pivot_style(None).unwrap();
        assert_eq!(style(&state).name, None);
    }

    #[test]
    fn a_table_set_to_be_is_refreshed_on_opening_and_the_options_are_put_on() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let choices = PivotChoices {
            classic: true,
            refresh_on_open: true,
            ..PivotChoices::of(&state.book.pivot_tables()[0])
        };
        let steps = state.undo.len();
        state
            .set_pivot_options(0, "PivotTable1", choices.clone())
            .unwrap();
        state.set_pivot_options(0, "PivotTable1", choices).unwrap();
        assert_eq!(state.undo.len(), steps + 1, "nothing changed twice");
        assert_eq!(
            (shown(&state, "A3"), shown(&state, "B4")),
            ("Sum of Amount".into(), "Total".into())
        );
        assert_eq!(
            state.book.pivot_tables()[0].layout(),
            Some(PivotLayout::Tabular)
        );

        // The data changed since, and the book opened anew.
        let data = state.book.sheet_by_name("Sheet1").unwrap();
        state.book.set_input(data, at("B2"), "100").unwrap();
        let mut opened = GridState::new(state.book.clone());
        opened.switch_sheet(state.sheet());
        assert_eq!(shown(&opened, "B7"), "35");
        assert!(opened.refresh_pivots_on_open().is_empty());
        assert_eq!(shown(&opened, "B7"), "125");
        assert_eq!((opened.revision(), opened.undo.len()), (0, 0));

        // One whose place is taken stays as it was, and says so.
        let mut book = state.book.clone();
        let sheet = state.sheet();
        book.set_input(data, at("A5"), "East").unwrap();
        book.arrange_pivot(0, |p| {
            p.source.range = Some(CellRange::new(at("A1"), at("C5")));
        });
        book.set_input(sheet, at("A8"), "note").unwrap();
        let mut opened = GridState::new(book);
        let kept = opened.refresh_pivots_on_open();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].contains("PivotTable1"), "{kept:?}");
        opened.switch_sheet(sheet);
        assert_eq!(shown(&opened, "B7"), "35");
    }

    #[test]
    fn the_other_options_are_one_step_and_the_caches_are_every_tables() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let sheet = state.sheet();
        let plain = PivotChoices::of(&state.book.pivot_tables()[0]);
        let mut choices = plain.clone();
        choices.more.merge_labels = true;
        choices.more.print_titles = true;
        choices.more.show_details = false;
        choices.more.retain_items = Some(0);
        let steps = state.undo.len();
        state
            .set_pivot_options(0, "PivotTable1", choices.clone())
            .unwrap();
        assert_eq!(state.undo.len(), steps + 1);
        assert_eq!(PivotChoices::of(&state.book.pivot_tables()[0]), choices);
        assert!(state.book.page_setup(sheet).title_rows.is_some());
        state.undo();
        assert_eq!(PivotChoices::of(&state.book.pivot_tables()[0]), plain);
        assert!(state.book.page_setup(sheet).title_rows.is_none());
        state.redo();
        assert!(state.book.page_setup(sheet).title_rows.is_some());

        // A value is not asked for its records now.
        state.select(state.book.pivot_tables()[0].range.end, false);
        assert!(state.at_pivot_value());
        assert!(state.show_pivot_details().is_err());

        // Another table of the sheet has no titles of its own.
        let mut other = state.book.pivot_tables()[0].clone();
        other.name = "Other".to_owned();
        other.options = PivotOptions::default();
        other.range = CellRange::new(at("J3"), at("K6"));
        state.book.add_pivot_table(other);
        let refused = state.set_pivot_options(1, "Other", choices);
        assert!(refused.unwrap_err().contains("print titles"));
    }

    #[test]
    fn a_table_is_moved_cleared_selected_and_given_other_data() {
        let mut state = state();
        let data = state.sheet();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let sheet = state.sheet();
        let first = |s: &GridState| s.book.pivot_tables()[0].range.to_string();

        // To another cell, and back by undo; the table is left selected.
        assert_eq!(state.pivot_location_text(0), "Sheet2!$A$3");
        state.move_pivot(0, Some("Sheet2!$C$5")).unwrap();
        assert_eq!(first(&state), "C5:D8");
        assert_eq!(state.selection().to_string(), "C5:D8");
        assert_eq!(
            (shown(&state, "A3"), shown(&state, "D8")),
            (String::new(), "35".into())
        );
        state.undo();
        assert_eq!(
            (first(&state), shown(&state, "B6")),
            ("A3:B6".into(), "35".into())
        );
        assert_eq!(shown(&state, "D8"), "");
        state.redo();
        assert_eq!(
            (first(&state), shown(&state, "D8")),
            ("C5:D8".into(), "35".into())
        );
        state.undo();

        // To a new sheet, which goes with the move undone.
        let steps = state.undo.len();
        state.move_pivot(0, None).unwrap();
        assert_eq!(state.undo.len(), steps + 1);
        assert_eq!(
            (state.book.sheet_count(), first(&state)),
            (3, "A3:B6".into())
        );
        assert_ne!(state.sheet(), sheet);
        assert_eq!(shown(&state, "B6"), "35");
        state.undo();
        assert_eq!(
            (state.book.sheet_count(), state.book.pivot_tables()[0].sheet),
            (2, sheet)
        );
        assert_eq!(state.sheet(), sheet);
        assert_eq!(shown(&state, "B6"), "35");
        // Onto the data, or nowhere, it does not go.
        assert!(state.move_pivot(0, Some("Sheet1!A1")).is_err());
        assert!(state.move_pivot(0, Some("nowhere")).is_err());
        assert_eq!(first(&state), "A3:B6");

        // Its parts.
        state.select(at("A4"), false);
        for (part, cells) in [(PivotPart::Values, "B4:B6"), (PivotPart::Entire, "A3:B6")] {
            state.select_pivot_part(part).unwrap();
            assert_eq!(state.selection().to_string(), cells);
        }
        state.select_pivot_part(PivotPart::Labels).unwrap();
        let areas: Vec<String> = state.areas().iter().map(ToString::to_string).collect();
        assert_eq!(areas, ["A3:A6", "B3"]);

        // Other data: fewer rows, then a table by its name.
        assert_eq!(state.pivot_data_text(0), "Sheet1!$A$1:$C$4");
        let steps = state.undo.len();
        state.change_pivot_source(0, "Sheet1!$A$1:$C$4").unwrap();
        assert_eq!(state.undo.len(), steps, "the same data is no step");
        state.change_pivot_source(0, "Sheet1!$A$1:$C$3").unwrap();
        assert_eq!(shown(&state, "B6"), "30");
        assert!(state.change_pivot_source(0, "Sheet1!$A$1:$C$1").is_err());
        assert!(state.change_pivot_source(0, "none").is_err());
        assert_eq!(shown(&state, "B6"), "30");
        state.undo();
        assert_eq!(shown(&state, "B6"), "35");
        assert_eq!(state.pivot_data_text(0), "Sheet1!$A$1:$C$4");

        state.select(at("A4"), false);
        state.clear_pivot().unwrap();
        assert!(state.book.pivot_tables()[0].has_no_fields());
        assert_eq!(
            (first(&state), shown(&state, "A4")),
            ("A3:C20".into(), String::new())
        );
        state.undo();
        assert_eq!(
            (first(&state), shown(&state, "B6")),
            ("A3:B6".into(), "35".into())
        );
        state.switch_sheet(data);
        assert!(state.clear_pivot().is_err());
    }

    #[test]
    fn a_table_on_a_new_sheet_comes_back_whole_by_redo() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let whole = |s: &GridState| {
            let p = &s.book.pivot_tables()[0];
            let (from, to) = (p.range.start, p.range.end);
            let cells: Vec<String> = (from.row..=to.row)
                .flat_map(|row| (from.col..=to.col).map(move |col| CellRef::new(row, col)))
                .map(|c| s.book.display(p.sheet, c).unwrap_or_default())
                .collect();
            (s.book.sheet_count(), p.range.to_string(), cells)
        };
        state.fit_pivots(|text, _| text.len() as f32 * 9.);
        let (made, width) = (whole(&state), state.col_width(0));
        state.undo();
        state.redo();
        assert_eq!(whole(&state), made);
        assert_eq!(state.col_width(0), width);

        state.move_pivot(0, None).unwrap();
        let moved = whole(&state);
        assert_eq!(moved.2, made.2);
        state.undo();
        assert_eq!(whole(&state), made);
        state.redo();
        assert_eq!(whole(&state), moved);
        assert_eq!(state.active_pivot(), Some(0));
        state.undo();
        state.redo();
        assert_eq!(whole(&state), moved);

        // Over cells of its own, there and back.
        state.move_pivot(0, Some("A4")).unwrap();
        let again = whole(&state);
        assert_eq!(again.2, made.2);
        state.undo();
        assert_eq!(whole(&state), moved);
        assert_eq!(shown(&state, "A7"), "");
        state.redo();
        assert_eq!(whole(&state), again);
        assert_eq!(shown(&state, "A3"), "");
    }

    #[test]
    fn no_command_reaches_a_table_while_sheets_are_grouped() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        state.select(at("B4"), false);
        assert!(state.active_pivot().is_some() && state.at_pivot_value());
        state.group_all_sheets();
        assert!(state.is_grouped());
        assert!(state.active_pivot().is_none() && !state.at_pivot_value());
        assert!(state.refresh_pivot().is_err() && state.show_pivot_details().is_err());
        assert!(state.toggle_pivot_item().is_err() && state.clear_pivot().is_err());
        state.ungroup_sheets();
        assert!(state.active_pivot().is_some());
    }

    #[test]
    fn a_protected_sheet_keeps_its_table_and_its_widths() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_pivot_table().unwrap();
        let mut measure = |text: &str, _: &CellStyle| text.len() as f32 * 9.;
        state.fit_pivots(&mut measure);
        let (sheet, steps) = (state.sheet(), state.undo.len());
        let width = state.col_width(1);
        let protect = |state: &mut GridState, pivot_tables| {
            let protection = zcel_core::SheetProtection {
                pivot_tables,
                ..Default::default()
            };
            state.book.set_sheet_protection(sheet, Some(protection));
        };
        protect(&mut state, false);
        assert!(state.refresh_pivot().is_err());
        assert_eq!(state.refresh_all_pivots(), Ok(0));
        assert!(state.clear_pivot().is_err());
        let _ = state.arrange_pivot(0, |p| p.data[0].name = "A much longer name of it".into());
        assert_eq!(state.book.pivot_tables()[0].data[0].name, "Sum of Amount");
        assert!(!state.fit_pivots(&mut measure));
        assert_eq!((state.undo.len(), state.col_width(1)), (steps, width));
        // Where using pivot tables is let, they are arranged and styled,
        // but not refreshed or cleared.
        protect(&mut state, true);
        assert!(state.refresh_pivot().is_err() && state.clear_pivot().is_err());
        state.set_pivot_style(Some("PivotStyleMedium4")).unwrap();
        state
            .arrange_pivot(0, |p| p.col_grand_totals = false)
            .unwrap();
        assert_eq!(state.undo.len(), steps + 2);
        // So are its options, but for whether its data is saved with the
        // file, which Excel 365 refuses there (`PivotTable.SaveData`).
        let plain = PivotChoices::of(&state.book.pivot_tables()[0]);
        let mut choices = plain.clone();
        choices.more.save_data = false;
        let refused = state.set_pivot_options(0, "PivotTable1", choices.clone());
        assert!(refused.unwrap_err().contains("protected sheet"));
        assert_eq!(PivotChoices::of(&state.book.pivot_tables()[0]), plain);
        choices.more.save_data = true;
        choices.more.merge_labels = true;
        choices.more.retain_items = Some(0);
        state.set_pivot_options(0, "PivotTable1", choices).unwrap();
        assert_eq!(state.undo.len(), steps + 3);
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
            functions: Default::default(),
            page_break: false,
            new_items: false,
        };
        state.set_pivot_field_layout(0, 0, None, layout).unwrap();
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
                None,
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
        assert!(state.set_pivot_field_layout(0, 9, None, layout).is_err());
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
        // Picked one by one with Ctrl+click, they are the same two.
        state.select(at("A6"), false);
        state.add_area(at("A5"));
        assert_eq!(
            state.selected_pivot_labels(),
            Some((0, vec![(1, "Pears".to_owned()), (1, "Apples".to_owned())]))
        );
        state.select(at("A5"), false);
        state.select(at("A6"), true);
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
            .set_pivot_value(
                0,
                0,
                ValueSettings {
                    name: "Sum of Amount".to_owned(),
                    function: Aggregate::Sum,
                    show_as: (ShowAs::PercentOfTotal, 0, BaseItem::default()),
                    format: None,
                },
            )
            .unwrap();
        assert_eq!(shown(&state, "B4"), "85.71%");
        assert_eq!(column(&state, 'B', 9..=9), ["100.00%"]);
        // Counting renames the field; a base field must be there.
        state
            .set_pivot_value(
                0,
                0,
                ValueSettings {
                    name: "Count of Amount".to_owned(),
                    function: Aggregate::Count,
                    show_as: (ShowAs::Normal, 0, BaseItem::default()),
                    format: None,
                },
            )
            .unwrap();
        assert_eq!(shown(&state, "B3"), "Count of Amount");
        assert_eq!(shown(&state, "B4"), "2");
        assert!(
            state
                .set_pivot_value(
                    0,
                    0,
                    ValueSettings {
                        name: "Sum of Amount".to_owned(),
                        function: Aggregate::Sum,
                        show_as: (ShowAs::RunningTotal, 9, BaseItem::default()),
                        format: None,
                    },
                )
                .is_err()
        );
        // A name of its own and a number format; a name taken is refused.
        let named = |name: &str| ValueSettings {
            name: name.to_owned(),
            function: Aggregate::Sum,
            show_as: (ShowAs::Normal, 0, BaseItem::default()),
            format: Some("0.00".to_owned()),
        };
        for taken in ["Region", "amount", " "] {
            let refused = state.set_pivot_value(0, 0, named(taken)).unwrap_err();
            assert!(refused.starts_with("PivotTable field name") || refused.contains("not valid"));
        }
        state.set_pivot_value(0, 0, named("Takings")).unwrap();
        assert_eq!(shown(&state, "B3"), "Takings");
        assert_eq!(shown(&state, "B4"), "30.00");
        state.undo();
        assert_eq!(shown(&state, "B3"), "Count of Amount");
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
    fn create_takes_a_range_a_table_or_a_name_and_makes_an_empty_table() {
        let mut state = state();
        let data = state.sheet();
        // One cell of the data stands for its block.
        state.select(at("B2"), false);
        let source = state.pivot_source_text();
        assert_eq!(source, "Sheet1!$A$1:$C$4");
        state.create_pivot_table(&source, None).unwrap();
        // On a sheet of its own, before the data's, with no fields yet.
        assert_ne!(state.sheet(), data);
        assert_eq!(state.book.sheet_ids()[0], state.sheet());
        assert_eq!(state.active_pivot(), Some(0));
        let pivot = &state.book.pivot_tables()[0];
        assert!(pivot.has_no_fields());
        assert_eq!(pivot.fields.len(), 3);
        assert_eq!(pivot.range, CellRange::new(at("A3"), at("C20")));
        // One step back, and forth.
        state.undo();
        assert_eq!((state.book.sheet_count(), state.sheet()), (1, data));
        assert!(state.book.pivot_tables().is_empty());
        state.redo();
        assert_eq!(state.book.pivot_tables().len(), 1);
        assert_ne!(state.book.sheet_ids()[0], data);
        state.undo();

        // Beside the data, from a cell with none around it.
        state.select(at("H3"), false);
        assert_eq!(state.pivot_source_text(), "");
        assert_eq!(state.pivot_place_text(), "Sheet1!$H$3");
        let place = state.pivot_place_text();
        state.create_pivot_table(" =a1:c4", Some(&place)).unwrap();
        assert_eq!(state.book.sheet_count(), 1);
        assert_eq!(state.book.pivot_tables()[0].range.start, at("H3"));
        state.undo();
        assert!(state.book.pivot_tables().is_empty());

        // The table at the active cell goes by its name.
        state.select(at("B2"), false);
        let range = CellRange::new(at("A1"), at("C4"));
        state.insert_table(range, true).unwrap();
        let name = state.pivot_source_text();
        assert_eq!(name, state.active_table().unwrap().name);
        state.create_pivot_table(&name, None).unwrap();
        assert_eq!(
            state.book.pivot_tables()[0].source.name.as_deref(),
            Some(name.as_str())
        );
    }

    #[test]
    fn create_refuses_what_is_no_list_and_changes_nothing() {
        let mut state = state();
        for (source, place, why) in [
            ("", None, "Data source reference"),
            ("NoSuchName", None, "Data source reference"),
            ("Nowhere!A1:B4", None, "Data source reference"),
            ("A1:C1", None, "two rows"),
            ("A1:D4", None, "field name is not valid"),
            ("A1:C4", Some("what"), "location"),
            ("A1:C4", Some("B2"), "overwrite"),
        ] {
            let refused = state.create_pivot_table(source, place).unwrap_err();
            assert!(refused.contains(why), "{source}: {refused}");
            assert_eq!(state.book.sheet_count(), 1);
            assert!(state.book.pivot_tables().is_empty());
        }
    }

    #[test]
    fn a_field_is_renamed_a_filter_chosen_and_the_options_set_a_step_each() {
        let mut state = sales();
        let layout = state.book.pivot_tables()[0].fields[0].field_layout();
        // A name of its own; another field's, or a value field's, is not.
        for taken in ["Product", "Sum of Amount", ""] {
            let refused = state.set_pivot_field_layout(0, 0, Some(taken), layout);
            assert!(refused.is_err(), "{taken}");
        }
        state
            .set_pivot_field_layout(0, 0, Some("Area"), layout)
            .unwrap();
        let field = &state.book.pivot_tables()[0].fields[0];
        assert_eq!(
            (field.name.as_str(), field.shown_name()),
            ("Region", "Area")
        );
        state
            .set_pivot_field_layout(0, 0, Some("Region"), layout)
            .unwrap();
        assert_eq!(state.book.pivot_tables()[0].fields[0].caption, None);
        state.undo();

        // Its region a report filter: one item, several, and all.
        state
            .arrange_pivot(0, |p| {
                p.rows = vec![1];
                p.filters = vec![(0, None)];
            })
            .unwrap();
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(pivot.filter_cells(), [(at("B1"), 0)]);
        for (cell, inside) in [("A1", true), ("B1", true), ("C1", false), ("A2", false)] {
            state.select(at(cell), false);
            assert_eq!(state.active_pivot().is_some(), inside, "{cell}");
        }
        assert_eq!(shown(&state, "A1"), "Area");
        let total = |state: &GridState| {
            let end = state.book.pivot_tables()[0].range.end;
            state.book.display(state.sheet(), end).unwrap()
        };
        assert_eq!(total(&state), "35");
        for (choice, cell, sum) in [
            (FilterChoice::One("North".into()), "North", "30"),
            (
                FilterChoice::Several {
                    hidden: vec!["North".into()],
                },
                "South",
                "5",
            ),
            (FilterChoice::All, "(All)", "35"),
        ] {
            let out = choice != FilterChoice::All;
            state.set_pivot_filter(0, 0, choice).unwrap();
            assert_eq!(
                (shown(&state, "B1").as_str(), total(&state).as_str()),
                (cell, sum)
            );
            assert_eq!(state.book.pivot_tables()[0].filters_out(0), out);
        }
        state.undo();
        assert_eq!(total(&state), "5");
        assert!(state.set_pivot_filter(0, 1, FilterChoice::All).is_err());

        // PivotTable Options: the name and the grand totals together.
        let choices = PivotChoices::of(&state.book.pivot_tables()[0]);
        assert!(state.set_pivot_options(0, " ", choices.clone()).is_err());
        state
            .set_pivot_options(
                0,
                "Takings",
                PivotChoices {
                    col_totals: false,
                    ..choices
                },
            )
            .unwrap();
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(pivot.name, "Takings");
        assert!(pivot.row_grand_totals && !pivot.col_grand_totals);
        state.undo();
        assert_eq!(state.book.pivot_tables()[0].name, "PivotTable1");
    }

    #[test]
    fn the_value_field_of_the_active_cell_is_found() {
        let mut state = sales();
        state
            .arrange_pivot(0, |p| {
                let mut count = p.data[0].clone();
                count.name = "Count of Amount".to_owned();
                count.function = Aggregate::Count;
                p.data.push(count);
            })
            .unwrap();
        for (cell, data) in [("A4", 0), ("B4", 0), ("C4", 1), ("C9", 1), ("B9", 0)] {
            state.select(at(cell), false);
            assert_eq!(state.active_pivot_value(), Some((0, data)), "{cell}");
        }
        // Down the rows, where a total has a line for each.
        state
            .arrange_pivot(0, |p| {
                p.data_on_rows = true;
                p.rows = vec![0];
            })
            .unwrap();
        let end = state.book.pivot_tables()[0].range.end;
        for (row, data) in [(end.row - 1, 0), (end.row, 1)] {
            state.select(CellRef::new(row, end.col), false);
            assert_eq!(state.active_pivot_value(), Some((0, data)), "row {row}");
        }
    }

    /// Excel keeps half the width while the table's sheet shows formulas,
    /// and the whole of it when only another sheet does.
    #[test]
    fn a_refresh_fits_by_the_tables_own_sheet() {
        let mut state = state();
        let data = state.sheet();
        state.select(at("A1"), false);
        state.insert_pivot_table().unwrap();
        let on = state.sheet();
        assert_ne!(on, data);
        let measure = |text: &str, _: &CellStyle| text.chars().count() as f32 * 10.;
        let fitted = |state: &mut GridState, totals: bool| {
            state
                .arrange_pivot(0, |p| p.col_grand_totals = totals)
                .unwrap();
            assert!(state.fit_pivots(measure));
            let col = state.book.pivot_tables()[0].range.start.col;
            state.book.col_width(on, col).unwrap()
        };
        let plain = fitted(&mut state, false);
        // Only the sheet shown shows formulas.
        state.book.set_show_formulas(data, true);
        state.switch_sheet(data);
        assert_eq!(fitted(&mut state, true), plain);
        // Only the table's does.
        state.book.set_show_formulas(data, false);
        state.book.set_show_formulas(on, true);
        let half = fitted(&mut state, false);
        assert!((half - plain / 2.).abs() < 0.2, "{half} {plain}");
        state.switch_sheet(on);
        assert_eq!(fitted(&mut state, true), half);
    }

    #[test]
    fn a_refresh_fits_the_columns_the_table_covers() {
        let mut state = state();
        state.select(at("A1"), false);
        state.insert_pivot_table().unwrap();
        let measure = |text: &str, _: &CellStyle| text.chars().count() as f32 * 10.;
        assert!(state.fit_pivots(measure));
        assert!(!state.fit_pivots(measure), "once for each refresh");
        let range = state.book.pivot_tables()[0].range;
        let (labels, after) = (range.start.col, range.end.col + 1);
        // "Grand Total", the widest in its column, or the heading with its
        // button.
        let fitted = state.col_width(labels);
        let heading = 10. * 10. + HEADING_BUTTON + super::super::CELL_CHROME + 1.;
        assert!((fitted - heading).abs() <= 1., "{fitted} {heading}");
        assert_eq!(state.col_width_setting(after), None);

        // Text under the table does not count, and a width set by hand
        // goes at the next refresh; undo brings it back.
        state.select(CellRef::new(range.end.row + 3, labels), false);
        state.type_text("a long remark under the table, not part of it");
        assert!(state.commit());
        state.set_col_width(labels, 300.);
        let by_hand = state.col_width(labels);
        let total = |on| move |p: &mut PivotTable| p.col_grand_totals = on;
        state.arrange_pivot(0, total(false)).unwrap();
        assert!(state.fit_pivots(measure));
        assert_eq!(state.col_width(labels), fitted);
        state.undo();
        assert_eq!(state.col_width(labels), by_hand);
        state.redo();
        assert_eq!(state.col_width(labels), fitted);

        // Autofit column widths on update, off.
        state.set_col_width(labels, 300.);
        state
            .set_pivot_options(
                0,
                "PivotTable1",
                PivotChoices {
                    autofit: false,
                    ..PivotChoices::of(&state.book.pivot_tables()[0])
                },
            )
            .unwrap();
        assert!(!state.fit_pivots(measure));
        assert_eq!(state.col_width(labels), by_hand);
    }
}
