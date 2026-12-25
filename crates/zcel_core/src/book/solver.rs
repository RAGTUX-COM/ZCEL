//! Solver on a sheet (Data > Analyze > Solver): the model Excel keeps in
//! the sheet's hidden names, solved by recalculating a copy of the book.
//!
//! The names are the ones Excel's Solver add-in leaves
//! (`tools/oracle/windows/make-solver.ps1` prints them): `solver_opt` the
//! objective, `solver_adj` the variable cells, `solver_num` how many
//! constraints there are and `solver_lhs1`, `solver_rel1`, `solver_rhs1`
//! the first of them, and one name for each option. Constraints past
//! `solver_num` are leftovers of Excel's and mean nothing. Being names,
//! they follow inserted and deleted lines like any other.
//!
//! [`Book::solver_run`] makes a [`SolverRun`], which holds a copy of the
//! book sharing its cells until they change, so that it can work on
//! another thread. A trial puts the values that differ from the last
//! trial's into the variable cells there and recalculates what reads
//! them, as Goal Seek does.

mod cells;
mod report;

use std::fmt;
use std::time::{Duration, Instant};

use super::names::DefinedName;
use super::{Addr, Book, CellInput, Content};
use crate::formula::{self, Expr};
use crate::solver::{
    self, Model, Problem, Sense, Sensitivity, SolverEngine, SolverGoal, SolverOptions,
    SolverProgress, SolverResult, Trial,
};
use crate::{CellRange, CellRef, CellValue, SheetId, column_name};

pub use report::SolverReport;

/// The prefix of the names a model is kept in.
const PREFIX: &str = "solver_";
/// What Excel writes for an option without a limit.
const UNLIMITED: f64 = 2_147_483_647.;
/// The most cells a constraint or the variables may cover: a whole column
/// is a slip.
const MAX_CELLS: u64 = 20_000;

/// What a constraint asks of its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverRelation {
    AtMost,
    Equal,
    AtLeast,
    Integer,
    Binary,
    AllDifferent,
}

impl SolverRelation {
    /// In the order of the Add Constraint dialog's list, which is that of
    /// the numbers Excel keeps.
    pub const ALL: [Self; 6] = [
        Self::AtMost,
        Self::Equal,
        Self::AtLeast,
        Self::Integer,
        Self::Binary,
        Self::AllDifferent,
    ];

    /// What the dialog's list shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::AtMost => "<=",
            Self::Equal => "=",
            Self::AtLeast => ">=",
            Self::Integer => "int",
            Self::Binary => "bin",
            Self::AllDifferent => "dif",
        }
    }

    /// What stands on the right of a relation that has no right side of
    /// its own.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Integer => Some("integer"),
            Self::Binary => Some("binary"),
            Self::AllDifferent => Some("AllDifferent"),
            _ => None,
        }
    }

    fn number(self) -> usize {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0) + 1
    }

    fn sense(self) -> Option<Sense> {
        match self {
            Self::AtMost => Some(Sense::AtMost),
            Self::Equal => Some(Sense::Equal),
            Self::AtLeast => Some(Sense::AtLeast),
            _ => None,
        }
    }
}

/// One line of the constraint list.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverConstraint {
    pub left: CellRange,
    pub relation: SolverRelation,
    /// A number, a reference or a formula, without its `=`; empty for the
    /// relations that have no right side.
    pub right: String,
}

impl fmt::Display for SolverConstraint {
    /// As the dialog's list has it: `$A$1:$A$3 <= $B$1:$B$3`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let right = self.relation.word().unwrap_or(&self.right);
        let sign = match self.relation {
            SolverRelation::AtMost => "<=",
            SolverRelation::AtLeast => ">=",
            _ => "=",
        };
        write!(f, "{} {sign} {right}", absolute(self.left))
    }
}

