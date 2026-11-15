//! Benchmarks of the engine and the file readers: `just bench`.
//!
//! The big workbook is the one the roadmap's M5 exit criterion names: a
//! million cells, 50,000 of them formulas.

mod workload;

use std::path::PathBuf;
use std::sync::OnceLock;

use divan::{Bencher, black_box};
use zcel_core::{Book, CellRange, CellRef, MAX_COLS, MAX_ROWS, NumberFormat, SheetId, StylePatch};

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

/// What autosave and background saves do on the UI thread before handing
/// the copy to another thread.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn clone_million_cells(bencher: Bencher) {
    let book = big_book();
    bencher.bench_local(|| book.clone());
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
    lookups_of(bencher, LOOKUPS, formula);
}

/// [`lookups`] with `count` formulas.
fn lookups_of(bencher: Bencher, count: u32, formula: &str) {
    let book = workload::lookup_book(LOOKUP_ROWS, count, formula);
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

/// Fewer formulas for the searches that scanned every cell per call
/// before they had indexes, so the benchmarks of the old code finish.
const SCANNING_LOOKUPS: u32 = 1_000;

#[divan::bench(sample_count = 3, sample_size = 1)]
fn xlookup_next_smaller_100k(bencher: Bencher) {
    lookups_of(
        bencher,
        SCANNING_LOOKUPS,
        "=XLOOKUP({row}*0.97,B$1:B${rows},A$1:A${rows},\"\",-1)",
    );
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn xmatch_next_larger_text_100k(bencher: Bencher) {
    lookups_of(
        bencher,
        SCANNING_LOOKUPS,
        "=XMATCH(C{row}&\"5\",A$1:A${rows},1)",
    );
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn vlookup_wildcard_100k(bencher: Bencher) {
    lookups_of(
        bencher,
        SCANNING_LOOKUPS,
        "=VLOOKUP(C{row}&\"?*\",A$1:B${rows},2,FALSE)",
    );
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn countif_greater_100k(bencher: Bencher) {
    lookups_of(
        bencher,
        SCANNING_LOOKUPS,
        "=COUNTIF(B$1:B${rows},\">\"&{row}*0.97)",
    );
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn sumifs_between_100k(bencher: Bencher) {
    lookups_of(
        bencher,
        SCANNING_LOOKUPS,
        "=SUMIFS(B$1:B${rows},B$1:B${rows},\">=\"&{row}*0.97,B$1:B${rows},\"<\"&{row}*0.97+5)",
    );
}

#[divan::bench(sample_count = 3, sample_size = 1)]
fn countifs_prefix_100k(bencher: Bencher) {
    lookups_of(
        bencher,
        SCANNING_LOOKUPS,
        "=COUNTIFS(A$1:A${rows},C{row}&\"*\",B$1:B${rows},\">500\")",
    );
}

/// DSUM, DCOUNT and DGET over 100,000 records, each with a criteria
/// block of its own.
#[divan::bench(sample_count = 3, sample_size = 1)]
fn database_100k(bencher: Bencher) {
    let book = workload::database_book(LOOKUP_ROWS, SCANNING_LOOKUPS);
    bencher
        .with_inputs(|| book.clone())
        .bench_local_values(|mut book| {
            book.calculate_all();
            book
        });
}

const GROUPBY_ROWS: u32 = 100_000;

/// Calculates eight GROUPBY and PIVOTBY formulas over `GROUPBY_ROWS` rows,
/// from a copy of the book, which keeps no groups from building it.
#[divan::bench(sample_count = 5, sample_size = 1)]
fn groupby_100k(bencher: Bencher) {
    let book = workload::groupby_book(GROUPBY_ROWS);
    bencher
        .with_inputs(|| book.clone())
        .bench_local_values(|mut book| {
            book.calculate_all();
            book
        });
}

/// One value typed into the data of the same eight formulas, which all
/// recalculate over groups that stay the same.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn groupby_edit_value_100k(bencher: Bencher) {
    let mut book = workload::groupby_book(GROUPBY_ROWS);
    let sheet = book.first_sheet();
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        book.set_input(sheet, CellRef::new(50_000, 2), &n.to_string())
            .expect("a number");
    });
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

/// The first row of the screen the screen benchmarks read: 60 rows of
/// [`workload::COLS`] columns, 1,200 cells.
const SCREEN_ROW: u32 = 30_000;

/// Calls `read` for every cell of the screen.
fn each_screen_cell(mut read: impl FnMut(CellRef)) {
    for row in SCREEN_ROW..SCREEN_ROW + 60 {
        for col in 0..workload::COLS {
            read(CellRef::new(row, col));
        }
    }
}

/// Small style layers every ten rows down the whole sheet, a few whole
/// columns and rows, and one over everything: what a heavily formatted
/// sheet or a very long editing session leaves.
fn many_style_layers(count: u32) -> Vec<(CellRange, StylePatch)> {
    let mut layers = vec![(
        CellRange::new(CellRef::new(0, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1)),
        StylePatch {
            italic: Some(true),
            ..StylePatch::default()
        },
    )];
    for i in 0..count {
        let at = CellRef::new((i * 10) % (MAX_ROWS - 4), (i * 7) % workload::COLS);
        let range = match i % 1_000 {
            0 => CellRange::columns(at.col, at.col),
            500 => CellRange::rows_span(at.row, at.row + 1),
            _ => CellRange::new(at, at.offset(2, 1)),
        };
        let patch = match i % 3 {
            0 => StylePatch {
                bold: Some(i % 2 == 0),
                ..StylePatch::default()
            },
            1 => StylePatch {
                fill: Some(Some(zcel_core::Color::rgb(i & 0xFF_FFFF))),
                ..StylePatch::default()
            },
            _ => StylePatch::borders(Some(zcel_core::Border::thin())),
        };
        layers.push((range, patch));
    }
    layers
}

/// A screen of styles with a hundred thousand layers on the sheet, a few
/// of them on the screen.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_with_100k_style_layers(bencher: Bencher) {
    let mut book = big_book().clone();
    let sheet = data(&book);
    book.set_style_layers(sheet, many_style_layers(100_000));
    bencher.bench_local(|| each_screen_cell(|at| _ = black_box(book.style_at(sheet, at))));
}

/// Formatting a block on the screen, reading the screen, and undoing it,
/// with a hundred thousand layers: what each frame of dragging a format
/// costs.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn restyle_a_screen_with_100k_style_layers(bencher: Bencher) {
    let mut book = big_book().clone();
    let sheet = data(&book);
    book.set_style_layers(sheet, many_style_layers(100_000));
    let block = CellRange::new(
        CellRef::new(SCREEN_ROW + 5, 2),
        CellRef::new(SCREEN_ROW + 20, 8),
    );
    let bold = StylePatch {
        bold: Some(true),
        ..StylePatch::default()
    };
    bencher.bench_local(|| {
        let edit = book.set_style(sheet, block, bold);
        each_screen_cell(|at| _ = black_box(book.style_at(sheet, at)));
        book.undo_style(edit);
    });
}

/// A screen of values and number formats with ten thousand format layers
/// on the sheet.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_with_10k_format_layers(bencher: Bencher) {
    let mut book = big_book().clone();
    let sheet = data(&book);
    let formats = ["0.00", "#,##0", "0%", "yyyy-mm-dd", "0.0E+00"].map(NumberFormat::new);
    let layers = (0..10_000u32)
        .map(|i| {
            let at = CellRef::new((i * 97) % (MAX_ROWS - 8), (i * 3) % workload::COLS);
            let range = CellRange::new(at, at.offset(7, 2));
            (range, formats[i as usize % formats.len()].clone())
        })
        .collect();
    book.set_format_layers(sheet, layers);
    bencher.bench_local(|| {
        let mut shown = 0usize;
        each_screen_cell(|at| {
            shown += book.display(sheet, at).map_or(0, |s| s.len());
            black_box(book.format_at(sheet, at));
        });
        shown
    });
}

