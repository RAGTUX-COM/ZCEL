//! Shapes made in zcel and shapes of a file changed in it, through a save
//! and a load: each comes back as it was, and what a change does not touch
//! stays as the file had it.

use std::path::{Path, PathBuf};

use zcel_core::shape::color::{ColorChange, ShapeColor};
use zcel_core::shape::gallery::{GALLERY, GalleryShape, by_label};
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::text::{TextAlign, TextAnchor};
use zcel_core::shape::{Dash, Fill, Object, ObjectKind, Shape};
use zcel_core::{Anchor, Book, Drawing, DrawingKind, Follows, Marker, SheetId};
use zcel_io::shapes::{
    EffectKind, EffectPart, LetterEdit, NewShape, ShapeEdit, ThemeStyle, edited, edited_in,
    free_number, glows, grouped, new_shape, reflections, shadows, soft_edges, ungrouped,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A place on the sheet by its column and row, two columns by four rows.
fn place(col: u32, row: u32) -> (Anchor, [i64; 4]) {
    let anchor = Anchor::TwoCell {
        from: Marker::new(col, 0, row, 0),
        to: Marker::new(col + 2, 0, row + 4, 0),
        follows: Follows::MoveAndSize,
        size: Some((1_219_200, 762_000)),
    };
    let at = [
        i64::from(col) * 609_600,
        i64::from(row) * 190_500,
        1_219_200,
        762_000,
    ];
    (anchor, at)
}

fn made(shape: GalleryShape, col: u32, row: u32) -> Drawing {
    let (anchor, at) = place(col, row);
    new_shape(&NewShape {
        preset: shape.preset,
        name: format!("{} 0", shape.word()),
        text_box: shape.text_box,
        heads: shape.heads,
        flips: (false, false),
        anchor,
        at,
    })
}

fn object(drawing: &Drawing) -> &Object {
    match &drawing.kind {
        DrawingKind::Shape(object) => object,
        other => panic!("{}: {other:?}", drawing.name),
    }
}

fn shape(object: &Object) -> &Shape {
    match &object.kind {
        ObjectKind::Shape(shape) => shape,
        other => panic!("{}: {other:?}", object.name),
    }
}

fn members(drawing: &Drawing) -> &[Object] {
    match &object(drawing).kind {
        ObjectKind::Group { members, .. } => members,
        other => panic!("{other:?}"),
    }
}

/// The book after a save over `source` and a load, with its bytes.
fn again(book: &Book, source: Option<&[u8]>) -> (Book, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.xlsx");
    match source {
        Some(bytes) => {
            let from = dir.path().join("from.xlsx");
            std::fs::write(&from, bytes).unwrap();
            zcel_io::save_as(book, book.first_sheet(), &path, Some(&from)).unwrap();
        }
        None => zcel_io::save_as(book, book.first_sheet(), &path, None).unwrap(),
    }
    let bytes = std::fs::read(&path).unwrap();
    (zcel_io::load(&path).unwrap().book, bytes)
}

fn read(bytes: &[u8]) -> Book {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("in.xlsx");
    std::fs::write(&path, bytes).unwrap();
    zcel_io::load(&path).unwrap().book
}

fn named<'a>(book: &'a Book, sheet: SheetId, name: &str) -> &'a Drawing {
    let mut all = book.drawings(sheet);
    all.find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// Every shape of the gallery on a sheet.
fn gallery() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let all = GALLERY.iter().flat_map(|(_, shapes)| shapes.iter());
    for (n, new) in all.enumerate() {
        let n = n as u32;
        book.paste_drawing(sheet, made(*new, 1 + n % 12 * 3, 1 + n / 12 * 5));
    }
    book
}

