//! Solver's reports, each a sheet of its own before the model's. The
//! Answer report is laid out as Excel's is (read cell by cell from one the
//! add-in made); the Sensitivity report, which the add-in would not make
//! unattended, follows the layout Excel's books show for a linear model.

use super::{SolverAnswer, SolverRelation, absolute, number};
use crate::book::Book;
use crate::book::data_table_calc::value_as_input;
use crate::solver::{Sense, SolverEngine, SolverGoal, SolverOptions};
use crate::{
    Border, BorderStyle, CellRange, CellRef, CellValue, ColWidth, Color, HAlign, SheetId,
    StylePatch,
};

const HEADING: Color = Color::rgb(0x00_0080);
const LINE: Color = Color::rgb(0x80_8080);
/// What stands in a report for a range without an end.
const NO_END: f64 = 1e30;

/// A report the Solver Results dialog offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverReport {
    Answer,
    Sensitivity,
}

impl SolverReport {
    pub fn name(self) -> &'static str {
        match self {
            Self::Answer => "Answer",
            Self::Sensitivity => "Sensitivity",
        }
    }
}

impl SolverAnswer {
    /// The reports that can be made of the answer.
    pub fn reports(&self) -> Vec<SolverReport> {
        let mut reports = Vec::new();
        if self.result.is_solution() {
            reports.push(SolverReport::Answer);
            if self.sensitivity.is_some() {
                reports.push(SolverReport::Sensitivity);
            }
        }
        reports
    }
}

/// The report as it is written: texts, numbers (each with the cell whose
/// format it is shown in) and looks.
#[derive(Default)]
struct Page {
    cells: Vec<(CellRef, String)>,
    numbers: Vec<(CellRef, f64, Option<CellRef>)>,
    looks: Vec<(CellRange, StylePatch)>,
    /// The next row to write.
    row: u32,
}

fn block(r0: u32, c0: u32, r1: u32, c1: u32) -> CellRange {
    CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1))
}

fn below(style: BorderStyle) -> StylePatch {
    StylePatch {
        bottom: Some(Some(Border {
            style,
            color: Some(LINE),
        })),
        ..StylePatch::default()
    }
}

enum Entry {
    Text(String),
    /// A number shown in the format of a cell of the model.
    Number(f64, Option<CellRef>),
}

impl From<&str> for Entry {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Entry {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl Page {
    fn text(&mut self, col: u32, text: impl Into<String>, bold: bool) {
        let at = CellRef::new(self.row, col);
        self.cells.push((at, text.into()));
        if bold {
            let patch = StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            };
            self.looks.push((CellRange::single(at), patch));
        }
        self.row += 1;
    }