/// A sheet's Solver model.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverModel {
    pub objective: Option<CellRef>,
    pub goal: SolverGoal,
    pub variables: Vec<CellRange>,
    pub constraints: Vec<SolverConstraint>,
    pub engine: SolverEngine,
    /// Variables without a lower bound of their own are not below 0.
    pub non_negative: bool,
    pub options: SolverOptions,
}

impl Default for SolverModel {
    /// What the dialog starts with on a sheet without a model.
    fn default() -> Self {
        Self {
            objective: None,
            goal: SolverGoal::Max,
            variables: Vec::new(),
            constraints: Vec::new(),
            engine: SolverEngine::Grg,
            non_negative: true,
            options: SolverOptions::default(),
        }
    }
}

/// Why a model cannot be solved, in Excel's words where it has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SolverModelError {
    /// The objective cell does not hold a formula.
    ObjectiveNotFormula,
    NoVariables,
    /// This variable cell holds a formula, which solving would lose.
    VariableIsFormula(CellRef),
    /// An integer, binary or all-different constraint on other cells than
    /// variables.
    NotVariables,
    /// This constraint's right side is not a number, a reference of the
    /// left's size or a formula.
    Constraint(usize),
    TooManyCells,
    NoSuchSheet,
}

impl fmt::Display for SolverModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ObjectiveNotFormula => "Objective Cell contents must be a formula.",
            Self::NoVariables => "No Variable Cells were specified.",
            Self::VariableIsFormula(at) => {
                return write!(
                    f,
                    "Variable Cell {at} holds a formula. Variable Cells must hold numbers."
                );
            }
            Self::NotVariables => {
                "Integer, binary or alldifferent Constraint Cell Reference must include only \
                 Variable Cells."
            }
            Self::Constraint(_) => {
                "Constraint must be a number, simple reference, or formula with a numeric value."
            }
            Self::TooManyCells => "Too many Variable Cells or Constraints.",
            Self::NoSuchSheet => "That sheet no longer exists",
        })
    }
}

impl std::error::Error for SolverModelError {}

/// A range with `$` on every part.
fn absolute(range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    if range.is_single() {
        cell(range.start)
    } else {
        format!("{}:{}", cell(range.start), cell(range.end))
    }
}

fn cells_in(range: CellRange) -> impl Iterator<Item = CellRef> {
    (range.start.row..=range.end.row)
        .flat_map(move |r| (range.start.col..=range.end.col).map(move |c| CellRef::new(r, c)))
}

fn count(range: CellRange) -> u64 {
    u64::from(range.rows()) * u64::from(range.cols())
}

/// A number as a name's definition has it.
fn number(v: f64) -> String {
    CellValue::Number(v).to_string()
}

