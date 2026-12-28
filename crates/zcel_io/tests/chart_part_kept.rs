//! What a second change to a part of a chart does to what the first one
//! wrote: a label of its own look says what the others are told to say, a
//! trendline's label keeps its look with another number format, no line
//! stays no line. Each is made on a chart of Excel's
//! (`chart-part-options.xlsx`), saved and read again.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zcel_core::chart::{Chart, Dash, FormatEdit, Ink, LabelPos, Mark, Part, Trendline, layout};
use zcel_core::{Book, DrawingId, DrawingKind, SheetId};

const NAME: &str = "MinorUnitWas";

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

fn chart(book: &Book) -> (SheetId, DrawingId, Chart) {
    let sheet = book.sheet_by_name(NAME).unwrap();
    let drawing = book.drawings(sheet).next().unwrap();
    let DrawingKind::Chart(chart) = &drawing.kind else {
        panic!("a chart")
    };
    (sheet, drawing.id, (**chart).clone())
}

/// The chart changed by each of `steps`, saved and read after each: its
/// part of the file after the last, and the chart as it was before the
/// last save and as it is read after it.
fn saved(from: &Path, steps: &[&dyn Fn(&mut Chart)]) -> (String, Chart, Chart) {
    let dir = tempfile::tempdir().unwrap();
    let mut from = from.to_owned();
    let mut last = None;
    for (n, set) in steps.iter().enumerate() {
        let mut book = zcel_io::load(&from).unwrap().book;
        let (sheet, id, mut edited) = chart(&book);
        set(&mut edited);
        assert!(book.set_chart(sheet, id, edited.clone()));
        let path = dir.path().join(format!("{n}.xlsx"));
        zcel_io::save_as(&book, book.sheet_ids()[0], &path, Some(&from)).unwrap();
        let xml = part_xml(&path, book.sheet_index(sheet).unwrap());
        last = Some((xml, edited, chart(&zcel_io::load(&path).unwrap().book).2));
        from = path;
    }
    last.unwrap()
}

/// Excel's file with the part of the chart changed by `change`.
fn altered(change: impl Fn(String) -> String) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("altered.xlsx");
    let book = zcel_io::load(&source()).unwrap().book;
    let at = book.sheet_index(book.sheet_by_name(NAME).unwrap()).unwrap();
    let ours = format!("xl/charts/chart{}.xml", at + 1);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(source()).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        if name == ours {
            let was = String::from_utf8(bytes).unwrap();
            let now = change(was.clone());
            assert_ne!(now, was);
            bytes = now.into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    (dir, path)
}

fn marks(book: &Book, chart: &Chart) -> Vec<Mark> {
    let sheet = book.sheet_by_name(NAME).unwrap();
    let data = book.chart_data(sheet, chart);
    let measure =
        |text: &str, size: f32, _: zcel_core::chart::Face| text.chars().count() as f32 * size * 0.5;
    layout(chart, &data, (480., 288.), &measure)
}

fn count(xml: &str, what: &str) -> usize {
    xml.matches(what).count()
}

#[test]
fn a_label_in_a_look_of_its_own_says_what_the_others_do() {
    let labels = |c: &mut Chart, change: &dyn Fn(&mut zcel_core::chart::DataLabels)| {
        let series = &mut c.plots[0].series[0];
        let mut labels = series.labels().cloned().unwrap_or_default();
        change(&mut labels);
        series.set_labels(Some(labels));
    };
    let (xml, set, read) = saved(
        &source(),
        &[
            &|c| labels(c, &|l| l.value = true),
            &|c| {
                let one = Part::DataLabel {
                    series: 0,
                    point: 1,
                };
                assert!(c.format_part(one, &FormatEdit::Bold(true)));
            },
            &|c| {
                labels(c, &|l| {
                    l.category = true;
                    l.separator = Some("; ".into());
                    l.position = Some(LabelPos::InsideEnd);
                    l.format = Some("0.0".into());
                });
            },
        ],
    );
    // That of the point and that of the series.
    for what in [
        r#"<c:showCatName val="1"/>"#,
        "<c:separator>; </c:separator>",
        r#"<c:dLblPos val="inEnd"/>"#,
        r#"<c:numFmt formatCode="0.0" sourceLinked="0"/>"#,
    ] {
        assert_eq!(count(&xml, what), 2, "{what}\n{xml}");
    }
    assert_eq!(
        read.plots[0].series[0].labels(),
        set.plots[0].series[0].labels()
    );
}

