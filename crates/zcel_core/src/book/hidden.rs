//! Rows and columns that take no space on screen: hidden by someone, by
//! the file, or (rows) by a filter. A hidden line keeps its cells, its
//! size and its place in formulas; it is only not drawn.

use std::ops::Range;

use super::{Book, Grid, LineSet};
use crate::lines::LinesMap;
use crate::{Axis, LineEdit, SheetId};

impl Grid {
    fn hidden(&self, axis: Axis) -> &LineSet {
        match axis {
            Axis::Rows => &self.hidden_rows,
            Axis::Cols => &self.hidden_cols,
        }
    }

    fn hidden_mut(&mut self, axis: Axis) -> &mut LineSet {
        match axis {
            Axis::Rows => &mut self.hidden_rows,
            Axis::Cols => &mut self.hidden_cols,
        }
    }
}

impl Book {
    // ---- Either axis -----------------------------------------------------

    pub fn is_line_hidden(&self, sheet: SheetId, axis: Axis, line: u32) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.hidden(axis).contains(&line))
    }

    /// Hides or shows a row or column, as files record them; filters hide
    /// rows too.
    pub fn set_line_hidden(&mut self, sheet: SheetId, axis: Axis, line: u32, hidden: bool) {
        self.set_lines_hidden(sheet, axis, std::iter::once(line), hidden);
    }

    /// Hides or shows several lines at once. Hiding rows changes what
    /// SUBTOTAL and AGGREGATE add up, so a change recalculates them.
    pub fn set_lines_hidden(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        lines: impl IntoIterator<Item = u32>,
        hidden: bool,
    ) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let set = grid.hidden_mut(axis);
        let mut changed = false;
        for line in lines {
            changed |= if hidden {
                set.insert(line)
            } else {
                set.remove(&line)
            };
        }
        if changed && axis == Axis::Rows {
            self.hidden_rows_changed();
        }
    }

    /// Recomputes the formulas that depend on which rows are hidden.
    pub(super) fn hidden_rows_changed(&mut self) {
        self.recalculate(&[]);
    }

    /// Every hidden row or column, in order.
    pub fn hidden_lines(&self, sheet: SheetId, axis: Axis) -> impl Iterator<Item = u32> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.hidden(axis).iter())
    }

    /// The runs of neighbouring rows or columns that are hidden, in order,
    /// each its first and last.
    pub fn hidden_runs(
        &self,
        sheet: SheetId,
        axis: Axis,
    ) -> impl DoubleEndedIterator<Item = (u32, u32)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.hidden(axis).runs())
    }

    /// Hides the rows or columns from `first` to `last`, for loading.
    pub fn hide_run(&mut self, sheet: SheetId, axis: Axis, first: u32, last: u32) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let last = last.min(axis.size() - 1);
        if first <= last && !grid.hidden(axis).contains_all(first..=last) {
            grid.hidden_mut(axis).insert_run(first, last);
            if axis == Axis::Rows {
                self.hidden_rows_changed();
            }
        }
    }

    /// The first of the lines hidden to the end of the sheet, one past
    /// the sheet's last when that one is shown, and the last hidden line
    /// before them.
    pub fn hidden_to_end(&self, sheet: SheetId, axis: Axis) -> (u32, Option<u32>) {
        let size = axis.size();
        let Some(hidden) = self.grid(sheet).map(|g| g.hidden(axis)) else {
            return (size, None);
        };
        let first = hidden.run_at(size - 1).map_or(size, |(first, _)| first);
        (first, hidden.range(..first).next_back())
    }

    /// How many of `lines` are hidden.
    pub fn hidden_lines_in(&self, sheet: SheetId, axis: Axis, lines: Range<u32>) -> u32 {
        self.grid(sheet).map_or(0, |g| {
            // At most a sheet's worth of lines, which fits in a u32.
            g.hidden(axis).count_in(lines) as u32
        })
    }

    /// The line `count` visible lines on (or back, for a negative count)
    /// from `line`, stopping at the last visible line in that direction.
    /// From a hidden line, a count of zero finds the next visible line on,
    /// or else the one before.
    pub fn step_visible(&self, sheet: SheetId, axis: Axis, line: u32, count: i64) -> u32 {
        match self.grid(sheet) {
            Some(grid) => step_visible(grid.hidden(axis), axis.size(), line, count),
            None => line,
        }
    }

    // ---- Rows ------------------------------------------------------------

    pub fn is_row_hidden(&self, sheet: SheetId, row: u32) -> bool {
        self.is_line_hidden(sheet, Axis::Rows, row)
    }

    pub fn set_row_hidden(&mut self, sheet: SheetId, row: u32, hidden: bool) {
        self.set_line_hidden(sheet, Axis::Rows, row, hidden);
    }

    /// Every hidden row, in order.
    pub fn hidden_rows(&self, sheet: SheetId) -> impl Iterator<Item = u32> + '_ {
        self.hidden_lines(sheet, Axis::Rows)
    }

    /// How many rows of `rows` are hidden.
    pub fn hidden_rows_in(&self, sheet: SheetId, rows: Range<u32>) -> u32 {
        self.hidden_lines_in(sheet, Axis::Rows, rows)
    }

    /// [`Book::step_visible`] over rows.
    pub fn step_visible_rows(&self, sheet: SheetId, row: u32, count: i64) -> u32 {
        self.step_visible(sheet, Axis::Rows, row, count)
    }

    // ---- Columns ---------------------------------------------------------

    pub fn is_col_hidden(&self, sheet: SheetId, col: u32) -> bool {
        self.is_line_hidden(sheet, Axis::Cols, col)
    }

    pub fn set_col_hidden(&mut self, sheet: SheetId, col: u32, hidden: bool) {
        self.set_line_hidden(sheet, Axis::Cols, col, hidden);
    }

    /// Every hidden column, in order.
    pub fn hidden_cols(&self, sheet: SheetId) -> impl Iterator<Item = u32> + '_ {
        self.hidden_lines(sheet, Axis::Cols)
    }

    /// How many columns of `cols` are hidden.
    pub fn hidden_cols_in(&self, sheet: SheetId, cols: Range<u32>) -> u32 {
        self.hidden_lines_in(sheet, Axis::Cols, cols)
    }

    /// [`Book::step_visible`] over columns.
    pub fn step_visible_cols(&self, sheet: SheetId, col: u32, count: i64) -> u32 {
        self.step_visible(sheet, Axis::Cols, col, count)
    }
}

