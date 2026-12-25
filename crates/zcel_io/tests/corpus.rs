//! The fixture corpus: files saved by Excel for Mac (seeded by
//! `examples/make_fixtures.rs`, then re-saved through `tools/oracle`), one
//! per feature. Every file must load, every value zcel computes must match
//! the value Excel saved, and saving and loading again must keep what the
//! book holds.

use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, CellValue, SheetId};

#[path = "support/compare.rs"]
mod compare;

fn corpus() -> Vec<PathBuf> {
    let dir = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/corpus"
    ));
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("the corpus directory exists")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xlsx" || e == "xlsm"))
        .collect();
    files.sort();
    assert!(files.len() >= 19, "the corpus has {} files", files.len());
    files
}

fn name(path: &Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}

/// Cells whose values are known to differ from Excel's, with the reason.
/// Each is a bug or a missing feature; the list should shrink.
const KNOWN_MISMATCHES: &[(&str, &str, &str, &str)] = &[
    // (file, sheet, cell, why)
];

#[test]
fn every_file_loads_and_matches_the_values_excel_saved() {
    let mut problems = Vec::new();
    let (mut compared, mut formulas) = (0, 0);
    for path in corpus() {
        let file = name(&path);
        let result = match compare::compare_cached(&path) {
            Ok(result) => result,
            Err(e) => {
                problems.push(format!("{file}: did not load: {e}"));
                continue;
            }
        };
        compared += result.compared;
        formulas += result.formulas;
        for m in &result.mismatches {
            let known = KNOWN_MISMATCHES
                .iter()
                .any(|(f, s, c, _)| *f == file && *s == m.sheet && m.at.to_string() == *c);
            if !known {
                problems.push(format!("{file}: {m}"));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
    assert!(compared > 400, "{compared} cells compared");
    assert!(formulas > 90, "{formulas} formulas compared");
    // Known mismatches that no longer happen should leave the list.
    for (file, sheet, cell, why) in KNOWN_MISMATCHES {
        let path = corpus().into_iter().find(|p| name(p) == *file).expect(file);
        let result = compare::compare_cached(&path).unwrap();
        assert!(
            result
                .mismatches
                .iter()
                .any(|m| m.sheet == *sheet && m.at.to_string() == *cell),
            "{file} {sheet}!{cell} now matches Excel ({why}); remove it from the list"
        );
    }
}

/// Everything the book holds for a sheet, in a form that can be compared
/// across a save and load.
fn snapshot(book: &Book, sheet: SheetId) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(used) = book.used_range(sheet) {
        for (at, input) in book.inputs_in(sheet, used) {
            out.push(format!(
                "{at} input {input:?} value {:?} shows {:?} style {:?} format {:?}",
                book.get(sheet, at),
                book.display(sheet, at),
                book.style_at(sheet, at),
                book.format_at(sheet, at).map(|f| f.code().to_owned()),
            ));
        }
    }
    let mut merges: Vec<String> = book.merges(sheet).iter().map(ToString::to_string).collect();
    merges.sort();
    out.push(format!("merges {merges:?}"));
    out.push(format!("frozen {:?}", book.frozen(sheet)));
    out.push(format!(
        "hidden rows {:?}",
        book.hidden_rows(sheet).collect::<Vec<_>>()
    ));
    // Heights are written in whole pixels of 0.75 points and always as
    // custom, and one equal to the default is not written at all, so
    // what survives is the height each row takes.
    let heights: Vec<(u32, f32)> = book
        .row_heights(sheet)
        .map(|(row, _)| (row, (book.row_points(sheet, row) / 0.75).round()))
        .filter(|(row, px)| {
            *px != (book.default_row_height(sheet) / 0.75).round()
                || book.row_height(sheet, *row).is_some_and(|h| !h.custom)
        })
        .collect();
    out.push(format!(
        "default row height {:?} row heights {heights:?}",
        (book.default_row_height(sheet) / 0.75).round()
    ));
    out.push(format!("filter {:?}", book.auto_filter(sheet)));
    let mut links: Vec<String> = book
        .hyperlinks(sheet)
        .iter()
        .map(|(r, l)| format!("{r} {l:?}"))
        .collect();
    links.sort();
    out.push(format!("links {links:?}"));
    out.push(format!("notes {:?}", book.notes(sheet)));
    out.push(format!("validations {}", book.validations(sheet).len()));
    out.push(format!("conditional {:?}", book.conditional_rules(sheet)));
    out.push(format!("visibility {:?}", book.sheet_visibility(sheet)));
    out.push(format!(
        "tab {:?} view {:?}",
        book.tab_color(sheet),
        book.sheet_view(sheet)
    ));
    out
}

#[test]
fn saving_and_loading_again_keeps_what_the_book_holds() {
    let dir = tempfile::tempdir().unwrap();
    for path in corpus() {
        let file = name(&path);
        let loaded = zcel_io::load(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
        let book = loaded.book;
        let saved = dir.path().join(file);
        zcel_io::save_as(&book, book.first_sheet(), &saved, Some(&path))
            .unwrap_or_else(|e| panic!("{file}: save: {e}"));
        let again = zcel_io::load(&saved).unwrap_or_else(|e| panic!("{file}: reload: {e}"));
        // Formulas kept from the original are written back as they were,
        // so they are kept again, and content zcel does not model is
        // carried through, so it is reported again, as it was. Nothing
        // else should need a warning: what was not understood is gone.
        let carried = |report: &zcel_io::LoadReport| -> Vec<zcel_io::Warning> {
            report
                .warnings()
                .iter()
                .filter(|w| {
                    matches!(w, zcel_io::Warning::Unsupported { what, .. } if what.kept_on_save())
                })
                .cloned()
                .collect()
        };
        assert_eq!(carried(&again.report), carried(&loaded.report), "{file}");
        let unexpected: Vec<_> = again
            .report
            .warnings()
            .iter()
            .filter(|w| {
                !matches!(
                    w,
                    zcel_io::Warning::KeptFormulas { .. } | zcel_io::Warning::Unsupported { .. }
                )
            })
            .collect();
        assert!(
            unexpected.is_empty(),
            "{file}: a file zcel wrote should load without warnings: {unexpected:?}"
        );
        assert_eq!(book.sheet_count(), again.book.sheet_count(), "{file}");
        for sheet in book.sheet_ids() {
            let sheet_name = book.sheet_name(sheet);
            let other = again
                .book
                .sheet_by_name(sheet_name)
                .unwrap_or_else(|| panic!("{file}: sheet {sheet_name} kept"));
            let (before, after) = (snapshot(&book, sheet), snapshot(&again.book, other));
            for (b, a) in before.iter().zip(&after) {
                assert_eq!(b, a, "{file} {sheet_name}");
            }
            assert_eq!(before.len(), after.len(), "{file} {sheet_name}");
            // Widths are written in whole sevenths of a character.
            let widths = |b: &Book, s| b.col_widths(s).collect::<Vec<(u32, f32)>>();
            let (w1, w2) = (widths(&book, sheet), widths(&again.book, other));
            assert_eq!(w1.len(), w2.len(), "{file} {sheet_name} widths");
            for ((c1, a), (c2, b)) in w1.iter().zip(&w2) {
                assert_eq!(c1, c2, "{file} {sheet_name}");
                assert!(
                    (a - b).abs() <= 1. / 14. + 1e-4,
                    "{file} {sheet_name}: {a} vs {b}"
                );
            }
        }
        let names = |b: &Book| {
            let mut v: Vec<String> = b
                .names()
                .iter()
                .map(|n| {
                    format!(
                        "{:?} {} = {}",
                        n.scope().map(|s| b.sheet_name(s).to_owned()),
                        n.name(),
                        n.formula()
                    )
                })
                .collect();
            v.sort();
            v
        };
        assert_eq!(names(&book), names(&again.book), "{file} names");
        assert_eq!(
            book.date_system(),
            again.book.date_system(),
            "{file} date system"
        );
    }
}

/// The styles file as Excel saved it: a wrapped cell, resized rows, a
/// sheet default, a hidden row and a hidden column, all read.
#[test]
fn the_styles_file_has_wrap_text_and_row_heights() {
    use zcel_core::{FontFamily, FontSize, HAlign, Rotation, RowHeight};
    let path = corpus()
        .into_iter()
        .find(|p| name(p) == "styles.xlsx")
        .unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    let at = |s: &str| s.parse::<CellRef>().unwrap();
    let style = |s: &str| book.style_at(sheet, at(s));
    assert!(style("B18").wrap, "wrap text");
    assert!(!style("B17").wrap);
    assert_eq!(style("B19").indent, 2, "indent 2");
    assert_eq!(style("B19").h_align, HAlign::Left);
    assert_eq!(style("B20").rotation, Rotation::Degrees(45), "rotated 45");
    assert_eq!(style("B21").rotation, Rotation::Stacked, "vertical text");
    assert!(style("B22").shrink, "shrink");
    assert_eq!(style("B23").font_family, Some(FontFamily::named("Arial")));
    assert_eq!(style("B23").font_size, Some(FontSize::from_points(14.)));
    assert_eq!(
        style("B24").font_family,
        Some(FontFamily::named("Courier New"))
    );
    assert_eq!(style("B24").font_size, Some(FontSize::from_points(9.)));
    assert_eq!(style("B22").font_family, None, "Calibri 11 is the default");
    assert_eq!(style("B22").font_size, None);
    // The seed set the default to 18 and rows 18 and 32 to 40 and 30;
    // Excel keeps heights in whole pixels, so 40 became 39.75.
    assert_eq!(book.default_row_height(sheet), 18.);
    assert_eq!(book.row_height(sheet, 17), Some(RowHeight::custom(39.75)));
    assert_eq!(book.row_height(sheet, 31), Some(RowHeight::custom(30.)));
    assert_eq!(book.row_height(sheet, 0), Some(RowHeight::custom(18.)));
    assert_eq!(
        book.row_points(sheet, 29),
        18.,
        "rows without one take the default"
    );
    assert!(book.is_row_hidden(sheet, 32));
    assert_eq!(book.hidden_cols(sheet).collect::<Vec<_>>(), [4], "E");
    assert_eq!(book.col_width(sheet, 4), None, "saved with width 0");
    assert_eq!(book.col_width(sheet, 3), Some(4.664_062_5));
}

/// The 1904 file is what this corpus has for the other date system; the
/// rest are on 1900.

#[test]
fn the_1904_file_is_on_the_1904_date_system() {
    for path in corpus() {
        let book = zcel_io::load(&path).unwrap().book;
        let expect_1904 = name(&path) == "dates-1904.xlsx";
        assert_eq!(
            book.date_system() == zcel_core::DateSystem::From1904,
            expect_1904,
            "{}",
            name(&path)
        );
    }
    let path = corpus()
        .into_iter()
        .find(|p| name(p) == "dates-1904.xlsx")
        .unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    let at = |s: &str| s.parse::<CellRef>().unwrap();
    assert_eq!(book.display(sheet, at("B2")).as_deref(), Some("2026-11-07"));
    assert_eq!(book.display(sheet, at("B3")).as_deref(), Some("1904-01-01"));
    assert_eq!(book.display(sheet, at("B4")).as_deref(), Some("2026-11-07"));
    assert_eq!(book.display(sheet, at("B5")).as_deref(), Some("2026"));
}

/// A reference to one cell of a table's header row reads one cell, so a
/// file written before dynamic arrays needs no `@` on it: one put there
/// was saved as a formula Excel had to repair.
#[test]
fn a_table_header_cell_gets_no_implicit_intersection() {
    let path = corpus()
        .into_iter()
        .find(|p| name(p) == "structured.xlsx")
        .unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    let headers: Vec<String> = book
        .used_range(sheet)
        .map(|used| book.inputs_in(sheet, used))
        .unwrap_or_default()
        .into_iter()
        .map(|(_, input)| input.into_owned())
        .filter(|input| input.contains("[[#Headers],[Q1]]"))
        .collect();
    assert_eq!(headers, ["=Sales[[#Headers],[Q1]]"]);
}

#[test]
fn numbers_compare_within_tolerance() {
    let n = |x: f64| CellValue::Number(x);
    assert!(compare::same(&n(0.3), Some(&n(0.1 + 0.2))));
    assert!(compare::same(&n(1e15), Some(&n(1e15 + 1.))));
    assert!(!compare::same(&n(1.), Some(&n(1.001))));
    assert!(!compare::same(&n(1.), None));
    assert!(compare::same(&CellValue::Text(String::new()), None));
    assert!(!compare::same(&CellValue::Text("x".into()), None));
    assert!(compare::same(
        &CellValue::Bool(true),
        Some(&CellValue::Bool(true))
    ));
    let e = |e| CellValue::Error(e);
    assert!(compare::same(
        &e(zcel_core::CellError::Value),
        Some(&e(zcel_core::CellError::Spill))
    ));
    assert!(!compare::same(
        &e(zcel_core::CellError::Value),
        Some(&e(zcel_core::CellError::Div0))
    ));
    assert!(!compare::same(&n(1.), Some(&CellValue::Text("1".into()))));
}

#[test]
fn a_file_zcel_wrote_matches_itself() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in [
        ("A1", "3"),
        ("A2", "4"),
        ("A3", "=A1*A2"),
        ("A4", "=IF(A3>10,\"big\",\"small\")"),
        ("A5", "=1/0"),
        ("A6", "=SEQUENCE(2)"),
        ("B1", "2026-11-07"),
        ("B2", "=B1+1"),
        ("B3", "=NOW()"),
    ] {
        book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("self.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let comparison = compare::compare_cached(&path).unwrap();
    assert_eq!(comparison.mismatches, []);
    // Nine inputs, one spilled cell, NOW skipped.
    assert_eq!(comparison.compared, 9);
    assert_eq!(comparison.formulas, 5);
}
