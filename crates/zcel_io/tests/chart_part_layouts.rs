//! Parts of a chart put elsewhere by hand (a title, an axis title, the
//! legend, the plot area, a data label) are drawn where Excel 365 draws
//! them and written as it writes them: `chart-part-layouts.xlsx` has a
//! pair of Excel's charts for each, before (`TitleWas`) and after
//! (`Title`), moved through its object model
//! (`tools/oracle/windows/make-chart-part-layouts.ps1`, which also reads
//! back where Excel has the parts of a file zcel wrote). The numbers below
//! are what Excel said, in points from four points inside the chart.

use std::io::Read;
use std::path::{Path, PathBuf};
use zcel_core::chart::Face;

use zcel_core::chart::{Boxed, Chart, Part, Place, parts};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

/// The size of the charts, in pixels.
const SIZE: (f32, f32) = (480., 288.);

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/chart-part-layouts.xlsx")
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

/// Widths near enough to Aptos Narrow's.
fn measure(text: &str, size: f32, _: Face) -> f32 {
    text.chars().count() as f32 * size * 0.46
}

/// The box `part` is drawn in, in the points and from the corner Excel's
/// object model counts from.
fn drawn(book: &Book, name: &str, part: Part) -> Boxed {
    let (sheet, _, chart) = chart(book, name);
    let data = book.chart_data(sheet, &chart);
    let (x, y, w, h) = parts::parts(&chart, &data, SIZE, &measure)
        .bounds(part)
        .unwrap_or_else(|| panic!("{name}: {part:?} is not drawn"));
    let pt = |v: f32| v * 0.75;
    (pt(x) - 4., pt(y) - 4., pt(w), pt(h))
}

fn near(a: Boxed, b: Boxed, within: f32, what: &str) {
    let apart = [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3];
    assert!(
        apart.iter().all(|d| d.abs() <= within),
        "{what}: zcel {a:?}, Excel {b:?}"
    );
}

const LABEL: Part = Part::DataLabel {
    series: 0,
    point: 1,
};

#[test]
fn a_plot_area_is_drawn_where_excel_has_it() {
    let book = zcel_io::load(&source()).unwrap().book;
    let area = |name| drawn(&book, name, Part::PlotArea);
    near(
        area("PlotInner"),
        (60., 50., 200., 100.),
        0.1,
        "within its axes",
    );
    // With the labels of its axes in it, whose text is measured roughly.
    near(
        area("PlotOuter"),
        (78.93, 55.49, 181.07, 96.39),
        2.5,
        "all of it",
    );
    near(area("PiePlot"), (30., 60., 100., 100.), 0.1, "a pie's");
}

#[test]
fn a_title_and_a_legend_are_drawn_where_they_were_put() {
    let book = zcel_io::load(&source()).unwrap().book;
    let at = |name, part| {
        let (x, y, _, _) = drawn(&book, name, part);
        (x, y, 0., 0.)
    };
    near(at("Title", Part::Title), (20., 40., 0., 0.), 0.1, "title");
    let up = at("AxisTitle", Part::AxisTitle(1));
    near(up, (30., 20., 0., 0.), 0.1, "value axis title");
    let along = at("CategoryTitle", Part::AxisTitle(0));
    near(along, (40., 170., 0., 0.), 0.1, "category axis title");
    let legend = drawn(&book, "LegendSize", Part::Legend);
    near(legend, (240., 40., 80., 90.), 0.1, "legend");
    // The plot stays where it was for all of them.
    for name in [
        "Title",
        "AxisTitle",
        "CategoryTitle",
        "Legend",
        "LegendSize",
    ] {
        assert_eq!(
            drawn(&book, name, Part::PlotArea),
            drawn(&book, &format!("{name}Was"), Part::PlotArea),
            "{name}"
        );
    }
}

#[test]
fn a_label_is_drawn_as_far_from_its_place_as_excel_has_it() {
    let book = zcel_io::load(&source()).unwrap().book;
    let was = drawn(&book, "LabelWas", LABEL);
    let now = drawn(&book, "Label", LABEL);
    // A fourteenth of the chart to the right and a twelfth up.
    let there = (was.0 + 25., was.1 - 18., was.2, was.3);
    near(now, there, 0.1, "label");
}