fn trend(c: &mut Chart, change: impl Fn(&mut Trendline)) {
    let series = &mut c.plots[0].series[0];
    let mut lines = series.trendlines().to_vec();
    if lines.is_empty() {
        lines.push(Trendline::default());
    }
    change(&mut lines[0]);
    series.set_trendlines(lines);
}

const EQUATION: Part = Part::TrendlineLabel { series: 0, n: 0 };

#[test]
fn a_trendlines_label_keeps_its_look_with_another_number_format() {
    let (xml, _, read) = saved(
        &source(),
        &[
            &|c| {
                trend(c, |t| t.equation = true);
                assert!(c.format_part(EQUATION, &FormatEdit::Bold(true)));
                assert!(c.drop_part(
                    EQUATION,
                    (10., 10., 50., 20.),
                    (40., 30., 50., 20.),
                    (480., 288.)
                ));
            },
            &|c| trend(c, |t| t.format = Some("0.00".into())),
        ],
    );
    assert!(
        xml.contains(r#"<c:numFmt formatCode="0.00" sourceLinked="0"/>"#),
        "{xml}"
    );
    assert!(read.part_text(EQUATION).unwrap().face.bold);
    assert!(read.place(EQUATION).is_some());
}

#[test]
fn a_trendline_that_says_nothing_more_has_no_label() {
    let (xml, _, _) = saved(
        &source(),
        &[&|c| trend(c, |t| t.equation = true), &|c| {
            trend(c, |t| t.equation = false)
        }],
    );
    assert_eq!(count(&xml, "<c:trendline>"), 1);
    assert_eq!(count(&xml, "trendlineLbl"), 0, "{xml}");
}

#[test]
fn gridlines_with_no_line_stay_without() {
    let grid = Part::Gridlines {
        axis: 1,
        minor: false,
    };
    let none: &dyn Fn(&mut Chart) = &|c| assert!(c.format_part(grid, &FormatEdit::Line(None)));
    let (_, set, read) = saved(&source(), &[none]);
    assert_eq!(set.part_surface(grid).unwrap().line, None);
    assert_eq!(read.part_surface(grid).unwrap().line, None);
    // Nothing is drawn of them, not even in the colour of the ground.
    let book = zcel_io::load(&source()).unwrap().book;
    let lines = |c: &Chart| {
        let across = |m: &&Mark| {
            matches!(m, Mark::Line { points, .. }
            if points.len() == 2 && points[0].1 == points[1].1 && points[1].0 - points[0].0 > 200.)
        };
        marks(&book, c).iter().filter(across).count()
    };
    assert_eq!(
        lines(&chart(&book).2) - lines(&read),
        lines(&chart(&book).2) - 1
    );
    assert_eq!(lines(&set), lines(&read));
    // With a weight they are lines again, black as in the file.
    let (_, set, read) = saved(
        &source(),
        &[none, &|c| {
            assert!(c.format_part(grid, &FormatEdit::Weight(3.)));
        }],
    );
    for c in [set, read] {
        let line = c.part_surface(grid).unwrap().line.unwrap();
        assert_eq!((line.shade.rgb, line.shade.alpha, line.width), (0, 1., 4.));
    }
}

#[test]
fn an_outline_taken_away_and_then_given_a_weight_is_one() {
    for part in [Part::PlotArea, Part::Legend] {
        let (_, set, read) = saved(
            &source(),
            &[&|c| {
                assert!(c.format_part(part, &FormatEdit::Line(None)));
                assert!(c.format_part(part, &FormatEdit::Weight(3.)));
                assert!(c.format_part(part, &FormatEdit::Dash(Dash::Dash)));
            }],
        );
        assert!(set.part_surface(part).unwrap().line.is_some());
        assert_eq!(read.part_surface(part), set.part_surface(part), "{part:?}");
    }
}

#[test]
fn a_title_whose_text_says_nothing_of_its_look_takes_one() {
    for text in [
        "<a:p><a:r><a:t>Sales</a:t></a:r></a:p>",
        r#"<a:p><a:pPr algn="l"/><a:r><a:t>Sales</a:t></a:r></a:p>"#,
        r#"<a:p><a:pPr algn="l"/><a:r><a:rPr lang="en-US"/><a:t>Sa</a:t></a:r><a:r><a:t>les</a:t></a:r></a:p>"#,
    ] {
        let (_dir, path) = altered(|xml| {
            let from = xml.find("<c:title>").unwrap();
            let to = xml.find("</c:title>").unwrap();
            let title = format!(
                r#"<c:title><c:tx><c:rich><a:bodyPr/>{text}</c:rich></c:tx><c:overlay val="0"/>"#
            );
            format!("{}{title}{}", &xml[..from], &xml[to..])
        });
        let (xml, _, read) = saved(
            &path,
            &[&|c| {
                assert!(c.format_part(Part::Title, &FormatEdit::Bold(true)));
                assert!(c.format_part(Part::Title, &FormatEdit::Color(Ink::rgb(0xFF_0000))));
            }],
        );
        let title = read.part_text(Part::Title).unwrap();
        assert!(title.face.bold && title.color == 0xFF_0000, "{text}\n{xml}");
        let title = &xml[xml.find("<c:title>").unwrap()..xml.find("</c:title>").unwrap()];
        assert_eq!(count(title, "<a:pPr"), 1, "{title}");
        assert!(count(title, r#"<a:defRPr b="1">"#) == 1, "{title}");
    }
}

/// Numbers no chart has, in the places a chart's part has numbers.
#[test]
fn numbers_out_of_all_measure_are_laid_out_at_once() {
    let book = zcel_io::load(&source()).unwrap().book;
    for wild in ["1e30", "1e300", "-1e300", "NaN", "inf", "0", "-5"] {
        for (what, layout) in [("place", true), ("line", false)] {
            let (_dir, path) = altered(|xml| {
                let xml = if layout {
                    let wild = format!(
                        concat!(
                            r#"<c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/>"#,
                            r#"<c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/>"#,
                            r#"<c:y val="0.1"/><c:w val="{w}"/><c:h val="{w}"/>"#,
                            "</c:manualLayout></c:layout>"
                        ),
                        w = wild
                    );
                    xml.replacen("<c:plotArea><c:layout/>", &wild, 1)
                } else {
                    xml.replace(r#"<a:ln w="9525""#, &format!(r#"<a:ln w="{wild}""#))
                };
                xml.replace("<a:round/>", r#"<a:prstDash val="sysDot"/><a:round/>"#)
            });
            let started = std::time::Instant::now();
            let (_, _, read) = chart(&zcel_io::load(&path).unwrap().book);
            let marks = marks(&book, &read);
            assert!(started.elapsed().as_secs() < 20, "{what} {wild}");
            assert!(marks.len() < 200_000, "{what} {wild}: {}", marks.len());
            for mark in &marks {
                if let Mark::Line { points, width, .. } = mark {
                    let fine = |p: &(f32, f32)| p.0.is_finite() && p.1.is_finite();
                    assert!(width.is_finite() && *width >= 0., "{what} {wild}: {mark:?}");
                    assert!(points.iter().all(fine), "{what} {wild}: {mark:?}");
                }
            }
        }
    }
}
