//! More parts and formats than `chart_part_formats.rs` holds: the boxes of
//! titles, the outline of a slice, an entry of the legend, a single data
//! label, trendlines, error bars, a data table; italics, underline and
//! fonts; the theme's colours by name. `chart-part-formats-more.xlsx` has
//! a pair of Excel's charts for each, before (`TitleBoxWas`) and after
//! (`TitleBox`), set through its object model
//! (`tools/oracle/windows/make-chart-part-formats-more.ps1`, which also
//! reads a file zcel wrote back in Excel).

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::chart::look::Family;
use zcel_core::chart::{Chart, Dash, FormatEdit, Ink, Part};
use zcel_core::shape::color::{ColorChange, Rgba, ShapeColor};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

const RED: Ink = Ink::rgb(0xFF_0000);
const GREEN: Ink = Ink::rgb(0x00_B050);
const BLUE: Ink = Ink::rgb(0x00_70C0);

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/chart-part-formats-more.xlsx")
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

fn same_look(mine: &str, theirs: &str, what: &str) {
    if mine != theirs {
        let same = |(a, b): (u8, u8)| a != b;
        let at = mine.bytes().zip(theirs.bytes()).position(same);
        let at = at.unwrap_or(mine.len().min(theirs.len()));
        let part = |s: &str| s[at.saturating_sub(200)..(at + 300).min(s.len())].to_owned();
        panic!("{what}\nzcel:  {}\nExcel: {}", part(mine), part(theirs));
    }
}

/// A colour of the theme as the colour pickers give it: its shares of the
/// light, kept and added.
fn theme(index: u8, light: Option<(f64, f64)>) -> Ink {
    let mut color = ShapeColor::theme(index);
    if let Some((kept, added)) = light {
        color.changes.push(ColorChange::LumMod(kept));
        if added > 0. {
            color.changes.push(ColorChange::LumOff(added));
        }
    }
    let of = zcel_io::load(&source()).unwrap().book.theme().colors.colors;
    let seen = color.resolve(&of, Rgba::BLACK);
    Ink {
        rgb: seen.rgb,
        alpha: seen.alpha,
        theme: Some(color),
    }
}

