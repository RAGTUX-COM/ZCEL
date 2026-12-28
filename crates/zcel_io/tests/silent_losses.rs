//! What a save once dropped without a word: filters by groups of dates,
//! the sorts files remember, headings without a dropdown button and cells
//! holding empty text. `date-filters.xlsx` is Excel's own
//! (`tools/oracle/windows/make-date-filters.ps1`), and its sheet "Shown"
//! says which rows Excel shows of each filter.

use std::path::{Path, PathBuf};

use zcel_core::{
    Axis, Book, CellRange, CellRef, CellValue, Color, ColumnFilter, DateGroup, FilterScope,
    LineEdit, NoButton, NumberFormat, SheetId, SortBy,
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

/// A part of the package in `bytes`.
fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut xml).unwrap();
    xml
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

/// `date-filters.xlsx` with a pivot cache that reads two ranges of the file
/// `own` and one of another, as Excel writes them of a PivotTable made
/// before its workbook had a name.
fn with_own_ranges(at: &Path, own: &str) {
    use std::io::{Read, Write};
    let mut source = zip::ZipArchive::new(std::fs::File::open(fixture()).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(at).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    let rel = |id: u32, target: &str| {
        format!(
            r#"<Relationship Id="rId{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath" Target="{target}" TargetMode="External"/>"#
        )
    };
    let rels = [rel(1, own), rel(2, "own.xlsx"), rel(3, "other.xlsx")].concat();
    out.start_file(
        "xl/pivotCache/_rels/pivotCacheDefinition1.xml.rels",
        options,
    )
    .unwrap();
    out.write_all(
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
        )
        .as_bytes(),
    )
    .unwrap();
    out.finish().unwrap();
}

#[test]
fn ranges_of_the_workbook_itself_follow_a_save_as() {
    let dir = tempfile::tempdir().unwrap();
    let (own, moved) = (
        dir.path().join("own.xlsx"),
        dir.path().join("new name.xlsx"),
    );
    let target = |path: &Path| {
        let path = path.to_string_lossy().into_owned();
        format!(
            "file:///{}",
            path.trim_start_matches('/').replace(' ', "%20")
        )
    };
    with_own_ranges(&own, &target(&own));
    let book = load(&own);
    let targets = |path: &Path| -> Vec<String> {
        let rels = "xl/pivotCache/_rels/pivotCacheDefinition1.xml.rels";
        let xml = part(&std::fs::read(path).unwrap(), rels);
        xml.split("Target=\"")
            .skip(1)
            .map(|t| t.split('"').next().unwrap().to_owned())
            .collect()
    };
    zcel_io::save_as(&book, book.first_sheet(), &moved, Some(&own)).unwrap();
    let new = target(&moved);
    assert_eq!(targets(&moved), [new.clone(), new, "other.xlsx".to_owned()]);
    // Saved in place it stays what it was.
    zcel_io::save(&book, book.first_sheet(), &own).unwrap();
    assert_eq!(targets(&own)[0], target(&own));
}

#[test]
fn a_copied_sheets_tables_are_saved() {
    let mut book = load(&fixture());
    let s = sheet(&book, "Table");
    let was: Vec<_> = book.tables_on(s).cloned().collect();
    assert!(!was.is_empty());
    let copy = book.duplicate_sheet(s).unwrap();
    let name = book.sheet_name(copy).to_owned();
    for (how, read) in saved(&book) {
        let own: Vec<_> = read.tables_on(sheet(&read, &name)).collect();
        assert_eq!(own.len(), was.len(), "{how}");
        for (own, was) in own.iter().zip(&was) {
            assert_ne!(own.name, was.name, "{how}");
            assert_eq!((own.range, &own.filter), (was.range, &was.filter), "{how}");
        }
    }
}

/// Each attribute of the elements `tag` of a part.
fn attribute(xml: &str, tag: &str, name: &str) -> Vec<String> {
    let (open, key) = (format!("<{tag} "), format!(" {name}=\""));
    xml.split(&open)
        .skip(1)
        .filter_map(|rest| {
            let element = format!(" {}", rest.split('>').next()?);
            let (_, value) = element.split_once(&key)?;
            Some(value.split('"').next()?.to_owned())
        })
        .collect()
}

/// The height of the rows nobody set, and the width of columns that only
/// have a look, are those of the font on the screen the file was made on.
/// The writer rounds the one and knows its own of the other.
#[test]
fn sizes_nobody_set_stay_the_files() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle");
    let dir = tempfile::tempdir().unwrap();
    for (file, sheet) in [("cf-shown.xlsx", 4), ("pivot-captions.xlsx", 2)] {
        let source = std::fs::read(folder.join(file)).unwrap();
        let book = load(&folder.join(file));
        let out = dir.path().join(file);
        let options = zcel_io::SaveOptions::default();
        zcel_io::save_from(&book, book.first_sheet(), &out, &source, options).unwrap();
        let part = format!("xl/worksheets/sheet{sheet}.xml");
        let was = self::part(&source, &part);
        let is = self::part(&std::fs::read(&out).unwrap(), &part);
        for (tag, name) in [
            ("sheetFormatPr", "defaultRowHeight"),
            ("sheetFormatPr", "customHeight"),
            ("col", "width"),
            ("col", "customWidth"),
        ] {
            let was = attribute(&was, tag, name);
            assert_eq!(attribute(&is, tag, name), was, "{file} {tag} {name}");
        }
    }
}

