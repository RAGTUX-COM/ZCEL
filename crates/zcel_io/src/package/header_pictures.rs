//! The pictures of headers and footers: a VML drawing of their own, which
//! `<legacyDrawingHF>` of the sheet names, with a shape for each section
//! called by the section (`LH`, `CFFIRST`). What the attributes of a
//! shape's `<v:imagedata>` say was read from files Excel 365 made with
//! `PageSetup`'s pictures.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use zcel_core::print::{HeaderPicture, HeaderPictureColor, HeaderSlot};
use zcel_core::{Book, Picture};
use zip::ZipArchive;

use super::drawings::{IMAGE_REL, image_in, relative};
use super::{
    CONTENT_TYPES, Child, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, WORKSHEET_ORDER,
    bytes_of, entry_names, escape, local, malformed, merge_children, parse_part, rels_part,
    required, rewrite_zip, sheet_entries, text, vml, zip_error,
};
use crate::Error;
use crate::archive::Archive;

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const VML_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
const VML_TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
/// VML's fractions count in parts of this many.
const PARTS: f64 = 65536.;

type Pictures = BTreeMap<HeaderSlot, HeaderPicture>;

/// Where the parts of a file are read from.
trait Parts {
    fn text(&mut self, part: &str) -> Option<String>;
    fn image(&mut self, part: &str) -> Option<Arc<Picture>>;
}

impl Parts for &Archive {
    fn text(&mut self, part: &str) -> Option<String> {
        self.read_entry(part).map(|xml| xml.to_string())
    }

    fn image(&mut self, part: &str) -> Option<Arc<Picture>> {
        image_in(self, part)
    }
}

struct Zip<'a, 'b>(&'a mut ZipArchive<Cursor<&'b [u8]>>);

impl Parts for Zip<'_, '_> {
    fn text(&mut self, part: &str) -> Option<String> {
        text(self.0, part)
    }

    fn image(&mut self, part: &str) -> Option<Arc<Picture>> {
        let bytes = bytes_of(self.0, part).ok()?;
        Picture::from_bytes(bytes, part.rsplit('.').next()).map(Arc::new)
    }
}

