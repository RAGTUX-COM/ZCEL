//! Scenarios (Data > What-If Analysis > Scenario Manager; a file's
//! `<scenarios>`): named sets of values for some cells of a sheet, kept
//! with the sheet, shown by typing their values into those cells, and
//! compared on a report sheet.
//!
//! What is here is Excel 365's, found by driving its `Scenarios` over COM
//! (`tools/oracle/windows/make-scenarios.ps1`): a scenario's values are
//! text, typed anew each time it is shown, so `12%` also gives a cell the
//! percent format; cells follow inserted and deleted lines, and those
//! deleted leave the scenario with their values.

use std::fmt;

use super::data_table_calc::value_as_input;
use super::{Book, DataTableError, Grid, SheetEdit, Table};

use crate::{
    Axis, Border, BorderStyle, CellRange, CellRef, CellValue, ColWidth, Color, FontSize, HAlign,
    LineEdit, SheetId, StylePatch, VAlign,
};

/// The most changing cells a scenario has, and result cells a report.
pub const MAX_SCENARIO_CELLS: usize = 32;

/// The most scenarios a report shows: the first ones.
const MAX_REPORTED: usize = 251;

const HEADING_FILL: Color = Color::rgb(0x80_0080);
const CHANGED_FILL: Color = Color::rgb(0xc0_c0c0);
const NAVY: Color = Color::rgb(0x00_0080);
const WHITE: Color = Color::rgb(0xff_ffff);

const NOTES: [&str; 3] = [
    "Notes:  Current Values column represents values of changing cells at",
    "time Scenario Summary Report was created.  Changing cells for each",
    "scenario are highlighted in gray.",
];

/// One named set of values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scenario {
    pub name: String,
    /// The changing cells in the order they were given, each with what
    /// showing the scenario types there; `""` empties the cell.
    pub cells: Vec<(CellRef, String)>,
    pub comment: String,
    /// Who made it, as a file says.
    pub user: String,
    /// "Prevent changes": it cannot be changed or deleted while the sheet
    /// is protected without "Edit scenarios".
    pub locked: bool,
    /// "Hide": it is not listed while the sheet is protected so.
    pub hidden: bool,
}

/// A sheet's scenarios.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scenarios {
    pub list: Vec<Scenario>,
    /// The one chosen in the list, by its place.
    pub current: Option<usize>,
    /// The one shown last.
    pub shown: Option<usize>,
    /// The result cells the last report was asked for.
    pub results: Vec<CellRange>,
}

/// Why a scenario, a merge or a report was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScenarioError {
    NoName,
    NameTaken,
    NoCells,
    TooManyCells,
    TooManyResults,
    /// A value is a formula.
    Formula,
    /// There are no scenarios to report on.
    NoScenarios,
    /// None of its cells can be typed into, the first for this reason.
    NotShown(&'static str),
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoName => "Type a name for the scenario.",
            Self::NameTaken => "A scenario with this name already exists. Type a different name.",
            Self::NoCells => "Reference is not valid.",
            Self::TooManyCells => "A scenario can have at most 32 changing cells.",
            Self::TooManyResults => "A report can have at most 32 result cells.",
            Self::Formula => "A scenario keeps values, not formulas.",
            Self::NoScenarios => "There are no scenarios on this sheet.",
            Self::NotShown(why) => why,
        })
    }
}

impl std::error::Error for ScenarioError {}

impl Scenarios {
    fn named(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.list.iter().position(|s| s.name.to_lowercase() == name)
    }

    /// Adds `scenario`, or puts it in place of the one at `editing`, and
    /// makes it the current one.
    pub fn put(&mut self, editing: Option<usize>, scenario: Scenario) -> Result<(), ScenarioError> {
        self.check_name(editing, &scenario.name)?;
        if scenario.cells.is_empty() {
            return Err(ScenarioError::NoCells);
        }
        if scenario.cells.len() > MAX_SCENARIO_CELLS {
            return Err(ScenarioError::TooManyCells);
        }
        if scenario.cells.iter().any(|(_, v)| v.starts_with('=')) {
            return Err(ScenarioError::Formula);
        }
        let at = match editing.filter(|i| *i < self.list.len()) {
            Some(at) => {
                self.list[at] = scenario;
                at
            }
            None => {
                self.list.push(scenario);
                self.list.len() - 1
            }
        };
        self.current = Some(at);
        Ok(())
    }

    /// Whether the scenario at `editing`, or a new one, can be called
    /// `name`: names differ by more than case.
    pub fn check_name(&self, editing: Option<usize>, name: &str) -> Result<(), ScenarioError> {
        if name.trim().is_empty() {
            return Err(ScenarioError::NoName);
        }
        match self.named(name.trim()) {
            Some(at) if Some(at) != editing => Err(ScenarioError::NameTaken),
            _ => Ok(()),
        }
    }

