//! Pivot tables moved, cleared and given other data, saved into the file
//! Excel made them in. With `ZCEL_KEEP_PIVOTS` set to a folder the files
//! are left there, for `tools/oracle/windows/open-check.ps1` to open.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRange, CellRef, FieldGroup, GroupBy, PivotSource, PivotStyleInfo};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn part(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    let mut file = zip.by_name(name).ok()?;
    file.read_to_string(&mut out).ok()?;
    Some(out)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn shown(book: &Book, index: usize) -> Vec<Vec<String>> {
    let p = &book.pivot_tables()[index];
    let cell = |row, col| book.display(p.sheet, CellRef::new(row, col));
    (p.range.start.row..=p.range.end.row)
        .map(|row| {
            (p.range.start.col..=p.range.end.col)
                .map(|col| cell(row, col).unwrap_or_default())
                .collect()
        })
        .collect()
}

/// `book` saved over `source` as `name` and read again, each table then
/// refreshed, which must change nothing.
fn saved(book: &Book, source: &Path, name: &str) -> (tempfile::TempDir, PathBuf, Book) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join(name);
    zcel_io::save_as(book, book.first_sheet(), &out, Some(source)).unwrap();
    if let Some(keep) = std::env::var_os("ZCEL_KEEP_PIVOTS") {
        std::fs::copy(&out, Path::new(&keep).join(name)).unwrap();
    }
    let mut again = zcel_io::load(&out).unwrap().book;
    assert_eq!(again.pivot_tables().len(), book.pivot_tables().len());
    for index in 0..again.pivot_tables().len() {
        let of = &again.pivot_tables()[index];
        let ours = book
            .pivot_tables()
            .iter()
            .position(|p| p.name == of.name && p.sheet == of.sheet)
            .unwrap();
        assert_eq!(of.range, book.pivot_tables()[ours].range);
        let read = shown(&again, index);
        assert_eq!(read, shown(book, ours));
        again.refresh_pivot(index).unwrap();
        assert_eq!(shown(&again, index), read, "table {index} of {name}");
    }
    (dir, out, again)
}

fn data(book: &Book, range: &str) -> PivotSource {
    let (a, b) = range.split_once(':').unwrap();
    let sheet = book.sheet_by_name("Data").unwrap();
    PivotSource {
        book: None,
        sheet: Some(book.sheet_name(sheet).to_owned()),
        range: Some(CellRange::new(at(a), at(b))),
        name: None,
    }
}