#[test]
fn every_shape_of_the_gallery_survives_a_save() {
    let book = gallery();
    let sheet = book.first_sheet();
    let (back, bytes) = again(&book, None);
    let there = back.first_sheet();
    assert_eq!(back.drawings(there).count(), book.drawings(sheet).count());
    for (was, is) in book.drawings(sheet).zip(back.drawings(there)) {
        assert_eq!(was.name, is.name);
        assert_eq!(was.anchor, is.anchor, "{}", was.name);
        let (a, b) = (object(was), object(is));
        assert_eq!((&a.place, &a.kind), (&b.place, &b.kind));
    }
    named(&back, there, "TextBox 1");
    named(&back, there, "Straight Arrow Connector 2");
    // And another save over that one.
    let (third, _) = again(&back, Some(&bytes));
    let kinds = |b: &Book| -> Vec<Drawing> { b.drawings(b.first_sheet()).cloned().collect() };
    for (was, is) in kinds(&back).iter().zip(&kinds(&third)) {
        assert_eq!(was.source, is.source);
    }
}

#[test]
fn a_shape_is_given_looks_and_text() {
    let accent = |n: u8| ShapeColor::theme(3 + n);
    let new = made(by_label("Rectangle: Rounded Corners").unwrap(), 1, 1);
    let tint = ShapeColor {
        changes: vec![ColorChange::LumMod(0.6), ColorChange::LumOff(0.4)],
        ..accent(2)
    };
    let edits = [
        ShapeEdit::Fill(Some(tint.clone())),
        ShapeEdit::Line(Some(ShapeColor::rgb(0xC0_0000))),
        ShapeEdit::LineWidth(3.),
        ShapeEdit::LineDash("dash"),
        ShapeEdit::Adjust(vec![("adj".into(), 30_000.)]),
        ShapeEdit::Turn(30.),
        ShapeEdit::FlipAcross,
        ShapeEdit::Text("first & <last>\nsecond".into()),
        ShapeEdit::Letters(LetterEdit::Bold(true)),
        ShapeEdit::Letters(LetterEdit::Size(18.)),
        ShapeEdit::Letters(LetterEdit::Color(Some(ShapeColor::rgb(0x00_80_00)))),
        ShapeEdit::Letters(LetterEdit::Family("Georgia".into())),
        ShapeEdit::Align(TextAlign::Center),
        ShapeEdit::Anchor(TextAnchor::Middle),
    ];
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.paste_drawing(sheet, edited(&new, &edits).unwrap());
    let (back, _) = again(&book, None);
    for book in [&book, &back] {
        let drawing = named(book, book.first_sheet(), "Rectangle: Rounded Corners 1");
        let object = object(drawing);
        assert_eq!((object.place.turn, object.place.flip_h), (30., true));
        let shape = shape(object);
        assert_eq!(shape.fill, Some(Fill::Solid(tint.clone())));
        assert_eq!(shape.line.width, Some(38_100.));
        assert_eq!(shape.line.dash, Some(Dash::Preset("dash".into())));
        assert_eq!(
            shape.line.fill,
            Some(Fill::Solid(ShapeColor::rgb(0xC0_0000)))
        );
        let Geometry::Preset { adjusts, .. } = &shape.geometry else {
            panic!()
        };
        assert_eq!(adjusts, &[("adj".to_owned(), 30_000.)]);
        let text = shape.text.as_ref().unwrap();
        assert_eq!(text.plain(), "first & <last>\nsecond");
        assert_eq!(text.anchor, TextAnchor::Middle);
        for paragraph in &text.paragraphs {
            assert_eq!(paragraph.align, TextAlign::Center);
            let look = &paragraph.runs[0].look;
            assert!(look.bold && look.size == 18.);
            assert_eq!(look.family.as_deref(), Some("Georgia"));
            assert_eq!(look.color, Some(ShapeColor::rgb(0x00_80_00)));
        }
    }
    // One of the theme's looks takes the place of its own.
    let style = ThemeStyle {
        line: (1, accent(4)),
        fill: (3, accent(4)),
        effect: 2,
        text: ShapeColor::theme(0),
    };
    let styled = edited(&new, &edits).unwrap();
    let styled = edited(&styled, &[ShapeEdit::Style(style)]).unwrap();
    let look = shape(object(&styled));
    assert_eq!(
        (&look.fill, &look.line.fill, look.line.width),
        (&None, &None, None)
    );
    assert_eq!(look.style.as_ref().unwrap().fill, (3, accent(4)));
    assert_eq!(
        look.text.as_ref().unwrap().paragraphs[0].runs[0].look.color,
        None
    );
}

