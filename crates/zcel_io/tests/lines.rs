//! Looks and number formats of whole columns and rows, and rows hidden to
//! the end of the sheet: in a file they are said of the line and not cell
//! by cell. `twins/lines.xlsx` is Excel's
//! (`tools/oracle/windows/make-other-formats.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRange, CellRef, Color, MAX_ROWS, NumberFormat, SheetId, StylePatch};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/twins")
        .join(name)
}

fn load(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

/// The book saved, into `kept` when there is one, with the XML of its
/// sheets, and loaded again.
fn saved(book: &Book, kept: Option<&Path>) -> (Book, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.xlsx");
    zcel_io::save_as(book, book.first_sheet(), &path, kept).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let sheets = (1..=book.sheet_ids().len()).map(|n| {
        let mut xml = String::new();
        zip.by_name(&format!("xl/worksheets/sheet{n}.xml"))
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml
    });
    let sheets = sheets.collect();
    (load(&path), sheets)
}

/// How a cell looks: `f` for a fill, `b` for bold, and its number format.
fn look(book: &Book, sheet: SheetId, cell: &str) -> String {
    let style = book.style_at(sheet, at(cell));
    let mut out = String::new();
    out.extend(style.fill.map(|_| 'f'));
    out.extend(style.bold.then_some('b'));
    if let Some(format) = book.format_at(sheet, at(cell)) {
        out.push_str(format.code());
    }
    out
}

fn assert_looks(book: &Book, sheet: usize, cells: &[(&str, &str)]) {
    let sheet = book.sheet_ids()[sheet];
    for (cell, expected) in cells {
        assert_eq!(look(book, sheet, cell), *expected, "{sheet:?} {cell}");
    }
}

/// What Excel shows in `lines.xlsx`.
fn assert_excels_looks(book: &Book) {
    assert_looks(
        book,
        0,
        &[
            ("A1", ""),
            ("B1", "f"),
            ("B2", "f"),
            ("B3", ""),
            ("B1048576", "f"),
            ("C5", "0.00"),
            ("C900000", "0.00"),
            ("E6", "b"),
            ("E7", "fb"),
            ("E8", ""),
            ("F1", ""),
        ],
    );
    assert_looks(
        book,
        1,
        &[
            ("A1", ""),
            ("A3", "f"),
            ("C3", ""),
            ("D3", ""),
            ("XFD3", "f"),
            ("B5", "0.00"),
            ("XFD5", "0.00"),
            ("G9", "0.0%"),
            ("H9", ""),
        ],
    );
    assert_looks(
        book,
        2,
        &[
            ("B2", "f"),
            ("B3", "fb"),
            ("C3", "b"),
            ("D3", "b0%"),
            ("B6", "f0.00"),
            ("C6", "0.00"),
            ("D6", "0%"),
            ("D7", "0%"),
        ],
    );
    assert_looks(book, 3, &[("A1", "f"), ("B2", "f"), ("XFD1048576", "f")]);
    assert_looks(
        book,
        4,
        &[("A1", ""), ("XFD4", ""), ("A5", "f"), ("XFD1048576", "f")],
    );
    assert_looks(
        book,
        5,
        &[("B1", ""), ("B2", "0.00"), ("B1048576", "0.00"), ("C2", "")],
    );
}

/// The hidden rows of a sheet as runs, numbered from 1.
fn hidden(book: &Book, sheet: usize) -> Vec<(u32, u32)> {
    let sheet = book.sheet_ids()[sheet];
    let runs = book.hidden_runs(sheet, zcel_core::Axis::Rows);
    runs.map(|(first, last)| (first + 1, last + 1)).collect()
}

#[test]
fn excels_whole_columns_and_rows_are_read_and_written_as_they_are() {
    let path = fixture("lines.xlsx");
    let mut book = load(&path);
    assert_excels_looks(&book);
    for kept in [None, Some(path.as_path())] {
        let (again, sheets) = saved(&book, kept);
        assert_excels_looks(&again);
        // Neither a column nor a row is written cell by cell.
        for xml in &sheets {
            let cells = xml.matches("<c ").count();
            assert!(cells < 10, "{cells} cells");
        }
        assert!(
            sheets[4].contains(r#"min="1" max="16384""#),
            "{}",
            &sheets[4][..900]
        );
        assert_eq!(sheets[4].matches("<row ").count(), 4);
    }
    // A cell typed there later looks as its column says.
    let sheet = book.first_sheet();
    book.set_input(sheet, at("C700000"), "1.5").unwrap();
    assert_eq!(book.display(sheet, at("C700000")).as_deref(), Some("1.50"));
}

#[test]
fn rows_hidden_to_the_end_are_read_and_written_as_excel_does() {
    let path = fixture("lines.xlsx");
    let book = load(&path);
    let rest = vec![(5, MAX_ROWS)];
    let all_but = vec![(1, 1), (5, 9), (11, MAX_ROWS)];
    assert_eq!((hidden(&book, 6), hidden(&book, 7)), (rest, all_but));
    for name in ["lines.xlsb", "lines.xls", "lines95.xls"] {
        let other = load(&fixture(name));
        // The older formats end sooner; what is below is hidden with them.
        for sheet in [6, 7] {
            assert_eq!(hidden(&other, sheet), hidden(&book, sheet), "{name}");
        }
    }
    for kept in [None, Some(path.as_path())] {
        let (again, sheets) = saved(&book, kept);
        for sheet in [6, 7] {
            assert_eq!(hidden(&again, sheet), hidden(&book, sheet));
            let xml = &sheets[sheet];
            assert!(xml.contains(r#"zeroHeight="1""#));
            assert!(xml.matches("<row ").count() <= 10);
        }
        assert!(!sheets[0].contains("zeroHeight"));
    }
}

#[test]
fn an_ods_files_whole_lines_are_excels() {
    let book = load(&fixture("lines.ods"));
    assert_excels_looks(&book);
    assert_eq!(hidden(&book, 6), [(5, MAX_ROWS)]);
    assert_eq!(hidden(&book, 7), [(1, 1), (5, 9), (11, MAX_ROWS)]);
}

/// Hidden rows shown again are no longer hidden in the file, and rows
/// hidden to the end in zcel are said once.
#[test]
fn hiding_and_showing_the_rest_reaches_the_file() {
    let path = fixture("lines.xlsx");
    let mut book = load(&path);
    let sheets = book.sheet_ids();
    book.set_lines_hidden(sheets[6], zcel_core::Axis::Rows, 0..MAX_ROWS, false);
    book.set_lines_hidden(sheets[0], zcel_core::Axis::Rows, 20..MAX_ROWS, true);
    let (again, xml) = saved(&book, Some(&path));
    assert_eq!(hidden(&again, 6), []);
    assert!(!xml[6].contains("zeroHeight"));
    assert_eq!(hidden(&again, 0), [(21, MAX_ROWS)]);
    assert_excels_looks(&again);
}

/// A book with whole lines formatted in zcel, and exceptions in them.
fn formatted_in_zcel() -> Book {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "1").unwrap();
    let fill = StylePatch {
        fill: Some(Some(Color::rgb(0xFFFF00))),
        ..StylePatch::default()
    };
    let bold = StylePatch {
        bold: Some(true),
        ..StylePatch::default()
    };
    book.set_style(s, CellRange::columns(1, 1), fill);
    book.set_format(s, CellRange::columns(2, 3), NumberFormat::new("0.00"));
    book.set_style(s, CellRange::rows_span(4, 4), bold);
    book.set_format(s, CellRange::rows_span(6, 6), NumberFormat::new("0%"));
    // Back to plain in the middle of the column, with and without a value.
    let plain = StylePatch {
        fill: Some(None),
        ..StylePatch::default()
    };
    book.set_input(s, at("B2"), "2").unwrap();
    book.set_style(s, CellRange::new(at("B2"), at("B3")), plain);
    book.set_format(s, CellRange::single(at("C2")), NumberFormat::general());
    // An empty cell with a number format only.
    book.set_format(s, CellRange::single(at("H20")), NumberFormat::new("0.0"));
    book
}

#[test]
fn whole_lines_formatted_in_zcel_are_saved_whole() {
    let book = formatted_in_zcel();
    let cells = [
        ("A1", ""),
        ("B1", "f"),
        ("B2", ""),
        ("B3", ""),
        ("B4", "f"),
        ("B1048576", "f"),
        ("C1", "0.00"),
        ("C2", "General"),
        ("D1048576", "0.00"),
        ("E1", ""),
        ("A5", "b"),
        ("B5", "fb"),
        ("C5", "b0.00"),
        ("XFD5", "b"),
        ("B7", "f0%"),
        ("C7", "0%"),
        ("XFD7", "0%"),
        ("H20", "0.0"),
        ("H21", ""),
    ];
    let same = |book: &Book| {
        for (cell, expected) in cells {
            let found = look(book, book.first_sheet(), cell);
            assert_eq!(
                found.replace("General", ""),
                expected.replace("General", ""),
                "{cell}"
            );
        }
    };
    same(&book);
    let (mut again, sheets) = saved(&book, None);
    same(&again);
    assert!(sheets[0].matches("<c ").count() < 12, "{}", sheets[0]);
    // And once more, from the file's own lines and not zcel's ranges.
    same(&saved(&again, None).0);
    let s = again.first_sheet();
    again.set_input(s, at("XFD7"), "0.5").unwrap();
    again.set_input(s, at("C800000"), "2").unwrap();
    assert_eq!(again.display(s, at("XFD7")).as_deref(), Some("50%"));
    assert_eq!(again.display(s, at("C800000")).as_deref(), Some("2.00"));
}

/// Writes what `open-check.ps1` opens in Excel; run with
/// `ZCEL_ORACLE_DIR` set and `--ignored`.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let excels = fixture("lines.xlsx");
    let mut hidden = formatted_in_zcel();
    let sheet = hidden.first_sheet();
    hidden.set_lines_hidden(sheet, zcel_core::Axis::Rows, 30..MAX_ROWS, true);
    for (name, book, kept) in [
        ("made", &formatted_in_zcel(), None),
        ("made-hidden", &hidden, None),
        ("from-nothing", &load(&excels), None),
        ("into-excels", &load(&excels), Some(excels.as_path())),
    ] {
        let path = out.join(format!("lines-{name}.xlsx"));
        zcel_io::save_as(book, book.first_sheet(), &path, kept).unwrap();
    }
}