impl Book {
    /// The sheet's model, or `None` when it has none.
    pub fn solver_model(&self, sheet: SheetId) -> Option<SolverModel> {
        let text = |name: &str| {
            self.name_formula(&format!("{PREFIX}{name}"), Some(sheet))
                .map(str::trim)
        };
        let value = |name: &str| text(name).and_then(|t| t.parse::<f64>().ok());
        let names = ["opt", "adj", "num", "typ", "eng"];
        if names.iter().all(|n| text(n).is_none()) {
            return None;
        }
        // An option Excel's file does not name is as Excel's reports say
        // it is then, which is not in all as the dialog starts it. But for
        // two, which are as it solves: the reports say an integer
        // tolerance of 1% and central derivatives, and it goes on to the
        // best whole numbers there are and takes forward ones.
        let mut options = SolverOptions {
            central: false,
            scaling: false,
            require_bounds: false,
            integer_tolerance: 0.,
            ..SolverOptions::default()
        };
        let set = |name: &str, to: &mut f64| {
            if let Some(v) = value(name).filter(|v| *v >= 0.) {
                *to = v;
            }
        };
        // Yes is 1 and no is 2, or 0.
        let flag = |name: &str, to: &mut bool| {
            if let Some(v) = value(name) {
                *to = v == 1.;
            }
        };
        let limit = |name: &str| {
            value(name)
                .filter(|v| (0. ..UNLIMITED).contains(v))
                .map(|v| v as u32)
        };
        let whole = |name: &str, to: &mut u32| {
            if let Some(v) = value(name).filter(|v| (0. ..UNLIMITED).contains(v)) {
                *to = v as u32;
            }
        };
        set("pre", &mut options.precision);
        set("cvg", &mut options.convergence);
        set("tol", &mut options.integer_tolerance);
        set("mrt", &mut options.mutation);
        flag("scl", &mut options.scaling);
        flag("sho", &mut options.show_trials);
        flag("rlx", &mut options.relaxed);
        flag("msl", &mut options.multistart);
        flag("rbv", &mut options.require_bounds);
        if let Some(v) = value("drv") {
            options.central = v == 2.;
        }
        options.max_time = limit("tim");
        options.iterations = limit("itr");
        options.max_subproblems = limit("nod");
        options.max_feasible = limit("mip");
        whole("ssz", &mut options.population);
        whole("rsd", &mut options.seed);
        whole("mni", &mut options.time_without_improvement);
        let ranges = |name: &str| {
            text(name)
                .and_then(|t| self.ranges_on(sheet, t))
                .unwrap_or_default()
        };
        // No more than there are names for: a file may say any number.
        let count = value("num").map_or(0., |n| n.clamp(0., self.names().len() as f64));
        let constraints = (1..=count as usize)
            .filter_map(|i| {
                let left = *ranges(&format!("lhs{i}")).first()?;
                let number = value(&format!("rel{i}"))?;
                let relation = *SolverRelation::ALL.get((number as usize).checked_sub(1)?)?;
                let right = match relation.word() {
                    Some(_) => String::new(),
                    None => self.without_sheet(sheet, text(&format!("rhs{i}"))?),
                };
                Some(SolverConstraint {
                    left,
                    relation,
                    right,
                })
            })
            .collect();
        Some(SolverModel {
            objective: ranges("opt").first().map(|r| r.start),
            goal: match value("typ") {
                Some(2.) => SolverGoal::Min,
                Some(3.) => SolverGoal::Value(value("val").unwrap_or(0.)),
                _ => SolverGoal::Max,
            },
            variables: ranges("adj"),
            constraints,
            engine: match value("eng") {
                Some(2.) => SolverEngine::Simplex,
                Some(3.) => SolverEngine::Evolutionary,
                // A model of Excel 2007 or before has no engine but says
                // whether to take the model as linear.
                None if value("lin") == Some(1.) => SolverEngine::Simplex,
                _ => SolverEngine::Grg,
            },
            // Excel lets the variables of a model without the name go below
            // 0; its dialog always leaves the name.
            non_negative: value("neg") == Some(1.),
            options,
        })
    }

    /// The cells of `sheet` that `text`, references with commas between
    /// them, stands for; `None` when one is not a reference to its cells.
    fn ranges_on(&self, sheet: SheetId, text: &str) -> Option<Vec<CellRange>> {
        // In brackets the commas join references, as in a formula.
        let parse = |t: &str| formula::parse_with(t, &|n| self.worksheet_by_name(n));
        let expr = parse(text).or_else(|_| parse(&format!("({text})"))).ok()?;
        let one = |e: &Expr| match e {
            Expr::Ref(at) => Some(CellRange::single(*at)),
            Expr::Range(r) => Some(*r),
            Expr::SheetRef(s, r) if *s == sheet => Some(*r),
            Expr::Name(n) => self
                .name_target(sheet, n)
                .filter(|(s, _)| *s == sheet)
                .map(|(_, r)| r),
            _ => None,
        };
        match &expr {
            Expr::Union(parts) => parts.iter().map(one).collect(),
            e => one(e).map(|r| vec![r]),
        }
    }

