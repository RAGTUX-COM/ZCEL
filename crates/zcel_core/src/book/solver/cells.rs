//! Load/Save Model: a model written down a column of cells, as Excel's
//! add-in writes one, and read from them again. The first cell holds the
//! objective (`=MAX($B$1)`, `=MIN($B$1)` or `=$B$1=5`), the second counts
//! the variable cells, then each constraint has a cell that says whether
//! it holds, and two arrays hold the options. All-different constraints
//! come after those, where Excel before 2010, which had none, did not
//! look.

use super::{
    PREFIX, SolverConstraint, SolverModel, SolverRelation, UNLIMITED, absolute, cells_in, number,
};
use crate::book::{Book, CellInput};
use crate::formula::Expr;
use crate::solver::{SolverEngine, SolverGoal, SolverOptions};
use crate::{CellRange, CellRef, SheetId, formula};

/// What Excel says of cells that hold no model.
const NO_MODEL: &str = "The selected range does not hold a Solver model.";

impl Book {
    /// What saves `model` in the cells of `sheet` from `at` down.
    pub fn solver_model_cells(
        &self,
        sheet: SheetId,
        model: &SolverModel,
        at: CellRef,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        let mut texts: Vec<(String, bool)> = Vec::new();
        if let Some(cell) = model.objective {
            let cell = absolute(CellRange::single(cell));
            let text = match model.goal {
                SolverGoal::Max => format!("=MAX({cell})"),
                SolverGoal::Min => format!("=MIN({cell})"),
                SolverGoal::Value(v) => format!("={cell}={}", number(v)),
            };
            texts.push((text, false));
        }
        let cells: Vec<String> = model.variables.iter().map(|r| absolute(*r)).collect();
        texts.push((format!("=COUNT({})", cells.join(",")), false));
        let (last, first): (Vec<_>, Vec<_>) = model
            .constraints
            .iter()
            .partition(|c| c.relation == SolverRelation::AllDifferent);
        texts.extend(first.into_iter().map(written));
        let o = &model.options;
        let flag = |b: bool| if b { "TRUE" } else { "FALSE" }.to_owned();
        let limit = |l: Option<u32>| number(l.map_or(UNLIMITED, f64::from));
        let engine = SolverEngine::ALL.iter().position(|e| *e == model.engine);
        let array = |values: [String; 12]| (format!("={{{}}}", values.join(",")), true);
        texts.push(array([
            limit(o.max_time),
            limit(o.iterations),
            number(o.precision),
            number(o.integer_tolerance),
            flag(model.engine == SolverEngine::Simplex),
            flag(o.show_trials),
            flag(o.scaling),
            "1".to_owned(),
            if o.central { "2" } else { "1" }.to_owned(),
            "1".to_owned(),
            number(o.convergence),
            flag(model.non_negative),
        ]));
        texts.push(array([
            limit(o.max_time),
            limit(o.iterations),
            number(engine.unwrap_or(0) as f64 + 1.),
            number(o.population.into()),
            number(o.seed.into()),
            flag(o.multistart),
            flag(o.require_bounds),
            number(o.mutation),
            limit(o.max_subproblems),
            limit(o.max_feasible),
            flag(o.relaxed),
            number(o.time_without_improvement.into()),
        ]));
        texts.extend(last.into_iter().map(written));
        texts
            .into_iter()
            .zip(at.row..)
            .map(|((text, array), row)| {
                let input = if array {
                    CellInput::Array {
                        formula: text,
                        rows: 1,
                        cols: 1,
                    }
                } else {
                    CellInput::Typed(text)
                };
                (sheet, CellRef::new(row, at.col), input)
            })
            .collect()
    }

