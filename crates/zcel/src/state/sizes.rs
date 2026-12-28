//! Format > Row > Height… and Format > Column > Width…: the selected
//! lines' size in Excel's units (points for rows, characters of the
//! default font's digits for columns), and setting it, as one undoable
//! step. A size of 0 hides the lines, keeping the size they had; any
//! other size shows hidden ones again, as Excel does.

use std::collections::HashSet;
use std::fmt;

use zcel_core::{Axis, CellRange, CellRef, ColWidth, MAX_COLS, MAX_ROWS, RowHeight};

use super::{GridState, SizeStep, metrics};

/// The tallest row Excel allows, in points.
pub const MAX_ROW_POINTS: f32 = 409.;

/// The tallest a row grows to fit its cells, as in Excel.
pub const MAX_FITTED_POINTS: f32 = 409.5;
/// The widest column Excel allows, in characters.
pub const MAX_COL_CHARS: f32 = 255.;

/// Why a typed size was not taken: Excel's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeError {
    NotANumber,
    OutOfRange(Axis),
    /// A standard width of no characters.
    NoStandardWidth,
}

impl fmt::Display for SizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotANumber => {
                "Your entry cannot be used. An integer or decimal number may be required."
            }
            Self::OutOfRange(Axis::Rows) => "Row height must be between 0 and 409.",
            Self::OutOfRange(Axis::Cols) => "Column width must be between 0 and 255 characters.",
            Self::NoStandardWidth => "The standard width must be more than 0 characters.",
        })
    }
}

impl std::error::Error for SizeError {}