    /// Takes out the scenario at `index`; the one after it is current.
    pub fn remove(&mut self, index: usize) {
        if index >= self.list.len() {
            return;
        }
        self.list.remove(index);
        let last = self.list.len().checked_sub(1);
        self.current = last.map(|last| index.min(last));
        self.shown = match self.shown {
            Some(s) if s == index => None,
            Some(s) if s > index => Some(s - 1),
            shown => shown,
        };
    }

    /// Adds another sheet's scenarios. One whose name is taken gets the
    /// day (`today`, as `12/23/2026`) after it, then a number too.
    pub fn merge(&mut self, from: &[Scenario], today: &str) {
        for scenario in from {
            let mut scenario = scenario.clone();
            if self.named(&scenario.name).is_some() {
                let dated = format!("{} {today}", scenario.name);
                scenario.name = std::iter::once(dated.clone())
                    .chain((1..).map(|n| format!("{dated} {n}")))
                    .find(|name| self.named(name).is_none())
                    .expect("some number is free");
            }
            self.list.push(scenario);
        }
        if self.current.is_none() && !self.list.is_empty() {
            self.current = Some(0);
        }
    }

    /// The changing cells of `scenarios`, each once, in the order they
    /// first come up.
    fn changing<'a>(scenarios: impl Iterator<Item = &'a Scenario>) -> Vec<CellRef> {
        let mut cells = Vec::new();
        for (at, _) in scenarios.flat_map(|s| &s.cells) {
            if !cells.contains(at) {
                cells.push(*at);
            }
        }
        cells
    }
}

impl Book {
    /// The sheet's scenarios, when it has or had any.
    pub fn scenarios(&self, sheet: SheetId) -> Option<&Scenarios> {
        self.grid(sheet)?.scenarios.as_deref()
    }

    /// Sets the sheet's scenarios, giving those it had.
    pub fn set_scenarios(
        &mut self,
        sheet: SheetId,
        scenarios: Option<Scenarios>,
    ) -> Option<Scenarios> {
        let grid = self.grid_mut(sheet)?;
        std::mem::replace(&mut grid.scenarios, scenarios.map(Box::new)).map(|s| *s)
    }

    /// Whether the sheet is protected without "Edit scenarios": hidden
    /// scenarios are not listed then, nor locked ones changed.
    pub fn scenarios_protected(&self, sheet: SheetId) -> bool {
        self.active_protection(sheet)
            .is_some_and(|p| !p.edit_scenarios)
    }

    /// What a cell holds now, as a scenario keeps it: a formula's result,
    /// a number in the 15 digits that can be typed.
    pub fn scenario_value(&self, sheet: SheetId, at: CellRef) -> String {
        match self.get(sheet, at) {
            Some(CellValue::Number(n)) => {
                format!("{n:.14e}").parse::<f64>().unwrap_or(*n).to_string()
            }
            Some(value) => value_as_input(value),
            None => String::new(),
        }
    }

    /// `text` typed as a scenario's value: a formula is worked out on
    /// `sheet` and its result kept. `None` when it cannot be read.
    pub fn typed_scenario_value(&self, sheet: SheetId, text: &str) -> Option<String> {
        if !text.starts_with('=') {
            return Some(text.to_owned());
        }
        let mut trial = self.trial();
        let at = CellRef::new(Axis::Rows.size() - 1, Axis::Cols.size() - 1);
        trial.set_input(sheet, at, text).ok()?;
        Some(trial.scenario_value(sheet, at))
    }

    /// A copy to try values in, which works itself out whatever the
    /// book's calculation mode.
    fn trial(&self) -> Self {
        let mut trial = self.clone();
        let mut calc = trial.calc_settings();
        calc.automatic = true;
        calc.tables_on_request = false;
        trial.set_calc_settings(calc);
        trial
    }

