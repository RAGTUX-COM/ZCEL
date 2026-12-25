//! What Solver's engines do with models that have no end, no answer or no
//! sense, in bounded time, and more models held against Excel's
//! (`excel-oracle/solver-review.txt`, written like `solver.txt`).

use std::sync::mpsc;
use std::time::{Duration, Instant};

use zcel_core::{
    Book, CellRange, CellRef, Sense, SheetId, Solved, SolverConstraint, SolverEngine, SolverGoal,
    SolverModel, SolverOptions, SolverProblem, SolverProgress, SolverRelation, SolverResult,
    SolverTrial, SolverTrials, solve,
};

/// A model given by a function, which is told to stop after a while.
struct By<F> {
    f: F,
    began: Instant,
    stop_after: Option<Duration>,
    trials: u64,
}

impl<F: FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)>> SolverTrials for By<F> {
    fn trial(&mut self, x: &[f64]) -> Option<SolverTrial> {
        self.trials += 1;
        (self.f)(x).map(|(objective, rows)| SolverTrial { objective, rows })
    }

    fn go_on(&mut self, _: SolverProgress) -> bool {
        self.stop_after.is_none_or(|d| self.began.elapsed() < d)
    }
}

fn problem(goal: SolverGoal, start: &[f64], rows: &[Sense]) -> SolverProblem {
    let n = start.len();
    SolverProblem {
        goal,
        start: start.to_vec(),
        lower: vec![0.; n],
        upper: vec![f64::INFINITY; n],
        rows: rows.to_vec(),
        whole: vec![false; n],
        distinct: Vec::new(),
    }
}

fn free(mut p: SolverProblem) -> SolverProblem {
    p.lower = vec![f64::NEG_INFINITY; p.start.len()];
    p
}

/// Solves on a thread of its own and gives what it came to and how long
/// it took, or `None` when it has not ended after `within`.
fn timed<F>(
    f: F,
    p: SolverProblem,
    engine: SolverEngine,
    options: SolverOptions,
    stop_after: Option<Duration>,
    within: Duration,
) -> Option<(Solved, Duration)>
where
    F: FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let began = Instant::now();
        let mut model = By {
            f,
            began,
            stop_after,
            trials: 0,
        };
        let solved = solve(&mut model, &p, engine, &options);
        let _ = tx.send((solved, began.elapsed()));
    });
    rx.recv_timeout(within).ok()
}

const SOON: Duration = Duration::from_millis(300);
const WITHIN: Duration = Duration::from_secs(20);

// ---- Stopping and limits ------------------------------------------------

/// x - y = 0.5 in whole numbers has no solution and no end of branches.
fn endless_branches() -> (
    impl FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)> + Send + 'static,
    SolverProblem,
) {
    let mut p = problem(SolverGoal::Min, &[0., 0.], &[Sense::Equal]);
    p.whole = vec![true, true];
    (|x: &[f64]| Some((x[0] + x[1], vec![(x[0] - x[1], 0.5)])), p)
}

#[test]
fn branching_without_end_stops_when_told_simplex() {
    let (f, p) = endless_branches();
    let got = timed(
        f,
        p,
        SolverEngine::Simplex,
        SolverOptions::default(),
        Some(SOON),
        WITHIN,
    );
    let (solved, took) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::Stopped, "{took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn branching_without_end_minds_the_time_simplex() {
    let (f, p) = endless_branches();
    let options = SolverOptions {
        max_time: Some(1),
        ..SolverOptions::default()
    };
    let got = timed(f, p, SolverEngine::Simplex, options, None, WITHIN);
    let (solved, took) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::MaxTime, "{took:?}");
    assert!(took < Duration::from_secs(4), "{took:?}");
}

#[test]
fn branching_without_end_stops_when_told_grg() {
    let (f, p) = endless_branches();
    let got = timed(
        f,
        p,
        SolverEngine::Grg,
        SolverOptions::default(),
        Some(SOON),
        WITHIN,
    );
    let (solved, took) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::Stopped, "{took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn the_subproblem_limit_ends_branching() {
    let (f, p) = endless_branches();
    let options = SolverOptions {
        max_subproblems: Some(50),
        ..SolverOptions::default()
    };
    let got = timed(f, p, SolverEngine::Simplex, options, None, WITHIN);
    let (solved, _) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::MaxSubproblems);
    assert!(solved.subproblems <= 50, "{}", solved.subproblems);
}

