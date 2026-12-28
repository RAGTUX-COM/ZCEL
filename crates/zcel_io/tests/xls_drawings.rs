//! The pictures and shapes of an .xls file: read as Excel reads them, and
//! written so that they come back.

mod saved;

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use saved::{fixture, part};
use zcel_core::shape::{Fill, Object, ObjectKind};
use zcel_core::{Book, CellRef, DrawingKind};

/// What an object is, for one read in two ways: its place to the pixel.
fn told(object: &Object, name: &str, out: &mut Vec<String>) {
    let turned = object.place;
    let kind = match &object.kind {
        ObjectKind::Shape(shape) => {
            let picture = object.picture().map(|fill| {
                let cut = fill.crop.map(|side| (side * 100.).round());
                (fill.picture.format, fill.picture.bytes.len(), cut)
            });
            let text = shape.text.as_ref().map(|t| t.plain());
            let form = match &shape.geometry {
                zcel_core::shape::geometry::Geometry::Preset { name, .. } => name.as_str(),
                zcel_core::shape::geometry::Geometry::Custom(_) => "drawn",
            };
            format!("{form} {picture:?} {:?}", text.unwrap_or_default())
        }
        ObjectKind::Group { members, .. } => {
            for member in members {
                told(member, &format!("{name}/{}", member.name), out);
            }
            "group".to_owned()
        }
        ObjectKind::Unknown(what) => format!("unknown {what}"),
    };
    out.push(format!(
        "{name}: {kind} turned {:.0} flipped {} {}",
        turned.turn, turned.flip_h, turned.flip_v
    ));
}

fn objects(path: &Path) -> Vec<String> {
    let book = zcel_io::load(path).unwrap().book;
    let mut out = Vec::new();
    for drawing in book.drawings(book.first_sheet()) {
        let object = drawing.kind.object().unwrap_or_else(|| {
            panic!("{}: {:?}", drawing.name, drawing.kind);
        });
        told(object, &drawing.name, &mut out);
        let last = out.last_mut().unwrap();
        *last += &format!(" about {:?} hidden {}", drawing.description, drawing.hidden);
    }
    out
}

/// `path` saved again as `name`, after a cell of it changed.
fn saved_as(path: &Path, to: &Path) -> Book {
    let mut book = zcel_io::load(path).unwrap().book;
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(30, 0), "changed")
        .unwrap();
    zcel_io::save_as(&book, sheet, to, Some(path)).unwrap();
    book
}

/// A copy of an .xls whose shapes have only what Excel 2003 knew of them:
/// their newer form is under a number nothing knows.
fn older(from: &Path, to: &Path) {
    let mut bytes = std::fs::read(from).unwrap();
    let mut found = 0;
    for i in 0..bytes.len() - 1 {
        if bytes[i..].starts_with(&[0xA9, 0xC3]) {
            bytes[i] = 0xAE;
            found += 1;
        }
    }
    assert!(found > 5, "{found}");
    std::fs::write(to, bytes).unwrap();
}

/// Excel draws a picture turned by a quarter anew when it saves an .xls.
fn but_the_turned(mut all: Vec<String>) -> Vec<String> {
    all.retain(|line| !line.starts_with("turned:"));
    all
}

/// A form the older programs have no name for is drawn out in them, and
/// a picture is not cut to one.
fn as_older(line: &str) -> String {
    line.replace("pie: pie ", "pie: drawn ")
        .replace("oval: ellipse ", "oval: rect ")
}

#[test]
fn excel_s_two_files_have_the_same_objects() {
    let new = objects(&fixture("excel-oracle/old-shapes.xlsx"));
    let old = objects(&fixture("excel-oracle/old-shapes.xls"));
    assert_eq!(new.len(), 17, "{new:#?}");
    assert_eq!(old.len(), new.len());
    assert_eq!(but_the_turned(old), but_the_turned(new));
}

