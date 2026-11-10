//! Drawings through a load and a save: pictures are read with their
//! anchors, what the book did not touch stays as the file had it, and
//! moved, deleted and new pictures are written.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::{Anchor, Book, DrawingKind, Follows, Marker, Picture, SheetId};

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

fn part_of(package: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut bytes = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

fn text(path: &Path, name: &str) -> String {
    String::from_utf8(part(path, name).unwrap_or_else(|| panic!("no {name}"))).unwrap()
}

fn dot() -> Arc<Picture> {
    let bytes = include_bytes!("../examples/data/dot.png").to_vec();
    Arc::new(Picture::from_bytes(bytes, None).unwrap())
}

fn somewhere() -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(6, 9525, 8, 0),
        to: Marker::new(7, 0, 10, 19050),
        follows: Follows::Move,
        size: Some((600_000, 400_000)),
    }
}

fn first(book: &Book) -> SheetId {
    book.sheet_ids()[0]
}

#[test]
fn pictures_are_read_with_their_anchors() {
    let book = zcel_io::load(&corpus("images.xlsx")).unwrap().book;
    let sheet = first(&book);
    let drawings: Vec<_> = book.drawings(sheet).collect();
    assert_eq!(drawings.len(), 2);
    assert_eq!(drawings[0].name, "Picture 1");
    assert_eq!(drawings[1].description.as_deref(), Some("a blue square"));
    let (DrawingKind::Picture(a), DrawingKind::Picture(b)) = (&drawings[0].kind, &drawings[1].kind)
    else {
        panic!("both are pictures");
    };
    assert!(Arc::ptr_eq(a, b), "one image part, held once");
    assert_eq!(a.bytes[..], dot().bytes[..]);
    assert_eq!(
        drawings[1].anchor,
        Anchor::TwoCell {
            from: Marker::new(4, 0, 2, 0),
            to: Marker::new(5, 76200, 4, 76200),
            follows: Follows::Move,
            size: Some((685800, 457200)),
        }
    );
    assert!(drawings.iter().all(|d| d.source.is_some()));

    // A chart is known to be there, though not what it is.
    let charts = zcel_io::load(&corpus("charts.xlsx")).unwrap().book;
    assert_eq!(charts.drawings(first(&charts)).count(), 2);
}

#[test]
fn untouched_drawings_are_saved_as_the_file_had_them() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["images.xlsx", "charts.xlsx"] {
        let source = corpus(name);
        let book = zcel_io::load(&source).unwrap().book;
        let out = dir.path().join(name);
        zcel_io::save_as(&book, first(&book), &out, Some(&source)).unwrap();
        let drawing = "xl/drawings/drawing1.xml";
        assert_eq!(part(&out, drawing), part(&source, drawing), "{name}");
    }
}

#[test]
fn moved_deleted_and_new_pictures_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("images.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = first(&book);
    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    book.remove_drawing(sheet, ids[0]);
    book.set_drawing_anchor(sheet, ids[1], somewhere());
    let jpeg = Arc::new(
        Picture::from_bytes(vec![0xff, 0xd8, 0xff, 0xe0, 0, 2, 0xff, 0xd9], None).unwrap(),
    );
    book.add_drawing(
        sheet,
        Anchor::OneCell {
            from: Marker::new(0, 0, 12, 0),
            size: (95250, 95250),
        },
        DrawingKind::Picture(jpeg.clone()),
        Some("made in <zcel>".to_owned()),
    );
    book.add_drawing(sheet, somewhere(), DrawingKind::Picture(jpeg.clone()), None);
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();

    let xml = text(&out, "xl/drawings/drawing1.xml");
    assert!(
        !xml.contains(">228600</xdr:colOff>"),
        "the deleted one is gone"
    );
    assert!(xml.contains("descr=\"a blue square\""));
    assert!(xml.contains("descr=\"made in &lt;zcel&gt;\""));
    let types = text(&out, "[Content_Types].xml");
    assert_eq!(types.matches("Extension=\"jpeg\"").count(), 1);
    assert_eq!(
        part(&out, "xl/media/image2.jpeg").as_deref(),
        Some(&jpeg.bytes[..]),
        "one part for the image used twice"
    );
    assert!(part(&out, "xl/media/image3.jpeg").is_none());

    let again = zcel_io::load(&out).unwrap().book;
    let read: Vec<_> = again.drawings(first(&again)).collect();
    assert_eq!(read.len(), 3);
    assert_eq!(read[0].anchor, somewhere());
    assert_eq!(read[1].name, "Picture 1", "the freed name is used again");
    assert_eq!(read[1].description.as_deref(), Some("made in <zcel>"));
    assert!(matches!(
        read[1].anchor,
        Anchor::OneCell {
            size: (95250, 95250),
            ..
        }
    ));
    assert_eq!(read[2].anchor, somewhere());
    assert!(matches!(&read[2].kind, DrawingKind::Picture(p) if p.bytes == jpeg.bytes));

    // Saving again, in place, changes nothing: the new pictures are
    // written to the anchors and the image part they already have.
    let before = std::fs::read(&out).unwrap();
    zcel_io::save(&book, sheet, &out).unwrap();
    let same = text(&out, "xl/drawings/drawing1.xml").as_bytes()
        == part_of(&before, "xl/drawings/drawing1.xml");
    assert!(same, "the drawing part is rewritten the same");
    assert!(part(&out, "xl/media/image3.jpeg").is_none());
    let twice = zcel_io::load(&out).unwrap().book;
    let anchors =
        |book: &Book| -> Vec<Anchor> { book.drawings(first(book)).map(|d| d.anchor).collect() };
    assert_eq!(anchors(&twice), anchors(&again));
}

