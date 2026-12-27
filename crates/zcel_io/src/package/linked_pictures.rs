//! Linked pictures in the package: pictures of cells that follow them, as
//! the Camera and Paste > Linked Picture make them. Excel keeps each in
//! two places: the picture of the drawing part, which has the image drawn
//! last and names the cells in an extension of its own
//! (`a14:cameraTool`), and a shape of the sheet's legacy drawing, which
//! has the cells again, and the image, and is what the extension names by
//! its number. A save writes the shape anew for a picture that differs
//! from the file's, and takes it out with the picture; `drawings.rs`
//! writes the picture itself, with the number the shape was given.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use zcel_core::{Anchor, Book, Drawing, DrawingId, Picture, SheetId};

use super::controls::{NewShapes, Parts, VmlPart, follows, shape_id, stands_for, vml_anchor};
use super::drawings::copies::each_tag;
use super::drawings::{IMAGE_REL, dir_of, place_of, read_anchor, relationship_ids};
use super::{Doc, Rels, Tag, bytes_of, escape, malformed, rels_part};
use crate::Error;

/// The extension of a picture's properties that says it is linked.
const EXTENSION: &str = "{84589F7E-364E-4C9E-8A38-B11213B215E9}";
const A14_NS: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// The type of the shapes that show pictures.
const SHAPE_TYPE: &str = "<v:shapetype id=\"_x0000_t75\" coordsize=\"21600,21600\" o:spt=\"75\" \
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

/// What the anchor element of a picture says of the cells it shows: their
/// formula, and the number of its shape in the legacy drawing.
pub(super) fn camera(xml: &str) -> Option<(String, Option<u32>)> {
    let at = xml.find("cameraTool")?;
    let tag = Tag::parse(&format!("<{}", &xml[at..]))?;
    let cells = tag.get("cellRange").filter(|cells| !cells.is_empty())?;
    let number = tag.get("spid");
    let number = number.and_then(|n| n.strip_prefix("_x0000_s")?.parse().ok());
    Some((cells, number))
}

/// `xml`, the anchor element of a picture, saying that it shows the cells
/// `cells`, with the shape `number` in the legacy drawing.
pub(super) fn with_camera(xml: &str, cells: &str, number: u32) -> String {
    let set = |mut tag: Tag| {
        tag.set("cellRange", escape(cells));
        tag.set("spid", format!("_x0000_s{number}"));
        tag
    };
    if camera(xml).is_some() {
        return each_tag(xml, "cameraTool", |tag| Some(set(tag)));
    }
    let tag = set(Tag {
        name: "a14:cameraTool".to_owned(),
        attrs: vec![("xmlns:a14".to_owned(), A14_NS.to_owned())],
    });
    let list = format!(
        r#"<a:extLst><a:ext uri="{EXTENSION}">{}</a:ext></a:extLst>"#,
        tag.to_xml("")
    );
    let xml = xml.replacen(
        "<xdr:cNvPicPr/>",
        "<xdr:cNvPicPr><a:picLocks/></xdr:cNvPicPr>",
        1,
    );
    let Some(end) = xml.find("</xdr:cNvPicPr>") else {
        return xml;
    };
    let inner = format!("{}{list}{}", &xml[..end], &xml[end..]);
    format!(
        r#"<mc:AlternateContent xmlns:mc="{MC_NS}"><mc:Choice xmlns:a14="{A14_NS}" Requires="a14">{inner}</mc:Choice><mc:Fallback/></mc:AlternateContent>"#
    )
}

/// `xml` saying nothing of cells, for a picture linked to none any more.
pub(super) fn without_camera(xml: &str) -> String {
    let mut out = xml.to_owned();
    while let Some(at) = out.find("cameraTool") {
        let Some(start) = out[..at].rfind("<a:ext ") else {
            break;
        };
        let Some(end) = out[at..].find("</a:ext>") else {
            break;
        };
        out.replace_range(start..at + end + "</a:ext>".len(), "");
    }
    out.replace("<a:extLst></a:extLst>", "")
}

fn linked(book: &Book, sheet: SheetId) -> impl Iterator<Item = (&Drawing, &str, &Arc<Picture>)> {
    book.drawings(sheet)
        .filter_map(|d| Some((d, d.kind.pictured_cells()?, d.kind.image()?)))
}

/// Whether a book has any.
pub(super) fn any(book: &Book) -> bool {
    let has = |sheet| linked(book, sheet).next().is_some();
    book.sheet_ids().into_iter().any(has)
}

/// A linked picture as the file has it.
struct Kept {
    cells: String,
    name: String,
    hidden: bool,
    anchor: Anchor,
    image: Option<Vec<u8>>,
}

