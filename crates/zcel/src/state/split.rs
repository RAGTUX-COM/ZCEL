//! Split panes: the view cut by a bar across, a bar down, or both, into
//! panes that scroll on their own. Panes side by side share their rows and
//! scroll up and down together; panes one above the other share their
//! columns. View > Split cuts the view at the active cell, the bars are
//! dragged to move them (and off the edge to take them away), and Freeze
//! Panes turns a split into frozen panes at the bars, as Excel does.
//!
//! The rest of the state knows one scrolling area: `origin` and the
//! viewport. With a split, those are the *entered* pane's: entering a pane
//! files the scroll position of the one left in the split's row and column
//! slots and takes up the new one's, so every scrolling and drawing rule
//! works unchanged within a pane. The window enters each pane in turn to
//! draw it, and the pane last clicked (the active one) between events,
//! where the keyboard scrolls it.
//!
//! A split is part of where a sheet was left, like its scroll position:
//! per window, saved with the file (in twentieths of a point, measured as
//! Excel lays a sheet out) and not an undo step.

use zcel_core::print::Geometry;
use zcel_core::{Axis, CellRef, MAX_COLS, MAX_ROWS, PaneId, PaneSplit, SheetId};

use super::{GridState, MIN_COL_WIDTH, MIN_ROW_H};

/// The thickness of a split bar, in pixels.
pub const SPLIT_BAR: f32 = 6.;
/// A bar dragged closer than this to an edge goes.
const SNAP: f32 = 12.;
/// Excel's row headings are this wide, and its column headings this high,
/// in twentieths of a point, at 100 % (as files measure a split from the
/// view's edge).
const HEADING_X_TWIPS: f32 = 390.;
const HEADING_Y_TWIPS: f32 = 300.;
/// The outline bar's share of the same, in pixels at 96 to the inch: a
/// square for each level and the margins. Excel wrote 77.7 for four
/// levels and 58.9 for three on a screen at 175 %.
const OUTLINE_LEVEL_PX: f32 = 19.;
const OUTLINE_MARGINS_PX: f32 = 2.;

/// Where a view is split, in whole pixels from the cell area's top-left
/// corner, and where each band of panes is scrolled to. `x` is the width
/// of the left panes and `y` the height of the top ones, 0 for no bar;
/// `rows` holds the first row of the top panes and of the bottom ones,
/// `cols` the first column of the left panes and of the right ones. With
/// no bar along an axis only the second band shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub x: u32,
    pub y: u32,
    pub rows: [u32; 2],
    pub cols: [u32; 2],
}

impl Split {
    /// The panes it makes, top to bottom and left to right.
    pub fn panes(&self) -> Vec<PaneId> {
        let rows: &[bool] = if self.y > 0 { &[false, true] } else { &[true] };
        let cols: &[bool] = if self.x > 0 { &[false, true] } else { &[true] };
        rows.iter()
            .flat_map(|&bottom| cols.iter().map(move |&right| PaneId::of(right, bottom)))
            .collect()
    }

    fn origin(&self, pane: PaneId) -> CellRef {
        CellRef::new(
            self.rows[usize::from(pane.is_bottom())],
            self.cols[usize::from(pane.is_right())],
        )
    }

    fn file(&mut self, pane: PaneId, origin: CellRef) {
        self.rows[usize::from(pane.is_bottom())] = origin.row;
        self.cols[usize::from(pane.is_right())] = origin.col;
    }

    /// The pane that exists nearest `pane`: with one bar, a pane on the
    /// missing side is the one band there is.
    fn existing(&self, pane: PaneId) -> PaneId {
        PaneId::of(
            pane.is_right() || self.x == 0,
            pane.is_bottom() || self.y == 0,
        )
    }
}