/// The merged cell of each cell of a screen, with ten thousand merges on
/// the sheet.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_with_10k_merges(bencher: Bencher) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let merges = (0..10_000u32)
        .map(|i| {
            let at = CellRef::new(i * 100 + (i % 7), (i * 3) % workload::COLS);
            CellRange::new(at, at.offset(1, 1))
        })
        .collect();
    book.set_merges(sheet, merges);
    bencher.bench_local(|| each_screen_cell(|at| _ = black_box(book.merge_at(sheet, at))));
}

/// Rows that hold one link or rule each in the two benchmarks below.
const LINKED_ROWS: u32 = 5_000;

fn spread_row(i: u32) -> CellRef {
    CellRef::new(i * 200 + (i % 11), (i * 3) % workload::COLS)
}

/// The link of each cell of a screen, with five thousand links on the
/// sheet.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_with_5k_links(bencher: Bencher) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for i in 0..LINKED_ROWS {
        let at = spread_row(i);
        let link = zcel_core::Hyperlink::to(&format!("https://example.com/{i}"));
        book.set_hyperlink(sheet, CellRange::new(at, at.offset(2, 1)), link);
    }
    bencher.bench_local(|| each_screen_cell(|at| _ = black_box(book.hyperlink_at(sheet, at))));
}