impl Kept {
    fn is(&self, (drawing, cells, image): (&Drawing, &str, &Arc<Picture>)) -> bool {
        let same_place = match (&self.anchor, &drawing.anchor) {
            // A size beside the corners is not in the legacy drawing.
            (
                Anchor::TwoCell {
                    from, to, follows, ..
                },
                Anchor::TwoCell {
                    from: f,
                    to: t,
                    follows: how,
                    ..
                },
            ) => (from, to, follows) == (f, t, how),
            (was, now) => was == now,
        };
        same_place
            && self.cells == cells
            && self.name == drawing.name
            && self.hidden == drawing.hidden
            && self.image.as_deref() == Some(&image.bytes[..])
    }
}

/// The linked pictures of the drawing part of the sheet in `part`, by the
/// number of their shape.
fn kept(out: &mut Parts<'_, '_>, part: &str, rels: &Rels) -> HashMap<u32, Kept> {
    let drawing = rels
        .all()
        .into_iter()
        .find(|r| r.kind.ends_with("/drawing") && !r.external)
        .map(|r| r.part(dir_of(part)));
    let Some(drawing) = drawing else {
        return HashMap::new();
    };
    let Some(doc) = out
        .text(&drawing)
        .filter(|xml| xml.contains("cameraTool"))
        .and_then(|xml| Doc::parse(&xml))
    else {
        return HashMap::new();
    };
    let rels = out.text(&rels_part(&drawing));
    let rels = rels.and_then(|xml| Rels::parse(&xml));
    let rels = rels.map_or_else(HashMap::new, |rels| rels.by_ids());
    let mut found = HashMap::new();
    for child in &doc.children {
        let Some((cells, Some(number))) = camera(&child.xml) else {
            continue;
        };
        let (name, _, anchor, _) = read_anchor(child, &mut |_| None, &mut |_| None);
        let mut hidden = false;
        each_tag(&child.xml, "cNvPr", |tag| {
            hidden |= matches!(tag.get("hidden").as_deref(), Some("1" | "true"));
            Some(tag)
        });
        let ids = relationship_ids(&child.xml);
        let image = ids.iter().filter_map(|id| rels.get(id));
        let image = image.filter(|rel| rel.kind == IMAGE_REL && !rel.external);
        let image = image.map(|rel| rel.part(dir_of(&drawing))).next();
        found.entry(number).or_insert(Kept {
            cells,
            name,
            hidden,
            anchor,
            image: image.and_then(|name| bytes_of(out.zip, &name).ok()),
        });
    }
    found
}

/// Writes the shapes of a sheet's linked pictures, once its form controls
/// and its objects are.
pub(super) fn write_sheet(
    out: &mut Parts<'_, '_>,
    part: &str,
    book: &Book,
    sheet: SheetId,
    numbers: &mut NewShapes,
) -> Result<(), Error> {
    let rels_name = rels_part(part);
    let mut rels = match out.text(&rels_name) {
        Some(xml) => Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?,
        None => Rels::empty(),
    };
    let was = kept(out, part, &rels);
    let wanted: Vec<_> = linked(book, sheet).collect();
    if was.is_empty() && wanted.is_empty() {
        return Ok(());
    }
    let sheet_xml = out.text(part).ok_or_else(|| malformed(part))?;
    let mut doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(part))?;
    let mut legacy = VmlPart::read(out, &doc, &rels, part);

    // The shape each has: that its element names, or of one made since the
    // file was read the shape an earlier save gave it.
    let mut free: HashSet<u32> = was.keys().copied().collect();
    let named = |d: &Drawing| {
        let (xml, _) = d.source.as_ref().filter(|_| d.carried.is_none())?;
        camera(xml)?.1
    };
    let mut has: HashMap<DrawingId, u32> = HashMap::new();
    for (drawing, ..) in &wanted {
        if let Some(number) = named(drawing).filter(|n| free.remove(n)) {
            has.insert(drawing.id, number);
        }
    }
    for item in &wanted {
        if named(item.0).is_none() {
            let number = free.iter().copied().filter(|n| was[n].is(*item)).min();
            if let Some(number) = number {
                free.remove(&number);
                has.insert(item.0.id, number);
            }
        }
    }
    // One the book never read as such, for want of its image, stays.
    for drawing in book.drawings(sheet).filter(|d| d.kind.image().is_none()) {
        if let Some(number) = named(drawing) {
            free.remove(&number);
        }
    }
    for number in free {
        legacy.remove(number, out);
    }

    let others: HashSet<u32> = book
        .drawings(sheet)
        .filter_map(|d| {
            let xml = &d.source.as_ref()?.0;
            stands_for(xml).or_else(|| camera(xml)?.1)
        })
        .chain(was.keys().copied())
        .chain(
            numbers
                .iter()
                .filter(|(k, _)| k.0 == sheet)
                .map(|(_, n)| *n),
        )
        .collect();
    for item @ (drawing, cells, image) in wanted {
        let number = has.get(&drawing.id).copied();
        if let Some(number) = number.filter(|n| legacy.holds(*n) && was[n].is(item)) {
            if named(drawing).is_none() {
                numbers.insert((sheet, drawing.id), number);
            }
            continue;
        }
        if let Some(number) = number {
            legacy.remove(number, out);
        }
        let number = number.unwrap_or_else(|| {
            legacy.number_apart(out);
            legacy.next_number(out, &others)
        });
        numbers.insert((sheet, drawing.id), number);
        let name = legacy.name(out);
        let target = image_part(out, image);
        let file = target.rsplit('/').next().unwrap_or(&target);
        let rid = legacy.rels.fresh_id();
        let folder = dir_of(&name);
        debug_assert!(folder.starts_with("xl/drawings"), "{folder}");
        legacy
            .rels
            .add(&rid, IMAGE_REL, &format!("../media/{file}"));
        let place = place_of(book, sheet, &drawing.anchor);
        legacy.add(shape(drawing, cells, number, &rid, place), Some(SHAPE_TYPE));
    }
    if !legacy.is_changed() {
        return Ok(());
    }
    legacy.write(out, &mut doc, &mut rels, part);
    out.changed.insert(part.to_owned(), doc.to_xml());
    out.changed.insert(rels_name, rels.to_xml());
    Ok(())
}

