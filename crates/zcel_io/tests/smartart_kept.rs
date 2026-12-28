//! What a save, a copy and a change leave of SmartArt (`smartart.xlsx`,
//! made by Excel): the parts of each diagram, whole and its own.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use zcel_core::diagram::{Entry, Outline};
use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::{Object, ObjectKind};
use zcel_core::{
    Anchor, Book, Carried, CarriedPart, CarriedRel, CarriedTarget, Diagram, Drawing, DrawingKind,
    Marker,
};
use zcel_io::diagrams::{
    Design, DiagramError, OwnColors, OwnLayout, OwnStyle, design_of, follows, is_right_to_left,
    new_diagram, resized, shown_in, size_at, with_design, with_outline,
};

fn load() -> (Book, Vec<u8>) {
    let file = "tests/fixtures/excel-oracle/smartart.xlsx";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let bytes = std::fs::read(path).unwrap();
    (read(&bytes, "xlsx"), bytes)
}

fn read(bytes: &[u8], extension: &str) -> Book {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("in.{extension}"));
    std::fs::write(&path, bytes).unwrap();
    zcel_io::load(&path).unwrap().book
}

/// The file after a save over `source`.
fn saved(book: &Book, source: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from.xlsx"), dir.path().join("to.xlsx"));
    std::fs::write(&from, source).unwrap();
    zcel_io::save_as(book, book.first_sheet(), &to, Some(&from)).unwrap();
    std::fs::read(to).unwrap()
}

fn parts(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = HashMap::new();
    for n in 0..zip.len() {
        let mut file = zip.by_index(n).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        out.insert(name, bytes);
    }
    out
}

fn named(book: &Book, name: &str) -> Drawing {
    let mut all = book.drawings(book.first_sheet());
    all.find(|d| d.name == name).unwrap().clone()
}

fn outline(drawing: &Drawing) -> &Outline {
    match &drawing.kind {
        DrawingKind::Diagram(diagram) => &diagram.outline,
        other => panic!("{other:?}"),
    }
}

fn kinds(book: &Book, sheet: zcel_core::SheetId) -> Vec<DrawingKind> {
    book.drawings(sheet).map(|d| d.kind.clone()).collect()
}

fn retyped(book: &Book, drawing: &Drawing, n: usize, text: &str) -> Drawing {
    let mut lines = outline(drawing).clone();
    lines[n].text = text.to_owned();
    let fonts = zcel_io::FontBook::system();
    with_outline(book, book.first_sheet(), drawing, &lines, fonts).unwrap()
}

/// That every part of a diagram in the file belongs to one diagram.
#[track_caller]
fn assert_apart(bytes: &[u8]) {
    let all = parts(bytes);
    let mut seen = HashSet::new();
    for (name, xml) in &all {
        if !name.starts_with("xl/drawings/_rels/") {
            continue;
        }
        let xml = String::from_utf8_lossy(xml);
        for target in xml.split("Target=\"").skip(1) {
            let target = target.split('"').next().unwrap();
            if let Some((_, part)) = target.rsplit_once("diagrams/") {
                assert!(seen.insert(part.to_owned()), "{part} is named twice");
                assert!(all.contains_key(&format!("xl/diagrams/{part}")), "{part}");
            }
        }
    }
    let there = all.keys().filter_map(|n| n.strip_prefix("xl/diagrams/"));
    let there: HashSet<String> = there
        .filter(|n| !n.contains('/'))
        .map(str::to_owned)
        .collect();
    assert_eq!(there, seen);
    // Each data names a drawing no other does.
    let mut drawn = HashSet::new();
    for (name, xml) in &all {
        if name.starts_with("xl/diagrams/data") {
            let xml = String::from_utf8_lossy(xml);
            let id = xml.split(" relId=\"").nth(1).unwrap();
            let id = id.split('"').next().unwrap().to_owned();
            let sheet = all.keys().filter(|n| n.starts_with("xl/drawings/_rels/"));
            // Which drawing part has it.
            let own: Vec<&String> = sheet
                .filter(|n| {
                    let end = format!("diagrams/{}\"", name.rsplit('/').next().unwrap());
                    String::from_utf8_lossy(&all[*n]).contains(&end)
                })
                .collect();
            assert!(drawn.insert((own[0].clone(), id.clone())), "{id} is shared");
        }
    }
}

#[test]
fn a_copied_sheet_saved_twice_keeps_its_diagrams() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let other = book.duplicate_sheet(sheet).unwrap();
    let once = saved(&book, &bytes);
    assert_apart(&once);
    let twice = saved(&book, &once);
    assert_apart(&twice);
    let again = read(&twice, "xlsx");
    let there = again.sheet_by_name(book.sheet_name(other)).unwrap();
    assert_eq!(kinds(&again, there), kinds(&book, other));
    assert_eq!(kinds(&again, again.first_sheet()), kinds(&book, sheet));
}

/// The diagrams deleted, others inserted, and the deletion undone, with a
/// save after each: the workbook, and the files of the last two saves.
fn put_back() -> (Book, [Vec<u8>; 2]) {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let loaded = book.drawing_snapshot();
    let all: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    for id in all {
        book.remove_drawing(sheet, id).unwrap();
    }
    let none = saved(&book, &bytes);
    // New ones take the numbers that are free.
    let anchor = Anchor::OneCell {
        from: Marker::default(),
        size: (4_572_000, 2_743_200),
    };
    let lines = vec![Entry {
        text: "Mine".into(),
        ..Entry::default()
    }];
    for n in 0..8 {
        let named = (format!("Own {n}"), anchor);
        let fonts = zcel_io::FontBook::system();
        let new = new_diagram(&book, sheet, OwnLayout::Blocks, &lines, named, fonts).unwrap();
        book.paste_drawing(sheet, new).unwrap();
    }
    let own = saved(&book, &none);
    let _ = book.restore_drawings(loaded);
    let back = saved(&book, &own);
    (book, [own, back])
}

