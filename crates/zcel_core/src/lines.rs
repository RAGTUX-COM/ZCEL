//! Inserting and deleting whole rows or columns, and where that moves
//! cells, ranges and references.

use std::fmt;

use crate::{CellRange, CellRef, MAX_COLS, MAX_ROWS};

/// Rows or columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    Rows,
    Cols,
}

impl Axis {
    /// How many rows or columns a sheet has.
    pub const fn size(self) -> u32 {
        match self {
            Self::Rows => MAX_ROWS,
            Self::Cols => MAX_COLS,
        }
    }

    /// The other axis: columns for rows.
    pub const fn other(self) -> Self {
        match self {
            Self::Rows => Self::Cols,
            Self::Cols => Self::Rows,
        }
    }

    /// The row or column of `at`.
    pub const fn of(self, at: CellRef) -> u32 {
        match self {
            Self::Rows => at.row,
            Self::Cols => at.col,
        }
    }

    /// `at` moved to row or column `line`.
    pub const fn with(self, at: CellRef, line: u32) -> CellRef {
        match self {
            Self::Rows => CellRef::new(line, at.col),
            Self::Cols => CellRef::new(at.row, line),
        }
    }
}

/// Inserting `count` blank rows or columns before `start`, or deleting
/// `count` of them from `start` on. Lines are zero-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEdit {
    pub axis: Axis,
    pub start: u32,
    pub count: u32,
    pub insert: bool,
}

impl LineEdit {
    pub const fn insert(axis: Axis, start: u32, count: u32) -> Self {
        Self {
            axis,
            start,
            count,
            insert: true,
        }
    }

    pub const fn delete(axis: Axis, start: u32, count: u32) -> Self {
        Self {
            axis,
            start,
            count,
            insert: false,
        }
    }

    /// The edit that undoes this one's movement of lines.
    pub(crate) const fn inverse(self) -> Self {
        Self {
            insert: !self.insert,
            ..self
        }
    }

    /// Whether the lines named exist on a sheet.
    pub fn is_valid(&self) -> bool {
        self.count > 0
            && u64::from(self.start) + u64::from(self.count) <= u64::from(self.axis.size())
    }

    /// Where line `line` ends up, or `None` if it is deleted or pushed off
    /// the end of the sheet.
    pub fn map_line(&self, line: u32) -> Option<u32> {
        let (start, n) = (self.start, self.count);
        if line < start {
            Some(line)
        } else if self.insert {
            Some(line + n).filter(|l| *l < self.axis.size())
        } else if line - start < n {
            None
        } else {
            Some(line - n)
        }
    }

    /// Where the span of lines `lo..=hi` ends up, or `None` if all of it is
    /// deleted or pushed off. Inserting inside a span grows it and deleting
    /// part of it shrinks it. A span that reaches the sheet's last line keeps
    /// reaching it, and one covering every line keeps covering them, so
    /// whole columns (or rows) stay whole.
    pub fn map_span(&self, lo: u32, hi: u32) -> Option<(u32, u32)> {
        let (start, n, last) = (self.start, self.count, self.axis.size() - 1);
        if self.insert {
            if (lo, hi) == (0, last) {
                return Some((0, last));
            }
            let lo = if lo < start { lo } else { lo + n };
            let hi = if hi < start { hi } else { (hi + n).min(last) };
            return (lo <= last).then_some((lo, hi));
        }
        let end = start + n; // first line after the deleted ones
        if hi < start {
            return Some((lo, hi));
        }
        if lo >= start && hi < end {
            return None;
        }
        let lo = if lo < start {
            lo
        } else if lo < end {
            start
        } else {
            lo - n
        };
        // When `hi` was deleted, `lo` is before `start`, so `start - 1` exists.
        let hi = if hi == last {
            last
        } else if hi >= end {
            hi - n
        } else {
            start - 1
        };
        Some((lo, hi))
    }

    /// Where a cell ends up, or `None` if it is deleted or pushed off.
    pub fn map_cell(&self, at: CellRef) -> Option<CellRef> {
        self.cell(at)
    }

    /// Where a range ends up (see [`LineEdit::map_span`]).
    pub fn map_range(&self, range: CellRange) -> Option<CellRange> {
        self.range(range)
    }
}

/// Where the lines of a sheet end up: after one [`LineEdit`], or after
/// several made in one pass ([`LineRuns`]).
pub(crate) trait LinesMap {
    fn axis(&self) -> Axis;

    /// The first line that moves or goes, where it was.
    fn first(&self) -> u32;

    /// See [`LineEdit::map_line`].
    fn line(&self, line: u32) -> Option<u32>;

    /// See [`LineEdit::map_span`].
    fn span(&self, lo: u32, hi: u32) -> Option<(u32, u32)>;

    fn cell(&self, at: CellRef) -> Option<CellRef> {
        let line = self.line(self.axis().of(at))?;
        Some(self.axis().with(at, line))
    }

