//! Chart elements shown and hidden, and rows and columns switched, written
//! as Excel 365 writes them: `chart-elements.xlsx` has Excel's charts
//! before and after each (`tools/oracle/windows/make-chart-elements.ps1`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{
    AxisPart, Chart, ChartElement, DataTable, ErrorChoice, LabelChoice, LabelPos, LegendPos,
    PlotLine, TitlePlace, TrendChoice,
};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn source() -> PathBuf {
    fixture("chart-elements.xlsx")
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
    // A name that reads as a cell is in quotes.
    let mut out = xml
        .replace(&format!("'{sheet}'!"), "")
        .replace(&format!("{sheet}!"), "");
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
    let (far_category, far_value) = (AxisPart::SecondaryCategory, AxisPart::SecondaryValue);
    let labels = |pos| ChartElement::DataLabels(Some(LabelChoice::At(pos)));
    let shown = ChartElement::DataLabels(Some(LabelChoice::Shown));
    let errors = |choice| ChartElement::ErrorBars(Some(choice));
    let trend = |choice| ChartElement::Trendline(Some(choice));
    let cases: [(&str, &str, &[ChartElement]); 32] = [
        (
            "Column",
            "Overlay",
            &[ChartElement::Title(Some(TitlePlace::Overlay))],
        ),
        (
            "Column",
            "Minor",
            &[
                ChartElement::MinorGridlines(value),
                ChartElement::MinorGridlines(category),
            ],
        ),
        ("Column", "Labels", &[shown]),
        ("Column", "LabelsInEnd", &[labels(LabelPos::InsideEnd)]),
        ("Line", "LineLabels", &[labels(LabelPos::Above)]),
        ("Area", "AreaLabels", &[shown]),
        ("Pie", "PieLabels", &[labels(LabelPos::OutsideEnd)]),
        ("Stacked", "StackedLabels", &[labels(LabelPos::Center)]),
        ("Column", "StdError", &[errors(ErrorChoice::StandardError)]),
        ("Line", "LinePercent", &[errors(ErrorChoice::Percentage)]),
        (
            "Scatter",
            "ScatterStdDev",
            &[errors(ErrorChoice::StandardDeviation)],
        ),
        ("Single", "Linear", &[trend(TrendChoice::Linear)]),
        ("Single", "Exponential", &[trend(TrendChoice::Exponential)]),
        ("Single", "Forecast", &[trend(TrendChoice::LinearForecast)]),
        ("Single", "Average", &[trend(TrendChoice::MovingAverage)]),
        ("Scatter", "ScatterLinear", &[trend(TrendChoice::Linear)]),
        ("Combo", "SecondaryNone", &[ChartElement::Axis(far_value)]),
        (
            "Combo",
            "SecondaryCategory",
            &[ChartElement::Axis(far_category)],
        ),
        (
            "Combo",
            "SecondaryTitles",
            &[
                ChartElement::Axis(far_category),
                ChartElement::AxisTitle(far_category),
                ChartElement::AxisTitle(far_value),
            ],
        ),
        (
            "Combo",
            "SecondaryGrid",
            &[
                ChartElement::Gridlines(far_value),
                ChartElement::MinorGridlines(far_value),
            ],
        ),
        (
            "Stacked",
            "Stacked",
            &[
                ChartElement::Lines(PlotLine::Series),
                ChartElement::Lines(PlotLine::None),
            ],
        ),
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

/// Quick Layout's layouts, against Excel's of the same charts.
#[test]
fn layouts_are_written_as_excel_writes_them() {
    // Another file of charts laid out, for a run beside Excel.
    let source = std::env::var_os("ZCEL_LAYOUTS")
        .map_or_else(|| fixture("chart-layouts.xlsx"), PathBuf::from);
    let dir = tempfile::tempdir().unwrap();
    let plain = zcel_io::load(&source).unwrap().book;
    let mut wrong = Vec::new();
    let names: Vec<(SheetId, String)> = plain
        .sheet_ids()
        .into_iter()
        .map(|s| (s, plain.sheet_name(s).to_owned()))
        .collect();
    for (theirs, name) in &names {
        let kind = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let Ok(n) = name[kind.len()..].parse::<usize>() else {
            continue;
        };
        // Excel's sixth of columns labels each series' last point with its
        // name, and its eighth of lines hides the category axis' line.
        let left = (kind.starts_with("Column") && n == 6) || (kind.starts_with("Line") && n == 8);
        if n == 0 || left {
            continue;
        }
        let base = names
            .iter()
            .find(|(_, name)| name == kind || *name == format!("{kind}0"))
            .unwrap();
        let mut book = zcel_io::load(&source).unwrap().book;
        let (id, mut edited) = chart(&book, base.0);
        assert!(edited.apply_layout(n), "{name}");
        assert!(book.set_chart(base.0, id, edited));
        let path = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, base.0, &path, Some(&source)).unwrap();
        let at = |s: SheetId| plain.sheet_index(s).unwrap();
        let mine = look(&part(&path, at(base.0)), &base.1);
        let excels = look(&part(&source, at(*theirs)), name);
        if mine != excels {
            let at = (0..mine.len().min(excels.len()))
                .find(|i| mine.as_bytes()[*i] != excels.as_bytes()[*i])
                .unwrap_or(0);
            let part = |s: &str| s[at.saturating_sub(120)..(at + 160).min(s.len())].to_owned();
            wrong.push(format!(
                "{name}\nzcel:  {}\nExcel: {}",
                part(&mine),
                part(&excels)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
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
        ChartElement::Title(Some(TitlePlace::Overlay)),
        ChartElement::MinorGridlines(AxisPart::Value),
        ChartElement::DataLabels(Some(LabelChoice::At(LabelPos::Above))),
        ChartElement::ErrorBars(Some(ErrorChoice::Percentage)),
    ] {
        assert!(made.pick_element(element), "{element:?}");
    }
    assert!(made.add_trendline(1, TrendChoice::MovingAverage));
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
    assert!(back.title_overlay && back.value_axis.minor_gridlines);
    let above = ChartElement::DataLabels(Some(LabelChoice::At(LabelPos::Above)));
    assert!(back.shows_element(above));
    assert!(back.shows_element(ChartElement::ErrorBars(Some(ErrorChoice::Percentage))));
    let trends: Vec<usize> = back.all_series().map(|s| s.trendlines().len()).collect();
    assert_eq!(trends, [0, 1, 0]);
    let xml = part(&path, at);
    for bare in [
        "<c:rich><a:bodyPr/>",
        "<c:dropLines/>",
        "<c:upBars/>",
        "<c:majorGridlines/>",
        r#"<c:showKeys val="1"/></c:dTable>"#,
        r#"<c:overlay val="0"/></c:legend>"#,
        r#"<c:overlay val="1"/></c:title>"#,
        "<c:minorGridlines/>",
    ] {
        assert!(!xml.contains(bare), "{bare}");
    }
}
