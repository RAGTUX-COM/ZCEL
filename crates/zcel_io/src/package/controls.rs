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
use std::sync::Arc;

use zip::ZipArchive;

use zcel_core::control::{Checked, Control, ControlKind, Picks};
use zcel_core::shape::Fill;
use zcel_core::shape::color::ColorBase;
use zcel_core::shape::text::{TextAlign, TextAnchor, TextBody};
use zcel_core::{
    Anchor, Book, Drawing, DrawingId, DrawingKind, EMU_PER_PIXEL, Follows, LoadedDrawing, Picture,
    SheetId,
};

use super::drawings::copies::{each_tag, tag_end};
use super::drawings::{dir_of, names_of, relationship_ids, with_dependents};
use super::objects::Legacy;
use super::{
    CONTENT_TYPES, Child, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, WORKSHEET_ORDER, Zip,
    children, escape, inner_text, local, malformed, rels_part, required, resolve, rewrite_zip,
    sheet_entries, split_element, text, vml, zip_error,
};
use crate::Error;
use crate::archive::Archive;

pub(super) const CONTROL_REL: &str =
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

/// What a sheet and the parts it names say of one control.
pub(super) struct Found {
    pub control: Control,
    pub description: Option<String>,
    /// Always from one cell to another, whatever the stand-in has.
    pub anchor: Option<Anchor>,
}

/// The controls of the sheet in `part`, by the number of their shape,
/// each without its looks, and its alternative text, which Excel reads
/// here and not from the drawing.
pub(super) fn read(archive: &Archive, part: &str, rels: &Rels) -> HashMap<u32, Found> {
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
    let rels = rels.by_ids();
    // Many controls may name one part: its items are kept for each, up to
    // so many for the sheet, and it is read again only so often.
    let mut room = MOST_ITEMS * 8;
    list.iter()
        .filter_map(|item| {
            let entry = Entry::parse(item)?;
            let rel = rels.get(&entry.rid).filter(|r| !r.external)?;
            let xml = archive.read_shared(&rel.part(dir_of(part)))?;
            let mut control = read_props(&Doc::parse(&xml)?)?;
            control.items.truncate(room);
            room -= control.items.len();
            (control.prints, control.locked) = (entry.prints, entry.locked);
            let found = Found {
                control,
                description: entry.alt,
                anchor: super::objects::anchor_of(item),
            };
            Some((entry.shape, found))
        })
        .collect()
}

/// Blocks of shape numbers past this are not counted: a number that is the
/// greatest leaves no room for the next.
pub(super) const MOST_BLOCKS: u32 = 1 << 21;

/// The numbers of the controls and objects of a sheet that are hidden,
/// which only its legacy drawing says.
pub(super) fn hidden_shapes(rels: &Rels, legacy: &Legacy) -> HashSet<u32> {
    let has_any = |r: &super::Rel| {
        ["/ctrlProp", "/control", "/oleObject", "/package"]
            .iter()
            .any(|kind| r.kind.ends_with(kind))
    };
    if !rels.all().iter().any(has_any) {
        return HashSet::new();
    }
    let hidden = legacy.shapes().iter().filter(|s| is_hidden(&s.xml));
    hidden.filter_map(|s| shape_number(&s.xml)).collect()
}

/// What a declaration of a shape's style says of `visibility`, if that is
/// what it is about.
fn visibility(declaration: &str) -> Option<&str> {
    let (name, value) = declaration.split_once(':')?;
    (name.trim() == "visibility").then_some(value.trim())
}

/// Whether the style of a VML shape hides it.
fn is_hidden(shape: &str) -> bool {
    let style = Tag::parse(shape).and_then(|t| t.get("style"));
    style.is_some_and(|s| s.split(';').filter_map(visibility).next_back() == Some("hidden"))
}