/// `line` moved `count` visible lines on a sheet `size` lines long whose
/// `hidden` lines are skipped (see [`Book::step_visible`]).
fn step_visible(hidden: &LineSet, size: u32, line: u32, count: i64) -> u32 {
    let is_hidden = |l: u32| hidden.contains(&l);
    let next = |l: u32, on: bool| -> Option<u32> {
        if on {
            let l = l + 1;
            Some(hidden.run_at(l).map_or(l, |(_, last)| last + 1)).filter(|l| *l < size)
        } else {
            let l = l.checked_sub(1)?;
            hidden
                .run_at(l)
                .map_or(Some(l), |(first, _)| first.checked_sub(1))
        }
    };
    let mut at = line;
    if is_hidden(at) {
        match next(at, true).or_else(|| next(at, false)) {
            Some(l) => at = l,
            None => return line,
        }
    }
    // Neither a long hidden run nor a count of millions is walked line by
    // line.
    let on = count > 0;
    let mut left = count.unsigned_abs();
    while left > 0 {
        let plain = if on {
            let end = hidden.range(at + 1..).next();
            u64::from(end.unwrap_or(size) - at - 1)
        } else {
            let start = hidden.range(..at).next_back();
            u64::from(at - start.map_or(0, |s| s + 1))
        };
        if plain > 0 {
            // `plain` is a distance within the sheet, so it fits in a u32.
            let step = plain.min(left) as u32;
            at = if on { at + step } else { at - step };
            left -= u64::from(step);
            continue;
        }
        match next(at, on) {
            Some(l) => {
                at = l;
                left -= 1;
            }
            None => break,
        }
    }
    at
}

