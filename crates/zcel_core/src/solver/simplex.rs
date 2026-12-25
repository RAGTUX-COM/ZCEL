//! Simplex LP: the coefficients of a linear model found by trying it, a
//! simplex over variables with bounds, and the prices and ranges its
//! last tableau gives for the Sensitivity report.
//!
//! The simplex keeps every constraint as an equation with a slack
//! variable that is bounded as the constraint compares, so a constraint
//! that does not hold is a basic variable out of its bounds, and the
//! first phase makes the sum of those distances small. The tableau is
//! dense: Excel's Solver stops at 200 variables and 100 constraints, and
//! a branch and bound starts it afresh each time.

use super::branch::{self, Relaxed};
use super::{Problem, Search, Sense, Solved, SolverResult, Trial, holds, random::Random};

/// How small a pivot may be, and how small counts as nothing.
const PIVOT: f64 = 1e-9;
const EPS: f64 = 1e-9;
/// More cells than this and the tableau does not fit.
const MAX_CELLS: usize = 50_000_000;

/// What the Sensitivity report says of a linear model's solution.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sensitivity {
    pub variables: Vec<VariablePrice>,
    /// In the order of the problem's rows.
    pub rows: Vec<RowPrice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VariablePrice {
    pub reduced_cost: f64,
    pub coefficient: f64,
    /// How far the coefficient may go up and down with the solution
    /// staying the best; infinite where it does not matter.
    pub increase: f64,
    pub decrease: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RowPrice {
    pub shadow_price: f64,
    /// The constraint's right side, all that does not vary moved there.
    pub right: f64,
    /// How far the right side may move with the price staying the same.
    pub increase: f64,
    pub decrease: f64,
}

/// A linear model: make `cost * x` small with `a * x` compared to `b`.
struct Linear {
    a: Vec<Vec<f64>>,
    b: Vec<f64>,
    rows: Vec<Sense>,
    cost: Vec<f64>,
    constant: f64,
}

/// Reads the coefficients off the model by trying each variable a unit
/// away from a base.
fn read_linear(search: &mut Search, start: &[f64]) -> Option<Linear> {
    let n = start.len();
    let zero = vec![0.; n];
    // From zero the coefficients come out exact where they can be.
    let (base, at_base) = match search.at(&zero) {
        Some(t) => (zero, t),
        None => (start.to_vec(), search.at(start)?),
    };
    let m = at_base.rows.len();
    let mut linear = Linear {
        a: vec![vec![0.; n]; m],
        b: Vec::new(),
        rows: search.rows.clone(),
        cost: vec![0.; n],
        constant: 0.,
    };
    let gap = |r: (f64, f64)| r.0 - r.1;
    let mut x = base.clone();
    for j in 0..n {
        x[j] += 1.;
        let t = search.at(&x)?;
        x[j] = base[j];
        linear.cost[j] = t.objective - at_base.objective;
        for i in 0..m {
            let moved = gap(t.rows[i]) - gap(at_base.rows[i]);
            let size = t.rows[i].0.abs().max(t.rows[i].1.abs());
            // What the subtraction leaves of a constant is not a
            // coefficient.
            if moved.abs() > 1e-15 * size {
                linear.a[i][j] = moved;
            }
        }
    }
    let along = |row: &[f64]| row.iter().zip(&base).map(|(a, x)| a * x).sum::<f64>();
    linear.b = (0..m)
        .map(|i| along(&linear.a[i]) - gap(at_base.rows[i]))
        .collect();
    linear.constant = at_base.objective - along(&linear.cost);
    Some(linear)
}

impl Linear {
    /// Whether the model gives at `x` what its coefficients say.
    fn agrees(&self, x: &[f64], trial: &Trial) -> bool {
        let close = |row: &[f64], constant: f64, real: f64, size: f64| {
            let (mut sum, mut reach) = (constant, constant.abs().max(size).max(1.));
            for (a, x) in row.iter().zip(x) {
                sum += a * x;
                reach = reach.max((a * x).abs());
            }
            (sum - real).abs() <= 1e-6 * reach
        };
        close(&self.cost, self.constant, trial.objective, 0.)
            && self
                .a
                .iter()
                .zip(&self.b)
                .zip(&trial.rows)
                .all(|((row, b), (left, right))| close(row, -b, left - right, left.abs()))
    }
}

/// Where a variable is that is not in the basis.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Basic,
    Lower,
    Upper,
    /// Without bounds, resting at 0.
    Free,
}

