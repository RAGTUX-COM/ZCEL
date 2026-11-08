//! Reads a workbook saved by Microsoft Excel (16.114, macOS), so interop is
//! checked against Excel's own output rather than only our writer's.
//!
//! The fixture has a "Budget" sheet (currency and date formats, SUM, a
//! formula reading the "Q1 Data" sheet, CONCAT stored as `_xlfn.CONCAT`,
//! and column A widened) and a "Q1 Data" sheet with two numbers.

use std::path::Path;

use zcel_core::{CellRef, CellValue};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-made.xlsx"
    ))
}

#[test]
fn reads_an_excel_workbook() {
    let book = zcel_io::load(fixture()).unwrap();
    let names: Vec<&str> = book
        .sheet_ids()
        .iter()
        .map(|s| book.sheet_name(*s))
        .collect();
    assert_eq!(names, ["Budget", "Q1 Data"]);

    let budget = book.first_sheet();
    let shown = |cell: &str| book.display(budget, at(cell)).unwrap_or_default();
    assert_eq!(shown("A1"), "Item");
    assert_eq!(book.get(budget, at("B2")), Some(&CellValue::Number(1200.5)));
    // Number formats come from the file's styles.
    assert_eq!(shown("B2"), "$1,200.50");
    assert_eq!(shown("B4"), "$1,545.75");
    // Excel turns the typed "007" into the number 7.
    assert_eq!(book.get(budget, at("A5")), Some(&CellValue::Number(7.0)));

    // Formulas are re-parsed and recalculated, including across sheets and
    // functions Excel stores with a `_xlfn.` prefix.
    assert_eq!(book.input(budget, at("B4")), Some("=SUM(B2:B3)"));
    assert_eq!(
        book.get(budget, at("B4")),
        Some(&CellValue::Number(1545.75))
    );
    assert_eq!(
        book.input(budget, at("D1")),
        Some("='Q1 Data'!A1+'Q1 Data'!A2")
    );
    assert_eq!(shown("D1"), "42");
    assert_eq!(book.input(budget, at("D2")), Some("=CONCAT(A2,\"!\")"));
    assert_eq!(shown("D2"), "Rent!");
    assert_eq!(shown("C2"), "2026-12-01");

    // Nothing in the fixture is styled, and the default font's theme colour
    // does not count as a colour of its own.
    assert!(book.styled_cells(budget).is_empty());

    // Column A was set to 25 characters in Excel on macOS, which stores it
    // with that platform's 6-pixel digit and padding.
    assert_eq!(
        book.col_widths(budget).collect::<Vec<_>>(),
        [(0, 25.832_031)]
    );
}

#[test]
fn excel_workbook_survives_a_round_trip_through_zcel() {
    let book = zcel_io::load(fixture()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("resaved.xlsx");
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    let again = zcel_io::load(&path).unwrap();

    for sheet in book.sheet_ids() {
        let name = book.sheet_name(sheet);
        let other = again.sheet_by_name(name).expect("sheet kept");
        let used = book.used_range(sheet).unwrap();
        for (cell, input) in book.inputs_in(sheet, used) {
            assert_eq!(again.input(other, cell), Some(input), "{name}!{cell}");
            assert_eq!(
                again.display(other, cell),
                book.display(sheet, cell),
                "{name}!{cell}"
            );
            assert_eq!(
                again.style_at(other, cell),
                book.style_at(sheet, cell),
                "{name}!{cell}"
            );
        }
        // Widths are written in whole sevenths of a character, so Excel's
        // own widths may move by up to a fourteenth.
        let widths = |b: &zcel_core::Book, s| b.col_widths(s).collect::<Vec<_>>();
        let (before, after) = (widths(&book, sheet), widths(&again, other));
        assert_eq!(before.len(), after.len());
        for ((c1, w1), (c2, w2)) in before.iter().zip(&after) {
            assert_eq!(c1, c2);
            assert!((w1 - w2).abs() <= 1. / 14. + 1e-4, "{w1} vs {w2}");
        }
    }
}

/// The fixture with `<mergeCells>` added to its "Budget" sheet, after the
/// sheet data, as Excel writes them.
fn fixture_with_merges(dir: &Path) -> std::path::PathBuf {
    use std::io::{Read, Write};
    let mut source = zip::ZipArchive::new(std::fs::File::open(fixture()).unwrap()).unwrap();
    let path = dir.join("merged.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(bytes).unwrap().replace(
                "</sheetData>",
                "</sheetData><mergeCells count=\"2\"><mergeCell ref=\"B4:C5\"/>\
                 <mergeCell ref=\"A7:D7\"/></mergeCells>",
            );
            bytes = xml.into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    path
}

fn merges(book: &zcel_core::Book) -> Vec<String> {
    let mut out: Vec<String> = book
        .merges(book.first_sheet())
        .iter()
        .map(ToString::to_string)
        .collect();
    out.sort();
    out
}

#[test]
fn reads_and_keeps_merged_cells() {
    // Nothing is merged in the fixture itself.
    let plain = zcel_io::load(fixture()).unwrap();
    assert!(
        plain
            .sheet_ids()
            .iter()
            .all(|s| plain.merges(*s).is_empty())
    );

    let dir = tempfile::tempdir().unwrap();
    let book = zcel_io::load(&fixture_with_merges(dir.path())).unwrap();
    let budget = book.first_sheet();
    assert_eq!(merges(&book), ["A7:D7", "B4:C5"]);
    assert_eq!(book.merge_anchor(budget, at("C5")), at("B4"));
    // A merged cell shows its anchor's value.
    assert_eq!(book.display(budget, at("B4")).as_deref(), Some("$1,545.75"));

    let path = dir.path().join("resaved.xlsx");
    zcel_io::save(&book, budget, &path).unwrap();
    let again = zcel_io::load(&path).unwrap();
    assert_eq!(merges(&again), ["A7:D7", "B4:C5"]);
    let first = again.first_sheet();
    assert_eq!(again.input(first, at("B4")), Some("=SUM(B2:B3)"));
    assert_eq!(again.display(first, at("B4")).as_deref(), Some("$1,545.75"));
}
