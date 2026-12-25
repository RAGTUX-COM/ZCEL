//! Equations in the text of shapes, as Excel writes them
//! (`tools/oracle/windows/make-equations.ps1`): each is read, comes back
//! from a save as the file had it, and stays so when the text around it is
//! typed over.

use std::path::{Path, PathBuf};

use zcel_core::math::linear::{ZONE_END, ZONE_START};
use zcel_core::math::{Element, Equation, from_alphabet, linear};
use zcel_core::print::ApproxMeasure;
use zcel_core::shape::ObjectKind;
use zcel_core::shape::mark::Mark;
use zcel_core::shape::text::TextBody;
use zcel_core::{Anchor, Book, Drawing, DrawingKind, Follows, Marker, SheetId};
use zcel_io::shapes::{LetterEdit, NewShape, ShapeEdit, edited, new_shape};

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
                .replace("&lt;", "<")
                .replace("&quot;", "\""),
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

/// The text marks of a drawing as it is drawn `size` big: what each says,
/// where its baseline starts and its size.
fn drawn(
    book: &Book,
    sheet: SheetId,
    drawing: &Drawing,
    size: (f64, f64),
) -> Vec<(String, f64, f64, f32)> {
    let marks = book
        .drawing_marks(sheet, drawing, size, &ApproxMeasure)
        .unwrap();
    let texts = marks.into_iter().filter_map(|m| match m {
        Mark::Text {
            text, font, place, ..
        } => {
            let (x, y) = place.apply((0., 0.));
            Some((text, x, y, font.size))
        }
        _ => None,
    });
    texts.collect()
}

#[test]
fn an_equation_is_drawn_in_the_text_of_its_shape() {
    let book = load();
    let kept = sheet(&book, "Kept");
    // In a line of text: after the words before it and before those after,
    // on their baseline, its exponent smaller and higher.
    let inline = drawn(&book, kept, named(&book, kept, "Inline"), (400., 80.));
    let at = |text: &str| {
        let found = inline.iter().find(|t| t.0.trim() == text);
        found
            .unwrap_or_else(|| panic!("no {text} in {inline:?}"))
            .clone()
    };
    let (area, radius, two, exactly) = (at("Area"), at("r"), at("2"), at("exactly"));
    assert!(area.1 < radius.1 && radius.1 < two.1 && two.1 < exactly.1);
    assert_eq!((area.2, exactly.2), (radius.2, radius.2));
    assert!(two.2 < radius.2 && two.3 < radius.3);
    assert!(at("A second paragraph").2 > radius.2);
    // Alone in its paragraph it stands in the middle, in the size and with
    // the bar of its fraction.
    let large = named(&book, kept, "Large");
    let marks = book
        .drawing_marks(kept, large, (400., 107.), &ApproxMeasure)
        .unwrap();
    let texts = drawn(&book, kept, large, (400., 107.));
    let x = texts.iter().find(|t| t.0 == "x").unwrap();
    let below = texts.iter().rfind(|t| t.0 == "a").unwrap();
    assert!(x.1 > 60. && x.1 < 200. && below.2 > x.2);
    assert!((x.3 - 20. * 96. / 72.).abs() < 0.1);
    let bars = marks.iter().filter(|m| matches!(m, Mark::Fill { .. }));
    assert!(bars.count() >= 2, "the shape's own fill and the bar");
}

/// What Excel builds otherwise than zcel does, with the reason.
const BUILT_OTHERWISE: &[(&str, &str)] = &[(
    r"\int_0^\infty e^(-x^2) dx",
    "Excel takes the dx into the upper limit and leaves the integral over nothing",
)];

