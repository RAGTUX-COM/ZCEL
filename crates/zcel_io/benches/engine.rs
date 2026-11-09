//! Benchmarks of the engine and the file readers: `just bench`.
//!
//! The big workbook is the one the roadmap's M5 exit criterion names: a
//! million cells, 50,000 of them formulas.

mod workload;

use std::path::PathBuf;
use std::sync::OnceLock;

use divan::{Bencher, black_box};
use zcel_core::{Book, CellRef, SheetId};

fn main() {
    divan::main();
}

fn bench_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

fn big_path() -> &'static PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| workload::big_file(&bench_dir()))
}

/// Built once and cloned from, since building it is what `load` measures.
/// Per thread because a book is not `Sync`; the benchmarks run on one.
fn big_book() -> &'static Book {
    thread_local! {
        static BOOK: &'static Book = Box::leak(Box::new(workload::big_book()));
    }
    BOOK.with(|book| *book)
}

fn data(book: &Book) -> SheetId {
    book.sheet_by_name("Data").expect("the Data sheet")
}

#[divan::bench(sample_count = 5, sample_size = 1)]
fn load_million_cells(bencher: Bencher) {
    let path = big_path();
    bencher.bench_local(|| zcel_io::load(path).expect("load").book);
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn save_million_cells(bencher: Bencher) {
    let book = big_book();
    let out = bench_dir().join("zcel-bench-save.xlsx");
    bencher.bench_local(|| zcel_io::save(book, data(book), &out).expect("save"));
}

#[divan::bench(sample_count = 5, sample_size = 1)]
fn recalculate_everything(bencher: Bencher) {
    bencher
        .with_inputs(|| big_book().clone())
        .bench_local_values(|mut book| {
            book.calculate_all();
            book
        });
}

/// One number typed into the middle of the sheet: its row's formula, the
/// running total below it and the whole-column summaries recalculate.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn recalculate_one_edit(bencher: Bencher) {
    let mut book = big_book().clone();
    let sheet = data(&book);
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        book.set_input(sheet, CellRef::new(25_000, 6), &n.to_string())
            .expect("a number");
    });
}

/// The same edit where nothing but one formula reads the cell.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn recalculate_one_edit_one_reader(bencher: Bencher) {
    let mut book = big_book().clone();
    let sheet = data(&book);
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        book.set_input(sheet, CellRef::new(25_004, 17), &n.to_string())
            .expect("a number");
    });
}

#[divan::bench(sample_count = 10, sample_size = 1)]
fn spill_hundred_thousand(bencher: Bencher) {
    bencher
        .with_inputs(|| {
            let mut book = Book::new();
            let sheet = book.first_sheet();
            book.set_input(sheet, CellRef::new(0, 2), "=SUM(A1:A100000)")
                .unwrap();
            book
        })
        .bench_local_values(|mut book| {
            let sheet = book.first_sheet();
            book.set_input(sheet, CellRef::new(0, 0), "=SEQUENCE(100000)")
                .unwrap();
            book
        });
}

#[divan::bench(sample_count = 10, sample_size = 1)]
fn read_a_spill(bencher: Bencher) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "=SEQUENCE(100000)")
        .unwrap();
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        book.set_input(sheet, CellRef::new(0, 2), &format!("=SUM(A1#)+{n}"))
            .unwrap();
    });
}

const LOOKUP_ROWS: u32 = 100_000;
const LOOKUPS: u32 = 10_000;

/// Recalculates `LOOKUPS` lookups over the same `LOOKUP_ROWS` keys, from a
/// copy of the book, which starts without the indexes building it made:
/// the first lookup searches cell by cell, the second builds an index,
/// and the rest use it.
fn lookups(bencher: Bencher, formula: &str) {
    let book = workload::lookup_book(LOOKUP_ROWS, LOOKUPS, formula);
    bencher
        .with_inputs(|| book.clone())
        .bench_local_values(|mut book| {
            book.calculate_all();
            book
        });
}

/// One lookup entered over `LOOKUP_ROWS` keys no lookup searched before,
/// which searches them cell by cell.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn one_lookup_100k(bencher: Bencher) {
    let book = workload::lookup_book(LOOKUP_ROWS, 0, "");
    bencher
        .with_inputs(|| book.clone())
        .bench_local_values(|mut book| {
            let sheet = book.first_sheet();
            book.set_input(sheet, CellRef::new(0, 3), "=VLOOKUP(\"k123\",A:B,2,FALSE)")
                .expect("a formula");
            book
        });
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn vlookup_exact_100k(bencher: Bencher) {
    lookups(bencher, "=VLOOKUP(C{row},A$1:B${rows},2,FALSE)");
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn xlookup_100k(bencher: Bencher) {
    lookups(bencher, "=XLOOKUP(C{row},A$1:A${rows},B$1:B${rows})");
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn index_match_100k(bencher: Bencher) {
    lookups(bencher, "=INDEX(B$1:B${rows},MATCH(C{row},A$1:A${rows},0))");
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn countif_100k(bencher: Bencher) {
    lookups(bencher, "=COUNTIF(A$1:A${rows},C{row})");
}

/// What the grid asks of the book for one screen of cells: the value,
/// its number format and its style.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_of_cells(bencher: Bencher) {
    let book = big_book();
    let sheet = data(book);
    bencher.bench_local(|| {
        let mut shown = 0usize;
        for row in 30_000..30_060 {
            for col in 0..workload::COLS {
                let at = CellRef::new(row, col);
                shown += book.display(sheet, at).map_or(0, |s| s.len());
                black_box(book.style_at(sheet, at));
            }
        }
        shown
    });
}

/// The same with a thousand style layers on the sheet, as a long editing
/// session or a heavily formatted file leaves.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_of_styled_cells(bencher: Bencher) {
    let mut book = big_book().clone();
    let sheet = data(&book);
    for i in 0..1_000u32 {
        let at = CellRef::new(i * 40, i % workload::COLS);
        book.set_style(
            sheet,
            zcel_core::CellRange::new(at, at.offset(3, 2)),
            zcel_core::StylePatch {
                bold: Some(i % 2 == 0),
                ..Default::default()
            },
        );
    }
    bencher.bench_local(|| {
        for row in 30_000..30_060 {
            for col in 0..workload::COLS {
                black_box(book.style_at(sheet, CellRef::new(row, col)));
            }
        }
    });
}

#[divan::bench(sample_count = 10, sample_size = 1)]
fn used_range(bencher: Bencher) {
    let book = big_book();
    let sheet = data(book);
    bencher.bench_local(|| book.used_range(sheet));
}

#[divan::bench(sample_count = 5, sample_size = 1)]
fn insert_a_row(bencher: Bencher) {
    bencher
        .with_inputs(|| big_book().clone())
        .bench_local_values(|mut book| {
            let sheet = data(&book);
            book.edit_lines(
                sheet,
                zcel_core::LineEdit {
                    axis: zcel_core::Axis::Rows,
                    start: 10,
                    count: 1,
                    insert: true,
                },
            )
            .expect("room for a row");
            book
        });
}
