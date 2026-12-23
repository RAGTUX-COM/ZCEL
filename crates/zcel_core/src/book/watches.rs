//! The cells of a sheet the Watch Window lists (a file's `cellWatches`):
//! single cells, in the order they were added, kept with the sheet. A
//! watch follows its cell when lines or cells are inserted or deleted and
//! when it is cut and pasted, and goes with it when it is deleted or
//! pasted over by a cut, as in Excel. A copy of a sheet has none.

use super::{Book, Grid};
use crate::{Axis, CellRange, CellRef, LineEdit, SheetId};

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

    /// Moves the watches of the cells `source` on `from` to the same place
    /// from `to` on `onto`, as a cut and paste does; those of the cells
    /// pasted on go.
    pub fn move_watches(&mut self, from: SheetId, source: CellRange, onto: SheetId, to: CellRef) {
        let landed = |at: CellRef| {
            CellRef::new(
                to.row + (at.row - source.start.row),
                to.col + (at.col - source.start.col),
            )
        };
        let end = landed(source.end);
        let gone = |at: CellRef| {
            (to.row..=end.row).contains(&at.row) && (to.col..=end.col).contains(&at.col)
        };
        if from == onto {
            let watches = self.watches(from).iter().copied();
            let moved = watches
                .filter_map(|at| match source.contains(at) {
                    true => Some(landed(at)),
                    false => (!gone(at)).then_some(at),
                })
                .collect();
            self.set_watches(from, moved);
            return;
        }
        let (moved, left): (Vec<_>, Vec<_>) = self
            .watches(from)
            .iter()
            .partition(|at| source.contains(**at));
        let there = self.watches(onto).iter().copied();
        let there = there
            .filter(|at| !gone(*at))
            .chain(moved.into_iter().map(landed))
            .collect();
        self.set_watches(from, left);
        self.set_watches(onto, there);
    }

    /// Moves the sheet's watches with cells inserted or deleted in some
    /// lanes: `edit` inserts or deletes its lines in the lanes `lanes`
    /// (columns, when `edit` is of rows) alone.
    pub fn shift_watches_in_lanes(&mut self, sheet: SheetId, edit: &LineEdit, lanes: (u32, u32)) {
        let watches = self.watches(sheet).iter().copied();
        let shifted = watches
            .filter_map(|at| {
                let lane = match edit.axis {
                    Axis::Rows => at.col,
                    Axis::Cols => at.row,
                };
                match (lanes.0..=lanes.1).contains(&lane) {
                    true => edit.map_cell(at),
                    false => Some(at),
                }
            })
            .collect();
        self.set_watches(sheet, shifted);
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

    #[test]
    fn a_copy_of_a_sheet_is_not_watched() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_watches(s, vec!["B5".parse().unwrap()]);
        let copy = book.duplicate_sheet(s).unwrap();
        assert!(book.watches(copy).is_empty());
        assert_eq!(book.watches(s).len(), 1);
    }
}
