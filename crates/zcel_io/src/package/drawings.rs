//! Drawings in the package: reading each sheet's drawing part into the
//! book, and writing back what changed. An anchor the book did not touch
//! stays byte for byte as the file had it; one that moved has its corners
//! rewritten in place; a deleted one is left out, a chart taking its part
//! with it; a new picture gets an anchor, an image part and a relationship
//! of its own. A sheet without a drawing part is given one when it gains
//! its first picture.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use zip::ZipArchive;

use zcel_core::chart::origin::{Origin, OriginPart};
use zcel_core::chart::{Chart, ChartType};
use zcel_core::control::Control;
use zcel_core::shape::Object;
use zcel_core::{
    Anchor, Book, Carried, CarriedPart, CarriedRel, CarriedTarget, Diagram, Drawing, DrawingKind,
    Follows, LoadedDrawing, Marker, Picture, Rules, SheetId, SlicerSource,
};

use super::chart_parts::styles::{self, STYLE_REL, STYLE_TYPE};
use super::chart_sheets::CHART_SHEET_ORDER;
use super::{
    CONTENT_TYPES, Child, Doc, Rels, THEME, Tag, Types, WORKBOOK, WORKBOOK_RELS, WORKSHEET_ORDER,
    Zip, bytes_of, children, escape, fresh_part, local, malformed, rels_part, required, resolve,
    rewrite_zip, sheet_entries, split_element, text, zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::chart_ex::{CX_NS as CHART_EX_NS, is_extended};

mod adjust;
pub(crate) mod copies;
pub(crate) mod diagrams;
pub mod edits;
pub(crate) mod kept;
pub(crate) use edits::{gradient_text, paint_xml};
mod looks;
mod mend;
mod omml;
mod retype;
mod tree;

const DRAWING_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
pub(super) const IMAGE_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
/// The image an effect of Excel's was made from, in JPEG XR.
const HD_PHOTO_REL: &str = "http://schemas.microsoft.com/office/2007/relationships/hdphoto";
const CHART_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
const DRAWING_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const CHART_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
/// The part of a chart of one of the kinds Excel 2016 brought.
const CHART_EX_REL: &str = "http://schemas.microsoft.com/office/2014/relationships/chartEx";
const CHART_EX_TYPE: &str = "application/vnd.ms-office.chartex+xml";
/// A chart's colours part (`cs:colorStyle`): its Change Colors palette.
const COLORS_REL: &str = "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle";
const COLORS_TYPE: &str = "application/vnd.ms-office.chartcolorstyle+xml";
const SLICER_NS: &str = "http://schemas.microsoft.com/office/drawing/2010/slicer";
const TIMELINE_NS: &str = "http://schemas.microsoft.com/office/drawing/2012/timeslicer";
const XDR_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The drawings of every worksheet in the package that has any, by sheet
/// name, in the order of the sheet's drawing part. `None` if the package
/// cannot be read. `folder` is where the workbook is, for the pictures it
/// links to, which are not read without one.
pub(crate) fn read(
    archive: &Archive,
    folder: Option<&std::path::Path>,
) -> Option<HashMap<String, Vec<LoadedDrawing>>> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let theme = archive.read_entry(THEME);
    let read = PartsRead {
        archive,
        accents: crate::styles::theme_accents(theme.as_deref()),
        grounds: crate::styles::theme_grounds(theme.as_deref()),
        names: crate::chart_ex::names(&workbook),
        images: RefCell::default(),
        linked: RefCell::default(),
        files: RefCell::new(
            folder.map(|f| crate::linked::Linked::new(f, super::links::is_own_disk)),
        ),
        blanks: Cell::new(crate::charts::BLANKS),
        charts: RefCell::default(),
        drawn_by: RefCell::default(),
        diagrams: RefCell::default(),
        kept: RefCell::default(),
        types: std::cell::OnceCell::new(),
    };
    let mut known = super::objects::Known::default();
    let mut out = HashMap::new();
    for sheet in sheet_entries(&workbook, &rels) {
        // Sheets may share a part, though Excel's have one each.
        let shared_rels = |part: &str| {
            archive
                .read_shared(&rels_part(part))
                .and_then(|x| Rels::parse(&x))
        };
        let Some(sheet_rels) = shared_rels(&sheet.part) else {
            continue;
        };
        // They are in the legacy drawing alone, and Excel puts them over
        // the drawings of the drawing part.
        let mut lines =
            super::signature_lines::read(archive, &sheet.part, &sheet_rels, &mut |n| read.image(n));
        if !lines.is_empty() {
            out.insert(sheet.name.clone(), lines.clone());
        }
        let Some(part) = sheet_rels
            .all()
            .into_iter()
            .find(|r| r.kind.ends_with("/drawing"))
            .map(|r| r.part(dir_of(&sheet.part)))
        else {
            continue;
        };
        let mut controls = super::controls::read(archive, &sheet.part, &sheet_rels);
        let Some(doc) = archive.read_shared(&part).and_then(|x| Doc::parse(&x)) else {
            // Named by the sheet and not to be read: its drawings are
            // missing, which the user is told.
            archive.note_unreadable(&part);
            continue;
        };
        let part_rels = shared_rels(&part).map_or_else(HashMap::new, |rels| rels.by_ids());
        let legacy = super::objects::Legacy::of(archive, &sheet.part, &sheet_rels);
        let hidden = super::controls::hidden_shapes(&sheet_rels, &legacy);
        let hides = |child: &Child| {
            super::controls::stands_for(&child.xml).is_some_and(|n| hidden.contains(&n))
        };
        // What stands for each object of another program's.
        let mut objects = super::objects::read(
            archive,
            &mut known,
            &sheet.part,
            &sheet_rels,
            &legacy,
            &mut |name| read.image(&name),
        );
        // What each id of this part names, which many anchors may.
        let mut images = HashMap::new();
        let mut image = |rid: &str| -> Option<Arc<Picture>> {
            once(&mut images, rid, || {
                let rel = part_rels.get(rid)?;
                if rel.external {
                    return read.linked(&rel.target);
                }
                read.image(&rel.part(dir_of(&part)))
            })
        };
        let mut charts = HashMap::new();
        let mut chart = |rid: &str| -> Option<Arc<Chart>> {
            once(&mut charts, rid, || {
                let rel = part_rels.get(rid)?;
                if rel.external || !is_chart(&rel.kind) {
                    return None;
                }
                read.chart(&rel.part(dir_of(&part)), is_chart_ex(&rel.kind))
            })
        };
        // The drawing of a diagram is named by its data, which the frame
        // names, as a relationship of this part.
        let mut diagrams = HashMap::new();
        let names = doc.root.attrs.iter();
        let names = names.filter(|(key, _)| key == "xmlns" || key.starts_with("xmlns:"));
        let names: Arc<Vec<(String, String)>> = Arc::new(names.cloned().collect());
        let mut diagram = |rid: &str, xml: &str| -> Option<Arc<Diagram>> {
            once(&mut diagrams, rid, || {
                let data = part_rels.get(rid).filter(|r| !r.external)?;
                let id = read.diagram_drawing(&data.part(dir_of(&part)))?;
                let drawn = part_rels.get(&*id).filter(|r| !r.external)?;
                let mut named = relationship_ids(xml);
                named.push(id.to_string());
                let parts = diagrams::carried(&read, &part_rels, &part, &named);
                let object = read.diagram(&drawn.part(dir_of(&part)), parts.as_ref())?;
                let data = read.archive.read_shared(&data.part(dir_of(&part)))?;
                Some(Arc::new(Diagram {
                    object,
                    outline: diagrams::outline(&data),
                    parts: Arc::new(parts.unwrap_or_default()),
                    names: Arc::clone(&names),
                }))
            })
        };
        let mut drawings: Vec<LoadedDrawing> = doc
            .children
            .iter()
            .map(|child| {
                let (name, mut description, mut anchor, mut kind) =
                    read_anchor(child, &mut image, &mut chart);
                if let DrawingKind::Other(what) = &kind
                    && &**what == "control"
                    && let Some(found) =
                        super::controls::stands_for(&child.xml).and_then(|n| controls.remove(&n))
                {
                    let look = anchor_element(child)
                        .and_then(|e| super::shapes::read(&e.xml, &mut image))
                        .and_then(|object| match object.kind {
                            zcel_core::shape::ObjectKind::Shape(shape) => Some(*shape),
                            _ => None,
                        })
                        .unwrap_or_default();
                    // Another program may give the stand-in a place of
                    // another sort; Excel has it from the sheet.
                    if !matches!(anchor, Anchor::TwoCell { .. }) {
                        anchor = found.anchor.unwrap_or(anchor);
                    }
                    description = found.description;
                    kind = DrawingKind::Control(Arc::new(Control {
                        look,
                        ..found.control
                    }));
                } else if let DrawingKind::Other(what) = &kind
                    && &**what == "control"
                    && let Some(found) =
                        super::controls::stands_for(&child.xml).and_then(|n| objects.remove(&n))
                {
                    // Excel has it where the sheet says, and not here.
                    anchor = found.anchor.unwrap_or(anchor);
                    description = found.description;
                    kind = DrawingKind::Embedded(Arc::new(found.embedded));
                }
                if let DrawingKind::Other(what) = &kind
                    && &**what == "graphicFrame"
                    && let Some(rid) = diagram_data(&child.xml)
                {
                    kind = diagram(&rid, &child.xml).map_or_else(
                        || DrawingKind::Other("diagram".into()),
                        DrawingKind::Diagram,
                    );
                }
                LoadedDrawing {
                    name,
                    description,
                    anchor,
                    kind,
                    hidden: hides(child),
                    xml: Arc::from(child.xml.as_str()),
                }
            })
            .collect();
        drawings.append(&mut lines);
        if !drawings.is_empty() {
            out.insert(sheet.name, drawings);
        }
    }
    Some(out)
}

/// What `make` makes for `key`, made the first time it is asked for.
fn once<T: Clone>(
    made: &mut HashMap<String, Option<T>>,
    key: &str,
    make: impl FnOnce() -> Option<T>,
) -> Option<T> {
    if let Some(found) = made.get(key) {
        return found.clone();
    }
    let new = make();
    made.insert(key.to_owned(), new.clone());
    new
}

/// What was made of each part of the file, by where the part is in it.
type Made<T> = RefCell<HashMap<usize, Option<T>>>;

/// The parts drawings name, each read once and shared by all that name it:
/// a small file can have any number of anchors name one large chart.
struct PartsRead<'a> {
    archive: &'a Archive,
    accents: [u32; 6],
    /// The theme's lights and darks ([`Chart::grounds`]).
    grounds: [u32; 4],
    names: crate::chart_ex::Names,
    images: Made<Arc<Picture>>,
    /// Pictures outside the file, by what the file calls them.
    linked: RefCell<HashMap<String, Option<Arc<Picture>>>>,
    /// What reads those, if the file is in a folder they may be in.
    files: RefCell<Option<crate::linked::Linked<'a>>>,
    charts: Made<Arc<Chart>>,
    /// How many points with nothing in them those may still have.
    blanks: Cell<usize>,
    /// The relationship of the drawing that the data of a diagram names.
    drawn_by: Made<Arc<str>>,
    diagrams: Made<Arc<Object>>,
    /// The parts of diagrams as they are in the file.
    kept: Made<Arc<[u8]>>,
    types: std::cell::OnceCell<Option<Types>>,
}

impl PartsRead<'_> {
    /// What `make` makes of the part `name`, once for the file.
    fn part<T: Clone>(
        &self,
        made: &Made<T>,
        name: &str,
        make: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        let at = self.archive.index_of(name)?;
        if let Some(found) = made.borrow().get(&at) {
            return found.clone();
        }
        let new = make();
        made.borrow_mut().insert(at, new.clone());
        new
    }

    fn image(&self, name: &str) -> Option<Arc<Picture>> {
        self.part(&self.images, name, || image_in(self.archive, name))
    }

    fn linked(&self, target: &str) -> Option<Arc<Picture>> {
        once(&mut self.linked.borrow_mut(), target, || {
            let mut files = self.files.borrow_mut();
            files.as_mut()?.picture(target).map(Arc::new)
        })
    }

    fn rels(&self, name: &str) -> Option<Rels> {
        Rels::parse(&self.archive.read_entry(&rels_part(name))?)
    }

    /// The chart in the part `name`, of one of the kinds Excel 2016 brought
    /// if `newer`.
    fn chart(&self, name: &str, newer: bool) -> Option<Arc<Chart>> {
        self.part(&self.charts, name, || {
            let xml = self.archive.read_entry(name)?;
            let mut chart = if newer {
                crate::chart_ex::read_within(&xml, self.accents, &self.names, &self.blanks)?
            } else {
                crate::charts::read_within(&xml, self.accents, self.grounds, &self.blanks)?
            };
            let beside = self.rels(name).map_or_else(Vec::new, |rels| rels.all());
            let beside = |kind: &str| {
                let rel = beside.iter().find(|r| !r.external && r.kind == kind)?;
                self.archive.read_entry(&rel.part(dir_of(name)))
            };
            // Its palette is in the colours part beside it.
            if let Some(palette) =
                beside(COLORS_REL).and_then(|x| zcel_core::chart::palette::read_colors_part(&x))
            {
                chart.palette = palette;
            }
            // And its style in the style part.
            chart.style = beside(STYLE_REL).and_then(|x| styles::style_id(&x));
            if !newer {
                chart.origin = Origin::new(OriginPart {
                    xml: xml.to_string(),
                    palette: chart.palette,
                    style: chart.style,
                });
            }
            Some(Arc::new(chart))
        })
    }

    fn diagram_drawing(&self, data: &str) -> Option<Arc<str>> {
        self.part(&self.drawn_by, data, || {
            Some(diagram_drawing(&self.archive.read_entry(data)?)?.into())
        })
    }

    /// The diagram as its drawing part has it drawn, `parts` being all that
    /// belong to it.
    fn diagram(&self, name: &str, parts: Option<&Carried>) -> Option<Arc<Object>> {
        self.part(&self.diagrams, name, || {
            let xml = self.archive.read_entry(name)?;
            let xml = match parts.and_then(|p| diagrams::as_shown(&xml, p)) {
                Some(shown) => shown.into(),
                None => xml,
            };
            let rels = self
                .rels(name)
                .map_or_else(HashMap::new, |rels| rels.by_ids());
            super::shapes::read_diagram(&xml, &mut |rid| {
                let rel = rels.get(rid).filter(|r| !r.external)?;
                self.image(&rel.part(dir_of(name)))
            })
            .map(Arc::new)
        })
    }
}

