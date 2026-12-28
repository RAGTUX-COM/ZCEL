//! Drawings in the grid: where each one sits on screen, which one is
//! selected, and moving, resizing, deleting and inserting them as
//! undoable steps.

use std::sync::Arc;

use zcel_core::chart::{Chart, ChartChoice, ChartType, SeriesForm};
use zcel_core::{
    Anchor, Axis, CellRange, Drawing, DrawingId, DrawingKind, DrawingSnapshot, EMU_PER_PIXEL,
    Follows, LineEdit, Marker, Picture,
};

use super::{Change, GridState};

/// Drawings to put back, reversing a step that changed them, with those
/// that are selected then and those that are when it is done again.
#[derive(Debug, Clone)]
pub(super) struct DrawingStep(
    pub(super) DrawingSnapshot,
    pub(super) Vec<DrawingId>,
    pub(super) Vec<DrawingId>,
    /// The shape of a diagram that was selected before the step, and after.
    pub(super) [Option<(DrawingId, String)>; 2],
);

impl DrawingStep {
    pub(super) fn capture(state: &GridState) -> Self {
        let selected = match state.on_chart_sheet() {
            true => Vec::new(),
            false => state.selected_in_order(),
        };
        let node = state.diagram_node.clone();
        Self(
            state.book.drawing_snapshot(),
            selected,
            Vec::new(),
            [node, None],
        )
    }

    /// Puts these drawings back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        let [before, after] = self.3;
        Self(
            book.restore_drawings(self.0),
            self.2,
            self.1,
            [after, before],
        )
    }
}

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A corner or edge of a selected drawing, dragged to resize it: which
/// way it pulls along each axis (-1 the near side, 1 the far side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle {
    pub dx: i8,
    pub dy: i8,
}

impl Handle {
    /// The eight handles, corners first.
    pub const ALL: [Self; 8] = [
        Self { dx: -1, dy: -1 },
        Self { dx: 1, dy: -1 },
        Self { dx: -1, dy: 1 },
        Self { dx: 1, dy: 1 },
        Self { dx: 0, dy: -1 },
        Self { dx: 0, dy: 1 },
        Self { dx: -1, dy: 0 },
        Self { dx: 1, dy: 0 },
    ];

    /// `rect` with this handle pulled by (`dx`, `dy`) pixels. A corner
    /// keeps the shape's proportions when `keep_shape` is set; nothing
    /// gets smaller than `min` a side.
    pub fn pull(self, rect: Rect, (dx, dy): (f32, f32), keep_shape: bool, min: f32) -> Rect {
        let mut w = (rect.w + f32::from(self.dx) * dx).max(min);
        let mut h = (rect.h + f32::from(self.dy) * dy).max(min);
        if keep_shape && self.dx != 0 && self.dy != 0 && rect.w > 0. && rect.h > 0. {
            // The axis pulled further decides.
            let scale = (w / rect.w).max(h / rect.h);
            (w, h) = (rect.w * scale, rect.h * scale);
        }
        Rect {
            x: if self.dx < 0 {
                rect.x + rect.w - w
            } else {
                rect.x
            },
            y: if self.dy < 0 {
                rect.y + rect.h - h
            } else {
                rect.y
            },
            w,
            h,
        }
    }
}

/// The largest a picture is inserted at, in pixels at 100%.
const MAX_INSERTED: f32 = 640.;

/// The size a new chart is made at, in pixels at 100%: Excel's 5 by 3
/// inches.
pub const CHART_SIZE: (f32, f32) = (480., 288.);
/// What Insert Chart says of several areas it cannot chart: ones that
/// do not close up into a block, or whose series would read cells that
/// are apart (`docs/limitations.md`).
const SEVERAL_AREAS_CHART: &str = "zcel charts several areas when they line up as one block of \
     rows and columns, and each series reads cells side by side";

impl GridState {
    /// The current sheet's drawings, back to front.
    pub fn drawings(&self) -> impl DoubleEndedIterator<Item = &Drawing> {
        self.book.drawings(self.sheet)
    }

    /// The drawing that is selected, if one is: always the chart, on a
    /// chart sheet.
    pub fn selected_drawing(&self) -> Option<&Drawing> {
        self.book
            .drawing(self.sheet, self.drawing.or_else(|| self.chart_of_sheet())?)
    }