/// Moves the hidden lines along the edited axis for lines inserted or
/// deleted; deleted lines take their hidden state with them.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    let set = grid.hidden_mut(edit.axis);
    *set = shifted(set, edit);
}

/// `lines` after `edit`. When all the lines from somewhere on to the end
/// of the sheet are in the set, more of them than are deleted, they still
/// are: a sheet whose rows are hidden by default does not get a last row
/// that shows.
pub(super) fn shifted(lines: &LineSet, edit: &LineEdit) -> LineSet {
    let end = edit.axis.size() - 1;
    let mut out = LineSet::new();
    for (first, last) in lines.runs() {
        if edit.insert {
            // Lines inserted inside a run part it.
            if first < edit.start {
                out.insert_run(first, last.min(edit.start - 1));
            }
            let from = first.max(edit.start).saturating_add(edit.count);
            if last >= edit.start && from <= end {
                out.insert_run(from, last.saturating_add(edit.count).min(end));
            }
            continue;
        }
        // The lines before those deleted, and those after them.
        if first < edit.start {
            out.insert_run(first, last.min(edit.start - 1));
        }
        let after = edit.start.saturating_add(edit.count);
        if last >= after {
            let to = if last == end && last - first >= edit.count {
                end
            } else {
                last - edit.count
            };
            out.insert_run(first.max(after) - edit.count, to);
        }
    }
    out
}