/// A size as the dialogs show it: at most two decimals, none when whole
/// (`30`, `20.25`, `8.43`).
pub fn format_size(size: f32) -> String {
    let text = format!("{:.2}", (size * 100.).round() / 100.);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The size typed into a dialog, checked against what `axis` allows.
pub fn parse_size(text: &str, axis: Axis) -> Result<f32, SizeError> {
    let size: f32 = text.trim().parse().map_err(|_| SizeError::NotANumber)?;
    let max = match axis {
        Axis::Rows => MAX_ROW_POINTS,
        Axis::Cols => MAX_COL_CHARS,
    };
    if !size.is_finite() || !(0. ..=max).contains(&size) {
        return Err(SizeError::OutOfRange(axis));
    }
    Ok(size)
}

/// The width a file stores for `chars` characters typed into the Column
/// Width dialog when a digit of the default font is `digit` pixels wide:
/// its whole pixels in digits, padding included, to a 256th (ECMA-376's
/// formula).
pub fn chars_to_stored(chars: f32, digit: f32) -> f32 {
    metrics::px_to_stored(metrics::chars_to_px(chars, digit), digit)
}

/// The characters a stored width shows in Excel's Column Width dialog:
/// the whole pixels it takes, less the padding.
pub fn stored_to_chars(stored: f32, digit: f32) -> f32 {
    metrics::px_to_chars(metrics::stored_to_px(stored, digit), digit)
}

impl GridState {
    /// The selected lines along `axis`, as a range.
    fn selected_range(&self, axis: Axis) -> std::ops::Range<u32> {
        let (start, count) = self.selected_lines(axis);
        start..start + count
    }

    /// The selected rows' height in points when they all have the same
    /// one (a hidden row's is 0), as Excel's Row Height dialog offers it;
    /// `None` when they differ, and the dialog opens empty.
    pub fn selection_row_points(&self) -> Option<f32> {
        let areas = self.areas();
        let each: Option<Vec<f32>> = areas
            .iter()
            .map(|a| self.row_points_of(a.start.row..a.end.row + 1))
            .collect();
        same(&each?)
    }

    fn row_points_of(&self, rows: std::ops::Range<u32>) -> Option<f32> {
        let count = rows.end - rows.start;
        let hidden = self
            .book
            .hidden_lines_in(self.sheet, Axis::Rows, rows.clone());
        if hidden == count {
            return Some(0.);
        }
        if hidden > 0 {
            return None;
        }
        let set: Vec<f32> = self
            .book
            .row_heights_in(self.sheet, rows)
            .map(|(_, h)| h.points)
            .collect();
        let mut all = set.clone();
        if (set.len() as u32) < count {
            all.push(self.book.default_row_height(self.sheet));
        }
        same(&all)
    }

    /// The selected columns' width in characters when they all have the
    /// same one (a hidden column's is 0), as Excel's Column Width dialog
    /// offers it; `None` when they differ.
    pub fn selection_col_chars(&self) -> Option<f32> {
        let areas = self.areas();
        let each: Option<Vec<f32>> = areas
            .iter()
            .map(|a| self.col_chars_of(a.start.col..a.end.col + 1))
            .collect();
        same(&each?)
    }

    fn col_chars_of(&self, cols: std::ops::Range<u32>) -> Option<f32> {
        let count = cols.end - cols.start;
        let hidden = self
            .book
            .hidden_lines_in(self.sheet, Axis::Cols, cols.clone());
        if hidden == count {
            return Some(0.);
        }
        if hidden > 0 {
            return None;
        }
        let set: Vec<f32> = self
            .book
            .col_widths_in(self.sheet, cols)
            .map(|(_, w)| stored_to_chars(w, self.digit()))
            .collect();
        let mut all = set.clone();
        if (set.len() as u32) < count {
            all.push(stored_to_chars(self.default_col_stored(), self.digit()));
        }
        same(&all)
    }

    /// The width a file would store for a column nobody has resized.
    fn default_col_stored(&self) -> f32 {
        let digit = self.digit();
        match self.book.default_col_width(self.sheet).width {
            Some(width) => width,
            None => metrics::px_to_stored(self.default_col_px(digit), digit),
        }
    }

    /// Sets the selected rows' height to what `text` says, in points, as
    /// one undoable step (see [`GridState::set_selected_row_points`]).
    pub fn set_row_height_text(&mut self, text: &str) -> Result<(), SizeError> {
        let points = parse_size(text, Axis::Rows)?;
        self.set_selected_row_points(points);
        Ok(())
    }

    /// Sets the selected columns' width to what `text` says, in
    /// characters, as one undoable step.
    pub fn set_col_width_text(&mut self, text: &str) -> Result<(), SizeError> {
        let chars = parse_size(text, Axis::Cols)?;
        self.set_selected_col_chars(chars);
        Ok(())
    }

    /// Gives every selected row a height of `points`, kept even when its
    /// text changes, and shows those hidden; 0 hides them instead, each
    /// keeping its height. All the sheet's rows selected sets the sheet's
    /// default height, as Excel does, and drops the rows' own.
    pub fn set_selected_row_points(&mut self, points: f32) {
        if self
            .repeated(move |s| s.set_selected_row_points(points))
            .is_some()
        {
            return;
        }
        if !self.commit() {
            return;
        }
        // The rows of every sheet of a group and of every area selected,
        // as in Excel.
        if self.over_group(|s| s.set_selected_row_points(points)) {
            return;
        }
        if self.over_areas(|s| s.set_selected_row_points(points)) {
            return;
        }
        let rows = self.selected_range(Axis::Rows);
        if points == 0. {
            self.hide_for_size(Axis::Rows, rows);
            return;
        }
        let points = (points * 100.).round() / 100.;
        let setting = Some(RowHeight::custom(points));
        let view = self.view();
        let mut steps = Vec::new();
        let whole = rows.start == 0 && rows.end == MAX_ROWS;
        let filtered = self.filtered_away(&rows);
        let before: Vec<(u32, Option<RowHeight>)> = if whole {
            self.book
                .row_heights(self.sheet)
                .map(|(r, h)| (r, Some(h)))
                .collect()
        } else {
            rows.clone()
                .filter(|r| !filtered.contains(r))
                .map(|r| (r, self.book.row_height(self.sheet, r)))
                .collect()
        };
        let default = whole.then(|| self.book.custom_default_row_height(self.sheet));
        for (row, _) in &before {
            let to = if whole { None } else { setting };
            self.book.set_row_height(self.sheet, *row, to);
        }
        if whole {
            self.book.set_default_row_height(self.sheet, Some(points));
        }
        steps.push(SizeStep::Rows(before, default));
        if let Some(shown) = self.show_for_size(Axis::Rows, rows, &filtered) {
            steps.push(shown);
        }
        self.size_changed(steps, view);
    }

    /// Gives every selected column a width of `chars` characters, rounded
    /// to whole pixels as Excel rounds it, and shows those hidden; 0
    /// hides them instead, each keeping its width.
    pub fn set_selected_col_chars(&mut self, chars: f32) {
        if self
            .repeated(move |s| s.set_selected_col_chars(chars))
            .is_some()
        {
            return;
        }
        if !self.commit() {
            return;
        }
        if self.over_group(|s| s.set_selected_col_chars(chars)) {
            return;
        }
        if self.over_areas(|s| s.set_selected_col_chars(chars)) {
            return;
        }
        let cols = self.selected_range(Axis::Cols);
        if chars == 0. {
            self.hide_for_size(Axis::Cols, cols);
            return;
        }
        let stored = chars_to_stored(chars, self.digit());
        let setting = (stored != self.default_col_stored()).then_some(stored);
        let view = self.view();
        let before: Vec<(u32, Option<ColWidth>)> = cols
            .clone()
            .map(|c| (c, self.book.col_width_setting(self.sheet, c)))
            .collect();
        for (col, _) in &before {
            self.book.set_col_width(self.sheet, *col, setting);
        }
        let mut steps = vec![SizeStep::Cols(before)];
        if let Some(shown) = self.show_for_size(Axis::Cols, cols, &HashSet::new()) {
            steps.push(shown);
        }
        self.size_changed(steps, view);
    }

    /// The areas of whole lines along `axis` that are sized together when
    /// the edge of `line` is dragged: those selected, if `line` is one of
    /// several. None when it is sized alone.
    pub fn sized_with(&self, axis: Axis, line: u32) -> Option<Vec<CellRange>> {
        if !self.line_selected(axis, line) {
            return None;
        }
        let mut areas = self.areas();
        areas.retain(|a| match axis {
            Axis::Rows => a.is_whole_rows(),
            Axis::Cols => a.is_whole_columns(),
        });
        let alone = |a: &CellRange| match axis {
            Axis::Rows => a.rows() == 1,
            Axis::Cols => a.cols() == 1,
        };
        (!areas.iter().all(alone) || areas.len() > 1).then_some(areas)
    }

    /// Runs `size`, which sizes the lines selected, on `areas` alone.
    pub fn over_lines(&mut self, areas: Vec<CellRange>, mut size: impl FnMut(&mut Self)) {
        // Other cells may be selected with the lines, which keep their
        // sizes.
        if areas.len() == self.areas().len() {
            size(self);
        } else {
            self.over_these(areas, |s| {
                size(s);
                true
            });
        }
    }

    /// The end of a drag of a column's edge: every column selected with
    /// `col` takes its width (or hides with it), in one undoable step.
    pub fn end_col_resize(&mut self, col: u32, before: Option<ColWidth>) {
        let Some(areas) = self.sized_with(Axis::Cols, col) else {
            self.record_col_resize(col, before);
            return;
        };
        let (hidden, shown) = (self.is_col_hidden(col), self.col_width(col));
        let chars = if hidden { 0. } else { self.col_chars(col) };
        self.put_back_col(col, before);
        // Dragged back to where it was, it sizes nothing.
        if !hidden && self.col_width(col) == shown {
            return;
        }
        self.as_part(|s| s.over_lines(areas, |s| s.set_selected_col_chars(chars)));
    }

    /// [`GridState::end_col_resize`] for a row.
    pub fn end_row_resize(&mut self, row: u32, before: Option<RowHeight>) {
        let Some(areas) = self.sized_with(Axis::Rows, row) else {
            self.record_row_resize(row, before);
            return;
        };
        let (hidden, shown) = (self.is_row_hidden(row), self.row_height(row));
        let points = if hidden {
            0.
        } else {
            self.book.row_points(self.sheet, row)
        };
        self.put_back_row(row, before);
        if !hidden && self.row_height(row) == shown {
            return;
        }
        self.as_part(|s| s.over_lines(areas, |s| s.set_selected_row_points(points)));
    }

    /// Gives a column whose edge is dragged the width it had `before`.
    pub fn put_back_col(&mut self, col: u32, before: Option<ColWidth>) {
        self.book.put_col_width(self.sheet, col, before);
        self.book
            .set_line_hidden(self.sheet, Axis::Cols, col, false);
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// [`GridState::put_back_col`] for a row.
    pub fn put_back_row(&mut self, row: u32, before: Option<RowHeight>) {
        self.book.set_row_height(self.sheet, row, before);
        self.book
            .set_line_hidden(self.sheet, Axis::Rows, row, false);
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
    }

    /// The rows of `rows` a filter hides. Sizing rows selected leaves them
    /// as they are, as in Excel (its `RowHeight` and AutoFit, 2026-12-28).
    fn filtered_away(&self, rows: &std::ops::Range<u32>) -> HashSet<u32> {
        let filters = self.book.filters_on(self.sheet);
        let data: Vec<CellRange> = filters
            .iter()
            .filter(|(_, f)| !f.columns.is_empty())
            .filter_map(|(_, f)| f.data())
            .collect();
        if data.is_empty() {
            return HashSet::new();
        }
        let filtered = |row: &u32| {
            rows.contains(row) && data.iter().any(|d| (d.start.row..=d.end.row).contains(row))
        };
        let hidden = self.book.hidden_lines(self.sheet, Axis::Rows);
        hidden.filter(filtered).collect()
    }

    /// A column's width in characters.
    fn col_chars(&self, col: u32) -> f32 {
        let stored = self.book.col_width(self.sheet, col);
        stored_to_chars(
            stored.unwrap_or_else(|| self.default_col_stored()),
            self.digit(),
        )
    }

    /// What Excel's tip says while an edge is dragged: the size in the
    /// units of the dialogs and in the pixels of the screen, at 100%.
    pub fn size_tip(&self, axis: Axis, line: u32) -> String {
        let hidden = self.book.is_line_hidden(self.sheet, axis, line);
        match axis {
            Axis::Cols if hidden => "Width: 0.00 (0 pixels)".to_owned(),
            Axis::Rows if hidden => "Height: 0.00 (0 pixels)".to_owned(),
            Axis::Cols => {
                let (chars, pixels) = (self.col_chars(line), self.col_px(line).round());
                format!("Width: {chars:.2} ({pixels} pixels)")
            }
            Axis::Rows => {
                let points = self.book.row_points(self.sheet, line);
                let pixels = (metrics::height_px(points) * self.col_units().1).round();
                format!("Height: {points:.2} ({pixels} pixels)")
            }
        }
    }

    /// The width of the sheet's columns that have none of their own, in
    /// characters, as Excel's Standard Width dialog offers it.
    pub fn default_col_chars(&self) -> f32 {
        stored_to_chars(self.default_col_stored(), self.digit())
    }

    /// Format > Default Width: the columns nobody has sized are `chars`
    /// characters wide, as one undoable step. Those with a width of
    /// their own keep it, as in Excel.
    pub fn set_default_col_chars(&mut self, chars: f32) -> Result<(), SizeError> {
        if chars <= 0. {
            // Excel hides every column without a width; a sheet here
            // keeps its columns in sight.
            return Err(SizeError::NoStandardWidth);
        }
        if !self.commit() || !self.may_resize(Axis::Cols) {
            return Ok(());
        }
        let each = |s: &mut Self| {
            // More than nothing was asked for, so none can fail.
            let _ = s.set_default_col_chars(chars);
        };
        if self.over_group(each) {
            return Ok(());
        }
        let before = self.book.default_col_width(self.sheet);
        let stored = chars_to_stored(chars, self.digit());
        let now = zcel_core::DefaultColWidth {
            width: Some(stored),
            ..before
        };
        if now == before {
            return Ok(());
        }
        let view = self.view();
        // Nor did anyone size the columns the file only says a width of.
        let said: Vec<(u32, Option<ColWidth>)> = self
            .book
            .col_width_settings(self.sheet)
            .filter(|(_, width)| !width.custom)
            .map(|(col, width)| (col, Some(width)))
            .collect();
        for (col, _) in &said {
            self.book.put_col_width(self.sheet, *col, None);
        }
        self.book.set_default_col_width(self.sheet, now);
        let steps = vec![SizeStep::DefaultWidth(before), SizeStep::Cols(said)];
        self.size_changed(steps, view);
        Ok(())
    }

    /// Format > AutoFit Column Width: each column the selection has
    /// cells in becomes as wide as the widest of those cells needs
    /// (`measure` says how wide a cell's contents are, in pixels, cell
    /// padding included), as one undoable step. As in Excel, the cells
    /// selected decide, not the whole column, and a column with nothing
    /// in them keeps its width.
    pub fn fit_selected_cols(&mut self, mut measure: impl FnMut(&Self, CellRef) -> Option<f32>) {
        self.fit_cols_with(&mut measure);
    }

    fn fit_cols_with(&mut self, measure: &mut dyn FnMut(&Self, CellRef) -> Option<f32>) {
        if !self.commit() || !self.may_resize(Axis::Cols) {
            return;
        }
        // Each sheet of a group is fitted to its own cells, as in Excel.
        if self.over_group(|s| s.fit_cols_with(&mut *measure)) {
            return;
        }
        let mut widths: std::collections::BTreeMap<u32, f32> = std::collections::BTreeMap::new();
        for area in self.areas() {
            let cells: Vec<CellRef> = self.values_in(area).map(|(at, _)| at).collect();
            for at in cells {
                if self.is_row_hidden(at.row) {
                    continue;
                }
                if let Some(width) = measure(self, at) {
                    let widest = widths.entry(at.col).or_insert(width);
                    *widest = widest.max(width);
                }
            }
        }
        let view = self.view();
        let mut before = Vec::new();
        for (col, width) in widths {
            let was = self.col_width_setting(col);
            self.set_col_width(col, width);
            let fitted = self.book.col_width(self.sheet, col);
            self.book
                .put_col_width(self.sheet, col, fitted.map(ColWidth::fitted));
            if self.col_width_setting(col) != was {
                before.push((col, was));
            }
        }
        if !before.is_empty() {
            self.size_changed(vec![SizeStep::Cols(before)], view);
        }
    }

    /// Format > AutoFit Row Height: the selection's rows give up the
    /// height someone set, as one undoable step, and are as tall as
    /// their contents again (the window fits them, as it does every row
    /// nobody sized).
    pub fn fit_selected_rows(&mut self) {
        if self.repeated(Self::fit_selected_rows).is_some() {
            return;
        }
        if !self.commit() || !self.may_resize(Axis::Rows) {
            return;
        }
        if self.over_group(Self::fit_selected_rows) {
            return;
        }
        let mut before = Vec::new();
        for area in self.areas() {
            let rows = area.start.row..area.end.row + 1;
            let set: Vec<(u32, RowHeight)> = self.book.row_heights_in(self.sheet, rows).collect();
            for (row, height) in set {
                if !before.iter().any(|(r, _)| *r == row) {
                    before.push((row, Some(height)));
                }
            }
        }
        if before.is_empty() {
            return;
        }
        let view = self.view();
        for (row, _) in &before {
            self.book.set_row_height(self.sheet, *row, None);
        }
        self.measure_rows_again(before.iter().map(|(row, _)| *row));
        self.size_changed(vec![SizeStep::Rows(before, None)], view);
    }

    /// A size of 0: hides the lines, keeping their size.
    fn hide_for_size(&mut self, axis: Axis, lines: std::ops::Range<u32>) {
        let size = match axis {
            Axis::Rows => MAX_ROWS,
            Axis::Cols => MAX_COLS,
        };
        let hidden_inside = self.book.hidden_lines_in(self.sheet, axis, lines.clone());
        let hidden_total = self.book.hidden_lines_in(self.sheet, axis, 0..size);
        let count = lines.end - lines.start;
        if size - count - (hidden_total - hidden_inside) == 0 {
            // Every line would be hidden: Excel hides them, but a sheet
            // here keeps one to show.
            self.refuse(match axis {
                Axis::Rows => "Can't hide every row on the sheet",
                Axis::Cols => "Can't hide every column on the sheet",
            });
            return;
        }
        let view = self.view();
        let changed: Vec<(u32, bool)> = lines
            .filter(|l| !self.book.is_line_hidden(self.sheet, axis, *l))
            .map(|l| (l, false))
            .collect();
        if changed.is_empty() {
            return;
        }
        let lines = changed.iter().map(|(line, _)| *line);
        self.book.set_lines_hidden(self.sheet, axis, lines, true);
        self.size_changed(vec![SizeStep::Hidden(axis, changed)], view);
    }

    /// Shows the hidden lines among `lines`, returning the step that
    /// hides them again.
    fn show_for_size(
        &mut self,
        axis: Axis,
        lines: std::ops::Range<u32>,
        but: &HashSet<u32>,
    ) -> Option<SizeStep> {
        let changed: Vec<(u32, bool)> = self
            .book
            .hidden_lines(self.sheet, axis)
            .filter(|l| lines.contains(l) && !but.contains(l))
            .map(|l| (l, true))
            .collect();
        let lines = changed.iter().map(|(line, _)| *line);
        self.book.set_lines_hidden(self.sheet, axis, lines, false);
        (!changed.is_empty()).then_some(SizeStep::Hidden(axis, changed))
    }

    /// Records sizes just changed as one step.
    fn size_changed(&mut self, mut steps: Vec<SizeStep>, view: super::View) {
        self.revision += 1;
        self.resizes += 1;
        self.origin = self.clamp_origin(self.origin);
        let step = if steps.len() == 1 {
            steps.remove(0)
        } else {
            SizeStep::Steps(steps)
        };
        self.record_size_from(step, view);
    }
}

/// The one value all of `sizes` have, to a hundredth.
fn same(sizes: &[f32]) -> Option<f32> {
    let first = *sizes.first()?;
    sizes
        .iter()
        .all(|s| (s - first).abs() < 0.005)
        .then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::print::DEFAULT_COL_CHARS;

    /// A state whose default font has Calibri 11's 7-pixel digit, as the
    /// widths below assume.
    fn state() -> GridState {
        let mut s = crate::state::tests::state();
        s.set_digit_width(7.);
        s
    }
    use zcel_core::SheetProtection;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn autofit_fits_the_columns_to_the_cells_selected() {
        // As `ExecuteMso("ColumnWidthAutoFit")` did: the cells selected
        // decide, a column with none of them filled keeps its width.
        let mut s = state();
        s.set_cell(at("F1"), "ab").unwrap();
        s.set_cell(at("F2"), "a much longer piece of text").unwrap();
        s.set_cell(at("G1"), "wwwwwwwwwwwwwwwwwwwwwwww").unwrap();
        let default = s.default_col_width();
        // Ten pixels a character.
        let measure = |s: &GridState, at: CellRef| {
            let text = s.display(at)?;
            Some(10. * text.chars().count() as f32)
        };
        s.select(at("F1"), false);
        s.fit_selected_cols(measure);
        assert_eq!((s.col_width(5), s.col_width(6)), (20., default));
        s.select(at("F2"), true);
        s.fit_selected_cols(measure);
        assert_eq!(s.col_width(5), 270.);
        s.select(at("F5"), false);
        s.add_area(at("G1"));
        s.add_area(at("H9"));
        s.fit_selected_cols(measure);
        assert_eq!(
            (s.col_width(5), s.col_width(6), s.col_width(7)),
            (270., 240., default)
        );
        s.undo();
        assert_eq!((s.col_width(5), s.col_width(6)), (270., default));
    }

    #[test]
    fn autofit_row_height_lets_go_of_a_set_height() {
        let mut s = state();
        let default = s.default_row_height();
        s.select(at("A2"), false);
        s.select(at("A3"), true);
        s.set_selected_row_points(40.);
        assert_ne!(s.row_height(1), default);
        s.select(at("C2"), false);
        s.fit_selected_rows();
        assert_eq!(s.row_height(1), default);
        assert_ne!(s.row_height(2), default, "the row not selected keeps it");
        s.undo();
        assert_ne!(s.row_height(1), default);
        // Nothing set, nothing to undo.
        s.select(at("C9"), false);
        let revision = s.revision();
        s.fit_selected_rows();
        assert_eq!(s.revision(), revision);
    }

    #[test]
    fn the_default_width_sizes_the_columns_nobody_sized() {
        // As `Worksheet.StandardWidth = 15` did in Excel.
        let mut s = state();
        assert_eq!(s.default_col_chars(), 8.43);
        s.select(at("B1"), false);
        s.set_selected_col_chars(12.);
        s.set_default_col_chars(15.).unwrap();
        assert_eq!(s.default_col_chars(), 15.);
        assert_eq!(s.col_width(0), 110.);
        assert_eq!(s.col_width(1), 89., "its own width stays");
        s.undo();
        assert_eq!(s.col_width(0), 64.);
        s.redo();
        assert_eq!(s.col_width(0), 110.);
        assert!(s.set_default_col_chars(0.).is_err());
        // A protected sheet keeps its widths.
        s.protect_sheet(SheetProtection::default(), "");
        s.set_default_col_chars(20.).unwrap();
        assert_eq!(s.col_width(0), 110.);
    }

    #[test]
    fn typed_widths_round_to_pixels_as_excels_column_width_does() {
        // Excel (Calibri 11, 96 dpi) shows 8.43 for a new column and
        // 12.29 for 12.3 typed, stored as 13 digits with padding.
        assert_eq!(stored_to_chars(DEFAULT_COL_CHARS, 7.), 8.43);
        assert_eq!(chars_to_stored(8.43, 7.), DEFAULT_COL_CHARS);
        assert_eq!(chars_to_stored(12.3, 7.), 13.);
        assert_eq!(stored_to_chars(13., 7.), 12.29);
        assert_eq!(stored_to_chars(chars_to_stored(0.5, 7.), 7.), 0.5);
        assert_eq!(format_size(12.29), "12.29");
        assert_eq!(format_size(30.), "30");
        assert_eq!(format_size(20.5), "20.5");
    }

    #[test]
    fn sizes_out_of_excels_range_are_refused_with_its_messages() {
        assert_eq!(parse_size("409", Axis::Rows), Ok(409.));
        assert_eq!(
            parse_size("410", Axis::Rows).unwrap_err().to_string(),
            "Row height must be between 0 and 409."
        );
        assert_eq!(
            parse_size("-1", Axis::Cols).unwrap_err().to_string(),
            "Column width must be between 0 and 255 characters."
        );
        assert_eq!(parse_size("abc", Axis::Cols), Err(SizeError::NotANumber));
    }

    #[test]
    fn the_row_height_dialog_sizes_every_selected_row_as_one_undo_step() {
        let mut s = state();
        s.select(at("A2"), false);
        assert_eq!(s.selection_row_points(), Some(15.));
        s.select(at("A4"), true);
        s.set_row_height_text("30").unwrap();
        for row in 1..=3 {
            assert_eq!(s.book.row_points(s.sheet, row), 30.);
            assert!(s.book.row_height(s.sheet, row).unwrap().custom);
        }
        assert_eq!(s.selection_row_points(), Some(30.));
        // A row of another height makes the dialog open empty.
        s.select(at("A4"), false);
        s.select(at("A5"), true);
        assert_eq!(s.selection_row_points(), None);
        s.undo();
        for row in 1..=3 {
            assert_eq!(s.book.row_height(s.sheet, row), None);
        }
        s.redo();
        assert_eq!(s.book.row_points(s.sheet, 2), 30.);
    }

    #[test]
    fn a_size_of_zero_hides_the_lines_and_another_shows_them_with_it() {
        let mut s = state();
        s.select(at("B1"), false);
        s.set_col_width_text("20").unwrap();
        s.set_col_width_text("0").unwrap();
        assert!(s.is_col_hidden(1));
        assert_eq!(s.book.col_width(s.sheet, 1), Some(chars_to_stored(20., 7.)));
        s.select(at("C3"), false);
        s.select(at("D3"), true);
        s.set_row_height_text("0").unwrap();
        assert!(s.is_row_hidden(2));
        assert_eq!(s.selection_row_points(), Some(0.));
        // Excel shows a hidden line given a size again, in one step.
        s.set_row_height_text("22").unwrap();
        assert!(!s.is_row_hidden(2));
        assert_eq!(s.book.row_points(s.sheet, 2), 22.);
        s.undo();
        assert!(s.is_row_hidden(2));
        assert_eq!(s.book.row_height(s.sheet, 2), None);
    }

    #[test]
    fn the_column_width_dialog_takes_characters_and_whole_columns() {
        let mut s = state();
        s.select_columns(2, false);
        s.select_columns(3, true);
        assert_eq!(s.selection_col_chars(), Some(8.43));
        s.set_col_width_text("12.3").unwrap();
        assert_eq!(s.book.col_width(s.sheet, 2), Some(13.));
        assert_eq!(s.book.col_width(s.sheet, 3), Some(13.));
        assert_eq!(s.selection_col_chars(), Some(12.29));
        // Setting the default width takes the columns' own away.
        s.set_col_width_text("8.43").unwrap();
        assert_eq!(s.book.col_width(s.sheet, 2), None);
        s.undo();
        s.undo();
        assert_eq!(s.book.col_width(s.sheet, 3), None);
    }

    /// Excel 365, 2026-12-27: `StandardWidth` set on a sheet whose file
    /// gives columns a width without `customWidth`.
    #[test]
    fn the_default_width_goes_to_columns_nobody_sized() {
        let mut s = state();
        let said = ColWidth {
            custom: false,
            ..ColWidth::custom(30.)
        };
        s.book.put_col_width(s.sheet, 1, Some(said));
        s.book.set_col_width(s.sheet, 2, Some(5.));
        s.set_default_col_chars(15.).unwrap();
        assert_eq!(s.col_width(1), s.default_col_width());
        assert_eq!(s.book.col_width(s.sheet, 2), Some(5.));
        s.undo();
        assert_eq!(s.col_width_setting(1), Some(said));
        assert_eq!(s.default_col_width(), 64.);
        s.redo();
        assert_eq!(s.col_width_setting(1), None);
    }

    #[test]
    fn sizing_every_row_sets_the_sheets_default_height() {
        let mut s = state();
        s.select(at("A3"), false);
        s.set_row_height_text("40").unwrap();
        s.select_columns(0, false);
        s.set_row_height_text("18").unwrap();
        assert_eq!(s.book.default_row_height(s.sheet), 18.);
        assert_eq!(s.book.row_height(s.sheet, 2), None);
        assert_eq!(s.selection_row_points(), Some(18.));
        s.undo();
        assert_eq!(s.book.default_row_height(s.sheet), 15.);
        assert_eq!(s.book.row_points(s.sheet, 2), 40.);
    }

    #[test]
    fn a_protected_sheet_refuses_sizes_unless_it_allows_formatting_lines() {
        let mut s = state();
        s.protect_sheet(SheetProtection::default(), "");
        s.select(at("A2"), false);
        s.set_row_height_text("30").unwrap();
        assert_eq!(s.book.row_height(s.sheet, 1), None);
        assert!(s.take_refusal().is_some());
        s.unprotect_sheet("").unwrap();
        s.protect_sheet(
            SheetProtection {
                format_rows: true,
                ..SheetProtection::default()
            },
            "",
        );
        s.set_row_height_text("30").unwrap();
        assert_eq!(s.book.row_points(s.sheet, 1), 30.);
        s.set_col_width_text("30").unwrap();
        assert_eq!(s.book.col_width(s.sheet, 0), None);
    }
}
