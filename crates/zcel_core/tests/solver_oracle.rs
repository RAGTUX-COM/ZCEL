//! Solver against Excel's: the models of
//! `tools/oracle/windows/solver-cases.txt`, solved by Excel's add-in
//! (`make-solver.ps1`, which wrote `excel-oracle/solver.txt`), are solved
//! here and must end with the same message. A linear model's optimum must
//! be Excel's; that of a nonlinear one, a local optimum, at least as good
//! as Excel's from the same start. The names Excel kept each model in are
//! read, and must give the model the case describes.

use zcel_core::{
    Book, CellRange, CellRef, CellValue, SheetId, SolverConstraint, SolverEngine, SolverGoal,
    SolverModel, SolverRelation, SolverResult,
};

const CASES: &str = include_str!("excel-oracle/solver.txt");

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

/// `A1:B2` with its `$`.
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
            // What Excel takes an option it has no name for as.
            let options = &mut cases.last_mut().unwrap().model.options;
            options.central = false;
            options.scaling = false;
            options.require_bounds = false;
            options.integer_tolerance = 0.;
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
                    Some(r) => r.parse::<f64>().unwrap().to_string(),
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
                    "RequireBounds" => options.require_bounds = value == "TRUE",
                    "Derivatives" => options.central = value == "2",
                    "Convergence" => options.convergence = value.parse().unwrap(),
                    "MaxTime" => options.max_time = value.parse().ok(),
                    "MaxSubproblems" => options.max_subproblems = value.parse().ok(),
                    "MaxIntegerSols" => options.max_feasible = value.parse().ok(),
                    "MultiStart" => options.multistart = value == "TRUE",
                    "RandomSeed" => options.seed = value.parse().unwrap(),
                    "MaxTimeNoImp" => options.time_without_improvement = value.parse().unwrap(),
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

#[test]
fn excels_names_give_the_model() {
    let cases = cases();
    assert!(cases.len() >= 44, "{}", cases.len());
    for case in cases {
        let (mut book, s) = book_of(&case);
        for (name, value) in &case.names {
            book.define_name(name, Some(s), value).unwrap();
        }
        assert_eq!(book.solver_model(s).unwrap(), case.model, "{}", case.name);
    }
}

/// Models zcel ends with another message than Excel, at an answer as good:
/// each with zcel's result.
const OTHER_MESSAGE: [(&str, SolverResult); 9] = [
    // Excel came to the best whole numbers another way, on which nothing
    // within the tolerance was left out.
    ("knapsack-9", SolverResult::WithinTolerance),
    ("knapsack-14", SolverResult::WithinTolerance),
    ("knapsack-17", SolverResult::WithinTolerance),
    ("knapsack-22", SolverResult::WithinTolerance),
    ("knapsack-12-one-percent", SolverResult::WithinTolerance),
    // A flat bottom, come to in smaller and smaller steps.
    ("grg-fourth", SolverResult::Converged),
    ("grg-fourth-plus-1", SolverResult::Converged),
    ("grg-fourth-forward", SolverResult::Converged),
    // Excel's last steps changed the objective too little; zcel is at the
    // optimum.
    ("break-even-price-central", SolverResult::Found),
];

/// Excel leaves out every bound of a side on which one is text, and ends
/// at an answer that breaks the others.
const BROKEN_BOUND: [&str; 2] = [
    "text-lower-bound-beside-good",
    "text-lower-bound-before-good",
];