/// The validation rule of each cell of a screen, with five thousand rules
/// on the sheet.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn read_a_screen_with_5k_validations(bencher: Bencher) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for i in 0..LINKED_ROWS {
        let at = spread_row(i);
        let rule = zcel_core::DataValidation::list(&["yes", "no"]);
        book.set_validation(sheet, &[CellRange::new(at, at.offset(2, 1))], at, rule)
            .expect("a list rule");
    }
    bencher.bench_local(|| each_screen_cell(|at| _ = black_box(book.validation_at(sheet, at))));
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

const FILLED_ROWS: u32 = 100_000;

/// The formulas filled down a column of `FILLED_ROWS`: copies of one
/// formula, which share its tree. Plain references, a name, LET and a
/// LAMBDA called in place.
const FILLED: [&str; 4] = [
    "=A{r}*B{r}+C{r}",
    "=A{r}*Rate+B{r}",
    "=LET(x,A{r}*B{r},x+C{r})",
    "=LAMBDA(v,v*2)(A{r})+C{r}",
];

/// Numbers in A:C, a name and the formula `FILLED[which]` filled down D.
fn filled_column(which: usize) -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut edits: Vec<(SheetId, CellRef, String)> = Vec::new();
    for r in 0..FILLED_ROWS {
        for c in 0..3 {
            edits.push((sheet, CellRef::new(r, c), ((r * 7 + c) % 1000).to_string()));
        }
    }
    book.apply(&edits);
    book.define_name("Rate", None, "=1.5").expect("a name");
    let edits: Vec<(SheetId, CellRef, String)> = (0..FILLED_ROWS)
        .map(|r| {
            let text = FILLED[which].replace("{r}", &(r + 1).to_string());
            (sheet, CellRef::new(r, 3), text)
        })
        .collect();
    book.apply(&edits);
    book
}

/// Filling a column of `FILLED_ROWS` copies.
#[divan::bench(sample_count = 5, sample_size = 1, args = [0, 1, 2, 3])]
fn fill_a_column_100k(bencher: Bencher, which: usize) {
    let mut book = filled_column(which);
    let sheet = book.first_sheet();
    let edits: Vec<(SheetId, CellRef, String)> = (0..FILLED_ROWS)
        .map(|r| {
            let text = FILLED[which].replace("{r}", &(r + 1).to_string());
            (sheet, CellRef::new(r, 4), text)
        })
        .collect();
    bencher.bench_local(|| {
        book.apply(&edits);
    });
}

/// Recalculating a filled column of `FILLED_ROWS` copies.
#[divan::bench(sample_count = 5, sample_size = 1, args = [0, 1, 2, 3])]
fn recalculate_a_filled_column_100k(bencher: Bencher, which: usize) {
    let book = filled_column(which);
    bencher
        .with_inputs(|| book.clone())
        .bench_local_values(|mut book| {
            book.calculate_all();
            book
        });
}

/// Evaluating `FILLED_ROWS` copies of a formula of seven references, from
/// the shared tree with each reference moved as it is read (`true`, what
/// recalculation does), or from each copy's own tree made first
/// (`false`, what it did before).
#[divan::bench(sample_count = 5, sample_size = 1, args = [true, false])]
fn evaluate_copies_100k(bencher: Bencher, from_the_tree: bool) {
    let book = filled_column(0);
    let sheet = book.first_sheet();
    let src = "IF(AND(A1>0,B1<100),ROUND(SUM(A1:C1)*C1/MAX(1,B1),2),IFERROR(INDEX($X$1:$X$100,MATCH(A1,$Y$1:$Y$100,0)),\"none\"))";
    let tree = zcel_core::formula::SharedTree::new(src, &|_| None).expect("shares");
    bencher.bench_local(|| {
        for r in 0..FILLED_ROWS {
            let at = CellRef::new(r, 3);
            let result = if from_the_tree {
                zcel_core::formula::evaluate_copy(&tree, (r.into(), 0), &book, sheet, at)
            } else {
                let expr = tree.at(r.into(), 0).expect("on the sheet");
                zcel_core::formula::evaluate_cell(&expr, &book, sheet, at)
            };
            black_box(result);
        }
    });
}
