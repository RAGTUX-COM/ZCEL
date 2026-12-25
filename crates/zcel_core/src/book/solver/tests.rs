use super::*;
use crate::{Axis, LineEdit};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(s: &str) -> CellRange {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    CellRange::new(at(a), at(b))
}

fn book(cells: &[(&str, &str)]) -> (Book, SheetId) {
    let mut book = Book::new();
    let s = book.first_sheet();
    for (cell, input) in cells {
        book.set_input(s, at(cell), input).unwrap();
    }
    (book, s)
}

fn constraint(left: &str, relation: SolverRelation, right: &str) -> SolverConstraint {
    SolverConstraint {
        left: range(left),
        relation,
        right: right.to_owned(),
    }
}

fn mix() -> (Book, SheetId, SolverModel) {
    let (book, s) = book(&[
        ("A1", "20"),
        ("B1", "20"),
        ("C1", "20"),
        ("A3", "=2*A1+3*B1+C1"),
        ("A4", "=4*A1+B1+2*C1"),
        ("A5", "=3*A1+4*B1+2*C1"),
        ("B3", "500"),
        ("B4", "1100"),
        ("B5", "800"),
        ("D1", "=5*A1+4*B1+3*C1"),
    ]);
    let model = SolverModel {
        objective: Some(at("D1")),
        variables: vec![range("A1:C1")],
        constraints: vec![constraint("A3:A5", SolverRelation::AtMost, "$B$3:$B$5")],
        engine: SolverEngine::Simplex,
        ..SolverModel::default()
    };
    (book, s, model)
}

#[test]
fn a_model_is_kept_in_hidden_names_and_read_back() {
    let (mut book, s, mut model) = mix();
    book.rename_sheet(s, "My Mix").unwrap();
    assert_eq!(book.solver_model(s), None);
    model.variables.push(range("F2"));
    model.goal = SolverGoal::Value(12.5);
    model.constraints.extend([
        constraint("A1", SolverRelation::Integer, ""),
        constraint("B1:C1", SolverRelation::AllDifferent, ""),
        constraint("A3", SolverRelation::AtLeast, "C3+1"),
        constraint("A4", SolverRelation::Equal, "7"),
    ]);
    model.options.max_time = Some(40);
    model.options.seed = 3;
    model.options.central = true;
    model.non_negative = false;
    assert!(book.set_solver_model(s, Some(&model)).is_empty());
    let formula = |name: &str| book.name_formula(name, Some(s)).unwrap().to_owned();
    assert_eq!(formula("solver_adj"), "'My Mix'!$A$1:$C$1,'My Mix'!$F$2");
    assert_eq!(formula("solver_rhs2"), "\"integer\"");
    assert_eq!(formula("solver_rhs4"), "'My Mix'!C3+1");
    assert_eq!(formula("solver_tim"), "40");
    assert_eq!(formula("solver_itr"), "2147483647");
    assert_eq!(formula("solver_neg"), "2");
    assert!(book.names().iter().all(|n| n.hidden()));
    let mut read = book.solver_model(s).unwrap();
    assert_eq!(read.constraints[3].right, "'My Mix'!C3+1");
    read.constraints[3].right = "C3+1".to_owned();
    assert_eq!(read, model);
    // Being names, they follow the cells.
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 2))
        .unwrap();
    let moved = book.solver_model(s).unwrap();
    assert_eq!(moved.objective, Some(at("D3")));
    assert_eq!(moved.variables, [range("A3:C3"), range("F4")]);
    let old = book.set_solver_model(s, None);
    assert_eq!((book.solver_model(s), book.names().len()), (None, 0));
    book.put_solver_names(s, old);
    assert_eq!(book.solver_model(s), Some(moved));
}

#[test]
fn a_model_is_solved_without_touching_the_book() {
    let (book, s, model) = mix();
    let answer = book.solve(s, &model).unwrap();
    assert_eq!(answer.result, SolverResult::Found);
    assert_eq!(
        answer.values(),
        [(at("A1"), 200.), (at("B1"), 0.), (at("C1"), 100.)]
    );
    assert_eq!(answer.objective, Some((Some(240.), Some(1300.))));
    let limits: Vec<_> = answer
        .compared
        .iter()
        .map(|c| (c.value.unwrap(), c.limit.unwrap(), c.right.as_str()))
        .collect();
    assert_eq!(
        limits,
        [
            (500., 500., "$B$3"),
            (1000., 1100., "$B$4"),
            (800., 800., "$B$5")
        ]
    );
    assert_eq!(book.get(s, at("D1")), Some(&CellValue::Number(240.)));
}

