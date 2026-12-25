//! The kinds of chart Excel brought in 2016 (waterfall, funnel,
//! histogram, Pareto, box and whisker, treemap, sunburst): Excel's own,
//! of `tests/fixtures/excel-oracle/chart-ex.xlsx` (made by
//! `tools/oracle/windows/make-chart-ex.ps1`), read, laid out where Excel
//! drew them and saved, and new ones written as Excel writes them.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zcel_core::chart::Face;

use zcel_core::chart::{
    self, Bins, BoxOptions, Chart, ChartForm, ChartType, Extended, LegendPos, Mark, ParentLabels,
    PlotKind,
};
use zcel_core::{Anchor, Book, CellRange, CellRef, DrawingId, DrawingKind, Follows, Marker};
use zcel_core::{SheetId, chart::Source};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-ex.xlsx")
}

fn parts(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|n| {
            let mut file = zip.by_index(n).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (file.name().unwrap().to_string(), bytes)
        })
        .collect()
}

fn text(path: &Path, name: &str) -> String {
    let part = parts(path).into_iter().find(|(n, _)| n == name);
    String::from_utf8(part.unwrap_or_else(|| panic!("no {name}")).1).unwrap()
}

fn chart(book: &Book, sheet: SheetId) -> (DrawingId, Chart) {
    book.drawings(sheet)
        .find_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, Chart::clone(c))),
            _ => None,
        })
        .unwrap()
}

fn kind(chart: &Chart) -> &Extended {
    match &chart.plots[0].kind {
        PlotKind::Extended(kind) => kind,
        other => panic!("{other:?}"),
    }
}

fn formula(source: &Option<Source>) -> Option<&str> {
    source.as_ref()?.formula.as_deref()
}

#[test]
fn excels_charts_are_read() {
    let loaded = zcel_io::load(&fixture()).unwrap();
    // Nothing is left out, the shapes for older programs neither.
    assert_eq!(loaded.report.summary(), None);
    let book = loaded.book;
    let on = |name: &str| chart(&book, book.sheet_by_name(name).unwrap()).1;

    let flow = on("WaterfallTotals");
    assert_eq!(
        *kind(&flow),
        Extended::Waterfall {
            totals: vec![0, 4],
            connectors: true
        }
    );
    let series = &flow.plots[0].series[0];
    // Excel names what it reads: the names are looked through.
    assert_eq!(
        formula(&series.categories),
        Some("WaterfallTotals!$A$2:$A$6")
    );
    assert_eq!(formula(&series.values), Some("WaterfallTotals!$B$2:$B$6"));
    assert_eq!(formula(&series.name), Some("WaterfallTotals!$B$1"));
    assert_eq!(flow.legend, Some(LegendPos::Top));
    assert!(flow.value_axis.gridlines && !flow.value_axis.deleted);
    assert!(series.labels().unwrap().value);

    let funnel = on("Funnel");
    assert_eq!(*kind(&funnel), Extended::Funnel);
    assert_eq!(funnel.legend, None);

    let bins = |name: &str| match kind(&on(name)) {
        Extended::Histogram { bins, pareto } => (bins.clone(), *pareto),
        other => panic!("{other:?}"),
    };
    let auto = Bins::default();
    assert_eq!(bins("Histogram"), (auto.clone(), false));
    let wide = Bins {
        width: Some(7.5),
        ..auto.clone()
    };
    assert_eq!(bins("HistogramWidth"), (wide, false));
    let counted = Bins {
        count: Some(6),
        ..auto.clone()
    };
    assert_eq!(bins("HistogramCount"), (counted, false));
    let ends = Bins {
        width: Some(10.),
        underflow: Some(20.),
        overflow: Some(50.),
        ..auto.clone()
    };
    assert_eq!(bins("HistogramEnds"), (ends, false));
    let left = Bins {
        closed_left: true,
        ..auto.clone()
    };
    assert_eq!(bins("HistogramMinus"), (left, false));
    let words = Bins {
        by_category: true,
        ..auto.clone()
    };
    assert_eq!(bins("Pareto"), (words, true));
    assert_eq!(bins("ParetoNumbers"), (auto, true));

    let boxes = on("BoxInclusive");
    assert_eq!(
        *kind(&boxes),
        Extended::BoxWhisker(BoxOptions {
            inclusive: true,
            mean_line: true,
            mean_marker: true,
            inner_points: true,
            outliers: true,
        })
    );
    assert_eq!(boxes.plots[0].series.len(), 2);

    let parents = |name: &str| match kind(&on(name)) {
        Extended::Treemap { parents } => *parents,
        other => panic!("{other:?}"),
    };
    assert_eq!(parents("Treemap"), ParentLabels::Overlapping);
    assert_eq!(parents("TreemapBanner"), ParentLabels::Banner);
    assert_eq!(parents("TreemapNone"), ParentLabels::None);
    let rings = on("Sunburst");
    assert_eq!(*kind(&rings), Extended::Sunburst);
    assert_eq!(
        formula(&rings.plots[0].series[0].categories),
        Some("Sunburst!$A$2:$C$9")
    );
}

