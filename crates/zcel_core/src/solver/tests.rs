use super::*;

/// A model given by a function.
struct By<F>(F);

impl<F: FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)>> Model for By<F> {
    fn trial(&mut self, x: &[f64]) -> Option<Trial> {
        (self.0)(x).map(|(objective, rows)| Trial { objective, rows })
    }
}

fn problem(goal: SolverGoal, start: &[f64], rows: &[Sense]) -> Problem {
    let n = start.len();
    Problem {
        goal,
        start: start.to_vec(),
        lower: vec![0.; n],
        upper: vec![f64::INFINITY; n],
        rows: rows.to_vec(),
        whole: vec![false; n],
        distinct: Vec::new(),
    }
}

fn run(
    f: impl FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)>,
    problem: &Problem,
    engine: SolverEngine,
    options: &SolverOptions,
) -> Solved {
    solve(&mut By(f), problem, engine, options)
}

fn near(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() <= by * b.abs().max(1.)
}

use Sense::{AtLeast, AtMost, Equal};
use SolverEngine::{Evolutionary, Grg, Simplex};
use SolverGoal::{Max, Min, Value};

#[test]
fn a_linear_program_is_solved_with_its_prices() {
    let p = problem(Max, &[0., 0.], &[AtMost, AtMost, AtMost]);
    let f = |x: &[f64]| {
        Some((
            3. * x[0] + 5. * x[1],
            vec![(x[0], 4.), (2. * x[1], 12.), (3. * x[0] + 2. * x[1], 18.)],
        ))
    };
    let s = run(f, &p, Simplex, &SolverOptions::default());
    assert_eq!(
        (s.result, s.x.as_slice()),
        (SolverResult::Found, &[2., 6.][..])
    );
    // The textbook's (Hillier and Lieberman's Wyndor Glass) report.
    let s = s.sensitivity.unwrap();
    let rows: Vec<_> = s
        .rows
        .iter()
        .map(|r| (r.shadow_price, r.right, r.increase, r.decrease))
        .collect();
    let round = |v: f64| (v * 1e9).round() / 1e9;
    let rows: Vec<_> = rows
        .into_iter()
        .map(|(a, b, c, d)| (round(a), round(b), round(c), round(d)))
        .collect();
    assert_eq!(
        rows,
        [
            (0., 4., f64::INFINITY, 2.),
            (1.5, 12., 6., 6.),
            (1., 18., 6., 6.)
        ]
    );
    let v = &s.variables;
    assert!(near(v[0].increase, 4.5, 1e-9) && near(v[0].decrease, 3., 1e-9));
    assert!(v[1].increase.is_infinite() && near(v[1].decrease, 3., 1e-9));
}

#[test]
fn what_cannot_be_is_said_so() {
    let options = SolverOptions::default();
    let p = problem(Max, &[1., 1.], &[AtMost, AtLeast]);
    let f = |x: &[f64]| Some((x[0], vec![(x[0] + x[1], 5.), (x[0] + x[1], 8.)]));
    for engine in [Simplex, Grg] {
        assert_eq!(
            run(f, &p, engine, &options).result,
            SolverResult::Infeasible
        );
    }
    let p = problem(Max, &[1.], &[]);
    let f = |x: &[f64]| Some((x[0], vec![]));
    for engine in [Simplex, Grg] {
        assert_eq!(run(f, &p, engine, &options).result, SolverResult::Unbounded);
    }
    let f = |x: &[f64]| Some((x[0] * x[0], vec![]));
    assert_eq!(
        run(f, &p, Simplex, &options).result,
        SolverResult::NotLinear
    );
    for engine in [Simplex, Grg] {
        assert_eq!(
            run(|_| None, &p, engine, &options).result,
            SolverResult::ErrorValue
        );
    }
    let mut p = p;
    // The Evolutionary method wants every variable bounded both ways,
    // unless told that it need not be.
    assert_eq!(
        run(f, &p, Evolutionary, &options).result,
        SolverResult::BoundsNeeded
    );
    p.upper[0] = 9.;
    assert_eq!(
        run(|_| None, &p, Evolutionary, &options).result,
        SolverResult::ErrorValue
    );
    p.upper[0] = -1.;
    assert_eq!(run(f, &p, Grg, &options).result, SolverResult::NoRoom);
}

