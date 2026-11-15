//! Sparklines in the grid: putting a group beside the selected numbers
//! and taking sparklines off cells, as undoable steps.

use zcel_core::formula::quote_sheet_name;
use zcel_core::{
    CellRange, CellRef, MAX_COLS, MAX_ROWS, Sparkline, SparklineGroup, SparklineKind,
    SparklineSnapshot,
};

use super::{Change, GridState};

/// Sparklines to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct SparklineStep(SparklineSnapshot);

impl SparklineStep {
    /// Puts these sparklines back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        Self(book.restore_sparklines(self.0))
    }
}

impl GridState {
    /// Draws the selected numbers as sparklines of `kind`: one for each
    /// row of the selection, in the column to its right, or, for a
    /// selection one column wide, one below it. One undoable step.
    /// Returns how many were made.
    pub fn insert_sparklines(&mut self, kind: SparklineKind) -> Result<usize, String> {
        if !self.commit() {
            return Ok(0);
        }
        let range = self.selection();
        let sheet = quote_sheet_name(self.book.sheet_name(self.sheet));
        let reads = |range: CellRange| format!("{sheet}!{range}");
        let sparklines: Vec<Sparkline> = if range.cols() >= 2 {
            if range.end.col + 1 >= MAX_COLS {
                return Err("There is no column right of the selection for sparklines".to_owned());
            }
            (range.start.row..=range.end.row)
                .map(|row| Sparkline {
                    at: CellRef::new(row, range.end.col + 1),
                    formula: reads(CellRange::new(
                        CellRef::new(row, range.start.col),
                        CellRef::new(row, range.end.col),
                    )),
                })
                .collect()
        } else if range.rows() >= 2 {
            if range.end.row + 1 >= MAX_ROWS {
                return Err("There is no row below the selection for a sparkline".to_owned());
            }
            vec![Sparkline {
                at: CellRef::new(range.end.row + 1, range.start.col),
                formula: reads(range),
            }]
        } else {
            return Err("Select the numbers to draw as sparklines first".to_owned());
        };
        let count = sparklines.len();
        let before = self.book.sparkline_snapshot();
        self.book.add_sparkline_group(
            self.sheet,
            SparklineGroup {
                sparklines,
                ..SparklineGroup::new(kind)
            },
        );
        self.record_sparklines(before);
        Ok(count)
    }

    /// Takes the sparklines off the selected cells, as one undoable step.
    /// Says whether there were any.
    pub fn clear_sparklines(&mut self) -> bool {
        if !self.commit() {
            return false;
        }
        let before = self.book.sparkline_snapshot();
        let cleared = self.book.clear_sparklines(self.sheet, self.selection());
        self.record_sparklines(before);
        cleared
    }

    fn record_sparklines(&mut self, before: SparklineSnapshot) {
        self.record_sparklines_since(before, self.undo.len());
    }

    /// Makes a change to sparklines (from `before`) undoable: as part of
    /// the step pushed since the undo stack was `undo_len` long, or as a
    /// step of its own. Does nothing if the sparklines did not change.
    pub(super) fn record_sparklines_since(&mut self, before: SparklineSnapshot, undo_len: usize) {
        if self.book.sparkline_snapshot() == before {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.sparklines = Some(SparklineStep(before));
            return;
        }
        self.revision += 1;
        self.push_change(Change {
            sparklines: Some(SparklineStep(before)),
            ..Change::at(self.view())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn cells(state: &GridState) -> Vec<(String, String)> {
        state
            .book
            .sparklines(state.sheet())
            .unwrap()
            .groups()
            .iter()
            .flat_map(|g| &g.sparklines)
            .map(|s| (s.at.to_string(), s.formula.clone()))
            .collect()
    }

    #[test]
    fn sparklines_go_beside_rows_or_below_a_column_and_are_undone() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        assert!(state.insert_sparklines(SparklineKind::Line).is_err());
        state.select(at("D3"), true);
        assert_eq!(state.insert_sparklines(SparklineKind::Column), Ok(2));
        assert_eq!(
            cells(&state),
            [
                ("E2".to_owned(), "Sheet1!B2:D2".to_owned()),
                ("E3".to_owned(), "Sheet1!B3:D3".to_owned())
            ]
        );
        state.select(at("B2"), false);
        state.select(at("B6"), true);
        assert_eq!(state.insert_sparklines(SparklineKind::Line), Ok(1));
        assert_eq!(
            cells(&state)[2],
            ("B7".to_owned(), "Sheet1!B2:B6".to_owned())
        );
        state.undo();
        assert_eq!(cells(&state).len(), 2);
        state.select(at("E2"), false);
        assert!(state.clear_sparklines());
        assert!(!state.clear_sparklines());
        assert_eq!(cells(&state).len(), 1);
        state.undo();
        state.undo();
        assert!(cells(&state).is_empty());
        state.redo();
        assert_eq!(cells(&state).len(), 2);
        // A sheet name that needs quotes gets them.
        state.book.rename_sheet(state.sheet(), "Q1 data").unwrap();
        state.select(at("A9"), false);
        state.select(at("C9"), true);
        state.insert_sparklines(SparklineKind::WinLoss).unwrap();
        assert_eq!(cells(&state).last().unwrap().1, "'Q1 data'!A9:C9");
    }
}