/// The blocks of colour a chart is drawn with, at the size it has in the
/// fixture, from the top.
fn blocks(name: &str, size: (f32, f32)) -> Vec<(f32, f32, f32, f32, u32)> {
    let book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.sheet_by_name(name).unwrap();
    let chart = chart(&book, sheet).1;
    // Calibri's digits; near enough for its letters.
    let measure = |t: &str, size: f32, _: Face| t.chars().count() as f32 * size * 0.507;
    chart::layout(&chart, &book.chart_data(sheet, &chart), size, &measure)
        .into_iter()
        .filter_map(|m| match m {
            Mark::Rect {
                x,
                y,
                w,
                h,
                fill: Some(fill),
                ..
            } if w > 20. && w < size.0 * 0.95 && fill != 0xFFFFFF => {
                Some((x, y, x + w, y + h, fill))
            }
            _ => None,
        })
        .collect()
}

/// Where Excel draws blocks of colour, measured on the pictures it
/// exports of the fixture's charts: left, top, right, bottom.
#[test]
fn blocks_lie_where_excel_draws_them() {
    type Block = (f32, f32, f32, f32, u32);
    let (blue, orange, grey) = (0x4472C4, 0xED7D31, 0xA5A5A5);
    let excel: [(&str, &[Block]); 5] = [
        (
            "Waterfall",
            &[
                (54.3, 217.1, 133.7, 353.1, blue),
                (173.7, 162.9, 253.1, 216.6, blue),
                (293.1, 162.9, 372.6, 203.4, orange),
                (412.6, 204.0, 491.4, 230.3, orange),
                (532.0, 108.6, 610.9, 230.3, blue),
            ],
        ),
        (
            "Histogram",
            &[
                (28.6, 73.7, 228.6, 353.1, blue),
                (229.1, 105.1, 429.1, 353.1, blue),
                (429.7, 260.6, 630.3, 353.1, blue),
            ],
        ),
        (
            "Funnel",
            &[
                (51.4, 38.9, 630.9, 102.3, blue),
                (156.0, 106.3, 526.9, 169.7, blue),
                (237.1, 174.3, 445.1, 237.7, blue),
                (289.1, 241.7, 393.1, 305.1, blue),
                (306.9, 309.7, 376.0, 373.1, blue),
            ],
        ),
        (
            "Treemap",
            &[
                (8.6, 74.9, 222.9, 288.6, orange),
                (224.6, 74.9, 312.0, 375.4, orange),
                (313.7, 74.9, 481.1, 284.6, blue),
                (482.9, 74.9, 557.7, 284.6, blue),
                (559.4, 74.9, 631.4, 266.9, grey),
                (559.4, 268.6, 631.4, 375.4, grey),
                (313.7, 286.3, 557.7, 375.4, blue),
                (8.6, 290.3, 222.9, 375.4, orange),
            ],
        ),
        (
            "TreemapBanner",
            &[
                (8.6, 99.4, 153.1, 311.4, blue),
                (154.9, 99.4, 260.0, 311.4, blue),
                (261.7, 99.4, 421.1, 333.7, grey),
                (422.9, 99.4, 533.7, 273.1, 0xFFC000),
                (535.4, 99.4, 631.4, 212.0, orange),
                (535.4, 213.7, 631.4, 300.0, orange),
                (422.9, 274.9, 533.7, 300.0, 0xFFC000),
                (8.6, 313.1, 260.0, 375.4, blue),
                (422.9, 326.3, 631.4, 375.4, 0x5B9BD5),
                (261.7, 335.4, 421.1, 375.4, grey),
            ],
        ),
    ];
    for (name, excel) in excel {
        let mine = blocks(name, (640., 384.));
        for block in excel {
            let near = |a: f32, b: f32| (a - b).abs() < 3.;
            assert!(
                mine.iter().any(|m| near(m.0, block.0)
                    && near(m.1, block.1)
                    && near(m.2, block.2)
                    && near(m.3, block.3)
                    && m.4 == block.4),
                "{name}: {block:?} is not in {mine:#?}"
            );
        }
    }
}

