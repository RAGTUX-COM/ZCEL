//! Right-to-left sheets: where the sheet's columns lie across the window
//! when its first column is at the right.
//!
//! The layout is not forked. `col_offset` and `col_span` count pixels
//! from the edge of the cell area the sheet starts at, whichever side of
//! the window that is, and so do scrolling, the frozen panes and the
//! pages of Page Layout view. What is drawn or pressed goes through the
//! mapping here ([`GridState::view_x`] and [`GridState::sheet_x`]), which
//! turns such a distance into one from the left of the cell area and
//! back; on a sheet that runs from left to right it changes nothing.
//!
//! As in Excel 365 (measured on a sheet with `DisplayRightToLeft` set):
//! column A, the row headers and the outline bar are at the right and
//! the vertical scroll bar at the left; a cell's gridline, the fill
//! handle, a filter button, the dropdown of a list and a note's mark are
//! on the cell's left where they were on its right, and the mark of an
//! error is on its right; a shape stands as far from the right edge as
//! it stood from the left; text keeps its alignment (a cell aligned left
//! is still drawn at its left edge, and runs over the cells to its
//! right, which are the columns before it).

use super::{Direction, EditKind, GridState};

/// Where something `width` wide lies that starts `x` from the edge its
/// area starts at, the area `extent` wide: its distance from the area's
/// left, mirrored when the area runs from right to left. The same turns
/// a distance from the left back into one from the start.
pub fn mirrored(right_to_left: bool, extent: f32, x: f32, width: f32) -> f32 {
    if right_to_left { extent - x - width } else { x }
}

/// How a key that moves across the sheet moves along its columns: on a
/// sheet that runs from right to left the Left key goes to the next
/// column, which lies to the left. Tab, Enter, Home and End go by the
/// columns' order whatever the direction, and are not turned.
pub fn across(right_to_left: bool, cols: i64) -> i64 {
    if right_to_left { -cols } else { cols }
}

/// Whether `text` reads from right to left: whether the first of its
/// letters that has a direction is Hebrew, Arabic or of another script
/// written that way. Excel aligns such text at the right of a cell with
/// the General alignment, on a sheet of either direction, and other text
/// at the left ("!!!" too, which has no such letter). This looks at the
/// one letter and is no bidirectional algorithm: the order of the glyphs
/// within the cell is the text system's.
pub fn reads_right_to_left(text: &str) -> bool {
    let right = |c: char| {
        matches!(u32::from(c),
            0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC | 0x1_0800..=0x1_0FFF
                | 0x1_E800..=0x1_EFFF)
    };
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| right(c) && !c.is_numeric())
}

impl GridState {
    /// Whether the current sheet runs from right to left.
    pub fn right_to_left(&self) -> bool {
        self.book.right_to_left(self.sheet)
    }

    /// Page Layout > Sheet Right-to-Left: turns the current sheet, and
    /// the sheets grouped with it, the other way.
    pub fn toggle_right_to_left(&mut self) {
        if !self.commit() {
            return;
        }
        let on = !self.right_to_left();
        let mut sheets = self.grouped_sheets();
        if sheets.is_empty() {
            sheets.push(self.sheet);
        }
        for sheet in sheets {
            self.book.set_right_to_left(sheet, on);
        }
        self.revision += 1;
    }

    /// The width of the whole cell area, whatever pane is entered.
    pub fn full_width(&self) -> f32 {
        self.full_view.1
    }

    /// How far from the left of the whole cell area `pane` is drawn:
    /// the panes of a split stand the way the sheet runs, the one with
    /// the first columns at the right on a right-to-left sheet.
    pub fn pane_left(&self, pane: zcel_core::PaneId) -> f32 {
        let b = self.pane_bounds(pane);
        mirrored(self.right_to_left(), self.full_width(), b.left, b.width)
    }