    /// A right side as the dialog shows it: a reference to cells of the
    /// sheet itself without the sheet's name.
    fn without_sheet(&self, sheet: SheetId, text: &str) -> String {
        // Excel leaves some names bare that zcel quotes (`Mix`, which could
        // be a column).
        let name = self.sheet_name(sheet);
        let quoted = format!("'{}'!", name.replace('\'', "''"));
        let bare = || text.strip_prefix(name)?.strip_prefix('!');
        match self.ranges_on(sheet, text).as_deref() {
            Some([_]) => text.strip_prefix(&quoted).or_else(bare),
            _ => None,
        }
        .unwrap_or(text)
        .to_owned()
    }

    /// A right side as a name keeps it: with the sheet's name on
    /// references that have none.
    fn with_sheet(&self, sheet: SheetId, text: &str) -> String {
        let text = text.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        formula::qualify_references(text, &formula::quote_sheet_name(self.sheet_name(sheet)))
    }

    /// Keeps `model` in the sheet's hidden names as Excel does, in place
    /// of the one it had; `None` takes the names away. Returns the names
    /// there were, for [`Book::put_solver_names`] to put back.
    pub fn set_solver_model(
        &mut self,
        sheet: SheetId,
        model: Option<&SolverModel>,
    ) -> Vec<DefinedName> {
        let names = model.map_or_else(Vec::new, |m| self.solver_names(sheet, m));
        self.put_solver_names(sheet, names)
    }

    fn solver_names(&self, sheet: SheetId, model: &SolverModel) -> Vec<DefinedName> {
        let on = formula::quote_sheet_name(self.sheet_name(sheet));
        let place = |r: CellRange| format!("{on}!{}", absolute(r));
        let o = &model.options;
        let flag = |b: bool| if b { "1" } else { "2" }.to_owned();
        let limit = |l: Option<u32>| number(l.map_or(UNLIMITED, f64::from));
        let mut names: Vec<(String, String)> = Vec::new();
        let mut put = |name: &str, text: String| names.push((format!("{PREFIX}{name}"), text));
        if !model.variables.is_empty() {
            let cells: Vec<String> = model.variables.iter().map(|r| place(*r)).collect();
            put("adj", cells.join(","));
        }
        put("cvg", number(o.convergence));
        put("drv", if o.central { "2" } else { "1" }.to_owned());
        let engine = SolverEngine::ALL.iter().position(|e| *e == model.engine);
        put("eng", number(engine.unwrap_or(0) as f64 + 1.));
        put("est", "1".to_owned());
        put("itr", limit(o.iterations));
        for (i, c) in model.constraints.iter().enumerate() {
            let i = i + 1;
            put(&format!("lhs{i}"), place(c.left));
            put(&format!("rel{i}"), c.relation.number().to_string());
            let right = match c.relation.word() {
                Some(word) => format!("\"{word}\""),
                None => self.with_sheet(sheet, &c.right),
            };
            put(&format!("rhs{i}"), right);
        }
        put("mip", limit(o.max_feasible));
        put("mni", number(o.time_without_improvement.into()));
        put("mrt", number(o.mutation));
        put("msl", flag(o.multistart));
        put("neg", flag(model.non_negative));
        put("nod", limit(o.max_subproblems));
        put("num", model.constraints.len().to_string());
        put("nwt", "1".to_owned());
        if let Some(at) = model.objective {
            put("opt", place(CellRange::single(at)));
        }
        put("pre", number(o.precision));
        put("rbv", flag(o.require_bounds));
        put("rlx", flag(o.relaxed));
        put("rsd", number(o.seed.into()));
        put("scl", flag(o.scaling));
        put("sho", flag(o.show_trials));
        put("ssz", number(o.population.into()));
        put("tim", limit(o.max_time));
        put("tol", number(o.integer_tolerance));
        let (kind, value) = match model.goal {
            SolverGoal::Max => (1, 0.),
            SolverGoal::Min => (2, 0.),
            SolverGoal::Value(v) => (3, v),
        };
        put("typ", kind.to_string());
        put("val", number(value));
        put("ver", "3".to_owned());
        names
            .into_iter()
            .map(|(name, text)| self.hidden_name(sheet, name, text))
            .collect()
    }