#[test]
fn saved_as_they_were_the_parts_keep_every_byte() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("same.xlsx");
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    // A cell the first chart reads: these parts hold no caches.
    book.set_input(sheet, "B3".parse().unwrap(), "44").unwrap();
    zcel_io::save_as(&book, sheet, &out, Some(&fixture())).unwrap();
    let after = parts(&out);
    let mut charts = 0;
    for (name, bytes) in parts(&fixture()) {
        if name.starts_with("xl/charts/") || name.starts_with("xl/drawings/") {
            charts += usize::from(name.starts_with("xl/charts/chartEx"));
            let kept = after.iter().find(|(n, _)| *n == name);
            assert!(kept.is_some_and(|(_, b)| *b == bytes), "{name}");
        }
    }
    assert_eq!(charts, 27);
}

/// Every chart of the fixture given a title, a legend and a colour, and
/// some of the options of its kind.
fn changed() -> Book {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    for sheet in book.sheet_ids() {
        let (id, mut chart) = chart(&book, sheet);
        chart.set_title("Changed & retitled");
        chart.legend = Some(LegendPos::Right);
        chart.plots[0].series[0].fill = Some(0x336699);
        chart.plots[0].series[0].point_fills = vec![(1, 0x993366)];
        if let PlotKind::Extended(kind) = &mut chart.plots[0].kind {
            match kind {
                Extended::Waterfall { totals, connectors } => {
                    *totals = vec![2];
                    *connectors = false;
                }
                Extended::Histogram { bins, .. } if !bins.by_category => {
                    *bins = Bins {
                        count: Some(4),
                        ..Bins::default()
                    };
                }
                Extended::BoxWhisker(options) => options.mean_line = true,
                Extended::Treemap { parents } => *parents = ParentLabels::Banner,
                Extended::Histogram { .. } | Extended::Funnel | Extended::Sunburst => {}
            }
        }
        assert!(book.set_chart(sheet, id, chart));
    }
    book
}