/// Every small integer program of a kind, against trying every solution.
#[test]
fn whole_numbers_are_the_best_there_are() {
    let mut random = random::Random::new(7);
    let options = SolverOptions {
        integer_tolerance: 0.,
        ..SolverOptions::default()
    };
    for _ in 0..60 {
        let c: Vec<f64> = (0..4).map(|_| random.between(-3., 9.).round()).collect();
        let a: Vec<Vec<f64>> = (0..3)
            .map(|_| (0..4).map(|_| random.between(-2., 7.).round()).collect())
            .collect();
        let b: Vec<f64> = (0..3).map(|_| random.between(4., 20.).round()).collect();
        let along = |r: &[f64], x: &[f64]| r.iter().zip(x).map(|(a, x)| a * x).sum::<f64>();
        let mut p = problem(Max, &[0.; 4], &[AtMost; 3]);
        p.upper = vec![4.; 4];
        p.whole = vec![true; 4];
        let mut best = f64::NEG_INFINITY;
        for n in 0..625 {
            let x: Vec<f64> = (0..4).map(|k| f64::from(n / 5i32.pow(k) % 5)).collect();
            if (0..3).all(|i| along(&a[i], &x) <= b[i]) {
                best = best.max(along(&c, &x));
            }
        }
        let f = |x: &[f64]| {
            let rows = (0..3).map(|i| (along(&a[i], x), b[i])).collect();
            Some((along(&c, x), rows))
        };
        let s = run(f, &p, Simplex, &options);
        assert_eq!(s.result, SolverResult::Found);
        assert_eq!(along(&c, &s.x), best, "{c:?} {a:?} {b:?} {:?}", s.x);
    }
}

#[test]
fn larger_linear_programs_leave_nothing_to_gain() {
    // Duality says when an optimum is one: the prices value the right
    // sides at exactly the objective.
    let mut random = random::Random::new(3);
    for _ in 0..10 {
        let (n, m) = (40, 25);
        let c: Vec<f64> = (0..n).map(|_| random.between(1., 9.)).collect();
        let a: Vec<Vec<f64>> = (0..m)
            .map(|_| {
                (0..n)
                    .map(|_| (random.unit() * 1.6).floor() * random.between(1., 9.))
                    .collect()
            })
            .collect();
        let b: Vec<f64> = (0..m).map(|_| random.between(10., 1000.)).collect();
        let along = |r: &[f64], x: &[f64]| r.iter().zip(x).map(|(a, x)| a * x).sum::<f64>();
        let mut p = problem(Max, &vec![0.; n], &vec![AtMost; m]);
        p.upper = vec![1e4; n];
        let f = |x: &[f64]| {
            Some((
                along(&c, x),
                (0..m).map(|i| (along(&a[i], x), b[i])).collect(),
            ))
        };
        let s = run(f, &p, Simplex, &SolverOptions::default());
        assert_eq!(s.result, SolverResult::Found);
        let value = along(&c, &s.x);
        let prices = s.sensitivity.unwrap();
        let bounds: f64 = (0..n)
            .filter(|&j| s.x[j] == 1e4)
            .map(|j| prices.variables[j].reduced_cost * 1e4)
            .sum();
        let worth: f64 = prices
            .rows
            .iter()
            .zip(&b)
            .map(|(r, b)| r.shadow_price * b)
            .sum();
        assert!(
            near(worth + bounds, value, 1e-8),
            "{worth} {bounds} {value}"
        );
        assert!((0..m).all(|i| along(&a[i], &s.x) <= b[i] + 1e-6));
    }
}