/// [`shifted`] for edits made in one pass, all of them insertions or all
/// deletions, in the order [`LinesMap`] has them.
pub(super) fn shifted_runs(
    lines: &LineSet,
    edits: &[LineEdit],
    moves: &impl LinesMap,
) -> LineSet {
    let axis = moves.axis();
    let end = axis.size() - 1;
    let mut out = LineSet::new();
    if edits.iter().any(|e| e.insert) {
        // Where the lines inserted end up, which part the runs.
        for (first, last) in lines.runs() {
            if let Some((first, last)) = moves.line(first).map(|f| (f, moves.line(last))) {
                out.insert_run(first, last.unwrap_or(end));
            }
        }
        for edit in edits {
            out.remove_all(edit.start..edit.start + edit.count);
        }
        return out;
    }
    for (first, last) in lines.runs() {
        if last < end {
            if let Some((from, to)) = moves.span(first, last) {
                out.insert_run(from, to);
            }
            continue;
        }
        // The one that goes on to the end of the sheet mostly still does.
        let mut tail = LineSet::new();
        tail.insert_run(first, last);
        for edit in edits {
            tail = shifted(&tail, edit);
        }
        for (from, to) in tail.runs() {
            out.insert_run(from, to);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Runs move as their lines do one by one.
    #[test]
    fn runs_move_as_their_lines_do() {
        let lines: LineSet = [1, 2, 3, 7, 8, 9, 10, 15].into();
        for start in 0..18 {
            for count in 1..6 {
                for edit in [
                    LineEdit::insert(Axis::Rows, start, count),
                    LineEdit::delete(Axis::Rows, start, count),
                ] {
                    let moved: LineSet = lines.iter().filter_map(|l| edit.map_line(l)).collect();
                    assert_eq!(shifted(&lines, &edit), moved, "{edit:?}");
                }
            }
        }
    }

    #[test]
    fn rows_hidden_to_the_end_of_the_sheet_stay_so() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.hide_run(s, Axis::Rows, 10, u32::MAX);
        let runs = |book: &Book| book.hidden_runs(s, Axis::Rows).collect::<Vec<_>>();
        let end = crate::MAX_ROWS - 1;
        assert_eq!(runs(&book), [(10, end)]);
        let undo = book
            .edit_lines(s, LineEdit::delete(Axis::Rows, 2, 3))
            .unwrap();
        assert_eq!(runs(&book), [(7, end)]);
        book.undo_lines(undo);
        assert_eq!(runs(&book), [(10, end)]);
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 2, 3))
            .unwrap();
        assert_eq!(runs(&book), [(13, end)]);
        assert_eq!(book.step_visible_rows(s, 12, 1), 12);
        assert_eq!(book.step_visible_rows(s, end, 0), 12);
        assert_eq!(book.step_visible_rows(s, 0, i64::MAX), 12);
        assert_eq!(book.hidden_rows_in(s, 0..end), end - 13);
    }

    use super::*;
    use crate::{MAX_COLS, MAX_ROWS};

    const S: SheetId = SheetId(0);

    #[test]
    fn stepping_skips_hidden_rows() {
        let mut book = Book::new();
        for row in [1, 2, 3, 7] {
            book.set_row_hidden(S, row, true);
        }
        assert_eq!(book.step_visible_rows(S, 0, 1), 4);
        assert_eq!(book.step_visible_rows(S, 4, -1), 0);
        assert_eq!(book.step_visible_rows(S, 4, 3), 8);
        assert_eq!(book.step_visible_rows(S, 8, -4), 0);
        assert_eq!(book.step_visible_rows(S, 0, -1), 0, "stops at the top");
        assert_eq!(book.step_visible_rows(S, 2, 0), 4, "off a hidden row");
        assert_eq!(
            book.step_visible_rows(S, 0, i64::from(MAX_ROWS)),
            MAX_ROWS - 1
        );
        assert_eq!(book.step_visible_rows(S, 10, 100), 110);
        assert_eq!(book.hidden_rows_in(S, 0..7), 3);
        book.set_row_hidden(S, MAX_ROWS - 1, true);
        assert_eq!(book.step_visible_rows(S, MAX_ROWS - 1, 0), MAX_ROWS - 2);
    }

    #[test]
    fn lines_hidden_to_the_end_are_told_from_those_before() {
        let mut book = Book::new();
        let end = |book: &Book| book.hidden_to_end(S, Axis::Rows);
        assert_eq!(end(&book), (MAX_ROWS, None));
        book.set_lines_hidden(S, Axis::Rows, 3..5, true);
        assert_eq!(end(&book), (MAX_ROWS, Some(4)));
        book.set_lines_hidden(S, Axis::Rows, 10..MAX_ROWS, true);
        assert_eq!(end(&book), (10, Some(4)));
        book.set_lines_hidden(S, Axis::Rows, 0..MAX_ROWS, true);
        assert_eq!(end(&book), (0, None));
    }

    #[test]
    fn hidden_columns_are_kept_apart_from_hidden_rows() {
        let mut book = Book::new();
        book.set_col_hidden(S, 1, true);
        book.set_col_hidden(S, 2, true);
        book.set_row_hidden(S, 1, true);
        assert!(book.is_col_hidden(S, 1));
        assert!(!book.is_col_hidden(S, 3));
        assert!(!book.is_row_hidden(S, 2));
        assert_eq!(book.hidden_cols(S).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(book.hidden_rows(S).collect::<Vec<_>>(), [1]);
        assert_eq!(book.hidden_cols_in(S, 0..MAX_COLS), 2);
        assert_eq!(book.step_visible_cols(S, 0, 1), 3, "B and C are skipped");
        assert_eq!(book.step_visible_cols(S, 3, -1), 0);
        assert_eq!(book.step_visible_cols(S, 1, 0), 3, "off a hidden column");
        assert_eq!(
            book.step_visible_cols(S, 0, i64::from(MAX_COLS)),
            MAX_COLS - 1
        );
        book.set_col_hidden(S, 1, false);
        assert_eq!(book.hidden_cols(S).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn hidden_columns_follow_inserted_and_deleted_columns() {
        let mut book = Book::new();
        book.set_col_hidden(S, 3, true); // D
        book.set_row_hidden(S, 3, true);
        let hidden = |book: &Book| book.hidden_cols(S).collect::<Vec<_>>();
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 1, 2))
            .unwrap();
        assert_eq!(hidden(&book), [5], "D moved to F");
        assert_eq!(book.hidden_rows(S).collect::<Vec<_>>(), [3]);
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Cols, 5, 1))
            .unwrap();
        assert_eq!(hidden(&book), Vec::<u32>::new(), "deleted with its column");
        book.undo_lines(undo);
        assert_eq!(hidden(&book), [5]);
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(hidden(&book), [4]);
    }
}