/// The part `picture` is in, a new one unless this save wrote it.
fn image_part(out: &mut Parts<'_, '_>, picture: &Arc<Picture>) -> String {
    if let Some((_, name)) = out.media.iter().find(|(p, _)| p == picture) {
        return name.clone();
    }
    let extension = picture.format.extension();
    let is_free = |n: &u32| {
        let stem = format!("xl/media/image{n}.");
        !out.taken.iter().any(|t| t.starts_with(&stem))
    };
    let number = (1..).find(is_free).expect("some number is free");
    let name = format!("xl/media/image{number}.{extension}");
    out.taken.insert(name.clone());
    if out.types.type_of(&name).is_none() {
        out.types.add_default(extension, picture.format.mime());
    }
    out.added.push((name.clone(), picture.bytes.to_vec()));
    out.media.push((picture.clone(), name.clone()));
    name
}

/// The shape of a linked picture, as Excel writes it.
fn shape(
    drawing: &Drawing,
    cells: &str,
    number: u32,
    rid: &str,
    ((x, y), (w, h)): ((i64, i64), (i64, i64)),
) -> String {
    let points = |emu: i64| emu as f64 / 12_700.;
    let (moves, sizes) = follows(&drawing.anchor);
    let anchor = vml_anchor(&drawing.anchor);
    // The two say what does not follow the cells.
    let mut fields = String::new();
    for (name, says) in [("MoveWithCells", !moves), ("SizeWithCells", !sizes)] {
        if says {
            fields += &format!("<x:{name}/>");
        }
    }
    if !anchor.is_empty() {
        fields += &format!("<x:Anchor>{anchor}</x:Anchor>");
    }
    for (name, is) in [
        ("PrintObject", drawing.rules.prints),
        ("Locked", drawing.rules.locked),
    ] {
        if !is {
            fields += &format!("<x:{name}>False</x:{name}>");
        }
    }
    let shown = if drawing.hidden { "hidden" } else { "visible" };
    format!(
        "<v:shape id=\"{id}\" o:spid=\"_x0000_s{number}\" type=\"#_x0000_t75\" \
         style=\"position:absolute;margin-left:{x:.2}pt;margin-top:{y:.2}pt;width:{w:.2}pt;\
         height:{h:.2}pt;z-index:1;visibility:{shown}\">\
         <v:imagedata o:relid=\"{rid}\" o:title=\"\"/>\
         <o:lock v:ext=\"edit\" aspectratio=\"f\"/>\
         <x:ClientData ObjectType=\"Pict\">{fields}<x:FmlaPict>{cells}</x:FmlaPict>\
         <x:CF>Pict</x:CF><x:Camera/></x:ClientData></v:shape>",
        id = shape_id(&drawing.name),
        x = points(x),
        y = points(y),
        w = points(w),
        h = points(h),
        cells = escape(cells),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = r#"<xdr:twoCellAnchor><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="P"/><xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr></xdr:pic></xdr:twoCellAnchor>"#;

    #[test]
    fn a_picture_names_its_cells_and_forgets_them() {
        assert_eq!(camera(PLAIN), None);
        let made = with_camera(PLAIN, "'R&D'!$A$1:$B$2", 1025);
        assert_eq!(
            camera(&made),
            Some(("'R&D'!$A$1:$B$2".to_owned(), Some(1025)))
        );
        let again = with_camera(&made, "Block", 2049);
        assert_eq!(camera(&again), Some(("Block".to_owned(), Some(2049))));
        assert_eq!(again.matches("cameraTool").count(), 1);
        let without = without_camera(&again);
        assert_eq!(camera(&without), None);
        assert!(without.contains("\"1\"/></xdr:cNvPicPr>"), "{without}");
        // One that may take another shape says nothing there.
        let bare = PLAIN.replace(
            r#"<xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr>"#,
            "<xdr:cNvPicPr/>",
        );
        let made = with_camera(&bare, "$A$1", 1025);
        assert_eq!(camera(&made), Some(("$A$1".to_owned(), Some(1025))));
    }
}