    fn range(&self, range: CellRange) -> Option<CellRange> {
        let axis = self.axis();
        let (lo, hi) = self.span(axis.of(range.start), axis.of(range.end))?;
        Some(CellRange {
            start: axis.with(range.start, lo),
            end: axis.with(range.end, hi),
        })
    }
}

impl LinesMap for LineEdit {
    fn axis(&self) -> Axis {
        self.axis
    }

    fn first(&self) -> u32 {
        self.start
    }

    fn line(&self, line: u32) -> Option<u32> {
        self.map_line(line)
    }

    fn span(&self, lo: u32, hi: u32) -> Option<(u32, u32)> {
        self.map_span(lo, hi)
    }
}

/// Several insertions, or several deletions, of lines of one axis as one
/// movement: what they do one after another.
#[derive(Debug, Clone)]
pub(crate) struct LineRuns {
    axis: Axis,
    insert: bool,
    runs: Vec<Run>,
}

/// One edit of a [`LineRuns`].
#[derive(Debug, Clone, Copy)]
struct Run {
    /// Its first line, where that was before any of the edits.
    start: u32,
    /// The lines the runs before it insert or delete, and with its own.
    before: u32,
    total: u32,
}

impl LineRuns {
    /// The movement `edits` make in turn: insertions from the first line
    /// down, or deletions from the last line up. `None` for edits in
    /// another order, or of more than one kind.
    pub fn new(edits: &[LineEdit]) -> Option<Self> {
        let one = *edits.first()?;
        let alike = |e: &LineEdit| e.axis == one.axis && e.insert == one.insert && e.is_valid();
        if !edits.iter().all(alike) {
            return None;
        }
        let in_order = edits.windows(2).all(|w| match one.insert {
            true => w[0].start + w[0].count <= w[1].start,
            false => w[1].start + w[1].count <= w[0].start,
        });
        if !in_order {
            return None;
        }
        let mut runs: Vec<Run> = Vec::with_capacity(edits.len());
        let mut push = |e: &LineEdit| {
            let before = runs.last().map_or(0, |r| r.total);
            runs.push(Run {
                start: if one.insert {
                    e.start - before
                } else {
                    e.start
                },
                before,
                total: before + e.count,
            });
        };
        match one.insert {
            true => edits.iter().for_each(&mut push),
            false => edits.iter().rev().for_each(&mut push),
        }
        Some(Self {
            axis: one.axis,
            insert: one.insert,
            runs,
        })
    }

    /// The last run that starts at `line` or before it.
    fn run(&self, line: u32) -> Option<Run> {
        let i = self.runs.partition_point(|r| r.start <= line);
        Some(self.runs[i.checked_sub(1)?])
    }
}

impl Run {
    /// Whether a deletion takes `line`, which is not before it.
    fn takes(self, line: u32) -> bool {
        line - self.start < self.total - self.before
    }
}

impl LinesMap for LineRuns {
    fn axis(&self) -> Axis {
        self.axis
    }

    fn first(&self) -> u32 {
        self.runs[0].start
    }

    fn line(&self, line: u32) -> Option<u32> {
        match self.run(line) {
            None => Some(line),
            Some(run) if self.insert => Some(line + run.total).filter(|l| *l < self.axis.size()),
            Some(run) if run.takes(line) => None,
            Some(run) => Some(line - run.total),
        }
    }

    fn span(&self, lo: u32, hi: u32) -> Option<(u32, u32)> {
        let last = self.axis.size() - 1;
        let (from, to) = (self.run(lo), self.run(hi));
        if self.insert {
            if (lo, hi) == (0, last) {
                return Some((0, last));
            }
            let lo = lo + from.map_or(0, |r| r.total);
            let hi = hi + to.map_or(0, |r| r.total);
            return (lo <= last).then_some((lo, hi.min(last)));
        }
        // An end that goes closes up to the lines left beside it.
        let lo_now = match from {
            Some(run) if run.takes(lo) => run.start - run.before,
            Some(run) => lo - run.total,
            None => lo,
        };
        if hi == last {
            let all = to.is_some_and(|run| run.takes(hi) && run.start <= lo);
            return (!all).then_some((lo_now, last));
        }
        // The line after the span's last.
        let end = match to {
            Some(run) if run.takes(hi) => run.start - run.before,
            Some(run) => hi - run.total + 1,
            None => hi + 1,
        };
        (lo_now < end).then(|| (lo_now, end - 1))
    }
}

/// Why rows or columns could not be inserted or deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinesError {
    /// The rows or columns named are not all on the sheet.
    OutOfRange,
    /// Inserting would push cells that hold something off the sheet's end.
    WouldPushOff(Axis),
    NoSuchSheet,
    /// The lines would go into a data table, or take some of one away.
    DataTable,
}

