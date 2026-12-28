//! Timelines of files Excel made (`tools/oracle/windows/make-slicers.ps1`):
//! read as Excel shows them, changed, taken out and made in zcel. With
//! `ZCEL_KEEP_SLICERS` set to a folder the files are left there, for that
//! script to read back in Excel (`-Read`).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{
    Aggregate, Anchor, Book, CellRange, CellRef, DataField, DrawingKind, Follows, Marker,
    PivotCompare, PivotField, PivotLabelTest, PivotSource, PivotTable, TimelineChoice,
    TimelineLevel,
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

fn day(year: i64, month: i64, day: i64) -> f64 {
    zcel_core::format::date_serial(year, month, day)
}

/// Every timeline: its name, cache, tables, what is chosen and how it is
/// shown.
fn timelines(book: &Book) -> Vec<String> {
    book.timelines()
        .map(|(_, _, t)| {
            let pivots = book.timeline_pivots(&t.cache).into_iter();
            let pivots: Vec<&str> = pivots
                .map(|i| book.pivot_tables()[i].name.as_str())
                .collect();
            let shown = book.timeline_shown(&t.cache).unwrap();
            let sign = |on: bool| if on { '+' } else { '-' };
            format!(
                "{} '{}' of {} [{}]: {}, {} {}{}{}{} {}",
                t.name,
                t.caption,
                t.cache,
                pivots.join(","),
                shown.label,
                t.level.name(),
                sign(t.show_header),
                sign(t.show_label),
                sign(t.show_level),
                sign(t.show_bar),
                t.style.as_deref().unwrap_or("default"),
            )
        })
        .collect()
}

/// What a PivotTable shows after a refresh, cell by cell.
fn shown(book: &mut Book, name: &str) -> String {
    let mut pivots = book.pivot_tables().iter();
    let index = pivots.position(|p| p.name == name).unwrap();
    book.refresh_pivot(index).unwrap();
    let pivot = &book.pivot_tables()[index];
    let (sheet, range) = (pivot.sheet, pivot.range);
    let mut cells = Vec::new();
    for row in range.start.row..=range.end.row {
        for col in range.start.col..=range.end.col {
            cells.push(
                book.display(sheet, CellRef::new(row, col))
                    .unwrap_or_default(),
            );
        }
    }
    cells.join("|")
}

fn choose(book: &mut Book, cache: &str, days: Option<(f64, f64)>) {
    for index in book.filter_by_timeline(cache, days) {
        book.refresh_pivot(index).unwrap();
    }
}

#[test]
fn timelines_are_read_as_excel_shows_them() {
    let mut one = load(&fixture("slicers-timeline.xlsx"));
    assert_eq!(
        timelines(&one),
        ["When 'When' of Dates [One]: Feb - Jun 2024, MONTHS ++++ default"]
    );
    assert!(one.names().is_empty(), "{:?}", one.names());
    // Columns made wider by the PivotTable leave it its size.
    let anchor = one.timelines().next().and_then(|(sheet, id, _)| {
        let drawing = one.drawing(sheet, id)?;
        Some(drawing.anchor)
    });
    assert!(
        matches!(
            anchor,
            Some(Anchor::TwoCell {
                follows: Follows::Move,
                size: Some((w, h)),
                ..
            }) if w > 3_000_000 && h > 1_000_000
        ),
        "{anchor:?}"
    );
    let state = one.timeline_shown("Dates").unwrap();
    assert_eq!(
        state.choice,
        TimelineChoice::Days(day(2024, 2, 1), day(2024, 6, 30))
    );
    assert_eq!(state.bounds, (day(2024, 1, 1), day(2026, 1, 1)));
    assert_eq!(
        shown(&mut one, "One"),
        "Row Labels|Sum of Amount|North|80|Grand Total|80"
    );

    let mut two = load(&fixture("slicers-timelines.xlsx"));
    let state = two.timeline_shown("Dates").unwrap();
    assert_eq!(state.choice, TimelineChoice::Other);
    let list = timelines(&two);
    assert!(
        list[0].starts_with("When 'When' of Dates [One,Two]: "),
        "{list:?}"
    );
    assert!(
        list[1].ends_with("QUARTERS +-+- TimeSlicerStyleDark2"),
        "{list:?}"
    );
    assert_eq!(
        shown(&mut two, "One"),
        "Row Labels|Sum of Amount|North|80|Grand Total|80"
    );
    assert_eq!(
        shown(&mut two, "Two"),
        "Row Labels|Sum of Units|Apples|4|Pears|7|Grand Total|11"
    );
}

