//! The charts of an .xls file, read as Excel reads them.

mod saved;

use std::path::PathBuf;

use saved::fixture;
use zcel_core::chart::{Chart, Source};
use zcel_core::{Book, DrawingKind};

fn charts(book: &Book) -> Vec<Chart> {
    let mut out = Vec::new();
    for sheet in book.sheet_ids() {
        for drawing in book.drawings(sheet) {
            if let DrawingKind::Chart(chart) = &drawing.kind {
                out.push((**chart).clone());
            }
        }
    }
    out
}

/// A chart without what is the program's of it: the values it was last
/// drawn with, which an .xls has for no cells of its own, the places of
/// formulas in the part, and the gallery's number.
fn bare(mut chart: Chart) -> Chart {
    chart.style = None;
    chart.other_formulas.clear();
    let clear = |source: &mut Option<Source>| {
        if let Some(source) = source {
            source.cached.clear();
            source.slot = None;
            source.format = None;
        }
    };
    clear(&mut chart.title);
    for series in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
        clear(&mut series.name);
        clear(&mut series.categories);
        clear(&mut series.values);
        clear(&mut series.sizes);
    }
    chart
}

/// The first lines two charts differ in.
fn differences(ours: &Chart, theirs: &Chart) -> Vec<String> {
    let [ours, theirs] = [ours, theirs].map(|chart| format!("{:#?}", bare(chart.clone())));
    // How long the part is says nothing.
    let lines = ours.lines().zip(theirs.lines());
    lines
        .filter(|(a, b)| a != b && a.trim_end_matches(',').trim().parse::<u32>().is_err())
        .map(|(a, b)| format!("{} for {}", a.trim(), b.trim()))
        .take(5)
        .collect()
}

fn pair(name: &str) -> [Vec<Chart>; 2] {
    [".xls", ".xlsx"].map(|kind| {
        let path = fixture(&format!("excel-oracle/{name}{kind}"));
        charts(&zcel_io::load(&path).unwrap().book)
    })
}

/// Excel wrote both files of each workbook.
#[test]
fn charts_are_those_of_the_xlsx_twin() {
    for (name, count) in [
        ("chart-draw", 10),
        ("secondary-axes", 16),
        ("chart-3d-views", 9),
        ("chart-sheets", 2),
        ("chart-extras", 1),
    ] {
        let [old, new] = pair(name);
        assert_eq!((old.len(), new.len()), (count, count), "{name}");
        for (i, (old, new)) in old.iter().zip(&new).enumerate() {
            // What Excel itself does not write into the .xls as it was, or
            // says in another way: the look of an error bar with one half,
            // an axis at the least value, the walls' colour in a chart
            // whose sums do not hold, and lines of 0 as thin ones.
            if [
                ("chart-draw", 7),
                ("secondary-axes", 7),
                ("chart-3d-views", 5),
                ("chart-3d-views", 8),
            ]
            .contains(&(name, i))
            {
                continue;
            }
            assert_eq!(differences(old, new), Vec::<String>::new(), "{name} {i}");
        }
    }
}

/// A copy of an .xls whose charts have only what Excel 2003 knew of them:
/// the records of newer versions, which say their number twice, are under
/// one nothing knows.
fn older(name: &str) -> (tempfile::TempDir, PathBuf) {
    let mut bytes = std::fs::read(fixture(&format!("excel-oracle/{name}.xls"))).unwrap();
    let mut found = 0;
    for i in 0..bytes.len() - 6 {
        let [low, 8, _, _, again, 8] = bytes[i..i + 6] else {
            continue;
        };
        if low == again && matches!(low, 0x50..=0x57 | 0x6A | 0x6B | 0x9D..=0xA7) {
            bytes[i] = 0xF0;
            found += 1;
        }
    }
    assert!(found > 50, "{found}");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.xls");
    std::fs::write(&path, bytes).unwrap();
    (dir, path)
}

/// What everyone sees a chart to be.
fn told(chart: &Chart) -> String {
    let chart = bare(chart.clone());
    let mut out = format!("{:?} {:?}", chart.title, chart.legend.is_some());
    for plot in &chart.plots {
        out += &format!("\n{:?} {} {}", plot.kind, plot.vary_colors, plot.secondary);
        for series in &plot.series {
            out += &format!(
                "\n  {:?} {:?} {:?} {:?} {}",
                series.name, series.categories, series.values, series.sizes, series.no_line
            );
        }
    }
    for axis in [&chart.category_axis, &chart.value_axis] {
        out += &format!("\n{:?} {:?} {:?}", axis.min, axis.max, axis.title);
    }
    out
}

/// A file older programs wrote has the same charts, by the older records.
#[test]
fn charts_are_read_from_what_older_programs_write() {
    for name in [
        "chart-draw",
        "secondary-axes",
        "chart-3d-views",
        "chart-extras",
    ] {
        let (_dir, path) = older(name);
        let old = charts(&zcel_io::load(&path).unwrap().book);
        let [_, new] = pair(name);
        assert_eq!(old.len(), new.len());
        for (i, (old, new)) in old.iter().zip(&new).enumerate() {
            assert_eq!(told(old), told(new), "{name} {i}");
        }
    }
}

/// Whatever is in the records, reading them ends, and soon.
#[test]
fn damaged_charts_do_no_harm() {
    let whole = std::fs::read(fixture("excel-oracle/chart-extras.xls")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("damaged.xls");
    let start = std::time::Instant::now();
    // The same numbers each time.
    let mut seed = 7_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize
    };
    for round in 0..150 {
        let mut bytes = whole.clone();
        for _ in 0..1 + round % 40 {
            let at = 512 + next() % (bytes.len() - 512);
            bytes[at] = [0, 0xFF, 0x7F, 1, (next() & 0xFF) as u8][next() % 5];
        }
        std::fs::write(&path, bytes).unwrap();
        let _ = zcel_io::load(&path);
    }
    assert!(start.elapsed().as_secs() < 120, "{:?}", start.elapsed());
}

/// A chart sheet keeps its place among the sheets, and what is drawn.
#[test]
fn chart_sheets_are_sheets() {
    let [old, new] = ["xls", "xlsx"].map(|kind| {
        let path = fixture(&format!("excel-oracle/chart-sheets.{kind}"));
        let loaded = zcel_io::load(&path).unwrap();
        assert_eq!(loaded.report.summary(), None, "{kind}");
        let book = loaded.book;
        let sheets = book.sheet_ids();
        let told = |s: &_| {
            let setup = format!("{:?}", book.page_setup(*s));
            (
                book.sheet_name(*s).to_owned(),
                book.is_chart_sheet(*s),
                setup,
            )
        };
        sheets.iter().map(told).collect::<Vec<_>>()
    });
    assert_eq!(old, new);
}
