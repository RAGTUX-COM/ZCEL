//! Solver's engines (Data > Analyze > Solver): the values of some
//! variables that make an objective largest, smallest or a given number
//! while constraints hold.
//!
//! What is here knows nothing of workbooks. A [`Problem`] says how the
//! variables are bounded and related, and a [`Model`] gives the objective
//! and both sides of every constraint for trial values;
//! `book/solver.rs` makes both from a sheet, by recalculating it. The
//! engines are Excel's three:
//!
//! - Simplex LP (`simplex.rs`): the coefficients are read off the model by
//!   trying each variable, the model is tried elsewhere to see that it is
//!   linear, and a bounded simplex finds the optimum;
//! - GRG Nonlinear (`grg.rs`): a generalised reduced gradient search from
//!   the values the variables start with, or from many places (multistart);
//! - Evolutionary (`evolutionary.rs`): a population of trial solutions
//!   crossed and changed at random, for models that are not smooth.
//!
//! Integer, binary and all-different constraints are met by branch and
//! bound over the first two (`branch.rs`), and directly by the third.
//! The outcomes are Excel's, by the numbers `SolverSolve` returns; the
//! answers are held against Excel's in `tests/solver_oracle.rs`.

mod branch;
mod evolutionary;
mod grg;
mod random;
mod simplex;

use std::time::{Duration, Instant};

pub use simplex::{RowPrice, Sensitivity, VariablePrice};

/// What is wanted of the objective.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SolverGoal {
    #[default]
    Max,
    Min,
    /// Making it this number.
    Value(f64),
}

/// The solving method, in the order of Excel's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SolverEngine {
    #[default]
    Grg,
    Simplex,
    Evolutionary,
}

impl SolverEngine {
    pub const ALL: [Self; 3] = [Self::Grg, Self::Simplex, Self::Evolutionary];

    /// The name Excel's list and reports give it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Grg => "GRG Nonlinear",
            Self::Simplex => "Simplex LP",
            Self::Evolutionary => "Evolutionary",
        }
    }
}

/// How the two sides of a constraint compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sense {
    AtMost,
    Equal,
    AtLeast,
}

/// The options of Solver, as its Options dialog has them; the defaults
/// are the dialog's.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverOptions {
    /// How far a constraint may be missed, relative to its right side.
    pub precision: f64,
    /// Whether the engines scale what they work with.
    pub scaling: bool,
    pub show_trials: bool,
    /// Integer constraints are left out ("Solve Without Integer
    /// Constraints").
    pub relaxed: bool,
    /// How far from the best possible an integer solution may be, as a
    /// part of it (0.01 is the dialog's 1%).
    pub integer_tolerance: f64,
    /// Seconds; `None` for no limit, here and in the next three.
    pub max_time: Option<u32>,
    pub iterations: Option<u32>,
    pub max_subproblems: Option<u32>,
    pub max_feasible: Option<u32>,
    pub convergence: f64,
    /// Central differences rather than forward ones.
    pub central: bool,
    pub multistart: bool,
    pub population: u32,
    pub seed: u32,
    pub require_bounds: bool,
    pub mutation: f64,
    /// Seconds the Evolutionary engine goes on without improvement.
    pub time_without_improvement: u32,
}

impl Default for SolverOptions {
    fn default() -> Self {
        Self {
            precision: 1e-6,
            scaling: true,
            show_trials: false,
            relaxed: false,
            integer_tolerance: 0.01,
            max_time: None,
            iterations: None,
            max_subproblems: None,
            max_feasible: None,
            convergence: 1e-4,
            central: true,
            multistart: false,
            population: 100,
            seed: 0,
            require_bounds: true,
            mutation: 0.075,
            time_without_improvement: 30,
        }
    }
}

/// How solving ended, by Excel's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverResult {
    Found,
    Converged,
    CannotImprove,
    MaxIterations,
    Unbounded,
    Infeasible,
    Stopped,
    NotLinear,
    TooLarge,
    ErrorValue,
    MaxTime,
    BadModel,
    WithinTolerance,
    MaxFeasible,
    MaxSubproblems,
    Probably,
    BoundsNeeded,
    BoundsConflict,
    NoRoom,
}

impl SolverResult {
    /// The number Excel's `SolverSolve` returns for it.
    pub fn code(self) -> u32 {
        match self {
            Self::Found => 0,
            Self::Converged => 1,
            Self::CannotImprove => 2,
            Self::MaxIterations => 3,
            Self::Unbounded => 4,
            Self::Infeasible => 5,
            Self::Stopped => 6,
            Self::NotLinear => 7,
            Self::TooLarge => 8,
            Self::ErrorValue => 9,
            Self::MaxTime => 10,
            Self::BadModel => 13,
            Self::WithinTolerance => 14,
            Self::MaxFeasible => 15,
            Self::MaxSubproblems => 16,
            Self::Probably => 17,
            Self::BoundsNeeded => 18,
            Self::BoundsConflict => 19,
            Self::NoRoom => 20,
        }
    }

