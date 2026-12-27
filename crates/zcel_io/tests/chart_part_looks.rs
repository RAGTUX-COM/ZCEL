//! The looks of a chart's parts that come after fill, line and font:
//! markers, transparency, gradients, effects, how text is turned, the
//! explosion of a pie, labels with words of their own, callouts.
//! `chart-part-looks.xlsx` has a pair of Excel's charts for each, before
//! (`PieAngleWas`) and after (`PieAngle`), set through its object model
//! (`tools/oracle/windows/make-chart-part-looks.ps1`, which also reads a
//! file zcel wrote back in Excel).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::look::Symbol;
use zcel_core::chart::{Chart, Fade, FormatEdit, Ink, MarkerEdit, Part, PlotKind, layout};
use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::{Gradient, GradientWay};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-part-looks.xlsx")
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
    // Said by Excel's object model of a line it is told the colour of,
    // and by its lines anyway; of a colour picked by its value too.
    for said in [
        r#" cmpd="sng""#,
        r#" algn="ctr""#,
        r#" cap="flat""#,
        r#"<a:prstDash val="solid"/>"#,
        r#"<a:headEnd type="none" w="med" len="med"/>"#,
        r#"<a:tailEnd type="none" w="med" len="med"/>"#,
        // Of a plot, where its series each say it.
        r#"<c:marker val="1"/>"#,
    ] {
        out = out.replace(said, "");
    }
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

const NORTH: Part = Part::Series(0);
const RED: Ink = Ink::rgb(0xFF_0000);

/// `RED`, so much of which is seen.
fn red(alpha: f32) -> Option<Ink> {
    Some(Ink { alpha, ..RED })
}

fn set(chart: &mut Chart, part: Part, edit: FormatEdit) {
    assert!(chart.format_part(part, &edit), "{part:?} {edit:?}");
}

fn mark(chart: &mut Chart, series: u32, edit: MarkerEdit) {
    set(chart, Part::Series(series), FormatEdit::Marker(edit));
}

/// Red to green, one way or another.
fn fade(way: GradientWay) -> FormatEdit {
    let stops = vec![
        (0., ShapeColor::rgb(0xFF_0000)),
        (1., ShapeColor::rgb(0x00_B050)),
    ];
    let gradient = Gradient {
        stops,
        way,
        turns: true,
    };
    FormatEdit::Gradient(Fade::new(gradient, &[]))
}

fn turn(chart: &mut Chart, by: f32) {
    let PlotKind::Pie { first_angle, .. } = &mut chart.plots[0].kind else {
        panic!("a pie");
    };
    *first_angle = by;
}

fn pull(chart: &mut Chart, point: Option<u32>, by: u32) {
    assert!(chart.plots[0].series[0].detail.pull(point, by));
}

type Case = (&'static str, fn(&mut Chart));

/// The sheet with what Excel set, and the same set in zcel.
fn cases() -> Vec<Case> {
    use MarkerEdit::{Fill, Kind, Line, Size};
    vec![
        ("MarkerKinds", |c| {
            mark(c, 0, Kind(Symbol::Square));
            mark(c, 0, Size(12.));
            mark(c, 1, Kind(Symbol::Diamond));
        }),
        ("MarkerMore", |c| {
            mark(c, 0, Kind(Symbol::Triangle));
            mark(c, 1, Kind(Symbol::X));
        }),
        ("MarkerStars", |c| {
            mark(c, 0, Kind(Symbol::Star));
            mark(c, 1, Kind(Symbol::Plus));
        }),
        ("MarkerDashes", |c| {
            mark(c, 0, Kind(Symbol::Dot));
            mark(c, 1, Kind(Symbol::Dash));
        }),
        ("MarkerNone", |c| mark(c, 0, MarkerEdit::None)),
        ("MarkerAdded", |c| {
            mark(c, 0, Kind(Symbol::Circle));
            mark(c, 0, Size(9.));
        }),
        // A shape again, it is filled again.
        ("MarkerAuto", |c| {
            mark(c, 0, Kind(Symbol::X));
            mark(c, 0, Kind(Symbol::Circle));
        }),
        ("MarkerFill", |c| mark(c, 0, Fill(Some(RED)))),
        ("MarkerLine", |c| mark(c, 0, Line(Some(RED)))),
        ("FillClear", |c| set(c, NORTH, FormatEdit::Fill(red(0.6)))),
        ("AreaClear", |c| {
            set(c, Part::ChartArea, FormatEdit::Fill(red(0.75)));
        }),
        ("LineClear", |c| set(c, NORTH, FormatEdit::Line(red(0.5)))),
        ("GridClear", |c| {
            let grid = Part::Gridlines {
                axis: 1,
                minor: false,
            };
            set(c, grid, FormatEdit::Line(red(0.5)));
        }),
        ("Gradient", |c| {
            let way = GradientWay::Linear {
                angle: 45.,
                scaled: true,
            };
            set(c, NORTH, fade(way));
        }),
        ("GradientPlot", |c| {
            set(c, Part::PlotArea, fade(GradientWay::Rect([0.5; 4])));
        }),
        ("PieAngle", |c| turn(c, 90.)),
        ("PieExplosion", |c| pull(c, None, 25)),
        ("SliceExplosion", |c| pull(c, Some(1), 30)),
        ("RingExplosion", |c| pull(c, None, 25)),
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
fn each_look_is_drawn_and_written_as_excel_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    // Kept for Excel to read back, where a folder is named for it.
    let kept = std::env::var_os("ZCEL_ORACLE_DIR").map(PathBuf::from);
    let path = kept
        .as_deref()
        .unwrap_or(dir.path())
        .join("chart-parts-looks.xlsx");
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
        if mine != theirs {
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
