//! Page Break Preview on screen: where the lines of the pages and their
//! numbers lie in the cell area, and what letting a dragged line go
//! does. What the pages are, and what a drag does to the page setup, is
//! `zcel_core::print`'s (`preview.rs`); this turns its rows and columns
//! into the pixels of this window, frozen panes and scrolling included.
//!
//! As in Excel 365: the print area has a solid line round it, a break
//! someone put in is a solid line across it and one the paper makes a
//! dashed line; the page's number stands in the middle of its cells.

use zcel_core::print::{BreakPreview, Edge, break_preview, move_area_edge, move_break};
use zcel_core::{Axis, CellRef, MAX_COLS, MAX_ROWS};

use super::GridState;

/// What of the preview a drag has hold of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakGrip {
    /// The page break before line `at` of `axis` in print area `area`.
    Break { axis: Axis, area: usize, at: u32 },
    /// A side of print area `area`.
    Edge { area: usize, edge: Edge },
}

impl BreakGrip {
    /// The axis whose lines it lies between and is dragged along: rows
    /// for a line drawn across.
    pub fn axis(self) -> Axis {
        match self {
            Self::Break { axis, .. } => axis,
            Self::Edge { edge, .. } => edge.axis(),
        }
    }
}

/// A stretch of a line of the preview, in pixels of the cell area: at
/// `at` down it and from `from` to `to` across when its grip's axis is
/// rows, and the other way round for columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakSegment {
    pub grip: BreakGrip,
    pub at: f32,
    pub from: f32,
    pub to: f32,
    /// Solid, as the print area's sides and manual breaks are.
    pub solid: bool,
}

/// A page's number and where its cells lie: the middle and the size, in
/// pixels of the cell area. The middle can be off screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageLabel {
    pub number: usize,
    pub center: (f32, f32),
    pub size: (f32, f32),
}

impl GridState {
    /// What Page Break Preview shows of the sheet on screen.
    pub fn break_preview(&self) -> BreakPreview {
        break_preview(&self.book, self.sheet, &self.print_setup())
    }

    fn axis_view(&self, axis: Axis) -> (u32, u32, f32, f32) {
        let frozen = self.frozen();
        match axis {
            Axis::Rows => (
                frozen.rows,
                self.origin.row,
                self.frozen_height(),
                self.viewport_height(),
            ),
            Axis::Cols => (
                frozen.cols,
                self.origin.col,
                self.frozen_width(),
                self.viewport_width(),
            ),
        }
    }

    fn axis_span(&self, axis: Axis, from: u32, to: u32) -> f32 {
        match axis {
            Axis::Rows => self.row_span(from, to),
            Axis::Cols => self.col_span(from, to),
        }
    }

    /// Where the edge before `line` of `axis` lies in the cell area, when
    /// it is on screen: among the frozen lines, or among the scrolling
    /// ones from the first of them shown.
    fn edge_px(&self, axis: Axis, line: u32) -> Option<f32> {
        let (frozen, origin, frozen_px, view) = self.axis_view(axis);
        let first = origin.max(frozen);
        let at = if line < frozen {
            self.axis_span(axis, 0, line)
        } else if line >= first {
            frozen_px + self.axis_span(axis, first, line)
        } else if line == frozen && frozen > 0 {
            // Under the frozen lines, the ones after it scrolled away.
            frozen_px
        } else {
            return None;
        };
        (at <= view).then_some(at)
    }

    /// The stretches of the cell area that lines `lo..=hi` of `axis`
    /// take: one among the frozen lines and one among the scrolling.
    fn shown_parts(&self, axis: Axis, lo: u32, hi: u32) -> Vec<(f32, f32)> {
        let (frozen, origin, frozen_px, view) = self.axis_view(axis);
        let mut parts = Vec::new();
        if lo < frozen {
            let from = self.axis_span(axis, 0, lo);
            let to = self.axis_span(axis, 0, (hi + 1).min(frozen));
            parts.push((from, to.min(view)));
        }
        let first = origin.max(frozen);
        if hi >= first {
            let from = frozen_px + self.axis_span(axis, first, lo.max(first));
            let to = frozen_px + self.axis_span(axis, first, hi + 1);
            parts.push((from, to.min(view)));
        }
        parts.retain(|(from, to)| to > from);
        parts
    }

