//! Where a split's bars are, in lines: a view of a sheet measures them in
//! twentieths of a point from the view's edge ([`PaneSplit`]), a custom
//! view in whole columns and rows.

use super::Book;
use crate::print::Geometry;
use crate::{Axis, CellRef, MAX_COLS, MAX_ROWS, PaneId, PaneSplit, SheetId};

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

/// A split as a custom view has it: how many columns are left of the bar
/// down and how many rows above the bar across (0 for no bar), counted
/// from the cell the top-left pane is scrolled to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSplit {
    pub cols: u32,
    pub rows: u32,
    pub top_left: CellRef,
    /// The pane last worked in.
    pub active: PaneId,
}

/// Twentieths of a point to a unit of [`Book::excel_line_size`].
fn twips_per_unit(rows: bool) -> f32 {
    if rows { 20. } else { 0.75 * 20. }
}

impl Book {
    /// How far the headings and the outline bar push the cells from the
    /// view's edge, as a file counts it in a split's place: across (past
    /// the rows' bar and headings) or down. Headings a sheet does not show
    /// take nothing.
    pub fn heading_twips(&self, sheet: SheetId, across: bool) -> f32 {
        let (axis, heading) = if across {
            (Axis::Rows, HEADING_X_TWIPS)
        } else {
            (Axis::Cols, HEADING_Y_TWIPS)
        };
        let heading = if self.show_headings(sheet) {
            heading
        } else {
            0.
        };
        let depth = self.outline_depth(sheet, axis);
        if depth == 0 || !self.show_outline_symbols(sheet) {
            return heading;
        }
        let bar = f32::from(depth + 1) * OUTLINE_LEVEL_PX + OUTLINE_MARGINS_PX;
        heading + bar * 0.75 * 20.
    }

    /// A line's size as Excel lays it out: points for a row, pixels at 96
    /// to the inch for a column, and nothing for a hidden one.
    pub fn excel_line_size(&self, sheet: SheetId, line: u32, rows: bool, geo: &Geometry) -> f32 {
        if rows {
            return if self.is_row_hidden(sheet, line) {
                0.
            } else {
                self.row_points(sheet, line)
            };
        }
        self.col_px(sheet, line, geo) * self.formula_widening(sheet)
    }

    /// A column's width in pixels at 96 to the inch, whether or not the
    /// sheet shows formulas, and nothing for a hidden one.
    pub fn col_px(&self, sheet: SheetId, col: u32, geo: &Geometry) -> f32 {
        if self.is_col_hidden(sheet, col) {
            return 0.;
        }
        let own = self.col_width(sheet, col);
        own.map_or_else(|| self.usual_col_px(sheet, geo), |w| geo.width_px(w))
    }

    /// [`Book::col_px`] of the columns without a width of their own.
    pub fn usual_col_px(&self, sheet: SheetId, geo: &Geometry) -> f32 {
        let default = self.default_col_width(sheet);
        match (default.width, default.base) {
            (Some(chars), _) => geo.width_px(chars),
            (None, Some(base)) => crate::print::base_col_px(base, geo.digit_px),
            (None, None) => geo.default_col_px,
        }
    }

    /// How many times its width a column of `sheet` is drawn: twice while
    /// the sheet shows formulas.
    pub fn formula_widening(&self, sheet: SheetId) -> f32 {
        if self.show_formulas(sheet) { 2. } else { 1. }
    }

    fn zoom_factor(&self, sheet: SheetId) -> f32 {
        f32::from(self.sheet_zoom(sheet).unwrap_or(100)) / 100.
    }

    /// The bars of `split`, a split of `sheet` as it is now, in the lines
    /// nearest to them.
    pub(super) fn split_in_lines(&self, sheet: SheetId, split: &PaneSplit) -> LineSplit {
        let count = |twips: u32, first: u32, rows: bool| {
            if twips == 0 {
                return 0;
            }
            let from_edge = twips as f32 / self.zoom_factor(sheet);
            let mut left = (from_edge - self.heading_twips(sheet, !rows)) / twips_per_unit(rows);
            let end = if rows { MAX_ROWS } else { MAX_COLS };
            let mut line = first;
            while line < end {
                let size = self.excel_line_size(sheet, line, rows, &Geometry::WINDOWS);
                if left <= size / 2. {
                    break;
                }
                left -= size;
                line += 1;
            }
            (line - first).max(1)
        };
        LineSplit {
            cols: count(split.x, split.top_left.col, false),
            rows: count(split.y, split.top_left.row, true),
            top_left: split.top_left,
            active: split.active,
        }
    }

    /// The split of `sheet`, as it is now, with its bars after the lines
    /// `split` counts.
    pub(super) fn split_at_lines(&self, sheet: SheetId, split: &LineSplit) -> PaneSplit {
        let twips = |lines: u32, first: u32, rows: bool| {
            if lines == 0 {
                return 0;
            }
            let end = if rows { MAX_ROWS } else { MAX_COLS };
            let size: f32 = (first..first.saturating_add(lines).min(end))
                .map(|l| self.excel_line_size(sheet, l, rows, &Geometry::WINDOWS))
                .sum();
            let from_edge = size * twips_per_unit(rows) + self.heading_twips(sheet, !rows);
            (from_edge * self.zoom_factor(sheet)).round() as u32
        };
        PaneSplit {
            x: twips(split.cols, split.top_left.col, false),
            y: twips(split.rows, split.top_left.row, true),
            top_left: split.top_left,
            active: split.active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_split_in_lines_comes_back() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_col_width(s, 3, Some(30.));
        book.set_row_hidden(s, 4, true);
        for zoom in [70, 100, 150] {
            book.set_sheet_zoom(s, Some(zoom));
            for (cols, rows) in [(2, 5), (0, 5), (3, 0), (1, 1)] {
                let lines = LineSplit {
                    cols,
                    rows,
                    top_left: CellRef::new(2, 1),
                    active: PaneId::BottomRight,
                };
                let split = book.split_at_lines(s, &lines);
                assert_eq!((split.x > 0, split.y > 0), (cols > 0, rows > 0));
                assert_eq!(book.split_in_lines(s, &split), lines, "at {zoom}%");
            }
        }
    }
}
