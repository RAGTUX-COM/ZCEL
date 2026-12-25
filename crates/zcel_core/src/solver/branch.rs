//! Branch and bound: whole numbers and all-different groups met by
//! solving the model without them, then again with a variable that came
//! out in between kept below or above, and so on. What cannot beat the
//! best solution found by more than the integer tolerance is not looked
//! into.

use super::{Problem, Search, Solved, SolverResult};

/// How far from a whole number still counts as one.
const WHOLE: f64 = 1e-6;

/// The model solved between bounds, whole numbers left out of account.
pub(super) enum Relaxed {
    Solved {
        x: Vec<f64>,
        objective: f64,
        result: SolverResult,
    },
    Infeasible(Vec<f64>),
    /// Anything that ends the whole search.
    Ended(SolverResult, Vec<f64>),
}

struct Node {
    lower: Vec<f64>,
    upper: Vec<f64>,
    /// No solution within is better.
    bound: f64,
    from: Vec<f64>,
}

pub(super) fn is_whole(problem: &Problem, relaxed: bool) -> bool {
    !relaxed && (problem.whole.contains(&true) || !problem.distinct.is_empty())
}

/// Solves a problem between the lower and upper bounds given, from the
/// start given last.
pub(super) type Relax<'a> = dyn FnMut(&mut Search, &[f64], &[f64], &[f64]) -> Relaxed + 'a;

