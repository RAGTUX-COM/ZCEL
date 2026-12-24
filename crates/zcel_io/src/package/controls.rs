//! Form controls in the package. Excel keeps each in four places: an
//! element of the sheet with its anchor, a `ctrlProp` part with its state
//! and its cells, a shape of the sheet's legacy drawing with all of that
//! again, and a hidden stand-in in the drawing part, which has its text.
//! Reading takes the state from the second and the looks from the last. A
//! save patches the first three where the book differs from them, takes
//! out the controls deleted, and writes all anew for one they lack (on a
//! copy of a sheet); `drawings.rs` sees to the stand-ins.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Cursor;

use zip::ZipArchive;

use zcel_core::control::{Checked, Control, ControlKind, Picks};
use zcel_core::shape::Fill;
use zcel_core::shape::color::ColorBase;
use zcel_core::shape::text::{TextAlign, TextAnchor, TextBody};
use zcel_core::{
    Anchor, Book, Drawing, DrawingId, DrawingKind, EMU_PER_PIXEL, Follows, LoadedDrawing, SheetId,
};

use super::{
    CONTENT_TYPES, Child, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, WORKSHEET_ORDER, Zip,
    children, escape, inner_text, local, malformed, rels_part, required, resolve, rewrite_zip,
    sheet_entries, split_element, text, vml, zip_error,
};
use crate::Error;
use crate::archive::Archive;

const CONTROL_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/ctrlProp";
const CONTROL_TYPE: &str = "application/vnd.ms-excel.controlproperties+xml";
const VML_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
const VML_TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const X14_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XDR_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

// ---- Reading -----------------------------------------------------------

/// The controls of the sheet in `part`, by the number of their shape,
/// each without its looks, and its alternative text, which Excel reads
/// here and not from the drawing.
pub(super) fn read(
    archive: &Archive,
    part: &str,
    rels: &Rels,
) -> HashMap<u32, (Control, Option<String>)> {
    if !rels.all().iter().any(|r| r.kind == CONTROL_REL) {
        return HashMap::new();
    }
    let Some(sheet) = archive.read_entry(part) else {
        return HashMap::new();
    };
    // They are at the end of the sheet, after all of its cells.
    let list = sheet
        .rfind("<controls")
        .and_then(|start| {
            let end = sheet[start..].find("</controls>")? + start + "</controls>".len();
            Some(items(&sheet[start..end]))
        })
        .unwrap_or_default();
    list.iter()
        .filter_map(|item| {
            let entry = Entry::parse(item)?;
            let rel = rels.by_id(&entry.rid).filter(|r| !r.external)?;
            let xml = archive.read_entry(&rel.part(dir_of(part)))?;
            let mut control = read_props(&Doc::parse(&xml)?)?;
            control.prints = entry.prints;
            Some((entry.shape, (control, entry.alt)))
        })
        .collect()
}