/// The image in the part `name`.
pub(super) fn image_in(archive: &Archive, name: &str) -> Option<Arc<Picture>> {
    let bytes = archive.stream(name, |r| {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes).ok().map(|_| bytes)
    })??;
    Picture::from_bytes(bytes, name.rsplit('.').next()).map(Arc::new)
}

/// The relationship of a SmartArt diagram's data, when a frame holds one.
fn diagram_data(xml: &str) -> Option<String> {
    let at = xml.find("relIds ")?;
    let start = xml[..at].rfind('<')?;
    let end = xml[at..].find('>')? + at;
    let tag = Tag::parse(&xml[start..=end])?;
    let mut attrs = tag.attrs.iter();
    let (_, id) = attrs.find(|(key, _)| local(key) == "dm")?;
    Some(id.clone())
}

/// The relationship of the drawing part of a diagram, from its data.
fn diagram_drawing(data: &str) -> Option<String> {
    let data = Doc::parse(data)?;
    let list = data.children.iter().find(|c| local(&c.name) == "extLst")?;
    children(&list.xml)
        .iter()
        .flat_map(|ext| children(&ext.xml))
        .filter(|c| local(&c.name) == "dataModelExt")
        .find_map(|c| Tag::parse(&c.xml)?.get("relId"))
}

/// Whether a relationship is to a chart, of either sort.
fn is_chart(kind: &str) -> bool {
    kind.ends_with("/chart") || is_chart_ex(kind)
}

/// Whether it is to one of the kinds Excel 2016 brought.
fn is_chart_ex(kind: &str) -> bool {
    kind.ends_with("/chartEx")
}

