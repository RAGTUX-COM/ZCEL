//! Zoom to Selection: the largest whole percentage at which the selection
//! and the headings fit in the window, as Excel picks it.

use super::{GridState, MAX_COLS, MAX_ROWS, MAX_ZOOM, MIN_ROW_H, MIN_ZOOM, metrics};
use zcel_core::{Axis, CellRef};

/// What Excel leaves free at the edge: a selection that fills the area to
/// the pixel is shown a percent smaller.
const EDGE: f32 = 2.;

/// The largest whole percentage from 10 to 400 at which `size`, given the
/// zoom, is at most `room`; 10 when none is.
fn largest_fit(room: f32, size: impl Fn(f32) -> f32) -> u16 {
    let (mut fits, mut over) = ((MIN_ZOOM * 100.) as u16, (MAX_ZOOM * 100.) as u16 + 1);
    while over - fits > 1 {
        let middle = (fits + over) / 2;
        if size(f32::from(middle) / 100.) <= room {
            fits = middle;
        } else {
            over = middle;
        }
    }
    fits
}

impl GridState {
    /// Zooms so that the selection fills the window, and scrolls to its
    /// start along each axis on which it is not in view. Whole columns
    /// are fitted by their width alone and whole rows by their height.
    pub fn zoom_to_selection(&mut self) {
        let percent = self.selection_zoom();
        // The headings change size too, and the cells have the rest.
        let height = self.viewport_height + self.header_height();
        let width = self.viewport_width + self.header_width();
        self.set_zoom(f32::from(percent) / 100.);
        let (height, width) = (height - self.header_height(), width - self.header_width());
        let selection = self.selection();
        let frozen = self.frozen();
        let (columns, rows) = self.whole_lines();
        let mut origin = self.origin;
        let (first, last) = (selection.start, selection.end);
        if !columns
            && first.row >= frozen.rows
            && (first.row < origin.row || self.row_bottom(last.row) > height)
        {
            origin.row = first.row;
        }
        if !rows
            && first.col >= frozen.cols
            && (first.col < origin.col || self.col_right(last.col) > width)
        {
            origin.col = first.col;
        }
        self.origin = self.clamp_origin(CellRef::new(origin.row, origin.col));
    }

    /// The percentage [`GridState::zoom_to_selection`] goes to.
    fn selection_zoom(&self) -> u16 {
        let (height, width) = self.full_view;
        let (columns, rows) = self.whole_lines();
        if columns && rows {
            return (MIN_ZOOM * 100.) as u16;
        }
        let r = self.selection();
        let headings = f32::from(u8::from(self.show_headings()));
        let digits = metrics::header_px(self.header_digits, self.digit_width);
        let across = (!rows).then(|| {
            let room = width + self.header_width() - EDGE;
            largest_fit(room, |zoom| {
                let header = headings * (digits * zoom).round();
                self.span_at(Axis::Cols, r.start.col, r.end.col, zoom, header, room)
            })
        });
        let down = (!columns).then(|| {
            let room = height + self.header_height() - EDGE;
            largest_fit(room, |zoom| {
                let header = headings * (self.font_row * zoom).round().max(MIN_ROW_H);
                self.span_at(Axis::Rows, r.start.row, r.end.row, zoom, header, room)
            })
        });
        across.into_iter().chain(down).min().unwrap_or(100)
    }

    /// `from` and the pixels the lines `first..=last` take at `zoom`,
    /// hidden ones left out; no more are added once they pass `room`.
    fn span_at(&self, axis: Axis, first: u32, last: u32, zoom: f32, from: f32, room: f32) -> f32 {
        let step = |line, by| match axis {
            Axis::Rows => self.book.step_visible_rows(self.sheet, line, by),
            Axis::Cols => self.book.step_visible_cols(self.sheet, line, by),
        };
        let hidden = |line| match axis {
            Axis::Rows => self.is_row_hidden(line),
            Axis::Cols => self.is_col_hidden(line),
        };
        let end = match axis {
            Axis::Rows => MAX_ROWS,
            Axis::Cols => MAX_COLS,
        };
        let mut size = from;
        let mut line = step(first, 0);
        while line <= last && line < end && !hidden(line) && size <= room {
            size += match axis {
                Axis::Rows => self.row_height_at(line, zoom),
                Axis::Cols => self.col_width_at(line, zoom),
            };
            let next = step(line, 1);
            if next <= line {
                break;
            }
            line = next;
        }
        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, Frozen};

    fn select(s: &mut GridState, range: &str) {
        let (start, end) = range.split_once(':').unwrap_or((range, range));
        s.select(start.parse().unwrap(), false);
        s.select(end.parse().unwrap(), true);
    }

