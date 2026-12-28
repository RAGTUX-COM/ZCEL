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

/// The workbook `name` with its parts changed, saved as an .xls: that file,
/// and what the save says it is without.
fn saved_with(
    name: &str,
    dir: &std::path::Path,
    change: impl Fn(&str, String) -> String,
) -> (PathBuf, Vec<&'static str>) {
    let from = std::fs::read(fixture(&format!("excel-oracle/{name}.xlsx"))).unwrap();
    let mut from = zip::ZipArchive::new(std::io::Cursor::new(from)).unwrap();
    let path = dir.join("changed.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let part = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if part.starts_with("xl/charts/chart") || part.starts_with("xl/drawings/drawing") {
            data = change(&part, String::from_utf8(data).unwrap()).into_bytes();
        }
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(part, options).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let target = dir.join("changed.xls");
    let options = zcel_io::SaveOptions::default();
    let sheet = book.first_sheet();
    let file = zcel_io::prepare_with(&book, sheet, &target, Some(&path), options).unwrap();
    let lost = file.left_out().to_vec();
    file.write(&target).unwrap();
    (target, lost)
}

/// An element of about `size` bytes that says how something looks.
fn long_look(size: usize) -> String {
    let stop = r#"<a:gs pos="0"><a:srgbClr val="102030"/></a:gs>"#;
    let stops = stop.repeat(size / stop.len());
    format!("<c:spPr><a:gradFill><a:gsLst>{stops}</a:gsLst></a:gradFill></c:spPr>")
}

