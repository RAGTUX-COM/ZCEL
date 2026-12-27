//! What a save once dropped without a word: filters by groups of dates,
//! the sorts files remember, headings without a dropdown button and cells
//! holding empty text. `date-filters.xlsx` is Excel's own
//! (`tools/oracle/windows/make-date-filters.ps1`), and its sheet "Shown"
//! says which rows Excel shows of each filter.

use std::path::{Path, PathBuf};

use zcel_core::{
    Axis, Book, CellRef, CellValue, Color, ColumnFilter, DateGroup, FilterScope, LineEdit,
    NoButton, SheetId, SortBy,
};
use zcel_io::SaveOptions;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/date-filters.xlsx")
}

fn load(path: &Path) -> Book {
    let loaded = zcel_io::load(path).unwrap();
    assert!(loaded.report.is_empty(), "{:?}", loaded.report);
    loaded.book
}

/// `book` saved and read again: into the package it came from, and as a
/// file with no package to write into.
fn saved(book: &Book) -> [(&'static str, Book); 2] {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.xlsx");
    let source = std::fs::read(fixture()).unwrap();
    [("into its package", source), ("fresh", Vec::new())].map(|(how, source)| {
        let sheet = book.first_sheet();
        zcel_io::save_from(book, sheet, &path, &source, SaveOptions::default()).unwrap();
        (how, load(&path))
    })
}

fn sheet(book: &Book, name: &str) -> SheetId {
    book.sheet_by_name(name).unwrap()
}

/// The rows of 2 to 16 that show, as the sheet "Shown" writes them.
fn shown(book: &Book, sheet: SheetId) -> String {
    let rows: Vec<String> = (1..16)
        .filter(|row| !book.is_row_hidden(sheet, *row))
        .map(|row| (row + 1).to_string())
        .collect();
    rows.join(" ")
}

/// Each filter's sheet and the rows Excel shows of it.
fn cases(book: &Book) -> Vec<(String, String)> {
    let says = sheet(book, "Shown");
    (0..)
        .map_while(|row| {
            let text = |col| book.display(says, CellRef::new(row, col));
            Some((text(0)?, text(1)?))
        })
        .collect()
}

#[test]
fn filters_by_groups_of_dates_show_the_rows_excel_shows() {
    let mut book = load(&fixture());
    let cases = cases(&book);
    assert_eq!(cases.len(), 9);
    for (name, rows) in &cases {
        let s = sheet(&book, name);
        assert_eq!(shown(&book, s), *rows, "{name} as loaded");
        book.filter_rows(s);
        assert_eq!(shown(&book, s), *rows, "{name} filtered again");
    }
    let several = book.auto_filter(sheet(&book, "Several")).unwrap();
    assert_eq!(
        several.columns[&0],
        ColumnFilter {
            values: vec!["apple".into()],
            dates: vec![
                DateGroup::new(2025, vec![]),
                DateGroup::new(2024, vec![2]),
                DateGroup::new(1900, vec![]),
            ],
            ..ColumnFilter::default()
        }
    );
}

#[test]
fn filters_by_groups_of_dates_are_saved() {
    let book = load(&fixture());
    let cases = cases(&book);
    for (how, mut read) in saved(&book) {
        for (name, rows) in &cases {
            let s = sheet(&read, name);
            assert_eq!(
                read.auto_filter(s),
                book.auto_filter(sheet(&book, name)),
                "{name} {how}"
            );
            read.filter_rows(s);
            assert_eq!(shown(&read, s), *rows, "{name} {how}, filtered again");
        }
        let table = |book: &Book| book.tables()[0].filter.clone();
        assert!(!table(&book).unwrap().columns[&0].dates.is_empty());
        assert_eq!(table(&read), table(&book), "{how}");
    }
}

#[test]
fn a_filter_by_dates_follows_edits_and_keeps_empty_cells() {
    let mut book = load(&fixture());
    let s = sheet(&book, "Several");
    let edit = LineEdit::insert(Axis::Cols, 0, 2);
    book.edit_lines(s, edit).unwrap();
    let mut filter = book.auto_filter(s).unwrap().columns[&2].clone();
    filter.blanks = true;
    book.set_column_filter(s, 2, Some(filter));
    assert_eq!(shown(&book, s), "5 9 10 13 15 16");
    for (how, mut read) in saved(&book) {
        let s = sheet(&read, "Several");
        assert_eq!(read.auto_filter(s), book.auto_filter(s), "{how}");
        read.filter_rows(s);
        assert_eq!(shown(&read, s), "5 9 10 13 15 16", "{how}");
    }
}

#[test]
fn the_filter_menu_lists_dates_by_year_and_month() {
    let book = load(&fixture());
    let s = sheet(&book, "Several");
    let list = book.filter_list_in(s, &FilterScope::Sheet, 0);
    let dates: Vec<(i64, Vec<u32>, bool)> = list
        .dates
        .iter()
        .map(|(d, on)| (d.year, d.within().to_vec(), *on))
        .collect();
    // As Excel's tree: later years first, and within one in order.
    assert_eq!(
        dates,
        [
            (2025, vec![1, 1, 0, 0, 0], true),
            (2024, vec![1, 1, 0, 0, 0], false),
            (2024, vec![1, 2, 12, 0, 0], false),
            (2024, vec![1, 2, 12, 30, 30], false),
            (2024, vec![2, 29, 0, 0, 0], true),
            (2023, vec![1, 1, 0, 0, 0], false),
            (1900, vec![2, 29, 0, 0, 0], true),
        ]
    );
    let values: Vec<(&str, bool)> = list.values.iter().map(|(v, on)| (&**v, *on)).collect();
    // Times and numbers in no format of dates are not in the tree.
    assert_eq!(
        values,
        [
            ("12:00", false),
            ("1078254:00", false),
            ("45,292", false),
            ("45292", false),
            ("2024-01-01", false),
            ("apple", true)
        ]
    );
    assert_eq!(list.blanks, Some(false));
}

#[test]
fn the_sorts_a_file_remembers_are_saved() {
    let mut book = load(&fixture());
    let sorted = sheet(&book, "Sorted");
    let block = sheet(&book, "Block");
    let sort = book
        .auto_filter(sorted)
        .unwrap()
        .sort_state
        .clone()
        .unwrap();
    assert!(sort.case_sensitive && !sort.left_to_right);
    assert_eq!(
        sort.keys[0].by,
        SortBy::Color {
            color: Some(Color::rgb(0xFF0000)),
            font: false
        }
    );
    assert_eq!(sort.keys[1].custom_list.as_deref(), Some("9,8,7"));
    assert_eq!(book.sheet_sort(sorted), None);
    let plain = book.sheet_sort(block).unwrap();
    assert!(plain.left_to_right && plain.keys[0].descending);
    assert!(
        book.tables()[0]
            .filter
            .as_ref()
            .unwrap()
            .sort_state
            .is_some()
    );
    // They follow the cells.
    for s in [sorted, block] {
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 3))
            .unwrap();
    }
    let plain = book.sheet_sort(block).unwrap();
    assert_eq!(plain.range.to_string(), "A6:D6");
    for (how, read) in saved(&book) {
        assert_eq!(read.auto_filter(sorted), book.auto_filter(sorted), "{how}");
        assert_eq!(read.sheet_sort(sorted), None, "{how}");
        assert_eq!(read.sheet_sort(block), book.sheet_sort(block), "{how}");
        let table = |book: &Book| book.tables()[0].filter.clone();
        assert_eq!(table(&read), table(&book), "{how}");
    }
}

