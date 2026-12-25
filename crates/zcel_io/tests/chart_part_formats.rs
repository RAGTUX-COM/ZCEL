//! A part of a chart formatted by hand (Shape Fill, Shape Outline, the
//! font commands) is written into that part of the chart's file as Excel
//! 365 writes it: `chart-part-formats.xlsx` has a pair of Excel's charts
//! for each, before (`AreaFillWas`) and after (`AreaFill`), set through
//! its object model
//! (`tools/oracle/windows/make-chart-part-formats.ps1`, which also reads
//! a file zcel wrote back in Excel).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::{Chart, Dash, FormatEdit, Ink, Part};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

const RED: Ink = Ink::rgb(0xFF_0000);
const GREEN: Ink = Ink::rgb(0x00_B050);
const BLUE: Ink = Ink::rgb(0x00_70C0);

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/chart-part-formats.xlsx")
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
/// sheet names, caches, extensions (where Excel keeps the fill and the
/// line a part had before it was given none), and what a title says,
/// which Excel writes out once its text is formatted.
fn look(xml: &str, sheet: &str) -> String {
    let mut out = xml.replace(&format!("{sheet}!"), "");
    for (open, close) in [
        ("<c:strCache>", "</c:strCache>"),
        ("<c:numCache>", "</c:numCache>"),
        ("<c:extLst>", "</c:extLst>"),
        ("<a:extLst>", "</a:extLst>"),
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

/// How `part` of `chart` is drawn. The rest of a chart's look is left
/// out: what a file says nothing of (the title of an axis that has none)
/// is read as light on a dark chart area and dark on a light one, which
/// formatting the area in zcel does not redo.
fn drawn(chart: &Chart, part: Part) -> String {
    let look = chart.look();
    let series = |index: u32| {
        let s = chart.series_of(index).unwrap();
        let entry = look
            .series
            .iter()
            .find(|l| l.index == index && l.point.is_none());
        (
            s.fill,
            s.line,
            s.no_line,
            s.line_width,
            s.point_fills.clone(),
            entry.cloned(),
        )
    };
    match part {
        Part::ChartArea => format!("{:?}", look.area),
        Part::PlotArea => format!("{:?}", look.plot),
        Part::Title => format!("{:?}", look.title),
        Part::Legend => format!("{:?}", (&look.legend_box, look.legend)),
        Part::Axis(n) => format!("{:?}", (look.axes[n].line, look.axes[n].text)),
        Part::Gridlines { axis, .. } => format!("{:?}", look.axes[axis].gridlines),
        Part::Series(index) | Part::Point { series: index, .. } => {
            let (fill, line, no_line, width, points, entry) = series(index);
            let body = entry.map(|e| (e.color, e.body));
            // A line's colour and width are the series' own; the outline
            // of bars is in their look.
            let plot = &chart.plots[chart.series_at(index).unwrap().0];
            let own = chart.is_lined(plot).then_some((line, no_line, width));
            format!("{:?}", (fill, own, points, body))
        }
        Part::DataLabels(index) => format!("{:?}", series(index).5.and_then(|e| e.labels)),
        _ => panic!("{part:?}"),
    }
}

type Case = (&'static str, Part, Vec<FormatEdit>);

/// The sheet with what Excel set, and the same set in zcel.
fn cases() -> Vec<Case> {
    use FormatEdit::{Bold, Color, Fill, Line, Size, Weight};
    let dashed = || FormatEdit::Dash(Dash::Dash);
    let grid = Part::Gridlines {
        axis: 1,
        minor: false,
    };
    let text = vec![Bold(true), Size(12.), Color(BLUE)];
    vec![
        ("AreaFill", Part::ChartArea, vec![Fill(Some(RED))]),
        ("AreaNoFill", Part::ChartArea, vec![Fill(None)]),
        ("AreaNoLine", Part::ChartArea, vec![Line(None)]),
        (
            "AreaLine",
            Part::ChartArea,
            vec![Line(Some(BLUE)), Weight(3.), dashed()],
        ),
        ("PlotFill", Part::PlotArea, vec![Fill(Some(GREEN))]),
        (
            "PlotLine",
            Part::PlotArea,
            vec![Line(Some(RED)), Weight(1.5)],
        ),
        (
            "TitleText",
            Part::Title,
            vec![Bold(true), Size(20.), Color(RED)],
        ),
        (
            "LegendBox",
            Part::Legend,
            vec![Fill(Some(GREEN)), Line(Some(RED)), Weight(2.25)],
        ),
        ("LegendText", Part::Legend, text.clone()),
        (
            "AxisLine",
            Part::Axis(0),
            vec![Line(Some(RED)), Weight(2.25)],
        ),
        (
            "AxisText",
            Part::Axis(1),
            vec![Bold(true), Size(12.), Color(RED)],
        ),
        ("Grid", grid, vec![Line(Some(RED)), Weight(1.5), dashed()]),
        ("GridRoundDot", grid, vec![FormatEdit::Dash(Dash::RoundDot)]),
        (
            "GridSquareDot",
            grid,
            vec![FormatEdit::Dash(Dash::SquareDot)],
        ),
        ("GridLongDash", grid, vec![FormatEdit::Dash(Dash::LongDash)]),
        ("SeriesFill", Part::Series(0), vec![Fill(Some(RED))]),
        ("SeriesNoFill", Part::Series(0), vec![Fill(None)]),
        (
            "SeriesLine",
            Part::Series(1),
            vec![Line(Some(BLUE)), Weight(2.25), dashed()],
        ),
        (
            "PointFill",
            Part::Point {
                series: 0,
                point: 1,
            },
            vec![Fill(Some(GREEN))],
        ),
        ("LabelsBox", Part::DataLabels(0), vec![Fill(Some(GREEN))]),
        ("LabelsText", Part::DataLabels(0), text),
        (
            "LineSeries",
            Part::Series(0),
            vec![Line(Some(RED)), Weight(4.5), dashed()],
        ),
    ]
}

/// The chart of sheet `name` with `edits` made to `part`, in `book`.
fn formatted(book: &mut Book, name: &str, part: Part, edits: &[FormatEdit]) -> Chart {
    let sheet = book.sheet_by_name(name).unwrap();
    let (id, mut chart) = chart(book, sheet);
    for edit in edits {
        assert!(chart.format_part(part, edit), "{part:?} takes {edit:?}");
    }
    assert!(book.set_chart(sheet, id, chart.clone()));
    chart
}

fn at(book: &Book, name: &str) -> usize {
    book.sheet_index(book.sheet_by_name(name).unwrap()).unwrap()
}

fn chart_of(book: &Book, name: &str) -> Chart {
    chart(book, book.sheet_by_name(name).unwrap()).1
}

#[test]
fn a_part_formatted_is_written_as_excel_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    // Kept for Excel to read back, where a folder is named for it.
    let kept = std::env::var_os("ZCEL_ORACLE_DIR").map(PathBuf::from);
    let path = kept
        .as_deref()
        .unwrap_or(dir.path())
        .join("chart-parts-formatted.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    for (to, part_of, edits) in cases() {
        let edited = formatted(&mut book, &format!("{to}Was"), part_of, &edits);
        // What is drawn at once is what Excel's chart reads as.
        let wanted = chart_of(&book, to);
        assert_eq!(
            drawn(&edited, part_of),
            drawn(&wanted, part_of),
            "{to}: drawn"
        );
    }
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    for (to, part_of, _) in cases() {
        let was = format!("{to}Was");
        // Excel gives a chart area with no line the window's colour too.
        if to != "AreaNoLine" {
            same_look(
                &look(&part(&path, at(&book, &was)), &was),
                &look(&part(&source(), at(&book, to)), to),
                to,
            );
        }
        // Excel's own chart keeps every byte.
        assert_eq!(
            part(&path, at(&book, to)),
            part(&source(), at(&book, to)),
            "{to}"
        );
        // Read again, it is drawn the same, and nothing waits to be
        // written.
        let saved = chart_of(&read, &was);
        let wanted = chart_of(&read, to);
        assert_eq!(
            drawn(&saved, part_of),
            drawn(&wanted, part_of),
            "{to}: read back"
        );
        assert!(saved.formats.is_empty(), "{to}");
    }
}

#[test]
fn only_the_part_formatted_changes_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&source()).unwrap().book;
    let sheet = book.sheet_by_name("LegendBoxWas").unwrap();
    let at = book.sheet_index(sheet).unwrap();
    formatted(
        &mut book,
        "LegendBoxWas",
        Part::Legend,
        &[FormatEdit::Fill(Some(RED))],
    );
    let path = dir.path().join("legend.xlsx");
    zcel_io::save_as(&book, sheet, &path, Some(&source())).unwrap();
    let (was, now) = (part(&source(), at), part(&path, at));
    let legend = |xml: &str| {
        let from = xml.find("<c:legend>").unwrap();
        let to = xml.find("</c:legend>").unwrap();
        (xml[..from].to_owned(), xml[to..].to_owned())
    };
    assert_eq!(legend(&was), legend(&now));
    let filled = concat!(
        r#"<c:overlay val="0"/><c:spPr><a:solidFill>"#,
        r#"<a:srgbClr val="FF0000"/></a:solidFill>"#
    );
    assert!(now.contains(filled));
}

