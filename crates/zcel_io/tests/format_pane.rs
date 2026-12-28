//! What the Format Shape pane sets: each setting read from the shapes a
//! hidden Excel gave it through its object model (`format-pane.xlsx`, by
//! `tools/oracle/windows/make-format-pane.ps1`), and each made by zcel,
//! saved and read again. What Excel says of zcel's file is asked by
//! `check-format-pane.ps1`.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::shape::color::{ColorChange, ShapeColor};
use zcel_core::shape::line::{Compound, Head, HeadKind};
use zcel_core::shape::mark::{Cap, Join};
use zcel_core::shape::text::{TextAnchor, TextBody, TextFit, TextWay};
use zcel_core::shape::{Dash, Fill, Gradient, GradientWay, ObjectKind, Shape};
use zcel_core::{Anchor, Book, Drawing, DrawingKind, Follows, Marker, Rules};
use zcel_io::shapes::{BodyEdit, EffectKind, EffectPart, LetterEdit, NewShape, ShapeEdit};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/format-pane.xlsx")
}

fn shape(drawing: &Drawing) -> &Shape {
    match &drawing.kind {
        DrawingKind::Shape(object) => match &object.kind {
            ObjectKind::Shape(shape) => shape,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn body(drawing: &Drawing) -> &TextBody {
    shape(drawing).text.as_ref().unwrap()
}

fn named<'a>(book: &'a Book, name: &str) -> &'a Drawing {
    let mut all = book.drawings(book.first_sheet());
    all.find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn follows(drawing: &Drawing) -> Follows {
    match drawing.anchor {
        Anchor::TwoCell { follows, .. } => follows,
        _ => panic!("{:?}", drawing.anchor),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn what_excel_set_is_read() {
    let book = zcel_io::load(&fixture()).unwrap().book;
    let of = |name| named(&book, name);
    let plain = of("plain");
    assert_eq!(plain.rules, Rules::default());
    assert_eq!(follows(plain), Follows::MoveAndSize);
    assert_eq!(follows(of("move")), Follows::Move);
    assert_eq!(follows(of("free")), Follows::Stay);
    let rules = |change: fn(&mut Rules)| {
        let mut rules = Rules::default();
        change(&mut rules);
        rules
    };
    assert_eq!(of("not printed").rules, rules(|r| r.prints = false));
    assert_eq!(of("unlocked").rules, rules(|r| r.locked = false));
    assert_eq!(of("text unlocked").rules, rules(|r| r.text_locked = false));
    assert_eq!(of("ratio").rules, rules(|r| r.keeps_ratio = true));

    assert_eq!(body(plain).fit, TextFit::None);
    assert_eq!(body(of("middle")).anchor, TextAnchor::Middle);
    assert!(body(of("top centered")).centered);
    assert_eq!(body(of("down")).way, TextWay::Down);
    assert_eq!(body(of("up")).way, TextWay::Up);
    assert_eq!(body(of("grow")).fit, TextFit::Grow);
    assert_eq!(body(of("shrink")).fit, TextFit::Shrink);
    assert!(body(plain).clip_down && !body(of("overflow")).clip_down);
    assert_eq!(body(of("margins")).insets, [182_880, 0, 91_440, 45_720]);
    assert!(body(plain).wrap && !body(of("no wrap")).wrap);

    assert_eq!(shape(of("no fill")).fill, Some(Fill::None));
    let Some(Fill::Pattern { name, ink, ground }) = &shape(of("pattern")).fill else {
        panic!()
    };
    assert_eq!(name, "ltUpDiag");
    assert_eq!(
        (ink, ground),
        (&ShapeColor::rgb(0xFF_0000), &ShapeColor::rgb(0xFF_FF00))
    );
    let gradient = |name| match &shape(of(name)).fill {
        Some(Fill::Gradient(gradient)) => gradient,
        other => panic!("{other:?}"),
    };
    let turned = gradient("gradient");
    assert_eq!(
        turned.way,
        GradientWay::Linear {
            angle: 45.,
            scaled: true
        }
    );
    // In the order of their places, whatever the file's.
    let places: Vec<f64> = turned.stops.iter().map(|s| s.0).collect();
    assert_eq!(places, [0., 0.25, 1.]);
    assert_eq!(gradient("from center").way, GradientWay::Rect([0.5; 4]));

    let line = &shape(of("line")).line;
    assert_eq!(
        (line.width, line.compound),
        (Some(76_200.), Some(Compound::Triple))
    );
    assert_eq!(line.dash, Some(Dash::Preset("dash".into())));
    assert_eq!(shape(of("no line")).line.fill, Some(Fill::None));
    let heads = &shape(of("heads")).line;
    assert_eq!(heads.start.unwrap().kind, HeadKind::Triangle);
    let end = heads.end.unwrap();
    assert_eq!((end.kind, end.width, end.length), (HeadKind::Diamond, 0, 2));

    let shadow = shape(of("shadow")).effects.shadow.as_ref().unwrap();
    assert!(near(shadow.distance, 63_500.) && near(shadow.scale.0, 1.1));
    let (size, _) = shape(of("glow")).effects.glow.as_ref().unwrap();
    assert!(near(*size, 152_400.));
    assert_eq!(shape(of("soft")).effects.soft, Some(88_900.));
    let reflection = shape(of("reflection")).effects.reflection.as_ref().unwrap();
    assert!(near(reflection.to.1, 0.4) && near(reflection.from.0, 0.4));

    let look = |name| &body(of(name)).paragraphs[0].runs[0].look;
    let outline = look("text line").outline.as_ref().unwrap();
    assert_eq!(outline.width, Some(19_050.));
    assert_eq!(outline.fill, Some(Fill::Solid(ShapeColor::rgb(0xFF_0000))));
    assert_eq!(look("text no fill").fill.as_deref(), Some(&Fill::None));
    assert!(matches!(
        look("text gradient").fill.as_deref(),
        Some(Fill::Gradient(_))
    ));
}

fn red() -> ShapeColor {
    ShapeColor::rgb(0xFF_0000)
}

fn clear(color: ShapeColor, alpha: f64) -> ShapeColor {
    let mut color = color;
    color.changes.push(ColorChange::Alpha(alpha));
    color
}

fn gradient(way: GradientWay) -> Fill {
    Fill::Gradient(Gradient {
        stops: vec![
            (0., red()),
            (0.4, clear(ShapeColor::theme(4), 0.7)),
            (1., ShapeColor::rgb(0xFF)),
        ],
        way,
        turns: false,
    })
}

/// A shape for each setting: its name, which begins with what
/// `check-format-pane.ps1` is to say of it, and what is done to it.
fn made() -> Vec<(&'static str, Vec<ShapeEdit>)> {
    use ShapeEdit as E;
    let effect = |kind, parts: &[(EffectPart, f64)]| -> Vec<ShapeEdit> {
        let parts = parts.iter();
        parts.map(|(part, v)| E::Effect(kind, *part, *v)).collect()
    };
    let mut shadow = effect(
        EffectKind::Shadow,
        &[
            (EffectPart::Transparency, 0.3),
            (EffectPart::Size, 1.1),
            (EffectPart::Blur, 10.),
            (EffectPart::Angle, 0.),
            (EffectPart::Distance, 5.),
        ],
    );
    shadow.insert(0, E::EffectColor(EffectKind::Shadow, red()));
    let mut glow = effect(
        EffectKind::Glow,
        &[(EffectPart::Size, 12.), (EffectPart::Transparency, 0.5)],
    );
    glow.insert(0, E::EffectColor(EffectKind::Glow, red()));
    vec![
        (
            "body middle centered",
            vec![E::Body(BodyEdit::Place(TextAnchor::Middle, true))],
        ),
        ("body down", vec![E::Body(BodyEdit::Way(TextWay::Down))]),
        ("body up", vec![E::Body(BodyEdit::Way(TextWay::Up))]),
        (
            "body stacked",
            vec![E::Body(BodyEdit::Way(TextWay::Stacked))],
        ),
        ("body grow", vec![E::Body(BodyEdit::Grow(true))]),
        ("body overflow", vec![E::Body(BodyEdit::Overflow(true))]),
        (
            "body margins, no wrap",
            vec![
                E::Body(BodyEdit::Margin(0, 182_880)),
                E::Body(BodyEdit::Margin(1, 0)),
                E::Body(BodyEdit::Margin(3, 25_400)),
                E::Body(BodyEdit::Wrap(false)),
            ],
        ),
        ("fill none", vec![E::FillWith(Fill::None)]),
        (
            "fill solid",
            vec![E::FillWith(Fill::Solid(clear(red(), 0.6)))],
        ),
        (
            "fill pattern",
            vec![E::FillWith(Fill::Pattern {
                name: "ltUpDiag".into(),
                ink: red(),
                ground: ShapeColor::rgb(0xFF_FF00),
            })],
        ),
        (
            "fill linear",
            vec![E::FillWith(gradient(GradientWay::Linear {
                angle: 45.,
                scaled: false,
            }))],
        ),
        (
            "fill radial",
            vec![E::FillWith(gradient(GradientWay::Circle([1.; 4])))],
        ),
        (
            "fill rectangular",
            vec![E::FillWith(gradient(GradientWay::Rect([0.5; 4])))],
        ),
        (
            "fill path",
            vec![E::FillWith(gradient(GradientWay::Outline([0.5; 4])))],
        ),
        (
            "line",
            vec![
                E::LineWith(Fill::Solid(clear(red(), 0.75))),
                E::LineWidth(6.),
                E::LineCompound(Compound::Triple),
                E::LineDash("dash"),
                E::LineCap(Cap::Round),
                E::LineJoin(Join::Bevel),
            ],
        ),
        (
            "line gradient",
            vec![E::LineWith(gradient(GradientWay::Linear {
                angle: 90.,
                scaled: true,
            }))],
        ),
        ("line none", vec![E::LineWith(Fill::None)]),
        ("shadow", shadow),
        ("glow", glow),
        (
            "soft",
            effect(EffectKind::SoftEdges, &[(EffectPart::Size, 7.)]),
        ),
        (
            "reflection",
            effect(
                EffectKind::Reflection,
                &[
                    (EffectPart::Transparency, 0.6),
                    (EffectPart::Size, 0.4),
                    (EffectPart::Blur, 5.),
                    (EffectPart::Distance, 3.),
                ],
            ),
        ),
        (
            "letters",
            vec![
                E::Letters(LetterEdit::Fill(Fill::Solid(clear(red(), 0.6)))),
                E::Letters(LetterEdit::Line(Fill::Solid(ShapeColor::rgb(0xFF)))),
                E::Letters(LetterEdit::LineWidth(1.5)),
                E::Letters(LetterEdit::LineDash("dash")),
            ],
        ),
        (
            "letters gradient",
            vec![E::Letters(LetterEdit::Fill(gradient(
                GradientWay::Linear {
                    angle: 0.,
                    scaled: true,
                },
            )))],
        ),
        (
            "letters none",
            vec![E::Letters(LetterEdit::Fill(Fill::None))],
        ),
    ]
}

/// The nth shape of the sheet, before anything is set.
fn new_shape(n: usize, name: &str, preset: &str) -> Drawing {
    let (col, row) = (1 + 3 * (n as u32 % 5), 1 + 6 * (n as u32 / 5));
    let marker = |col, row| Marker::new(col, 0, row, 0);
    let side = |cells: u32, size: i64| i64::from(cells) * size;
    zcel_io::shapes::new_shape(&NewShape {
        preset,
        name: format!("made {name}"),
        text_box: false,
        heads: (false, false),
        flips: (false, false),
        anchor: Anchor::TwoCell {
            from: marker(col, row),
            to: marker(col + 2, row + 4),
            follows: Follows::MoveAndSize,
            size: None,
        },
        at: [
            side(col, 609_600),
            side(row, 190_500),
            2 * 609_600,
            4 * 190_500,
        ],
    })
}

/// A book with a shape for each of [`made`], and those of the properties.
fn book() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut n = 0;
    let mut add = |name: &str, preset: &str, edits: &[ShapeEdit], rules: Rules| {
        let mut drawing = new_shape(n, name, preset);
        n += 1;
        let mut edits = edits.to_vec();
        if preset == "rect" {
            edits.insert(0, ShapeEdit::Text("abc".into()));
        }
        drawing = zcel_io::shapes::edited(&drawing, &edits)
            .or_else(|| edits.is_empty().then_some(drawing))
            .unwrap_or_else(|| panic!("{name}"));
        drawing.rules = rules;
        book.paste_drawing(sheet, drawing);
    };
    for (name, edits) in made() {
        add(name, "rect", &edits, Rules::default());
    }
    let heads = [
        ShapeEdit::LineHead {
            end: false,
            head: Some(Head {
                kind: HeadKind::Open,
                width: 1,
                length: 1,
            }),
        },
        ShapeEdit::LineHead {
            end: true,
            head: Some(Head {
                kind: HeadKind::Diamond,
                width: 0,
                length: 2,
            }),
        },
    ];
    add("line heads", "line", &heads, Rules::default());
    let none = Rules {
        prints: false,
        locked: false,
        text_locked: false,
        keeps_ratio: true,
    };
    add("rules off", "rect", &[], none);
    add("rules on", "rect", &[], Rules::default());
    book
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    let mut part = zip.by_name(name).unwrap();
    part.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn what_the_pane_sets_is_kept_through_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("made.xlsx");
    let book = book();
    zcel_io::save_as(&book, book.first_sheet(), &file, None).unwrap();
    let back = zcel_io::load(&file).unwrap().book;
    let sheet = book.first_sheet();
    for was in book.drawings(sheet) {
        let now = named(&back, &was.name);
        assert_eq!(now.rules, was.rules, "{}", was.name);
        assert_eq!(now.kind, was.kind, "{}", was.name);
    }
    // As Excel writes them.
    let xml = part(&file, "xl/drawings/drawing1.xml");
    for said in [
        r#"fLocksText="0""#,
        r#"fPrintsWithSheet="0""#,
        r#"fLocksWithSheet="0""#,
        r#"<a:spLocks noChangeAspect="1"/>"#,
        r#"anchor="ctr" anchorCtr="1""#,
        r#"vert="vert270""#,
        "<a:spAutoFit/>",
        r#"wrap="none""#,
        r#"<a:pattFill prst="ltUpDiag">"#,
        r#"<a:lin ang="2700000" scaled="0"/>"#,
        r#"<a:path path="shape">"#,
        r#"cmpd="tri""#,
        "<a:bevel/>",
        r#"<a:softEdge rad="88900"/>"#,
        r#"<a:ln w="19050">"#,
        r#"<a:tailEnd type="diamond" w="sm" len="lg"/>"#,
    ] {
        assert!(xml.contains(said), "{said}");
    }
}

/// A setting changed in Excel's own file changes that and nothing else of
/// the shape.
#[test]
fn a_shape_excel_made_keeps_the_rest() {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    for name in ["shadow", "gradient", "margins"] {
        let was = named(&book, name).clone();
        let edit = ShapeEdit::Body(BodyEdit::Wrap(false));
        let mut now = zcel_io::shapes::edited(&was, &[edit]).unwrap();
        now.rules.prints = false;
        assert!(!body(&now).wrap);
        assert_eq!(shape(&now).effects, shape(&was).effects);
        assert_eq!(shape(&now).fill, shape(&was).fill);
        assert_eq!(body(&now).insets, body(&was).insets);
        book.set_drawing(sheet, now);
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("kept.xlsx");
    zcel_io::save_as(&book, sheet, &file, Some(&fixture())).unwrap();
    let back = zcel_io::load(&file).unwrap().book;
    for name in ["shadow", "gradient", "margins"] {
        let now = named(&back, name);
        assert!(!now.rules.prints && !body(now).wrap, "{name}");
        assert_eq!(now.kind, named(&book, name).kind);
    }
}

/// Writes the book of [`book`] for Excel to read
/// (`tools/oracle/windows/check-format-pane.ps1`).
#[test]
#[ignore = "writes a file for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let book = book();
    let file = out.join("made-format-pane.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &file, None).unwrap();
}