/// The directory a part is in.
pub(super) fn dir_of(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The anchor in a top-level element of a drawing part: newer content
/// comes wrapped with a fallback, and its first choice has the anchor.
fn anchor_element(child: &Child) -> Option<Child> {
    if local(&child.name) != "AlternateContent" {
        return Some(child.clone());
    }
    children(&child.xml)
        .into_iter()
        .find(|c| local(&c.name) == "Choice")
        .and_then(|choice| children(&choice.xml).into_iter().next())
}

/// One top-level element of a drawing part. Whatever it is counts as a
/// drawing, so that positions in the part and in the book agree.
pub(super) fn read_anchor(
    child: &Child,
    image: &mut dyn FnMut(&str) -> Option<Arc<Picture>>,
    chart: &mut dyn FnMut(&str) -> Option<Arc<Chart>>,
) -> (String, Option<String>, Anchor, DrawingKind) {
    let element = anchor_element(child);
    let unknown = |what: &str| {
        (
            String::new(),
            None,
            Anchor::Absolute {
                pos: (0, 0),
                size: (0, 0),
            },
            DrawingKind::Other(what.into()),
        )
    };
    let Some(element) = element else {
        return unknown(local(&child.name));
    };
    let parts = children(&element.xml);
    let find = |name: &str| parts.iter().find(|c| local(&c.name) == name);
    let object = parts
        .iter()
        .find(|c| !matches!(local(&c.name), "from" | "to" | "ext" | "pos" | "clientData"));
    // So has a chart of a newer kind, within its anchor.
    let choice = object
        .filter(|o| local(&o.name) == "AlternateContent")
        .and_then(|o| {
            let choice = children(&o.xml)
                .into_iter()
                .find(|c| local(&c.name) == "Choice")?;
            children(&choice.xml)
                .into_iter()
                .next()
                .filter(|c| local(&c.name) == "graphicFrame")
        });
    // The frame of a slicer has no size of its own in the choice, and the
    // one it is drawn with in the shape that stands for it.
    let stand_in = choice
        .as_ref()
        .filter(|c| c.xml.contains("slicer\""))
        .and(object);
    let object = choice.as_ref().or(object);
    let pair = |c: &Child, a: &str, b: &str| -> Option<(i64, i64)> {
        let tag = Tag::parse(&c.xml)?;
        let one = |name: &str| tag.get(name)?.parse().ok().map(coordinate);
        Some((one(a)?, one(b)?))
    };
    // The size the object's own transform gives, when it gives one: that
    // of the box around it, as the corners of the anchor are.
    let sized = |xml: &str| {
        let at = xml.find("xfrm")?;
        let rest = &xml[at..];
        let ext = rest.find(":ext ").or_else(|| rest.find("<ext "))?;
        let end = rest[ext..].find('>')?;
        let tag = Tag::parse(&format!("<e {}", rest[ext..][..=end].split_once(' ')?.1))?;
        let one = |name: &str| tag.get(name)?.parse().ok().map(coordinate);
        let size: (i64, i64) = (one("cx")?, one("cy")?);
        (size.0 > 0 && size.1 > 0).then(|| {
            if is_sideways(xml) {
                (size.1, size.0)
            } else {
                size
            }
        })
    };
    let own_size = object
        .and_then(|o| sized(&o.xml))
        .or_else(|| sized(stand_in?.xml.split_once(":Fallback>")?.1));
    let anchor = match local(&element.name) {
        "twoCellAnchor" => find("from").zip(find("to")).map(|(from, to)| {
            let follows = match Tag::parse(&element.xml)
                .and_then(|t| t.get("editAs"))
                .as_deref()
            {
                Some("oneCell") => Follows::Move,
                Some("absolute") => Follows::Stay,
                _ => Follows::MoveAndSize,
            };
            Anchor::TwoCell {
                from: marker(from),
                to: marker(to),
                follows,
                size: own_size,
            }
        }),
        "oneCellAnchor" => find("from").zip(find("ext")).and_then(|(from, ext)| {
            Some(Anchor::OneCell {
                from: marker(from),
                size: pair(ext, "cx", "cy")?,
            })
        }),
        "absoluteAnchor" => find("pos").zip(find("ext")).and_then(|(pos, ext)| {
            Some(Anchor::Absolute {
                pos: pair(pos, "x", "y")?,
                size: pair(ext, "cx", "cy")?,
            })
        }),
        _ => None,
    };
    let (Some(anchor), Some(object)) = (anchor, object) else {
        return unknown(local(&element.name));
    };
    // The object's name and alternative text are on its `cNvPr`.
    let props = object.xml.find("cNvPr ").and_then(|at| {
        let end = object.xml[at..].find('>')?;
        Tag::parse(&format!("<{}", &object.xml[at..][..=end]))
    });
    let name = props
        .as_ref()
        .and_then(|t| t.get("name"))
        .unwrap_or_default();
    let description = props
        .as_ref()
        .and_then(|t| t.get("descr"))
        .filter(|d| !d.is_empty());
    let kind = match local(&object.name) {
        "pic" => super::shapes::read(&element.xml, image)
            .filter(|object| object.picture().is_some())
            .map_or_else(
                || DrawingKind::Other("pic".into()),
                |mut object| {
                    // The drawing has it: two pictures alike are the same.
                    object.name.clear();
                    let mut kind = DrawingKind::Picture(Arc::new(object));
                    if let Some((cells, _)) = super::linked_pictures::camera(&element.xml) {
                        kind.set_pictured_cells(Some(cells));
                    }
                    kind
                },
            ),
        "graphicFrame" => relationship_ids(&object.xml)
            .first()
            .and_then(|rid| chart(rid))
            .map_or_else(
                || DrawingKind::Other("graphicFrame".into()),
                DrawingKind::Chart,
            ),
        // The stand-in for a form control, whose looks are in the sheet's
        // legacy drawing.
        "sp" if object.xml.contains("compatExt") => DrawingKind::Other("control".into()),
        other => super::shapes::read(&element.xml, image).map_or_else(
            || DrawingKind::Other(other.into()),
            |shape| DrawingKind::Shape(Arc::new(shape)),
        ),
    };
    (name, description, anchor, kind)
}

pub(super) fn marker(element: &Child) -> Marker {
    let mut m = Marker::default();
    for c in children(&element.xml) {
        let value: i64 = split_element(&c.xml)
            .and_then(|(_, inner)| inner.trim().parse().ok())
            .unwrap_or(0);
        // A file can name a cell no sheet has, or a place past the
        // greatest coordinate there is.
        let line = |count: u32| value.clamp(0, i64::from(count) - 1) as u32;
        match local(&c.name) {
            "col" => m.col = line(zcel_core::MAX_COLS),
            "colOff" => m.col_off = coordinate(value),
            "row" => m.row = line(zcel_core::MAX_ROWS),
            "rowOff" => m.row_off = coordinate(value),
            _ => {}
        }
    }
    m
}

/// A length in EMU, no greater than the format lets one be.
fn coordinate(value: i64) -> i64 {
    const MOST: i64 = 27_273_042_316_900;
    value.clamp(-MOST, MOST)
}

// ---- Writing -----------------------------------------------------------

/// `package` with each sheet's drawings as the book has them. `original`
/// is the file the book was loaded from, when the package was built on
/// it, so that what the elements the book read refer to is in it;
/// without it only pictures and charts, which the book holds whole, can
/// be written. A copy of a sheet gets a drawing part of its own, with
/// copies of the charts (and of what they refer to) of the part the
/// original's drawings were read from. `controls` has the numbers of the
/// form controls and other programs' objects written anew (see
/// `controls.rs`). `rebound` are the drawings of the file's sheets that carry
/// what they name all the same (see `kept.rs`).
pub(crate) fn apply(
    package: Vec<u8>,
    book: &Book,
    original: Option<&[u8]>,
    controls: &super::controls::NewShapes,
    rebound: &kept::Bound,
) -> Result<Vec<u8>, Error> {
    let merged = original.is_some();
    let sheets = book.sheet_ids();
    // A book with no drawings written from scratch has none to place.
    if !merged && sheets.iter().all(|&s| book.drawings(s).next().is_none()) {
        return Ok(package);
    }
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let workbook = Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let names = crate::chart_ex::names(&workbook);
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut taken: HashSet<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .collect();
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    // Chart parts no anchor uses any more, with what only they refer to.
    let mut removed: HashSet<String> = HashSet::new();
    // Image parts written in this save, by the picture they hold.
    let mut media: Vec<(Arc<Picture>, String)> = Vec::new();
    // The original file, for the drawing parts copies of its sheets take
    // their drawings from, and the chart parts of charts moved to another
    // sheet.
    let mut copied_from = match original {
        Some(bytes)
            if sheets
                .iter()
                .any(|&s| is_copy(book, s) || book.drawings(s).any(|d| d.moved_from.is_some())) =>
        {
            Some(Sources::open(bytes)?)
        }
        _ => None,
    };

    for (entry, &sheet) in sheet_entries(&workbook, &rels).iter().zip(&sheets) {
        let order = if entry.kind.ends_with("/worksheet") {
            WORKSHEET_ORDER
        } else if entry.kind.ends_with("/chartsheet") {
            CHART_SHEET_ORDER
        } else {
            continue;
        };
        let sheet_rels_name = rels_part(&entry.part);
        let sheet_rels_xml = text(&mut zip, &sheet_rels_name);
        let mut sheet_rels = match &sheet_rels_xml {
            Some(xml) => Rels::parse(xml).ok_or_else(|| malformed(&sheet_rels_name))?,
            None => Rels::empty(),
        };
        let existing = sheet_rels
            .all()
            .into_iter()
            .find(|r| r.kind.ends_with("/drawing"))
            .map(|r| r.part(dir_of(&entry.part)));
        let original_xml = match &existing {
            Some(part) => Some(required(&mut zip, part)?),
            None => None,
        };
        let original = match (&existing, &original_xml) {
            (Some(part), Some(xml)) => Some(Doc::parse(xml).ok_or_else(|| malformed(part))?),
            _ => None,
        };
        // A copy's drawings were read from the part of the sheet it was
        // copied from, which its elements' relationships are in.
        let copy_of = match (&existing, &mut copied_from) {
            (None, Some(sources)) if is_copy(book, sheet) => book
                .drawings_file_sheet(sheet)
                .and_then(|id| sources.drawing_part(id)),
            _ => None,
        };
        let copies = |drawing: &Drawing| {
            drawing.carried.is_none()
                && diagrams::parts(drawing).is_none()
                && copy_of.as_ref().is_some_and(|from| {
                    drawing.source.as_ref().is_some_and(|(xml, _)| {
                        relationship_ids(xml)
                            .iter()
                            .all(|id| from.rels.by_id(id).is_some())
                    })
                })
        };
        let written = |d: &Drawing| {
            (is_whole(d) && can_be_written(book, d))
                || copies(d)
                || d.carried.is_some()
                || diagrams::parts(d).is_some()
        };
        if original.is_none() && !book.drawings(sheet).any(written) {
            continue;
        }
        let part = existing.clone().unwrap_or_else(|| {
            (1..)
                .map(|n| format!("xl/drawings/drawing{n}.xml"))
                .find(|name| !super::is_taken(&taken, name))
                .expect("some number is free")
        });
        let part_rels_name = rels_part(&part);
        // Before anything a copy brings along is named.
        taken.insert(part.clone());
        taken.insert(part_rels_name.clone());
        let part_rels_xml = text(&mut zip, &part_rels_name);
        let mut part_rels = match &part_rels_xml {
            Some(xml) => Rels::parse(xml).ok_or_else(|| malformed(&part_rels_name))?,
            None => Rels::empty(),
        };
        // New objects are numbered after the ones kept.
        let mut next_shape_id = edits::free_number(book, sheet);

        // A chart whose ranges moved has them written into its part,
        // whether or not the chart itself moved.
        if merged && original.is_some() {
            // Any number of frames may show the chart of one part.
            let mut written: HashMap<String, Arc<Chart>> = HashMap::new();
            // What a copy names is not in this part until it is written.
            for drawing in book.drawings(sheet).filter(|d| d.carried.is_none()) {
                let (DrawingKind::Chart(chart), Some((xml, _))) = (&drawing.kind, &drawing.source)
                else {
                    continue;
                };
                let Some(chart_part) = relationship_ids(xml)
                    .first()
                    .and_then(|rid| part_rels.by_id(rid))
                    .filter(|rel| {
                        // One made a chart of the other sort gets a new
                        // part below.
                        !rel.external
                            && is_chart(&rel.kind)
                            && is_chart_ex(&rel.kind) == is_extended(chart)
                    })
                    .map(|rel| rel.part(dir_of(&part)))
                else {
                    continue;
                };
                let last = written.insert(chart_part.clone(), chart.clone());
                if last.is_some_and(|last| Arc::ptr_eq(&last, chart)) {
                    continue;
                }
                let palette = file_palette(&mut zip, &chart_part);
                let style = file_style(&mut zip, &chart_part);
                if let Some(new) = text(&mut zip, &chart_part).and_then(|xml| {
                    if is_extended(chart) {
                        crate::chart_ex::patched(&xml, chart, book, sheet, &names)
                    } else {
                        super::chart_parts::saved(&xml, chart, book, sheet, (palette, style))
                    }
                }) {
                    replaced.insert(chart_part.clone(), new.into_bytes());
                }
                let mut out = Out {
                    replaced: &mut replaced,
                    added: &mut added,
                    taken: &mut taken,
                    types: &mut types,
                };
                let was = text(&mut zip, &chart_part);
                write_styles(&mut zip, &chart_part, chart, was.as_deref(), &mut out);
            }
        }
        // A copy takes what its elements refer to along under the same
        // relationship ids: images shared, charts and the rest copied,
        // each chart's ranges as the copy has them.
        if let (Some(from), Some(sources)) = (&copy_of, &mut copied_from) {
            let mut copied: HashMap<String, String> = HashMap::new();
            for drawing in book.drawings(sheet).filter(|d| copies(d)) {
                let Some((xml, _)) = &drawing.source else {
                    continue;
                };
                for rid in relationship_ids(xml) {
                    let Some(rel) = from.rels.by_id(&rid) else {
                        continue;
                    };
                    if part_rels.by_id(&rid).is_some() {
                        continue;
                    }
                    if rel.external {
                        part_rels.add_external(&rid, &rel.kind, &rel.target);
                        continue;
                    }
                    // A place in the workbook, which is no part.
                    if rel.target.starts_with('#') {
                        part_rels.add(&rid, &rel.kind, &rel.target);
                        continue;
                    }
                    let target = rel.part(dir_of(&from.part));
                    let mut out = Out {
                        replaced: &mut replaced,
                        added: &mut added,
                        taken: &mut taken,
                        types: &mut types,
                    };
                    let name = match &drawing.kind {
                        DrawingKind::Chart(chart)
                            if is_chart(&rel.kind)
                                && is_chart_ex(&rel.kind) == is_extended(chart) =>
                        {
                            sources.copy_chart(
                                &target, chart, book, sheet, &names, &mut zip, &mut out,
                            )?
                        }
                        _ => sources.copy_part(
                            &target,
                            &mut copied,
                            out.taken,
                            out.types,
                            out.added,
                        )?,
                    };
                    part_rels.add(&rid, &rel.kind, &relative(dir_of(&part), &name));
                }
            }
        }
        // An element the book read can go back if the part still has
        // every relationship it names.
        let bound: HashSet<String> = part_rels.all().into_iter().map(|r| r.id).collect();
        let (charts, newer): (Vec<super::Rel>, Vec<super::Rel>) = part_rels
            .all()
            .into_iter()
            .filter(|r| is_chart(&r.kind))
            .partition(|r| !is_chart_ex(&r.kind));
        // Whether a chart is still of the sort its part holds.
        let of_its_sort = |drawing: &Drawing, xml: &str| {
            let DrawingKind::Chart(chart) = &drawing.kind else {
                return true;
            };
            let other = if is_extended(chart) { &charts } else { &newer };
            let ids = relationship_ids(xml);
            !other.iter().any(|r| ids.contains(&r.id))
        };
        // The number of a linked picture whose element is to be made anew:
        // its image is another, or its cells are.
        let camera = |drawing: &Drawing| {
            drawing.kind.pictured_cells()?;
            controls.get(&(sheet, drawing.id)).copied()
        };
        // One that was linked and is no more.
        let was_linked = |drawing: &Drawing, xml: &str| {
            drawing.kind.image().is_some()
                && drawing.kind.pictured_cells().is_none()
                && super::linked_pictures::camera(xml).is_some()
        };
        // Diagrams whose ids are now those of other parts: one deleted, and
        // put back after a save gave its ids to a new one, or one on a copy
        // of its sheet.
        let mut strangers: HashSet<zcel_core::DrawingId> = HashSet::new();
        for drawing in book.drawings(sheet).filter(|d| d.carried.is_none()) {
            let Some(parts) = diagrams::parts(drawing) else {
                continue;
            };
            let is_own = parts.rels.iter().all(|rel| {
                let there = part_rels.by_id(&rel.id).filter(|r| r.kind == rel.kind);
                match &rel.target {
                    CarriedTarget::External(target) => {
                        there.is_some_and(|r| r.external && r.target == *target)
                    }
                    CarriedTarget::Part(at) => there.filter(|r| !r.external).is_some_and(|r| {
                        let name = r.part(dir_of(&part));
                        let ours = &parts.parts[*at].bytes;
                        bytes_of(&mut zip, &name).is_ok_and(|b| {
                            b[..] == ours[..] || super::damage::stands_for(&name, &b, ours)
                        })
                    }),
                }
            });
            if !is_own {
                strangers.insert(drawing.id);
            }
        }
        let keeps = |drawing: &Drawing| {
            drawing.source.as_ref().is_some_and(|(xml, _)| {
                merged
                    && !strangers.contains(&drawing.id)
                    && camera(drawing).is_none()
                    && !was_linked(drawing, xml)
                    && drawing.carried.is_none()
                    && of_its_sort(drawing, xml)
                    && (original.is_some() || copies(drawing))
                    && relationship_ids(xml).iter().all(|id| bound.contains(id))
            })
        };
        // Chart parts the kept elements use, which a new chart cannot.
        let mut claimed: HashSet<String> = book
            .drawings(sheet)
            .filter(|d| keeps(d))
            .filter_map(|d| Some((d, d.source.as_ref()?)))
            .flat_map(|(d, (xml, _))| {
                // No element names the drawing of a diagram: its data does.
                let parts = diagrams::parts(d).into_iter();
                let parts = parts.flat_map(|p| p.rels.iter().map(|r| r.id.clone()));
                relationship_ids(xml).into_iter().chain(parts)
            })
            .collect();
        let mut anchors: Vec<Child> = Vec::new();
        for drawing in book.drawings(sheet).filter(|d| can_be_written(book, d)) {
            if let Some((xml, was)) = &drawing.source
                && keeps(drawing)
            {
                let mut new = described(&with_props(xml, drawing), drawing);
                if *was != drawing.anchor {
                    new = moved(&new, &drawing.anchor);
                    if matches!(drawing.kind, DrawingKind::Chart(_)) {
                        new = with_stand_in(&new, place_of(book, sheet, &drawing.anchor));
                    }
                }
                if let DrawingKind::Shape(object) = &drawing.kind {
                    new = with_links(&new, object);
                }
                if let Some(number) = controls.get(&(sheet, drawing.id)) {
                    new = super::controls::renumbered(&new, *number);
                }
                if let DrawingKind::Control(control) = &drawing.kind {
                    new = super::controls::with_print(&new, control.prints);
                }
                anchors.push(Child {
                    name: Tag::parse(xml).map(|t| t.name).unwrap_or_default(),
                    xml: new,
                });
                if let (DrawingKind::Slicer(slicer), Some(kept)) =
                    (&drawing.kind, anchors.last_mut())
                {
                    kept.xml = super::slicers::renamed("slicer", &kept.xml, &slicer.name);
                }
                if let (DrawingKind::Timeline(timeline), Some(kept)) =
                    (&drawing.kind, anchors.last_mut())
                {
                    kept.xml = super::slicers::renamed("timeslicer", &kept.xml, &timeline.name);
                }
                continue;
            }
            if let DrawingKind::Slicer(slicer) = &drawing.kind {
                let of_table = book
                    .slicer_cache(&slicer.cache)
                    .is_some_and(|c| c.source != SlicerSource::Pivot);
                anchors.push(Child {
                    name: "xdr:twoCellAnchor".to_owned(),
                    xml: slicer_xml(drawing, &slicer.name, of_table, next_shape_id),
                });
                next_shape_id += 1;
                continue;
            }
            if let DrawingKind::Timeline(timeline) = &drawing.kind {
                anchors.push(Child {
                    name: "xdr:twoCellAnchor".to_owned(),
                    xml: timeline_xml(drawing, &timeline.name, next_shape_id),
                });
                next_shape_id += 1;
                continue;
            }
            // A copy goes in with what it carries.
            if let (Some((xml, was)), Some(carried)) = (
                &drawing.source,
                drawing.carried.as_ref().or(diagrams::parts(drawing)),
            ) && copies::of_its_sort(drawing, carried)
                && camera(drawing).is_none()
                && !was_linked(drawing, xml)
            {
                // One deleted and put back since has no more than its own
                // element, which a drawing part declares the names for.
                let declared = match drawing.carried {
                    Some(_) => None,
                    None => match &drawing.kind {
                        DrawingKind::Diagram(d) => Some(diagrams::declared(xml, &d.names)),
                        _ => None,
                    },
                };
                let xml = declared.as_deref().unwrap_or(xml);
                let mut new = match *was == drawing.anchor {
                    true => xml.to_string(),
                    false => moved(xml, &drawing.anchor),
                };
                if let DrawingKind::Shape(object) = &drawing.kind {
                    new = with_links(&new, object);
                    if !object.is_linked() {
                        new = copies::without_links(&new);
                    }
                }
                let new = described(&with_props(&new, drawing), drawing);
                // One of the file's sheet has its number, by which connectors
                // know it.
                let new = match rebound.contains(&(sheet, drawing.id)) {
                    true => new,
                    false => copies::renumbered(&new, &mut next_shape_id),
                };
                let mut carrier = copies::Carrier {
                    zip: &mut zip,
                    out: Out {
                        replaced: &mut replaced,
                        added: &mut added,
                        taken: &mut taken,
                        types: &mut types,
                    },
                    media: &mut media,
                    part: &part,
                    rels: &mut part_rels,
                    claimed: &mut claimed,
                };
                anchors.push(Child {
                    name: Tag::parse(xml).map(|t| t.name).unwrap_or_default(),
                    xml: carrier.bind(&new, drawing, carried, (book, sheet), &names),
                });
                continue;
            }
            if let DrawingKind::Chart(chart) = &drawing.kind {
                let newer = is_extended(chart);
                let (stem, chart_rel, chart_type) = match newer {
                    true => ("chartEx", CHART_EX_REL, CHART_EX_TYPE),
                    false => ("chart", CHART_REL, CHART_TYPE),
                };
                // A chart moved here from another sheet keeps its part:
                // the one an earlier save put here under its name, or the
                // one it had there.
                if let Some((file_sheet, was)) = &drawing.moved_from {
                    let here = original
                        .iter()
                        .flat_map(|doc| &doc.children)
                        .filter(|c| names_of(&c.xml).as_deref() == Some(drawing.name.as_str()))
                        .flat_map(|c| relationship_ids(&c.xml))
                        .filter(|id| !claimed.contains(id))
                        .find_map(|id| part_rels.by_id(&id))
                        .filter(|r| r.kind == chart_rel && !r.external)
                        .map(|r| (r.id.clone(), r.part(dir_of(&part))));
                    let mut out = Out {
                        replaced: &mut replaced,
                        added: &mut added,
                        taken: &mut taken,
                        types: &mut types,
                    };
                    let rid = match here {
                        Some((rid, name)) => {
                            let old = text(&mut zip, &name);
                            let palette = file_palette(&mut zip, &name);
                            let style = file_style(&mut zip, &name);
                            if let Some(new) = old.as_deref().and_then(|xml| {
                                rewritten(xml, chart, book, sheet, (palette, style), &names)
                            }) {
                                out.replaced.insert(name.clone(), new.into_bytes());
                            }
                            write_styles(&mut zip, &name, chart, old.as_deref(), &mut out);
                            Some(rid)
                        }
                        None => {
                            let there = copied_from.as_mut().and_then(|sources| {
                                let from = sources.drawing_part(*file_sheet)?;
                                let rel = relationship_ids(was)
                                    .iter()
                                    .find_map(|id| from.rels.by_id(id))
                                    .filter(|r| r.kind == chart_rel && !r.external)?;
                                Some((sources, rel.part(dir_of(&from.part))))
                            });
                            match there {
                                Some((sources, there)) => {
                                    let name = sources.copy_chart(
                                        &there, chart, book, sheet, &names, &mut zip, &mut out,
                                    )?;
                                    let rid = part_rels.fresh_id();
                                    part_rels.add(&rid, chart_rel, &relative(dir_of(&part), &name));
                                    Some(rid)
                                }
                                None => None,
                            }
                        }
                    };
                    if let Some(rid) = rid {
                        claimed.insert(rid.clone());
                        anchors.push(Child {
                            name: "xdr:twoCellAnchor".to_owned(),
                            xml: match newer {
                                true => frame_ex_xml(book, sheet, drawing, &rid, next_shape_id),
                                false => frame_xml(drawing, &rid, next_shape_id),
                            },
                        });
                        next_shape_id += 1;
                        continue;
                    }
                }
                let made = if newer {
                    crate::chart_ex::part(chart, book, sheet)
                } else {
                    super::chart_parts::part(chart, book, sheet)
                };
                let Some(xml) = made else {
                    continue;
                };
                // An earlier save of this very chart may have left its part,
                // the data in its caches perhaps since changed.
                let held = part_rels.all().into_iter().find(|r| {
                    r.kind == chart_rel
                        && !r.external
                        && !claimed.contains(&r.id)
                        && text(&mut zip, &r.part(dir_of(&part)))
                            .is_some_and(|x| without_caches(&x) == without_caches(&xml))
                });
                let rid = match held {
                    Some(rel) => {
                        let name = rel.part(dir_of(&part));
                        if text(&mut zip, &name).as_deref() != Some(xml.as_str()) {
                            replaced.insert(name.clone(), xml.into_bytes());
                        }
                        let mut out = Out {
                            replaced: &mut replaced,
                            added: &mut added,
                            taken: &mut taken,
                            types: &mut types,
                        };
                        write_styles(&mut zip, &name, chart, None, &mut out);
                        rel.id
                    }
                    None => {
                        let name = (1..)
                            .map(|n| format!("xl/charts/{stem}{n}.xml"))
                            .find(|name| !super::is_taken(&taken, name))
                            .expect("some number is free");
                        taken.insert(name.clone());
                        types.add_override(&name, chart_type);
                        let target =
                            format!("../charts/{}", name.rsplit('/').next().unwrap_or(&name));
                        added.push((name.clone(), xml.into_bytes()));
                        let mut out = Out {
                            replaced: &mut replaced,
                            added: &mut added,
                            taken: &mut taken,
                            types: &mut types,
                        };
                        write_styles(&mut zip, &name, chart, None, &mut out);
                        let rid = part_rels.fresh_id();
                        part_rels.add(&rid, chart_rel, &target);
                        rid
                    }
                };
                claimed.insert(rid.clone());
                anchors.push(Child {
                    name: "xdr:twoCellAnchor".to_owned(),
                    xml: match newer {
                        true => frame_ex_xml(book, sheet, drawing, &rid, next_shape_id),
                        false => frame_xml(drawing, &rid, next_shape_id),
                    },
                });
                next_shape_id += 1;
                continue;
            }
            let Some(picture) = drawing.kind.image() else {
                continue;
            };
            // The image may be in the package already: written by this
            // save, or by an earlier one for this very picture.
            let held = part_rels.all().into_iter().find(|r| {
                r.kind == IMAGE_REL
                    && !r.external
                    && bytes_of(&mut zip, &r.part(dir_of(&part)))
                        .is_ok_and(|bytes| bytes[..] == picture.bytes[..])
            });
            let rid = if let Some(rel) = held {
                rel.id
            } else {
                let name = match media.iter().find(|(p, _)| p == picture) {
                    Some((_, name)) => name.clone(),
                    None => {
                        let extension = picture.format.extension();
                        // A number no image has, whatever its extension.
                        let name = (1..)
                            .find(|n| {
                                let stem = format!("xl/media/image{n}.");
                                let there = |t: &String| {
                                    let start = t.get(..stem.len());
                                    start.is_some_and(|s| s.eq_ignore_ascii_case(&stem))
                                };
                                !taken.iter().any(there)
                            })
                            .map(|n| format!("xl/media/image{n}.{extension}"))
                            .expect("some number is free");
                        taken.insert(name.clone());
                        if types.type_of(&name).is_none() {
                            types.add_default(extension, picture.format.mime());
                        }
                        added.push((name.clone(), picture.bytes.to_vec()));
                        media.push((picture.clone(), name.clone()));
                        name
                    }
                };
                let target = format!("../media/{}", name.rsplit('/').next().unwrap_or(&name));
                match part_rels
                    .all()
                    .into_iter()
                    .find(|r| r.kind == IMAGE_REL && r.target == target)
                {
                    Some(rel) => rel.id,
                    None => {
                        let rid = part_rels.fresh_id();
                        part_rels.add(&rid, IMAGE_REL, &target);
                        rid
                    }
                }
            };
            // What was done to a picture is in its element, which goes with
            // it into a part that has none of what else it named.
            let looks = drawing
                .source
                .as_ref()
                .filter(|_| drawing.kind.plain_picture().is_none())
                .and_then(|(xml, _)| edits::rebound(xml, &rid));
            let xml = match looks {
                Some(xml) => {
                    let xml =
                        described(&with_props(&moved(&xml, &drawing.anchor), drawing), drawing);
                    copies::renumbered(&xml, &mut next_shape_id)
                }
                None => {
                    next_shape_id += 1;
                    picture_xml(drawing, &rid, next_shape_id - 1)
                }
            };
            let xml = match drawing.kind.pictured_cells().zip(camera(drawing)) {
                Some((cells, number)) => super::linked_pictures::with_camera(&xml, cells, number),
                None => super::linked_pictures::without_camera(&xml),
            };
            anchors.push(Child {
                name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
                xml,
            });
        }

        // The images only pictures showed. An image a shape is filled with
        // stays: a shape brought back by an undo is written from its
        // element alone, where a picture has its image in the book.
        let pictures: HashSet<String> = {
            let named = |alone: bool| {
                let children = original.iter().flat_map(|doc| &doc.children);
                children
                    .filter(move |c| is_picture(&c.xml) == alone)
                    .flat_map(|c| relationship_ids(&c.xml))
            };
            let others: HashSet<String> = named(false).collect();
            named(true).filter(|id| !others.contains(id)).collect()
        };
        let doc = match original.or_else(|| copy_of.as_ref().map(|from| from.doc.clone())) {
            Some(mut doc) if copy_of.is_some() => {
                doc.children = anchors;
                doc
            }
            Some(mut doc) => {
                // Nothing moved, came or went: the part stays as it is.
                if doc.children.len() == anchors.len()
                    && doc
                        .children
                        .iter()
                        .zip(&anchors)
                        .all(|(a, b)| a.xml == b.xml)
                {
                    continue;
                }
                doc.children = anchors;
                doc
            }
            None => Doc {
                children: anchors,
                ..Doc::empty_drawing()
            },
        };
        // A chart part no anchor names goes: the part an earlier save wrote
        // for a new chart since changed (written afresh above), or the part
        // of a chart deleted from the sheet. So does an image no picture
        // shows any more, that a compressed one takes less room in the file.
        let mut used: HashSet<String> = doc
            .children
            .iter()
            .flat_map(|c| relationship_ids(&c.xml))
            .collect();
        // The drawing of a diagram is named by its data, no element. One
        // whose data cannot be read keeps what there is.
        let mut all_known = true;
        for rel in part_rels.all() {
            if !rel.kind.ends_with("/diagramData") || rel.external || !used.contains(&rel.id) {
                continue;
            }
            let out = Out {
                replaced: &mut replaced,
                added: &mut added,
                taken: &mut taken,
                types: &mut types,
            };
            let data = out.text(&mut zip, &rel.part(dir_of(&part)));
            match data.as_deref().and_then(diagram_drawing) {
                Some(id) => {
                    used.insert(id);
                }
                None => all_known = false,
            }
        }
        let unused = |r: &super::Rel| {
            let goes = match &*r.kind {
                kind if diagrams::is_part(kind) => all_known,
                CHART_REL | CHART_EX_REL => true,
                IMAGE_REL | HD_PHOTO_REL => pictures.contains(&r.id),
                _ => false,
            };
            goes && !r.external && !used.contains(&r.id)
        };
        for rel in part_rels.all().into_iter().filter(|r| unused(r)) {
            removed.insert(rel.part(dir_of(&part)));
        }
        part_rels.remove(unused);
        // A part nothing changed in keeps the bytes it had: what was
        // read with bad text replaced is not written over with the
        // replacements.
        let xml = doc.to_xml();
        if original_xml.as_deref() != Some(xml.as_str()) {
            put(&mut replaced, &mut added, &part, xml, existing.is_some());
        }
        let rels_xml = part_rels.to_xml();
        if part_rels_xml.is_some() || !part_rels.all().is_empty() {
            put(
                &mut replaced,
                &mut added,
                &part_rels_name,
                rels_xml,
                part_rels_xml.is_some(),
            );
        }
        if existing.is_none() {
            // Bind the new part in: a relationship, a content type and the
            // sheet's `<drawing>` element in its place.
            types.add_override(&part, DRAWING_TYPE);
            let rid = sheet_rels.fresh_id();
            sheet_rels.add(
                &rid,
                DRAWING_REL,
                &format!("../drawings/{}", part.rsplit('/').next().unwrap_or(&part)),
            );
            put(
                &mut replaced,
                &mut added,
                &sheet_rels_name,
                sheet_rels.to_xml(),
                sheet_rels_xml.is_some(),
            );
            let sheet_xml = required(&mut zip, &entry.part)?;
            let mut sheet_doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(&entry.part))?;
            let order = |name: &str| order.iter().position(|n| *n == local(name));
            let place = order("drawing");
            let at = sheet_doc
                .children
                .iter()
                .position(|c| order(&c.name) > place)
                .unwrap_or(sheet_doc.children.len());
            let prefix = sheet_doc
                .root
                .attrs
                .iter()
                .find(|(k, v)| k.starts_with("xmlns:") && v == R_NS)
                .map(|(k, _)| k["xmlns:".len()..].to_owned());
            let xml = match prefix {
                Some(prefix) => format!(r#"<drawing {prefix}:id="{rid}"/>"#),
                None => format!(r#"<drawing xmlns:r="{R_NS}" r:id="{rid}"/>"#),
            };
            sheet_doc.children.insert(
                at,
                Child {
                    name: "drawing".to_owned(),
                    xml,
                },
            );
            replaced.insert(entry.part.clone(), sheet_doc.to_xml().into_bytes());
        }
    }
    if replaced.is_empty() && added.is_empty() {
        return Ok(package);
    }
    let removed = with_dependents(&mut zip, removed, &taken, &replaced);
    for name in &removed {
        types.remove_part(name);
        replaced.remove(name);
    }
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    rewrite_zip(&mut zip, replaced, &removed, added)
}

/// `parts` with their relationships parts and the parts those name (a
/// chart's style and colours, its shapes, its embedded workbook), followed
/// as far as they go, short of any part some other relationship in the
/// package still names. `replaced` holds relationships parts as this save
/// rewrites them.
pub(super) fn with_dependents(
    zip: &mut Zip<'_>,
    parts: HashSet<String>,
    names: &HashSet<String>,
    replaced: &HashMap<String, Vec<u8>>,
) -> HashSet<String> {
    // What a relationships part names, read as this save leaves it.
    let mut targets = |rels: &str| -> Vec<String> {
        let xml = match replaced.get(rels) {
            Some(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            None => text(zip, rels),
        };
        let base = rels
            .strip_suffix(".rels")
            .and_then(|r| r.rsplit_once("/_rels/"))
            .map(|(dir, _)| dir.to_owned())
            .unwrap_or_default();
        xml.as_deref()
            .and_then(Rels::parse)
            .map(|r| {
                r.all()
                    .into_iter()
                    .filter(|rel| !rel.external)
                    .map(|rel| rel.part(&base))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut gone = HashSet::new();
    let mut queue: Vec<String> = parts.into_iter().collect();
    while let Some(part) = queue.pop() {
        if !gone.insert(part.clone()) {
            continue;
        }
        let rels = rels_part(&part);
        if names.contains(&rels) {
            gone.insert(rels.clone());
            queue.extend(targets(&rels));
        }
    }
    // Keep whatever a relationship outside the removed parts still names.
    let all_rels: Vec<String> = names
        .iter()
        .filter(|n| n.ends_with(".rels") && !gone.contains(*n))
        .cloned()
        .collect();
    let still: HashSet<String> = all_rels.iter().flat_map(|r| targets(r)).collect();
    gone.retain(|p| !still.contains(p));
    // A kept part keeps its relationships.
    let kept_rels: Vec<String> = gone
        .iter()
        .filter(|p| {
            p.strip_suffix(".rels")
                .and_then(|r| r.rsplit_once("/_rels/"))
                .is_some_and(|(dir, name)| !gone.contains(&format!("{dir}/{name}")))
        })
        .cloned()
        .collect();
    for rels in kept_rels {
        gone.remove(&rels);
    }
    gone
}

/// Whether a sheet is a copy whose drawings were read from another
/// sheet's drawing part in the file.
fn is_copy(book: &Book, sheet: zcel_core::SheetId) -> bool {
    book.file_sheet_id(sheet).is_none() && book.drawings_file_sheet(sheet).is_some()
}

/// The file a book was loaded from, read for the drawing parts its sheets
/// had, which copies of those sheets take their drawings from.
struct Sources<'a> {
    zip: Zip<'a>,
    types: Types,
    /// The part of each worksheet and chart sheet, by `sheetId`.
    sheets: HashMap<u32, String>,
}

/// A sheet's drawing part in the file, with its relationships.
struct DrawingPart {
    part: String,
    doc: Doc,
    rels: Rels,
}

impl<'a> Sources<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
        let workbook =
            Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
        let rels = Rels::parse(&required(&mut zip, WORKBOOK_RELS)?)
            .ok_or_else(|| malformed(WORKBOOK_RELS))?;
        let types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
            .ok_or_else(|| malformed(CONTENT_TYPES))?;
        let sheets = sheet_entries(&workbook, &rels)
            .into_iter()
            .filter(|s| s.kind.ends_with("/worksheet") || s.kind.ends_with("/chartsheet"))
            .map(|s| (s.sheet_id, s.part))
            .collect();
        Ok(Self { zip, types, sheets })
    }

    /// The drawing part of the sheet the file gave `sheet_id`, if it has
    /// one that can be read.
    fn drawing_part(&mut self, sheet_id: u32) -> Option<DrawingPart> {
        let sheet = self.sheets.get(&sheet_id)?;
        let part = Rels::parse(&text(&mut self.zip, &rels_part(sheet))?)?
            .all()
            .into_iter()
            .find(|r| r.kind.ends_with("/drawing") && !r.external)?
            .part(dir_of(sheet));
        let doc = Doc::parse(&text(&mut self.zip, &part)?)?;
        let rels = match text(&mut self.zip, &rels_part(&part)) {
            Some(xml) => Rels::parse(&xml)?,
            None => Rels::empty(),
        };
        Some(DrawingPart { part, doc, rels })
    }

    /// Copies `part` of the file into the package under a name not
    /// `taken`, with what it refers to in turn, and returns the copy's
    /// name. An image is not copied: the copy shows the one there is, as
    /// Excel's copies do. `copied` holds what this copy has copied
    /// already, by the original's name.
    fn copy_part(
        &mut self,
        part: &str,
        copied: &mut HashMap<String, String>,
        taken: &mut HashSet<String>,
        types: &mut Types,
        added: &mut Vec<(String, Vec<u8>)>,
    ) -> Result<String, Error> {
        self.copy_chain(part, MOST_LINKS, copied, taken, types, added)
    }

    /// The same for a part `links` links from the deepest that is copied:
    /// past that the copy shows the file's own, as it does images.
    fn copy_chain(
        &mut self,
        part: &str,
        links: usize,
        copied: &mut HashMap<String, String>,
        taken: &mut HashSet<String>,
        types: &mut Types,
        added: &mut Vec<(String, Vec<u8>)>,
    ) -> Result<String, Error> {
        if part.starts_with("xl/media/") || links == 0 {
            return Ok(part.to_owned());
        }
        if let Some(name) = copied.get(part) {
            return Ok(name.clone());
        }
        let name = fresh_part(part, taken);
        taken.insert(name.clone());
        copied.insert(part.to_owned(), name.clone());
        let bytes = bytes_of(&mut self.zip, part)?;
        match self.types.override_of(part) {
            Some(content_type) => types.add_override(&name, &content_type),
            None => {
                if let Some(extension) = name.rsplit('.').next()
                    && types.type_of(&name).is_none()
                    && let Some(content_type) = self.types.type_of(part)
                {
                    types.add_default(extension, &content_type);
                }
            }
        }
        let rels_name = rels_part(part);
        if let Some(xml) = text(&mut self.zip, &rels_name) {
            let mut rels = Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?;
            for child in rels.children_mut() {
                let Some((mut tag, inner)) = split_element(&child.xml) else {
                    continue;
                };
                if tag.get("TargetMode").as_deref() == Some("External") {
                    continue;
                }
                let Some(target) = tag.get("Target") else {
                    continue;
                };
                let to = resolve(dir_of(part), &target);
                let new = self.copy_chain(&to, links - 1, copied, taken, types, added)?;
                if new != to {
                    tag.set("Target", escape(&relative(dir_of(&name), &new)));
                    child.xml = tag.to_xml(inner);
                }
            }
            taken.insert(rels_part(&name));
            added.push((rels_part(&name), rels.to_xml().into_bytes()));
        }
        added.push((name.clone(), bytes));
        Ok(name)
    }
}

impl Sources<'_> {
    /// Copies the chart part `part` with all it refers to, as `chart`, on
    /// `sheet`, now has it, and returns the copy's name.
    #[allow(clippy::too_many_arguments)]
    fn copy_chart(
        &mut self,
        part: &str,
        chart: &Chart,
        book: &Book,
        sheet: zcel_core::SheetId,
        names: &crate::chart_ex::Names,
        zip: &mut Zip<'_>,
        out: &mut Out<'_>,
    ) -> Result<String, Error> {
        let name = self.copy_part(part, &mut HashMap::new(), out.taken, out.types, out.added)?;
        let was = text(&mut self.zip, part);
        let beside = (
            file_palette(&mut self.zip, part),
            file_style(&mut self.zip, part),
        );
        if let Some(new) = was
            .as_deref()
            .and_then(|xml| rewritten(xml, chart, book, sheet, beside, names))
        {
            out.put(&name, new.into_bytes(), false);
        }
        write_styles(zip, &name, chart, was.as_deref(), out);
        Ok(name)
    }
}

/// The target a relationship from a part in `dir` gives `part`.
pub(super) fn relative(dir: &str, part: &str) -> String {
    let from: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    let to: Vec<&str> = part.split('/').filter(|s| !s.is_empty()).collect();
    let common = from
        .iter()
        .zip(&to)
        .take_while(|(a, b)| a == b)
        .count()
        .min(to.len().saturating_sub(1));
    let mut out: Vec<&str> = vec![".."; from.len() - common];
    out.extend(&to[common..]);
    out.join("/")
}

/// A chart part with the values it caches beside each formula left out.
fn without_caches(xml: &str) -> String {
    let mut out = xml.to_owned();
    for name in ["c:strCache", "c:numCache"] {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        while let Some(start) = out.find(&open) {
            let Some(end) = out[start..].find(&close).map(|e| start + e + close.len()) else {
                break;
            };
            out.replace_range(start..end, "");
        }
    }
    out
}

impl Doc {
    /// A drawing part with nothing in it yet.
    fn empty_drawing() -> Self {
        Self {
            prolog: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".to_owned(),
            root: Tag {
                name: "xdr:wsDr".to_owned(),
                attrs: vec![
                    ("xmlns:xdr".to_owned(), XDR_NS.to_owned()),
                    ("xmlns:a".to_owned(), A_NS.to_owned()),
                ],
            },
            children: Vec::new(),
        }
    }
}

/// Whether an anchor holds a picture alone.
fn is_picture(xml: &str) -> bool {
    !xml.contains("grpSp>") && xml.contains("nvPicPr>")
}

/// Whether the book holds all of a drawing, so that it can be written
/// without the file it came from: a picture, a chart, a slicer or a
/// timeline.
fn is_whole(drawing: &Drawing) -> bool {
    matches!(
        drawing.kind,
        DrawingKind::Picture(_)
            | DrawingKind::Chart(_)
            | DrawingKind::Slicer(_)
            | DrawingKind::Timeline(_)
    )
}

/// Whether a drawing has all it shows in the book: a slicer or a
/// timeline whose PivotTables are gone may not.
fn can_be_written(book: &Book, drawing: &Drawing) -> bool {
    match &drawing.kind {
        DrawingKind::Slicer(slicer) => super::slicers::is_writable(book, slicer),
        DrawingKind::Timeline(timeline) => super::timelines::is_writable(book, timeline),
        _ => true,
    }
}

/// Where a save puts the parts it changes and adds.
pub(super) struct Out<'a> {
    pub(super) replaced: &'a mut HashMap<String, Vec<u8>>,
    pub(super) added: &'a mut Vec<(String, Vec<u8>)>,
    pub(super) taken: &'a mut HashSet<String>,
    pub(super) types: &'a mut Types,
}

impl Out<'_> {
    /// Part `name` as this save has it so far.
    fn text(&self, zip: &mut Zip<'_>, name: &str) -> Option<String> {
        let added = || self.added.iter().find(|(n, _)| n == name).map(|(_, b)| b);
        self.replaced
            .get(name)
            .or_else(added)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .or_else(|| text(zip, name))
    }

    /// Gives part `name` new content; `exists` says whether there is one.
    fn put(&mut self, name: &str, bytes: Vec<u8>, exists: bool) {
        match self.added.iter_mut().find(|(n, _)| n == name) {
            Some((_, old)) => *old = bytes,
            None if exists => {
                self.replaced.insert(name.to_owned(), bytes);
            }
            None => self.added.push((name.to_owned(), bytes)),
        }
    }
}

