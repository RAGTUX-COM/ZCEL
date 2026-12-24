//! Shapes: what Excel drew of every shape of `shapes.xlsx`, measured in its
//! PDFs (`shapes.measured.txt`), against what zcel draws; and shapes and
//! groups moved, sized and linked through a save.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::print::Font;
use zcel_core::shape::mark::{Mark, Segment, bounds};
use zcel_core::shape::{Object, ObjectKind};
use zcel_core::{Anchor, Axis, Book, Drawing, DrawingKind, Follows, LineEdit, Marker, SheetId};
use zcel_io::FontBook;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn shapes() -> Book {
    zcel_io::load(&fixture("shapes.xlsx")).unwrap().book
}

fn object(drawing: &Drawing) -> &Object {
    match &drawing.kind {
        DrawingKind::Shape(object) => object,
        other => panic!("{} is {other:?}", drawing.name),
    }
}

fn named<'a>(book: &'a Book, sheet: &str, name: &str) -> (SheetId, &'a Drawing) {
    let sheet = book.sheet_by_name(sheet).unwrap();
    let drawing = book.drawings(sheet).find(|d| d.name == name);
    (sheet, drawing.unwrap_or_else(|| panic!("no {name}")))
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// How far a point is from the nearest edge of a path.
fn distance(path: &[Segment], at: (f64, f64)) -> f64 {
    let mut nearest = f64::INFINITY;
    let mut edge = |a: (f64, f64), b: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let along = ((at.0 - a.0) * dx + (at.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-12);
        let along = along.clamp(0., 1.);
        let to = (a.0 + dx * along - at.0, a.1 + dy * along - at.1);
        nearest = nearest.min(to.0.hypot(to.1));
    };
    let (mut start, mut now) = ((0., 0.), (0., 0.));
    for segment in path {
        match *segment {
            Segment::Move(p) => (start, now) = (p, p),
            Segment::Line(p) => {
                edge(now, p);
                now = p;
            }
            Segment::Cubic(a, b, p) => {
                let from = now;
                for i in 1..=16 {
                    let t = f64::from(i) / 16.;
                    let u = 1. - t;
                    let of = |f: f64, a: f64, b: f64, p: f64| {
                        f * u * u * u + 3. * a * u * u * t + 3. * b * u * t * t + p * t * t * t
                    };
                    let next = (of(from.0, a.0, b.0, p.0), of(from.1, a.1, b.1, p.1));
                    edge(now, next);
                    now = next;
                }
            }
            Segment::Close => {
                edge(now, start);
                now = start;
            }
        }
    }
    nearest
}

#[test]
fn every_preset_has_the_outline_excel_draws() {
    let book = shapes();
    let measured = std::fs::read_to_string(fixture("shapes.measured.txt")).unwrap();
    let mut far = Vec::new();
    let mut seen = 0;
    for block in measured.split("\nshape ").skip(1) {
        let mut lines = block.lines();
        let head: Vec<&str> = lines.next().unwrap().split(' ').collect();
        let name = head[0];
        // Points in the file, pixels here.
        let pixels = |points: &str| points.parse::<f64>().unwrap() * 4. / 3.;
        let size = (pixels(head[1]), pixels(head[2]));
        let (sheet, drawing) = ["Presets 1", "Presets 2", "Presets 3"]
            .iter()
            .filter_map(|s| book.sheet_by_name(s))
            .find_map(|s| Some((s, book.drawings(s).find(|d| d.name == name)?)))
            .unwrap();
        let marks = book.shape_marks(sheet, object(drawing), size, FontBook::system());
        let paths = |line: bool| -> Vec<&Vec<Segment>> {
            marks
                .iter()
                .filter_map(|m| match m {
                    Mark::Fill { path, .. } if !line => Some(path),
                    Mark::Stroke { path, .. } if line => Some(path),
                    _ => None,
                })
                .collect()
        };
        let (fills, strokes) = (paths(false), paths(true));
        let (mut filled, mut lined) = (0, 0);
        for line in lines {
            let mut words = line.split(' ');
            let kind = words.next().unwrap();
            if kind == "text" {
                break;
            }
            let numbers: Vec<f64> = words.map(pixels).collect();
            let mut check = |paths: &[&Vec<Segment>], index: usize| {
                let Some(path) = paths.get(index) else {
                    far.push(format!("{name}: no {kind} {index}"));
                    return;
                };
                for at in numbers.as_chunks::<2>().0 {
                    let off = distance(path, (at[0], at[1]));
                    if off > 1.25 {
                        far.push(format!("{name} {kind} {index}: {at:?} is {off:.1} off"));
                    }
                }
            };
            if kind != "line" {
                check(&fills, filled);
                filled += 1;
            }
            if kind != "fill" {
                check(&strokes, lined);
                lined += 1;
            }
        }
        if (filled, lined) != (fills.len(), strokes.len()) {
            far.push(format!(
                "{name}: Excel paints {filled} and {lined} paths, zcel {} and {}",
                fills.len(),
                strokes.len()
            ));
        }
        seen += 1;
    }
    assert_eq!(seen, 182);
    assert!(far.is_empty(), "{} off:\n{}", far.len(), far.join("\n"));
}

#[test]
fn text_is_set_where_excel_sets_it() {
    let fonts = FontBook::system();
    let calibri = Font {
        family: "Calibri".into(),
        size: 11.,
        bold: false,
        italic: false,
    };
    if !fonts
        .face_for(&calibri)
        .is_some_and(|(name, _)| name.contains("Calibri"))
    {
        eprintln!("skipped: the measurements are of Calibri, which is not here");
        return;
    }
    let book = shapes();
    let sheet = book.sheet_by_name("Text").unwrap();
    let boxes: Vec<_> = book.drawings(sheet).collect();
    let measured = std::fs::read_to_string(fixture("shapes.measured.txt")).unwrap();
    let mut off = Vec::new();
    let mut seen = 0;
    for line in measured.lines().filter_map(|l| l.strip_prefix("text ")) {
        let mut words = line.splitn(5, ' ');
        let mut number = || words.next().unwrap().parse::<f64>().unwrap();
        let (index, width, x, y) = (
            number() as usize,
            number() * 4. / 3.,
            number() * 4. / 3.,
            number() * 4. / 3.,
        );
        let text = words.next().unwrap();
        let marks = book.shape_marks(sheet, object(boxes[index]), (width, 320. / 3.), fonts);
        let first = text.split(' ').next().unwrap();
        let near = marks.iter().any(|m| match m {
            Mark::Text { text, place, .. } => {
                let at = place.apply((0., 0.));
                (text.starts_with(first) || first.starts_with(text.as_str()))
                    && (at.0 - x).abs() < 1.5
                    && (at.1 - y).abs() < 1.5
            }
            _ => false,
        });
        if !near {
            off.push(format!("{} {x:.1} {y:.1} {text}", boxes[index].name));
        }
        seen += 1;
    }
    assert!(seen > 45);
    assert!(off.is_empty(), "{}", off.join("\n"));
}

#[test]
fn shapes_and_groups_moved_and_sized_are_saved_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = shapes();
    let to = |w: i64, h: i64| Anchor::TwoCell {
        from: Marker::new(8, 12_700, 40, 25_400),
        to: Marker::new(9, 0, 41, 0),
        follows: Follows::MoveAndSize,
        size: Some((w, h)),
    };
    let (looks, turned) = named(&book, "Looks", "turned 90");
    let turned = turned.id;
    let (groups, nested) = named(&book, "Groups", "nested");
    let (nested, before) = (nested.id, object(nested).clone());
    book.set_drawing_anchor(looks, turned, to(500_000, 1_500_000));
    book.set_drawing_anchor(groups, nested, to(3_000_000, 2_000_000));
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, looks, &out, Some(&fixture("shapes.xlsx"))).unwrap();

    // Its box is around the shape on its side; its own extent is not.
    let xml = part(&out, "xl/drawings/drawing4.xml");
    assert!(xml.contains("<a:ext cx=\"1500000\" cy=\"500000\"/>"));
    // Only the group itself is sized: its members are in its own plane.
    let xml = part(&out, "xl/drawings/drawing7.xml");
    assert_eq!(xml.matches("cx=\"3000000\" cy=\"2000000\"").count(), 1);

    let again = zcel_io::load(&out).unwrap().book;
    let (sheet, drawing) = named(&again, "Looks", "turned 90");
    assert_eq!(drawing.anchor, to(500_000, 1_500_000));
    let marks = again.shape_marks(sheet, object(drawing), (50., 150.), FontBook::system());
    let [l, t, r, b] = bounds(&marks[..1]).unwrap();
    for (is, wanted) in [(l, 0.), (t, 0.), (r, 50.), (b, 150.)] {
        assert!((is - wanted).abs() < 1., "{l} {t} {r} {b}");
    }
    let (_, drawing) = named(&again, "Groups", "nested");
    let (ObjectKind::Group { members: a, .. }, ObjectKind::Group { members: b, .. }) =
        (&before.kind, &object(drawing).kind)
    else {
        panic!("a group");
    };
    assert_eq!(a, b);
}

#[test]
fn a_linked_shape_follows_its_cell_through_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = shapes();
    let sheet = book.sheet_by_name("Text").unwrap();
    book.edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 2))
        .unwrap();
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&fixture("shapes.xlsx"))).unwrap();
    assert!(part(&out, "xl/drawings/drawing6.xml").contains("textlink=\"Text!$Z$3\""));
    let again = zcel_io::load(&out).unwrap().book;
    let (sheet, drawing) = named(&again, "Text", "linked");
    let marks = again.shape_marks(sheet, object(drawing), (200., 100.), FontBook::system());
    let words: String = marks
        .iter()
        .filter_map(|m| match m {
            Mark::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(words.replace(' ', ""), "Fromacell");
}