/// Many variables: the work between two looks at the clock must stay
/// short, whatever the engine does with them.
fn many(
    n: usize,
) -> (
    impl FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)> + Send + 'static,
    SolverProblem,
) {
    let p = problem(SolverGoal::Min, &vec![0.; n], &[]);
    let f = |x: &[f64]| {
        let sum: f64 = x
            .iter()
            .enumerate()
            .map(|(i, v)| (v - (i % 7) as f64).powi(2))
            .sum();
        Some((sum, Vec::new()))
    };
    (f, p)
}

/// A chain of Rosenbrock's valleys: many steps, none of them cheap.
fn chain(
    n: usize,
) -> (
    impl FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)> + Send + 'static,
    SolverProblem,
) {
    let p = free(problem(SolverGoal::Min, &vec![-1.2; n], &[]));
    let f = |x: &[f64]| {
        let sum: f64 = x
            .windows(2)
            .map(|w| 100. * (w[1] - w[0] * w[0]).powi(2) + (1. - w[0]).powi(2))
            .sum();
        Some((sum, Vec::new()))
    };
    (f, p)
}

#[test]
fn grg_in_a_long_valley_of_many_variables_stops_when_told() {
    let (f, p) = chain(1200);
    let got = timed(
        f,
        p,
        SolverEngine::Grg,
        SolverOptions::default(),
        Some(SOON),
        Duration::from_secs(90),
    );
    let (solved, took) =
        got.expect("GRG with 1200 variables did not stop within 90 s of being told to");
    assert!(
        took < Duration::from_secs(5),
        "{took:?} {:?}",
        solved.result
    );
}

#[test]
fn grg_with_many_variables_stops_when_told() {
    let (f, p) = many(1500);
    let got = timed(
        f,
        p,
        SolverEngine::Grg,
        SolverOptions::default(),
        Some(SOON),
        Duration::from_secs(30),
    );
    let (solved, took) =
        got.expect("GRG with 1500 variables did not stop within 30 s of being told to");
    assert!(
        took < Duration::from_secs(5),
        "{took:?} {:?}",
        solved.result
    );
}

#[test]
fn grg_with_many_variables_minds_the_time() {
    let (f, p) = many(1500);
    let options = SolverOptions {
        max_time: Some(1),
        ..SolverOptions::default()
    };
    let got = timed(
        f,
        p,
        SolverEngine::Grg,
        options,
        None,
        Duration::from_secs(30),
    );
    let (solved, took) = got.expect("GRG with 1500 variables overran Max Time 1 by half a minute");
    assert!(
        took < Duration::from_secs(6),
        "{took:?} {:?}",
        solved.result
    );
}

#[test]
fn simplex_with_many_rows_stops_when_told() {
    let n = 400;
    let mut p = problem(SolverGoal::Max, &vec![0.; n], &vec![Sense::AtMost; n]);
    p.upper = vec![1e6; n];
    let f = move |x: &[f64]| {
        let total: f64 = x.iter().sum();
        let rows = (0..n)
            .map(|i| (total + x[i] * (i as f64 + 1.), 1000. + i as f64))
            .collect();
        Some((
            x.iter()
                .enumerate()
                .map(|(i, v)| v * (1. + (i % 5) as f64))
                .sum(),
            rows,
        ))
    };
    let got = timed(
        f,
        p,
        SolverEngine::Simplex,
        SolverOptions::default(),
        Some(SOON),
        Duration::from_secs(40),
    );
    let (solved, took) = got.expect("it ended");
    // Either it was quick enough to be done, or it stopped soon.
    assert!(
        took < Duration::from_secs(5),
        "{took:?} {:?}",
        solved.result
    );
}

