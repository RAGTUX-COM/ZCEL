//! Benchmarks of what the app's grid state does for every frame: which
//! rows and columns are on screen, where they sit, and what the status
//! bar says about the selection.
//!
//! `GridState` lives in the app crate, which is a binary and needs GPUI
//! to build; it is free of GPUI itself, so its source is compiled into
//! this benchmark directly rather than through a dependency.

mod workload;

#[allow(dead_code, unused_imports, clippy::all)]
#[path = "../../zcel/src"]
mod app {
    pub mod state;
}
use app::state;

use divan::{Bencher, black_box};
use state::GridState;
use zcel_core::{Book, CellRange, CellRef, CellStyle, CellValue, Search, SearchOptions};

fn main() {
    divan::main();
}

fn big_state() -> GridState {
    thread_local! {
        static BOOK: &'static Book = Box::leak(Box::new(workload::big_book()));
    }
    let mut state = GridState::new(BOOK.with(|book| (*book).clone()));
    state.set_digit_width(7.);
    state.set_viewport(1200., 1900.);
    state
}

/// Everything the grid asks before drawing a frame, scrolled deep into
/// the sheet: the rows and columns on screen, their offsets, and each
/// cell's value, style, format and merge.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn frame_model(bencher: Bencher) {
    let mut state = big_state();
    state.scroll_by(30_000, 0);
    bencher.bench_local(|| {
        let rows = state.rows_on_screen(1200.);
        let cols = state.cols_on_screen(1900.);
        let mut n = 0usize;
        for &row in &rows {
            black_box(state.row_offset(row));
            for &col in &cols {
                let at = CellRef::new(row, col);
                black_box(state.col_offset(col));
                black_box(state.style_at(at));
                black_box(state.merge_at(at));
                n += state.display(at).map_or(0, |s| s.len());
            }
        }
        n
    });
}

/// The same with two hundred columns given their own widths, scrolled to
/// the right of them.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn frame_model_custom_widths(bencher: Bencher) {
    let mut state = big_state();
    for col in 0..200 {
        state.set_col_width(col, 40. + (col % 7) as f32 * 9.);
    }
    state.scroll_by(30_000, 150);
    bencher.bench_local(|| {
        let rows = state.rows_on_screen(1200.);
        let cols = state.cols_on_screen(1900.);
        for _ in &rows {
            for &col in &cols {
                black_box(state.col_offset(col));
            }
        }
    });
}

/// What the status bar adds up when a whole column is selected.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn status_bar_whole_column(bencher: Bencher) {
    let mut state = big_state();
    state.select_columns(4, false);
    bencher.bench_local(|| {
        let (mut count, mut sum) = (0usize, 0f64);
        for (_, value) in state.values_in(state.selection()) {
            count += 1;
            if let CellValue::Number(n) = value {
                sum += n;
            }
        }
        (count, sum)
    });
}

/// And for a small selection in a big sheet.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn status_bar_small_selection(bencher: Bencher) {
    let state = big_state();
    let range = CellRange::new(CellRef::new(100, 2), CellRef::new(120, 5));
    bencher.bench_local(|| state.values_in(range).count());
}

/// Dragging a column edge: one width change per mouse move.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn resize_a_column(bencher: Bencher) {
    let mut state = big_state();
    let mut width = 60.;
    bencher.bench_local(|| {
        width += 1.;
        state.set_col_width(3, width);
    });
}

/// What the first frame after an edit pays to keep rows fitted to their
/// wrapped text: nothing on this sheet wraps, so it should cost nothing.
#[divan::bench(sample_count = 5, sample_size = 1)]
fn fit_rows_after_an_edit(bencher: Bencher) {
    let mut state = big_state();
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        state.select(CellRef::new(10, 3), false);
        state.type_text(&n.to_string());
        state.commit();
        state.fit_wrapped_rows(|_, _, _| 20.);
    });
}

/// The same edit without the fit, to tell the two apart.
#[divan::bench(sample_count = 5, sample_size = 1)]
fn commit_an_edit(bencher: Bencher) {
    let mut state = big_state();
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        state.select(CellRef::new(10, 3), false);
        state.type_text(&n.to_string());
        state.commit();
    });
}