#[test]
fn a_diagram_put_back_is_not_another_that_has_its_ids() {
    let (book, [own, back]) = put_back();
    assert_apart(&own);
    assert_apart(&back);
    let sheet = book.first_sheet();
    assert_eq!(kinds(&read(&back, "xlsx"), sheet), kinds(&book, sheet));
}

/// A copy beside its original, saved, and then one of the two retyped:
/// the copy, or the original. The file of the last save is with it.
fn copied_and_retyped(which: &str) -> (Book, Vec<u8>) {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let was = named(&book, "default");
    let mut copy = zcel_io::copied_drawing(&book, sheet, &was, Some(&bytes)).unwrap();
    copy.name = "Copy".into();
    book.paste_drawing(sheet, copy).unwrap();
    let once = saved(&book, &bytes);
    assert_apart(&once);
    let twice = saved(&book, &once);
    assert_apart(&twice);
    assert_eq!(kinds(&read(&twice, "xlsx"), sheet), kinds(&book, sheet));
    let new = retyped(&book, &named(&book, which), 0, "Retyped");
    assert!(book.set_drawing(sheet, new));
    let after = saved(&book, &twice);
    (book, after)
}

#[test]
fn a_copy_beside_a_diagram_shares_none_of_its_parts() {
    for (which, other) in [("Copy", "default"), ("default", "Copy")] {
        let (book, after) = copied_and_retyped(which);
        assert_apart(&after);
        let again = read(&after, "xlsx");
        let sheet = book.first_sheet();
        assert_eq!(kinds(&again, sheet), kinds(&book, sheet));
        assert_eq!(outline(&named(&again, which))[0].text, "Retyped");
        assert_eq!(outline(&named(&again, other))[0].text, "One");
    }
}

/// Cut and pasted: to another sheet, to another workbook, and put back by
/// an undo after the save, whichever of its parts are in the file by then.
#[test]
fn a_diagram_cut_and_pasted_is_whole_where_it_goes() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let was = named(&book, "cycle2");
    let copy = zcel_io::copied_drawing(&book, sheet, &was, Some(&bytes)).unwrap();
    let mut elsewhere = Book::new();
    let there = elsewhere.first_sheet();
    elsewhere.paste_drawing(there, copy.clone()).unwrap();
    let alone = read(&saved(&elsewhere, &bytes), "xlsx");
    assert_eq!(
        kinds(&alone, alone.first_sheet()),
        std::slice::from_ref(&was.kind)
    );

    let other = book.add_sheet(None, None).unwrap();
    let before = book.drawing_snapshot();
    book.remove_drawing(sheet, was.id).unwrap();
    book.paste_drawing(other, copy).unwrap();
    let after = saved(&book, &bytes);
    assert_apart(&after);
    let again = read(&after, "xlsx");
    let there = again.sheet_by_name(book.sheet_name(other)).unwrap();
    assert_eq!(kinds(&again, there), [was.kind]);
    assert_eq!(kinds(&again, again.first_sheet()), kinds(&book, sheet));

    let _ = book.restore_drawings(before);
    let back = saved(&book, &after);
    assert_apart(&back);
    let again = read(&back, "xlsx");
    assert_eq!(kinds(&again, again.first_sheet()), kinds(&book, sheet));
    assert_eq!(book.drawings(other).count(), 0);
}

#[test]
fn a_diagram_nobody_touched_keeps_its_bytes() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let new = retyped(&book, &named(&book, "default"), 0, "Other");
    assert!(book.set_drawing(sheet, new));
    let (before, after) = (parts(&bytes), parts(&saved(&book, &bytes)));
    let same =
        |name: &&String| name.contains("xl/diagrams/") && after.get(*name) == before.get(*name);
    let all = before.keys().filter(|n| n.contains("xl/diagrams/")).count();
    let kept = before.keys().filter(same).count();
    // All but the five of the one that was retyped.
    assert!(kept + 5 >= all, "{kept} of {all}");
}

#[test]
fn other_formats_keep_diagrams_or_name_them() {
    let (book, bytes) = load();
    let sheet = book.first_sheet();
    let dir = tempfile::tempdir().unwrap();
    for extension in ["xlsb", "ods", "xls"] {
        let to = dir.path().join(format!("to.{extension}"));
        let options = zcel_io::SaveOptions::default();
        let made = match zcel_io::prepare_from(&book, sheet, &to, &bytes, options) {
            Ok(made) => made,
            Err(e) => {
                println!("{extension}: {e}");
                continue;
            }
        };
        println!("{extension}: {:?}", made.left_out());
        made.write(&to).unwrap();
        let again = zcel_io::load(&to).unwrap().book;
        println!("{:?}", kinds(&again, again.first_sheet()).len());
        if extension == "xlsb" {
            assert_eq!(kinds(&again, again.first_sheet()), kinds(&book, sheet));
        } else {
            assert!(!made.left_out().is_empty(), "{extension}");
        }
    }
}

/// The data part of a diagram.
fn data(drawing: &Drawing) -> String {
    let DrawingKind::Diagram(diagram) = &drawing.kind else {
        panic!("{:?}", drawing.kind);
    };
    let rels = &diagram.parts.rels;
    let rel = rels.iter().find(|r| r.kind.ends_with("/diagramData"));
    let CarriedTarget::Part(at) = rel.unwrap().target else {
        panic!("{rel:?}");
    };
    String::from_utf8(diagram.parts.parts[at].bytes.to_vec()).unwrap()
}