#[test]
fn evolution_without_bounds_or_end_minds_its_patience() {
    let p = free(problem(SolverGoal::Max, &[1., 1.], &[]));
    let options = SolverOptions {
        require_bounds: false,
        time_without_improvement: 1,
        ..SolverOptions::default()
    };
    let got = timed(
        |x: &[f64]| Some((x[0] + x[1], Vec::new())),
        p,
        SolverEngine::Evolutionary,
        options,
        None,
        Duration::from_secs(40),
    );
    let (solved, took) = got.expect("Evolutionary on an objective without end did not end in 40 s");
    assert!(
        took < Duration::from_secs(15),
        "{took:?} {:?}",
        solved.result
    );
}

#[test]
fn evolution_minds_the_time() {
    let p = free(problem(SolverGoal::Max, &[1., 1.], &[]));
    let options = SolverOptions {
        require_bounds: false,
        max_time: Some(1),
        ..SolverOptions::default()
    };
    let got = timed(
        |x: &[f64]| {
            // A sheet that takes a while to recalculate.
            std::thread::sleep(Duration::from_millis(1));
            Some(((x[0] * 37.).sin() * (x[1] * 91.).cos(), Vec::new()))
        },
        p,
        SolverEngine::Evolutionary,
        options,
        None,
        WITHIN,
    );
    let (solved, took) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::MaxTime, "{took:?}");
    assert!(took < Duration::from_secs(4), "{took:?}");
}

#[test]
fn evolution_stops_when_told() {
    let mut p = problem(SolverGoal::Min, &[1., 1.], &[]);
    p.upper = vec![10., 10.];
    let got = timed(
        |x: &[f64]| {
            std::thread::sleep(Duration::from_millis(1));
            Some(((x[0] * 37.).sin() * (x[1] * 91.).cos(), Vec::new()))
        },
        p,
        SolverEngine::Evolutionary,
        SolverOptions::default(),
        Some(SOON),
        WITHIN,
    );
    let (solved, took) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::Stopped);
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn the_iteration_limit_is_kept() {
    let rosenbrock = |x: &[f64]| {
        Some((
            100. * (x[1] - x[0] * x[0]).powi(2) + (1. - x[0]).powi(2),
            Vec::new(),
        ))
    };
    let p = free(problem(SolverGoal::Min, &[-1.2, 1.], &[]));
    let options = SolverOptions {
        iterations: Some(3),
        ..SolverOptions::default()
    };
    let (solved, _) = timed(rosenbrock, p, SolverEngine::Grg, options, None, WITHIN).unwrap();
    assert_eq!(solved.result, SolverResult::MaxIterations);
    assert!(solved.iterations <= 3, "{}", solved.iterations);
}

// ---- Models without sense -------------------------------------------------

fn ends(
    f: impl FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)> + Send + 'static,
    p: SolverProblem,
    engine: SolverEngine,
) -> SolverResult {
    let options = SolverOptions {
        time_without_improvement: 1,
        require_bounds: false,
        ..SolverOptions::default()
    };
    let (solved, _) = timed(f, p.clone(), engine, options, None, Duration::from_secs(40))
        .unwrap_or_else(|| panic!("{engine:?} did not end"));
    assert_eq!(solved.x.len(), p.start.len());
    assert!(
        solved.x.iter().all(|v| v.is_finite()),
        "{engine:?} left {:?}",
        solved.x
    );
    solved.result
}

#[test]
fn errors_away_from_the_start_end_every_engine() {
    for engine in SolverEngine::ALL {
        // A root of what goes negative, a logarithm, a division.
        let p = free(problem(SolverGoal::Min, &[4.], &[]));
        let r = ends(
            |x: &[f64]| (x[0] >= 0.).then(|| (x[0].sqrt() + x[0], Vec::new())),
            p,
            engine,
        );
        assert_ne!(r, SolverResult::Stopped, "{engine:?}");
        let p = free(problem(SolverGoal::Max, &[1.], &[]));
        ends(
            |x: &[f64]| {
                let v = 1. / x[0];
                v.is_finite().then_some((v, Vec::new()))
            },
            p,
            engine,
        );
        // Not a number everywhere but at the start.
        let p = free(problem(SolverGoal::Max, &[1., 2.], &[Sense::AtMost]));
        ends(
            |x: &[f64]| (x == [1., 2.]).then(|| (3., vec![(x[0], 5.)])),
            p,
            engine,
        );
    }
}