fn dir_of(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The pictures other programs left of their objects in a sheet, documents
/// (`oleObject`) and controls (ActiveX), by the number of the shape that
/// stands for each: the part each is in. `sheet` is the sheet's part.
pub(super) fn previews(archive: &Archive, sheet: &str, rels: &Rels) -> HashMap<u32, String> {
    // Only a sheet with an image has any, and most have none.
    if !rels.all().iter().any(|r| r.kind.ends_with("/image")) {
        return HashMap::new();
    }
    let Some(xml) = archive.read_entry(sheet) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for (list, item, look) in [
        ("oleObjects", "<oleObject ", "<objectPr "),
        ("controls", "<control ", "<controlPr "),
    ] {
        let Some(from) = xml.rfind(&format!("<{list}")) else {
            continue;
        };
        let to = xml[from..]
            .find(&format!("</{list}>"))
            .map_or(xml.len(), |end| from + end);
        for item in xml[from..to].split(item).skip(1) {
            // Its own picture, and not the next one's: each begins anew.
            let found = Tag::parse(&format!("<o {item}")).and_then(|tag| {
                let shape = tag.get("shapeId")?.parse().ok()?;
                let look = Tag::parse(&item[item.find(look)?..])?;
                let rel = rels.by_id(&look.get("r:id")?)?;
                let is_image = !rel.external && rel.kind.ends_with("/image");
                is_image.then(|| (shape, rel.part(dir_of(sheet))))
            });
            if let Some((shape, part)) = found {
                out.entry(shape).or_insert(part);
            }
        }
    }
    out
}

/// The elements of a `controls` element: each a control, or one wrapped
/// with a fallback.
fn items(controls: &str) -> Vec<String> {
    // Its prefixes are declared further out, which the reader lets pass.
    children(controls).into_iter().map(|c| c.xml).collect()
}

/// What a sheet says of one control.
struct Entry {
    /// The number of its shape.
    shape: u32,
    rid: String,
    prints: bool,
    alt: Option<String>,
}

impl Entry {
    fn parse(item: &str) -> Option<Self> {
        let start = item.find("<control ")?;
        let tag = Tag::parse(&item[start..])?;
        let look = item
            .find("<controlPr")
            .and_then(|at| Tag::parse(&item[at..]));
        Some(Self {
            shape: tag.get("shapeId")?.parse().ok()?,
            rid: tag.get("r:id")?,
            alt: look
                .as_ref()
                .and_then(|t| t.get("altText"))
                .filter(|alt| !alt.is_empty()),
            prints: look
                .and_then(|t| t.get("print"))
                .is_none_or(|v| v != "0" && v != "false"),
        })
    }
}

fn read_props(props: &Doc) -> Option<Control> {
    let tag = &props.root;
    let kind = match tag.get("objectType")?.as_str() {
        "Button" => ControlKind::Button,
        "CheckBox" => ControlKind::Check,
        "Radio" => ControlKind::Option,
        "GBox" => ControlKind::GroupBox,
        "Label" => ControlKind::Label,
        "List" => ControlKind::List,
        "Drop" => ControlKind::Drop,
        "Spin" => ControlKind::Spin,
        "Scroll" => ControlKind::Scroll,
        _ => return None,
    };
    let number = |key: &str, or: i32| {
        tag.get(key)
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(or)
    };
    let yes = |key: &str| tag.get(key).is_some_and(|v| v == "1" || v == "true");
    let is_list = matches!(kind, ControlKind::List | ControlKind::Drop);
    let mut picked: Vec<i32> = tag
        .get("multiSel")
        .unwrap_or_default()
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    picked.sort_unstable();
    let plain = Control::new(kind);
    Some(Control {
        link: tag.get("fmlaLink").filter(|f| !f.is_empty()),
        range: tag.get("fmlaRange").filter(|f| !f.is_empty()),
        items: props
            .child("itemLst")
            .map(|list| children(&list.xml))
            .unwrap_or_default()
            .iter()
            .filter_map(|item| Tag::parse(&item.xml)?.get("val"))
            .collect(),
        checked: match tag.get("checked").as_deref() {
            Some("Checked") => Checked::On,
            Some("Mixed") => Checked::Mixed,
            _ => Checked::Off,
        },
        value: if is_list {
            number("sel", 0)
        } else {
            number("val", 0)
        },
        picked,
        picks: match tag.get("seltype").as_deref() {
            Some("multi") => Picks::Multi,
            Some("extended") => Picks::Extended,
            _ => Picks::Single,
        },
        top: if is_list { number("val", 0) } else { 0 },
        min: number("min", plain.min),
        max: number("max", plain.max),
        step: number("inc", plain.step),
        page: number("page", plain.page),
        lines: number("dropLines", plain.lines),
        across: yes("horiz"),
        shaded: !yes("noThreeD") && !yes("noThreeD2"),
        ..plain
    })
}

/// The numbers of the shapes on each sheet that show the picture their
/// object left.
pub(crate) fn previewed(
    drawings: &HashMap<String, Vec<LoadedDrawing>>,
) -> HashMap<String, HashSet<u32>> {
    let shown = |of: &[LoadedDrawing]| {
        of.iter()
            .filter(|d| matches!(d.kind, DrawingKind::Embedded(_)))
            .filter_map(|d| stands_for(&d.xml))
            .collect()
    };
    drawings
        .iter()
        .map(|(sheet, of)| (sheet.clone(), shown(of)))
        .collect()
}

/// The number of the shape a drawing's element stands in for.
pub(super) fn stands_for(xml: &str) -> Option<u32> {
    let at = xml.find("compatExt")?;
    let tag = Tag::parse(&format!("<{}", &xml[at..]))?;
    tag.get("spid")?.trim_start_matches("_x0000_s").parse().ok()
}

// ---- Writing -----------------------------------------------------------

/// `package` with each sheet's controls as the book has them, and the
/// numbers given to the shapes of the ones written anew. Runs before the
/// drawings are written, while the drawing part still says which controls
/// the file had.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<(Vec<u8>, NewShapes), Error> {
    let mut numbers = NewShapes::new();
    let sheets = book.sheet_ids();
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let has_parts = zip
        .file_names()
        .filter_map(Result::ok)
        .any(|n| n.starts_with("xl/ctrlProps/"));
    if !has_parts && sheets.iter().all(|&s| controls(book, s).next().is_none()) {
        return Ok((package, numbers));
    }
    let workbook = Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let taken: HashSet<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .collect();
    let mut out = Parts {
        zip: &mut zip,
        types,
        taken,
        changed: HashMap::new(),
        removed: HashSet::new(),
    };
    for (entry, &sheet) in sheet_entries(&workbook, &rels).iter().zip(&sheets) {
        if entry.kind.ends_with("/worksheet") {
            write_sheet(&mut out, &entry.part, book, sheet, &mut numbers)?;
        }
    }
    let Parts {
        types,
        mut changed,
        removed,
        taken,
        ..
    } = out;
    if changed.is_empty() && removed.is_empty() {
        return Ok((package, numbers));
    }
    changed.insert(CONTENT_TYPES.to_owned(), types.to_xml());
    let (mut replaced, mut added) = (HashMap::new(), Vec::new());
    for (name, xml) in changed {
        if taken.contains(&name) {
            replaced.insert(name, xml.into_bytes());
        } else {
            added.push((name, xml.into_bytes()));
        }
    }
    added.sort();
    let bytes = rewrite_zip(&mut zip, replaced, &removed, added)?;
    Ok((bytes, numbers))
}