/// A shape is given shadows, glows and soft edges, and so are a line and
/// every shape of a group; taken off, the shape keeps none, and one whose
/// style is the theme's with a shadow says so, as Excel's does
/// (`<a:effectLst/>`, read from Excel after `Shadow.Visible = False`).
#[test]
fn a_shape_is_given_effects_and_loses_them() {
    let shadow = ShapeEdit::Look(shadows()[0].1[0]);
    let glow = ShapeEdit::Look(glows()[2]);
    let soft = ShapeEdit::Look(soft_edges()[1]);
    let rectangle = by_label("Rectangle").unwrap();
    let line = by_label("Line").unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let both = [shadow.clone(), glow.clone(), soft];
    book.paste_drawing(sheet, edited(&made(rectangle, 1, 1), &both).unwrap());
    let glowing = std::slice::from_ref(&glow);
    book.paste_drawing(sheet, edited(&made(line, 5, 1), glowing).unwrap());
    let (back, _) = again(&book, None);
    for book in [&book, &back] {
        let all: Vec<&Drawing> = book.drawings(book.first_sheet()).collect();
        let effects = &shape(object(all[0])).effects;
        assert!(effects.shadow.is_some() && effects.glow.is_some());
        assert!(effects.soft.is_some());
        let effects = &shape(object(all[1])).effects;
        assert!(effects.shadow.is_none() && effects.glow.is_some());
    }
    let drawing = back.drawings(back.first_sheet()).next().unwrap();
    let less = edited(drawing, &[ShapeEdit::NoEffect(EffectKind::Shadow)]).unwrap();
    let effects = &shape(object(&less)).effects;
    assert!(effects.shadow.is_none() && effects.glow.is_some());

    let intense = ThemeStyle {
        line: (0, ShapeColor::theme(4)),
        fill: (3, ShapeColor::theme(4)),
        effect: 3,
        text: ShapeColor::theme(0),
    };
    let none = ShapeEdit::NoEffect(EffectKind::Shadow);
    let xml = |edits: &[ShapeEdit]| {
        let new = edited(&made(rectangle, 1, 1), edits).unwrap();
        new.source.unwrap().0.to_string()
    };
    assert!(xml(&[ShapeEdit::Style(intense.clone()), none.clone()]).contains("<a:effectLst/>"));
    assert!(!xml(&[none]).contains("effectLst"));

    let two = [1, 5].map(|col| (made(rectangle, col, 1), place(col, 1).1));
    let (anchor, at) = place(1, 1);
    let group = grouped(&two, "Group 3", 3, anchor, at).unwrap();
    let group = edited(&group, &[shadow]).unwrap();
    for member in members(&group) {
        assert!(shape(member).effects.shadow.is_some());
    }
}