#[test]
fn a_moved_table_is_listed_where_it_went_and_keeps_its_definition() {
    let source = fixture("corpus/pivot.xlsx");
    let read = zcel_io::load(&source).unwrap().book;
    let before = part(&source, "xl/pivotTables/pivotTable1.xml").unwrap();

    // On its own sheet: the location alone changes.
    let mut book = read.clone();
    let sheet = book.pivot_tables()[0].sheet;
    book.move_pivot(0, sheet, at("H20")).unwrap();
    let (_dir, out, _) = saved(&book, &source, "moved-here.xlsx");
    let after = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    assert_eq!(
        after,
        before.replace(r#"ref="A3:D17""#, r#"ref="H20:K34""#),
        "the definition is the file's but for where it is"
    );
    assert_eq!(
        part(&out, "xl/pivotCache/pivotCacheDefinition1.xml"),
        part(&source, "xl/pivotCache/pivotCacheDefinition1.xml")
    );

    // To another sheet: that sheet lists it, and the first no longer does.
    let mut book = read.clone();
    let new = book.add_sheet(Some("New"), None).unwrap();
    book.move_pivot(0, new, at("B5")).unwrap();
    let (_dir, out, again) = saved(&book, &source, "moved-sheet.xlsx");
    let on = again.pivot_tables()[0].sheet;
    assert_eq!(again.sheet_name(on), "New");
    let lists = (1..=again.sheet_ids().len())
        .filter_map(|i| part(&out, &format!("xl/worksheets/_rels/sheet{i}.xml.rels")))
        .filter(|rels| rels.contains("pivotTable1.xml"))
        .count();
    assert_eq!(lists, 1);
    assert!(part(&out, "xl/pivotTables/pivotTable2.xml").is_none());
    let types = part(&out, "[Content_Types].xml").unwrap();
    assert_eq!(types.matches("pivotTable+xml").count(), 1);
}

#[test]
fn a_cleared_table_keeps_its_part_and_cache() {
    let source = fixture("corpus/pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    book.clear_pivot(0);
    book.refresh_pivot(0).unwrap();
    let (_dir, out, again) = saved(&book, &source, "cleared.xlsx");
    assert!(again.pivot_tables()[0].has_no_fields());
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    assert!(table.contains(r#"cacheId="13""#), "{table}");
    assert!(table.contains(r#"ref="A3:C20" firstHeaderRow="1" firstDataRow="1" firstDataCol="0""#));
}

#[test]
fn other_data_gives_a_table_a_cache_of_its_own() {
    // The one table of a cache: the old cache goes.
    let source = fixture("corpus/pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let to = data(&book, "A1:D9");
    book.change_pivot_source(0, to).unwrap();
    book.refresh_pivot(0).unwrap();
    let (_dir, out, again) = saved(&book, &source, "source.xlsx");
    let p = &again.pivot_tables()[0];
    assert_eq!(p.source.range.unwrap().to_string(), "A1:D9");
    let fields: Vec<&str> = p.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(fields, ["Region", "Product", "Quarter", "Amount"]);
    assert!(part(&out, "xl/pivotCache/pivotCacheDefinition1.xml").is_none());
    assert!(part(&out, "xl/pivotCache/pivotCacheRecords1.xml").is_none());
    let workbook = part(&out, "xl/workbook.xml").unwrap();
    assert_eq!(workbook.matches("<pivotCache ").count(), 1);

    // One of two tables of a cache: the other keeps it.
    let source = fixture("excel-oracle/pivot-shared-plain.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let cache = book.pivot_tables()[1].cache_part.clone().unwrap();
    assert_eq!(book.pivot_tables()[0].cache_part.as_ref(), Some(&cache));
    let other = shown(&book, 1);
    let mut to = book.pivot_tables()[0].source.clone();
    if let Some(range) = &mut to.range {
        range.end.row -= 2;
    }
    book.change_pivot_source(0, to).unwrap();
    book.refresh_pivot(0).unwrap();
    assert_eq!(shown(&book, 1), other);
    let (_dir, out, again) = saved(&book, &source, "source-shared.xlsx");
    assert!(part(&out, &cache).is_some());
    let workbook = part(&out, "xl/workbook.xml").unwrap();
    assert_eq!(workbook.matches("<pivotCache ").count(), 2);
    let caches: Vec<_> = again.pivot_tables().iter().map(|p| &p.cache_part).collect();
    assert_ne!(caches[0], caches[1]);
}

#[test]
fn fields_in_another_order_keep_what_the_file_says_of_them() {
    let source = fixture("corpus/pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_by_name("Data").unwrap();
    // The same columns the other way round, in H1:L13.
    for row in 0..13 {
        for col in 0..5 {
            let text = book
                .display(sheet, CellRef::new(row, col))
                .unwrap_or_default();
            book.set_input(sheet, CellRef::new(row, 11 - col), &text)
                .unwrap();
        }
    }
    let before = shown(&book, 0);
    let to = data(&book, "H1:L13");
    book.change_pivot_source(0, to).unwrap();
    book.refresh_pivot(0).unwrap();
    assert_eq!(shown(&book, 0), before);
    let (_dir, out, again) = saved(&book, &source, "source-order.xlsx");
    let fields: Vec<&str> = again.pivot_tables()[0]
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(fields, ["Units", "Amount", "Quarter", "Product", "Region"]);
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    assert!(table.contains(r#"<rowFields count="2"><field x="4"/><field x="3"/></rowFields>"#));
}

/// What Excel made of its own files, moving, clearing and giving other
/// data to the table (`make-pivot-manage.ps1`), and what zcel makes.
#[test]
fn tables_are_managed_as_excel_does() {
    type Change = fn(&mut Book);
    fn filtered_to(book: &mut Book, to: &str) {
        let new = book.add_sheet(Some("New"), None).unwrap();
        book.arrange_pivot(0, |p| {
            p.cols.clear();
            p.filters = vec![(2, None)];
        });
        book.refresh_pivot(0).unwrap();
        book.move_pivot(0, new, at(to)).unwrap();
    }
    fn other_data(book: &mut Book) {
        let to = data(book, "G1:J4");
        book.change_pivot_source(0, to).unwrap();
        book.refresh_pivot(0).unwrap();
    }
    let cases: [(&str, &str, Change); 7] = [
        ("corpus/pivot", "moved", |b| filtered_to(b, "B5")),
        ("corpus/pivot", "up", |b| filtered_to(b, "A1")),
        ("excel-oracle/pivot-manage-src", "unfiltered", |b| {
            b.clear_pivot_filters(0);
            b.refresh_pivot(0).unwrap();
        }),
        ("excel-oracle/pivot-manage-src", "cleared", |b| {
            b.clear_pivot(0);
            b.refresh_pivot(0).unwrap();
        }),
        ("excel-oracle/pivot-manage-src", "source", other_data),
        ("excel-oracle/pivot-manage-hand", "hand-source", other_data),
        ("excel-oracle/pivot-manage-hand", "hand", |_| ()),
    ];
    for (from, to, change) in cases {
        let source = fixture(&format!("{from}.xlsx"));
        let mut book = zcel_io::load(&source).unwrap().book;
        change(&mut book);
        let excel = fixture(&format!("excel-oracle/pivot-manage-{to}.xlsx"));
        let excel = zcel_io::load(&excel).unwrap().book;
        let (ours, theirs) = (&book.pivot_tables()[0], &excel.pivot_tables()[0]);
        assert_eq!(shown(&book, 0), shown(&excel, 0), "{to}");
        assert_eq!(ours.areas(), theirs.areas(), "{to}");
        assert_eq!(book.sheet_name(ours.sheet), excel.sheet_name(theirs.sheet));
        let fields = |p: &zcel_core::PivotTable| -> Vec<(String, Option<String>, Vec<String>)> {
            p.fields
                .iter()
                .map(|f| (f.name.clone(), f.formula.clone(), f.hidden.clone()))
                .collect()
        };
        assert_eq!(fields(ours), fields(theirs), "{to}");
        assert_eq!(ours.filters, theirs.filters, "{to}");
        assert_eq!(ours.source.range, theirs.source.range, "{to}");
        saved(&book, &source, &format!("managed-{to}.xlsx"));
    }
}

/// PivotTable Options that zcel puts in the file: refreshing on open is
/// what the file asks for, not what zcel needs of Excel (which refreshes
/// every table zcel worked out), and the classic layout and the row
/// "Values" are read back.
#[test]
fn the_options_of_a_table_are_saved() {
    let source = fixture("corpus/pivot.xlsx");
    for (asked, classic, row) in [(false, true, false), (true, false, true)] {
        let mut book = zcel_io::load(&source).unwrap().book;
        book.arrange_pivot(0, |p| {
            p.cols.clear();
            let mut units = p.data[0].clone();
            (units.field, units.name) = (4, "Sum of Units".to_owned());
            p.data.push(units);
            (p.refresh_on_open, p.classic, p.values_row) = (asked, classic, row);
        });
        book.refresh_pivot(0).unwrap();
        let (_dir, out, again) = saved(&book, &source, &format!("options-{asked}.xlsx"));
        let p = &again.pivot_tables()[0];
        assert_eq!(
            (p.refresh_on_open, p.classic, p.values_row),
            (asked, classic, row)
        );
        let cache = part(&out, "xl/pivotCache/pivotCacheDefinition1.xml").unwrap();
        assert!(cache.contains(r#"refreshOnLoad="1""#));
    }
}

/// A value new in the data of a field grouped by hand is in a group of
/// its own name in the file. Excel does not open a cache whose groups
/// leave a value out.
#[test]
fn a_new_value_of_a_grouped_field_is_in_a_group() {
    for (name, refresh_only) in [("grouped-source.xlsx", false), ("grouped-more.xlsx", true)] {
        let source = fixture("excel-oracle/pivot-manage-hand.xlsx");
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.sheet_by_name("Data").unwrap();
        if refresh_only {
            book.set_input(sheet, at("A2"), "West").unwrap();
        } else {
            let to = data(&book, "G1:J4");
            book.change_pivot_source(0, to).unwrap();
        }
        book.refresh_pivot(0).unwrap();
        let (_dir, _, again) = saved(&book, &source, name);
        let p = &again.pivot_tables()[0];
        for field in &p.fields {
            let Some(FieldGroup {
                base,
                by: GroupBy::Items(of),
            }) = &field.group
            else {
                continue;
            };
            assert_eq!(of.len(), p.fields[*base].cache_items.len(), "{name}");
            assert!(of.iter().all(|g| *g < field.cache_items.len()));
            assert!(field.cache_items.iter().any(|i| i == "West"));
            assert!(field.items.iter().all(|i| field.cache_items.contains(i)));
        }
    }
}

/// A style and its options are written into the file's own definition,
/// of a table refreshed, rearranged or neither, None as Excel writes it.
#[test]
fn a_style_is_saved_as_excel_writes_it() {
    let source = fixture("corpus/pivot.xlsx");
    let dark = r#"<pivotTableStyleInfo name="PivotStyleDark7" showRowHeaders="0" showColHeaders="0" showRowStripes="1" showColStripes="1" showLastColumn="1"/>"#;
    let none = r#"<pivotTableStyleInfo showRowHeaders="1" showColHeaders="1" showRowStripes="1" showColStripes="1" showLastColumn="1"/>"#;
    for (name, headers, xml) in [(Some("PivotStyleDark7"), false, dark), (None, true, none)] {
        for how in ["styled", "refreshed", "rearranged"] {
            let mut book = zcel_io::load(&source).unwrap().book;
            match how {
                "refreshed" => book.refresh_pivot(0).unwrap(),
                "rearranged" => {
                    book.arrange_pivot(0, |p| p.cols.clear());
                    book.refresh_pivot(0).unwrap()
                }
                _ => Default::default(),
            };
            let style = PivotStyleInfo {
                name: name.map(str::to_owned),
                row_headers: headers,
                col_headers: headers,
                row_stripes: true,
                col_stripes: true,
                last_column: true,
            };
            assert!(book.set_pivot_style(0, style.clone()));
            assert!(!book.set_pivot_style(0, style.clone()));
            let file = format!("{how}-{headers}.xlsx");
            let (_dir, out, again) = saved(&book, &source, &file);
            assert_eq!(again.pivot_tables()[0].style, style, "{file}");
            let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
            assert!(table.contains(xml), "{file}: {table}");
        }
    }
}

/// The tag of the list of values field `index` of the first cache has.
fn listed(path: &Path, index: usize) -> String {
    let cache = part(path, "xl/pivotCache/pivotCacheDefinition1.xml").unwrap();
    let field = cache.split("<cacheField ").nth(index + 1).unwrap();
    let from = field.find("<sharedItems").unwrap();
    field[from..=from + field[from..].find('>').unwrap()].to_owned()
}

/// Excel opens no file whose cache lists a value of a kind its list does
/// not speak of, whole numbers included, nor one whose field leaves out a
/// value the cache lists.
#[test]
fn values_of_another_kind_and_values_gone_are_spoken_of() {
    let source = fixture("corpus/pivot.xlsx");
    let read = zcel_io::load(&source).unwrap().book;
    let data = read.sheet_by_name("Data").unwrap();
    let with = |cell: &str, text: &str, rows: &[usize], name: &str| {
        let mut book = read.clone();
        book.set_input(data, at(cell), text).unwrap();
        book.arrange_pivot(0, |p| p.rows = rows.to_vec());
        book.refresh_pivot(0).unwrap();
        saved(&book, &source, name)
    };
    let has = |tag: &str, says: &[&str], not: &[&str]| {
        assert!(says.iter().all(|s| tag.contains(s)), "{tag}");
        assert!(!not.iter().any(|s| tag.contains(s)), "{tag}");
    };
    let mixed = r#"containsMixedTypes="1""#;
    let whole = r#"containsInteger="1""#;
    let blank = r#"containsBlank="1""#;
    let no_text = r#"containsString="0""#;

    let (_dir, out, _) = with("A3", "12", &[0, 1], "kind-number.xlsx");
    has(&listed(&out, 0), &[mixed, whole], &[blank]);
    let (_dir, out, _) = with("A3", "1.5", &[0, 1], "kind-fraction.xlsx");
    has(&listed(&out, 0), &[mixed, "containsNumber"], &[whole]);
    let (_dir, out, _) = with("A3", "", &[0, 1], "kind-blank.xlsx");
    has(&listed(&out, 0), &[blank], &[mixed]);
    let (_dir, out, _) = with("E3", "", &[4], "kind-numbers-blank.xlsx");
    has(&listed(&out, 4), &[blank, whole, no_text], &["SemiMixed"]);
    let table = part(&out, "xl/pivotTables/pivotTable1.xml").unwrap();
    assert!(
        table.contains(r#"<item m="1" x="1"/><item t="default"/>"#),
        "the 7 that went: {table}"
    );
    let (_dir, out, _) = with("E3", "x", &[4], "kind-numbers-text.xlsx");
    has(&listed(&out, 4), &[mixed, whole], &[no_text]);

    // A table made here, its numbers whole.
    let mut book = read.clone();
    let sheet = book.add_sheet(Some("Own"), None).unwrap();
    let mut own = zcel_core::PivotTable::new("Own", sheet, at("A3"));
    own.source = read.pivot_tables()[0].source.clone();
    own.fields = read.pivot_tables()[0].fields.clone();
    for field in &mut own.fields {
        (field.items, field.cache_items) = (Vec::new(), Vec::new());
    }
    (own.rows, own.data) = (vec![4], read.pivot_tables()[0].data.clone());
    book.add_pivot_table(own);
    book.refresh_pivot(1).unwrap();
    let (_dir, out, _) = saved(&book, &source, "kind-own.xlsx");
    let cache = part(&out, "xl/pivotCache/pivotCacheDefinition2.xml").unwrap();
    assert!(
        cache.contains(r#"containsNumber="1" containsInteger="1" count="9""#),
        "{cache}"
    );
}

#[test]
fn a_heading_of_two_lines_is_written_as_excel_writes_it() {
    let source = fixture("corpus/pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let data = book.sheet_by_name("Data").unwrap();
    let heading = zcel_core::CellInput::Typed("Unit\nPrice".to_owned());
    book.apply_inputs(&[(data, at("D1"), heading)]);
    book.refresh_pivot(0).unwrap();
    book.arrange_pivot(0, |p| {
        p.data = vec![zcel_core::DataField {
            field: 3,
            name: "Sum of\nit".to_owned(),
            ..Default::default()
        }];
    });
    book.refresh_pivot(0).unwrap();
    let (_dir, out, again) = saved(&book, &source, "two-lines.xlsx");
    let table = &again.pivot_tables()[0];
    assert_eq!(table.fields[3].name, "Unit\nPrice");
    assert_eq!(table.data[0].name, "Sum of\nit");
    let caches = (1..4)
        .filter_map(|n| part(&out, &format!("xl/pivotCache/pivotCacheDefinition{n}.xml")))
        .filter(|c| c.contains(r#"name="Unit_x000A_Price""#));
    assert_eq!(caches.count(), 1);
}

/// The pages of a report filter are tables of their own in the file, and
/// the table they are of is still the file's.
#[test]
fn the_pages_of_a_filter_are_saved() {
    let source = fixture("corpus/pivot.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    book.arrange_pivot(0, |p| {
        p.filters = vec![(2, None)];
        p.cols.clear();
    });
    book.refresh_pivot(0).unwrap();
    let items = book.pivot_page_items(0, 2);
    assert!(items.len() > 1, "{items:?}");
    for item in &items {
        let name = book.pivot_page_name(0, 2, item);
        let sheet = book.add_sheet(name.as_deref(), None).unwrap();
        let page = book.pivot_page(0, 2, item, sheet).unwrap();
        let page = book.add_pivot_table(page);
        book.refresh_pivot(page).unwrap();
        assert_eq!(book.display(sheet, at("B1")).as_ref(), Some(item));
    }
    let (_dir, out, again) = saved(&book, &source, "filter-pages.xlsx");
    for item in &items {
        let sheet = again.sheet_by_name(item).unwrap();
        let page = again.pivot_tables().iter().find(|p| p.sheet == sheet);
        assert_eq!(page.unwrap().filters, [(2, Some(item.clone()))]);
    }
    assert!(part(&out, "xl/pivotTables/pivotTable1.xml").is_some());
}
