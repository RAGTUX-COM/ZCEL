//! What Excel's Advanced Filter (Data > Sort & Filter > Advanced) leaves
//! on a sheet filtered in place: the list it filtered, which Excel keeps
//! as the sheet's hidden name `_xlnm._FilterDatabase`, and whether rows
//! of the list are hidden by it (`filterMode`), which is what lets Excel
//! clear the filter.
//!
//! zcel does not run advanced filters. It keeps this state, moves the
//! list with inserted and deleted rows and columns, and can clear the
//! filter as Excel's Clear does. A sheet with an AutoFilter has none: the
//! AutoFilter's range is the filter database then.

use std::collections::BTreeSet;

use super::{Book, Grid};
use crate::lines::LineEdit;
use crate::{CellRange, SheetId};

/// A sheet's advanced filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancedFilter {
    /// The list that was filtered, headings included.
    pub range: CellRange,
    /// Rows of the list are hidden by the filter.
    pub active: bool,
}

/// What undoes [`Book::clear_advanced_filter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedFilterUndo {
    sheet: SheetId,
    filter: Option<AdvancedFilter>,
    hidden_rows: BTreeSet<u32>,
}

impl Book {
    /// The advanced filter kept on `sheet`, unless an AutoFilter has
    /// taken its place.
    pub fn advanced_filter(&self, sheet: SheetId) -> Option<AdvancedFilter> {
        let grid = self.grid(sheet)?;
        grid.advanced_filter.filter(|_| grid.filter.is_none())
    }

    /// Replaces the advanced filter kept on `sheet`, returning the one it
    /// had: for loading a file.
    pub fn set_advanced_filter(
        &mut self,
        sheet: SheetId,
        filter: Option<AdvancedFilter>,
    ) -> Option<AdvancedFilter> {
        let grid = self.grid_mut(sheet)?;
        std::mem::replace(&mut grid.advanced_filter, filter)
    }

    /// Clears an active advanced filter as Excel's Clear does: the rows
    /// of its list show again, and the list stays remembered. `None`
    /// when the sheet has no active advanced filter.
    pub fn clear_advanced_filter(&mut self, sheet: SheetId) -> Option<AdvancedFilterUndo> {
        let filter = self.advanced_filter(sheet).filter(|f| f.active)?;
        let grid = self.grid_mut(sheet)?;
        let undo = AdvancedFilterUndo {
            sheet,
            filter: grid.advanced_filter,
            hidden_rows: grid.hidden_rows.clone(),
        };
        for row in filter.range.start.row..=filter.range.end.row {
            grid.hidden_rows.remove(&row);
        }
        grid.advanced_filter = Some(AdvancedFilter {
            active: false,
            ..filter
        });
        self.hidden_rows_changed();
        Some(undo)
    }

    /// Puts back what [`Book::clear_advanced_filter`] cleared, returning
    /// what clears it again.
    pub fn undo_advanced_filter(&mut self, undo: AdvancedFilterUndo) -> Option<AdvancedFilterUndo> {
        let grid = self.grid_mut(undo.sheet)?;
        let redo = AdvancedFilterUndo {
            sheet: undo.sheet,
            filter: std::mem::replace(&mut grid.advanced_filter, undo.filter),
            hidden_rows: std::mem::replace(&mut grid.hidden_rows, undo.hidden_rows),
        };
        self.hidden_rows_changed();
        Some(redo)
    }
}

/// Moves the filtered list with inserted and deleted lines; a list all of
/// whose lines are deleted is forgotten.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    if let Some(filter) = &mut grid.advanced_filter {
        match edit.map_range(filter.range) {
            Some(range) => filter.range = range,
            None => grid.advanced_filter = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, CellRef};

    const S: SheetId = SheetId(0);

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    fn filtered() -> Book {
        let mut book = Book::new();
        book.set_advanced_filter(
            S,
            Some(AdvancedFilter {
                range: range("A1", "B6"),
                active: true,
            }),
        );
        book.set_row_hidden(S, 2, true);
        book.set_row_hidden(S, 4, true);
        // Hidden by hand, outside the list.
        book.set_row_hidden(S, 9, true);
        book
    }

    #[test]
    fn clearing_shows_the_lists_rows_and_remembers_the_list() {
        let mut book = filtered();
        let hidden = |book: &Book| book.hidden_rows(S).collect::<Vec<_>>();
        let undo = book.clear_advanced_filter(S).unwrap();
        assert_eq!(hidden(&book), [9]);
        assert_eq!(
            book.advanced_filter(S),
            Some(AdvancedFilter {
                range: range("A1", "B6"),
                active: false
            })
        );
        assert_eq!(book.clear_advanced_filter(S), None, "nothing to clear");
        let redo = book.undo_advanced_filter(undo).unwrap();
        assert_eq!(hidden(&book), [2, 4, 9]);
        assert!(book.advanced_filter(S).unwrap().active);
        book.undo_advanced_filter(redo);
        assert_eq!(hidden(&book), [9]);
    }

    #[test]
    fn the_list_follows_lines_and_gives_way_to_an_autofilter() {
        let mut book = filtered();
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 1, 1))
            .unwrap();
        assert_eq!(book.advanced_filter(S).unwrap().range, range("A3", "C8"));
        let gone = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 2, 6))
            .unwrap();
        assert_eq!(book.advanced_filter(S), None);
        book.undo_lines(gone);
        assert_eq!(book.advanced_filter(S).unwrap().range, range("A3", "C8"));
        let _ = undo;
        book.add_auto_filter(S, CellRange::new(CellRef::new(11, 0), CellRef::new(14, 1)));
        assert_eq!(book.advanced_filter(S), None);
    }
}
