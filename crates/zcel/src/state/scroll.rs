//! Scrollbars: how far the sheet scrolls along each axis, where the thumb
//! sits for the current origin, and which origin a dragged thumb asks for.
//!
//! The scrollable part of a sheet runs from the first scrolling line (after
//! the frozen ones) to a little past the used range or the current view,
//! whichever reaches further, as other spreadsheets do: the bar covers what
//! the sheet holds, with room to scroll on past it.

use zcel_core::{Axis, CellRef, MAX_COLS, MAX_ROWS};

use super::GridState;

/// How far a thumb must be dragged past the end of a track, in lines
/// beyond the used range, as a share of the lines on screen.
const MARGIN: f32 = 0.5;

/// One axis of scrolling, in lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollBar {
    /// The first line that scrolls (the ones before it are frozen).
    pub first: u32,
    /// One past the last line the bar reaches.
    pub end: u32,
    /// The line at the top (or left) of the scrolling part of the view.
    pub origin: u32,
    /// How many lines the view shows at once.
    pub visible: u32,
}

impl ScrollBar {
    /// Lines the bar covers.
    fn total(&self) -> u32 {
        self.end.saturating_sub(self.first).max(1)
    }

    /// The thumb's offset along a `track` pixels long and its length, at
    /// least `min_len`: as long a share of the track as the view is of
    /// the lines, placed where the origin is among them.
    pub fn thumb(&self, track: f32, min_len: f32) -> (f32, f32) {
        let (total, visible) = (self.total() as f32, self.visible.min(self.total()) as f32);
        let len = (track * visible / total).max(min_len).min(track);
        let scrollable = total - visible;
        let offset = if scrollable <= 0. {
            0.
        } else {
            let at = (self.origin.saturating_sub(self.first) as f32).min(scrollable);
            (track - len) * at / scrollable
        };
        (offset.max(0.), len)
    }

    /// The origin that puts the thumb `offset` pixels along the track.
    pub fn line_at(&self, track: f32, min_len: f32, offset: f32) -> u32 {
        let (_, len) = self.thumb(track, min_len);
        let room = track - len;
        if room <= 0. {
            return self.first;
        }
        let scrollable = (self.total() - self.visible.min(self.total())) as f32;
        let at = (offset.clamp(0., room) / room * scrollable).round() as u32;
        self.first + at
    }
}

impl GridState {
    /// The scrollbar along `axis` for the current sheet and view.
    pub fn scroll_bar(&self, axis: Axis) -> ScrollBar {
        let frozen = self.frozen();
        let used = self.book.used_range(self.sheet);
        let (first, origin, visible, used_end, max) = match axis {
            Axis::Rows => (
                frozen.rows,
                self.origin.row,
                self.visible_rows(),
                used.map_or(0, |r| r.end.row + 1),
                MAX_ROWS,
            ),
            Axis::Cols => (
                frozen.cols,
                self.origin.col,
                self.visible_cols(),
                used.map_or(0, |r| r.end.col + 1),
                MAX_COLS,
            ),
        };
        let margin = (visible as f32 * MARGIN).ceil() as u32;
        let end = used_end
            .max(origin.saturating_add(visible))
            .saturating_add(margin)
            .clamp(first.saturating_add(visible.max(1)), max);
        ScrollBar {
            first,
            end,
            origin,
            visible,
        }
    }

    /// Scrolls so that `line` is the first scrolling line along `axis`, as
    /// far as the sheet allows.
    pub fn scroll_to(&mut self, axis: Axis, line: u32) {
        let origin = match axis {
            Axis::Rows => CellRef::new(line, self.origin.col),
            Axis::Cols => CellRef::new(self.origin.row, line),
        };
        self.origin = self.clamp_origin(origin);
    }
}