#[test]
fn a_changed_chart_keeps_what_zcel_does_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("changed.xlsx");
    let book = changed();
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&fixture())).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    for (before, after) in book.sheet_ids().into_iter().zip(again.sheet_ids()) {
        let name = book.sheet_name(before);
        let (was, is) = (chart(&book, before).1, chart(&again, after).1);
        assert_eq!(kind(&was), kind(&is), "{name}");
        assert_eq!(is.title.unwrap().input(), "Changed & retitled");
        assert_eq!(is.legend, Some(LegendPos::Right));
        let series = &is.plots[0].series[0];
        assert_eq!(series.fill, Some(0x336699));
        assert_eq!(series.point_fills, [(1, 0x993366)]);
        assert_eq!(
            series.values.as_ref().map(Source::input),
            was.plots[0].series[0].values.as_ref().map(Source::input)
        );
    }
    let ids = |path: &Path| -> Vec<String> {
        let xml = text(path, "xl/charts/chartEx1.xml");
        xml.split("uniqueId=\"")
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ids(&out), ids(&fixture()));
    // Nor does a second save change a thing.
    let twice = dir.path().join("twice.xlsx");
    zcel_io::save_as(&again, again.first_sheet(), &twice, Some(&out)).unwrap();
    let (once, twice) = (parts(&out), parts(&twice));
    for (name, bytes) in once.iter().filter(|(n, _)| n.starts_with("xl/charts/")) {
        assert!(twice.iter().any(|(n, b)| n == name && b == bytes), "{name}");
    }
}

fn sales() -> Book {
    let mut book = Book::new();
    let s = book.first_sheet();
    for (r, row) in [
        ["Region", "City", "Sales", "Costs"],
        ["North", "Oslo", "12", "5"],
        ["North", "Bergen", "7", "9"],
        ["South", "Rome", "15", "11"],
        ["South", "Naples", "4", "6"],
    ]
    .into_iter()
    .enumerate()
    {
        for (c, cell) in row.into_iter().enumerate() {
            book.set_input(s, CellRef::new(r as u32, c as u32), cell)
                .unwrap();
        }
    }
    book
}

const FORMS: [ChartForm; 7] = [
    ChartForm::Treemap,
    ChartForm::Sunburst,
    ChartForm::Histogram,
    ChartForm::Pareto,
    ChartForm::BoxWhisker,
    ChartForm::Waterfall,
    ChartForm::Funnel,
];

fn below(row: u32) -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(5, 0, row, 0),
        to: Marker::new(12, 0, row + 15, 0),
        follows: Follows::MoveAndSize,
        size: None,
    }
}

/// A book with a new chart of each form, one under another.
fn made() -> Book {
    let mut book = sales();
    let s = book.first_sheet();
    for (n, form) in FORMS.into_iter().enumerate() {
        let range = CellRange::new(CellRef::new(0, 1), CellRef::new(4, 2));
        let deep = CellRange::new(CellRef::new(0, 0), CellRef::new(4, 2));
        let tree = matches!(form, ChartForm::Treemap | ChartForm::Sunburst);
        let range = if tree { deep } else { range };
        let chart = book.chart_from_range(s, range, form).unwrap();
        let chart = zcel_io::chart_in_its_style(&chart, &book, s);
        let kind = DrawingKind::Chart(Arc::new(chart));
        book.add_drawing(s, below(16 * n as u32), kind, None)
            .unwrap();
    }
    book
}