    /// Puts `names` in place of the sheet's Solver names, returning those.
    pub fn put_solver_names(
        &mut self,
        sheet: SheetId,
        names: Vec<DefinedName>,
    ) -> Vec<DefinedName> {
        self.swap_names(sheet, PREFIX, names)
    }

    /// Makes ready to solve `model` on `sheet`, or says why it cannot be.
    pub fn solver_run(
        &self,
        sheet: SheetId,
        model: &SolverModel,
    ) -> Result<SolverRun, SolverModelError> {
        if !self.contains_sheet(sheet) {
            return Err(SolverModelError::NoSuchSheet);
        }
        let mut book = self.clone();
        book.settings.automatic = true;
        book.settings.tables_on_request = false;
        book.calculate_now();
        if let Some(at) = model.objective
            && book
                .cell(Addr { sheet, at })
                .is_none_or(|c| c.formula().is_none())
        {
            return Err(SolverModelError::ObjectiveNotFormula);
        }
        let covered: u64 = model.variables.iter().map(|r| count(*r)).sum();
        let compared: u64 = model.constraints.iter().map(|c| count(c.left)).sum();
        if covered > MAX_CELLS || compared > MAX_CELLS {
            return Err(SolverModelError::TooManyCells);
        }
        let mut variables: Vec<CellRef> = Vec::new();
        for at in model.variables.iter().flat_map(|r| cells_in(*r)) {
            if !variables.contains(&at) {
                variables.push(at);
            }
        }
        if variables.is_empty() {
            return Err(SolverModelError::NoVariables);
        }
        let mut start = Vec::new();
        for &at in &variables {
            start.push(match book.cell(Addr { sheet, at }).map(|c| &c.content) {
                Some(Content::Value(CellValue::Number(n))) => *n,
                None | Some(Content::Value(_) | Content::Rich(_)) => 0.,
                Some(_) => return Err(SolverModelError::VariableIsFormula(at)),
            });
        }
        let n = variables.len();
        let mut run = SolverRun {
            sheet,
            model: model.clone(),
            problem: Problem {
                goal: model.goal,
                start: start.clone(),
                lower: vec![f64::NEG_INFINITY; n],
                upper: vec![f64::INFINITY; n],
                rows: Vec::new(),
                whole: vec![false; n],
                distinct: Vec::new(),
            },
            kinds: vec![None; n],
            compared: Vec::new(),
            rows: Vec::new(),
            conflict: false,
            unbounded: (vec![false; n], vec![false; n]),
            before: start.clone(),
            last: start,
            variables,
            book,
        };
        for (i, c) in model.constraints.iter().enumerate() {
            run.add(i, c)?;
        }
        run.finish_bounds();
        Ok(run)
    }

    /// Solves `model` on `sheet` here and now; the book is not changed.
    pub fn solve(
        &self,
        sheet: SheetId,
        model: &SolverModel,
    ) -> Result<SolverAnswer, SolverModelError> {
        Ok(self.solver_run(sheet, model)?.solve(&mut |_| true))
    }

    /// What puts numbers in cells to their last digit, keeping the format
    /// each cell's input implied.
    pub(super) fn solution_inputs(
        &self,
        sheet: SheetId,
        values: &[(CellRef, f64)],
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        values
            .iter()
            .map(|&(at, value)| {
                let format = self
                    .cell(Addr { sheet, at })
                    .and_then(|c| c.implicit.clone());
                (sheet, at, CellInput::Number { value, format })
            })
            .collect()
    }
}

/// One side of a comparison in the copy that is solved on.
#[derive(Debug, Clone, Copy)]
enum Side {
    Number(f64),
    Cell(Addr),
}

/// One comparison of a constraint: of a cell of its left side.
#[derive(Debug, Clone)]
struct Compared {
    cell: CellRef,
    sense: Sense,
    right: Side,
    /// The right side as a report writes it.
    text: String,
    /// It only bounds a variable, by something that does not vary.
    bound: bool,
}

