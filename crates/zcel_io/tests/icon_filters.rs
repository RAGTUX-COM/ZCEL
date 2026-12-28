//! AutoFilters by an icon. Files hold those of Excel 2010 (stars, triangles
//! and boxes) as an alternative beside a filter that older programs read
//! instead; Excel refuses a whole file that has one where the icons of
//! Excel 2007 go. `icon-filters.xlsx` and `.xlsb` are Excel's own
//! (`tools/oracle/windows/make-icon-filters.ps1`), and their sheet "Shown"
//! says which rows Excel shows of each filter.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Book, CellRange, CellRef, ColumnFilter, Criteria, IconStyle, SheetId, SortBy, SortCondition,
    SortState,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{name}"))
}

fn load(path: &Path) -> Book {
    let loaded = zcel_io::load(path).unwrap();
    assert!(loaded.report.is_empty(), "{:?}", loaded.report);
    loaded.book
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    xml
}

fn shown(book: &Book, sheet: SheetId) -> String {
    let rows: Vec<String> = (1..11)
        .filter(|row| !book.is_row_hidden(sheet, *row))
        .map(|row| (row + 1).to_string())
        .collect();
    rows.join(" ")
}

/// Every filter of `book` is as Excel has it, and filters as it does.
fn check(book: &mut Book, how: &str) {
    let of = |style, index| Criteria::Icon { style, index };
    let says = book.sheet_by_name("Shown").unwrap();
    for (row, criteria) in [
        of(IconStyle::TrafficLights3, Some(0)),
        of(IconStyle::Stars3, Some(0)),
        of(IconStyle::Triangles3, Some(1)),
        of(IconStyle::Boxes5, Some(2)),
        of(IconStyle::Arrows3, None),
    ]
    .into_iter()
    .enumerate()
    {
        let text = |col| book.display(says, CellRef::new(row as u32, col)).unwrap();
        let (name, rows) = (text(0), text(1));
        let sheet = book.sheet_by_name(&name).unwrap();
        let filter = &book.auto_filter(sheet).unwrap().columns[&0];
        assert_eq!(*filter, ColumnFilter::by(criteria), "{name} {how}");
        assert_eq!(shown(book, sheet), rows, "{name} {how}");
        book.filter_rows(sheet);
        assert_eq!(shown(book, sheet), rows, "{name} {how}, filtered again");
    }
}

#[test]
fn filters_by_icons_are_read_and_saved_as_excel_has_them() {
    let dir = tempfile::tempdir().unwrap();
    for from in ["xlsx", "xlsb"] {
        let own = fixture(&format!("excel-oracle/icon-filters.{from}"));
        let mut book = load(&own);
        check(&mut book, from);
        for to in ["xlsx", "xlsb"] {
            let path = dir.path().join(format!("{from}.{to}"));
            zcel_io::save_as(&book, book.first_sheet(), &path, Some(&own)).unwrap();
            check(&mut load(&path), &format!("{from} saved as {to}"));
        }
    }
}

