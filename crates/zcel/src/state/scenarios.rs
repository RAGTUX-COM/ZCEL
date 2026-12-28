//! Scenario Manager on the current sheet: each change of its scenarios
//! and each showing of one is an undoable step (`zcel_core`'s
//! `scenarios.rs` says what they do).

use zcel_core::{
    CellRange, CellRef, CellStyle, ColWidth, MAX_SCENARIO_CELLS, Scenario, ScenarioError,
    Scenarios, SheetEdit, SheetId,
};

use super::advanced_filter::BAD_REFERENCE;
use super::names::absolute;
use super::{Change, GridState, SheetStep};

/// What a locked scenario says on a protected sheet.
const LOCKED_SCENARIO: &str = "This scenario is locked: it can't be changed or deleted while \
                               the sheet is protected.";

impl GridState {
    /// The sheet's scenarios.
    pub fn scenarios(&self) -> Scenarios {
        self.book.scenarios(self.sheet).cloned().unwrap_or_default()
    }

    /// The places of the scenarios that are listed: the hidden ones are
    /// not on a sheet protected without "Edit scenarios".
    pub fn listed_scenarios(&self) -> Vec<usize> {
        let protected = self.book.scenarios_protected(self.sheet);
        self.book
            .scenarios(self.sheet)
            .into_iter()
            .flat_map(|s| s.list.iter().enumerate())
            .filter(|(_, s)| !(protected && s.hidden))
            .map(|(i, _)| i)
            .collect()
    }

    /// Whether the scenario at `index` cannot be changed or deleted now.
    pub fn scenario_locked(&self, index: usize) -> bool {
        self.book.scenarios_protected(self.sheet)
            && self
                .book
                .scenarios(self.sheet)
                .and_then(|s| s.list.get(index))
                .is_some_and(|s| s.locked)
    }

    /// Why the scenario at `editing`, or a new one, cannot be named
    /// `name`, if it cannot.
    pub fn check_scenario_name(&self, editing: Option<usize>, name: &str) -> Result<(), String> {
        self.scenarios()
            .check_name(editing, name)
            .map_err(|e| e.to_string())
    }

    /// The cells of the current sheet that `text` lists, as ranges, names
    /// and commas between them.
    pub fn scenario_ranges(&self, text: &str) -> Result<Vec<CellRange>, String> {
        let separators = [',', self.formula_locale.list_separator()];
        text.split(separators)
            .map(|part| match self.cells_named(part)? {
                (sheet, range) if sheet == self.sheet => Ok(range),
                _ => Err(BAD_REFERENCE.to_owned()),
            })
            .collect()
    }

    /// The same, one by one, when a scenario can have as many.
    pub fn scenario_cells(&self, text: &str) -> Result<Vec<CellRef>, String> {
        let ranges = self.scenario_ranges(text)?;
        let count: u64 = ranges
            .iter()
            .map(|r| u64::from(r.rows()) * u64::from(r.cols()))
            .sum();
        if count > MAX_SCENARIO_CELLS as u64 {
            return Err(ScenarioError::TooManyCells.to_string());
        }
        let mut cells = Vec::new();
        for r in ranges {
            for row in r.start.row..=r.end.row {
                for col in r.start.col..=r.end.col {
                    let at = CellRef::new(row, col);
                    if !cells.contains(&at) {
                        cells.push(at);
                    }
                }
            }
        }
        Ok(cells)
    }

    /// What a cell holds now, as the box for its value starts with.
    pub fn scenario_value(&self, at: CellRef) -> String {
        self.book.scenario_value(self.sheet, at)
    }

    /// What reports and the box of a value call a cell.
    pub fn scenario_label(&self, at: CellRef) -> String {
        self.book.cell_label(self.sheet, at)
    }

    /// Adds `scenario`, or puts it in place of the one at `editing`. A
    /// formula among its values is worked out.
    pub fn put_scenario(
        &mut self,
        editing: Option<usize>,
        mut scenario: Scenario,
    ) -> Result<(), String> {
        if editing.is_some_and(|i| self.scenario_locked(i)) {
            return Err(LOCKED_SCENARIO.to_owned());
        }
        for (at, value) in &mut scenario.cells {
            *value = self
                .book
                .typed_scenario_value(self.sheet, value)
                .ok_or_else(|| format!("The formula for {at} can't be worked out."))?;
        }
        let mut all = self.scenarios();
        all.put(editing, scenario).map_err(|e| e.to_string())?;
        self.scenario_batch(all_of(all))
    }