    /// The lines of `preview` on screen: the sides of each print area,
    /// then the breaks, a manual one after an automatic one it crosses.
    pub fn break_segments(&self, preview: &BreakPreview) -> Vec<BreakSegment> {
        let mut out = Vec::new();
        let mut push = |grip: BreakGrip, line: u32, span: (u32, u32), solid: bool| {
            let axis = grip.axis();
            let Some(at) = self.edge_px(axis, line) else {
                return;
            };
            for (from, to) in self.shown_parts(axis.other(), span.0, span.1) {
                // As drawn: a line down stands where its column's edge
                // is, and one across runs from left to right, whichever
                // way the sheet does.
                let (at, from, to) = match axis {
                    Axis::Cols => (self.sheet_x(at), from, to),
                    Axis::Rows if self.right_to_left() => {
                        (at, self.sheet_x(to), self.sheet_x(from))
                    }
                    Axis::Rows => (at, from, to),
                };
                out.push(BreakSegment {
                    grip,
                    at,
                    from,
                    to,
                    solid,
                });
            }
        };
        // Where a line is takes adding up the lines before it, so those
        // past the view are not asked: a long sheet has thousands.
        let last = |lines: Vec<u32>| lines.last().map_or(0, |l| l + 1);
        let end = (
            last(self.rows_on_screen(self.viewport_height())),
            last(self.cols_on_screen(self.viewport_width())),
        );
        let near = |axis: Axis, at: u32| {
            let (frozen, origin, ..) = self.axis_view(axis);
            let end = match axis {
                Axis::Rows => end.0,
                Axis::Cols => end.1,
            };
            at <= frozen || (origin..=end).contains(&at)
        };
        for manual in [false, true] {
            let breaks = preview.breaks.iter().filter(|b| b.manual == manual);
            for b in breaks.filter(|b| near(b.axis, b.at)) {
                let grip = BreakGrip::Break {
                    axis: b.axis,
                    area: b.area,
                    at: b.at,
                };
                push(grip, b.at, b.span, manual);
            }
        }
        for (area, range) in preview.areas.iter().enumerate() {
            let rows = (range.start.row, range.end.row);
            let cols = (range.start.col, range.end.col);
            for (edge, line, span) in [
                (Edge::Top, rows.0, cols),
                (Edge::Bottom, rows.1 + 1, cols),
                (Edge::Left, cols.0, rows),
                (Edge::Right, cols.1 + 1, rows),
            ] {
                push(BreakGrip::Edge { area, edge }, line, span, true);
            }
        }
        out
    }

    /// Where lines `lo..=hi` of `axis`, a page's, lie in the cell area:
    /// all of them, on screen or not, when no line of the axis is
    /// frozen; with frozen lines, what of them is not scrolled under
    /// those, the frozen ones first. `None` when all are scrolled under.
    fn page_extent(&self, axis: Axis, lo: u32, hi: u32) -> Option<(f32, f32)> {
        let (frozen, origin, frozen_px, _) = self.axis_view(axis);
        if frozen == 0 {
            let from = self.axis_span(axis, origin, lo);
            return Some((from, from + self.axis_span(axis, lo, hi + 1)));
        }
        let first = origin.max(frozen);
        let kept = (lo < frozen).then(|| {
            let to = self.axis_span(axis, 0, (hi + 1).min(frozen));
            (self.axis_span(axis, 0, lo), to)
        });
        let scrolling = (hi >= first).then(|| {
            let from = frozen_px + self.axis_span(axis, first, lo.max(first));
            (from, frozen_px + self.axis_span(axis, first, hi + 1))
        });
        match (kept, scrolling) {
            (Some((from, _)), Some((_, to))) => Some((from, to)),
            (part, None) | (None, part) => part,
        }
    }