#[test]
fn deleting_every_drawing_leaves_an_empty_part() {
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("charts.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = first(&book);
    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    // One chart moves, one goes.
    book.set_drawing_anchor(sheet, ids[0], somewhere());
    book.remove_drawing(sheet, ids[1]);
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let xml = text(&out, "xl/drawings/drawing1.xml");
    assert_eq!(xml.matches("<xdr:graphicFrame").count(), 1);
    assert!(xml.contains("<xdr:col>6</xdr:col><xdr:colOff>9525</xdr:colOff>"));
    assert!(xml.contains("<c:chart "), "the chart is still bound in");

    for id in ids {
        book.remove_drawing(sheet, id);
    }
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let xml = text(&out, "xl/drawings/drawing1.xml");
    assert!(!xml.contains("Anchor"));
    assert_eq!(zcel_io::load(&out).unwrap().book.drawings(sheet).count(), 0);
}

#[test]
fn a_new_book_and_a_new_sheet_get_drawing_parts() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = first(&book);
    book.add_drawing(sheet, somewhere(), DrawingKind::Picture(dot()), None);
    let out = dir.path().join("new.xlsx");
    zcel_io::save(&book, sheet, &out).unwrap();
    let sheet_xml = text(&out, "xl/worksheets/sheet1.xml");
    assert!(sheet_xml.contains("<drawing r:id=\"rId1\"/>"));
    let rels = text(&out, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(rels.contains("../drawings/drawing1.xml"));
    assert!(text(&out, "[Content_Types].xml").contains("/xl/drawings/drawing1.xml"));
    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(again.drawings(first(&again)).count(), 1);

    // A copied sheet takes its pictures to a part of its own, and a
    // sheet with links keeps them beside the drawing.
    let source = corpus("images.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = first(&book);
    let copy = book.duplicate_sheet(sheet).unwrap();
    assert_eq!(book.drawings(copy).count(), 2);
    let out = dir.path().join("copy.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    assert_eq!(
        part(&out, "xl/drawings/drawing1.xml"),
        part(&source, "xl/drawings/drawing1.xml")
    );
    let again = zcel_io::load(&out).unwrap().book;
    let sheets = again.sheet_ids();
    assert_eq!(again.drawings(sheets[1]).count(), 2);
    assert_eq!(
        again.drawings(sheets[1]).next().map(|d| d.anchor),
        again.drawings(sheets[0]).next().map(|d| d.anchor)
    );
}

#[test]
fn charts_are_read_and_their_ranges_follow_edits_into_the_file() {
    use zcel_core::chart::PlotKind;
    use zcel_core::{Axis, LineEdit};
    let dir = tempfile::tempdir().unwrap();
    let source = corpus("charts.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = first(&book);
    let charts: Vec<_> = book
        .drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some(chart.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(charts.len(), 2);
    assert!(matches!(
        charts[0].plots[0].kind,
        PlotKind::Bar {
            horizontal: false,
            ..
        }
    ));
    assert!(matches!(charts[1].plots[0].kind, PlotKind::Line { .. }));
    let data = book.chart_data(sheet, &charts[0]);
    assert_eq!(data.title.as_deref(), Some("Columns"));
    assert_eq!(
        data.plots[0][0].categories,
        ["Jan", "Feb", "Mar", "Apr", "May"]
    );
    assert_eq!(
        data.plots[0][0].values,
        [Some(10.), Some(40.), Some(50.), Some(20.), Some(10.)]
    );

    // Untouched, the chart parts are saved as they were; after a row goes
    // in above the data and the sheet is renamed, the ranges say so.
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    assert_eq!(
        part(&out, "xl/charts/chart1.xml"),
        part(&source, "xl/charts/chart1.xml")
    );
    book.edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 1))
        .unwrap();
    book.rename_sheet(sheet, "Q1 & Q2").unwrap();
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let xml = text(&out, "xl/charts/chart1.xml");
    assert!(
        xml.contains("<c:f>'Q1 &amp; Q2'!$B$3:$B$7</c:f>"),
        "values moved"
    );
    assert!(
        xml.contains("<c:f>'Q1 &amp; Q2'!$A$3:$A$7</c:f>"),
        "categories moved"
    );
    assert!(!xml.contains("Charts!"));
    assert!(text(&out, "xl/charts/chart2.xml").contains("$C$3:$C$7"));

    let again = zcel_io::load(&out).unwrap().book;
    let sheet = first(&again);
    let chart = again
        .drawings(sheet)
        .find_map(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some(chart.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        again.chart_data(sheet, &chart).plots[0][0].values,
        data.plots[0][0].values
    );
}
