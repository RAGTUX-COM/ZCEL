//! Checks against Excel itself. Files Excel made live in
//! `tests/fixtures/excel-oracle/`, written by
//! `tools/oracle/windows/make-excel-files.ps1`:
//!
//! - `groupby.xlsx`: GROUPBY and PIVOTBY formulas, one per sheet, computed
//!   by Excel; the `Formulas` sheet lists them.
//! - `pivot-*.xlsx`: the corpus pivot table rearranged and refreshed by
//!   Excel in each layout.
//! - `threads-src.xlsx`: threaded comments and notes written by Excel.
//! - `header-picture.xlsx`: a picture in the header beside a note, each in
//!   a VML drawing of its own.
//! - `bonds.xlsx`: the odd-period bond functions computed by Excel, from
//!   `tools/oracle/windows/make-bonds.ps1`.
//! - `phonetic.xlsx`: phonetic guides in the shared strings, saved by Excel.
//! - `table-src.xlsx` and `table-unlisted.xlsx`: a table read by structured
//!   references of every form, before and after Excel's Convert to Range;
//!   `converting_to_a_range_writes_what_excel_writes` in the app's
//!   `state/tables.rs` compares them with zcel's Convert to Range.
//!
//! All but the threads and tables are compared with zcel here, in every
//! test run. The last
//! test is ignored: it writes files for Excel to open into
//! `ZCEL_ORACLE_DIR/zcel`, which `open-check.ps1` and `dump-content.ps1`
//! then check (see tools/oracle/README.md):
//!
//! `ZCEL_ORACLE_DIR=dir cargo test -p zcel_io --test excel_oracle -- --ignored`

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{ChartType, SeriesPart};
use zcel_core::{
    Anchor, Book, CellRange, CellRef, DrawingKind, Follows, Marker, Note, PivotLayout,
    PivotSubtotals,
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle")
}

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let out = dir.join("zcel");
    std::fs::create_dir_all(&out).unwrap();
    out
}

/// zcel's values for every GROUPBY and PIVOTBY result against the values
/// Excel computed and saved.
#[test]
fn groupby_and_pivotby_match_excel() {
    let path = fixtures().join("groupby.xlsx");
    let loaded = zcel_io::load(&path).unwrap();
    let book = loaded.book;
    let list = book.sheet_by_name("Formulas").unwrap();
    let result = zcel_io::compare_with(&path, &book).unwrap();
    println!(
        "groupby.xlsx: {} cells compared, {} formulas, {} mismatches",
        result.compared,
        result.formulas,
        result.mismatches.len()
    );
    let mut by_sheet: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for m in &result.mismatches {
        by_sheet
            .entry(m.sheet.clone())
            .or_default()
            .push(m.to_string());
    }
    for (sheet, ms) in &by_sheet {
        let formula = (0..60)
            .find(|&r| book.display(list, CellRef::new(r, 0)).as_deref() == Some(sheet.as_str()))
            .and_then(|r| book.display(list, CellRef::new(r, 1)))
            .unwrap_or_default();
        println!("\n{sheet}: {formula}");
        for m in ms.iter().take(12) {
            println!("    {m}");
        }
        if ms.len() > 12 {
            println!("    ... {} more", ms.len() - 12);
        }
    }
    assert!(result.mismatches.is_empty());
}

/// zcel's ODDFPRICE, ODDFYIELD, ODDLPRICE and ODDLYIELD against 1,928
/// results Excel computed: a grid over every frequency and basis, and
/// random dates weighted to month ends.
#[test]
fn odd_period_bonds_match_excel() {
    let path = fixtures().join("bonds.xlsx");
    let result = zcel_io::compare_cached(&path).unwrap();
    println!(
        "bonds.xlsx: {} formulas, {} mismatches",
        result.formulas,
        result.mismatches.len()
    );
    for m in result.mismatches.iter().take(20) {
        println!("    {m}");
    }
    assert!(result.formulas >= 1900, "{} formulas", result.formulas);
    assert!(result.mismatches.is_empty());
}