    /// Selects a drawing of the current sheet (ending any entry first), or
    /// none. While sheets are grouped Excel lets no drawing be selected,
    /// so a move or a Delete cannot be for one sheet of several, and on a
    /// protected sheet no locked one.
    pub fn select_drawing(&mut self, id: Option<DrawingId>) {
        if id.is_some() && (self.is_grouped() || !self.commit()) {
            return;
        }
        let id = id.filter(|id| {
            self.book.drawing(self.sheet, *id).is_some() && self.may_select_drawing(*id)
        });
        if id != self.drawing {
            self.chart_part = None;
            self.diagram_node = None;
        }
        self.drawing = id;
        self.also_drawings.1.clear();
    }

    /// Goes to the objects of the sheet from the keyboard, as Ctrl+Alt+5
    /// does: the one furthest back is selected unless one is already, and
    /// Tab goes on from it.
    pub fn enter_drawings(&mut self) {
        if self.selected_drawing().is_none() {
            let may = |d: &&Drawing| !d.hidden && self.may_select_drawing(d.id);
            let first = self.drawings().find(may).map(|d| d.id);
            self.select_drawing(first);
        }
    }

    /// Selects the drawing in front of the selected one (or behind it), as
    /// Tab does, going round at the ends. Says whether one was selected.
    pub(super) fn next_drawing(&mut self, forward: bool) -> bool {
        if self.on_chart_sheet() {
            return false;
        }
        let Some(now) = self.selected_drawing().map(|d| d.id) else {
            return false;
        };
        let ids: Vec<DrawingId> = self
            .drawings()
            .filter(|d| d.id == now || (!d.hidden && self.may_select_drawing(d.id)))
            .map(|d| d.id)
            .collect();
        let at = ids.iter().position(|id| *id == now).unwrap_or(0);
        let step = if forward { 1 } else { ids.len() - 1 };
        self.drawing = Some(ids[(at + step) % ids.len()]);
        self.also_drawings.1.clear();
        true
    }

    pub(super) fn emu_to_pixels(&self, emu: i64) -> f32 {
        emu as f32 / EMU_PER_PIXEL as f32 * self.zoom()
    }

    pub(super) fn pixels_to_emu(&self, pixels: f32) -> i64 {
        (f64::from(pixels / self.zoom()) * EMU_PER_PIXEL as f64).round() as i64
    }

    /// A column's width and a row's height at 100%, 96 pixels to the
    /// inch, which is what a marker's offset is measured in: Excel puts
    /// one of 32 pixels so far into its column on every screen and however
    /// wide that is, or at its end.
    fn excel_size(&self, col: u32, row: u32) -> (f32, f32) {
        (
            self.natural_col_width(col).max(1.),
            (self.book.row_points(self.sheet, row) * 96. / 72.).max(1.),
        )
    }

    /// Where a point in the cells is on the sheet, in pixels from its
    /// top-left corner. The offset counts as a share of the cell at 100%,
    /// so that one drawn wider or narrower than it is (while the sheet
    /// shows formulas, or at the least width) is reached into as far; a
    /// point past the end of its cell sits at the end.
    fn marker_position(&self, m: Marker) -> (f32, f32) {
        let (w, h) = self.excel_size(m.col, m.row);
        let share = |emu: i64, of: f32| (emu as f32 / EMU_PER_PIXEL as f32 / of).clamp(0., 1.);
        (
            self.col_span(0, m.col) + share(m.col_off, w) * self.shown_col_width(m.col),
            self.row_span(0, m.row) + share(m.row_off, h) * self.shown_row_height(m.row),
        )
    }

    /// The point in the cells at a position on the sheet, in pixels.
    pub(super) fn marker_at(&self, x: f32, y: f32) -> Marker {
        // In Page Layout view a page's first line has the page's margin
        // and the gap before it, which no drawing is anchored in.
        let paged = self.in_page_layout();
        let lead = |axis: Axis, line: u32| match line.checked_sub(1) {
            Some(before) if paged => self.page_leads(axis, before, line),
            _ => 0.,
        };
        let (col, col_off) = line_at(x.max(0.), zcel_core::MAX_COLS, |c| {
            (lead(Axis::Cols, c), self.shown_col_width(c))
        });
        let (row, row_off) = line_at(y.max(0.), zcel_core::MAX_ROWS, |r| {
            (lead(Axis::Rows, r), self.shown_row_height(r))
        });
        let (w, h) = self.excel_size(col, row);
        let emu = |off: f32, shown: f32, of: f32| {
            (f64::from(off / shown.max(f32::EPSILON) * of) * EMU_PER_PIXEL as f64).round() as i64
        };
        Marker::new(
            col,
            emu(col_off, self.shown_col_width(col), w),
            row,
            emu(row_off, self.shown_row_height(row), h),
        )
    }