/// Copy of the whole sheet, a million cells: what the window waits for.
#[divan::bench(sample_count = 3, sample_size = 1)]
fn copy_a_big_sheet(bencher: Bencher) {
    let mut state = big_state();
    state.select_all();
    bencher.bench_local(|| state.copy_selection(false).is_some());
}

/// The rest of such a copy, which is made on other threads: its text for
/// other programs alone, and all of it.
#[divan::bench(sample_count = 3, sample_size = 1, args = ["text", "all"])]
fn make_a_big_copy(bencher: Bencher, part: &str) {
    let mut state = big_state();
    state.select_all();
    let copied = || {
        state.copy_selection(false);
        state.clip().unwrap().clone()
    };
    bencher.with_inputs(copied).bench_local_values(|clip| {
        match part {
            "text" => _ = black_box(clip.text().len()),
            _ => clip.prepare(),
        }
        clip
    });
}

/// The sheet's cells that match what is typed in Find, all of them: what
/// "3 of 12" needs.
#[divan::bench(sample_count = 3, sample_size = 1, args = ["cat7", "9", "nowhere"])]
fn count_matches(bencher: Bencher, query: &str) {
    let state = big_state();
    let search = Search::new(query, SearchOptions::default()).unwrap();
    let within = state.search_scope(false);
    bencher.bench_local(|| search.find_all(&state.book, within).len());
}

/// Find Next, from the first cell.
#[divan::bench(sample_count = 3, sample_size = 1, args = ["cat7", "9", "nowhere"])]
fn find_next(bencher: Bencher, query: &str) {
    let mut state = big_state();
    let search = Search::new(query, SearchOptions::default()).unwrap();
    let within = state.search_scope(false);
    bencher.bench_local(|| state.find_step(&search, within, true).is_some());
}

/// A sheet of 40,000 cells whose text stands at an angle.
fn turned_state() -> GridState {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(999, 39));
    for row in 0..1000 {
        for col in 0..40 {
            let text = format!("Heading {row} {col}");
            let at = CellRef::new(row, col);
            book.set_input(sheet, at, &text).unwrap();
        }
    }
    let patch = zcel_core::StylePatch {
        rotation: Some(zcel_core::Rotation::Degrees(45)),
        ..zcel_core::StylePatch::default()
    };
    book.set_style(sheet, range, patch);
    let mut state = GridState::new(book);
    state.set_digit_width(7.);
    state.set_viewport(1200., 1900.);
    state
}

/// What the first frame after an edit pays to keep rows fitted to turned
/// text: only the row of the edit is measured again.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn fit_rows_of_turned_text_after_an_edit(bencher: Bencher) {
    let mut state = turned_state();
    let fit = |state: &mut GridState| {
        state.fit_rows(
            |_, _, _| 20.,
            |_, _, _| None,
            |text, _, _, _| text.len() as f32 * 4.,
        );
    };
    fit(&mut state);
    let mut n = 0u32;
    bencher.bench_local(|| {
        n += 1;
        state.select(CellRef::new(10, 3), false);
        state.type_text(&n.to_string());
        state.commit();
        fit(&mut state);
    });
}

/// A row put in between others and taken out again, in a sheet each cell
/// of which has a look of its own: what the row is to look like is read
/// from the one above it.
#[divan::bench(sample_count = 5, sample_size = 1)]
fn insert_a_row_among_formatted_ones(bencher: Bencher) {
    let mut state = big_state();
    let sheet = state.sheet();
    for row in 0..100_000 {
        for col in 0..10 {
            let look = CellStyle {
                bold: (row + col) % 3 == 0,
                italic: col % 2 == 0,
                ..CellStyle::default()
            };
            let at = CellRef::new(row, col);
            state.book.set_cell_style(sheet, at, Some(look));
        }
    }
    bencher.bench_local(|| {
        state.select(CellRef::new(500, 1), false);
        state.insert_lines(zcel_core::Axis::Rows).unwrap();
        state.undo();
    });
}