/// The chart part `xml`, of a chart in the palette and style `beside` it,
/// as `chart` now has it; `None` when it says the same.
fn rewritten(
    xml: &str,
    chart: &Chart,
    book: &Book,
    sheet: zcel_core::SheetId,
    beside: (u32, Option<u32>),
    names: &crate::chart_ex::Names,
) -> Option<String> {
    if is_extended(chart) {
        crate::chart_ex::patched(xml, chart, book, sheet, names)
    } else {
        super::chart_parts::saved(xml, chart, book, sheet, beside)
    }
}

/// The name an anchor element gives its object.
pub(super) fn names_of(xml: &str) -> Option<String> {
    let at = xml.find("cNvPr ")?;
    let end = xml[at..].find('>')?;
    Tag::parse(&format!("<{}", &xml[at..][..=end]))?.get("name")
}

/// The palette the colours part beside chart part `chart_part` names,
/// or the default when it has none.
fn file_palette(zip: &mut Zip<'_>, chart_part: &str) -> u32 {
    use zcel_core::chart::palette as p;
    text(zip, &rels_part(chart_part))
        .as_deref()
        .and_then(Rels::parse)
        .and_then(|rels| {
            let rel = rels
                .all()
                .into_iter()
                .find(|r| !r.external && r.kind == COLORS_REL)?;
            text(zip, &rel.part(dir_of(chart_part)))
        })
        .and_then(|x| p::read_colors_part(&x))
        .unwrap_or(p::DEFAULT_PALETTE)
}

