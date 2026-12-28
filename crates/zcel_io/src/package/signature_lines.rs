//! Signature lines (Insert > Signature Line) in the package. Excel keeps
//! one only in the sheet's legacy drawing: a shape showing a picture made
//! of the setup, with the setup in its `o:signatureline`. No other part
//! tells of it. A save patches the shapes the book has changed, takes out
//! those it no longer has and writes the new ones.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use zcel_core::signature::{self, SignatureLine, SignatureSetup};
use zcel_core::{
    Anchor, Book, Drawing, DrawingKind, EMU_PER_PIXEL, Follows, LoadedDrawing, Marker, Picture,
    Rules, SheetId,
};

use super::controls::{
    Parts, VmlPart, follows, named_shape, shape_number, stands_for, stood_for, with_visibility,
};
use super::drawings::copies::{each_tag, tag_end};
use super::drawings::{IMAGE_REL, dir_of};
use super::objects::{Legacy, moved_shape, same_place};
use super::{Child, Doc, Rels, Tag, children, escape, local, malformed, rels_part};
use crate::Error;
use crate::archive::Archive;
use crate::pdf::FontBook;

/// What a drawing with a signature line has in it.
const MARK: &str = "signatureline";

/// The shape type of a picture, which every line is of.
const PICTURE_TYPE: &str = "<v:shapetype id=\"_x0000_t75\" coordsize=\"21600,21600\" o:spt=\"75\" \
     o:preferrelative=\"t\" path=\"m@4@5l@4@11@9@11@9@5xe\" filled=\"f\" stroked=\"f\">\
     <v:stroke joinstyle=\"miter\"/><v:formulas>\
     <v:f eqn=\"if lineDrawn pixelLineWidth 0\"/><v:f eqn=\"sum @0 1 0\"/>\
     <v:f eqn=\"sum 0 0 @1\"/><v:f eqn=\"prod @2 1 2\"/>\
     <v:f eqn=\"prod @3 21600 pixelWidth\"/><v:f eqn=\"prod @3 21600 pixelHeight\"/>\
     <v:f eqn=\"sum @0 0 1\"/><v:f eqn=\"prod @6 1 2\"/>\
     <v:f eqn=\"prod @7 21600 pixelWidth\"/><v:f eqn=\"sum @8 21600 0\"/>\
     <v:f eqn=\"prod @7 21600 pixelHeight\"/><v:f eqn=\"sum @10 21600 0\"/></v:formulas>\
     <v:path o:extrusionok=\"f\" gradientshapeok=\"t\" o:connecttype=\"rect\"/>\
     <o:lock v:ext=\"edit\" aspectratio=\"t\"/></v:shapetype>";

/// A new line's shape, as Excel makes one, before it is given its number,
/// its place and its setup.
const NEW: &str = "<v:shape id=\"_x0000_s1\" type=\"#_x0000_t75\" alt=\"\" \
     style=\"position:absolute;margin-left:0;margin-top:0;width:192pt;height:96pt\">\
     <v:imagedata o:relid=\"\" o:title=\"\"/>\
     <o:lock v:ext=\"edit\" ungrouping=\"t\" rotation=\"t\" cropping=\"t\" verticies=\"t\" \
     text=\"t\" grouping=\"t\"/><o:signatureline v:ext=\"edit\" issignatureline=\"t\"/>\
     <x:ClientData ObjectType=\"Pict\"><x:SizeWithCells/><x:Anchor></x:Anchor>\
     <x:CF>Pict</x:CF><x:AutoPict/></x:ClientData></v:shape>";

// ---- Reading -----------------------------------------------------------

/// A line as a shape of a legacy drawing has it.
struct Found {
    number: u32,
    line: SignatureLine,
    anchor: Anchor,
    name: String,
    description: Option<String>,
    hidden: bool,
    /// The relationship of its picture.
    picture: Option<String>,
}

/// An attribute by its name without the prefix: `o:suggestedsigner`.
fn said(tag: &Tag, name: &str) -> Option<String> {
    let key = tag.attrs.iter().find(|(key, _)| local(key) == name)?;
    tag.get(&key.0)
}

/// What VML says for yes and no.
fn is_yes(value: &str) -> bool {
    matches!(value.trim(), "t" | "true" | "1")
}

