//! Sorting and filtering the current sheet, each as one undoable step.

use zcel_core::{
    AutoFilter, CellRange, CellRef, CellValue, Color, ColumnFilter, FilterScope, FilterSnapshot,
    IconLook, IconStyle, LookPart, NumberFormat, SheetId, SortBy, SortCondition, SortError,
    SortKey, SortState, SortUndo, column_name,
};

/// What a filtered column mostly holds, which decides the conditions its
/// menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Number,
    Text,
    Date,
}

use super::{Change, GridState, PasteSpecial, PasteWhat};

/// What the cells of a sort level show that they can be sorted by.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SortLooks {
    pub fills: Vec<Color>,
    pub fonts: Vec<Color>,
    pub icons: Vec<zcel_core::IconLook>,
}

/// Reversing a sort or a filter change.
#[derive(Debug, Clone)]
pub(super) enum DataStep {
    /// Put the rows back as they were before the sort, and what the filter
    /// sorted said of it.
    UndoSort(SortUndo, Option<Box<FilterSort>>),
    /// Sort again.
    RedoSort(SheetId, CellRange, Vec<SortKey>, Option<Box<FilterSort>>),
    /// Put back the sheet's filter and hidden rows.
    Filter(SheetId, FilterSnapshot),
    /// Put back the book's tables, and a sheet's filter and hidden rows.
    Tables(Box<super::tables::TablesUndo>),
}