/// Files of programs older than Excel 2007 have no newer form beside.
#[test]
fn shapes_are_read_from_what_older_programs_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    older(&fixture("excel-oracle/old-shapes.xls"), &path);
    let mut new = but_the_turned(objects(&fixture("excel-oracle/old-shapes.xlsx")));
    for line in &mut new {
        *line = as_older(line);
    }
    let mut old = but_the_turned(objects(&path));
    // The image of that has its look in it, and is of another size.
    old.retain(|line| !line.starts_with("oval:"));
    new.retain(|line| !line.starts_with("oval:"));
    assert_eq!(old, new);
}

#[test]
fn what_is_written_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/old-shapes.xlsx");
    let to = dir.path().join("a.xls");
    saved_as(&from, &to);
    assert_eq!(objects(&to), objects(&from));
    // Also for a program that reads only the older form.
    let bare = dir.path().join("b.xls");
    older(&to, &bare);
    let mut new = objects(&from);
    for line in &mut new {
        *line = as_older(line);
    }
    assert_eq!(objects(&bare), new);
}

/// Opened, changed and saved in place, twice.
#[test]
fn an_old_file_keeps_its_objects_when_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    let from = fixture("excel-oracle/old-shapes.xls");
    std::fs::copy(&from, &path).unwrap();
    for _ in 0..2 {
        let book = zcel_io::load(&path).unwrap().book;
        let options = zcel_io::SaveOptions::default();
        let made =
            zcel_io::prepare_with(&book, book.first_sheet(), &path, Some(&path), options).unwrap();
        assert_eq!(made.left_out(), Vec::<&str>::new());
        drop(made);
        saved_as(&path, &path);
        assert_eq!(objects(&path), objects(&from));
    }
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    assert!(book.note_at(sheet, CellRef::new(19, 1)).is_some());
}

/// Where objects lead, what a connector joins and a picture's bytes are in
/// the package zcel makes of the file.
#[test]
fn links_and_joints_come_back() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["old-shapes.xls", "old-shapes.xlsx"] {
        let old = dir.path().join("a.xls");
        saved_as(&fixture(&format!("excel-oracle/{name}")), &old);
        let new = dir.path().join("a.xlsx");
        saved_as(&old, &new);
        let xml = part(&new, "xl/drawings/drawing1.xml");
        assert!(xml.contains(r#"tooltip="a tip""#), "{xml}");
        assert!(xml.contains("<a:stCxn "), "{xml}");
        assert!(xml.contains("<a:endCxn "), "{xml}");
        let rels = part(&new, "xl/drawings/_rels/drawing1.xml.rels");
        assert!(rels.contains("https://example.com/picture"), "{rels}");
        assert!(rels.contains("#Sheet1!B5"), "{rels}");
    }
}

/// The place in the file of each byte of its workbook stream that is in a
/// drawing: a copy with some of them changed.
fn damaged(from: &Path, to: &Path, change: &mut dyn FnMut(&mut [u8])) {
    std::fs::copy(from, to).unwrap();
    let mut file = cfb::open_rw(to).unwrap();
    let mut stream = file.open_stream("/Workbook").unwrap();
    let mut data = Vec::new();
    stream.read_to_end(&mut data).unwrap();
    let mut at = 0;
    while let Some(head) = data[at..].first_chunk::<4>() {
        let [a, b, c, d] = *head;
        let len = usize::from(u16::from_le_bytes([c, d]));
        let body = at + 4..at + 4 + len;
        if matches!(
            u16::from_le_bytes([a, b]),
            0x00EB | 0x00EC | 0x003C | 0x005D | 0x01B6
        ) {
            change(&mut data[body.clone()]);
        }
        at = body.end;
    }
    stream.seek(SeekFrom::Start(0)).unwrap();
    stream.write_all(&data).unwrap();
}

/// Whatever is in the records of drawings, the file opens, its cells are
/// there, and it can be saved again.
#[test]
fn damaged_drawings_do_no_harm() {
    let dir = tempfile::tempdir().unwrap();
    let newer = fixture("excel-oracle/old-shapes.xls");
    let bare: PathBuf = dir.path().join("bare.xls");
    older(&newer, &bare);
    let path = dir.path().join("a.xls");
    // The same numbers in every run.
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..60 {
        let from = if round % 2 == 0 { &newer } else { &bare };
        damaged(from, &path, &mut |body| {
            for _ in 0..=body.len() / 400 {
                let at = next() as usize % body.len().max(1);
                if let Some(byte) = body.get_mut(at) {
                    *byte = [0, 0xFF, 0x7F, next() as u8][next() as usize % 4];
                }
            }
        });
        let book = zcel_io::load(&path)
            .unwrap_or_else(|e| panic!("{round}: {e}"))
            .book;
        let to = dir.path().join("b.xls");
        zcel_io::save_as(&book, book.first_sheet(), &to, Some(&path))
            .unwrap_or_else(|e| panic!("{round}: {e}"));
        zcel_io::load(&to).unwrap_or_else(|e| panic!("{round}: {e}"));
    }
}

/// Pictures of a kind the format has no room for are written as one it
/// has, and none is written twice.
#[test]
fn a_picture_used_twice_is_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("a.xls");
    saved_as(&fixture("excel-oracle/old-shapes.xlsx"), &to);
    let mut file = cfb::open(&to).unwrap();
    let mut data = Vec::new();
    file.open_stream("/Workbook")
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    let pictures = data
        .windows(8)
        .filter(|w| *w == b"\x89PNG\r\n\x1a\n")
        .count();
    // Beside it, only the tile of a pattern.
    assert!(pictures <= 2, "{pictures}");
    let book = zcel_io::load(&to).unwrap().book;
    let shown = book.drawings(book.first_sheet());
    let shown = shown.filter(|d| matches!(d.kind, DrawingKind::Picture(_)));
    assert_eq!(shown.count(), 4);
}

