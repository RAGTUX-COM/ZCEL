//! Checks the roadmap's M5 performance budget and fails when it is
//! missed: `just perf-check` (a release build; a debug one is far slower).
//!
//! The workbook is the one the benchmarks use: a million cells, 50,000 of
//! them formulas. Budgets are multiplied by `ZCEL_PERF_SLACK` (default 1),
//! which CI sets above 1 because its machines are slower and noisier than
//! a desk; the point there is to catch a change that makes something
//! several times slower, not one that costs a few percent.

#[path = "../benches/workload.rs"]
mod workload;

use std::time::{Duration, Instant};

use zcel_core::{CalcRun, CellRef};

struct Check {
    name: &'static str,
    budget: Duration,
    took: Duration,
}

/// The fastest of `runs` runs of `f`, which is the least noisy measure.
fn fastest<T>(runs: usize, mut f: impl FnMut() -> T) -> (Duration, T) {
    let mut best: Option<(Duration, T)> = None;
    for _ in 0..runs {
        let start = Instant::now();
        let out = f();
        let took = start.elapsed();
        if best.as_ref().is_none_or(|(b, _)| took < *b) {
            best = Some((took, out));
        }
    }
    best.expect("at least one run")
}

fn main() {
    let slack: f64 = std::env::var("ZCEL_PERF_SLACK")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.);
    let folder = tempfile::tempdir().expect("a folder for the workbook");
    let dir = folder.path();
    let path = workload::big_file(dir);
    let ms = Duration::from_millis;
    let mut checks = Vec::new();

    let (took, loaded) = fastest(3, || zcel_io::load(&path).expect("load the workbook"));
    checks.push(Check {
        name: "open a million cells, 50,000 formulas",
        budget: ms(2_000),
        took,
    });
    let mut book = loaded.book;
    let data = book.sheet_by_name("Data").expect("the Data sheet");
    assert_eq!(
        book.len(data),
        (workload::ROWS * workload::COLS) as usize,
        "every cell was read"
    );

    let mut n = 0u32;
    let (took, ()) = fastest(20, || {
        n += 1;
        // As the window has it, which stops a long calculation.
        CalcRun::lasting(ms(60_000)).watch(|| {
            book.set_input(data, CellRef::new(25_000, 6), &n.to_string())
                .expect("a number");
        });
    });
    checks.push(Check {
        name: "recalculate after one edit",
        budget: ms(16),
        took,
    });

    // A frame at 120 Hz is 8 ms; reading the cells is only part of one.
    let (took, _) = fastest(20, || {
        let mut shown = 0usize;
        for row in 30_000..30_060 {
            for col in 0..workload::COLS {
                let at = CellRef::new(row, col);
                shown += book.display(data, at).map_or(0, |s| s.len());
                std::hint::black_box(book.style_at(data, at));
            }
        }
        shown
    });
    checks.push(Check {
        name: "read one screen of cells",
        budget: ms(2),
        took,
    });

    let (took, ()) = fastest(3, || CalcRun::new().watch(|| book.calculate_all()));
    checks.push(Check {
        name: "recalculate everything",
        budget: ms(500),
        took,
    });

    let (mut list, edits) = workload::sorted_list(200_000, 20_000);
    let (took, ()) = fastest(1, || {
        for edit in &edits {
            list.apply(edit);
        }
    });
    drop(list);
    checks.push(Check {
        name: "clear and sort a list beside 20,000 lookups",
        budget: ms(10_000),
        took,
    });

    // Saving over a file merges into the package already there, as a
    // save in place does; one save first, so every timed one does that.
    let out = dir.join("zcel-perf-save.xlsx");
    zcel_io::save(&book, data, &out).expect("save");
    let (took, ()) = fastest(2, || zcel_io::save(&book, data, &out).expect("save"));
    checks.push(Check {
        name: "save a million cells",
        budget: ms(5_000),
        took,
    });

    // Leaving with `exit` below would leave the folder behind.
    drop(folder);

    let mut failed = false;
    for check in &checks {
        let budget = check.budget.mul_f64(slack);
        let ok = check.took <= budget;
        failed |= !ok;
        println!(
            "{} {:<44} {:>10.2?}  (budget {:.0?})",
            if ok { "ok  " } else { "SLOW" },
            check.name,
            check.took,
            budget
        );
    }
    if failed {
        std::process::exit(1);
    }
}