#[test]
fn new_charts_are_written_as_excel_writes_them() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("made.xlsx");
    let book = made();
    let s = book.first_sheet();
    zcel_io::save(&book, s, &out).unwrap();

    let types = text(&out, "[Content_Types].xml");
    let rels = text(&out, "xl/drawings/_rels/drawing1.xml.rels");
    let drawing = text(&out, "xl/drawings/drawing1.xml");
    for n in 1..=7 {
        assert!(types.contains(&format!(
            r#"PartName="/xl/charts/chartEx{n}.xml" ContentType="application/vnd.ms-office.chartex+xml""#
        )));
        assert!(rels.contains(&format!("chartEx{n}.xml")));
        // Excel opens none without its style and its colours.
        let own = text(&out, &format!("xl/charts/_rels/chartEx{n}.xml.rels"));
        assert!(own.contains("/chartStyle") && own.contains("/chartColorStyle"));
    }
    assert_eq!(drawing.matches(r#"Requires="cx1""#).count(), 6);
    assert_eq!(drawing.matches(r#"Requires="cx2""#).count(), 1);

    // Excel's style for each, and its layout.
    for (n, (style, layout)) in [
        (410, "treemap"),
        (381, "sunburst"),
        (366, "clusteredColumn"),
        (366, "paretoLine"),
        (406, "boxWhisker"),
        (395, "waterfall"),
        (419, "funnel"),
    ]
    .into_iter()
    .enumerate()
    {
        let n = n + 1;
        let xml = text(&out, &format!("xl/charts/chartEx{n}.xml"));
        assert!(xml.contains(&format!(r#"layoutId="{layout}""#)), "{xml}");
        let part = text(&out, &format!("xl/charts/style{n}.xml"));
        assert!(part.contains(&format!(r#"id="{style}""#)), "{layout}");
    }
    let tree = text(&out, "xl/charts/chartEx1.xml");
    assert!(tree.contains(
        r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$2:$B$5</cx:f></cx:strDim><cx:numDim type="size"><cx:f>Sheet1!$C$2:$C$5</cx:f></cx:numDim>"#
    ));

    let again = zcel_io::load(&out).unwrap().book;
    let read: Vec<Arc<Chart>> = again
        .drawings(again.first_sheet())
        .map(|d| match &d.kind {
            DrawingKind::Chart(c) => c.clone(),
            _ => panic!("a chart"),
        })
        .collect();
    let new: Vec<Arc<Chart>> = book
        .drawings(s)
        .map(|d| match &d.kind {
            DrawingKind::Chart(c) => c.clone(),
            _ => panic!("a chart"),
        })
        .collect();
    assert_eq!(read.len(), 7);
    let measure = |t: &str, size: f32, _: Face| t.chars().count() as f32 * size * 0.507;
    for (read, new) in read.iter().zip(&new) {
        assert_eq!(kind(read), kind(new));
        assert_eq!(
            again.chart_data(s, read),
            book.chart_data(s, new),
            "{:?}",
            kind(new)
        );
        // It looks the same once it is opened again.
        let marks = |book: &Book, c: &Chart| {
            chart::layout(c, &book.chart_data(s, c), (480., 288.), &measure)
        };
        assert_eq!(marks(&again, read), marks(&book, new), "{:?}", kind(new));
    }
}

/// Leading columns of words are all categories, as Excel takes them: bars
/// are named by the last, and a Pareto chart sums by the first.
#[test]
fn every_leading_column_of_words_is_a_category() {
    let book = sales();
    let s = book.first_sheet();
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(4, 2));
    for form in FORMS {
        let chart = book.chart_from_range(s, range, form).unwrap();
        let [series] = chart.plots[0].series.as_slice() else {
            panic!("{form:?}: {:?}", chart.plots[0].series)
        };
        assert_eq!(formula(&series.values), Some("Sheet1!$C$2:$C$5"));
        if form != ChartForm::Histogram {
            assert_eq!(formula(&series.categories), Some("Sheet1!$A$2:$B$5"));
        }
    }
    let texts = |form| -> Vec<String> {
        let chart = book.chart_from_range(s, range, form).unwrap();
        let measure = |t: &str, size: f32, _: Face| t.chars().count() as f32 * size * 0.507;
        chart::layout(&chart, &book.chart_data(s, &chart), (480., 288.), &measure)
            .into_iter()
            .filter_map(|m| match m {
                Mark::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    };
    let has = |texts: &[String], what: &str| texts.iter().any(|t| t == what);
    let (pareto, waterfall) = (texts(ChartForm::Pareto), texts(ChartForm::Waterfall));
    assert!(has(&pareto, "North") && !has(&pareto, "Oslo"));
    assert!(has(&waterfall, "Oslo") && !has(&waterfall, "North"));
}

/// A chart made one of these kinds, or one of these made another, moves
/// to a part of the other sort and leaves none behind.
#[test]
fn a_chart_changes_between_the_sorts_of_part() {
    let dir = tempfile::tempdir().unwrap();
    let charts = |path: &Path| -> Vec<String> {
        let mut names: Vec<String> = parts(path)
            .into_iter()
            .map(|(n, _)| n)
            .filter(|n| n.starts_with("xl/charts/chart"))
            .collect();
        names.sort();
        names
    };
    let mut book = sales();
    let s = book.first_sheet();
    let range = CellRange::new(CellRef::new(0, 1), CellRef::new(4, 2));
    let column = book.chart_from_range(s, range, ChartType::Column).unwrap();
    book.add_drawing(s, below(1), DrawingKind::Chart(Arc::new(column)), None)
        .unwrap();
    let first = dir.path().join("column.xlsx");
    zcel_io::save(&book, s, &first).unwrap();
    assert_eq!(charts(&first), ["xl/charts/chart1.xml"]);

    let mut from = first;
    for (n, (form, part)) in [
        (ChartForm::Waterfall, "xl/charts/chartEx1.xml"),
        (ChartForm::Sunburst, "xl/charts/chartEx1.xml"),
        (ChartForm::from(ChartType::Line), "xl/charts/chart1.xml"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut book = zcel_io::load(&from).unwrap().book;
        let (id, mut chart) = chart(&book, s);
        chart.set_form(form);
        assert!(book.set_chart(s, id, chart));
        let out = dir.path().join(format!("{n}.xlsx"));
        zcel_io::save_as(&book, s, &out, Some(&from)).unwrap();
        assert_eq!(charts(&out), [part], "{form:?}");
        let again = zcel_io::load(&out).unwrap().book;
        let read = self::chart(&again, s).1;
        assert_eq!(read.chart_type(), Some(form.chart_type()));
        assert_eq!(
            formula(&read.plots[0].series[0].values),
            Some("Sheet1!$C$2:$C$5")
        );
        from = out;
    }
}

#[test]
fn a_copied_sheet_takes_its_chart_along() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("copied.xlsx");
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.sheet_by_name("Treemap").unwrap();
    let copy = book.duplicate_sheet(sheet).unwrap();
    zcel_io::save_as(&book, copy, &out, Some(&fixture())).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    let copy = again.sheet_by_name("Treemap (2)").unwrap();
    let read = chart(&again, copy).1;
    assert_eq!(
        formula(&read.plots[0].series[0].values),
        Some("'Treemap (2)'!$D$2:$D$9")
    );
    assert_eq!(
        chart(&again, again.sheet_by_name("Treemap").unwrap())
            .1
            .plots[0]
            .series[0]
            .values
            .as_ref()
            .and_then(|v| v.formula.as_deref()),
        Some("Treemap!$D$2:$D$9")
    );
}

/// Files for Excel to open (`open-check.ps1`), in `ZCEL_ORACLE_DIR`.
#[test]
#[ignore = "writes files for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let book = made();
    zcel_io::save(&book, book.first_sheet(), &out.join("chart-ex-made.xlsx")).unwrap();
    let book = changed();
    let path = out.join("chart-ex-changed.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&fixture())).unwrap();
}

/// Beside each chart, for programs that do not know its kind, the file has
/// a shape saying so: it is no drawing of the sheet, nothing left out, and
/// stays in the file through an edit and in a copy.
#[test]
fn the_shape_for_older_programs_is_kept_and_not_shown() {
    let loaded = zcel_io::load(&fixture()).unwrap();
    assert_eq!(loaded.report.summary(), None);
    let mut book = loaded.book;
    let sheets = book.sheet_ids();
    let mut charts = 0;
    for sheet in &sheets {
        let kinds: Vec<bool> = book
            .drawings(*sheet)
            .map(|d| matches!(d.kind, DrawingKind::Chart(_)))
            .collect();
        assert!(kinds.len() <= 1 && kinds.iter().all(|chart| *chart));
        charts += kinds.len();
    }
    let sheet = book.sheet_by_name("Funnel").unwrap();
    let (id, mut edited) = chart(&book, sheet);
    edited.set_title("Changed");
    assert!(book.set_chart(sheet, id, edited));
    book.duplicate_sheet(sheet).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("edited.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&fixture())).unwrap();
    let drawings: Vec<String> = parts(&out)
        .into_iter()
        .filter(|(name, _)| name.starts_with("xl/drawings/drawing"))
        .map(|(_, part)| String::from_utf8(part).unwrap())
        .collect();
    assert_eq!(drawings.len(), charts + 1);
    for part in &drawings {
        let choice = part.find("<mc:Choice").expect("the chart");
        let fallback = part.find("<mc:Fallback>").expect("the shape");
        assert!(part[choice..fallback].contains("cx:chart"));
        assert!(part[fallback..].contains("<xdr:sp "));
    }
    let again = zcel_io::load(&out).unwrap();
    assert_eq!(again.report.summary(), None);
}

/// Each of Quick Layout's layouts comes back from a file as it was set, on
/// a new chart and on one of Excel's.
#[test]
fn layouts_are_kept_by_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("laid.xlsx");
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let mut all = Vec::new();
    for sheet in book.sheet_ids() {
        let Some((id, first)) = book.drawings(sheet).find_map(|d| match &d.kind {
            DrawingKind::Chart(c) => Some((d.id, Chart::clone(c))),
            _ => None,
        }) else {
            continue;
        };
        for n in 1..=first.layout_count() {
            let mut chart = first.clone();
            assert!(chart.apply_layout(n));
            let id = match n {
                1 => id,
                _ => {
                    let anchor = book.drawing(sheet, id).unwrap().anchor;
                    let kind = DrawingKind::Chart(Arc::new(chart.clone()));
                    book.add_drawing(sheet, anchor, kind, None).unwrap()
                }
            };
            book.set_chart(sheet, id, chart.clone());
            all.push((sheet, n, chart));
        }
    }
    assert!(all.len() > 40);
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&fixture())).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    for (sheet, n, chart) in all {
        let name = book.sheet_name(sheet);
        let found = again
            .drawings(again.sheet_by_name(name).unwrap())
            .filter_map(|d| match &d.kind {
                DrawingKind::Chart(c) => Some(Chart::clone(c)),
                _ => None,
            })
            .nth(n - 1)
            .unwrap();
        let says = |c: &Chart| {
            let labels = c.plots[0].series[0]
                .labels()
                .map(|l| (l.value, l.category, l.position));
            let axis = |a: &chart::AxisOptions| {
                let ticks = a.ticks.filter(|t| *t != chart::TickMark::None);
                (
                    a.deleted,
                    a.gridlines,
                    a.minor_gridlines,
                    ticks,
                    a.title.is_some(),
                )
            };
            let gap = c.category_axis.gap.unwrap_or(kind(c).gap());
            (
                (c.auto_title_deleted, c.legend, kind(c).clone(), gap),
                labels,
                axis(&c.category_axis),
                axis(&c.value_axis),
            )
        };
        let (was, now) = (says(&chart), says(&found));
        assert_eq!((&now.0, now.2), (&was.0, was.2), "{name} {n}");
        if kind(&chart).has_value_axis() {
            assert_eq!(now.3, was.3, "{name} {n}");
        }
        // One without a place of its own comes back at its kind's.
        let labels = |l: Option<(bool, bool, Option<_>)>| l.map(|l| (l.0, l.1));
        assert_eq!(labels(now.1), labels(was.1), "{name} {n}");
        if let Some((_, _, Some(place))) = was.1 {
            assert_eq!(now.1.unwrap().2, Some(place), "{name} {n}");
        }
    }
}
