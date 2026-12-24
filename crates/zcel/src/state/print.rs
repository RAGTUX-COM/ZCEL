//! How the sheet shown prints: its page setup, its print area from the
//! selection, and manual page breaks at the active cell. As in Excel,
//! none of these is an undoable step; each changes the document.

use zcel_core::print::PageSetup;
use zcel_core::{CellRange, MAX_COLS, MAX_ROWS};

use super::GridState;

impl GridState {
    /// How the sheet shown prints.
    pub fn page_setup(&self) -> &PageSetup {
        self.book.page_setup(self.sheet)
    }

    /// Changes how the sheet shown prints. What is changed goes to every
    /// sheet grouped with it, as in Excel, and the rest of theirs stays.
    pub fn set_page_setup(&mut self, setup: PageSetup) {
        if !self.commit() || &setup == self.page_setup() || self.refuse_final() {
            return;
        }
        for sheet in self.group_others() {
            let mut theirs = self.book.page_setup(sheet).clone();
            theirs.take_changes(self.page_setup(), &setup);
            self.book.set_page_setup(sheet, theirs);
        }
        self.book.set_page_setup(self.sheet, setup);
        self.revision += 1;
    }

    fn edit_page_setup(&mut self, f: impl FnOnce(&mut PageSetup)) {
        let mut setup = self.page_setup().clone();
        f(&mut setup);
        self.set_page_setup(setup);
    }

    /// Print Area > Set Print Area: the selection is all that prints.
    pub fn set_print_area(&mut self) {
        // Each area selected prints on pages of its own, as in Excel.
        let areas = self.areas();
        self.edit_page_setup(|s| s.print_area = areas);
    }

    /// Print Area > Add to Print Area: the selection prints too, on pages
    /// of its own.
    pub fn add_to_print_area(&mut self) {
        let areas = self.areas();
        self.edit_page_setup(|s| {
            for range in areas {
                if !s.print_area.contains(&range) {
                    s.print_area.push(range);
                }
            }
        });
    }

    pub fn clear_print_area(&mut self) {
        self.edit_page_setup(|s| s.print_area.clear());
    }

    /// Insert Page Break, as Excel does it: a page starts above the
    /// active cell's row and left of its column; with whole rows (or a
    /// cell in the first column) selected, only above the row, and with
    /// whole columns (or a cell in the first row) only left of the column.
    pub fn insert_page_break(&mut self) {
        let (at, range) = (self.active(), self.selection());
        let (rows, cols) = breaks_at(at, range);
        self.edit_page_setup(|s| {
            if let Some(row) = rows {
                s.row_breaks.insert(row);
            }
            if let Some(col) = cols {
                s.col_breaks.insert(col);
            }
        });
    }

    /// Remove Page Break: the breaks along the active cell's top and left
    /// edges go.
    pub fn remove_page_break(&mut self) {
        let at = self.active();
        self.edit_page_setup(|s| {
            s.row_breaks.remove(&at.row);
            s.col_breaks.remove(&at.col);
        });
    }

    /// Reset All Page Breaks: only the automatic ones are left.
    pub fn reset_page_breaks(&mut self) {
        self.edit_page_setup(|s| {
            s.row_breaks.clear();
            s.col_breaks.clear();
        });
    }
}

/// Where Insert Page Break puts breaks for the active cell `at` in the
/// selection `range`: before a row, before a column, or both.
fn breaks_at(at: zcel_core::CellRef, range: CellRange) -> (Option<u32>, Option<u32>) {
    let whole_rows = range.start.col == 0 && range.end.col == MAX_COLS - 1;
    let whole_cols = range.start.row == 0 && range.end.row == MAX_ROWS - 1;
    let row = (at.row > 0 && !whole_cols).then_some(at.row);
    let col = (at.col > 0 && !whole_rows).then_some(at.col);
    (row, col)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef, Direction};

    fn state() -> GridState {
        GridState::new(Book::new())
    }

    #[test]
    fn page_setup_changes_the_document() {
        let mut s = state();
        let before = s.revision();
        let mut setup = s.page_setup().clone();
        setup.scale = 80;
        s.set_page_setup(setup.clone());
        assert_eq!(s.page_setup().scale, 80);
        assert!(s.revision() > before);
        let now = s.revision();
        s.set_page_setup(setup);
        assert_eq!(s.revision(), now, "the same setup is no change");
    }

    #[test]
    fn the_selection_sets_and_adds_to_the_print_area() {
        let mut s = state();
        s.arrow(Direction::Right, true);
        s.arrow(Direction::Down, true);
        s.set_print_area();
        let a1b2 = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 1));
        assert_eq!(s.page_setup().print_area, vec![a1b2]);
        s.arrow(Direction::Down, false);
        s.arrow(Direction::Down, false);
        s.add_to_print_area();
        assert_eq!(s.page_setup().print_area.len(), 2);
        s.clear_print_area();
        assert!(s.page_setup().print_area.is_empty());
    }

    #[test]
    fn page_breaks_go_above_and_left_of_the_active_cell() {
        let mut s = state();
        for _ in 0..3 {
            s.arrow(Direction::Down, false);
        }
        s.arrow(Direction::Right, false);
        s.insert_page_break();
        assert_eq!(s.page_setup().row_breaks, [3].into());
        assert_eq!(s.page_setup().col_breaks, [1].into());
        s.remove_page_break();
        assert!(s.page_setup().row_breaks.is_empty());
        assert!(s.page_setup().col_breaks.is_empty());
        // In the first column, only the row's break.
        s.arrow(Direction::Left, false);
        s.insert_page_break();
        assert_eq!(s.page_setup().row_breaks, [3].into());
        assert!(s.page_setup().col_breaks.is_empty());
        s.reset_page_breaks();
        assert!(s.page_setup().row_breaks.is_empty());
    }

    #[test]
    fn whole_lines_break_on_one_axis() {
        let rows = CellRange::rows_span(4, 5);
        assert_eq!(breaks_at(CellRef::new(4, 3), rows), (Some(4), None));
        let cols = CellRange::columns(2, 2);
        assert_eq!(breaks_at(CellRef::new(0, 2), cols), (None, Some(2)));
    }
}