    pub fn delete_scenario(&mut self, index: usize) -> Result<(), String> {
        if self.scenario_locked(index) {
            return Err(LOCKED_SCENARIO.to_owned());
        }
        let mut all = self.scenarios();
        all.remove(index);
        self.scenario_batch(all_of(all))
    }

    /// Types the values of the scenario at `index` into its cells.
    pub fn show_scenario(&mut self, index: usize) -> Result<(), String> {
        let edits = self.book.show_scenario_edits(self.sheet, index);
        let edits = edits.map_err(|e| e.to_string())?;
        self.scenario_batch(edits)
    }

    /// The other sheets that can be merged from, with how many scenarios
    /// each has.
    pub fn sheets_with_scenarios(&self) -> Vec<(SheetId, String, usize)> {
        self.book
            .sheet_ids()
            .iter()
            .filter(|s| **s != self.sheet)
            .map(|&s| {
                let count = self.book.scenarios(s).map_or(0, |s| s.list.len());
                (s, self.book.sheet_name(s).to_owned(), count)
            })
            .collect()
    }

    /// Copies the scenarios of `from` to the current sheet. `today` goes
    /// into the names of those whose own is taken.
    pub fn merge_scenarios(&mut self, from: SheetId, today: &str) -> Result<(), String> {
        let Some(others) = self.book.scenarios(from).filter(|s| !s.list.is_empty()) else {
            return Ok(());
        };
        let mut all = self.scenarios();
        all.merge(&others.list, today);
        self.scenario_batch(all_of(all))
    }

    /// The result cells the Scenario Summary dialog starts with: the last
    /// ones asked for, or else the active cell when it holds a formula.
    pub fn scenario_results(&self) -> String {
        let last = self.scenarios().results;
        if !last.is_empty() {
            return reference(&last);
        }
        match self.input(self.active) {
            Some(input) if input.starts_with('=') => reference(&[CellRange::single(self.active)]),
            _ => String::new(),
        }
    }

    /// Makes the Scenario Summary on a sheet of its own before this one,
    /// with what `results` come to, and shows it. `measure` gives a
    /// text's width in pixels in a style, for the columns.
    pub fn scenario_summary(
        &mut self,
        results: &str,
        measure: impl FnMut(&str, &CellStyle) -> f32,
    ) -> Result<(), String> {
        let results = match results.trim() {
            "" => Vec::new(),
            text => self.scenario_ranges(text)?,
        };
        if !self.commit() {
            return Ok(());
        }
        if self.book.structure_locked() {
            return Err(super::protection::STRUCTURE.to_owned());
        }
        let view = self.view();
        let report = self
            .book
            .scenario_summary(self.sheet, &results)
            .map_err(|e| e.to_string())?;
        let mut all = self.scenarios();
        all.results = results;
        let batch = self
            .book
            .apply_batch(self.sheet, all_of(all))
            .map_err(|e| e.to_string())?;
        self.fit_summary(report, measure);
        self.revision += 1;
        self.push_change(Change {
            batch: Some(batch),
            sheet: Some(SheetStep::Added(report)),
            ..Change::at(view)
        });
        self.switch_sheet(report);
        Ok(())
    }

    /// Fits the column of cell names, and those of values all to the
    /// widest of them, as Excel does. Comments wrap.
    fn fit_summary(&mut self, report: SheetId, mut measure: impl FnMut(&str, &CellStyle) -> f32) {
        let mut widths = [0_f32; 2];
        let mut last = 3;
        let cells = CellRange::new(CellRef::new(2, 2), CellRef::new(2 + 70, 3 + 1024));
        let cells: Vec<CellRef> = self
            .book
            .values_in(report, cells)
            .map(|(at, _)| at)
            .collect();
        for at in cells {
            let style = self.book.style_at(report, at);
            if style.wrap {
                continue;
            }
            let text = self.book.display(report, at).unwrap_or_default();
            let width = measure(&text, &style).ceil() + super::CELL_CHROME + 1.;
            let widest = &mut widths[usize::from(at.col > 2)];
            *widest = widest.max(width);
            last = last.max(at.col);
        }
        for col in 2..=last {
            let width = widths[usize::from(col > 2)].max(super::MIN_COL_WIDTH);
            let chars = self.pixels_to_chars(width);
            self.book
                .put_col_width(report, col, Some(ColWidth::fitted(chars)));
        }
    }

