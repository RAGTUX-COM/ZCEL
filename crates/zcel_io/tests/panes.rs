//! Split panes through a file: written into a new package and into the
//! file a book came from, and read back the same; taking a split away
//! takes it out of the file.

use std::io::Read;

use zcel_core::{Book, PaneId, PaneSplit, SheetView};

fn entry(path: &std::path::Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn a_split_view_saves_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, "A1".parse().unwrap(), "x").unwrap();
    let split = PaneSplit {
        x: 2310,
        y: 1500,
        top_left: "B3".parse().unwrap(),
        active: PaneId::TopRight,
    };
    book.set_sheet_split(sheet, Some(split));
    book.set_sheet_view(
        sheet,
        Some(SheetView {
            top_left: "D20".parse().unwrap(),
            ..SheetView::default()
        }),
    );
    let path = dir.path().join("split.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let sheet = again.first_sheet();
    assert_eq!(again.sheet_split(sheet), Some(split));
    assert_eq!(
        again.sheet_view(sheet).unwrap().top_left,
        "D20".parse().unwrap()
    );

    // Saved into that file, unchanged, then without the split.
    let kept = dir.path().join("kept.xlsx");
    zcel_io::save_as(&again, sheet, &kept, Some(&path)).unwrap();
    assert_eq!(
        zcel_io::load(&kept).unwrap().book.sheet_split(sheet),
        Some(split)
    );
    let mut plain = again.clone();
    plain.set_sheet_split(sheet, None);
    let gone = dir.path().join("gone.xlsx");
    zcel_io::save_as(&plain, sheet, &gone, Some(&kept)).unwrap();
    let xml = entry(&gone, "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("<pane"), "{xml}");
    assert!(!xml.contains(r#"topLeftCell="B3""#), "{xml}");
    assert_eq!(zcel_io::load(&gone).unwrap().book.sheet_split(sheet), None);
}

/// The cell Excel has active on each sheet of `splits.xlsx` and
/// `splits.xls` when it opens them (`make-splits.ps1`): that of the pane
/// that is active. Excel leaves the top left pane's out when it is A1.
#[test]
fn the_active_cell_is_the_active_panes() {
    let excel = ["A1", "D2", "B9", "E12", "A1", "D2", "A1", "D2"];
    for name in ["splits.xlsx", "splits.xls"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/other")
            .join(name);
        let book = zcel_io::load(&path).unwrap().book;
        let active: Vec<String> = book
            .sheet_ids()
            .into_iter()
            .map(|s| book.sheet_view(s).unwrap().active.to_string())
            .collect();
        assert_eq!(active, excel, "{name}");
    }
}