    /// A point `x` pixels from the left of the whole cell area, counted
    /// the way the sheet runs; and the other way round.
    pub fn whole_x(&self, x: f32) -> f32 {
        mirrored(self.right_to_left(), self.full_width(), x, 0.)
    }

    /// The left edge in the cell area of something `width` wide that
    /// starts `x` pixels into it, counted the way the sheet runs.
    pub fn view_x(&self, x: f32, width: f32) -> f32 {
        mirrored(self.right_to_left(), self.viewport_width, x, width)
    }

    /// A point `x` pixels from the left of the cell area, counted the
    /// way the sheet runs; and the other way round.
    pub fn sheet_x(&self, x: f32) -> f32 {
        self.view_x(x, 0.)
    }

    /// A distance across the window as one along the sheet's columns.
    pub fn sheet_dx(&self, dx: f32) -> f32 {
        if self.right_to_left() { -dx } else { dx }
    }

    /// Left edge of `col` in the cell area as drawn.
    pub fn col_left(&self, col: u32) -> f32 {
        self.view_x(self.col_offset(col), self.shown_col_width(col))
    }

    /// The left edge and the width, as drawn, of the columns `from` to
    /// `to`, both included.
    pub fn cols_left(&self, from: u32, to: u32) -> (f32, f32) {
        let width = self.col_span(from, to + 1);
        (self.view_x(self.col_offset(from), width), width)
    }

    /// The edge of `col` its next column lies at, as drawn: its right
    /// edge, or its left one on a sheet that runs from right to left.
    pub fn col_far_edge(&self, col: u32) -> f32 {
        self.sheet_x(self.col_offset(col) + self.shown_col_width(col))
    }

    /// The edge of `col` the column before it lies at, as drawn.
    pub fn col_near_edge(&self, col: u32) -> f32 {
        self.sheet_x(self.col_offset(col))
    }

    /// How many columns a key moves that goes `cols` to the right on
    /// screen.
    pub fn across(&self, cols: i64) -> i64 {
        across(self.right_to_left(), cols)
    }

    /// The way along the sheet of an arrow key that points `dir` on
    /// screen. The caret of an entry edited in place goes through its
    /// text, whatever the sheet's direction.
    pub fn turned(&self, dir: Direction) -> Direction {
        let in_text = self
            .editor
            .as_ref()
            .is_some_and(|e| e.kind == EditKind::Edit);
        match dir {
            Direction::Left if self.right_to_left() && !in_text => Direction::Right,
            Direction::Right if self.right_to_left() && !in_text => Direction::Left,
            dir => dir,
        }
    }

    /// An arrow key: [`GridState::arrow`] the way the key points on
    /// screen. In Excel 365 the Right key on a right-to-left sheet goes
    /// from D5 to C5 and the Left key to E5, while Tab goes to E5 and Home
    /// to column A as on any sheet.
    pub fn key_arrow(&mut self, dir: Direction, extend: bool) {
        self.arrow(self.turned(dir), extend);
    }

    /// Ctrl and an arrow key, the way the key points on screen: End then
    /// Right went from D7 to the entry in C7 in Excel.
    pub fn key_jump(&mut self, dir: Direction, extend: bool) {
        self.jump(self.turned(dir), extend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef, Frozen};

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(600., 1000.);
        s
    }

    #[test]
    fn mirroring_is_its_own_inverse_and_leaves_a_plain_sheet_alone() {
        assert_eq!(mirrored(false, 1000., 96., 96.), 96.);
        assert_eq!(mirrored(true, 1000., 96., 96.), 808.);
        assert_eq!(mirrored(true, 1000., 808., 96.), 96.);
        assert_eq!(mirrored(true, 1000., 250., 0.), 750.);
    }

