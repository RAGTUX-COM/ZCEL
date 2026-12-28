//! Pictures as Excel formats them (`pictures.xlsx`, `picture-styles.xlsx`
//! and `picture-colors.xlsx`, made by
//! `tools/oracle/windows/make-pictures.ps1`): what is read of them, and
//! that zcel's changes are saved the way Excel says the same.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::shape::Shape;
use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::effect::Tone;
use zcel_core::shape::geometry::Geometry;
use zcel_core::{
    Anchor, Book, CellError, CellInput, CellPicture, CellValue, Drawing, DrawingKind, Marker,
    Picture, SheetId,
};
use zcel_io::shapes::{
    EffectKind, Recolor, ShapeEdit, edited, look_called, picture_styles, with_image,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn load(name: &str) -> (Book, Vec<u8>) {
    let bytes = std::fs::read(fixture(name)).unwrap();
    (read(&bytes), bytes)
}

fn read(bytes: &[u8]) -> Book {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("in.xlsx");
    std::fs::write(&path, bytes).unwrap();
    zcel_io::load(&path).unwrap().book
}

/// The book after a save over `source` and a load, with its bytes.
fn again(book: &Book, source: Option<&[u8]>) -> (Book, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.xlsx");
    let from = source.map(|bytes| {
        let from = dir.path().join("from.xlsx");
        std::fs::write(&from, bytes).unwrap();
        from
    });
    zcel_io::save_as(book, book.first_sheet(), &path, from.as_deref()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    (read(&bytes), bytes)
}

fn part(bytes: &[u8], name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut out).ok()?;
    Some(out)
}

fn names(bytes: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect()
}

fn images(bytes: &[u8]) -> usize {
    names(bytes)
        .iter()
        .filter(|n| n.starts_with("xl/media/"))
        .count()
}

fn named(book: &Book, sheet: SheetId, name: &str) -> Drawing {
    let mut all = book.drawings(sheet);
    all.find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .clone()
}

fn shape(drawing: &Drawing) -> &Shape {
    drawing.kind.object().unwrap().shape().unwrap()
}

fn crop(drawing: &Drawing) -> [f64; 4] {
    let object = drawing.kind.object().unwrap();
    object.picture().unwrap().crop
}

fn tones(drawing: &Drawing) -> &[Tone] {
    &drawing.kind.object().unwrap().picture().unwrap().tones
}

fn preset(drawing: &Drawing) -> &str {
    match &shape(drawing).geometry {
        Geometry::Preset { name, .. } => name,
        other => panic!("{other:?}"),
    }
}

#[test]
fn excels_pictures_are_read_with_what_was_done_to_them() {
    let (book, _) = load("pictures.xlsx");
    let sheet = book.sheet_by_name("Pictures").unwrap();
    let of = |name: &str| named(&book, sheet, name);
    assert!(of("plain").kind.plain_picture().is_some());
    assert!(of("plain jpg").kind.plain_picture().is_some());
    assert_eq!(crop(&of("cropped")), [0.16669, 0.08334, 0.08334, 0.]);
    assert_eq!(preset(&of("oval")), "ellipse");
    assert_eq!(preset(&of("cropped star")), "star5");
    assert_eq!(crop(&of("filled")), [0.16667, 0., 0.16667, 0.]);
    assert_eq!(crop(&of("fitted")), [0., -0.25, 0., -0.25]);
    let turn = |name: &str| of(name).kind.object().unwrap().place.turn;
    assert_eq!((turn("turned 30"), turn("turned 90")), (30., 90.));
    assert!(of("flipped").kind.object().unwrap().place.flip_h);
    assert_eq!(shape(&of("border")).line.width, Some(4.5 * 12_700.));
    let light = |bright, contrast| [Tone::Light { bright, contrast }];
    assert_eq!(tones(&of("bright")), light(0.4, 0.));
    assert_eq!(tones(&of("flat")), light(0., -0.6));
    assert_eq!(tones(&of("gray")), [Tone::Gray]);
    assert_eq!(tones(&of("black and white")), [Tone::TwoLevel(0.5)]);
    assert_eq!(tones(&of("washout")), light(0.7, -0.7));
    assert!(matches!(tones(&of("clear colour")), [Tone::Instead { .. }]));

    let effects = book.sheet_by_name("Effects").unwrap();
    let of = |name: &str| shape(&named(&book, effects, name)).effects.clone();
    let shadow = of("shadow 21").shadow.unwrap();
    assert_eq!((shadow.distance, shadow.way), (38_100., 45.));
    assert_eq!(of("shadow 30").inner.unwrap().way, 225.);
    assert_eq!(of("shadow 39").shadow.unwrap().skew, (20., 0.));
    assert_eq!(of("reflection 1").reflection.unwrap().to, (0.003, 0.35));
    assert_eq!(of("soft edge 3").soft, Some(63_500.));
    assert_eq!(of("glow").glow.unwrap().0, 127_000.);
}

/// What zcel makes of a plain picture is what Excel made of it.
#[test]
fn a_change_says_what_excel_says() {
    let (book, source) = load("pictures.xlsx");
    let sheet = book.sheet_by_name("Pictures").unwrap();
    let plain = named(&book, sheet, "plain");
    let light = |bright, contrast| ShapeEdit::Light { bright, contrast };
    let cases = [
        ("cropped", ShapeEdit::Crop([0.16669, 0.08334, 0.08334, 0.])),
        ("fitted", ShapeEdit::Crop([0., -0.25, 0., -0.25])),
        ("oval", ShapeEdit::Geometry("ellipse".into())),
        ("turned 30", ShapeEdit::Turn(30.)),
        ("flipped", ShapeEdit::FlipAcross),
        ("bright", light(0.4, 0.)),
        ("both", light(0.2, 0.4)),
        ("gray", ShapeEdit::Recolor(Recolor::Grayscale)),
        (
            "black and white",
            ShapeEdit::Recolor(Recolor::BlackAndWhite(0.5)),
        ),
        ("washout", ShapeEdit::Recolor(Recolor::Washout)),
        ("clear colour", ShapeEdit::Clear(Some(0))),
    ];
    let mut changed = book.clone();
    for (name, edit) in &cases {
        let mut mine = edited(&plain, std::slice::from_ref(edit)).unwrap();
        mine.name = format!("{name} again");
        changed.paste_drawing(sheet, mine);
    }
    let (back, bytes) = again(&changed, Some(&source));
    assert_eq!(images(&bytes), images(&source), "no image twice");
    for (name, edit) in cases {
        let (mine, excels) = (
            named(&back, sheet, &format!("{name} again")),
            named(&back, sheet, name),
        );
        let object = |d: &Drawing| d.kind.object().unwrap().clone();
        let (a, b) = (object(&mine), object(&excels));
        assert_eq!(a.place.turn, b.place.turn, "{name}");
        assert_eq!(a.place.flip_h, b.place.flip_h, "{name}");
        assert_eq!(shape(&mine).geometry, shape(&excels).geometry, "{name}");
        assert_eq!(crop(&mine), crop(&excels), "{name}");
        assert_eq!(tones(&mine), tones(&excels), "{name}: {edit:?}");
    }
}

#[test]
fn reset_leaves_what_excel_leaves() {
    let (book, _) = load("pictures.xlsx");
    let sheet = book.sheet_by_name("Pictures").unwrap();
    let excels = named(&book, sheet, "PictureReset");
    let style = look_called("Double Frame, Black").unwrap();
    let edits = [
        ShapeEdit::Look(style),
        ShapeEdit::Recolor(Recolor::Sepia),
        ShapeEdit::Transparency(0.3),
        ShapeEdit::Line(Some(ShapeColor::rgb(0xFF0000))),
    ];
    let dressed = edited(&excels, &edits).unwrap();
    assert_ne!(dressed.kind, excels.kind);
    let reset = edited(&dressed, &[ShapeEdit::Reset]).unwrap();
    assert_eq!(reset.kind, excels.kind);
}

#[test]
fn the_picture_styles_are_excels() {
    let (book, _) = load("picture-styles.xlsx");
    let sheet = book.first_sheet();
    let plain = named(&book, sheet, "first");
    assert_eq!(picture_styles().len(), 28);
    for style in picture_styles() {
        let mine = edited(&plain, &[ShapeEdit::Look(*style)]).unwrap();
        let excels = named(&book, sheet, style.name);
        assert_eq!(shape(&mine), shape(&excels), "{}", style.name);
    }
    let framed = edited(&plain, &[ShapeEdit::Look(picture_styles()[0])]).unwrap();
    let glow = look_called("Glow: 5 point; Accent color 1").unwrap();
    let both = edited(&framed, &[ShapeEdit::Look(glow)]).unwrap();
    let effects = &shape(&both).effects;
    assert!(effects.glow.is_some() && effects.shadow.is_some());
    let one = edited(&both, &[ShapeEdit::NoEffect(EffectKind::Shadow)]).unwrap();
    let effects = &shape(&one).effects;
    assert!(effects.glow.is_some() && effects.shadow.is_none());
}

#[test]
fn the_recolours_are_excels() {
    let (book, _) = load("picture-colors.xlsx");
    let sheet = book.first_sheet();
    let plain = named(&book, sheet, "first");
    let mut seen = 0;
    for drawing in book.drawings(sheet) {
        let name = &*drawing.name;
        let accent = name
            .split_once("Accent color ")
            .and_then(|(_, rest)| rest[..1].parse::<u8>().ok());
        let index = match accent {
            Some(n) => 3 + n,
            None if name.contains("Text color 2") => 3,
            _ => 2,
        };
        let edit = match name {
            "Grayscale" => ShapeEdit::Recolor(Recolor::Grayscale),
            "Sepia" => ShapeEdit::Recolor(Recolor::Sepia),
            "Washout" => ShapeEdit::Recolor(Recolor::Washout),
            _ if name.ends_with(" Dark") => ShapeEdit::Recolor(Recolor::Dark(index)),
            _ if name.ends_with(" Light") => ShapeEdit::Recolor(Recolor::Light(index)),
            _ => match name.split_once(": ") {
                Some((what, by)) => {
                    let by = by.trim_end_matches('%').parse::<f64>().unwrap() / 100.;
                    match what {
                        "Transparency" => ShapeEdit::Transparency(by),
                        _ => ShapeEdit::Recolor(Recolor::BlackAndWhite(by)),
                    }
                }
                None => continue,
            },
        };
        let mine = edited(&plain, &[edit]).unwrap();
        let fill = |d: &Drawing| d.kind.object().unwrap().picture().unwrap().clone();
        assert_eq!(fill(&mine).tones, fill(drawing).tones, "{name}");
        assert_eq!(fill(&mine).alpha, fill(drawing).alpha, "{name}");
        seen += 1;
    }
    assert!(seen >= 25, "{seen}");
}

fn new_picture() -> (Book, SheetId, Drawing) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let (from, _) = load("pictures.xlsx");
    let photo = named(&from, from.sheet_by_name("Pictures").unwrap(), "plain");
    let anchor = Anchor::OneCell {
        from: Marker::new(1, 0, 1, 0),
        size: (2_286_000, 1_524_000),
    };
    let kind = DrawingKind::picture(photo.kind.image().unwrap().clone());
    let id = book
        .add_drawing(sheet, anchor, kind, Some("A photo".into()))
        .unwrap();
    let drawing = book.drawing(sheet, id).unwrap().clone();
    (book, sheet, drawing)
}