type Case = (&'static str, Part, Vec<FormatEdit>);

/// The sheet with what Excel set, and the same set in zcel.
fn cases() -> Vec<Case> {
    use FormatEdit::{Bold, Color, Family as Font, Fill, Italic, Line, Size, Underline, Weight};
    let dashed = FormatEdit::Dash(Dash::Dash);
    let text = || vec![Bold(true), Size(12.), Color(RED)];
    let courier = || Font(Family::named("Courier New"));
    let slice = Part::Point {
        series: 0,
        point: 1,
    };
    let label = Part::DataLabel {
        series: 0,
        point: 1,
    };
    let bars = Part::ErrorBars {
        series: 0,
        along_x: false,
    };
    let trend = Part::Trendline { series: 0, n: 0 };
    let red_dashes = |weight| vec![Line(Some(RED)), Weight(weight), dashed.clone()];
    vec![
        (
            "TitleBox",
            Part::Title,
            vec![Fill(Some(GREEN)), Line(Some(BLUE)), Weight(1.5)],
        ),
        (
            "AxisTitleBox",
            Part::AxisTitle(1),
            vec![Fill(Some(GREEN)), Line(Some(BLUE))],
        ),
        ("SliceLine", slice, vec![Line(Some(RED)), Weight(3.)]),
        ("EntryText", Part::LegendEntry(0), text()),
        ("LabelText", label, text()),
        ("LabelBox", label, vec![Fill(Some(GREEN)), Line(Some(BLUE))]),
        ("Trendline", trend, red_dashes(3.)),
        ("ErrorBars", bars, red_dashes(2.25)),
        (
            "TableLine",
            Part::DataTable,
            vec![Line(Some(RED)), Weight(1.5)],
        ),
        ("TableText", Part::DataTable, text()),
        ("TableFill", Part::DataTable, vec![Fill(Some(GREEN))]),
        (
            "LegendItalic",
            Part::Legend,
            vec![Italic(true), Underline(true)],
        ),
        ("LegendFont", Part::Legend, vec![courier()]),
        (
            "TitleFont",
            Part::Title,
            vec![Italic(true), Underline(true), courier()],
        ),
        (
            "AxisFont",
            Part::Axis(0),
            vec![Italic(true), Underline(true), courier()],
        ),
        (
            "ThemeFill",
            Part::PlotArea,
            vec![Fill(Some(theme(4, None)))],
        ),
        (
            "ThemeText",
            Part::Legend,
            vec![Color(theme(3, Some((0.6, 0.4))))],
        ),
        ("LineNoLine", Part::Series(0), vec![Line(None)]),
    ]
}

/// How `part` of `chart` is drawn.
fn drawn(chart: &Chart, part: Part) -> String {
    let surface = chart.part_surface(part).map(|mut s| {
        // With no line there is nothing to say how wide it is.
        s.shadow = None;
        s
    });
    format!("{surface:?} {:?}", chart.part_text(part))
}

#[test]
fn each_is_drawn_and_written_as_excel_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    // Kept for Excel to read back, where a folder is named for it.
    let kept = std::env::var_os("ZCEL_ORACLE_DIR").map(PathBuf::from);
    let path = kept
        .as_deref()
        .unwrap_or(dir.path())
        .join("chart-parts-formatted-more.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    let mut wrong = Vec::new();
    for (to, part, edits) in cases() {
        let (sheet, id, mut edited) = chart(&book, &format!("{to}Was"));
        for edit in &edits {
            assert!(edited.format_part(part, edit), "{to}: {edit:?}");
        }
        // What is drawn at once is what Excel's chart reads as.
        let wanted = chart(&book, to).2;
        if drawn(&edited, part) != drawn(&wanted, part) {
            let (mine, theirs) = (drawn(&edited, part), drawn(&wanted, part));
            wrong.push(format!("{to}\nzcel  {mine}\nExcel {theirs}"));
        }
        assert!(book.set_chart(sheet, id, edited), "{to}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    let at = |name: &str| book.sheet_index(book.sheet_by_name(name).unwrap()).unwrap();
    for (to, part, _) in cases() {
        let was = format!("{to}Was");
        same_look(
            &look(&part_xml(&path, at(&was)), &was),
            &look(&part_xml(&source(), at(to)), to),
            to,
        );
        // Excel's own chart keeps every byte.
        assert_eq!(part_xml(&path, at(to)), part_xml(&source(), at(to)), "{to}");
        let saved = chart(&read, &was).2;
        let wanted = chart(&read, to).2;
        assert_eq!(drawn(&saved, part), drawn(&wanted, part), "{to}: read back");
        assert!(saved.formats.is_empty(), "{to}");
    }
}

#[test]
fn a_colour_of_the_theme_is_written_by_its_name_and_tint() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("theme.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    // Excel's object model writes these out; its own menus name them.
    let cases = [
        (
            "ThemeTint",
            Part::PlotArea,
            FormatEdit::Fill(Some(theme(4, Some((0.4, 0.6))))),
            r#"<a:schemeClr val="accent1"><a:lumMod val="40000"/><a:lumOff val="60000"/>"#,
        ),
        (
            "ThemeSeries",
            Part::Series(0),
            FormatEdit::Fill(Some(theme(9, Some((0.75, 0.))))),
            r#"<a:schemeClr val="accent6"><a:lumMod val="75000"/>"#,
        ),
    ];
    for (name, part, edit, _) in &cases {
        let (sheet, id, mut edited) = chart(&book, &format!("{name}Was"));
        assert!(edited.format_part(*part, edit));
        let wanted = chart(&book, name).2;
        assert_eq!(drawn(&edited, *part), drawn(&wanted, *part), "{name}");
        assert!(book.set_chart(sheet, id, edited));
    }
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    for (name, part, _, xml) in cases {
        let was = format!("{name}Was");
        let at = book.sheet_index(book.sheet_by_name(&was).unwrap()).unwrap();
        assert!(part_xml(&path, at).contains(xml), "{name}");
        let (saved, wanted) = (chart(&read, &was).2, chart(&read, name).2);
        assert_eq!(drawn(&saved, part), drawn(&wanted, part), "{name}");
    }
    // Another colour given to the series since is not painted over.
    let (sheet, id, mut chart) = chart(&book, "ThemeSeriesWas");
    chart.plots[0].series[0].fill = Some(0x12_3456);
    assert!(book.set_chart(sheet, id, chart));
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let at = book.sheet_index(sheet).unwrap();
    assert!(part_xml(&path, at).contains(r#"<a:srgbClr val="123456"/>"#));
}

/// The one shape Excel keeps of a fill or a line turned off goes when
/// there is one again.
#[test]
fn a_line_given_back_forgets_the_one_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("line.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let (sheet, id, mut edited) = chart(&book, "LineNoLine");
    assert!(edited.format_part(Part::Series(0), &FormatEdit::Line(Some(RED))));
    assert!(book.set_chart(sheet, id, edited));
    zcel_io::save_as(&book, sheet, &path, Some(&source())).unwrap();
    let xml = part_xml(&path, book.sheet_index(sheet).unwrap());
    assert!(!xml.contains("hiddenLine"), "{xml}");
    assert!(!xml.contains("<a:extLst"), "{xml}");
}

#[test]
fn a_part_put_back_has_the_look_excel_adds_it_in() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reset.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    let back = [
        "TitleBox",
        "AxisTitleBox",
        "EntryText",
        "LabelBox",
        "Trendline",
        "ErrorBars",
        "TableLine",
        "TableText",
        "TableFill",
        "SliceLine",
    ];
    let part_of = |name| cases().into_iter().find(|c| c.0 == name).unwrap().1;
    for name in back {
        let (sheet, id, made) = chart(&book, name);
        let part = part_of(name);
        let reset = zcel_io::chart_part_reset(&made, part, &book, sheet).unwrap();
        let wanted = chart(&book, &format!("{name}Was")).2;
        assert_eq!(drawn(&reset, part), drawn(&wanted, part), "{name}");
        assert!(book.set_chart(sheet, id, reset));
    }
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    for name in back {
        let part = part_of(name);
        let (saved, wanted) = (chart(&read, name).2, chart(&read, &format!("{name}Was")).2);
        assert_eq!(drawn(&saved, part), drawn(&wanted, part), "{name}: saved");
    }
}

#[test]
fn a_trendline_deleted_takes_its_look_and_leaves_the_others_theirs() {
    let book = zcel_io::load(&source()).unwrap().book;
    let (_, _, mut chart) = chart(&book, "Trendline");
    let line = |n| Part::Trendline { series: 0, n };
    let mut lines = chart.plots[0].series[0].trendlines().to_vec();
    lines.push(lines[0].clone());
    chart.plots[0].series[0].set_trendlines(lines);
    assert!(chart.format_part(line(1), &FormatEdit::Line(Some(GREEN))));
    let second = drawn(&chart, line(1));
    assert!(chart.delete_part(line(0)));
    assert_eq!(drawn(&chart, line(0)), second);
    let kept: Vec<Part> = chart.formats.iter().map(|(p, _)| *p).collect();
    assert_eq!(kept, [line(0)]);
}