/// The elements of a data part by the id of each, with what they say but
/// for what a layout counts anew.
fn elements(xml: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for tag in ["dgm:pt ", "dgm:cxn "] {
        for piece in xml.split(&format!("<{tag}")).skip(1) {
            let end = ["<dgm:pt ", "<dgm:cxn ", "</dgm:ptLst>", "</dgm:cxnLst>"];
            let end = end.iter().filter_map(|e| piece.find(e)).min();
            let piece = &piece[..end.unwrap_or(piece.len())];
            let id = piece.split("modelId=\"").nth(1).unwrap();
            let id = id.split('"').next().unwrap();
            out.insert(id.to_owned(), piece.to_owned());
        }
    }
    out
}

#[test]
fn a_retyped_line_changes_nothing_else_in_the_data() {
    let (book, _) = load();
    for was in book.drawings(book.first_sheet()) {
        let new = retyped(&book, was, 0, "Other");
        let (old_xml, new_xml) = (data(was), data(&new));
        let (old, now) = (elements(&old_xml), elements(&new_xml));
        let id = outline(was)[0].id.clone().unwrap();
        let mut differ: Vec<(&String, Option<&String>)> = Vec::new();
        for (key, piece) in &old {
            if *key != id && now.get(key) != Some(piece) {
                differ.push((piece, now.get(key)));
            }
        }
        assert!(
            differ.is_empty(),
            "{}: {} {differ:#?}",
            was.name,
            differ.len()
        );
        assert_eq!(old.len(), now.len(), "{}", was.name);
        // What stands before the points and after the connections.
        let ends = |xml: &str| {
            let (a, b) = (
                xml.find("<dgm:ptLst").unwrap(),
                xml.find("</dgm:cxnLst>").unwrap(),
            );
            (xml[..a].to_owned(), xml[b..].to_owned())
        };
        assert_eq!(
            ends(&old_xml.replace('\r', "")),
            ends(&new_xml),
            "{}",
            was.name
        );
    }
}

/// The drawing part of a diagram.
fn drawn(drawing: &Drawing) -> String {
    let DrawingKind::Diagram(diagram) = &drawing.kind else {
        panic!("{:?}", drawing.kind);
    };
    let rels = &diagram.parts.rels;
    let rel = rels.iter().find(|r| r.kind.ends_with("/diagramDrawing"));
    let CarriedTarget::Part(at) = rel.unwrap().target else {
        panic!("{rel:?}");
    };
    String::from_utf8(diagram.parts.parts[at].bytes.to_vec()).unwrap()
}

/// `drawing` with its data part as `change` has it, and what `rels` add to
/// what that part names.
fn with_data(
    drawing: &Drawing,
    change: impl Fn(String) -> String,
    images: &[(&str, Vec<u8>)],
) -> Drawing {
    let DrawingKind::Diagram(diagram) = &drawing.kind else {
        panic!("{:?}", drawing.kind);
    };
    let mut parts = Carried::clone(&diagram.parts);
    let rel = parts.rels.iter().find(|r| r.kind.ends_with("/diagramData"));
    let CarriedTarget::Part(at) = rel.unwrap().target else {
        panic!("{rel:?}");
    };
    parts.parts[at].bytes = change(data(drawing)).into_bytes().into();
    for (id, bytes) in images {
        let to = parts.parts.len();
        parts.parts.push(CarriedPart {
            name: format!("xl/media/{id}.png"),
            content_type: Some("image/png".into()),
            bytes: bytes.clone().into(),
            rels: Vec::new(),
        });
        parts.parts[at].rels.push(CarriedRel {
            id: (*id).to_owned(),
            kind: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
                .into(),
            target: CarriedTarget::Part(to),
        });
    }
    let mut out = drawing.clone();
    out.kind = DrawingKind::Diagram(Arc::new(Diagram {
        parts: Arc::new(parts),
        ..Diagram::clone(diagram)
    }));
    out
}

const ONE: &str = r#"<dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>One</a:t></a:r></a:p></dgm:t>"#;

