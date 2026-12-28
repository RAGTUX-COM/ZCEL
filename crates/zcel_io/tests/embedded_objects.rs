//! Objects of other programs, a document and two ActiveX controls, beside
//! a form control, in `objects.xlsx`, which Excel saved
//! (`tools/oracle/windows/make-objects.ps1`): moved, sized, deleted, put
//! back and copied with their sheet, and written each time as Excel
//! writes them after the same.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Anchor, Book, Drawing, DrawingKind, Follows, Marker, SheetId};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const VML: &str = "xl/drawings/vmlDrawing1.vml";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/metafiles/objects.xlsx")
}

fn open(path: &Path) -> (Book, SheetId) {
    let loaded = zcel_io::load(path).unwrap();
    assert_eq!(loaded.report.summary(), None);
    let sheet = loaded.book.first_sheet();
    (loaded.book, sheet)
}

fn named(book: &Book, sheet: SheetId, name: &str) -> Drawing {
    let mut all = book.drawings(sheet);
    all.find(|d| d.name == name).expect(name).clone()
}

/// Saved over a copy of `from`.
fn saved(book: &Book, from: &Path, name: &str) -> PathBuf {
    let dir = std::env::var_os("ZCEL_ORACLE_DIR").map_or_else(
        || Path::new(env!("CARGO_TARGET_TMPDIR")).to_owned(),
        PathBuf::from,
    );
    let out = dir.join(name);
    std::fs::copy(from, &out).unwrap();
    zcel_io::save(book, book.first_sheet(), &out).unwrap();
    out
}