/// Solves `problem` with `relax`, which solves it between other bounds
/// from another start.
pub(super) fn solve(search: &mut Search, problem: &Problem, relax: &mut Relax) -> Solved {
    let tolerance = search.options.integer_tolerance.max(0.);
    let mut open = vec![Node {
        lower: problem.lower.clone(),
        upper: problem.upper.clone(),
        bound: f64::NEG_INFINITY,
        from: problem.start.clone(),
    }];
    let mut best: Option<(f64, Vec<f64>)> = None;
    // Whether something that might have been a little better was left out.
    let mut left_out = false;
    let mut feasible = 0;
    let mut first = None;
    let mut ended = None;
    while !open.is_empty() {
        // Down one branch until there is a solution, then wherever the
        // best one can still be.
        let at = if best.is_some() {
            (0..open.len())
                .min_by(|&a, &b| open[a].bound.total_cmp(&open[b].bound))
                .expect("a node is open")
        } else {
            open.len() - 1
        };
        let node = open.swap_remove(at);
        // Whether nothing within `bound` is better than the best so far, by
        // more than the tolerance and at all.
        let beaten = |bound: f64| {
            let Some((value, _)) = &best else {
                return (false, false);
            };
            let real = 1e-9 * value.abs().max(1.);
            let enough = real.max(tolerance * value.abs());
            (bound >= value - enough, bound >= value - real)
        };
        // The bound is that of the node this one was split from. What is
        // left out for it might be no better in truth: the first is solved
        // to tell.
        let (by_enough, at_all) = beaten(node.bound);
        if at_all || by_enough && left_out {
            continue;
        }
        if search
            .options
            .max_subproblems
            .is_some_and(|n| search.progress.subproblems >= n)
        {
            ended = Some(SolverResult::MaxSubproblems);
            break;
        }
        search.progress.subproblems += 1;
        let (x, objective) = match relax(search, &node.lower, &node.upper, &node.from) {
            Relaxed::Solved { x, objective, .. } => (x, objective),
            Relaxed::Infeasible(x) => {
                first.get_or_insert(x);
                continue;
            }
            Relaxed::Ended(result, x) => {
                first.get_or_insert(x);
                ended = Some(result);
                break;
            }
        };
        first.get_or_insert_with(|| x.clone());
        let (by_enough, at_all) = beaten(objective);
        if by_enough {
            left_out |= !at_all;
            continue;
        }
        let split = |low: Option<(usize, f64)>, high: Option<(usize, f64)>| {
            let mut child = Node {
                lower: node.lower.clone(),
                upper: node.upper.clone(),
                bound: objective,
                from: x.clone(),
            };
            if let Some((i, v)) = low {
                child.upper[i] = child.upper[i].min(v);
            }
            if let Some((i, v)) = high {
                child.lower[i] = child.lower[i].max(v);
            }
            (0..child.lower.len())
                .all(|i| child.lower[i] <= child.upper[i])
                .then(|| {
                    for i in 0..child.from.len() {
                        child.from[i] = child.from[i].clamp(child.lower[i], child.upper[i]);
                    }
                    child
                })
        };
        // The variable furthest from a whole number.
        let between = (0..x.len())
            .filter(|&i| problem.whole[i])
            .map(|i| (i, (x[i] - x[i].round()).abs()))
            .filter(|(_, off)| *off > WHOLE)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = between {
            let floor = x[i].floor();
            let below = split(Some((i, floor)), None);
            let above = split(None, Some((i, floor + 1.)));
            // What is taken last is looked into first: below, as Excel
            // seems to do. Of 27 models with a tolerance that stop where
            // the first good answer is found, 22 end as Excel's do so,
            // and 17 with the nearer side first.
            open.extend([above, below].into_iter().flatten());
            continue;
        }
        let rounded: Vec<f64> = (0..x.len())
            .map(|i| if problem.whole[i] { x[i].round() } else { x[i] })
            .collect();
        // Two of a group that must differ and do not.
        let alike = problem.distinct.iter().find_map(|group| {
            group.iter().enumerate().find_map(|(n, &i)| {
                group[n + 1..]
                    .iter()
                    .find(|&&j| rounded[i] == rounded[j])
                    .map(|&j| (i, j))
            })
        });
        if let Some((i, j)) = alike {
            let v = rounded[i];
            // Either the first is something else, or it is this and the
            // second is something else.
            let same = |low, high| {
                split(low, high).map(|mut child| {
                    child.lower[i] = child.lower[i].max(v);
                    child.upper[i] = child.upper[i].min(v);
                    child
                })
            };
            let children = [
                split(Some((i, v - 1.)), None),
                split(None, Some((i, v + 1.))),
                same(Some((j, v - 1.)), None),
                same(None, Some((j, v + 1.))),
            ];
            open.extend(
                children
                    .into_iter()
                    .flatten()
                    .filter(|c| c.lower[i] <= c.upper[i]),
            );
            continue;
        }
        // A solution. Where rounding moved it, what is not whole is
        // worked out again.
        let mut solution = (objective, rounded.clone());
        if rounded != x && problem.whole.contains(&false) {
            let fix = |bounds: &[f64]| -> Vec<f64> {
                (0..x.len())
                    .map(|i| {
                        if problem.whole[i] {
                            rounded[i]
                        } else {
                            bounds[i]
                        }
                    })
                    .collect()
            };
            if let Relaxed::Solved { x, objective, .. } =
                relax(search, &fix(&node.lower), &fix(&node.upper), &rounded)
            {
                solution = (objective, x);
            }
        }
        if best.as_ref().is_none_or(|b| solution.0 < b.0) {
            search.better(solution.0);
            best = Some(solution);
        }
        feasible += 1;
        if search.options.max_feasible.is_some_and(|n| feasible >= n) && !open.is_empty() {
            ended = Some(SolverResult::MaxFeasible);
            break;
        }
    }
    let result = match (&best, ended) {
        (_, Some(result)) => result,
        (None, None) => SolverResult::Infeasible,
        (Some(_), None) if left_out => SolverResult::WithinTolerance,
        (Some(_), None) => SolverResult::Found,
    };
    Solved {
        result,
        x: best
            .map(|b| b.1)
            .or(first)
            .unwrap_or_else(|| problem.start.clone()),
        iterations: 0,
        subproblems: 0,
        sensitivity: None,
    }
}