/// The shape numbers of controls written anew.
pub(crate) type NewShapes = HashMap<(SheetId, DrawingId), u32>;

/// The package being written.
struct Parts<'z, 'b> {
    zip: &'z mut Zip<'b>,
    types: Types,
    /// The parts the package came with.
    taken: HashSet<String>,
    /// Parts written, by name.
    changed: HashMap<String, String>,
    removed: HashSet<String>,
}

impl Parts<'_, '_> {
    fn text(&mut self, name: &str) -> Option<String> {
        match self.changed.get(name) {
            Some(xml) => Some(xml.clone()),
            None => text(self.zip, name),
        }
    }

    /// `stem`, a number no part has, and `extension`.
    fn fresh(&self, stem: &str, extension: &str) -> String {
        (1..)
            .map(|n| format!("{stem}{n}.{extension}"))
            .find(|name| !self.taken.contains(name) && !self.changed.contains_key(name))
            .expect("some number is free")
    }

    /// The first block of shape numbers no legacy drawing has claimed.
    fn free_block(&mut self) -> u32 {
        let names: BTreeSet<String> = self
            .taken
            .iter()
            .chain(self.changed.keys())
            .filter(|n| n.ends_with(".vml"))
            .cloned()
            .collect();
        let used = names.iter().filter_map(|n| self.text(n)).flat_map(|xml| {
            let claimed: Vec<u32> = xml
                .split("idmap")
                .skip(1)
                .filter_map(|rest| rest.split("data=\"").nth(1)?.split('"').next())
                .flat_map(|data| data.split(','))
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            claimed
        });
        used.max().unwrap_or(0) + 1
    }
}

fn controls(book: &Book, sheet: SheetId) -> impl Iterator<Item = &Drawing> {
    book.drawings(sheet)
        .filter(|d| matches!(d.kind, DrawingKind::Control(_)))
}

