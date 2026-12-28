//! Slicers of files Excel made (`tools/oracle/windows/make-slicers.ps1`):
//! read as Excel shows them, saved as they were, changed, and made in
//! zcel. With `ZCEL_KEEP_SLICERS` set to a folder the files are left there,
//! for that script to read back in Excel (`-Read`).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Aggregate, Anchor, Book, CellRange, CellRef, DataField, Follows, Marker, PivotField,
    PivotSource, PivotTable, SheetId, SlicerCross, SlicerPick, Table, TableColumn,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn parts(path: &Path) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            (file.name().unwrap().into_owned(), text)
        })
        .collect()
}

fn load(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

fn save(book: &Book, source: Option<&Path>, name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join(name);
    zcel_io::save_as(book, book.first_sheet(), &out, source).unwrap();
    if let Some(keep) = std::env::var_os("ZCEL_KEEP_SLICERS") {
        std::fs::copy(&out, Path::new(&keep).join(name)).unwrap();
    }
    (dir, out)
}

/// The buttons of a cache as the script prints Excel's.
fn items(book: &Book, cache: &str) -> String {
    let shown = book.every_slicer_item(cache, &[]);
    let shown = shown.iter().map(|i| {
        let sign = if i.selected { '+' } else { '-' };
        format!("{sign}{}{}", i.item, if i.has_data { "" } else { "~" })
    });
    shown.collect::<Vec<_>>().join(" ")
}

/// Every slicer: its name, cache, buttons and the tables it filters.
fn slicers(book: &Book) -> Vec<String> {
    book.slicers()
        .map(|(sheet, _, s)| {
            let pivots = book.slicer_pivots(&s.cache).into_iter();
            let pivots: Vec<&str> = pivots
                .map(|i| book.pivot_tables()[i].name.as_str())
                .collect();
            format!(
                "{} on {} of {} [{}]: {}",
                s.name,
                book.sheet_name(sheet),
                s.cache,
                pivots.join(","),
                items(book, &s.cache)
            )
        })
        .collect()
}

fn pick(book: &mut Book, cache: &str, items: &[&str], toggle: bool) {
    for item in items {
        let shown = book.slicer_items(cache, &[]);
        let at = shown.iter().position(|i| i.item == *item).unwrap();
        let pick = match toggle {
            true => SlicerPick::Toggle(at..=at),
            false => SlicerPick::Only(at..=at),
        };
        for index in book.pick_in_slicer(cache, &pick, &[]) {
            book.refresh_pivot(index).unwrap();
        }
    }
}

fn anchor(col: u32, row: u32) -> Anchor {
    let marker = |col, row| Marker {
        col,
        row,
        ..Marker::default()
    };
    Anchor::TwoCell {
        from: marker(col, row),
        to: marker(col + 2, row + 12),
        follows: Follows::Move,
        size: Some(zcel_core::SLICER_SIZE),
    }
}

const PIVOT_SLICERS: [&str; 2] = [
    "Region on Pivot of Slicer_Region [One,Two]: -East +North -South -West",
    "Quarter on Pivot of Slicer_Quarter [One]: -Q1 +Q2 +Q4 +Q3~ +(blank)~",
];

#[test]
fn slicers_are_read_as_excel_shows_them() {
    let table = load(&fixture("slicers-table.xlsx"));
    assert_eq!(
        slicers(&table),
        [
            "Region on List of Slicer_Region []: -East +North -South -West",
            "Quarter on List of Slicer_Quarter []: -Q1 +Q2 +Q4 +Q3~ +(blank)~",
        ]
    );
    // The names Excel gives the caches are not among the book's.
    assert!(table.names().is_empty(), "{:?}", table.names());
    assert_eq!(
        slicers(&load(&fixture("slicers-pivot.xlsx"))),
        PIVOT_SLICERS
    );

    let set = load(&fixture("slicers-settings.xlsx"));
    let mut of_two = slicers(&set);
    of_two[0] = of_two[0].replace("[Two,One]", "[One,Two]");
    assert_eq!(
        of_two,
        [
            "Region on Pivot of Slicer_Region [One,Two]: -West -South +North -East",
            "Quarter on Pivot of Slicer_Quarter [One]: -Q1 +Q2 +Q3 +Q4 +(blank)",
            "Product on Pivot of Slicer_Product [Two]: +Apples +Pears +Figs~",
        ]
    );
    let looks: Vec<_> = set
        .slicers()
        .map(|(_, _, s)| {
            (
                s.caption.as_str(),
                s.columns,
                s.show_header,
                s.style.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        looks,
        [
            ("Where", 2, true, Some("SlicerStyleDark2")),
            ("Quarter", 1, false, None),
            ("Product", 1, true, None),
        ]
    );
    let region = set.slicer_cache("Slicer_Region").unwrap();
    assert!(region.descending && region.cross == SlicerCross::InPlace);
    let quarter = set.slicer_cache("Slicer_Quarter").unwrap();
    assert!(!quarter.show_missing && quarter.cross == SlicerCross::None);

    // One connected to no table shows what it did.
    let apart = slicers(&load(&fixture("slicers-apart.xlsx")));
    assert!(
        apart[0].ends_with("[]: -West -South +North -East"),
        "{apart:?}"
    );
}

#[test]
fn a_save_leaves_slicers_nobody_changed_as_they_were() {
    for name in [
        "table",
        "pivot",
        "settings",
        "apart",
        "timeline",
        "timelines",
    ] {
        let source = fixture(&format!("slicers-{name}.xlsx"));
        let book = load(&source);
        let (_dir, out) = save(&book, Some(&source), &format!("same-{name}.xlsx"));
        let (was, now) = (parts(&source), parts(&out));
        for (part, xml) in &was {
            let kept = ["licer", "imeline", "xl/drawings/", "xl/pivot"];
            if kept.iter().any(|k| part.contains(k)) {
                // These books keep no names, so who refreshed goes too.
                let xml = &xml.replace("refreshedBy=\"Excel User\"", "refreshedBy=\"Author\"");
                assert!(now.get(part) == Some(xml), "{part} of {name}");
            }
        }
        let caches = |x: &str| x.matches("<definedName name=\"Slicer_").count();
        let (was, now) = (&was["xl/workbook.xml"], &now["xl/workbook.xml"]);
        assert_eq!(caches(was), caches(now), "{now}");
        assert_eq!(slicers(&load(&out)), slicers(&book));
    }
}

#[test]
fn what_is_chosen_in_a_slicer_is_saved() {
    let source = fixture("slicers-table.xlsx");
    let mut book = load(&source);
    pick(&mut book, "Slicer_Region", &["South"], false);
    pick(&mut book, "Slicer_Quarter", &["Q1", "Q3"], true);
    let (_dir, out) = save(&book, Some(&source), "chosen-table.xlsx");
    let again = load(&out);
    assert_eq!(
        slicers(&again),
        [
            "Region on List of Slicer_Region []: -East -North +South -West",
            "Quarter on List of Slicer_Quarter []: +Q1 -Q3 +(blank) +Q2~ +Q4~",
        ]
    );

    let source = fixture("slicers-pivot.xlsx");
    let mut book = load(&source);
    pick(&mut book, "Slicer_Region", &["East"], false);
    pick(&mut book, "Slicer_Region", &["South"], true);
    pick(&mut book, "Slicer_Quarter", &["Q2"], true);
    let (_dir, out) = save(&book, Some(&source), "chosen-pivot.xlsx");
    let mut again = load(&out);
    assert_eq!(slicers(&again), slicers(&book));
    assert_eq!(
        slicers(&again),
        [
            "Region on Pivot of Slicer_Region [One,Two]: +East -North +South -West",
            "Quarter on Pivot of Slicer_Quarter [One]: -Q1 -Q2 +Q3 +Q4 +(blank)",
        ]
    );
    for index in 0..2 {
        again.refresh_pivot(index).unwrap();
    }
    assert_eq!(slicers(&again), slicers(&book));
    let xml = &parts(&out)["xl/slicerCaches/slicerCache1.xml"];
    assert!(xml.contains("xr10:uid="), "{xml}");
}

#[test]
fn a_slicer_s_name_look_and_settings_are_saved() {
    let source = fixture("slicers-pivot.xlsx");
    let mut book = load(&source);
    let (sheet, id) = book.slicers().map(|(s, id, _)| (s, id)).next().unwrap();
    book.change_slicer(sheet, id, |s| {
        s.name = "Areas & more".to_owned();
        s.caption = "Where <to>".to_owned();
        s.columns = 3;
        s.button_height = 300_000;
        s.style = Some("SlicerStyleDark4".to_owned());
        s.locked = true;
    });
    book.change_slicer_cache("Slicer_Region", |c| {
        c.descending = true;
        c.custom_lists = false;
        c.hide_no_data = true;
    });
    let (_dir, out) = save(&book, Some(&source), "changed-pivot.xlsx");
    let again = load(&out);
    let (was, now) = (
        book.slicer(sheet, id).unwrap(),
        again.slicers().next().unwrap().2,
    );
    assert_eq!(now.name, "Areas & more");
    assert_eq!(
        (&now.caption, now.columns, now.button_height, now.locked),
        (&was.caption, was.columns, was.button_height, was.locked)
    );
    assert_eq!(now.style, was.style);
    let cache = again.slicer_cache("Slicer_Region").unwrap();
    assert!(cache.descending && !cache.custom_lists && cache.hide_no_data);
    assert_eq!(slicers(&again), slicers(&book));
}

#[test]
fn a_deleted_slicer_leaves_nothing_in_the_file() {
    for name in ["table", "pivot"] {
        let source = fixture(&format!("slicers-{name}.xlsx"));
        let mut book = load(&source);
        let (sheet, id) = book.slicers().map(|(s, id, _)| (s, id)).next().unwrap();
        for index in book.remove_slicer(sheet, id) {
            book.refresh_pivot(index).unwrap();
        }
        let (_dir, out) = save(&book, Some(&source), &format!("one-less-{name}.xlsx"));
        let now = parts(&out);
        let left: Vec<&String> = now
            .iter()
            .filter(|(_, xml)| xml.contains("Slicer_Region"))
            .map(|(part, _)| part)
            .collect();
        assert!(left.is_empty(), "{left:?}");
        assert!(!now.contains_key("xl/slicerCaches/slicerCache1.xml"));
        assert_eq!(slicers(&load(&out)).len(), 1);

        // And the last of them takes every part and list with it.
        let (sheet, id) = book.slicers().map(|(s, id, _)| (s, id)).next().unwrap();
        for index in book.remove_slicer(sheet, id) {
            book.refresh_pivot(index).unwrap();
        }
        let (_dir, out) = save(&book, Some(&source), &format!("none-{name}.xlsx"));
        for (part, xml) in parts(&out) {
            assert!(!part.contains("licer"), "{part}");
            // The styles say which style new slicers have.
            if part == "xl/styles.xml" {
                continue;
            }
            assert!(!xml.contains("licer"), "{part}: {xml}");
        }
    }
}

#[test]
fn a_slicer_of_a_table_that_is_gone_stays_in_the_file() {
    // The file's slicer apart, chosen in.
    let source = fixture("slicers-apart.xlsx");
    let mut book = load(&source);
    pick(&mut book, "Slicer_Region", &["East"], true);
    let (_dir, out) = save(&book, Some(&source), "chosen-apart.xlsx");
    let again = load(&out);
    assert!(slicers(&again)[0].ends_with("[]: -West -South +North +East"));

    // Both PivotTables deleted: the cache their slicers name stays too.
    let source = fixture("slicers-pivot.xlsx");
    let mut book = load(&source);
    book.remove_pivot_table(1).unwrap();
    book.remove_pivot_table(0).unwrap();
    let (_dir, out) = save(&book, Some(&source), "no-pivots.xlsx");
    assert!(parts(&out).contains_key("xl/pivotCache/pivotCacheDefinition1.xml"));
    let again = load(&out);
    assert_eq!(slicers(&again), slicers(&book));
    assert_eq!(slicers(&again).len(), 2);
}

const HEADS: [&str; 5] = ["Region", "Product", "Quarter", "Units", "Amount"];
const ROWS: [[&str; 5]; 6] = [
    ["North", "Apples", "Q1", "4", "120"],
    ["North", "Pears", "Q2", "7", "80"],
    ["South", "Apples", "Q1", "2", "95"],
    ["South", "Figs", "Q3", "9", "40"],
    ["East", "Pears", "Q4", "12", "150"],
    ["East", "Apples", "", "3", "60"],
];

fn data(book: &mut Book, sheet: SheetId) -> CellRange {
    for (row, cells) in (0..).zip([HEADS].iter().chain(&ROWS)) {
        for (col, text) in (0..).zip(cells) {
            book.set_input(sheet, CellRef::new(row, col), text).unwrap();
        }
    }
    CellRange::new(CellRef::new(0, 0), CellRef::new(ROWS.len() as u32, 4))
}

/// A book made in zcel with a table, a PivotTable and slicers of both on
/// one sheet.
fn made() -> Book {
    let mut book = Book::new();
    let list = book.first_sheet();
    let range = data(&mut book, list);
    book.add_table(Table {
        sheet: list,
        id: 0,
        name: "Sales".to_owned(),
        display_name: "Sales".to_owned(),
        range,
        header_rows: 1,
        totals_rows: 0,
        columns: HEADS
            .iter()
            .map(|name| TableColumn {
                name: (*name).to_owned(),
                ..TableColumn::default()
            })
            .collect(),
        style: None,
        filter: Some(zcel_core::AutoFilter::new(range)),
    })
    .unwrap();
    let mut pivot = PivotTable::new("Totals", list, CellRef::new(20, 0));
    pivot.source = PivotSource {
        book: None,
        sheet: Some(book.sheet_name(list).to_owned()),
        range: Some(range),
        name: None,
    };
    pivot.fields = HEADS
        .iter()
        .map(|name| PivotField {
            name: (*name).to_owned(),
            ..PivotField::default()
        })
        .collect();
    pivot.rows = vec![0];
    pivot.data = vec![DataField {
        field: 4,
        name: "Sum of Amount".to_owned(),
        function: Aggregate::Sum,
        ..DataField::default()
    }];
    let index = book.add_pivot_table(pivot);
    book.refresh_pivot(index).unwrap();
    book.add_table_slicer(list, anchor(6, 0), "Sales", "Product")
        .unwrap();
    book.add_pivot_slicer(list, anchor(9, 0), index, 2).unwrap();
    book.add_pivot_slicer(list, anchor(12, 0), index, 3)
        .unwrap();
    book.refresh_pivot(index).unwrap();
    pick(&mut book, "Slicer_Product", &["Apples"], false);
    pick(&mut book, "Slicer_Quarter", &["Q1", "(blank)"], true);
    book
}

const MADE: [&str; 3] = [
    "Product on Sheet1 of Slicer_Product []: +Apples -Figs -Pears",
    "Quarter on Sheet1 of Slicer_Quarter [Totals]: -Q1 +Q2 +Q3 +Q4 -(blank)",
    "Units on Sheet1 of Slicer_Units [Totals]: +7 +9 +12 +2~ +3~ +4~",
];

#[test]
fn slicers_made_in_zcel_are_saved() {
    let mut book = made();
    assert_eq!(slicers(&book), MADE);
    let (_dir, out) = save(&book, None, "made.xlsx");
    let again = load(&out);
    assert_eq!(slicers(&again), MADE);
    // Those of tables and those of PivotTables are in parts of their own.
    let now = parts(&out);
    assert!(now.contains_key("xl/slicers/slicer2.xml"));
    assert!(!now.contains_key("xl/slicers/slicer3.xml"));

    // Saved again, over the file, with one more and one less.
    let sheet = book.first_sheet();
    book.add_table_slicer(sheet, anchor(6, 14), "Sales", "Region")
        .unwrap();
    let units = book.slicers().find(|(_, _, s)| s.name == "Units");
    let units = units.map(|(_, id, _)| id).unwrap();
    book.remove_slicer(sheet, units);
    let (_dir, second) = save(&book, Some(&out), "made-again.xlsx");
    assert_eq!(slicers(&load(&second)), slicers(&book));
    assert_eq!(slicers(&book).len(), 3);
    let now = parts(&second);
    let caches = now.keys().filter(|p| p.contains("slicerCaches/"));
    assert_eq!(caches.count(), 3);
}

#[test]
fn tables_made_in_zcel_share_a_cache_for_a_slicer_of_both() {
    let mut book = made();
    let sheet = book.first_sheet();
    let mut second = book.pivot_tables()[0].clone();
    second.name = "Products".to_owned();
    second.range = CellRange::single(CellRef::new(20, 5));
    second.rows = vec![1];
    second.slicers.clear();
    for field in &mut second.fields {
        (field.items, field.hidden) = (Vec::new(), Vec::new());
    }
    let index = book.add_pivot_table(second);
    book.refresh_pivot(index).unwrap();
    assert_eq!(book.slicer_connections("Slicer_Quarter"), [0, 1]);
    book.connect_slicer("Slicer_Quarter", index, true);
    book.refresh_pivot(index).unwrap();
    book.add_pivot_slicer(sheet, anchor(15, 0), index, 1)
        .unwrap();
    pick(&mut book, "Slicer_Product1", &["Pears"], true);
    let (_dir, out) = save(&book, None, "shared.xlsx");
    let caches = parts(&out);
    let caches = caches.keys().filter(|p| p.contains("pivotCacheDef"));
    assert_eq!(caches.filter(|p| !p.contains("rels")).count(), 1);
    let mut again = load(&out);
    assert_eq!(slicers(&again), slicers(&book));
    for index in 0..2 {
        again.refresh_pivot(index).unwrap();
    }
    assert_eq!(slicers(&again), slicers(&book));
}

#[test]
fn drawn_slicers_are_not_reported_as_shapes_left_out() {
    let loaded = zcel_io::load(&fixture("slicers-pivot.xlsx")).unwrap();
    assert_eq!(loaded.report.summary(), None);
}

#[test]
fn slicers_go_into_a_file_that_had_none() {
    let source = fixture("slicers-pivot.xlsx");
    let mut book = load(&source);
    let ids: Vec<_> = book.slicers().map(|(s, id, _)| (s, id)).collect();
    for (sheet, id) in ids {
        for index in book.remove_slicer(sheet, id) {
            book.refresh_pivot(index).unwrap();
        }
    }
    let (_dir, bare) = save(&book, Some(&source), "bare.xlsx");
    let mut book = load(&bare);
    let sheet = book.sheet_by_name("Pivot").unwrap();
    // "Units" is a column of numbers whose values the cache does not list.
    let one = book.pivot_tables().iter().position(|p| p.name == "One");
    let one = one.unwrap();
    for field in [1, 3] {
        book.add_pivot_slicer(sheet, anchor(8, 0), one, field)
            .unwrap();
    }
    book.refresh_pivot(one).unwrap();
    let two = 1 - one;
    assert_eq!(book.slicer_connections("Slicer_Product").len(), 2);
    book.connect_slicer("Slicer_Product", two, true);
    book.refresh_pivot(two).unwrap();
    pick(&mut book, "Slicer_Product", &["Figs"], false);
    pick(&mut book, "Slicer_Units", &["5"], true);
    let (_dir, out) = save(&book, Some(&bare), "into-bare.xlsx");
    let again = load(&out);
    assert_eq!(slicers(&again), slicers(&book));
    let shown = slicers(&again);
    assert!(shown[0].ends_with("-Apples +Figs -Pears"), "{shown:?}");
    assert!(shown[1].contains("-5~ "), "{shown:?}");
}