/// The first change to the effects of a shape whose style takes some from
/// the theme writes those into the shape's own list, in the colour of the
/// style, and only then is one put in or taken off: as Excel 365 did with
/// each of these (hidden, `Glow.Radius`, `SoftEdge.Radius`,
/// `Reflection.Type` and `Shadow.Visible` over the three rows of styles).
#[test]
fn a_change_of_effects_keeps_the_others_of_the_theme() {
    const GLOW: &str = r#"<a:glow rad="50800"><a:schemeClr val="accent1"><a:tint val="68000"/><a:shade val="93000"/><a:alpha val="37000"/><a:satMod val="250000"/></a:schemeClr></a:glow>"#;
    const SHADOW: &str = r#"<a:outerShdw blurRad="38100" dist="25400" dir="5400000" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="60000"/></a:srgbClr></a:outerShdw>"#;
    const OFFICE: &str = r#"<a:outerShdw blurRad="57150" dist="19050" dir="5400000" algn="ctr" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="63000"/></a:srgbClr></a:outerShdw>"#;
    let office = Book::new().theme().effects.clone();
    let named = |name: &str| {
        let mut sets = zcel_io::themes::effect_sets().iter();
        sets.find(|set| set.name == name).unwrap().clone()
    };
    let theme = |label: &str| {
        let mut themes = zcel_core::theme::THEMES.iter();
        let at = themes.position(|t| t.label == label).unwrap();
        zcel_io::themes::preset(at).unwrap().effects
    };
    let (frosted, organic) = (named("Frosted Glass"), theme("Organic"));
    let rectangle = by_label("Rectangle").unwrap();
    let styled = |effect: u32| {
        let style = ThemeStyle {
            line: (0, ShapeColor::theme(4)),
            fill: (3, ShapeColor::theme(4)),
            effect,
            text: ShapeColor::theme(0),
        };
        edited(&made(rectangle, 1, 1), &[ShapeEdit::Style(style)]).unwrap()
    };
    let list = |drawing: &Drawing| {
        let xml = drawing.source.as_ref().unwrap().0.to_string();
        let from = xml.find("<a:effectLst")?;
        let to = xml.find("</a:effectLst>").unwrap_or(from);
        Some(match to == from {
            true => String::new(),
            false => xml[from + "<a:effectLst>".len()..to].to_owned(),
        })
    };
    let soft = ShapeEdit::Effect(EffectKind::SoftEdges, EffectPart::Size, 5.);
    const SOFT: &str = r#"<a:softEdge rad="63500"/>"#;
    let none = ShapeEdit::NoEffect;
    use EffectKind::{Glow, Reflection, Shadow, SoftEdges};
    for (effects, style, edit, wrote) in [
        (&office, 3, soft.clone(), Some(format!("{OFFICE}{SOFT}"))),
        (&office, 3, none(Glow), Some(OFFICE.to_owned())),
        (&office, 3, none(Reflection), Some(OFFICE.to_owned())),
        (&office, 3, none(SoftEdges), Some(OFFICE.to_owned())),
        (&office, 3, none(Shadow), Some(String::new())),
        (&office, 1, soft.clone(), Some(SOFT.to_owned())),
        (&office, 1, none(Shadow), None),
        (&office, 0, none(Shadow), None),
        (&organic, 3, soft.clone(), Some(format!("{SHADOW}{SOFT}"))),
        (&organic, 3, none(Glow), Some(SHADOW.to_owned())),
        (&frosted, 3, soft.clone(), Some(format!("{GLOW}{SOFT}"))),
        (&frosted, 3, none(Glow), Some(String::new())),
        (&frosted, 3, none(SoftEdges), Some(GLOW.to_owned())),
        (&frosted, 3, none(Shadow), None),
        (&frosted, 0, soft.clone(), Some(SOFT.to_owned())),
    ] {
        let new = edited_in(&styled(style), std::slice::from_ref(&edit), effects).unwrap();
        assert_eq!(list(&new), wrote, "{} {style} {edit:?}", effects.name);
        // A second change starts from the shape's own list.
        let twice = edited_in(&new, &[edit], &office).unwrap();
        if wrote.is_some() {
            assert_eq!(list(&twice), wrote);
        }
    }
    // A gallery's look is put beside the theme's shadow, and what is in the
    // shape comes back from the file, to be drawn.
    let glow = ShapeEdit::Look(glows()[3]);
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.paste_drawing(sheet, edited(&styled(3), &[glow]).unwrap());
    let (back, _) = again(&book, None);
    for book in [&book, &back] {
        let drawing = book.drawings(book.first_sheet()).next().unwrap();
        let effects = &shape(object(drawing)).effects;
        assert!(effects.glow.is_some() && effects.shadow.is_some());
        let off = edited(drawing, &[none(Glow)]).unwrap();
        assert_eq!(list(&off).as_deref(), Some(OFFICE));
    }
}