#[test]
fn the_days_chosen_are_saved() {
    let source = fixture("slicers-timelines.xlsx");
    let mut book = load(&source);
    choose(
        &mut book,
        "Dates",
        Some((day(2024, 1, 1), day(2024, 1, 31))),
    );
    let (_dir, out) = save(&book, Some(&source), "days.xlsx");
    let mut again = load(&out);
    assert_eq!(timelines(&again), timelines(&book));
    assert_eq!(
        shown(&mut again, "Two"),
        "Row Labels|Sum of Units|Apples|4|Grand Total|4"
    );
    let now = parts(&out);
    let cache = &now["xl/timelineCaches/timelineCache1.xml"];
    assert!(
        cache.contains(r#"filterType="dateBetween"><selection startDate="2024-01-01T00:00:00" endDate="2024-01-31T00:00:00"/>"#)
            && !cache.contains("timelinePivotFilter")
            && cache.contains("xr10:uid="),
        "{cache}"
    );
    let look = &now["xl/timelines/timeline1.xml"];
    assert_eq!(look.matches(r#"selectionLevel="2""#).count(), 2, "{look}");
    let pivots = now.iter().filter(|(part, _)| {
        part.starts_with("xl/pivotTables/pivotTable") && part.ends_with(".xml")
    });
    for (_, xml) in pivots {
        assert!(xml.contains(r#"useWholeDay="1""#), "{xml}");
        assert!(xml.contains(r#" name="When">"#), "{xml}");
    }

    // One day, no filter, and dates that are no run of days.
    choose(
        &mut book,
        "Dates",
        Some((day(2024, 5, 28), day(2024, 5, 28))),
    );
    let (_dir, out) = save(&book, Some(&source), "day.xlsx");
    assert_eq!(timelines(&load(&out)), timelines(&book));
    choose(&mut book, "Dates", None);
    let (_dir, out) = save(&book, Some(&source), "all-days.xlsx");
    let again = load(&out);
    assert_eq!(timelines(&again), timelines(&book));
    assert_eq!(
        again.timeline_shown("Dates").unwrap().choice,
        TimelineChoice::All
    );
}

#[test]
fn a_timeline_s_look_and_name_are_saved() {
    let source = fixture("slicers-timeline.xlsx");
    let mut book = load(&source);
    let (sheet, id) = book.timelines().map(|(s, id, _)| (s, id)).next().unwrap();
    book.change_timeline(sheet, id, |t| {
        t.name = "Sold & more".to_owned();
        t.caption = "Sold <on>".to_owned();
        t.level = TimelineLevel::Days;
        t.show_header = false;
        t.scroll = Some(day(2024, 3, 5));
        t.style = Some("TimeSlicerStyleLight6".to_owned());
    });
    let (_dir, out) = save(&book, Some(&source), "look.xlsx");
    let again = load(&out);
    assert_eq!(timelines(&again), timelines(&book));
    let now = again.timelines().next().unwrap().2;
    assert_eq!(now.scroll, Some(day(2024, 3, 5)));
    assert!(parts(&out)["xl/timelines/timeline1.xml"].contains("xr10:uid="));
}

#[test]
fn a_timeline_connected_to_nothing_keeps_its_days() {
    let source = fixture("slicers-timeline.xlsx");
    let mut book = load(&source);
    book.connect_timeline("Dates", 0, false);
    book.connect_timeline("Dates", 1, false);
    let (_dir, out) = save(&book, Some(&source), "timeline-apart.xlsx");
    let again = load(&out);
    assert_eq!(timelines(&again), timelines(&book));
    assert!(timelines(&again)[0].contains("[]: Feb - Jun 2024"));
}

#[test]
fn a_deleted_timeline_leaves_nothing_in_the_file() {
    let source = fixture("slicers-timelines.xlsx");
    let mut book = load(&source);
    let all: Vec<_> = book.timelines().map(|(s, id, _)| (s, id)).collect();
    for index in book.remove_timeline(all[0].0, all[0].1) {
        book.refresh_pivot(index).unwrap();
    }
    let (_dir, out) = save(&book, Some(&source), "one-timeline.xlsx");
    assert_eq!(timelines(&load(&out)), timelines(&book));
    assert_eq!(timelines(&book).len(), 1);
    for index in book.remove_timeline(all[1].0, all[1].1) {
        book.refresh_pivot(index).unwrap();
    }
    let (_dir, out) = save(&book, Some(&source), "no-timeline.xlsx");
    for (part, xml) in parts(&out) {
        assert!(!part.contains("imeline"), "{part}");
        // The styles say which style new timelines have.
        if part != "xl/styles.xml" {
            assert!(!xml.contains("imeline"), "{part}: {xml}");
        }
    }
}

#[test]
fn a_copied_and_a_moved_timeline_are_saved() {
    let source = fixture("slicers-timeline.xlsx");
    let mut book = load(&source);
    let (sheet, id) = book.timelines().map(|(s, id, _)| (s, id)).next().unwrap();
    let data = book.sheet_by_name("Data").unwrap();
    let (drawing, ties) = (
        book.drawing(sheet, id).unwrap().clone(),
        book.timeline_ties("Dates").unwrap(),
    );
    book.paste_timeline(data, drawing.clone(), &ties).unwrap();
    let (_dir, out) = save(&book, Some(&source), "timeline-copied.xlsx");
    let mut again = load(&out);
    assert_eq!(timelines(&again), timelines(&book));
    assert_eq!(timelines(&again).len(), 2);
    assert_eq!(
        parts(&out)
            .keys()
            .filter(|p| p.contains("timelineCaches/t"))
            .count(),
        1
    );

    // Both gone from that file, and the first back on the other sheet.
    let all: Vec<_> = again.timelines().map(|(s, id, _)| (s, id)).collect();
    for (sheet, id) in all {
        for index in again.remove_timeline(sheet, id) {
            again.refresh_pivot(index).unwrap();
        }
    }
    let data = again.sheet_by_name("Data").unwrap();
    // Its PivotTable is on the sheet of the same place in this book.
    let (_, connected) = again.paste_timeline(data, drawing, &ties).unwrap();
    assert_eq!(connected.len(), 1);
    for index in connected {
        again.refresh_pivot(index).unwrap();
    }
    let (_dir, moved) = save(&again, Some(&out), "timeline-moved.xlsx");
    let mut last = load(&moved);
    assert_eq!(timelines(&last), timelines(&again));
    assert_eq!(
        last.timelines().next().unwrap().0,
        last.sheet_by_name("Data").unwrap()
    );
    assert_eq!(
        shown(&mut last, "One"),
        "Row Labels|Sum of Amount|North|80|Grand Total|80"
    );
}

/// A book made in zcel with two PivotTables of one source and a timeline
/// of the first.
fn made() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let rows = [
        ["Region", "Amount", "When"],
        ["North", "120", "2024-01-15"],
        ["North", "80", "2024-02-29"],
        ["South", "95", "2024-04-01"],
        ["East", "150", "2025-10-24"],
    ];
    for (row, cells) in (0..).zip(rows) {
        for (col, text) in (0..).zip(cells) {
            book.set_input(sheet, CellRef::new(row, col), text).unwrap();
        }
    }
    for (name, row) in [("First", 20), ("Second", 40)] {
        let mut pivot = PivotTable::new(name, sheet, CellRef::new(row, 0));
        pivot.source = PivotSource {
            book: None,
            sheet: Some(book.sheet_name(sheet).to_owned()),
            range: Some(CellRange::new(CellRef::new(0, 0), CellRef::new(4, 2))),
            name: None,
        };
        pivot.fields = rows[0]
            .iter()
            .map(|name| PivotField {
                name: (*name).to_owned(),
                ..PivotField::default()
            })
            .collect();
        pivot.rows = vec![0];
        pivot.data = vec![DataField {
            field: 1,
            name: "Sum of Amount".to_owned(),
            function: Aggregate::Sum,
            ..DataField::default()
        }];
        let index = book.add_pivot_table(pivot);
        book.refresh_pivot(index).unwrap();
    }
    let marker = |col, row| Marker {
        col,
        row,
        ..Marker::default()
    };
    let anchor = Anchor::TwoCell {
        from: marker(5, 0),
        to: marker(11, 7),
        follows: Follows::Move,
        size: Some(zcel_core::TIMELINE_SIZE),
    };
    assert_eq!(book.timeline_fields(0), [2]);
    book.add_timeline(sheet, anchor, 0, 2).unwrap();
    book
}

#[test]
fn a_timeline_made_in_zcel_is_saved() {
    let mut book = made();
    let cache = "NativeTimeline_When";
    book.connect_timeline(cache, 1, true);
    choose(&mut book, cache, Some((day(2024, 2, 1), day(2024, 4, 30))));
    let (_dir, out) = save(&book, None, "timeline-made.xlsx");
    let mut again = load(&out);
    assert_eq!(timelines(&again), timelines(&book));
    assert_eq!(
        timelines(&again),
        ["When 'When' of NativeTimeline_When [First,Second]: Feb - Apr 2024, MONTHS ++++ default"]
    );
    for name in ["First", "Second"] {
        assert_eq!(
            shown(&mut again, name),
            "Row Labels|Sum of Amount|North|80|South|95|Grand Total|175"
        );
    }
    let now = parts(&out);
    let caches = now.keys().filter(|p| p.contains("pivotCacheDef"));
    assert_eq!(caches.filter(|p| !p.contains("rels")).count(), 1);
    assert!(now["xl/workbook.xml"].contains(r#"name="NativeTimeline_When">#N/A<"#));

    // Saved over that file with a filter that is no run of days.
    let before = again.pivot_tables()[0].clone();
    again.arrange_pivot(0, |p| {
        p.fields[2].label_filter.as_mut().unwrap().test = PivotLabelTest::Date {
            compare: PivotCompare::Greater,
            value: day(2024, 3, 1),
            high: 0.,
        };
    });
    assert_eq!(again.follow_timelines(0, &before), [1]);
    for index in 0..2 {
        again.refresh_pivot(index).unwrap();
    }
    let (_dir, second) = save(&again, Some(&out), "timeline-after.xlsx");
    let mut last = load(&second);
    assert_eq!(timelines(&last), timelines(&again));
    assert_eq!(
        shown(&mut last, "Second"),
        "Row Labels|Sum of Amount|East|150|South|95|Grand Total|245"
    );
}

#[test]
fn a_timeline_zcel_cannot_read_is_named_on_opening_and_kept() {
    // One of a data model names no PivotTable zcel has.
    let source = fixture("slicers-timeline.xlsx");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.xlsx");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (part, xml) in parts(&source) {
        let xml = match part.contains("timelineCache1") {
            true => xml.replace(r#"name="One""#, r#"name="Elsewhere""#),
            false => xml,
        };
        zip.start_file(part, options).unwrap();
        std::io::Write::write_all(&mut zip, xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap();

    let loaded = zcel_io::load(&path).unwrap();
    assert!(timelines(&loaded.book).is_empty());
    let summary = format!("{:?}", loaded.report);
    assert!(summary.contains("Objects"), "{summary}");
    let clean = zcel_io::load(&source).unwrap();
    assert!(!format!("{:?}", clean.report).contains("Objects"));
    let pivot = clean.book.sheet_by_name("Pivot").unwrap();
    let mut kinds = clean.book.drawings(pivot).map(|d| &d.kind);
    assert!(kinds.any(|k| matches!(k, DrawingKind::Timeline(_))));

    let (_dir, out) = save(&loaded.book, Some(&path), "model-kept.xlsx");
    let (was, now) = (parts(&path), parts(&out));
    for part in [
        "xl/timelineCaches/timelineCache1.xml",
        "xl/timelines/timeline1.xml",
        "xl/drawings/drawing1.xml",
    ] {
        assert_eq!(now.get(part), was.get(part), "{part}");
    }
}