/// The style the style part beside chart part `chart_part` names.
fn file_style(zip: &mut Zip<'_>, chart_part: &str) -> Option<u32> {
    let rels = Rels::parse(&text(zip, &rels_part(chart_part))?)?;
    let rel = rels
        .all()
        .into_iter()
        .find(|r| !r.external && r.kind == STYLE_REL)?;
    styles::style_id(&text(zip, &rel.part(dir_of(chart_part)))?)
}

/// Gives the chart part `chart_part` the colours part of `chart`'s
/// palette and, when zcel wrote it in a style, the style part, as Excel
/// writes them beside every chart.
/// `was` is what the chart part said before this save, if it was there.
fn write_styles(
    zip: &mut Zip<'_>,
    chart_part: &str,
    chart: &Chart,
    was: Option<&str>,
    out: &mut Out<'_>,
) {
    let style = chart
        .style
        .filter(|id| styles::has_style(chart, *id))
        .and_then(|id| Some((id, styles::style_part(id)?)))
        // Excel opens no chart of the newer kinds without one.
        .or_else(|| styles::extended_style(chart));
    // A chart of those in a style of its own, which zcel does not read,
    // keeps it as long as it is of its kind.
    let has_part = out
        .text(zip, &rels_part(chart_part))
        .as_deref()
        .and_then(Rels::parse)
        .is_some_and(|rels| {
            rels.all()
                .iter()
                .any(|r| !r.external && r.kind == STYLE_REL)
        });
    let keeps = has_part && was.is_some_and(|xml| crate::chart_ex::is_of_kind(xml, chart));
    let style = style.filter(|_| !keeps);
    let always = style.is_some() && !has_part;
    write_palette(zip, chart_part, chart.palette, always, out);
    let Some((id, part)) = style else {
        return;
    };
    let rels_name = rels_part(chart_part);
    let rels_xml = out.text(zip, &rels_name);
    let mut rels = rels_xml
        .as_deref()
        .and_then(Rels::parse)
        .unwrap_or_else(Rels::empty);
    if let Some(rel) = rels
        .all()
        .into_iter()
        .find(|r| !r.external && r.kind == STYLE_REL)
    {
        let name = rel.part(dir_of(chart_part));
        if out.text(zip, &name).as_deref().and_then(styles::style_id) != Some(id) {
            out.put(&name, part.as_bytes().to_vec(), true);
        }
        return;
    }
    let name = (1..)
        .map(|n| format!("xl/charts/style{n}.xml"))
        .find(|name| !super::is_taken(out.taken, name))
        .expect("some number is free");
    out.taken.insert(name.clone());
    out.types.add_override(&name, STYLE_TYPE);
    let rid = rels.fresh_id();
    rels.add(&rid, STYLE_REL, name.rsplit('/').next().unwrap_or(&name));
    out.added.push((name, part.as_bytes().to_vec()));
    out.put(&rels_name, rels.to_xml().into_bytes(), rels_xml.is_some());
}

/// Gives the chart part `chart_part` the colours part of `palette`, as
/// Excel's Change Colors writes it: the one it has rewritten when it
/// names another palette, or a new one beside it when it has none and the
/// palette is not the default (a chart without one takes that) or the
/// chart has a style part (`always`), which Excel writes it beside.
fn write_palette(
    zip: &mut Zip<'_>,
    chart_part: &str,
    palette: u32,
    always: bool,
    out: &mut Out<'_>,
) {
    use zcel_core::chart::palette as p;
    let rels_name = rels_part(chart_part);
    let rels_xml = out.text(zip, &rels_name);
    let mut rels = rels_xml
        .as_deref()
        .and_then(Rels::parse)
        .unwrap_or_else(Rels::empty);
    let colors = rels
        .all()
        .into_iter()
        .find(|r| !r.external && r.kind == COLORS_REL);
    if let Some(rel) = colors {
        let name = rel.part(dir_of(chart_part));
        let had = out.text(zip, &name).and_then(|x| p::read_colors_part(&x));
        if had.unwrap_or(p::DEFAULT_PALETTE) != palette {
            out.put(&name, p::colors_part(palette).into_bytes(), true);
        }
        return;
    }
    if palette == p::DEFAULT_PALETTE && !always {
        return;
    }
    let name = (1..)
        .map(|n| format!("xl/charts/colors{n}.xml"))
        .find(|name| !super::is_taken(out.taken, name))
        .expect("some number is free");
    out.taken.insert(name.clone());
    out.types.add_override(&name, COLORS_TYPE);
    let rid = rels.fresh_id();
    rels.add(&rid, COLORS_REL, name.rsplit('/').next().unwrap_or(&name));
    out.added.push((name, p::colors_part(palette).into_bytes()));
    out.put(&rels_name, rels.to_xml().into_bytes(), rels_xml.is_some());
}

/// Files `xml` as the new content of `name`: replacing the entry the
/// package has, or as a new one.
fn put(
    replaced: &mut HashMap<String, Vec<u8>>,
    added: &mut Vec<(String, Vec<u8>)>,
    name: &str,
    xml: String,
    exists: bool,
) {
    if exists {
        replaced.insert(name.to_owned(), xml.into_bytes());
    } else {
        added.push((name.to_owned(), xml.into_bytes()));
    }
}

/// Whether an attribute names a relationship: `r:embed`, `r:id`, `r:link`
/// and, in a legacy drawing, `o:relid`.
fn names_relationship(key: &str) -> bool {
    key.starts_with("r:") || key == "o:relid"
}

