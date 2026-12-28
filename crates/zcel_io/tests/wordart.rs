//! WordArt: what Excel drew of the letters of `wordart.xlsx`, measured in
//! its PDFs (`wordart.measured.txt`), against what zcel draws; and what
//! Excel writes of its WordArt gallery (`wordart-gallery.xlsx`) and of its
//! Text Effects menu (`wordart-applied.xlsx`, `wordart-cleared.xlsx`)
//! against what zcel writes.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::print::Font;
use zcel_core::shape::mark::{Mark, Segment, flatten};
use zcel_core::shape::warp::Warp;
use zcel_core::shape::{Fill, Object, ObjectKind};
use zcel_core::{Anchor, Book, Drawing, DrawingKind, Marker, SheetId};
use zcel_io::FontBook;
use zcel_io::shapes::{self, BodyEdit, EffectKind, EffectPart, LetterEdit, NewShape, ShapeEdit};

/// Pixels to the point.
const POINT: f64 = 4. / 3.;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn book() -> Book {
    zcel_io::load(&fixture("wordart.xlsx")).unwrap().book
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

/// Whether the fonts the fixture is set in are here.
fn is_measurable() -> bool {
    let has = |family: &str| {
        let font = Font {
            family: family.into(),
            size: 11.,
            bold: true,
            italic: false,
        };
        let face = FontBook::system().face_for(&font);
        face.is_some_and(|(name, _)| name.contains(family))
    };
    let all = ["Calibri", "Arial", "Times New Roman", "Segoe UI"];
    let here = all.into_iter().all(has);
    if !here {
        eprintln!("skipped: the measurements are of fonts that are not here");
    }
    here
}

/// The marks of a shape at the size it has in the file.
fn marks(book: &Book, sheet: SheetId, drawing: &Drawing) -> Vec<Mark> {
    let object = object(drawing);
    let size = (object.place.w / 9525., object.place.h / 9525.);
    book.shape_marks(sheet, object, size, FontBook::system())
}

/// What is measured of a shape: a word, and the figures after it.
type Lines = Vec<(String, String)>;

/// The shapes measured: sheet, name and the lines about each.
fn measured() -> Vec<(String, String, Lines)> {
    let text = std::fs::read_to_string(fixture("wordart.measured.txt")).unwrap();
    let blocks = text.split("\nshape ").skip(1).map(|block| {
        let mut lines = block.lines();
        let (sheet, name) = lines.next().unwrap().split_once('|').unwrap();
        let lines = lines.filter_map(|l| l.split_once(' '));
        let lines = lines.map(|(a, b)| (a.to_owned(), b.to_owned()));
        (sheet.to_owned(), name.to_owned(), lines.collect())
    });
    blocks.collect()
}

const CELL: f64 = 6.;
const COLS: usize = 51;
const ROWS: usize = 17;

/// How the squares the measured file tells of look when zcel draws them.
fn cells(marks: &[Mark]) -> Vec<[f64; 3]> {
    const FINE: usize = 4;
    let scale = FINE as f64 / POINT;
    let (left, top) = (-9. * POINT, -15. * POINT);
    let mut out = vec![[255.; 3]; COLS * ROWS];
    let Some(raster) = zcel_io::raster::draw(marks, scale, None, FontBook::system()) else {
        return out;
    };
    let from = |at: f64, start: f64| ((at - start) * scale).round() as i64;
    let (x, y) = (from(raster.rect[0], left), from(raster.rect[1], top));
    let side = CELL as i64 * FINE as i64;
    for (i, pixel) in raster.rgba.as_chunks::<4>().0.iter().enumerate() {
        let (px, py) = (
            i as i64 % i64::from(raster.width) + x,
            i as i64 / i64::from(raster.width) + y,
        );
        let (col, row) = (px.div_euclid(side), py.div_euclid(side));
        if (0..COLS as i64).contains(&col) && (0..ROWS as i64).contains(&row) {
            let cell = &mut out[row as usize * COLS + col as usize];
            let alpha = f64::from(pixel[3]) / 255.;
            for (of, v) in cell.iter_mut().zip(pixel) {
                *of -= (255. - f64::from(*v)) * alpha / (side * side) as f64;
            }
        }
    }
    out
}

/// The mean and the greatest difference of a channel, over the squares
/// that either program drew in.
fn difference(ours: &[[f64; 3]], theirs: &[[f64; 3]]) -> (f64, f64) {
    let (mut sum, mut most, mut count) = (0., 0f64, 0.);
    for (a, b) in ours.iter().zip(theirs) {
        if a.iter().chain(b).all(|v| *v >= 252.) {
            continue;
        }
        for (a, b) in a.iter().zip(b) {
            sum += (a - b).abs();
            most = most.max((a - b).abs());
            count += 1.;
        }
    }
    (sum / f64::max(count, 1.), most)
}

/// How far letters may differ from Excel's: the mean and the greatest
/// difference of a channel from 0 to 255 over squares of six points.
const LETTERS: (f64, f64) = (5.5, 32.);

/// And those known to differ more.
const LETTERS_APART: [(&str, f64, f64); 4] = [
    // Excel gives these a bevel, which zcel does not draw.
    ("Presets|preset 4", 7., 25.),
    ("Presets|preset 9", 7.5, 36.),
    // The dashes begin elsewhere along the edge.
    ("Letters|dashed", 11.5, 55.),
    // Excel cuts the image of what hangs below the line at the line.
    ("Effects|reflection deep", 3.5, 66.),
];

/// How far the corners of transformed letters may be from Excel's, in
/// points: the mean and the greatest.
const TRANSFORMS: (f64, f64) = (0.5, 1.8);

/// And those known to be further off.
const TRANSFORMS_APART: [(&str, f64, f64); 7] = [
    // Excel's own letters stop short of the ends of these paths.
    ("Transforms|textRingOutside", 1.7, 11.),
    ("Transforms|textCirclePour", 0.7, 6.),
    ("Transforms|textCanUp", 1.4, 5.5),
    // Excel leaves out a third line, and its width with it.
    ("Transforms of lines|textWave1 long", 1.6, 9.5),
    // How wide lines over several pairs of paths are beside each other.
    ("Transforms of lines|textButtonPour three", 3.2, 22.),
    ("Transforms of lines|textButtonPour four", 7., 30.),
    ("Transforms of lines|textDeflateInflate three", 1.2, 9.),
];

/// The limits of `name`: its own, or everyone's.
fn limits(apart: &[(&str, f64, f64)], name: &str, all: (f64, f64)) -> (f64, f64) {
    let own = apart.iter().find(|(n, ..)| *n == name);
    own.map_or(all, |(_, mean, most)| (*mean, *most))
}

#[test]
fn letters_look_as_excel_draws_them() {
    if !is_measurable() {
        return;
    }
    let book = book();
    let mut off = Vec::new();
    let mut seen = 0;
    for (sheet, name, lines) in measured() {
        let Some((_, line)) = lines.iter().find(|(kind, _)| kind == "cells") else {
            continue;
        };
        let mut theirs = vec![[255.; 3]; COLS * ROWS];
        for cell in line.split(' ') {
            let mut words = cell.split(',');
            let mut number = || words.next().unwrap().parse::<usize>().unwrap();
            let (col, row) = (number(), number());
            let color = u32::from_str_radix(words.next().unwrap(), 16).unwrap();
            theirs[row * COLS + col] = [16, 8, 0].map(|shift| f64::from(color >> shift & 0xff));
        }
        let (id, drawing) = named(&book, &sheet, &name);
        let ours = cells(&marks(&book, id, drawing));
        let (mean, most) = difference(&ours, &theirs);
        seen += 1;
        if std::env::var_os("ZCEL_WORDART_SHOW").is_some() {
            println!("{sheet}|{name}: mean {mean:.1}, most {most:.0}");
        }
        let limit = limits(&LETTERS_APART, &format!("{sheet}|{name}"), LETTERS);
        if mean > limit.0 || most > limit.1 {
            off.push(format!("{sheet}|{name}: mean {mean:.1}, most {most:.0}"));
        }
    }
    assert!(seen > 50);
    assert!(off.is_empty(), "{} off:\n{}", off.len(), off.join("\n"));
}

/// How far a point is from the nearest edge of what is drawn.
fn distance(edges: &[Vec<(f64, f64)>], at: (f64, f64)) -> f64 {
    let mut nearest = f64::INFINITY;
    for points in edges {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let along = ((at.0 - a.0) * dx + (at.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-12);
            let along = along.clamp(0., 1.);
            let to = (a.0 + dx * along - at.0, a.1 + dy * along - at.1);
            nearest = nearest.min(to.0.hypot(to.1));
        }
    }
    nearest
}

fn edges(marks: &[Mark]) -> Vec<Vec<(f64, f64)>> {
    let paths = marks.iter().filter_map(|m| match m {
        Mark::Fill { path, .. } => Some(path),
        _ => None,
    });
    let of = |path: &Vec<Segment>| {
        flatten(path).into_iter().map(|(mut points, closed)| {
            if closed {
                points.push(points[0]);
            }
            points
        })
    };
    paths.flat_map(of).collect()
}

#[test]
fn transforms_put_letters_where_excel_does() {
    if !is_measurable() {
        return;
    }
    let book = book();
    let mut far = Vec::new();
    let mut seen = 0;
    for (sheet, name, lines) in measured() {
        let Some((_, line)) = lines.iter().find(|(kind, _)| kind == "points") else {
            continue;
        };
        let numbers: Vec<f64> = line
            .split(' ')
            .map(|n| n.parse::<f64>().unwrap() * POINT)
            .collect();
        let (id, drawing) = named(&book, &sheet, &name);
        let edges = edges(&marks(&book, id, drawing));
        let points = numbers.as_chunks::<2>().0;
        let offs = points
            .iter()
            .map(|p| distance(&edges, (p[0], p[1])) / POINT);
        let offs: Vec<f64> = offs.collect();
        let mean = offs.iter().sum::<f64>() / offs.len() as f64;
        let most = offs.iter().copied().fold(0., f64::max);
        seen += 1;
        if std::env::var_os("ZCEL_WORDART_SHOW").is_some() {
            println!("{sheet}|{name}: mean {mean:.2}, most {most:.2}");
        }
        let limit = limits(&TRANSFORMS_APART, &format!("{sheet}|{name}"), TRANSFORMS);
        if mean > limit.0 || most > limit.1 {
            far.push(format!("{sheet}|{name}: mean {mean:.2}, most {most:.2}"));
        }
    }
    assert!(seen > 60);
    assert!(far.is_empty(), "{} off:\n{}", far.len(), far.join("\n"));
}

/// The one drawing of the first sheet of a fixture called `name`.
fn of_first(book: &Book, name: &str) -> Drawing {
    let mut all = book.drawings(book.first_sheet());
    let found = all.find(|d| d.name == name);
    found.unwrap_or_else(|| panic!("no {name}")).clone()
}

fn load(name: &str) -> Book {
    zcel_io::load(&fixture(name)).unwrap().book
}

/// From the first `from` in `xml` to the end of the next `to`.
fn between<'a>(xml: &'a str, from: &str, to: &str) -> &'a str {
    let start = xml
        .find(from)
        .unwrap_or_else(|| panic!("no {from} in {xml}"));
    let end = xml[start..].find(to).unwrap() + start + to.len();
    &xml[start..end]
}

