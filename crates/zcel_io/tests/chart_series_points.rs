//! What is set on a series and on its points one after the other: Excel
//! gives what a series is given to those of its points that have a look of
//! their own too (each slice of a pie), and they keep the rest of theirs.
//! Made on Excel's charts of `chart-part-looks.xlsx`, saved and read again.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zcel_core::chart::{
    Chart, ChartElement, Fade, FormatEdit, Ink, LabelChoice, Mark, Part, SeriesPart, Source, layout,
};
use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::{Gradient, GradientWay};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

const BARS: &str = "LabelOwnTextWas";
const PIE: &str = "PieAngleWas";
const SERIES: Part = Part::Series(0);
const POINT: Part = Part::Point {
    series: 0,
    point: 1,
};

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-part-looks.xlsx")
}

fn chart(book: &Book, name: &str) -> (SheetId, DrawingId, Chart) {
    let sheet = book.sheet_by_name(name).unwrap();
    let drawing = book.drawings(sheet).next().unwrap();
    let DrawingKind::Chart(chart) = &drawing.kind else {
        panic!("a chart")
    };
    (sheet, drawing.id, (**chart).clone())
}

/// The first series of the part at `path` of the chart of sheet `n`.
fn series_xml(path: &Path, n: usize) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(&format!("xl/charts/chart{}.xml", n + 1))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let from = text.find("<c:ser>").unwrap();
    text[from..text.find("</c:ser>").unwrap()].to_owned()
}

fn marks(book: &Book, name: &str) -> Vec<Mark> {
    let (sheet, _, chart) = chart(book, name);
    let data = book.chart_data(sheet, &chart);
    let measure =
        |text: &str, size: f32, _: zcel_core::chart::Face| text.chars().count() as f32 * size * 0.5;
    layout(&chart, &data, (480., 288.), &measure)
}

type Change<'a> = &'a dyn Fn(&mut Chart);

