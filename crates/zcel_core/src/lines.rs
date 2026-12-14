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
        let line = self.map_line(self.axis.of(at))?;
        Some(self.axis.with(at, line))
    }

    /// Where a range ends up (see [`LineEdit::map_span`]).
    pub fn map_range(&self, range: CellRange) -> Option<CellRange> {
        let (lo, hi) = self.map_span(self.axis.of(range.start), self.axis.of(range.end))?;
        Some(CellRange {
            start: self.axis.with(range.start, lo),
            end: self.axis.with(range.end, hi),
        })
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
    /// The lines go through the result cells of a data table without
    /// taking all of them.
    PartOfDataTable,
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
            Self::PartOfDataTable => f.write_str("Can't change part of a data table."),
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
}
