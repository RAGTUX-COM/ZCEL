//! GRG Nonlinear: a generalised reduced gradient search.
//!
//! At each point the constraints met exactly and the variables at their
//! bounds are the ones held. The variables are split in two: as many
//! *basic* ones as there are constraints held, which follow from the
//! rest, and the rest, along which the objective is made smaller. A step
//! goes along the reduced gradient, bent by what earlier steps told of
//! the curvature (a quasi-Newton estimate of the Lagrangian's, seen
//! through the split), and the basic variables are then put back on the
//! constraints by Newton's method. A held constraint is let go when its
//! multiplier says the objective is better on its other side.
//!
//! A start that breaks constraints is first moved to where they hold, by
//! damped least squares (Levenberg and Marquardt's method) on what is
//! missed; where that comes to rest with something still missed there is
//! no feasible solution near the start, and Excel's answer is the same.
//!
//! Derivatives are differences, forward or central as the options say.

use super::branch::{self, Relaxed};
use super::random::Random;
use super::{Problem, Search, Sense, Solved, SolverResult, Trial, holds, missed};

/// How closely the constraints are kept on the way, relative to their
/// size: closer than the precision asked for, so that an answer is not
/// better for missing one.
const HOLD: f64 = 1e-10;
/// The reduced gradient that counts as none, relative to the objective.
const FLAT: f64 = 1e-6;
/// Steps without a clear improvement before the search has converged:
/// what Excel's Convergence option is about.
const SMALL_STEPS: u32 = 5;
/// How far from the end of a search its curvature is looked at, and how
/// much of it, relative to the objective's size, is more than none.
const LOOK: f64 = 1e-4;
const CURVED: f64 = 1e-3;
/// An objective this many times what it was has no end.
const ENDLESS: f64 = 1e15;
const MAX_STEPS: u32 = 2000;

type Matrix = Vec<Vec<f64>>;

/// The most variables the engine takes: with more, the squares it keeps
/// and the work of one step have no end a user would wait for. Excel's
/// takes 200.
const MAX_VARIABLES: usize = 1000;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn size(x: f64) -> f64 {
    x.abs().max(1.)
}

/// Solves `a * x = b` in place, by elimination with row pivoting; `None`
/// where `a` is singular.
fn solve_square(mut a: Matrix, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-13 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0. {
                let (above, below) = a.split_at_mut(r);
                for (v, p) in below[0][c..].iter_mut().zip(&above[c][c..]) {
                    *v -= f * p;
                }
                b[r] -= f * b[c];
            }
        }
    }
    for c in (0..n).rev() {
        let rest: f64 = (c + 1..n).map(|k| a[c][k] * b[k]).sum();
        b[c] = (b[c] - rest) / a[c][c];
    }
    Some(b)
}

/// The model's slopes at a point: of the objective, and of left less
/// right of every row.
struct Slopes {
    objective: Vec<f64>,
    rows: Matrix,
}

struct Grg<'s, 'a, 'b> {
    search: &'s mut Search<'a>,
    lower: &'b [f64],
    upper: &'b [f64],
}