    /// Where an anchor puts its drawing on the sheet, in pixels from the
    /// sheet's top-left corner at the current zoom.
    pub fn anchor_rect(&self, anchor: &Anchor) -> Rect {
        let sized = |(x, y): (f32, f32), size: (i64, i64)| Rect {
            x,
            y,
            w: self.emu_to_pixels(size.0),
            h: self.emu_to_pixels(size.1),
        };
        match *anchor {
            Anchor::TwoCell {
                from,
                size: Some(size),
                follows: Follows::Move,
                ..
            } => sized(self.marker_position(from), size),
            Anchor::TwoCell { from, to, .. } => {
                let (x, y) = self.marker_position(from);
                let (right, bottom) = self.marker_position(to);
                Rect {
                    x,
                    y,
                    w: (right - x).max(0.),
                    h: (bottom - y).max(0.),
                }
            }
            Anchor::OneCell { from, size } => sized(self.marker_position(from), size),
            Anchor::Absolute { pos, size } => {
                sized((self.emu_to_pixels(pos.0), self.emu_to_pixels(pos.1)), size)
            }
        }
    }

    /// The anchor of the same kind as `anchor` that puts a drawing at
    /// `rect` on the sheet.
    pub fn anchor_at(&self, anchor: &Anchor, rect: Rect) -> Anchor {
        let size = (self.pixels_to_emu(rect.w), self.pixels_to_emu(rect.h));
        match *anchor {
            Anchor::TwoCell {
                follows, size: own, ..
            } => Anchor::TwoCell {
                from: self.marker_at(rect.x, rect.y),
                to: self.marker_at(rect.x + rect.w, rect.y + rect.h),
                follows,
                size: own.map(|_| size),
            },
            Anchor::OneCell { .. } => Anchor::OneCell {
                from: self.marker_at(rect.x, rect.y),
                size,
            },
            Anchor::Absolute { .. } => Anchor::Absolute {
                pos: (self.pixels_to_emu(rect.x), self.pixels_to_emu(rect.y)),
                size,
            },
        }
    }

    /// Whether a drawing stays put along each axis when the sheet scrolls:
    /// it does when its corner is in a frozen column or row.
    pub fn drawing_frozen(&self, anchor: &Anchor) -> (bool, bool) {
        let frozen = self.frozen();
        anchor.from().map_or((false, false), |from| {
            (from.col < frozen.cols, from.row < frozen.rows)
        })
    }

    /// How far the scrolling part of the sheet is scrolled, in pixels:
    /// what to take off a sheet position to get one in the cell area.
    pub fn scrolled(&self) -> (f32, f32) {
        let frozen = self.frozen();
        // In Page Layout view the first line shown may have its page's
        // margin before it, which is part of the sheet's extent there.
        (
            self.col_span(frozen.cols, self.origin.col) - self.origin_lead(Axis::Cols),
            self.row_span(frozen.rows, self.origin.row) - self.origin_lead(Axis::Rows),
        )
    }

    /// Where a drawing is in the cell area, in pixels from its top-left
    /// corner: its place on the sheet, less the scrolling of its pane.
    pub fn drawing_rect(&self, anchor: &Anchor) -> Rect {
        let rect = self.anchor_rect(anchor);
        let (still_x, still_y) = self.drawing_frozen(anchor);
        let (sx, sy) = self.scrolled();
        Rect {
            x: rect.x - if still_x { 0. } else { sx },
            y: rect.y - if still_y { 0. } else { sy },
            ..rect
        }
    }

    /// Moves or resizes a drawing to `rect`, in sheet pixels, as one
    /// undoable step.
    pub fn place_drawing(&mut self, id: DrawingId, rect: Rect) {
        // A chart sheet's chart is where it is.
        if self.on_chart_sheet() || self.refuse_group() {
            return;
        }
        let Some(drawing) = self.book.drawing(self.sheet, id) else {
            return;
        };
        // A slicer set not to be moved or sized stays.
        if matches!(&drawing.kind, DrawingKind::Slicer(s) if s.locked) {
            return;
        }
        let rect = Rect {
            x: rect.x.max(0.),
            y: rect.y.max(0.),
            ..rect
        };
        let anchor = self.anchor_at(&drawing.anchor, rect);
        if anchor == drawing.anchor {
            return;
        }
        let before = DrawingStep::capture(self);
        self.book.set_drawing_anchor(self.sheet, id, anchor);
        self.record_drawings(before);
    }

    /// Moves the selected drawings by a pixel step (arrow keys).
    pub fn nudge_drawing(&mut self, dx: f32, dy: f32) {
        self.move_drawings(dx, dy);
    }

