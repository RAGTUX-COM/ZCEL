//! Charts made and changed in zcel, through a save and a load: a new
//! chart gets a chart part, a frame in a drawing, relationships and a
//! content type; an edited chart from a file is patched, keeping what
//! zcel does not model; an untouched one stays byte for byte.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{Chart, ChartType, LegendPos, SeriesPart, Source};
use zcel_core::{Anchor, Book, CellRange, CellRef, DrawingKind, Follows, Marker, SheetId};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

fn part(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut bytes).unwrap();
    Some(bytes)
}

fn text(path: &Path, name: &str) -> String {
    String::from_utf8(part(path, name).unwrap_or_else(|| panic!("no {name}"))).unwrap()
}

fn names(path: &Path) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| zip.name_for_index(i).unwrap().unwrap().to_string())
        .collect()
}

fn charts(book: &Book, sheet: SheetId) -> Vec<Arc<Chart>> {
    book.drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some(chart.clone()),
            _ => None,
        })
        .collect()
}

/// A chart less what a file adds to it: caches and formula places.
fn bare(chart: &Chart) -> Chart {
    let mut chart = chart.clone();
    let clear = |s: &mut Option<Source>| {
        if let Some(s) = s
            && s.formula.is_some()
        {
            *s = Source::reading(s.formula.clone().unwrap());
        }
    };
    clear(&mut chart.title);
    for plot in &mut chart.plots {
        for s in &mut plot.series {
            clear(&mut s.name);
            clear(&mut s.categories);
            clear(&mut s.values);
        }
    }
    chart.other_formulas.clear();
    chart
}

fn sales() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (at, text) in [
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
        ("B4", "50"),
        ("C4", "20"),
    ] {
        book.set_input(sheet, at.parse().unwrap(), text).unwrap();
    }
    book
}

fn beside() -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(4, 0, 1, 0),
        to: Marker::new(11, 0, 16, 0),
        follows: Follows::MoveAndSize,
        size: None,
    }
}

fn add_chart(book: &mut Book, kind: ChartType) -> Chart {
    let sheet = book.first_sheet();
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
    let chart = book.chart_from_range(sheet, range, kind).unwrap();
    book.add_drawing(
        sheet,
        beside(),
        DrawingKind::Chart(Arc::new(chart.clone())),
        None,
    )
    .unwrap();
    chart
}

#[test]
fn a_new_chart_is_written_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = sales();
    let sheet = book.first_sheet();
    let chart = add_chart(&mut book, ChartType::Column);
    let out = dir.path().join("new.xlsx");
    zcel_io::save(&book, sheet, &out).unwrap();

    assert!(text(&out, "[Content_Types].xml").contains(
        r#"<Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#
    ));
    let rels = text(&out, "xl/drawings/_rels/drawing1.xml.rels");
    assert!(rels.contains("relationships/chart\" Target=\"../charts/chart1.xml\""));
    let drawing = text(&out, "xl/drawings/drawing1.xml");
    assert!(drawing.contains(r#"<xdr:cNvPr id="2" name="Chart 1"/>"#));
    assert!(drawing.contains(
        "<a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart "
    ));
    // The frame's children in the order the drawing schema gives.
    let order = [
        "<xdr:from>",
        "<xdr:to>",
        "<xdr:graphicFrame",
        "<xdr:clientData/>",
    ];
    let at: Vec<usize> = order.iter().map(|o| drawing.find(o).unwrap()).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]));
    let frame = ["<xdr:nvGraphicFramePr>", "<xdr:xfrm>", "<a:graphic>"];
    let at: Vec<usize> = frame.iter().map(|o| drawing.find(o).unwrap()).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]));

    let loaded = zcel_io::load(&out).unwrap();
    let again = loaded.book;
    let read = charts(&again, again.first_sheet());
    assert_eq!(read.len(), 1);
    assert_eq!(bare(&read[0]), chart);
    assert_eq!(
        again.chart_data(sheet, &read[0]),
        book.chart_data(sheet, &chart)
    );
    let drawing = again.drawings(sheet).next().unwrap();
    assert_eq!(
        (drawing.name.as_str(), drawing.anchor),
        ("Chart 1", beside())
    );

    // Saving the same book again over its file writes no second part.
    zcel_io::save(&book, sheet, &out).unwrap();
    let parts: Vec<String> = names(&out)
        .into_iter()
        .filter(|n| n.starts_with("xl/charts/"))
        .collect();
    assert_eq!(parts, ["xl/charts/chart1.xml"]);
    // Nor after the data changed, which its caches follow.
    book.set_input(sheet, "B2".parse().unwrap(), "11").unwrap();
    zcel_io::save(&book, sheet, &out).unwrap();
    assert_eq!(
        names(&out)
            .iter()
            .filter(|n| n.starts_with("xl/charts/"))
            .count(),
        1
    );
    assert!(text(&out, "xl/charts/chart1.xml").contains("<c:v>11</c:v>"));
}

