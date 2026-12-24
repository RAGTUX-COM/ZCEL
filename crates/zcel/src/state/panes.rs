//! Frozen panes: rows above and columns left of a split that stay on
//! screen while the rest of the sheet scrolls.
//!
//! The split is stored per sheet in the book, so it is saved with the file,
//! and freezing is one undo step, like resizing a column. Inserting or
//! deleting rows or columns moves it, and undoing that restores it.

use std::fmt;

use zcel_core::{CellRef, Frozen, SheetId};

use super::{GridState, MIN_COL_WIDTH, MIN_ROW_H, SizeStep};

/// Why panes could not be frozen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreezeError;

impl fmt::Display for FreezeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Can't freeze more rows or columns than fit in the window")
    }
}

impl std::error::Error for FreezeError {}

/// The panes frozen before a step and after it. They are a window's own,
/// so a step undone in another window than froze them changes nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrozenStep {
    to: Frozen,
    from: Frozen,
    /// It was reversed where it changed nothing.
    idle: bool,
}

/// `origin` scrolled along with frozen panes that went from `before` to
/// `after`, so that the same cells stay beside them.
pub(super) fn scrolled_with(origin: CellRef, before: Frozen, after: Frozen) -> CellRef {
    CellRef::new(
        (origin.row + after.rows).saturating_sub(before.rows),
        (origin.col + after.cols).saturating_sub(before.cols),
    )
}

impl GridState {
    /// Reverses a freeze of `sheet` and returns the step that reverses
    /// that.
    pub(super) fn revert_frozen(&mut self, sheet: SheetId, step: FrozenStep) -> FrozenStep {
        let ours = !step.idle && self.book.frozen(sheet) == step.from;
        if ours {
            self.book.set_frozen(sheet, step.to);
        }
        FrozenStep {
            to: step.from,
            from: step.to,
            idle: !ours && !step.idle,
        }
    }

    /// The rows and columns of the current sheet that do not scroll.
    pub fn frozen(&self) -> Frozen {
        // Nothing is frozen in Page Layout view, as in Excel.
        if self.in_page_layout() {
            return Frozen::NONE;
        }
        self.book.frozen(self.sheet)
    }

    /// Width of the frozen columns, in pixels.
    pub fn frozen_width(&self) -> f32 {
        self.col_span(0, self.frozen().cols)
    }

    /// The frozen rows that are not hidden, which are the ones that take
    /// space at the top of the view.
    #[cfg(test)]
    pub fn frozen_rows_shown(&self) -> u32 {
        let rows = self.frozen().rows;
        rows - self.book.hidden_rows_in(self.sheet, 0..rows)
    }

    /// Height of the frozen rows, in pixels.
    pub fn frozen_height(&self) -> f32 {
        self.row_span(0, self.frozen().rows)
    }

    /// Height left for the scrolling rows, in pixels.
    pub(super) fn scroll_height(&self) -> f32 {
        (self.viewport_height - self.frozen_height()).max(MIN_ROW_H)
    }

    /// Width left for the scrolling columns, in pixels.
    pub(super) fn scroll_width(&self) -> f32 {
        (self.viewport_width - self.frozen_width()).max(MIN_COL_WIDTH)
    }

    /// The cell shown at the top left: A1 when anything is frozen along
    /// that axis, otherwise the scroll origin.
    pub(super) fn top_left_visible(&self) -> CellRef {
        let frozen = self.frozen();
        CellRef::new(
            if frozen.rows > 0 { 0 } else { self.origin.row },
            if frozen.cols > 0 { 0 } else { self.origin.col },
        )
    }

    /// Scrolls along with a split that inserting or deleting lines moved
    /// from `before`, so the same cells stay beside it.
    pub(super) fn follow_split(&mut self, before: Frozen) {
        let origin = scrolled_with(self.origin, before, self.frozen());
        self.origin = self.clamp_origin(origin);
    }

    /// Freezes the rows above and the columns left of the active cell. At
    /// A1 this unfreezes.
    pub fn freeze_panes(&mut self) -> Result<(), FreezeError> {
        // A split freezes at its bars.
        if let Some(at) = self.split_to_freeze() {
            return self.set_frozen(Frozen::at(at));
        }
        self.set_frozen(Frozen::at(self.active))
    }

    pub fn freeze_top_row(&mut self) -> Result<(), FreezeError> {
        self.set_frozen(Frozen::new(1, 0))
    }

    pub fn freeze_first_column(&mut self) -> Result<(), FreezeError> {
        self.set_frozen(Frozen::new(0, 1))
    }