fn folder(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The relationship a sheet's `<legacyDrawingHF>` names.
fn named(doc: &Doc) -> Option<String> {
    let tag = Tag::parse(&doc.child("legacyDrawingHF")?.xml)?;
    let (_, id) = tag.attrs.iter().find(|(key, _)| local(key) == "id")?;
    Some(id.clone())
}

/// The pictures of the headers and footers of the sheet in `part`.
pub(crate) fn read(archive: &Archive, part: &str, doc: &Doc) -> Pictures {
    drawing_of(&mut { archive }, part, doc)
        .map(|d| d.pictures)
        .unwrap_or_default()
}

/// A sheet's drawing of its header pictures.
struct Drawing {
    part: String,
    /// The shapes that are none of the pictures read, as written.
    others: Vec<Child>,
    rels: Rels,
    pictures: Pictures,
}

fn drawing_of(parts: &mut dyn Parts, sheet: &str, doc: &Doc) -> Option<Drawing> {
    let id = named(doc)?;
    let own = Rels::parse(&parts.text(&rels_part(sheet))?)?;
    let part = own.by_id(&id).filter(|r| !r.external)?.part(folder(sheet));
    let shapes = vml::read(&parts.text(&part)?)?;
    let rels = parts
        .text(&rels_part(&part))
        .and_then(|xml| Rels::parse(&xml))
        .unwrap_or_else(Rels::empty);
    let mut pictures = Pictures::new();
    let mut others = Vec::new();
    for child in shapes.children {
        let image = |id: &str| {
            let rel = rels.by_id(id).filter(|r| !r.external)?;
            Some(rel.part(folder(&part)))
        };
        match shape(&child, |id| parts.image(&image(id)?)) {
            Some((slot, picture)) if !pictures.contains_key(&slot) => {
                pictures.insert(slot, picture);
            }
            _ if local(&child.name) == "shape" => others.push(child),
            _ => {}
        }
    }
    Some(Drawing {
        part,
        others,
        rels,
        pictures,
    })
}

/// The section and the picture a `<v:shape>` is.
fn shape(
    child: &Child,
    mut image: impl FnMut(&str) -> Option<Arc<Picture>>,
) -> Option<(HeaderSlot, HeaderPicture)> {
    if local(&child.name) != "shape" {
        return None;
    }
    let tag = Tag::parse(&child.xml)?;
    let slot = HeaderSlot::from_id(&tag.get("id")?)?;
    let inside = vml::children(&child.xml);
    let of = |name: &str| {
        let child = inside.iter().find(|c| local(&c.name) == name)?;
        Tag::parse(&child.xml)
    };
    let data = of("imagedata")?;
    let said = |name: &str| {
        let (_, value) = data.attrs.iter().find(|(key, _)| local(key) == name)?;
        Some(value.clone())
    };
    let picture = image(&said("relid").or_else(|| said("id"))?)?;
    let mut out = HeaderPicture::new(picture, super::unescape(&said("title").unwrap_or_default()));
    let part = |name: &str| said(name).and_then(|v| fraction(&v)).unwrap_or(0.);
    let crop = ["cropleft", "croptop", "cropright", "cropbottom"].map(part);
    // One cut away altogether has nothing to show.
    if crop[0] + crop[2] < 1. && crop[1] + crop[3] < 1. {
        out.crop = crop;
    }
    let style = tag.get("style").unwrap_or_default();
    if let Some(width) = length(&style, "width") {
        out.width = width;
    }
    if let Some(height) = length(&style, "height") {
        out.height = height;
    }
    let on = |name: &str| said(name).is_some_and(|v| v == "t" || v == "true");
    out.color = match (on("bilevel"), on("grayscale")) {
        (true, _) => HeaderPictureColor::BlackAndWhite,
        (_, true) => HeaderPictureColor::Grayscale,
        _ => HeaderPictureColor::Automatic,
    };
    let gain = said("gain").and_then(|v| fraction(&v)).unwrap_or(1.);
    out.contrast = if gain <= 1. {
        gain.max(0.) / 2.
    } else {
        1. - 0.5 / gain
    };
    out.brightness = (0.5 + part("blacklevel")).clamp(0., 1.);
    out.keeps_shape = !of("lock")
        .and_then(|t| t.get("aspectratio"))
        .is_some_and(|v| v == "f" || v == "false");
    Some((slot, out))
}

/// A share as VML writes one: `10924f` in parts of 65536, or a number.
fn fraction(text: &str) -> Option<f64> {
    let text = text.trim();
    let value = match text.strip_suffix('f') {
        Some(parts) => parts.parse::<f64>().ok()? / PARTS,
        None => text.parse().ok()?,
    };
    value.is_finite().then_some(value)
}

fn parts(share: f64) -> String {
    format!("{}f", (share * PARTS).round())
}

/// The points of a length a shape's style gives.
fn length(style: &str, name: &str) -> Option<f32> {
    let value = style.split(';').find_map(|rule| {
        let (key, value) = rule.split_once(':')?;
        (key.trim() == name).then(|| value.trim())
    })?;
    let unit = value.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    let number: f32 = value[..value.len() - unit.len()].trim().parse().ok()?;
    let points = match unit {
        "" | "px" => number * 0.75,
        "pt" => number,
        "in" => number * 72.,
        "pc" => number * 12.,
        "cm" => number * 72. / 2.54,
        "mm" => number * 72. / 25.4,
        _ => return None,
    };
    (points.is_finite() && points > 0.).then_some(points)
}

/// Excel's shape type of pictures, and what comes before it.
const HEAD: &str = r##"<o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="@"/></o:shapelayout><v:shapetype id="_x0000_t75" coordsize="21600,21600" o:spt="75" o:preferrelative="t" path="m@4@5l@4@11@9@11@9@5xe" filled="f" stroked="f"><v:stroke joinstyle="miter"/><v:formulas><v:f eqn="if lineDrawn pixelLineWidth 0"/><v:f eqn="sum @0 1 0"/><v:f eqn="sum 0 0 @1"/><v:f eqn="prod @2 1 2"/><v:f eqn="prod @3 21600 pixelWidth"/><v:f eqn="prod @3 21600 pixelHeight"/><v:f eqn="sum @0 0 1"/><v:f eqn="prod @6 1 2"/><v:f eqn="prod @7 21600 pixelWidth"/><v:f eqn="sum @8 21600 0"/><v:f eqn="prod @7 21600 pixelHeight"/><v:f eqn="sum @10 21600 0"/></v:formulas><v:path o:extrusionok="f" gradientshapeok="t" o:connecttype="rect"/><o:lock v:ext="edit" aspectratio="t"/></v:shapetype>"##;

/// The shape for the picture of a section, `number` from the first of the
/// sheet that is `sheet` from 1.
fn shape_xml(
    slot: HeaderSlot,
    picture: &HeaderPicture,
    rel: &str,
    sheet: usize,
    number: usize,
) -> String {
    let mut data = String::new();
    let mut say = |name: &str, value: String| data.push_str(&format!(r#" {name}="{value}""#));
    let [left, top, right, bottom] = picture.crop;
    for (name, share) in [
        ("croptop", top),
        ("cropbottom", bottom),
        ("cropleft", left),
        ("cropright", right),
    ] {
        if share != 0. {
            say(name, parts(share));
        }
    }
    if picture.contrast != 0.5 {
        let gain = if picture.contrast <= 0.5 {
            2. * picture.contrast
        } else {
            0.5 / (1. - picture.contrast).max(1e-3)
        };
        say("gain", parts(gain));
    }
    if picture.brightness != 0.5 {
        say("blacklevel", parts(picture.brightness - 0.5));
    }
    if picture.color != HeaderPictureColor::Automatic {
        say("grayscale", "t".to_owned());
    }
    if picture.color == HeaderPictureColor::BlackAndWhite {
        say("bilevel", "t".to_owned());
    }
    let shape = if picture.keeps_shape {
        ""
    } else {
        r#" aspectratio="f""#
    };
    format!(
        r##"<v:shape id="{}" o:spid="_x0000_s{}" type="#_x0000_t75" style="position:absolute;margin-left:0;margin-top:0;width:{}pt;height:{}pt;z-index:{number}"><v:imagedata o:relid="{}" o:title="{}"{data}/><o:lock v:ext="edit" rotation="t"{shape}/></v:shape>"##,
        slot.id(),
        sheet * 1024 + number,
        zcel_core::format_general(f64::from(picture.width)),
        zcel_core::format_general(f64::from(picture.height)),
        escape(rel),
        escape(&picture.name),
    )
}

/// `package` with the pictures of the headers and footers of `book`'s
/// worksheets. Those of a sheet that did not change stay as the file has
/// them, and so do shapes zcel cannot read.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let names = entry_names(&mut zip)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    let mut types: Option<Types> = None;
    // Parts nothing may name any more.
    let mut left: HashSet<String> = HashSet::new();
    let sheets = sheet_entries(&workbook, &rels);
    for (index, (entry, sheet)) in sheets.iter().zip(book.sheet_ids()).enumerate() {
        let hf = &book.page_setup(sheet).header_footer;
        let xml = required(&mut zip, &entry.part)?;
        // The pictures went with the last of the headers' text, and no new
        // ones come without any; those of a file that had none stay.
        let shown = hf.has_text() || xml.contains("legacyDrawingHF");
        let wanted = shown.then_some(&hf.pictures).filter(|p| !p.is_empty());
        if wanted.is_none() && !xml.contains("legacyDrawingHF") {
            continue;
        }
        let doc = Doc::parse(&xml).ok_or_else(|| malformed(&entry.part))?;
        if local(&doc.root.name) != "worksheet" {
            continue;
        }
        let old_id = named(&doc);
        let old = drawing_of(&mut Zip(&mut zip), &entry.part, &doc);
        // One that cannot be read is left alone.
        if old_id.is_some() && old.is_none() {
            continue;
        }
        let none = Pictures::new();
        let wanted = wanted.unwrap_or(&none);
        if old.as_ref().map_or(&none, |d| &d.pictures) == wanted {
            continue;
        }
        let dir = folder(&entry.part);
        let rels_name = rels_part(&entry.part);
        let there = text(&mut zip, &rels_name);
        let mut own = there
            .as_deref()
            .and_then(Rels::parse)
            .unwrap_or_else(Rels::empty);
        let free = |start: &str, added: &[(String, Vec<u8>)]| {
            let taken = |stem: &str| {
                let mut all = names.iter().chain(added.iter().map(|(n, _)| n));
                all.any(|n| n.strip_prefix(stem).is_some_and(|r| r.starts_with('.')))
            };
            (1u32..)
                .map(|n| format!("{start}{n}"))
                .find(|stem| !taken(stem))
                .expect("some number is free")
        };
        let mut had = true;
        let (part, others, old_rels) = match old {
            Some(old) => (old.part, old.others, old.rels),
            None => {
                had = false;
                let part = format!("{}.vml", free("xl/drawings/vmlDrawing", &added));
                (part, Vec::new(), Rels::empty())
            }
        };
        // The images of the shapes kept, and those of the new ones.
        let kept: String = others.iter().map(|c| c.xml.as_str()).collect();
        let mut images = old_rels;
        let gone = |r: &super::Rel| !kept.contains(&format!("\"{}\"", r.id));
        for rel in images.all().iter().filter(|r| gone(r) && !r.external) {
            left.insert(rel.part(folder(&part)));
        }
        images.remove(gone);
        let mut shapes = String::new();
        for (i, (&slot, picture)) in wanted.iter().enumerate() {
            let bytes = &picture.picture.bytes;
            let same = names
                .iter()
                .filter(|n| n.starts_with("xl/media/"))
                .find(|n| {
                    // Only those as long are read, not all there are for
                    // each picture of each sheet.
                    let long = zip.by_name(n).map(|entry| entry.size());
                    long.is_ok_and(|long| long == bytes.len() as u64)
                        && bytes_of(&mut zip, n).is_ok_and(|b| b[..] == bytes[..])
                })
                .cloned()
                .or_else(|| {
                    let made = added.iter().find(|(_, b)| b[..] == bytes[..]);
                    made.map(|(n, _)| n.clone())
                });
            let image = match same {
                Some(image) => image,
                None => {
                    let extension = picture.picture.format.extension();
                    let image = format!("{}.{extension}", free("xl/media/image", &added));
                    let types = types_of(&mut types, &mut zip)?;
                    if types.type_of(&image).is_none() {
                        types.add_default(extension, picture.picture.format.mime());
                    }
                    added.push((image.clone(), bytes.to_vec()));
                    image
                }
            };
            let target = relative(folder(&part), &image);
            let known = images.all().into_iter().find(|r| r.target == target);
            let id = known.map_or_else(
                || {
                    let id = images.fresh_id();
                    images.add(&id, IMAGE_REL, &target);
                    id
                },
                |r| r.id,
            );
            let number = others.len() + i + 1;
            shapes.push_str(&shape_xml(slot, picture, &id, index + 1, number));
        }
        let empty = shapes.is_empty() && kept.is_empty();
        let mut element = Vec::new();
        if empty {
            own.remove(|r| Some(&r.id) == old_id.as_ref());
            left.extend([rels_part(&part), part]);
        } else {
            let head = HEAD.replace("data=\"@\"", &format!("data=\"{}\"", index + 1));
            let drawing = format!(
                r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel">{head}{kept}{shapes}</xml>"#
            );
            let id = old_id.unwrap_or_else(|| {
                let id = own.fresh_id();
                own.add(&id, VML_REL, &relative(dir, &part));
                id
            });
            element.push(format!(
                r#"<legacyDrawingHF xmlns:r="{R_NS}" r:id="{}"/>"#,
                escape(&id)
            ));
            let types = types_of(&mut types, &mut zip)?;
            if types.type_of(&part).is_none() {
                types.add_default("vml", VML_TYPE);
            }
            for (name, body) in [(rels_part(&part), images.to_xml()), (part, drawing)] {
                if had && names.contains(&name) {
                    replaced.insert(name, body.into_bytes());
                } else {
                    added.push((name, body.into_bytes()));
                }
            }
        }
        let replace = BTreeMap::from([("legacyDrawingHF", element)]);
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(entry.part.clone(), xml.into_bytes());
        match there {
            Some(_) => {
                replaced.insert(rels_name, own.to_xml().into_bytes());
            }
            None => added.push((rels_name, own.to_xml().into_bytes())),
        }
    }
    if replaced.is_empty() {
        return Ok(package);
    }
    super::background::keep_named(&mut zip, &names, &replaced, &added, &mut left);
    if let Some(types) = &types {
        replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &left, added)
}

/// The package's content types, read when they are first asked for.
fn types_of<'a>(
    types: &'a mut Option<Types>,
    zip: &mut ZipArchive<Cursor<&[u8]>>,
) -> Result<&'a mut Types, Error> {
    if types.is_none() {
        let xml = required(zip, CONTENT_TYPES)?;
        *types = Some(Types::parse(&xml).ok_or_else(|| malformed(CONTENT_TYPES))?);
    }
    types.as_mut().ok_or_else(|| malformed(CONTENT_TYPES))
}