/// A shape of the file changed keeps what zcel does not read, and the
/// other shapes are not touched.
#[test]
fn a_files_shape_keeps_what_a_change_does_not_touch() {
    let source = std::fs::read(fixture("excel-oracle/shapes.xlsx")).unwrap();
    let book = read(&source);
    let sheet = book.sheet_by_name("Text").unwrap();
    let mut changed = book.clone();
    let many = |d: &&Drawing| match &d.kind {
        DrawingKind::Shape(o) => matches!(&o.kind, ObjectKind::Shape(s)
            if s.text.as_ref().is_some_and(|t| t.paragraphs.iter().any(|p| p.runs.len() > 2))),
        _ => false,
    };
    let rich = book.drawings(sheet).find(many).unwrap().clone();
    let text = shape(object(&rich)).text.as_ref().unwrap();
    // A word put in front of the last letter.
    let mut typed = text.plain();
    let last = typed.char_indices().next_back().unwrap().0;
    typed.insert_str(last, "typed\nin ");
    let new = edited(&rich, &[ShapeEdit::Text(typed.clone())]).unwrap();
    let now = shape(object(&new)).text.as_ref().unwrap();
    assert_eq!(now.plain(), typed);
    let runs = |t: &zcel_core::shape::text::TextBody| -> Vec<_> {
        t.paragraphs.iter().flat_map(|p| p.runs.clone()).collect()
    };
    let (was, is) = (runs(text), runs(now));
    assert_eq!(
        was[..was.len() - 1],
        is[..was.len() - 1],
        "the runs before it"
    );
    assert_eq!(is.last().unwrap().look, was.last().unwrap().look);
    // Typed back, it is as it was.
    let back = edited(&new, &[ShapeEdit::Text(text.plain())]).unwrap();
    assert_eq!(
        shape(object(&back)).text.as_ref().unwrap().plain(),
        text.plain()
    );
    assert!(changed.set_drawing(sheet, new));

    let (saved, _) = again(&changed, Some(&source));
    let there = saved.sheet_by_name("Text").unwrap();
    for (was, is) in book.drawings(sheet).zip(saved.drawings(there)) {
        if was.id == rich.id {
            let plain = shape(object(is)).text.as_ref().unwrap().plain();
            assert_eq!(plain, typed);
        } else {
            assert_eq!(was.source, is.source, "{}", was.name);
        }
    }
}

#[test]
fn a_name_an_alternative_text_and_hiding_are_saved() {
    for (file, sheet) in [
        ("excel-oracle/shapes.xlsx", "Looks"),
        ("corpus/charts.xlsx", "Charts"),
        ("corpus/images.xlsx", "Images"),
    ] {
        let source = std::fs::read(fixture(file)).unwrap();
        let mut book = read(&source);
        let sheet_id = book.sheet_by_name(sheet).unwrap();
        let mut drawing = book.drawings(sheet_id).next().unwrap().clone();
        assert!(!drawing.hidden);
        drawing.name = "A & B".into();
        drawing.description = Some("what it \"shows\"".into());
        drawing.hidden = true;
        book.set_drawing(sheet_id, drawing.clone());
        let (back, _) = again(&book, Some(&source));
        let is = back
            .drawings(back.sheet_by_name(sheet).unwrap())
            .next()
            .unwrap();
        assert_eq!(
            (&is.name, &is.description, is.hidden),
            (&drawing.name, &drawing.description, true),
            "{file}"
        );
    }
}

/// An anchor of another kind goes into the file as that.
#[test]
fn an_anchor_made_one_of_another_kind_is_saved() {
    let source = std::fs::read(fixture("corpus/images.xlsx")).unwrap();
    let mut book = read(&source);
    let sheet = book.first_sheet();
    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    let anchors = [
        Anchor::OneCell {
            from: Marker::new(3, 9525, 4, 0),
            size: (457_200, 914_400),
        },
        Anchor::Absolute {
            pos: (1_000_000, 2_000_000),
            size: (457_200, 914_400),
        },
    ];
    for (id, anchor) in ids.iter().zip(anchors) {
        book.set_drawing_anchor(sheet, *id, anchor);
    }
    let (back, _) = again(&book, Some(&source));
    let is: Vec<_> = back
        .drawings(back.first_sheet())
        .map(|d| d.anchor)
        .collect();
    assert_eq!(is, anchors);
}

fn boxed(drawing: &Drawing, at: [i64; 4]) -> (Drawing, [i64; 4]) {
    (drawing.clone(), at)
}