/// The name of the attribute whose `=` is at `at`. One longer than any
/// that names a relationship is cut short, so that text without a space in
/// it is not gone through once for each `=` it has.
pub(super) fn key_before(xml: &str, at: usize) -> &str {
    const LONGEST: usize = 64;
    let bytes = &xml.as_bytes()[..at];
    let from = at.saturating_sub(LONGEST);
    match bytes[from..].iter().rposition(|b| b" <\t\r\n".contains(b)) {
        Some(place) => &xml[from + place + 1..at],
        None if from == 0 => &xml[..at],
        None => "",
    }
}

/// The relationship ids an element names.
pub(super) fn relationship_ids(xml: &str) -> Vec<String> {
    xml.match_indices("=\"")
        .filter_map(|(at, _)| {
            if !names_relationship(key_before(xml, at)) {
                return None;
            }
            let value = &xml[at + 2..];
            Some(value[..value.find('"')?].to_owned())
        })
        .collect()
}

/// The ids the non-visual properties in `xml` give their objects.
fn shape_ids(xml: &str) -> Vec<u32> {
    xml.match_indices("cNvPr ")
        .filter_map(|(at, _)| {
            let end = xml[at..].find('>')?;
            Tag::parse(&format!("<{}", &xml[at..][..=end]))?
                .get("id")?
                .parse()
                .ok()
        })
        .collect()
}

pub(super) fn marker_xml(prefix: &str, m: Marker) -> String {
    format!(
        "<{prefix}col>{}</{prefix}col><{prefix}colOff>{}</{prefix}colOff>\
         <{prefix}row>{}</{prefix}row><{prefix}rowOff>{}</{prefix}rowOff>",
        m.col, m.col_off, m.row, m.row_off
    )
}

/// An anchor element as written, moved to `anchor`: every `from` and `to`
/// in it (a wrapped anchor has them in its choice and in its fallback),
/// and the extent or position an anchor without corners has.
fn moved(xml: &str, anchor: &Anchor) -> String {
    let mut out = of_kind(xml, anchor);
    let xml = &out.clone()[..];
    // The prefix the element's names carry, e.g. `xdr:`.
    let prefixes: Vec<String> = {
        let mut found = Vec::new();
        for (at, _) in xml.match_indices("from>") {
            let start = xml[..at].rfind('<').map_or(at, |s| s + 1);
            let prefix = xml[start..at].trim_start_matches('/').to_owned();
            if !found.contains(&prefix) && (prefix.is_empty() || prefix.ends_with(':')) {
                found.push(prefix);
            }
        }
        if found.is_empty() {
            found.push(
                Tag::parse(xml)
                    .and_then(|t| t.name.rsplit_once(':').map(|(p, _)| format!("{p}:")))
                    .unwrap_or_default(),
            );
        }
        found
    };
    let set_inner = |out: &mut String, name: &str, inner: &dyn Fn(&str) -> String| {
        for prefix in &prefixes {
            let (open, close) = (format!("<{prefix}{name}>"), format!("</{prefix}{name}>"));
            let mut from = 0;
            while let Some(start) = out[from..].find(&open).map(|s| from + s + open.len()) {
                let Some(end) = out[start..].find(&close).map(|e| start + e) else {
                    break;
                };
                let new = inner(prefix);
                out.replace_range(start..end, &new);
                from = start + new.len() + close.len();
            }
        }
    };
    // Sets two attributes on each empty `name` element directly inside
    // the anchor (not the `a:ext` deeper in the object).
    let set_pair = |out: &mut String, name: &str, keys: (&str, &str), values: (i64, i64)| {
        for prefix in &prefixes {
            let open = format!("<{prefix}{name} ");
            let mut from = 0;
            while let Some(start) = out[from..].find(&open).map(|s| from + s) {
                let Some(end) = out[start..].find('>').map(|e| start + e + 1) else {
                    break;
                };
                let new = match Tag::parse(&out[start..end]) {
                    Some(mut tag) => {
                        tag.set(keys.0, values.0.to_string());
                        tag.set(keys.1, values.1.to_string());
                        tag.to_xml("")
                    }
                    None => out[start..end].to_owned(),
                };
                out.replace_range(start..end, &new);
                from = start + new.len();
            }
        }
    };
    match anchor {
        Anchor::TwoCell {
            from,
            to,
            size,
            follows,
        } => {
            out = with_follows(&out, *follows);
            set_inner(&mut out, "from", &|p| marker_xml(p, *from));
            set_inner(&mut out, "to", &|p| marker_xml(p, *to));
            if let Some(size) = size {
                out = with_own_size(&out, *size);
            }
        }
        Anchor::OneCell { from, size } => {
            set_inner(&mut out, "from", &|p| marker_xml(p, *from));
            set_pair(&mut out, "ext", ("cx", "cy"), *size);
            out = with_own_size(&out, *size);
        }
        Anchor::Absolute { pos, size } => {
            set_pair(&mut out, "pos", ("x", "y"), *pos);
            set_pair(&mut out, "ext", ("cx", "cy"), *size);
            out = with_own_size(&out, *size);
        }
    }
    out
}

/// How long a chain of parts, each naming the next, a copy follows. A
/// chart with its style and colours, or a diagram, takes two or three; one
/// without an end was made to use up the stack.
pub(super) const MOST_LINKS: usize = 32;

/// An anchor element made one of the kind `anchor` is, with its corners or
/// its place and size, when it was one of another kind. What it holds, and
/// a wrapper around it, stay as written.
fn of_kind(xml: &str, anchor: &Anchor) -> String {
    of_kind_within(xml, anchor, MOST_WRAPPERS)
}

/// How many wrappers an anchor may be in: more than the two there are, a
/// choice and the way chosen, one in another.
const MOST_WRAPPERS: usize = 8;

