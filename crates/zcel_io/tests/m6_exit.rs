//! M6's exit criterion: a workbook with tables, charts, images, pivot
//! tables and print settings round-trips unchanged, and what the book
//! holds of them can be laid out on a page and written as a PDF.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::print::{HeaderContext, Item};
use zcel_core::{Book, DrawingKind, SheetId};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

/// The parts of a package, by name.
fn parts(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

/// What the book holds beyond its cells, sheet by sheet, as text to
/// compare: tables, drawings, sparklines, pivot tables, print settings
/// and split panes.
fn beyond_the_grid(book: &Book) -> Vec<String> {
    let mut out = Vec::new();
    for table in book.tables() {
        out.push(format!(
            "table {} {} {:?} {:?}",
            table.name,
            table.range,
            table.style,
            table.columns.iter().map(|c| &c.name).collect::<Vec<_>>()
        ));
    }
    for pivot in book.pivot_tables() {
        out.push(format!(
            "pivot {} {} {:?} {:?} {:?} {:?} {:?}",
            pivot.name, pivot.range, pivot.source, pivot.rows, pivot.cols, pivot.data, pivot.style
        ));
    }
    for sheet in book.sheet_ids() {
        for drawing in book.drawings(sheet) {
            let kind = match &drawing.kind {
                DrawingKind::Picture(object) => {
                    let p = &object.picture().unwrap().picture;
                    format!("picture {:?} {} bytes", p.format, p.bytes.len())
                }
                DrawingKind::Chart(c) => format!("chart {:?}", c),
                DrawingKind::Shape(shape) => format!("shape {shape:?}"),
                DrawingKind::Diagram(shape) => format!("diagram {shape:?}"),
                DrawingKind::Slicer(slicer) => format!("slicer {slicer:?}"),
                DrawingKind::Timeline(timeline) => format!("timeline {timeline:?}"),
                DrawingKind::Control(control) => format!("control {control:?}"),
                DrawingKind::Embedded(o) => {
                    let bytes = o.picture.as_ref().map_or(0, |p| p.bytes.len());
                    format!("embedded {bytes} bytes")
                }
                DrawingKind::Signature(line) => format!("signature line {line:?}"),
                DrawingKind::Other(what) => format!("other {what}"),
            };
            out.push(format!(
                "drawing {} {:?} {kind}",
                drawing.name, drawing.anchor
            ));
        }
        if let Some(sparklines) = book.sparklines(sheet) {
            out.push(format!("sparklines {:?}", sparklines.groups()));
        }
        out.push(format!("page {:?}", book.page_setup(sheet)));
        out.push(format!("split {:?}", book.sheet_split(sheet)));
    }
    out
}

fn cells(book: &Book, sheet: SheetId) -> Vec<(String, String)> {
    let Some(used) = book.used_range(sheet) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in used.start.row..=used.end.row {
        for col in used.start.col..=used.end.col {
            let at = zcel_core::CellRef::new(row, col);
            if let Some(shown) = book.display(sheet, at) {
                out.push((at.to_string(), shown));
            }
        }
    }
    out
}

#[test]
fn tables_charts_images_pivots_and_print_settings_round_trip_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "tables.xlsx",
        "structured.xlsx",
        "charts.xlsx",
        "images.xlsx",
        "pivot.xlsx",
        "print.xlsx",
    ] {
        let source = corpus(name);
        let book = zcel_io::load(&source).unwrap().book;
        let out = dir.path().join(name);
        zcel_io::save_as(&book, book.first_sheet(), &out, Some(&source)).unwrap();
        let again = zcel_io::load(&out).unwrap().book;
        assert_eq!(beyond_the_grid(&again), beyond_the_grid(&book), "{name}");
        for (a, b) in book.sheet_ids().into_iter().zip(again.sheet_ids()) {
            assert_eq!(cells(&again, b), cells(&book, a), "{name}");
        }
        // The parts that hold them are the file's own, byte for byte.
        let (before, after) = (parts(&source), parts(&out));
        let kept = |part: &str| {
            [
                "xl/tables/",
                "xl/charts/",
                "xl/drawings/",
                "xl/media/",
                "xl/pivot",
                "xl/printerSettings/",
            ]
            .iter()
            .any(|dir| part.starts_with(dir))
        };
        let mut held = 0;
        for (part, bytes) in before.iter().filter(|(part, _)| kept(part)) {
            let saved = after.iter().find(|(p, _)| p == part);
            assert_eq!(saved.map(|(_, b)| b), Some(bytes), "{name}: {part}");
            held += 1;
        }
        if name != "print.xlsx" {
            assert!(held > 0, "{name} has parts to keep");
        }
        // And a second save changes nothing more.
        let twice = dir.path().join(format!("twice-{name}"));
        zcel_io::save_as(&again, again.first_sheet(), &twice, Some(&out)).unwrap();
        let third = zcel_io::load(&twice).unwrap().book;
        assert_eq!(beyond_the_grid(&third), beyond_the_grid(&book), "{name}");
    }
}

#[test]
fn tables_and_charts_are_laid_out_and_every_sheet_exports_a_pdf() {
    let dir = tempfile::tempdir().unwrap();
    for (name, wants) in [
        ("tables.xlsx", "a table's fill"),
        ("charts.xlsx", "a chart's shapes"),
        ("images.xlsx", "a picture"),
        ("pivot.xlsx", "a pivot table's fill"),
        ("print.xlsx", "its cells"),
    ] {
        let book = zcel_io::load(&corpus(name)).unwrap().book;
        let mut found = false;
        for sheet in book.sheet_ids() {
            let pages = zcel_io::layout_pages(
                &book,
                sheet,
                book.page_setup(sheet),
                &HeaderContext::default(),
            );
            let items = pages.iter().flat_map(|p| &p.items);
            found |= match name {
                "charts.xlsx" => items.clone().any(|i| matches!(i, Item::Shape { .. })),
                "images.xlsx" => items.clone().any(|i| matches!(i, Item::Image { .. })),
                "tables.xlsx" | "pivot.xlsx" => {
                    items.clone().any(|i| matches!(i, Item::Fill { .. }))
                }
                _ => items.clone().any(|i| matches!(i, Item::Text { .. })),
            };
            let pdf = dir
                .path()
                .join(format!("{name}-{}.pdf", sheet_number(&book, sheet)));
            let written = zcel_io::export_pdf(&book, sheet, &HeaderContext::default(), &pdf)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(written, pages.len(), "{name}");
            if written > 0 {
                let bytes = std::fs::read(&pdf).unwrap();
                assert!(bytes.starts_with(b"%PDF-1."), "{name}");
                assert!(bytes.ends_with(b"%%EOF\n"), "{name}");
            }
        }
        assert!(found, "{name} prints {wants}");
    }
}

fn sheet_number(book: &Book, sheet: SheetId) -> usize {
    book.sheet_ids()
        .iter()
        .position(|s| *s == sheet)
        .unwrap_or(0)
}