#[test]
fn what_is_compared_may_be_a_formula_or_vary_itself() {
    let (mut book, s, mut model) = mix();
    book.set_input(s, at("E1"), "=A1/2").unwrap();
    model.constraints = vec![
        constraint("A3:A5", SolverRelation::AtMost, "400+100"),
        constraint("B1", SolverRelation::AtLeast, "E1"),
        constraint("C1", SolverRelation::AtMost, "A1"),
    ];
    let answer = book.solve(s, &model).unwrap();
    let v: Vec<f64> = answer.values().iter().map(|v| v.1).collect();
    assert_eq!(answer.result, SolverResult::Found);
    assert!(v[1] >= v[0] / 2. - 1e-6 && v[2] <= v[0] + 1e-6, "{v:?}");
    // With B1 = A1/2 and C1 = A1 the last row allows 500/7 of each.
    let best = 5. * 500. / 7. + 4. * 250. / 7. + 3. * 500. / 7.;
    assert!((answer.objective.unwrap().1.unwrap() - best).abs() < 1e-6);
}

#[test]
fn a_model_that_cannot_be_is_refused() {
    let (mut book, s, model) = mix();
    let refused = |book: &Book, change: &dyn Fn(&mut SolverModel)| {
        let mut m = model.clone();
        change(&mut m);
        book.solve(s, &m).unwrap_err()
    };
    use SolverModelError as E;
    assert_eq!(
        refused(&book, &|m| m.objective = Some(at("B3"))),
        E::ObjectiveNotFormula
    );
    assert_eq!(refused(&book, &|m| m.variables.clear()), E::NoVariables);
    assert_eq!(
        refused(&book, &|m| m.variables = vec![range("A1:A3")]),
        E::VariableIsFormula(at("A3"))
    );
    assert_eq!(
        refused(&book, &|m| m.constraints =
            vec![constraint("A3", SolverRelation::Integer, "")]),
        E::NotVariables
    );
    for right in ["B3:B4", "abc(", ""] {
        assert_eq!(
            refused(&book, &|m| m.constraints[0].right = right.to_owned()),
            E::Constraint(0),
            "{right}"
        );
    }
    // Bounds that leave a binary variable no room.
    book.set_input(s, at("E1"), "2").unwrap();
    let mut m = model.clone();
    m.constraints = vec![
        constraint("A1", SolverRelation::Binary, ""),
        constraint("A1", SolverRelation::AtLeast, "E1"),
    ];
    assert_eq!(
        book.solve(s, &m).unwrap().result,
        SolverResult::BoundsConflict
    );
}

/// Excel's Answer report of the same model (Excel 16.0 build 20625), but
/// for the time it took and the counts.
#[test]
fn the_answer_report_is_excels() {
    let (mut book, s) = book(&[
        ("A1", "Item"),
        ("B1", "TV"),
        ("C1", "Stereo"),
        ("D1", "Speaker"),
        ("A2", "Make"),
        ("B2", "20"),
        ("C2", "20"),
        ("D2", "20"),
        ("A4", "Chassis"),
        ("A5", "Tube"),
        ("A6", "Cone"),
        ("B4", "=2*B2+3*C2+D2"),
        ("B5", "=4*B2+C2+2*D2"),
        ("B6", "=3*B2+4*C2+2*D2"),
        ("C4", "500"),
        ("C5", "1100"),
        ("C6", "800"),
        ("A8", "Profit"),
        ("B8", "=5*B2+4*C2+3*D2"),
    ]);
    let mut model = SolverModel {
        objective: Some(at("B8")),
        variables: vec![range("B2:D2")],
        constraints: vec![
            constraint("B4:B6", SolverRelation::AtMost, "$C$4:$C$6"),
            constraint("C2", SolverRelation::AtMost, "150"),
        ],
        engine: SolverEngine::Simplex,
        ..SolverModel::default()
    };
    model.options.scaling = false;
    let answer = book.solve(s, &model).unwrap();
    assert_eq!(
        answer.reports(),
        [SolverReport::Answer, SolverReport::Sensitivity]
    );
    let report = book.solver_report(&answer, SolverReport::Answer, "Book1", "now");
    assert_eq!(book.sheet_name(report), "Answer Report 1");
    assert_eq!(book.sheet_index(report), Some(0));
    let text = |book: &Book, sheet: SheetId, rows: std::ops::Range<u32>| -> Vec<String> {
        rows.filter_map(|r| {
            let cells: Vec<String> = (0..8)
                .filter_map(|c| book.display(sheet, CellRef::new(r, c)))
                .filter(|t| !t.is_empty())
                .collect();
            (!cells.is_empty()).then(|| format!("{}: {}", r + 1, cells.join(" | ")))
        })
        .collect()
    };
    let shown = text(&book, report, 0..40);
    let expected = "\
1: Microsoft Excel 16.0 Answer Report
2: Worksheet: [Book1]Sheet1
3: Report Created: now
4: Result: Solver found a solution. All Constraints and optimality conditions are satisfied.
5: Solver Engine
6: Engine: Simplex LP
9: Solver Options
10: Max Time Unlimited,  Iterations Unlimited, Precision 0.000001
11: Max Subproblems Unlimited, Max Integer Sols Unlimited, Integer Tolerance 1%, Assume NonNegative
14: Objective Cell (Max)
15: Cell | Name | Original Value | Final Value
16: $B$8 | Profit TV | 240 | 1300
19: Variable Cells
20: Cell | Name | Original Value | Final Value | Integer
21: $B$2 | Make TV | 20 | 200 | Contin
22: $C$2 | Make Stereo | 20 | 0 | Contin
23: $D$2 | Make Speaker | 20 | 100 | Contin
26: Constraints
27: Cell | Name | Cell Value | Formula | Status | Slack
28: $B$4 | Chassis TV | 500 | $B$4<=$C$4 | Binding | 0
29: $B$5 | Tube TV | 1000 | $B$5<=$C$5 | Not Binding | 100
30: $B$6 | Cone TV | 800 | $B$6<=$C$6 | Binding | 0
31: $C$2 | Make Stereo | 0 | $C$2<=150 | Not Binding | 150";
    let shown: Vec<&str> = shown
        .iter()
        .map(String::as_str)
        .filter(|l| !l.starts_with("7:") && !l.starts_with("8:"))
        .collect();
    assert_eq!(shown.join("\n"), expected);

    // Worked out by hand: the basis is TV and Speaker, the prices 1 and 1.
    let report = book.solver_report(&answer, SolverReport::Sensitivity, "Book1", "now");
    let shown = text(&book, report, 5..40).join("\n");
    assert_eq!(
        shown,
        "\
6: Variable Cells
7: Final | Reduced | Objective | Allowable | Allowable
8: Cell | Name | Value | Cost | Coefficient | Increase | Decrease
9: $B$2 | Make TV | 200 | 0 | 5 | 1 | 0.5
10: $C$2 | Make Stereo | 0 | -3 | 4 | 3 | 1E+30
11: $D$2 | Make Speaker | 100 | 0 | 3 | 0.333333333 | 0.5
13: Constraints
14: Final | Shadow | Constraint | Allowable | Allowable
15: Cell | Name | Value | Price | R.H. Side | Increase | Decrease
16: $B$4 | Chassis TV | 500 | 1 | 500 | 33.33333333 | 100
17: $B$5 | Tube TV | 1000 | 0 | 1100 | 1E+30 | 100
18: $B$6 | Cone TV | 800 | 1 | 800 | 200 | 50"
    );
}