#[test]
fn infinities_and_huge_numbers_end_every_engine() {
    for engine in SolverEngine::ALL {
        let mut p = problem(SolverGoal::Max, &[1., 1.], &[Sense::AtMost]);
        p.upper = vec![1e300, 1e300];
        ends(
            |x: &[f64]| Some((1e200 * x[0] + x[1], vec![(1e200 * x[0] + x[1], 1e300)])),
            p,
            engine,
        );
        let p = problem(SolverGoal::Min, &[1e-300, 1e-300], &[Sense::AtLeast]);
        ends(
            |x: &[f64]| Some((1e-200 * x[0] + x[1], vec![(x[0] + x[1], 1e-250)])),
            p,
            engine,
        );
        // A step function and a kink.
        let p = free(problem(SolverGoal::Min, &[7.3, -2.], &[]));
        ends(
            |x: &[f64]| Some((x[0].floor().abs() + x[1].abs(), Vec::new())),
            p,
            engine,
        );
    }
}

#[test]
fn nothing_to_vary_and_no_room() {
    let none = problem(SolverGoal::Max, &[], &[]);
    for engine in SolverEngine::ALL {
        let r = ends(|_: &[f64]| Some((0., Vec::new())), none.clone(), engine);
        assert_eq!(r, SolverResult::BadModel);
        let mut p = problem(SolverGoal::Max, &[1.], &[]);
        p.upper = vec![-1.];
        let r = ends(|x: &[f64]| Some((x[0], Vec::new())), p, engine);
        assert_eq!(r, SolverResult::NoRoom);
    }
}

#[test]
fn all_different_groups_of_one_and_of_many() {
    for engine in SolverEngine::ALL {
        let mut p = problem(SolverGoal::Max, &[1.], &[]);
        p.lower = vec![1.];
        p.upper = vec![1.];
        p.whole = vec![true];
        p.distinct = vec![vec![0]];
        let r = ends(|x: &[f64]| Some((x[0], Vec::new())), p, engine);
        assert!(r.is_solution(), "{engine:?} {r:?}");
    }
    // Eight to order: 8! leaves of a branch and bound.
    let n = 8;
    let mut p = problem(
        SolverGoal::Max,
        &(1..=n).map(|v| v as f64).collect::<Vec<_>>(),
        &[],
    );
    p.lower = vec![1.; n];
    p.upper = vec![n as f64; n];
    p.whole = vec![true; n];
    p.distinct = vec![(0..n).collect()];
    let f = |x: &[f64]| {
        Some((
            x.iter()
                .enumerate()
                .map(|(i, v)| v * ((i * 5 + 3) % 8) as f64)
                .sum(),
            Vec::new(),
        ))
    };
    let options = SolverOptions {
        integer_tolerance: 0.,
        ..SolverOptions::default()
    };
    let got = timed(
        f,
        p,
        SolverEngine::Simplex,
        options,
        None,
        Duration::from_secs(60),
    );
    let (solved, took) = got.expect("ordering eight did not end in a minute");
    assert_eq!(solved.result, SolverResult::Found, "{took:?}");
    // Weights 3,0,5,2,7,4,1,6 against 1..8 sorted alike.
    let best: f64 = [3., 0., 5., 2., 7., 4., 1., 6.]
        .iter()
        .map(|w| w * (w + 1.))
        .sum();
    let ours: f64 = solved
        .x
        .iter()
        .enumerate()
        .map(|(i, v)| v * ((i * 5 + 3) % 8) as f64)
        .sum();
    assert_eq!(ours, best);
}

// ---- Against Excel ------------------------------------------------------

const CASES: &str = include_str!("excel-oracle/solver-review.txt");