    /// Takes the selected drawings off the sheet, as one undoable step.
    /// Says whether there was one.
    pub fn delete_drawing(&mut self) -> bool {
        // A chart sheet's chart goes with its sheet.
        if self.on_chart_sheet() {
            return false;
        }
        let ids = self.selected_drawings();
        if ids.is_empty() {
            return false;
        }
        // Slicers and timelines take their filters with them.
        let (filtering, others): (Vec<_>, Vec<_>) = ids.into_iter().partition(|id| {
            self.book.slicer(self.sheet, *id).is_some()
                || self.book.timeline(self.sheet, *id).is_some()
        });
        let take_others = |s: &mut Self| {
            let before = DrawingStep::capture(s);
            for id in others {
                s.book.remove_drawing(s.sheet, id);
            }
            s.drawing = None;
            s.record_drawings(before);
        };
        if filtering.is_empty() {
            take_others(self);
            return true;
        }
        self.one_step(|s| {
            for id in filtering {
                let taken = match s.book.timeline(s.sheet, id) {
                    Some(_) => s.remove_timeline(id),
                    None => s.remove_slicer(id),
                };
                if let Err(e) = taken {
                    s.refuse(&e);
                    return false;
                }
            }
            take_others(s);
            true
        });
        true
    }

    /// Brings the selected drawings in front of the others, or sends them
    /// behind, as one undoable step.
    pub fn reorder_drawing(&mut self, to_front: bool) {
        let mut ids = self.selected_drawings();
        if !to_front {
            ids.reverse();
        }
        let before = DrawingStep::capture(self);
        for id in ids {
            self.book.reorder_drawing(self.sheet, id, to_front);
        }
        self.record_drawings(before);
    }

    /// Puts a picture on the sheet with its corner at the active cell, at
    /// its natural size (a pixel of the image to a pixel at 100%) unless
    /// that is very large, and selects it. One undoable step.
    pub fn insert_picture(&mut self, picture: Picture, description: Option<String>) -> bool {
        self.commit() && self.add_drawings(|s| s.put_picture(picture, description))
    }

    /// Puts pictures chosen together on the sheet, each as
    /// [`GridState::insert_picture`] does, as one undoable step, and
    /// selects them all.
    pub fn insert_pictures(&mut self, pictures: Vec<Picture>) -> bool {
        self.commit()
            && self.add_drawings(|s| {
                let put = pictures.into_iter();
                put.flat_map(|p| s.put_picture(p, None)).collect()
            })
    }

    fn put_picture(&mut self, picture: Picture, description: Option<String>) -> Vec<DrawingId> {
        let (w, h) = picture
            .pixel_size()
            .map_or((200., 200.), |(w, h)| (w as f32, h as f32));
        let scale = (MAX_INSERTED / w.max(h)).min(1.);
        let kind = DrawingKind::picture(Arc::new(picture));
        self.place_object(kind, (w * scale, h * scale), description)
    }

    /// Puts a picture on the sheet with its corner at the active cell, as
    /// large as it says it shows (in pixels at 100%), and selects it.
    pub fn insert_picture_sized(&mut self, picture: Picture, size: (f32, f32)) -> bool {
        let kind = DrawingKind::picture(Arc::new(picture));
        self.commit() && self.add_drawings(|s| s.place_object(kind, size, None))
    }