#[test]
fn headings_without_a_button_stay_without() {
    let book = load(&fixture());
    let s = sheet(&book, "Buttons");
    let filter = book.auto_filter(s).unwrap();
    assert_eq!(filter.buttonless[&0], NoButton::Hidden);
    assert_eq!(filter.buttonless[&1], NoButton::Hidden);
    assert_eq!(filter.columns.len(), 1);
}

#[test]
fn cells_holding_empty_text_are_not_saved_empty() {
    let mut book = load(&fixture());
    let s = sheet(&book, "Empty text");
    let empty = Some(CellValue::Text(String::new()));
    for (how, mut read) in std::iter::once(("loaded", book.clone())).chain(saved(&book)) {
        for cell in ["A1", "A2", "A3"] {
            assert_eq!(read.get(s, at(cell)), empty.as_ref(), "{cell} {how}");
        }
        assert_eq!(read.get(s, at("A4")), None, "{how}");
        read.calculate_now();
        assert_eq!(read.get(s, at("B1")), Some(&CellValue::Number(3.)), "{how}");
        assert_eq!(
            read.get(s, at("B2")),
            Some(&CellValue::Bool(false)),
            "{how}"
        );
    }
    // A change beside them leaves them too.
    book.set_input(s, at("A4"), "x").unwrap();
    for (how, read) in saved(&book) {
        assert_eq!(read.get(s, at("A2")), empty.as_ref(), "{how}");
    }
}