    /// The numbers of the pages of `preview` that have cells among the
    /// rows `rows` and columns `cols` on screen, each with the middle of
    /// its cells: of those not scrolled under frozen rows and columns,
    /// when there are such. The number keeps the size the whole page
    /// gives it.
    pub fn page_labels(
        &self,
        preview: &BreakPreview,
        rows: &[u32],
        cols: &[u32],
    ) -> Vec<PageLabel> {
        preview
            .pages_among(rows, cols)
            .into_iter()
            .filter_map(|p| {
                let r = p.range;
                let size = (
                    self.col_span(r.start.col, r.end.col + 1),
                    self.row_span(r.start.row, r.end.row + 1),
                );
                let across = self.page_extent(Axis::Cols, r.start.col, r.end.col)?;
                let down = self.page_extent(Axis::Rows, r.start.row, r.end.row)?;
                Some(PageLabel {
                    number: p.number,
                    center: (
                        self.sheet_x((across.0 + across.1) / 2.),
                        (down.0 + down.1) / 2.,
                    ),
                    size,
                })
            })
            .collect()
    }

    /// The line a drag of `grip` would let it go before, with the
    /// pointer over `cell` at `pointer` in the cell area: the nearer
    /// edge of the cell.
    pub fn break_target(&self, grip: BreakGrip, cell: CellRef, pointer: (f32, f32)) -> u32 {
        let axis = grip.axis();
        let line = axis.of(cell);
        let (from, size, at) = match axis {
            Axis::Rows => (
                self.row_offset(line),
                self.shown_row_height(line),
                pointer.1,
            ),
            Axis::Cols => (
                self.col_offset(line),
                self.shown_col_width(line),
                self.sheet_x(pointer.0),
            ),
        };
        if at > from + size / 2. {
            line + 1
        } else {
            line
        }
    }

    /// Follows the pointer with the line a drag of `grip` has hold of:
    /// the line it would be let go before, as `break_target` has it,
    /// with the sheet scrolled so that the lines on both sides of that
    /// edge are in view. A line dragged to the edge of the window so
    /// scrolls the sheet on, a line at each move of the pointer.
    pub fn drag_break(&mut self, grip: BreakGrip, cell: CellRef, pointer: (f32, f32)) -> u32 {
        let to = self.break_target(grip, cell, pointer);
        let axis = grip.axis();
        let last = match axis {
            Axis::Rows => MAX_ROWS - 1,
            Axis::Cols => MAX_COLS - 1,
        };
        for line in [to.saturating_sub(1), to.min(last)] {
            match axis {
                Axis::Rows => self.reveal(Some(line), None),
                Axis::Cols => self.reveal(None, Some(line)),
            }
        }
        to
    }

    /// Where the line a drag of a grip along `axis` would leave before
    /// `line` is drawn, when on screen.
    pub fn break_guide(&self, axis: Axis, line: u32) -> Option<f32> {
        let at = self.edge_px(axis, line)?;
        Some(match axis {
            Axis::Rows => at,
            Axis::Cols => self.sheet_x(at),
        })
    }

    /// Lets `grip` go before line `to`: the break moves, or the side of
    /// the print area does. Like every change to how a sheet prints it
    /// is no step to undo, as in Excel.
    pub fn drop_break(&mut self, grip: BreakGrip, to: u32) {
        let setup = match grip {
            BreakGrip::Break { axis, area, at } => move_break(
                &self.book,
                self.sheet,
                &self.print_setup(),
                axis,
                area,
                at,
                to,
            ),
            BreakGrip::Edge { area, edge } => {
                move_area_edge(&self.book, self.sheet, &self.print_setup(), area, edge, to)
            }
        };
        self.set_print_setup(setup);
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRange, Frozen};

    use super::*;

