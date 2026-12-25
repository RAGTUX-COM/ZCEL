//! What the options pages of the Format pane set on the parts of a chart:
//! the units, tick marks and display units of an axis, a legend over the
//! plot, the gap, overlap and axis of a series, what data labels say.
//! `chart-part-options.xlsx` has a pair of Excel's charts for each, before
//! (`MinorUnitWas`) and after (`MinorUnit`), set through its object model
//! (`tools/oracle/windows/make-chart-part-options.ps1`, which also reads
//! a file zcel wrote back in Excel).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::{
    Chart, Dash, ErrorAmount, ErrorBars, FormatEdit, LabelPos, LabelSide, Part, PlotKind, TickMark,
    TrendKind, Trendline, layout,
};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/chart-part-options.xlsx")
}

fn part_xml(path: &Path, n: usize) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(&format!("xl/charts/chart{}.xml", n + 1))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn chart(book: &Book, name: &str) -> (SheetId, DrawingId, Chart) {
    let sheet = book.sheet_by_name(name).unwrap();
    let drawing = book.drawings(sheet).next().unwrap();
    let DrawingKind::Chart(chart) = &drawing.kind else {
        panic!("a chart")
    };
    (sheet, drawing.id, (**chart).clone())
}

/// `xml` without what tells one chart from another of the same look: ids,
/// sheet names, caches, the text Excel writes out in a title or a label
/// once it is formatted, and what it says of a font beside its name.
fn look(xml: &str, sheet: &str) -> String {
    let mut out = xml.replace(&format!("{sheet}!"), "");
    for (open, close) in [
        ("<c:strCache>", "</c:strCache>"),
        ("<c:numCache>", "</c:numCache>"),
        ("<c:extLst>", "</c:extLst>"),
        ("<c:tx><c:rich>", "</c:rich></c:tx>"),
        ("<c:axId val=\"", "\""),
        ("<c:crossAx val=\"", "\""),
        (" panose=\"", "\""),
        (" pitchFamily=\"", "\""),
        (" charset=\"", "\""),
        (" rtl=\"", "\""),
        // One font for every script, where Excel's object model sets the
        // Latin one alone.
        ("<a:ea typeface=\"", "\"/>"),
        ("<a:cs typeface=\"", "\"/>"),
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

type Case = (&'static str, fn(&mut Chart));

/// The sheet with what Excel set, and the same set in zcel.
fn cases() -> Vec<Case> {
    vec![
        ("MinorUnit", |c| {
            c.value_axis.minor_gridlines = true;
            c.value_axis.minor_unit = Some(2500.);
        }),
        ("MinorTicks", |c| {
            c.value_axis.ticks = Some(TickMark::Outside);
            c.value_axis.minor_ticks = Some(TickMark::Inside);
        }),
        ("NameTicks", |c| {
            c.category_axis.ticks = Some(TickMark::Cross);
            c.category_axis.minor_ticks = Some(TickMark::Outside);
        }),
        ("Thousands", |c| {
            c.value_axis.units = Some(1000.);
            c.value_axis.units_label = true;
        }),
        ("NoUnitsLabel", |c| c.value_axis.units_label = false),
        ("NoUnits", |c| {
            c.value_axis.units = None;
            c.value_axis.units_label = false;
        }),
        ("OwnUnits", |c| {
            c.value_axis.units = Some(500.);
            c.value_axis.units_label = true;
        }),
        ("LegendOver", |c| c.legend_overlay = true),
        ("GapOverlap", |c| {
            if let PlotKind::Bar { gap, overlap, .. } = &mut c.plots[0].kind {
                (*gap, *overlap) = (1., 0.2);
            }
        }),
        ("Secondary", |c| {
            let mut forms = c.series_forms();
            forms[1].secondary = true;
            c.set_series_forms(&forms);
        }),
        ("LabelParts", |c| {
            let series = &mut c.plots[0].series[0];
            let mut labels = series.labels().cloned().unwrap();
            (labels.series, labels.category) = (true, true);
            labels.separator = Some("; ".into());
            labels.position = Some(LabelPos::InsideEnd);
            series.set_labels(Some(labels));
        }),
        ("AxisFormat", |c| {
            c.value_axis.format = Some("#,##0.0".into())
        }),
        ("Bounds", |c| {
            c.value_axis.min = Some(5000.);
            c.value_axis.max = Some(45000.);
            c.value_axis.major_unit = Some(8000.);
        }),
        ("Reversed", |c| {
            c.category_axis.reversed = true;
            c.category_axis.labels = LabelSide::High;
        }),
    ]
}

/// The chart as it is laid out.
fn drawn(book: &Book, sheet: SheetId, chart: &Chart) -> String {
    let data = book.chart_data(sheet, chart);
    let measure =
        |text: &str, size: f32, _: zcel_core::chart::Face| text.chars().count() as f32 * size * 0.5;
    format!("{:#?}", layout(chart, &data, (480., 288.), &measure))
}

fn first_difference(a: &str, b: &str) -> String {
    let at = a.lines().zip(b.lines()).position(|(a, b)| a != b);
    let at = at.unwrap_or(0);
    let around = |s: &str| {
        let lines = s.lines().skip(at.saturating_sub(6)).take(14);
        lines.collect::<Vec<_>>().join("\n")
    };
    format!("zcel\n{}\nExcel\n{}", around(a), around(b))
}

#[test]
fn each_option_is_drawn_and_written_as_excel_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    // Kept for Excel to read back, where a folder is named for it.
    let kept = std::env::var_os("ZCEL_ORACLE_DIR").map(PathBuf::from);
    let path = kept
        .as_deref()
        .unwrap_or(dir.path())
        .join("chart-parts-options.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    let mut wrong = Vec::new();
    for (to, set) in cases() {
        let (sheet, id, mut edited) = chart(&book, &format!("{to}Was"));
        set(&mut edited);
        assert!(book.set_chart(sheet, id, edited), "{to}");
        // What is drawn at once is what Excel's chart reads as.
        let (of, _, wanted) = chart(&book, to);
        let mine = drawn(&book, sheet, &chart(&book, &format!("{to}Was")).2);
        let theirs = drawn(&book, of, &wanted);
        if mine != theirs {
            wrong.push(format!("{to}\n{}", first_difference(&mine, &theirs)));
        }
    }
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    let at = |name: &str| book.sheet_index(book.sheet_by_name(name).unwrap()).unwrap();
    for (to, _) in cases() {
        let was = format!("{to}Was");
        let mine = look(&part_xml(&path, at(&was)), &was);
        let theirs = look(&part_xml(&source(), at(to)), to);
        // With a second pair of axes the plot area is written anew, in an
        // order of zcel's own; its series keep their look.
        if to == "Secondary" {
            assert!(mine.contains(r#"<a:schemeClr val="accent2"/>"#), "{mine}");
        } else if mine != theirs {
            let same = |(a, b): (u8, u8)| a != b;
            let from = mine.bytes().zip(theirs.bytes()).position(same).unwrap_or(0);
            let part = |s: &str| s[from.saturating_sub(120)..(from + 260).min(s.len())].to_owned();
            let (mine, theirs) = (part(&mine), part(&theirs));
            wrong.push(format!("{to} written\nzcel  {mine}\nExcel {theirs}"));
        }
        let (saved, wanted) = (chart(&read, &was), chart(&read, to));
        if drawn(&read, saved.0, &saved.2) != drawn(&read, wanted.0, &wanted.2) {
            wrong.push(format!("{to}: read back"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// A chart Excel made, changed by `first`,
/// saved, read, changed by `then`, and saved again: its part of the file
/// after each.
fn saved_twice(first: impl Fn(&mut Chart), then: impl Fn(&mut Chart)) -> (String, String, Chart) {
    let dir = tempfile::tempdir().unwrap();
    let name = "MinorUnitWas";
    let mut from = source();
    let mut parts = Vec::new();
    let mut last = None;
    for (n, set) in [&first as &dyn Fn(&mut Chart), &then]
        .into_iter()
        .enumerate()
    {
        let mut book = zcel_io::load(&from).unwrap().book;
        let (sheet, id, mut edited) = chart(&book, name);
        set(&mut edited);
        assert!(book.set_chart(sheet, id, edited));
        let path = dir.path().join(format!("{n}.xlsx"));
        zcel_io::save_as(&book, book.sheet_ids()[0], &path, Some(&from)).unwrap();
        let at = book.sheet_index(sheet).unwrap();
        parts.push(part_xml(&path, at));
        last = Some(chart(&zcel_io::load(&path).unwrap().book, name).2);
        from = path;
    }
    let second = parts.pop().unwrap();
    (parts.pop().unwrap(), second, last.unwrap())
}

#[test]
fn a_trendline_and_error_bars_changed_keep_their_look() {
    let trend = Part::Trendline { series: 0, n: 0 };
    let bars = Part::ErrorBars {
        series: 0,
        along_x: false,
    };
    let (first, second, read) = saved_twice(
        |c| {
            let series = &mut c.plots[0].series[0];
            series.set_trendlines(vec![Trendline {
                equation: true,
                ..Trendline::default()
            }]);
            series.set_error_bars(vec![ErrorBars {
                along_x: false,
                plus: true,
                minus: true,
                amount: ErrorAmount::StdErr,
                no_end_cap: false,
                color: Some(ErrorBars::COLOR),
                width: Some(0.75),
            }]);
            for part in [trend, bars] {
                assert!(c.format_part(part, &FormatEdit::Dash(Dash::LongDash)));
            }
            let label = Part::TrendlineLabel { series: 0, n: 0 };
            assert!(c.format_part(label, &FormatEdit::Bold(true)));
        },
        |c| {
            let series = &mut c.plots[0].series[0];
            let mut lines = series.trendlines().to_vec();
            (lines[0].forward, lines[0].kind) = (2., TrendKind::Polynomial(3));
            series.set_trendlines(lines);
            let mut all: Vec<ErrorBars> = series.error_bars().cloned().collect();
            (all[0].plus, all[0].amount) = (false, ErrorAmount::Percent(5.));
            series.set_error_bars(all);
        },
    );
    let look = |xml: &str| xml.matches(r#"<a:prstDash val="lgDash"/>"#).count();
    assert_eq!(look(&first), 2, "{first}");
    assert_eq!(look(&second), 2, "{second}");
    assert!(second.contains(r#"<c:trendlineType val="poly"/><c:order val="3"/>"#));
    assert!(second.contains(r#"<c:errBarType val="minus"/><c:errValType val="percentage"/>"#));
    let series = &read.plots[0].series[0];
    assert_eq!(series.trendlines()[0].forward, 2.);
    let label = Part::TrendlineLabel { series: 0, n: 0 };
    assert!(read.part_text(label).unwrap().face.bold);
}
