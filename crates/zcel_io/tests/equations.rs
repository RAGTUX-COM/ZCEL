//! Equations in the text of shapes, as Excel writes them
//! (`tools/oracle/windows/make-equations.ps1`): each is read, comes back
//! from a save as the file had it, and stays so when the text around it is
//! typed over.

use std::path::{Path, PathBuf};

use zcel_core::math::linear::{ZONE_END, ZONE_START};
use zcel_core::math::{Element, Equation, from_alphabet, linear};
use zcel_core::shape::ObjectKind;
use zcel_core::shape::text::TextBody;
use zcel_core::{Book, Drawing, DrawingKind, SheetId};
use zcel_io::shapes::{LetterEdit, ShapeEdit, edited};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/equations.xlsx")
}

fn load() -> Book {
    zcel_io::load(&fixture()).unwrap().book
}

fn sheet(book: &Book, name: &str) -> SheetId {
    let mut ids = book.sheet_ids().into_iter();
    ids.find(|id| book.sheet_name(*id) == name).unwrap()
}

fn named<'a>(book: &'a Book, sheet: SheetId, name: &str) -> &'a Drawing {
    let mut all = book.drawings(sheet);
    all.find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn text(drawing: &Drawing) -> &TextBody {
    let DrawingKind::Shape(object) = &drawing.kind else {
        panic!("{} is no shape", drawing.name);
    };
    let ObjectKind::Shape(shape) = &object.kind else {
        panic!("{} is no shape", drawing.name);
    };
    shape.text.as_ref().unwrap()
}

/// The equations in a drawing's text.
fn equations(drawing: &Drawing) -> Vec<&Equation> {
    let runs = text(drawing).paragraphs.iter().flat_map(|p| &p.runs);
    runs.filter_map(|r| r.math.as_deref()).collect()
}

fn source(drawing: &Drawing) -> &str {
    &drawing.source.as_ref().unwrap().0
}

/// The equations of an anchor's element as the file wrote them.
fn written(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<a14:m>") {
        let end = rest.find("</a14:m>").unwrap() + "</a14:m>".len();
        out.push(&rest[start..end]);
        rest = &rest[end..];
    }
    out
}

/// What a reader without equations is given: the text of the fallback.
fn fallback(xml: &str) -> String {
    let (_, fallback) = xml.split_once("<mc:Fallback>").unwrap();
    let mut out = String::new();
    for piece in fallback.split("<a:t>").skip(1) {
        let (text, _) = piece.split_once("</a:t>").unwrap();
        out.push_str(
            &text
                .replace("&amp;", "&")
                .replace("&gt;", ">")
                .replace("&lt;", "<"),
        );
    }
    out
}

/// The book after a save over the fixture and a load.
fn again(book: &Book) -> Book {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.xlsx");
    zcel_io::save_as(book, book.first_sheet(), &path, Some(&fixture())).unwrap();
    zcel_io::load(&path).unwrap().book
}

