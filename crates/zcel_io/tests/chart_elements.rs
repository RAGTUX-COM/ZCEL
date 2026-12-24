//! Chart elements shown and hidden, and rows and columns switched, written
//! as Excel 365 writes them: `chart-elements.xlsx` has Excel's charts
//! before and after each (`tools/oracle/windows/make-chart-elements.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{AxisPart, Chart, ChartElement, DataTable, LegendPos, PlotLine};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-elements.xlsx")
}

/// The chart part of the `n`th sheet, from 0: Excel numbers them in order.
fn part(path: &Path, n: usize) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(&format!("xl/charts/chart{}.xml", n + 1))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn chart(book: &Book, sheet: SheetId) -> (DrawingId, Chart) {
    let drawing = book.drawings(sheet).next().unwrap();
    let DrawingKind::Chart(chart) = &drawing.kind else {
        panic!("a chart")
    };
    (drawing.id, (**chart).clone())
}

/// `xml` without what tells one chart from another of the same look: ids,
/// sheet names, caches, extensions, and what a title says, which Excel
/// leaves out of one that says "Axis Title".
fn look(xml: &str, sheet: &str) -> String {
    let mut out = xml.replace(&format!("{sheet}!"), "");
    for (open, close) in [
        ("<c:strCache>", "</c:strCache>"),
        ("<c:numCache>", "</c:numCache>"),
        ("<c:extLst>", "</c:extLst>"),
        ("<c:tx><c:rich>", "</c:rich></c:tx>"),
        ("<c:axId val=\"", "\""),
        ("<c:crossAx val=\"", "\""),
    ] {
        let mut from = 0;
        while let Some(at) = out[from..].find(open).map(|i| i + from) {
            let end = out[at + open.len()..].find(close).unwrap() + at + open.len() + close.len();
            out.replace_range(at..end, "");
            from = at;
        }
    }
    out
}