#[derive(Default)]
struct Case {
    name: String,
    cells: Vec<(CellRef, String)>,
    model: SolverModel,
    result: u32,
    after: Vec<(CellRef, String)>,
    names: Vec<(String, String)>,
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(s: &str) -> CellRange {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    CellRange::new(at(a), at(b))
}

fn dollars(s: &str) -> String {
    let one = |s: &str| {
        let digits = s.find(|c: char| c.is_ascii_digit()).unwrap();
        format!("${}${}", &s[..digits], &s[digits..])
    };
    s.split(':').map(one).collect::<Vec<_>>().join(":")
}

fn cases() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for line in CASES.lines() {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word.is_empty() || word == "#" {
            continue;
        }
        if word == "case" {
            cases.push(Case {
                name: rest.to_owned(),
                ..Case::default()
            });
            let options = &mut cases.last_mut().unwrap().model.options;
            options.central = true;
            options.scaling = false;
            options.require_bounds = false;
            continue;
        }
        let case = cases.last_mut().unwrap();
        let model = &mut case.model;
        match word {
            "max" => (model.goal, model.objective) = (SolverGoal::Max, Some(at(rest))),
            "min" => (model.goal, model.objective) = (SolverGoal::Min, Some(at(rest))),
            "value" => {
                let (v, cell) = rest.split_once(' ').unwrap();
                model.goal = SolverGoal::Value(v.parse().unwrap());
                model.objective = Some(at(cell));
            }
            "none" => {}
            "by" => model.variables = rest.split(',').map(range).collect(),
            "engine" => {
                model.engine = match rest {
                    "simplex" => SolverEngine::Simplex,
                    "grg" => SolverEngine::Grg,
                    _ => SolverEngine::Evolutionary,
                }
            }
            "st" => {
                let parts: Vec<&str> = rest.split(' ').collect();
                let relation = SolverRelation::ALL
                    .into_iter()
                    .find(|r| r.label() == parts[1])
                    .unwrap();
                let right = match parts.get(2) {
                    None => String::new(),
                    Some(r) if r.starts_with(|c: char| c.is_ascii_alphabetic()) => dollars(r),
                    Some(r) => (*r).to_owned(),
                };
                model.constraints.push(SolverConstraint {
                    left: range(parts[0]),
                    relation,
                    right,
                });
            }
            "option" => {
                let (name, value) = rest.split_once(' ').unwrap();
                let options = &mut model.options;
                match name {
                    "IntTolerance" => {
                        options.integer_tolerance = value.parse::<f64>().unwrap() / 100.;
                    }
                    "AssumeNonNeg" => model.non_negative = value == "TRUE",
                    "MultiStart" => options.multistart = value == "TRUE",
                    "Scaling" => options.scaling = value == "TRUE",
                    "RandomSeed" => options.seed = value.parse().unwrap(),
                    _ => panic!("{name}"),
                }
            }
            "result" => case.result = rest.parse().unwrap(),
            "report" => {}
            "after" => {
                let (cell, value) = rest.split_once(' ').unwrap_or((rest, ""));
                case.after.push((at(cell), value.to_owned()));
            }
            "name" => {
                let (name, value) = rest.split_once(" =").unwrap();
                case.names.push((name.to_owned(), value.to_owned()));
            }
            cell => {
                let input = rest.strip_prefix("= ").unwrap();
                case.cells.push((at(cell), input.to_owned()));
            }
        }
    }
    cases
}

fn book_of(case: &Case) -> (Book, SheetId) {
    let mut book = Book::new();
    let s = book.first_sheet();
    for (cell, input) in &case.cells {
        book.set_input(s, *cell, input).unwrap();
    }
    (book, s)
}