/// The cells Excel's Save Model wrote for such a model (Excel 16.0 build
/// 20625), and the model read from them.
#[test]
fn a_model_is_saved_in_cells_and_loaded_as_excels() {
    let (mut book, s) = book(&[("A1", "1"), ("A2", "0"), ("B1", "=A1+A2")]);
    let mut model = SolverModel {
        objective: Some(at("B1")),
        goal: SolverGoal::Value(5.),
        variables: vec![range("A1:A3"), range("D1")],
        constraints: vec![
            constraint("A1", SolverRelation::AtMost, "3"),
            constraint("A1:A3", SolverRelation::AllDifferent, ""),
            constraint("A1", SolverRelation::Integer, ""),
            constraint("A2", SolverRelation::Binary, ""),
            constraint("A1:A3", SolverRelation::AtMost, "$C$1:$C$3"),
            constraint("B3", SolverRelation::AtLeast, "C3+1"),
        ],
        engine: SolverEngine::Simplex,
        ..SolverModel::default()
    };
    let o = &mut model.options;
    (o.max_time, o.iterations) = (Some(77), Some(55));
    (o.precision, o.integer_tolerance, o.scaling) = (0.0001, 0.03, false);
    (o.convergence, o.population, o.seed) = (0.002, 44, 9);
    (o.require_bounds, o.mutation) = (false, 0.2);
    (o.max_subproblems, o.max_feasible) = (Some(888), Some(99));
    o.time_without_improvement = 33;
    book.apply_inputs(&book.solver_model_cells(s, &model, at("H1")));
    let held: Vec<String> = (0..10)
        .map(|r| book.input(s, CellRef::new(r, 7)).unwrap().into_owned())
        .collect();
    assert_eq!(
        held,
        [
            "=$B$1=5",
            "=COUNT($A$1:$A$3,$D$1)",
            "=$A$1<=3",
            "=$A$1=INT($A$1)",
            "=($A$2=0)+($A$2=1)=1",
            "=$A$1:$A$3<=$C$1:$C$3",
            "=$B$3>=C3+1",
            "={77,55,0.0001,0.03,TRUE,FALSE,FALSE,1,2,1,0.002,TRUE}",
            "={77,55,2,44,9,FALSE,FALSE,0.2,888,99,FALSE,33}",
            "=$A$1:$A$3=COUNT($A$1:$A$3)",
        ]
    );
    // An array formula of one cell does not spill.
    assert_eq!(book.get(s, at("I8")), None);
    let last = model.constraints.remove(1);
    model.constraints.push(last);
    assert_eq!(book.read_solver_model(s, range("H1:H12")), Ok(model));
    assert!(book.read_solver_model(s, range("A1:A3")).is_err());
}