    /// Puts what Excel treats as a picture with its corner at the active
    /// cell, `w` by `h` pixels large at 100%.
    pub(super) fn place_object(
        &mut self,
        kind: DrawingKind,
        (w, h): (f32, f32),
        description: Option<String>,
    ) -> Vec<DrawingId> {
        let (w, h) = (w * self.zoom(), h * self.zoom());
        let active = self.active();
        let rect = Rect {
            x: self.col_span(0, active.col),
            y: self.row_span(0, active.row),
            w,
            h,
        };
        // A picture moves with its cell and keeps its size, as in Excel.
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: Follows::Move,
            size: Some((0, 0)),
        };
        let anchor = self.anchor_at(&like, rect);
        let id = self.book.add_drawing(self.sheet, anchor, kind, description);
        id.into_iter().collect()
    }

    /// Makes drawings on the sheet one undoable step, and selects them.
    /// Says whether they are there: a workbook marked as final, a
    /// protected sheet and a group of sheets take none.
    pub(super) fn add_drawings(&mut self, add: impl FnOnce(&mut Self) -> Vec<DrawingId>) -> bool {
        if !self.may_add_drawing() {
            return false;
        }
        let before = DrawingStep::capture(self);
        let was = before.0.clone();
        let made = add(self);
        self.select_drawings(&made);
        self.record_drawings(before);
        self.book.drawing_snapshot() != was
    }

    /// What Insert Chart draws: the selection, or the block of data
    /// around the active cell.
    pub fn chart_scope(&self) -> CellRange {
        if self.selection_is_cell() {
            self.book.current_region(self.sheet, self.active())
        } else {
            self.selection()
        }
    }

    /// The areas a chart made now draws: every area selected, or what
    /// [`GridState::chart_scope`] gives for one.
    pub fn chart_areas(&self) -> Vec<CellRange> {
        if self.several_areas() {
            self.areas()
        } else {
            vec![self.chart_scope()]
        }
    }

    /// Puts a chart of `choice` drawing the selection on the sheet, to the
    /// right of the cells it draws, and selects it. One undoable step.
    pub fn insert_chart(&mut self, choice: impl Into<ChartChoice>) -> Result<(), &'static str> {
        if !self.commit() {
            return Err("Finish the entry first");
        }
        if self.is_grouped() {
            return Err(super::group::NO_DRAWING);
        }
        let choice = choice.into();
        // In a PivotTable every chart is of the whole of it.
        if let Some(index) = self.active_pivot() {
            return self.insert_pivot_chart(index, choice);
        }
        self.one_area_to_chart()?;
        let chart = self.chart_of_scope(choice).ok_or_else(|| {
            match self.chart_of_scope(ChartType::Column) {
                Some(columns) => match choice {
                    ChartChoice::Form(form) => form.refusal(columns.all_series().count()),
                    ChartChoice::Combo(_) => None,
                }
                .unwrap_or("A combination needs two series or more"),
                None => "Select the numbers to chart, with their headings if they have them",
            }
        })?;
        self.place_chart(chart);
        Ok(())
    }

    /// Puts a combination chart of the selection on the sheet, each series
    /// in the form and on the axis `forms` gives it, as
    /// [`Self::insert_chart`] does.
    pub fn insert_combo_chart(&mut self, forms: &[SeriesForm]) -> Result<(), &'static str> {
        if !self.commit() {
            return Err("Finish the entry first");
        }
        if self.is_grouped() {
            return Err(super::group::NO_DRAWING);
        }
        if let Some(index) = self.active_pivot() {
            return self.insert_pivot_combo(index, forms);
        }
        self.one_area_to_chart()?;
        let mut chart = self
            .chart_of_scope(ChartType::Column)
            .ok_or("Select the numbers to chart, with their headings if they have them")?;
        chart.set_series_forms(forms);
        chart.style = chart.first_style();
        self.place_chart(chart);
        Ok(())
    }

    /// Puts `chart`, one recommended for the selection, beside it. One
    /// undoable step.
    pub fn insert_made_chart(&mut self, chart: Chart) -> Result<(), &'static str> {
        if !self.commit() {
            return Err("Finish the entry first");
        }
        self.place_chart(chart);
        Ok(())
    }

    /// Several areas are charted as the block they close up into, as
    /// Excel charts them; ones that make no block, or whose series would
    /// read cells that are apart, are refused (`docs/limitations.md`).
    pub(super) fn one_area_to_chart(&self) -> Result<(), &'static str> {
        match self.several_areas() && self.chart_of_scope(ChartType::Column).is_none() {
            true => Err(SEVERAL_AREAS_CHART),
            false => Ok(()),
        }
    }

    pub(super) fn chart_of_scope(&self, choice: impl Into<ChartChoice>) -> Option<Chart> {
        self.book
            .chart_from_areas(self.sheet, &self.chart_areas(), choice)
    }

    /// Puts `chart`, made of the selection, beside it and selects it.
    fn place_chart(&mut self, chart: Chart) {
        let areas = self.chart_areas();
        let scope = areas.iter().skip(1).fold(areas[0], |all, a| all.union(a));
        // Drawn as the first style of its kind draws it, which it is
        // written in.
        let chart = zcel_io::chart_in_its_style(&chart, &self.book, self.sheet);
        let zoom = self.zoom();
        let rect = Rect {
            x: self.col_span(0, (scope.end.col + 2).min(zcel_core::MAX_COLS - 1)),
            y: self.row_span(0, scope.start.row),
            w: CHART_SIZE.0 * zoom,
            h: CHART_SIZE.1 * zoom,
        };
        // A chart moves and sizes with its cells, as in Excel.
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: Follows::MoveAndSize,
            size: None,
        };
        let anchor = self.anchor_at(&like, rect);
        let before = DrawingStep::capture(self);
        let id = self.book.add_drawing(
            self.sheet,
            anchor,
            DrawingKind::Chart(Arc::new(chart)),
            None,
        );
        self.drawing = id;
        self.record_drawings(before);
    }

    /// The selected drawing's chart, if it is one.
    pub fn selected_chart(&self) -> Option<(DrawingId, Arc<Chart>)> {
        let drawing = self.selected_drawing()?;
        match &drawing.kind {
            DrawingKind::Chart(chart) => Some((drawing.id, chart.clone())),
            _ => None,
        }
    }

    /// Puts `chart` in place of what a chart drawing shows, as one
    /// undoable step.
    pub fn edit_chart(&mut self, id: DrawingId, chart: Chart) -> bool {
        let before = DrawingStep::capture(self);
        if !self.book.set_chart(self.sheet, id, chart) {
            return false;
        }
        self.record_drawings(before);
        true
    }

    /// Gives a drawing of this sheet its alternative text, or marks it as
    /// decorative, which has none, as one undoable step.
    pub fn set_alt_text(&mut self, id: DrawingId, text: Option<String>, decorative: bool) -> bool {
        if !self.commit() || self.refuse_final() || self.refuse_group() {
            return false;
        }
        let before = DrawingStep::capture(self);
        if !self.book.set_alt_text(self.sheet, id, text, decorative) {
            return false;
        }
        self.record_drawings(before);
        true
    }

    /// Moves the ranges charts read for cells inserted or deleted on this
    /// sheet as `edit` in `lanes` (see [`zcel_core::Book::shift_cells_in_charts`]),
    /// from the drawings as they were before (`before`), as part of the
    /// step pushed since the undo stack was `undo_len` long.
    pub(super) fn shift_cells_in_charts(
        &mut self,
        before: DrawingStep,
        edit: &LineEdit,
        lanes: (u32, u32),
        undo_len: usize,
    ) {
        // What a cut and paste of the cells did to the charts is replaced.
        self.book.restore_drawings(before.0.clone());
        self.book.shift_cells_in_charts(self.sheet, edit, lanes);
        self.record_drawings_since(before, undo_len);
    }

    /// Makes a change to drawings (from `before`) undoable: as part of the
    /// step pushed since the undo stack was `undo_len` long, or as a step
    /// of its own. Does nothing if they did not change.
    pub(super) fn record_drawings_since(&mut self, before: DrawingStep, undo_len: usize) {
        if self.book.drawing_snapshot() == before.0 {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.drawings = Some(before);
            return;
        }
        self.record_drawings(before);
    }

    /// Makes a change to drawings (from `before`) an undoable step. Does
    /// nothing if they did not change.
    pub(super) fn record_drawings(&mut self, before: DrawingStep) {
        if self.book.drawing_snapshot() == before.0 {
            return;
        }
        self.lay_out_sized(&before.0);
        self.revision += 1;
        self.push_change(Change {
            drawings: Some(before),
            ..Change::at(self.view())
        });
    }
}

