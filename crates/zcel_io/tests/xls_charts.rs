//! The charts of an .xls file, read as Excel reads them.

mod saved;

use std::io::{Read, Write};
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
/// formulas in the part, and the gallery's numbers.
fn bare(mut chart: Chart) -> Chart {
    chart.style = None;
    chart.palette = 0;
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

/// Saved as an .xls and read again, charts are what they were.
#[test]
fn charts_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for name in [
        "chart-3d-views",
        "chart-draw",
        "chart-elements",
        "chart-extras",
        "chart-layouts",
        "chart-part-formats",
        "chart-part-formats-more",
        "chart-part-layouts",
        "chart-part-options",
        "chart-sheets",
        "chart-styles-gallery",
        "chart-text",
        "charts-src",
        "secondary-axes",
    ] {
        let path = fixture(&format!("excel-oracle/{name}.xlsx"));
        let book = zcel_io::load(&path).unwrap().book;
        let target = dir.path().join(format!("{name}.xls"));
        zcel_io::save_as(&book, book.first_sheet(), &target, Some(&path)).unwrap();
        let again = zcel_io::load(&target).unwrap().book;
        let (old, new) = (charts(&book), charts(&again));
        assert_eq!(old.len(), new.len(), "{name}");
        for (i, (old, new)) in old.iter().zip(&new).enumerate() {
            // An axis that crosses at the least value and the colour of a
            // wall, which Excel's own .xls of these does not hold either;
            // and a label of one point says the look it has, where the part
            // leaves it to the series.
            if [
                ("chart-3d-views", 5),
                ("chart-layouts", 6),
                ("chart-part-formats-more", 9),
                ("chart-part-layouts", 15),
                ("chart-part-layouts", 17),
                ("chart-text", 1),
                ("chart-text", 3),
                ("secondary-axes", 7),
            ]
            .contains(&(name, i))
            {
                assert_eq!(told(old), told(new), "{name} {i}");
                continue;
            }
            let mut found = differences(new, old);
            // Nor that a group has markers of which no series shows one, and
            // that bars which stand on each other were not said to.
            found.retain(|line| {
                line != "markers: false, for markers: true,"
                    && line != "overlap: 1.0, for overlap: 0.0,"
            });
            if !found.is_empty() {
                wrong.push(format!("{name} {i}: {found:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The sums that tie the newer records of texts and looks to the older ones
/// are those Excel writes: it reads the newer only then. The workbook has
/// words in several looks, turned, struck through, raised and in two lines.
#[test]
fn newer_records_of_text_have_the_sums_of_excel() {
    let sums = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        let mut file = cfb::CompoundFile::open(std::io::Cursor::new(bytes)).unwrap();
        let mut stream = Vec::new();
        file.open_stream("Workbook")
            .unwrap()
            .read_to_end(&mut stream)
            .unwrap();
        let mut out = std::collections::BTreeSet::new();
        let mut rest = &stream[..];
        while let [a, b, c, d, more @ ..] = rest {
            let kind = u16::from_le_bytes([*a, *b]);
            let (data, after) = more.split_at(u16::from_le_bytes([*c, *d]).into());
            if matches!(kind, 0x08A5 | 0x08A6) {
                let sum = u32::from_le_bytes(data[12..16].try_into().unwrap());
                out.insert((kind, sum));
            }
            rest = after;
        }
        out
    };
    let source = fixture("excel-oracle/chart-text.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("text.xls");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&source)).unwrap();
    let (ours, excels) = (sums(&path), sums(&fixture("excel-oracle/chart-text.xls")));
    let missing: Vec<_> = excels.difference(&ours).collect();
    // The four in more than one look have other fonts under the runs here.
    assert_eq!(missing.len(), 4, "{missing:X?}");
    assert!(missing.iter().all(|(kind, _)| *kind == 0x08A6));
}

/// Charts Excel wrote stay through saving in place, and again, and one
/// changed in between is what it became.
#[test]
fn charts_stay_when_a_file_is_saved_in_place() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["chart-extras", "chart-sheets", "chart-3d-views"] {
        let path = dir.path().join(format!("{name}.xls"));
        std::fs::copy(fixture(&format!("excel-oracle/{name}.xls")), &path).unwrap();
        let mut book = zcel_io::load(&path).unwrap().book;
        let before = charts(&book);
        for round in 0..2 {
            zcel_io::save(&book, book.first_sheet(), &path).unwrap();
            let loaded = zcel_io::load(&path).unwrap();
            assert_eq!(loaded.report.summary(), None, "{name}");
            book = loaded.book;
            let after = charts(&book);
            assert_eq!(before.len(), after.len(), "{name}");
            for (i, (before, after)) in before.iter().zip(&after).enumerate() {
                assert_eq!(
                    differences(after, before),
                    Vec::<String>::new(),
                    "{name} {i} {round}"
                );
            }
        }
        let place = book.sheet_ids().into_iter().find_map(|sheet| {
            let drawing = book.drawings(sheet).find_map(|d| match &d.kind {
                DrawingKind::Chart(chart) => Some((d.id, (**chart).clone())),
                _ => None,
            });
            drawing.map(|(id, chart)| (sheet, id, chart))
        });
        let (sheet, id, mut chart) = place.unwrap();
        chart.value_axis.max = Some(12_345.);
        assert!(book.set_chart(sheet, id, chart));
        zcel_io::save(&book, book.first_sheet(), &path).unwrap();
        let again = charts(&zcel_io::load(&path).unwrap().book);
        assert!(
            again.iter().any(|c| c.value_axis.max == Some(12_345.)),
            "{name}"
        );
    }
}

/// Chart sheets keep their place, their name and their page.
#[test]
fn chart_sheets_are_written() {
    let source = fixture("excel-oracle/chart-sheets.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheets.xls");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&source)).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let told = |book: &Book| {
        let sheets = book.sheet_ids();
        let told = |s: &_| {
            (
                book.sheet_name(*s).to_owned(),
                book.is_chart_sheet(*s),
                format!("{:?}", book.page_setup(*s)),
            )
        };
        sheets.iter().map(told).collect::<Vec<_>>()
    };
    assert_eq!(told(&book), told(&again));
}

/// Whatever the numbers in a chart's part are, saving it as an .xls ends
/// with a file that is read again.
#[test]
fn odd_charts_do_no_harm() {
    let odd = ["-1", "0", "65536", "4294967296", "1e308", "NaN", "", "x"];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("odd.xlsx");
    let target = dir.path().join("odd.xls");
    let mut seed = 11_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize
    };
    for round in 0..24 {
        let name = ["chart-extras", "chart-draw", "chart-text", "chart-3d-views"][round % 4];
        let from = std::fs::read(fixture(&format!("excel-oracle/{name}.xlsx"))).unwrap();
        let mut from = zip::ZipArchive::new(std::io::Cursor::new(from)).unwrap();
        let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for i in 0..from.len() {
            let mut entry = from.by_index(i).unwrap();
            let part = entry.name().unwrap().into_owned();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            if part.starts_with("xl/charts/chart") {
                let text = String::from_utf8(data).unwrap();
                let mut made = String::new();
                for (i, piece) in text.split("val=\"").enumerate() {
                    if i == 0 {
                        made += piece;
                        continue;
                    }
                    let (value, rest) = piece.split_once('"').unwrap();
                    let odd = (next() % 12 == 0).then(|| odd[next() % odd.len()]);
                    made += &format!("val=\"{}\"{rest}", odd.unwrap_or(value));
                }
                data = made.into_bytes();
            }
            let options = zip::write::SimpleFileOptions::default();
            out.start_file(part, options).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap();
        let Ok(loaded) = zcel_io::load(&path) else {
            continue;
        };
        let book = loaded.book;
        zcel_io::save_as(&book, book.first_sheet(), &target, Some(&path)).unwrap();
        let again = zcel_io::load(&target).unwrap().book;
        assert_eq!(charts(&book).len(), charts(&again).len(), "{name} {round}");
    }
}