#[test]
fn shapes_are_grouped_and_ungrouped() {
    let oval = made(by_label("Oval").unwrap(), 1, 1);
    let oval = edited(
        &oval,
        &[ShapeEdit::Turn(90.), ShapeEdit::Text("in it".into())],
    )
    .unwrap();
    let line = made(by_label("Line Arrow").unwrap(), 5, 1);
    let source = std::fs::read(fixture("corpus/images.xlsx")).unwrap();
    let mut book = read(&source);
    let sheet = book.first_sheet();
    let picture = book.drawings(sheet).next().unwrap().clone();
    let a = [609_600, 190_500, 762_000, 1_219_200];
    let b = [3_048_000, 190_500, 1_219_200, 762_000];
    let c = [609_600, 1_905_000, 500_000, 500_000];
    let (anchor, _) = place(1, 1);
    let all = [609_600, 190_500, 3_657_600, 2_214_500];
    let group = grouped(
        &[boxed(&oval, a), boxed(&line, b), boxed(&picture, c)],
        "Group 1",
        free_number(&book, sheet),
        anchor,
        all,
    )
    .unwrap();
    let ids = book.replace_drawings(sheet, &[picture.id], vec![group]);
    assert_eq!(ids.len(), 1);
    let (back, bytes) = again(&book, Some(&source));
    let there = back.first_sheet();
    let is = named(&back, there, "Group 1");
    let inside = members(is);
    assert_eq!(inside.len(), 3);
    assert_eq!(inside[0].name, "Oval 0");
    assert_eq!(inside[2].name, picture.name);
    let p = &inside[0].place;
    // On its side, it is as wide as the box around it is high.
    assert_eq!(
        (p.x, p.y, p.w, p.h, p.turn),
        (381_000., 419_100., 1_219_200., 762_000., 90.)
    );
    assert!(matches!(&shape(&inside[2]).fill, Some(Fill::Picture(_))));

    // Taken apart, each is where it was and what it was.
    let mut boxes = Vec::new();
    let kept = std::cell::RefCell::new(&mut boxes);
    let parts = ungrouped(is, all, &|at| {
        kept.borrow_mut().push(at);
        anchor
    })
    .unwrap();
    assert_eq!(boxes, [a, b, c]);
    assert!(parts[2].kind.image().is_some_and(|p| p.bytes.len() > 10));
    assert_eq!(
        shape(object(&parts[0])).text.as_ref().unwrap().plain(),
        "in it"
    );
    let mut apart = back.clone();
    apart.replace_drawings(there, &[is.id], parts);
    let (last, _) = again(&apart, Some(&bytes));
    let names: Vec<_> = last
        .drawings(last.first_sheet())
        .map(|d| d.name.clone())
        .collect();
    assert!(
        names.contains(&"Oval 0".to_owned()) && names.contains(&picture.name),
        "{names:?}"
    );

    // A group on its side, twice as large, turns what is in it.
    let turned = edited(is, &[ShapeEdit::Turn(90.)]).unwrap();
    let parts = ungrouped(&turned, [0, 0, 4_429_000, 7_315_200], &|_| anchor).unwrap();
    let p = &object(&parts[0]).place;
    assert_eq!((p.turn, p.w, p.h), (180., 2_438_400., 1_524_000.));
}