/// What Excel writes for a box that was filled, whose text was put at the
/// top and set apart, with a word of it bold and linked (measured in
/// Excel): all of it is said of the point and none of the shape.
#[test]
fn the_look_of_a_box_is_drawn_when_another_is_retyped() {
    let (book, _) = load();
    let look = r#"<dgm:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:ln w="63500"/></dgm:spPr><dgm:t><a:bodyPr lIns="254000" anchor="t"/><a:lstStyle/><a:p><a:pPr algn="l"><a:lnSpc><a:spcPct val="200000"/></a:lnSpc><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:rPr lang="en-US"/><a:t>One </a:t></a:r><a:r><a:rPr lang="en-US" b="1"/><a:t>bold</a:t></a:r></a:p></dgm:t>"#;
    let change = |xml: String| {
        assert!(xml.contains(ONE));
        xml.replacen(ONE, look, 1)
    };
    let was = with_data(&named(&book, "default"), change, &[]);
    let mut lines = outline(&was).clone();
    lines[0].text = "One bold".into();
    lines[1].text = "Other".into();
    let fonts = zcel_io::FontBook::system();
    let new = with_outline(&book, book.first_sheet(), &was, &lines, fonts).unwrap();
    let drawn = drawn(&new);
    for part in [
        r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#,
        r#"<a:ln w="63500""#,
        r#"lIns="254000""#,
        r#"anchor="t""#,
        r#"<a:lnSpc><a:spcPct val="200000"/></a:lnSpc>"#,
        r#"<a:buAutoNum type="arabicPeriod"/>"#,
    ] {
        assert_eq!(drawn.matches(part).count(), 1, "{part} in {drawn}");
    }
    let first = drawn.split("</a:p>").next().unwrap();
    assert!(!first.contains("buNone"), "{first}");
    assert!(first.contains(r#" b="1""#), "{first}");
}

/// Words of a line that are not typed over keep their looks and links.
#[test]
fn the_words_of_a_line_that_stay_keep_their_looks() {
    let (book, _) = load();
    let text = r#"<dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" i="1"/><a:t>One </a:t></a:r><a:r><a:rPr lang="en-US" b="1"/><a:t>bold</a:t></a:r><a:r><a:rPr lang="en-US" u="sng"/><a:t> word &amp; more</a:t></a:r></a:p></dgm:t>"#;
    let change = |xml: String| xml.replacen(ONE, text, 1);
    let was = with_data(&named(&book, "default"), change, &[]);
    let of = |typed: &str| -> Vec<(String, String)> {
        let mut lines = outline(&was).clone();
        lines[0].text = typed.to_owned();
        let fonts = zcel_io::FontBook::system();
        let new = with_outline(&book, book.first_sheet(), &was, &lines, fonts).unwrap();
        let xml = data(&new);
        let point = &elements(&xml)[lines[0].id.as_ref().unwrap()];
        let runs = point.split("<a:r>").skip(1).map(|run| {
            let look = ["i=\"1\"", "b=\"1\"", "u=\"sng\""]
                .into_iter()
                .filter(|l| run.contains(*l));
            let text = run.split("<a:t>").nth(1).unwrap();
            let text = text.split("</a:t>").next().unwrap();
            (look.map(|l| &l[..1]).collect(), text.to_owned())
        });
        runs.collect()
    };
    let runs = |all: &[(&str, &str)]| -> Vec<(String, String)> {
        all.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    };
    assert_eq!(
        of("One bold word & much more"),
        runs(&[("i", "One "), ("b", "bold"), ("u", " word &amp; much more")])
    );
    assert_eq!(
        of("The one bold word & more"),
        runs(&[("i", "The one "), ("b", "bold"), ("u", " word &amp; more")])
    );
    assert_eq!(
        of("One word & more"),
        runs(&[("i", "One "), ("u", "word &amp; more")])
    );
    assert_eq!(of("Else"), runs(&[("i", "Else")]));
}

/// A picture nothing shows any more goes from the file with its point.
#[test]
fn the_picture_of_a_point_goes_with_it() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let png = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icon/hicolor/32.png"),
    );
    let png = png.unwrap();
    let filled = r#"<dgm:spPr><a:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rIdPic"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></dgm:spPr>"#;
    let change = |xml: String| xml.replacen(ONE, &ONE.replace("<dgm:spPr/>", filled), 1);
    let was = with_data(&named(&book, "default"), change, &[("rIdPic", png.clone())]);
    let new = retyped(&book, &was, 1, "Other");
    assert!(drawn(&new).contains("r:embed=\"rIdPic\""));
    assert!(book.set_drawing(sheet, new.clone()));
    let with = saved(&book, &bytes);
    let images = |bytes: &[u8]| parts(bytes).values().filter(|b| **b == png).count();
    assert_eq!(images(&with), 1);
    let mut lines = outline(&new).clone();
    lines.remove(0);
    let fonts = zcel_io::FontBook::system();
    let less = with_outline(&book, sheet, &new, &lines, fonts).unwrap();
    assert!(book.set_drawing(sheet, less));
    assert_eq!(images(&saved(&book, &with)), 0);
}

/// A workbook whose drawing has other prefixes than Excel's, with a
/// diagram retyped, its sheet copied and itself pasted on a third; and the
/// file of that.
fn renamed_and_copied() -> (Book, Vec<u8>) {
    let (_, bytes) = load();
    let mut all = parts(&bytes);
    let part = "xl/drawings/drawing1.xml";
    let xml = String::from_utf8(all[part].clone()).unwrap();
    let xml = xml.replace("xdr:", "q:").replace("xmlns:xdr=", "xmlns:q=");
    all.insert(part.into(), xml.into_bytes());
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in &all {
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(name, options).unwrap();
        std::io::Write::write_all(&mut out, bytes).unwrap();
    }
    let bytes = out.finish().unwrap().into_inner();
    let mut book = read(&bytes, "xlsx");
    let sheet = book.first_sheet();
    let new = retyped(&book, &named(&book, "default"), 0, "Other");
    let copy = zcel_io::copied_drawing(&book, sheet, &new, Some(&bytes)).unwrap();
    assert!(book.set_drawing(sheet, new));
    book.duplicate_sheet(sheet).unwrap();
    let third = book.add_sheet(None, None).unwrap();
    book.paste_drawing(third, copy).unwrap();
    let after = saved(&book, &bytes);
    (book, after)
}

/// A file may declare the names its diagrams use at the drawing's root
/// alone, and by other prefixes than Excel's.
#[test]
fn a_retyped_diagram_is_copied_whatever_its_names_are() {
    let (book, after) = renamed_and_copied();
    let again = read(&after, "xlsx");
    assert_eq!(book.sheet_ids().len(), 3);
    for sheet in book.sheet_ids() {
        let there = again.sheet_by_name(book.sheet_name(sheet)).unwrap();
        assert_eq!(kinds(&again, there), kinds(&book, sheet));
    }
    for (name, xml) in parts(&after) {
        if name.starts_with("xl/drawings/drawing") {
            let xml = String::from_utf8(xml).unwrap();
            assert!(xml.contains("xmlns:q=") || !xml.contains("<q:"), "{name}");
        }
    }
}

/// The three saves above, for Excel to say what it reads
/// (`tools/oracle/windows/read-smartart.ps1`).
#[test]
#[ignore = "writes files for Excel"]
fn write_saves_for_excel() {
    let out = std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR");
    let write = |name: &str, bytes: Vec<u8>| {
        std::fs::write(Path::new(&out).join(name), bytes).unwrap();
    };
    write("as-loaded.xlsx", load().1);
    let [own, back] = put_back().1;
    write("kept-own.xlsx", own);
    write("kept-back.xlsx", back);
    write("kept-copy-retyped.xlsx", copied_and_retyped("Copy").1);
    write(
        "kept-original-retyped.xlsx",
        copied_and_retyped("default").1,
    );
    write("kept-names.xlsx", renamed_and_copied().1);
}