#[test]
fn a_new_picture_is_formatted_and_saved() {
    let (mut book, sheet, drawing) = new_picture();
    let edits = [
        ShapeEdit::Crop([0.1, 0.2, 0., 0.]),
        ShapeEdit::Turn(45.),
        ShapeEdit::LineWidth(3.),
        ShapeEdit::Look(look_called("Offset: Bottom Right").unwrap()),
    ];
    let new = edited(&drawing, &edits).unwrap();
    book.set_drawing(sheet, new.clone());
    let (back, bytes) = again(&book, None);
    let there = back.drawings(back.first_sheet()).next().unwrap();
    assert_eq!(shape(there), shape(&new));
    assert_eq!(there.description.as_deref(), Some("A photo"));
    let xml = part(&bytes, "xl/drawings/drawing1.xml").unwrap();
    assert!(xml.contains(r#"<a:srcRect l="10000" t="20000"/>"#), "{xml}");
    assert!(xml.contains(r#"rot="2700000""#));
    // Written again without the file it was read from.
    let (third, _) = again(&back, None);
    let there = third.drawings(third.first_sheet()).next().unwrap();
    assert_eq!(shape(there), shape(&new));
}

#[test]
fn a_changed_image_keeps_the_look_and_the_old_one_goes() {
    let (book, source) = load("pictures.xlsx");
    let sheet = book.sheet_by_name("Linked").unwrap();
    let kept = named(&book, sheet, "linked and kept");
    let framed = look_called("Simple Frame, Black").unwrap();
    let kept = edited(&kept, &[ShapeEdit::Look(framed)]).unwrap();
    let other = Arc::new(Picture::from_bytes(std::fs::read(tile()).unwrap(), None).unwrap());
    let new = with_image(&book, sheet, &kept, Some(&source), other.clone()).unwrap();
    assert_eq!(shape(&new).effects, shape(&kept).effects);
    let mut changed = book.clone();
    changed.set_drawing(sheet, new);
    let (back, bytes) = again(&changed, Some(&source));
    let there = named(&back, sheet, "linked and kept");
    assert_eq!(there.kind.image().unwrap().bytes, other.bytes);
    assert_eq!(shape(&there).effects, shape(&kept).effects);
    let rels: String = names(&bytes)
        .iter()
        .filter(|n| n.contains("drawings/_rels"))
        .map(|n| part(&bytes, n).unwrap())
        .collect();
    // The other linked picture keeps its link.
    assert_eq!(rels.matches("TargetMode=\"External\"").count(), 1, "{rels}");
}

/// An image that is not in the fixture.
fn tile() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/data/dot.png")
}

#[test]
fn an_image_no_picture_shows_any_more_leaves_the_file() {
    let (mut book, sheet, drawing) = new_picture();
    book.set_drawing(sheet, drawing.clone());
    let (back, bytes) = again(&book, None);
    assert_eq!(images(&bytes), 1);
    let there = back.drawings(back.first_sheet()).next().unwrap().clone();
    let mut small = there.kind.image().unwrap().bytes.to_vec();
    small.push(0);
    let small = Arc::new(Picture::from_bytes(small, Some("png")).unwrap());
    let sheet = back.first_sheet();
    let new = with_image(&back, sheet, &there, Some(&bytes), small.clone()).unwrap();
    let mut changed = back.clone();
    changed.set_drawing(sheet, new);
    let (last, last_bytes) = again(&changed, Some(&bytes));
    assert_eq!(images(&last_bytes), 1);
    let shown = last.drawings(last.first_sheet()).next().unwrap();
    assert_eq!(shown.kind.image().unwrap().bytes, small.bytes);
    // Undone after the save, the picture brings its old image back.
    let (undone, undone_bytes) = again(&back, Some(&last_bytes));
    assert_eq!(images(&undone_bytes), 1);
    let shown = undone.drawings(undone.first_sheet()).next().unwrap();
    assert_eq!(
        shown.kind.image().unwrap().bytes,
        there.kind.image().unwrap().bytes
    );
}

#[test]
fn an_untouched_picture_stays_as_excel_wrote_it() {
    for name in [
        "pictures.xlsx",
        "picture-styles.xlsx",
        "picture-colors.xlsx",
    ] {
        let (book, source) = load(name);
        let mut changed = book.clone();
        let sheet = changed.first_sheet();
        let at = zcel_core::CellRef::new(40, 40);
        changed.set_input(sheet, at, "1").unwrap();
        let (_, bytes) = again(&changed, Some(&source));
        let drawing = "xl/drawings/drawing1.xml";
        assert_eq!(part(&bytes, drawing), part(&source, drawing), "{name}");
    }
}

/// The cells of the first sheet of a file: reference, attributes, formula
/// and value as written.
fn raw_cells(xml: &str) -> Vec<(String, String, Option<String>, String)> {
    let between = |s: &str, from: &str, to: &str| {
        let start = s.find(from)? + from.len();
        Some(s[start..start + s[start..].find(to)?].to_owned())
    };
    xml.split("<c r=\"")
        .skip(1)
        .map(|cell| {
            let cell = cell.split("</c>").next().unwrap();
            let (at, rest) = cell.split_once('"').unwrap();
            let tag = rest.split('>').next().unwrap().to_owned();
            let formula = rest
                .find("<f")
                .and_then(|i| between(&rest[i..], ">", "</f>"));
            let value = between(rest, "<v>", "</v>").unwrap_or_default();
            (at.to_owned(), tag, formula, value)
        })
        .collect()
}

#[test]
fn formulas_make_of_a_picture_in_a_cell_what_excel_does() {
    let (book, bytes) = load("pictures-in-cells.xlsx");
    let sheet = book.first_sheet();
    let photo = book.cell_picture(sheet, "A1".parse().unwrap()).unwrap();
    assert_eq!(photo.alt, "A photo");
    assert_eq!(
        photo.image.pixel_size().map(|(w, h)| w * 2 == h * 3),
        Some(true)
    );
    let xml = part(&bytes, "xl/worksheets/sheet1.xml").unwrap();
    let mut formulas = 0;
    for (at, tag, formula, value) in raw_cells(&xml) {
        let cell = at.parse().unwrap();
        let what = formula.unwrap_or_else(|| at.clone());
        formulas += usize::from(what != at);
        let got = book.get(sheet, cell).unwrap();
        if tag.contains("vm=") {
            assert!(matches!(got, CellValue::Picture(_)), "{what}: {got:?}");
            continue;
        }
        let same = match got {
            CellValue::Number(n) => value.parse() == Ok(*n),
            CellValue::Bool(b) => value == if *b { "1" } else { "0" },
            CellValue::Text(t) => tag.contains("t=\"s\"") || *t == value,
            CellValue::Error(e) => {
                e.to_string() == value || value == "#VALUE!" && *e == CellError::Calc
            }
            CellValue::Picture(_) => false,
        };
        assert!(same, "{what}: {got:?}, in Excel {value}");
    }
    assert_eq!(formulas, 38);
}

#[test]
fn pictures_in_cells_are_saved_as_excel_saves_them() {
    let (mut book, source) = load("pictures-in-cells.xlsx");
    let sheet = book.first_sheet();
    let was = book.cell_pictures(sheet);
    let (same, bytes) = again(&book, Some(&source));
    assert_eq!(same.cell_pictures(same.first_sheet()), was);
    assert_eq!(images(&bytes), 2, "the images the file had");
    let name = "xl/richData/rdrichvaluestructure.xml";
    assert_eq!(part(&bytes, name), part(&source, name));
    let name = "xl/richData/rdRichValueTypes.xml";
    assert_eq!(part(&bytes, name), part(&source, name));
    let name = "xl/richData/rdrichvalue.xml";
    assert_eq!(part(&bytes, name), part(&source, name));

    // One more picture, one gone, in an old file and in a new one.
    let new = Arc::new(CellPicture {
        image: Arc::new(Picture::from_bytes(tiny_png(), None).unwrap()),
        alt: "One & \"two\" <b>".into(),
    });
    let at = |cell: &str| cell.parse().unwrap();
    let undo = book.apply_inputs(&[
        (sheet, at("B7"), CellInput::Picture(new.clone())),
        (sheet, at("A2"), CellInput::Typed(String::new())),
        (sheet, at("B8"), CellInput::Typed("=B7".into())),
    ]);
    for from in [Some(&source[..]), None] {
        let (back, bytes) = again(&book, from);
        let sheet = back.first_sheet();
        assert_eq!(back.cell_picture(sheet, at("B7")), Some(&new));
        assert_eq!(back.cell_picture(sheet, at("B8")), Some(&new));
        assert_eq!(back.get(sheet, at("A2")), None);
        assert_eq!(images(&bytes), 2, "the ramp went with its cell");
        assert_eq!(
            names(&bytes)
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            names(&bytes).len()
        );
    }
    book.apply_inputs(&undo);
    assert_eq!(book.cell_pictures(sheet), was);

    // With the last of them goes all that held them.
    let gone: Vec<_> = was
        .iter()
        .map(|(cell, ..)| (sheet, *cell, CellInput::Typed(String::new())))
        .collect();
    book.apply_inputs(&gone);
    let (_, bytes) = again(&book, Some(&source));
    assert_eq!(images(&bytes), 0);
    assert!(!names(&bytes).iter().any(|n| n.contains("richData")));
    let types = part(&bytes, "[Content_Types].xml").unwrap();
    assert!(!types.contains("richvalue"), "{types}");
}

#[test]
fn a_sheets_background_is_kept_changed_and_taken_away() {
    let (mut book, bytes) = load("pictures.xlsx");
    let sheet = book.sheet_by_name("Background").unwrap();
    let shown = book.background(sheet).unwrap().clone();
    assert_eq!(shown.pixel_size(), Some((32, 24)));
    let on = "xl/worksheets/sheet4.xml";
    let told = |bytes: &[u8]| {
        let xml = part(bytes, on).unwrap();
        let at = xml.find("<picture")?;
        Some(xml[at..].split_inclusive('>').next().unwrap().to_owned())
    };

    // Untouched it stays, whatever else is saved.
    book.apply(&[(sheet, "A1".parse().unwrap(), "x".into())]);
    let (kept, saved) = again(&book, Some(&bytes));
    let sheet_again = kept.sheet_by_name("Background").unwrap();
    assert_eq!(kept.background(sheet_again), Some(&shown));
    assert_eq!(told(&saved), told(&bytes));
    assert_eq!(images(&saved), images(&bytes));

    // Another takes its place, on another sheet too.
    let other = Arc::new(Picture::from_bytes(tiny_png(), None).unwrap());
    let first = book.first_sheet();
    book.set_background(sheet, Some(other.clone()));
    book.set_background(first, Some(other.clone()));
    let (changed, saved) = again(&book, Some(&bytes));
    for name in ["Background", "Pictures"] {
        let sheet = changed.sheet_by_name(name).unwrap();
        assert_eq!(changed.background(sheet), Some(&other), "{name}");
    }
    assert_eq!(images(&saved), images(&bytes), "one came, one went");
    let xml = part(&saved, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.find("<drawing").unwrap() < xml.find("<picture").unwrap());

    // And none leaves nothing behind.
    book.set_background(sheet, None);
    book.set_background(first, None);
    let (bare, saved) = again(&book, Some(&bytes));
    assert!(
        bare.sheet_ids()
            .iter()
            .all(|&s| bare.background(s).is_none())
    );
    assert_eq!(told(&saved), None);
    assert_eq!(images(&saved), images(&bytes) - 1);

    // A new workbook has one as well.
    let mut new = Book::new();
    let sheet = new.first_sheet();
    new.set_background(sheet, Some(shown.clone()));
    let (new, _) = again(&new, None);
    assert_eq!(new.background(new.first_sheet()), Some(&shown));
}

/// `bytes`, a package, with the text `from` in its part `name` as `to`.
fn with_text(bytes: &[u8], name: &str, from: &str, to: &str) -> Vec<u8> {
    use std::io::Write as _;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for entry in names(bytes) {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut content = Vec::new();
        zip.by_name(&entry)
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        if entry == name {
            let text = String::from_utf8(content).unwrap();
            assert!(text.contains(from), "{text}");
            content = text.replace(from, to).into_bytes();
        }
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(entry, options).unwrap();
        out.write_all(&content).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn a_linked_picture_shows_the_file_beside_the_workbook() {
    let (book, bytes) = load("pictures.xlsx");
    let sheet = book.sheet_by_name("Linked").unwrap();
    let missing = named(&book, sheet, "linked");
    assert_eq!(missing.kind, DrawingKind::Other("pic".into()));
    let both = named(&book, sheet, "linked and kept");
    assert!(both.kind.image().is_some(), "what is kept is shown");

    let rels = "xl/drawings/_rels/drawing3.xml.rels";
    let there = r"file:///C:\ProgramData\zcel-pictures\photo.png";
    let bytes = with_text(&bytes, rels, there, "media%20here/a.png");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("media here")).unwrap();
    std::fs::write(dir.path().join("media here/a.png"), tiny_png()).unwrap();
    let path = dir.path().join("in.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    let mut book = zcel_io::load(&path).unwrap().book;
    let sheet = book.sheet_by_name("Linked").unwrap();
    let shown = named(&book, sheet, "linked");
    assert_eq!(shown.kind.image().unwrap().bytes[..], tiny_png()[..]);

    // Read for the values another workbook takes from it, it leads to no
    // other file.
    let stop = std::sync::atomic::AtomicBool::new(false);
    let source = zcel_io::load_source(&path, &stop).unwrap().book;
    let there = source.sheet_by_name("Linked").unwrap();
    assert_eq!(named(&source, there, "linked").kind, missing.kind);

    // Saved it is a link still, and the file does not come into the book.
    book.apply(&[(sheet, "A1".parse().unwrap(), "x".into())]);
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&path)).unwrap();
    let saved = std::fs::read(&out).unwrap();
    assert_eq!(images(&saved), images(&bytes));
    assert_eq!(part(&saved, rels), part(&bytes, rels));
    let book = zcel_io::load(&out).unwrap().book;
    let sheet = book.sheet_by_name("Linked").unwrap();
    assert_eq!(named(&book, sheet, "linked").kind, shown.kind);
}

/// An image of one pixel.
/// The words a diagram shows, and where, in pixels.
fn words(book: &Book, drawing: &Drawing, size: (f64, f64)) -> Vec<(String, f64, f64)> {
    let fonts = zcel_io::FontBook::system();
    let marks = book.drawing_marks(book.first_sheet(), drawing, size, fonts);
    let of = |mark: &zcel_core::shape::mark::Mark| match mark {
        zcel_core::shape::mark::Mark::Text { text, place, .. } => {
            let at = place.apply((0., 0.));
            Some((text.trim().to_owned(), at.0, at.1))
        }
        _ => None,
    };
    marks.unwrap().iter().filter_map(of).collect()
}

#[test]
fn smartart_shows_the_drawing_excel_saved() {
    let (mut book, bytes) = load("smartart.xlsx");
    let sheet = book.first_sheet();
    assert_eq!(book.drawings(sheet).count(), 6);
    let box_of = (310. / 0.75, 220. / 0.75);
    for drawing in book.drawings(sheet) {
        let DrawingKind::Diagram(diagram) = &drawing.kind else {
            panic!("{}: {:?}", drawing.name, drawing.kind);
        };
        assert!(diagram.object.is_drawn());
        let marks = book.drawing_marks(sheet, drawing, box_of, zcel_io::FontBook::system());
        let mut marks = marks.unwrap();
        // The bounds of text are only roughly known.
        marks.retain(|m| !matches!(m, zcel_core::shape::mark::Mark::Text { .. }));
        let [l, t, r, b] = zcel_core::shape::mark::bounds(&marks).unwrap();
        // A line's half and a shadow reach out a little.
        assert!(
            l > -12. && t > -12. && r < box_of.0 + 12. && b < box_of.1 + 12.,
            "{}: {:?}",
            drawing.name,
            [l, t, r, b]
        );
    }
    let list = named(&book, sheet, "default");
    let said: Vec<String> = words(&book, &list, box_of)
        .into_iter()
        .map(|w| w.0)
        .collect();
    assert_eq!(said, ["One", "Two", "Three", "Four", "Five"]);
    // Whatever font stands in for the theme's, no word is broken, and text
    // is in the place the diagram gives it, not in the triangle's middle.
    let pyramid = named(&book, sheet, "pyramid1");
    let top = words(&book, &pyramid, box_of);
    assert_eq!(top[0].0, "Few");
    let summer = words(&book, &named(&book, sheet, "cycle2"), box_of);
    assert!(summer.iter().any(|w| w.0 == "Summer"), "{summer:?}");

    // All its parts are saved as they were.
    book.apply(&[(sheet, "A40".parse().unwrap(), "x".into())]);
    let (again, saved) = again(&book, Some(&bytes));
    for name in names(&bytes).iter().filter(|n| n.contains("diagrams/")) {
        assert_eq!(part(&saved, name), part(&bytes, name), "{name}");
    }
    let (now, before) = (&again, &book);
    let kinds = |book: &Book| -> Vec<DrawingKind> {
        book.drawings(book.first_sheet())
            .map(|d| d.kind.clone())
            .collect()
    };
    assert_eq!(kinds(now), kinds(before));
}

#[test]
fn a_copied_diagram_takes_its_drawing_along() {
    let (mut book, bytes) = load("smartart.xlsx");
    let sheet = book.first_sheet();
    let cycle = named(&book, sheet, "cycle2");
    let copy = zcel_io::copied_drawing(&book, sheet, &cycle, Some(&bytes)).unwrap();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    book.paste_drawing(other, copy.clone());
    book.paste_drawing(sheet, copy);
    let (first, saved) = again(&book, Some(&bytes));
    let (second, _) = again(&first, Some(&saved));
    for book in [&first, &second] {
        let other = book.sheet_by_name("Other").unwrap();
        assert_eq!(book.drawings(other).next().unwrap().kind, cycle.kind);
        let here: Vec<&Drawing> = book.drawings(book.first_sheet()).collect();
        assert_eq!(here.len(), 7);
        assert!(
            here.iter()
                .all(|d| matches!(d.kind, DrawingKind::Diagram(_)))
        );
    }
}

fn tiny_png() -> Vec<u8> {
    zcel_io::raster::Raster {
        width: 1,
        height: 1,
        rect: [0.; 4],
        rgba: vec![200, 0, 0, 255],
    }
    .png()
    .unwrap()
}

/// Pictures cropped, turned and given looks, for Excel to read back
/// (`tools/oracle/windows/check-pictures.ps1`).
#[test]
#[ignore = "writes a file for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let source = fixture("pictures.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_by_name("Pictures").unwrap();
    let plain = named(&book, sheet, "plain");
    let mut all: Vec<(String, Vec<ShapeEdit>)> = vec![
        ("crop".into(), vec![ShapeEdit::Crop([0.25, 0.1, 0.05, 0.2])]),
        ("room".into(), vec![ShapeEdit::Crop([-0.1, 0., -0.1, 0.])]),
        ("turn 30".into(), vec![ShapeEdit::Turn(30.)]),
        (
            "turn 300, flipped".into(),
            vec![ShapeEdit::Turn(300.), ShapeEdit::FlipAcross],
        ),
        (
            "crop and turn".into(),
            vec![ShapeEdit::Crop([0., 0.5, 0., 0.]), ShapeEdit::Turn(90.)],
        ),
        ("oval".into(), vec![ShapeEdit::Geometry("ellipse".into())]),
        (
            "light".into(),
            vec![ShapeEdit::Light {
                bright: 0.2,
                contrast: -0.4,
            }],
        ),
        ("grey".into(), vec![ShapeEdit::Recolor(Recolor::Grayscale)]),
        ("half".into(), vec![ShapeEdit::Transparency(0.5)]),
        (
            "shadow".into(),
            vec![ShapeEdit::Look(zcel_io::shapes::shadows()[0].1[0])],
        ),
    ];
    for style in zcel_io::shapes::picture_styles() {
        all.push((style.name.to_owned(), vec![ShapeEdit::Look(*style)]));
    }
    for (name, edits) in all {
        let mut new = edited(&plain, &edits).unwrap();
        new.name = format!("made {name}");
        book.paste_drawing(sheet, new);
    }
    let cells = book.add_sheet(Some("In cells"), None).unwrap();
    let image = plain.kind.image().unwrap().clone();
    book.set_background(cells, Some(image.clone()));
    let picture = CellInput::Picture(Arc::new(CellPicture {
        image,
        alt: "Made & put".into(),
    }));
    let at = |cell: &str| cell.parse().unwrap();
    book.apply_inputs(&[
        (cells, at("A1"), picture.clone()),
        (cells, at("A2"), picture),
        (cells, at("B1"), CellInput::Typed("=A1".into())),
        (cells, at("C1"), CellInput::Typed("=A1:A2".into())),
        (cells, at("D1"), CellInput::Typed("=A1=A2".into())),
    ]);
    let to = out.join("made-pictures.xlsx");
    zcel_io::save_as(&book, sheet, &to, Some(&source)).unwrap();

    // A diagram copied to its own sheet and to another.
    let source = fixture("smartart.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let cycle = named(&book, sheet, "cycle2");
    let package = std::fs::read(&source).unwrap();
    let mut copy = zcel_io::copied_drawing(&book, sheet, &cycle, Some(&package)).unwrap();
    copy.name = "made cycle2".into();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    book.paste_drawing(other, copy.clone());
    book.paste_drawing(sheet, copy);
    let to = out.join("made-smartart.xlsx");
    zcel_io::save_as(&book, sheet, &to, Some(&source)).unwrap();
}