    /// A sheet of 120 rows and 20 columns in a view 640 by 400 pixels,
    /// with a manual break before row 30.
    fn state() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for r in 0..120 {
            for c in 0..20 {
                book.set_input(sheet, CellRef::new(r, c), "1").unwrap();
            }
        }
        let mut s = GridState::new(book);
        s.set_viewport(400., 640.);
        s.select(CellRef::new(29, 0), false);
        s.insert_page_break();
        s.select(CellRef::new(0, 0), false);
        s
    }

    fn segment(s: &GridState, grip: BreakGrip) -> Vec<BreakSegment> {
        let all = s.break_segments(&s.break_preview());
        all.into_iter().filter(|b| b.grip == grip).collect()
    }

    #[test]
    fn the_lines_lie_on_the_edges_of_their_cells() {
        let mut s = state();
        let (w, h) = (s.default_col_width(), s.default_row_height());
        let manual = BreakGrip::Break {
            axis: Axis::Rows,
            area: 0,
            at: 29,
        };
        // Row 30 is below the view.
        assert!(segment(&s, manual).is_empty());
        let top = BreakGrip::Edge {
            area: 0,
            edge: Edge::Top,
        };
        let seg = segment(&s, top);
        assert_eq!(seg.len(), 1);
        assert_eq!((seg[0].at, seg[0].from, seg[0].to), (0., 0., 640.));
        assert!(seg[0].solid);
        // The first automatic break of the columns, dashed, down the view.
        let preview = s.break_preview();
        let col = preview
            .breaks
            .iter()
            .find(|b| b.axis == Axis::Cols)
            .unwrap();
        let grip = BreakGrip::Break {
            axis: Axis::Cols,
            area: 0,
            at: col.at,
        };
        let seg = segment(&s, grip);
        assert_eq!(seg.len(), 1);
        assert_eq!(seg[0].at, col.at as f32 * w);
        assert_eq!((seg[0].from, seg[0].to, seg[0].solid), (0., 400., false));
        // Scrolled, the manual break comes into view and the top goes.
        s.scroll_to(Axis::Rows, 25);
        let seg = segment(&s, manual);
        assert_eq!((seg[0].at, seg[0].solid), (4. * h, true));
        assert!(segment(&s, top).is_empty());
        // Frozen rows keep the top edge, and a line down the view has a
        // part beside them and one beside the rows that scroll.
        s.scroll_to(Axis::Rows, 0);
        s.book.set_frozen(s.sheet(), Frozen::new(2, 0));
        s.scroll_to(Axis::Rows, 25);
        assert_eq!(segment(&s, top).len(), 1);
        let seg = segment(&s, grip);
        assert_eq!(seg.len(), 2);
        assert_eq!((seg[0].from, seg[0].to), (0., 2. * h));
        assert_eq!((seg[1].from, seg[1].to), (2. * h, 400.));
        assert_eq!(segment(&s, manual)[0].at, 2. * h + 4. * h);
    }

    #[test]
    fn a_page_number_stands_in_the_middle_of_its_page() {
        let s = state();
        let (w, h) = (s.default_col_width(), s.default_row_height());
        let preview = s.break_preview();
        let rows = s.rows_on_screen(400.);
        let cols = s.cols_on_screen(640.);
        let labels = s.page_labels(&preview, &rows, &cols);
        let first = labels[0];
        let across = preview.pages_among(&[0], &[0])[0].range.end.col + 1;
        assert_eq!(first.number, 1);
        assert_eq!(first.size, (across as f32 * w, 29. * h));
        assert_eq!(first.center, (across as f32 * w / 2., 14.5 * h));
        // Only the pages with cells on screen: the first of each band of
        // columns in view.
        assert!(labels.iter().all(|l| l.center.1 == 14.5 * h));
        assert!(labels.len() < preview.page_count());
    }

    #[test]
    fn with_frozen_rows_a_page_number_stands_in_what_shows_of_its_page() {
        let mut s = state();
        let h = s.default_row_height();
        let label = |s: &GridState, number: usize| {
            let preview = s.break_preview();
            // The frozen rows, then those that scroll, as the window
            // draws them.
            let mut rows: Vec<u32> = (0..s.frozen().rows).collect();
            rows.extend(s.rows_on_screen(400.));
            let cols = s.cols_on_screen(640.);
            let labels = s.page_labels(&preview, &rows, &cols);
            labels.into_iter().find(|l| l.number == number)
        };
        // Scrolled with nothing frozen, the number goes with the middle
        // of its page, off the top of the view.
        s.scroll_to(Axis::Rows, 20);
        assert_eq!(label(&s, 1).unwrap().center.1, (14.5 - 20.) * h);
        // With two rows frozen the first page is those two and rows 21
        // to 29 under them: the number is in the middle of the eleven,
        // as large as the whole page makes it.
        s.scroll_to(Axis::Rows, 0);
        s.book.set_frozen(s.sheet(), Frozen::new(2, 0));
        assert_eq!(label(&s, 1).unwrap().center.1, 14.5 * h);
        s.scroll_to(Axis::Rows, 20);
        let first = label(&s, 1).unwrap();
        assert_eq!(first.center.1, 5.5 * h);
        assert_eq!(first.size.1, 29. * h);
        // The second page starts under the frozen rows, and what of it is
        // scrolled under them does not count.
        let second = s.break_preview().pages_among(&[29], &[0])[0].range;
        assert_eq!(second.start.row, 29);
        s.scroll_to(Axis::Rows, 40);
        let shown = (second.end.row + 1 - 40) as f32;
        assert_eq!(label(&s, 2).unwrap().center.1, (2. + shown / 2.) * h);
        // The first page now shows only its frozen rows.
        assert_eq!(label(&s, 1).unwrap().center.1, h);
    }

    #[test]
    fn a_line_dragged_to_the_edge_of_the_view_scrolls_the_sheet() {
        let mut s = state();
        let (w, h) = (s.default_col_width(), s.default_row_height());
        let manual = BreakGrip::Break {
            axis: Axis::Rows,
            area: 0,
            at: 29,
        };
        // In the middle of the view nothing scrolls.
        let cell = CellRef::new(5, 1);
        assert_eq!(s.drag_break(manual, cell, (10., 5. * h + 2.)), 5);
        assert_eq!(s.origin(), CellRef::new(0, 0));
        // Over the last row that shows, in its lower half: the row after
        // it comes into view, and only the rows scroll.
        let rows = s.rows_on_screen(400.);
        let last = *rows.last().unwrap();
        let cell = CellRef::new(last, 1);
        let pointer = (w + 2., s.row_bottom(last).min(400.) - 1.);
        assert_eq!(s.drag_break(manual, cell, pointer), last + 1);
        let origin = s.origin();
        assert!(origin.row > 0 && origin.col == 0, "{origin:?}");
        assert!(s.row_bottom(last + 1) <= 400.);
        // Back at the top, in the upper half of the first row shown: the
        // row before it comes back, one for each move of the pointer.
        let cell = CellRef::new(origin.row, 1);
        assert_eq!(s.drag_break(manual, cell, (w + 2., 1.)), origin.row);
        assert_eq!(s.origin().row, origin.row - 1);
        // A line down the sheet scrolls the columns the same way.
        let right = BreakGrip::Edge {
            area: 0,
            edge: Edge::Right,
        };
        let cols = s.cols_on_screen(640.);
        let last = *cols.last().unwrap();
        let cell = CellRef::new(origin.row, last);
        let rows = s.origin().row;
        s.drag_break(right, cell, (s.col_right(last).min(640.) - 1., 2.));
        assert!(s.origin().col > 0);
        assert_eq!(s.origin().row, rows);
    }

    #[test]
    fn a_dragged_break_is_let_go_at_the_nearer_edge() {
        let mut s = state();
        let h = s.default_row_height();
        s.scroll_to(Axis::Rows, 20);
        let manual = BreakGrip::Break {
            axis: Axis::Rows,
            area: 0,
            at: 29,
        };
        let cell = CellRef::new(24, 3);
        // The pointer in the upper half of row 25, then in its lower.
        assert_eq!(s.break_target(manual, cell, (10., 4. * h + 2.)), 24);
        assert_eq!(s.break_target(manual, cell, (10., 5. * h - 2.)), 25);
        assert_eq!(s.break_guide(Axis::Rows, 25), Some(5. * h));
        assert_eq!(s.break_guide(Axis::Rows, 3), None, "scrolled off");
        let revision = s.revision();
        s.drop_break(manual, 25);
        assert_eq!(s.page_setup().row_breaks, [25].into());
        assert!(s.revision() > revision);
        // The right side of what prints, dragged in to column E, makes a
        // print area.
        let right = BreakGrip::Edge {
            area: 0,
            edge: Edge::Right,
        };
        s.drop_break(right, 5);
        let area = CellRange::new(CellRef::new(0, 0), CellRef::new(119, 4));
        assert_eq!(s.page_setup().print_area, vec![area]);
    }
}