/// A small file does not become a huge one, nor take minutes, for frames
/// that share a large chart part or points that share a long look; what is
/// left out for it is said.
#[test]
fn what_charts_share_is_not_written_without_end() {
    let dir = tempfile::tempdir().unwrap();
    let started = std::time::Instant::now();
    let frames = |part: &str, text: String| {
        if part.contains("drawings/") {
            let start = text.find("<xdr:twoCellAnchor").unwrap();
            let end = text.find("</xdr:twoCellAnchor>").unwrap() + "</xdr:twoCellAnchor>".len();
            // Half of them alike, and half each of another size.
            let one = &text[start..end];
            let mut more = one.repeat(300);
            let to = one.find("<xdr:to>").unwrap();
            let after = one.find("</xdr:to>").unwrap();
            for i in 0..300 {
                let corner = format!(
                    "<xdr:to><xdr:col>9</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>30</xdr:row><xdr:rowOff>0</xdr:rowOff>",
                    i * 100
                );
                more += &format!("{}{corner}{}", &one[..to], &one[after..]);
            }
            return format!("{}{more}{}", &text[..end], &text[end..]);
        }
        text.replacen(
            "<c:plotArea>",
            &format!("<c:plotArea>{}", long_look(1 << 20)),
            1,
        )
    };
    let (path, lost) = saved_with("chart-extras", dir.path(), frames);
    println!(
        "frames {:?} {:?} {lost:?}",
        started.elapsed(),
        path.metadata()
    );
    assert!(path.metadata().unwrap().len() < 200 << 20);
    assert!(lost.contains(&"charts"), "{lost:?}");

    let started = std::time::Instant::now();
    let points = |part: &str, text: String| {
        if part.contains("drawings/") {
            return text;
        }
        let points: String = (0..32_000)
            .map(|i| format!(r#"<c:dPt><c:idx val="{i}"/></c:dPt>"#))
            .collect();
        let at = text.find("<c:cat>").or(text.find("<c:val>")).unwrap();
        // Its own look first, and once more what is there twice.
        let at = text[..at].rfind("<c:ser>").unwrap() + "<c:ser>".len();
        format!(
            "{}{}{points}{points}{}",
            &text[..at],
            long_look(1 << 16),
            &text[at..]
        )
    };
    let (path, lost) = saved_with("chart-extras", dir.path(), points);
    println!(
        "points {:?} {:?} {lost:?}",
        started.elapsed(),
        path.metadata()
    );
    assert!(path.metadata().unwrap().len() < 200 << 20);
    let said = "the looks and labels of some points of charts";
    assert!(lost.contains(&said), "{lost:?}");
}

/// Saving a PivotChart says that it is one no more.
#[test]
fn what_becomes_of_pivot_charts_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let (_, lost) = saved_with("pivot-charts", dir.path(), |_, text| text);
    let said = "PivotCharts, which become plain charts with one level of names";
    assert!(lost.contains(&said), "{lost:?}");
}

/// Values past the 65,536th are said to be left out like those before them,
/// and a list that says it has as many is not one of none.
#[test]
fn long_lists_of_values_are_cut_and_said() {
    let dir = tempfile::tempdir().unwrap();
    let (path, lost) = saved_with("chart-extras", dir.path(), |part, text| {
        if part.contains("drawings/") {
            return text;
        }
        let start = text.find("<c:val>").unwrap();
        let end = text.find("</c:val>").unwrap();
        let points = r#"<c:pt idx="0"><c:v>5</c:v></c:pt><c:pt idx="70000"><c:v>7</c:v></c:pt>"#;
        let list = format!(r#"<c:numLit><c:ptCount val="70001"/>{points}</c:numLit>"#);
        format!("{}<c:val>{list}{}", &text[..start], &text[end..])
    });
    let said = "the points of charts past the 32,000th";
    assert!(lost.contains(&said), "{lost:?}");
    let book = zcel_io::load(&path).unwrap().book;
    let chart = &charts(&book)[0];
    let values = chart.plots[0].series[0].values.as_ref().unwrap();
    assert!(!values.cached.is_empty());
}

/// The records of the first workbook stream of a file, changed one by one.
fn with_records(
    from: &std::path::Path,
    to: &std::path::Path,
    mut change: impl FnMut(u16, &[u8], &mut Vec<u8>),
) {
    let mut file = cfb::open(from).unwrap();
    let mut stream = Vec::new();
    file.open_stream("Workbook")
        .unwrap()
        .read_to_end(&mut stream)
        .unwrap();
    let mut out = Vec::new();
    let mut places = std::collections::HashMap::new();
    let mut rest = &stream[..];
    while let [a, b, c, d, more @ ..] = rest {
        let size = usize::from(u16::from_le_bytes([*c, *d]));
        places.insert((stream.len() - rest.len()) as u32, out.len() as u32);
        change(u16::from_le_bytes([*a, *b]), &more[..size], &mut out);
        rest = &more[size..];
    }
    // Where the sheets are.
    let mut at = 0;
    while at + 4 <= out.len() {
        let size = usize::from(u16::from_le_bytes([out[at + 2], out[at + 3]]));
        if out[at..at + 2] == [0x85, 0] {
            let was = u32::from_le_bytes(out[at + 4..at + 8].try_into().unwrap());
            out[at + 4..at + 8].copy_from_slice(&places[&was].to_le_bytes());
        }
        at += 4 + size;
    }
    let mut made = cfb::create(to).unwrap();
    made.create_stream("/Workbook")
        .unwrap()
        .write_all(&out)
        .unwrap();
    made.flush().unwrap();
}

fn put(out: &mut Vec<u8>, kind: u16, data: &[u8]) {
    out.extend(kind.to_le_bytes());
    out.extend((data.len() as u16).to_le_bytes());
    out.extend(data);
}

/// A chart sheet protected in a workbook is protected in the .xls of it, and
/// in what is read from that.
#[test]
fn chart_sheets_stay_protected() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("made.xls");
    let mut depth = 0;
    // Into the substream of each chart sheet, right after its start.
    with_records(
        &fixture("excel-oracle/chart-sheets.xls"),
        &made,
        |kind, data, out| {
            put(out, kind, data);
            depth += i32::from(kind == 0x0809) - i32::from(kind == 0x000A);
            if kind == 0x0809 && depth == 1 && data[2..4] == [0x20, 0] {
                put(out, 0x0012, &[1, 0]);
                put(out, 0x0063, &[1, 0]);
                put(out, 0x0013, &[0x34, 0x12]);
            }
        },
    );
    let said = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        let mut names = zip.file_names().map(|n| n.unwrap().into_owned());
        let name = names.find(|n| n.starts_with("xl/chartsheets/sheet"));
        drop(names);
        let mut part = zip.by_name(&name.unwrap()).unwrap();
        part.read_to_string(&mut text).unwrap();
        drop(part);
        text
    };
    let mut from = made;
    for round in 0..2 {
        let book = zcel_io::load(&from).unwrap().book;
        let new = dir.path().join(format!("new{round}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &new, Some(&from)).unwrap();
        let text = said(&new);
        assert!(
            text.contains(r#"content="1""#)
                && text.contains(r#"objects="1""#)
                && text.contains(r#"password="1234""#),
            "{round}: {text}"
        );
        // And from there back to an .xls.
        let book = zcel_io::load(&new).unwrap().book;
        from = dir.path().join(format!("old{round}.xls"));
        zcel_io::save_as(&book, book.first_sheet(), &from, Some(&new)).unwrap();
    }
}

/// A small .xls does not become a huge workbook for a look said once of all
/// series of a chart, and what is left out for it is said.
#[test]
fn what_series_share_is_not_read_without_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("many.xls");
    let started = std::time::Instant::now();
    let mut series = 0;
    let mut in_group = false;
    let mut is_done = false;
    with_records(
        &fixture("excel-oracle/chart-extras.xls"),
        &path,
        |kind, data, out| {
            in_group |= kind == 0x1014;
            // Series of nothing but their group, before the first there is.
            if kind == 0x1003 && series == 0 {
                series = 900;
                for _ in 0..series {
                    put(out, 0x1003, &[1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
                    put(out, 0x1033, &[]);
                    put(out, 0x1045, &[0, 0]);
                    put(out, 0x1034, &[]);
                }
            }
            put(out, kind, data);
            if kind == 0x1033 && in_group && !is_done {
                is_done = true;
                put(out, 0x1006, &[0, 0, 0, 0, 0xFD, 0xFF, 0, 0]);
                put(out, 0x1033, &[]);
                let stop = r#"<a:gs pos="0"><a:srgbClr val="102030"/></a:gs>"#;
                let look = format!(
                    r#"<a:spPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst>{}</a:gsLst></a:gradFill></a:spPr>"#,
                    stop.repeat(40_000)
                );
                let mut data = vec![0; 8];
                data.extend((look.len() as u32).to_le_bytes());
                data.extend(look.as_bytes());
                for (i, piece) in data.chunks(8000).enumerate() {
                    let kind: u16 = if i == 0 { 0x08A4 } else { 0x087F };
                    let mut whole = kind.to_le_bytes().to_vec();
                    whole.extend([0; 10]);
                    whole.extend(piece);
                    // The first record's own head is its first 12 bytes.
                    put(out, kind, &whole);
                }
                put(out, 0x1034, &[]);
            }
        },
    );
    let size = path.metadata().unwrap().len();
    let loaded = zcel_io::load(&path).unwrap();
    let said = loaded.report.summary().unwrap_or_default();
    println!("{size} bytes, {:?}, {said}", started.elapsed());
    assert!(said.contains("Some series of charts"), "{said}");
}

/// Text in a title that looks like the name of a part is only text.
#[test]
fn titles_with_words_like_parts_keep_their_looks() {
    let dir = tempfile::tempdir().unwrap();
    let title = r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" sz="2300" b="0"><a:solidFill><a:schemeClr val="accent4"/></a:solidFill></a:rPr><a:t>Factor r:id= 5 Größe 値</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#;
    let (path, _) = saved_with("chart-extras", dir.path(), |part, text| {
        if part.contains("drawings/") {
            return text;
        }
        let start = text.find("<c:title>").map_or_else(
            || text.find("<c:chart>").unwrap() + "<c:chart>".len(),
            |at| at,
        );
        let end = text
            .find("</c:title>")
            .map_or(start, |at| at + "</c:title>".len());
        format!("{}{title}{}", &text[..start], &text[end..])
    });
    let new = dir.path().join("again.xlsx");
    let book = zcel_io::load(&path).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &new, Some(&path)).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&new).unwrap()).unwrap();
    let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    let name = names
        .iter()
        .find(|n| n.starts_with("xl/charts/chart"))
        .unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.contains("Factor r:id= 5 Größe 値"), "{text}");
    assert!(text.contains(r#"<a:schemeClr val="accent4""#), "{text}");
}

/// What Excel shows by, found by looking at its pictures of the charts, as
/// neither reading them back nor its object model tells of it.
#[test]
fn charts_look_as_those_of_the_xlsx() {
    let dir = tempfile::tempdir().unwrap();
    let told = |change: &dyn Fn(String) -> String| {
        let (path, lost) = saved_with("chart-3d-views", dir.path(), |part, text| {
            if part.contains("drawings/") {
                text
            } else {
                change(text)
            }
        });
        let mut all = Vec::new();
        with_records(&path, &dir.path().join("same.xls"), |kind, data, out| {
            all.push((kind, data.to_vec()));
            put(out, kind, data);
        });
        (all, lost)
    };
    let cut = |text: String, from: &str, to: &str| match (text.find(from), text.find(to)) {
        (Some(a), Some(b)) => format!("{}{}", &text[..a], &text[b + to.len()..]),
        _ => text,
    };
    let holds = |data: &[u8], text: &str| data.windows(text.len()).any(|w| w == text.as_bytes());

    // Both walls have one look in records, and it is the back one's.
    let (records, lost) = told(&|text| {
        let text = cut(text, "<c:sideWall>", "</c:sideWall>");
        let text = cut(text, "<c:backWall>", "</c:backWall>");
        let wall = |name: &str, color: &str| {
            format!(
                r#"<c:{name}><c:thickness val="0"/><c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr></c:{name}>"#
            )
        };
        let walls = wall("sideWall", "A1B2C3") + &wall("backWall", "C3B2A1");
        text.replacen("<c:plotArea>", &format!("{walls}<c:plotArea>"), 1)
    });
    assert!(records.iter().any(|(_, d)| holds(d, "C3B2A1")));
    assert!(!records.iter().any(|(_, d)| holds(d, "A1B2C3")));
    assert!(lost.iter().any(|l| l.contains("side walls")), "{lost:?}");

    // One series gives a chart its name for a title, if it has one: the
    // record that ties text to the chart is there or not.
    let of_chart = |records: &[(u16, Vec<u8>)]| {
        let tied = |(kind, data): &&(u16, Vec<u8>)| *kind == 0x1027 && data[..2] == [1, 0];
        records.iter().filter(tied).count()
    };
    let alone = |named: bool| {
        told(&|text| {
            let text = cut(text, "<c:title>", "</c:title>");
            let text = text.replace(
                r#"<c:autoTitleDeleted val="1"/>"#,
                r#"<c:autoTitleDeleted val="0"/>"#,
            );
            let start = text.find("<c:ser>").unwrap();
            let first = text.find("</c:ser>").unwrap() + "</c:ser>".len();
            let last = text.rfind("</c:ser>").unwrap() + "</c:ser>".len();
            let one = text[start..first].to_owned();
            let one = if named {
                one
            } else {
                cut(one, "<c:tx>", "</c:tx>")
            };
            format!("{}{one}{}", &text[..start], &text[last..])
        })
        .0
    };
    assert!(of_chart(&alone(true)) > 0);
    assert_eq!(of_chart(&alone(false)), 0);

    // Dates have their format, though it is that of the cells; and words
    // without a look of their own say that they have none.
    let (records, _) = told(&|text| {
        let text = text.replace("<c:catAx>", "<c:dateAx>");
        let text = text.replace("</c:catAx>", "</c:dateAx>");
        let text = cut(text, "<c:title>", "</c:title>");
        let title = r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>own</a:t></a:r></a:p></c:rich></c:tx></c:title>"#;
        let text = text.replacen("<c:chart>", &format!("<c:chart>{title}"), 1);
        let Some(from) = text.find("<c:dateAx>") else {
            return text; // a pie
        };
        let format = text[from..].find("<c:numFmt ").unwrap() + from;
        let end = text[format..].find("/>").unwrap() + format;
        format!(
            r#"{}<c:numFmt formatCode="yyyy\-mm\-dd" sourceLinked="1"{}"#,
            &text[..format],
            &text[end..]
        )
    });
    assert!(records.iter().any(|(kind, _)| *kind == 0x104E));
    let words = |d: &[u8]| holds(d, "<a:t>xxx</a:t>");
    let of_words: Vec<_> = records.iter().filter(|(_, d)| words(d)).collect();
    assert!(!of_words.is_empty());
    assert!(of_words.iter().all(|(_, d)| holds(d, "<a:defRPr>")));
}

/// Excel writes units of time it chose as if they were given; and the place
/// where an axis of names is crossed is said twice.
#[test]
fn axes_stay_where_and_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = saved_with("chart-dates", dir.path(), |_, text| text);
    let new = dir.path().join("chosen.xls");
    let mut count = 0;
    let mut chosen = 0;
    with_records(&path, &new, |kind, data, out| {
        // What is written says that Excel is to choose: that is dropped.
        if kind == 0x089E && data.len() > 22 && [0x53, 0x54].contains(&data[22]) {
            chosen += 1;
            return;
        }
        if kind != 0x1062 {
            put(out, kind, data);
            return;
        }
        // One month, as Excel has it, chosen by itself or not by turns.
        let mut data = data.to_vec();
        data[4..12].copy_from_slice(&[1, 0, 1, 0, 1, 0, 1, 0]);
        data[16] = 0xD3;
        put(out, kind, &data);
        if count % 2 == 0 {
            let mut more = vec![0x9E, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            more.extend(36_u32.to_le_bytes());
            more.extend([0, 0, 4, 0]);
            for tag in [0x53, 0x54] {
                more.extend([3, 0, tag, 0, 0, 0, 0, 0]);
                more.extend(1_f64.to_le_bytes());
            }
            more.extend([6, 0, 0x6A, 0, 0x61, 0, 6, 0, 0x6B, 0, 0x61, 0]);
            put(out, 0x089E, &more);
        }
        count += 1;
    });
    assert!(count > 4);
    assert_eq!(chosen, count);
    let told = |path: &std::path::Path| {
        let book = zcel_io::load(path).unwrap().book;
        let target = dir.path().join("told.xlsx");
        zcel_io::save_as(&book, book.first_sheet(), &target, Some(path)).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&target).unwrap()).unwrap();
        let mut all = Vec::new();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            if name.starts_with("xl/charts/chart") {
                let mut text = String::new();
                entry.read_to_string(&mut text).unwrap();
                all.push(text);
            }
        }
        all
    };
    let all = told(&new);
    let given = all.iter().filter(|t| t.contains("<c:majorTimeUnit"));
    assert_eq!(given.count(), count / 2);
    assert!(
        !all.iter()
            .any(|t| t.contains(r#"majorTimeUnit val="years""#))
    );

    // The value axis of the second axes stands at the third name.
    let (path, _) = saved_with("secondary-axes", dir.path(), |_, text| text);
    let mut places = Vec::new();
    with_records(&path, &new, |kind, data, out| {
        if kind == 0x1062 {
            places.push((data[14], data[16] & 0x40 == 0));
        }
        put(out, kind, data);
    });
    assert!(places.contains(&(3, true)), "{places:?}");
}

/// The headers and a page on its side that a chart among cells has for
/// printing it alone are named as left out, in both directions.
#[test]
fn pages_of_charts_on_sheets_are_said_to_be_lost() {
    let dir = tempfile::tempdir().unwrap();
    let print = r#"<c:printSettings><c:headerFooter><c:oddHeader>&amp;CMine</c:oddHeader></c:headerFooter><c:pageSetup orientation="landscape"/></c:printSettings></c:chartSpace>"#;
    let is_said = |text: &str| text.contains("page setup of charts");
    let what = |path: &std::path::Path| {
        let report = zcel_io::load(path).unwrap().report;
        is_said(&report.summary().unwrap_or_default())
    };
    let (path, lost) = saved_with("chart-extras", dir.path(), |part, text| {
        if part.contains("drawings/") {
            return text;
        }
        let end = text
            .find("<c:printSettings>")
            .unwrap_or(text.find("</c:chartSpace>").unwrap());
        format!("{}{print}", &text[..end])
    });
    assert!(lost.iter().any(|l| is_said(l)), "{lost:?}");
    assert!(!what(&path));
    let new = dir.path().join("lies.xls");
    let mut in_chart = false;
    with_records(&path, &new, |kind, data, out| {
        let mut data = data.to_vec();
        if kind == 0x0809 {
            in_chart = data[2] == 0x20;
        }
        if kind == 0x00A1 && in_chart {
            data[10] = 0;
        }
        put(out, kind, &data);
    });
    assert!(what(&new));
}