/// The places of the shapes of a diagram's drawing part: left, top, width
/// and height.
fn places(drawing: &Drawing) -> Vec<[f64; 4]> {
    let xml = drawn(drawing);
    let shapes = xml.split("<dsp:spPr>").skip(1);
    let of = |sp: &str| {
        let n = |key: &str| {
            let rest = sp.split(&format!(" {key}=\"")).nth(1).unwrap();
            rest.split('"').next().unwrap().parse::<f64>().unwrap()
        };
        [n("x"), n("y"), n("cx"), n("cy")]
    };
    shapes.map(of).collect()
}

/// `anchor` over twice the columns.
fn wider(anchor: Anchor) -> Anchor {
    match anchor {
        Anchor::TwoCell {
            from,
            to,
            follows,
            size,
        } => Anchor::TwoCell {
            from,
            to: Marker {
                col: to.col + (to.col - from.col),
                ..to
            },
            follows,
            size,
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_diagram_made_wider_is_laid_out_wider() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
    let mut sized = 0;
    for was in all {
        let mut now = was.clone();
        now.anchor = wider(was.anchor);
        let new = resized(
            &book,
            sheet,
            &now,
            size_at(&book, sheet, &was.anchor).unwrap(),
            fonts,
        );
        assert!(new.is_some() || !follows(&book, sheet, &was, fonts));
        let Some(new) = new else { continue };
        let reach = |d: &Drawing| places(d).iter().map(|p| p[0] + p[2]).fold(0., f64::max);
        assert!(reach(&new) > reach(&was) * 1.1, "{}", was.name);
        assert_eq!(outline(&new), outline(&was));
        book.set_drawing(sheet, new);
        sized += 1;
    }
    assert!(sized >= 4, "{sized}");
    let back = read(&saved(&book, &bytes), "xlsx");
    assert_eq!(kinds(&back, back.first_sheet()), kinds(&book, sheet));
}

#[test]
fn a_design_changes_the_look_and_not_the_words() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
    let mut changed = 0;
    for was in all {
        let give = |on: &Drawing, design| with_design(&book, sheet, on, design, fonts);
        let new = match give(&was, Design::Colors(OwnColors::Outline(3))) {
            Ok(new) => new,
            Err(e) => {
                assert_eq!(e, DiagramError::Layout);
                assert!(!follows(&book, sheet, &was, fonts), "{}", was.name);
                continue;
            }
        };
        assert!(drawn(&new).contains("accent3"), "{}", was.name);
        assert!(data(&new).contains("urn:zcel.org/diagram/colors/accent3outline"));
        let new = give(&new, Design::Style(OwnStyle::Strong)).unwrap();
        assert!(drawn(&new).contains("fillRef idx=\"3\""), "{}", was.name);
        assert!(data(&new).contains("qsTypeId=\"urn:zcel.org/diagram/style/strong\""));
        assert_eq!(outline(&new), outline(&was));
        for (old, now) in places(&was).iter().zip(places(&new)) {
            let near = old.iter().zip(now).all(|(a, b)| (a - b).abs() < 500_000.);
            assert!(near, "{}: {old:?} {now:?}", was.name);
        }
        book.set_drawing(sheet, new);
        changed += 1;
    }
    assert!(changed >= 4, "{changed}");
    let back = read(&saved(&book, &bytes), "xlsx");
    assert_eq!(kinds(&back, back.first_sheet()), kinds(&book, sheet));
}

/// Every layout of zcel's own goes the other way and back, and says so in
/// the data as the standard has it.
#[test]
fn a_diagram_goes_from_right_to_left_and_back() {
    let book = Book::new();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let like = load().0;
    // Wide enough for two beside each other.
    let anchor = like.drawings(like.first_sheet()).next().unwrap().anchor;
    let anchor = wider(anchor);
    let line = |level, text: &str| Entry {
        level,
        text: text.to_owned(),
        ..Default::default()
    };
    let lines = vec![
        line(0, "One"),
        line(1, "Under it"),
        line(1, "Beside that"),
        line(0, "Two"),
        line(0, "Three"),
    ];
    for layout in OwnLayout::ALL {
        let named = ("Diagram 1".to_owned(), anchor);
        let was = new_diagram(&book, sheet, layout, &lines, named, fonts).unwrap();
        let turn = |on: &Drawing, back| {
            with_design(&book, sheet, on, Design::RightToLeft(back), fonts).unwrap()
        };
        let there = turn(&was, true);
        let (DrawingKind::Diagram(a), DrawingKind::Diagram(b)) = (&was.kind, &there.kind) else {
            panic!("no diagrams");
        };
        assert!(!is_right_to_left(a) && is_right_to_left(b), "{layout:?}");
        assert!(
            data(&there).contains("<dgm:dir val=\"rev\"/>"),
            "{layout:?}"
        );
        assert_ne!(drawn(&was), drawn(&there), "{layout:?}");
        assert_eq!(drawn(&was), drawn(&turn(&there, false)), "{layout:?}");
    }
}

/// From any layout, followed or not, to each of zcel's: Excel's rules for
/// what stays and what goes, measured by changing the layout of fourteen
/// diagrams there.
#[test]
fn another_layout_keeps_the_lines_and_the_looks() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
    let named = |xml: &str, key: &str| {
        let rest = xml.split(&format!(" {key}=\"")).nth(1).unwrap();
        rest.split('"').next().unwrap().to_owned()
    };
    for (n, was) in all.iter().enumerate() {
        for layout in OwnLayout::ALL {
            let new = with_design(&book, sheet, was, Design::Layout(layout), fonts).unwrap();
            let on = format!("{} as {layout:?}", was.name);
            assert_eq!(outline(&new), outline(was), "{on}");
            assert_eq!(new.anchor, was.anchor);
            let DrawingKind::Diagram(diagram) = &new.kind else {
                panic!("{on}");
            };
            assert_eq!(design_of(diagram).layout, Some(layout), "{on}");
            let (old, now) = (data(was), data(&new));
            for key in ["csTypeId", "csCatId", "qsTypeId", "qsCatId"] {
                assert_eq!(named(&now, key), named(&old, key), "{on}");
            }
            // The nodes and the ways between them are untouched, the shapes
            // all new.
            let (old, now) = (elements(&old), elements(&now));
            for (id, piece) in &old {
                let of_layout = ["type=\"pres", "type=\"doc\""];
                let is_shape = of_layout.iter().any(|t| piece.contains(t));
                match is_shape {
                    false => assert_eq!(now.get(id), Some(piece), "{on}"),
                    true if piece.contains("type=\"doc\"") => {}
                    true => assert!(!now.contains_key(id), "{on}: {piece}"),
                }
            }
            let drawn = drawn(&new);
            for line in outline(was) {
                assert!(
                    drawn.contains(&format!("<a:t>{}</a:t>", line.text)) || line.text.is_empty(),
                    "{on}: {}",
                    line.text
                );
            }
            if layout == OwnLayout::ALL[n % OwnLayout::ALL.len()] {
                assert!(book.set_drawing(sheet, new));
            }
        }
    }
    let after = saved(&book, &bytes);
    assert_apart(&after);
    let back = read(&after, "xlsx");
    assert_eq!(kinds(&back, back.first_sheet()), kinds(&book, sheet));
}