/// A VML shape hidden or shown, if it is not so already.
pub(super) fn with_visibility(shape: &str, hidden: bool) -> Option<String> {
    if is_hidden(shape) == hidden {
        return None;
    }
    let open = &shape[..tag_end(shape)?];
    let mut tag = Tag::parse(open)?;
    let old = format!(" style=\"{}\"", tag.get_raw("style").unwrap_or_default());
    let style = tag.get("style").unwrap_or_default();
    let mut kept: Vec<&str> = style
        .split(';')
        .filter(|d| !d.trim().is_empty() && visibility(d).is_none())
        .collect();
    if hidden {
        kept.push("visibility:hidden");
    }
    let new = format!(" style=\"{}\"", escape(&kept.join(";")));
    if open.contains(&old) {
        return Some(open.replacen(&old, &new, 1) + &shape[open.len()..]);
    }
    // One written with other quotes, or without a style.
    tag.set("style", escape(&kept.join(";")));
    let whole = tag.to_xml(" ");
    let end = tag_end(&whole)?;
    Some(whole[..end].to_owned() + &shape[open.len()..])
}

/// The most items a list keeps of its own; Excel's lists offer no more.
const MOST_ITEMS: usize = 32_767;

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
    locked: bool,
    alt: Option<String>,
}

impl Entry {
    fn parse(item: &str) -> Option<Self> {
        let start = item.find("<control ")?;
        let tag = Tag::parse(&item[start..])?;
        let look = item
            .find("<controlPr")
            .and_then(|at| Tag::parse(&item[at..]));
        let is_on = |key: &str| says_yes(look.as_ref().and_then(|t| t.get(key)));
        Some(Self {
            shape: tag.get("shapeId")?.parse().ok()?,
            rid: tag.get("r:id")?,
            alt: look
                .as_ref()
                .and_then(|t| t.get("altText"))
                .filter(|alt| !alt.is_empty()),
            prints: is_on("print"),
            locked: is_on("locked"),
        })
    }
}

/// What an attribute says that is on when it is left out.
fn says_yes(value: Option<String>) -> bool {
    value.is_none_or(|v| v != "0" && v != "false")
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
            .take(MOST_ITEMS)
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
        text_locked: !kind.locks_text() || yes("lockText"),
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
            .filter(|d| matches!(&d.kind, DrawingKind::Embedded(e) if e.picture.is_some()))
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

/// `package` with each sheet's controls, the objects of other programs
/// (see `objects.rs`) and the shapes of linked pictures (see
/// `linked_pictures.rs`), as the book has them, and the numbers given to the
/// shapes of the ones written anew. Runs before the
/// drawings are written, while the drawing part still says which controls
/// the file had.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<(Vec<u8>, NewShapes), Error> {
    let mut numbers = NewShapes::new();
    let sheets = book.sheet_ids();
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let has_parts = zip.file_names().filter_map(Result::ok).any(|n| {
        // An object linked and not embedded has a picture alone, and a
        // signature line a shape.
        n.ends_with(".vml")
            || [
                "xl/ctrlProps/",
                "xl/embeddings/",
                "xl/activeX/",
                "xl/media/",
            ]
            .iter()
            .any(|folder| n.starts_with(folder))
    });
    let has_any = |&s: &SheetId| controls(book, s).next().is_some();
    let has_others = super::objects::any(book)
        || super::linked_pictures::any(book)
        || super::signature_lines::any(book);
    if !has_parts && !sheets.iter().any(has_any) && !has_others {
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
        added: Vec::new(),
        media: Vec::new(),
        dropped: HashSet::new(),
    };
    for (entry, &sheet) in sheet_entries(&workbook, &rels).iter().zip(&sheets) {
        if entry.kind.ends_with("/worksheet") {
            write_sheet(&mut out, &entry.part, book, sheet, &mut numbers)?;
            super::objects::write_sheet(&mut out, &entry.part, book, sheet, &mut numbers)?;
            super::signature_lines::write_sheet(&mut out, &entry.part, book, sheet)?;
            super::linked_pictures::write_sheet(&mut out, &entry.part, book, sheet, &mut numbers)?;
        }
    }
    let Parts {
        mut types,
        changed,
        mut added,
        dropped,
        taken,
        ..
    } = out;
    if changed.is_empty() && added.is_empty() {
        return Ok((package, numbers));
    }
    let mut replaced: HashMap<String, Vec<u8>> = changed
        .into_iter()
        .map(|(name, xml)| (name, xml.into_bytes()))
        .collect();
    // What nothing names any more goes, with what only it names.
    let mut now = replaced.clone();
    now.extend(added.iter().filter(|(n, _)| n.ends_with(".rels")).cloned());
    let names = taken.iter().chain(now.keys()).cloned().collect();
    let removed = with_dependents(&mut zip, dropped, &names, &now);
    for name in &removed {
        types.remove_part(name);
        replaced.remove(name);
    }
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    let is_new = |name: &String| zip.index_for_name(name).is_none();
    let fresh: Vec<String> = replaced.keys().filter(|n| is_new(n)).cloned().collect();
    for name in fresh {
        added.extend(replaced.remove_entry(&name));
    }
    added.sort();
    let bytes = rewrite_zip(&mut zip, replaced, &removed, added)?;
    Ok((bytes, numbers))
}