impl Grg<'_, '_, '_> {
    fn slopes(&mut self, x: &[f64], here: &Trial, central: bool) -> Option<Slopes> {
        let (n, m) = (x.len(), here.rows.len());
        let mut slopes = Slopes {
            objective: vec![0.; n],
            rows: vec![vec![0.; n]; m],
        };
        let mut at = x.to_vec();
        for j in 0..n {
            let least = 1.5e-8 * size(x[j]);
            // Central ones look no further than there is room on both
            // sides. At a bound a long look one way would take the far
            // side of a narrow dip for a slope up from here; it is taken
            // where a short one sees none, to come off the top of a hill.
            let room = (x[j] - self.lower[j]).min(self.upper[j] - x[j]);
            let long = 6e-6 * size(x[j]);
            let both = central && room >= least;
            let looks = match (central, both) {
                (true, true) => vec![long.min(room)],
                (true, false) => vec![least, long],
                _ => vec![least],
            };
            for (look, h) in looks.into_iter().enumerate() {
                if look > 0 && slopes.objective[j].abs() * size(x[j]) > FLAT * size(here.objective)
                {
                    break;
                }
                let mut side = |grg: &mut Self, h: f64| {
                    let v = x[j] + h;
                    if v < self_lower(grg, j) || v > self_upper(grg, j) {
                        return None;
                    }
                    at[j] = v;
                    let t = grg.search.at(&at);
                    at[j] = x[j];
                    t.map(|t| (v - x[j], t))
                };
                let right = side(self, h);
                let left = if both || right.is_none() {
                    side(self, -h)
                } else {
                    None
                };
                let mut set = |a: &Trial, b: &Trial, gap: f64| {
                    slopes.objective[j] = (a.objective - b.objective) / gap;
                    for i in 0..m {
                        let rise = (a.rows[i].0 - b.rows[i].0) - (a.rows[i].1 - b.rows[i].1);
                        slopes.rows[i][j] = rise / gap;
                    }
                };
                match (right, left) {
                    (Some((h, r)), Some((g, l))) => set(&r, &l, h - g),
                    (Some((h, t)), None) | (None, Some((h, t))) => set(&t, here, h),
                    // Held between two bounds, it does not move anyway.
                    (None, None) if self.lower[j] == self.upper[j] => {}
                    // The long look only adds to the short one.
                    (None, None) if look > 0 => {}
                    (None, None) => return None,
                }
            }
        }
        Some(slopes)
    }

    fn at_lower(&self, x: &[f64], j: usize) -> bool {
        x[j] - self.lower[j] <= 1e-12 * size(x[j])
    }

    fn at_upper(&self, x: &[f64], j: usize) -> bool {
        self.upper[j] - x[j] <= 1e-12 * size(x[j])
    }

    /// Moves `x` to where the constraints hold, or to where they are
    /// missed least nearby.
    fn repair(&mut self, x: &mut Vec<f64>, here: &mut Trial) -> Result<bool, SolverResult> {
        let rows = self.search.rows.clone();
        let miss = |t: &Trial| -> Vec<f64> {
            rows.iter()
                .zip(&t.rows)
                .map(|(s, r)| {
                    let m = missed(*s, *r) / size(r.1);
                    if *s == Sense::AtLeast || (*s == Sense::Equal && r.0 < r.1) {
                        -m
                    } else {
                        m
                    }
                })
                .collect()
        };
        let n = x.len();
        let mut damping = 1e-3;
        for _ in 0..300 {
            let v = miss(here);
            let total = dot(&v, &v);
            if v.iter().all(|v| v.abs() <= HOLD) {
                return Ok(true);
            }
            if !self.search.step() {
                return Err(self.search.ended.unwrap_or(SolverResult::Stopped));
            }
            let slopes = self.slopes(x, here, true).ok_or(SolverResult::ErrorValue)?;
            let broken: Vec<usize> = (0..v.len()).filter(|&i| v[i] != 0.).collect();
            let scale: Vec<f64> = here.rows.iter().map(|r| size(r.1)).collect();
            let pull: Vec<f64> = (0..n)
                .map(|j| {
                    broken
                        .iter()
                        .map(|&i| slopes.rows[i][j] / scale[i] * v[i])
                        .sum()
                })
                .collect();
            let free: Vec<usize> = (0..n)
                .filter(|&j| {
                    !(self.at_lower(x, j) && pull[j] > 0. || self.at_upper(x, j) && pull[j] < 0.)
                })
                .collect();
            let mut moved = false;
            for _ in 0..40 {
                let mut a = vec![vec![0.; free.len()]; free.len()];
                for (r, &j) in free.iter().enumerate() {
                    for (c, &k) in free.iter().enumerate() {
                        a[r][c] = broken
                            .iter()
                            .map(|&i| slopes.rows[i][j] * slopes.rows[i][k] / scale[i] / scale[i])
                            .sum();
                    }
                    a[r][r] += damping * a[r][r].max(1e-9);
                }
                let b = free.iter().map(|&j| -pull[j]).collect();
                let Some(p) = solve_square(a, b) else {
                    damping *= 10.;
                    continue;
                };
                let mut next = x.clone();
                for (&j, p) in free.iter().zip(&p) {
                    next[j] = (x[j] + p).clamp(self.lower[j], self.upper[j]);
                }
                if let Some(t) = self.search.at(&next) {
                    let w = miss(&t);
                    if dot(&w, &w) < total * (1. - 1e-9) {
                        *x = next;
                        *here = t;
                        damping = (damping / 10.).max(1e-15);
                        moved = true;
                        break;
                    }
                }
                damping *= 10.;
                if damping > 1e15 {
                    break;
                }
            }
            damping = damping.min(1e3);
            if !moved {
                break;
            }
        }
        Ok(holds(&rows, &here.rows, self.search.options.precision))
    }

    /// Puts the basic variables of `x` back on the rows held, each to be
    /// at the gap `aim` says. False where Newton's method does not get
    /// there.
    fn restore(&mut self, split: &Split, x: &mut [f64], aim: &[f64]) -> Option<Trial> {
        let mut last = f64::INFINITY;
        for _ in 0..12 {
            let t = self.search.at(x)?;
            let off: Vec<f64> = split
                .rows
                .iter()
                .zip(aim)
                .map(|(&i, aim)| t.rows[i].0 - t.rows[i].1 - aim)
                .collect();
            let worst = split
                .rows
                .iter()
                .zip(&off)
                .map(|(&i, o)| o.abs() / size(t.rows[i].1))
                .fold(0., f64::max);
            if worst <= HOLD * 0.1 {
                return Some(t);
            }
            // It gets no closer: as close as arithmetic comes, or lost.
            if worst >= last * 0.5 {
                return (worst <= HOLD).then_some(t);
            }
            last = worst;
            for (r, &j) in split.basic.iter().enumerate() {
                x[j] -= dot(&split.inverse[r], &off);
            }
        }
        None
    }

    /// How far outside the variables and rows are, past their tolerance:
    /// 0 when all is well.
    fn outside(&self, x: &[f64], t: &Trial) -> bool {
        (0..x.len()).any(|j| {
            x[j] < self.lower[j] - 1e-12 * size(self.lower[j])
                || x[j] > self.upper[j] + 1e-12 * size(self.upper[j])
        }) || !holds(&self.search.rows, &t.rows, HOLD)
    }

    /// How the objective curves along variable `j`, seen from `far` times
    /// its size on either side.
    fn curve(&mut self, x: &[f64], here: &Trial, j: usize, far: f64) -> Option<f64> {
        let h = far * size(x[j]);
        let mut at = x.to_vec();
        let mut side = |v: f64| {
            at[j] = v;
            self.search.at(&at).map(|t| t.objective)
        };
        let (right, left) = (side(x[j] + h)?, side(x[j] - h)?);
        Some((right + left - 2. * here.objective) / (h * h))
    }

    /// Whether forward differences, all the user asked for, would still
    /// show a slope at the best point `x`: the objective is curved there
    /// and nothing holds it. Excel then says that the search converged,
    /// not that a solution was found, for it does not see the slope end.
    /// Where a constraint or a bound holds the optimum, the objective is
    /// flat to the second order, or at a kink, it says found.
    fn seems_sloped(&mut self, x: &[f64], here: &Trial, slopes: &Slopes) -> bool {
        let n = x.len();
        let steepest = (0..n)
            .map(|j| slopes.objective[j].abs() * size(x[j]))
            .fold(0., f64::max);
        let senses = &self.search.rows;
        if steepest > FLAT * size(here.objective) || senses.contains(&Sense::Equal) {
            return false;
        }
        (0..n).any(|j| {
            let near = self.curve(x, here, j, LOOK);
            let (Some(near), Some(far)) = (near, self.curve(x, here, j, 2. * LOOK)) else {
                return false;
            };
            let enough = CURVED * size(here.objective) / (size(x[j]) * size(x[j]));
            // A kink curves the more the nearer one looks.
            near > enough && near < 1.5 * far
        })
    }

    fn run(&mut self, start: &[f64]) -> Relaxed {
        let n = start.len();
        let mut x: Vec<f64> = (0..n)
            .map(|j| start[j].clamp(self.lower[j], self.upper[j]))
            .collect();
        let Some(mut here) = self.search.at(&x) else {
            return Relaxed::Ended(self.search.ended.unwrap_or(SolverResult::ErrorValue), x);
        };
        match self.repair(&mut x, &mut here) {
            Err(result) => return Relaxed::Ended(result, x),
            Ok(false) => return Relaxed::Infeasible(x),
            Ok(true) => {}
        }
        let precision_central = self.search.options.central;
        let mut central = precision_central;
        let began = size(here.objective);
        let convergence = self.search.options.convergence;
        let mut bend = identity(n);
        let mut fresh = true;
        let mut small = 0;
        let mut converged = false;
        let mut idle = 0;
        let mut slopes = match self.slopes(&x, &here, central) {
            Some(s) => s,
            None => return Relaxed::Ended(SolverResult::ErrorValue, x),
        };
        let done = |result, x: Vec<f64>, here: &Trial| Relaxed::Solved {
            x,
            objective: here.objective,
            result,
        };
        for _ in 0..MAX_STEPS {
            if !self.search.step() {
                let result = self.search.ended.unwrap_or(SolverResult::Stopped);
                return Relaxed::Ended(result, x);
            }
            self.search.better(here.objective);
            // Of a small objective less counts, down to a thousandth.
            let flat = FLAT * here.objective.abs().max(1e-3);
            let Some(way) = self.direction(&x, &here, &slopes, &bend, flat) else {
                // Stopped, or out of time, while it looked for one.
                if let Some(result) = self.search.ended {
                    return Relaxed::Ended(result, x);
                }
                if !central {
                    // As good as forward differences can tell; central
                    // ones have the last word.
                    central = true;
                    match self.slopes(&x, &here, true) {
                        Some(s) => slopes = s,
                        None => return Relaxed::Ended(SolverResult::ErrorValue, x),
                    }
                    continue;
                }
                let moved = x != start;
                let result = if converged
                    || !precision_central && moved && self.seems_sloped(&x, &here, &slopes)
                {
                    SolverResult::Converged
                } else {
                    SolverResult::Found
                };
                return done(result, x, &here);
            };
            let Some((next, t)) = self.go(&x, &here, &way, fresh) else {
                if !fresh {
                    bend = identity(n);
                    fresh = true;
                    continue;
                }
                if !central {
                    central = true;
                    match self.slopes(&x, &here, true) {
                        Some(s) => slopes = s,
                        None => return Relaxed::Ended(SolverResult::ErrorValue, x),
                    }
                    continue;
                }
                let result = if converged || small > 0 {
                    SolverResult::Converged
                } else {
                    SolverResult::CannotImprove
                };
                return done(result, x, &here);
            };
            if t.objective < -ENDLESS * began {
                return Relaxed::Ended(SolverResult::Unbounded, next);
            }
            let gain = here.objective - t.objective;
            small = if gain <= convergence * size(here.objective) {
                small + 1
            } else {
                0
            };
            converged |= small >= SMALL_STEPS;
            // It has converged as Excel would have it; what follows only
            // makes the answer better, while it does.
            idle = if gain <= 1e-10 * here.objective.abs() + 1e-300 {
                idle + 1
            } else {
                0
            };
            let Some(new) = self.slopes(&next, &t, central) else {
                return Relaxed::Ended(SolverResult::ErrorValue, next);
            };
            learn(&mut bend, &x, &next, &slopes, &new, &way, fresh);
            fresh = false;
            (x, here, slopes) = (next, t, new);
            if idle >= 4 {
                return done(SolverResult::Converged, x, &here);
            }
        }
        done(SolverResult::Converged, x, &here)
    }

    /// Where to go from `x`, or `None` at a point no direction improves,
    /// or when the search was ended meanwhile: among hundreds of variables
    /// this is long work without a trial, in which it looks up.
    fn direction(
        &mut self,
        x: &[f64],
        here: &Trial,
        slopes: &Slopes,
        bend: &Matrix,
        flat: f64,
    ) -> Option<Way> {
        let n = x.len();
        let senses = self.search.rows.clone();
        let gaps: Vec<f64> = here.rows.iter().map(|r| r.0 - r.1).collect();
        let met: Vec<usize> = (0..senses.len())
            .filter(|&i| senses[i] == Sense::Equal || gaps[i].abs() <= 1e-8 * size(here.rows[i].1))
            .collect();
        let mut held: Vec<bool> = (0..n)
            .map(|j| self.at_lower(x, j) || self.at_upper(x, j))
            .collect();
        // Rows let go because the objective is better off them.
        let mut off: Vec<usize> = Vec::new();
        for round in 0..4 * (n + met.len()) + 8 {
            self.search.look_up();
            if self.search.ended.is_some() {
                return None;
            }
            let rows: Vec<usize> = met.iter().copied().filter(|i| !off.contains(i)).collect();
            let split = Split::new(self, x, slopes, &rows, &held);
            // The multipliers of the rows held, and what is left of the
            // objective's slope.
            let price: Vec<f64> = (0..split.rows.len())
                .map(|c| {
                    split
                        .basic
                        .iter()
                        .enumerate()
                        .map(|(r, &j)| slopes.objective[j] * split.inverse[r][c])
                        .sum()
                })
                .collect();
            let reduced: Vec<f64> = (0..n)
                .map(|j| {
                    let rows = split.rows.iter().zip(&price);
                    slopes.objective[j] - rows.map(|(&i, p)| p * slopes.rows[i][j]).sum::<f64>()
                })
                .collect();
            // The step along which the free variables move, first with
            // everything held staying held.
            let free: Vec<usize> = (0..n)
                .filter(|j| {
                    !held[*j] && !split.basic.contains(j) && self.lower[*j] < self.upper[*j]
                })
                .collect();
            let steep = free
                .iter()
                .map(|&j| reduced[j].abs() * size(x[j]))
                .fold(0., f64::max);
            if steep <= flat {
                // Nothing left to gain here: is anything held that should
                // not be? The worst is let go, or the first that helps
                // once there is a danger of going round.
                let mut wrong: Vec<(f64, Result<usize, usize>)> = Vec::new();
                for j in (0..n).filter(|&j| held[j] && self.lower[j] < self.upper[j]) {
                    if split.basic.contains(&j) {
                        continue;
                    }
                    let gain = if self.at_lower(x, j) {
                        -reduced[j]
                    } else {
                        reduced[j]
                    } * size(x[j]);
                    if gain > flat {
                        wrong.push((gain, Ok(j)));
                    }
                }
                for (&i, p) in split.rows.iter().zip(&price) {
                    let gain = match senses[i] {
                        Sense::AtMost => *p,
                        Sense::AtLeast => -*p,
                        Sense::Equal => continue,
                    } * size(here.rows[i].1);
                    if gain > flat {
                        wrong.push((gain, Err(i)));
                    }
                }
                let worst = if round > n + met.len() {
                    wrong.first().copied()
                } else {
                    wrong.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))
                };
                match worst?.1 {
                    Ok(j) => held[j] = false,
                    Err(i) => off.push(i),
                }
                continue;
            }
            // Each free variable's move with what the basic ones do.
            let along: Vec<Vec<f64>> = free
                .iter()
                .map(|&j| {
                    let mut z = vec![0.; n];
                    z[j] = 1.;
                    let push: Vec<f64> = split.rows.iter().map(|&i| slopes.rows[i][j]).collect();
                    for (r, &b) in split.basic.iter().enumerate() {
                        z[b] = -dot(&split.inverse[r], &push);
                    }
                    z
                })
                .collect();
            let k = free.len();
            let mut bent: Vec<Vec<f64>> = Vec::with_capacity(k);
            for z in &along {
                bent.push(bend.iter().map(|row| dot(row, z)).collect());
                self.search.look_up();
            }
            let mut a: Matrix = Vec::with_capacity(k);
            for z in &along {
                a.push(bent.iter().map(|b| dot(z, b)).collect());
                self.search.look_up();
            }
            if self.search.ended.is_some() {
                return None;
            }
            let top = (0..k).map(|i| a[i][i]).fold(0., f64::max);
            for (i, row) in a.iter_mut().enumerate() {
                row[i] += 1e-12 * top;
            }
            let slope: Vec<f64> = free.iter().map(|&j| -reduced[j]).collect();
            let mut p = solve_square(a, slope.clone()).unwrap_or_else(|| slope.clone());
            if dot(&p, &slope) <= 1e-12 * dot(&slope, &slope).sqrt() * dot(&p, &p).sqrt() {
                p = slope.clone();
            }
            let mut step = vec![0.; n];
            for (z, p) in along.iter().zip(&p) {
                for (s, z) in step.iter_mut().zip(z) {
                    *s += p * z;
                }
            }
            // What was let go, or is basic at its bound, may be in the way
            // after all: it is held again.
            let small = 1e-12 * step.iter().fold(0f64, |a, s| a.max(s.abs()));
            let blocked = (0..n).find(|&j| {
                !held[j]
                    && (self.at_lower(x, j) && step[j] < -small
                        || self.at_upper(x, j) && step[j] > small)
            });
            let crossed = met.iter().copied().find(|&i| {
                if split.rows.contains(&i) || senses[i] == Sense::Equal {
                    return false;
                }
                let rate = dot(&slopes.rows[i], &step);
                let least = 1e-9 * dot(&step, &step).sqrt();
                match senses[i] {
                    Sense::AtMost => rate > least,
                    _ => rate < -least,
                }
            });
            match (blocked, crossed) {
                (Some(j), _) => held[j] = true,
                (None, Some(i)) if off.contains(&i) => off.retain(|&o| o != i),
                // A row that depends on the others here; nothing more can
                // be done about it than to go as far as it lets.
                (None, _) => {
                    let falls = dot(&slopes.objective, &step);
                    return (falls < 0.).then_some(Way {
                        step,
                        falls,
                        split,
                        price,
                    });
                }
            }
        }
        None
    }

    /// Goes along `way` as far as it pays: the point reached, or `None`
    /// where no step improves.
    fn go(&mut self, x: &[f64], here: &Trial, way: &Way, fresh: bool) -> Option<(Vec<f64>, Trial)> {
        let n = x.len();
        let aim: Vec<f64> = way
            .split
            .rows
            .iter()
            .map(|&i| match self.search.rows[i] {
                Sense::Equal => 0.,
                _ => here.rows[i].0 - here.rows[i].1,
            })
            .collect();
        // Until a variable that is not basic comes to its bound.
        let mut most = f64::INFINITY;
        for j in (0..n).filter(|j| !way.split.basic.contains(j)) {
            let s = way.step[j];
            if s > 0. {
                most = most.min((self.upper[j] - x[j]) / s);
            } else if s < 0. {
                most = most.min((self.lower[j] - x[j]) / s);
            }
        }
        if most <= 0. {
            return None;
        }
        let place = |grg: &mut Self, far: f64| -> Option<(Vec<f64>, Trial)> {
            let mut at: Vec<f64> = (0..n).map(|j| x[j] + far * way.step[j]).collect();
            for j in (0..n).filter(|j| !way.split.basic.contains(j)) {
                at[j] = at[j].clamp(grg.lower[j], grg.upper[j]);
            }
            let t = grg.restore(&way.split, &mut at, &aim)?;
            Some((at, t))
        };
        let longest = way
            .step
            .iter()
            .zip(x)
            .map(|(s, x)| s.abs() / size(*x))
            .fold(0., f64::max);
        // Without a notion of the curvature a step of a tenth of the
        // variables' size is a start.
        let mut far: f64 = if fresh { 0.1 / longest } else { 1. };
        far = far.min(most);
        let mut best: Option<(f64, Vec<f64>, Trial)> = None;
        for _ in 0..60 {
            if far * longest < 1e-15 || self.search.ended.is_some() {
                break;
            }
            let Some((mut at, mut t)) = place(self, far) else {
                far *= 0.25;
                continue;
            };
            let mut stopped = far >= most;
            if self.outside(&at, &t) {
                // Back to where the first of them is just met.
                let (mut inside, mut beyond) = (0., far);
                let mut found = None;
                for _ in 0..80 {
                    let middle = 0.5 * (inside + beyond);
                    if middle <= inside || middle >= beyond {
                        break;
                    }
                    match place(self, middle) {
                        Some((a, t)) if !self.outside(&a, &t) => {
                            let near = self.touches(&a, &t, x, here);
                            inside = middle;
                            found = Some((a, t));
                            if near {
                                break;
                            }
                        }
                        _ => beyond = middle,
                    }
                    if (beyond - inside) * longest < 1e-14 {
                        break;
                    }
                }
                let Some((a, b)) = found else {
                    return best.map(|b| (b.1, b.2));
                };
                (far, at, t) = (inside, a, b);
                for j in 0..n {
                    at[j] = at[j].clamp(self.lower[j], self.upper[j]);
                }
                stopped = true;
            }
            let change = t.objective - here.objective;
            if change <= 1e-4 * far * way.falls && change < 0. {
                let better = best.as_ref().is_none_or(|b| t.objective < b.2.objective);
                if !better {
                    break;
                }
                // Further still, while the fall is as steep as it began.
                let steep = change <= 0.7 * far * way.falls || fresh;
                best = Some((far, at, t));
                let unbounded = best
                    .as_ref()
                    .is_some_and(|b| b.2.objective < -ENDLESS * size(here.objective));
                if stopped || !steep || unbounded {
                    break;
                }
                far = (far * if fresh { 4. } else { 2. }).min(most);
                continue;
            }
            if best.is_some() {
                // Between the best and here there may be better, near the
                // bottom of the parabola through what is known.
                break;
            }
            let curve = 2. * (change - far * way.falls);
            let bottom = if curve > 0. {
                -way.falls * far * far / curve
            } else {
                0.5 * far
            };
            far = bottom.clamp(0.1 * far, 0.5 * far);
        }
        let (far, at, t) = best?;
        // One look at the parabola's bottom, worth it on a first step.
        if fresh {
            let change = t.objective - here.objective;
            let curve = 2. * (change - far * way.falls);
            let bottom = -way.falls * far * far / curve;
            if curve > 0.
                && bottom < 0.9 * far
                && let Some((a, b)) = place(self, bottom)
                && !self.outside(&a, &b)
                && b.objective < t.objective
            {
                return Some((a, b));
            }
        }
        Some((at, t))
    }

    /// Whether a bound or row that did not hold `x` holds `at`.
    fn touches(&self, at: &[f64], t: &Trial, x: &[f64], here: &Trial) -> bool {
        (0..at.len()).any(|j| {
            self.at_lower(at, j) && !self.at_lower(x, j)
                || self.at_upper(at, j) && !self.at_upper(x, j)
        }) || (0..t.rows.len()).any(|i| {
            let near = |r: (f64, f64)| (r.0 - r.1).abs() <= 1e-9 * size(r.1);
            self.search.rows[i] != Sense::Equal && near(t.rows[i]) && !near(here.rows[i])
        })
    }
}