/// What was done to a line or its box stays, and what was done to a shape
/// of the old layout goes with that, as does the way from right to left.
#[test]
fn another_layout_keeps_the_fill_of_a_box_and_not_its_place() {
    let (book, _) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let look = ONE.replace(
        "<dgm:spPr/>",
        r#"<dgm:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></dgm:spPr>"#,
    );
    let look = look.replace("lang=\"en-US\"", "lang=\"en-US\" b=\"1\"");
    let change = |xml: String| {
        let xml = xml.replacen(ONE, &look, 1);
        xml.replacen(
            "presStyleLbl=\"node1\"",
            "presStyleLbl=\"node1\" custScaleX=\"50000\"",
            1,
        )
    };
    let was = with_data(&named(&book, "default"), change, &[]);
    assert!(data(&was).contains("custScaleX"));
    let was = with_design(&book, sheet, &was, Design::RightToLeft(true), fonts).unwrap();
    for layout in OwnLayout::ALL {
        let new = with_design(&book, sheet, &was, Design::Layout(layout), fonts).unwrap();
        assert!(!data(&new).contains("custScaleX"), "{layout:?}");
        let DrawingKind::Diagram(diagram) = &new.kind else {
            panic!("{layout:?}");
        };
        assert!(!is_right_to_left(diagram), "{layout:?}");
        let drawn = drawn(&new);
        assert_eq!(drawn.matches("FF0000").count(), 1, "{layout:?}");
        assert!(drawn.contains(" b=\"1\""), "{layout:?}");
        // And back, or on to another, from what zcel made.
        let on = with_design(&book, sheet, &new, Design::Layout(OwnLayout::Bars), fonts).unwrap();
        assert_eq!(outline(&on), outline(&was));
    }
}