/// A model ready to be solved, with its own copy of the book.
pub struct SolverRun {
    book: Book,
    sheet: SheetId,
    model: SolverModel,
    variables: Vec<CellRef>,
    problem: Problem,
    kinds: Vec<Option<SolverRelation>>,
    compared: Vec<Compared>,
    /// Those of `compared` that are the problem's rows.
    rows: Vec<usize>,
    /// Bounds leave no room for a binary or all-different variable, or a
    /// constraint's right side is a cell of text or TRUE, for which Excel
    /// has the same message.
    conflict: bool,
    /// The variables with text or TRUE for a lower bound, and those with it
    /// for an upper one: Excel gives such a variable no bound on that side,
    /// whatever other constraints say.
    unbounded: (Vec<bool>, Vec<bool>),
    before: Vec<f64>,
    /// The values the copy's variable cells hold.
    last: Vec<f64>,
}

impl SolverRun {
    fn add(&mut self, index: usize, c: &SolverConstraint) -> Result<(), SolverModelError> {
        let cells: Vec<CellRef> = cells_in(c.left).collect();
        let place = |run: &Self, at: CellRef| run.variables.iter().position(|v| *v == at);
        let Some(sense) = c.relation.sense() else {
            let group: Vec<usize> = cells
                .iter()
                .map(|at| place(self, *at).ok_or(SolverModelError::NotVariables))
                .collect::<Result<_, _>>()?;
            for &j in &group {
                self.kinds[j] = Some(c.relation);
            }
            if c.relation == SolverRelation::AllDifferent {
                self.problem.distinct.push(group);
            }
            return Ok(());
        };
        let bad = SolverModelError::Constraint(index);
        let text = c.right.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        let sides: Vec<(Side, String)> =
            if let Some(CellValue::Number(v)) = CellValue::parse_input(text) {
                vec![(Side::Number(v), text.to_owned()); cells.len()]
            } else {
                let sheet = self.sheet;
                let expr = formula::parse_with(text, &|n| self.book.worksheet_by_name(n))
                    .map_err(|_| bad.clone())?;
                let target = match &expr {
                    Expr::Ref(at) => Some((sheet, CellRange::single(*at))),
                    Expr::Range(r) => Some((sheet, *r)),
                    Expr::SheetRef(s, r) => Some((*s, *r)),
                    Expr::Name(name) => self.book.name_target(sheet, name),
                    _ => None,
                };
                if let Some((on, range)) = target {
                    if count(range) != 1 && count(range) != cells.len() as u64 {
                        return Err(bad);
                    }
                    let mut from: Vec<CellRef> = cells_in(range).collect();
                    if from.len() == 1 {
                        from = vec![from[0]; cells.len()];
                    }
                    let on_name = if on == sheet {
                        String::new()
                    } else {
                        format!("{}!", formula::quote_sheet_name(self.book.sheet_name(on)))
                    };
                    from.into_iter()
                        .map(|at| {
                            let side = Side::Cell(Addr { sheet: on, at });
                            let name = absolute(CellRange::single(at));
                            (side, format!("{on_name}{name}"))
                        })
                        .collect()
                } else {
                    // Worked out in a cell of a sheet of its own.
                    let scratch = self.book.add_sheet(None, None).map_err(|_| bad.clone())?;
                    let at = CellRef::new(0, 0);
                    let input = format!("={}", self.book.with_sheet(sheet, text));
                    self.book.set_input(scratch, at, &input).map_err(|_| bad)?;
                    let side = Side::Cell(Addr { sheet: scratch, at });
                    vec![(side, text.to_owned()); cells.len()]
                }
            };
        for (&cell, (right, text)) in cells.iter().zip(sides) {
            // A variable compared with what is not worked out from
            // anything only has a bound more.
            let fixed = match right {
                Side::Number(v) => Some(v),
                Side::Cell(at) => match self.book.cell(at).map(|c| &c.content) {
                    _ if at.sheet == self.sheet && self.variables.contains(&at.at) => None,
                    None => Some(0.),
                    Some(Content::Value(CellValue::Number(v))) => Some(*v),
                    Some(_) => None,
                },
            };
            // A cell of text or TRUE is no number to compare with.
            let wordy = match right {
                Side::Cell(at) if !(at.sheet == self.sheet && self.variables.contains(&at.at)) => {
                    let held = self.book.get(at.sheet, at.at);
                    matches!(held, Some(CellValue::Text(_) | CellValue::Bool(_)))
                }
                _ => false,
            };
            let variable = place(self, cell);
            let bound = variable.zip(fixed);
            if let (Some(j), true) = (variable, wordy) {
                self.unbounded.0[j] |= sense != Sense::AtMost;
                self.unbounded.1[j] |= sense != Sense::AtLeast;
            } else if let Some((j, v)) = bound {
                if sense != Sense::AtMost {
                    self.problem.lower[j] = self.problem.lower[j].max(v);
                }
                if sense != Sense::AtLeast {
                    self.problem.upper[j] = self.problem.upper[j].min(v);
                }
            } else {
                self.conflict |= wordy;
                self.rows.push(self.compared.len());
                self.problem.rows.push(sense);
            }
            self.compared.push(Compared {
                cell,
                sense,
                right,
                text,
                bound: bound.is_some() || (wordy && variable.is_some()),
            });
        }
        Ok(())
    }