fn xml(drawing: &Drawing) -> &str {
    &drawing.source.as_ref().unwrap().0
}

/// What a shape's element says of it, without its number, its name and
/// where it is.
fn said(drawing: &Drawing) -> String {
    let xml = between(xml(drawing), "<xdr:sp ", "</xdr:sp>");
    let name = between(xml, "<xdr:cNvPr", "<xdr:cNvSpPr");
    let place = between(xml, "<a:off", "/>");
    let size = between(xml, "<a:ext c", "/>");
    xml.replace(name, "<xdr:cNvSpPr")
        .replace(place, "")
        .replace(size, "")
}

#[test]
fn new_wordart_is_written_as_excel_writes_it() {
    let book = load("wordart-gallery.xlsx");
    let styles = shapes::wordart_styles();
    assert_eq!(styles.len(), 20);
    for (n, style) in styles.iter().enumerate() {
        let theirs = of_first(&book, &format!("G{n}"));
        let ours = shapes::new_wordart(
            &NewShape {
                preset: "rect",
                name: "Rectangle 1".into(),
                text_box: false,
                heads: (false, false),
                flips: (false, false),
                anchor: Anchor::OneCell {
                    from: Marker::default(),
                    size: (3_966_792, 937_693),
                },
                at: [0, 0, 3_966_792, 937_693],
            },
            style,
        );
        assert_eq!(said(&ours), said(&theirs), "{}", style.name);
        assert!(xml(&ours).starts_with("<xdr:oneCellAnchor"));
        assert!(matches!(theirs.anchor, Anchor::OneCell { .. }));
        // It is read as it was written.
        assert_eq!(object(&ours).kind, object(&theirs).kind, "{}", style.name);
        // And there again after a save.
        let mut new = Book::new();
        let sheet = new.first_sheet();
        new.paste_drawing(sheet, ours.clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.xlsx");
        zcel_io::save_as(&new, sheet, &path, None).unwrap();
        let back = zcel_io::load(&path).unwrap().book;
        let back = back.drawings(back.first_sheet()).next().unwrap();
        assert_eq!(object(back).kind, object(&ours).kind, "{}", style.name);
    }
}

/// A shape's letters and the body of its text after `edit`, against those
/// of Excel's shape `name`.
fn same_text(plain: &Drawing, edits: &[ShapeEdit], theirs: &Drawing) {
    let ours = shapes::edited(plain, edits).unwrap();
    let run = |d: &Drawing| between(xml(d), "<a:rPr", "<a:t>").to_owned();
    let body = |d: &Drawing| between(xml(d), "<a:bodyPr", "<a:lstStyle/>").to_owned();
    assert_eq!(run(&ours), run(theirs), "{}", theirs.name);
    assert_eq!(body(&ours), body(theirs), "{}", theirs.name);
}

#[test]
fn styles_and_effects_are_given_to_letters_as_excel_gives_them() {
    let applied = load("wordart-applied.xlsx");
    let plain = of_first(&applied, "off Transform");
    let styles = shapes::wordart_styles();
    for n in [0, 4, 6, 8, 14, 19] {
        let edit = ShapeEdit::WordArt(Some(styles[n]));
        same_text(&plain, &[edit], &of_first(&applied, &format!("style {n}")));
    }
    // Taken off again, whatever it was.
    let cleared = load("wordart-cleared.xlsx");
    for n in [4, 6, 8] {
        let edits = [
            ShapeEdit::WordArt(Some(styles[n])),
            ShapeEdit::WordArt(None),
        ];
        same_text(&plain, &edits, &of_first(&cleared, &format!("cleared {n}")));
    }
    let mut transforms = 0;
    for (name, warp) in shapes::TRANSFORMS.iter().flat_map(|(_, all)| *all) {
        let edit = ShapeEdit::Body(BodyEdit::Warp(Some(warp)));
        same_text(&plain, &[edit], &of_first(&applied, &format!("T {name}")));
        transforms += 1;
    }
    assert_eq!(transforms, 40);
    let bent = ShapeEdit::Body(BodyEdit::Warp(Some("textWave1")));
    let flat = ShapeEdit::Body(BodyEdit::Warp(None));
    same_text(&plain, &[bent, flat], &plain);
    let look = |all: &[shapes::Look], name: &str| {
        let look = all.iter().find(|l| l.name == name);
        ShapeEdit::Letters(LetterEdit::Look(*look.unwrap()))
    };
    let shadow = |name: &str| {
        let all: Vec<_> = shapes::text_shadows()
            .iter()
            .flat_map(|(_, l)| l.iter().copied())
            .collect();
        look(&all, name)
    };
    for name in [
        "Offset: Bottom Right",
        "Inside: Center",
        "Perspective: Below",
    ] {
        let theirs = of_first(&applied, &format!("Shadow {name}"));
        same_text(&plain, &[shadow(name)], &theirs);
    }
    let half = "Half Reflection: 4 point offset";
    let reflection = look(shapes::text_reflections(), half);
    let theirs = of_first(&applied, &format!("Reflection {half}"));
    same_text(&plain, &[reflection], &theirs);
    // Two at once are in one list, whichever came first.
    let glow = look(shapes::glows(), "Glow: 8 point; Accent color 2");
    let both = [shadow("Offset: Bottom Right"), glow];
    same_text(&plain, &both, &of_first(&applied, "two on"));
    for (on, kind) in [
        ("Offset: Bottom Right", EffectKind::Shadow),
        ("Inside: Center", EffectKind::Shadow),
    ] {
        let off = ShapeEdit::Letters(LetterEdit::NoEffect(kind));
        same_text(
            &plain,
            &[shadow(on), off],
            &of_first(&applied, "off Shadow"),
        );
    }
}

/// What zcel makes of the letters Excel was asked for in
/// `wordart-applied.xlsx` and `wordart-gallery.xlsx`, under the same names,
/// for `tools/oracle/windows/read-wordart.ps1`: in a new file, and in
/// Excel's own with its shapes changed.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn letters_for_excel_to_read() {
    let dir = PathBuf::from(std::env::var_os("ZCEL_ORACLE_DIR").unwrap());
    let applied = load("wordart-applied.xlsx");
    // A copy, as one is pasted into another book.
    let plain = of_first(&applied, "off Transform");
    let plain = zcel_io::copied_drawing(&applied, applied.first_sheet(), &plain, None).unwrap();
    let mut all: Vec<(String, ShapeEdit)> = Vec::new();
    for n in [0, 4, 6, 8, 14, 19] {
        all.push((format!("style {n}"), styled_as(n)));
    }
    for (name, warp) in shapes::TRANSFORMS.iter().flat_map(|(_, all)| *all) {
        let edit = ShapeEdit::Body(BodyEdit::Warp(Some(warp)));
        all.push((format!("T {name}"), edit));
    }
    let shadows = shapes::text_shadows();
    let shadows = shadows.iter().flat_map(|(_, l)| l.iter());
    let looks = shadows.map(|l| (format!("Shadow {}", l.name), l));
    let reflections = shapes::text_reflections().iter();
    let looks = looks.chain(reflections.map(|l| (format!("Reflection {}", l.name), l)));
    let looks = looks.chain(
        shapes::glows()
            .iter()
            .map(|l| (format!("Glow {}", l.name), l)),
    );
    all.extend(looks.map(|(name, l)| (name, ShapeEdit::Letters(LetterEdit::Look(*l)))));

    let mut new = Book::new();
    let sheet = new.first_sheet();
    let mut worked = applied;
    let worked_sheet = worked.first_sheet();
    for (n, (name, edit)) in all.iter().enumerate() {
        let mut ours = shapes::edited(&plain, std::slice::from_ref(edit)).unwrap();
        ours.name.clone_from(name);
        let n = n as u32;
        let place = |col, row| Marker {
            col,
            row,
            ..Marker::default()
        };
        ours.anchor = Anchor::OneCell {
            from: place(n % 8 * 2, n / 8 * 5),
            size: (1_270_000, 762_000),
        };
        // One with a number at its end is given another when it is pasted.
        let id = new.paste_drawing(sheet, ours.clone()).unwrap();
        let mut pasted = new.drawing(sheet, id).unwrap().clone();
        pasted.name.clone_from(name);
        new.set_drawing(sheet, pasted);
        let theirs = worked.drawings(worked_sheet).find(|d| d.name == *name);
        if let Some(theirs) = theirs.cloned() {
            // Another look first, so that it is changed and not only kept.
            let warp = |name| ShapeEdit::Body(BodyEdit::Warp(name));
            let edits = [warp(Some("textWave1")), warp(None), edit.clone()];
            worked.set_drawing(worked_sheet, shapes::edited(&theirs, &edits).unwrap());
        }
    }
    for (n, style) in shapes::wordart_styles().iter().enumerate() {
        let made = NewShape {
            preset: "rect",
            name: format!("G{n}"),
            text_box: false,
            heads: (false, false),
            flips: (false, false),
            anchor: Anchor::OneCell {
                from: Marker {
                    row: 60 + 5 * n as u32,
                    ..Marker::default()
                },
                size: (3_966_792, 937_693),
            },
            at: [0, 0, 3_966_792, 937_693],
        };
        new.paste_drawing(sheet, shapes::new_wordart(&made, style))
            .unwrap();
    }
    zcel_io::save_as(&new, sheet, &dir.join("wordart-new.xlsx"), None).unwrap();
    let path = dir.join("wordart-worked.xlsx");
    std::fs::copy(fixture("wordart-applied.xlsx"), &path).unwrap();
    zcel_io::save(&worked, worked_sheet, &path).unwrap();
}

