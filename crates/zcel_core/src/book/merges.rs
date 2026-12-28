//! Merged cells: blocks of cells that show and behave as one. The block's
//! top-left cell, its anchor, holds the value and gives the look; the other
//! cells are left empty, so formulas reading them see blanks, as in other
//! spreadsheets.

use std::collections::HashMap;
use std::fmt;

use super::sort::SortError;
use super::{Book, Grid, area};
use crate::{CellInput, CellRange, CellRef, LineEdit, SheetId};

/// Merges larger than this are refused (and skipped when loading): a few
/// whole columns, enough for any heading.
pub const MAX_MERGE_CELLS: u64 = 1 << 22;

/// Why cells could not be merged, or why an edit would break a merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeError {
    /// A merge needs at least two cells.
    SingleCell,
    /// The range covers part of a merged cell.
    PartOfMerge,
    /// The range is more cells than a merge may cover.
    TooLarge,
    /// The cells an edit reads or writes are merged in different sizes.
    DifferentSizes,
    NoSuchSheet,
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SingleCell => "Select more than one cell to merge",
            Self::PartOfMerge => "Can't change part of a merged cell",
            Self::TooLarge => "Can't merge that many cells",
            Self::DifferentSizes => "To do this, all the merged cells need to be the same size",
            Self::NoSuchSheet => "That sheet no longer exists",
        })
    }
}

impl std::error::Error for MergeError {}

/// Whether two ranges share a cell.
pub(crate) fn intersects(a: &CellRange, b: &CellRange) -> bool {
    a.start.row <= b.end.row
        && b.start.row <= a.end.row
        && a.start.col <= b.end.col
        && b.start.col <= a.end.col
}

/// Whether `inner` lies entirely inside `outer`.
pub(crate) fn encloses(outer: &CellRange, inner: &CellRange) -> bool {
    outer.contains(inner.start) && outer.contains(inner.end)
}

/// The smallest range holding both.
fn bounding(a: &CellRange, b: &CellRange) -> CellRange {
    CellRange::new(
        CellRef::new(a.start.row.min(b.start.row), a.start.col.min(b.start.col)),
        CellRef::new(a.end.row.max(b.end.row), a.end.col.max(b.end.col)),
    )
}

impl Book {
    /// The merged ranges of `sheet`, in no particular order. They never
    /// overlap, and each covers at least two cells.
    pub fn merges(&self, sheet: SheetId) -> &[CellRange] {
        self.grid(sheet).map_or(&[], |g| g.merges.as_slice())
    }

    /// The merged range `at` is part of, if any.
    pub fn merge_at(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        self.grid(sheet)?.merges.first_at(at).copied()
    }

    /// The cell that stands for `at`: the anchor (top-left cell) of the
    /// merge it is part of, else `at` itself.
    pub fn merge_anchor(&self, sheet: SheetId, at: CellRef) -> CellRef {
        self.merge_at(sheet, at).map_or(at, |m| m.start)
    }

    /// Merged ranges that share a cell with `range`.
    pub fn merges_in(&self, sheet: SheetId, range: CellRange) -> impl Iterator<Item = CellRange> {
        let merges = self.grid(sheet).map(|g| &g.merges);
        let hits = merges.map(|m| m.hits_in(range)).unwrap_or_default();
        hits.into_iter()
            .filter_map(move |i| merges?.get(i as usize).copied())
    }

    /// `range` grown until no merged range lies partly outside it, as
    /// selections grow to take in whole merged cells.
    pub fn expand_to_merges(&self, sheet: SheetId, range: CellRange) -> CellRange {
        let mut range = range;
        loop {
            let grown = self
                .merges_in(sheet, range)
                .fold(range, |r, m| bounding(&r, &m));
            if grown == range {
                return range;
            }
            range = grown;
        }
    }

    /// Merges `range` into one cell. Merged ranges inside it are merged
    /// into it; one only partly inside it is refused. This only changes
    /// which cells are merged: [`Book::merge_edits`] gives the edits that
    /// leave the merged cells' values as merging should.
    pub fn merge(&mut self, sheet: SheetId, range: CellRange) -> Result<(), MergeError> {
        if range.is_single() {
            return Err(MergeError::SingleCell);
        }
        if area(&range) > MAX_MERGE_CELLS {
            return Err(MergeError::TooLarge);
        }
        let grid = self.grid_mut(sheet).ok_or(MergeError::NoSuchSheet)?;
        if grid
            .merges
            .iter()
            .any(|m| intersects(m, &range) && !encloses(&range, m))
        {
            return Err(MergeError::PartOfMerge);
        }
        grid.merges.retain(|m| !encloses(&range, m));
        grid.merges.push(range);
        self.respill(sheet, range);
        Ok(())
    }

