//! Solver on the current sheet: its model is kept with the sheet, and
//! what Solver found goes into the cells as one undoable step
//! (`zcel_core`'s `book/solver.rs` does the solving).

use zcel_core::{
    CellRange, Scenario, SheetEdit, SolverAnswer, SolverConstraint, SolverModel, SolverReport,
};

use super::advanced_filter::BAD_REFERENCE;
use super::names::absolute;
use super::{Change, GridState, SheetStep};

/// Solver on a protected sheet, whose cells and names it would change.
const PROTECTED: &str = "Solver can't be used on a protected sheet.";

impl GridState {
    /// The sheet's model, or a new one for the active cell.
    pub fn solver_model(&self) -> SolverModel {
        self.book
            .solver_model(self.sheet)
            .unwrap_or_else(|| SolverModel {
                objective: Some(self.active),
                ..SolverModel::default()
            })
    }

    /// Why Solver may not change the sheet, if it may not.
    pub fn solver_refusal(&self) -> Option<&'static str> {
        if let Some(reason) = self.final_reason() {
            Some(reason)
        } else if self.book.active_protection(self.sheet).is_some() {
            Some(PROTECTED)
        } else {
            None
        }
    }

    /// The cells of the current sheet that `text` lists; none for an
    /// empty text.
    pub fn solver_ranges(&self, text: &str) -> Result<Vec<CellRange>, String> {
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        self.scenario_ranges(text)
    }

    pub fn check_solver_constraint(
        &self,
        constraint: &SolverConstraint,
        variables: &[CellRange],
    ) -> Result<(), String> {
        self.book
            .check_solver_constraint(self.sheet, constraint, variables)
            .map_err(|e| e.to_string())
    }

    /// Keeps `model` with the sheet, as a step when it is another than the
    /// one there. A sheet that may not be changed keeps its own.
    pub fn keep_solver_model(&mut self, model: &SolverModel) {
        if self.solver_refusal().is_none() && *model != self.solver_model() {
            self.solver_batch(vec![SheetEdit::SolverModel(Some(Box::new(model.clone())))]);
        }
    }

    fn solver_batch(&mut self, edits: Vec<SheetEdit>) -> bool {
        let view = self.view();
        let undo = match self.book.apply_batch(self.sheet, edits) {
            Ok(undo) => undo,
            Err(e) => {
                self.refuse(&e.to_string());
                return false;
            }
        };
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            batch: Some(undo),
            ..Change::at(view)
        });
        true
    }

    /// Ends a run of Solver: keeps its model, with `keep` puts what it
    /// found in the variable cells, and adds `reports`, each on a sheet
    /// before this one. All of it is one step.
    pub fn finish_solver(
        &mut self,
        answer: &SolverAnswer,
        keep: bool,
        reports: &[SolverReport],
        file: &str,
        now: &str,
    ) -> Result<(), String> {
        if !reports.is_empty() && self.book.structure_locked() {
            return Err(super::protection::STRUCTURE.to_owned());
        }
        // The answer is of the sheet it was found on, whichever is shown
        // by now.
        if self.sheet != answer.sheet {
            if self.book.sheet_index(answer.sheet).is_none() {
                return Err("The sheet Solver ran on is no longer there.".to_owned());
            }
            self.switch_sheet(answer.sheet);
        }
        let mut edits = Vec::new();
        if self.book.solver_model(self.sheet).as_ref() != Some(&answer.model) {
            edits.push(SheetEdit::SolverModel(Some(Box::new(answer.model.clone()))));
        }
        if keep {
            edits.push(SheetEdit::Solution(answer.values()));
        }
        self.one_step(|s| {
            if !edits.is_empty() && !s.solver_batch(edits) {
                return false;
            }
            for &report in reports {
                let view = s.view();
                let made = s.book.solver_report(answer, report, file, now);
                s.record_sheet(SheetStep::Added(made), view);
            }
            true
        });
        Ok(())
    }

    /// Saves what Solver found as a scenario of the sheet.
    pub fn save_solver_scenario(
        &mut self,
        answer: &SolverAnswer,
        name: &str,
        user: String,
    ) -> Result<(), String> {
        self.check_scenario_name(None, name)?;
        let cells = answer.values().into_iter();
        self.put_scenario(
            None,
            Scenario {
                name: name.trim().to_owned(),
                cells: cells
                    .map(|(at, v)| (at, zcel_core::CellValue::Number(v).to_string()))
                    .collect(),
                user,
                locked: true,
                ..Scenario::default()
            },
        )
    }

    /// The cells Load/Save Model names: `text` of the current sheet.
    fn solver_cells(&self, text: &str) -> Result<CellRange, String> {
        match self.solver_ranges(text)?.as_slice() {
            [range] => Ok(*range),
            _ => Err(BAD_REFERENCE.to_owned()),
        }
    }

    /// Writes `model` in cells from the first that `to` names down, as
    /// one step.
    pub fn save_solver_model(&mut self, model: &SolverModel, to: &str) -> Result<(), String> {
        let at = self.solver_cells(to)?.start;
        let cells = self.book.solver_model_cells(self.sheet, model, at);
        if cells.iter().any(|(_, at, _)| at.row >= zcel_core::MAX_ROWS) {
            return Err(BAD_REFERENCE.to_owned());
        }
        let view = self.view();
        let edits = self.book.apply_inputs(&cells);
        self.revision += 1;
        self.push_change(Change {
            edits,
            ..Change::at(view)
        });
        Ok(())
    }

    /// The model saved in the cells `from` names.
    pub fn load_solver_model(&self, from: &str) -> Result<SolverModel, String> {
        let range = self.solver_cells(from)?;
        self.book
            .read_solver_model(self.sheet, range)
            .map_err(str::to_owned)
    }
}