#[cfg(test)]
mod tests {
    use super::super::DEFAULT_ROW_H;
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Ten rows by five 96px columns.
    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_digit_width(11.);
        s.set_viewport(10. * DEFAULT_ROW_H, 5. * 96.);
        s
    }

    #[test]
    fn the_bar_covers_the_used_range_and_a_margin() {
        let mut s = state();
        let bar = s.scroll_bar(Axis::Rows);
        assert_eq!((bar.first, bar.origin, bar.visible), (0, 0, 10));
        assert_eq!(
            bar.end, 15,
            "an empty sheet: a screen and half a screen more"
        );

        s.set_cell(at("C40"), "x").unwrap();
        let bar = s.scroll_bar(Axis::Rows);
        assert_eq!(bar.end, 45, "the used range plus the margin");
        assert_eq!(
            s.scroll_bar(Axis::Cols).end,
            5 + 3,
            "the five columns on screen reach past C, plus half a screen"
        );

        s.scroll_to(Axis::Rows, 100);
        let bar = s.scroll_bar(Axis::Rows);
        assert_eq!(
            (bar.origin, bar.end),
            (100, 115),
            "the view reaches further than the data"
        );
    }

    #[test]
    fn frozen_lines_are_not_part_of_the_bar() {
        let mut s = state();
        s.set_cell(at("A30"), "x").unwrap();
        s.freeze_top_row().unwrap();
        let bar = s.scroll_bar(Axis::Rows);
        assert_eq!((bar.first, bar.origin), (1, 1));
        assert_eq!(bar.visible, 9);
        s.scroll_to(Axis::Rows, 0);
        assert_eq!(s.origin(), at("A2"), "cannot scroll into the frozen rows");
    }

    #[test]
    fn thumb_geometry() {
        let bar = ScrollBar {
            first: 0,
            end: 40,
            origin: 0,
            visible: 10,
        };
        assert_eq!(
            bar.thumb(200., 20.),
            (0., 50.),
            "a quarter of the lines, a quarter of the track"
        );
        let bar = ScrollBar { origin: 15, ..bar };
        assert_eq!(
            bar.thumb(200., 20.),
            (75., 50.),
            "halfway through the 30 scrollable lines"
        );
        let bar = ScrollBar { origin: 30, ..bar };
        assert_eq!(bar.thumb(200., 20.), (150., 50.), "the end of the track");
        // Dragging maps back: the offset the thumb has gives its origin.
        for origin in [0, 7, 15, 29, 30] {
            let bar = ScrollBar { origin, ..bar };
            let (offset, _) = bar.thumb(200., 20.);
            assert_eq!(bar.line_at(200., 20., offset), origin);
        }
        assert_eq!(bar.line_at(200., 20., -50.), 0, "clamped at the start");
        assert_eq!(bar.line_at(200., 20., 999.), 30, "clamped at the end");

        let huge = ScrollBar {
            first: 0,
            end: 1_000_000,
            origin: 0,
            visible: 10,
        };
        assert_eq!(
            huge.thumb(200., 20.).1,
            20.,
            "never thinner than the minimum"
        );
        let fits = ScrollBar {
            first: 0,
            end: 8,
            origin: 0,
            visible: 10,
        };
        assert_eq!(
            fits.thumb(200., 20.),
            (0., 200.),
            "everything on screen fills the track"
        );
        assert_eq!(fits.line_at(200., 20., 100.), 0);

        // At the end of the sheet: row 1,048,576 at the bottom of the
        // view, the thumb at the end of the track, and the end of the
        // track maps back to it, f32 rounding and all.
        let last = ScrollBar {
            first: 0,
            end: MAX_ROWS,
            origin: MAX_ROWS - 40,
            visible: 40,
        };
        let (offset, len) = last.thumb(600., 24.);
        assert_eq!(offset + len, 600.);
        assert_eq!(last.line_at(600., 24., offset), MAX_ROWS - 40);
        assert_eq!(last.line_at(600., 24., 600.), MAX_ROWS - 40);
        // A pixel before the end is a whole screen's worth of rows back
        // at most, as fine as a 576-pixel lane can be.
        let near = last.line_at(600., 24., offset - 1.);
        assert!((MAX_ROWS - 40 - near) <= MAX_ROWS / 576 + 1, "{near}");
    }

    #[test]
    fn scrolling_to_a_line_clamps_and_skips_hidden_lines() {
        let mut s = state();
        s.scroll_to(Axis::Cols, 3);
        assert_eq!(s.origin(), at("D1"));
        s.scroll_to(Axis::Rows, MAX_ROWS + 5);
        assert!(s.origin().row < MAX_ROWS, "no further than the last screen");
        s.scroll_to(Axis::Rows, 0);
        s.book.set_line_hidden(s.sheet, Axis::Rows, 2, true);
        s.scroll_to(Axis::Rows, 2);
        assert_eq!(s.origin().row, 3, "a hidden row is not an origin");
    }
}