    /// What the Solver Results dialog says.
    pub fn message(self) -> &'static str {
        match self {
            Self::Found => {
                "Solver found a solution. All Constraints and optimality conditions are satisfied."
            }
            Self::Converged => {
                "Solver has converged to the current solution. All Constraints are satisfied."
            }
            Self::CannotImprove => {
                "Solver cannot improve the current solution. All Constraints are satisfied."
            }
            Self::MaxIterations => "Stop chosen when the maximum iteration limit was reached.",
            Self::Unbounded => "The Objective Cell values do not converge.",
            Self::Infeasible => "Solver could not find a feasible solution.",
            Self::Stopped => "Solver stopped at user's request.",
            Self::NotLinear => {
                "The linearity conditions required by this LP Solver are not satisfied."
            }
            Self::TooLarge => "The problem is too large for Solver to handle.",
            Self::ErrorValue => {
                "Solver encountered an error value in the Objective Cell or a Constraint cell."
            }
            Self::MaxTime => "Stop chosen when the maximum time limit was reached.",
            Self::BadModel => {
                "Error in model. Please verify that all cells and constraints are valid."
            }
            Self::WithinTolerance => {
                "Solver found an integer solution within tolerance. All Constraints are satisfied."
            }
            Self::MaxFeasible => {
                "Stop chosen when the maximum number of feasible solutions was reached."
            }
            Self::MaxSubproblems => {
                "Stop chosen when the maximum number of subproblems was reached."
            }
            Self::Probably => "Solver converged in probability to a global solution.",
            Self::BoundsNeeded => "All variables must have both upper and lower bounds.",
            Self::BoundsConflict => {
                "Variable bounds conflict in binary or alldifferent constraint."
            }
            Self::NoRoom => "Lower and upper bounds on variables allow no feasible solution.",
        }
    }

    /// Whether the values left are a solution, one the reports of a
    /// solution can be made of.
    pub fn is_solution(self) -> bool {
        matches!(
            self,
            Self::Found
                | Self::Converged
                | Self::CannotImprove
                | Self::WithinTolerance
                | Self::Probably
        )
    }
}

/// What the model gives for some values of the variables.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trial {
    /// 0 for a model without an objective.
    pub objective: f64,
    /// The left and right side of every constraint of [`Problem::rows`].
    pub rows: Vec<(f64, f64)>,
}

/// What an engine tells of itself while it works.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SolverProgress {
    pub iterations: u32,
    pub subproblems: u32,
    /// The best objective so far.
    pub objective: Option<f64>,
}

/// The objective and constraints as functions of the variables.
pub trait Model {
    /// `None` when one of them has no numeric value there.
    fn trial(&mut self, x: &[f64]) -> Option<Trial>;

    /// Called now and then; false ends the search.
    fn go_on(&mut self, progress: SolverProgress) -> bool {
        let _ = progress;
        true
    }
}

/// The variables and how they are bound.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Problem {
    pub goal: SolverGoal,
    pub start: Vec<f64>,
    /// Infinite where there is no bound.
    pub lower: Vec<f64>,
    pub upper: Vec<f64>,
    pub rows: Vec<Sense>,
    pub whole: Vec<bool>,
    /// Groups of variables that must be 1 to the group's size in some
    /// order.
    pub distinct: Vec<Vec<usize>>,
}

/// What solving came to.
#[derive(Debug, Clone, PartialEq)]
pub struct Solved {
    pub result: SolverResult,
    pub x: Vec<f64>,
    pub iterations: u32,
    pub subproblems: u32,
    /// Prices and ranges, of a linear model without integer constraints
    /// that was solved.
    pub sensitivity: Option<Sensitivity>,
}

/// How far a constraint is missed; 0 when it holds.
fn missed(sense: Sense, (left, right): (f64, f64)) -> f64 {
    match sense {
        Sense::AtMost => (left - right).max(0.),
        Sense::AtLeast => (right - left).max(0.),
        Sense::Equal => (left - right).abs(),
    }
}

/// Whether the constraints hold to the precision asked for.
fn holds(senses: &[Sense], rows: &[(f64, f64)], precision: f64) -> bool {
    senses
        .iter()
        .zip(rows)
        .all(|(s, r)| missed(*s, *r) <= precision * r.1.abs().max(1.))
}

/// The model as an engine sees it: the objective to be made small, a goal
/// of a value turned into a constraint, and trials, time and the wish to
/// stop kept count of.
struct Search<'a> {
    model: &'a mut dyn Model,
    options: &'a SolverOptions,
    sign: f64,
    target: Option<f64>,
    /// The senses, those of the added rows last.
    rows: Vec<Sense>,
    /// Groups whose sum is that of 1 to their size, added as rows.
    sums: Vec<Vec<usize>>,
    started: Instant,
    progress: SolverProgress,
    /// Why the search has to end, once it has to.
    ended: Option<SolverResult>,
    /// When [`Model::go_on`] was last asked.
    asked: Option<Instant>,
}