fn self_lower(grg: &Grg, j: usize) -> f64 {
    grg.lower[j]
}

fn self_upper(grg: &Grg, j: usize) -> f64 {
    grg.upper[j]
}

fn identity(n: usize) -> Matrix {
    (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1. } else { 0. }).collect())
        .collect()
}

/// A direction, how fast the objective falls along it, and the split it
/// was found with.
struct Way {
    step: Vec<f64>,
    falls: f64,
    split: Split,
    price: Vec<f64>,
}

/// The rows held and the basic variables that follow from the others.
struct Split {
    /// The rows held, less any that depend on the others.
    rows: Vec<usize>,
    basic: Vec<usize>,
    /// The inverse of the rows' slopes along the basic variables: a row
    /// for each basic variable.
    inverse: Matrix,
}

impl Split {
    fn new(grg: &Grg, x: &[f64], slopes: &Slopes, rows: &[usize], held: &[bool]) -> Self {
        let n = x.len();
        // The room a variable has: one near a bound soon comes to it.
        let room: Vec<f64> = (0..n)
            .map(|j| {
                let gap = (x[j] - grg.lower[j]).min(grg.upper[j] - x[j]);
                (gap / size(x[j])).clamp(1e-3, 1.)
            })
            .collect();
        let mut left: Vec<(usize, Vec<f64>)> =
            rows.iter().map(|&i| (i, slopes.rows[i].clone())).collect();
        let largest: Vec<f64> = left
            .iter()
            .map(|(_, r)| r.iter().fold(0f64, |a, v| a.max(v.abs())))
            .collect();
        let mut size_of: Vec<f64> = largest;
        let (mut kept, mut basic) = (Vec::new(), Vec::new());
        loop {
            let mut best: Option<(f64, usize, usize)> = None;
            for (r, (_, row)) in left.iter().enumerate() {
                for j in (0..n).filter(|&j| !held[j] && !basic.contains(&j)) {
                    if row[j].abs() <= 1e-9 * size_of[r] || size_of[r] == 0. {
                        continue;
                    }
                    let worth = row[j].abs() / size_of[r] * room[j];
                    if best.is_none_or(|b| worth > b.0) {
                        best = Some((worth, r, j));
                    }
                }
            }
            let Some((_, r, j)) = best else { break };
            let (i, pivot) = left.swap_remove(r);
            size_of.swap_remove(r);
            for (_, row) in &mut left {
                let f = row[j] / pivot[j];
                for (v, p) in row.iter_mut().zip(&pivot) {
                    *v -= f * p;
                }
                row[j] = 0.;
            }
            kept.push(i);
            basic.push(j);
        }
        let k = kept.len();
        // The inverse, a column at a time.
        let mut inverse = vec![vec![0.; k]; k];
        for c in 0..k {
            let a = kept
                .iter()
                .map(|&i| basic.iter().map(|&j| slopes.rows[i][j]).collect())
                .collect();
            let unit = (0..k).map(|i| if i == c { 1. } else { 0. }).collect();
            let Some(column) = solve_square(a, unit) else {
                return Self {
                    rows: Vec::new(),
                    basic: Vec::new(),
                    inverse: Vec::new(),
                };
            };
            for (row, v) in inverse.iter_mut().zip(column) {
                row[c] = v;
            }
        }
        Self {
            rows: kept,
            basic,
            inverse,
        }
    }
}