#[test]
fn text_typed_after_an_apostrophe_says_so() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let cell = |a: &str| a.parse::<CellRef>().unwrap();
    for (at, input) in [
        ("A1", "'007"),
        ("A2", "plain"),
        ("A3", "'=1+1"),
        ("A4", "7"),
    ] {
        book.set_input(s, cell(at), input).unwrap();
    }
    book.set_format(
        s,
        CellRange::new(cell("A5"), cell("A5")),
        NumberFormat::new("@"),
    );
    book.set_input(s, cell("A5"), "'007").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("quoted.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let styles = part(&bytes, "xl/styles.xml");
    let xfs: Vec<&str> = styles
        .split_once("<cellXfs")
        .unwrap()
        .1
        .split("<xf ")
        .skip(1)
        .collect();
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    let quoted = |at: &str| {
        let tag = sheet.split_once(&format!("<c r=\"{at}\"")).unwrap().1;
        let tag = &tag[..tag.find('>').unwrap()];
        tag.split_once("s=\"").is_some_and(|(_, s)| {
            let xf: usize = s[..s.find('"').unwrap()].parse().unwrap();
            xfs[xf].contains("quotePrefix=\"1\"")
        })
    };
    let all = ["A1", "A2", "A3", "A4", "A5"].map(quoted);
    assert_eq!(all, [true, false, true, false, true]);
    let again = load(&path);
    assert_eq!(again.input(s, cell("A1")).as_deref(), Some("'007"));
}

/// `book` saved at `path` with the part `name` changed.
fn with_part(book: &Book, path: &Path, name: &str, change: impl Fn(String) -> String) {
    use std::io::{Read, Write};
    zcel_io::save(book, book.first_sheet(), path).unwrap();
    let bytes = std::fs::read(path).unwrap();
    let mut source = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if entry_name == name {
            bytes = change(String::from_utf8(bytes).unwrap()).into_bytes();
        }
        out.start_file(entry_name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
}

/// Heights, widths and groups of dates no Excel writes do not stop the
/// file from opening, and are brought within Excel's bounds.
#[test]
fn sizes_and_dates_past_all_bounds_are_not_saved() {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_input(s, at("A1"), "Day").unwrap();
    book.set_input(s, at("A2"), "2024-03-05").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crafted.xlsx");
    let sheet = "xl/worksheets/sheet1.xml";
    let limit = |n: f32, top: f32| n.is_finite() && (0. ..=top).contains(&n);
    for size in ["inf", "-inf", "NaN", "1e30", "-5", "100000"] {
        with_part(&book, &path, sheet, |_| {
            format!(
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultRowHeight="{size}" customHeight="1"/><cols><col min="1" max="1" width="{size}" customWidth="1"/><col min="2" max="2" width="{size}" style="0"/></cols><sheetData><row r="1" ht="{size}" customHeight="1"><c r="A1"><v>1</v></c></row><row r="2" ht="{size}"><c r="A2"><v>45356</v></c></row></sheetData><autoFilter ref="A1:A2"><filterColumn colId="0"><filters><dateGroupItem year="-9223372036854775808" month="4294967295" day="0" dateTimeGrouping="day"/><dateGroupItem year="9223372036854775807" dateTimeGrouping="year"/></filters></filterColumn></autoFilter></worksheet>"#
            )
        });
        let read = load(&path);
        let s = read.first_sheet();
        for (_, height) in read.row_heights(s) {
            assert!(limit(height.points, 409.6), "{size}: {height:?}");
        }
        for (_, width) in read.col_widths(s) {
            assert!(limit(width, 255.), "{size}: {width}");
        }
        assert!(limit(read.default_row_height(s), 409.6), "{size}");
        let again = dir.path().join("again.xlsx");
        zcel_io::save_as(&read, s, &again, Some(&path)).unwrap();
        let xml = part(&std::fs::read(&again).unwrap(), sheet);
        for (tag, name, top) in [
            ("row", "ht", 409.6),
            ("col", "width", 255.),
            ("sheetFormatPr", "defaultRowHeight", 409.6),
        ] {
            for value in attribute(&xml, tag, name) {
                if let Ok(n) = value.parse::<f32>() {
                    assert!(limit(n, top), "{size}: {tag} {name}={value}");
                }
            }
        }
    }
}