/// Reset takes off what was done by hand and what design it was given, and
/// leaves the lines, their language, where they lead and the layout.
#[test]
fn reset_leaves_the_words_and_the_layout() {
    let (book, _) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let look = ONE
        .replace(
            "<dgm:spPr/>",
            r#"<dgm:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></dgm:spPr>"#,
        )
        .replace("<a:bodyPr/>", r#"<a:bodyPr anchor="t" lIns="254000"/>"#)
        .replace("<a:p>", r#"<a:p><a:pPr algn="r"/>"#)
        .replace("lang=\"en-US\"", "lang=\"de-DE\" b=\"1\" sz=\"900\"");
    let change = |xml: String| {
        let xml = xml.replacen(ONE, &look, 1);
        xml.replacen(
            "presStyleLbl=\"node1\"",
            "presStyleLbl=\"node1\" custScaleX=\"50000\"",
            1,
        )
    };
    let give = |on: &Drawing, design| with_design(&book, sheet, on, design, fonts).unwrap();
    let first = named(&book, "default");
    let was = give(&with_data(&first, change, &[]), Design::RightToLeft(true));
    let was = give(&was, Design::Colors(OwnColors::Colorful));
    let was = give(&was, Design::Style(OwnStyle::Strong));
    let new = give(&was, Design::Reset);
    let xml = data(&new);
    for gone in [
        "custScaleX",
        "FF0000",
        "254000",
        "algn",
        "b=\"1\"",
        "sz=\"900\"",
        "rev",
    ] {
        assert!(data(&was).contains(gone), "{gone}");
        assert!(!xml.contains(gone), "{gone}");
    }
    assert!(xml.contains("lang=\"de-DE\""));
    assert_eq!(outline(&new), outline(&first));
    let DrawingKind::Diagram(diagram) = &new.kind else {
        panic!("no diagram");
    };
    let now = design_of(diagram);
    assert_eq!(now.colors, Some(OwnColors::Accent(1)));
    assert_eq!(now.style, Some(OwnStyle::Plain));
    assert_eq!(places(&new), places(&give(&first, Design::Reset)));
    // Excel's own usual design is no other than that, and stays Excel's.
    let kept = data(&give(&first, Design::Reset));
    assert!(kept.contains("colors/accent1_2") && kept.contains("quickstyle/simple1"));
    // And once is enough.
    assert_eq!(new.kind, give(&new, Design::Reset).kind);
}

/// A shape says which lines it shows, the one it is for first.
#[test]
fn a_shape_shows_its_line_and_those_under_it() {
    let (book, _) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let shows = |drawing: &Drawing| {
        let DrawingKind::Diagram(diagram) = &drawing.kind else {
            panic!("no diagram");
        };
        let shown = shown_in(diagram);
        let text = |id: &String| {
            let line = diagram.outline.iter().find(|e| e.id.as_ref() == Some(id));
            line.unwrap().text.clone()
        };
        let lines = shown.lines.iter().map(|l| l.iter().map(text).collect());
        let lines: Vec<Vec<String>> = lines.filter(|l: &Vec<_>| !l.is_empty()).collect();
        (lines, shown.is_hierarchy)
    };
    for was in book.drawings(sheet) {
        let (lines, is_hierarchy) = shows(was);
        assert_eq!(
            is_hierarchy,
            was.name.starts_with("hierarchy"),
            "{}",
            was.name
        );
        // Every line is in some shape.
        let mut said: Vec<String> = lines.into_iter().flatten().collect();
        let mut all: Vec<String> = outline(was).iter().map(|e| e.text.clone()).collect();
        said.sort();
        said.dedup();
        all.sort();
        all.dedup();
        assert_eq!(said, all, "{}", was.name);
    }
    let line = |level, text: &str| Entry {
        level,
        text: text.to_owned(),
        ..Default::default()
    };
    let lines = vec![line(0, "One"), line(1, "Under"), line(0, "Two")];
    let was = named(&book, "default");
    let named = ("Diagram 1".to_owned(), was.anchor);
    let new = new_diagram(&book, sheet, OwnLayout::Blocks, &lines, named, fonts).unwrap();
    let want = [
        vec!["One".to_owned(), "Under".to_owned()],
        vec!["Two".to_owned()],
    ];
    assert_eq!(shows(&new), (want.to_vec(), false));
}

/// The fixture's diagrams in each of zcel's layouts, for Excel to say what
/// it reads.
#[test]
#[ignore = "writes files for Excel"]
fn write_layouts_for_excel() {
    let out = std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR");
    let fonts = zcel_io::FontBook::system();
    for layout in OwnLayout::ALL {
        let (mut book, bytes) = load();
        let sheet = book.first_sheet();
        let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
        for was in all {
            let new = with_design(&book, sheet, &was, Design::Layout(layout), fonts).unwrap();
            let first: Vec<_> = places(&new)
                .iter()
                .take(3)
                .map(|p| p.map(|v| v / 12_700.))
                .collect();
            println!("{layout:?} {} {first:.1?}", was.name);
            assert!(book.set_drawing(sheet, new));
        }
        let to = Path::new(&out).join(format!("layout-{layout:?}.xlsx"));
        std::fs::write(to, saved(&book, &bytes)).unwrap();
    }
}

/// The fixture's diagrams with a design each, and made wider, for Excel to
/// say what it reads.
#[test]
#[ignore = "writes files for Excel"]
fn write_designs_for_excel() {
    let out = std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR");
    let fonts = zcel_io::FontBook::system();
    let designs = [
        ("colors", Design::Colors(OwnColors::Colorful)),
        ("style", Design::Style(OwnStyle::Strong)),
        ("back", Design::RightToLeft(true)),
        ("reset", Design::Reset),
    ];
    for (name, design) in designs
        .into_iter()
        .map(|(n, d)| (n, Some(d)))
        .chain([("wider", None)])
    {
        let (mut book, bytes) = load();
        let sheet = book.first_sheet();
        let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
        for was in all {
            let new = match design {
                Some(design) => with_design(&book, sheet, &was, design, fonts).ok(),
                None => {
                    let mut now = was.clone();
                    now.anchor = wider(was.anchor);
                    resized(
                        &book,
                        sheet,
                        &now,
                        size_at(&book, sheet, &was.anchor).unwrap(),
                        fonts,
                    )
                }
            };
            match new {
                Some(new) => assert!(book.set_drawing(sheet, new)),
                None => println!("{name}: {} is not followed", was.name),
            }
        }
        let to = Path::new(&out).join(format!("design-{name}.xlsx"));
        std::fs::write(to, saved(&book, &bytes)).unwrap();
    }
    // zcel's own layouts, the other way, and where it has their shapes.
    let (mut book, _) = load();
    let sheet = book.first_sheet();
    let anchor = wider(book.drawings(sheet).next().unwrap().anchor);
    let ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    for id in ids {
        book.remove_drawing(sheet, id);
    }
    let lines = ["One", "Two", "Three"].map(|text| Entry {
        text: text.to_owned(),
        ..Default::default()
    });
    for layout in OwnLayout::ALL {
        let named = (layout.name().to_owned(), anchor);
        let new = new_diagram(&book, sheet, layout, &lines.to_vec(), named, fonts).unwrap();
        let back = with_design(&book, sheet, &new, Design::RightToLeft(true), fonts).unwrap();
        let first: Vec<_> = places(&back)
            .iter()
            .take(3)
            .map(|p| p.map(|v| v / 12_700.))
            .collect();
        println!("own {} {first:.1?}", layout.name());
        book.paste_drawing(sheet, back);
    }
    let to = Path::new(&out).join("design-own.xlsx");
    zcel_io::save(&book, sheet, &to).unwrap();
}

/// `drawing` with each part whose kind ends in `kind` as `change` has it.
fn with_part(drawing: &Drawing, kind: &str, change: impl Fn(String) -> String) -> Drawing {
    let DrawingKind::Diagram(diagram) = &drawing.kind else {
        panic!("{:?}", drawing.kind);
    };
    let mut parts = Carried::clone(&diagram.parts);
    for rel in parts.rels.iter().filter(|r| r.kind.ends_with(kind)) {
        if let CarriedTarget::Part(at) = rel.target {
            let xml = String::from_utf8(parts.parts[at].bytes.to_vec()).unwrap();
            parts.parts[at].bytes = change(xml).into_bytes().into();
        }
    }
    let mut out = drawing.clone();
    out.kind = DrawingKind::Diagram(Arc::new(Diagram {
        parts: Arc::new(parts),
        ..Diagram::clone(diagram)
    }));
    out
}

/// Excel's Reset Graphic takes a picture out of a shape that was filled
/// with it by hand, and leaves it in one that is there for a picture.
#[test]
fn reset_keeps_pictures_where_they_belong() {
    let (book, _) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let picture = r#"<dgm:spPr><a:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rIdPic"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></dgm:spPr>"#;
    let png = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icon/hicolor/32.png");
    let images = [("rIdPic", std::fs::read(png).unwrap())];
    let first = named(&book, "default");
    // On the shape of the first line, and on the line itself.
    let on_shape = |xml: String| {
        let at = xml.find("presName=\"node\"").unwrap();
        xml[..at].to_owned() + &xml[at..].replacen("<dgm:spPr/>", picture, 1)
    };
    let on_line = |xml: String| xml.replacen(ONE, &ONE.replace("<dgm:spPr/>", picture), 1);
    let place = |xml: String| {
        let at = xml.find("<dgm:layoutNode name=\"node\"").unwrap();
        let shape = "<dgm:shape type=\"rect\"";
        xml[..at].to_owned() + &xml[at..].replacen(shape, &format!("{shape} blipPhldr=\"1\""), 1)
    };
    let kept = |was: &Drawing| {
        assert!(data(was).contains("rIdPic"));
        let new = with_design(&book, sheet, was, Design::Reset, fonts).unwrap();
        data(&new).contains("rIdPic")
    };
    assert!(!kept(&with_data(&first, on_shape, &images)));
    assert!(!kept(&with_data(&first, on_line, &images)));
    let holder = with_part(&first, "/diagramLayout", place);
    assert!(kept(&with_data(&holder, on_shape, &images)));
}

/// A file that says one shape over and over does not have its lines told
/// that often.
#[test]
fn a_shape_said_often_shows_its_lines_once() {
    let (mut book, bytes) = load();
    let was = named(&book, "default");
    let often = with_part(&was, "/diagramDrawing", |xml| {
        let (from, to) = (
            xml.find("<dsp:sp ").unwrap(),
            xml.find("</dsp:sp>").unwrap() + 9,
        );
        xml[..to].to_owned() + &xml[from..to].repeat(500) + &xml[to..]
    });
    assert!(book.set_drawing(book.first_sheet(), often));
    let often = named(&read(&saved(&book, &bytes), "xlsx"), "default");
    assert_eq!(drawn(&often).matches("<dsp:sp ").count(), 505);
    let told = |drawing: &Drawing| {
        let DrawingKind::Diagram(diagram) = &drawing.kind else {
            panic!("no diagram");
        };
        shown_in(diagram).lines.iter().map(Vec::len).sum::<usize>()
    };
    assert_eq!(told(&often), told(&was));
}

/// A diagram in the size it is drawn in already is left as it is.
#[test]
fn a_diagram_of_its_own_size_is_not_drawn_anew() {
    let (book, _) = load();
    let sheet = book.first_sheet();
    let fonts = zcel_io::FontBook::system();
    let first = named(&book, "default");
    let old = size_at(&book, sheet, &first.anchor).unwrap();
    let mut now = first.clone();
    now.anchor = wider(first.anchor);
    let new = size_at(&book, sheet, &now.anchor).unwrap();
    let wide = resized(&book, sheet, &now, old, fonts).unwrap();
    assert_eq!(resized(&book, sheet, &wide, new, fonts), None);
}

/// The colours of the letters of a diagram's shapes that say none of their
/// own, as they are shown.
fn letters(drawing: &Drawing) -> Vec<Option<ShapeColor>> {
    let DrawingKind::Diagram(diagram) = &drawing.kind else {
        panic!("no diagram");
    };
    fn of(object: &Object) -> Vec<Option<ShapeColor>> {
        match &object.kind {
            ObjectKind::Shape(shape) if shape.text.is_some() => {
                vec![shape.style.as_ref().and_then(|s| s.text.clone())]
            }
            ObjectKind::Group { members, .. } => members.iter().flat_map(of).collect(),
            _ => Vec::new(),
        }
    }
    of(&diagram.object)
}

/// A pyramid's text is in shapes of its own that are not seen. Excel draws
/// it in their black, where the drawing in the file has the white of the
/// triangle's own letters, which does not show beside a narrow top.
#[test]
fn the_text_of_a_pyramid_is_in_its_own_colour() {
    let (book, bytes) = load();
    let sheet = book.first_sheet();
    let (white, black) = (ShapeColor::theme(0), ShapeColor::theme(1));
    let was = named(&book, "pyramid1");
    assert_eq!(letters(&was), vec![Some(black.clone()); 3]);
    assert_eq!(letters(&named(&book, "default")), vec![Some(white); 5]);
    // What is made anew too, and the file still says what Excel writes.
    let new = retyped(&book, &was, 0, "Fewer");
    assert_eq!(letters(&new), vec![Some(black.clone()); 3]);
    let fonts = |xml: &str| {
        xml.matches("<a:fontRef idx=\"minor\"><a:schemeClr val=\"lt1\"/>")
            .count()
    };
    assert_eq!((fonts(&drawn(&was)), fonts(&drawn(&new))), (3, 3));
    let mut saved_book = book;
    assert!(saved_book.set_drawing(sheet, new));
    let back = named(&read(&saved(&saved_book, &bytes), "xlsx"), "pyramid1");
    assert_eq!(letters(&back), vec![Some(black); 3]);
}