/// The line holding position `at` along an axis of `count` lines whose
/// sizes `size` gives, and how far into it the position is. Lines of no
/// size (hidden ones) are passed over.
fn line_at(at: f32, count: u32, size: impl Fn(u32) -> (f32, f32)) -> (u32, f32) {
    /// Columns are no whole logical pixels on many screens, and their sum
    /// may miss the edge something stands on by this much.
    const HAIR: f64 = 0.02;
    let (at, mut start) = (f64::from(at), 0.);
    for line in 0..count {
        let (lead, len) = size(line);
        let first = start + f64::from(lead);
        let end = first + f64::from(len);
        if at < end - HAIR {
            let off = at - first;
            return (line, if off < HAIR { 0. } else { off as f32 });
        }
        start = end;
    }
    (count - 1, 0.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A 3 by 2 PNG, as far as its header goes.
    fn png() -> Picture {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend([0, 0, 0, 30, 0, 0, 0, 20]);
        Picture::from_bytes(bytes, None).unwrap()
    }

    fn state() -> GridState {
        let mut state = GridState::new(Book::new());
        state.set_viewport(400., 600.);
        state
    }

    /// Where Excel 365 on a 168 dpi screen, 2026-12-27, has the left edge
    /// of shapes so many EMU into column B, in points from that column's.
    #[test]
    fn an_offset_reaches_as_far_into_a_column_as_in_excel() {
        use crate::state::metrics::FontMetrics;
        let mut s = state();
        s.set_font_metrics(FontMetrics::CALIBRI, 1.75);
        let excels = [
            (None, [(304_800, 24.), (609_600, 48.), (1_000_000, 51.4)]),
            (
                Some(20.),
                [(304_800, 24.), (609_600, 48.), (1_000_000, 78.74)],
            ),
        ];
        for (width, edges) in excels {
            let default = zcel_core::DefaultColWidth { base: None, width };
            s.book.set_default_col_width(s.sheet, default);
            for (emu, points) in edges {
                let from = Marker::new(1, emu, 0, 0);
                let rect = s.anchor_rect(&Anchor::OneCell { from, size: (1, 1) });
                let into = (rect.x - s.col_width(0)) * 0.75;
                assert!((into - points).abs() < 0.1, "{width:?} {emu}: {into}");
            }
        }
    }

    /// Whatever the columns come to on the screen, a drawing put back
    /// where it is keeps its anchor.
    #[test]
    fn a_drawing_stays_on_the_edges_it_stands_on() {
        use crate::state::metrics::FontMetrics;
        for scale in [1., 1.25, 1.5, 1.75, 2.25] {
            let mut s = state();
            s.set_font_metrics(FontMetrics::CALIBRI, scale);
            s.book.set_col_width(s.sheet, 3, Some(9.3));
            for col in 0..400 {
                let from = Marker::new(col, 0, 2, 0);
                let (x, y) = s.marker_position(from);
                assert_eq!(s.marker_at(x, y), from, "{scale}");
            }
        }
    }

    /// `zcel_io`'s `embedded_objects.rs` has what is saved of each.
    #[test]
    fn an_embedded_object_is_moved_sized_and_deleted_in_a_step_each() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/metafiles/objects.xlsx");
        let mut s = GridState::new(zcel_io::load(&path).unwrap().book);
        s.set_viewport(400., 600.);
        let first = |s: &GridState| s.drawings().next().unwrap().clone();
        let object = first(&s);
        assert!(matches!(object.kind, DrawingKind::Embedded(_)));
        s.select_drawing(Some(object.id));
        let steps = s.undo_len();
        s.nudge_drawing(10., 10.);
        let moved = first(&s).anchor;
        assert_ne!(moved, object.anchor);
        let rect = s.drawing_rect(&moved);
        let larger = Rect {
            w: rect.w + 50.,
            ..rect
        };
        s.place_drawing(object.id, larger);
        assert_ne!(first(&s).anchor, moved);
        assert!(s.delete_drawing());
        assert_ne!(first(&s).id, object.id);
        assert_eq!(s.undo_len(), steps + 3);
        s.undo();
        s.undo();
        assert_eq!(first(&s).anchor, moved);
        s.undo();
        assert_eq!(first(&s), object);
    }

    #[test]
    fn a_picture_is_inserted_at_the_active_cell_and_undone() {
        let mut state = state();
        state.select(at("C4"), false);
        assert!(state.insert_picture(png(), Some("dots".into())));
        let drawing = state.selected_drawing().unwrap().clone();
        assert_eq!(drawing.name, "Picture 1");
        let rect = state.anchor_rect(&drawing.anchor);
        assert_eq!(rect.x, state.col_span(0, 2));
        assert_eq!(rect.y, state.row_span(0, 3));
        assert!((rect.w - 30.).abs() < 0.01 && (rect.h - 20.).abs() < 0.01);
        assert_eq!(drawing.anchor.from(), Some(Marker::new(2, 0, 3, 0)));
        state.undo();
        assert_eq!(state.drawings().count(), 0);
        assert!(state.selected_drawing().is_none());
        state.redo();
        assert_eq!(state.drawings().count(), 1);
    }

    #[test]
    fn drawings_are_moved_resized_hit_and_deleted() {
        let mut state = state();
        state.insert_picture(png(), None);
        let id = state.selected_drawing().unwrap().id;
        let to = Rect {
            x: 130.5,
            y: 47.,
            w: 60.,
            h: 40.,
        };
        state.place_drawing(id, to);
        let got = state.anchor_rect(&state.selected_drawing().unwrap().anchor);
        for (a, b) in [(got.x, to.x), (got.y, to.y), (got.w, to.w), (got.h, to.h)] {
            assert!((a - b).abs() < 0.01, "{got:?}");
        }
        // Selecting a cell lets go of the drawing.
        state.select(at("A1"), false);
        assert!(state.selected_drawing().is_none());
        assert!(!state.delete_drawing());
        state.select_drawing(Some(id));
        state.nudge_drawing(-1000., 3.);
        let nudged = state.anchor_rect(&state.selected_drawing().unwrap().anchor);
        assert_eq!(nudged.x, 0., "stops at the sheet's edge");
        assert!((nudged.y - 50.).abs() < 0.01);
        assert!(state.delete_drawing());
        assert_eq!(state.drawings().count(), 0);
        state.undo();
        assert_eq!(state.drawings().count(), 1);
        state.undo();
        state.undo();
        let back = state.anchor_rect(&state.drawings().next().unwrap().anchor);
        assert_eq!((back.x, back.y), (0., 0.));
    }

    #[test]
    fn drawings_scroll_with_the_sheet_unless_frozen() {
        let mut state = state();
        state.select(at("B2"), false);
        state.insert_picture(png(), None);
        let anchor = state.selected_drawing().unwrap().anchor;
        let home = state.drawing_rect(&anchor);
        state.scroll_by(3, 1);
        let scrolled = state.drawing_rect(&anchor);
        assert_eq!(scrolled.x, home.x - state.col_span(0, 1));
        assert_eq!(scrolled.y, home.y - state.row_span(0, 3));
        // Zooming scales where it sits and how large it is.
        state.scroll_by(-3, -1);
        state.set_zoom(2.);
        let zoomed = state.drawing_rect(&anchor);
        assert!((zoomed.w - 2. * home.w).abs() < 0.01);
        assert_eq!(zoomed.x, state.col_span(0, 1));
    }

    #[test]
    fn a_chart_is_made_from_the_selection_edited_and_undone() {
        use zcel_core::chart::LegendPos;
        let mut state = state();
        for (cell, text) in [
            ("B2", "Month"),
            ("C2", "Sales"),
            ("B3", "Jan"),
            ("C3", "5"),
            ("B4", "Feb"),
            ("C4", "7"),
        ] {
            state.book.set_input(state.sheet(), at(cell), text).unwrap();
        }
        state.select(at("A9"), false);
        assert!(
            state.insert_chart(ChartType::Column).is_err(),
            "nothing there"
        );
        assert_eq!(state.drawings().count(), 0);

        state.select(at("C3"), false);
        state.insert_chart(ChartType::Line).unwrap();
        let (id, chart) = state.selected_chart().unwrap();
        assert_eq!(chart.chart_type(), Some(ChartType::Line));
        let values = chart.plots[0].series[0].values.as_ref().unwrap();
        assert_eq!(values.formula.as_deref(), Some("Sheet1!$C$3:$C$4"));
        // Beside the data, two columns to the right, at Excel's size.
        let drawing = state.selected_drawing().unwrap();
        assert_eq!(drawing.anchor.from(), Some(Marker::new(4, 0, 1, 0)));
        let rect = state.anchor_rect(&drawing.anchor);
        assert!((rect.w - 480.).abs() < 1. && (rect.h - 288.).abs() < 1.);

        let mut edited = (*chart).clone();
        edited.set_type(ChartType::Pie);
        edited.set_title("Months");
        edited.legend = Some(LegendPos::Top);
        assert!(state.edit_chart(id, edited.clone()));
        assert_eq!(*state.selected_chart().unwrap().1, edited);
        state.undo();
        assert_eq!(
            state.book.drawing(state.sheet(), id).map(|d| &d.kind),
            Some(&DrawingKind::Chart(chart))
        );
        state.redo();
        assert_eq!(state.drawings().count(), 1);
        state.select_drawing(Some(id));
        assert!(state.delete_drawing());
        state.undo();
        state.undo();
        state.undo();
        assert_eq!(state.drawings().count(), 0, "the insert undone");
        assert!(!state.edit_chart(id, edited), "gone");
    }

    #[test]
    fn handles_resize_from_their_side() {
        let rect = Rect {
            x: 100.,
            y: 100.,
            w: 80.,
            h: 40.,
        };
        let right = Handle { dx: 1, dy: 0 }.pull(rect, (20., 99.), false, 8.);
        assert_eq!((right.x, right.w, right.h), (100., 100., 40.));
        let top_left = Handle { dx: -1, dy: -1 }.pull(rect, (-20., -5.), false, 8.);
        assert_eq!(
            (top_left.x, top_left.y, top_left.w, top_left.h),
            (80., 95., 100., 45.)
        );
        // A corner keeps the proportions when asked.
        let kept = Handle { dx: 1, dy: 1 }.pull(rect, (40., 0.), true, 8.);
        assert_eq!((kept.w, kept.h), (120., 60.));
        let small = Handle { dx: 1, dy: 1 }.pull(rect, (-500., -500.), false, 8.);
        assert_eq!((small.w, small.h), (8., 8.));
    }
}
