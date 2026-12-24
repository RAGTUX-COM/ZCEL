//! Evolutionary: a population of trial solutions, the better of them
//! crossed and changed at random and the worst dropped, with a closer
//! look round the best one now and then. It asks nothing of the model
//! but values, so IF, LOOKUP and the like do no harm, and it never knows
//! that a solution is the best there is: it ends when the population has
//! become much the same, or after a time without improvement.

use std::time::{Duration, Instant};

use super::random::Random;
use super::{Problem, Search, Solved, SolverGoal, SolverResult, missed};

#[derive(Clone)]
struct Member {
    x: Vec<f64>,
    /// How far the constraints are missed, all told; 0 when they hold.
    miss: f64,
    objective: f64,
}

impl Member {
    /// One that misses less is better, then the better objective.
    fn beats(&self, other: &Self) -> bool {
        self.miss < other.miss || (self.miss == other.miss && self.objective < other.objective)
    }
}

struct Pool<'a, 'b> {
    search: &'a mut Search<'b>,
    problem: &'a Problem,
    /// Where variables are looked for: their bounds, or round the start.
    reach: Vec<(f64, f64)>,
    /// The variables that are not in an all-different group.
    single: Vec<usize>,
    groups: Vec<Vec<usize>>,
    whole: Vec<bool>,
    random: Random,
}

impl Pool<'_, '_> {
    fn judge(&mut self, mut x: Vec<f64>) -> Member {
        for &j in &self.single {
            if self.whole[j] {
                x[j] = x[j].round();
            }
            x[j] = x[j].clamp(self.problem.lower[j], self.problem.upper[j]);
        }
        let precision = self.search.options.precision;
        let Some(t) = self.search.at(&x) else {
            return Member {
                x,
                miss: f64::INFINITY,
                objective: f64::INFINITY,
            };
        };
        let miss = self
            .search
            .rows
            .iter()
            .zip(&t.rows)
            .map(|(s, r)| missed(*s, *r) / r.1.abs().max(1.))
            .filter(|m| *m > precision)
            .sum();
        let objective = match self.problem.goal {
            SolverGoal::Value(v) => (t.objective - v).abs(),
            _ => t.objective,
        };
        Member { x, miss, objective }
    }

    fn at_random(&mut self) -> Vec<f64> {
        let mut x = self.problem.start.clone();
        for &j in &self.single {
            let (low, high) = self.reach[j];
            x[j] = self.random.between(low, high);
        }
        for group in &self.groups {
            let mut order: Vec<usize> = (1..=group.len()).collect();
            self.random.shuffle(&mut order);
            for (&j, v) in group.iter().zip(order) {
                x[j] = v as f64;
            }
        }
        x
    }

    fn child(&mut self, a: &[f64], b: &[f64]) -> Vec<f64> {
        let rate = self.search.options.mutation;
        let mut x = a.to_vec();
        for &j in &self.single {
            // Between the parents and a little past them.
            let part = self.random.between(-0.25, 1.25);
            x[j] = a[j] + part * (b[j] - a[j]);
            if self.whole[j] && self.random.unit() < 0.5 {
                x[j] = if self.random.unit() < 0.5 { a[j] } else { b[j] };
            }
            if self.random.unit() < rate {
                let (low, high) = self.reach[j];
                x[j] = if self.random.unit() < 0.3 {
                    self.random.between(low, high)
                } else {
                    let by = 0.1f64.powf(self.random.between(0.5, 5.));
                    let step = self.random.bell() * (high - low) * by;
                    x[j] + if self.whole[j] {
                        step + step.signum()
                    } else {
                        step
                    }
                };
            }
        }
        for g in 0..self.groups.len() {
            let group = self.groups[g].clone();
            let n = group.len();
            // A stretch of one parent's order, the rest as the other has
            // it.
            let (mut from, mut to) = (self.random.below(n), self.random.below(n));
            if from > to {
                (from, to) = (to, from);
            }
            let taken: Vec<f64> = (from..=to).map(|i| a[group[i]]).collect();
            let mut rest = group.iter().map(|&j| b[j]).filter(|v| !taken.contains(v));
            for (i, &j) in group.iter().enumerate() {
                if !(from..=to).contains(&i)
                    && let Some(v) = rest.next()
                {
                    x[j] = v;
                }
            }
            if self.random.unit() < 0.3 + rate {
                self.reorder(&group, &mut x);
            }
        }
        x
    }

    /// Two swapped, or a stretch turned round.
    fn reorder(&mut self, group: &[usize], x: &mut [f64]) {
        let (mut a, mut b) = (
            self.random.below(group.len()),
            self.random.below(group.len()),
        );
        if a > b {
            (a, b) = (b, a);
        }
        if self.random.unit() < 0.5 {
            x.swap(group[a], group[b]);
        } else {
            while a < b {
                x.swap(group[a], group[b]);
                a += 1;
                b -= 1;
            }
        }
    }

    /// Looks closely round a member: each variable a step either way, the
    /// steps growing where they help and shrinking where they do not.
    fn polish(&mut self, mut best: Member) -> Member {
        for g in 0..self.groups.len() {
            let group = self.groups[g].clone();
            for i in 0..group.len() {
                for j in i + 1..group.len() {
                    if self.search.ended.is_some() {
                        return best;
                    }
                    let mut x = best.x.clone();
                    x.swap(group[i], group[j]);
                    let there = self.judge(x);
                    if there.beats(&best) {
                        best = there;
                    }
                }
            }
        }
        let single = self.single.clone();
        let mut steps: Vec<f64> = single
            .iter()
            .map(|&j| {
                let (low, high) = self.reach[j];
                if self.whole[j] {
                    1.
                } else {
                    (high - low) * 1e-2
                }
            })
            .collect();
        for _ in 0..60 {
            let mut moved = false;
            for (k, &j) in single.iter().enumerate() {
                let least = 1e-10 * best.x[j].abs().max(1.);
                if self.search.ended.is_some() || steps[k].abs() < least {
                    continue;
                }
                let mut better = false;
                for way in [1., -1.] {
                    let mut x = best.x.clone();
                    x[j] += way * steps[k];
                    let there = self.judge(x);
                    if there.beats(&best) {
                        best = there;
                        steps[k] *= way * if self.whole[j] { 1. } else { 2. };
                        better = true;
                        break;
                    }
                }
                moved |= better;
                if !better {
                    steps[k] = if self.whole[j] { 0. } else { steps[k] / 4. };
                    moved |= steps[k].abs() >= least;
                }
            }
            if !moved {
                break;
            }
        }
        best
    }
}