fn write_sheet(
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
    let mut wanted: Vec<&Drawing> = controls(book, sheet).collect();
    let has = rels.all().iter().any(|r| r.kind == CONTROL_REL);
    if !has && wanted.is_empty() {
        return Ok(());
    }
    let sheet_xml = out.text(part).ok_or_else(|| malformed(part))?;
    let mut doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(part))?;
    // The controls the file's drawing part stands in for: one of those the
    // book no longer has was deleted, any other it never read.
    let stood_for: HashSet<u32> = rels
        .all()
        .iter()
        .find(|r| r.kind.ends_with("/drawing") && !r.external)
        .map(|r| r.part(dir_of(part)))
        .and_then(|name| Doc::parse(&out.text(&name)?))
        .map(|d| {
            d.children
                .iter()
                .filter_map(|c| stands_for(&c.xml))
                .collect()
        })
        .unwrap_or_default();
    let legacy = doc
        .child("legacyDrawing")
        .and_then(|c| Tag::parse(&c.xml)?.get("r:id"))
        .and_then(|id| rels.by_id(&id))
        .map(|r| resolve(dir_of(part), &r.target));
    let mut shapes = legacy
        .as_deref()
        .and_then(|name| vml::read(&out.text(name)?));
    let place = doc
        .children
        .iter()
        .position(|c| c.xml.contains("<controls"));
    let list = place.map(|at| doc.children[at].xml.clone());
    let bounds = list.as_deref().and_then(|xml| {
        let start = xml.find("<controls")?;
        let end = xml[start..].find("</controls>")? + start + "</controls>".len();
        Some((start, end))
    });
    let old = match (&list, bounds) {
        (Some(xml), Some((start, end))) => items(&xml[start..end]),
        _ => Vec::new(),
    };

    let (mut kept, mut changed) = (Vec::new(), false);
    for item in old {
        let Some(entry) = Entry::parse(&item) else {
            kept.push(item);
            continue;
        };
        let found = wanted
            .iter()
            .position(|d| {
                d.source.as_ref().and_then(|(xml, _)| stands_for(xml)) == Some(entry.shape)
            })
            .map(|at| wanted.remove(at));
        let props = rels.by_id(&entry.rid).map(|r| r.part(dir_of(part)));
        match found {
            Some(drawing) => {
                let Some(now) = book.control(sheet, drawing.id) else {
                    kept.push(item);
                    continue;
                };
                // The state in its own part, and again in the shape.
                let was = props.and_then(|name| {
                    let mut doc = Doc::parse(&out.text(&name)?)?;
                    let was = read_props(&doc)?;
                    if set_props(&mut doc.root, &now, Some(&was)) {
                        out.changed.insert(name, doc.to_xml());
                    }
                    Some(was)
                });
                let new = moved(&item, drawing, &now);
                let is_moved = new != item;
                changed |= is_moved;
                kept.push(new);
                if let Some(shapes) = &mut shapes {
                    for shape in &mut shapes.children {
                        if shape_number(&shape.xml) == Some(entry.shape) {
                            let data = Data {
                                now: &now,
                                was: was.as_ref(),
                                anchor: is_moved.then_some(&drawing.anchor),
                                first: book.starts_option_group(sheet, drawing.id),
                            };
                            if let Some(xml) = with_data(&shape.xml, &data) {
                                shape.xml = xml;
                            }
                        }
                    }
                }
            }
            None if stood_for.contains(&entry.shape) => {
                changed = true;
                rels.remove(|r| r.id == entry.rid);
                if let Some(name) = props {
                    out.types.remove_part(&name);
                    out.changed.remove(&name);
                    out.removed.insert(name);
                }
                if let Some(shapes) = &mut shapes {
                    shapes
                        .children
                        .retain(|s| shape_number(&s.xml) != Some(entry.shape));
                }
            }
            None => kept.push(item),
        }
    }

    // Controls the sheet has no element for: a copy's, or ones deleted,
    // saved without and then put back.
    let mut new_legacy = None;
    if !wanted.is_empty() {
        changed = true;
        let mut next = shapes
            .iter()
            .flat_map(|d| &d.children)
            .filter_map(|s| shape_number(&s.xml))
            .chain(stood_for.iter().copied())
            .max();
        let mut drawing = match shapes.take() {
            Some(doc) => doc,
            None => {
                let block = out.free_block();
                next = Some(block * 1024);
                new_drawing(block)
            }
        };
        if !drawing
            .children_named("shapetype")
            .any(|t| t.xml.contains("_x0000_t201"))
        {
            let at = drawing
                .children
                .iter()
                .take_while(|c| local(&c.name) == "shapelayout")
                .count();
            drawing.children.insert(at, shape_type());
        }
        let mut next = next.unwrap_or(1024);
        for drawn in wanted {
            let Some(now) = book.control(sheet, drawn.id) else {
                continue;
            };
            next += 1;
            numbers.insert((sheet, drawn.id), next);
            let name = out.fresh("xl/ctrlProps/ctrlProp", "xml");
            let mut tag = Tag {
                name: "formControlPr".to_owned(),
                attrs: vec![
                    ("xmlns".to_owned(), X14_NS.to_owned()),
                    ("objectType".to_owned(), object_type(now.kind).to_owned()),
                ],
            };
            let first = book.starts_option_group(sheet, drawn.id);
            if first {
                tag.set("firstButton", "1");
            }
            set_props(&mut tag, &now, None);
            let own: String = now
                .items
                .iter()
                .map(|i| format!("<item val=\"{}\"/>", escape(i)))
                .collect();
            let inner = match own.as_str() {
                "" => String::new(),
                own => format!("<itemLst>{own}</itemLst>"),
            };
            out.changed.insert(
                name.clone(),
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}",
                    tag.to_xml(&inner)
                ),
            );
            out.types.add_override(&name, CONTROL_TYPE);
            let rid = rels.fresh_id();
            let file = name.rsplit('/').next().unwrap_or(&name);
            rels.add(&rid, CONTROL_REL, &format!("../ctrlProps/{file}"));
            kept.push(new_item(drawn, &now, next, &rid));
            drawing.children.push(Child {
                name: "v:shape".to_owned(),
                xml: new_shape(drawn, &now, next, first),
            });
        }
        if let Some(layout) = drawing
            .children
            .iter_mut()
            .find(|c| local(&c.name) == "shapelayout")
        {
            layout.xml = vml::with_blocks(&layout.xml, &BTreeSet::from([next / 1024]));
        }
        shapes = Some(drawing);
        if legacy.is_none() {
            let name = out.fresh("xl/drawings/vmlDrawing", "vml");
            if out.types.type_of(&name).is_none() {
                out.types.add_default("vml", VML_TYPE);
            }
            let rid = rels.fresh_id();
            let file = name.rsplit('/').next().unwrap_or(&name);
            rels.add(&rid, VML_REL, &format!("../drawings/{file}"));
            insert(
                &mut doc,
                "legacyDrawing",
                format!(r#"<legacyDrawing xmlns:r="{R_NS}" r:id="{rid}"/>"#),
            );
            new_legacy = Some(name);
        }
    }

    if let (Some(shapes), Some(name)) = (shapes, legacy.or(new_legacy)) {
        let xml = shapes.to_xml();
        if out.text(&name).as_deref() != Some(xml.as_str()) {
            out.changed.insert(name, xml);
        }
    }
    if !changed {
        return Ok(());
    }
    let body: String = kept.concat();
    // Where the list is now, the legacy drawing perhaps put in before it.
    let place = doc
        .children
        .iter()
        .position(|c| c.xml.contains("<controls"));
    match (place, bounds) {
        (Some(at), Some(_)) if kept.is_empty() => {
            doc.children.remove(at);
        }
        (Some(at), Some((start, end))) => {
            let child = &mut doc.children[at];
            let open = child.xml[start..].find('>').map_or(end, |e| start + e + 1);
            child
                .xml
                .replace_range(open..end - "</controls>".len(), &body);
        }
        _ => insert(
            &mut doc,
            "controls",
            format!(
                "<mc:AlternateContent xmlns:mc=\"{MC_NS}\"><mc:Choice Requires=\"x14\" \
                 xmlns:x14=\"{X14_NS}\"><controls>{body}</controls></mc:Choice>\
                 </mc:AlternateContent>"
            ),
        ),
    }
    out.changed.insert(part.to_owned(), doc.to_xml());
    out.changed.insert(rels_name, rels.to_xml());
    Ok(())
}