/// Bends the estimate of the Lagrangian's curvature to what a step
/// showed (the BFGS formula, damped as Powell does so that it stays
/// positive).
fn learn(
    bend: &mut Matrix,
    x: &[f64],
    next: &[f64],
    old: &Slopes,
    new: &Slopes,
    way: &Way,
    fresh: bool,
) {
    let n = x.len();
    let s: Vec<f64> = (0..n).map(|j| next[j] - x[j]).collect();
    let along = |slopes: &Slopes, j: usize| {
        let rows = way.split.rows.iter().zip(&way.price);
        slopes.objective[j] - rows.map(|(&i, p)| p * slopes.rows[i][j]).sum::<f64>()
    };
    let mut y: Vec<f64> = (0..n).map(|j| along(new, j) - along(old, j)).collect();
    let (ss, sy, yy) = (dot(&s, &s), dot(&s, &y), dot(&y, &y));
    if ss == 0. {
        return;
    }
    if fresh && sy > 1e-12 * (ss * yy).sqrt() {
        // The first step tells the size of the curvature.
        for (i, row) in bend.iter_mut().enumerate() {
            row[i] = yy / sy;
        }
    }
    let bs: Vec<f64> = bend.iter().map(|row| dot(row, &s)).collect();
    let sbs = dot(&s, &bs);
    let mut sy = sy;
    if sy < 0.2 * sbs {
        let part = 0.8 * sbs / (sbs - sy);
        for (y, b) in y.iter_mut().zip(&bs) {
            *y = part * *y + (1. - part) * b;
        }
        sy = dot(&s, &y);
    }
    if !(sy > 0. && sbs > 0.) {
        return;
    }
    for i in 0..n {
        for j in 0..n {
            bend[i][j] += y[i] * y[j] / sy - bs[i] * bs[j] / sbs;
        }
    }
}