enum Ended {
    Best,
    Infeasible,
    Unbounded,
    Stopped,
}

/// The simplex's working table over the variables and, after them, a
/// slack for every row.
struct Tableau {
    /// A row for every basic variable; the last entry is the right side.
    t: Vec<Vec<f64>>,
    basis: Vec<usize>,
    place: Vec<Place>,
    lower: Vec<f64>,
    upper: Vec<f64>,
    cost: Vec<f64>,
    /// What the rows and columns were divided by.
    row_scale: Vec<f64>,
    col_scale: Vec<f64>,
    n: usize,
}

impl Tableau {
    fn new(linear: &Linear, lower: &[f64], upper: &[f64], scaling: bool) -> Self {
        let (m, n) = (linear.a.len(), linear.cost.len());
        let mut row_scale = vec![1.; m];
        let mut col_scale = vec![1.; n];
        if scaling {
            // Twice over: each row's and column's largest and smallest
            // coefficients brought to either side of 1.
            for _ in 0..2 {
                for i in 0..m {
                    let sizes = (0..n).map(|j| linear.a[i][j].abs() / col_scale[j]);
                    row_scale[i] = middle(sizes);
                }
                for j in 0..n {
                    let sizes = (0..m).map(|i| linear.a[i][j].abs() / row_scale[i]);
                    col_scale[j] = middle(sizes);
                }
            }
        }
        let mut t = vec![vec![0.; n + m + 1]; m];
        for i in 0..m {
            for j in 0..n {
                t[i][j] = linear.a[i][j] / row_scale[i] / col_scale[j];
            }
            t[i][n + i] = 1.;
            t[i][n + m] = linear.b[i] / row_scale[i];
        }
        let slack = |s: &Sense| match s {
            Sense::AtMost => (0., f64::INFINITY),
            Sense::Equal => (0., 0.),
            Sense::AtLeast => (f64::NEG_INFINITY, 0.),
        };
        let mut lows: Vec<f64> = (0..n).map(|j| lower[j] * col_scale[j]).collect();
        let mut highs: Vec<f64> = (0..n).map(|j| upper[j] * col_scale[j]).collect();
        lows.extend(linear.rows.iter().map(|s| slack(s).0));
        highs.extend(linear.rows.iter().map(|s| slack(s).1));
        let place = (0..n)
            .map(|j| match (lows[j].is_finite(), highs[j].is_finite()) {
                (true, true) if highs[j].abs() < lows[j].abs() => Place::Upper,
                (true, _) => Place::Lower,
                (false, true) => Place::Upper,
                (false, false) => Place::Free,
            })
            .chain((0..m).map(|_| Place::Basic))
            .collect();
        let mut cost: Vec<f64> = (0..n).map(|j| linear.cost[j] / col_scale[j]).collect();
        cost.resize(n + m, 0.);
        Self {
            t,
            basis: (n..n + m).collect(),
            place,
            lower: lows,
            upper: highs,
            cost,
            row_scale,
            col_scale,
            n,
        }
    }

    fn rests_at(&self, j: usize) -> f64 {
        match self.place[j] {
            Place::Lower => self.lower[j],
            Place::Upper => self.upper[j],
            Place::Free | Place::Basic => 0.,
        }
    }

    /// The basic variables' values, by row.
    fn values(&self) -> Vec<f64> {
        let last = self.place.len();
        let resting: Vec<(usize, f64)> = (0..last)
            .filter(|&j| self.place[j] != Place::Basic)
            .map(|j| (j, self.rests_at(j)))
            .filter(|(_, v)| *v != 0.)
            .collect();
        self.t
            .iter()
            .map(|row| row[last] - resting.iter().map(|&(j, v)| row[j] * v).sum::<f64>())
            .collect()
    }

    fn feasibility(&self, j: usize) -> f64 {
        let bound = |b: f64| if b.is_finite() { b.abs() } else { 0. };
        EPS * bound(self.lower[j]).max(bound(self.upper[j])).max(1.)
    }