fn same_look(mine: &str, theirs: &str, what: &str) {
    if mine != theirs {
        let at = mine
            .bytes()
            .zip(theirs.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(mine.len().min(theirs.len()));
        let part = |s: &str| s[at.saturating_sub(200)..(at + 300).min(s.len())].to_owned();
        panic!("{what}\nzcel:  {}\nExcel: {}", part(mine), part(theirs));
    }
}

#[test]
fn elements_picked_are_written_as_excel_writes_them() {
    let (category, value) = (AxisPart::Category, AxisPart::Value);
    let cases: [(&str, &str, &[ChartElement]); 11] = [
        (
            "Column",
            "NoAxes",
            &[ChartElement::Axis(category), ChartElement::Axis(value)],
        ),
        (
            "Column",
            "AxisTitles",
            &[
                ChartElement::AxisTitle(category),
                ChartElement::AxisTitle(value),
            ],
        ),
        (
            "Column",
            "CategoryGrid",
            &[ChartElement::Gridlines(category)],
        ),
        ("Column", "NoGrid", &[ChartElement::Gridlines(value)]),
        (
            "Column",
            "Table",
            &[ChartElement::DataTable(Some(DataTable { keys: false }))],
        ),
        (
            "Column",
            "TableKeys",
            &[ChartElement::DataTable(Some(DataTable { keys: true }))],
        ),
        ("Column", "NoLegend", &[ChartElement::Legend(None)]),
        ("Line", "DropLines", &[ChartElement::Lines(PlotLine::Drop)]),
        (
            "Line",
            "HighLowLines",
            &[ChartElement::Lines(PlotLine::HighLow)],
        ),
        ("Line", "UpDownBars", &[ChartElement::UpDownBars(true)]),
        (
            "Area",
            "AreaDropLines",
            &[ChartElement::Lines(PlotLine::Drop)],
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (from, to, elements) in cases {
        let mut book = zcel_io::load(&source()).unwrap().book;
        let place = |name: &str| {
            let sheet = book.sheet_by_name(name).unwrap();
            (sheet, book.sheet_index(sheet).unwrap())
        };
        let ((sheet, at), (theirs, theirs_at)) = (place(from), place(to));
        let (id, plain) = chart(&book, sheet);
        let mut edited = plain.clone();
        for element in elements {
            assert!(edited.pick_element(*element), "{to}");
        }
        // Excel's chart reads as having what was picked.
        let (_, wanted) = chart(&book, theirs);
        assert_eq!(edited.data_table, wanted.data_table, "{to}");
        for (mine, excels) in edited.plots.iter().zip(&wanted.plots) {
            assert_eq!(mine.lines.drop, excels.lines.drop, "{to}");
            assert_eq!(mine.lines.high_low, excels.lines.high_low, "{to}");
            assert_eq!(
                mine.lines.up_down.as_ref().map(|b| b.gap),
                excels.lines.up_down.as_ref().map(|b| b.gap),
                "{to}"
            );
        }
        assert!(book.set_chart(sheet, id, edited.clone()));
        let path = dir.path().join(format!("{to}.xlsx"));
        zcel_io::save_as(&book, sheet, &path, Some(&source())).unwrap();
        same_look(
            &look(&part(&path, at), from),
            &look(&part(&source(), theirs_at), to),
            to,
        );
        // Taken back in the file saved, the part is Excel's again.
        let mut book = zcel_io::load(&path).unwrap().book;
        let sheet = book.sheet_by_name(from).unwrap();
        let (id, saved) = chart(&book, sheet);
        assert!(saved.same_plots(&edited), "{to}");
        assert!(book.set_chart(sheet, id, plain));
        let back = dir.path().join(format!("{to}-back.xlsx"));
        zcel_io::save_as(&book, sheet, &back, Some(&path)).unwrap();
        same_look(
            &look(&part(&back, at), from),
            &look(&part(&source(), at), from),
            &format!("{to} taken back"),
        );
    }
}

#[test]
fn rows_and_columns_switched_are_written_as_excel_writes_them() {
    let mut book = zcel_io::load(&source()).unwrap().book;
    let sheet = book.sheet_by_name("Column").unwrap();
    let theirs = book.sheet_by_name("Switched").unwrap();
    let (at, theirs) = (
        book.sheet_index(sheet).unwrap(),
        book.sheet_index(theirs).unwrap(),
    );
    let (id, plain) = chart(&book, sheet);
    let turned = book.chart_switched(sheet, &plain).unwrap();
    assert_eq!(turned.all_series().count(), 4);
    let turned = zcel_io::chart_in_its_style(&turned, &book, sheet);
    assert!(book.set_chart(sheet, id, turned));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("switched.xlsx");
    zcel_io::save_as(&book, sheet, &path, Some(&source())).unwrap();
    let mine = part(&path, at);
    same_look(
        &look(&mine, "Column"),
        &look(&part(&source(), theirs), "Switched"),
        "switched",
    );
    // The names and values cached are the new series'.
    assert!(mine.contains("<c:v>Apr</c:v>") && mine.contains("<c:v>West</c:v>"));
    let read = zcel_io::load(&path).unwrap().book;
    let sheet = read.sheet_by_name("Column").unwrap();
    let again = read.chart_switched(sheet, &chart(&read, sheet).1).unwrap();
    let formulas = |c: &Chart| -> Vec<Option<String>> {
        c.all_series()
            .flat_map(|s| [&s.name, &s.categories, &s.values])
            .map(|s| s.as_ref().and_then(|s| s.formula.clone()))
            .collect()
    };
    assert_eq!(formulas(&again), formulas(&plain));
}

/// A chart zcel made is written with what was picked for it before it was
/// first saved, each in the look its style or Excel's default gives it.
#[test]
fn a_new_charts_elements_are_written_with_a_look() {
    let mut book = zcel_io::load(&source()).unwrap().book;
    let sheet = book.sheet_by_name("Line").unwrap();
    let (id, _) = chart(&book, sheet);
    let range = "A1".parse().unwrap();
    let range = zcel_core::CellRange::new(range, "D5".parse().unwrap());
    let mut made = book
        .chart_from_range(sheet, range, zcel_core::chart::ChartType::Line)
        .unwrap();
    for element in [
        ChartElement::Lines(PlotLine::Drop),
        ChartElement::UpDownBars(true),
        ChartElement::DataTable(Some(DataTable { keys: true })),
        ChartElement::Gridlines(AxisPart::Category),
        ChartElement::Legend(Some(LegendPos::Right)),
        ChartElement::Title(true),
    ] {
        assert!(made.pick_element(element), "{element:?}");
    }
    book.remove_drawing(sheet, id);
    book.add_drawing(
        sheet,
        zcel_core::Anchor::Absolute {
            pos: (0, 0),
            size: (4_572_000, 2_743_200),
        },
        DrawingKind::Chart(Arc::new(made.clone())),
        None,
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    let sheet = read.sheet_by_name("Line").unwrap();
    let at = read.sheet_index(sheet).unwrap();
    let (_, back) = chart(&read, sheet);
    assert_eq!(back.data_table, made.data_table);
    assert_eq!(back.title_input(), "Chart Title");
    assert_eq!(back.legend, Some(LegendPos::Right));
    assert!(back.category_axis.gridlines);
    assert!(back.plots[0].lines.drop && back.plots[0].lines.up_down.is_some());
    let xml = part(&path, at);
    for bare in [
        "<c:rich><a:bodyPr/>",
        "<c:dropLines/>",
        "<c:upBars/>",
        "<c:majorGridlines/>",
        r#"<c:showKeys val="1"/></c:dTable>"#,
        r#"<c:overlay val="0"/></c:legend>"#,
        r#"<c:overlay val="0"/></c:title>"#,
    ] {
        assert!(!xml.contains(bare), "{bare}");
    }
}