    /// Why showing `scenario` leaves its cell `at` as it is, if it does,
    /// on a sheet without protection.
    fn not_shown(&self, sheet: SheetId, scenario: &Scenario, at: CellRef) -> Option<&'static str> {
        if self.merge_at(sheet, at).is_some() {
            return Some("We can't do that to a merged cell.");
        }
        // An array's first cell takes a value when no other of its cells
        // is to change too.
        if let Some(array) = self.spill_range(sheet, at) {
            let other = |cell: CellRef| cell != array.start && array.contains(cell);
            if scenario.cells.iter().any(|(cell, _)| other(*cell)) {
                return Some("You can't change part of an array.");
            }
        }
        let of_table = |t: &Table| {
            let (first, last) = (t.range.start.row, t.range.end.row);
            t.sheet == sheet
                && t.range.contains(at)
                && ((t.header_rows > 0 && at.row == first) || (t.totals_rows > 0 && at.row == last))
        };
        if self.tables().iter().any(of_table) {
            return Some("A scenario can't change the header or total row of a table.");
        }
        let mut data_tables = self.data_tables(sheet).iter();
        data_tables
            .any(|t| t.range.contains(at))
            .then(|| DataTableError::PartOfDataTable.message())
    }

    /// The edits that show a scenario of `sheet`: its values typed into
    /// its cells, but for those protection locks and those that cannot be
    /// typed into, as Excel leaves them. An error when that is all.
    pub fn show_scenario_edits(
        &self,
        sheet: SheetId,
        index: usize,
    ) -> Result<Vec<SheetEdit>, ScenarioError> {
        let Some(mut scenarios) = self.scenarios(sheet).cloned() else {
            return Ok(Vec::new());
        };
        let Some(scenario) = scenarios.list.get(index) else {
            return Ok(Vec::new());
        };
        let mut refused = None;
        let mut cells: Vec<(CellRef, String)> = Vec::new();
        for (at, value) in &scenario.cells {
            if self.cell_locked(sheet, *at) {
                continue;
            }
            match self.not_shown(sheet, scenario, *at) {
                Some(why) => refused = refused.or(Some(why)),
                None => cells.push((*at, value.clone())),
            }
        }
        if let (true, Some(why)) = (cells.is_empty(), refused) {
            return Err(ScenarioError::NotShown(why));
        }
        // The format a cell shows its value in stays, one that came with
        // what was typed there too.
        let mut edits: Vec<SheetEdit> = cells
            .iter()
            .filter(|(at, _)| !self.has_own_format(sheet, *at))
            .filter_map(|(at, _)| {
                let format = self.format_at(sheet, *at)?.clone();
                Some(SheetEdit::Format(CellRange::single(*at), format))
            })
            .collect();
        scenarios.current = Some(index);
        scenarios.shown = Some(index);
        edits.push(SheetEdit::Inputs(cells));
        edits.push(SheetEdit::Scenarios(Some(Box::new(scenarios))));
        Ok(edits)
    }

    /// Whether the cell was given its number format, and did not take it
    /// from what it holds.
    fn has_own_format(&self, sheet: SheetId, at: CellRef) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.formats.last_at(at).is_some() || g.cell_formats.contains_key(&at))
    }

    /// Makes the Scenario Summary of `sheet` on a new sheet before it: the
    /// values its scenarios give their changing cells, and what `results`
    /// come to with each. More than 251 scenarios are left out.
    pub fn scenario_summary(
        &mut self,
        sheet: SheetId,
        results: &[CellRange],
    ) -> Result<SheetId, ScenarioError> {
        let protected = self.scenarios_protected(sheet);
        let listed: Vec<&Scenario> = self
            .scenarios(sheet)
            .into_iter()
            .flat_map(|s| &s.list)
            .filter(|s| !(protected && s.hidden))
            .take(MAX_REPORTED)
            .collect();
        if listed.is_empty() {
            return Err(ScenarioError::NoScenarios);
        }
        let mut result_cells: Vec<CellRef> = Vec::new();
        for range in results {
            if u64::from(range.rows()) * u64::from(range.cols()) > MAX_SCENARIO_CELLS as u64 {
                return Err(ScenarioError::TooManyResults);
            }
            for row in range.start.row..=range.end.row {
                for col in range.start.col..=range.end.col {
                    let at = CellRef::new(row, col);
                    if !result_cells.contains(&at) {
                        result_cells.push(at);
                    }
                }
            }
        }
        if result_cells.len() > MAX_SCENARIO_CELLS {
            return Err(ScenarioError::TooManyResults);
        }
        let changing = Scenarios::changing(listed.iter().copied());

        let layout = Layout::new(listed.len(), changing.len(), result_cells.len());
        let mut inputs: Vec<(CellRef, String)> = Vec::new();
        let mut text = |row: u32, col: u32, text: &str| {
            if !text.is_empty() {
                let input = value_as_input(&CellValue::Text(text.into()));
                inputs.push((CellRef::new(row, col), input));
            }
        };
        text(TITLE, 1, "Scenario Summary");
        text(NAMES, FIRST - 1, "Current Values:");
        text(CHANGING, 1, "Changing Cells:");
        text(layout.results, 1, "Result Cells:");
        for (i, note) in NOTES.iter().enumerate() {
            text(layout.last + 1 + i as u32, 1, note);
        }
        let rows = |cells: &[CellRef], above: u32| -> Vec<(u32, CellRef)> {
            let row = |(i, at): (usize, &CellRef)| (above + 1 + i as u32, *at);
            cells.iter().enumerate().map(row).collect()
        };
        let changing_rows = rows(&changing, CHANGING);
        let result_rows = rows(&result_cells, layout.results);
        let all_rows = [changing_rows.as_slice(), result_rows.as_slice()].concat();
        let mut labels = 0;
        for (row, at) in &all_rows {
            let label = self.cell_label(sheet, *at);
            labels = labels.max(label.chars().count());
            text(*row, 2, &label);
        }
        let mut names = "Current Values:".len();
        for (i, scenario) in listed.iter().enumerate() {
            let col = FIRST + i as u32;
            names = names.max(scenario.name.chars().count());
            text(NAMES, col, &scenario.name);
            text(COMMENTS, col, &scenario.comment);
        }

        let mut read = |book: &Self, col: u32| {
            for (row, at) in &all_rows {
                if let Some(value) = book.get(sheet, *at) {
                    let value = value_as_input(value);
                    names = names.max(value.chars().count().min(11));
                    inputs.push((CellRef::new(*row, col), value));
                }
            }
        };
        let mut trial = self.trial();
        read(&trial, FIRST - 1);
        let (mut changed, mut unchanged) = (Vec::new(), Vec::new());
        for (i, scenario) in listed.iter().enumerate() {
            let col = FIRST + i as u32;
            let (kept, typed): (Vec<_>, Vec<_>) = scenario
                .cells
                .iter()
                .map(|(at, value)| (sheet, *at, value.clone()))
                .partition(|(_, at, _)| self.not_shown(sheet, scenario, *at).is_some());
            let undo = trial.apply(&typed);
            read(&trial, col);
            trial.apply_inputs(&undo);
            for (row, at) in &changing_rows {
                // A cell the scenario cannot change is given its value too.
                if let Some((.., value)) = kept.iter().find(|(_, cell, _)| cell == at) {
                    unchanged.push((CellRef::new(*row, col), value.clone()));
                }
                if scenario.cells.iter().any(|(cell, _)| cell == at) {
                    changed.push(CellRef::new(*row, col));
                }
            }
        }
        let formats: Vec<_> = all_rows
            .iter()
            .filter_map(|(row, at)| Some((*row, self.format_at(sheet, *at)?.clone())))
            .collect();

        let name = self.free_report_name("Scenario Summary");
        let index = self.sheet_index(sheet).unwrap_or(0);
        let report = self
            .add_sheet(Some(&name), None)
            .expect("the name is free and sound");
        self.move_sheet(report, index);
        self.set_show_gridlines(report, false);
        // The formats first, so that what is typed adds none.
        for (row, format) in formats {
            self.set_format(report, layout.across(row, FIRST - 1), format);
        }
        for (range, patch) in layout.looks(&changed) {
            self.set_style(report, range, patch);
        }
        let inputs: Vec<_> = inputs
            .into_iter()
            .chain(unchanged)
            .map(|(at, input)| (report, at, input))
            .collect();
        self.apply(&inputs);
        let lines = |rows: &[(u32, CellRef)]| -> Vec<(u32, u8)> {
            rows.iter().map(|(row, _)| (*row, 1)).collect()
        };
        let mut levels = vec![(COMMENTS, 1)];
        levels.extend(lines(&all_rows));
        let cols: Vec<(u32, u8)> = (FIRST - 1..=layout.last_col).map(|c| (c, 1)).collect();
        // An empty sheet takes the groups.
        let _ = self.set_outline(report, Axis::Rows, None, &levels, Some(true));
        let _ = self.set_outline(report, Axis::Cols, None, &cols, None);
        let _ = self.hide_lines(report, Axis::Rows, COMMENTS..=COMMENTS, true);
        // About as wide as the text; the window measures it.
        let about = |chars: usize| Some(ColWidth::fitted((chars as f32 * 0.75).max(2.) + 0.7));
        self.put_col_width(report, 2, about(labels));
        for (col, _) in cols {
            self.put_col_width(report, col, about(names));
        }
        Ok(report)
    }

    /// `base`, or with the first number from 2 that is free after it.
    fn free_report_name(&self, base: &str) -> String {
        std::iter::once(base.to_owned())
            .chain((2..).map(|n| format!("{base} {n}")))
            .find(|name| self.sheet_by_name(name).is_none())
            .expect("some number is free")
    }

    /// What a report calls a cell: the first of its names in the order of
    /// the alphabet, else its reference with `$` signs.
    pub fn cell_label(&self, sheet: SheetId, at: CellRef) -> String {
        let target = Some((sheet, CellRange::single(at)));
        self.names()
            .iter()
            .filter(|n| n.scope().is_none_or(|s| s == sheet) && !n.hidden())
            .filter(|n| self.name_target(sheet, n.name()) == target)
            .map(|n| n.name())
            .min_by_key(|n| n.to_lowercase())
            .map_or_else(
                || format!("${}${}", crate::column_name(at.col), at.row + 1),
                str::to_owned,
            )
    }
}