/// Puts `xml` in a sheet where its element `name` goes.
fn insert(sheet: &mut Doc, name: &str, xml: String) {
    let order = |name: &str| WORKSHEET_ORDER.iter().position(|n| *n == local(name));
    let place = order(name);
    let at = sheet
        .children
        .iter()
        .position(|c| order(&c.name) > place)
        .unwrap_or(sheet.children.len());
    let name = name.to_owned();
    sheet.children.insert(at, Child { name, xml });
}

/// The number of a VML shape.
fn shape_number(xml: &str) -> Option<u32> {
    let tag = Tag::parse(xml)?;
    if local(&tag.name) != "shape" {
        return None;
    }
    [tag.get("o:spid"), tag.get("id")]
        .into_iter()
        .flatten()
        .find_map(|id| id.strip_prefix("_x0000_s")?.parse().ok())
}

fn object_type(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Button => "Button",
        ControlKind::Check => "CheckBox",
        ControlKind::Option => "Radio",
        ControlKind::GroupBox => "GBox",
        ControlKind::Label => "Label",
        ControlKind::List => "List",
        ControlKind::Drop => "Drop",
        ControlKind::Spin => "Spin",
        ControlKind::Scroll => "Scroll",
    }
}

/// What differs between a control and what a part says of it, by the
/// names `ctrlProp` parts and VML have for it, each with its value; `None`
/// for one that is left out. Everything that is not the default for one
/// that is new.
fn differences(
    now: &Control,
    was: Option<&Control>,
) -> Vec<(&'static str, &'static str, Option<String>)> {
    let plain = Control::new(now.kind);
    let base = was.unwrap_or(&plain);
    let is_bar = matches!(now.kind, ControlKind::Spin | ControlKind::Scroll);
    let is_list = matches!(now.kind, ControlKind::List | ControlKind::Drop);
    let mut out = Vec::new();
    let mut put = |attribute, element, value: Option<String>, differs: bool| {
        if differs {
            out.push((attribute, element, value));
        }
    };
    let number = |n: i32| Some(n.to_string());
    if matches!(now.kind, ControlKind::Check | ControlKind::Option) {
        let value = match now.checked {
            Checked::Off => None,
            Checked::On => Some("1".to_owned()),
            Checked::Mixed => Some("2".to_owned()),
        };
        put("checked", "Checked", value, now.checked != base.checked);
    }
    put(
        "fmlaLink",
        "FmlaLink",
        now.link.clone(),
        now.link != base.link,
    );
    put(
        "fmlaRange",
        "FmlaRange",
        now.range.clone(),
        now.range != base.range,
    );
    let fresh = was.is_none();
    if is_bar {
        put(
            "val",
            "Val",
            number(now.value),
            fresh || now.value != base.value,
        );
        put("min", "Min", number(now.min), fresh || now.min != base.min);
        put("max", "Max", number(now.max), fresh || now.max != base.max);
        put(
            "inc",
            "Inc",
            number(now.step),
            fresh || now.step != base.step,
        );
        put(
            "page",
            "Page",
            number(now.page),
            fresh || now.page != base.page,
        );
        put(
            "horiz",
            "Horiz",
            now.across.then(String::new),
            now.across != base.across,
        );
    }
    if is_list {
        let single = now.picks == Picks::Single;
        put("val", "Val", number(now.top), fresh || now.top != base.top);
        // One that takes several says which in another place.
        let (sel, before) = if single {
            (now.value, base.value)
        } else {
            (
                0,
                if base.picks == Picks::Single {
                    base.value
                } else {
                    0
                },
            )
        };
        put("sel", "Sel", number(sel), fresh || sel != before);
        let (attribute, element) = match now.picks {
            Picks::Single => ("single", "Single"),
            Picks::Multi => ("multi", "Multi"),
            Picks::Extended => ("extended", "Extend"),
        };
        if fresh || now.picks != base.picks {
            // The two say it in different words.
            put("seltype", "", (!single).then(|| attribute.to_owned()), true);
            put("", "SelType", Some(element.to_owned()), true);
        }
        let picked = now.picked.iter().rev().map(i32::to_string);
        put(
            "multiSel",
            "MultiSel",
            (!single && !now.picked.is_empty()).then(|| picked.collect::<Vec<_>>().join(", ")),
            now.picked != base.picked || now.picks != base.picks,
        );
        if now.kind == ControlKind::Drop {
            if fresh {
                put("dropStyle", "", Some("combo".to_owned()), true);
                put("", "DropStyle", Some("Combo".to_owned()), true);
            }
            put(
                "dropLines",
                "DropLines",
                number(now.lines),
                fresh || now.lines != base.lines,
            );
        }
    }
    let flat = (!now.shaded).then(String::new);
    if matches!(now.kind, ControlKind::List | ControlKind::Drop) {
        put(
            "noThreeD",
            "NoThreeD2",
            flat,
            now.shaded != base.shaded || fresh,
        );
    } else if !matches!(
        now.kind,
        ControlKind::Button | ControlKind::Label | ControlKind::Spin | ControlKind::Scroll
    ) {
        put(
            "noThreeD",
            "NoThreeD",
            flat,
            now.shaded != base.shaded || fresh,
        );
    }
    out
}