    /// What each variable's going up a unit adds to a cost by row.
    fn reduced(&self, cost: &dyn Fn(usize) -> f64, basic: &[f64]) -> Vec<f64> {
        let mut d: Vec<f64> = (0..self.place.len()).map(cost).collect();
        for (row, c) in self.t.iter().zip(basic) {
            if *c != 0. {
                for (d, a) in d.iter_mut().zip(row) {
                    *d -= c * a;
                }
            }
        }
        d
    }

    fn pivot(&mut self, r: usize, q: usize) {
        let p = self.t[r][q];
        for v in &mut self.t[r] {
            *v /= p;
        }
        self.t[r][q] = 1.;
        let row = std::mem::take(&mut self.t[r]);
        for other in &mut self.t {
            let Some(&f) = other.get(q) else { continue };
            if f != 0. {
                for (v, p) in other.iter_mut().zip(&row) {
                    *v -= f * p;
                }
                other[q] = 0.;
            }
        }
        self.t[r] = row;
    }

    fn run(&mut self, search: &mut Search) -> Ended {
        let m = self.t.len();
        let mut still = 0;
        loop {
            let x = self.values();
            let mut out = vec![0.; m];
            let mut feasible = true;
            for i in 0..m {
                let j = self.basis[i];
                let room = self.feasibility(j);
                if x[i] < self.lower[j] - room {
                    out[i] = -1.;
                    feasible = false;
                } else if x[i] > self.upper[j] + room {
                    out[i] = 1.;
                    feasible = false;
                }
            }
            let d = if feasible {
                let basic: Vec<f64> = self.basis.iter().map(|&j| self.cost[j]).collect();
                self.reduced(&|j| self.cost[j], &basic)
            } else {
                self.reduced(&|_| 0., &out)
            };
            // After a while without getting anywhere, the first variable
            // that helps instead of the one that helps most: that cannot
            // go round in circles.
            let careful = still > 2 * (m + self.n) + 20;
            let size = if feasible {
                self.cost.iter().fold(0f64, |a, c| a.max(c.abs()))
            } else {
                1.
            };
            let least = EPS * size.max(1e-30);
            let mut entering: Option<(usize, f64)> = None;
            for (j, &d) in d.iter().enumerate() {
                let helps = match self.place[j] {
                    Place::Basic => false,
                    _ if self.lower[j] == self.upper[j] => false,
                    Place::Lower => d < -least,
                    Place::Upper => d > least,
                    Place::Free => d.abs() > least,
                };
                if helps && entering.is_none_or(|(_, e)| !careful && d.abs() > e.abs()) {
                    entering = Some((j, d));
                }
            }
            let Some((q, dq)) = entering else {
                return if feasible {
                    Ended::Best
                } else {
                    Ended::Infeasible
                };
            };
            if !search.step() {
                return Ended::Stopped;
            }
            let way = -dq.signum();
            // How far each basic variable lets it go, and to which bound.
            let mut limits = Vec::new();
            for i in 0..m {
                let rate = -self.t[i][q] * way;
                if rate.abs() <= PIVOT {
                    continue;
                }
                let j = self.basis[i];
                let bound = match (out[i], rate > 0.) {
                    (o, true) if o < 0. => self.lower[j],
                    (o, false) if o > 0. => self.upper[j],
                    (0., true) => self.upper[j],
                    (0., false) => self.lower[j],
                    // Out of its bounds already and going further.
                    _ => continue,
                };
                if bound.is_finite() {
                    let far = ((bound - x[i]) / rate).max(0.);
                    let ease = self.feasibility(j) / rate.abs();
                    limits.push((i, far, ease, rate.abs(), bound));
                }
            }
            let own = self.upper[q] - self.lower[q];
            let nearest = limits
                .iter()
                .map(|(_, far, ease, ..)| far + if careful { 0. } else { *ease })
                .fold(f64::INFINITY, f64::min);
            let leaving = limits
                .iter()
                .filter(|l| l.1 <= nearest)
                .max_by(|a, b| {
                    if careful {
                        self.basis[b.0].cmp(&self.basis[a.0])
                    } else {
                        a.3.total_cmp(&b.3)
                    }
                })
                .copied();
            match leaving {
                Some((r, far, _, _, bound)) if far < own => {
                    still = if far > EPS { 0 } else { still + 1 };
                    let j = self.basis[r];
                    self.place[j] = if bound == self.lower[j] {
                        Place::Lower
                    } else {
                        Place::Upper
                    };
                    self.pivot(r, q);
                    self.basis[r] = q;
                    self.place[q] = Place::Basic;
                }
                _ if own.is_finite() => {
                    still = 0;
                    self.place[q] = if self.place[q] == Place::Lower {
                        Place::Upper
                    } else {
                        Place::Lower
                    };
                }
                _ if feasible => return Ended::Unbounded,
                _ => return Ended::Infeasible,
            }
        }
    }