/// Moves the scenarios' cells with inserted and deleted lines.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    let Some(scenarios) = grid.scenarios.as_mut() else {
        return;
    };
    for scenario in &mut scenarios.list {
        scenario.cells = std::mem::take(&mut scenario.cells)
            .into_iter()
            .filter_map(|(at, value)| Some((edit.map_cell(at)?, value)))
            .collect();
    }
    scenarios.results = std::mem::take(&mut scenarios.results)
        .into_iter()
        .filter_map(|range| edit.map_range(range))
        .collect();
}

/// The report's rows that are always in one place, and the column of the
/// first scenario, after the current values'.
const TITLE: u32 = 1;
const NAMES: u32 = 2;
const COMMENTS: u32 = 3;
const CHANGING: u32 = 4;
const FIRST: u32 = 4;

/// Where the parts of a report are.
struct Layout {
    /// The row of "Result Cells:".
    results: u32,
    /// The last row before the notes.
    last: u32,
    last_col: u32,
}

impl Layout {
    fn new(scenarios: usize, changing: usize, results: usize) -> Self {
        let heading = CHANGING + 1 + changing as u32;
        Self {
            results: heading,
            last: heading + results as u32,
            last_col: FIRST - 1 + scenarios as u32,
        }
    }

    /// The report's cells of `row` from column `from`.
    fn across(&self, row: u32, from: u32) -> CellRange {
        CellRange::new(CellRef::new(row, from), CellRef::new(row, self.last_col))
    }