/// Styles, corrections and colours of pictures, the forms they are cut to
/// and the shadows of shapes come back whole.
#[test]
fn pictures_keep_their_looks() {
    let looks = |path: &Path| -> Vec<String> {
        let book = zcel_io::load(path).unwrap().book;
        let sheets = book.sheet_ids().into_iter();
        let all = sheets.flat_map(|sheet| book.drawings(sheet));
        all.filter_map(|d| Some((&d.name, d.kind.object()?)))
            .filter_map(|(name, object)| {
                let ObjectKind::Shape(shape) = &object.kind else {
                    return None;
                };
                let picture = object
                    .picture()
                    .map(|p| (p.crop, p.alpha, &p.tones, p.effects.len()));
                // The rest of a line may be said or be the usual.
                let line = &shape.line;
                let fill = line.fill.as_ref().filter(|f| **f != Fill::None);
                let line = format!("{:?} {fill:?}", line.width);
                Some(format!(
                    "{name}: {picture:?} {:?} {:?} {line}",
                    shape.geometry, shape.effects
                ))
            })
            .collect()
    };
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("a.xls");
    for name in [
        "old-shapes",
        "pictures",
        "picture-adjustments",
        "picture-colors",
        "picture-styles",
    ] {
        let from = fixture(&format!("excel-oracle/{name}.xlsx"));
        saved_as(&from, &to);
        let (new, old) = (looks(&from), looks(&to));
        assert_eq!(new.len(), old.len(), "{name}");
        for (new, old) in new.iter().zip(&old) {
            assert_eq!(old, new, "{name}");
        }
    }
    // Also as Excel writes them.
    let shown = looks(&fixture("excel-oracle/old-shapes.xls"));
    let oval = shown.iter().find(|line| line.starts_with("oval:")).unwrap();
    assert!(
        oval.contains("ellipse") && oval.contains("shadow: Some"),
        "{oval}"
    );
}

/// A workbook of one sheet with `anchors` in its drawing: a copy of a
/// fixture whose drawing's part and its relationships are others.
fn drawn(to: &Path, anchors: &str, relations: &str) {
    let from = std::fs::File::open(fixture("excel-oracle/old-shapes.xlsx")).unwrap();
    let mut from = zip::ZipArchive::new(from).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if name == "xl/drawings/drawing1.xml" {
            data = format!(
                r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}</xdr:wsDr>"#
            )
            .into_bytes();
        } else if name == "xl/drawings/_rels/drawing1.xml.rels" {
            data = String::from_utf8(data)
                .unwrap()
                .replace("</Relationships>", &format!("{relations}</Relationships>"))
                .into_bytes();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap();
}