#[test]
fn a_smooth_model_is_solved_on_its_constraints() {
    // Hock and Schittkowski's problem 71.
    let mut p = problem(Min, &[1., 5., 5., 1.], &[AtLeast, Equal]);
    p.lower = vec![1.; 4];
    p.upper = vec![5.; 4];
    let f = |x: &[f64]| {
        Some((
            x[0] * x[3] * (x[0] + x[1] + x[2]) + x[2],
            vec![
                (x[0] * x[1] * x[2] * x[3], 25.),
                (x.iter().map(|x| x * x).sum(), 40.),
            ],
        ))
    };
    for central in [false, true] {
        let options = SolverOptions {
            central,
            ..SolverOptions::default()
        };
        let s = run(f, &p, Grg, &options);
        assert!(s.result.is_solution(), "{s:?}");
        let value = f(&s.x).unwrap().0;
        assert!(near(value, 17.014_017_3, 1e-6), "{value} {s:?}");
    }
    // A start where the constraints do not hold.
    p.start = vec![1.; 4];
    let s = run(f, &p, Grg, &SolverOptions::default());
    assert!(near(f(&s.x).unwrap().0, 17.014_017_3, 1e-6), "{s:?}");
}

#[test]
fn an_error_beyond_a_bound_is_not_met() {
    let p = problem(Max, &[1.], &[]);
    let f = |x: &[f64]| (x[0] > 0.).then(|| (x[0].ln() - x[0], vec![]));
    let s = run(f, &p, Grg, &SolverOptions::default());
    assert!(near(s.x[0], 1., 1e-4), "{s:?}");
}

#[test]
fn a_value_is_reached_where_it_can_be() {
    let options = SolverOptions::default();
    let p = problem(Value(7.), &[1.], &[]);
    let f = |x: &[f64]| Some((x[0].powi(3) - 2. * x[0], vec![]));
    let s = run(f, &p, Grg, &options);
    assert_eq!(s.result, SolverResult::Found);
    assert!(near(f(&s.x).unwrap().0, 7., 1e-6));
    let mut p = p;
    p.upper[0] = 1.5;
    assert_eq!(run(f, &p, Grg, &options).result, SolverResult::Infeasible);
}

#[test]
fn evolution_orders_what_must_differ() {
    // The assignment of least cost, which no slope leads to.
    let cost = [
        [9., 2., 7., 8.],
        [6., 4., 3., 7.],
        [5., 8., 1., 8.],
        [7., 6., 9., 4.],
    ];
    let mut p = problem(Min, &[1., 1., 1., 1.], &[]);
    p.distinct = vec![vec![0, 1, 2, 3]];
    p.lower = vec![1.; 4];
    p.upper = vec![4.; 4];
    p.whole = vec![true; 4];
    let f = |x: &[f64]| {
        let cost = (0..4).map(|i| cost[i].get(x[i] as usize - 1).copied());
        cost.sum::<Option<f64>>().map(|v| (v, vec![]))
    };
    let options = SolverOptions {
        seed: 1,
        // Rounds without anything better end it, not a busy machine.
        time_without_improvement: 600,
        ..SolverOptions::default()
    };
    let s = run(f, &p, Evolutionary, &options);
    assert_eq!(s.x, [2., 1., 3., 4.], "{s:?}");
    assert!(s.result.is_solution());
}

#[test]
fn it_stops_when_told_to() {
    struct Slow;
    impl Model for Slow {
        fn trial(&mut self, x: &[f64]) -> Option<Trial> {
            std::thread::sleep(Duration::from_millis(5));
            Some(Trial {
                objective: x[0].sin() * x[1],
                rows: vec![],
            })
        }
        fn go_on(&mut self, _: SolverProgress) -> bool {
            false
        }
    }
    let mut p = problem(Max, &[1., 1.], &[]);
    p.upper = vec![9.; 2];
    for engine in [Grg, Evolutionary] {
        let s = solve(&mut Slow, &p, engine, &SolverOptions::default());
        assert_eq!(s.result, SolverResult::Stopped);
    }
}
