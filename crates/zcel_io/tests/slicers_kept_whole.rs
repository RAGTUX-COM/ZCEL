//! What a file has of slicers and timelines hangs together after every way
//! of making, copying, renaming and deleting them, their tables and their
//! sheets: Excel repairs a file where a frame, a slicer, a cache or a table
//! names one that is not there. With `ZCEL_KEEP_SLICERS` set to a folder the
//! files are left there, to open in Excel (`make-slicers.ps1 -Read`).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Aggregate, Anchor, AutoFilter, Book, CellRange, CellRef, DataField, DrawingId, DrawingKind,
    Follows, Marker, PivotField, PivotSource, PivotTable, SheetId, Table, TableColumn,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn load(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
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

/// The value of `attribute` in every tag of `xml` that starts with `tag`,
/// whatever its prefix.
fn values(xml: &str, tag: &str, attribute: &str) -> Vec<String> {
    let tags = xml.split('<').skip(1).filter(|t| {
        let name = t.split([' ', '>', '/']).next().unwrap_or_default();
        name.rsplit(':').next() == Some(tag)
    });
    tags.filter_map(|t| {
        let t = &t[..t.find('>')?];
        let from = t.find(&format!(" {attribute}=\""))? + attribute.len() + 3;
        let text = t[from..].split('"').next()?;
        // Drawings and the other parts have a line break each their way.
        let text = text.replace("&#xA;", "\n").replace("_x000A_", "\n");
        Some(text.replace("&apos;", "'"))
    })
    .collect()
}

/// The parts of this kind that `part` is related to.
fn related(parts: &BTreeMap<String, String>, part: &str, folder: &str) -> Vec<String> {
    let (dir, file) = part.rsplit_once('/').unwrap();
    let rels = parts.get(&format!("{dir}/_rels/{file}.rels"));
    let targets = rels.map(|r| values(r, "Relationship", "Target"));
    let of_kind = |t: String| {
        Some(format!(
            "xl/{folder}/{}",
            t.split_once(&format!("{folder}/"))?.1
        ))
    };
    targets.into_iter().flatten().filter_map(of_kind).collect()
}

/// Saves `book` over `source` and holds the file to what Excel needs.
fn saved(book: &Book, source: Option<&Path>, name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join(name);
    zcel_io::save_as(book, book.first_sheet(), &out, source).unwrap();
    if let Some(keep) = std::env::var_os("ZCEL_KEEP_SLICERS") {
        std::fs::copy(&out, Path::new(&keep).join(name)).unwrap();
    }
    let parts = parts(&out);
    let types = &parts["[Content_Types].xml"];
    let defined: HashSet<String> = values(&parts["xl/workbook.xml"], "definedName", "name")
        .into_iter()
        .collect();
    let mut shown: Vec<String> = Vec::new();
    for (frame, folder, element, caches, root) in [
        (
            "slicer",
            "slicers",
            "slicer",
            "slicerCaches",
            "slicerCacheDefinition",
        ),
        (
            "timeslicer",
            "timelines",
            "timeline",
            "timelineCaches",
            "timelineCacheDefinition",
        ),
    ] {
        let book_caches = related(&parts, "xl/workbook.xml", caches);
        let mut names = HashSet::new();
        for part in &book_caches {
            assert!(types.contains(part.as_str()), "{name}: no type for {part}");
            let xml = &parts[part];
            let of = values(xml, root, "name").remove(0);
            assert!(defined.contains(&of), "{name}: no name {of}");
            assert!(names.insert(of), "{name}: two caches of one name");
            // The PivotTables it names are on the sheets it says.
            for table in values(xml, "pivotTable", "name") {
                let mut pivots = parts
                    .iter()
                    .filter(|(p, _)| p.starts_with("xl/pivotTables/p"));
                assert!(
                    pivots.any(|(_, x)| values(x, "pivotTableDefinition", "name").contains(&table)),
                    "{name}: {part} names {table}"
                );
            }
        }
        let all = parts
            .keys()
            .filter(|p| p.starts_with(&format!("xl/{caches}/")));
        assert_eq!(all.count(), book_caches.len(), "{name}: caches left behind");
        for (part, _) in parts
            .iter()
            .filter(|(p, _)| p.starts_with("xl/worksheets/s"))
        {
            let drawings = related(&parts, part, "drawings").into_iter();
            let frames: BTreeSet<String> = drawings
                .filter(|d| d.ends_with(".xml"))
                .flat_map(|d| values(&parts[&d], frame, "name"))
                .collect();
            let lists = related(&parts, part, folder).into_iter();
            let mut listed = BTreeSet::new();
            for list in lists {
                for cache in values(&parts[&list], element, "cache") {
                    assert!(names.contains(&cache), "{name}: {list} names {cache}");
                }
                listed.extend(values(&parts[&list], element, "name"));
            }
            assert_eq!(frames, listed, "{name}: {part}");
            shown.extend(listed);
        }
    }
    let one: HashSet<String> = shown.iter().map(|n| n.to_lowercase()).collect();
    assert_eq!(one.len(), shown.len(), "{name}: names twice in {shown:?}");
    (dir, out)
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

fn refresh(book: &mut Book, which: Vec<usize>) {
    for index in which {
        book.refresh_pivot(index).unwrap();
    }
}

fn named(book: &Book, name: &str) -> (SheetId, DrawingId) {
    let mut sheets = book.sheet_ids().into_iter();
    sheets
        .find_map(|s| Some((s, book.drawings(s).find(|d| d.name == name)?.id)))
        .unwrap()
}

/// Copies a slicer or timeline to `to`, after deleting it with `cut`.
fn copy(book: &mut Book, name: &str, to: SheetId, cut: bool) -> Option<DrawingId> {
    let (sheet, id) = named(book, name);
    let drawing = book.drawing(sheet, id).unwrap().clone();
    let (made, again) = match &drawing.kind {
        DrawingKind::Slicer(slicer) => {
            let ties = book.slicer_ties(&slicer.cache).unwrap();
            if cut {
                let which = book.remove_slicer(sheet, id);
                refresh(book, which);
            }
            book.paste_slicer(to, drawing, &ties)?
        }
        DrawingKind::Timeline(timeline) => {
            let ties = book.timeline_ties(&timeline.cache).unwrap();
            if cut {
                let which = book.remove_timeline(sheet, id);
                refresh(book, which);
            }
            book.paste_timeline(to, drawing, &ties)?
        }
        _ => panic!("no slicer"),
    };
    refresh(book, again);
    Some(made)
}

fn delete(book: &mut Book, name: &str) {
    let (sheet, id) = named(book, name);
    let mut which = book.remove_slicer(sheet, id);
    which.extend(book.remove_timeline(sheet, id));
    refresh(book, which);
}

/// Every slicer and timeline: its name, its cache and the tables it filters.
fn told(book: &Book) -> Vec<String> {
    let tables = |which: Vec<usize>| {
        let names = which
            .into_iter()
            .map(|i| book.pivot_tables()[i].name.clone());
        names.collect::<Vec<_>>().join(",")
    };
    let slicers = book.slicers().map(|(sheet, _, s)| {
        let items = book.every_slicer_item(&s.cache, &[]);
        let on: Vec<&str> = items
            .iter()
            .filter(|i| i.selected)
            .map(|i| i.item.as_str())
            .collect();
        format!(
            "{} on {} of {} [{}] {}",
            s.name,
            book.sheet_name(sheet),
            s.cache,
            tables(book.slicer_pivots(&s.cache)),
            on.join(" ")
        )
    });
    let timelines = book.timelines().map(|(sheet, _, t)| {
        format!(
            "{} on {} of {} [{}] {}",
            t.name,
            book.sheet_name(sheet),
            t.cache,
            tables(book.timeline_pivots(&t.cache)),
            book.timeline_shown(&t.cache).unwrap().label
        )
    });
    slicers.chain(timelines).collect()
}

/// The file of PivotTables One and Two with every slicer and timeline on a
/// sheet of its own.
fn apart() -> (PathBuf, Book, SheetId) {
    let source = fixture("slicers-timelines.xlsx");
    let mut book = load(&source);
    let other = book.add_sheet(Some("Other"), None).unwrap();
    for name in ["Region", "Quarter", "When", "When too"] {
        copy(&mut book, name, other, false).unwrap();
        delete(&mut book, name);
    }
    (source, book, other)
}

#[test]
fn a_copied_slicer_is_one_more_of_its_cache() {
    let source = fixture("slicers-table.xlsx");
    let mut book = load(&source);
    let list = book.first_sheet();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    copy(&mut book, "Region", list, false).unwrap();
    copy(&mut book, "Region 1", other, false).unwrap();
    // The names and the cache Excel gives them.
    assert_eq!(
        told(&book),
        [
            "Region on List of Slicer_Region [] North",
            "Quarter on List of Slicer_Quarter [] Q2 Q4 Q3 (blank)",
            "Region 1 on List of Slicer_Region [] North",
            "Region 2 on Other of Slicer_Region [] North",
        ]
    );
    let (_dir, out) = saved(&book, Some(&source), "copies-table.xlsx");
    assert_eq!(told(&load(&out)), told(&book));
    // The last one cut and pasted is the same slicer again.
    for name in ["Region", "Region 1", "Quarter"] {
        delete(&mut book, name);
    }
    copy(&mut book, "Region 2", list, true).unwrap();
    assert_eq!(told(&book), ["Region 2 on List of Slicer_Region [] North"]);
    let (_dir, out) = saved(&book, Some(&out), "cut-table.xlsx");
    assert_eq!(told(&load(&out)), told(&book));
}

#[test]
fn a_cut_slicer_filters_its_pivot_tables_again() {
    let source = fixture("slicers-timelines.xlsx");
    let mut book = load(&source);
    let before = told(&book);
    let other = book.add_sheet(Some("Other"), None).unwrap();
    for name in ["Region", "Quarter"] {
        copy(&mut book, name, other, true).unwrap();
    }
    let moved: Vec<String> = before
        .iter()
        .take(2)
        .map(|s| s.replace(" on Pivot ", " on Other "))
        .collect();
    assert_eq!(told(&book)[..2], moved[..]);
    let (_dir, out) = saved(&book, Some(&source), "cut-pivot.xlsx");
    assert_eq!(told(&load(&out)), told(&book));
}

#[test]
fn a_slicer_pasted_when_its_table_is_gone_is_refused() {
    let mut book = load(&fixture("slicers-table.xlsx"));
    let sheet = book.first_sheet();
    let (_, id) = named(&book, "Region");
    let drawing = book.drawing(sheet, id).unwrap().clone();
    let ties = book.slicer_ties("Slicer_Region").unwrap();
    book.remove_table("Sales").unwrap();
    book.settle_slicers();
    assert!(book.paste_slicer(sheet, drawing, &ties).is_none());
    assert!(book.slicer_caches().is_empty());
}

#[test]
fn slicers_outlive_their_pivot_tables_sheet() {
    let (source, mut book, _) = apart();
    let before = told(&book);
    assert_eq!(before.len(), 4);
    let (_dir, out) = saved(&book, Some(&source), "apart.xlsx");
    assert_eq!(told(&load(&out)), before);

    let sheet = book.pivot_tables()[0].sheet;
    book.remove_sheet(sheet).unwrap();
    assert!(book.release_pivots().is_empty());
    book.settle_slicers();
    let (_dir, out) = saved(&book, Some(&source), "no-pivot-sheet.xlsx");
    let after = told(&load(&out));
    assert_eq!(after, told(&book));
    assert_eq!(after.len(), 4);
    for (was, now) in before.iter().zip(&after) {
        let end = |s: &str| s.split_once("] ").unwrap().1.to_owned();
        assert_eq!(end(was), end(now));
    }
}

#[test]
fn deleting_the_sheet_of_the_slicers_lets_their_tables_go() {
    let (source, mut book, other) = apart();
    book.remove_sheet(other).unwrap();
    let which = book.release_pivots();
    assert_eq!(which.len(), 2);
    refresh(&mut book, which);
    book.settle_slicers();
    assert!(book.slicer_caches().is_empty() && book.timeline_caches().is_empty());
    // As in Excel, the filters of fields in no area go; Region's, on the
    // rows of One, stays.
    let total = |book: &Book, at: &str| {
        let sheet = book.pivot_tables()[0].sheet;
        book.display(sheet, at.parse().unwrap()).unwrap_or_default()
    };
    for pivot in book.pivot_tables() {
        assert!(pivot.slicers.is_empty() && pivot.timelines.is_empty());
        let end = pivot.range.end;
        let shown = total(&book, &end.to_string());
        assert_eq!(shown, if pivot.name == "One" { "230" } else { "57" });
    }
    let (_dir, out) = saved(&book, Some(&source), "no-slicer-sheet.xlsx");
    assert!(told(&load(&out)).is_empty());
}

#[test]
fn renamed_and_moved_tables_and_sheets_keep_their_slicers() {
    let (source, mut book, other) = apart();
    let sheet = book.pivot_tables()[0].sheet;
    book.rename_sheet(sheet, "It's & <that>").unwrap();
    book.arrange_pivot(0, |p| p.name = "A & <b> \"c\"".to_owned());
    book.move_sheet(other, 0);
    let (_dir, out) = saved(&book, Some(&source), "renamed-pivots.xlsx");
    assert_eq!(told(&load(&out)), told(&book));

    let source = fixture("slicers-table.xlsx");
    let mut book = load(&source);
    let list = book.first_sheet();
    book.rename_sheet(list, "It's & <that>").unwrap();
    let mut tables = book.tables().to_vec();
    tables[0].name = "Sold".to_owned();
    tables[0].display_name = "Sold".to_owned();
    let region = tables[0].columns.iter_mut().find(|c| c.name == "Region");
    region.unwrap().name = "A & <b>".to_owned();
    // Quarter, the third column, goes with those after it.
    tables[0].columns.truncate(2);
    tables[0].range.end.col = 1;
    if let Some(filter) = &mut tables[0].filter {
        filter.range.end.col = 1;
        filter.columns.retain(|col, _| *col < 2);
    }
    book.set_tables(tables);
    book.set_input(list, CellRef::new(0, 0), "A & <b>").unwrap();
    assert!(book.settle_slicers());
    assert_eq!(told(&book).len(), 1);
    let (_dir, out) = saved(&book, Some(&source), "renamed-table.xlsx");
    let again = load(&out);
    assert_eq!(told(&again), told(&book));
    assert_eq!(again.slicer_caches()[0].field, "A & <b>");
}

/// Rows of text under `heads`, as a table.
fn table(heads: &[&str], rows: &[&[&str]]) -> (Book, SheetId, CellRange) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let all = std::iter::once(heads).chain(rows.iter().copied());
    for (row, cells) in (0..).zip(all) {
        for (col, text) in (0..).zip(cells) {
            let input = zcel_core::CellInput::Typed((*text).to_owned());
            book.apply_inputs(&[(sheet, CellRef::new(row, col), input)]);
        }
    }
    let range = CellRange::new(
        CellRef::new(0, 0),
        CellRef::new(rows.len() as u32, heads.len() as u32 - 1),
    );
    (book, sheet, range)
}

fn pivot(book: &mut Book, sheet: SheetId, name: &str, row: u32, range: CellRange) -> usize {
    let mut pivot = PivotTable::new(name, sheet, CellRef::new(row, 14));
    pivot.source = PivotSource {
        book: None,
        sheet: Some(book.sheet_name(sheet).to_owned()),
        range: Some(range),
        name: None,
    };
    pivot.fields = (range.start.col..=range.end.col)
        .map(|col| PivotField {
            name: book
                .display(sheet, CellRef::new(0, col))
                .unwrap_or_default(),
            ..PivotField::default()
        })
        .collect();
    pivot.rows = vec![0];
    let last = pivot.fields.len() - 1;
    pivot.data = vec![DataField {
        field: last,
        name: "Count".to_owned(),
        function: Aggregate::Count,
        ..DataField::default()
    }];
    let index = book.add_pivot_table(pivot);
    book.refresh_pivot(index).unwrap();
    index
}

#[test]
fn fields_of_any_name_have_caches_excel_opens() {
    let long = "y".repeat(255);
    let heads = [
        "A\nB",
        &long,
        "1st",
        "a&b<c>\"d'",
        " lead ",
        "a]b[c",
        "%",
        "x.y\\z?",
        "Unit price ($)",
        "$",
        "C1",
        "\u{65e5}\u{672c} \u{8a9e}",
    ];
    let cells = vec!["u"; heads.len()];
    let (mut book, sheet, range) = table(&heads, &[&cells, &cells]);
    let columns = heads.map(|name| TableColumn {
        name: name.to_owned(),
        ..TableColumn::default()
    });
    let mut list = Table::new(sheet, "List", range, columns.to_vec());
    list.filter = Some(AutoFilter::new(range));
    book.add_table(list).unwrap();
    for (n, head) in (0..).zip(heads) {
        book.add_table_slicer(sheet, anchor(n * 3, 40), "List", head)
            .unwrap();
    }
    let names: Vec<&str> = book.slicer_caches().iter().map(|c| &*c.name).collect();
    let cut = format!("Slicer_{}", "y".repeat(238));
    assert_eq!(
        names,
        [
            "Slicer_A_B",
            &*cut,
            "Slicer_1st",
            "Slicer_a_b_c__d",
            "Slicer__lead",
            "Slicer_a_b_c",
            "Slicer",
            "Slicer_x.y\\z?",
            "Slicer_Unit_price",
            "Slicer1",
            "Slicer_C1",
            "Slicer_\u{65e5}\u{672c}_\u{8a9e}",
        ]
    );
    let index = pivot(&mut book, sheet, "P", 0, range);
    for field in [0, 1, 3] {
        book.add_pivot_slicer(sheet, anchor(field as u32 * 3, 60), index, field)
            .unwrap();
    }
    refresh(&mut book, vec![index]);
    let (_dir, out) = saved(&book, None, "odd-names.xlsx");
    // A header's line break would be a space in the table's own part, which
    // Excel then does not open.
    assert!(parts(&out)["xl/tables/table1.xml"].contains(r#"name="A_x000A_B""#));
    assert_eq!(load(&out).tables()[0].columns[0].name, "A\nB");
    assert_eq!(told(&load(&out)), told(&book));
}

#[test]
fn tables_brought_together_by_a_third_s_slicers_share_one_cache() {
    let rows: [&[&str]; 3] = [&["a", "x", "1"], &["b", "y", "2"], &["c", "x", "3"]];
    let (mut book, sheet, range) = table(&["One", "Two", "N"], &rows);
    let all: Vec<usize> = (0..3)
        .map(|n| pivot(&mut book, sheet, &format!("P{n}"), n * 12, range))
        .collect();
    book.add_pivot_slicer(sheet, anchor(4, 0), 0, 0).unwrap();
    book.add_pivot_slicer(sheet, anchor(7, 0), 1, 1).unwrap();
    book.connect_slicer("Slicer_One", 2, true);
    book.connect_slicer("Slicer_Two", 2, true);
    refresh(&mut book, all);
    let (_dir, out) = saved(&book, None, "third-table.xlsx");
    assert_eq!(told(&load(&out)), told(&book));
    assert_eq!(
        told(&book),
        [
            "One on Sheet1 of Slicer_One [P0,P2] a b c",
            "Two on Sheet1 of Slicer_Two [P1,P2] x y",
        ]
    );
}

#[test]
fn timelines_of_the_first_and_the_last_dates_are_saved() {
    let book_of = |first: &str, last: &str| {
        let (mut book, sheet, range) = table(
            &["Who", "When", "N"],
            &[&["a", first, "1"], &["b", last, "2"]],
        );
        for row in 1..=2 {
            let at = CellRange::single(CellRef::new(row, 1));
            let date = zcel_core::NumberFormat::new("m/d/yyyy");
            book.set_format(sheet, at, date);
        }
        let index = pivot(&mut book, sheet, "P", 0, range);
        (book, sheet, index)
    };
    let (mut book, sheet, index) = book_of("0", "45000");
    assert_eq!(book.timeline_fields(index), [1]);
    book.add_timeline(sheet, anchor(4, 0), index, 1).unwrap();
    let cache = book.timeline_caches()[0].name.clone();
    let which = book.filter_by_timeline(&cache, Some((1., 366.)));
    refresh(&mut book, which);
    let (_dir, out) = saved(&book, None, "first-dates.xlsx");
    assert_eq!(told(&load(&out)), told(&book));
    let xml = &parts(&out)["xl/timelineCaches/timelineCache1.xml"];
    assert_eq!(values(xml, "bounds", "startDate"), ["1899-12-31T00:00:00"]);
    // Excel makes no timeline of a field with days after 9997.
    let (mut book, sheet, index) = book_of("45000", "2958465");
    assert!(book.timeline_fields(index).is_empty());
    assert!(book.add_timeline(sheet, anchor(4, 0), index, 1).is_none());
    // Nor does it open a file with one that ends after 9998. Data that gets
    // such a day later leaves the timeline until the next refresh.
    let (mut book, sheet, index) = book_of("45000", "45001");
    book.add_timeline(sheet, anchor(4, 0), index, 1).unwrap();
    book.set_input(sheet, CellRef::new(2, 1), "2958465")
        .unwrap();
    let (_dir, out) = saved(&book, None, "late-dates.xlsx");
    let xml = &parts(&out)["xl/timelineCaches/timelineCache1.xml"];
    assert_eq!(values(xml, "bounds", "endDate"), ["9998-12-31T00:00:00"]);
    book.refresh_pivot(index).unwrap();
    book.drop_timelines_without_dates(index);
    assert_eq!(book.timelines().count(), 0);
    let (_dir, out) = saved(&book, None, "last-dates.xlsx");
    assert!(!parts(&out).keys().any(|p| p.contains("timeline")));
}

#[test]
fn the_first_slicer_of_a_table_of_excels_numbers_its_cache_once() {
    // Excel's own definition has the extension the number is in already.
    let source = fixture("pivot-click-dates.xlsx");
    let mut book = load(&source);
    let sheet = book.pivot_tables()[0].sheet;
    book.add_pivot_slicer(sheet, anchor(12, 2), 0, 0).unwrap();
    let field = book.timeline_fields(0)[0];
    book.add_timeline(sheet, anchor(16, 2), 0, field).unwrap();
    let (_dir, out) = saved(&book, Some(&source), "first-of-excels.xlsx");
    let parts = parts(&out);
    let caches = parts
        .iter()
        .filter(|(p, _)| p.contains("pivotCacheDefinition"));
    let numbered: Vec<_> = caches
        .filter(|(_, xml)| xml.contains("pivotCacheId="))
        .map(|(_, xml)| xml.matches("725AE2AE-9491-48be-B2B4-4EB974FC3084").count())
        .collect();
    assert_eq!(numbered, [1]);
}