impl Found {
    /// The line in `shape`, if it is one and says where it is.
    fn parse(shape: &Child) -> Option<Self> {
        if !shape.xml.contains(MARK) {
            return None;
        }
        let number = shape_number(&shape.xml)?;
        let parts = children(&shape.xml);
        let part = |name: &str| parts.iter().find(|c| local(&c.name) == name);
        let tag = Tag::parse(&part(MARK)?.xml)?;
        let yes = |name: &str, or: bool| said(&tag, name).map_or(or, |v| is_yes(&v));
        if !yes("issignatureline", true) {
            return None;
        }
        let words = |name: &str| said(&tag, name).unwrap_or_default().replace("\r\n", "\n");
        let told = said(&tag, "signinginstructions").is_some();
        let setup = SignatureSetup {
            signer: words("suggestedsigner"),
            title: words("suggestedsigner2"),
            email: words("suggestedsigneremail"),
            instructions: match told || yes("signinginstructionsset", false) {
                true => words("signinginstructions"),
                false => signature::INSTRUCTIONS.to_owned(),
            },
            comments: yes("allowcomments", false),
            date: yes("showsigndate", true),
        };
        let look = Tag::parse(&shape.xml)?;
        Some(Self {
            number,
            line: SignatureLine {
                id: tag.get("id").filter(|id| !id.is_empty())?,
                provider: said(&tag, "provid")
                    .unwrap_or_else(|| signature::OWN_PROVIDER.to_owned()),
                setup,
                picture: None,
                shape: Some(shape.xml.as_str().into()),
            },
            anchor: anchor(&children(&part("ClientData")?.xml))?,
            name: name_of(&look, number),
            description: look.get("alt").filter(|alt| !alt.is_empty()),
            // Shown is what it is made to be here, if it is not already.
            hidden: with_visibility(&shape.xml, false).is_some(),
            picture: part("imagedata").and_then(|c| said(&Tag::parse(&c.xml)?, "relid")),
        })
    }
}

/// The place a shape's client data gives it.
fn anchor(fields: &[Child]) -> Option<Anchor> {
    let field = |name: &str| fields.iter().find(|c| local(&c.name) == name);
    let place = super::inner_text(&field("Anchor")?.xml);
    let mut numbers = place.split(',').map(|n| n.trim().parse::<i64>().ok());
    let mut next = || numbers.next().flatten();
    let mut corner = || {
        let (col, x, row, y) = (next()?, next()?, next()?, next()?);
        let line = |n: i64, most: u32| u32::try_from(n).ok().filter(|n| *n < most);
        let into = |n: i64| n.clamp(0, 1 << 20) * EMU_PER_PIXEL;
        Some(Marker::new(
            line(col, zcel_core::MAX_COLS)?,
            into(x),
            line(row, zcel_core::MAX_ROWS)?,
            into(y),
        ))
    };
    // The two say what does not follow the cells.
    let is_on = |name: &str| {
        field(name).is_some_and(|c| {
            let value = super::inner_text(&c.xml).to_ascii_lowercase();
            !matches!(value.trim(), "false" | "f" | "0")
        })
    };
    Some(Anchor::TwoCell {
        from: corner()?,
        to: corner()?,
        follows: match (is_on("MoveWithCells"), is_on("SizeWithCells")) {
            (true, _) => Follows::Stay,
            (false, true) => Follows::Move,
            (false, false) => Follows::MoveAndSize,
        },
        size: None,
    })
}

/// The name of the shape `number`: its id, or the one Excel shows for a
/// picture that was given none.
fn name_of(look: &Tag, number: u32) -> String {
    let id = look.get("id").unwrap_or_default();
    match id.starts_with("_x0000_s") {
        true => usual_name(number),
        false => said_name(&id),
    }
}

fn usual_name(number: u32) -> String {
    format!("Picture {}", number % 1024)
}

/// A shape's id as the name it was made of: `My_x0020_line` is `My line`.
fn said_name(id: &str) -> String {
    let mut out = String::new();
    let mut rest = id;
    while let Some(at) = rest.find("_x") {
        out += &rest[..at];
        rest = &rest[at..];
        let coded = rest[2..].split_once('_').and_then(|(hex, after)| {
            let is_hex = matches!(hex.len(), 4 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
            let code = u32::from_str_radix(hex, 16).ok().filter(|_| is_hex)?;
            Some((char::from_u32(code)?, after))
        });
        match coded {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out += "_x";
                rest = &rest[2..];
            }
        }
    }
    out + rest
}