/// A new box of text to try things on.
fn sample(text: &str) -> Drawing {
    let new = shapes::new_shape(&NewShape {
        preset: "rect",
        name: "Box 1".into(),
        text_box: true,
        heads: (false, false),
        flips: (false, false),
        anchor: Anchor::OneCell {
            from: Marker::default(),
            size: (2_540_000, 1_270_000),
        },
        at: [0, 0, 2_540_000, 1_270_000],
    });
    shapes::edited(&new, &[ShapeEdit::Text(text.into())]).unwrap()
}

#[test]
fn numbers_of_an_effect_are_those_of_the_letters() {
    let plain = sample("Hello");
    let letters = |edit| ShapeEdit::Letters(edit);
    let edits = [
        letters(LetterEdit::Effect(EffectKind::Glow, EffectPart::Size, 12.)),
        letters(LetterEdit::Effect(
            EffectKind::Reflection,
            EffectPart::Size,
            0.4,
        )),
    ];
    let new = shapes::edited(&plain, &edits).unwrap();
    let zcel_core::shape::ObjectKind::Shape(shape) = &object(&new).kind else {
        panic!("no shape");
    };
    assert!(shape.effects.is_none(), "the shape's own are others");
    let look = &shape.text.as_ref().unwrap().paragraphs[0].runs[0].look;
    assert_eq!(look.effects.glow.as_ref().unwrap().0, 12. * 12_700.);
    assert_eq!(look.effects.reflection.as_ref().unwrap().to.1, 0.4);
}