    pub fn unfreeze_panes(&mut self) {
        // Unfreezing always fits.
        let _ = self.set_frozen(Frozen::NONE);
    }

    /// Freezes the rows and columns before `frozen`'s split, as long as a
    /// row and a column are left on screen to scroll. The scrolling part
    /// starts at the split, as if just scrolled to the top left.
    fn set_frozen(&mut self, frozen: Frozen) -> Result<(), FreezeError> {
        // Page Layout view has no panes, as in Excel.
        if !self.commit() || self.in_page_layout() {
            return Ok(());
        }
        if !frozen.is_none() {
            self.remove_split();
        }
        let width = self.col_span(0, frozen.cols);
        let height = self.row_span(0, frozen.rows);
        if (frozen.rows > 0 && height > self.viewport_height - MIN_ROW_H)
            || (frozen.cols > 0 && width > self.viewport_width - MIN_COL_WIDTH)
        {
            return Err(FreezeError);
        }
        let before = self.frozen();
        if frozen == before {
            return Ok(());
        }
        self.book.set_frozen(self.sheet, frozen);
        self.revision += 1;
        self.origin = self.clamp_origin(frozen.split());
        self.scroll_into_view(self.active);
        self.record_size(SizeStep::Frozen(FrozenStep {
            to: before,
            from: frozen,
            idle: false,
        }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::DEFAULT_ROW_H;
    use super::*;
    use zcel_core::{Axis, Book, Direction, MAX_COLS, MAX_ROWS};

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
    fn freezing_is_one_undo_step() {
        let mut s = state();
        s.select(at("C4"), false);
        s.freeze_panes().unwrap();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
        s.freeze_top_row().unwrap();
        assert_eq!(s.frozen(), Frozen::new(1, 0));
        s.undo();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
        s.undo();
        assert_eq!(s.frozen(), Frozen::NONE);
        s.redo();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
        assert_eq!(s.origin(), at("C4"), "the view is back at the split");
    }

    #[test]
    fn freezing_at_the_active_cell_keeps_the_split_in_view() {
        let mut s = state();
        s.select(at("C4"), false);
        s.freeze_panes().unwrap();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
        assert_eq!(s.origin(), at("C4"), "scrolling starts at the split");
        assert_eq!(s.revision(), 1, "freezing changes the document");
        assert!(s.can_undo(), "as one undo step");
        assert_eq!(s.frozen_width(), 192.);
        assert_eq!(s.visible_cols(), 3, "three of five columns scroll");
        assert_eq!(s.col_offset(1), 96.);
        assert_eq!(s.col_offset(2), 192.);

        // The scrolling part cannot be scrolled over the frozen one.
        s.scroll_by(-5, -5);
        assert_eq!(s.origin(), at("C4"));
        s.scroll_by(10, 4);
        assert_eq!(s.origin(), at("G14"));
        assert_eq!(s.col_offset(6), 192.);
        assert_eq!(s.col_offset(1), 96., "frozen columns stay put");
        assert_eq!(s.col_offset(4), 0., "hidden behind the frozen ones");

        s.freeze_top_row().unwrap();
        assert_eq!((s.frozen(), s.origin()), (Frozen::new(1, 0), at("A2")));
        s.freeze_first_column().unwrap();
        assert_eq!((s.frozen(), s.origin()), (Frozen::new(0, 1), at("B1")));
        s.unfreeze_panes();
        assert_eq!((s.frozen(), s.origin()), (Frozen::NONE, at("A1")));
    }

    #[test]
    fn hidden_rows_take_no_space_in_either_part() {
        let mut s = state();
        s.select(at("A4"), false);
        s.freeze_panes().unwrap(); // rows 1-3 frozen
        let sheet = s.sheet();
        s.book.set_row_hidden(sheet, 1, true); // row 2, frozen
        s.book.set_row_hidden(sheet, 5, true); // row 6, scrolling
        assert_eq!(s.frozen_rows_shown(), 2);
        assert_eq!(s.frozen_height(), 40.);
        assert_eq!(s.visible_rows(), 8, "the hidden frozen row frees a line");
        assert_eq!(s.row_offset(0), 0.);
        assert_eq!(s.row_offset(2), 20., "row 3 sits under row 1");
        assert_eq!(s.row_offset(3), 40., "scrolling starts below");
        assert_eq!(s.row_offset(6), 80., "row 7 is just past row 5");
        assert_eq!(s.row_bottom(5), 80., "a hidden row has no height");

        // Eight visible scrolling rows from row 4 end at row 12 (6 hidden).
        s.select(at("A12"), false);
        assert_eq!(s.origin(), at("A4"));
        s.arrow(Direction::Down, false);
        assert_eq!(s.origin(), at("A5"));
        s.page(false, false);
        assert_eq!(s.origin(), at("A4"), "paging never covers frozen rows");
    }

    #[test]
    fn moving_reveals_cells_beside_the_frozen_rows_and_columns() {
        let mut s = state();
        s.select(at("B2"), false);
        s.freeze_panes().unwrap(); // row 1 and column A; 9 rows x 4 cols scroll
        s.select(at("B10"), false);
        assert_eq!(s.origin(), at("B2"), "row 10 is the last that fits");
        s.arrow(Direction::Down, false);
        assert_eq!(s.origin(), at("B3"));
        s.select(at("F11"), false);
        assert_eq!(s.origin(), at("C3"), "F is the fourth scrolling column");

        // Frozen cells are always visible: moving there does not scroll.
        s.select(at("A1"), false);
        assert_eq!(s.origin(), at("C3"));
        s.select(at("A20"), false);
        assert_eq!(s.origin(), at("C12"), "only the rows scroll");
        s.arrow(Direction::Right, false);
        assert_eq!(s.origin(), at("B12"));

        // A selection can span the split; extending it reveals as usual.
        s.select(at("A1"), false);
        s.select(at("D30"), true);
        assert_eq!(s.selection().to_string(), "A1:D30");
        assert_eq!(s.origin(), at("B22"));

        // Page Down moves by the rows that scroll, not the frozen one.
        s.select(at("B2"), false);
        s.page(true, false);
        assert_eq!((s.active(), s.origin()), (at("B11"), at("B11")));

        // Ctrl+Home goes to the first scrolling cell, back at the top.
        s.go_home();
        assert_eq!((s.active(), s.origin()), (at("B2"), at("B2")));

        // Header clicks put the active cell in the frozen row or column.
        s.scroll_by(5, 2);
        s.select_columns(5, false);
        assert_eq!(s.active(), at("F1"));
        s.select_rows(9, false);
        assert_eq!(s.active(), at("A10"));
    }

    #[test]
    fn the_last_rows_and_columns_stay_reachable() {
        let mut s = state();
        s.select(at("C4"), false);
        s.freeze_panes().unwrap();
        s.scroll_by(i64::from(MAX_ROWS), i64::from(MAX_COLS));
        assert_eq!(s.origin().row, MAX_ROWS - 7, "seven rows scroll");
        assert_eq!(s.origin().col, MAX_COLS - 3, "three columns scroll");
    }

    #[test]
    fn freezing_more_than_fits_is_refused() {
        let mut s = state();
        s.select(at("A11"), false);
        assert_eq!(s.freeze_panes(), Err(FreezeError), "no row left to scroll");
        s.select(at("A10"), false);
        assert_eq!(s.freeze_panes(), Ok(()));
        s.select(at("F1"), false);
        assert_eq!(s.freeze_panes(), Err(FreezeError));
        assert_eq!(s.frozen(), Frozen::new(9, 0), "unchanged");
        s.select(at("E1"), false);
        assert_eq!(s.freeze_panes(), Ok(()));
        assert_eq!(s.visible_cols(), 1);
    }

    #[test]
    fn frozen_panes_follow_line_edits_and_their_undo() {
        let mut s = state();
        s.select(at("C3"), false);
        s.freeze_panes().unwrap();
        s.select(at("A1"), false);
        s.insert_lines(Axis::Rows).unwrap();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
        assert_eq!(s.origin().row, 3, "the view follows the split");
        s.select_columns(0, false);
        s.select_columns(1, true);
        s.delete_lines(Axis::Cols).unwrap();
        assert_eq!(s.frozen(), Frozen::new(3, 0));
        assert_eq!(s.origin(), at("A4"));
        s.undo();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
        assert_eq!(s.origin().col, 2);
        s.undo();
        assert_eq!(s.frozen(), Frozen::new(2, 2));
        s.redo();
        assert_eq!(s.frozen(), Frozen::new(3, 2));
    }

    #[test]
    fn sheets_freeze_separately() {
        let mut s = state();
        let first = s.sheet();
        s.freeze_top_row().unwrap();
        s.add_sheet();
        assert_eq!((s.frozen(), s.origin()), (Frozen::NONE, at("A1")));
        s.scroll_by(30, 0);
        s.switch_sheet(first);
        assert_eq!((s.frozen(), s.origin()), (Frozen::new(1, 0), at("A2")));
    }
}