/// The lines of the sheet in `part`, back to front. `image` reads the
/// picture in a part.
pub(super) fn read(
    archive: &Archive,
    part: &str,
    rels: &Rels,
    image: &mut dyn FnMut(&str) -> Option<Arc<Picture>>,
) -> Vec<LoadedDrawing> {
    // Most legacy drawings have only notes: those are not looked into.
    let has_any = rels.all().iter().any(|r| {
        r.kind.ends_with("/vmlDrawing")
            && !r.external
            && archive
                .read_entry(&r.part(dir_of(part)))
                .is_some_and(|xml| xml.contains(MARK))
    });
    if !has_any {
        return Vec::new();
    }
    let legacy = Legacy::of(archive, part, rels);
    let owner = legacy.part().unwrap_or_default();
    let images = Rels::parse(&archive.read_shared(&rels_part(owner)).unwrap_or_default());
    let images = images.map_or_else(HashMap::new, |rels| rels.by_ids());
    let mut seen = HashSet::new();
    legacy
        .shapes()
        .iter()
        .filter_map(Found::parse)
        .filter(|found| seen.insert(found.line.id.clone()))
        .map(|mut found| {
            found.line.picture = found
                .picture
                .and_then(|id| images.get(&id))
                .filter(|rel| !rel.external)
                .and_then(|rel| image(&rel.part(dir_of(owner))));
            LoadedDrawing {
                name: found.name,
                description: found.description,
                anchor: found.anchor,
                hidden: found.hidden,
                xml: found.line.shape.clone().unwrap_or_default(),
                kind: DrawingKind::Signature(Arc::new(found.line)),
            }
        })
        .collect()
}

// ---- Writing -----------------------------------------------------------

fn lines(book: &Book, sheet: SheetId) -> impl Iterator<Item = (&Drawing, &SignatureLine)> {
    book.drawings(sheet).filter_map(|d| match &d.kind {
        DrawingKind::Signature(line) => Some((d, &**line)),
        _ => None,
    })
}

/// Whether a book has any.
pub(crate) fn any(book: &Book) -> bool {
    let has = |sheet| lines(book, sheet).next().is_some();
    book.sheet_ids().into_iter().any(has)
}

/// Writes the lines of a sheet, once its other objects are.
pub(super) fn write_sheet(
    out: &mut Parts<'_, '_>,
    part: &str,
    book: &Book,
    sheet: SheetId,
) -> Result<(), Error> {
    let rels_name = rels_part(part);
    let mut rels = match out.text(&rels_name) {
        Some(xml) => Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?,
        None => Rels::empty(),
    };
    let mut wanted: Vec<(&Drawing, &SignatureLine)> = lines(book, sheet).collect();
    if wanted.is_empty() {
        let drawings = rels.all().into_iter();
        let mut drawings = drawings.filter(|r| r.kind.ends_with("/vmlDrawing") && !r.external);
        let holds = |out: &mut Parts<'_, '_>, name: &str| {
            out.text(name).is_some_and(|xml| xml.contains(MARK))
        };
        if !drawings.any(|r| holds(out, &r.part(dir_of(part)))) {
            return Ok(());
        }
    }
    let sheet_xml = out.text(part).ok_or_else(|| malformed(part))?;
    let mut doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(part))?;
    let mut legacy = VmlPart::read(out, &doc, &rels, part);

    let mut seen = HashSet::new();
    for found in legacy
        .shapes()
        .iter()
        .filter_map(Found::parse)
        .collect::<Vec<_>>()
    {
        // A second one of the same id was not read, and is kept.
        if !seen.insert(found.line.id.clone()) {
            continue;
        }
        let Some(at) = wanted.iter().position(|(_, l)| l.id == found.line.id) else {
            legacy.remove(found.number, out);
            continue;
        };
        let (drawing, line) = wanted.remove(at);
        let picture = (line.setup != found.line.setup)
            .then(|| add_picture(out, &mut legacy, line))
            .flatten();
        legacy.change(found.number, |shape| {
            Some(patched(
                shape,
                &found,
                drawing,
                line,
                picture.as_deref(),
                (book, sheet),
            ))
        });
        if picture.is_some()
            && let Some(old) = found.picture
        {
            legacy.let_go(&old, out);
        }
    }
    if !wanted.is_empty() {
        let mut others: HashSet<u32> = stood_for(out, part, &rels).into_keys().collect();
        let sources = book.drawings(sheet).filter_map(|d| d.source.as_ref());
        others.extend(sources.filter_map(|(xml, _)| stands_for(xml)));
        for (drawing, line) in wanted {
            let number = legacy.next_number(out, &others);
            let Some(picture) = add_picture(out, &mut legacy, line) else {
                continue;
            };
            let base = line.shape.as_deref().unwrap_or(NEW);
            let base = set_open(base, |tag| {
                tag.set("id", format!("_x0000_s{number}"));
                tag.remove("o:spid");
                tag.set("type", "#_x0000_t75");
            });
            let base = each_tag(&base, MARK, |mut tag| {
                tag.set("id", escape(&line.id));
                tag.set("provid", escape(&line.provider));
                Some(tag)
            });
            let child = Child {
                name: "v:shape".to_owned(),
                xml: base,
            };
            // Read back, it says what of the drawing it does not have yet.
            let was = Found::parse(&child).unwrap_or_else(|| Found {
                number,
                line: SignatureLine::new(SignatureSetup::default()),
                anchor: Anchor::Absolute {
                    pos: (0, 0),
                    size: (0, 0),
                },
                name: usual_name(number),
                description: None,
                hidden: false,
                picture: None,
            });
            let at = (book, sheet);
            let shape = patched(&child.xml, &was, drawing, line, Some(&picture), at);
            legacy.add(shape, Some(PICTURE_TYPE));
        }
    }
    if !legacy.is_changed() {
        return Ok(());
    }
    legacy.write(out, &mut doc, &mut rels, part);
    out.changed.insert(part.to_owned(), doc.to_xml());
    out.changed.insert(rels_name, rels.to_xml());
    Ok(())
}

