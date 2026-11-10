//! Frozen panes: rows at the top and columns at the left of a sheet that
//! stay in view while the rest of it scrolls; and split panes, a view cut
//! into two or four parts that each scroll on their own.

use crate::{Axis, CellRef, LineEdit, MAX_COLS, MAX_ROWS};

/// How many rows (from the top) and columns (from the left) of a sheet are
/// frozen. Zero of both means nothing is frozen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Frozen {
    pub rows: u32,
    pub cols: u32,
}

impl Frozen {
    pub const NONE: Self = Self { rows: 0, cols: 0 };

    /// Freezes `rows` rows and `cols` columns, leaving at least one of
    /// each on the sheet to scroll.
    pub const fn new(rows: u32, cols: u32) -> Self {
        Self {
            rows: if rows < MAX_ROWS { rows } else { MAX_ROWS - 1 },
            cols: if cols < MAX_COLS { cols } else { MAX_COLS - 1 },
        }
    }

    /// Frozen above and left of `cell`, as freezing panes at it does.
    pub const fn at(cell: CellRef) -> Self {
        Self::new(cell.row, cell.col)
    }

    pub const fn is_none(&self) -> bool {
        self.rows == 0 && self.cols == 0
    }

    /// The first cell that scrolls: just below and right of the split.
    pub const fn split(&self) -> CellRef {
        CellRef::new(self.rows, self.cols)
    }

    /// The split after inserting or deleting lines: lines inserted above
    /// (or left of) it are frozen with the lines around them, and deleted
    /// frozen lines are no longer frozen.
    pub fn after(self, edit: &LineEdit) -> Self {
        let line = match edit.axis {
            Axis::Rows => self.rows,
            Axis::Cols => self.cols,
        };
        let line = if edit.start >= line {
            line
        } else if edit.insert {
            line.saturating_add(edit.count)
        } else {
            line - (line.min(edit.start.saturating_add(edit.count)) - edit.start)
        };
        match edit.axis {
            Axis::Rows => Self::new(line, self.cols),
            Axis::Cols => Self::new(self.rows, line),
        }
    }
}

/// One part of a view cut by a split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PaneId {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl PaneId {
    /// The name a file gives the pane (`activePane`, `<selection pane>`).
    pub fn file_name(self) -> &'static str {
        match self {
            Self::TopLeft => "topLeft",
            Self::TopRight => "topRight",
            Self::BottomLeft => "bottomLeft",
            Self::BottomRight => "bottomRight",
        }
    }

    pub fn from_file(name: &str) -> Option<Self> {
        Some(match name {
            "topLeft" => Self::TopLeft,
            "topRight" => Self::TopRight,
            "bottomLeft" => Self::BottomLeft,
            "bottomRight" => Self::BottomRight,
            _ => return None,
        })
    }

    pub fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }

    pub fn is_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }

    pub fn of(right: bool, bottom: bool) -> Self {
        match (right, bottom) {
            (false, false) => Self::TopLeft,
            (true, false) => Self::TopRight,
            (false, true) => Self::BottomLeft,
            (true, true) => Self::BottomRight,
        }
    }
}

/// A sheet's view split into panes that scroll on their own, as a file
/// stores it: where the split bars are, in twentieths of a point from the
/// view's edge (row and column headings included, 0 for no bar), and
/// where the top-left pane is scrolled to. The bottom-right pane's place
/// is the view's own scroll position ([`crate::SheetView::top_left`]).
/// Panes side by side share rows; panes one above the other share columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneSplit {
    pub x: u32,
    pub y: u32,
    /// The first row of the top panes and first column of the left ones.
    pub top_left: CellRef,
    /// The pane last worked in.
    pub active: PaneId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_follow_inserted_and_deleted_lines() {
        let frozen = Frozen::new(3, 2);
        let rows = |edit: LineEdit| frozen.after(&edit).rows;
        assert_eq!(rows(LineEdit::insert(Axis::Rows, 0, 2)), 5, "above");
        assert_eq!(rows(LineEdit::insert(Axis::Rows, 2, 1)), 4, "inside");
        assert_eq!(rows(LineEdit::insert(Axis::Rows, 3, 4)), 3, "just below");
        assert_eq!(rows(LineEdit::delete(Axis::Rows, 0, 1)), 2);
        assert_eq!(rows(LineEdit::delete(Axis::Rows, 1, 5)), 1, "partly frozen");
        assert_eq!(rows(LineEdit::delete(Axis::Rows, 0, 3)), 0, "all frozen");
        assert_eq!(rows(LineEdit::delete(Axis::Rows, 3, 9)), 3, "below");
        // Edits to the other axis leave rows alone.
        let cols = frozen.after(&LineEdit::delete(Axis::Cols, 0, 1));
        assert_eq!(cols, Frozen::new(3, 1));
        let pushed = Frozen::new(MAX_ROWS - 2, 0).after(&LineEdit::insert(Axis::Rows, 0, 5));
        assert_eq!(pushed.rows, MAX_ROWS - 1, "a row always scrolls");
    }
}