/// The most local searches of a multistart.
const MAX_SEARCHES: usize = 30;

pub(super) fn solve(search: &mut Search, problem: &Problem) -> Solved {
    // The search keeps a square of the variables, several times over.
    if problem.start.len() > MAX_VARIABLES {
        return solved(SolverResult::TooLarge, problem.start.clone());
    }
    let mut relax = |search: &mut Search, lower: &[f64], upper: &[f64], from: &[f64]| {
        Grg {
            search,
            lower,
            upper,
        }
        .run(from)
    };
    if branch::is_whole(problem, search.options.relaxed) {
        // An error where the variables start ends it, as without them.
        return if search.at(&problem.start).is_some() {
            branch::solve(search, problem, &mut relax)
        } else {
            solved(SolverResult::ErrorValue, problem.start.clone())
        };
    }
    if search.options.multistart {
        return from_many_places(search, problem);
    }
    let end = relax(search, &problem.lower, &problem.upper, &problem.start);
    match end {
        Relaxed::Solved { x, result, .. } | Relaxed::Ended(result, x) => solved(result, x),
        Relaxed::Infeasible(x) => solved(SolverResult::Infeasible, x),
    }
}

fn solved(result: SolverResult, x: Vec<f64>) -> Solved {
    Solved {
        result,
        x,
        iterations: 0,
        subproblems: 0,
        sensitivity: None,
    }
}