    /// Unmerges every merged range that shares a cell with `range`, and
    /// returns how many there were. The cells keep their values: only the
    /// anchors have any.
    pub fn unmerge(&mut self, sheet: SheetId, range: CellRange) -> usize {
        let Some(grid) = self.grid_mut(sheet) else {
            return 0;
        };
        let (gone, kept) = std::mem::take(&mut grid.merges)
            .into_iter()
            .partition::<Vec<_>, _>(|m| intersects(m, &range));
        grid.merges = kept.into();
        // Arrays that merged cells were blocking may spill now.
        for m in &gone {
            self.respill(sheet, *m);
        }
        gone.len()
    }

    /// Replaces the sheet's merged ranges, as undo puts them back. They must
    /// not overlap; single cells are dropped.
    pub fn set_merges(&mut self, sheet: SheetId, merges: Vec<CellRange>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.merges = merges.into_iter().filter(|m| !m.is_single()).collect();
        }
    }

    /// The edits that merging `range` makes to values, for
    /// [`Book::apply`]: a merged cell keeps only its upper-left value, so
    /// the first value in reading order moves to the anchor and the rest are
    /// cleared. With `across`, each row of `range` is merged on its own and
    /// keeps a value of its own. Also returns how many values are discarded.
    pub fn merge_edits(
        &self,
        sheet: SheetId,
        range: CellRange,
        across: bool,
    ) -> (Vec<(SheetId, CellRef, CellInput)>, usize) {
        let mut edits = Vec::new();
        let mut discarded = 0;
        let inputs = self.inputs_in(sheet, range);
        // Row-major order puts each row's cells together.
        let groups: Vec<&[(CellRef, std::borrow::Cow<'_, str>)]> = if across {
            inputs.chunk_by(|a, b| a.0.row == b.0.row).collect()
        } else {
            vec![inputs.as_slice()]
        };
        for group in groups {
            let Some(((first, input), rest)) = group.split_first() else {
                continue;
            };
            let anchor = if across {
                CellRef::new(first.row, range.start.col)
            } else {
                range.start
            };
            if *first != anchor {
                let input = match self.untyped_input(sheet, *first) {
                    Some(input) => input,
                    None => {
                        let formula = self.is_formula(sheet, *first);
                        let format = self.implied_format(sheet, *first).filter(|_| formula);
                        CellInput::from(input.as_ref()).formatted(format.cloned())
                    }
                };
                edits.push((sheet, *first, "".into()));
                edits.push((sheet, anchor, input));
            }
            edits.extend(rest.iter().map(|(at, _)| (sheet, *at, "".into())));
            discarded += rest.len();
        }
        (edits, discarded)
    }

    /// Checks that the rows of `range` can be sorted with the merged cells
    /// in it. As in Excel, merged cells there have to be the same size: here
    /// that means every row is merged alike, one row tall, so the rows can
    /// move past each other without breaking a merge.
    pub(super) fn check_sort_merges(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> Result<(), SortError> {
        let hits: Vec<CellRange> = self.merges_in(sheet, range).collect();
        if hits.is_empty() {
            return Ok(());
        }
        let refused = Err(SortError::MergedCells);
        if hits.iter().any(|m| m.rows() > 1 || !encloses(&range, m)) {
            return refused;
        }
        let mut rows: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for m in &hits {
            rows.entry(m.start.row)
                .or_default()
                .push((m.start.col, m.end.col));
        }
        if rows.len() as u64 != u64::from(range.rows()) {
            return refused;
        }
        for spans in rows.values_mut() {
            spans.sort_unstable();
        }
        let first = &rows[&range.start.row];
        if rows.values().any(|spans| spans != first) {
            return refused;
        }
        Ok(())
    }
}

/// Moves a sheet's merged ranges for inserted or deleted rows or columns:
/// lines inserted inside a merge widen it, deleting some of its lines
/// shrinks it, and a merge shrunk to one cell (or deleted) is gone.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.merges = std::mem::take(&mut grid.merges)
        .into_iter()
        .filter_map(|m| edit.map_range(m))
        .filter(|m| !m.is_single())
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, CellValue, MAX_ROWS, SortKey};

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn merges(book: &Book) -> Vec<String> {
        let mut out: Vec<String> = book.merges(S).iter().map(ToString::to_string).collect();
        out.sort();
        out
    }

    #[test]
    fn merging_finds_and_expands_merged_cells() {
        let mut book = Book::new();
        book.merge(S, range("B2:C3")).unwrap();
        book.merge(S, range("D3:E3")).unwrap();
        assert_eq!(book.merge_at(S, at("C3")), Some(range("B2:C3")));
        assert_eq!(book.merge_anchor(S, at("C3")), at("B2"));
        assert_eq!(book.merge_anchor(S, at("A1")), at("A1"));
        assert_eq!(book.merge_at(S, at("D2")), None);

        // A range touching a merge grows over it, and over the merges that
        // growing then touches.
        assert_eq!(book.expand_to_merges(S, range("A1:B2")), range("A1:C3"));
        assert_eq!(book.expand_to_merges(S, range("C2")), range("B2:C3"));
        assert_eq!(book.expand_to_merges(S, range("C2:D2")), range("B2:E3"));
        assert_eq!(book.expand_to_merges(S, range("F1:F9")), range("F1:F9"));
        assert_eq!(book.merges_in(S, range("A1:D9")).count(), 2);
    }

    #[test]
    fn merges_never_overlap() {
        let mut book = Book::new();
        assert_eq!(book.merge(S, range("A1")), Err(MergeError::SingleCell));
        book.merge(S, range("B2:C3")).unwrap();
        assert_eq!(book.merge(S, range("C3:D4")), Err(MergeError::PartOfMerge));
        // A merge around others takes their place.
        book.merge(S, range("D1:E1")).unwrap();
        book.merge(S, range("A1:E5")).unwrap();
        assert_eq!(merges(&book), ["A1:E5"]);
        let column = CellRange::new(at("A1"), CellRef::new(MAX_ROWS - 1, 4));
        assert_eq!(book.merge(S, column), Err(MergeError::TooLarge));

        assert_eq!(book.unmerge(S, range("C3")), 1);
        assert!(book.merges(S).is_empty());
        assert_eq!(book.unmerge(S, range("C3")), 0);
        book.set_merges(S, vec![range("A1:A2"), range("B1")]);
        assert_eq!(merges(&book), ["A1:A2"], "single cells are not merges");
    }

    #[test]
    fn merging_keeps_the_upper_left_value() {
        let mut book = Book::new();
        for (cell, input) in [("A1", "a"), ("B1", "b"), ("A2", "=1+1"), ("C5", "c")] {
            book.set_input(S, at(cell), input).unwrap();
        }
        let (edits, discarded) = book.merge_edits(S, range("A1:B2"), false);
        assert_eq!(discarded, 2);
        let previous = book.apply_inputs(&edits);
        assert_eq!(book.inputs_in(S, range("A1:C5")).len(), 2);
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("a"));
        book.apply_inputs(&previous);
        assert_eq!(book.input(S, at("A2")).as_deref(), Some("=1+1"));

        // An empty anchor takes the first value there is.
        book.set_input(S, at("A1"), "").unwrap();
        let (edits, discarded) = book.merge_edits(S, range("A1:B2"), false);
        assert_eq!(discarded, 1);
        book.apply_inputs(&edits);
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("b"));
        assert_eq!(book.input(S, at("B1")), None);
        assert_eq!(book.input(S, at("A2")), None);
        assert_eq!(book.merge_edits(S, range("D1:E9"), false), (Vec::new(), 0));

        // Merging across keeps a value per row.
        for (cell, input) in [("B3", "x"), ("C3", "y"), ("C4", "z")] {
            book.set_input(S, at(cell), input).unwrap();
        }
        let (edits, discarded) = book.merge_edits(S, range("A3:C4"), true);
        assert_eq!(discarded, 1);
        book.apply_inputs(&edits);
        let kept = book.inputs_in(S, range("A3:C4"));
        let kept: Vec<(CellRef, &str)> = kept.iter().map(|(at, i)| (*at, &**i)).collect();
        assert_eq!(kept, [(at("A3"), "x"), (at("A4"), "z")]);
    }

    #[test]
    fn formulas_see_merged_away_cells_as_blank() {
        let mut book = Book::new();
        for (cell, input) in [("A1", "1"), ("B1", "2"), ("C1", "=A1+B1"), ("D1", "=B1")] {
            book.set_input(S, at(cell), input).unwrap();
        }
        let (edits, _) = book.merge_edits(S, range("A1:B1"), false);
        book.apply_inputs(&edits);
        book.merge(S, range("A1:B1")).unwrap();
        assert_eq!(book.get(S, at("C1")), Some(&CellValue::Number(1.)));
        assert_eq!(book.get(S, at("D1")), Some(&CellValue::Number(0.)));
    }

    #[test]
    fn merges_grow_shrink_and_go_with_lines() {
        let mut book = Book::new();
        book.merge(S, range("B2:C4")).unwrap();
        book.merge(S, range("E1:F1")).unwrap();
        let before = merges(&book);

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 2, 2)) // above row 3
            .unwrap();
        assert_eq!(merges(&book), ["B2:C6", "E1:F1"], "grows inside");
        book.undo_lines(undo);
        assert_eq!(merges(&book), before);

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(merges(&book), ["B3:C5", "E2:F2"], "moves below");
        book.undo_lines(undo);

        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 2, 5)) // rows 3 to 7
            .unwrap();
        assert_eq!(merges(&book), ["B2:C2", "E1:F1"], "shrinks");
        book.undo_lines(undo);
        assert_eq!(merges(&book), before);

        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Cols, 5, 1)) // column F
            .unwrap();
        assert_eq!(merges(&book), ["B2:C4"], "one cell is no merge");
        book.undo_lines(undo);
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Cols, 1, 2))
            .unwrap();
        assert_eq!(merges(&book), ["C1:D1"], "deleted with its columns");
        book.undo_lines(undo);
        assert_eq!(merges(&book), before);
    }

    #[test]
    fn sorting_needs_merged_cells_of_one_size() {
        let mut book = Book::new();
        for (row, (name, n)) in [("b", "2"), ("a", "1"), ("c", "3")].iter().enumerate() {
            let row = row as u32;
            book.set_input(S, CellRef::new(row, 0), name).unwrap();
            book.set_input(S, CellRef::new(row, 2), n).unwrap();
        }
        let data = range("A1:C3");
        let keys = [SortKey::ascending(2)];
        // Every row merged alike sorts.
        for row in 0..3 {
            let m = CellRange::new(CellRef::new(row, 0), CellRef::new(row, 1));
            book.merge(S, m).unwrap();
        }
        book.sort(S, data, &keys).unwrap();
        assert_eq!(book.input(S, at("A1")).as_deref(), Some("a"));
        assert_eq!(book.merges(S).len(), 3);

        // A row merged differently, or not at all, does not.
        book.unmerge(S, range("A2"));
        assert_eq!(
            book.sort(S, data, &[SortKey::descending(2)]).unwrap_err(),
            SortError::MergedCells
        );
        book.merge(S, range("A2:A3")).unwrap_err();
        book.unmerge(S, data);
        book.merge(S, range("C2:C3")).unwrap();
        assert_eq!(
            book.sort(S, data, &keys).unwrap_err(),
            SortError::MergedCells,
            "taller than a row"
        );
        assert_eq!(
            book.sort(S, range("A1:C2"), &keys).unwrap_err(),
            SortError::MergedCells,
            "partly outside"
        );
        book.sort(S, range("A1:B3"), &[SortKey::ascending(0)])
            .unwrap();
    }

    /// Random merges, unmerges and line edits, with every lookup checked
    /// against a look through the whole list.
    #[test]
    fn indexed_merges_match_a_scan() {
        use crate::LineEdit;
        use crate::book::spatial::tests::Rng;
        let mut rng = Rng::new(5);
        let mut book = Book::new();
        let mut undo = Vec::new();
        for step in 0..2_000 {
            match rng.below(100) {
                0..55 => {
                    let start = rng.probe(book.merges(S));
                    let end = CellRef::new(
                        (start.row + rng.below(300)).min(MAX_ROWS - 1),
                        (start.col + rng.below(4)).min(crate::MAX_COLS - 1),
                    );
                    _ = book.merge(S, CellRange::new(start, end));
                }
                55..70 => {
                    let at = rng.probe(book.merges(S));
                    book.unmerge(S, CellRange::single(at));
                }
                70..80 => {
                    let axis = if rng.chance(50) {
                        Axis::Rows
                    } else {
                        Axis::Cols
                    };
                    let at = rng.probe(book.merges(S));
                    let start = if axis == Axis::Rows { at.row } else { at.col };
                    let edit = if rng.chance(50) {
                        LineEdit::insert(axis, start, 1 + rng.below(3))
                    } else {
                        LineEdit::delete(axis, start.min(axis.size() - 3), 1 + rng.below(3))
                    };
                    if let Ok(lines) = book.edit_lines(S, edit) {
                        undo.push(lines);
                    }
                }
                80..88 => {
                    if let Some(lines) = undo.pop() {
                        book.undo_lines(lines);
                    }
                }
                _ => {
                    let mut kept = book.merges(S).to_vec();
                    kept.truncate(rng.below(kept.len() as u32 + 1) as usize);
                    book.set_merges(S, kept);
                    undo.clear();
                }
            }
            let all = book.merges(S).to_vec();
            for _ in 0..30 {
                let at = rng.probe(&all);
                let scanned = all.iter().find(|m| m.contains(at)).copied();
                assert_eq!(book.merge_at(S, at), scanned, "step {step}, at {at}");
                let other = rng.probe(&all);
                let r = CellRange::new(at, other);
                let scanned: Vec<CellRange> =
                    all.iter().filter(|m| intersects(m, &r)).copied().collect();
                assert_eq!(book.merges_in(S, r).collect::<Vec<_>>(), scanned, "in {r}");
                let mut grown = r;
                loop {
                    let next = all
                        .iter()
                        .filter(|m| intersects(m, &grown))
                        .fold(grown, |g, m| bounding(&g, m));
                    if next == grown {
                        break;
                    }
                    grown = next;
                }
                assert_eq!(book.expand_to_merges(S, r), grown);
            }
        }
    }
}