#[test]
fn icons_of_excel_2010_go_where_excel_looks_for_them() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let at = |a: &str| a.parse::<CellRef>().unwrap();
    let range = |a, b| CellRange::new(at(a), at(b));
    for (cell, input) in [("A1", "a"), ("B1", "b"), ("A2", "1"), ("B2", "2")] {
        book.set_input(s, at(cell), input).unwrap();
    }
    book.add_auto_filter(s, range("A1", "B2"));
    let icon = |style, index| ColumnFilter::by(Criteria::Icon { style, index });
    book.set_column_filter(s, 0, Some(icon(IconStyle::Stars3, Some(1))));
    book.set_column_filter(s, 1, Some(icon(IconStyle::Flags3, Some(1))));
    let mut filter = book.auto_filter(s).unwrap().clone();
    let key = |style, index| SortCondition {
        by: SortBy::Icon { style, index },
        ..SortCondition::by_value(range("A2", "A2"), false)
    };
    filter.sort_state = Some(SortState {
        keys: vec![
            key(IconStyle::Boxes5, Some(4)),
            key(IconStyle::Flags3, Some(1)),
            key(IconStyle::Arrows3, None),
        ],
        ..SortState::new(range("A2", "B2"))
    });
    book.set_auto_filter(s, Some(filter.clone()));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("icons.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let xml = part(&path, "xl/worksheets/sheet1.xml");
    for has in [
        r#"<mc:Choice Requires="x14"><x14:iconFilter iconSet="3Stars" iconId="1"/></mc:Choice><mc:Fallback>"#,
        r#"<filterColumn colId="1"><iconFilter iconSet="3Flags" iconId="1"/></filterColumn>"#,
        r#"<mc:Choice Requires="x14"><x14:sortCondition sortBy="icon" ref="A2" iconSet="5Boxes" iconId="4"/></mc:Choice>"#,
        r#"<sortCondition sortBy="icon" ref="A2" iconSet="3Flags" iconId="1"/>"#,
        r#"<sortCondition sortBy="icon" ref="A2"/>"#,
    ] {
        assert!(xml.contains(has), "{has}\nin\n{xml}");
    }
    assert_eq!(load(&path).auto_filter(s), Some(&filter));
}

#[test]
fn a_filter_over_a_sheet_without_cells_is_kept() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let range: CellRange = CellRange::new("B2".parse().unwrap(), "C9".parse().unwrap());
    book.set_input(s, range.start, "a").unwrap();
    book.add_auto_filter(s, range);
    book.set_input(s, range.start, "").unwrap();
    assert!(book.auto_filter(s).is_some());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    assert_eq!(load(&path).auto_filter(s).map(|f| f.range), Some(range));
}

/// A sort by colour a filter remembers. By a font's colour it refers to a
/// font: Excel 16.0 read a fill there as black, and sorted by that when the
/// filter was applied again.
#[test]
fn sorts_by_colors_are_saved_as_excel_reads_them() {
    use zcel_core::Color;
    let dir = tempfile::tempdir().unwrap();
    let red = Some(Color::rgb(0xFF0000));
    for (color, font, wanted) in [
        (red, true, r#"<font><color rgb="FFFF0000"/></font>"#),
        (None, true, r#"<font><color auto="1"/></font>"#),
        (red, false, r#"<fgColor rgb="FFFF0000"/>"#),
        (None, false, r#"patternType="none""#),
    ] {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let all = CellRange::new(CellRef::new(0, 0), CellRef::new(4, 0));
        let data = CellRange::new(CellRef::new(1, 0), all.end);
        for row in 0..5 {
            let at = CellRef::new(row, 0);
            book.set_input(sheet, at, &row.to_string()).unwrap();
        }
        book.add_auto_filter(sheet, all);
        let mut filter = book.auto_filter(sheet).unwrap().clone();
        let by = SortBy::Color { color, font };
        filter.sort_state = Some(SortState {
            keys: vec![SortCondition {
                by,
                ..SortCondition::by_value(data, false)
            }],
            ..SortState::new(data)
        });
        book.set_filter_in(sheet, &zcel_core::FilterScope::Sheet, Some(filter));
        for kind in ["xlsx", "xlsb"] {
            let path = dir.path().join(format!("sorted.{kind}"));
            zcel_io::save(&book, sheet, &path).unwrap();
            let back = load(&path);
            let filter = back.auto_filter(back.first_sheet()).unwrap();
            let sort = filter.sort_state.as_ref().unwrap();
            assert_eq!(sort.keys[0].by, by, "{kind}");
            if kind == "xlsx" {
                let styles = part(&path, "xl/styles.xml");
                let formats = styles.split("<dxfs").nth(1).unwrap();
                assert!(formats.contains(wanted), "{formats}");
            }
        }
    }
}
