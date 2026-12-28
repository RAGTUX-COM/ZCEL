//! Rows of turned text keep the height a file gives them, whoever set it,
//! and their cells their angle.

use std::io::Read as _;
use std::path::Path;

use zcel_core::{Book, CellRange, CellRef, Rotation, RowHeight, StylePatch};

/// The height each row was given and whether somebody set it; 80.05 is on
/// no pixel of any screen.
const HEIGHTS: [RowHeight; 3] = [
    RowHeight::custom(80.05),
    RowHeight::fitted(80.05),
    RowHeight::fitted(33.3),
];

const TURNS: [Rotation; 3] = [
    Rotation::Degrees(45),
    Rotation::Degrees(-90),
    Rotation::Stacked,
];

fn made() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, (height, turn)) in (0..).zip(HEIGHTS.into_iter().zip(TURNS)) {
        let at = CellRef::new(row, 0);
        book.set_input(sheet, at, "Heading").unwrap();
        let patch = StylePatch {
            rotation: Some(turn),
            ..StylePatch::default()
        };
        book.set_style(sheet, CellRange::single(at), patch);
        book.set_row_height(sheet, row, Some(height));
    }
    book
}

/// The heights the first sheet of the file writes, and the marks that
/// somebody set them.
fn written(path: &Path) -> Vec<(String, bool)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut entry = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    entry.read_to_string(&mut xml).unwrap();
    xml.split("<row ")
        .skip(1)
        .map(|row| {
            let tag = row.split('>').next().unwrap();
            let height = tag.split(" ht=\"").nth(1).unwrap();
            let height = height.split('"').next().unwrap().to_owned();
            (height, tag.contains("customHeight=\"1\""))
        })
        .collect()
}

#[test]
fn heights_of_rows_of_turned_text_go_back_as_they_were_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("turned.xlsx");
    let mut book = made();
    let told = HEIGHTS.map(|h| (h.points.to_string(), h.custom));
    // Saved, opened and saved again.
    for _ in 0..3 {
        let sheet = book.first_sheet();
        zcel_io::save(&book, sheet, &path).unwrap();
        assert_eq!(written(&path), told);
        book = zcel_io::load(&path).unwrap().book;
        let sheet = book.first_sheet();
        for (row, (height, turn)) in (0..).zip(HEIGHTS.into_iter().zip(TURNS)) {
            assert_eq!(book.row_height(sheet, row), Some(height));
            let style = book.style_at(sheet, CellRef::new(row, 0));
            assert_eq!(style.rotation, turn);
        }
    }
}
