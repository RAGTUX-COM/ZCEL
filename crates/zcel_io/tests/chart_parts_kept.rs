//! What a file says of its charts that zcel does not model stays through a
//! save: the look of a title typed over, the style of a waterfall, and
//! all of a chart copied with its sheet or moved to another one. The
//! charts are Excel's, of `tests/fixtures/excel-oracle/`, with markers put
//! into their parts.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zcel_core::chart::{Chart, LegendPos};
use zcel_core::{Anchor, Book, DrawingId, DrawingKind, Follows, Marker, SheetId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn parts(path: &Path) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|n| {
            let mut file = zip.by_index(n).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            (file.name().unwrap().to_string(), text)
        })
        .collect()
}

fn part(path: &Path, name: &str) -> String {
    let found = parts(path).into_iter().find(|(n, _)| n == name);
    found.unwrap_or_else(|| panic!("no {name}")).1
}

/// The parts under `dir` that hold `mark`.
fn marked(path: &Path, dir: &str, mark: &str) -> usize {
    let holds = |(name, text): &(String, String)| name.starts_with(dir) && text.contains(mark);
    parts(path).iter().filter(|p| holds(p)).count()
}

/// A copy in `to` of the file `from` with its parts as `edit` has them.
fn doctored(from: &Path, to: &Path, edit: impl Fn(&str, String) -> String) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for (name, text) in parts(from) {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(edit(&name, text).as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn chart(book: &Book, sheet: SheetId) -> (DrawingId, Chart) {
    let charts = book.drawings(sheet).filter_map(|d| match &d.kind {
        DrawingKind::Chart(c) => Some((d.id, Chart::clone(c))),
        _ => None,
    });
    charts.into_iter().next().unwrap()
}

/// The part of the first chart of the sheet `name`.
fn chart_part(path: &Path, name: &str) -> String {
    let book = zcel_io::load(path).unwrap().book;
    let sheet = book.sheet_by_name(name).unwrap();
    let at = book.sheet_ids().iter().position(|s| *s == sheet).unwrap();
    let workbook = part(path, "xl/workbook.xml");
    let rid = workbook.split("<sheet ").nth(at + 1).unwrap();
    let rid = rid.split("r:id=\"").nth(1).unwrap();
    let mut owner = "xl/workbook.xml".to_owned();
    let mut wanted = rid.split('"').next().unwrap().to_owned();
    for kind in ["/drawing", "/chart"] {
        owner = target(path, &owner, |r| r.contains(&format!("Id=\"{wanted}\"")));
        wanted = part(path, &rels(&owner))
            .split("<Relationship ")
            .find(|r| r.contains(&format!("{kind}\"")) || r.contains(&format!("{kind}Ex\"")))
            .and_then(|r| Some(r.split_once("Id=\"")?.1.split_once('"')?.0.to_owned()))
            .unwrap();
    }
    target(path, &owner, |r| r.contains(&format!("Id=\"{wanted}\"")))
}

fn rels(part: &str) -> String {
    let (dir, name) = part.rsplit_once('/').unwrap();
    format!("{dir}/_rels/{name}.rels")
}

fn target(path: &Path, owner: &str, wanted: impl Fn(&str) -> bool) -> String {
    let text = part(path, &rels(owner));
    let rel = text
        .split("<Relationship ")
        .find(|r| wanted(r))
        .unwrap_or_else(|| panic!("{owner}: {text}"));
    let to = rel.split_once("Target=\"").unwrap().1;
    let to = to.split_once('"').unwrap().0;
    match to.strip_prefix("../") {
        Some(rest) => format!("xl/{rest}"),
        None if to.starts_with('/') => to[1..].to_owned(),
        None => format!("{}/{to}", owner.rsplit_once('/').unwrap().0),
    }
}

const RUN: &str = r#"<a:rPr lang="en-US" sz="2200" b="1"/>"#;

#[test]
fn a_waterfalls_own_style_stays_and_one_edit_changes_one_thing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("styled.xlsx");
    let first = chart_part(&fixture("chart-ex.xlsx"), "WaterfallTotals");
    let style = target(&fixture("chart-ex.xlsx"), &first, |r| {
        r.contains("chartStyle\"")
    });
    doctored(&fixture("chart-ex.xlsx"), &file, |name, text| {
        if name == style {
            let at = text.find(" id=\"").unwrap() + 5;
            let end = at + text[at..].find('"').unwrap();
            return format!("{}396{}", &text[..at], &text[end..]);
        }
        if name != first {
            return text;
        }
        let at = text.find("<cx:title").unwrap();
        let end = at + text[at..].find("<cx:plotArea>").unwrap();
        let title = format!(
            r#"<cx:title pos="l" align="min" overlay="0"><cx:tx><cx:txData><cx:v>Flow</cx:v></cx:txData></cx:tx><cx:txPr><a:bodyPr/><a:lstStyle/><a:p><a:r>{RUN}<a:t>Fl</a:t></a:r><a:r><a:t>ow</a:t></a:r></a:p></cx:txPr></cx:title>"#
        );
        format!("{}{title}{}", &text[..at], &text[end..]).replace(
            r#"<cx:legend pos="t" align="ctr""#,
            r#"<cx:legend pos="t" align="max""#,
        )
    });
    let out = dir.path().join("out.xlsx");
    let mut book = zcel_io::load(&file).unwrap().book;
    let sheet = book.sheet_by_name("WaterfallTotals").unwrap();
    zcel_io::save_as(&book, sheet, &out, Some(&file)).unwrap();
    assert_eq!(part(&out, &style), part(&file, &style));
    assert_eq!(part(&out, &first), part(&file, &first));

    let (id, mut chart) = chart(&book, sheet);
    chart.set_title("Cash & more");
    assert!(book.set_chart(sheet, id, chart.clone()));
    zcel_io::save_as(&book, sheet, &out, Some(&file)).unwrap();
    assert_eq!(part(&out, &style), part(&file, &style));
    let after = |path: &Path| {
        let text = part(path, &first);
        let (_, rest) = text.split_once("</cx:title>").unwrap();
        rest.to_owned()
    };
    assert_eq!(after(&out), after(&file), "nothing but the title changed");
    let text = part(&out, &first);
    assert!(text.contains(r#"<cx:title pos="l" align="min" overlay="0">"#));
    assert!(text.contains(&format!(
        "<a:p><a:r>{RUN}<a:t>Cash &amp; more</a:t></a:r></a:p>"
    )));

    // The legend moved keeps how it is lined up.
    chart.legend = Some(LegendPos::Right);
    assert!(book.set_chart(sheet, id, chart));
    zcel_io::save_as(&book, sheet, &out, Some(&file)).unwrap();
    assert!(part(&out, &first).contains(r#"<cx:legend pos="r" align="max""#));
}

#[test]
fn a_typed_title_typed_over_keeps_its_letters() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("titled.xlsx");
    let first = chart_part(&fixture("chart-sheets.xlsx"), "Chart1");
    doctored(&fixture("chart-sheets.xlsx"), &file, |name, text| {
        if name != first {
            return text;
        }
        let title = format!(
            r#"<c:chart><c:title><c:tx><c:rich><a:bodyPr rot="0"/><a:lstStyle/><a:p><a:r>{RUN}<a:t>Old</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#
        );
        let text = match (text.find("<c:title>"), text.find("</c:title>")) {
            (Some(at), Some(end)) => format!("{}{}", &text[..at], &text[end + 10..]),
            _ => text,
        };
        text.replace("<c:chart>", &title)
    });
    let mut book = zcel_io::load(&file).unwrap().book;
    let sheet = book.sheet_by_name("Chart1").unwrap();
    let (id, mut chart) = chart(&book, sheet);
    chart.set_title("New");
    assert!(book.set_chart(sheet, id, chart));
    zcel_io::save_as(&book, sheet, &file, Some(&file)).unwrap();
    let text = part(&file, &first);
    assert!(
        text.contains(&format!(
            "<a:p><a:r>{RUN}<a:t>New</a:t></a:r></a:p></c:rich>"
        )),
        "{text}"
    );
}

/// `chart-sheets.xlsx` with a marker zcel does not read in Chart1's part.
fn with_marker(dir: &Path) -> PathBuf {
    let file = dir.join("marked.xlsx");
    let first = chart_part(&fixture("chart-sheets.xlsx"), "Chart1");
    doctored(&fixture("chart-sheets.xlsx"), &file, |name, text| {
        match name == first {
            true => text.replace(
                "</c:chartSpace>",
                r#"<c:extLst><c:ext uri="{MARK}"/></c:extLst></c:chartSpace>"#,
            ),
            false => text,
        }
    });
    file
}

const MARK: &str = r#"uri="{MARK}""#;

#[test]
fn a_copied_chart_sheet_keeps_all_of_its_chart() {
    let dir = tempfile::tempdir().unwrap();
    let file = with_marker(dir.path());
    let mut book = zcel_io::load(&file).unwrap().book;
    let sheet = book.sheet_by_name("Chart1").unwrap();
    let copy = book.duplicate_sheet(sheet).unwrap();
    let (id, mut chart) = chart(&book, copy);
    chart.set_palette(14);
    assert!(book.set_chart(copy, id, chart));
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&file)).unwrap();
    assert_eq!(marked(&out, "xl/charts/", MARK), 2);
    let again = zcel_io::load(&out).unwrap().book;
    let copy = again.sheet_by_name(book.sheet_name(copy)).unwrap();
    assert!(again.is_chart_sheet(copy));
    // The palette it was given before it was first saved is its own.
    let of = |sheet| match &again.sheet_chart(sheet).unwrap().kind {
        DrawingKind::Chart(c) => c.palette,
        _ => unreachable!(),
    };
    assert_eq!(of(copy), 14);
    assert_ne!(of(again.sheet_by_name("Chart1").unwrap()), 14);
}

#[test]
fn a_chart_moved_to_another_sheet_keeps_its_part() {
    let dir = tempfile::tempdir().unwrap();
    let file = with_marker(dir.path());
    let mut book = zcel_io::load(&file).unwrap().book;
    let from = book.sheet_by_name("Chart1").unwrap();
    let to = book.sheet_by_name("Sheet1").unwrap();
    let old = book.sheet_chart(from).unwrap().clone();
    let made = book
        .add_drawing(to, old.anchor, old.kind.clone(), None)
        .unwrap();
    book.carry_drawing((from, old.id), (to, made));
    let _ = book.take_sheet(from).unwrap();
    zcel_io::save_as(&book, to, &file, Some(&file)).unwrap();
    assert_eq!(marked(&file, "xl/charts/", MARK), 1);

    // And through a second save, with an edit made in between.
    let (id, mut chart) = chart(&book, to);
    assert_eq!(id, made);
    chart.set_title("Moved here");
    assert!(book.set_chart(to, id, chart));
    zcel_io::save_as(&book, to, &file, Some(&file)).unwrap();
    assert_eq!(marked(&file, "xl/charts/", MARK), 1);
    assert_eq!(marked(&file, "xl/charts/", "Moved here"), 1);
    let again = zcel_io::load(&file).unwrap().book;
    let to = again.sheet_by_name("Sheet1").unwrap();
    assert_eq!(again.drawings(to).count(), 1);
}

/// The place and the size of the shape that stands in for the first
/// chart of `drawing` where the chart is not known.
fn stand_in(drawing: &str) -> ([i64; 2], [i64; 2]) {
    let shape = drawing.split_once("<mc:Fallback>").unwrap().1;
    let pair = |tag: &str, keys: [&str; 2]| {
        let rest = shape.split_once(tag).unwrap().1;
        let rest = rest.split_once('>').unwrap().0;
        keys.map(|key| {
            let value = rest.split_once(&format!("{key}=\"")).unwrap().1;
            value.split_once('"').unwrap().0.parse().unwrap()
        })
    };
    (pair("<a:off ", ["x", "y"]), pair("<a:ext ", ["cx", "cy"]))
}

#[test]
fn the_shape_for_older_programs_goes_with_its_chart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("moved.xlsx");
    let mut book = zcel_io::load(&fixture("chart-ex.xlsx")).unwrap().book;
    let sheet = book.sheet_by_name("Waterfall").unwrap();
    let id = chart(&book, sheet).0;
    let to = Anchor::TwoCell {
        from: Marker::new(1, 9525, 2, 0),
        to: Marker::new(3, 0, 6, 19050),
        follows: Follows::MoveAndSize,
        size: None,
    };
    assert!(book.set_drawing_anchor(sheet, id, to));
    zcel_io::save_as(&book, sheet, &file, Some(&fixture("chart-ex.xlsx"))).unwrap();
    // Columns of 64 pixels, 9525 to the pixel, and rows of the points the
    // sheet has, 12700 to the point.
    let of = |path: &Path| stand_in(&part(path, "xl/drawings/drawing1.xml"));
    let place = |points: f32| {
        let row = |n: f32| (f64::from(points * n) * 12700.).round() as i64;
        ([65 * 9525, row(2.)], [127 * 9525, row(4.) + 19050])
    };
    assert_eq!(of(&file), place(book.row_points(sheet, 0)));

    // One made in zcel has it from the start.
    let made = dir.path().join("made.xlsx");
    let mut book = zcel_core::Book::new();
    let sheet = book.first_sheet();
    for row in 0..4 {
        book.set_input(sheet, zcel_core::CellRef::new(row, 0), "5")
            .unwrap();
    }
    let cell = zcel_core::CellRef::new(0, 0);
    let range = zcel_core::CellRange::single(cell);
    let funnel = book.chart_from_range(sheet, range, zcel_core::chart::ChartType::Funnel);
    let kind = DrawingKind::Chart(funnel.unwrap().into());
    book.add_drawing(sheet, to, kind, None).unwrap();
    zcel_io::save_as(&book, sheet, &made, None).unwrap();
    assert_eq!(of(&made), place(15.));
}
