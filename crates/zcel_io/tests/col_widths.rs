//! Column widths go back into a file as they were read. What Excel 365
//! does with each element of [`COLS`] was read from it on 2026-12-27: a
//! width counts whether or not someone set it (`customWidth`), one of
//! nothing hides the column, and an element without a width hides it too.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRange, CellRef, CellStyle, ColWidth, StylePatch};

/// As Excel, openpyxl and others write columns.
const COLS: &str = concat!(
    r#"<col min="1" max="1" width="30"/>"#,
    r#"<col min="2" max="2" width="30.5703125" style="1"/>"#,
    r#"<col min="3" max="3" width="9.7109375" bestFit="1"/>"#,
    r#"<col min="4" max="4" width="9.140625" customWidth="1"/>"#,
    r#"<col min="5" max="6" width="9.15234375" bestFit="1" customWidth="1"/>"#,
    r#"<col min="7" max="7" width="9.23046875" style="1"/>"#,
    r#"<col min="8" max="8" width="12.63" hidden="1" customWidth="1" outlineLevel="1"/>"#,
    r#"<col min="9" max="9" width="0.5" customWidth="1" collapsed="1"/>"#,
    r#"<col min="10" max="16384" width="2.7109375" style="1" customWidth="1"/>"#,
);

/// A workbook with a sheet that says `format` and `cols` of its columns.
fn made(dir: &Path, format: &str, cols: &str) -> PathBuf {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
    // The style 1 of the columns.
    let bold = StylePatch {
        bold: Some(true),
        ..StylePatch::default()
    };
    let b2 = CellRef::new(1, 1);
    book.set_style(sheet, CellRange::new(b2, b2), bold);
    let (plain, path) = (dir.join("plain.xlsx"), dir.join("made.xlsx"));
    zcel_io::save(&book, sheet, &plain).unwrap();
    let mut from = zip::ZipArchive::new(std::fs::File::open(&plain).unwrap()).unwrap();
    let mut to = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(bytes).unwrap();
            let xml = xml.replace("<sheetFormatPr", &format!("<sheetFormatPr {format}"));
            let cols = format!("<cols>{cols}</cols><sheetData>");
            bytes = xml.replace("<sheetData>", &cols).into_bytes();
        }
        let options = zip::write::SimpleFileOptions::default();
        to.start_file(name, options).unwrap();
        to.write_all(&bytes).unwrap();
    }
    to.finish().unwrap();
    path
}

/// The attributes of each `<col>` of the first sheet, sorted by name, the
/// style's number left out.
fn cols(path: &Path) -> Vec<Vec<String>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut entry = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    entry.read_to_string(&mut xml).unwrap();
    said(&xml)
}

fn said(xml: &str) -> Vec<Vec<String>> {
    xml.split("<col ")
        .skip(1)
        .map(|col| {
            let (attrs, _) = col.split_once("/>").unwrap();
            let mut attrs: Vec<String> = attrs
                .split_whitespace()
                .map(|a| if a.starts_with("style=") { "style" } else { a }.to_owned())
                .collect();
            attrs.sort();
            attrs
        })
        .collect()
}

#[test]
fn every_col_is_written_back_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    for format in ["", r#"defaultColWidth="20""#, r#"baseColWidth="12""#] {
        let first = made(dir.path(), format, COLS);
        let read = zcel_io::load(&first).unwrap().book;
        let second = dir.path().join("second.xlsx");
        zcel_io::save_as(&read, read.first_sheet(), &second, Some(&first)).unwrap();
        assert_eq!(cols(&second), said(COLS), "{format}");
        // And as the book has them.
        let again = zcel_io::load(&second).unwrap().book;
        let widths = |book: &Book| -> Vec<(u32, ColWidth)> {
            book.col_width_settings(book.first_sheet()).collect()
        };
        assert_eq!(widths(&again), widths(&read));
        assert_eq!(widths(&read).len(), zcel_core::MAX_COLS as usize);
    }
}