    /// Makes `edits` as one step, on a protected sheet too: they leave
    /// locked cells and scenarios alone.
    fn scenario_batch(&mut self, edits: Vec<SheetEdit>) -> Result<(), String> {
        if edits.is_empty() || !self.commit() {
            return Ok(());
        }
        let view = self.view();
        let undo = self
            .book
            .apply_batch(self.sheet, edits)
            .map_err(|e| e.to_string())?;
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            batch: Some(undo),
            ..Change::at(view)
        });
        Ok(())
    }
}

impl GridState {
    /// Takes the names and comments out of the sheet's scenarios.
    pub(super) fn unsign_scenarios(&mut self) -> Result<(), String> {
        let mut scenarios = self.scenarios();
        if scenarios
            .list
            .iter()
            .all(|s| s.user.is_empty() && s.comment.is_empty())
        {
            return Ok(());
        }
        for scenario in &mut scenarios.list {
            scenario.user.clear();
            scenario.comment.clear();
        }
        self.scenario_batch(all_of(scenarios))
    }
}

fn all_of(scenarios: Scenarios) -> Vec<SheetEdit> {
    vec![SheetEdit::Scenarios(Some(Box::new(scenarios)))]
}

fn reference(ranges: &[CellRange]) -> String {
    let ranges: Vec<String> = ranges.iter().map(|r| absolute(*r)).collect();
    ranges.join(",")
}