/// Sets what differs on the root of a `ctrlProp` part. Says whether
/// anything did.
fn set_props(tag: &mut Tag, now: &Control, was: Option<&Control>) -> bool {
    let changes = differences(now, was);
    let mut any = false;
    for (attribute, _, value) in changes {
        if attribute.is_empty() {
            continue;
        }
        any = true;
        match value {
            None => tag.remove(attribute),
            Some(value) => {
                let value = match (attribute, value.as_str()) {
                    ("checked", "1") => "Checked".to_owned(),
                    ("checked", _) => "Mixed".to_owned(),
                    (_, "") => "1".to_owned(),
                    _ => escape(&value),
                };
                tag.set(attribute, value);
            }
        }
    }
    any
}

/// What a VML shape is to say of a control.
struct Data<'a> {
    now: &'a Control,
    /// The control as the file has it; everything is written without.
    was: Option<&'a Control>,
    /// Where it was moved to.
    anchor: Option<&'a Anchor>,
    /// Whether it is the first option button of its group.
    first: bool,
}

/// A VML shape with its client data as the control is, or `None` when it
/// has none that can be read.
fn with_data(shape: &str, data: &Data<'_>) -> Option<String> {
    let doc = vml::read(shape)?;
    let at = doc
        .children
        .iter()
        .position(|c| local(&c.name) == "ClientData")?;
    let old = &doc.children[at].xml;
    let client = vml::read(old)?;
    let mut fields = client.children.clone();
    set_fields(&mut fields, data);
    if fields
        .iter()
        .map(|f| &f.xml)
        .eq(client.children.iter().map(|f| &f.xml))
    {
        return None;
    }
    let inner: String = fields.into_iter().map(|f| f.xml).collect();
    Some(shape.replacen(old.as_str(), &client.root.to_xml(&inner), 1))
}

fn set_fields(fields: &mut Vec<Child>, data: &Data<'_>) {
    let mut set = |name: &str, value: Option<&str>| {
        let xml = match value {
            None => {
                fields.retain(|f| local(&f.name) != name);
                return;
            }
            Some("") => format!("<x:{name}/>"),
            Some(value) => format!("<x:{name}>{}</x:{name}>", escape(value)),
        };
        match fields.iter_mut().find(|f| local(&f.name) == name) {
            Some(field) if inner_text(&field.xml).trim() == value.unwrap_or_default() => {}
            Some(field) => field.xml = xml,
            None => fields.push(Child {
                name: format!("x:{name}"),
                xml,
            }),
        }
    };
    if let Some(anchor) = data.anchor {
        let (moves, sizes) = follows(anchor);
        // The two say what does not follow the cells.
        set("MoveWithCells", (!moves).then_some(""));
        set("SizeWithCells", (!sizes).then_some(""));
        set("Anchor", Some(&vml_anchor(anchor)));
        set("PrintObject", (!data.now.prints).then_some("False"));
    }
    for (_, element, value) in differences(data.now, data.was) {
        if !element.is_empty() {
            set(element, value.as_deref());
        }
    }
    if data.now.kind == ControlKind::Option {
        set("FirstButton", data.first.then_some(""));
    }
}

/// Whether an anchor moves and sizes with the cells.
fn follows(anchor: &Anchor) -> (bool, bool) {
    match anchor {
        Anchor::TwoCell { follows, .. } => {
            (*follows != Follows::Stay, *follows == Follows::MoveAndSize)
        }
        Anchor::OneCell { .. } => (true, false),
        Anchor::Absolute { .. } => (false, false),
    }
}

/// The corners of an anchor as VML has them, in pixels.
fn vml_anchor(anchor: &Anchor) -> String {
    let Anchor::TwoCell { from, to, .. } = anchor else {
        return String::new();
    };
    let pixels = |emu: i64| (emu as f64 / EMU_PER_PIXEL as f64).round() as i64;
    format!(
        "{}, {}, {}, {}, {}, {}, {}, {}",
        from.col,
        pixels(from.col_off),
        from.row,
        pixels(from.row_off),
        to.col,
        pixels(to.col_off),
        to.row,
        pixels(to.row_off)
    )
}