fn shown(book: &Book, index: usize) -> Vec<Vec<String>> {
    let pivot = &book.pivot_tables()[index];
    (pivot.range.start.row..=pivot.range.end.row)
        .map(|row| {
            (pivot.range.start.col..=pivot.range.end.col)
                .map(|col| {
                    book.display(pivot.sheet, CellRef::new(row, col))
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

/// Every pivot table Excel arranged and refreshed, refreshed again by zcel:
/// the grids must agree.
#[test]
fn pivot_layouts_match_excel() {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pivot-")
        })
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 12);
    let mut failed = Vec::new();
    for path in paths {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut book = zcel_io::load(&path).unwrap().book;
        let excel = shown(&book, 0);
        let excel_range = book.pivot_tables()[0].range;
        let pivot = &book.pivot_tables()[0];
        let settings = format!(
            "layout {:?}, subtotals {:?}",
            pivot.layout(),
            pivot.subtotals()
        );
        if let Err(e) = book.refresh_pivot(0) {
            println!("{file}: zcel refused a refresh: {e:?} ({settings})");
            failed.push(file);
            continue;
        }
        let ours = shown(&book, 0);
        let range = book.pivot_tables()[0].range;
        if ours == excel && range == excel_range {
            println!("{file}: same ({} rows; {settings})", ours.len());
            continue;
        }
        failed.push(file.clone());
        println!("{file}: DIFFERENT ({settings}); Excel {excel_range}, zcel {range}");
        for r in 0..excel.len().max(ours.len()) {
            let e = excel.get(r).map(|v| v.join(" | ")).unwrap_or_default();
            let z = ours.get(r).map(|v| v.join(" | ")).unwrap_or_default();
            let mark = if e == z { " " } else { "*" };
            println!("  {mark} excel: {e}");
            if e != z {
                println!("     zcel:  {z}");
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

fn sales() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, text) in [
        ("A1", "Month"),
        ("B1", "North"),
        ("C1", "South"),
        ("A2", "Jan"),
        ("B2", "10"),
        ("C2", "30"),
        ("A3", "Feb"),
        ("B3", "40"),
        ("C3", "-5"),
        ("A4", "Mar"),
        ("B4", "25"),
        ("C4", "15"),
    ] {
        book.set_input(sheet, at(cell), text).unwrap();
    }
    book
}

fn anchor(row: u32) -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(4, 0, row, 0),
        to: Marker::new(11, 0, row + 15, 0),
        follows: Follows::MoveAndSize,
        size: None,
    }
}

/// Writes the files Excel is to open: charts, threads and pivot tables.
/// A note changed or deleted on a sheet with a header picture leaves the
/// picture's drawing, and the image it shows, in the file and bound in.
#[test]
fn header_pictures_outlive_the_notes_beside_them() {
    let source = fixtures().join("header-picture.xlsx");
    let dir = tempfile::tempdir().unwrap();
    for keep in [true, false] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.sheet_by_name("Report").unwrap();
        let note = keep.then(|| Note::new("New note", Some("Cy")));
        book.set_note(s, at("B2"), note);
        let out = dir.path().join("out.xlsx");
        zcel_io::save_as(&book, s, &out, Some(&source)).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        let sheet = read("xl/worksheets/sheet1.xml");
        let rels = read("xl/worksheets/_rels/sheet1.xml.rels");
        let hf_rels = read("xl/drawings/_rels/vmlDrawing2.vml.rels");
        assert!(hf_rels.contains("../media/image1.png"), "{hf_rels}");
        assert!(zip.by_name("xl/media/image1.png").is_ok());
        let id = sheet
            .split("<legacyDrawingHF r:id=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("no legacyDrawingHF in {sheet}"));
        assert!(
            rels.contains(&format!("Id=\"{id}\"")) && rels.contains("../drawings/vmlDrawing2.vml"),
            "{rels}"
        );
        assert_eq!(sheet.contains("<legacyDrawing "), keep, "{sheet}");
        let again = zcel_io::load(&out).unwrap().book;
        let s = again.sheet_by_name("Report").unwrap();
        assert_eq!(again.note_at(s, at("B2")).is_some(), keep);
    }
}

/// The phonetic guides Excel saved in `phonetic.xlsx` are in zcel's save,
/// with or without the file it came from, after a cell beside them
/// changed, and every guide names a font the stylesheet has. Excel opens
/// these saves cleanly and keeps the guides when it saves them again.
#[test]
fn phonetic_guides_survive_a_save() {
    fn part(path: &Path, name: &str) -> String {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
        text
    }
    let source = fixtures().join("phonetic.xlsx");
    let excel = part(&source, "xl/sharedStrings.xml");
    let guides: Vec<&str> = excel
        .split("<rPh ")
        .skip(1)
        .map(|g| &g[..g.find("</rPh>").unwrap()])
        .collect();
    assert_eq!(guides.len(), 5, "{excel}");
    let dir = tempfile::tempdir().unwrap();
    for from in [Some(source.as_path()), None] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.sheet_by_name("Names").unwrap();
        let before = book.rich_text(s, at("A2")).unwrap().phonetic.clone();
        book.set_input(s, at("A4"), "changed").unwrap();
        let out = dir.path().join("out.xlsx");
        zcel_io::save_as(&book, s, &out, from).unwrap();
        let strings = part(&out, "xl/sharedStrings.xml");
        for guide in &guides {
            assert!(strings.contains(guide), "{guide} in {strings}");
        }
        assert!(
            strings.contains(r#"type="Hiragana" alignment="center"/>"#),
            "{strings}"
        );
        let styles = part(&out, "xl/styles.xml");
        let fonts: usize = styles
            .split(r#"<fonts count=""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        let sheet = part(&out, "xl/worksheets/sheet1.xml");
        for xml in [&strings, &sheet] {
            for font in xml.split(r#"<phoneticPr fontId=""#).skip(1) {
                let id: usize = font.split('"').next().unwrap().parse().unwrap();
                assert!(id < fonts, "font {id} of {fonts}");
            }
        }
        let again = zcel_io::load(&out).unwrap().book;
        let s = again.sheet_by_name("Names").unwrap();
        // The same guides; their font is the writer's first.
        let guides_of = |p: &str| p.split("<phoneticPr").next().unwrap().to_owned();
        let after = &again.rich_text(s, at("A2")).unwrap().phonetic;
        assert_eq!(guides_of(after), guides_of(&before));
    }
}

#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = out_dir();

    // New charts, one kind per file, then every kind in one book.
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
    let mut all = sales();
    for (i, kind) in ChartType::ALL.into_iter().enumerate() {
        let mut book = sales();
        let sheet = book.first_sheet();
        let chart = book.chart_from_range(sheet, range, kind).unwrap();
        book.add_drawing(sheet, anchor(1), DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        zcel_io::save(
            &book,
            sheet,
            &out.join(format!("chart-new-{}.xlsx", kind.name())),
        )
        .unwrap();
        let sheet = all.first_sheet();
        let chart = all.chart_from_range(sheet, range, kind).unwrap();
        all.add_drawing(
            sheet,
            anchor(1 + 16 * i as u32),
            DrawingKind::Chart(Arc::new(chart)),
            None,
        )
        .unwrap();
    }
    zcel_io::save(&all, all.first_sheet(), &out.join("chart-new-all.xlsx")).unwrap();

    // Excel's charts edited: the second becomes each kind in turn, with a
    // title, no legend and new values, and a pie chart is added.
    let source = corpus("charts.xlsx");
    for kind in ChartType::ALL {
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.first_sheet();
        let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
        let DrawingKind::Chart(second) = &book.drawings(sheet).nth(1).unwrap().kind else {
            panic!("a chart")
        };
        let mut chart = (**second).clone();
        chart.set_type(kind);
        chart.set_title("Edited & retitled");
        chart.legend = None;
        chart
            .set_series_input(0, SeriesPart::Values, "=Charts!$B$2:$B$6")
            .unwrap();
        assert!(book.set_chart(sheet, ids[1], chart));
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(5, 1));
        let pie = book.chart_from_range(sheet, range, ChartType::Pie).unwrap();
        book.add_drawing(sheet, anchor(20), DrawingKind::Chart(Arc::new(pie)), None);
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("chart-edited-{}.xlsx", kind.name())),
            Some(&source),
        )
        .unwrap();
    }

    // Excel's threads and notes, edited in several ways.
    let source = fixtures().join("threads-src.xlsx");
    // After the fixture's own stamps (UTC), as a reply made now would be.
    const DATE: &str = "2026-11-14T10:00:00.00";
    let date = DATE;
    type Edit = fn(&mut Book);
    let edits: [(&str, Edit); 6] = [
        ("untouched", |_| {}),
        ("note-only", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            b.set_note(s, at("D4"), Some(Note::new("New note", Some("Cy"))));
        }),
        ("reply", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            assert!(b.reply_to_thread(s, at("B2"), "Cy", "Fixed it.", DATE));
        }),
        ("everything", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            assert!(b.edit_thread_comment(s, at("B2"), 0, "Is this right now?"));
            assert!(b.reply_to_thread(s, at("B2"), "Cy", "Fixed it.", DATE));
            assert!(b.set_thread_done(s, at("B2"), true));
            assert!(b.start_thread(s, at("E5"), "Cy", "New thread", DATE));
            b.set_note(s, at("D4"), Some(Note::new("New note", Some("Cy"))));
            b.set_note(s, at("C3"), None);
            b.set_note(s, at("F6"), Some(Note::new("Added note", Some("Cy"))));
        }),
        ("delete-threads", |b| {
            let s = b.sheet_by_name("Budget").unwrap();
            b.set_note(s, at("B2"), None);
            b.set_note(s, at("C3"), None);
        }),
        ("other-sheet", |b| {
            let s = b.sheet_by_name("Other").unwrap();
            assert!(b.start_thread(s, at("B2"), "Cy", "Thread on Other", DATE));
        }),
    ];
    for (name, edit) in edits {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("threads-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }
    let mut book = Book::new();
    let s = book.first_sheet();
    book.set_note(s, at("A1"), Some(Note::new("A note", Some("Ada"))));
    assert!(book.start_thread(s, at("B2"), "Ada", "First & <second>", date));
    assert!(book.reply_to_thread(s, at("B2"), "Bob", "Line one\nline two", date));
    zcel_io::save(&book, s, &out.join("threads-new.xlsx")).unwrap();

    // Excel's header picture, beside a note that changes and one that goes.
    let source = fixtures().join("header-picture.xlsx");
    let edits: [(&str, Edit); 2] = [
        ("note-changed", |b| {
            let s = b.sheet_by_name("Report").unwrap();
            b.set_note(s, at("B2"), Some(Note::new("New note", Some("Cy"))));
        }),
        ("note-deleted", |b| {
            let s = b.sheet_by_name("Report").unwrap();
            b.set_note(s, at("B2"), None);
        }),
    ];
    for (name, edit) in edits {
        let mut book = zcel_io::load(&source).unwrap().book;
        edit(&mut book);
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("header-picture-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }

    // The corpus pivot table rearranged by zcel.
    let source = corpus("pivot.xlsx");
    type Arrange = fn(&mut zcel_core::PivotTable);
    let layouts: [(&str, Arrange); 6] = [
        ("outline", |p| p.set_layout(PivotLayout::Outline)),
        ("outline-bottom", |p| {
            p.set_layout(PivotLayout::Outline);
            p.set_subtotals(PivotSubtotals::Bottom);
        }),
        ("tabular", |p| p.set_layout(PivotLayout::Tabular)),
        ("tabular-repeat-blank", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.set_repeat_labels(true);
            p.set_blank_rows(true);
        }),
        ("tabular-none", |p| {
            p.set_layout(PivotLayout::Tabular);
            p.set_subtotals(PivotSubtotals::Hidden);
        }),
        ("compact-blank", |p| p.set_blank_rows(true)),
    ];
    for (name, arrange) in layouts {
        let mut book = zcel_io::load(&source).unwrap().book;
        book.arrange_pivot(0, arrange);
        book.refresh_pivot(0).unwrap();
        let sheet = book.first_sheet();
        zcel_io::save_as(
            &book,
            sheet,
            &out.join(format!("pivot-{name}.xlsx")),
            Some(&source),
        )
        .unwrap();
    }

    // Excel's phonetic guides, saved beside a changed cell, with and
    // without the file they came from.
    let source = fixtures().join("phonetic.xlsx");
    for (name, from) in [("resaved", Some(source.as_path())), ("new", None)] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let s = book.sheet_by_name("Names").unwrap();
        book.set_input(s, at("A4"), "changed").unwrap();
        zcel_io::save_as(&book, s, &out.join(format!("phonetic-{name}.xlsx")), from).unwrap();
    }

    // Excel's table converted to a range by zcel.
    let source = fixtures().join("table-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let data = book.sheet_by_name("Data").unwrap();
    let plan = book.plan_unlist("Sales").unwrap();
    book.remove_table("Sales");
    book.apply(&plan.inputs);
    for (range, patch) in plan.formats {
        book.set_style(data, range, patch);
    }
    for (name, scope, definition) in plan.names {
        book.define_name(&name, scope, &definition).unwrap();
    }
    zcel_io::save_as(&book, data, &out.join("table-unlisted.xlsx"), Some(&source)).unwrap();
    println!("wrote {}", out.display());
}