#[test]
fn every_kind_survives_a_save() {
    let dir = tempfile::tempdir().unwrap();
    for kind in ChartType::ALL {
        let mut book = sales();
        let chart = add_chart(&mut book, kind);
        let out = dir.path().join(format!("{}.xlsx", kind.name()));
        zcel_io::save(&book, book.first_sheet(), &out).unwrap();
        let again = zcel_io::load(&out).unwrap().book;
        let read = charts(&again, again.first_sheet());
        let mut expected = chart.clone();
        if kind == ChartType::Pie {
            expected.value_axis = Default::default();
        }
        assert_eq!(bare(&read[0]), expected, "{kind:?}");
    }
}

#[test]
fn edited_charts_from_a_file_keep_what_zcel_does_not_model() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("charts.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    let originals = charts(&book, sheet);

    // The line chart becomes columns with a title and no legend.
    let mut line = (*originals[1]).clone();
    line.set_type(ChartType::Column);
    line.set_title("Second & last");
    line.legend = None;
    line.set_series_input(0, SeriesPart::Values, "=Charts!$B$2:$B$6")
        .unwrap();
    assert!(book.set_chart(sheet, ids[1], line.clone()));
    // A new chart beside them.
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(5, 1));
    let new = book.chart_from_range(sheet, range, ChartType::Pie).unwrap();
    book.add_drawing(sheet, beside(), DrawingKind::Chart(Arc::new(new)), None);

    let out = dir.path().join("edited.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    assert_eq!(
        part(&out, "xl/charts/chart1.xml"),
        part(&source, "xl/charts/chart1.xml"),
        "the untouched chart"
    );
    let xml = text(&out, "xl/charts/chart2.xml");
    assert!(xml.contains("<c:barChart>") && !xml.contains("<c:lineChart>"));
    for kept in [
        "<c14:style val=\"102\"/>",
        "<c:printSettings><c:headerFooter/>",
        "<c:lang val=\"en-US\"/>",
        "<c:showDLblsOverMax val=\"0\"/>",
    ] {
        assert!(xml.contains(kept), "{kept}");
    }
    assert!(!xml.contains("<c:legend>"));
    assert!(names(&out).contains(&"xl/charts/chart3.xml".to_owned()));

    let again = zcel_io::load(&out).unwrap().book;
    let read = charts(&again, again.first_sheet());
    assert_eq!(read.len(), 3);
    assert_eq!(read[1].chart_type(), Some(ChartType::Column));
    assert_eq!(read[1].title_input(), "Second & last");
    assert_eq!(read[1].legend, None);
    assert_eq!(
        read[1].plots[0].series[0]
            .values
            .as_ref()
            .unwrap()
            .formula
            .as_deref(),
        Some("Charts!$B$2:$B$6")
    );
    assert_eq!(read[2].chart_type(), Some(ChartType::Pie));
    assert_eq!(read[2].legend, Some(LegendPos::Bottom));

    // Saved again over itself, nothing changes.
    let before: Vec<Option<Vec<u8>>> = ["xl/charts/chart2.xml", "xl/charts/chart3.xml"]
        .iter()
        .map(|n| part(&out, n))
        .collect();
    zcel_io::save(&book, sheet, &out).unwrap();
    let after: Vec<Option<Vec<u8>>> = ["xl/charts/chart2.xml", "xl/charts/chart3.xml"]
        .iter()
        .map(|n| part(&out, n))
        .collect();
    assert_eq!(before, after);
    assert!(!names(&out).contains(&"xl/charts/chart4.xml".to_owned()));
}