/// Puts the picture of a line in the package, the file's own where the
/// line still has it, and gives its relationship of the legacy drawing.
fn add_picture(
    out: &mut Parts<'_, '_>,
    legacy: &mut VmlPart,
    line: &SignatureLine,
) -> Option<String> {
    let picture = match &line.picture {
        Some(picture) => picture.clone(),
        None => {
            let size = signature::SIZE;
            let marks = signature::signature_marks(&line.setup, size);
            let size = (size.0 as f32, size.1 as f32);
            // Three dots to a pixel, for the printer.
            let drawn = crate::raster::picture(&marks, 3., size, true, FontBook::system())?;
            Arc::new(Picture::from_bytes(drawn.png, Some("png"))?)
        }
    };
    let image = out.add_image(&picture);
    let file = image.rsplit('/').next().unwrap_or(&image);
    let id = legacy.rels.fresh_id();
    legacy.rels.add(&id, IMAGE_REL, &format!("../media/{file}"));
    Some(id)
}

/// `shape`, which says `was`, as the book has the line now.
fn patched(
    shape: &str,
    was: &Found,
    drawing: &Drawing,
    line: &SignatureLine,
    picture: Option<&str>,
    (book, sheet): (&Book, SheetId),
) -> String {
    let mut out = shape.to_owned();
    if line.setup != was.line.setup {
        out = each_tag(&out, MARK, |mut tag| {
            set_setup(&mut tag, &line.setup);
            Some(tag)
        });
    }
    if let Some(id) = picture {
        out = each_tag(&out, "imagedata", |mut tag| {
            tag.attrs.retain(|(key, _)| local(key) != "relid");
            tag.set("o:relid", id);
            Some(tag)
        });
    }
    if !same_place(&was.anchor, &drawing.anchor) || follows(&was.anchor) != follows(&drawing.anchor)
    {
        out = moved_shape(&out, Some(was.anchor), drawing, book, sheet).unwrap_or(out);
    }
    if was.description != drawing.description {
        let alt = drawing.description.clone().unwrap_or_default();
        out = set_open(&out, |tag| tag.set("alt", attribute(&alt)));
    }
    if was.name != drawing.name {
        out = named_shape(&out, &drawing.name, was.number).unwrap_or(out);
    }
    out = with_visibility(&out, drawing.hidden).unwrap_or(out);
    let (now, then) = (drawing.rules, Rules::of_vml(&out));
    for (field, now, then) in [
        ("Locked", now.locked, then.locked),
        ("PrintObject", now.prints, then.prints),
    ] {
        if now != then {
            out = with_flag(&out, field, now);
        }
    }
    out
}

/// The start tag of a shape changed, the rest kept as written.
fn set_open(shape: &str, change: impl Fn(&mut Tag)) -> String {
    let Some(end) = tag_end(shape) else {
        return shape.to_owned();
    };
    let Some(mut tag) = Tag::parse(&shape[..end]) else {
        return shape.to_owned();
    };
    change(&mut tag);
    let whole = tag.to_xml(" ");
    let open = tag_end(&whole).unwrap_or(whole.len());
    format!("{}{}", &whole[..open], &shape[end..])
}

/// `value` as an attribute that keeps its line breaks, without the
/// characters XML has none for.
fn attribute(value: &str) -> String {
    let is_said =
        |c: &char| matches!(c, '\t' | '\n') || (*c >= ' ' && !matches!(c, '\u{FFFE}' | '\u{FFFF}'));
    let said: String = value.chars().filter(is_said).collect();
    escape(&said).replace('\t', "&#9;").replace('\n', "&#10;")
}