/// Every line of the corpus builds up in zcel to the tree Excel's own
/// build-up of it was read as.
#[test]
fn a_linear_form_builds_up_to_what_excel_builds() {
    let book = load();
    let corpus = sheet(&book, "Corpus");
    let mut differ = Vec::new();
    for (n, case) in cases().iter().enumerate() {
        let drawing = named(&book, corpus, &format!("E{}", n + 1));
        let theirs = equations(drawing)[0].joined().row;
        let ours = linear::build(case);
        let known = BUILT_OTHERWISE.iter().any(|(k, _)| k == case);
        if (ours != theirs) != known {
            differ.push(format!("{case}:\n  zcel  {ours:?}\n  Excel {theirs:?}"));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// What is lost of an equation in its linear form, by the line of the
/// corpus: built up again from it, it is not the tree it was.
const LOST_IN_LINEAR: &[&str] = &[];

/// An equation's linear form builds up to the equation again, so one whose
/// text is edited is still the one it was but for the edit.
#[test]
fn the_linear_form_of_an_equation_builds_up_to_it_again() {
    let book = load();
    let corpus = sheet(&book, "Corpus");
    let mut differ = Vec::new();
    for (n, case) in cases().iter().enumerate() {
        let drawing = named(&book, corpus, &format!("E{}", n + 1));
        let was = equations(drawing)[0].joined().row;
        let linear = linear::write(equations(drawing)[0]);
        let again = linear::build(&linear);
        if (again != was) != LOST_IN_LINEAR.contains(&case.as_str()) {
            differ.push(format!("{case}: {linear}\n  now {again:?}\n  was {was:?}"));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// An equation typed in linear form is written as its structures, and read
/// from them as it was built: for every line of the corpus, typed over
/// the equation of a text box.
#[test]
fn a_typed_equation_is_written_as_it_is_built() {
    let book = load();
    let corpus = sheet(&book, "Corpus");
    let first = named(&book, corpus, "E1");
    for case in cases() {
        let typed = format!("{ZONE_START}{case}{ZONE_END}");
        let new = edited(first, &[ShapeEdit::Text(typed)]).unwrap();
        let [equation] = equations(&new)[..] else {
            panic!("{case}: {:?}", text(&new));
        };
        assert!(equation.display, "{case}");
        assert_eq!(equation.joined().row, linear::build(&case), "{case}");
        // What does not know equations is given the same in letters.
        let plain = linear::write(equation);
        assert_eq!(fallback(source(&new)), plain, "{case}");
    }
    // Greek letters and Latin ones are in runs of their own, as Excel
    // writes them: it reads a run of both wrongly.
    let typed = format!("{ZONE_START}2\\pi r{ZONE_END}");
    let new = edited(first, &[ShapeEdit::Text(typed)]).unwrap();
    let texts: Vec<&str> = written(source(&new))[0]
        .split("<m:t>")
        .skip(1)
        .map(|t| t.split_once("</m:t>").unwrap().0)
        .collect();
    assert_eq!(texts, ["2", "𝜋", "𝑟"]);
    // It looks as the equation before it did, and is saved so.
    let typed = format!("{ZONE_START}a/b{ZONE_END}");
    let large = named(&book, sheet(&book, "Kept"), "Large");
    let new = edited(large, &[ShapeEdit::Text(typed.clone())]).unwrap();
    let xml = source(&new);
    assert!(xml.contains(r#"<m:f><m:fPr><m:ctrlPr><a:rPr lang="en-US" sz="2000" i="1">"#));
    assert!(xml.contains(r#"<a:srgbClr val="C00000"/>"#) && xml.contains("Cambria Math"));
    let kept = sheet(&book, "Kept");
    let mut book = book;
    assert!(book.set_drawing(kept, new.clone()));
    let back = again(&book);
    let saved = named(&back, sheet(&back, "Kept"), "Large");
    assert_eq!(text(saved).plain(), typed);
    assert_eq!(equations(saved), equations(&new));
}

#[test]
fn an_equation_typed_in_a_text_box_made_here_is_written_in_both_ways() {
    let mut book = load();
    let kept = sheet(&book, "Kept");
    let made = new_shape(&NewShape {
        preset: "rect",
        name: "TextBox 9".into(),
        text_box: true,
        heads: (false, false),
        flips: (false, false),
        anchor: Anchor::TwoCell {
            from: Marker::new(8, 0, 2, 0),
            to: Marker::new(12, 0, 6, 0),
            follows: Follows::MoveAndSize,
            size: Some((2_438_400, 762_000)),
        },
        at: [4_876_800, 381_000, 2_438_400, 762_000],
    });
    let typed = format!("Mass: {ZONE_START}E=mc^2{ZONE_END}\n{ZONE_START}{ZONE_END}");
    let new = edited(&made, &[ShapeEdit::Text(typed.clone())]).unwrap();
    // The shape for those that know equations, and the same in letters for
    // those that do not.
    let xml = source(&new);
    assert!(xml.contains("<mc:AlternateContent xmlns:mc="));
    assert!(xml.contains(r#"<mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14"><xdr:sp "#));
    assert_eq!(fallback(xml), "Mass: E=mc^2");
    assert_eq!(text(&new).plain(), typed);
    // In a line of text it is of the line; alone, and still empty, a
    // display.
    let [mass, empty] = equations(&new)[..] else {
        panic!("{:?}", text(&new));
    };
    assert!(!mass.display && empty.display && empty.is_empty());
    assert_eq!(mass.joined().row, linear::build("E=mc^2"));
    // Typing on changes it; taking a mark away leaves its letters.
    let more = typed.replace("mc^2", "mc^2/2");
    let changed = edited(&new, &[ShapeEdit::Text(more)]).unwrap();
    assert_eq!(
        equations(&changed)[0].joined().row,
        linear::build("E=mc^2/2")
    );
    assert_eq!(source(&changed).matches("<mc:AlternateContent").count(), 1);
    let unmarked = typed.replacen(ZONE_START, "", 1);
    let plain = edited(&new, &[ShapeEdit::Text(unmarked)]).unwrap();
    assert_eq!(equations(&plain).len(), 1);
    assert!(text(&plain).plain().starts_with("Mass: E=mc^2\n"));

    let id = book.paste_drawing(kept, new.clone());
    let back = again(&book);
    let there = sheet(&back, "Kept");
    let saved = back.drawings(there).find(|d| text(d).plain() == typed);
    let saved = saved.unwrap_or_else(|| panic!("{id:?} is not saved"));
    assert_eq!(text(saved).plain(), typed);
    assert_eq!(equations(saved), equations(&new));
}

/// A workbook made here with every line of the corpus typed as an
/// equation in a text box of its own, for Excel to open
/// (`tools/oracle/windows/open-check.ps1`): with `ZCEL_ORACLE_DIR` set and
/// `--ignored`. If Excel's own save of it is there too
/// (`equations-typed-excel.xlsx`), the equations in that are the ones
/// written.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_typed_equations_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut typed = cases();
    typed.push(String::new());
    for (i, case) in typed.iter().enumerate() {
        let (row, col) = ((i / 4) as u32 * 4, (i % 4) as u32 * 4);
        let made = new_shape(&NewShape {
            preset: "rect",
            name: format!("TextBox {}", i + 1),
            text_box: true,
            heads: (false, false),
            flips: (false, false),
            anchor: Anchor::TwoCell {
                from: Marker::new(col, 0, row, 0),
                to: Marker::new(col + 3, 0, row + 3, 0),
                follows: Follows::MoveAndSize,
                size: Some((1_828_800, 571_500)),
            },
            at: [0, 0, 1_828_800, 571_500],
        });
        // Every third among text, the others alone.
        let text = match i % 3 {
            0 => format!("So {ZONE_START}{case}{ZONE_END} it is"),
            _ => format!("{ZONE_START}{case}{ZONE_END}"),
        };
        let new = edited(&made, &[ShapeEdit::Text(text)]).unwrap();
        book.paste_drawing(sheet, new).unwrap();
    }
    zcel_io::save(&book, sheet, &out.join("equations-typed.xlsx")).unwrap();

    let excel = out.join("equations-typed-excel.xlsx");
    if !excel.exists() {
        return;
    }
    let back = zcel_io::load(&excel).unwrap().book;
    let there = back.first_sheet();
    let mut differ = Vec::new();
    assert_eq!(back.drawings(there).count(), typed.len());
    for (drawing, saved) in book.drawings(sheet).zip(back.drawings(there)) {
        let (mut was, is) = (equations(drawing), equations(saved));
        // An equation with nothing in it Excel leaves out.
        was.retain(|e| !e.is_empty());
        let same =
            was.len() == is.len() && was.iter().zip(&is).all(|(a, b)| a.joined() == b.joined());
        if !same {
            differ.push(format!("{}: {was:?}\n  Excel {is:?}", drawing.name));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// The parts of a package, in order, by name.
fn parts(file: &Path) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn package(parts: &[(String, Vec<u8>)], to: &Path) {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for (name, bytes) in parts {
        out.start_file(&**name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap();
}

/// The fixture with a lone surrogate, as three bytes, for the `x` of the
/// first equation of each drawing part: what Excel itself wrote for a
/// run of Greek and Latin letters (found 2026-12-25).
fn with_lone_surrogates(to: &Path) -> Vec<String> {
    let mut all = parts(&fixture());
    let mut changed = Vec::new();
    for (name, bytes) in &mut all {
        if !name.starts_with("xl/drawings/drawing") {
            continue;
        }
        let at = bytes
            .windows(5)
            .position(|w| w == b"<m:t>")
            .expect("an equation")
            + 5;
        bytes.splice(at..at, [0xED, 0xB1, 0x93]);
        assert!(std::str::from_utf8(bytes).is_err());
        changed.push(name.clone());
    }
    assert_eq!(changed.len(), 2);
    package(&all, to);
    changed
}

/// A drawing part that is not UTF-8 throughout is read with the bad
/// sequence replaced, and the user is told; before, the sheet came up
/// with no drawings and nothing said. A save that changes nothing in the
/// part leaves its bytes as they were.
#[test]
fn a_drawing_part_with_a_lone_surrogate_is_read_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let odd = dir.path().join("odd.xlsx");
    let changed = with_lone_surrogates(&odd);
    let whole = load();
    let loaded = zcel_io::load(&odd).unwrap();
    for id in whole.sheet_ids() {
        let name = whole.sheet_name(id);
        let there = sheet(&loaded.book, &name);
        assert_eq!(
            whole.drawings(id).count(),
            loaded.book.drawings(there).count(),
            "{name}"
        );
    }
    let repaired: Vec<String> = (loaded.report.warnings().iter())
        .filter_map(|w| match w {
            zcel_io::Warning::PartRepaired(part) => Some(part.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(repaired, changed);
    assert!(loaded.report.summary().unwrap().contains("not valid"));
    // The equation has the replacement character where the surrogate was.
    let corpus = sheet(&loaded.book, "Corpus");
    let first = loaded.book.drawings(corpus).next().unwrap();
    assert!(linear::write(equations(first)[0]).contains('\u{fffd}'));

    // Saved with nothing changed, the part is the file's to the byte.
    let out = dir.path().join("out.xlsx");
    let first_sheet = loaded.book.first_sheet();
    zcel_io::save_as(&loaded.book, first_sheet, &out, Some(&odd)).unwrap();
    let (before, after) = (parts(&odd), parts(&out));
    for name in &changed {
        let of = |all: &[(String, Vec<u8>)]| all.iter().find(|(n, _)| n == name).unwrap().1.clone();
        assert!(of(&before) == of(&after), "{name} was rewritten");
    }

    // With another shape of the sheet changed the part is written anew,
    // well formed, and nothing of it is lost.
    let mut book = loaded.book;
    let other = book.drawings(corpus).nth(1).unwrap().clone();
    let new = edited(&other, &[ShapeEdit::Text("typed over".to_owned())]).unwrap();
    assert!(book.set_drawing(corpus, new));
    zcel_io::save_as(&book, first_sheet, &out, Some(&odd)).unwrap();
    let back = zcel_io::load(&out).unwrap();
    // The part of the other sheet, untouched, is as it was.
    assert_eq!(
        back.report.warnings(),
        [zcel_io::Warning::PartRepaired(changed[1].clone())]
    );
    let there = sheet(&back.book, "Corpus");
    assert_eq!(
        back.book.drawings(there).count(),
        book.drawings(corpus).count()
    );
    let first = back.book.drawings(there).next().unwrap();
    assert!(linear::write(equations(first)[0]).contains('\u{fffd}'));
}

/// A drawing part that is no XML at all cannot be read, and the report
/// names it instead of the sheet coming up empty without a word.
#[test]
fn a_drawing_part_that_cannot_be_read_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("broken.xlsx");
    let mut all = parts(&fixture());
    let part = all
        .iter_mut()
        .find(|(name, _)| name.starts_with("xl/drawings/drawing"))
        .unwrap();
    part.1.truncate(part.1.len() / 2);
    let name = part.0.clone();
    package(&all, &broken);
    let loaded = zcel_io::load(&broken).unwrap();
    assert!(
        (loaded.report.warnings()).contains(&zcel_io::Warning::PartUnreadable(name.clone())),
        "{:?}",
        loaded.report
    );
    assert!(loaded.report.summary().unwrap().contains(&name));
}

/// An equation typed in as its tree keeps all the tree says: what the
/// linear form cannot (where a sum's limits stand, which sides of a box
/// are drawn, a phantom's options, letters upright by hand) too, when
/// something else in the equation changes.
#[test]
fn an_equation_edited_as_its_tree_keeps_what_linear_form_cannot_say() {
    use zcel_core::math::edit;
    use zcel_core::math::{Run, Style};

    let book = load();
    let corpus = sheet(&book, "Corpus");
    let first = &named(&book, corpus, "E1").clone();
    let run = |text: &str| Element::Run(Run::new(text));
    let upright = Element::Run(Run {
        text: "d".to_owned(),
        style: Style::plain(),
    });
    let row = vec![
        Element::Nary {
            op: '∑',
            under_over: Some(false),
            sub: Some(vec![run("𝑖")]),
            sup: None,
            body: vec![run("𝑖")],
        },
        Element::Nary {
            op: '∫',
            under_over: Some(true),
            sub: Some(vec![run("0")]),
            sup: Some(vec![run("1")]),
            body: vec![run("𝑥"), upright.clone(), run("𝑥")],
        },
        Element::Border {
            body: vec![run("𝑎")],
            hidden: [true, false, false, true],
            strikes: [false, false, true, false],
        },
        Element::Phantom {
            body: vec![run("𝑏")],
            show: true,
            zero: [true, false, true],
        },
    ];
    let equation = Equation {
        display: true,
        row,
        ..Equation::default()
    };
    let typed = edit::zone(&equation);
    let new = edited(first, &[ShapeEdit::Text(typed.clone())]).unwrap();
    assert_eq!(equations(&new)[0].joined(), equation);
    // Its text while it is typed in is the tree again, and typed back as
    // it is the equation stays the element it was.
    assert_eq!(text(&new).typed(), typed);
    let same = edited(&new, &[ShapeEdit::Text(format!("{typed}\nmore"))]).unwrap();
    assert_eq!(written(source(&same)), written(source(&new)));
    // A letter typed in the sum: the rest is as it was.
    let inside = edit::zones(&typed)[0].clone();
    let (places, _) = edit::places(&typed[inside.clone()]);
    let in_body = inside.start + places.iter().rfind(|p| p.row == 2).unwrap().at;
    let mut changed = typed.clone();
    changed.insert(in_body, '2');
    let new = edited(&new, &[ShapeEdit::Text(changed)]).unwrap();
    let now = equations(&new)[0].joined();
    let Element::Nary {
        body, under_over, ..
    } = &now.row[0]
    else {
        panic!("{:?}", now.row);
    };
    assert_eq!((body, under_over), (&vec![run("𝑖2")], &Some(false)));
    assert_eq!(now.row[1..], equation.row[1..]);
    // Saved and read, it is the same; the fallback has its linear form.
    let mut book = book;
    assert!(book.set_drawing(corpus, new.clone()));
    let back = again(&book);
    let saved = named(&back, sheet(&back, "Corpus"), "E1");
    assert_eq!(equations(saved)[0].joined(), now);
    assert_eq!(fallback(source(saved)), linear::write(&now));
    // Letters typed and not yet built up are a run as typed.
    let unbuilt = format!("{}a/b{}", edit::ZONE_TREE, ZONE_END);
    let new = edited(first, &[ShapeEdit::Text(unbuilt)]).unwrap();
    assert_eq!(equations(&new)[0].joined().row, vec![run("a/b")]);
}

/// What the galleries of the Equation tab put in is written as OMML and
/// read back as the same equation, each entry of them; one goes through
/// a whole save.
#[test]
fn every_entry_of_the_equation_galleries_is_written_and_read_back() {
    use zcel_core::math::{edit, gallery};

    let book = load();
    let corpus = sheet(&book, "Corpus");
    let first = &named(&book, corpus, "E1").clone();
    let structures = gallery::structures().iter().flat_map(|g| &g.entries);
    let mut last = None;
    for entry in structures.chain(gallery::built_in()) {
        let equation = Equation {
            display: true,
            row: entry.row(),
            ..Equation::default()
        };
        let new = edited(first, &[ShapeEdit::Text(edit::zone(&equation))]).unwrap();
        assert_eq!(
            equations(&new)[0].joined(),
            equation.joined(),
            "{}",
            entry.name
        );
        last = Some((new, equation));
    }
    let (new, equation) = last.unwrap();
    let mut book = book;
    assert!(book.set_drawing(corpus, new));
    let back = again(&book);
    let saved = named(&back, sheet(&back, "Corpus"), "E1");
    assert_eq!(equations(saved)[0].joined(), equation.joined());
}