    /// The model saved in the cells of `range`.
    pub fn read_solver_model(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> Result<SolverModel, &'static str> {
        if super::count(range) > super::MAX_CELLS {
            return Err(NO_MODEL);
        }
        let mut model = SolverModel::default();
        let (mut counted, mut arrays) = (false, 0);
        for at in cells_in(range) {
            let Some(text) = self.input(sheet, at).filter(|t| !t.is_empty()) else {
                continue;
            };
            let text = text.trim_start_matches("{=").trim_start_matches('=');
            if let Some(values) = text.strip_prefix('{') {
                let values: Vec<&str> = values.trim_end_matches('}').split(',').collect();
                read_options(&mut model, arrays, &values);
                arrays += 1;
                continue;
            }
            let text = text.trim_end_matches('}');
            let inside = |name: &str| {
                let rest = text.strip_prefix(name)?.strip_prefix('(')?;
                rest.strip_suffix(')')
            };
            if !counted {
                if let Some(cells) = inside("COUNT") {
                    model.variables = self.ranges_on(sheet, cells).ok_or(NO_MODEL)?;
                    counted = true;
                    continue;
                }
                let (cell, goal) = if let Some(cell) = inside("MAX") {
                    (cell, SolverGoal::Max)
                } else if let Some(cell) = inside("MIN") {
                    (cell, SolverGoal::Min)
                } else {
                    let (cell, value) = text.split_once('=').ok_or(NO_MODEL)?;
                    let value = value.trim().parse().map_err(|_| NO_MODEL)?;
                    (cell, SolverGoal::Value(value))
                };
                let cell = self.ranges_on(sheet, cell).ok_or(NO_MODEL)?;
                model.objective = cell.first().map(|r| r.start);
                model.goal = goal;
                continue;
            }
            model
                .constraints
                .push(self.read_constraint(sheet, text).ok_or(NO_MODEL)?);
        }
        if counted { Ok(model) } else { Err(NO_MODEL) }
    }

    fn read_constraint(&self, sheet: SheetId, text: &str) -> Option<SolverConstraint> {
        let one = |t: &str| match self.ranges_on(sheet, t)?.as_slice() {
            [range] => Some(*range),
            _ => None,
        };
        let made = |left, relation, right: &str| {
            Some(SolverConstraint {
                left,
                relation,
                right: right.to_owned(),
            })
        };
        // `($A$2=0)+($A$2=1)=1`
        if let Some(rest) = text.strip_prefix('(')
            && let Some((cell, rest)) = rest.split_once("=0)+(")
            && rest == format!("{cell}=1)=1")
        {
            return made(one(cell)?, SolverRelation::Binary, "");
        }
        let (at, sign, relation) = [
            ("<=", SolverRelation::AtMost),
            (">=", SolverRelation::AtLeast),
            ("=", SolverRelation::Equal),
        ]
        .into_iter()
        .filter_map(|(sign, relation)| Some((first_outside_quotes(text, sign)?, sign, relation)))
        .min_by_key(|(at, ..)| *at)?;
        let (left, right) = (text[..at].trim(), text[at + sign.len()..].trim());
        let cells = one(left)?;
        if relation == SolverRelation::Equal {
            if right == format!("INT({left})") {
                return made(cells, SolverRelation::Integer, "");
            }
            if right == format!("COUNT({left})") {
                return made(cells, SolverRelation::AllDifferent, "");
            }
        }
        made(cells, relation, &self.without_sheet(sheet, right))
    }

    /// Why `c` cannot be a constraint of a model with these `variables`,
    /// as far as can be told without solving it.
    pub fn check_solver_constraint(
        &self,
        sheet: SheetId,
        c: &SolverConstraint,
        variables: &[CellRange],
    ) -> Result<(), super::SolverModelError> {
        use super::SolverModelError::{Constraint, NotVariables, TooManyCells};
        let cells = super::count(c.left);
        if cells > super::MAX_CELLS {
            return Err(TooManyCells);
        }
        if c.relation.sense().is_none() {
            let held = |at| variables.iter().any(|r| r.contains(at));
            return if cells_in(c.left).all(held) {
                Ok(())
            } else {
                Err(NotVariables)
            };
        }
        let text = c.right.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        if text.is_empty() {
            return Err(Constraint(0));
        }
        let expr =
            formula::parse_with(text, &|n| self.worksheet_by_name(n)).map_err(|_| Constraint(0))?;
        let target = match &expr {
            Expr::Range(r) | Expr::SheetRef(_, r) => super::count(*r),
            Expr::Name(name) => match self.name_target(sheet, name) {
                Some((_, r)) => super::count(r),
                None if self.name_formula(name, Some(sheet)).is_none() => {
                    return Err(Constraint(0));
                }
                None => 1,
            },
            _ => 1,
        };
        if target == 1 || target == cells {
            Ok(())
        } else {
            Err(Constraint(0))
        }
    }