    /// The variables' values, unscaled.
    fn solution(&self) -> Vec<f64> {
        let values = self.values();
        let mut x: Vec<f64> = (0..self.n).map(|j| self.rests_at(j)).collect();
        for (i, &j) in self.basis.iter().enumerate() {
            if j < self.n {
                x[j] = values[i].clamp(self.lower[j], self.upper[j]);
            }
        }
        x.iter().zip(&self.col_scale).map(|(x, s)| x / s).collect()
    }

    /// Prices and ranges at the optimum. `sign` is -1 where the costs are
    /// those of an objective to be made large.
    fn sensitivity(&self, linear: &Linear, sign: f64) -> Sensitivity {
        let (n, m) = (self.n, self.t.len());
        let basic: Vec<f64> = self.basis.iter().map(|&j| self.cost[j]).collect();
        let d = self.reduced(&|j| self.cost[j], &basic);
        let values = self.values();
        let row_of = |j: usize| self.basis.iter().position(|&b| b == j);
        let turned = |up: f64, down: f64| if sign < 0. { (down, up) } else { (up, down) };
        let clean = |v: f64| if v.abs() < 1e-11 { 0. } else { v };
        let variables = (0..n)
            .map(|j| {
                let (up, down) = match (self.place[j], row_of(j)) {
                    // Kept at a bound by its cost: that may only grow
                    // worse without limit.
                    (Place::Upper, _) => (-d[j], f64::INFINITY),
                    (Place::Lower | Place::Free, _) => (f64::INFINITY, d[j]),
                    (Place::Basic, None) => (f64::INFINITY, f64::INFINITY),
                    (Place::Basic, Some(r)) => {
                        // Until another variable would come in.
                        let (mut up, mut down) = (f64::INFINITY, f64::INFINITY);
                        for k in 0..n + m {
                            let a = self.t[r][k];
                            if self.place[k] == Place::Basic
                                || a.abs() <= PIVOT
                                || self.lower[k] == self.upper[k]
                            {
                                continue;
                            }
                            // The reduced cost of k is d - delta * a.
                            let far = d[k] / a;
                            let keeps_up = match self.place[k] {
                                Place::Upper => a < 0.,
                                _ => a > 0.,
                            };
                            if keeps_up {
                                up = up.min(far.abs());
                            } else {
                                down = down.min(far.abs());
                            }
                        }
                        (up, down)
                    }
                };
                let s = self.col_scale[j];
                let (up, down) = turned(up.max(0.) * s, down.max(0.) * s);
                VariablePrice {
                    reduced_cost: clean(sign * d[j] * s),
                    coefficient: sign * linear.cost[j],
                    increase: clean(up),
                    decrease: clean(down),
                }
            })
            .collect();
        let rows = (0..m)
            .map(|i| {
                let k = n + i;
                let s = self.row_scale[i];
                let (mut up, mut down) = (f64::INFINITY, f64::INFINITY);
                if let Some(r) = row_of(k) {
                    // The slack that is left, and no end the other way.
                    match linear.rows[i] {
                        Sense::AtMost => down = values[r],
                        Sense::AtLeast => up = -values[r],
                        Sense::Equal => (up, down) = (0., 0.),
                    }
                } else {
                    // Until a basic variable comes to one of its bounds.
                    for r in 0..m {
                        let a = self.t[r][k];
                        if a.abs() <= PIVOT {
                            continue;
                        }
                        let j = self.basis[r];
                        let above = (self.upper[j] - values[r]).max(0.) / a.abs();
                        let below = (values[r] - self.lower[j]).max(0.) / a.abs();
                        let (u, w) = if a > 0. {
                            (above, below)
                        } else {
                            (below, above)
                        };
                        up = up.min(u);
                        down = down.min(w);
                    }
                }
                RowPrice {
                    shadow_price: clean(sign * -d[k] / s),
                    right: linear.b[i],
                    increase: clean(up * s),
                    decrease: clean(down * s),
                }
            })
            .collect();
        Sensitivity { variables, rows }
    }
}