fn cases() -> Vec<String> {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/oracle/windows/equation-cases.txt");
    let text = std::fs::read_to_string(file).unwrap();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_equation_is_read_and_comes_back_from_a_save() {
    let book = load();
    let back = again(&book);
    let mut count = 0;
    for name in ["Corpus", "Kept"] {
        let (from, to) = (sheet(&book, name), sheet(&back, name));
        assert_eq!(book.drawings(from).count(), back.drawings(to).count());
        for (was, is) in book.drawings(from).zip(back.drawings(to)) {
            assert_eq!(was.source, is.source, "{}", was.name);
            assert_eq!(equations(was).len(), 1, "{}", was.name);
            assert_eq!(equations(was), equations(is), "{}", was.name);
            assert!(!equations(was)[0].is_empty(), "{}", was.name);
            count += 1;
        }
    }
    assert_eq!(count, cases().len() + 3);
}

/// Where Excel's linear form says the same as zcel's in other words: a
/// cube root with its degree spelled out, the matrices in brackets by
/// their own signs, and what a function is applied to without the
/// invisible brackets that hold it together.
const KNOWN: &[&str] = &[
    r"\sqrt(3&x)",
    r"\pmatrix(a&b@c&d)",
    r"\Vmatrix(a&b@c&d)",
    "max_x f(x)",
];

/// Excel's own linear form of each equation is the text of its fallback.
/// zcel's has plain letters for the italic ones, no spaces where a
/// bracket or an operator ends an operand already, and none of the
/// numbers Excel puts after a large operator.
#[test]
fn the_linear_form_is_the_one_excel_writes() {
    let book = load();
    let corpus = sheet(&book, "Corpus");
    let plain = |text: &str| -> String {
        let letters = text.chars().filter(|c| !c.is_whitespace());
        letters
            .map(|c| from_alphabet(c).map_or(c, |(plain, _)| plain))
            .collect()
    };
    let mut differ = Vec::new();
    for (n, case) in cases().iter().enumerate() {
        let drawing = named(&book, corpus, &format!("E{}", n + 1));
        let ours = linear::write(equations(drawing)[0]);
        let mut theirs = fallback(source(drawing));
        for op in ['∫', '∑', '∏', '∬', '∮', '⋃', '⋀'] {
            for options in ["24", "8"] {
                theirs = theirs.replace(&format!("{op}{options}_"), &format!("{op}_"));
            }
        }
        if plain(&ours) != plain(&theirs) && !KNOWN.contains(&case.as_str()) {
            differ.push(format!("{case}: {ours} is not {theirs}"));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn an_equation_stays_as_written_when_the_text_around_it_is_typed_over() {
    let book = load();
    let kept = sheet(&book, "Kept");
    let inline = &named(&book, kept, "Inline").clone();
    let was = text(inline).plain();
    // Excel keeps the space typed in an equation as one that does not break.
    let zone = format!("{ZONE_START}Area:\u{a0}A=πr^2{ZONE_END}");
    assert_eq!(was, format!("{zone} exactly\nA second paragraph"));
    assert!(!equations(inline)[0].display);

    let typed = format!("So {zone} about\nA second paragraph\nand a third");
    let new = edited(inline, &[ShapeEdit::Text(typed.clone())]).unwrap();
    assert_eq!(text(&new).plain(), typed);
    assert_eq!(written(source(&new)), written(source(inline)));
    assert_eq!(equations(&new), equations(inline));
    // The fallback says the same in linear form.
    assert_eq!(
        fallback(source(&new)),
        "So Area:\u{a0}A=πr^2 aboutA second paragraphand a third"
    );
    // And so it is saved.
    let mut book = book;
    assert!(book.set_drawing(kept, new.clone()));
    let back = again(&book);
    let saved = named(&back, sheet(&back, "Kept"), "Inline");
    assert_eq!(source(saved), source(&new));
    assert_eq!(text(saved).plain(), typed);

    // Bold and a size are the equation's too.
    let edits = [
        ShapeEdit::Letters(LetterEdit::Size(16.)),
        ShapeEdit::Letters(LetterEdit::Bold(true)),
    ];
    let large = edited(inline, &edits).unwrap();
    let run = &text(&large).paragraphs[0].runs[0];
    assert!(run.math.is_some());
    assert_eq!((run.look.size, run.look.bold), (16., true));
    assert_eq!(equations(&large), equations(inline));
}

#[test]
fn an_equation_goes_with_its_marks() {
    let book = load();
    let kept = sheet(&book, "Kept");
    let oval = named(&book, kept, "Oval");
    assert!(equations(oval)[0].display);
    assert!(matches!(equations(oval)[0].row[0], Element::Script { .. }));
    // Typed over altogether.
    let new = edited(oval, &[ShapeEdit::Text("none".into())]).unwrap();
    assert!(equations(&new).is_empty());
    assert!(written(source(&new)).is_empty());
    assert_eq!(fallback(source(&new)), "none");
    // One mark deleted: what it held is text.
    let text_of = text(oval).plain();
    let open = text_of.replace(ZONE_END, "");
    let new = edited(oval, &[ShapeEdit::Text(open)]).unwrap();
    assert!(equations(&new).is_empty());
    assert_eq!(text(&new).plain(), "e^iπ+1=0");
}