/// The numbers of `xml`, a `c:layout`, and what is between them.
fn layouts(xml: &str) -> Vec<(String, Vec<f64>)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<c:manualLayout>") {
        let end = rest.find("</c:manualLayout>").unwrap();
        let mut words = String::new();
        let mut numbers = Vec::new();
        for piece in rest[at..end].split('"') {
            match piece.parse::<f64>() {
                Ok(n) => numbers.push(n),
                Err(_) => words += piece,
            }
        }
        out.push((words, numbers));
        rest = &rest[end + 1..];
    }
    out
}

/// What is moved in each case, with where it goes as the file says it.
fn cases(book: &Book) -> Vec<(&'static str, Part, Place)> {
    [
        ("Title", Part::Title),
        ("AxisTitle", Part::AxisTitle(1)),
        ("CategoryTitle", Part::AxisTitle(0)),
        ("Legend", Part::Legend),
        ("LegendSize", Part::Legend),
        ("PlotOuter", Part::PlotArea),
        ("PlotInner", Part::PlotArea),
        ("PiePlot", Part::PlotArea),
        ("Label", LABEL),
        (
            "PieLabel",
            Part::DataLabel {
                series: 0,
                point: 0,
            },
        ),
    ]
    .map(|(name, part)| {
        let place = *chart(book, name).2.place(part).expect(name);
        (name, part, place)
    })
    .to_vec()
}

#[test]
fn a_part_put_elsewhere_is_written_as_excel_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    // Kept for Excel to read back, where a folder is named for it.
    let kept = std::env::var_os("ZCEL_ORACLE_DIR").map(PathBuf::from);
    let path = kept
        .as_deref()
        .unwrap_or(dir.path())
        .join("chart-parts-placed.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    let cases = cases(&book);
    for (name, part, place) in &cases {
        let (sheet, id, mut chart) = chart(&book, &format!("{name}Was"));
        assert_eq!(chart.places, []);
        chart.set_place(*part, Some(*place));
        assert!(book.set_chart(sheet, id, chart));
    }
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    let at = |name: &str| book.sheet_index(book.sheet_by_name(name).unwrap()).unwrap();
    for (name, part, place) in &cases {
        let was = format!("{name}Was");
        assert_eq!(
            layouts(&part_xml(&path, at(&was))),
            layouts(&part_xml(&source(), at(name))),
            "{name}"
        );
        assert_eq!(chart(&read, &was).2.places, [(*part, *place)], "{name}");
        // Excel's own keeps every byte.
        assert_eq!(part_xml(&path, at(name)), part_xml(&source(), at(name)));
    }
}

#[test]
fn a_part_put_back_loses_its_place_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("back.xlsx");
    let mut book = zcel_io::load(&source()).unwrap().book;
    let first = book.sheet_ids()[0];
    let cases = cases(&book);
    for (name, part, _) in &cases {
        let (sheet, id, mut chart) = chart(&book, name);
        chart.set_place(*part, None);
        assert!(book.set_chart(sheet, id, chart));
    }
    zcel_io::save_as(&book, first, &path, Some(&source())).unwrap();
    let read = zcel_io::load(&path).unwrap().book;
    for (name, _, _) in &cases {
        assert_eq!(chart(&read, name).2.places, [], "{name}");
        let at = book.sheet_index(book.sheet_by_name(name).unwrap()).unwrap();
        assert!(!part_xml(&path, at).contains("manualLayout"), "{name}");
    }
}

#[test]
fn a_part_dropped_is_where_it_was_let_go() {
    let book = zcel_io::load(&source()).unwrap().book;
    let (sheet, _, plain) = chart(&book, "LegendSizeWas");
    let data = book.chart_data(sheet, &plain);
    let of = |chart: &Chart, part| {
        let parts = parts::parts(chart, &data, SIZE, &measure);
        parts.bounds(part).unwrap()
    };
    for part in [Part::Title, Part::Legend, Part::PlotArea] {
        let from = of(&plain, part);
        let to = match part {
            Part::Title => (30., 100., from.2, from.3),
            _ => (90., 60., 150., 110.),
        };
        let mut moved = plain.clone();
        assert!(moved.drop_part(part, from, to, SIZE));
        near(of(&moved, part), to, 0.1, "dropped");
        // Again, from there.
        let again = (to.0 + 20., to.1 + 10., to.2, to.3);
        assert!(moved.drop_part(part, to, again, SIZE));
        near(of(&moved, part), again, 0.1, "dropped again");
    }
    let mut chart = plain;
    assert!(!chart.drop_part(Part::Axis(0), (0., 0., 1., 1.), (5., 5., 1., 1.), SIZE));
}
