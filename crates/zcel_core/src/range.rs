use std::fmt;

use crate::CellRef;

/// A rectangular block of cells, always stored top-left to bottom-right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellRange {
    pub start: CellRef,
    pub end: CellRef,
}

impl CellRange {
    /// The range spanning two corners, given in any order.
    pub fn new(a: CellRef, b: CellRef) -> Self {
        Self {
            start: CellRef::new(a.row.min(b.row), a.col.min(b.col)),
            end: CellRef::new(a.row.max(b.row), a.col.max(b.col)),
        }
    }

    pub fn single(at: CellRef) -> Self {
        Self { start: at, end: at }
    }

    pub fn contains(&self, at: CellRef) -> bool {
        (self.start.row..=self.end.row).contains(&at.row)
            && (self.start.col..=self.end.col).contains(&at.col)
    }

    pub fn contains_row(&self, row: u32) -> bool {
        (self.start.row..=self.end.row).contains(&row)
    }

    pub fn contains_col(&self, col: u32) -> bool {
        (self.start.col..=self.end.col).contains(&col)
    }

    pub fn is_single(&self) -> bool {
        self.start == self.end
    }

    pub fn rows(&self) -> u32 {
        self.end.row - self.start.row + 1
    }

    pub fn cols(&self) -> u32 {
        self.end.col - self.start.col + 1
    }
}

impl fmt::Display for CellRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_single() {
            write!(f, "{}", self.start)
        } else {
            write!(f, "{}:{}", self.start, self.end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_corners() {
        let r = CellRange::new(CellRef::new(4, 1), CellRef::new(2, 3));
        assert_eq!(r.start, CellRef::new(2, 1));
        assert_eq!(r.end, CellRef::new(4, 3));
        assert_eq!((r.rows(), r.cols()), (3, 3));
        assert_eq!(r.to_string(), "B3:D5");
        assert!(r.contains(CellRef::new(3, 2)));
        assert!(!r.contains(CellRef::new(5, 2)));
        assert_eq!(CellRange::single(CellRef::new(0, 0)).to_string(), "A1");
    }
}