    #[test]
    fn the_first_column_is_at_the_right_and_the_next_to_its_left() {
        let mut s = state();
        let w = s.col_width(0);
        assert_eq!((s.col_left(0), s.col_left(1)), (0., w));
        s.toggle_right_to_left();
        assert!(s.right_to_left());
        assert_eq!(s.col_left(0), 1000. - w);
        assert_eq!(s.col_left(1), 1000. - 2. * w);
        // A range lies from its last column's left edge.
        assert_eq!(s.cols_left(1, 3), (1000. - 4. * w, 3. * w));
        // The far edge of a column is its left one, where the fill
        // handle and the gridline are.
        assert_eq!(s.col_far_edge(1), 1000. - 2. * w);
        assert_eq!(s.col_near_edge(1), 1000. - w);
        // A press is turned back the same way.
        assert_eq!(s.sheet_x(1000. - 1.5 * w), 1.5 * w);
        assert_eq!(s.sheet_dx(10.), -10.);
    }

    #[test]
    fn scrolling_and_frozen_columns_keep_to_the_side_the_sheet_starts_at() {
        let mut s = state();
        s.toggle_right_to_left();
        let w = s.col_width(0);
        s.book.set_frozen(s.sheet, Frozen { rows: 0, cols: 1 });
        s.scroll_by(0, 3);
        // Column A stays at the right; the first scrolling one is D.
        assert_eq!(s.col_left(0), 1000. - w);
        assert_eq!(s.col_left(4), 1000. - 3. * w);
        assert_eq!(s.origin().col, 3);
    }

    #[test]
    fn the_direction_is_the_sheets_and_changes_the_document() {
        let mut s = state();
        let first = s.sheet();
        let before = s.revision();
        s.toggle_right_to_left();
        assert!(s.revision() > before);
        s.add_sheet();
        assert!(!s.right_to_left(), "a new sheet runs from left to right");
        assert!(s.book.right_to_left(first));
    }

    #[test]
    fn text_is_right_to_left_by_its_first_letter() {
        // As Excel 365 aligned each with the General alignment.
        assert!(reads_right_to_left(
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}"
        ));
        assert!(!reads_right_to_left("abc \u{5e9}\u{5dc}\u{5d5}\u{5dd}"));
        assert!(reads_right_to_left(
            "12 \u{645}\u{631}\u{62d}\u{628}\u{627}"
        ));
        assert!(!reads_right_to_left("text"));
        assert!(!reads_right_to_left("!!!"));
        assert!(!reads_right_to_left("123"));
        assert!(!reads_right_to_left(""));
    }

    #[test]
    fn arrows_go_by_the_screen_and_tab_by_the_columns() {
        assert_eq!(across(false, 1), 1);
        assert_eq!(across(true, 1), -1);
        let mut s = state();
        s.toggle_right_to_left();
        let d5 = CellRef::new(4, 3);
        // As Excel 365 moved from D5 for each key.
        s.select(d5, false);
        s.key_arrow(Direction::Right, false);
        assert_eq!(s.active(), CellRef::new(4, 2));
        s.select(d5, false);
        s.key_arrow(Direction::Left, false);
        assert_eq!(s.active(), CellRef::new(4, 4));
        s.select(d5, false);
        s.tab(true);
        assert_eq!(s.active(), CellRef::new(4, 4));
        // Ctrl and an arrow: from D7 to the entries in C7 and F7.
        s.select(CellRef::new(6, 2), false);
        s.type_text("x");
        s.commit();
        s.select(CellRef::new(6, 5), false);
        s.type_text("y");
        s.commit();
        s.select(CellRef::new(6, 3), false);
        s.key_jump(Direction::Right, false);
        assert_eq!(s.active(), CellRef::new(6, 2));
        s.select(CellRef::new(6, 3), false);
        s.key_jump(Direction::Left, false);
        assert_eq!(s.active(), CellRef::new(6, 5));
        // The caret of an entry edited in place goes through the text.
        s.select(d5, false);
        s.begin_edit();
        s.type_text("ab");
        s.key_arrow(Direction::Left, false);
        s.type_text("c");
        assert_eq!(
            s.editor().map(|e| e.buffer.text().to_owned()),
            Some("acb".to_owned())
        );
    }
}
