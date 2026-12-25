//! Solver models in a file: `solver.xlsx` was made by Excel's Solver
//! add-in (`tools/oracle/windows/make-solver-file.ps1`), one model on each
//! of three sheets, kept in the sheets' hidden names. They are read,
//! solved, written back and read again.

use std::path::Path;

use zcel_core::{
    Book, CellRange, CellRef, SolverConstraint, SolverEngine, SolverGoal, SolverModel,
    SolverRelation, SolverResult,
};

fn range(s: &str) -> CellRange {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    CellRange::new(a.parse().unwrap(), b.parse().unwrap())
}

fn constraint(left: &str, relation: SolverRelation, right: &str) -> SolverConstraint {
    SolverConstraint {
        left: range(left),
        relation,
        right: right.to_owned(),
    }
}

/// The models `make-solver-file.ps1` makes.
fn models() -> [SolverModel; 3] {
    let at = |s: &str| Some(s.parse::<CellRef>().unwrap());
    // What Excel solves with where the file has no name for an option.
    let mut base = SolverModel::default();
    base.options.central = false;
    base.options.integer_tolerance = 0.;
    base.options.scaling = false;
    base.options.require_bounds = false;
    let mix = SolverModel {
        objective: at("D1"),
        variables: vec![range("A1:C1")],
        constraints: vec![constraint("A3:A5", SolverRelation::AtMost, "$B$3:$B$5")],
        engine: SolverEngine::Simplex,
        ..base.clone()
    };
    let mut areas = SolverModel {
        objective: at("B1"),
        goal: SolverGoal::Min,
        variables: vec![range("A1:A2"), range("C1")],
        constraints: vec![
            constraint("A1:A2", SolverRelation::Integer, ""),
            constraint("C1", SolverRelation::Binary, ""),
            constraint("A1", SolverRelation::AtMost, "2*4"),
        ],
        ..base.clone()
    };
    areas.options.max_time = Some(100);
    areas.options.integer_tolerance = 0.;
    areas.options.seed = 5;
    let value = SolverModel {
        objective: at("B1"),
        goal: SolverGoal::Value(7.),
        variables: vec![range("A1")],
        // The file has no `solver_neg` for it, which Excel takes as this.
        non_negative: false,
        ..base
    };
    [mix, areas, value]
}

fn read(book: &Book) -> Vec<SolverModel> {
    book.sheet_ids()
        .iter()
        .filter_map(|s| book.solver_model(*s))
        .collect()
}

#[test]
fn excels_models_are_read_solved_and_written_back() {
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/solver.xlsx"
    ));
    let mut book = zcel_io::load(fixture).unwrap().book;
    let models = models();
    assert_eq!(read(&book), models);
    let sheets = book.sheet_ids().to_vec();
    for (sheet, model) in sheets.iter().zip(&models) {
        let answer = book.solve(*sheet, model).unwrap();
        assert_eq!(answer.result, SolverResult::Found);
    }
    let dir = tempfile::tempdir().unwrap();
    // Untouched, the names are Excel's own still.
    let out = dir.path().join("same.xlsx");
    zcel_io::save_as(&book, sheets[0], &out, Some(fixture)).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(read(&again), models);
    assert_eq!(again.names().len(), book.names().len());
    // Written by zcel, they are the same models.
    for (sheet, model) in sheets.iter().zip(&models) {
        book.set_solver_model(*sheet, Some(model));
    }
    let out = dir.path().join("ours.xlsx");
    zcel_io::save_as(&book, sheets[0], &out, Some(fixture)).unwrap();
    // Set ZCEL_SOLVER_OUT to keep it for `make-solver-file.ps1 -Check`.
    if let Ok(keep) = std::env::var("ZCEL_SOLVER_OUT") {
        std::fs::copy(&out, keep).unwrap();
    }
    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(read(&again), models);
    assert!(again.names().iter().all(|n| n.hidden()));
}