/// An anchor over two rows from `row`, with `inside` in it.
fn anchor(row: usize, inside: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{inside}<xdr:clientData/></xdr:twoCellAnchor>",
        row + 2
    )
}

const FORM: &str = r#"<xdr:spPr><a:xfrm><a:off x="609600" y="190500"/><a:ext cx="609600" cy="381000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>"#;

fn box_of(id: usize, name: &str) -> String {
    format!(
        r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{id}" name="{name}"/><xdr:cNvSpPr/></xdr:nvSpPr>{FORM}</xdr:sp>"#
    )
}

fn picture_of(id: usize, name: &str, more: &str) -> String {
    format!(
        r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{id}" name="{name}"/><xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId3">{more}</a:blip><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>{FORM}</xdr:pic>"#
    )
}

/// What a save of `from` as an .xls says it leaves out.
fn left_out(from: &Path) -> Vec<&'static str> {
    let book = zcel_io::load(from).unwrap().book;
    let options = zcel_io::SaveOptions::default();
    let to = from.with_file_name("left-out.xls");
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &to, Some(from), options);
    made.unwrap().left_out().to_vec()
}

/// Buttons and boxes to tick have a shape in the drawing that only says
/// where they are: it is not a shape to write (`xls_controls.rs` has what
/// is).
#[test]
fn what_stands_for_controls_is_no_shape() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/form-controls.xlsx");
    assert_eq!(left_out_of(&from, dir.path()), Vec::<&str>::new());
    let to = dir.path().join("a.xls");
    let book = saved_as(&from, &to);
    let mut drawings = book.drawings(book.first_sheet());
    assert!(drawings.all(|d| matches!(d.kind, DrawingKind::Control(_))));
}

fn left_out_of(from: &Path, dir: &Path) -> Vec<&'static str> {
    let copy = dir.join(from.file_name().unwrap());
    std::fs::copy(from, &copy).unwrap();
    left_out(&copy)
}

/// Whether a shape is locked and printed is said of its object.
#[test]
fn shapes_stay_unlocked_and_unprinted() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let mut anchors = String::new();
    for (i, said) in [
        "",
        r#" fLocksWithSheet="0""#,
        r#" fPrintsWithSheet="0""#,
        r#" fLocksWithSheet="0" fPrintsWithSheet="0""#,
    ]
    .iter()
    .enumerate()
    {
        let one = anchor(i * 4, &box_of(i + 2, &format!("box {i}")));
        anchors += &one.replace("clientData/", &format!("clientData{said}/"));
    }
    drawn(&from, &anchors, "");
    let old = dir.path().join("a.xls");
    saved_as(&from, &old);
    let new = dir.path().join("b.xlsx");
    saved_as(&old, &new);
    let xml = part(&new, "xl/drawings/drawing1.xml");
    let all: Vec<&str> = xml
        .split("<xdr:clientData")
        .skip(1)
        .map(|rest| rest.split("/>").next().unwrap())
        .collect();
    assert_eq!(
        all,
        [
            "",
            r#" fLocksWithSheet="0""#,
            r#" fPrintsWithSheet="0""#,
            r#" fLocksWithSheet="0" fPrintsWithSheet="0""#,
        ]
    );
}

/// Groups deeper than are followed are named, not dropped without a word.
#[test]
fn groups_too_deep_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let mut inside = box_of(99, "deep");
    for i in 0..40 {
        inside = format!(
            r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="{}" name="group"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm><a:off x="609600" y="190500"/><a:ext cx="609600" cy="381000"/><a:chOff x="609600" y="190500"/><a:chExt cx="609600" cy="381000"/></a:xfrm></xdr:grpSpPr>{inside}</xdr:grpSp>"#,
            100 + i
        );
    }
    drawn(&from, &anchor(1, &inside), "");
    let all = left_out(&from);
    assert!(all.contains(&"some shapes"), "{all:?}");
}