/// Files for Excel to open (`open-check.ps1`), in `ZCEL_ORACLE_DIR`.
#[test]
#[ignore = "writes files for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let book = gallery();
    zcel_io::save_as(
        &book,
        book.first_sheet(),
        &out.join("made-gallery.xlsx"),
        None,
    )
    .unwrap();

    let source = fixture("excel-oracle/shapes.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let style = ThemeStyle {
        line: (1, ShapeColor::theme(6)),
        fill: (3, ShapeColor::theme(6)),
        effect: 2,
        text: ShapeColor::theme(0),
    };
    let edits: [&[ShapeEdit]; 7] = [
        &[ShapeEdit::Fill(Some(ShapeColor::rgb(0xFF_C000)))],
        &[ShapeEdit::Line(None)],
        &[ShapeEdit::LineWidth(4.5), ShapeEdit::LineDash("sysDot")],
        &[ShapeEdit::Style(style)],
        &[ShapeEdit::Turn(45.), ShapeEdit::FlipDown],
        &[
            ShapeEdit::Text("One\nTwo & three".into()),
            ShapeEdit::Letters(LetterEdit::Bold(true)),
            ShapeEdit::Align(TextAlign::Right),
        ],
        &[ShapeEdit::Geometry("cube".into())],
    ];
    for sheet in book.sheet_ids() {
        let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
        for (drawing, edits) in all.iter().zip(edits.iter().cycle()) {
            if let Some(new) = edited(drawing, edits) {
                book.set_drawing(sheet, new);
            }
        }
        // The first five in a group, and the groups taken apart.
        let (anchor, _) = place(2, 2);
        let row = |n: usize| [n as i64 * 700_000, 0, 600_000, 600_000];
        let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
        let few: Vec<_> = all
            .iter()
            .take(5)
            .enumerate()
            .map(|(n, d)| (d.clone(), row(n)))
            .collect();
        let ids: Vec<_> = few.iter().map(|(d, _)| d.id).collect();
        let apart = matches!(object(&all[0]).kind, ObjectKind::Group { .. });
        if apart {
            let (first, at) = (&all[0], [609_600, 190_500, 3_000_000, 2_000_000]);
            let parts = ungrouped(first, at, &|[x, y, w, h]| Anchor::TwoCell {
                from: Marker::new(0, x, 0, y),
                to: Marker::new((w / 609_600) as u32 + 1, 0, (h / 190_500) as u32 + 1, 0),
                follows: Follows::MoveAndSize,
                size: Some((w, h)),
            });
            book.replace_drawings(sheet, &[first.id], parts.unwrap());
        } else {
            let number = free_number(&book, sheet);
            let group = grouped(&few, "Group 1", number, anchor, [0, 0, 3_400_000, 600_000]);
            book.replace_drawings(sheet, &ids, vec![group.unwrap()]);
        }
    }
    let path = out.join("changed-shapes.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&source)).unwrap();
}