/// `drawing` with `was` in its element made `now`, as a file would have it.
fn crafted(drawing: &Drawing, was: &str, now: &str) -> Drawing {
    let (xml, anchor) = drawing.source.clone().unwrap();
    assert!(xml.contains(was), "{was} in {xml}");
    let crafted = Drawing {
        source: Some((xml.replacen(was, now, 1).into(), anchor)),
        ..drawing.clone()
    };
    shapes::edited(&crafted, &[]).unwrap()
}

#[test]
fn hostile_letters_are_drawn_without_harm() {
    let book = Book::new();
    let sheet = book.first_sheet();
    let draw = |drawing: &Drawing| {
        let start = std::time::Instant::now();
        let marks = marks(&book, sheet, drawing);
        let _ = zcel_io::raster::draw(&marks, 1., None, FontBook::system());
        let took = start.elapsed();
        assert!(took.as_secs() < 60, "{took:?}");
        marks
    };
    let styled = ShapeEdit::WordArt(Some(shapes::wordart_styles()[8]));
    let plain = shapes::edited(&sample("Hello world"), &[styled]).unwrap();
    for width in ["99999999999999999999", "-5", "NaN", "inf", "1e300", ""] {
        draw(&crafted(&plain, r#"w="9525""#, &format!(r#"w="{width}""#)));
        draw(&crafted(
            &plain,
            r#"rad="38100""#,
            &format!(r#"rad="{width}""#),
        ));
    }
    let stop = r#"<a:gs pos="50000"><a:srgbClr val="FF0000"/></a:gs>"#;
    let stops = format!(
        "<a:gradFill><a:gsLst>{}</a:gsLst><a:lin ang=\"NaN\"/></a:gradFill>",
        stop.repeat(20_000)
    );
    let fill = between(xml(&plain), "<a:solidFill><a:srgbClr", "</a:solidFill>").to_owned();
    draw(&crafted(&plain, &fill, &stops));
    let glow = between(xml(&plain), "<a:glow", "</a:glow>").to_owned();
    draw(&crafted(&plain, &glow, &glow.repeat(20_000)));
    // Letters without end, plain and bent, each with effects of its own.
    let long = shapes::edited(&sample(&"W".repeat(60_000)), &[styled_as(8)]).unwrap();
    draw(&long);
    for warp in ["textArchUp", "textWave1", "textButtonPour"] {
        let bend = ShapeEdit::Body(BodyEdit::Warp(Some(warp)));
        draw(&shapes::edited(&long, std::slice::from_ref(&bend)).unwrap());
        let bent = shapes::edited(&plain, &[bend]).unwrap();
        for value in ["NaN", "1e300", "-99999999999999", "0"] {
            let list = format!(
                r#"<a:avLst><a:gd name="adj" fmla="val {value}"/></a:avLst></a:prstTxWarp>"#
            );
            draw(&crafted(&bent, "<a:avLst/></a:prstTxWarp>", &list));
        }
    }
    let line = format!("{}\n", "a").repeat(3_000);
    // No more than so many lines have their effects.
    let lined = shapes::edited(&sample(&line), &[styled_as(8)]).unwrap();
    let over = r#"vertOverflow="overflow""#;
    let lined = draw(&crafted(&lined, r#"vertOverflow="clip""#, over));
    let layers = lined.iter().filter(|m| matches!(m, Mark::Layer { .. }));
    assert_eq!(layers.count(), 200);
    for warp in ["textButton", "textDeflateInflateDeflate"] {
        let bend = ShapeEdit::Body(BodyEdit::Warp(Some(warp)));
        draw(&shapes::edited(&sample(&line), &[styled_as(4), bend]).unwrap());
    }
}

/// Lines with nothing on them cost no letters, and a transform has a path
/// for each line.
#[test]
fn a_transform_of_very_many_empty_lines_is_drawn_without_harm() {
    let book = Book::new();
    let sheet = book.first_sheet();
    let bend = ShapeEdit::Body(BodyEdit::Warp(Some("textCircle")));
    let plain = shapes::edited(&sample("a"), &[styled_as(0), bend]).unwrap();
    let many = format!("</a:p>{}</xdr:txBody>", "<a:p/>".repeat(100_000));
    let lined = crafted(&plain, "</a:p></xdr:txBody>", &many);
    let lined = crafted(
        &lined,
        r#"vertOverflow="clip""#,
        r#"vertOverflow="overflow""#,
    );
    let start = std::time::Instant::now();
    marks(&book, sheet, &lined);
    let took = start.elapsed();
    assert!(took.as_secs() < 4, "{took:?}");
}

/// What a list style says of all the text of a shape is held once, however
/// many runs and paragraphs take it, and only so much of it is read.
#[test]
fn a_look_that_many_runs_take_is_held_once() {
    let changes = r#"<a:lumMod val="99000"/>"#.repeat(1_000);
    let stop = format!(r#"<a:gs pos="50000"><a:srgbClr val="FF0000">{changes}</a:srgbClr></a:gs>"#);
    let fill = format!(
        "<a:gradFill><a:gsLst>{}</a:gsLst></a:gradFill>",
        stop.repeat(1_000)
    );
    let list = format!(
        "<a:lstStyle><a:lvl1pPr><a:defRPr><a:ln>{fill}</a:ln>{fill}</a:defRPr></a:lvl1pPr></a:lstStyle>"
    );
    let runs = "<a:p><a:r><a:t>a</a:t></a:r></a:p>".repeat(3);
    let drawing = crafted(&sample("a"), "<a:lstStyle/>", &format!("{list}{runs}"));
    let ObjectKind::Shape(shape) = &object(&drawing).kind else {
        panic!("no shape");
    };
    let paragraphs = &shape.text.as_ref().unwrap().paragraphs;
    let first = &paragraphs[0].end;
    let (fill, outline) = (first.fill.as_ref(), first.outline.as_ref());
    let (fill, outline) = (fill.unwrap(), outline.unwrap());
    for look in paragraphs[..3].iter().map(|p| &p.runs[0].look) {
        assert!(Arc::ptr_eq(look.fill.as_ref().unwrap(), fill));
        assert!(Arc::ptr_eq(look.outline.as_ref().unwrap(), outline));
    }
    let Fill::Gradient(gradient) = &**fill else {
        panic!("no gradient");
    };
    assert_eq!(gradient.stops.len(), 256);
    assert_eq!(gradient.stops[0].1.changes.len(), 64);
}

fn styled_as(n: usize) -> ShapeEdit {
    ShapeEdit::WordArt(Some(shapes::wordart_styles()[n]))
}

#[test]
fn every_transform_moves_the_letters_and_one_unknown_does_not() {
    let book = Book::new();
    let sheet = book.first_sheet();
    // Of one line some are alike: a button's first line is on an arch.
    let plain = shapes::edited(&sample("One\nTwo\nThree"), &[styled_as(2)]).unwrap();
    let paths = |drawing: &Drawing| edges(&marks(&book, sheet, drawing));
    let flat = paths(&plain);
    let mut seen = vec![flat.clone()];
    for (_, warp) in shapes::TRANSFORMS.iter().flat_map(|(_, all)| *all) {
        let known = Warp {
            name: (*warp).to_owned(),
            adjusts: Vec::new(),
        };
        assert!(known.is_known(), "{warp}");
        let bend = ShapeEdit::Body(BodyEdit::Warp(Some(warp)));
        let bent = paths(&shapes::edited(&plain, &[bend]).unwrap());
        assert!(!seen.contains(&bent), "{warp} is drawn as another");
        seen.push(bent);
    }
    let bend = ShapeEdit::Body(BodyEdit::Warp(Some("textOfNoKind")));
    let kept = shapes::edited(&plain, &[bend]).unwrap();
    assert!(xml(&kept).contains("textOfNoKind"), "kept in the file");
    assert_eq!(paths(&kept), flat);
}
