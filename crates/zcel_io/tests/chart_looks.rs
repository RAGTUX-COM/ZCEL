//! The charts Excel 365 put in its styles, laid out beside what was
//! measured on the pictures Excel exports of them (`Chart.Export`, 384 by
//! 221.25 points): where the plot is, and what is painted with what.

use zcel_core::DrawingKind;
use zcel_core::chart::Face;
use zcel_core::chart::{Chart, ChartData, Mark, layout};

/// The charts on the sheet of a kind, in the order of its styles.
fn charts(kind: &str) -> Vec<(Chart, ChartData)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/package/chart_parts/chart-styles.xlsx");
    let book = zcel_io::load(&path).unwrap().book;
    let mut sheets = book.sheet_ids().into_iter();
    let sheet = sheets.find(|s| book.sheet_name(*s) == kind).unwrap();
    book.drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some((Chart::clone(chart), book.chart_data(sheet, chart))),
            _ => None,
        })
        .collect()
}

fn drawn((chart, data): &(Chart, ChartData)) -> Vec<Mark> {
    // Calibri's digits; near enough for its letters.
    let measure = |text: &str, size: f32, _: Face| text.chars().count() as f32 * size * 0.507;
    layout(chart, data, (512., 295.), &measure)
}

/// The lines level across the plot, from the top: `(y, left, right)`.
fn gridlines(marks: &[Mark]) -> Vec<(f32, f32, f32)> {
    let mut lines: Vec<(f32, f32, f32)> = marks
        .iter()
        .filter_map(|m| match m {
            Mark::Line { points, .. } => match points.as_slice() {
                [a, b] if a.1 == b.1 && (a.0 - b.0).abs() > 300. => {
                    Some((a.1, a.0.min(b.0), a.0.max(b.0)))
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5);
    lines
}

/// Excel's second style of columns has its labels read upwards, eight
/// pixels over their columns.
#[test]
fn a_styles_turned_labels_stand_over_their_columns() {
    let marks = drawn(&charts("Column")[1]);
    let labels: Vec<(f32, f32, &str)> = marks
        .iter()
        .filter_map(|m| match m {
            Mark::Turned {
                x,
                y,
                text,
                degrees,
                ..
            } if *degrees == -90. => Some((*x, *y, text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(labels.len(), 12);
    let (x, y, _) = *labels.iter().find(|l| l.2 == "40").unwrap();
    let column = marks.iter().find_map(|m| match m {
        Mark::Rect { x: l, y, w, h, .. } if *h > 40. && *l < x && x < l + w && *w < 40. => Some(*y),
        _ => None,
    });
    let half = 12. * 0.507;
    let gap = column.unwrap() - (y + half);
    assert!((gap - 8.).abs() < 2., "{gap}");
}

#[test]
fn styled_columns_are_where_excel_draws_them() {
    let charts = charts("Column");
    // The chart, its first and second gridlines and the plot's sides.
    for (n, first, second, left, right) in [
        (4, 49.6, 70.4, 32.5, 496.6),
        (5, 53.0, 73.3, 32.5, 496.6),
        (8, 56.4, 75.8, 32.5, 496.6),
        (12, 53.0, 73.0, 33.1, 496.6),
        (13, 53.6, 73.8, 32.5, 496.6),
    ] {
        let lines = gridlines(&drawn(&charts[n]));
        let near = |a: f32, b: f32| (a - b).abs() < 4.;
        assert!(near(lines[0].0, first), "{n}: {lines:?}");
        assert!(near(lines[1].0, second), "{n}: {lines:?}");
        assert!(
            near(lines[0].1, left) && near(lines[0].2, right),
            "{n}: {lines:?}"
        );
    }
}

#[test]
fn a_dark_style_has_its_ground_its_text_and_its_shades() {
    let marks = drawn(&charts("Column")[7]);
    // From the middle out, 65% to 85% of black.
    let ground: Vec<u32> = marks
        .iter()
        .map_while(|m| match m {
            Mark::Polygon { fill, .. } => Some(*fill),
            _ => None,
        })
        .collect();
    assert!(ground.len() > 5);
    assert!(ground[0] < 0x303030 && ground[ground.len() - 1] > 0x505050);
    let title = marks.iter().find_map(|m| match m {
        Mark::Text {
            text, color, face, ..
        } if text == "Chart Title" => Some((*color, face.bold)),
        _ => None,
    });
    let (color, bold) = title.unwrap();
    assert!(color > 0xE0E0E0 && bold, "{color:x}");
    // Its columns fade from light to dark, each in many bands.
    let bands = marks.iter().filter(|m| matches!(m, Mark::Rect { .. }));
    assert!(bands.count() > 12 * 5);
}

#[test]
fn capitals_and_patterns_are_drawn() {
    let marks = drawn(&charts("Column")[2]);
    let says = |wanted: &str| {
        marks
            .iter()
            .any(|m| matches!(m, Mark::Text { text, .. } if text == wanted))
    };
    assert!(says("CHART TITLE") && says("Jan"));
    // The columns' stripes.
    let stripes = marks.iter().filter(|m| {
        matches!(m, Mark::Line { points, .. } if points.len() == 2 && (points[0].0 - points[1].0).abs() < 60.)
    });
    assert!(stripes.count() > 100);
}

/// A label written in its own slice's colour, as one of the pie's styles
/// has them.
#[test]
fn a_slices_label_has_its_own_colour() {
    let marks = drawn(&charts("Pie")[8]);
    let colors: Vec<u32> = ["JAN", "FEB", "MAR", "APR"]
        .iter()
        .map(|name| {
            let found = marks.iter().find_map(|m| match m {
                Mark::Text { text, color, .. } if text.eq_ignore_ascii_case(name) => Some(*color),
                _ => None,
            });
            found.unwrap_or_else(|| panic!("no {name}"))
        })
        .collect();
    assert_eq!(colors, [0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000]);
}