#[test]
fn reset_to_match_style_writes_the_part_as_the_style_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    // A point's colour is the chart's own; a title's text stays written
    // out; Excel gave the chart area with no line another fill.
    let left = |to: &str| matches!(to, "PointFill" | "TitleText" | "AreaNoLine");
    for (to, part_of, _) in cases() {
        if left(to) {
            continue;
        }
        let sheet = book.sheet_by_name(to).unwrap();
        let (id, made) = chart(&book, sheet);
        let reset = zcel_io::chart_part_reset(&made, part_of, &book, sheet)
            .unwrap_or_else(|| panic!("{to}: a style to go back to"));
        let wanted = chart_of(&book, &format!("{to}Was"));
        assert_eq!(
            drawn(&reset, part_of),
            drawn(&wanted, part_of),
            "{to}: drawn"
        );
        assert!(book.set_chart(sheet, id, reset));
    }
    let path = dir.path().join("reset.xlsx");
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    for (to, _, _) in cases() {
        if left(to) {
            continue;
        }
        let was = format!("{to}Was");
        same_look(
            &look(&part(&path, at(&book, to)), to),
            &look(&part(&source(), at(&book, &was)), &was),
            to,
        );
    }
}

#[test]
fn a_new_chart_formatted_is_saved_with_its_formats() {
    let mut book = zcel_io::load(&source()).unwrap().book;
    let sheet = book.sheet_by_name("AreaFillWas").unwrap();
    let (id, chart_made) = chart(&book, sheet);
    // A chart with no part in a file: written whole, then formatted.
    let mut new = chart_made.clone();
    assert!(new.format_part(Part::PlotArea, &FormatEdit::Fill(Some(GREEN))));
    assert!(new.format_part(Part::Legend, &FormatEdit::Bold(true)));
    assert!(book.set_chart(sheet, id, new));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    zcel_io::save_as(&book, sheet, &path, None).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    let saved = chart_of(&read, "AreaFillWas");
    let look = saved.look();
    assert_eq!(look.plot.fill.color(0), Some(GREEN.rgb));
    assert!(look.legend.face.bold);
}