impl<'a> Search<'a> {
    fn new(
        model: &'a mut dyn Model,
        problem: &Problem,
        options: &'a SolverOptions,
        linking: bool,
    ) -> Self {
        let mut rows = problem.rows.clone();
        let target = match problem.goal {
            SolverGoal::Value(v) if linking => Some(v),
            _ => None,
        };
        rows.extend(target.map(|_| Sense::Equal));
        let sums = if linking && !options.relaxed {
            problem.distinct.clone()
        } else {
            Vec::new()
        };
        rows.extend(sums.iter().map(|_| Sense::Equal));
        let now = Instant::now();
        Self {
            model,
            options,
            sign: if problem.goal == SolverGoal::Max {
                -1.
            } else {
                1.
            },
            target,
            rows,
            sums,
            started: now,
            progress: SolverProgress::default(),
            ended: None,
            asked: None,
        }
    }

    fn at(&mut self, x: &[f64]) -> Option<Trial> {
        self.look_up();
        let mut t = self.model.trial(x)?;
        if !t.objective.is_finite()
            || t.rows
                .iter()
                .any(|(a, b)| !(a.is_finite() && b.is_finite()))
        {
            return None;
        }
        if let Some(v) = self.target {
            t.rows.push((t.objective, v));
            t.objective = 0.;
        }
        for group in &self.sums {
            let n = group.len() as f64;
            let sum = group.iter().map(|&i| x[i]).sum();
            t.rows.push((sum, n * (n + 1.) / 2.));
        }
        t.objective *= self.sign;
        Some(t)
    }

    /// Asks, a few times a second, whether to go on, and minds the time.
    fn look_up(&mut self) {
        let now = Instant::now();
        let lately = |asked| now.duration_since(asked) < Duration::from_millis(50);
        if self.ended.is_some() || self.asked.is_some_and(lately) {
            return;
        }
        self.asked = Some(now);
        if !self.model.go_on(self.progress) {
            self.ended = Some(SolverResult::Stopped);
        } else if self
            .options
            .max_time
            .is_some_and(|t| now.duration_since(self.started) >= Duration::from_secs(t.into()))
        {
            self.ended = Some(SolverResult::MaxTime);
        }
    }

    /// Counts an iteration; false when the search has to end.
    fn step(&mut self) -> bool {
        self.look_up();
        if self.ended.is_none()
            && self
                .options
                .iterations
                .is_some_and(|n| self.progress.iterations >= n)
        {
            self.ended = Some(SolverResult::MaxIterations);
        }
        if self.ended.is_some() {
            return false;
        }
        self.progress.iterations += 1;
        true
    }

    /// Notes a better solution, for who watches.
    fn better(&mut self, objective: f64) {
        self.progress.objective = Some(self.sign * objective);
    }
}

/// Solves `problem` with `engine`.
pub fn solve(
    model: &mut dyn Model,
    problem: &Problem,
    engine: SolverEngine,
    options: &SolverOptions,
) -> Solved {
    let mut problem = problem.clone();
    let ended = |result| Solved {
        result,
        x: problem.start.clone(),
        iterations: 0,
        subproblems: 0,
        sensitivity: None,
    };
    let n = problem.start.len();
    if n == 0 {
        return ended(SolverResult::BadModel);
    }
    if (0..n).any(|i| problem.lower[i] > problem.upper[i]) {
        return ended(SolverResult::NoRoom);
    }
    if options.relaxed {
        problem.whole = vec![false; n];
    }
    for i in (0..n).filter(|&i| problem.whole[i]) {
        // Bounds between whole numbers allow no more than the numbers do.
        problem.lower[i] = (problem.lower[i] - 1e-9).ceil();
        problem.upper[i] = (problem.upper[i] + 1e-9).floor();
        if problem.lower[i] > problem.upper[i] {
            return ended(SolverResult::Infeasible);
        }
    }
    for i in 0..n {
        problem.start[i] = problem.start[i].clamp(problem.lower[i], problem.upper[i]);
    }
    let mut search = Search::new(
        model,
        &problem,
        options,
        engine != SolverEngine::Evolutionary,
    );
    let mut solved = match engine {
        SolverEngine::Simplex => simplex::solve(&mut search, &problem),
        SolverEngine::Grg => grg::solve(&mut search, &problem),
        SolverEngine::Evolutionary => evolutionary::solve(&mut search, &problem),
    };
    solved.iterations = search.progress.iterations;
    solved.subproblems = search.progress.subproblems;
    for v in &mut solved.x {
        // The last digits of a sum of many products are noise: a value
        // that is a whole number but for them is that number.
        let near = v.round();
        if *v != near && (*v - near).abs() <= 1e-11 * near.abs().max(1.) {
            *v = near;
        }
        // No cell shows a minus before a zero.
        *v += 0.;
    }
    solved
}

#[cfg(test)]
mod tests;
