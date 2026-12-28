//! Tables in .xls: Excel's own file (`tools/oracle/windows/make-xls-tables.ps1`)
//! and what it reads of it, and what zcel writes read again.

mod saved;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use saved::fixture;
use zcel_core::{Book, CellRef};

/// What each table is, by its number, and the table styles of the workbook.
fn tables(path: &Path) -> BTreeMap<u32, String> {
    let book = zcel_io::load(path).unwrap().book;
    let mut out = BTreeMap::new();
    for table in book.tables() {
        let mut table = table.clone();
        for (at, column) in table.columns.clone().iter().enumerate() {
            // What a total is, is in its cell.
            let total = book.totals_cell(&table, at);
            let of = &mut table.columns[at];
            of.totals_label = Some(format!("{total:?}"));
            of.totals_function = None;
            of.totals_formula = None;
            of.calculated_formula = column.calculated_formula.clone();
        }
        assert!(out.insert(table.id, format!("{table:#?}")).is_none());
    }
    let looks = book.table_looks();
    let styles = looks.custom.iter().map(|style| {
        let of = (&style.name, style.for_tables, style.for_pivots);
        format!("{of:?} {:?}", style.in_order())
    });
    out.insert(0, styles.collect());
    out
}

/// What a save of `from` as `to` leaves out.
fn save(book: &Book, from: &Path, to: &Path) -> Vec<&'static str> {
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(book, book.first_sheet(), to, Some(from), options).unwrap();
    let lost = made.left_out().to_vec();
    zcel_io::save_as(book, book.first_sheet(), to, Some(from)).unwrap();
    lost
}

fn converted(from: &Path, to: &Path) -> Vec<&'static str> {
    save(&zcel_io::load(from).unwrap().book, from, to)
}

fn same(ours: &BTreeMap<u32, String>, theirs: &BTreeMap<u32, String>) {
    assert_eq!(ours.len(), theirs.len());
    for (id, table) in theirs {
        assert_eq!(
            ours.get(id),
            Some(table),
            "table {id}\n{}\n{table}",
            ours[id]
        );
    }
}

/// The parts of a package whose names start with `start`, joined.
fn parts(path: &Path, start: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        if entry.name().unwrap().starts_with(start) {
            entry.read_to_string(&mut out).unwrap();
        }
    }
    out
}

/// `from` with what `change` makes of the text of each of its tables.
fn changed(from: &Path, to: &Path, change: impl Fn(String) -> String) {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(from).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        out.start_file(&*name, options).unwrap();
        if name.starts_with("xl/tables/") {
            data = change(String::from_utf8(data).unwrap()).into_bytes();
        }
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap();
}

#[test]
fn excel_s_two_files_have_the_same_tables() {
    let old = tables(&fixture("twins/tables.xls"));
    assert_eq!(old.len(), 8);
    same(&old, &tables(&fixture("twins/tables.xls.xlsx")));
}

#[test]
fn tables_come_back() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["twins/tables.xls", "twins/tables.xls.xlsx"] {
        let from = fixture(name);
        let to = dir.path().join("a.xls");
        assert_eq!(converted(&from, &to), Vec::<&str>::new(), "{name}");
        same(&tables(&to), &tables(&from));
    }
}

/// One cell changed and the file saved in its place.
#[test]
fn tables_stay_through_a_save_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    std::fs::copy(fixture("twins/tables.xls"), &path).unwrap();
    let before = tables(&path);
    for turn in 0..3 {
        let mut book = zcel_io::load(&path).unwrap().book;
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(40, 0), &format!("{turn}"))
            .unwrap();
        assert_eq!(save(&book, &path, &path), Vec::<&str>::new());
        same(&tables(&path), &before);
    }
}