fn of_kind_within(xml: &str, anchor: &Anchor, wrappers: usize) -> String {
    let Some((mut tag, inner)) = split_element(xml) else {
        return xml.to_owned();
    };
    let kind = match anchor {
        Anchor::TwoCell { .. } => "twoCellAnchor",
        Anchor::OneCell { .. } => "oneCellAnchor",
        Anchor::Absolute { .. } => "absoluteAnchor",
    };
    match local(&tag.name) {
        "AlternateContent" | "Choice" | "Fallback" if wrappers > 0 => {
            let parts = children(xml).into_iter();
            let inner: String = parts
                .map(|c| of_kind_within(&c.xml, anchor, wrappers - 1))
                .collect();
            return tag.to_xml(&inner);
        }
        "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor" if local(&tag.name) != kind => {}
        _ => return xml.to_owned(),
    }
    debug_assert!(!inner.is_empty());
    let prefix = tag.name.rsplit_once(':').map_or("", |(p, _)| p);
    let prefix = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}:")
    };
    tag.name = format!("{prefix}{kind}");
    tag.remove("editAs");
    let corner = |name: &str, m: Marker| {
        let inner = marker_xml(&prefix, m);
        format!("<{prefix}{name}>{inner}</{prefix}{name}>")
    };
    let size = |(cx, cy): (i64, i64)| format!(r#"<{prefix}ext cx="{cx}" cy="{cy}"/>"#);
    let mut out = match *anchor {
        Anchor::TwoCell { from, to, .. } => corner("from", from) + &corner("to", to),
        Anchor::OneCell { from, size: s } => corner("from", from) + &size(s),
        Anchor::Absolute { pos, size: s } => {
            format!(r#"<{prefix}pos x="{}" y="{}"/>"#, pos.0, pos.1) + &size(s)
        }
    };
    for part in children(xml) {
        if !matches!(local(&part.name), "from" | "to" | "ext" | "pos") {
            out.push_str(&part.xml);
        }
    }
    tag.to_xml(&out)
}

/// `xml` with its anchor saying what it does when the cells under it move.
fn with_follows(xml: &str, follows: Follows) -> String {
    let Some(start) = xml
        .find("twoCellAnchor")
        .and_then(|at| xml[..at].rfind('<'))
    else {
        return xml.to_owned();
    };
    let Some(end) = xml[start..].find('>').map(|e| start + e + 1) else {
        return xml.to_owned();
    };
    let Some(mut tag) = Tag::parse(&xml[start..end]) else {
        return xml.to_owned();
    };
    let word = match follows {
        Follows::MoveAndSize => "twoCell",
        Follows::Move => "oneCell",
        Follows::Stay => "absolute",
    };
    if tag.get("editAs").as_deref().unwrap_or("twoCell") == word {
        return xml.to_owned();
    }
    tag.set("editAs", word);
    let whole = tag.to_xml(" ");
    let open = whole.find('>').map_or(whole.len(), |e| e + 1);
    format!("{}{}{}", &xml[..start], &whole[..open], &xml[end..])
}

/// `xml` with the extent the object's own transform gives set to `size`,
/// the size of the box around it. A transform with no extent (a chart's
/// frame has zeros) is left, as are the transforms of a group's members,
/// which are in the group's own plane. A wrapped anchor has the object in
/// its choice and in its fallback.
fn with_own_size(xml: &str, size: (i64, i64)) -> String {
    let set = |part: &str| -> String {
        let Some((start, end)) = own_extent(part) else {
            return part.to_owned();
        };
        let Some(mut tag) = Tag::parse(&part[start..end]) else {
            return part.to_owned();
        };
        if tag.get("cx").is_none_or(|v| v == "0") {
            return part.to_owned();
        }
        let (w, h) = if is_sideways(part) {
            (size.1, size.0)
        } else {
            size
        };
        tag.set("cx", w.to_string());
        tag.set("cy", h.to_string());
        format!("{}{}{}", &part[..start], tag.to_xml(""), &part[end..])
    };
    let wrapped = Tag::parse(xml).is_some_and(|t| local(&t.name) == "AlternateContent");
    match xml.rfind(":Fallback>").filter(|_| wrapped) {
        Some(end) => {
            // From the last closing tag back to where the fallback starts.
            let at = xml[..end].rfind(":Fallback").unwrap_or(end);
            format!("{}{}", set(&xml[..at]), set(&xml[at..]))
        }
        None => set(xml),
    }
}

/// Where an anchor puts its object on `sheet`, and how large that is, in
/// the sizes Excel gives the columns and rows.
pub(super) fn place_of(book: &Book, sheet: SheetId, anchor: &Anchor) -> ((i64, i64), (i64, i64)) {
    const EMU: f64 = zcel_core::EMU_PER_PIXEL as f64;
    let geometry = zcel_core::print::Geometry::WINDOWS;
    let col = |c: u32| f64::from(book.col_px(sheet, c, &geometry));
    let row = |r: u32| match book.is_row_hidden(sheet, r) {
        true => 0.,
        false => f64::from(book.row_points(sheet, r)) * 96. / 72.,
    };
    let at = |m: Marker| {
        // The lines that have a size of their own, and the others at once:
        // there can be a million before it.
        let before = |own: &mut dyn Iterator<Item = (u32, bool)>,
                      hidden: u32,
                      to: u32,
                      usual: f64,
                      size: &dyn Fn(u32) -> f64| {
            let (mut sum, mut plain) = (0., to - hidden);
            for (line, hidden) in own {
                if !hidden {
                    sum += size(line);
                    plain -= 1;
                }
            }
            (sum + f64::from(plain) * usual) * EMU
        };
        let cols = &mut book
            .col_widths_in(sheet, 0..m.col)
            .map(|(c, _)| (c, book.is_col_hidden(sheet, c)));
        let hidden = book.hidden_cols_in(sheet, 0..m.col);
        let usual = f64::from(book.usual_col_px(sheet, &geometry));
        let x = before(cols, hidden, m.col, usual, &col);
        let rows = &mut book
            .row_heights_in(sheet, 0..m.row)
            .map(|(r, _)| (r, book.is_row_hidden(sheet, r)));
        let hidden = book.hidden_rows_in(sheet, 0..m.row);
        let usual = f64::from(book.default_row_height(sheet)) * 96. / 72.;
        let y = before(rows, hidden, m.row, usual, &row);
        let into = |off: i64, size: f64| (off as f64).clamp(0., size * EMU);
        (
            (x + into(m.col_off, col(m.col))).round() as i64,
            (y + into(m.row_off, row(m.row))).round() as i64,
        )
    };
    match *anchor {
        Anchor::TwoCell {
            from,
            size: Some(size),
            follows: Follows::Move,
            ..
        }
        | Anchor::OneCell { from, size } => (at(from), size),
        Anchor::TwoCell { from, to, .. } => {
            let (from, to) = (at(from), at(to));
            (from, ((to.0 - from.0).max(0), (to.1 - from.1).max(0)))
        }
        Anchor::Absolute { pos, size } => (pos, size),
    }
}

/// `xml`, the anchor of a chart, with the shape that stands in for it
/// where the chart is not known (its `mc:Fallback`), if it has one, where
/// the chart is and as large.
fn with_stand_in(xml: &str, (pos, size): ((i64, i64), (i64, i64))) -> String {
    let set = || {
        let shape = xml.find(":Fallback>")?;
        let xfrm = shape + xml[shape..].find(":xfrm")?;
        let close = xfrm + xml[xfrm..].find("</")?;
        let mut out = xml[..xfrm].to_owned();
        let mut rest = &xml[xfrm..close];
        for (name, keys, values) in [(":off ", ("x", "y"), pos), (":ext ", ("cx", "cy"), size)] {
            let start = rest[..rest.find(name)?].rfind('<')?;
            let end = start + rest[start..].find('>')? + 1;
            let mut tag = Tag::parse(&rest[start..end])?;
            tag.set(keys.0, values.0.to_string());
            tag.set(keys.1, values.1.to_string());
            out += &rest[..start];
            out += &tag.to_xml("");
            rest = &rest[end..];
        }
        Some(out + rest + &xml[close..])
    };
    set().unwrap_or_else(|| xml.to_owned())
}

/// Where the extent of the first transform in `xml` is.
fn own_extent(xml: &str) -> Option<(usize, usize)> {
    let xfrm = xml.find("xfrm")?;
    let ext = xfrm + xml[xfrm..].find(":ext ")?;
    let start = xml[..ext].rfind('<')?;
    Some((start, ext + xml[ext..].find('>')? + 1))
}

/// Whether the first transform in `xml` turns its object on its side, so
/// that the anchor is around it turned (see `Place::is_sideways`).
fn is_sideways(xml: &str) -> bool {
    let turn = || {
        let at = xml.find("xfrm")?;
        let end = at + xml[at..].find('>')?;
        let tag = Tag::parse(&format!("<{}/>", xml[at..end].trim_end_matches('/')))?;
        tag.get("rot")?.parse::<f64>().ok()
    };
    zcel_core::shape::Place {
        turn: turn().unwrap_or(0.) / 60_000.,
        ..Default::default()
    }
    .is_sideways()
}

/// `xml` with the formulas linking its shapes to cells as `object` has
/// them, which the book may have moved.
fn with_links(xml: &str, object: &zcel_core::shape::Object) -> String {
    let mut links = Vec::new();
    object.visit(&mut |o| {
        if let zcel_core::shape::ObjectKind::Shape(shape) = &o.kind
            && let Some(link) = &shape.link
        {
            links.push(link.as_str());
        }
    });
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    let mut links = links.into_iter();
    const KEY: &str = " textlink=\"";
    while let Some(start) = rest.find(KEY).map(|at| at + KEY.len()) {
        let Some(end) = rest[start..].find('"').map(|e| start + e) else {
            break;
        };
        out.push_str(&rest[..start]);
        match (end > start).then(|| links.next()).flatten() {
            Some(link) => out.push_str(&escape(link)),
            None => out.push_str(&rest[start..end]),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The start of a new anchor element, its corners or place and size,
/// its end, and the size it gives the object.
fn anchor_parts(drawing: &Drawing) -> (String, String, &'static str, (i64, i64)) {
    match drawing.anchor {
        Anchor::TwoCell {
            from,
            to,
            follows,
            size,
        } => {
            let edit_as = match follows {
                Follows::MoveAndSize => "twoCell",
                Follows::Move => "oneCell",
                Follows::Stay => "absolute",
            };
            (
                format!(
                    r#"<xdr:twoCellAnchor xmlns:xdr="{XDR_NS}" xmlns:a="{A_NS}" editAs="{edit_as}">"#
                ),
                format!(
                    "<xdr:from>{}</xdr:from><xdr:to>{}</xdr:to>",
                    marker_xml("xdr:", from),
                    marker_xml("xdr:", to)
                ),
                "</xdr:twoCellAnchor>",
                size.unwrap_or((0, 0)),
            )
        }
        Anchor::OneCell { from, size } => (
            format!(r#"<xdr:oneCellAnchor xmlns:xdr="{XDR_NS}" xmlns:a="{A_NS}">"#),
            format!(
                r#"<xdr:from>{}</xdr:from><xdr:ext cx="{}" cy="{}"/>"#,
                marker_xml("xdr:", from),
                size.0,
                size.1
            ),
            "</xdr:oneCellAnchor>",
            size,
        ),
        Anchor::Absolute { pos, size } => (
            format!(r#"<xdr:absoluteAnchor xmlns:xdr="{XDR_NS}" xmlns:a="{A_NS}">"#),
            format!(
                r#"<xdr:pos x="{}" y="{}"/><xdr:ext cx="{}" cy="{}"/>"#,
                pos.0, pos.1, size.0, size.1
            ),
            "</xdr:absoluteAnchor>",
            size,
        ),
    }
}

/// `text` for an attribute of a drawing, in which a line break would be read
/// as a space: Excel writes `&#xA;` there.
pub(super) fn attribute(text: &str) -> String {
    let text = escape(text);
    text.replace('\n', "&#xA;")
        .replace('\r', "&#xD;")
        .replace('\t', "&#x9;")
}

/// What an object marked as decorative has in its `cNvPr`.
const DECORATIVE: &str = r#"<a:ext uri="{C183D7F6-B498-43B3-948B-1728B52AA6E4}"><adec:decorative xmlns:adec="http://schemas.microsoft.com/office/drawing/2017/decorative" val="1"/></a:ext>"#;
const DECORATIVE_URI: &str = "{C183D7F6-B498-43B3-948B-1728B52AA6E4}";

/// An anchor element as written, its object with the alternative text the
/// drawing has now, or marked as decorative. Everything else its
/// properties hold (a hyperlink, other extensions) stays; unchanged text
/// leaves the element as it was.
fn described(xml: &str, drawing: &Drawing) -> String {
    let unchanged = || xml.to_owned();
    let Some(at) = xml.find("cNvPr ") else {
        return unchanged();
    };
    let start = xml[..at].rfind('<').unwrap_or(at);
    let Some(end) = xml[start..].find('>').map(|e| start + e + 1) else {
        return unchanged();
    };
    let Some(mut tag) = Tag::parse(&xml[start..end]) else {
        return unchanged();
    };
    let was = tag.get("descr").filter(|d| !d.is_empty());
    // A control's text is in the sheet, not here (`controls.rs`).
    let is_control = matches!(drawing.kind, DrawingKind::Control(_));
    if (is_control || was == drawing.description)
        && zcel_core::marked_decorative(xml) == drawing.decorative
    {
        return unchanged();
    }
    match &drawing.description {
        _ if is_control => {}
        Some(text) => tag.set("descr", attribute(text)),
        None => tag.remove("descr"),
    }
    let close = format!("</{}>", tag.name);
    let (inner, rest) = if xml[start..end].ends_with("/>") {
        ("", end)
    } else {
        let Some(stop) = xml[end..].find(&close).map(|e| end + e) else {
            return unchanged();
        };
        (&xml[end..stop], stop + close.len())
    };
    let inner = marked(inner, drawing.decorative);
    format!("{}{}{}", &xml[..start], tag.to_xml(&inner), &xml[rest..])
}

/// The inside of a `cNvPr` with the mark of a decorative object put in,
/// or taken out.
fn marked(inner: &str, decorative: bool) -> String {
    let mut out = inner.to_owned();
    // The extension there is, whole.
    if let Some(uri) = out.find(DECORATIVE_URI) {
        let start = out[..uri].rfind('<').unwrap_or(uri);
        if let Some(end) = out[uri..].find(":ext>").map(|e| uri + e + ":ext>".len()) {
            out.replace_range(start..end, "");
        }
    }
    if decorative {
        let list = format!(r#"<a:extLst xmlns:a="{A_NS}">{DECORATIVE}</a:extLst>"#);
        match out.rfind(":extLst>").and_then(|e| out[..e].rfind("</")) {
            // The prefix is the drawing namespace's, declared above.
            Some(at) if out[at..].starts_with("</a:") => out.insert_str(at, DECORATIVE),
            _ => out.push_str(&list),
        }
        return out;
    }
    // A list left empty goes.
    for empty in [
        "<a:extLst></a:extLst>".to_owned(),
        format!(r#"<a:extLst xmlns:a="{A_NS}"></a:extLst>"#),
    ] {
        out = out.replace(&empty, "");
    }
    out
}

/// How a new object's `cNvPr` ends after its attributes.
fn properties_end(drawing: &Drawing) -> String {
    match drawing.decorative {
        true => format!(">{}</xdr:cNvPr>", marked("", true)),
        false => "/>".to_owned(),
    }
}

/// The name and alternative text attributes of a new object's `cNvPr`.
fn names(drawing: &Drawing) -> String {
    let description = drawing
        .description
        .as_deref()
        .map(|d| format!(r#" descr="{}""#, attribute(d)))
        .unwrap_or_default();
    let hidden = if drawing.hidden { r#" hidden="1""# } else { "" };
    format!(
        r#"name="{}"{description}{hidden}"#,
        attribute(&drawing.name)
    )
}

/// `xml` with its object's name, alternative text and visibility as
/// `drawing` has them: the outermost object, in the choice and in the
/// fallback of a wrapped anchor.
fn with_props(xml: &str, drawing: &Drawing) -> String {
    let xml = &with_rules(xml, drawing);
    let mut own: Option<Tag> = None;
    copies::each_tag(xml, "cNvPr", |tag| {
        own.get_or_insert_with(|| tag.clone());
        Some(tag)
    });
    let Some(own) = own else {
        return xml.to_owned();
    };
    let hides = |tag: &Tag| matches!(tag.get("hidden").as_deref(), Some("1" | "true"));
    // A control's text is in the sheet, not here (`controls.rs`).
    let is_control = matches!(drawing.kind, DrawingKind::Control(_));
    let described = |tag: &Tag| tag.get("descr").filter(|d| !d.is_empty());
    // The stand-in for a form control is hidden while the control shows.
    let stand_in = xml.contains("compatExt");
    if own.get("name").unwrap_or_default() == drawing.name
        && (is_control || described(&own) == drawing.description)
        && (stand_in || hides(&own) == drawing.hidden)
    {
        return xml.to_owned();
    }
    let id = own.get("id").unwrap_or_default();
    copies::each_tag(xml, "cNvPr", |mut tag| {
        if tag.get("id").unwrap_or_default() != id {
            return Some(tag);
        }
        tag.set("name", attribute(&drawing.name));
        match &drawing.description {
            _ if is_control => {}
            Some(d) => tag.set("descr", attribute(d)),
            None => tag.remove("descr"),
        }
        if !stand_in {
            match drawing.hidden {
                true => tag.set("hidden", "1"),
                false => tag.remove("hidden"),
            }
        }
        Some(tag)
    })
}

/// An anchor element saying what may be done with its drawing now.
fn with_rules(xml: &str, drawing: &Drawing) -> String {
    let rules = drawing.rules;
    // Whether a control prints is the control's own.
    if Rules::of(xml) == rules || matches!(drawing.kind, DrawingKind::Control(_)) {
        return xml.to_owned();
    }
    let Some(mut root) = tree::Element::parse(xml) else {
        return xml.to_owned();
    };
    edits::set_rules(&mut root, rules);
    root.to_xml()
}

/// The anchor element of a chart made in zcel: a frame showing the
/// chart part that `rid` names.
fn frame_xml(drawing: &Drawing, rid: &str, shape_id: u32) -> String {
    let (open, corners, close, _) = anchor_parts(drawing);
    let chart_ns = super::chart_parts::CHART_NS;
    // A chart sheet's chart cannot be grouped with anything.
    let locks = match drawing.anchor {
        Anchor::Absolute { .. } => {
            r#"<xdr:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></xdr:cNvGraphicFramePr>"#
        }
        _ => "<xdr:cNvGraphicFramePr/>",
    };
    let xml = format!(
        r#"{open}{corners}<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{shape_id}" {names}{end}{locks}</xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{chart_ns}"><c:chart xmlns:c="{chart_ns}" xmlns:r="{R_NS}" r:id="{rid}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/>{close}"#,
        names = names(drawing),
        end = properties_end(drawing),
    );
    with_rules(&xml, drawing)
}

/// The anchor element of a chart of the newer kinds: for readers that do
/// not know them, a box that says so.
fn frame_ex_xml(
    book: &Book,
    sheet: SheetId,
    drawing: &Drawing,
    rid: &str,
    shape_id: u32,
) -> String {
    let (open, corners, close, _) = anchor_parts(drawing);
    let ((x, y), size) = place_of(book, sheet, &drawing.anchor);
    let funnel = matches!(
        &drawing.kind,
        DrawingKind::Chart(c) if c.chart_type() == Some(ChartType::Funnel)
    );
    // Funnels came after the others.
    let (prefix, needs) = match funnel {
        true => ("cx2", "2015/10/21"),
        false => ("cx1", "2015/9/8"),
    };
    let xml = format!(
        r#"{open}{corners}<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:{prefix}="http://schemas.microsoft.com/office/drawing/{needs}/chartex" Requires="{prefix}"><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{shape_id}" {names}{end}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{CHART_EX_NS}"><cx:chart xmlns:cx="{CHART_EX_NS}" xmlns:r="{R_NS}" r:id="{rid}"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="0" name=""/><xdr:cNvSpPr><a:spLocks noTextEdit="1"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:prstClr val="white"/></a:solidFill><a:ln w="9525"><a:solidFill><a:prstClr val="gray"/></a:solidFill></a:ln></xdr:spPr><xdr:txBody><a:bodyPr vertOverflow="clip" horzOverflow="clip"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1100"/><a:t>This program cannot show this kind of chart.</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent><xdr:clientData/>{close}"#,
        names = names(drawing),
        end = properties_end(drawing),
        cx = size.0,
        cy = size.1,
    );
    with_rules(&xml, drawing)
}

/// The anchor element of a slicer made in zcel: for readers that do not
/// know slicers, a box that says so.
fn slicer_xml(drawing: &Drawing, slicer: &str, of_table: bool, shape_id: u32) -> String {
    // Slicers on tables came after those on PivotTables.
    let (prefix, needs) = match of_table {
        true => (
            "sle15",
            "http://schemas.microsoft.com/office/drawing/2012/slicer",
        ),
        false => (
            "a14",
            "http://schemas.microsoft.com/office/drawing/2010/main",
        ),
    };
    let graphic = format!(
        r#"<a:graphicData uri="{SLICER_NS}"><sle:slicer xmlns:sle="{SLICER_NS}" name="{}"/></a:graphicData>"#,
        attribute(slicer)
    );
    let says = "This program cannot show slicers.";
    filter_frame_xml(drawing, (prefix, needs), &graphic, says, shape_id)
}

/// The anchor element of a timeline made in zcel, with a box for readers
/// that do not know timelines.
fn timeline_xml(drawing: &Drawing, timeline: &str, shape_id: u32) -> String {
    let graphic = format!(
        r#"<a:graphicData uri="{TIMELINE_NS}"><tsle:timeslicer xmlns:tsle="{TIMELINE_NS}" name="{}"/></a:graphicData>"#,
        attribute(timeline)
    );
    let says = "This program cannot show timelines.";
    filter_frame_xml(drawing, ("tsle", TIMELINE_NS), &graphic, says, shape_id)
}

/// The anchor element of a frame holding `graphic`, for readers that know
/// the namespace `needs`, and a box that says `says` for the others.
fn filter_frame_xml(
    drawing: &Drawing,
    (prefix, needs): (&str, &str),
    graphic: &str,
    says: &str,
    shape_id: u32,
) -> String {
    let (open, corners, close, size) = anchor_parts(drawing);
    let xml = format!(
        r#"{open}{corners}<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:{prefix}="{needs}" Requires="{prefix}"><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{shape_id}" {names}{end}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic>{graphic}</a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="0" name=""/><xdr:cNvSpPr><a:spLocks noTextEdit="1"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:prstClr val="white"/></a:solidFill><a:ln w="9525"><a:solidFill><a:prstClr val="gray"/></a:solidFill></a:ln></xdr:spPr><xdr:txBody><a:bodyPr vertOverflow="clip" horzOverflow="clip"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1100"/><a:t>{says}</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent><xdr:clientData/>{close}"#,
        names = names(drawing),
        end = properties_end(drawing),
        cx = size.0,
        cy = size.1,
    );
    with_rules(&xml, drawing)
}

/// The anchor element of a picture made in zcel.
fn picture_xml(drawing: &Drawing, rid: &str, shape_id: u32) -> String {
    let (open, corners, close, size) = anchor_parts(drawing);
    let xml = format!(
        r#"{open}{corners}<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{shape_id}" {names}{end}<xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:r="{R_NS}" r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/>{close}"#,
        names = names(drawing),
        end = properties_end(drawing),
        cx = size.0,
        cy = size.1,
    );
    with_rules(&xml, drawing)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANCHOR: &str = r#"<xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>1</xdr:col><xdr:colOff>228600</xdr:colOff><xdr:row>3</xdr:row><xdr:rowOff>38100</xdr:rowOff></xdr:to><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Picture 1" descr="a &amp; b"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId1"/></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="609600" y="381000"/><a:ext cx="228600" cy="228600"/></a:xfrm></xdr:spPr></xdr:pic><xdr:clientData/></xdr:twoCellAnchor>"#;

    #[test]
    fn an_anchor_in_wrappers_without_end_stays_as_written() {
        let to = Anchor::Absolute {
            pos: (1, 2),
            size: (3, 4),
        };
        let wrapped = |times: usize| {
            let (open, close) = ("<mc:Choice>".repeat(times), "</mc:Choice>".repeat(times));
            format!("{open}{ANCHOR}{close}")
        };
        assert!(of_kind(&wrapped(2), &to).contains("<xdr:absoluteAnchor>"));
        let deep = wrapped(20_000);
        assert_eq!(of_kind(&deep, &to), deep);
    }

    /// Parts each naming the next, more of them than the stack holds.
    #[test]
    fn a_copy_follows_a_chain_of_parts_only_so_far() {
        use std::io::Write;
        const COUNT: usize = 20_000;
        const LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/x";
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut put = |name: &str, xml: &str| {
            zip.start_file(name, stored).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };
        put(WORKBOOK, "<workbook/>");
        put(WORKBOOK_RELS, "<Relationships/>");
        put(CONTENT_TYPES, "<Types/>");
        for n in 0..COUNT {
            put(&format!("xl/x/p{n}.xml"), "<x/>");
            put(
                &format!("xl/x/_rels/p{n}.xml.rels"),
                &format!(
                    r#"<Relationships><Relationship Id="rId1" Type="{LINK}" Target="p{}.xml"/></Relationships>"#,
                    n + 1
                ),
            );
        }
        put(&format!("xl/x/p{COUNT}.xml"), "<x/>");
        let bytes = zip.finish().unwrap().into_inner();
        let mut sources = Sources::open(&bytes).unwrap();
        let mut types = Types::parse("<Types/>").unwrap();
        let mut copy = |part: &str| {
            let mut added = Vec::new();
            sources
                .copy_part(
                    part,
                    &mut HashMap::new(),
                    &mut HashSet::new(),
                    &mut types,
                    &mut added,
                )
                .unwrap();
            added.len()
        };
        // A part and its relationships for each, but for the last.
        assert_eq!(copy(&format!("xl/x/p{}.xml", COUNT - 3)), 7);
        assert_eq!(copy("xl/x/p0.xml"), 2 * MOST_LINKS);
        let mut carried = |part: &str| {
            let rel = super::super::Rel {
                id: "rId1".into(),
                kind: LINK.into(),
                target: part.into(),
                external: false,
            };
            let mut parts = Vec::new();
            copies::carried(&mut sources, &rel, "xl/x/start.xml", &mut parts).then_some(parts.len())
        };
        assert_eq!(carried(&format!("p{}.xml", COUNT - 3)), Some(4));
        assert_eq!(carried("p0.xml"), None);
    }

    fn child(xml: &str) -> Child {
        Child {
            name: Tag::parse(xml).unwrap().name,
            xml: xml.to_owned(),
        }
    }

    #[test]
    fn an_anchor_is_read_with_its_name_text_and_size() {
        let mut asked = Vec::new();
        let (name, description, anchor, kind) = read_anchor(
            &child(ANCHOR),
            &mut |rid| {
                asked.push(rid.to_owned());
                None
            },
            &mut |_| None,
        );
        assert_eq!(name, "Picture 1");
        assert_eq!(description.as_deref(), Some("a & b"));
        assert_eq!(asked, ["rId1"]);
        assert_eq!(kind, DrawingKind::Other("pic".into()), "no image to show");
        assert_eq!(
            anchor,
            Anchor::TwoCell {
                from: Marker::new(1, 0, 2, 0),
                to: Marker::new(1, 228600, 3, 38100),
                follows: Follows::Move,
                size: Some((228600, 228600)),
            }
        );
    }

    #[test]
    fn other_objects_and_wrapped_ones_are_known_by_name() {
        let frame = r#"<xdr:twoCellAnchor><xdr:from><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>11</xdr:col><xdr:colOff>3</xdr:colOff><xdr:row>16</xdr:row><xdr:rowOff>4</xdr:rowOff></xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>"#;
        let (name, _, anchor, kind) = read_anchor(&child(frame), &mut |_| None, &mut |_| None);
        assert_eq!(name, "Chart 1");
        assert_eq!(kind, DrawingKind::Other("graphicFrame".into()));
        assert!(matches!(
            anchor,
            Anchor::TwoCell {
                size: None,
                follows: Follows::MoveAndSize,
                ..
            }
        ));

        let wrapped = format!(
            r#"<mc:AlternateContent xmlns:mc="m"><mc:Choice Requires="a14">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
            frame.replace("graphicFrame", "sp"),
            frame
        );
        let (_, _, anchor, kind) = read_anchor(&child(&wrapped), &mut |_| None, &mut |_| None);
        assert!(matches!(kind, DrawingKind::Shape(_)));
        let to = Anchor::TwoCell {
            from: Marker::new(0, 5, 0, 6),
            to: Marker::new(2, 7, 3, 8),
            follows: Follows::MoveAndSize,
            size: None,
        };
        assert_ne!(anchor, to);
        // Moving a wrapped anchor moves the choice and the fallback.
        let moved_xml = moved(&wrapped, &to);
        assert_eq!(moved_xml.matches("<xdr:col>0</xdr:col>").count(), 2);
        assert_eq!(moved_xml.matches("<xdr:rowOff>8</xdr:rowOff>").count(), 2);
        assert_eq!(
            read_anchor(&child(&moved_xml), &mut |_| None, &mut |_| None).2,
            to
        );
        assert!(
            moved_xml.contains(r#"<a:ext cx="0" cy="0"/>"#),
            "no size to set"
        );
    }

    #[test]
    fn a_moved_anchor_keeps_everything_but_its_corners() {
        let to = Anchor::TwoCell {
            from: Marker::new(3, 9525, 4, 0),
            to: Marker::new(5, 0, 8, 19050),
            follows: Follows::Move,
            size: Some((457200, 914400)),
        };
        let xml = moved(ANCHOR, &to);
        assert_eq!(
            read_anchor(&child(&xml), &mut |_| None, &mut |_| None).2,
            to
        );
        assert!(xml.contains(r#"descr="a &amp; b""#));
        assert!(xml.contains(r#"<a:off x="609600" y="381000"/>"#));
        assert!(xml.contains(r#"r:embed="rId1""#));
    }

    #[test]
    fn an_anchor_is_made_one_of_another_kind() {
        let size = (457200, 914400);
        let one = Anchor::OneCell {
            from: Marker::new(3, 9525, 4, 0),
            size,
        };
        let absolute = Anchor::Absolute { pos: (5, 6), size };
        let two = Anchor::TwoCell {
            from: Marker::new(3, 9525, 4, 0),
            to: Marker::new(5, 0, 8, 19050),
            follows: Follows::Stay,
            size: Some(size),
        };
        let wrapped = format!(
            r#"<mc:AlternateContent xmlns:mc="m"><mc:Choice Requires="a14">{ANCHOR}</mc:Choice><mc:Fallback/></mc:AlternateContent>"#
        );
        for xml in [ANCHOR, &wrapped] {
            let mut xml = xml.to_owned();
            for to in [one, absolute, two, one, two, absolute, one] {
                xml = moved(&xml, &to);
                let read = read_anchor(&child(&xml), &mut |_| None, &mut |_| None);
                assert_eq!((read.0.as_str(), read.2), ("Picture 1", to), "{xml}");
                assert_eq!(xml.matches("editAs").count(), usize::from(to == two));
                assert!(xml.contains("<xdr:clientData/>"));
                assert!(xml.contains(r#"<a:off x="609600" y="381000"/>"#));
            }
            assert_eq!(xml.contains("<mc:Fallback/>"), xml.contains("mc:Choice"));
        }
    }

    #[test]
    fn alternative_text_changes_alone_in_a_kept_element() {
        let link = r#"<a:hlinkClick xmlns:r="r" r:id="rId9"/>"#;
        let own = ANCHOR.replace(
            r#"descr="a &amp; b"/>"#,
            &format!(r#"descr="a &amp; b" title="t">{link}</xdr:cNvPr>"#),
        );
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let anchor = Anchor::Absolute {
            pos: (0, 0),
            size: (1, 1),
        };
        let mut load = |xml: &str| {
            let (name, description, ..) = read_anchor(&child(xml), &mut |_| None, &mut |_| None);
            let kind = DrawingKind::Other("pic".into());
            book.load_drawings(
                sheet,
                vec![LoadedDrawing {
                    name,
                    description,
                    anchor,
                    kind,
                    hidden: false,
                    xml: xml.into(),
                }],
            );
            book.drawings(sheet).next().unwrap().clone()
        };
        for xml in [ANCHOR, own.as_str()] {
            let mut drawing = load(xml);
            assert_eq!(described(xml, &drawing), xml);
            drawing.description = Some("x < \"y\"".into());
            let changed = described(xml, &drawing);
            let mut again = load(&changed);
            assert_eq!(again.description.as_deref(), Some("x < \"y\""));
            assert_eq!(changed.contains(link), xml.contains(link));
            assert_eq!(changed.contains(r#"title="t""#), xml.contains(link));
            // Marked as decorative, and back.
            (again.description, again.decorative) = (None, true);
            let marked = described(&changed, &again);
            assert!(!marked.contains("descr=") && marked.contains(DECORATIVE_URI));
            let mut decorative = load(&marked);
            assert!(decorative.decorative && decorative.description.is_none());
            assert_eq!(described(&marked, &decorative), marked);
            decorative.decorative = false;
            let plain = described(&marked, &decorative);
            assert!(!plain.contains("extLst") && !plain.contains("decorative"));
            assert_eq!(plain.contains(link), xml.contains(link));
        }
    }

    #[test]
    fn one_cell_and_absolute_anchors_move_too() {
        let one = r#"<xdr:oneCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="100" cy="200"/><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="5" name="Box"/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="100" cy="200"/></a:xfrm></xdr:spPr></xdr:sp><xdr:clientData/></xdr:oneCellAnchor>"#;
        let (name, _, anchor, _) = read_anchor(&child(one), &mut |_| None, &mut |_| None);
        assert_eq!(name, "Box");
        assert_eq!(
            anchor,
            Anchor::OneCell {
                from: Marker::new(1, 0, 2, 0),
                size: (100, 200)
            }
        );
        let to = Anchor::OneCell {
            from: Marker::new(7, 1, 8, 2),
            size: (300, 400),
        };
        let xml = moved(one, &to);
        assert_eq!(
            read_anchor(&child(&xml), &mut |_| None, &mut |_| None).2,
            to
        );
        assert!(xml.contains(r#"<a:ext cx="300" cy="400"/>"#));
        assert_eq!(shape_ids(&xml), [5]);
        assert_eq!(relationship_ids(ANCHOR), ["rId1"]);
        assert!(relationship_ids(one).is_empty());

        let absolute = r#"<xdr:absoluteAnchor><xdr:pos x="10" y="20"/><xdr:ext cx="30" cy="40"/><xdr:sp/><xdr:clientData/></xdr:absoluteAnchor>"#;
        let to = Anchor::Absolute {
            pos: (11, 21),
            size: (31, 41),
        };
        assert_eq!(
            read_anchor(&child(&moved(absolute, &to)), &mut |_| None, &mut |_| None).2,
            to
        );
    }

    /// An element that is all `="`, a hundred thousand times, is read as
    /// fast as any other of its length.
    #[test]
    fn many_attributes_without_a_space_are_gone_through_once() {
        let started = std::time::Instant::now();
        let long = format!(
            "<xdr:graphicFrame {} r:id=\"rId7\"/>",
            "=\"".repeat(400_000)
        );
        assert_eq!(relationship_ids(&long), ["rId7"]);
        let ids = HashMap::from([("rId7", "rId9".to_owned())]);
        assert!(copies::with_ids(&long, &ids).ends_with(" r:id=\"rId9\"/>"));
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        // A name at the very start, and one in another script.
        assert_eq!(relationship_ids("r:id=\"a\""), ["a"]);
        assert_eq!(relationship_ids("<a é=\"b\" r:embed=\"c\"/>"), ["c"]);
    }
}
