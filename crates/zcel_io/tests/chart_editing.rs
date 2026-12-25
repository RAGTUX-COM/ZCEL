//! Charts made and changed in zcel, through a save and a load: a new
//! chart gets a chart part, a frame in a drawing, relationships and a
//! content type; an edited chart from a file is patched, keeping what
//! zcel does not model; an untouched one stays byte for byte.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{
    Chart, ChartChoice, ChartForm, ChartType, Combo, LegendPos, SeriesPart, Source,
};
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
    for axis in [
        &mut chart.category_axis,
        &mut chart.value_axis,
        &mut chart.secondary_value_axis,
        &mut chart.secondary_category_axis,
    ] {
        // The style's, which a new chart leaves unsaid.
        axis.ticks = None;
        axis.minor_ticks = None;
    }
    // A series' automatic colour, which a part in a style writes out, is
    // none of its own.
    let autos: Vec<u32> = chart
        .all_series()
        .map(|s| chart.automatic_color(s.index))
        .collect();
    let tones = chart.clone();
    for (s, auto) in chart
        .plots
        .iter_mut()
        .flat_map(|p| &mut p.series)
        .zip(autos)
    {
        clear(&mut s.name);
        clear(&mut s.categories);
        clear(&mut s.values);
        // Sizes a bubble chart writes for bubbles all alike are none.
        clear(&mut s.sizes);
        s.sizes = s.sizes.take().filter(|s| s.formula.is_some());
        for c in [&mut s.fill, &mut s.line] {
            if *c == Some(auto) {
                *c = None;
            }
        }
        let count = s.point_fills.len() as u32;
        s.point_fills
            .retain(|(i, c)| *c != tones.automatic_point_tone(*i, count).rgb(&tones.accents));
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
        ("D1", "East"),
        ("D2", "12"),
        ("D3", "8"),
        ("D4", "31"),
        ("E1", "West"),
        ("E2", "7"),
        ("E3", "9"),
        ("E4", "21"),
        ("F1", "Rest"),
        ("F2", "5"),
        ("F3", "16"),
        ("F4", "3"),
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

fn add_chart(book: &mut Book, kind: impl Into<ChartChoice>) -> Chart {
    let sheet = book.first_sheet();
    let kind = kind.into();
    // A stock chart takes as many series as it has prices.
    let columns = match kind {
        ChartChoice::Form(form) => (2..6).find(|n| form.refusal(*n).is_none()).unwrap(),
        ChartChoice::Combo(_) => 2,
    };
    // More days than prices, or the days would be the series.
    let rows = if columns > 3 { 6 } else { 3 };
    for (row, col) in (4..=rows).flat_map(|r| (0..=columns as u32).map(move |c| (r, c))) {
        let text = if col == 0 { "Day" } else { "8" };
        book.set_input(sheet, CellRef::new(row, col), text).unwrap();
    }
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(rows, columns as u32));
    let chart = book.chart_from_range(sheet, range, kind).unwrap();
    assert_eq!(chart.all_series().last().unwrap().index as usize + 1, {
        match kind {
            // Bubbles take their columns in pairs, and the kinds of 2016
            // but one the first alone.
            ChartChoice::Form(ChartForm::Bubble) => 1,
            ChartChoice::Form(form) if form.is_extended() && form != ChartForm::BoxWhisker => 1,
            _ => columns,
        }
    });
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
    // The chart part, and its style and colours parts as Excel writes
    // them beside a chart in the first style of its kind's gallery.
    let mine = [
        "xl/charts/_rels/chart1.xml.rels",
        "xl/charts/chart1.xml",
        "xl/charts/colors1.xml",
        "xl/charts/style1.xml",
    ];
    let mut sorted = parts.clone();
    sorted.sort();
    assert_eq!(sorted, mine);
    assert!(text(&out, "xl/charts/style1.xml").contains(r#"id="201""#));
    assert!(text(&out, "xl/charts/colors1.xml").contains(r#"id="10""#));
    // Nor after the data changed, which its caches follow.
    book.set_input(sheet, "B2".parse().unwrap(), "11").unwrap();
    zcel_io::save(&book, sheet, &out).unwrap();
    assert_eq!(
        names(&out)
            .iter()
            .filter(|n| n.starts_with("xl/charts/"))
            .count(),
        4
    );
    assert!(text(&out, "xl/charts/chart1.xml").contains("<c:v>11</c:v>"));
}

#[test]
fn every_kind_survives_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let forms = ChartForm::ALL.map(|f| (f.name(), ChartChoice::from(f)));
    let combos = Combo::ALL.map(|c| (c.name(), ChartChoice::from(c)));
    for (name, kind) in forms.into_iter().chain(combos) {
        let mut book = sales();
        let chart = add_chart(&mut book, kind);
        let out = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save(&book, book.first_sheet(), &out).unwrap();
        let again = zcel_io::load(&out).unwrap().book;
        let read = charts(&again, again.first_sheet());
        let mut expected = chart.clone();
        if chart.chart_type() == Some(ChartType::Pie) {
            expected.value_axis = Default::default();
        }
        let mut kept = bare(&read[0]);
        // Up/down bars are written in the colours of the style.
        for (kept, expected) in kept.plots.iter_mut().zip(&expected.plots) {
            assert!(kept.lines.same_as(&expected.lines), "{name}");
            kept.lines = expected.lines.clone();
        }
        assert_eq!(kept, expected, "{name}");
        assert_eq!(read[0].series_forms(), chart.series_forms(), "{name}");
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

/// The chart parts a package holds, and the content types it lists for
/// charts.
fn chart_parts(path: &Path) -> (Vec<String>, usize) {
    let parts = names(path)
        .into_iter()
        .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
        .collect();
    let types = text(path, "[Content_Types].xml")
        .matches("drawingml.chart+xml")
        .count();
    (parts, types)
}

/// A new chart changed between two saves into the file the book came from
/// has its part rewritten; the part the first save wrote does not stay
/// behind. (A book not loaded from a package is written from scratch each
/// time, so it needs a file to start from.)
#[test]
fn a_new_chart_edited_between_saves_leaves_no_part_behind() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("twice.xlsx");
    std::fs::copy(corpus("charts.xlsx"), &out).unwrap();
    let mut book = zcel_io::load(&out).unwrap().book;
    let sheet = book.first_sheet();
    let (before, _) = chart_parts(&out);
    assert_eq!(before.len(), 2);
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(5, 1));
    let new = book
        .chart_from_range(sheet, range, ChartType::Column)
        .unwrap();
    let id = book
        .add_drawing(sheet, beside(), DrawingKind::Chart(Arc::new(new)), None)
        .unwrap();
    zcel_io::save(&book, sheet, &out).unwrap();
    assert_eq!(chart_parts(&out).0.len(), 3);

    let edit = |book: &mut Book, title: &str, kind: ChartType| {
        let drawing = book.drawings(sheet).find(|d| d.id == id).unwrap();
        let DrawingKind::Chart(chart) = &drawing.kind else {
            panic!("not a chart")
        };
        let mut chart = (**chart).clone();
        chart.set_title(title);
        chart.set_type(kind);
        assert!(book.set_chart(sheet, id, chart));
    };
    edit(&mut book, "Edited", ChartType::Line);
    zcel_io::save(&book, sheet, &out).unwrap();
    let (parts, types) = chart_parts(&out);
    assert_eq!((parts.len(), types), (3, 3), "{parts:?}");
    let rels = text(&out, "xl/drawings/_rels/drawing1.xml.rels");
    assert_eq!(rels.matches("relationships/chart\"").count(), 3, "{rels}");
    let again = zcel_io::load(&out).unwrap().book;
    let read = charts(&again, again.first_sheet());
    assert_eq!(read.len(), 3);
    assert_eq!(read[2].title_input(), "Edited");
    assert_eq!(read[2].chart_type(), Some(ChartType::Line));

    // Once more: still three.
    edit(&mut book, "Edited again", ChartType::Bar);
    zcel_io::save(&book, sheet, &out).unwrap();
    let (parts, types) = chart_parts(&out);
    assert_eq!((parts.len(), types), (3, 3), "{parts:?}");
    // The two charts from the file were not touched.
    for name in ["xl/charts/chart1.xml", "xl/charts/chart2.xml"] {
        assert_eq!(
            part(&out, name),
            part(&corpus("charts.xlsx"), name),
            "{name}"
        );
    }
}

/// A chart from the file, deleted, takes its part with it; the other
/// chart stays as it was.
#[test]
fn a_deleted_chart_takes_its_part_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("charts.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    assert_eq!(ids.len(), 2);
    book.remove_drawing(sheet, ids[1]).unwrap();
    let out = dir.path().join("deleted.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();

    assert_eq!(
        chart_parts(&out),
        (vec!["xl/charts/chart1.xml".to_owned()], 1)
    );
    assert_eq!(
        part(&out, "xl/charts/chart1.xml"),
        part(&source, "xl/charts/chart1.xml")
    );
    let rels = text(&out, "xl/drawings/_rels/drawing1.xml.rels");
    assert!(!rels.contains("chart2.xml"), "{rels}");
    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(charts(&again, again.first_sheet()).len(), 1);
}

/// A chart's series taken out and put in, its colours, line widths,
/// markers and axes, on a chart from a file: the part is patched in
/// place, saving again in the same session changes nothing more, and a
/// chart never saved writes them all from the book.
#[test]
fn series_colours_and_axes_edited_in_place_and_saved_again_unchanged() {
    use zcel_core::chart::{AxisField, AxisPart};
    let dir = tempfile::tempdir().unwrap();
    let mut book = sales();
    let sheet = book.first_sheet();
    add_chart(&mut book, ChartType::Line);
    let saved = dir.path().join("saved.xlsx");
    zcel_io::save(&book, sheet, &saved).unwrap();

    let mut book = zcel_io::load(&saved).unwrap().book;
    let id = book.drawings(sheet).next().unwrap().id;
    let mut chart = (*charts(&book, sheet)[0]).clone();
    assert!(chart.remove_series(0));
    let n = chart.add_series();
    chart
        .set_series_input(n, SeriesPart::Values, "=Sheet1!$B$2:$B$4")
        .unwrap();
    chart
        .set_series_input(n, SeriesPart::Name, "North again")
        .unwrap();
    assert!(chart.set_series_color(0, Some(0x123456)));
    assert!(chart.set_series_line_width(0, Some(3.)));
    assert!(chart.set_series_markers(n, true));
    for (field, input) in [
        (AxisField::Title, "Units"),
        (AxisField::Max, "60"),
        (AxisField::MajorUnit, "20"),
        (AxisField::Format, "#,##0"),
    ] {
        chart.set_axis_input(AxisPart::Value, field, input).unwrap();
    }
    chart
        .set_axis_input(AxisPart::Category, AxisField::Title, "Month")
        .unwrap();
    assert!(book.set_chart(sheet, id, chart.clone()));
    let out = dir.path().join("edited.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&saved)).unwrap();
    let xml = text(&out, "xl/charts/chart1.xml");
    for written in [
        r#"<c:idx val="1"/><c:order val="0"/>"#,
        r#"<c:idx val="0"/><c:order val="1"/>"#,
        // In the look of the line style it was written in.
        r#"<a:ln cap="rnd" w="38100"><a:solidFill><a:srgbClr val="123456"/></a:solidFill><a:round/></a:ln>"#,
        r#"<c:marker><c:symbol val="circle"/><c:size val="5"/></c:marker>"#,
        r#"<c:max val="60"/>"#,
        r##"<c:numFmt formatCode="#,##0" sourceLinked="0"/>"##,
        r#"<c:majorUnit val="20"/>"#,
        "<a:t>Units</a:t>",
        "<a:t>Month</a:t>",
    ] {
        assert!(xml.contains(written), "{written} in {xml}");
    }
    assert_eq!(xml.matches("<c:ser>").count(), 2);
    let read = zcel_io::load(&out).unwrap().book;
    let read = charts(&read, sheet);
    assert_eq!(bare(&read[0]), bare(&chart));

    // Saved again from the same book, nothing changes.
    let again = dir.path().join("again.xlsx");
    zcel_io::save_as(&book, sheet, &again, Some(&out)).unwrap();
    assert_eq!(text(&again, "xl/charts/chart1.xml"), xml);

    // The same edits on a chart never saved are written whole.
    let mut fresh = sales();
    add_chart(&mut fresh, ChartType::Line);
    let id = fresh.drawings(sheet).next().unwrap().id;
    let mut edited = bare(&chart);
    edited.accents = charts(&fresh, sheet)[0].accents;
    assert!(fresh.set_chart(sheet, id, edited.clone()));
    let new = dir.path().join("new.xlsx");
    zcel_io::save(&fresh, sheet, &new).unwrap();
    let read = zcel_io::load(&new).unwrap().book;
    assert_eq!(bare(&charts(&read, sheet)[0]), edited);
}

/// The title Excel gives a chart by itself is written as Excel writes it,
/// without words, and is one still when it is read.
#[test]
fn an_automatic_title_stays_automatic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("titled.xlsx");
    for kind in [ChartType::Column, ChartType::Pie] {
        let mut book = sales();
        let sheet = book.first_sheet();
        let made = add_chart(&mut book, kind);
        assert!(made.has_automatic_title());
        zcel_io::save(&book, sheet, &path).unwrap();
        let xml = text(&path, "xl/charts/chart1.xml");
        let title = xml.split_once("<c:title>").unwrap().1;
        let title = title.split_once("</c:title>").unwrap().0;
        assert!(!title.contains("<c:tx>"), "{title}");
        assert!(xml.contains(r#"<c:autoTitleDeleted val="0"/>"#));
        let again = zcel_io::load(&path).unwrap().book;
        let read = &charts(&again, again.first_sheet())[0];
        assert!(read.has_automatic_title());
        assert_eq!(read.title, made.title);
    }
}

/// A logarithmic axis, where the axes cross, where their labels are and
/// what a blank cell is drawn as: written with a new chart, patched in
/// one from a file, read back the same, and taken away again.
#[test]
fn how_axes_run_and_blanks_are_drawn_is_kept() {
    use zcel_core::chart::{AxisField, AxisPart, Blanks, Crossing, LabelSide};
    let dir = tempfile::tempdir().unwrap();
    let mut book = sales();
    let sheet = book.first_sheet();
    add_chart(&mut book, ChartType::Line);
    let plain = dir.path().join("plain.xlsx");
    zcel_io::save(&book, sheet, &plain).unwrap();

    let set = |chart: &mut Chart| {
        for (axis, field, input) in [
            (AxisPart::Value, AxisField::LogBase, "10"),
            // Where the category axis crosses the values, and the value
            // axis the categories.
            (AxisPart::Value, AxisField::Crossed, "5"),
            (AxisPart::Category, AxisField::Crossed, "max"),
        ] {
            chart.set_axis_input(axis, field, input).unwrap();
        }
        chart.blanks = Blanks::Joined;
    };
    let written = [
        r#"<c:logBase val="10"/>"#,
        r#"<c:crossesAt val="5"/>"#,
        r#"<c:crosses val="max"/>"#,
        r#"<c:dispBlanksAs val="span"/>"#,
    ];
    let check = |book: &Book, from: Option<&Path>, name: &str| {
        let out = dir.path().join(name);
        zcel_io::save_as(book, sheet, &out, from).unwrap();
        let xml = text(&out, "xl/charts/chart1.xml");
        for part in written {
            assert_eq!(xml.matches(part).count(), 1, "{part} in {xml}");
        }
        let read = zcel_io::load(&out).unwrap().book;
        let chart = charts(&read, sheet)[0].clone();
        assert_eq!(chart.value_axis.log, Some(10.));
        assert_eq!(chart.category_axis.crosses, Crossing::At(5.));
        assert_eq!(chart.value_axis.crosses, Crossing::Max);
        assert_eq!(chart.value_axis.labels, LabelSide::Near);
        assert_eq!(chart.blanks, Blanks::Joined);
        out
    };
    // In a chart never saved, and in one from a file.
    let id = book.drawings(sheet).next().unwrap().id;
    let mut chart = (*charts(&book, sheet)[0]).clone();
    set(&mut chart);
    assert!(book.set_chart(sheet, id, chart));
    check(&book, None, "new.xlsx");
    let mut book = zcel_io::load(&plain).unwrap().book;
    let id = book.drawings(sheet).next().unwrap().id;
    let was = (*charts(&book, sheet)[0]).clone();
    let mut chart = was.clone();
    set(&mut chart);
    assert!(book.set_chart(sheet, id, chart));
    let out = check(&book, Some(&plain), "patched.xlsx");

    // And back to an axis and gaps as they were.
    let mut book = zcel_io::load(&out).unwrap().book;
    let id = book.drawings(sheet).next().unwrap().id;
    let mut chart = (*charts(&book, sheet)[0]).clone();
    for (axis, field) in [
        (AxisPart::Value, AxisField::LogBase),
        (AxisPart::Value, AxisField::Crossed),
        (AxisPart::Category, AxisField::Crossed),
    ] {
        chart.set_axis_input(axis, field, "").unwrap();
    }
    chart.blanks = Blanks::Gap;
    assert!(book.set_chart(sheet, id, chart));
    let back = dir.path().join("back.xlsx");
    zcel_io::save_as(&book, sheet, &back, Some(&out)).unwrap();
    let xml = text(&back, "xl/charts/chart1.xml");
    assert!(!xml.contains("logBase") && !xml.contains("crossesAt"));
    let read = zcel_io::load(&back).unwrap().book;
    assert_eq!(bare(&charts(&read, sheet)[0]), bare(&was));
}