    /// Whether the sheet has names of Solver's.
    pub fn has_solver_model(&self, sheet: SheetId) -> bool {
        self.names()
            .iter()
            .any(|n| n.scope() == Some(sheet) && n.hidden() && n.name().starts_with(PREFIX))
    }
}

/// A constraint as the formula of its cell, and whether that is an array
/// formula.
fn written(c: &SolverConstraint) -> (String, bool) {
    let left = absolute(c.left);
    let text = match c.relation {
        SolverRelation::Integer => format!("={left}=INT({left})"),
        SolverRelation::Binary => format!("=({left}=0)+({left}=1)=1"),
        SolverRelation::AllDifferent => format!("={left}=COUNT({left})"),
        _ => {
            let sign = match c.relation {
                SolverRelation::AtMost => "<=",
                SolverRelation::AtLeast => ">=",
                _ => "=",
            };
            let right = c.right.trim();
            format!("={left}{sign}{}", right.strip_prefix('=').unwrap_or(right))
        }
    };
    (text, !c.left.is_single())
}

fn first_outside_quotes(text: &str, sign: &str) -> Option<usize> {
    let mut quoted = false;
    text.char_indices().find_map(|(i, c)| {
        quoted ^= c == '\'';
        (!quoted && text[i..].starts_with(sign)).then_some(i)
    })
}

/// Takes the options out of the first or the second array of them.
fn read_options(model: &mut SolverModel, index: usize, values: &[&str]) {
    let value = |i: usize| values.get(i).and_then(|v| v.trim().parse::<f64>().ok());
    let flag = |i: usize, to: &mut bool| match values.get(i).map(|v| v.trim()) {
        Some("TRUE") => *to = true,
        Some("FALSE") => *to = false,
        _ => {}
    };
    let set = |i: usize, to: &mut f64| *to = value(i).filter(|v| *v >= 0.).unwrap_or(*to);
    let whole = |i: usize, to: &mut u32| {
        *to = value(i)
            .filter(|v| (0. ..UNLIMITED).contains(v))
            .map_or(*to, |v| v as u32);
    };
    let limit = |i: usize| {
        value(i)
            .filter(|v| (0. ..UNLIMITED).contains(v))
            .map(|v| v as u32)
    };
    let o: &mut SolverOptions = &mut model.options;
    match index {
        0 => {
            o.max_time = limit(0);
            o.iterations = limit(1);
            set(2, &mut o.precision);
            set(3, &mut o.integer_tolerance);
            let mut linear = false;
            flag(4, &mut linear);
            if linear {
                model.engine = SolverEngine::Simplex;
            }
            flag(5, &mut o.show_trials);
            flag(6, &mut o.scaling);
            o.central = value(8) == Some(2.);
            set(10, &mut o.convergence);
            flag(11, &mut model.non_negative);
        }
        1 => {
            let engine = value(2).and_then(|v| (v as usize).checked_sub(1));
            if let Some(engine) = engine.and_then(|i| SolverEngine::ALL.get(i)) {
                model.engine = *engine;
            }
            whole(3, &mut o.population);
            whole(4, &mut o.seed);
            flag(5, &mut o.multistart);
            flag(6, &mut o.require_bounds);
            set(7, &mut o.mutation);
            o.max_subproblems = limit(8);
            o.max_feasible = limit(9);
            flag(10, &mut o.relaxed);
            whole(11, &mut o.time_without_improvement);
        }
        _ => {}
    }
}