/// A picture and its link may lead to the same address, as a picture and
/// as a link.
#[test]
fn a_link_and_a_picture_of_one_address_are_two() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let linked = picture_of(2, "both", "")
        .replace(r#"r:embed="rId3""#, r#"r:embed="rId3" r:link="rId8""#)
        .replace(
            r#"name="both"/>"#,
            r#"name="both"><a:hlinkClick r:id="rId9"/></xdr:cNvPr>"#,
        );
    let relation = |id: &str, kind: &str| {
        format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="https://example.com/a.png" TargetMode="External"/>"#
        )
    };
    let relations = relation("rId8", "image") + &relation("rId9", "hyperlink");
    drawn(&from, &anchor(1, &linked), &relations);
    let old = dir.path().join("a.xls");
    saved_as(&from, &old);
    let new = dir.path().join("b.xlsx");
    saved_as(&old, &new);
    let rels = part(&new, "xl/drawings/_rels/drawing1.xml.rels");
    for kind in ["image", "hyperlink"] {
        assert!(
            rels.split("<Relationship ").any(|r| {
                r.contains(&format!("relationships/{kind}\"")) && r.contains("example.com/a.png")
            }),
            "{rels}"
        );
    }
}

/// The connectors of files of programs older than Excel 2007 still join
/// what they joined.
#[test]
fn older_connectors_stay_joined() {
    let dir = tempfile::tempdir().unwrap();
    let bare = dir.path().join("bare.xls");
    older(&fixture("excel-oracle/old-shapes.xls"), &bare);
    let new = dir.path().join("a.xlsx");
    saved_as(&bare, &new);
    let xml = part(&new, "xl/drawings/drawing1.xml");
    let ids = |xml: &str| -> Vec<String> {
        let mut out = Vec::new();
        for name in ["<a:stCxn ", "<a:endCxn "] {
            let tag = xml.split(name).nth(1).expect(name);
            let id = tag.split("id=\"").nth(1).unwrap().split('"').next();
            let id = id.unwrap();
            // The name of the shape of that number.
            let of = xml.split(&format!(r#"cNvPr id="{id}" name=""#)).nth(1);
            out.push(of.unwrap().split('"').next().unwrap().to_owned());
        }
        out
    };
    let whole = part(
        &fixture("excel-oracle/old-shapes.xlsx"),
        "xl/drawings/drawing1.xml",
    );
    assert_eq!(ids(&xml), ids(&whole));
}

/// A note's box is in one drawing, the pictures of headers in another.
#[test]
fn notes_beside_pictures_of_headers_keep_their_boxes() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let original = std::fs::File::open(fixture("excel-oracle/old-shapes.xlsx")).unwrap();
    let mut original = zip::ZipArchive::new(original).unwrap();
    let mut boxes = Vec::new();
    // Whichever of the two is found first.
    for round in 0..8 {
        let mut out = zip::ZipWriter::new(std::fs::File::create(&from).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..original.len() {
            let mut entry = original.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut data = String::new();
            if entry.read_to_string(&mut data).is_err() {
                drop(entry);
                let mut entry = original.by_index(i).unwrap();
                let mut raw = Vec::new();
                entry.read_to_end(&mut raw).unwrap();
                out.start_file(name, options).unwrap();
                out.write_all(&raw).unwrap();
                continue;
            }
            if name == "xl/worksheets/_rels/sheet1.xml.rels" {
                data = data.replace(
                    "</Relationships>",
                    &format!(r#"<Relationship Id="other{round}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing" Target="../drawings/vmlDrawing9.vml"/></Relationships>"#),
                );
            }
            out.start_file(name, options).unwrap();
            out.write_all(data.as_bytes()).unwrap();
        }
        out.start_file("xl/drawings/vmlDrawing9.vml", options)
            .unwrap();
        out.write_all(br#"<xml xmlns:v="urn:schemas-microsoft-com:vml"></xml>"#)
            .unwrap();
        out.finish().unwrap();
        let old = dir.path().join("a.xls");
        saved_as(&from, &old);
        let new = dir.path().join("b.xlsx");
        saved_as(&old, &new);
        let vml = part(&new, "xl/drawings/vmlDrawing1.vml");
        let place = vml.split("<x:Anchor>").nth(1).unwrap();
        boxes.push(place.split('<').next().unwrap().to_owned());
    }
    let first = boxes[0].clone();
    assert!(boxes.iter().all(|b| *b == first), "{boxes:#?}");
}

/// A thousand pictures of one image with looks the format has no words
/// for would each have the image beside them once more: what is too much
/// is named, and the file stays one that can be written.
#[test]
fn many_shapes_share_the_room_beside_them() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let looks = r#"<a:alphaModFix amt="50000"/>"#;
    let anchors: String = (0..1000)
        .map(|i| anchor(i * 3, &picture_of(i + 2, "p", looks)))
        .collect();
    drawn(&from, &anchors, "");
    // An image of four megabytes that do not pack.
    let mut noise = image::RgbImage::new(1200, 1200);
    let mut seed = 1_u32;
    for dot in noise.pixels_mut() {
        for part in &mut dot.0 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *part = (seed >> 24) as u8;
        }
    }
    let mut data = std::io::Cursor::new(Vec::new());
    noise.write_to(&mut data, image::ImageFormat::Png).unwrap();
    let big = dir.path().join("big.xlsx");
    let mut original = zip::ZipArchive::new(std::fs::File::open(&from).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(&big).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..original.len() {
        let mut entry = original.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut raw = Vec::new();
        entry.read_to_end(&mut raw).unwrap();
        if name == "xl/media/image1.png" {
            raw = data.get_ref().clone();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&raw).unwrap();
    }
    out.finish().unwrap();
    let old = dir.path().join("a.xls");
    let book = zcel_io::load(&big).unwrap().book;
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &old, Some(&big), options).unwrap();
    assert!(
        made.left_out().contains(&"some effects of pictures"),
        "{:?}",
        made.left_out()
    );
    drop(made);
    zcel_io::save_as(&book, book.first_sheet(), &old, Some(&big)).unwrap();
    let size = std::fs::metadata(&old).unwrap().len();
    assert!(size < 200 << 20, "{size}");
    let again = zcel_io::load(&old).unwrap().book;
    assert_eq!(again.drawings(again.first_sheet()).count(), 1000);
}

/// How many drawings each sheet of a file has.
fn counted(path: &Path) -> Vec<usize> {
    let book = zcel_io::load(path).unwrap().book;
    let sheets = book.sheet_ids();
    sheets.iter().map(|s| book.drawings(*s).count()).collect()
}

/// A copy of a sheet has all shapes of it, one with a link to a cell too,
/// also when the sheet itself is deleted.
#[test]
fn a_copied_sheet_keeps_its_shapes() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["old-shapes.xls", "old-shapes.xlsx"] {
        let path = dir.path().join(name);
        std::fs::copy(fixture(&format!("excel-oracle/{name}")), &path).unwrap();
        let mut book = zcel_io::load(&path).unwrap().book;
        let first = book.first_sheet();
        let all = book.drawings(first).count();
        let copy = book.duplicate_sheet(first).unwrap();
        let gone = book.drawings(copy).next().unwrap().id;
        book.remove_drawing(copy, gone).unwrap();
        let both = dir.path().join(format!("both-{name}"));
        zcel_io::save_as(&book, copy, &both, Some(&path)).unwrap();
        assert_eq!(counted(&both), [all, all - 1], "{name}");
        book.remove_sheet(first).unwrap();
        zcel_io::save_as(&book, copy, &path, Some(&path)).unwrap();
        assert_eq!(counted(&path), [all - 1], "{name}");
    }
}

/// A sheet is found again in the file by its number, not its place: one in
/// front of it since the last save does not take its shapes.
#[test]
fn a_sheet_moved_by_another_keeps_its_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("moved.xls");
    std::fs::copy(fixture("excel-oracle/old-shapes.xls"), &path).unwrap();
    let mut book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    let all = book.drawings(sheet).count();
    book.add_sheet(Some("New"), None).unwrap();
    book.move_sheet(sheet, 1);
    for _ in 0..3 {
        zcel_io::save_as(&book, sheet, &path, Some(&path)).unwrap();
        assert_eq!(counted(&path), [0, all]);
    }
}