/// `cells` in their order as a reference, those next to each other in a
/// block as one range: what the Edit Scenario dialog starts with.
pub fn cells_reference(cells: impl IntoIterator<Item = CellRef>) -> String {
    let mut ranges: Vec<CellRange> = Vec::new();
    // Along rows first, then rows of the same columns together.
    for at in cells {
        match ranges.last_mut() {
            Some(r) if r.end.row == at.row && r.start.row == at.row && r.end.col + 1 == at.col => {
                r.end.col = at.col;
            }
            _ => ranges.push(CellRange::single(at)),
        }
    }
    let mut blocks: Vec<CellRange> = Vec::new();
    for r in ranges {
        match blocks.last_mut() {
            Some(b)
                if (b.start.col, b.end.col, b.end.row + 1)
                    == (r.start.col, r.end.col, r.start.row) =>
            {
                b.end.row = r.end.row;
            }
            _ => blocks.push(r),
        }
    }
    reference(&blocks)
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, SheetProtection};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("A1", "10"), ("A2", "5"), ("A3", "=A1*A2")] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        GridState::new(book)
    }

    fn scenario(name: &str, cells: &[(&str, &str)]) -> Scenario {
        Scenario {
            name: name.to_owned(),
            cells: cells
                .iter()
                .map(|(c, v)| (at(c), (*v).to_owned()))
                .collect(),
            locked: true,
            ..Scenario::default()
        }
    }

    fn shown(s: &GridState, cell: &str) -> String {
        s.display(at(cell)).unwrap_or_default()
    }

    #[test]
    fn adding_showing_and_deleting_are_a_step_each() {
        let mut s = state();
        let best = scenario("Best", &[("A1", "=A2*4"), ("A2", "6")]);
        s.put_scenario(None, best).unwrap();
        // The formula's result was kept.
        assert_eq!(s.scenarios().list[0].cells[0].1, "20");
        assert!(s.put_scenario(None, scenario("best", &[])).is_err());
        s.show_scenario(0).unwrap();
        assert_eq!(shown(&s, "A3"), "120");
        s.delete_scenario(0).unwrap();
        assert!(s.scenarios().list.is_empty());
        s.undo();
        assert_eq!(s.scenarios().list.len(), 1);
        s.undo();
        assert_eq!(shown(&s, "A3"), "50");
        s.undo();
        assert!(!s.can_undo());
        assert!(s.scenarios().list.is_empty());
        s.redo();
        s.redo();
        assert_eq!(shown(&s, "A3"), "120");
    }

    #[test]
    fn a_protected_sheet_shows_scenarios_and_keeps_the_locked_ones() {
        let mut s = state();
        let sheet = s.sheet();
        s.put_scenario(None, scenario("Kept", &[("A1", "1"), ("A2", "2")]))
            .unwrap();
        let free = Scenario {
            locked: false,
            hidden: true,
            ..scenario("Free", &[("A1", "3")])
        };
        s.put_scenario(None, free.clone()).unwrap();
        assert_eq!(s.listed_scenarios(), [0, 1]);
        let unlocked = zcel_core::StylePatch {
            unlocked: Some(true),
            ..Default::default()
        };
        s.book
            .set_style(sheet, CellRange::single(at("A2")), unlocked);
        s.protect_sheet(SheetProtection::default(), "");
        assert_eq!(s.listed_scenarios(), [0]);
        assert!(s.delete_scenario(0).is_err());
        assert!(
            s.put_scenario(Some(0), scenario("Kept", &[("A1", "9")]))
                .is_err()
        );
        s.show_scenario(0).unwrap();
        assert_eq!([shown(&s, "A1"), shown(&s, "A2")], ["10", "2"]);
        assert_eq!(s.take_refusal(), None);
        // Adding is allowed, as Excel allows it, and an unlocked one goes.
        s.put_scenario(None, scenario("More", &[("A2", "7")]))
            .unwrap();
        s.delete_scenario(1).unwrap();
        assert_eq!(s.scenarios().list.len(), 2);

        // "Edit scenarios" ticked, nothing is kept or left out.
        s.unprotect_sheet("").unwrap();
        s.put_scenario(None, free).unwrap();
        let allowed = SheetProtection {
            edit_scenarios: true,
            ..SheetProtection::default()
        };
        s.protect_sheet(allowed, "");
        assert_eq!(s.listed_scenarios(), [0, 1, 2]);
        s.delete_scenario(0).unwrap();
        assert_eq!(s.scenarios().list.len(), 2);
    }

    #[test]
    fn the_summary_is_one_step_and_shows_its_sheet() {
        let mut s = state();
        let model = s.sheet();
        assert!(s.scenario_summary("A3", |_, _| 10.).is_err());
        s.put_scenario(None, scenario("Best", &[("A1", "20")]))
            .unwrap();
        s.scenario_summary("$A$3", |text, _| text.len() as f32 * 7.)
            .unwrap();
        assert_ne!(s.sheet(), model);
        assert_eq!(s.book.sheet_name(s.sheet()), "Scenario Summary");
        assert_eq!([shown(&s, "D8"), shown(&s, "E8")], ["50", "100"]);
        let width = |s: &GridState, col| s.book.col_width(s.sheet(), col);
        assert_eq!(width(&s, 3), width(&s, 4));
        assert!(width(&s, 3) > width(&s, 2));
        s.undo();
        assert_eq!(s.sheet(), model);
        assert_eq!(s.book.sheet_ids().len(), 1);
        assert!(s.scenarios().results.is_empty());
        s.redo();
        assert_eq!(s.book.sheet_ids().len(), 2);
        assert_eq!(shown(&s, "E8"), "100");
        s.switch_sheet(model);
        assert_eq!(s.scenario_results(), "$A$3");
    }

    #[test]
    fn scenarios_are_merged_from_another_sheet() {
        let mut s = state();
        let first = s.sheet();
        s.put_scenario(None, scenario("Best", &[("A1", "20")]))
            .unwrap();
        s.add_sheet();
        let others = s.sheets_with_scenarios();
        assert_eq!(others, [(first, "Sheet1".to_owned(), 1)]);
        s.merge_scenarios(first, "12/23/2026").unwrap();
        s.merge_scenarios(first, "12/23/2026").unwrap();
        let names: Vec<String> = s.scenarios().list.into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Best", "Best 12/23/2026"]);
    }

    #[test]
    fn changing_cells_are_read_and_written_as_blocks() {
        let s = state();
        let cells = s.scenario_cells("a1:b2, D4,$B$2").unwrap();
        let names: Vec<String> = cells.iter().map(CellRef::to_string).collect();
        assert_eq!(names, ["A1", "B1", "A2", "B2", "D4"]);
        assert_eq!(cells_reference(cells), "$A$1:$B$2,$D$4");
        let down = ["B3", "B1", "B2"].map(at);
        assert_eq!(cells_reference(down), "$B$3,$B$1:$B$2");
        assert!(s.scenario_cells("A:A").is_err());
        assert!(s.scenario_cells("A1,nothing").is_err());
        assert!(s.scenario_cells("").is_err());
    }
}