#[test]
fn a_width_nobody_set_counts_and_one_of_nothing_hides() {
    let dir = tempfile::tempdir().unwrap();
    let xml =
        r#"<col min="1" max="2" width="30"/><col min="3" max="3" width="0" customWidth="1"/>"#;
    let book = zcel_io::load(&made(dir.path(), "", xml)).unwrap().book;
    let sheet = book.first_sheet();
    assert_eq!(book.col_width(sheet, 1), Some(30.));
    assert!(!book.col_width_setting(sheet, 1).unwrap().custom);
    assert_eq!(book.hidden_cols(sheet).collect::<Vec<_>>(), [2]);
    assert_eq!(book.col_width(sheet, 2), None);
}

/// Excel gives a column whose element has no width of its own that width
/// and not the sheet's default, and hides one that has none at all.
#[test]
fn a_column_with_a_style_or_a_mark_is_as_wide_as_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let collapsed = r#"<col min="5" max="5" width="20" collapsed="1"/>"#;
    let format = r#"defaultColWidth="20""#;
    let mut book = zcel_io::load(&made(dir.path(), format, collapsed))
        .unwrap()
        .book;
    let sheet = book.first_sheet();
    let bold = CellStyle {
        bold: true,
        ..CellStyle::default()
    };
    book.set_col_style(sheet, 2, Some(bold));
    let path = dir.path().join("styled.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    for col in cols(&path) {
        assert!(col.contains(&r#"width="20""#.to_owned()), "{col:?}");
        assert!(!col.iter().any(|a| a.starts_with("custom")), "{col:?}");
    }
    assert_eq!(cols(&path).len(), 2);
    let again = zcel_io::load(&path).unwrap().book;
    assert_eq!(again.col_widths(sheet).count(), 0);
}

#[test]
fn widths_come_back_from_xlsb_and_ods() {
    let dir = tempfile::tempdir().unwrap();
    let book = zcel_io::load(&made(dir.path(), "", COLS)).unwrap().book;
    let sheet = book.first_sheet();
    let widths = |book: &Book| -> Vec<(u32, ColWidth)> {
        book.col_width_settings(book.first_sheet()).collect()
    };
    let xlsb = dir.path().join("book.xlsb");
    zcel_io::save(&book, sheet, &xlsb).unwrap();
    let again = zcel_io::load(&xlsb).unwrap().book;
    let (now, was) = (widths(&again), widths(&book));
    assert_eq!(now.len(), was.len());
    for ((col, now), (_, was)) in now.into_iter().zip(was) {
        // The format counts in 256ths.
        assert!((now.chars - was.chars).abs() <= 1. / 512., "{col}");
        assert_eq!((now.fitted, now.custom), (was.fitted, was.custom), "{col}");
    }
    let ods = dir.path().join("book.ods");
    zcel_io::save(&book, sheet, &ods).unwrap();
    let again = zcel_io::load(&ods).unwrap().book;
    // The width most columns have is the sheet's default there.
    let default = again.default_col_width(sheet).width;
    for col in [0, 1, 2, 7, 9, 5000] {
        let was = book.col_width(sheet, col).unwrap();
        let now = again.col_width(sheet, col).or(default).unwrap();
        assert!((now - was).abs() < 0.08, "{col}: {now} and not {was}");
    }
}

/// The other columns are as wide as the file says of one nobody sized: on
/// a scaled screen that is not quite the width at 100%. Columns of any
/// other width, as some programs write them, say nothing of the rest.
#[test]
fn a_column_newly_styled_is_as_wide_as_those_nobody_sized() {
    let dir = tempfile::tempdir().unwrap();
    for (width, usual) in [("9.23046875", "9.23046875"), ("30", "9.140625")] {
        let one = format!(r#"<col min="1" max="1" width="{width}"/>"#);
        let mut book = zcel_io::load(&made(dir.path(), "", &one)).unwrap().book;
        let sheet = book.first_sheet();
        let bold = CellStyle {
            bold: true,
            ..CellStyle::default()
        };
        book.set_col_style(sheet, 2, Some(bold));
        let path = dir.path().join("styled.xlsx");
        zcel_io::save(&book, sheet, &path).unwrap();
        let styled = cols(&path).pop().unwrap();
        assert!(styled.contains(&format!("width=\"{usual}\"")), "{styled:?}");
    }
}