/// What brings the largest and smallest of `sizes` to either side of 1.
fn middle(sizes: impl Iterator<Item = f64>) -> f64 {
    let (mut low, mut high) = (f64::INFINITY, 0f64);
    for s in sizes.filter(|s| *s > 0.) {
        low = low.min(s);
        high = high.max(s);
    }
    if high == 0. {
        return 1.;
    }
    // A power of two divides without loss.
    (low * high).sqrt().log2().round().exp2()
}

pub(super) fn solve(search: &mut Search, problem: &Problem) -> Solved {
    let ended = |result, x: &[f64]| Solved {
        result,
        x: x.to_vec(),
        iterations: 0,
        subproblems: 0,
        sensitivity: None,
    };
    let start = &problem.start;
    let n = start.len();
    let Some(at_start) = search.at(start) else {
        return ended(SolverResult::ErrorValue, start);
    };
    let m = search.rows.len();
    if m.saturating_mul(n + m + 1) > MAX_CELLS {
        return ended(SolverResult::TooLarge, start);
    }
    let Some(linear) = read_linear(search, start) else {
        let result = search.ended.unwrap_or(SolverResult::ErrorValue);
        return ended(result, start);
    };
    // Is it the plane the coefficients say, away from where they were read?
    let mut random = Random::new(1);
    let mut linear_there = linear.agrees(start, &at_start);
    for round in 0..3 {
        let far = [1., 10., 100.][round];
        let x: Vec<f64> = (0..n)
            .map(|j| {
                let (low, high) = (problem.lower[j], problem.upper[j]);
                let v = start[j] + far * random.between(-1., 1.) * start[j].abs().max(1.);
                v.clamp(low, high)
            })
            .collect();
        // An error away from any solution is no concern yet.
        if let Some(t) = search.at(&x) {
            linear_there &= linear.agrees(&x, &t);
        }
    }
    if let Some(result) = search.ended {
        return ended(result, start);
    }
    if !linear_there {
        return ended(SolverResult::NotLinear, start);
    }
    let whole = branch::is_whole(problem, search.options.relaxed);
    let scaling = search.options.scaling;
    let mut last = None;
    let mut relax = |search: &mut Search, lower: &[f64], upper: &[f64], _: &[f64]| {
        let mut tableau = Tableau::new(&linear, lower, upper, scaling);
        let end = tableau.run(search);
        let x = tableau.solution();
        match end {
            Ended::Best => {
                let along: f64 = linear.cost.iter().zip(&x).map(|(c, x)| c * x).sum();
                last = Some(tableau);
                Relaxed::Solved {
                    objective: linear.constant + along,
                    x,
                    result: SolverResult::Found,
                }
            }
            Ended::Infeasible => Relaxed::Infeasible(x),
            Ended::Unbounded => Relaxed::Ended(SolverResult::Unbounded, x),
            Ended::Stopped => Relaxed::Ended(search.ended.unwrap_or(SolverResult::Stopped), x),
        }
    };
    let mut solved = if whole {
        branch::solve(search, problem, &mut relax)
    } else {
        match relax(search, &problem.lower, &problem.upper, start) {
            Relaxed::Solved { x, .. } => ended(SolverResult::Found, &x),
            Relaxed::Infeasible(x) => ended(SolverResult::Infeasible, &x),
            Relaxed::Ended(result, x) => ended(result, &x),
        }
    };
    if solved.result.is_solution() {
        match search.at(&solved.x) {
            None => solved.result = SolverResult::ErrorValue,
            // Linear where it was tried but not here.
            Some(t)
                if !linear.agrees(&solved.x, &t)
                    || !holds(&search.rows, &t.rows, search.options.precision.max(1e-6)) =>
            {
                solved.result = SolverResult::NotLinear;
            }
            Some(_) if !whole => {
                solved.sensitivity = last
                    .as_ref()
                    .map(|t: &Tableau| t.sensitivity(&linear, search.sign));
            }
            Some(_) => {}
        }
    }
    solved
}
