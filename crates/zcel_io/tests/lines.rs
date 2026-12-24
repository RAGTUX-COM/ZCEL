//! Rows hidden to the end of the sheet, which a file says once and not row
//! by row. `twins/lines.xlsx` is Excel's
//! (`tools/oracle/windows/make-other-formats.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, MAX_ROWS};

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

/// The hidden rows of a sheet as runs, numbered from 1.
fn hidden(book: &Book, sheet: usize) -> Vec<(u32, u32)> {
    let sheet = book.sheet_ids()[sheet];
    let runs = book.hidden_runs(sheet, zcel_core::Axis::Rows);
    runs.map(|(first, last)| (first + 1, last + 1)).collect()
}

#[test]
fn rows_hidden_to_the_end_are_read_and_written_as_excel_does() {
    let path = fixture("lines.xlsx");
    let book = load(&path);
    let rest = vec![(5, MAX_ROWS)];
    let all_but = vec![(1, 1), (5, 9), (11, MAX_ROWS)];
    assert_eq!((hidden(&book, 6), hidden(&book, 7)), (rest, all_but));
    for name in ["lines.xlsb", "lines.xls", "lines95.xls", "lines.ods"] {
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
}