fn parts(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn text(parts: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(parts[name].clone()).unwrap()
}

/// What a sheet says of its objects and controls.
fn lists(parts: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    let xml = text(parts, name);
    let from = xml.find("<legacyDrawing").unwrap_or(xml.len());
    xml[from..].to_owned()
}

/// Every relationship is to a part, and every part of an object is some
/// relationship's and has a type.
#[track_caller]
fn is_whole(parts: &BTreeMap<String, Vec<u8>>) {
    let mut named = BTreeSet::new();
    for (name, bytes) in parts
        .iter()
        .filter(|(n, _)| n.starts_with("xl/worksheets/sheet"))
    {
        let xml = String::from_utf8(bytes.clone()).unwrap();
        let (dir, file) = name.rsplit_once('/').unwrap();
        let rels = parts.get(&format!("{dir}/_rels/{file}.rels"));
        let rels = String::from_utf8(rels.cloned().unwrap_or_default()).unwrap();
        // Excel refuses them in the other order.
        if let (Some(objects), Some(controls)) = (xml.find("<oleObjects"), xml.find("<controls")) {
            assert!(objects < controls, "{name}");
        }
        for id in xml.split("r:id=\"").skip(1) {
            let id = id.split('"').next().unwrap();
            assert!(rels.contains(&format!("Id=\"{id}\"")), "{name} names {id}");
        }
    }
    for (name, bytes) in parts.iter().filter(|(n, _)| n.ends_with(".rels")) {
        let dir = name.split("_rels/").next().unwrap();
        let xml = String::from_utf8(bytes.clone()).unwrap();
        for target in xml.split(" Target=\"").skip(1) {
            // A link's file is no part of the package.
            if target.split('>').next().unwrap().contains("\"External\"") {
                continue;
            }
            let target = target.split('"').next().unwrap();
            let part = match (target.strip_prefix('/'), target.strip_prefix("../")) {
                (Some(whole), _) => whole.to_owned(),
                (_, Some(up)) => {
                    let above = dir.trim_end_matches('/').rsplit_once('/').unwrap().0;
                    format!("{above}/{up}")
                }
                _ => format!("{dir}{target}"),
            };
            assert!(parts.contains_key(&part), "{name} names {part}");
            named.insert(part);
        }
    }
    let types = text(parts, "[Content_Types].xml");
    for listed in types.split("PartName=\"/").skip(1) {
        let part = listed.split('"').next().unwrap();
        assert!(parts.contains_key(part), "a type for {part}");
    }
    for name in parts.keys().filter(|n| is_of_object(n)) {
        assert!(named.contains(name), "nothing names {name}");
        let typed = !name.ends_with(".bin") || types.contains(&format!("\"/{name}\""));
        assert!(typed, "no type for {name}");
    }
}

fn is_of_object(name: &str) -> bool {
    let folders = ["embeddings/", "activeX/", "ctrlProps/", "media/"];
    !name.ends_with(".rels") && folders.iter().any(|f| name[3..].starts_with(f))
}

fn objects(parts: &BTreeMap<String, Vec<u8>>) -> Vec<&str> {
    let names = parts.keys().filter(|n| is_of_object(n));
    names.map(|n| &n["xl/".len()..]).collect()
}

const ALL: [&str; 7] = [
    "activeX/activeX1.bin",
    "activeX/activeX1.xml",
    "activeX/activeX2.bin",
    "activeX/activeX2.xml",
    "ctrlProps/ctrlProp1.xml",
    "embeddings/oleObject1.bin",
    "media/image1.emf",
];

/// The anchor of `name` in the sheet's lists, as written.
fn anchor_of(lists: &str, shape: u32) -> (String, String) {
    let at = lists.find(&format!("shapeId=\"{shape}\"")).unwrap();
    let look = at + lists[at..].find("Pr ").unwrap();
    let look = &lists[lists[..look].rfind('<').unwrap()..];
    let (tag, rest) = look.split_once('>').unwrap();
    (
        tag.to_owned(),
        rest.split_once("</anchor>").unwrap().0.to_owned(),
    )
}

/// The shape `number` in the legacy drawing.
fn shape_of(vml: &str, number: u32) -> String {
    let shapes = vml.split("<v:shape ").skip(1);
    let id = format!("\"_x0000_s{number}\"");
    shapes.filter(|s| s.contains(&id)).collect()
}

/// `name` moved down ten rows and right two columns.
fn move_it(book: &mut Book, sheet: SheetId, name: &str) -> Anchor {
    let object = named(book, sheet, name);
    let Anchor::TwoCell {
        mut from,
        mut to,
        follows,
        size,
    } = object.anchor
    else {
        panic!("{:?}", object.anchor);
    };
    for corner in [&mut from, &mut to] {
        corner.row += 10;
        corner.col += 2;
    }
    let anchor = Anchor::TwoCell {
        from,
        to,
        follows,
        size,
    };
    book.set_drawing_anchor(sheet, object.id, anchor);
    anchor
}

#[test]
fn objects_left_alone_stay_as_they_are() {
    let (mut book, sheet) = open(&fixture());
    let kinds: Vec<bool> = book
        .drawings(sheet)
        .map(|d| matches!(d.kind, DrawingKind::Embedded(_)))
        .collect();
    assert_eq!(kinds, [true, true, true, false]);
    book.set_input(sheet, "A2".parse().unwrap(), "1").unwrap();
    let (was, now) = (
        parts(&fixture()),
        parts(&saved(&book, &fixture(), "objects-same.xlsx")),
    );
    assert_eq!(lists(&now, SHEET), lists(&was, SHEET));
    for name in was
        .keys()
        .filter(|n| is_of_object(n) || n.contains("drawing"))
    {
        assert_eq!(now[name], was[name], "{name}");
    }
    is_whole(&now);
}

/// Excel goes by the sheet's element: moved in the drawing part alone, an
/// object is back where it was.
#[test]
fn an_object_moved_is_moved_wherever_the_file_has_it() {
    let (mut book, sheet) = open(&fixture());
    let anchors = ["Object 1", "CheckBox1"].map(|name| move_it(&mut book, sheet, name));
    let path = saved(&book, &fixture(), "objects-moved.xlsx");
    let (was, now) = (parts(&fixture()), parts(&path));
    is_whole(&now);
    assert_eq!(objects(&now), ALL);
    let (before, after) = (lists(&was, SHEET), lists(&now, SHEET));
    let (tag, anchor) = anchor_of(&after, 1025);
    // As Excel has it after the same: no longer as large as its program
    // made it.
    assert_eq!(tag, r#"<objectPr defaultSize="0" autoPict="0" r:id="rId5""#);
    assert_eq!(
        anchor,
        "<anchor moveWithCells=\"1\"><from><xdr:col>3</xdr:col><xdr:colOff>108857</xdr:colOff>\
         <xdr:row>13</xdr:row><xdr:rowOff>16329</xdr:rowOff></from><to><xdr:col>4</xdr:col>\
         <xdr:colOff>5443</xdr:colOff><xdr:row>15</xdr:row><xdr:rowOff>174171</xdr:rowOff></to>"
    );
    let (tag, _) = anchor_of(&after, 1030);
    assert_eq!(
        tag,
        r#"<controlPr defaultSize="0" autoLine="0" autoPict="0" r:id="rId5""#
    );
    // Those left alone are.
    for shape in [1031, 1032] {
        assert_eq!(anchor_of(&after, shape), anchor_of(&before, shape));
    }
    let (before, after) = (text(&was, VML), text(&now, VML));
    for shape in [1031, 1032] {
        assert_eq!(shape_of(&after, shape), shape_of(&before, shape));
    }
    let shape = shape_of(&after, 1025);
    assert!(shape.contains("<x:SizeWithCells/><x:Anchor>3, 11, 13, 2, 4, 1, 15, 18</x:Anchor>"));
    assert!(!shape.contains("AutoPict") && shape.contains("<x:CF>Pict</x:CF>"));
    assert!(!shape.contains("margin-left:60pt"), "{shape}");
    let shape = shape_of(&after, 1030);
    assert!(shape.contains("<x:MapOCX/>") && !shape.contains("AutoPict"));

    let (again, sheet) = open(&path);
    for (name, anchor) in ["Object 1", "CheckBox1"].iter().zip(anchors) {
        assert_eq!(named(&again, sheet, name).anchor, anchor);
    }
    // Moved back after that save, it is where it was.
    let (whole, _) = open(&fixture());
    let back = saved(&whole, &path, "objects-moved-back.xlsx");
    let (again, sheet) = open(&back);
    let first = named(&whole, sheet, "Object 1").anchor;
    assert_eq!(named(&again, sheet, "Object 1").anchor, first);
    let (_, anchor) = anchor_of(&lists(&parts(&back), SHEET), 1025);
    assert!(anchor.contains("<xdr:row>3</xdr:row>"));
}

#[test]
fn an_object_sized_or_told_to_stay_is_written_so() {
    let (mut book, sheet) = open(&fixture());
    let sized = named(&book, sheet, "Object 1");
    let Anchor::TwoCell { from, follows, .. } = sized.anchor else {
        panic!("{:?}", sized.anchor);
    };
    let anchor = Anchor::TwoCell {
        from,
        to: Marker::new(4, 54_429, 9, 48_986),
        follows,
        size: None,
    };
    book.set_drawing_anchor(sheet, sized.id, anchor);
    let stays = named(&book, sheet, "CheckBox1");
    let Anchor::TwoCell { from, to, .. } = stays.anchor else {
        panic!("{:?}", stays.anchor);
    };
    let still = Anchor::TwoCell {
        from,
        to,
        follows: Follows::Stay,
        size: None,
    };
    book.set_drawing_anchor(sheet, stays.id, still);
    let path = saved(&book, &fixture(), "objects-sized.xlsx");
    let now = parts(&path);
    is_whole(&now);
    let after = lists(&now, SHEET);
    let (tag, xml) = anchor_of(&after, 1025);
    assert!(tag.contains("autoPict=\"0\""));
    assert!(xml.contains("<to><xdr:col>4</xdr:col><xdr:colOff>54429</xdr:colOff>"));
    // Placement alone changes no size.
    let (tag, xml) = anchor_of(&after, 1030);
    assert!(!tag.contains("autoPict") && xml.starts_with("<anchor><from>"));
    let shape = shape_of(&text(&now, VML), 1030);
    assert!(shape.contains("<x:MoveWithCells/><x:SizeWithCells/><x:Anchor>"));
    assert!(shape.contains("<x:AutoPict/>"));
    let (again, sheet) = open(&path);
    assert_eq!(named(&again, sheet, "Object 1").anchor, anchor);
    assert_eq!(named(&again, sheet, "CheckBox1").anchor, still);
}

/// With the stand-in alone taken out Excel has the object back.
#[test]
fn an_object_deleted_leaves_nothing_behind() {
    let (mut book, sheet) = open(&fixture());
    for name in ["Object 1", "CheckBox1"] {
        let id = named(&book, sheet, name).id;
        book.remove_drawing(sheet, id);
    }
    let path = saved(&book, &fixture(), "objects-deleted.xlsx");
    let now = parts(&path);
    is_whole(&now);
    // The picture is the other control's too.
    let left = objects(&now);
    let one = left.iter().filter(|n| n.starts_with("activeX/")).count();
    assert_eq!((one, left.len()), (2, 4), "{left:?}");
    let after = lists(&now, SHEET);
    assert!(!after.contains("oleObject") && !after.contains("\"1030\""));
    assert!(after.contains("\"1031\"") && after.contains("\"1032\""));
    let vml = text(&now, VML);
    assert!(!vml.contains("_s1025\"") && !vml.contains("_s1030\""));
    let (again, sheet) = open(&path);
    let names: Vec<_> = again.drawings(sheet).map(|d| d.name.clone()).collect();
    assert_eq!(names, ["CheckBox2", "Check Box 1"]);

    // Without the last, there is no legacy drawing either, as in Excel.
    for name in ["CheckBox2", "Check Box 1"] {
        let id = named(&book, book.first_sheet(), name).id;
        book.remove_drawing(book.first_sheet(), id);
    }
    let none = parts(&saved(&book, &path, "objects-none.xlsx"));
    is_whole(&none);
    assert_eq!(objects(&none), [""; 0]);
    assert_eq!(lists(&none, SHEET), "");
    assert!(!none.contains_key(VML));
}

/// Undo after a save without it: the file has none of it left.
#[test]
fn an_object_put_back_after_a_save_is_written_whole() {
    let (mut book, sheet) = open(&fixture());
    let (whole, _) = open(&fixture());
    let all: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    for id in all {
        book.remove_drawing(sheet, id);
    }
    let without = saved(&book, &fixture(), "objects-out.xlsx");
    let path = saved(&whole, &without, "objects-back.xlsx");
    let (was, now) = (parts(&fixture()), parts(&path));
    is_whole(&now);
    assert_eq!(objects(&now), ALL);
    for name in ALL {
        let name = format!("xl/{name}");
        if !name.contains("ctrlProp") && !name.contains("activeX") {
            assert_eq!(now[&name], was[&name], "{name}");
        }
    }
    let (again, sheet) = open(&path);
    for object in whole.drawings(sheet) {
        let same = named(&again, sheet, &object.name);
        assert_eq!(same.anchor, object.anchor);
        if let (DrawingKind::Embedded(a), DrawingKind::Embedded(b)) = (&same.kind, &object.kind) {
            assert_eq!(a.picture, b.picture);
            let bytes = |of: &zcel_core::Embedded| -> BTreeSet<Vec<u8>> {
                of.carried.parts.iter().map(|p| p.bytes.to_vec()).collect()
            };
            assert_eq!(bytes(a), bytes(b), "{}", object.name);
        }
    }
    // And over that again, nothing doubles.
    let twice = parts(&saved(&whole, &path, "objects-back-twice.xlsx"));
    is_whole(&twice);
    assert_eq!(objects(&twice).len(), ALL.len());
}

#[test]
fn a_copied_sheet_has_objects_of_its_own() {
    let (mut book, sheet) = open(&fixture());
    let copy = book.duplicate_sheet(sheet).unwrap();
    let anchor = move_it(&mut book, copy, "Object 1");
    let path = saved(&book, &fixture(), "objects-copied.xlsx");
    let now = parts(&path);
    is_whole(&now);
    // The picture is named by both, as in Excel; all else is doubled.
    assert_eq!(objects(&now).len(), 2 * (ALL.len() - 1) + 1);
    let vmls = now.keys().filter(|n| n.ends_with(".vml")).count();
    assert_eq!(vmls, 2);
    let was = parts(&fixture());
    assert_eq!(lists(&now, SHEET), lists(&was, SHEET));
    let of_copy = lists(&now, "xl/worksheets/sheet2.xml");
    // In a block of their own, each where it was in the original's.
    for number in [2049, 2055] {
        assert!(
            of_copy.contains(&format!("shapeId=\"{number}\"")),
            "{number}"
        );
    }
    let loaded = zcel_io::load(&path).unwrap();
    assert_eq!(loaded.report.summary(), None);
    let [_, copy] = loaded.book.sheet_ids()[..] else {
        panic!("two sheets");
    };
    assert_eq!(loaded.book.drawings(copy).count(), 4);
    assert_eq!(named(&loaded.book, copy, "Object 1").anchor, anchor);
}

/// Excel writes the name given to an object in the drawing part, as the id
/// of its shape and, for a control, in the sheet's element.
#[test]
fn a_name_given_is_written_wherever_the_file_has_it() {
    let (mut book, sheet) = open(&fixture());
    for (was, name) in [
        ("Object 1", "Notes file: a-b"),
        ("CheckBox1", "Agree_x0020_é"),
        ("Check Box 1", "1 & only"),
    ] {
        let mut drawing = named(&book, sheet, was);
        drawing.name = name.to_owned();
        assert!(book.set_drawing(sheet, drawing));
    }
    let path = saved(&book, &fixture(), "objects-named.xlsx");
    let now = parts(&path);
    is_whole(&now);
    let vml = text(&now, VML);
    for (id, number) in [
        ("Notes_x0020_file_x003a__x0020_a-b", 1025),
        ("Agree_x005f_x0020_é", 1030),
        ("_x0031__x0020__x0026__x0020_only", 1032),
    ] {
        let start = format!("<v:shape id=\"{id}\" o:spid=\"_x0000_s{number}\"");
        assert_eq!(vml.matches(&start).count(), 1, "{start} in {vml}");
    }
    let after = lists(&now, SHEET);
    let was = lists(&parts(&fixture()), SHEET);
    let said = |of: &str, name: &str| of.matches(&format!("name=\"{name}\"")).count();
    for (old, new) in [
        ("CheckBox1", "Agree_x0020_é"),
        ("Check Box 1", "1 &amp; only"),
    ] {
        assert_eq!(said(&after, new), said(&was, old), "{new}");
        assert_eq!(said(&after, old), 0, "{old}");
    }
    // The control not named is as it was.
    assert_eq!(said(&after, "CheckBox2"), said(&was, "CheckBox2"));
    let (again, sheet) = open(&path);
    let names: Vec<_> = again.drawings(sheet).map(|d| d.name.clone()).collect();
    for name in ["Notes file: a-b", "Agree_x0020_é", "1 & only", "CheckBox2"] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    // Saved once more, nothing is different.
    let twice = parts(&saved(&again, &path, "objects-named-twice.xlsx"));
    assert_eq!(text(&twice, VML), vml);
    // And an object written anew has its name too.
    for drawing in again.drawings(sheet).map(|d| d.id).collect::<Vec<_>>() {
        book.remove_drawing(sheet, drawing);
    }
    let without = saved(&book, &fixture(), "objects-named-out.xlsx");
    let back = parts(&saved(&again, &without, "objects-named-back.xlsx"));
    is_whole(&back);
    assert!(text(&back, VML).contains("id=\"Notes_x0020_file_x003a__x0020_a-b\""));
}

/// Three linked objects, two of them to one document, beside a link to a
/// workbook (`linked-objects.xlsx`). As Excel does, deleting them leaves
/// their links in the file, and the numbers by which the others name
/// theirs stay right.
#[test]
fn deleting_a_linked_object_leaves_its_link_as_excel_does() {
    let fixture = fixture().with_file_name("linked-objects.xlsx");
    let mut book = zcel_io::load(&fixture).unwrap().book;
    let sheet = book.first_sheet();
    let links = |parts: &BTreeMap<String, Vec<u8>>| -> Vec<(String, Vec<u8>)> {
        let of = |n: &str| n.starts_with("xl/externalLinks/");
        // Where the workbook is said from the folder the file is in, so
        // that part differs from one folder to another.
        let told = |n: &str, bytes: &[u8]| match n.ends_with("externalLink1.xml.rels") {
            true => Vec::new(),
            false => bytes.to_vec(),
        };
        let all = parts.iter().filter(|(n, _)| of(n));
        all.map(|(n, bytes)| (n.clone(), told(n, bytes))).collect()
    };
    let was = links(&parts(&fixture));
    assert_eq!(was.len(), 6);
    for (name, left) in [
        ("Object 1", vec!["[2]!'!OLE_LINK1'", "[3]!''''"]),
        ("Object 2", vec!["[3]!''''"]),
        ("Object 3", vec![]),
    ] {
        let id = named(&book, sheet, name).id;
        book.remove_drawing(sheet, id);
        let path = saved(
            &book,
            &fixture,
            &format!("linked-without-{}.xlsx", 3 - left.len()),
        );
        let now = parts(&path);
        is_whole(&now);
        assert_eq!(links(&now), was, "{name}");
        let after = lists(&now, SHEET);
        let found: BTreeSet<&str> = after
            .split("link=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert_eq!(found.into_iter().collect::<Vec<_>>(), left);
    }
}

/// An object whose part names another, which names another, forty thousand
/// times over: a file made to overflow the stack, which would end zcel
/// without a word. It opens, and the chain is followed a little way only.
#[test]
fn parts_that_lead_on_without_end_are_not_followed() {
    use std::io::Write;
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("objects-chained.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in parts(&fixture()) {
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    let leads_to = |next: &str| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject" Target="{next}"/></Relationships>"#
        )
    };
    out.start_file("xl/embeddings/_rels/oleObject1.bin.rels", options)
        .unwrap();
    out.write_all(leads_to("p0.bin").as_bytes()).unwrap();
    for i in 0..40_000 {
        out.start_file(format!("xl/embeddings/p{i}.bin"), options)
            .unwrap();
        out.write_all(b"x").unwrap();
        out.start_file(format!("xl/embeddings/_rels/p{i}.bin.rels"), options)
            .unwrap();
        out.write_all(leads_to(&format!("p{}.bin", i + 1)).as_bytes())
            .unwrap();
    }
    out.finish().unwrap();
    let (book, sheet) = open(&path);
    let DrawingKind::Embedded(object) = &named(&book, sheet, "Object 1").kind else {
        panic!("an object");
    };
    assert!((2..100).contains(&object.carried.parts.len()));
}