#[test]
fn models_end_as_excels_do() {
    let mut wrong = Vec::new();
    for case in cases() {
        let (book, s) = book_of(&case);
        let answer = book.solve(s, &case.model).unwrap();
        let mut fail = |what: String| wrong.push(format!("{}: {what}", case.name));
        let other = OTHER_MESSAGE.iter().find(|(name, _)| *name == case.name);
        let same = match other {
            Some((_, ours)) => answer.result == *ours,
            None => answer.result.code() == case.result,
        };
        if !same {
            fail(format!("{:?}, Excel {}", answer.result, case.result));
        }
        if !matches!(
            answer.result,
            SolverResult::Found | SolverResult::Converged | SolverResult::Probably
        ) {
            continue;
        }
        for c in &answer.compared {
            if BROKEN_BOUND.contains(&case.name.as_str()) {
                break;
            }
            // A bound that is text is none.
            let (Some(left), Some(right)) = (c.value, c.limit) else {
                continue;
            };
            let off = match c.sense {
                zcel_core::Sense::AtMost => left - right,
                zcel_core::Sense::AtLeast => right - left,
                zcel_core::Sense::Equal => (left - right).abs(),
            };
            if off > 1e-6 * right.abs().max(1.) {
                fail(format!("{} {left} against {right}", c.cell));
            }
        }
        let Some(cell) = case.model.objective else {
            continue;
        };
        let excel = case.after.iter().rfind(|(c, _)| *c == cell).unwrap();
        let excel: f64 = excel.1.parse().unwrap();
        let ours = answer.objective.unwrap().1.unwrap();
        let close = 1e-6 * excel.abs().max(1.);
        let linear = case.model.engine == SolverEngine::Simplex;
        let good = match case.model.goal {
            SolverGoal::Max if !linear => ours >= excel - close,
            SolverGoal::Min if !linear => ours <= excel + close,
            _ => (ours - excel).abs() <= close,
        };
        if !good {
            fail(format!("{ours}, Excel {excel}"));
        }
        // Where the optimum is the only one its cells are Excel's too.
        let unique = !["staffing", "transport", "cutting-stock", "knapsack-19"]
            .contains(&case.name.as_str());
        if linear && unique {
            for (cell, value) in answer.values() {
                let excel = case.after.iter().find(|(c, _)| *c == cell).unwrap();
                let excel: f64 = excel.1.parse().unwrap();
                if (value - excel).abs() > 1e-6 * excel.abs().max(1.) {
                    fail(format!("{cell} {value}, Excel {excel}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two models for the Evolutionary engine. Excel's asks the user when it
/// has seen its fill of solutions, so its answers were read once by hand
/// (Excel 16.0 build 20625, seed 1) and are not in the file: the shortest
/// tour of six places, 22.447170528427765, and -18.445194415310226 for
/// the bumpy sum, whose least value is a little below.
#[test]
fn evolution_does_as_well_as_excels() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let places = [(0, 0), (5, 5), (0, 4), (6, 0), (2, 7), (5, 2)];
    for (i, (x, y)) in places.into_iter().enumerate() {
        let (row, next) = (i + 1, (i + 1) % 6 + 1);
        for (cell, input) in [
            (format!("A{row}"), row.to_string()),
            (format!("D{row}"), x.to_string()),
            (format!("E{row}"), y.to_string()),
            (
                format!("B{row}"),
                format!(
                    "=SQRT((INDEX(D$1:D$6,A{row})-INDEX(D$1:D$6,A{next}))^2\
                     +(INDEX(E$1:E$6,A{row})-INDEX(E$1:E$6,A{next}))^2)"
                ),
            ),
        ] {
            book.set_input(s, at(&cell), &input).unwrap();
        }
    }
    book.set_input(s, at("C1"), "=SUM(B1:B6)").unwrap();
    let mut model = SolverModel {
        objective: Some(at("C1")),
        goal: SolverGoal::Min,
        variables: vec![range("A1:A6")],
        engine: SolverEngine::Evolutionary,
        constraints: vec![SolverConstraint {
            left: range("A1:A6"),
            relation: SolverRelation::AllDifferent,
            right: String::new(),
        }],
        ..SolverModel::default()
    };
    model.options.seed = 1;
    // Rounds without anything better end it, not a busy machine; few to a
    // round, or that takes a minute.
    model.options.population = 20;
    model.options.time_without_improvement = 600;
    let answer = book.solve(s, &model).unwrap();
    assert!(answer.result.is_solution());
    let ours = answer.objective.unwrap().1.unwrap();
    assert!((ours - 22.447_170_528_427_765).abs() < 1e-9, "{ours}");

    let mut book = Book::new();
    let s = book.first_sheet();
    for (cell, input) in [
        ("A1", "1"),
        ("A2", "1"),
        ("B1", "=A1*SIN(4*A1)+1.1*A2*SIN(2*A2)"),
    ] {
        book.set_input(s, at(cell), input).unwrap();
    }
    model.objective = Some(at("B1"));
    model.variables = vec![range("A1:A2")];
    model.constraints[0] = SolverConstraint {
        left: range("A1:A2"),
        relation: SolverRelation::AtMost,
        right: "10".to_owned(),
    };
    let answer = book.solve(s, &model).unwrap();
    assert!(answer.result.is_solution());
    let ours = answer.objective.unwrap().1.unwrap();
    assert!(ours <= -18.445, "{ours}");
    assert_eq!(book.get(s, at("A1")), Some(&CellValue::Number(1.)));
}