/// Models zcel ends with another message than Excel, each with zcel's.
const OTHER_MESSAGE: [(&str, SolverResult); 8] = [
    // Text or TRUE where a constraint's right side is read: Excel says
    // "Variable bounds conflict in binary or alldifferent constraint"
    // (19), of a model with neither.
    ("rv-text-right-side", SolverResult::ErrorValue),
    ("rv-boolean-right-side", SolverResult::ErrorValue),
    // Text as a variable's bound: Excel leaves the bound out and finds
    // the objective without end (4).
    ("rv-text-bound", SolverResult::ErrorValue),
    // Without scaling Excel's Simplex calls this bounded model unbounded
    // (4); its optimum is 9E+17, which zcel finds.
    ("rv-big-and-small", SolverResult::Found),
    // Excel says "converged" (1) where zcel says "found" (0), at an
    // answer as good.
    ("rv-grg-if-slope", SolverResult::Found),
    ("rv-grg-scales", SolverResult::Found),
    ("rv-grg-tie-ridge", SolverResult::Found),
    // The same answer, 79, which is the best there is: Excel says so (0),
    // zcel that it is within tolerance (14).
    ("rv-integer-tolerance", SolverResult::WithinTolerance),
];

#[test]
fn review_models_end_as_excels_do() {
    let mut wrong = Vec::new();
    for case in cases() {
        let (book, s) = book_of(&case);
        let mut fail = |what: String| wrong.push(format!("{}: {what}", case.name));
        let answer = match book.solve(s, &case.model) {
            Ok(a) => a,
            Err(e) => {
                fail(format!("refused ({e}), Excel {}", case.result));
                continue;
            }
        };
        let other = OTHER_MESSAGE.iter().find(|(name, _)| *name == case.name);
        let same = match other {
            Some((_, ours)) => answer.result == *ours && ours.code() != case.result,
            None => answer.result.code() == case.result,
        };
        if !same {
            fail(format!("{:?}, Excel {}", answer.result, case.result));
        }
        if !answer.result.is_solution() || case.result > 2 {
            continue;
        }
        let Some(cell) = case.model.objective else {
            continue;
        };
        let excel = case.after.iter().rfind(|(c, _)| *c == cell).unwrap();
        let Ok(excel) = excel.1.parse::<f64>() else {
            continue;
        };
        let ours = answer.objective.unwrap().1.unwrap();
        let close = 1e-6 * excel.abs().max(1.);
        let linear = case.model.engine == SolverEngine::Simplex;
        let good = match case.model.goal {
            SolverGoal::Max if !linear => ours >= excel - close,
            SolverGoal::Min if !linear => ours <= excel + close,
            _ => (ours - excel).abs() <= close,
        };
        if !good {
            fail(format!("objective {ours}, Excel {excel}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The names zcel keeps a model in are, where Excel's macros wrote the
/// same name, the text Excel wrote.
#[test]
fn the_names_written_are_excels() {
    let mut wrong = Vec::new();
    for case in cases() {
        let (mut book, s) = book_of(&case);
        let Some(read) = ({
            let mut b = book.clone();
            for (name, value) in &case.names {
                b.define_name(name, Some(s), value).unwrap();
            }
            b.solver_model(s)
        }) else {
            continue;
        };
        book.set_solver_model(s, Some(&read));
        for (name, value) in &case.names {
            let ours = book.name_formula(name, Some(s)).map(str::to_owned);
            // Yes and no of a macro's option are 1 and 0, of the dialog 1 and 2.
            let flag = ["solver_scl", "solver_msl", "solver_neg"].contains(&name.as_str());
            let same = match &ours {
                Some(o) if flag => (o == "1") == (value == "1"),
                Some(o) => o == value,
                None => false,
            };
            if !same {
                wrong.push(format!("{}: {name} {ours:?}, Excel {value}", case.name));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

// ---- The model in the file ----------------------------------------------

/// A file's `solver_num` is anything its writer liked.
#[test]
fn a_count_of_constraints_without_end_is_not_counted_through() {
    for count in ["1E+300", "2147483647", "-5", "1/0", "\"many\""] {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "1").unwrap();
        book.set_input(s, at("B1"), "=A1*2").unwrap();
        for (name, value) in [
            ("solver_adj", "Sheet1!$A$1"),
            ("solver_opt", "Sheet1!$B$1"),
            ("solver_lhs1", "Sheet1!$B$1"),
            ("solver_rel1", "1"),
            ("solver_rhs1", "4"),
            ("solver_num", count),
        ] {
            book.define_name(name, Some(s), value).unwrap();
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(book.solver_model(s));
        });
        let model = rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("solver_num ={count}: reading the model did not end"));
        assert!(model.unwrap().constraints.len() <= 1, "{count}");
    }
}

/// Text and empty cells among the variables start at 0, as in Excel, and
/// what is found replaces them.
#[test]
fn variables_that_hold_text_or_nothing_start_at_nought() {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "abc").unwrap();
    book.set_input(s, at("B1"), "=3*N(A1)+2*A2").unwrap();
    book.set_input(s, at("B2"), "=N(A1)+A2").unwrap();
    let model = SolverModel {
        objective: Some(at("B1")),
        variables: vec![range("A1:A2")],
        constraints: vec![SolverConstraint {
            left: range("B2"),
            relation: SolverRelation::AtMost,
            right: "4".to_owned(),
        }],
        engine: SolverEngine::Simplex,
        ..SolverModel::default()
    };
    let answer = book.solve(s, &model).unwrap();
    assert_eq!(answer.result, SolverResult::Found);
    assert_eq!(answer.objective.unwrap().1, Some(12.));
}

/// How long GRG is deaf: it looks at the clock and asks whether to go
/// on only when it tries the model, and between two trials it works out
/// a direction, which among many variables takes the cube of their
/// number.
#[test]
fn grg_is_not_deaf_for_long_among_many_variables() {
    struct M<F> {
        f: F,
        last: Instant,
        gap: Duration,
    }
    impl<F: FnMut(&[f64]) -> Option<(f64, Vec<(f64, f64)>)>> SolverTrials for M<F> {
        fn trial(&mut self, x: &[f64]) -> Option<SolverTrial> {
            self.gap = self.gap.max(self.last.elapsed());
            let t = (self.f)(x).map(|(objective, rows)| SolverTrial { objective, rows });
            self.last = Instant::now();
            t
        }

        fn go_on(&mut self, _: SolverProgress) -> bool {
            self.gap = self.gap.max(self.last.elapsed());
            self.last = Instant::now();
            true
        }
    }
    for n in [150, 300, 600] {
        let (f, p) = chain(n);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut m = M {
                f,
                last: Instant::now(),
                gap: Duration::ZERO,
            };
            let options = SolverOptions {
                iterations: Some(3),
                ..SolverOptions::default()
            };
            let solved = solve(&mut m, &p, SolverEngine::Grg, &options);
            let _ = tx.send((solved.result, m.gap));
        });
        let got = rx.recv_timeout(Duration::from_secs(300));
        let (result, gap) = got.unwrap_or_else(|_| panic!("{n} variables: no end in 300 s"));
        println!("{n} variables: {result:?}, longest time deaf {gap:?}");
        assert!(
            gap < Duration::from_secs(2),
            "{n} variables: {gap:?} without a look at the clock"
        );
    }
}

/// More variables than the search can keep the squares of are refused at
/// once, not worked on without end.
#[test]
fn grg_refuses_more_variables_than_it_can_hold() {
    let (f, p) = many(1_001);
    let options = SolverOptions::default();
    let got = timed(f, p, SolverEngine::Grg, options, None, WITHIN);
    let (solved, took) = got.expect("it ended");
    assert_eq!(solved.result, SolverResult::TooLarge);
    assert!(took < SOON, "{took:?}");
}

/// A name of the user's own that begins as Solver's do is not Solver's:
/// keeping or clearing a model leaves it.
#[test]
fn a_name_of_the_users_that_begins_like_solvers_is_kept() {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "1").unwrap();
    book.define_name("Solver_Budget", Some(s), "40").unwrap();
    book.set_input(s, at("B1"), "=A1*Solver_Budget").unwrap();
    let model = SolverModel {
        objective: Some(at("B1")),
        variables: vec![range("A1")],
        ..SolverModel::default()
    };
    book.set_solver_model(s, Some(&model));
    assert_eq!(book.name_formula("Solver_Budget", Some(s)), Some("40"));
    book.set_solver_model(s, None);
    assert_eq!(book.name_formula("Solver_Budget", Some(s)), Some("40"));
    assert_eq!(
        book.get(s, at("B1")),
        Some(&zcel_core::CellValue::Number(40.))
    );
}