/// Writes a setup as Excel does: what is as usual is left out.
fn set_setup(tag: &mut Tag, setup: &SignatureSetup) {
    let mut put = |prefix: &str, name: &str, value: Option<String>| {
        tag.attrs.retain(|(key, _)| local(key) != name);
        if let Some(value) = value {
            tag.set(&format!("{prefix}{name}"), value);
        }
    };
    let words = |text: &str| (!text.is_empty()).then(|| attribute(text));
    put("o:", "suggestedsigner", words(&setup.signer));
    put("o:", "suggestedsigner2", words(&setup.title));
    put("o:", "suggestedsigneremail", words(&setup.email));
    let is_own = setup.instructions != signature::INSTRUCTIONS;
    let told = words(&setup.instructions).filter(|_| is_own);
    put("o:", "signinginstructions", told);
    put("", "showsigndate", (!setup.date).then(|| "f".to_owned()));
    put("", "allowcomments", setup.comments.then(|| "t".to_owned()));
    put("", "signinginstructionsset", is_own.then(|| "t".to_owned()));
}

/// A shape whose client data says no in `field`, or nothing, which is yes.
fn with_flag(shape: &str, field: &str, yes: bool) -> String {
    let mut out = shape.to_owned();
    let (open, close) = (format!("<x:{field}>"), format!("</x:{field}>"));
    if let Some(start) = out.find(&open)
        && let Some(end) = out[start..].find(&close)
    {
        out.replace_range(start..start + end + close.len(), "");
    }
    if !yes && let Some(at) = out.rfind("</x:ClientData>") {
        out.insert_str(at, &format!("{open}False{close}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_read_as_it_was_written() {
        for name in ["My line", "Zeile_1", "_x0041_", "Ünter & schrift", "4th"] {
            let shape = named_shape("<v:shape id=\"_x0000_s1027\"></v:shape>", name, 1027);
            let tag = Tag::parse(&shape.unwrap()).unwrap();
            assert_eq!(name_of(&tag, 1027), name);
            assert_eq!(shape_number(&tag.to_xml(" ")), Some(1027));
        }
        let plain = Tag::parse("<v:shape id=\"_x0000_s2050\"/>").unwrap();
        assert_eq!(name_of(&plain, 2050), "Picture 2");
    }

    #[test]
    fn a_setup_is_read_as_it_was_written() {
        let setups = [
            SignatureSetup::default(),
            SignatureSetup {
                signer: "Ada \"A\" <Example> & co".to_owned(),
                title: "Head".to_owned(),
                email: "ada@example.com".to_owned(),
                instructions: "One\nTwo".to_owned(),
                comments: true,
                date: false,
            },
            SignatureSetup {
                instructions: String::new(),
                ..SignatureSetup::default()
            },
        ];
        for setup in setups {
            let xml = each_tag(NEW, MARK, |mut tag| {
                tag.set("id", "{1}");
                set_setup(&mut tag, &setup);
                Some(tag)
            });
            let xml = xml.replace("<x:Anchor>", "<x:Anchor> 3, 0, 7, 5, 6, 88, 13, 20");
            let name = "v:shape".to_owned();
            let found = Found::parse(&Child { name, xml }).unwrap();
            assert_eq!(found.line.setup, setup);
            assert!(found.line.is_own());
            let Anchor::TwoCell {
                from, to, follows, ..
            } = found.anchor
            else {
                panic!("from one cell to another");
            };
            assert_eq!((from.col, from.row), (3, 7));
            assert_eq!(from.row_off, 5 * EMU_PER_PIXEL);
            assert_eq!((to.col, to.col_off), (6, 88 * EMU_PER_PIXEL));
            assert_eq!(follows, Follows::Move);
        }
    }

    #[test]
    fn a_shape_that_only_has_the_word_is_no_line() {
        for xml in [
            "<v:shape id=\"_x0000_s1025\"><v:textbox>signatureline</v:textbox></v:shape>",
            "<v:shape id=\"_x0000_s1025\"><o:signatureline id=\"{1}\"/></v:shape>",
            "<v:shape id=\"_x0000_s1025\"><o:signatureline id=\"{1}\"/>\
             <x:ClientData><x:Anchor>1, 2</x:Anchor></x:ClientData></v:shape>",
        ] {
            let name = "v:shape".to_owned();
            assert!(
                Found::parse(&Child {
                    name,
                    xml: xml.to_owned()
                })
                .is_none()
            );
        }
    }
}