/// Multistart: places at random between the bounds, and a search from
/// each of the most promising ones that is not near where another ended.
fn from_many_places(search: &mut Search, problem: &Problem) -> Solved {
    let n = problem.start.len();
    let bounded = (0..n).all(|j| problem.lower[j].is_finite() && problem.upper[j].is_finite());
    if search.options.require_bounds && !bounded {
        return solved(SolverResult::BoundsNeeded, problem.start.clone());
    }
    let between = |j: usize| {
        let reach = 100. * size(problem.start[j]);
        match (problem.lower[j].is_finite(), problem.upper[j].is_finite()) {
            (true, true) => (problem.lower[j], problem.upper[j]),
            (true, false) => (problem.lower[j], problem.lower[j] + reach),
            (false, true) => (problem.upper[j] - reach, problem.upper[j]),
            (false, false) => (-reach, reach),
        }
    };
    let mut random = Random::new(search.options.seed);
    let mut places = Vec::new();
    for _ in 0..search.options.population.max(10) {
        let x: Vec<f64> = (0..n)
            .map(|j| {
                let (low, high) = between(j);
                random.between(low, high)
            })
            .collect();
        if let Some(t) = search.at(&x) {
            let miss: f64 = search
                .rows
                .iter()
                .zip(&t.rows)
                .map(|(s, r)| missed(*s, *r) / size(r.1))
                .sum();
            places.push((miss, t.objective, x));
        }
    }
    places.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut starts = vec![problem.start.clone()];
    starts.extend(places.into_iter().map(|p| p.2));
    let apart = |a: &[f64], b: &[f64]| {
        (0..n)
            .map(|j| {
                let (low, high) = between(j);
                (a[j] - b[j]).abs() / (high - low).max(1e-300)
            })
            .fold(0., f64::max)
    };
    let mut best: Option<(f64, Vec<f64>)> = None;
    // Where searches began and ended: a start near one ends there too.
    let mut seen: Vec<Vec<f64>> = Vec::new();
    let mut first = None;
    let mut searches = 0;
    for from in starts {
        if searches >= MAX_SEARCHES || search.ended.is_some() {
            break;
        }
        if seen.iter().any(|s| apart(s, &from) < 0.02) {
            continue;
        }
        searches += 1;
        search.progress.subproblems += 1;
        let end = Grg {
            search,
            lower: &problem.lower,
            upper: &problem.upper,
        }
        .run(&from);
        seen.push(from);
        match end {
            Relaxed::Solved { x, objective, .. } => {
                seen.push(x.clone());
                if best.as_ref().is_none_or(|b| objective < b.0) {
                    best = Some((objective, x));
                }
            }
            Relaxed::Infeasible(x) => {
                first.get_or_insert((SolverResult::Infeasible, x));
            }
            Relaxed::Ended(SolverResult::Unbounded, x) => {
                return solved(SolverResult::Unbounded, x);
            }
            Relaxed::Ended(result, x) => {
                first.get_or_insert((result, x));
            }
        }
    }
    match (best, search.ended, first) {
        (Some((_, x)), Some(result), _) => solved(result, x),
        (Some((_, x)), None, _) => solved(SolverResult::Probably, x),
        (None, _, Some((result, x))) => solved(result, x),
        (None, ended, None) => solved(
            ended.unwrap_or(SolverResult::ErrorValue),
            problem.start.clone(),
        ),
    }
}