fn anchor_xml(anchor: &Anchor) -> String {
    let Anchor::TwoCell { from, to, .. } = anchor else {
        return String::new();
    };
    let (moves, sizes) = follows(anchor);
    let mut tag = Tag {
        name: "anchor".to_owned(),
        attrs: Vec::new(),
    };
    if moves {
        tag.set("moveWithCells", "1");
    }
    if sizes {
        tag.set("sizeWithCells", "1");
    }
    tag.to_xml(&format!(
        "<from>{}</from><to>{}</to>",
        super::drawings::marker_xml("xdr:", *from),
        super::drawings::marker_xml("xdr:", *to)
    ))
}

/// A sheet's element for a control, with its anchor, its alternative text
/// and whether it prints as the book has them.
fn moved(item: &str, drawing: &Drawing, now: &Control) -> String {
    let mut out = item.to_owned();
    let Some(start) = out.find("<controlPr") else {
        return out;
    };
    let Some(end) = out[start..].find('>').map(|e| start + e + 1) else {
        return out;
    };
    let alt = |tag: &Tag| tag.get("altText").filter(|alt| !alt.is_empty());
    if let Some(mut tag) = Tag::parse(&out[start..end])
        && (tag.get("print").is_none_or(|v| v != "0" && v != "false") != now.prints
            || alt(&tag) != drawing.description)
    {
        if now.prints {
            tag.remove("print");
        } else {
            tag.set("print", "0");
        }
        match &drawing.description {
            Some(text) => tag.set("altText", escape(text)),
            None => tag.remove("altText"),
        }
        let whole = tag.to_xml(" ");
        let open = whole.find('>').map_or(whole.len(), |e| e + 1);
        out.replace_range(start..end, &whole[..open]);
    }
    let anchor = anchor_xml(&drawing.anchor);
    if anchor.is_empty() {
        return out;
    }
    let span = out
        .find("<anchor")
        .and_then(|s| Some((s, out[s..].find("</anchor>")? + s + "</anchor>".len())));
    if let Some((start, end)) = span
        && !same_anchor(&out[start..end], &anchor)
    {
        out.replace_range(start..end, &anchor);
    }
    out
}

/// Whether two `anchor` elements put a control in the same place.
fn same_anchor(a: &str, b: &str) -> bool {
    let read = |xml: &str| {
        let (tag, _) = split_element(xml)?;
        let yes = |key: &str| tag.get(key).is_some_and(|v| v == "1" || v == "true");
        let corners: Vec<String> = children(xml)
            .iter()
            .flat_map(|corner| children(&corner.xml))
            .map(|c| inner_text(&c.xml).trim().to_owned())
            .collect();
        Some((yes("moveWithCells"), yes("sizeWithCells"), corners))
    };
    read(a) == read(b)
}