    fn finish_bounds(&mut self) {
        let problem = &mut self.problem;
        for j in 0..self.kinds.len() {
            if self.unbounded.0[j] {
                problem.lower[j] = f64::NEG_INFINITY;
            }
            if self.unbounded.1[j] {
                problem.upper[j] = f64::INFINITY;
            }
        }
        for (j, kind) in self.kinds.iter().enumerate() {
            let (low, high) = match kind {
                Some(SolverRelation::Binary) => (0., 1.),
                Some(SolverRelation::AllDifferent) => {
                    let group = problem.distinct.iter().find(|g| g.contains(&j));
                    (1., group.map_or(1., |g| g.len() as f64))
                }
                Some(_) => {
                    problem.whole[j] = true;
                    if self.model.non_negative && problem.lower[j].is_infinite() {
                        problem.lower[j] = 0.;
                    }
                    continue;
                }
                None => {
                    if self.model.non_negative && problem.lower[j].is_infinite() {
                        problem.lower[j] = 0.;
                    }
                    continue;
                }
            };
            problem.whole[j] = true;
            if self.model.options.relaxed && *kind == Some(SolverRelation::AllDifferent) {
                continue;
            }
            problem.lower[j] = problem.lower[j].max(low);
            problem.upper[j] = problem.upper[j].min(high);
            self.conflict |= problem.lower[j] > problem.upper[j]
                || (*kind == Some(SolverRelation::AllDifferent)
                    && (problem.lower[j] > low || problem.upper[j] < high));
        }
    }

    fn read(&self, at: Addr) -> Option<f64> {
        match self.book.get(at.sheet, at.at) {
            None => Some(0.),
            Some(CellValue::Number(v)) => Some(*v),
            Some(_) => None,
        }
    }

    fn side(&self, side: Side) -> Option<f64> {
        match side {
            Side::Number(v) => Some(v),
            Side::Cell(at) => self.read(at),
        }
    }

    fn set(&mut self, x: &[f64]) {
        let mut changed = Vec::new();
        for (j, &v) in x.iter().enumerate() {
            if v.to_bits() != self.last[j].to_bits() {
                let addr = Addr {
                    sheet: self.sheet,
                    at: self.variables[j],
                };
                self.book.store_number(addr, v, None);
                self.last[j] = v;
                changed.push(addr);
            }
        }
        if !changed.is_empty() {
            self.book.recalculate(&changed);
        }
    }

    fn objective(&self) -> Option<f64> {
        match self.model.objective {
            None => Some(0.),
            Some(at) => match self.book.get(self.sheet, at) {
                Some(CellValue::Number(v)) => Some(*v),
                _ => None,
            },
        }
    }