    /// A table from column B: its title, its headings (a line of the
    /// sheet for each line of them) and its rows.
    fn table(&mut self, title: &str, headings: &[&[&str]], rows: Vec<Vec<Entry>>) {
        let last_col = headings[0].len() as u32;
        self.text(0, title, false);
        let above = below(BorderStyle::Medium);
        self.looks
            .push((block(self.row - 1, 1, self.row - 1, last_col), above));
        let first = self.row;
        for heading in headings {
            for (i, text) in heading.iter().enumerate() {
                if !text.is_empty() {
                    let at = CellRef::new(self.row, i as u32 + 1);
                    self.cells.push((at, (*text).to_owned()));
                }
            }
            self.row += 1;
        }
        self.looks.push((
            block(first, 1, self.row - 1, last_col),
            StylePatch {
                bold: Some(true),
                font_color: Some(Some(HEADING)),
                h_align: Some(HAlign::Center),
                ..StylePatch::default()
            },
        ));
        self.looks.push((
            block(self.row - 1, 1, self.row - 1, last_col),
            below(BorderStyle::Medium),
        ));
        let count = rows.len();
        for (i, row) in rows.into_iter().enumerate() {
            for (j, entry) in row.into_iter().enumerate() {
                let at = CellRef::new(self.row, j as u32 + 1);
                match entry {
                    Entry::Text(text) if text.is_empty() => {}
                    Entry::Text(text) => self.cells.push((at, text)),
                    Entry::Number(v, like) => self.numbers.push((at, v, like)),
                }
            }
            let style = if i + 1 == count {
                BorderStyle::Medium
            } else {
                BorderStyle::Thin
            };
            self.looks
                .push((block(self.row, 1, self.row, last_col), below(style)));
            self.row += 1;
        }
    }
}

fn limit(limit: Option<u32>) -> String {
    limit.map_or_else(|| "Unlimited".to_owned(), |v| v.to_string())
}

impl Book {
    /// What a report calls a cell: the first text to its left in its row
    /// and the first above it in its column.
    fn solver_label(&self, sheet: SheetId, at: CellRef) -> String {
        let text = |at: CellRef| match self.get(sheet, at) {
            Some(CellValue::Text(t)) if !t.is_empty() => Some(t.clone()),
            _ => None,
        };
        let left = (0..at.col)
            .rev()
            .find_map(|c| text(CellRef::new(at.row, c)));
        let above = (0..at.row)
            .rev()
            .find_map(|r| text(CellRef::new(r, at.col)));
        [left, above]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Adds the report of `answer` before the model's sheet and returns
    /// its sheet. `file` is the workbook's name and `now` the date and
    /// time it is made, as text.
    pub fn solver_report(
        &mut self,
        answer: &SolverAnswer,
        report: SolverReport,
        file: &str,
        now: &str,
    ) -> SheetId {
        let sheet = answer.sheet;
        let mut page = Page::default();
        let what = report.name();
        page.text(0, format!("Microsoft Excel 16.0 {what} Report"), true);
        let on = self.sheet_name(sheet);
        page.text(0, format!("Worksheet: [{file}]{on}"), true);
        page.text(0, format!("Report Created: {now}"), true);
        match report {
            SolverReport::Answer => self.answer_page(answer, &mut page),
            SolverReport::Sensitivity => self.sensitivity_page(answer, &mut page),
        }
        let name = (1..)
            .map(|n| format!("{what} Report {n}"))
            .find(|name| self.sheet_by_name(name).is_none())
            .expect("some number is free");
        let index = self.sheet_index(sheet).unwrap_or(0);
        let made = self
            .add_sheet(Some(&name), None)
            .expect("the name is free and sound");
        self.move_sheet(made, index);
        self.set_show_gridlines(made, false);
        for (range, patch) in page.looks.clone() {
            self.set_style(made, range, patch);
        }
        let mut widest = [0usize; 9];
        for (at, _, like) in &page.numbers {
            if let Some(format) = like.and_then(|c| self.format_at(sheet, c).cloned()) {
                self.set_format(made, CellRange::single(*at), format);
            }
        }
        for (at, text) in &page.cells {
            // The texts over the tables run on over the columns.
            let heads = page.row_is_table(at.row);
            if at.col > 0 && heads {
                let widest = &mut widest[at.col as usize];
                *widest = (*widest).max(text.chars().count());
            }
        }
        let inputs: Vec<_> = page
            .cells
            .iter()
            .map(|(at, text)| {
                let text = value_as_input(&CellValue::Text(text.clone()));
                (made, *at, text)
            })
            .collect();
        self.apply(&inputs);
        let numbers: Vec<_> = page
            .numbers
            .iter()
            .map(|(at, value, _)| {
                let format = None;
                let input = crate::CellInput::Number {
                    value: *value,
                    format,
                };
                (made, *at, input)
            })
            .collect();
        self.apply_inputs(&numbers);
        for (at, ..) in &page.numbers {
            let shown = self.display(made, *at).unwrap_or_default();
            let widest = &mut widest[at.col as usize];
            *widest = (*widest).max(shown.chars().count());
        }
        self.put_col_width(made, 0, Some(ColWidth::fitted(1.54)));
        for (col, chars) in widest.into_iter().enumerate().skip(1) {
            if chars > 0 {
                let chars = (chars as f32 * 0.95 + 1.3).max(4.);
                self.put_col_width(made, col as u32, Some(ColWidth::fitted(chars)));
            }
        }
        made
    }

    fn answer_page(&self, answer: &SolverAnswer, page: &mut Page) {
        let model = &answer.model;
        let o: &SolverOptions = &model.options;
        page.text(0, format!("Result: {}", answer.result.message()), true);
        page.text(0, "Solver Engine", true);
        page.text(1, format!("Engine: {}", model.engine.name()), false);
        let took = (answer.took.as_secs_f64() * 1000.).round() / 1000.;
        page.text(
            1,
            format!("Solution Time: {} Seconds.", number(took)),
            false,
        );
        page.text(
            1,
            format!(
                "Iterations: {} Subproblems: {}",
                answer.iterations, answer.subproblems
            ),
            false,
        );
        page.text(0, "Solver Options", true);
        let mut line = format!(
            "Max Time {},  Iterations {}, Precision {}",
            limit(o.max_time),
            limit(o.iterations),
            number(o.precision)
        );
        if o.scaling {
            line.push_str(", Use Automatic Scaling");
        }
        page.text(1, line, false);
        if model.engine != SolverEngine::Simplex {
            let mut line = format!(
                " Convergence {}, Population Size {}, Random Seed {}",
                number(o.convergence),
                o.population,
                o.seed
            );
            if model.engine == SolverEngine::Grg {
                let kind = if o.central { "Central" } else { "Forward" };
                line.push_str(&format!(", Derivatives {kind}"));
                if o.multistart {
                    line.push_str(", Multistart");
                }
            } else {
                line.push_str(&format!(
                    ", Mutation Rate {}, Time w/o Improve {} sec",
                    number(o.mutation),
                    o.time_without_improvement
                ));
            }
            if o.require_bounds {
                line.push_str(", Require Bounds");
            }
            page.text(1, line, false);
        }
        let mut line = format!(
            "Max Subproblems {}, Max Integer Sols {}, Integer Tolerance {}%",
            limit(o.max_subproblems),
            limit(o.max_feasible),
            number(o.integer_tolerance * 100.)
        );
        if o.relaxed {
            line.push_str(", Solve Without Integer Constraints");
        }
        if model.non_negative {
            line.push_str(", Assume NonNegative");
        }
        page.text(1, line, false);

        page.row = 13;
        if let (Some(at), Some((before, after))) = (model.objective, answer.objective) {
            let goal = match model.goal {
                SolverGoal::Max => "Max".to_owned(),
                SolverGoal::Min => "Min".to_owned(),
                SolverGoal::Value(_) => "Value Of".to_owned(),
            };
            let value = |v: Option<f64>| match v {
                Some(v) => Entry::Number(v, Some(at)),
                None => "".into(),
            };
            page.table(
                &format!("Objective Cell ({goal})"),
                &[&["Cell", "Name", "Original Value", "Final Value"]],
                vec![vec![
                    absolute(CellRange::single(at)).into(),
                    self.solver_label(answer.sheet, at).into(),
                    value(before),
                    value(after),
                ]],
            );
            page.row += 2;
        }
        let rows = answer.variables.iter().map(|v| {
            let kind = match v.kind {
                Some(SolverRelation::Integer) => "Integer",
                Some(SolverRelation::Binary) => "Binary",
                Some(SolverRelation::AllDifferent) => "AllDiff",
                _ => "Contin",
            };
            vec![
                absolute(CellRange::single(v.cell)).into(),
                self.solver_label(answer.sheet, v.cell).into(),
                Entry::Number(v.before, Some(v.cell)),
                Entry::Number(v.value, Some(v.cell)),
                kind.into(),
            ]
        });
        page.table(
            "Variable Cells",
            &[&["Cell", "Name", "Original Value", "Final Value", "Integer"]],
            rows.collect(),
        );
        page.row += 2;
        let mut rows: Vec<Vec<Entry>> = Vec::new();
        for c in &answer.compared {
            let sign = match c.sense {
                Sense::AtMost => "<=",
                Sense::Equal => "=",
                Sense::AtLeast => ">=",
            };
            let cell = absolute(CellRange::single(c.cell));
            let mut row = vec![
                cell.clone().into(),
                self.solver_label(answer.sheet, c.cell).into(),
            ];
            if let (Some(value), Some(limit)) = (c.value, c.limit) {
                let slack = (value - limit).abs();
                let binding = slack <= model.options.precision.max(1e-9) * limit.abs().max(1.);
                row.extend([
                    Entry::Number(value, Some(c.cell)),
                    format!("{cell}{sign}{}", c.right).into(),
                    if binding { "Binding" } else { "Not Binding" }.into(),
                    Entry::Number(if binding { 0. } else { slack }, None),
                ]);
            }
            rows.push(row);
        }
        for c in &model.constraints {
            let word = match c.relation {
                SolverRelation::Integer => "Integer",
                SolverRelation::Binary => "Binary",
                SolverRelation::AllDifferent => "AllDifferent",
                _ => continue,
            };
            rows.push(vec![format!("{}={word}", absolute(c.left)).into()]);
        }
        if rows.is_empty() {
            page.text(0, "Constraints", false);
            page.text(1, "NONE", false);
        } else {
            page.table(
                "Constraints",
                &[&["Cell", "Name", "Cell Value", "Formula", "Status", "Slack"]],
                rows,
            );
        }
    }

    fn sensitivity_page(&self, answer: &SolverAnswer, page: &mut Page) {
        let Some(s) = &answer.sensitivity else { return };
        let end = |v: f64| Entry::Number(if v.is_finite() { v } else { NO_END }, None);
        page.row = 5;
        let rows = answer.variables.iter().zip(&s.variables).map(|(v, p)| {
            vec![
                absolute(CellRange::single(v.cell)).into(),
                self.solver_label(answer.sheet, v.cell).into(),
                Entry::Number(v.value, None),
                Entry::Number(p.reduced_cost, None),
                Entry::Number(p.coefficient, None),
                end(p.increase),
                end(p.decrease),
            ]
        });
        page.table(
            "Variable Cells",
            &[
                &[
                    "",
                    "",
                    "Final",
                    "Reduced",
                    "Objective",
                    "Allowable",
                    "Allowable",
                ],
                &[
                    "Cell",
                    "Name",
                    "Value",
                    "Cost",
                    "Coefficient",
                    "Increase",
                    "Decrease",
                ],
            ],
            rows.collect(),
        );
        page.row += 1;
        let compared = answer.rows.iter().map(|&i| &answer.compared[i]);
        let rows: Vec<Vec<Entry>> = compared
            .zip(&s.rows)
            .map(|(c, p)| {
                vec![
                    absolute(CellRange::single(c.cell)).into(),
                    self.solver_label(answer.sheet, c.cell).into(),
                    Entry::Number(c.value.unwrap_or(0.), None),
                    Entry::Number(p.shadow_price, None),
                    Entry::Number(p.right, None),
                    end(p.increase),
                    end(p.decrease),
                ]
            })
            .collect();
        if rows.is_empty() {
            page.text(0, "Constraints", false);
            page.text(1, "NONE", false);
            return;
        }
        page.table(
            "Constraints",
            &[
                &[
                    "",
                    "",
                    "Final",
                    "Shadow",
                    "Constraint",
                    "Allowable",
                    "Allowable",
                ],
                &[
                    "Cell",
                    "Name",
                    "Value",
                    "Price",
                    "R.H. Side",
                    "Increase",
                    "Decrease",
                ],
            ],
            rows,
        );
    }
}

impl Page {
    /// Whether the row belongs to a table, whose texts its columns are as
    /// wide as.
    fn row_is_table(&self, row: u32) -> bool {
        self.looks.iter().any(|(range, patch)| {
            patch.bottom.is_some() && range.start.row == row && range.start.col == 1
        })
    }
}