    /// Excel 365 at 175% display scale, in device pixels: columns of 120
    /// and rows of 34 at 100%, headings of 48 and 34, in an area of 1579
    /// by 683 and one of 2279 by 963.
    #[test]
    fn a_range_is_fitted_as_excel_fits_it() {
        // Columns and rows of the range, and Excel's two percentages.
        let ranges = [
            ("A1", 1, 1, 400_u16, 400_u16),
            ("A1:C10", 3, 10, 181, 257),
            ("C3:F20", 4, 18, 104, 148),
            ("A1:H20", 8, 20, 95, 133),
            ("A1:Z50", 26, 50, 39, 54),
            ("A1:AZ10", 52, 10, 24, 36),
            ("B1:B100", 1, 100, 19, 27),
            ("D4:J8", 7, 5, 177, 256),
            ("A1:K30", 11, 30, 63, 91),
            ("A1:E12", 5, 12, 154, 216),
            ("A1:G25", 7, 25, 77, 107),
            ("A1:T20", 20, 20, 64, 92),
            ("A5:A24", 1, 20, 95, 133),
        ];
        let areas = [(1579., 683.), (2279., 963.)];
        for (name, columns, rows, small, large) in ranges {
            for ((width, height), excel) in areas.into_iter().zip([small, large]) {
                let size = |header: f32, line: f32, count: i32| {
                    move |zoom: f32| (header + line * count as f32) * zoom
                };
                let across = largest_fit(width - EDGE, size(48., 120., columns));
                let down = largest_fit(height - EDGE, size(34., 34., rows));
                let fit = across.min(down);
                // Excel's lines are whole pixels of a font at the zoom,
                // which come out up to a fortieth away from the zoom.
                let near = (f32::from(excel) / 40.).max(1.);
                assert!(
                    (f32::from(fit) - f32::from(excel)).abs() <= near,
                    "{name}: {fit}, Excel {excel}"
                );
            }
        }
    }

    #[test]
    fn the_selection_fills_the_window_and_comes_into_view() {
        let mut s = GridState::new(Book::new());
        s.set_viewport(380., 880.);
        // Eighteen rows that fill the window start at its top; four
        // columns that do not fill it stay where they are.
        for (range, at) in [("A1:C10", "A1"), ("C3:F20", "A3"), ("D100:J140", "A100")] {
            for from in [0.5, 1., 2.] {
                s.set_zoom(1.);
                s.set_viewport(380., 880.);
                let area = (380. + s.header_height(), 880. + s.header_width());
                s.set_zoom(from);
                s.set_viewport(area.0 - s.header_height(), area.1 - s.header_width());
                select(&mut s, range);
                s.origin = CellRef::new(0, 0);
                s.zoom_to_selection();
                s.set_viewport(area.0 - s.header_height(), area.1 - s.header_width());
                let r = s.selection();
                assert!(s.row_bottom(r.end.row) <= s.viewport_height(), "{range}");
                assert!(s.col_right(r.end.col) <= s.viewport_width(), "{range}");
                assert_eq!(s.origin.to_string(), at, "{range} from {from}");
                let zoom = s.zoom();
                s.zoom_to_selection();
                assert_eq!(s.zoom(), zoom, "{range} from {from}");
            }
        }
    }

    #[test]
    fn whole_lines_are_fitted_along_one_axis() {
        let zoomed = |range: &str| {
            let mut s = GridState::new(Book::new());
            s.set_viewport(380., 880.);
            select(&mut s, range);
            s.zoom_to_selection();
            (s.zoom() * 100.).round()
        };
        assert_eq!(zoomed("A1:XFD1048576"), 10.);
        assert_eq!(zoomed("A1:A1048576"), 400.);
        assert_eq!(zoomed("A1:XFD1"), 400.);
        assert_eq!(zoomed("A1:XFD1000"), 10.);
        assert!(zoomed("A1:M1048576") > 90.);
    }

    #[test]
    fn hidden_lines_take_no_room_and_frozen_ones_stay() {
        let mut s = GridState::new(Book::new());
        s.set_viewport(380., 880.);
        select(&mut s, "A1:B40");
        s.zoom_to_selection();
        let all = s.zoom();
        let sheet = s.sheet();
        for row in 5..35 {
            s.book.set_row_hidden(sheet, row, true);
        }
        s.zoom_to_selection();
        assert!(s.zoom() > all * 2.);
        s.book.set_frozen(sheet, Frozen { rows: 1, cols: 1 });
        s.zoom_to_selection();
        assert_eq!(s.origin.to_string(), "B2");
    }

    #[test]
    fn columns_that_show_formulas_are_fitted_twice_as_wide() {
        let mut s = GridState::new(Book::new());
        s.set_full_view(600., 1000.);
        select(&mut s, "A1:H2");
        s.zoom_to_selection();
        let zoom = s.zoom();
        s.toggle_show_formulas();
        s.zoom_to_selection();
        assert!((s.zoom() * 2. - zoom).abs() < 0.1, "{} {zoom}", s.zoom());
    }
}
