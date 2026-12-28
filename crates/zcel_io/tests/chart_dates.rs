//! Charts over dates as Excel draws them: which labels their axis has and
//! how they are turned, and where the columns are.
//! `tools/oracle/windows/make-chart-dates.ps1` made `chart-dates.xlsx` and
//! wrote what Excel shows of it to `chart-dates.txt`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zcel_core::chart::{AxisKind, Chart, DateUnit, Face, Mark, layout};
use zcel_core::{Book, DrawingKind, SheetId};

fn fixture(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle");
    dir.join(name)
}

fn chart(book: &Book, name: &str) -> (SheetId, Chart) {
    let sheet = book.sheet_by_name(name).unwrap();
    let DrawingKind::Chart(chart) = &book.drawings(sheet).next().unwrap().kind else {
        panic!("a chart")
    };
    (sheet, (**chart).clone())
}

/// About as wide as the letters of Excel's own font are.
fn measure(text: &str, size: f32, _: Face) -> f32 {
    let wide = |c: char| match c {
        '0'..='9' => 0.507,
        '/' => 0.327,
        ' ' | '-' | '.' | ',' | 'i' | 'l' => 0.28,
        _ => 0.5,
    };
    text.chars().map(wide).sum::<f32>() * size
}

fn drawn(book: &Book, name: &str) -> Vec<Mark> {
    let (sheet, chart) = chart(book, name);
    let data = book.chart_data(sheet, &chart);
    layout(&chart, &data, (480., 288.), &measure)
}

/// The labels of the dates, from the start of the axis, each with its turn.
fn labels(marks: &[Mark], beside: bool) -> Vec<String> {
    let mut found: Vec<(f32, String)> = Vec::new();
    for mark in marks {
        let (x, y, text, turn) = match mark {
            Mark::Text { x, y, text, .. } => (*x, *y, text, 0.),
            Mark::Turned {
                x,
                y,
                text,
                degrees,
                ..
            } => (*x, *y, text, *degrees),
            _ => continue,
        };
        if text.contains('/') || text.contains("-2") {
            found.push((if beside { -y } else { x }, format!("{text}@{turn}")));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|f| f.1).collect()
}

/// Where the plot starts and ends, by the gridlines of its values.
fn plot(marks: &[Mark], beside: bool) -> (f32, f32) {
    let ends = marks.iter().filter_map(|m| match m {
        Mark::Line { points, .. } if points.len() == 2 => {
            let ends = [0, 1].map(|n| if beside { points[n].1 } else { points[n].0 });
            Some((ends[0].min(ends[1]), ends[0].max(ends[1])))
        }
        _ => None,
    });
    ends.max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        .unwrap()
}

/// The middles of the columns as shares of the way along the plot.
fn middles(marks: &[Mark], beside: bool) -> Vec<f32> {
    let (from, to) = plot(marks, beside);
    let column = |m: &Mark| match m {
        Mark::Rect {
            x,
            y,
            w,
            h,
            fill: Some(0x0015_6082),
            ..
        } => Some(if beside { y + h / 2. } else { x + w / 2. }),
        _ => None,
    };
    let mut out: Vec<f32> = marks
        .iter()
        .filter_map(column)
        .map(|at| (at - from) / (to - from))
        .collect();
    out.sort_by(f32::total_cmp);
    out
}

#[test]
fn labels_and_columns_are_where_excel_has_them() {
    let book = zcel_io::load(&fixture("chart-dates.xlsx")).unwrap().book;
    let said = std::fs::read_to_string(fixture("chart-dates.txt")).unwrap();
    let mut wrong = Vec::new();
    for line in said.lines() {
        let mut fields = line.split('\t');
        let name = fields.next().unwrap();
        let theirs: Vec<&str> = fields.next().unwrap().split(' ').collect();
        let columns = fields.next().unwrap().split_whitespace();
        let mut columns: Vec<f32> = columns.map(|v| v.parse().unwrap()).collect();
        // Excel counts the points by their dates.
        columns.sort_by(f32::total_cmp);
        let beside = name == "GapBar";
        let marks = drawn(&book, name);
        let mut ours = labels(&marks, beside);
        // Its picture names them by their dates.
        if name == "Reversed" {
            ours.reverse();
        }
        if ours != theirs {
            wrong.push(format!("{name}: {ours:?}, and Excel {theirs:?}"));
        }
        let at = middles(&marks, beside);
        let near = |(a, b): (&f32, &f32)| (a - b).abs() < 0.002;
        if at.len() != columns.len() || !at.iter().zip(&columns).all(near) {
            wrong.push(format!(
                "{name}: columns at {at:?}, and Excel's {columns:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `chart-dates.xlsx` with the XML of the chart on the first sheet changed.
fn changed(change: impl Fn(&str) -> String) -> tempfile::NamedTempFile {
    let file = std::fs::File::open(fixture("chart-dates.xlsx")).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let out = tempfile::Builder::new().suffix(".xlsx").tempfile().unwrap();
    let mut to = zip::ZipWriter::new(out.reopen().unwrap());
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        if name == "xl/charts/chart1.xml" {
            let was = String::from_utf8(bytes).unwrap();
            let is = change(&was);
            assert_ne!(was, is);
            bytes = is.into_bytes();
        }
        let options = zip::write::SimpleFileOptions::default();
        to.start_file(name, options).unwrap();
        to.write_all(&bytes).unwrap();
    }
    to.finish().unwrap();
    out
}

#[test]
fn an_axis_that_does_not_say_is_automatic() {
    for name in ["catAx", "dateAx"] {
        let file = changed(|xml| {
            xml.replace(r#"<c:auto val="1"/>"#, "")
                .replace("c:dateAx>", &format!("c:{name}>"))
        });
        let book = zcel_io::load(file.path()).unwrap().book;
        assert_eq!(chart(&book, "Gap").1.category_axis.kind, AxisKind::Auto);
        assert_eq!(labels(&drawn(&book, "Gap"), false).len(), 5, "{name}");
    }
}

#[test]
fn the_units_a_file_sets_are_read_and_kept() {
    let units = r#"<c:majorUnit val="2"/><c:majorTimeUnit val="days"/>"#;
    let file = changed(|xml| {
        let said = r#"<c:baseTimeUnit val="days"/>"#;
        xml.replace(said, &format!("{said}{units}"))
    });
    let mut book = zcel_io::load(file.path()).unwrap().book;
    let (sheet, read) = chart(&book, "Gap");
    let axis = &read.category_axis;
    assert_eq!(axis.base_unit, Some(DateUnit::Days));
    let major = (axis.major_unit, axis.major_time);
    assert_eq!(major, (Some(2.), Some(DateUnit::Days)));
    let shown = labels(&drawn(&book, "Gap"), false);
    assert_eq!(shown, ["1/5/2026@0", "1/7/2026@0", "1/9/2026@0"]);
    // Told to be of dates, it has them still.
    let id = book.drawings(sheet).next().unwrap().id;
    let mut to = read;
    to.category_axis.kind = AxisKind::Date;
    assert!(book.set_chart(sheet, id, to));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("told.xlsx");
    zcel_io::save_as(&book, sheet, &path, Some(file.path())).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut part = zip.by_name("xl/charts/chart1.xml").unwrap();
    part.read_to_string(&mut xml).unwrap();
    assert!(xml.contains(units), "{xml}");
    assert!(xml.contains(r#"<c:auto val="0"/>"#), "{xml}");
}