    /// The report's looks, with the cells of `changed` gray.
    fn looks(&self, changed: &[CellRef]) -> Vec<(CellRange, StylePatch)> {
        let block = |r0, c0, r1, c1| CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
        let size = |points| Some(Some(FontSize::from_points(points)));
        let line = |style| Some(Some(Border { style, color: None }));
        let below = |style| StylePatch {
            bottom: line(style),
            ..StylePatch::default()
        };
        let mut looks = vec![
            (
                block(TITLE, 1, NAMES, 2),
                StylePatch {
                    bold: Some(true),
                    font_size: size(12.),
                    font_color: Some(Some(WHITE)),
                    fill: Some(Some(HEADING_FILL)),
                    h_align: Some(HAlign::Left),
                    ..StylePatch::default()
                },
            ),
            (
                block(TITLE, 3, NAMES, self.last_col),
                StylePatch {
                    font_size: size(10.),
                    font_color: Some(Some(WHITE)),
                    fill: Some(Some(HEADING_FILL)),
                    h_align: Some(HAlign::Right),
                    ..StylePatch::default()
                },
            ),
            (
                block(COMMENTS, 1, self.last, 2),
                StylePatch {
                    bold: Some(true),
                    fill: Some(Some(CHANGED_FILL)),
                    h_align: Some(HAlign::Left),
                    ..StylePatch::default()
                },
            ),
            (
                self.across(COMMENTS, FIRST),
                StylePatch {
                    font_size: size(8.),
                    v_align: Some(VAlign::Top),
                    wrap: Some(true),
                    ..StylePatch::default()
                },
            ),
            (
                self.across(TITLE, 1),
                StylePatch {
                    top: line(BorderStyle::Medium),
                    ..StylePatch::default()
                },
            ),
        ];
        for row in [CHANGING, self.results] {
            looks.push((
                block(row, 1, row, 2),
                StylePatch {
                    font_color: Some(Some(NAVY)),
                    ..StylePatch::default()
                },
            ));
        }
        for row in [NAMES, COMMENTS, CHANGING, self.results - 1, self.results] {
            looks.push((self.across(row, 1), below(BorderStyle::Thin)));
        }
        looks.push((self.across(self.last, 1), below(BorderStyle::Medium)));
        for at in changed {
            looks.push((
                CellRange::single(*at),
                StylePatch {
                    fill: Some(Some(CHANGED_FILL)),
                    ..StylePatch::default()
                },
            ));
        }
        looks
    }
}

#[cfg(test)]
#[path = "scenarios_tests.rs"]
mod tests;