/// What a filter remembers of how its data is sorted, before or after a
/// step.
pub(super) type FilterSort = (FilterScope, Option<SortState>);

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

    /// Sorts by the active cell's column, as one undoable step: the cells
    /// [`GridState::sort_scope`] has, but for headings.
    pub fn sort_by_active(&mut self, descending: bool, expand: bool) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let (rows, col) = self.sort_rows(expand)?;
        self.sort_range(rows, vec![sort_key(col, descending)])
    }

    /// The rows a sort by the active cell takes, and the column it goes by.
    fn sort_rows(&self, expand: bool) -> Result<(CellRange, u32), &'static str> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        let scope = self.sort_scope(expand)?;
        let rows = scope.data().ok_or(NOTHING_UNDER_HEADINGS)?;
        Ok((rows, self.sort_column(scope.range)))
    }

    /// Puts the cells of the active cell's column that look as it does on
    /// top, by their fill, their font colour or their conditional format's
    /// icon, as one undoable step: the cell menu's Put Selected Cell Color
    /// On Top and the two after it. As in Excel, a cell with no fill counts
    /// as white and one in the automatic colour as black, so that cells
    /// without a colour stay where they are, while cells without an icon go
    /// before those with one.
    pub fn put_look_on_top(&mut self, part: LookPart, expand: bool) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let (rows, col) = self.sort_rows(expand)?;
        let eval = self.book.conditional_eval(self.sheet);
        let (fill, font) = self.book.shown_colors(&eval, self.active);
        let by = match part {
            LookPart::Fill => SortBy::Color {
                color: Some(fill.unwrap_or(Color::rgb(0xFFFFFF))),
                font: false,
            },
            LookPart::Font => SortBy::Color {
                color: Some(font.unwrap_or(Color::BLACK)),
                font: true,
            },
            LookPart::Icon => {
                let look = self.book.conditional_look(&eval, self.active);
                match look.and_then(|l| l.icon) {
                    Some(icon) => SortBy::Icon {
                        style: icon.style,
                        index: Some(icon.index as u8),
                    },
                    None => SortBy::Icon {
                        style: IconStyle::Arrows3,
                        index: None,
                    },
                }
            }
        };
        let refusals = self.refusal_count();
        self.sort_range(rows, vec![look_key(col, by)])?;
        let filter = self.filter_at(self.active);
        if let Some(scope) = filter
            .filter(|(_, f)| f.data() == Some(rows) && self.refusal_count() == refusals)
            .map(|(scope, _)| scope)
        {
            self.remember_sort(&scope, rows, col, false, by);
        }
        Ok(())
    }

    /// The cells of `range` a sort level looks at: those of the column
    /// `line` under the heading when `header`, or `across` (a sort from
    /// left to right) those of the row `line`.
    fn sort_cells(
        range: CellRange,
        line: u32,
        header: bool,
        across: bool,
    ) -> impl Iterator<Item = CellRef> {
        let first = range.start.row + u32::from(header && !across);
        let rows = first..=range.end.row.min(first.saturating_add(10_000));
        let cols = range.start.col..=range.end.col;
        let (down, along) = if across {
            (None, Some(cols))
        } else {
            (Some(rows), None)
        };
        let down = down
            .into_iter()
            .flatten()
            .map(move |row| CellRef::new(row, line));
        let along = along
            .into_iter()
            .flatten()
            .map(move |col| CellRef::new(line, col));
        down.chain(along)
    }

    /// The fill colours, font colours and conditional format icons the
    /// cells of a sort level show, each once in the order met: what Sort
    /// On can sort them by.
    pub fn sort_looks(&self, range: CellRange, line: u32, header: bool, across: bool) -> SortLooks {
        let mut looks = SortLooks::default();
        let eval = self.book.conditional_eval(self.sheet);
        let add = |colors: &mut Vec<Color>, color: Option<Color>| {
            if let Some(color) = color
                && !colors.iter().any(|c| c.to_rgb() == color.to_rgb())
            {
                colors.push(color);
            }
        };
        for at in Self::sort_cells(range, line, header, across) {
            let (fill, font) = self.book.shown_colors(&eval, at);
            add(&mut looks.fills, fill);
            add(&mut looks.fonts, font);
            let icon = self.book.conditional_look(&eval, at).and_then(|l| l.icon);
            if let Some(icon) = icon.filter(|icon| !looks.icons.contains(icon)) {
                looks.icons.push(icon);
            }
        }
        looks
            .icons
            .sort_by_key(|icon| (icon.style as u8, icon.index));
        looks
    }

    /// The custom lists a sort can take its order from, the built-in
    /// days and months first.
    pub fn custom_lists(&self) -> &[Vec<String>] {
        &self.custom_lists
    }

    /// Sorts the columns of `range` by `keys`, whose `col` names a row
    /// (Sort Options' Sort left to right), as one undoable step. A
    /// column's cells go as a copy and paste takes them: with their
    /// formats, notes and links, and their formulas rewritten as if
    /// copied; conditional formats, validation and sparklines stay with
    /// the places, as in Excel.
    pub fn sort_left_to_right(
        &mut self,
        range: CellRange,
        keys: Vec<SortKey>,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
        }
        let sheet = self.sheet;
        let tables = self.book.tables();
        if tables
            .iter()
            .any(|t| t.sheet == sheet && t.range.intersection(&range).is_some())
        {
            return Err("A table's columns cannot be sorted from left to right");
        }
        if self.book.active_protection(sheet).is_some() {
            return Err("Unprotect the sheet to sort from left to right");
        }
        // An array goes only with the one column it is all in.
        let goes =
            |a: &CellRange| a.cols() == 1 && range.contains(a.start) && range.contains(a.end);
        if !self.book.fixed_arrays_in(sheet, range).iter().all(goes) {
            return Err("You can't change part of an array");
        }
        let order = self
            .book
            .sorted_columns(sheet, range, &keys)
            .map_err(|e| match e {
                SortError::MergedCells => "To sort from left to right, unmerge the cells first",
                _ => "Those columns cannot be sorted",
            })?;
        let column = |col| {
            CellRange::new(
                CellRef::new(range.start.row, col),
                CellRef::new(range.end.row, col),
            )
        };
        let moves = (range.start.col..)
            .zip(order)
            .filter(|(to, from)| to != from);
        let (selection, active) = (self.selection(), self.active);
        let clips: Vec<_> = moves
            .map(|(to, from)| {
                self.copy_range(column(from), false);
                (to, self.clip.take())
            })
            .collect();
        let special = PasteSpecial {
            what: PasteWhat::Sorted,
            ..PasteSpecial::default()
        };
        let sorted = self.one_step(|s| {
            clips.into_iter().all(|(to, clip)| {
                s.select_alone(CellRef::new(range.start.row, to));
                // Not as a paste by the user, which a table beside the
                // cells would grow over.
                s.paste_from(clip, None, &special).is_ok()
            })
        });
        self.clip = None;
        self.select_range(selection);
        self.active = active;
        if !sorted {
            // Some column would not go: none does.
            self.take_refusal();
            return Err("Those columns cannot be sorted");
        }
        Ok(())
    }

    /// What the Sort dialog calls a row of `range`, for a sort from left
    /// to right.
    pub fn sort_row_label(row: u32) -> String {
        format!("Row {}", row + 1)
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

    /// What most of the values in `col` of `range`'s data rows are: the
    /// Sort dialog names the orders by it as Excel does, "Smallest to
    /// Largest", "Oldest to Newest" or "A to Z", and each the other way
    /// round. Times alone are numbers there.
    pub fn sort_column_kind(
        &self,
        range: CellRange,
        col: u32,
        header: bool,
        across: bool,
    ) -> FilterKind {
        let cells = Self::sort_cells(range, col, header, across);
        self.kind_of_most(cells, NumberFormat::has_calendar_date)
    }

    /// What most of `cells` hold: text, or numbers, or dates when most of
    /// the numbers have a format that is one.
    fn kind_of_most(
        &self,
        cells: impl Iterator<Item = CellRef>,
        is_date: impl Fn(&NumberFormat) -> bool,
    ) -> FilterKind {
        let (mut numbers, mut dates, mut texts) = (0usize, 0usize, 0usize);
        for at in cells {
            match self.value(at) {
                Some(CellValue::Number(_)) => {
                    numbers += 1;
                    if self.format_at(at).is_some_and(&is_date) {
                        dates += 1;
                    }
                }
                Some(CellValue::Text(_)) => texts += 1,
                _ => {}
            }
        }
        if numbers <= texts {
            FilterKind::Text
        } else if dates * 2 > numbers {
            FilterKind::Date
        } else {
            FilterKind::Number
        }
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
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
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
        self.sort_filter_by(scope, col, descending, SortBy::Value)
    }

    /// Puts the rows of the filter's data whose cells in `col` look as `by`
    /// says on top, as its Sort by Color does.
    pub fn sort_filter_by_look(
        &mut self,
        scope: &FilterScope,
        col: u32,
        by: SortBy,
    ) -> Result<(), &'static str> {
        self.sort_filter_by(scope, col, false, by)
    }

    fn sort_filter_by(
        &mut self,
        scope: &FilterScope,
        col: u32,
        descending: bool,
        by: SortBy,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let data = self
            .filter_in(scope)
            .and_then(AutoFilter::data)
            .ok_or(NOTHING_UNDER_HEADINGS)?;
        let key = match by {
            SortBy::Value => sort_key(col, descending),
            by => look_key(col, by),
        };
        let refusals = self.refusal_count();
        self.sort_range(data, vec![key])?;
        if self.refusal_count() == refusals {
            self.remember_sort(scope, data, col, descending, by);
        }
        Ok(())
    }

    /// Notes with the filter how the sort just made sorted its data: files
    /// remember it for the sort dialog. Part of the sort's step.
    fn remember_sort(
        &mut self,
        scope: &FilterScope,
        data: CellRange,
        col: u32,
        descending: bool,
        by: SortBy,
    ) {
        let key = CellRange::new(
            CellRef::new(data.start.row, col),
            CellRef::new(data.end.row, col),
        );
        let sort = SortState {
            keys: vec![SortCondition {
                by,
                ..SortCondition::by_value(key, descending)
            }],
            ..SortState::new(data)
        };
        let was = self.swap_filter_sort(self.sheet, Some(Box::new((scope.clone(), Some(sort)))));
        if let Some(DataStep::UndoSort(_, filter)) =
            self.undo.last_mut().and_then(|change| change.data.as_mut())
        {
            *filter = was;
        }
    }

    fn sort_range(&mut self, range: CellRange, keys: Vec<SortKey>) -> Result<(), &'static str> {
        let view = self.view();
        let undo = self
            .book
            .sort(self.sheet, range, &keys)
            .map_err(|e| match e {
                SortError::MergedCells | SortError::DataTable | SortError::PartOfArray => {
                    e.message()
                }
                _ => "Those rows cannot be sorted",
            })?;
        // The marked cells may have moved.
        self.clip = None;
        self.record(DataStep::UndoSort(undo, None), view);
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

    /// What the filter menu of `col` lists, with its ticks.
    pub fn filter_list_in(&self, scope: &FilterScope, col: u32) -> zcel_core::FilterList {
        self.book.filter_list_in(self.sheet, scope, col)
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
        let rows = data.start.row..=data.end.row.min(data.start.row + 10_000);
        self.kind_of_most(
            rows.map(|row| CellRef::new(row, col)),
            NumberFormat::is_date,
        )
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
        let step = self.filter_step(scope);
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
    pub(super) fn used_part(&self, range: CellRange) -> Option<CellRange> {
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

    /// Has a filter say what `sort` says of how its data is sorted, and
    /// returns what it said.
    fn swap_filter_sort(
        &mut self,
        sheet: SheetId,
        sort: Option<Box<FilterSort>>,
    ) -> Option<Box<FilterSort>> {
        let (scope, state) = *sort?;
        let mut filter = self.book.filter_in(sheet, &scope)?.clone();
        let was = std::mem::replace(&mut filter.sort_state, state);
        self.book.set_filter_in(sheet, &scope, Some(filter));
        Some(Box::new((scope, was)))
    }

    /// Applies a step and returns the one that reverses it.
    pub(super) fn revert_data(&mut self, step: DataStep) -> Option<DataStep> {
        match step {
            DataStep::UndoSort(undo, filter) => {
                let (sheet, range, keys) = self.book.undo_sort(undo);
                let filter = self.swap_filter_sort(sheet, filter);
                Some(DataStep::RedoSort(sheet, range, keys, filter))
            }
            // The book is as it was when the sort first worked, so it works again.
            DataStep::RedoSort(sheet, range, keys, filter) => {
                let undo = self.book.sort(sheet, range, &keys).ok()?;
                let filter = self.swap_filter_sort(sheet, filter);
                Some(DataStep::UndoSort(undo, filter))
            }
            DataStep::Filter(sheet, snapshot) => {
                let current = self.book.filter_snapshot(sheet);
                self.book.restore_filter(sheet, snapshot);
                Some(DataStep::Filter(sheet, current))
            }
            DataStep::Tables(undo) => Some(DataStep::Tables(Box::new(self.restore_tables(*undo)))),
        }
    }
}

const NOTHING_UNDER_HEADINGS: &str = "There are no rows under the headings to sort";

/// The key that puts the cells of `col` that look as `by` says on top.
fn look_key(col: u32, by: SortBy) -> SortKey {
    let key = SortKey::ascending(col);
    match by {
        SortBy::Value => key,
        SortBy::Color { color, font: false } => match color {
            Some(color) => key.by_color(color),
            None => key.by_plain(LookPart::Fill),
        },
        SortBy::Color { color, font: true } => match color {
            Some(color) => key.by_font_color(color),
            None => key.by_plain(LookPart::Font),
        },
        SortBy::Icon { style, index } => match index {
            Some(index) => key.by_icon(IconLook {
                style,
                index: usize::from(index),
            }),
            None => key.by_plain(LookPart::Icon),
        },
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

    /// The rows of a list by their letters, after each was sorted as
    /// Excel 365 did it (`tools/oracle/windows/sort-by-color.ps1`): fills,
    /// font colours, and three arrows on the first six numbers.
    fn coloured(icons: bool) -> GridState {
        let mut s = state();
        let at = |a: &str| a.parse::<CellRef>().unwrap();
        s.set_cell(at("A1"), "N").unwrap();
        s.set_cell(at("B1"), "S").unwrap();
        for (row, letter) in (1..).zip('a'..='h') {
            let n = (row + 1).to_string();
            s.set_cell(CellRef::new(row, 0), &n).unwrap();
            s.set_cell(CellRef::new(row, 1), &letter.to_string())
                .unwrap();
        }
        for (cell, rgb) in [("A3", 0xFF0000), ("A5", 0xFFFF00), ("A6", 0xFF0000)] {
            s.select(at(cell), false);
            s.set_fill(Some(Color::rgb(rgb)));
        }
        s.select(at("A8"), false);
        s.set_fill(Some(Color::rgb(0x00FF00)));
        for (cell, rgb) in [("A4", 0x0000FF), ("A6", 0x0000FF), ("A7", 0xFF0000)] {
            s.select(at(cell), false);
            s.set_font_color(Some(Color::rgb(rgb)));
        }
        if icons {
            s.select(at("A2"), false);
            s.select(at("A7"), true);
            let set = zcel_core::IconSet::new(IconStyle::Arrows3);
            let format = zcel_core::StylePatch::default();
            s.add_conditional_rule(zcel_core::Rule::IconSet(set), format, false)
                .unwrap();
        }
        s.select(at("A1"), false);
        s.toggle_filter().unwrap();
        s
    }

    fn letters(s: &GridState) -> String {
        (1..9)
            .filter_map(|row| s.display(CellRef::new(row, 1)))
            .collect()
    }

    #[test]
    fn sort_by_color_orders_the_rows_as_excel() {
        let red = Color::rgb(0xFF0000);
        let (fill, font) = (
            |color| SortBy::Color { color, font: false },
            |color| SortBy::Color { color, font: true },
        );
        let icon = |index| SortBy::Icon {
            style: IconStyle::Arrows3,
            index,
        };
        for (by, icons, rows) in [
            (fill(Some(red)), false, "beacdfgh"),
            (fill(Some(Color::rgb(0xFFFF00))), false, "dabcefgh"),
            (fill(None), false, "acfhbdeg"),
            (font(Some(Color::rgb(0x0000FF))), false, "ceabdfgh"),
            (font(Some(red)), false, "fabcdegh"),
            (font(None), false, "abdghcef"),
            (icon(Some(0)), true, "abcdefgh"),
            (icon(Some(1)), true, "cdabefgh"),
            (icon(Some(2)), true, "efabcdgh"),
            (icon(None), true, "ghabcdef"),
        ] {
            let mut s = coloured(icons);
            s.sort_filter_by_look(&FilterScope::Sheet, 0, by).unwrap();
            assert_eq!(letters(&s), rows, "{by:?}");
            let sort = s.auto_filter().unwrap().sort_state.clone().unwrap();
            assert_eq!(sort.keys[0].by, by);
            s.undo();
            assert_eq!(letters(&s), "abcdefgh", "{by:?}");
            // Undone, the filter is not sorted, as in Excel.
            assert_eq!(s.auto_filter().unwrap().sort_state, None, "{by:?}");
            s.redo();
            assert_eq!(letters(&s), rows, "{by:?}");
            let again = s.auto_filter().unwrap().sort_state.clone();
            assert_eq!(again, Some(sort), "{by:?}");
        }
    }

    #[test]
    fn a_cells_look_goes_on_top_as_in_excel() {
        for (cell, part, rows) in [
            ("A3", LookPart::Fill, "beacdfgh"),
            ("A5", LookPart::Fill, "dabcefgh"),
            // No fill of its own to put on top.
            ("A2", LookPart::Fill, "abcdefgh"),
            ("A4", LookPart::Font, "ceabdfgh"),
            ("A7", LookPart::Font, "fabcdegh"),
            ("A2", LookPart::Font, "abcdefgh"),
            ("A3", LookPart::Icon, "abcdefgh"),
            ("A7", LookPart::Icon, "efabcdgh"),
            ("A9", LookPart::Icon, "ghabcdef"),
        ] {
            let mut s = coloured(part == LookPart::Icon);
            s.select(cell.parse().unwrap(), false);
            s.put_look_on_top(part, false).unwrap();
            assert_eq!(letters(&s), rows, "{cell} {part:?}");
        }
        // A second sort starts from the order the first left.
        let mut s = coloured(false);
        for cell in ["A3", "A5"] {
            s.select(cell.parse().unwrap(), false);
            s.put_look_on_top(LookPart::Fill, false).unwrap();
        }
        assert_eq!(letters(&s), "beacdfgh");
    }

    #[test]
    fn sorting_a_cell_sorts_its_data_under_the_headings() {
        let mut s = list();
        s.select(at("C4"), false);
        s.sort_by_active(true, false).unwrap();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "Ant", "bee", "cat"]);
        assert_eq!(column(&s, "C", 2..=5), ["Score", "9", "8", "7"]);
        assert_eq!(s.input(at("E9")).as_deref(), Some("elsewhere"));

        // By text, the headings are still found from the other column.
        s.select(at("B3"), false);
        s.sort_by_active(false, false).unwrap();
        assert_eq!(column(&s, "B", 2..=5), ["Name", "Ant", "bee", "cat"]);
        s.sort_by_active(true, false).unwrap();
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
        assert!(s.sort_by_active(false, false).is_err(), "no data there");
    }

    #[test]
    fn the_sort_dialog_sorts_by_several_keys_case_and_colour() {
        let mut s = list();
        s.set_cell(at("C4"), "7").unwrap(); // Ant 7, cat 7, bee 8
        s.set_cell(at("B6"), "ant").unwrap();
        s.set_cell(at("C6"), "7").unwrap();
        s.select(at("B3"), false);
        let scope = s.sort_scope(false).unwrap();
        let (range, header) = (scope.range, scope.header);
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
        assert_eq!(
            s.sort_looks(range, 1, true, false).fills,
            [Color::rgb(0xFFFF00)]
        );
        let keys = vec![SortKey::ascending(1).by_color(Color::rgb(0xFFFF00))];
        s.sort_with_keys(range, header, keys).unwrap();
        assert_eq!(column(&s, "B", 2..=6), ["Name", "bee", "cat", "Ant", "ant"]);
    }

    #[test]
    fn a_selection_sorts_just_its_rows() {
        let mut s = list();
        s.select(at("C3"), false);
        s.select(at("B4"), true);
        s.sort_by_active(false, false).unwrap();
        assert_eq!(column(&s, "C", 2..=5), ["Score", "7", "9", "8"]);
        // Whole columns sort the used rows, headings included.
        s.select_columns(2, false);
        s.sort_by_active(true, false).unwrap();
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
        let list = s.filter_list_in(&FilterScope::Sheet, 1);
        let all = |v: &str| (v.to_owned(), true);
        assert_eq!(list.values, [all("Ant"), all("bee"), all("cat")]);
        assert_eq!(list.blanks, None);
        s.set_column_filter(
            1,
            Some(ColumnFilter {
                dates: Vec::new(),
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