    /// Solves the model. `go_on` hears how it goes a few times a second
    /// and ends it by giving false.
    pub fn solve(mut self, go_on: &mut dyn FnMut(SolverProgress) -> bool) -> SolverAnswer {
        let began = Instant::now();
        let before = self.objective();
        let (problem, engine) = (self.problem.clone(), self.model.engine);
        let options = self.model.options.clone();
        let solved = if self.conflict {
            solver::Solved {
                result: SolverResult::BoundsConflict,
                x: self.before.clone(),
                iterations: 0,
                subproblems: 0,
                sensitivity: None,
            }
        } else {
            let mut trials = Trials {
                run: &mut self,
                go_on,
            };
            solver::solve(&mut trials, &problem, engine, &options)
        };
        self.set(&solved.x);
        let compared = self
            .compared
            .iter()
            .map(|c| SolverComparison {
                cell: c.cell,
                sense: c.sense,
                right: c.text.clone(),
                value: self.read(Addr {
                    sheet: self.sheet,
                    at: c.cell,
                }),
                limit: self.side(c.right),
                bound: c.bound,
            })
            .collect();
        SolverAnswer {
            result: solved.result,
            iterations: solved.iterations,
            subproblems: solved.subproblems,
            took: began.elapsed(),
            objective: self.model.objective.map(|_| (before, self.objective())),
            variables: (0..self.variables.len())
                .map(|j| SolvedVariable {
                    cell: self.variables[j],
                    before: self.before[j],
                    value: solved.x[j],
                    kind: self.kinds[j],
                })
                .collect(),
            compared,
            rows: self.rows,
            sensitivity: solved.sensitivity,
            sheet: self.sheet,
            model: self.model,
        }
    }
}

struct Trials<'a, 'b> {
    run: &'a mut SolverRun,
    go_on: &'b mut dyn FnMut(SolverProgress) -> bool,
}

impl Model for Trials<'_, '_> {
    fn trial(&mut self, x: &[f64]) -> Option<Trial> {
        self.run.set(x);
        let run = &*self.run;
        let rows = run
            .rows
            .iter()
            .map(|&i| {
                let c = &run.compared[i];
                let left = run.read(Addr {
                    sheet: run.sheet,
                    at: c.cell,
                })?;
                Some((left, run.side(c.right)?))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Trial {
            objective: run.objective()?,
            rows,
        })
    }

    fn go_on(&mut self, progress: SolverProgress) -> bool {
        (self.go_on)(progress)
    }
}

/// A variable cell with what it held and what solving gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolvedVariable {
    pub cell: CellRef,
    pub before: f64,
    pub value: f64,
    /// The integer, binary or all-different constraint on it.
    pub kind: Option<SolverRelation>,
}

/// One cell of a constraint's left side with what it is compared to, at
/// the solution.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverComparison {
    pub cell: CellRef,
    pub sense: Sense,
    /// The right side as written.
    pub right: String,
    pub value: Option<f64>,
    pub limit: Option<f64>,
    /// It is a bound on a variable.
    pub bound: bool,
}

/// What solving came to: for the results dialog, the cells and the
/// reports.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverAnswer {
    pub sheet: SheetId,
    pub model: SolverModel,
    pub result: SolverResult,
    pub iterations: u32,
    pub subproblems: u32,
    pub took: Duration,
    /// The objective before and after, where it is a number.
    pub objective: Option<(Option<f64>, Option<f64>)>,
    pub variables: Vec<SolvedVariable>,
    pub compared: Vec<SolverComparison>,
    /// Those of `compared` that are not bounds, in the order of the
    /// prices of `sensitivity`.
    pub rows: Vec<usize>,
    pub sensitivity: Option<Sensitivity>,
}

impl SolverAnswer {
    /// The variable cells with the values solving gives them.
    pub fn values(&self) -> Vec<(CellRef, f64)> {
        self.variables.iter().map(|v| (v.cell, v.value)).collect()
    }
}

#[cfg(test)]
mod tests;