/// The chart of sheet `name` changed by each of `steps`, saved and read
/// again after each: it is drawn as it was before it was saved. The XML of
/// its first series after the last.
fn saved(name: &str, steps: &[Change<'_>]) -> String {
    let dir = tempfile::tempdir().unwrap();
    let mut from = source();
    let mut xml = String::new();
    for (n, step) in steps.iter().enumerate() {
        let mut book = zcel_io::load(&from).unwrap().book;
        let (sheet, id, mut edited) = chart(&book, name);
        step(&mut edited);
        assert!(book.set_chart(sheet, id, edited));
        let path = dir.path().join(format!("{n}.xlsx"));
        zcel_io::save_as(&book, book.sheet_ids()[0], &path, Some(&from)).unwrap();
        let read = zcel_io::load(&path).unwrap().book;
        assert_eq!(marks(&read, name), marks(&book, name), "step {n} of {name}");
        xml = series_xml(&path, book.sheet_index(sheet).unwrap());
        from = path;
    }
    xml
}

fn set(part: Part, edit: FormatEdit) -> impl Fn(&mut Chart) {
    move |chart| assert!(chart.format_part(part, &edit))
}

fn ink(rgb: u32, alpha: f32) -> Option<Ink> {
    Some(Ink {
        alpha,
        ..Ink::rgb(rgb)
    })
}

fn fade() -> FormatEdit {
    let gradient = Gradient {
        stops: vec![(0., ShapeColor::rgb(0xFF0000)), (1., ShapeColor::rgb(0xFF))],
        way: GradientWay::Linear {
            angle: 90.,
            scaled: false,
        },
        turns: true,
    };
    FormatEdit::Gradient(Fade::new(gradient, &[]))
}

/// The shapes of the points in `xml`.
fn points(xml: &str) -> Vec<&str> {
    xml.split("<c:dPt>")
        .skip(1)
        .map(|p| p.split("</c:dPt>").next().unwrap())
        .collect()
}

#[test]
fn a_point_keeps_its_outline_when_its_fill_goes() {
    // Its fill is the series' until then, which is no reason to write the
    // plots afresh.
    let line = set(POINT, FormatEdit::Line(ink(0xFF0000, 1.)));
    let xml = saved(BARS, &[&line, &set(POINT, FormatEdit::Fill(None))]);
    let point = points(&xml)[0];
    assert!(point.contains("<c:spPr><a:noFill/>"), "{point}");
    assert!(
        point.contains(r#"<a:ln><a:solidFill><a:srgbClr val="FF0000"/>"#),
        "{point}"
    );
}

#[test]
fn a_series_gives_what_it_is_given_to_its_points() {
    let point = set(POINT, FormatEdit::Line(ink(0xFF0000, 1.)));
    let green = set(SERIES, FormatEdit::Fill(ink(0xB050, 0.5)));
    let solid = r#"<a:srgbClr val="00B050"><a:alpha val="50000"/></a:srgbClr>"#;
    for steps in [
        &[&point as Change<'_>, &green][..],
        &[&|c: &mut Chart| {
            point(c);
            green(c);
        }],
    ] {
        let xml = saved(BARS, steps);
        assert_eq!(xml.matches(solid).count(), 2, "{xml}");
        assert!(points(&xml)[0].contains("FF0000"), "{xml}");
    }
    // One that is given a look after the series was has the series'.
    let both = |c: &mut Chart| {
        set(SERIES, FormatEdit::Weight(3.))(c);
        set(SERIES, FormatEdit::Line(ink(0xB050, 1.)))(c);
        set(POINT, FormatEdit::Fill(ink(0xFF0000, 1.)))(c);
    };
    let xml = saved(BARS, &[&both]);
    let line = r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="00B050"/>"#;
    assert!(points(&xml)[0].contains(line), "{xml}");
}

#[test]
fn an_outline_of_a_pie_goes_round_every_slice() {
    let xml = saved(PIE, &[&set(SERIES, FormatEdit::Weight(3.))]);
    // As Excel writes it.
    assert!(xml.contains(r#"<c:spPr><a:ln w="38100"/></c:spPr>"#));
    let slices = points(&xml);
    assert_eq!(slices.len(), 3);
    for (n, slice) in slices.iter().enumerate() {
        let look = format!(
            concat!(
                r#"<c:spPr><a:solidFill><a:schemeClr val="accent{}"/></a:solidFill>"#,
                r#"<a:ln w="38100"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln>"#
            ),
            n + 1
        );
        assert!(slice.contains(&look), "{slice}");
    }
}

#[test]
fn a_look_given_to_the_labels_reaches_one_with_its_own() {
    let one = |point| Part::DataLabel { series: 0, point };
    let shown = |c: &mut Chart| {
        let mut labels = c.plots[0].series[0].labels().cloned().unwrap_or_default();
        labels.value = true;
        c.plots[0].series[0].set_labels(Some(labels));
    };
    let first = |c: &mut Chart| {
        set(one(1), FormatEdit::Fill(ink(0xFF0000, 1.)))(c);
        set(one(1), FormatEdit::Italic(true))(c);
    };
    let then = |c: &mut Chart| {
        set(Part::DataLabels(0), FormatEdit::Fill(ink(0xB050, 1.)))(c);
        set(Part::DataLabels(0), FormatEdit::Bold(true))(c);
        set(one(2), FormatEdit::Underline(true))(c);
    };
    let both = |c: &mut Chart| {
        first(c);
        then(c);
    };
    for steps in [&[&shown as Change<'_>, &first, &then][..], &[&shown, &both]] {
        let xml = saved(BARS, steps);
        let labels = &xml[xml.find("<c:dLbls>").unwrap()..];
        // The two and the others.
        assert_eq!(labels.matches(r#"<a:srgbClr val="00B050"/>"#).count(), 3);
        assert_eq!(labels.matches(r#" b="1""#).count(), 3, "{labels}");
        assert_eq!(labels.matches(r#" i="1""#).count(), 1, "{labels}");
        assert!(!labels.contains("FF0000"), "{labels}");
    }
}

#[test]
fn a_label_with_its_own_look_keeps_it_among_callouts() {
    let bold = |c: &mut Chart| {
        let mut labels = c.plots[0].series[0].labels().cloned().unwrap_or_default();
        labels.value = true;
        c.plots[0].series[0].set_labels(Some(labels));
        let one = Part::DataLabel {
            series: 0,
            point: 1,
        };
        set(one, FormatEdit::Bold(true))(c);
    };
    let call = |c: &mut Chart| {
        let callout = ChartElement::DataLabels(Some(LabelChoice::Callout));
        assert!(c.pick_element(callout));
    };
    // As in Excel, it stays without a box. `saved` holds that it is drawn
    // before a save as after it.
    let both = |c: &mut Chart| {
        bold(c);
        call(c);
    };
    for steps in [&[&both as Change<'_>][..], &[&bold, &call]] {
        let xml = saved(BARS, steps);
        assert!(xml.contains("wedgeRectCallout"), "{xml}");
        let one = &xml[xml.find("<c:dLbl>").unwrap()..xml.find("</c:dLbl>").unwrap()];
        assert!(
            one.contains("<c:spPr><a:noFill/><a:ln><a:noFill/>"),
            "{one}"
        );
        assert!(one.contains(r#" b="1""#), "{one}");
    }
}

#[test]
fn an_automatic_fill_takes_the_place_of_any_other() {
    let automatic = |c: &mut Chart| assert!(c.fill_automatically(0));
    for (name, part) in [(BARS, SERIES), (PIE, POINT)] {
        for edit in [
            fade(),
            FormatEdit::Fill(None),
            FormatEdit::Fill(ink(0xFF0000, 0.5)),
        ] {
            let xml = saved(name, &[&set(part, edit), &automatic]);
            for gone in ["gradFill", "hiddenFill", "FF0000"] {
                assert!(!xml.contains(gone), "{gone} {xml}");
            }
        }
    }
}

#[test]
fn very_many_points_are_set_and_saved_at_once() {
    let mut book = zcel_io::load(&source()).unwrap().book;
    let (sheet, id, mut edited) = chart(&book, BARS);
    edited.plots[0].series[0].point_fills = (0..3000).map(|p| (p, p)).collect();
    let began = Instant::now();
    set(SERIES, FormatEdit::Glow(Some((Ink::rgb(0xFF), 5.))))(&mut edited);
    book.set_chart(sheet, id, edited);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("many.xlsx");
    zcel_io::save_as(&book, sheet, &path, Some(&source())).unwrap();
    // Minutes when the part is read again for each.
    assert!(began.elapsed() < Duration::from_secs(60));
    let xml = series_xml(&path, book.sheet_index(sheet).unwrap());
    assert_eq!(points(&xml).len(), 3000);
    assert_eq!(xml.matches("<a:glow").count(), 3001);
}

#[test]
fn very_many_labels_are_taken_away_at_once() {
    let mut book = zcel_io::load(&source()).unwrap().book;
    let (sheet, id, mut edited) = chart(&book, BARS);
    let series = &mut edited.plots[0].series[0];
    let mut labels = series.labels().cloned().unwrap();
    labels.value = true;
    assert!(labels.say(1, Some("Peak")));
    labels.hidden = (0..5000).filter(|p| *p != 1).collect();
    series.set_labels(Some(labels));
    book.set_chart(sheet, id, edited);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hidden.xlsx");
    let began = Instant::now();
    zcel_io::save_as(&book, sheet, &path, Some(&source())).unwrap();
    assert!(began.elapsed() < Duration::from_secs(60));
    let xml = series_xml(&path, book.sheet_index(sheet).unwrap());
    let labels: Vec<&str> = xml.split("<c:dLbl>").skip(1).collect();
    assert_eq!(labels.len(), 5000);
    for (n, label) in labels.iter().enumerate() {
        // In order of their points, as Excel has them.
        assert!(label.starts_with(&format!(r#"<c:idx val="{n}"/>"#)));
        assert_eq!(label.contains(r#"<c:delete val="1"/>"#), n != 1);
    }
    assert!(labels[1].contains("Peak"));
}

#[test]
fn labels_from_cells_are_of_the_points_the_cells_have() {
    // Not of those the file, or a range just typed, says there are.
    let cells = format!("{BARS}!$A$2:$A$4");
    let read = |c: &mut Chart| {
        let mut labels = c.plots[0].series[0].labels().cloned().unwrap();
        labels.read_cells(Some(Source::reading(cells.clone())));
        c.plots[0].series[0].set_labels(Some(labels));
    };
    let typed = |c: &mut Chart| {
        let values = format!("={BARS}!$B$2:$B$4");
        c.set_series_input(0, SeriesPart::Values, &values).unwrap();
        read(c);
    };
    let stale = |c: &mut Chart| {
        let values = c.plots[0].series[0].values.as_mut().unwrap();
        values.cached.resize(100_001, None);
        read(c);
    };
    for change in [&typed as Change<'_>, &stale] {
        let xml = saved(BARS, &[change]);
        assert_eq!(xml.matches("<c:dLbl>").count(), 3);
        assert_eq!(xml.matches(r#"type="CELLRANGE""#).count(), 3);
        // Excel refuses a workbook with a cache of no cells for them.
        let ext = &xml[xml.find("<c15:datalabelsRange>").unwrap()..];
        assert!(!ext.contains(r#"<c:ptCount val="0"/>"#), "{ext}");
    }
}