/// `ranges` as the boxes of the dialog show them.
pub fn solver_reference(ranges: &[CellRange]) -> String {
    let ranges: Vec<String> = ranges.iter().map(|r| absolute(*r)).collect();
    ranges.join(",")
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, SheetProtection, SolverEngine, SolverRelation, SolverResult};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> (GridState, SolverModel) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("A1", "1"),
            ("A2", "1"),
            ("B1", "=3*A1+2*A2"),
            ("B2", "=A1+A2"),
        ] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        let s = GridState::new(book);
        let model = SolverModel {
            objective: Some(at("B1")),
            variables: s.solver_ranges("$A$1:$A$2").unwrap(),
            constraints: vec![SolverConstraint {
                left: CellRange::single(at("B2")),
                relation: SolverRelation::AtMost,
                right: "4".to_owned(),
            }],
            engine: SolverEngine::Simplex,
            ..SolverModel::default()
        };
        (s, model)
    }

    fn shown(s: &GridState, cell: &str) -> String {
        s.display(at(cell)).unwrap_or_default()
    }

    #[test]
    fn a_solution_goes_to_the_sheet_it_was_found_on() {
        let (mut s, model) = state();
        let sheet = s.sheet();
        let answer = s.book.solve(sheet, &model).unwrap();
        let other = s.book.add_sheet(None, None).unwrap();
        s.switch_sheet(other);
        s.finish_solver(&answer, true, &[], "Book1", "now").unwrap();
        assert_eq!(s.sheet(), sheet);
        assert_eq!([shown(&s, "A1"), shown(&s, "A2")], ["4", "0"]);
        assert!(s.book.has_solver_model(sheet));
        assert!(!s.book.has_solver_model(other));
        assert_eq!(s.book.get(other, at("A1")), None);
    }

    #[test]
    fn a_solution_its_model_and_its_reports_are_one_step() {
        let (mut s, model) = state();
        let sheet = s.sheet();
        let answer = s.book.solve(sheet, &model).unwrap();
        assert_eq!(answer.result, SolverResult::Found);
        let both = [SolverReport::Answer, SolverReport::Sensitivity];
        s.finish_solver(&answer, true, &both, "Book1", "now")
            .unwrap();
        let after = |s: &GridState| {
            assert_eq!([shown(s, "A1"), shown(s, "A2")], ["4", "0"]);
            assert_eq!(s.book.solver_model(sheet).as_ref(), Some(&model));
            let names: Vec<&str> = s
                .book
                .sheet_ids()
                .iter()
                .map(|i| s.book.sheet_name(*i))
                .collect();
            assert_eq!(names, ["Answer Report 1", "Sensitivity Report 1", "Sheet1"]);
        };
        after(&s);
        assert_eq!(s.sheet(), sheet);
        s.undo();
        assert!(!s.can_undo());
        assert_eq!(shown(&s, "A1"), "1");
        assert!(!s.book.has_solver_model(sheet));
        assert_eq!(s.book.sheet_ids().len(), 1);
        s.redo();
        after(&s);
    }

    #[test]
    fn the_values_can_be_left_and_kept_as_a_scenario() {
        let (mut s, model) = state();
        let answer = s.book.solve(s.sheet(), &model).unwrap();
        s.save_solver_scenario(&answer, "Best", String::new())
            .unwrap();
        s.finish_solver(&answer, false, &[], "Book1", "now")
            .unwrap();
        assert_eq!(shown(&s, "A1"), "1");
        assert_eq!(s.solver_model(), model);
        s.show_scenario(0).unwrap();
        assert_eq!(shown(&s, "B1"), "12");
    }

    #[test]
    fn a_protected_sheet_keeps_its_model_and_cells() {
        let (mut s, model) = state();
        let answer = s.book.solve(s.sheet(), &model).unwrap();
        s.protect_sheet(SheetProtection::default(), "");
        let steps = s.undo.len();
        assert!(s.solver_refusal().is_some());
        s.keep_solver_model(&model);
        s.finish_solver(&answer, true, &[], "Book1", "now").unwrap();
        assert!(s.take_refusal().is_some());
        assert_eq!(s.undo.len(), steps);
        assert_eq!(shown(&s, "A1"), "1");
        assert!(!s.book.has_solver_model(s.sheet()));
    }

    #[test]
    fn a_model_goes_to_cells_and_back() {
        let (mut s, model) = state();
        s.save_solver_model(&model, "D1").unwrap();
        assert_eq!(s.load_solver_model("$D$1:$D$9").unwrap(), model);
        assert!(s.load_solver_model("A1").is_err());
        assert!(s.save_solver_model(&model, "A1,B1").is_err());
        s.undo();
        assert_eq!(shown(&s, "D1"), "");
    }
}
