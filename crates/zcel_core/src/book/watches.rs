//! The cells of a sheet the Watch Window lists (a file's `cellWatches`):
//! single cells, in the order they were added, kept with the sheet. A
//! watch follows its cell when lines are inserted or deleted and goes
//! with it when its line is deleted.

use super::{Book, Grid};
use crate::{CellRef, LineEdit, SheetId};

impl Book {
    /// The watched cells of `sheet`, in the order they were added.
    pub fn watches(&self, sheet: SheetId) -> &[CellRef] {
        self.grid(sheet).map_or(&[], |g| g.watches.as_slice())
    }

    /// Makes `watches` the watched cells of `sheet`, each kept once, and
    /// gives those it had.
    pub fn set_watches(&mut self, sheet: SheetId, watches: Vec<CellRef>) -> Vec<CellRef> {
        let mut kept: Vec<CellRef> = Vec::with_capacity(watches.len());
        for at in watches {
            if !kept.contains(&at) {
                kept.push(at);
            }
        }
        match self.grid_mut(sheet) {
            Some(grid) => std::mem::replace(&mut grid.watches, kept),
            None => Vec::new(),
        }
    }
}

/// Moves the sheet's watches with inserted and deleted lines.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.watches = std::mem::take(&mut grid.watches)
        .into_iter()
        .filter_map(|at| edit.map_cell(at))
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    #[test]
    fn watches_are_kept_once_and_follow_their_cells() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |c: &str| -> CellRef { c.parse().unwrap() };
        assert!(book.watches(s).is_empty());
        let before = book.set_watches(s, vec![at("B5"), at("A1"), at("B5"), at("C2")]);
        assert!(before.is_empty());
        assert_eq!(book.watches(s), [at("B5"), at("A1"), at("C2")]);
        // A row put in over B5 moves its watch; undone, it is back.
        let undo = book
            .edit_lines(s, LineEdit::insert(Axis::Rows, 3, 2))
            .unwrap();
        assert_eq!(book.watches(s), [at("B7"), at("A1"), at("C2")]);
        book.undo_lines(undo);
        assert_eq!(book.watches(s), [at("B5"), at("A1"), at("C2")]);
        // A watch goes with its row, and comes back with it.
        let undo = book
            .edit_lines(s, LineEdit::delete(Axis::Rows, 1, 1))
            .unwrap();
        assert_eq!(book.watches(s), [at("B4"), at("A1")]);
        book.undo_lines(undo);
        assert_eq!(book.watches(s), [at("B5"), at("A1"), at("C2")]);
        let had = book.set_watches(s, Vec::new());
        assert_eq!(had.len(), 3);
    }
}