impl fmt::Display for LinesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange => f.write_str("Those rows or columns are outside the sheet"),
            Self::WouldPushOff(axis) => {
                let lines = match axis {
                    Axis::Rows => "rows",
                    Axis::Cols => "columns",
                };
                write!(
                    f,
                    "Can't insert {lines}: cells at the end of the sheet would be pushed off it"
                )
            }
            Self::NoSuchSheet => f.write_str("That sheet no longer exists"),
            Self::DataTable => f.write_str(crate::DataTableError::PartOfDataTable.message()),
        }
    }
}

impl std::error::Error for LinesError {}

#[cfg(test)]
mod tests {
    use super::*;

    const LAST: u32 = MAX_ROWS - 1;

    #[test]
    fn lines_move_past_inserts_and_deletes() {
        let ins = LineEdit::insert(Axis::Rows, 4, 2);
        assert_eq!(ins.map_line(3), Some(3));
        assert_eq!(ins.map_line(4), Some(6));
        assert_eq!(ins.map_line(LAST - 1), None, "pushed off");
        let del = LineEdit::delete(Axis::Rows, 4, 2);
        assert_eq!(del.map_line(3), Some(3));
        assert_eq!(del.map_line(4), None);
        assert_eq!(del.map_line(5), None);
        assert_eq!(del.map_line(6), Some(4));
    }

    #[test]
    fn spans_grow_shrink_and_vanish() {
        let ins = LineEdit::insert(Axis::Rows, 4, 2);
        assert_eq!(ins.map_span(0, 3), Some((0, 3)), "ends just before");
        assert_eq!(ins.map_span(0, 4), Some((0, 6)), "grows");
        assert_eq!(ins.map_span(4, 9), Some((6, 11)), "moves");
        assert_eq!(ins.map_span(0, LAST), Some((0, LAST)), "stays whole");
        let at_top = LineEdit::insert(Axis::Rows, 0, 2);
        assert_eq!(at_top.map_span(0, LAST), Some((0, LAST)), "stays whole");
        assert_eq!(at_top.map_span(1, LAST), Some((3, LAST)));
        assert_eq!(ins.map_span(LAST, LAST), None);

        let del = LineEdit::delete(Axis::Rows, 4, 2); // rows 5 and 6
        assert_eq!(del.map_span(0, 3), Some((0, 3)));
        assert_eq!(del.map_span(0, 9), Some((0, 7)), "shrinks");
        assert_eq!(del.map_span(0, 4), Some((0, 3)), "loses its end");
        assert_eq!(del.map_span(5, 9), Some((4, 7)), "loses its start");
        assert_eq!(del.map_span(4, 5), None, "all deleted");
        assert_eq!(del.map_span(7, 9), Some((5, 7)), "moves");
        assert_eq!(del.map_span(2, LAST), Some((2, LAST)), "stays whole");
    }

    #[test]
    fn validity() {
        assert!(LineEdit::delete(Axis::Cols, MAX_COLS - 1, 1).is_valid());
        assert!(!LineEdit::delete(Axis::Cols, MAX_COLS - 1, 2).is_valid());
        assert!(!LineEdit::insert(Axis::Rows, 0, 0).is_valid());
    }

    /// Runs of edits, in the order [`LineRuns`] takes them, do to lines
    /// and spans what the edits do one after another.
    #[test]
    fn edits_made_as_one_move_lines_as_they_do_in_turn() {
        let size = Axis::Rows.size();
        let insert = |start, count| LineEdit::insert(Axis::Rows, start, count);
        let delete = |start, count| LineEdit::delete(Axis::Rows, start, count);
        let cases = [
            vec![insert(0, 1)],
            vec![insert(3, 2), insert(5, 1), insert(9, 3)],
            vec![insert(2, 1), insert(4, 1), insert(size - 3, 2)],
            vec![delete(4, 2)],
            vec![delete(0, 1)],
            vec![delete(9, 3), delete(5, 2), delete(3, 2), delete(0, 1)],
            vec![delete(size - 2, 2), delete(6, 1)],
            vec![delete(size - 5, 2), delete(6, 4)],
        ];
        let lines: Vec<u32> = (0..18).chain(size - 8..size).collect();
        for edits in cases {
            let runs = LineRuns::new(&edits).unwrap();
            for &lo in &lines {
                let one = edits.iter().try_fold(lo, |l, e| e.map_line(l));
                assert_eq!(runs.line(lo), one, "{lo} {edits:?}");
                for &hi in lines.iter().filter(|hi| **hi >= lo) {
                    let one = edits
                        .iter()
                        .try_fold((lo, hi), |(lo, hi), e| e.map_span(lo, hi));
                    assert_eq!(runs.span(lo, hi), one, "{lo}..={hi} {edits:?}");
                }
            }
        }
        for edits in [
            vec![],
            vec![insert(5, 1), insert(3, 1)],
            vec![delete(3, 1), delete(5, 1)],
            vec![insert(3, 1), delete(3, 1)],
            vec![insert(3, 1), LineEdit::insert(Axis::Cols, 5, 1)],
        ] {
            assert!(LineRuns::new(&edits).is_none(), "{edits:?}");
        }
    }
}