/// Where a pane is in the cell area and how big it is, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneBounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl GridState {
    /// The current sheet's split, if its view is split.
    pub fn split(&self) -> Option<Split> {
        self.split.map(|mut s| {
            s.file(self.pane, self.origin);
            s
        })
    }

    /// Height of the entered pane's cell area (the whole one unsplit).
    pub fn viewport_height(&self) -> f32 {
        self.viewport_height
    }

    pub fn viewport_width(&self) -> f32 {
        self.viewport_width
    }

    /// The pane the keyboard works in.
    pub fn active_pane(&self) -> PaneId {
        self.active_pane
    }

    /// The pane the scrolling state is that of now.
    pub fn entered_pane(&self) -> PaneId {
        self.pane
    }

    /// Where `pane` lies in the cell area.
    pub fn pane_bounds(&self, pane: PaneId) -> PaneBounds {
        let (height, width) = self.full_view;
        let Some(s) = self.split else {
            return PaneBounds {
                left: 0.,
                top: 0.,
                width,
                height,
            };
        };
        let (x, y) = (s.x as f32, s.y as f32);
        let (left, w) = match (s.x > 0, pane.is_right()) {
            (true, false) => (0., x),
            (true, true) => (x + SPLIT_BAR, (width - x - SPLIT_BAR).max(MIN_COL_WIDTH)),
            (false, _) => (0., width),
        };
        let (top, h) = match (s.y > 0, pane.is_bottom()) {
            (true, false) => (0., y),
            (true, true) => (y + SPLIT_BAR, (height - y - SPLIT_BAR).max(MIN_ROW_H)),
            (false, _) => (0., height),
        };
        PaneBounds {
            left,
            top,
            width: w,
            height: h,
        }
    }

    /// Makes `pane` the one whose scrolling the state works with, filing
    /// away the scroll position of the one it was.
    pub fn enter_pane(&mut self, pane: PaneId) {
        let Some(mut split) = self.split else {
            return;
        };
        let pane = split.existing(pane);
        split.file(self.pane, self.origin);
        self.split = Some(split);
        self.pane = pane;
        let bounds = self.pane_bounds(pane);
        self.viewport_height = bounds.height.max(MIN_ROW_H);
        self.viewport_width = bounds.width.max(MIN_COL_WIDTH);
        self.origin = self.clamp_origin(split.origin(pane));
    }

    /// Makes `pane` the active one: clicks land there and the keyboard
    /// scrolls it.
    pub fn activate_pane(&mut self, pane: PaneId) {
        if let Some(split) = self.split {
            self.active_pane = split.existing(pane);
            self.enter_pane(self.active_pane);
        }
    }

    /// Runs `f` in `pane`, then goes back to the pane that was entered.
    #[cfg(test)]
    pub fn in_pane<T>(&mut self, pane: PaneId, f: impl FnOnce(&mut Self) -> T) -> T {
        let was = self.pane;
        self.enter_pane(pane);
        let out = f(self);
        self.enter_pane(was);
        out
    }

    /// The viewport as the whole cell area, before any split cuts it.
    pub(super) fn set_full_view(&mut self, height: f32, width: f32) {
        self.full_view = (height, width);
        if let Some(s) = &mut self.split {
            // The bars stay inside the area, leaving a line beside them.
            let max_x = (width - SPLIT_BAR - MIN_COL_WIDTH).max(0.) as u32;
            let max_y = (height - SPLIT_BAR - MIN_ROW_H).max(0.) as u32;
            s.x = s.x.min(max_x);
            s.y = s.y.min(max_y);
            if s.x == 0 && s.y == 0 {
                self.split = None;
            }
        }
        if self.split.is_some() {
            let pane = self.pane;
            self.enter_pane(pane);
        } else {
            self.pane = PaneId::BottomRight;
            self.active_pane = PaneId::BottomRight;
            self.viewport_height = height;
            self.viewport_width = width;
        }
    }

    /// View > Split: cuts the view above and left of the active cell, or
    /// into four equal panes when the active cell is at the view's top
    /// left. Frozen panes are unfrozen first. Each pane starts where the
    /// view was.
    pub fn split_view(&mut self) {
        if self.split.is_some() {
            return;
        }
        if !self.frozen().is_none() {
            self.unfreeze_panes();
        }
        let (height, width) = self.full_view;
        let mut x = self.col_offset(self.active.col).max(0.);
        let mut y = self.row_offset(self.active.row).max(0.);
        if x >= width - MIN_COL_WIDTH || y >= height - MIN_ROW_H || (x <= 0. && y <= 0.) {
            x = (width / 2.).floor();
            y = (height / 2.).floor();
        }
        let origin = self.origin;
        // The panes past a bar start at the active cell, so it stays put.
        let after = |at: u32, start: u32, cut: f32| if cut > 0. { at } else { start };
        self.split = Some(Split {
            x: x as u32,
            y: y as u32,
            rows: [origin.row, after(self.active.row, origin.row, y)],
            cols: [origin.col, after(self.active.col, origin.col, x)],
        });
        self.pane = PaneId::BottomRight;
        self.origin = self.split.expect("just set").origin(PaneId::BottomRight);
        self.active_pane = PaneId::BottomRight;
        let (h, w) = self.full_view;
        self.set_full_view(h, w);
        self.scroll_into_view(self.active);
    }

    /// View > Remove Split: one pane again, where the active one was.
    pub fn remove_split(&mut self) {
        if self.split.is_none() {
            return;
        }
        let origin = self.origin;
        self.split = None;
        let (h, w) = self.full_view;
        self.set_full_view(h, w);
        self.origin = self.clamp_origin(origin);
    }

    /// Drags a split bar: `x` (the left panes' width) or `y` (the top
    /// panes' height), in pixels from the cell area's corner. A bar
    /// dragged to an edge goes; the last one gone takes the split with it.
    pub fn move_split(&mut self, x: Option<f32>, y: Option<f32>) {
        let Some(mut s) = self.split() else {
            return;
        };
        let (height, width) = self.full_view;
        let place = |v: f32, room: f32| -> u32 {
            if v < SNAP || v > room - SNAP {
                0
            } else {
                v.round() as u32
            }
        };
        if let Some(x) = x {
            let was = s.x;
            s.x = place(x, width);
            if was == 0 && s.x > 0 {
                s.cols[0] = s.cols[1];
            }
        }
        if let Some(y) = y {
            let was = s.y;
            s.y = place(y, height);
            if was == 0 && s.y > 0 {
                s.rows[0] = s.rows[1];
            }
        }
        let active = self.active_pane;
        self.split = (s.x > 0 || s.y > 0).then_some(s);
        self.pane = match self.split {
            Some(s) => s.existing(self.pane),
            None => PaneId::BottomRight,
        };
        if let Some(s) = self.split {
            self.origin = s.origin(self.pane);
        }
        let (h, w) = self.full_view;
        self.set_full_view(h, w);
        if let Some(s) = self.split {
            self.active_pane = s.existing(active);
            self.enter_pane(self.active_pane);
        }
    }

    /// Where Freeze Panes freezes a split view: at the first row and
    /// column that do not wholly show in the top-left pane, counted from
    /// the sheet's start (frozen rows always start at the first).
    pub(super) fn split_to_freeze(&mut self) -> Option<CellRef> {
        let s = self.split()?;
        let fit = |this: &Self, first: u32, room: f32, rows: bool| -> u32 {
            let mut at = first;
            let mut used = 0.;
            let last = if rows { MAX_ROWS } else { MAX_COLS } - 1;
            while at < last {
                let size = if rows {
                    this.shown_row_height(at)
                } else {
                    this.shown_col_width(at)
                };
                if used + size > room {
                    break;
                }
                used += size;
                at += 1;
            }
            at
        };
        let row = if s.y > 0 {
            fit(self, s.rows[0], s.y as f32, true)
        } else {
            0
        };
        let col = if s.x > 0 {
            fit(self, s.cols[0], s.x as f32, false)
        } else {
            0
        };
        self.remove_split();
        Some(CellRef::new(row, col))
    }

    // ---- Files ---------------------------------------------------------

    /// How far the headings and the outline bar push the cells from the
    /// view's edge, as a file counts it in a split's place: across (past
    /// the rows' bar and headings) or down. Headings a sheet does not show
    /// take nothing.
    fn heading_twips(&self, sheet: SheetId, across: bool) -> f32 {
        let (axis, heading) = if across {
            (Axis::Rows, HEADING_X_TWIPS)
        } else {
            (Axis::Cols, HEADING_Y_TWIPS)
        };
        let heading = if self.book.show_headings(sheet) {
            heading
        } else {
            0.
        };
        let depth = self.book.outline_depth(sheet, axis);
        if depth == 0 || !self.book.show_outline_symbols(sheet) {
            return heading;
        }
        let bar = f32::from(depth + 1) * OUTLINE_LEVEL_PX + OUTLINE_MARGINS_PX;
        heading + bar * 0.75 * 20.
    }

    /// A split as a file stores it for `sheet`: bars measured as Excel lays
    /// the sheet out, from the view's edge headings included, in twentieths
    /// of a point, all of it at the zoom, which is `sheet`'s.
    pub(super) fn split_to_file(&self, sheet: SheetId, s: &Split, active: PaneId) -> PaneSplit {
        let geo = Geometry::WINDOWS;
        let x = if s.x > 0 {
            let px = self.excel_span(sheet, s.cols[0], s.x as f32, false, &geo);
            let twips = px * 0.75 * 20. + self.heading_twips(sheet, true);
            (twips * self.zoom).round() as u32
        } else {
            0
        };
        let y = if s.y > 0 {
            let points = self.excel_span(sheet, s.rows[0], s.y as f32, true, &geo);
            let twips = points * 20. + self.heading_twips(sheet, false);
            (twips * self.zoom).round() as u32
        } else {
            0
        };
        PaneSplit {
            x,
            y,
            top_left: CellRef::new(s.rows[0], s.cols[0]),
            active: PaneId::of(
                active.is_right() || s.x == 0,
                active.is_bottom() || s.y == 0,
            ),
        }
    }

    /// A file's split for `sheet`, scrolled so its bottom-right pane starts
    /// at `bottom_right`, in this view's pixels: each bar after the same
    /// lines (and part of a line) Excel's would be.
    pub(super) fn split_from_file(
        &self,
        sheet: SheetId,
        file: &PaneSplit,
        bottom_right: CellRef,
    ) -> Option<Split> {
        let geo = Geometry::WINDOWS;
        let x = if file.x > 0 {
            let twips = file.x as f32 / self.zoom;
            let excel_px = ((twips - self.heading_twips(sheet, true)) / 20. / 0.75).max(0.);
            self.zcel_span(sheet, file.top_left.col, excel_px, false, &geo)
        } else {
            0.
        };
        let y = if file.y > 0 {
            let twips = file.y as f32 / self.zoom;
            let points = ((twips - self.heading_twips(sheet, false)) / 20.).max(0.);
            self.zcel_span(sheet, file.top_left.row, points, true, &geo)
        } else {
            0.
        };
        let (x, y) = (x.round() as u32, y.round() as u32);
        (x > 0 || y > 0).then_some(Split {
            x,
            y,
            rows: [
                if y > 0 {
                    file.top_left.row
                } else {
                    bottom_right.row
                },
                bottom_right.row,
            ],
            cols: [
                if x > 0 {
                    file.top_left.col
                } else {
                    bottom_right.col
                },
                bottom_right.col,
            ],
        })
    }

    /// A line's size on `sheet` in this view's pixels, and as Excel sizes
    /// it: pixels at 96 to the inch for columns, points for rows.
    fn line_sizes(&self, sheet: SheetId, line: u32, rows: bool, geo: &Geometry) -> (f32, f32) {
        if rows {
            if self.book.is_row_hidden(sheet, line) {
                return (0., 0.);
            }
            let points = self.book.row_points(sheet, line);
            (self.points_to_pixels(points), points)
        } else {
            if self.book.is_col_hidden(sheet, line) {
                return (0., 0.);
            }
            match self.book.col_width(sheet, line) {
                Some(chars) => (self.chars_to_pixels(chars), geo.width_px(chars)),
                None => {
                    let default = self.book.default_col_width(sheet);
                    let excel = match (default.width, default.base) {
                        (Some(width), _) => geo.width_px(width),
                        (None, Some(base)) => super::metrics::base_col_px(base, geo.digit_px),
                        (None, None) => geo.default_col_px,
                    };
                    (self.default_col_width(), excel)
                }
            }
        }
    }

    /// How far Excel reaches across the lines from `first` that take
    /// `pixels` of this view.
    fn excel_span(
        &self,
        sheet: SheetId,
        first: u32,
        pixels: f32,
        rows: bool,
        geo: &Geometry,
    ) -> f32 {
        let mut left = pixels;
        let mut out = 0.;
        let mut line = first;
        let last = if rows { MAX_ROWS } else { MAX_COLS };
        while left > 0. && line < last {
            let (ours, theirs) = self.line_sizes(sheet, line, rows, geo);
            if ours > 0. {
                let part = (left / ours).min(1.);
                out += part * theirs;
                left -= ours;
            }
            line += 1;
        }
        out
    }

    /// How much of this view the lines from `first` take that reach
    /// `excel` across in Excel.
    fn zcel_span(&self, sheet: SheetId, first: u32, excel: f32, rows: bool, geo: &Geometry) -> f32 {
        let mut left = excel;
        let mut out = 0.;
        let mut line = first;
        let last = if rows { MAX_ROWS } else { MAX_COLS };
        while left > 0. && line < last {
            let (ours, theirs) = self.line_sizes(sheet, line, rows, geo);
            if theirs > 0. {
                let part = (left / theirs).min(1.);
                out += part * ours;
                left -= theirs;
            }
            line += 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::DEFAULT_ROW_H;
    use super::*;
    use zcel_core::{Book, Direction, Frozen};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Twenty rows by ten 96px columns.
    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_digit_width(11.);
        s.set_viewport(20. * DEFAULT_ROW_H, 10. * 96.);
        s
    }

    #[test]
    fn splitting_at_the_active_cell_makes_four_panes() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        let split = s.split().unwrap();
        assert_eq!((split.x, split.y), (192, 80));
        assert_eq!(split.panes().len(), 4);
        assert_eq!(s.active_pane(), PaneId::BottomRight);
        assert_eq!(s.origin(), at("C5"));
        let br = s.pane_bounds(PaneId::BottomRight);
        assert_eq!((br.left, br.top), (192. + SPLIT_BAR, 80. + SPLIT_BAR));
        s.remove_split();
        assert!(s.split().is_none());
        assert_eq!(s.visible_cols(), 10);
    }

    #[test]
    fn panes_side_by_side_share_rows_and_stacked_ones_share_columns() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        s.scroll_by(30, 4);
        assert_eq!(s.origin(), at("G35"));
        // The bottom-left pane scrolled down with it, but kept its columns.
        s.enter_pane(PaneId::BottomLeft);
        assert_eq!(s.origin(), at("A35"));
        s.enter_pane(PaneId::TopRight);
        assert_eq!(s.origin(), at("G1"));
        // Scrolling the top-left pane leaves the bottom-right one alone.
        s.in_pane(PaneId::TopLeft, |s| s.scroll_by(2, 1));
        s.enter_pane(PaneId::BottomRight);
        assert_eq!(s.origin(), at("G35"));
        s.enter_pane(PaneId::TopRight);
        assert_eq!(s.origin(), at("G3"));
        s.enter_pane(PaneId::BottomLeft);
        assert_eq!(s.origin(), at("B35"));
    }

    #[test]
    fn the_keyboard_scrolls_the_active_pane() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        s.activate_pane(PaneId::TopLeft);
        // The top-left pane is two columns by four rows.
        s.select(at("A1"), false);
        for _ in 0..6 {
            s.arrow(Direction::Down, false);
        }
        assert_eq!(s.origin(), at("A4"), "the top pane follows the cell");
        s.enter_pane(PaneId::BottomRight);
        assert_eq!(s.origin(), at("C5"), "the bottom one stays");
    }

    #[test]
    fn bars_move_and_go_at_the_edges() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        s.move_split(Some(300.), None);
        assert_eq!(s.split().unwrap().x, 300);
        s.move_split(None, Some(2.));
        let split = s.split().unwrap();
        assert_eq!((split.x, split.y), (300, 0));
        assert_eq!(
            split.panes(),
            [PaneId::TopLeft, PaneId::TopRight].map(|p| PaneId::of(p.is_right(), true))
        );
        s.move_split(Some(955.), None);
        assert!(s.split().is_none(), "the last bar off the edge");
    }

    #[test]
    fn a_split_stays_put_through_inserted_and_deleted_lines_and_their_undo() {
        // As in Excel, whose panes keep their rows and columns, and their
        // bars their places, when lines go in or out above or left of them.
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        s.in_pane(PaneId::TopLeft, |s| s.scroll_by(1, 0));
        // Work in the top-left pane, on cells it shows, so nothing scrolls
        // to show them.
        s.activate_pane(PaneId::TopLeft);
        let before = s.split().unwrap();
        s.select(at("A3"), false);
        s.insert_lines(zcel_core::Axis::Rows).unwrap();
        s.select_columns(0, false);
        s.insert_lines(zcel_core::Axis::Cols).unwrap();
        assert_eq!(s.split(), Some(before));
        s.select(at("A3"), false);
        s.delete_lines(zcel_core::Axis::Rows).unwrap();
        assert_eq!(s.split(), Some(before));
        s.undo();
        s.undo();
        s.undo();
        assert_eq!(s.split(), Some(before), "undo leaves the panes as they are");
    }

    #[test]
    fn freezing_a_split_freezes_at_its_bars() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        s.freeze_panes().unwrap();
        assert!(s.split().is_none());
        assert_eq!(s.frozen(), Frozen::new(4, 2));
    }

    #[test]
    fn splits_go_to_files_and_back() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        s.in_pane(PaneId::TopLeft, |s| s.scroll_by(1, 0));
        let sheet = s.sheet();
        let split = s.split().unwrap();
        let file = s.split_to_file(sheet, &split, PaneId::BottomRight);
        // Two default columns are 128 pixels in Excel, 96 points; four
        // rows 60 points; plus Excel's headings.
        assert_eq!(file.x, 96 * 20 + 390);
        assert_eq!(file.y, 60 * 20 + 300);
        assert_eq!(file.top_left, at("A2"));
        let back = s.split_from_file(sheet, &file, at("C5")).unwrap();
        assert_eq!(back, split);
        // Saving the view puts the split in the book, and a new view of
        // the book takes it up.
        s.store_views();
        assert_eq!(s.book.sheet_split(sheet), Some(file));
        let mut again = GridState::new(s.book.clone());
        again.set_digit_width(11.);
        again.set_viewport(20. * DEFAULT_ROW_H, 10. * 96.);
        assert!(again.split().is_some());
    }

    #[test]
    fn a_files_split_counts_the_outline_bars() {
        let mut s = state();
        s.select(at("C5"), false);
        s.split_view();
        let (sheet, split) = (s.sheet(), s.split().unwrap());
        let plain = s.split_to_file(sheet, &split, PaneId::BottomRight);
        for rows in [1..=8, 2..=5, 3..=4] {
            s.book.group_lines(sheet, Axis::Rows, rows).unwrap();
        }
        for cols in [1..=4, 2..=3] {
            s.book.group_lines(sheet, Axis::Cols, cols).unwrap();
        }
        let file = s.split_to_file(sheet, &split, PaneId::BottomRight);
        // The rows' bar has four squares and the columns' three: Excel
        // put 1166 and 883 twentieths of a point more.
        assert_eq!((file.x - plain.x, file.y - plain.y), (1170, 885));
        let back = s.split_from_file(sheet, &file, at("C5")).unwrap();
        assert_eq!(back, split);
        s.book.set_show_outline_symbols(sheet, false);
        let hidden = s.split_to_file(sheet, &split, PaneId::BottomRight);
        assert_eq!(hidden, plain);
    }
}