/// The shape numbers of controls written anew.
pub(crate) type NewShapes = HashMap<(SheetId, DrawingId), u32>;

/// The package being written.
pub(super) struct Parts<'z, 'b> {
    pub zip: &'z mut Zip<'b>,
    pub types: Types,
    /// The parts the package came with, and those added.
    pub taken: HashSet<String>,
    /// Parts written, by name.
    pub changed: HashMap<String, String>,
    /// Parts brought along by objects written anew.
    pub added: Vec<(String, Vec<u8>)>,
    /// The images among them, by the picture they hold.
    pub media: Vec<(Arc<Picture>, String)>,
    /// Parts named by what was taken out, which go unless something else
    /// names them.
    pub dropped: HashSet<String>,
}

impl Parts<'_, '_> {
    pub fn text(&mut self, name: &str) -> Option<String> {
        match self.changed.get(name) {
            Some(xml) => Some(xml.clone()),
            None => text(self.zip, name),
        }
    }

    /// Notes that relationship `id` of `owner` is to go.
    pub fn drop_target(&mut self, rels: &Rels, id: &str, owner: &str) {
        if let Some(rel) = rels.by_id(id).filter(|r| !r.external) {
            self.dropped.insert(rel.part(dir_of(owner)));
        }
    }

    /// The part that holds `picture`, put in if none does.
    pub fn add_image(&mut self, picture: &Arc<Picture>) -> String {
        if let Some((_, name)) = self.media.iter().find(|(p, _)| p.bytes == picture.bytes) {
            return name.clone();
        }
        let extension = picture.format.extension();
        let name = self.fresh("xl/media/image", extension);
        if self.types.type_of(&name).is_none() {
            self.types.add_default(extension, picture.format.mime());
        }
        self.taken.insert(name.clone());
        self.media.push((picture.clone(), name.clone()));
        self.added.push((name.clone(), picture.bytes.to_vec()));
        name
    }

    /// `stem`, a number no part has, and `extension`.
    fn fresh(&self, stem: &str, extension: &str) -> String {
        (1..)
            .map(|n| format!("{stem}{n}.{extension}"))
            .find(|name| !super::is_taken(&self.taken, name) && !self.changed.contains_key(name))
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
        let used = names.iter().filter_map(|n| self.text(n));
        let used = used.flat_map(|xml| blocks_of(&xml));
        // Of the shapes numbered in it there is room for so many.
        let used = used.filter(|block| *block < MOST_BLOCKS);
        zcel_core::free_number(used).min(MOST_BLOCKS)
    }
}

/// The blocks of shape numbers a legacy drawing claims.
pub(super) fn blocks_of(xml: &str) -> Vec<u32> {
    xml.split("idmap")
        .skip(1)
        .filter_map(|rest| rest.split("data=\"").nth(1)?.split('"').next())
        .flat_map(|data| data.split(','))
        .filter_map(|n| n.trim().parse().ok())
        .collect()
}