/// The looks and cell styles of a table and its columns, its sort and what
/// is said of it, which zcel keeps as they were.
#[test]
fn what_tables_keep_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let (xls, back) = (dir.path().join("a.xls"), dir.path().join("back.xlsx"));
    converted(&fixture("twins/tables.xls.xlsx"), &xls);
    converted(&xls, &back);
    let all = parts(&back, "xl/tables/");
    for text in [
        r#"dataCellStyle="Good""#,
        r#"comment="said of it""#,
        r#"<sortState ref="A2:F13"><sortCondition descending="1" ref="B2:B13"/><sortCondition ref="D2:D13"/></sortState>"#,
        r#"name="two_x000a_lines""#,
        r#"totalsRowFunction="stdDev""#,
        "<calculatedColumnFormula>Totals!$D3+Totals!$E3*$K$1</calculatedColumnFormula>",
    ] {
        assert!(all.contains(text), "{text}\n{all}");
    }
    let count = |text: &str, of: &str| of.matches(text).count();
    let theirs = parts(&fixture("twins/tables.xls.xlsx"), "xl/tables/");
    for look in ["headerRowDxfId", "dataDxfId", "totalsRowDxfId"] {
        assert_eq!(count(look, &all), count(look, &theirs), "{look}");
    }
}

/// As many columns as an .xls has, whose table takes several records.
#[test]
fn a_table_as_wide_as_the_sheet_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let (new, old) = (dir.path().join("a.xlsx"), dir.path().join("a.xls"));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let title = |col: u32| format!("{} {col}", "a long title ".repeat(8));
    for col in 0..256 {
        for (row, text) in [title(col), "1".to_owned()].iter().enumerate() {
            let at = CellRef::new(row as u32, col);
            book.set_input(sheet, at, text).unwrap();
        }
    }
    let range = zcel_core::CellRange::new(CellRef::new(0, 0), CellRef::new(1, 255));
    let columns = (0..256).map(|col| zcel_core::TableColumn {
        name: title(col),
        ..Default::default()
    });
    let mut table = zcel_core::Table::new(sheet, "Wide", range, columns.collect());
    // One that says nothing of its style has one without a name.
    table.style = Some(zcel_core::TableStyleInfo {
        name: String::new(),
        first_column: false,
        last_column: false,
        row_stripes: true,
        column_stripes: false,
    });
    book.add_table(table).unwrap();
    zcel_io::save_as(&book, sheet, &new, None).unwrap();
    assert_eq!(converted(&new, &old), Vec::<&str>::new());
    same(&tables(&old), &tables(&new));
}

/// What an .xls has no place for is named, and the rest is there.
#[test]
fn what_tables_lose_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let (new, old) = (dir.path().join("a.xlsx"), dir.path().join("a.xls"));
    let from = fixture("twins/tables.xls.xlsx");
    changed(&from, &new, |xml| {
        xml.replace(
            "</table>",
            r#"<extLst><ext uri="{504A1905-F514-4f6f-8877-14C23A59335A}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:table altText="a"/></ext></extLst></table>"#,
        )
    });
    // The text is no table, though it is called one.
    same(&tables(&new), &tables(&from));
    assert_eq!(converted(&new, &old), ["the alternative texts of tables"]);
    same(&tables(&old), &tables(&from));

    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, text) in ["Item", "1"].iter().enumerate() {
        book.set_input(sheet, CellRef::new(70_000 + row as u32, 0), text)
            .unwrap();
    }
    let range = zcel_core::CellRange::new(CellRef::new(70_000, 0), CellRef::new(70_001, 0));
    let column = zcel_core::TableColumn {
        name: "Item".into(),
        ..Default::default()
    };
    let table = zcel_core::Table::new(sheet, "Low", range, vec![column]);
    book.add_table(table).unwrap();
    zcel_io::save_as(&book, sheet, &new, None).unwrap();
    let lost = converted(&new, &old);
    assert!(
        lost.contains(&"some tables, whose cells become plain ones"),
        "{lost:?}"
    );
    assert_eq!(tables(&old).len(), 1);
}