fn new_item(drawing: &Drawing, now: &Control, shape: u32, rid: &str) -> String {
    let filled = if matches!(now.kind, ControlKind::Check | ControlKind::Option) {
        r#" autoFill="0" autoLine="0""#
    } else {
        ""
    };
    let print = if now.prints { "" } else { r#" print="0""# };
    let alt = drawing.description.as_deref().unwrap_or_default();
    let alt = match alt {
        "" => String::new(),
        alt => format!(" altText=\"{}\"", escape(alt)),
    };
    format!(
        "<mc:AlternateContent xmlns:mc=\"{MC_NS}\"><mc:Choice Requires=\"x14\" \
         xmlns:x14=\"{X14_NS}\"><control xmlns:r=\"{R_NS}\" shapeId=\"{shape}\" r:id=\"{rid}\" \
         name=\"{}\"><controlPr xmlns:xdr=\"{XDR_NS}\" defaultSize=\"0\"{alt}{print}{filled} \
         autoPict=\"0\">{}</controlPr></control></mc:Choice></mc:AlternateContent>",
        escape(&drawing.name),
        anchor_xml(&drawing.anchor)
    )
}

/// A legacy drawing with nothing in it, claiming a block of numbers.
fn new_drawing(block: u32) -> Doc {
    Doc {
        prolog: String::new(),
        root: Tag {
            name: "xml".to_owned(),
            attrs: [
                ("xmlns:v", "urn:schemas-microsoft-com:vml"),
                ("xmlns:o", "urn:schemas-microsoft-com:office:office"),
                ("xmlns:x", "urn:schemas-microsoft-com:office:excel"),
            ]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .to_vec(),
        },
        children: vec![Child {
            name: "o:shapelayout".to_owned(),
            xml: format!(
                r#"<o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="{block}"/></o:shapelayout>"#
            ),
        }],
    }
}

/// The shape type of form controls.
fn shape_type() -> Child {
    Child {
        name: "v:shapetype".to_owned(),
        xml: "<v:shapetype id=\"_x0000_t201\" coordsize=\"21600,21600\" o:spt=\"201\" \
              path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/>\
              <v:path shadowok=\"f\" o:extrusionok=\"f\" strokeok=\"f\" fillok=\"f\" \
              o:connecttype=\"rect\"/><o:lock v:ext=\"edit\" shapetype=\"t\"/></v:shapetype>"
            .to_owned(),
    }
}

fn new_shape(drawing: &Drawing, now: &Control, number: u32, first: bool) -> String {
    let plain = matches!(now.kind, ControlKind::Check | ControlKind::Option);
    let fill = match &now.look.fill {
        Some(Fill::Solid(color)) => match color.base {
            ColorBase::Rgb(rgb) => format!(" fillcolor=\"#{rgb:06x}\""),
            _ => String::new(),
        },
        _ if now.kind == ControlKind::Button => " fillcolor=\"buttonFace [67]\"".to_owned(),
        _ if plain => " filled=\"f\" stroked=\"f\"".to_owned(),
        _ => String::new(),
    };
    let words = now.look.text.as_ref().map(vml_text).unwrap_or_default();
    let object = match now.kind {
        ControlKind::Check => "Checkbox",
        kind => object_type(kind),
    };
    let mut fields = Vec::new();
    set_fields(
        &mut fields,
        &Data {
            now,
            was: None,
            anchor: Some(&drawing.anchor),
            first,
        },
    );
    if let Some(body) = &now.look.text {
        let across = body.paragraphs.first().map(|p| p.align);
        let across = match across {
            Some(TextAlign::Center) => Some("Center"),
            Some(TextAlign::Right) => Some("Right"),
            _ => None,
        };
        let down = match body.anchor {
            TextAnchor::Top => None,
            TextAnchor::Middle => Some("Center"),
            _ => Some("Bottom"),
        };
        for (name, value) in [("TextHAlign", across), ("TextVAlign", down)] {
            if let Some(value) = value {
                fields.push(Child {
                    name: String::new(),
                    xml: format!("<x:{name}>{value}</x:{name}>"),
                });
            }
        }
    }
    let fields: String = fields.into_iter().map(|f| f.xml).collect();
    format!(
        "<v:shape id=\"_x0000_s{number}\" o:spid=\"_x0000_s{number}\" type=\"#_x0000_t201\" \
         style=\"position:absolute\"{fill} o:insetmode=\"auto\">\
         <o:lock v:ext=\"edit\" rotation=\"t\"/>{words}\
         <x:ClientData ObjectType=\"{object}\">{fields}</x:ClientData></v:shape>"
    )
}

/// A control's text as VML has it.
fn vml_text(body: &TextBody) -> String {
    let lines: String = body
        .paragraphs
        .iter()
        .map(|p| {
            let align = match p.align {
                TextAlign::Center => "center",
                TextAlign::Right => "right",
                _ => "left",
            };
            let runs: String = p
                .runs
                .iter()
                .map(|r| {
                    let color = match r.look.color.as_ref().map(|c| &c.base) {
                        Some(ColorBase::Rgb(rgb)) => format!("#{rgb:06x}"),
                        _ => "auto".to_owned(),
                    };
                    let mut text = escape(&r.text);
                    for (on, tag) in [(r.look.italic, "i"), (r.look.bold, "b")] {
                        if on {
                            text = format!("<{tag}>{text}</{tag}>");
                        }
                    }
                    format!(
                        "<font face=\"{}\" size=\"{}\" color=\"{color}\">{text}</font>",
                        escape(r.look.family.as_deref().unwrap_or("Segoe UI")),
                        (r.look.size * 20.).round()
                    )
                })
                .collect();
            format!("<div style=\"text-align:{align}\">{runs}</div>")
        })
        .collect();
    format!("<v:textbox style=\"mso-direction-alt:auto\" o:singleclick=\"f\">{lines}</v:textbox>")
}

/// A drawing's stand-in for the control whose shape is now `number`.
pub(super) fn renumbered(xml: &str, number: u32) -> String {
    let Some(old) = stands_for(xml) else {
        return xml.to_owned();
    };
    let mut out = xml.replace(&format!("_x0000_s{old}\""), &format!("_x0000_s{number}\""));
    let id = format!(" id=\"{old}\"");
    if let Some(at) = out.find("cNvPr ")
        && let Some(found) = out[at..].find(&id).map(|f| at + f)
    {
        out.replace_range(found..found + id.len(), &format!(" id=\"{number}\""));
    }
    out
}

/// A drawing's stand-in saying whether the control prints.
pub(super) fn with_print(xml: &str, prints: bool) -> String {
    let Some(start) = xml.find("clientData").and_then(|at| xml[..at].rfind('<')) else {
        return xml.to_owned();
    };
    let Some(end) = xml[start..].find('>').map(|e| start + e + 1) else {
        return xml.to_owned();
    };
    let Some(mut tag) = Tag::parse(&xml[start..end]).filter(|_| xml[start..end].ends_with("/>"))
    else {
        return xml.to_owned();
    };
    let said = tag.get("fPrintsWithSheet");
    if said.is_none_or(|v| v != "0" && v != "false") == prints {
        return xml.to_owned();
    }
    if prints {
        tag.remove("fPrintsWithSheet");
    } else {
        tag.set("fPrintsWithSheet", "0");
    }
    format!("{}{}{}", &xml[..start], tag.to_xml(""), &xml[end..])
}