/// The numbers of the shapes the drawing part of the sheet in `part` has
/// stand-ins for in the file, each with the name the file gives it.
pub(super) fn stood_for(out: &mut Parts<'_, '_>, part: &str, rels: &Rels) -> HashMap<u32, String> {
    rels.all()
        .iter()
        .find(|r| r.kind.ends_with("/drawing") && !r.external)
        .map(|r| r.part(dir_of(part)))
        .and_then(|name| Doc::parse(&out.text(&name)?))
        .map(|d| {
            d.children
                .iter()
                .filter_map(|c| Some((stands_for(&c.xml)?, names_of(&c.xml).unwrap_or_default())))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether an object the file calls `was` has another name now.
pub(super) fn is_renamed(drawing: &Drawing, was: Option<&String>) -> bool {
    was.is_some_and(|was| !was.is_empty() && *was != drawing.name)
}

/// A sheet's element for a control with `name` in it.
pub(super) fn named_item(item: &str, name: &str) -> String {
    each_tag(item, "control", |mut tag| {
        tag.set("name", escape(name));
        Some(tag)
    })
}

/// The shape `number` called `name`. As Excel writes one that was given a
/// name, its id is the name, and its number is in an attribute of its own.
pub(super) fn named_shape(shape: &str, name: &str, number: u32) -> Option<String> {
    let open = &shape[..tag_end(shape)?];
    let tag = Tag::parse(open)?;
    let old = format!(" id=\"{}\"", tag.get_raw("id")?);
    let mut new = format!(" id=\"{}\"", shape_id(name));
    if tag.get("o:spid").is_none() {
        new += &format!(" o:spid=\"_x0000_s{number}\"");
    }
    Some(open.replacen(&old, &new, 1) + &shape[open.len()..])
}

/// `name` as the id of a shape: what an XML name cannot hold is written
/// by its number, `My letter` as `My_x0020_letter`.
pub(crate) fn shape_id(name: &str) -> String {
    let mut out = String::new();
    for (at, c) in name.char_indices() {
        let rest = &name[at + c.len_utf8()..];
        let plain = match c {
            // What would read as a number written so.
            '_' => !is_number_written(rest),
            '-' | '.' => at > 0,
            c if c.is_numeric() => at > 0,
            c => c.is_alphabetic(),
        };
        match u32::from(c) {
            _ if plain => out.push(c),
            n if n > 0xFFFF => out += &format!("_x{n:08X}_"),
            n => out += &format!("_x{n:04x}_"),
        }
    }
    out
}

/// Whether `rest`, what follows a `_`, makes it a character's number.
fn is_number_written(rest: &str) -> bool {
    let rest = rest.as_bytes();
    rest.len() > 5
        && rest[0] == b'x'
        && rest[1..5].iter().all(u8::is_ascii_hexdigit)
        && rest[5] == b'_'
}

/// A sheet's legacy drawing, which has a shape for each control and each
/// object, and which a sheet without one is given when it gains the first.
pub(super) struct VmlPart {
    name: Option<String>,
    /// `None` for one that cannot be read, or that is not there yet.
    shapes: Option<Doc>,
    pub rels: Rels,
    changed: bool,
    /// The number the last shape added got.
    last: Option<u32>,
}

impl VmlPart {
    pub fn read(out: &mut Parts<'_, '_>, sheet: &Doc, rels: &Rels, part: &str) -> Self {
        let name = sheet
            .child("legacyDrawing")
            .and_then(|c| Tag::parse(&c.xml)?.get("r:id"))
            .and_then(|id| rels.by_id(&id))
            .map(|r| resolve(dir_of(part), &r.target));
        let shapes = name.as_deref().and_then(|name| vml::read(&out.text(name)?));
        let rels = name
            .as_deref()
            .and_then(|name| Rels::parse(&out.text(&rels_part(name))?));
        Self {
            name,
            shapes,
            rels: rels.unwrap_or_else(Rels::empty),
            changed: false,
            last: None,
        }
    }

    /// Changes the shape `number` to what `new` makes of it, if anything.
    pub fn change(&mut self, number: u32, new: impl Fn(&str) -> Option<String>) {
        for shape in self.shapes.iter_mut().flat_map(|d| &mut d.children) {
            if shape_number(&shape.xml) == Some(number)
                && let Some(xml) = new(&shape.xml)
            {
                self.changed |= xml != shape.xml;
                shape.xml = xml;
            }
        }
    }

    /// Whether it has the shape `number`.
    pub fn holds(&self, number: u32) -> bool {
        let mut shapes = self.shapes.iter().flat_map(|d| &d.children);
        shapes.any(|s| shape_number(&s.xml) == Some(number))
    }

    /// Whether anything of it is to be written.
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    /// Takes the shape `number` out, with what it alone names.
    pub fn remove(&mut self, number: u32, out: &mut Parts<'_, '_>) {
        let Some(doc) = &mut self.shapes else {
            return;
        };
        let (gone, kept): (Vec<Child>, Vec<Child>) = std::mem::take(&mut doc.children)
            .into_iter()
            .partition(|s| shape_number(&s.xml) == Some(number));
        doc.children = kept;
        self.changed |= !gone.is_empty();
        for id in gone.iter().flat_map(|s| relationship_ids(&s.xml)) {
            self.let_go(&id, out);
        }
    }

    /// Takes the relationship `id` out if no shape names it any more, with
    /// what it alone leads to.
    pub fn let_go(&mut self, id: &str, out: &mut Parts<'_, '_>) {
        if let Some(name) = &self.name
            && !self.claimed().contains(id)
        {
            out.drop_target(&self.rels, id, name);
            self.rels.remove(|r| r.id == id);
        }
    }

    /// Its shapes and their types.
    pub fn shapes(&self) -> &[Child] {
        self.shapes.as_ref().map_or(&[], |doc| &doc.children)
    }

    /// The relationships its shapes name.
    pub fn claimed(&self) -> HashSet<String> {
        let shapes = self.shapes.iter().flat_map(|d| &d.children);
        shapes.flat_map(|s| relationship_ids(&s.xml)).collect()
    }

    /// Its name, given now if it is new.
    pub fn name(&mut self, out: &Parts<'_, '_>) -> String {
        self.name
            .get_or_insert_with(|| out.fresh("xl/drawings/vmlDrawing", "vml"))
            .clone()
    }

    /// The number for a new shape, past those it has and those `others`,
    /// in a block of its own if it has none. The others are those of the
    /// drawing part and those the book knows its drawings by: with one of
    /// these the next save would take the new shape for another's.
    pub fn next_number(&mut self, out: &mut Parts<'_, '_>, others: &HashSet<u32>) -> u32 {
        let next = match (self.last, &self.shapes) {
            (Some(last), _) => last,
            (None, Some(doc)) => doc
                .children
                .iter()
                .filter_map(|s| shape_number(&s.xml))
                .chain(others.iter().copied())
                .chain([1024])
                .filter(|n| *n < MOST_BLOCKS * 1024)
                .max()
                .unwrap_or(1024),
            (None, None) => {
                let block = out.free_block();
                self.shapes = Some(new_drawing(block));
                others
                    .iter()
                    .copied()
                    .filter(|n| n / 1024 == block)
                    .fold(block * 1024, u32::max)
            }
        } + 1;
        self.last = Some(next);
        next
    }

    /// Has new shapes numbered in a block of their own where another
    /// sheet's legacy drawing claims one of its blocks too, as the one the
    /// notes of a new sheet are written in may. Excel numbers the shapes
    /// of one of the two anew, and then knows a linked picture, a control
    /// or an object by its number no more: it shows it twice.
    pub fn number_apart(&mut self, out: &mut Parts<'_, '_>) {
        let (None, Some(name), Some(shapes)) = (self.last, &self.name, &self.shapes) else {
            return;
        };
        let own = blocks_of(&shapes.to_xml());
        let others: BTreeSet<String> = out
            .taken
            .iter()
            .chain(out.changed.keys())
            .filter(|n| n.ends_with(".vml") && *n != name)
            .cloned()
            .collect();
        let mut others = others.iter().filter_map(|n| out.text(n));
        if others.any(|xml| blocks_of(&xml).iter().any(|b| own.contains(b))) {
            self.last = Some(out.free_block() * 1024);
        }
    }

    /// Puts a shape at the end, with the shape type it is of.
    pub fn add(&mut self, shape: String, shape_type: Option<&str>) {
        let Some(doc) = &mut self.shapes else {
            return;
        };
        self.changed = true;
        let id = |xml: &str| Tag::parse(xml).and_then(|t| t.get("id"));
        if let Some(kind) = shape_type
            && !doc
                .children_named("shapetype")
                .any(|t| id(&t.xml) == id(kind))
        {
            let at = doc
                .children
                .iter()
                .take_while(|c| local(&c.name) == "shapelayout")
                .count();
            doc.children.insert(
                at,
                Child {
                    name: "v:shapetype".to_owned(),
                    xml: kind.to_owned(),
                },
            );
        }
        doc.children.push(Child {
            name: "v:shape".to_owned(),
            xml: shape,
        });
    }

    /// Writes it, binding one that is new into its sheet and taking one
    /// with no shape left out of it, as Excel does.
    pub fn write(mut self, out: &mut Parts<'_, '_>, sheet: &mut Doc, rels: &mut Rels, part: &str) {
        if !self.changed {
            return;
        }
        let name = self.name(out);
        let Some(mut shapes) = self.shapes else {
            return;
        };
        let is_shape = |c: &Child| !matches!(local(&c.name), "shapelayout" | "shapetype");
        let held = sheet
            .child("legacyDrawing")
            .and_then(|c| Tag::parse(&c.xml)?.get("r:id"));
        if !shapes.children.iter().any(is_shape) {
            if let Some(id) = held {
                out.drop_target(rels, &id, part);
                rels.remove(|r| r.id == id);
                sheet.children.retain(|c| local(&c.name) != "legacyDrawing");
            }
            return;
        }
        if let Some(last) = self.last
            && let Some(layout) = shapes
                .children
                .iter_mut()
                .find(|c| local(&c.name) == "shapelayout")
        {
            layout.xml = vml::with_blocks(&layout.xml, &BTreeSet::from([last / 1024]));
        }
        out.changed.insert(name.clone(), shapes.to_xml());
        let rels_name = rels_part(&name);
        if !self.rels.all().is_empty() || out.text(&rels_name).is_some() {
            out.changed.insert(rels_name, self.rels.to_xml());
        }
        if held.is_none() {
            if out.types.type_of(&name).is_none() {
                out.types.add_default("vml", VML_TYPE);
            }
            let rid = rels.fresh_id();
            let file = name.rsplit('/').next().unwrap_or(&name);
            rels.add(&rid, VML_REL, &format!("../drawings/{file}"));
            insert(
                sheet,
                "legacyDrawing",
                format!(r#"<legacyDrawing xmlns:r="{R_NS}" r:id="{rid}"/>"#),
            );
        }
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
    let stood_for = stood_for(out, part, &rels);
    let still: HashSet<u32> = book
        .drawings(sheet)
        .filter_map(|d| stands_for(&d.source.as_ref()?.0))
        .collect();
    let numbered: HashSet<u32> = stood_for.keys().chain(&still).copied().collect();
    let mut legacy = VmlPart::read(out, &doc, &rels, part);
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
        // An ActiveX control is in the list too (see `objects.rs`).
        let is_own = |e: &Entry| rels.by_id(&e.rid).is_some_and(|r| r.kind == CONTROL_REL);
        let Some(entry) = Entry::parse(&item).filter(is_own) else {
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
                let mut new = moved(&item, drawing, &now);
                let is_moved = new != item;
                let renamed = is_renamed(drawing, stood_for.get(&entry.shape));
                if renamed {
                    new = named_item(&new, &drawing.name);
                }
                changed |= is_moved || renamed;
                kept.push(new);
                let data = Data {
                    now: &now,
                    was: was.as_ref(),
                    anchor: is_moved.then_some(&drawing.anchor),
                    first: book.starts_option_group(sheet, drawing.id),
                };
                legacy.change(entry.shape, |shape| with_data(shape, &data));
                legacy.change(entry.shape, |shape| with_visibility(shape, drawing.hidden));
                if renamed {
                    legacy.change(entry.shape, |shape| {
                        named_shape(shape, &drawing.name, entry.shape)
                    });
                }
            }
            None if stood_for.contains_key(&entry.shape) && !still.contains(&entry.shape) => {
                changed = true;
                out.drop_target(&rels, &entry.rid, part);
                rels.remove(|r| r.id == entry.rid);
                legacy.remove(entry.shape, out);
            }
            None => kept.push(item),
        }
    }

    // Controls the sheet has no element for: a copy's, or ones deleted,
    // saved without and then put back.
    if !wanted.is_empty() {
        changed = true;
        for drawn in wanted {
            let Some(now) = book.control(sheet, drawn.id) else {
                continue;
            };
            legacy.number_apart(out);
            let next = legacy.next_number(out, &numbered);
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
            legacy.add(new_shape(drawn, &now, next, first), Some(SHAPE_TYPE));
        }
    }
    legacy.write(out, &mut doc, &mut rels, part);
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
            for_newer(&format!("<controls>{body}</controls>")),
        ),
    }
    out.changed.insert(part.to_owned(), doc.to_xml());
    out.changed.insert(rels_name, rels.to_xml());
    Ok(())
}

/// A sheet's list of controls as Excel has it, for readers of the newer
/// format only.
pub(crate) fn for_newer(list: &str) -> String {
    format!(
        "<mc:AlternateContent xmlns:mc=\"{MC_NS}\"><mc:Choice Requires=\"x14\" \
         xmlns:x14=\"{X14_NS}\">{list}</mc:Choice></mc:AlternateContent>"
    )
}

/// Puts `xml` in a sheet where its element `name` goes.
pub(super) fn insert(sheet: &mut Doc, name: &str, xml: String) {
    let order = |name: &str| WORKSHEET_ORDER.iter().position(|n| *n == local(name));
    let place = order(name);
    // Excel refuses a sheet whose elements are out of order, also those
    // it has in one for newer readers.
    let order_of = |c: &Child| {
        let lists = ["oleObjects", "controls"];
        let within = lists.iter().find(|n| c.xml.contains(&format!("<{n}")));
        order(
            within
                .filter(|_| local(&c.name) == "AlternateContent")
                .unwrap_or(&c.name.as_str()),
        )
    };
    let at = sheet
        .children
        .iter()
        .position(|c| order_of(c) > place)
        .unwrap_or(sheet.children.len());
    let name = name.to_owned();
    sheet.children.insert(at, Child { name, xml });
}

/// The number of a VML shape.
pub(super) fn shape_number(xml: &str) -> Option<u32> {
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
    if now.kind.locks_text() {
        // One says it is locked, the other that it is not.
        let differs = now.text_locked != base.text_locked;
        put(
            "lockText",
            "",
            now.text_locked.then(String::new),
            fresh || differs,
        );
        put(
            "",
            "LockText",
            (!now.text_locked).then(|| "False".to_owned()),
            fresh || differs,
        );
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
        set("Locked", (!data.now.locked).then_some("False"));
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
pub(super) fn follows(anchor: &Anchor) -> (bool, bool) {
    match anchor {
        Anchor::TwoCell { follows, .. } => {
            (*follows != Follows::Stay, *follows == Follows::MoveAndSize)
        }
        Anchor::OneCell { .. } => (true, false),
        Anchor::Absolute { .. } => (false, false),
    }
}

/// The corners of an anchor as VML has them, in pixels.
pub(super) fn vml_anchor(anchor: &Anchor) -> String {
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

pub(super) fn anchor_xml(anchor: &Anchor) -> String {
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
/// and whether it prints and is locked as the book has them.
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
        && (says_yes(tag.get("print")) != now.prints
            || says_yes(tag.get("locked")) != now.locked
            || alt(&tag) != drawing.description)
    {
        for (key, on) in [("print", now.prints), ("locked", now.locked)] {
            match on {
                true => tag.remove(key),
                false => tag.set(key, "0"),
            }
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
    let lock = if now.locked { "" } else { r#" locked="0""# };
    let alt = drawing.description.as_deref().unwrap_or_default();
    let alt = match alt {
        "" => String::new(),
        alt => format!(" altText=\"{}\"", escape(alt)),
    };
    format!(
        "<mc:AlternateContent xmlns:mc=\"{MC_NS}\"><mc:Choice Requires=\"x14\" \
         xmlns:x14=\"{X14_NS}\"><control xmlns:r=\"{R_NS}\" shapeId=\"{shape}\" r:id=\"{rid}\" \
         name=\"{}\"><controlPr xmlns:xdr=\"{XDR_NS}\" defaultSize=\"0\"{lock}{alt}{print}{filled} \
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
const SHAPE_TYPE: &str = "<v:shapetype id=\"_x0000_t201\" coordsize=\"21600,21600\" o:spt=\"201\" \
     path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/>\
     <v:path shadowok=\"f\" o:extrusionok=\"f\" strokeok=\"f\" fillok=\"f\" \
     o:connecttype=\"rect\"/><o:lock v:ext=\"edit\" shapetype=\"t\"/></v:shapetype>";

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
    let hides = if drawing.hidden {
        ";visibility:hidden"
    } else {
        ""
    };
    format!(
        "<v:shape id=\"{}\" o:spid=\"_x0000_s{number}\" type=\"#_x0000_t201\" \
         style=\"position:absolute{hides}\"{fill} o:insetmode=\"auto\">\
         <o:lock v:ext=\"edit\" rotation=\"t\"/>{words}\
         <x:ClientData ObjectType=\"{object}\">{fields}</x:ClientData></v:shape>",
        shape_id(&drawing.name)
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