/// Shapes with every effect of Shape Effects' galleries and with their
/// text coloured, for `read-shape-effects.ps1` to open in Excel and read
/// back: `made-effects.xlsx` in `ZCEL_ORACLE_DIR`, each shape named after
/// what it was given.
#[test]
#[ignore = "writes files for Excel"]
fn write_effects_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let rectangle = by_label("Rectangle").unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut count = 0;
    let mut put = |book: &mut Book, name: &str, shape: GalleryShape, edits: &[ShapeEdit]| {
        let (anchor, at) = place(1 + count % 8 * 3, 1 + count / 8 * 6);
        count += 1;
        let new = new_shape(&NewShape {
            preset: shape.preset,
            name: name.to_owned(),
            text_box: shape.text_box,
            heads: shape.heads,
            flips: (false, false),
            anchor,
            at,
        });
        book.paste_drawing(sheet, edited(&new, edits).unwrap());
    };
    let all = shadows().into_iter().flat_map(|(_, looks)| looks.iter());
    let all = all.chain(reflections()).chain(glows()).chain(soft_edges());
    for look in all {
        put(&mut book, look.name, rectangle, &[ShapeEdit::Look(*look)]);
    }
    // One of each kind, given in the order the file does not have them
    // in, and then some taken off again.
    let every = [
        ShapeEdit::Look(soft_edges()[2]),
        ShapeEdit::Look(reflections()[1]),
        ShapeEdit::Look(shadows()[1].1[0]),
        ShapeEdit::Look(glows()[3]),
        ShapeEdit::Look(shadows()[0].1[2]),
    ];
    put(&mut book, "every", rectangle, &every);
    let mut fewer = every.to_vec();
    fewer.push(ShapeEdit::NoEffect(EffectKind::Glow));
    fewer.push(ShapeEdit::NoEffect(EffectKind::Reflection));
    put(&mut book, "shadow and soft", rectangle, &fewer);
    let intense = ThemeStyle {
        line: (0, ShapeColor::theme(4)),
        fill: (3, ShapeColor::theme(4)),
        effect: 3,
        text: ShapeColor::theme(0),
    };
    let styled = ShapeEdit::Style(intense);
    put(&mut book, "style", rectangle, std::slice::from_ref(&styled));
    let none = ShapeEdit::NoEffect(EffectKind::Shadow);
    put(
        &mut book,
        "style no shadow",
        rectangle,
        &[styled.clone(), none],
    );
    let glow = ShapeEdit::Look(glows()[0]);
    put(
        &mut book,
        "style glow",
        rectangle,
        &[styled.clone(), glow.clone()],
    );
    let none = ShapeEdit::NoEffect(EffectKind::Glow);
    put(&mut book, "style no glow", rectangle, &[styled, none]);
    put(&mut book, "line glow", by_label("Line").unwrap(), &[glow]);
    // Text Fill: a colour of the theme, one of its own, and the style's
    // again.
    let text = ShapeEdit::Text("Text".into());
    let color = |c: Option<ShapeColor>| ShapeEdit::Letters(LetterEdit::Color(c));
    let theme = color(Some(ShapeColor::theme(5)));
    put(
        &mut book,
        "text theme",
        rectangle,
        &[text.clone(), theme.clone()],
    );
    let red = color(Some(ShapeColor::rgb(0xC0_0000)));
    put(
        &mut book,
        "text red",
        rectangle,
        &[text.clone(), red.clone()],
    );
    put(
        &mut book,
        "text automatic",
        rectangle,
        &[text.clone(), red.clone(), color(None)],
    );
    put(&mut book, "text coloured first", rectangle, &[red, text]);
    let path = out.join("made-effects.xlsx");
    zcel_io::save_as(&book, sheet, &path, None).unwrap();
    // And each given another effect after a load, over the file.
    let mut book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
    let more = [
        ShapeEdit::Look(glows()[7]),
        ShapeEdit::Look(shadows()[2].1[1]),
        ShapeEdit::NoEffect(EffectKind::SoftEdges),
        ShapeEdit::Look(reflections()[4]),
        ShapeEdit::NoEffect(EffectKind::Shadow),
    ];
    for (drawing, edit) in all.iter().zip(more.iter().cycle()) {
        let new = edited(drawing, std::slice::from_ref(edit)).unwrap();
        book.set_drawing(sheet, new);
    }
    let to = out.join("changed-effects.xlsx");
    zcel_io::save_as(&book, sheet, &to, Some(&path)).unwrap();
}

#[test]
fn the_text_of_one_shape_of_a_group_changes() {
    let texts = |object: &Object| {
        let mut texts = Vec::new();
        object.visit(&mut |o| {
            if let ObjectKind::Shape(shape) = &o.kind {
                texts.push(shape.text.as_ref().map(|t| t.plain()).unwrap_or_default());
            }
        });
        texts
    };
    let with = |text: &str| {
        let made = made(by_label("Oval").unwrap(), 1, 1);
        edited(&made, &[ShapeEdit::Text(text.into())]).unwrap()
    };
    let a = [609_600, 190_500, 762_000, 1_219_200];
    let b = [3_048_000, 190_500, 1_219_200, 762_000];
    let all = [609_600, 190_500, 3_657_600, 1_219_200];
    let (anchor, _) = place(1, 1);
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let group = |parts: &[_], name: &str| grouped(parts, name, 9, anchor, all).unwrap();
    let inner = group(&[boxed(&with("one"), a), boxed(&with("two"), b)], "Inner");
    let outer = group(&[boxed(&inner, all), boxed(&with("three"), a)], "Outer");
    // The group, the group in it, its two shapes, and the last.
    let outer = edited(&outer, &[ShapeEdit::TextOf(3, "second".into())]).unwrap();
    let outer = edited(&outer, &[ShapeEdit::TextOf(4, "third".into())]).unwrap();
    book.replace_drawings(sheet, &[], vec![outer]);
    let (back, _) = again(&book, None);
    let drawing = back.drawings(back.first_sheet()).next().unwrap();
    assert_eq!(texts(object(drawing)), ["one", "second", "third"]);
}
