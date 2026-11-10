//! Sparklines through a save and a load, in a new book and in a file
//! that has other things to keep.

use std::path::{Path, PathBuf};

use zcel_core::{
    Axis, AxisBound, Book, CellRef, Color, EmptyAs, LineEdit, Sparkline, SparklineGroup,
    SparklineKind,
};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn groups(book: &Book, sheet: zcel_core::SheetId) -> Vec<SparklineGroup> {
    book.sparklines(sheet)
        .unwrap()
        .groups()
        .iter()
        .map(|g| (**g).clone())
        .collect()
}

fn lines() -> SparklineGroup {
    SparklineGroup {
        sparklines: vec![
            Sparkline {
                at: at("F2"),
                formula: "Sheet1!B2:E2".to_owned(),
            },
            Sparkline {
                at: at("F3"),
                formula: "Sheet1!B3:E3".to_owned(),
            },
        ],
        markers: true,
        high: true,
        empty_as: EmptyAs::Gap,
        line_weight: Some(1.5),
        ..SparklineGroup::new(SparklineKind::Line)
    }
}

fn columns() -> SparklineGroup {
    let mut group = SparklineGroup::new(SparklineKind::Column);
    group.sparklines.push(Sparkline {
        at: at("B8"),
        formula: "Sheet1!B2:B6".to_owned(),
    });
    group.negative = true;
    group.show_axis = true;
    group.min = AxisBound::Custom(-5.);
    group.max = AxisBound::Group;
    group.colors.series = Color::rgb(0x112233);
    group.colors.negative = Color::rgb(0xAA0000);
    group
}

#[test]
fn sparklines_round_trip_in_a_new_book() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, text) in [
        ("B2", "1"),
        ("C2", "3"),
        ("D2", "2"),
        ("E2", "5"),
        ("B3", "-2"),
    ] {
        book.set_input(sheet, at(cell), text).unwrap();
    }
    book.add_sparkline_group(sheet, lines());
    book.add_sparkline_group(sheet, columns());
    let path = dir.path().join("sparklines.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let loaded = zcel_io::load(&path).unwrap();
    assert!(loaded.report.is_empty(), "{:?}", loaded.report.summary());
    let again = loaded.book;
    let sheet = again.first_sheet();
    assert_eq!(groups(&again, sheet), [lines(), columns()]);
    let all = again.sparklines(sheet).unwrap();
    let (group, first) = all
        .in_range(zcel_core::CellRange::single(at("F2")))
        .next()
        .unwrap();
    assert_eq!(
        again.sparkline_values(sheet, group, first),
        [Some(1.), Some(3.), Some(2.), Some(5.)]
    );
}

#[test]
fn sparklines_are_saved_into_a_file_beside_what_it_holds() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("validation.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let name = book.sheet_name(sheet).to_owned();
    let mut group = lines();
    for sparkline in &mut group.sparklines {
        sparkline.formula = sparkline.formula.replace("Sheet1", &name);
    }
    book.add_sparkline_group(sheet, group.clone());
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let mut again = zcel_io::load(&out).unwrap().book;
    assert_eq!(groups(&again, sheet), [group]);
    // One extension list, with the sparklines in it.
    let sheet_xml = {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml
    };
    assert_eq!(sheet_xml.matches("<extLst>").count(), 1);
    assert!(sheet_xml.contains("x14:sparklineGroups"));

    // Edited and saved in place, the file follows; cleared, it has none.
    again
        .edit_lines(sheet, LineEdit::insert(Axis::Cols, 0, 1))
        .unwrap();
    zcel_io::save(&again, sheet, &out).unwrap();
    let mut moved = zcel_io::load(&out).unwrap().book;
    let read = groups(&moved, sheet);
    assert_eq!(read[0].sparklines[0].at, at("G2"));
    assert_eq!(read[0].sparklines[0].formula, format!("{name}!C2:F2"));
    moved.clear_sparklines(sheet, zcel_core::CellRange::new(at("A1"), at("Z99")));
    zcel_io::save(&moved, sheet, &out).unwrap();
    let cleared = zcel_io::load(&out).unwrap().book;
    assert!(cleared.sparklines(sheet).unwrap().is_empty());
}
