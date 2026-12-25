//! Where secondary axes cross, how they run and which side their labels
//! are on: read from a file Excel made, written back as they were, and
//! written afresh with a new kind. The file is
//! `tools/oracle/windows/make-secondary-axes.ps1`'s.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{
    AxisField, AxisOptions, AxisPart, Chart, ChartElement, ChartForm, Crossing, LabelSide,
};
use zcel_core::{Book, DrawingId, DrawingKind};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/secondary-axes.xlsx")
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    let mut file = zip.by_name(name).unwrap();
    file.read_to_string(&mut out).unwrap();
    out
}

/// The charts of the first sheet, by the names of their drawings.
fn charts(book: &Book) -> Vec<(String, DrawingId, Arc<Chart>)> {
    book.drawings(book.first_sheet())
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.name.clone(), d.id, c.clone())),
            _ => None,
        })
        .collect()
}

/// What the secondary axes of a chart say: of the values, then of the
/// categories, whether they are shown, where they cross, the side of their
/// labels and whether they run the other way.
fn said(chart: &Chart) -> [(bool, Crossing, LabelSide, bool); 2] {
    [&chart.secondary_value_axis, &chart.secondary_category_axis]
        .map(|a: &AxisOptions| (!a.deleted, a.crosses, a.labels, a.reversed))
}

/// What Excel was told of each chart.
fn told(name: &str) -> [(bool, Crossing, LabelSide, bool); 2] {
    use Crossing::{At, Auto, Max, Min};
    use LabelSide::{High, Low, Near};
    let plain = (true, Max, Near, false);
    let shown = plain;
    match name.trim_end_matches("Bars") {
        "Plain" => [plain, (false, Auto, Near, false)],
        "Low" => [(true, Max, Low, false), (false, Auto, Near, false)],
        "None" => [
            (true, Max, LabelSide::None, false),
            (false, Auto, Near, false),
        ],
        "Shown" => [plain, shown],
        "ShownAuto" => [plain, (true, Auto, Near, false)],
        "ShownAt" => [plain, (true, At(0.1), Near, false)],
        "ShownLow" => [plain, (true, Max, Low, false)],
        "ShownHigh" => [plain, (true, Min, High, false)],
        "HiddenAgain" => [plain, (false, Max, Near, false)],
        "ValueAuto" => [(true, Auto, Near, false), shown],
        "ValueAt" => [(true, At(3.), Near, false), shown],
        "NamesReversed" => [plain, (true, Max, Near, true)],
        "ValueReversed" => [(true, Max, Near, true), shown],
        other => panic!("{other}"),
    }
}

fn saved(book: &Book, source: Option<&Path>) -> (tempfile::TempDir, PathBuf, Book) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("saved.xlsx");
    zcel_io::save_as(book, book.first_sheet(), &out, source).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    (dir, out, again)
}

#[test]
fn secondary_axes_are_read_as_excel_has_them_and_written_back() {
    let book = zcel_io::load(&fixture()).unwrap().book;
    let all = charts(&book);
    assert_eq!(all.len(), 16);
    for (name, _, chart) in &all {
        assert_eq!(said(chart), told(name), "{name}");
    }
    // In a file of their own, written from nothing but what was read.
    let (_dir, _, again) = saved(&book, None);
    for ((name, _, chart), (_, _, now)) in all.iter().zip(charts(&again)) {
        assert_eq!(said(&now), told(name), "{name}");
        assert_eq!(now.secondary_value_axis.min, chart.secondary_value_axis.min);
    }
    // Of another kind, whose plot area is written anew.
    let mut lined = book;
    let sheet = lined.first_sheet();
    for (_, id, chart) in &all {
        let mut chart = Chart::clone(chart);
        chart.set_form(ChartForm::Line);
        assert!(lined.set_chart(sheet, *id, chart));
    }
    let (_dir, _, again) = saved(&lined, Some(&fixture()));
    for (name, _, now) in charts(&again) {
        assert!(now.plots.iter().all(|p| !p.kind.has_x_values()));
        assert_eq!(said(&now), told(&name), "{name} as lines");
    }
}

/// Each said of the plain chart, the part says what Excel's own says.
#[test]
fn secondary_axes_changed_are_patched_as_excel_writes_them() {
    let axes = |xml: &str| -> Vec<String> {
        // What decides, of the value axis and of the category axis.
        let mut said: Vec<String> = Vec::new();
        for element in xml.split("<c:valAx>").skip(2).collect::<Vec<_>>() {
            for name in [
                "orientation",
                "delete",
                "axPos",
                "tickLblPos",
                "crosses",
                "crossesAt",
            ] {
                let from = format!("<c:{name} val=\"");
                said.extend(element.match_indices(&from).map(|(at, _)| {
                    let rest = &element[at + from.len()..];
                    format!("{name}={}", &rest[..rest.find('"').unwrap()])
                }));
            }
        }
        said
    };
    let source = fixture();
    let book = zcel_io::load(&source).unwrap().book;
    let all = charts(&book);
    let (_, plain, start) = all.iter().find(|c| c.0 == "Plain").unwrap().clone();
    for (n, (name, ..)) in all.iter().enumerate() {
        if name.ends_with("Bars") {
            continue;
        }
        let mut chart = Chart::clone(&start);
        let [value, names] = told(name);
        if names.0 || name == "HiddenAgain" {
            let shown = ChartElement::Axis(AxisPart::SecondaryCategory);
            assert!(chart.pick_element(shown));
            assert_eq!(chart.secondary_category_axis.crosses, Crossing::Max);
            if !names.0 {
                assert!(chart.pick_element(shown));
            }
        }
        for (axis, said) in [
            (&mut chart.secondary_value_axis, value),
            (&mut chart.secondary_category_axis, names),
        ] {
            (axis.crosses, axis.labels, axis.reversed) = (said.1, said.2, said.3);
        }
        let mut book = book.clone();
        assert!(book.set_chart(book.first_sheet(), plain, chart));
        let (_dir, out, _) = saved(&book, Some(&source));
        let place = all.iter().position(|c| c.0 == "Plain").unwrap() + 1;
        let ours = axes(&part(&out, &format!("xl/charts/chart{place}.xml")));
        let theirs = axes(&part(&source, &format!("xl/charts/chart{}.xml", n + 1)));
        let sided = |of: &[String]| -> Vec<String> {
            // Excel turns the side of an axis with the way the other runs;
            // it reads it from where they cross.
            let reversed = name.ends_with("Reversed");
            let kept = of.iter().filter(|s| !(reversed && s.starts_with("axPos")));
            kept.cloned().collect()
        };
        assert_eq!(sided(&ours), sided(&theirs), "{name}");
    }
    // Where the values are crossed is typed, as of the primary ones.
    let mut chart = Chart::clone(&start);
    chart
        .set_axis_input(AxisPart::SecondaryCategory, AxisField::Crossed, "")
        .unwrap();
    assert_eq!(chart.secondary_value_axis.crosses, Crossing::Auto);
}

/// A file for Excel to read (`make-secondary-axes.ps1 -Read`), in
/// `ZCEL_ORACLE_DIR`: the charts written from nothing but what was read.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_secondary_axes_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let book = zcel_io::load(&fixture()).unwrap().book;
    let file = out.join("secondary-axes-zcel.xlsx");
    zcel_io::save(&book, book.first_sheet(), &file).unwrap();
}