pub(super) fn solve(search: &mut Search, problem: &Problem) -> Solved {
    let options = search.options;
    let n = problem.start.len();
    let ended = |result, x: Vec<f64>| Solved {
        result,
        x,
        iterations: 0,
        subproblems: 0,
        sensitivity: None,
    };
    let bounded = (0..n).all(|j| problem.lower[j].is_finite() && problem.upper[j].is_finite());
    if options.require_bounds && options.multistart && !bounded {
        return ended(SolverResult::BoundsNeeded, problem.start.clone());
    }
    let groups = if options.relaxed {
        Vec::new()
    } else {
        problem.distinct.clone()
    };
    let reach = (0..n)
        .map(|j| {
            let (low, high) = (problem.lower[j], problem.upper[j]);
            let far = 10. * problem.start[j].abs().max(10.);
            (
                if low.is_finite() {
                    low
                } else {
                    problem.start[j].min(high) - far
                },
                if high.is_finite() {
                    high
                } else {
                    problem.start[j].max(low) + far
                },
            )
        })
        .collect();
    let mut pool = Pool {
        single: (0..n)
            .filter(|j| !groups.iter().any(|g| g.contains(j)))
            .collect(),
        groups,
        whole: problem.whole.clone(),
        reach,
        random: Random::new(options.seed),
        search,
        problem,
    };
    let size = (options.population as usize).clamp(10, 200);
    let mut start = problem.start.clone();
    for group in &pool.groups {
        // Where the group does not start in some order, in theirs.
        let mut order: Vec<f64> = group.iter().map(|&j| start[j]).collect();
        order.sort_by(f64::total_cmp);
        if order.iter().zip(1..).any(|(v, n)| *v != f64::from(n)) {
            for (&j, n) in group.iter().zip(1..) {
                start[j] = f64::from(n);
            }
        }
    }
    let first = pool.judge(start);
    if first.miss == f64::INFINITY && pool.search.ended.is_none() {
        return ended(SolverResult::ErrorValue, problem.start.clone());
    }
    let mut members = vec![first];
    while members.len() < size && pool.search.ended.is_none() {
        let x = pool.at_random();
        members.push(pool.judge(x));
    }
    let order = |a: &Member, b: &Member| {
        a.miss
            .total_cmp(&b.miss)
            .then(a.objective.total_cmp(&b.objective))
    };
    members.sort_by(order);
    let tolerance = options.convergence.max(1e-12);
    let patience = Duration::from_secs(options.time_without_improvement.max(1).into());
    let mut last_better = Instant::now();
    let mut noted = members[0].clone();
    let mut since = 0;
    let mut feasible = 0;
    let result = loop {
        if !pool.search.step() {
            break pool.search.ended.unwrap_or(SolverResult::Stopped);
        }
        for _ in 0..size {
            let pick = |random: &mut Random| random.below(size).min(random.below(size));
            let (a, b) = (pick(&mut pool.random), pick(&mut pool.random));
            let x = pool.child(&members[a].x, &members[b].x);
            let child = pool.judge(x);
            // Two alike add nothing.
            if members.iter().any(|m| m.x == child.x) {
                continue;
            }
            if child.miss == 0. {
                feasible += 1;
            }
            let last = members.last_mut().expect("there are members");
            if child.beats(last) {
                *last = child;
                members.sort_by(order);
            }
        }
        if options.max_feasible.is_some_and(|n| feasible >= n) {
            break SolverResult::MaxFeasible;
        }
        since += 1;
        if since % 20 == 1 {
            let best = pool.polish(members[0].clone());
            if best.beats(&members[0]) {
                members[0] = best;
            }
        }
        let best = &members[0];
        let gain = noted.objective - best.objective;
        if best.miss < noted.miss || gain > tolerance * noted.objective.abs().max(1e-9) {
            noted = best.clone();
            last_better = Instant::now();
            since = 0;
            if best.miss == 0. {
                let value = best.objective;
                pool.search.better(value);
            }
        }
        // Nearly all as good as the best, or nothing new among them for
        // many rounds.
        let alike = members
            .iter()
            .filter(|m| {
                m.miss == best.miss
                    && (m.objective - best.objective).abs()
                        <= tolerance * best.objective.abs().max(1e-9)
            })
            .count();
        if best.miss == 0. && since > 40 && alike * 100 >= size * 99 {
            break SolverResult::Converged;
        }
        if last_better.elapsed() >= patience || since > 3000 {
            break SolverResult::CannotImprove;
        }
    };
    let best = pool.polish(members.swap_remove(0));
    let result = match (best.miss == 0., result) {
        (false, SolverResult::Converged | SolverResult::CannotImprove) => SolverResult::Infeasible,
        (true, SolverResult::CannotImprove) if matches!(problem.goal, SolverGoal::Value(v) if best.objective > 1e-6 * v.abs().max(1.)) => {
            SolverResult::Infeasible
        }
        (_, result) => result,
    };
    ended(result, best.x)
}
