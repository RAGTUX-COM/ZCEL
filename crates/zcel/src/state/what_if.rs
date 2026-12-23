//! What-If Analysis over the grid: Goal Seek and Data Table, each made
//! as one undoable step by what `zcel_core` works out.

use zcel_core::{CellRange, CellRef, GoalSought, SheetId};

use super::{Change, GridState};

/// The most results a data table made here has: a selection of whole
/// columns is a slip, and each result is a calculation.
const MAX_RESULTS: u64 = 1_000_000;

/// The field of the Goal Seek dialog that was refused, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalSeekRefusal {
    SetCell(String),
    ChangingCell(String),
}

/// What Excel says of a reference it cannot read.
const NOT_A_REFERENCE: &str = "Reference isn't valid.";
const ONE_CELL: &str = "Reference must be to a single cell on the active sheet.";

impl GridState {
    /// The one cell of the sheet shown that `text` refers to, by its
    /// reference or by a name.
    fn one_cell(&self, text: &str) -> Result<CellRef, &'static str> {
        let text = text.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        match self.reference_target(text).1 {
            None => Err(NOT_A_REFERENCE),
            Some((sheet, range)) if sheet == self.sheet && range.is_single() => Ok(range.start),
            Some(_) => Err(ONE_CELL),
        }
    }

    /// Goal Seek: changes the cell `changing` refers to until the formula
    /// in the one `set` refers to gives `target`. The value found, or the
    /// last one tried, is left in the cell as one undoable step, as Excel
    /// leaves it. Returns the cell sought with and how it ended; `None`
    /// when the sheet did not allow the change, which is reported as any
    /// refused edit is.
    pub fn goal_seek(
        &mut self,
        set: &str,
        target: f64,
        changing: &str,
    ) -> Result<Option<(CellRef, GoalSought)>, GoalSeekRefusal> {
        use zcel_core::GoalSeekError;
        let set = self
            .one_cell(set)
            .map_err(|e| GoalSeekRefusal::SetCell(e.to_owned()))?;
        let changing = self
            .one_cell(changing)
            .map_err(|e| GoalSeekRefusal::ChangingCell(e.to_owned()))?;
        let sheet = self.sheet;
        let sought = self
            .book
            .goal_seek((sheet, set), target, (sheet, changing))
            .map_err(|e| match e {
                GoalSeekError::ChangingCellNotValue => {
                    GoalSeekRefusal::ChangingCell(format!("{e}."))
                }
                _ => GoalSeekRefusal::SetCell(format!("{e}.")),
            })?;
        let (view, refusals) = (self.view(), self.refusal_count());
        let edits = self.book.set_number(sheet, changing, sought.value);
        self.revision += 1;
        self.push_change(Change {
            edits,
            ..Change::at(view)
        });
        Ok((self.refusal_count() == refusals).then_some((set, sought)))
    }

    /// Data Table: fills the selection, whose first row and column hold
    /// the formulas and the values to try, by trying the values in the
    /// cells `row` and `col` refer to; an empty text is no input cell.
    /// One undoable step. Returns why nothing was made otherwise.
    pub fn make_data_table(&mut self, row: &str, col: &str) -> Result<(), String> {
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS.to_owned());
        }
        let input = |text: &str| match text.trim() {
            "" => Ok(None),
            text => self
                .one_cell(text)
                .map(Some)
                .map_err(|_| zcel_core::MakeDataTableError::Input.to_string()),
        };
        let (row, col) = (input(row)?, input(col)?);
        let (sheet, selection) = (self.sheet, self.selection());
        if u64::from(selection.rows()) * u64::from(selection.cols()) > MAX_RESULTS {
            return Err(zcel_core::MakeDataTableError::Selection.to_string());
        }
        if self.covers_pivot(sheet, selection) {
            return Err("You can\u{2019}t change this part of a PivotTable".to_owned());
        }
        let view = self.view();
        let edit = self
            .book
            .make_data_table(sheet, selection, row, col)
            .map_err(|e| e.to_string())?;
        self.revision += 1;
        self.push_change(Change {
            table_made: Some(edit),
            ..Change::at(view)
        });
        Ok(())
    }

    fn covers_pivot(&self, sheet: SheetId, range: CellRange) -> bool {
        (range.start.row..=range.end.row).any(|row| {
            (range.start.col..=range.end.col)
                .any(|col| self.book.pivot_at(sheet, CellRef::new(row, col)).is_some())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn with(cells: &[(&str, &str)]) -> GridState {
        let mut s = state();
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn shown(s: &GridState, cell: &str) -> String {
        s.display(at(cell)).unwrap_or_default()
    }

    #[test]
    fn goal_seek_changes_the_cell_as_one_step() {
        let mut s = with(&[("F1", "10"), ("F2", "=F1*2+1")]);
        let (set, sought) = s.goal_seek("$F$2", 101., "f1").unwrap().unwrap();
        assert_eq!(set, at("F2"));
        assert!(sought.found);
        assert!((sought.result.unwrap() - 101.).abs() <= 0.001);
        let now: f64 = shown(&s, "F1").parse().unwrap();
        assert!((now - 50.).abs() < 0.01, "{now}");
        s.undo();
        assert_eq!(
            (shown(&s, "F1"), shown(&s, "F2")),
            ("10".into(), "21".into())
        );
        s.redo();
        assert_ne!(shown(&s, "F1"), "10");
    }

    #[test]
    fn goal_seek_names_the_field_it_refuses() {
        let mut s = with(&[("F1", "10"), ("F2", "=F1*2"), ("F3", "text")]);
        let refused = |s: &mut GridState, set: &str, by: &str| s.goal_seek(set, 1., by);
        use GoalSeekRefusal::{ChangingCell, SetCell};
        assert!(matches!(refused(&mut s, "F1", "F1"), Err(SetCell(_))));
        assert!(matches!(refused(&mut s, "no!", "F1"), Err(SetCell(_))));
        assert!(matches!(refused(&mut s, "F2:F3", "F1"), Err(SetCell(_))));
        assert!(matches!(refused(&mut s, "F2", ""), Err(ChangingCell(_))));
        assert!(matches!(refused(&mut s, "F2", "F3"), Err(ChangingCell(_))));
        assert!(matches!(refused(&mut s, "F2", "F2"), Err(ChangingCell(_))));
    }

    #[test]
    fn a_data_table_is_made_undone_and_made_again() {
        let mut s = with(&[
            ("F1", "2"),
            ("H2", "=F1*10"),
            ("G3", "3"),
            ("G4", "4"),
            ("H4", "old"),
        ]);
        s.select(at("G2"), false);
        s.select(at("H4"), true);
        assert_eq!(
            s.make_data_table("", "").unwrap_err(),
            "Input cell reference is not valid."
        );
        assert!(s.make_data_table("nowhere at all", "").is_err());
        s.make_data_table("", "$F$1").unwrap();
        assert_eq!(
            (shown(&s, "H3"), shown(&s, "H4")),
            ("30".into(), "40".into())
        );
        s.undo();
        assert_eq!(
            (shown(&s, "H3"), shown(&s, "H4")),
            ("".into(), "old".into())
        );
        assert!(s.book.data_tables(s.sheet()).is_empty());
        s.redo();
        assert_eq!(
            (shown(&s, "H3"), shown(&s, "H4")),
            ("30".into(), "40".into())
        );
        // Made again over the same cells, a table takes another input.
        s.make_data_table("", "J1").unwrap();
        assert_eq!(
            (shown(&s, "H3"), shown(&s, "H4")),
            ("20".into(), "20".into())
        );
        assert_eq!(s.book.data_tables(s.sheet()).len(), 1);
        s.undo();
        assert_eq!(shown(&s, "H4"), "40");
        // A selection with no room for results.
        s.select(at("K1"), false);
        assert_eq!(
            s.make_data_table("", "F1").unwrap_err(),
            "This selection isn't valid."
        );
    }
}
