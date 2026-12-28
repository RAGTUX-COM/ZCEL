//! Pictures and shapes ([MS-ODRAW]). Each shape is written twice: as the
//! numbered properties every version since 97 reads, which hold the nearest
//! the format had, and beside them as the .xlsx package has it, which Excel
//! 2007 and later read instead.

use std::collections::HashMap;
use std::io::{Cursor, Write as _};
use std::sync::Arc;

use md5::{Digest, Md5};
use zcel_core::shape::color::{Rgba, ShapeColor};
use zcel_core::shape::effect::Tone;
use zcel_core::shape::geometry::{Geometry, PathFill};
use zcel_core::shape::line::{Compound, Head, HeadKind};
use zcel_core::shape::mark::{Cap, Join, Segment};
use zcel_core::shape::text::{RunLook, TextAlign, TextAnchor, TextBody, TextWay, Underline};
use zcel_core::shape::{
    Dash, Fill, GradientWay, LineLook, Object, ObjectKind, PictureFill, PictureLay, Shape,
    ShapeTheme, pattern,
};
use zcel_core::{Picture, PictureFormat};

use super::super::super::source::{Link, Lost, links, root};
use super::super::super::xlsb::write::tokens::Place;
use super::super::super::xml::{Node, Pull};
use super::super::shape_kinds;
use super::controls::Controls;
use super::objects::{Piece, Said, object, part_of, shape_part};
use super::records::Put;
use super::sheet::Sizes;
use super::styles::Text;
use super::{BEYOND, Writer, bytes, rules};
use crate::package::{Child, Doc, Tag, children, escape, local, shapes, split_element};

/// EMU to the pixel.
const EMU: f64 = 9525.;
/// How deep groups may stand in groups.
const MOST_DEEP: usize = 32;
/// The most points of a shape's outline that are written.
const MOST_POINTS: usize = 8000;
/// The most that shapes as the .xlsx package has them, with their images,
/// may take of a file.
const MOST_BESIDE: usize = 128 << 20;
/// How a shape's part says that a picture was cut or changed in ways the
/// format has no property for.
const EFFECTS: &str = "some effects of pictures";

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What shapes are drawn with: the theme's colours, lines and fills.
#[derive(Default)]
pub(super) struct Looks {
    pub(super) colors: Vec<u32>,
    pub(super) theme: ShapeTheme,
}

impl Looks {
    pub(super) fn new(theme: Option<&str>) -> Self {
        let Some(theme) = theme else {
            return Self::default();
        };
        Self {
            colors: crate::theme::read(theme).colors.colors.to_vec(),
            theme: shapes::theme(theme).unwrap_or_default(),
        }
    }

    pub(super) fn color(&self, color: &ShapeColor, asked: Rgba) -> Rgba {
        color.resolve(&self.colors, asked)
    }
}

/// The images of the workbook, each once.
#[derive(Default)]
pub(super) struct Images {
    /// Their entries, and how often each is used.
    list: Vec<(Vec<u8>, u32)>,
    known: HashMap<[u8; 16], u32>,
    /// Those of the package's parts read, and their numbers here.
    parts: HashMap<String, Option<Arc<Picture>>>,
    numbers: HashMap<usize, Option<u32>>,
    /// How much the shapes' own packages take so far.
    beside: usize,
    /// The sizes of the parts in them, by their names.
    sizes: HashMap<String, usize>,
}

impl Images {
    /// The entries of all of them, as the workbook's drawing holds them.
    pub(super) fn write(&self) -> Vec<u8> {
        if self.list.is_empty() {
            return Vec::new();
        }
        let mut inside = Vec::new();
        for (entry, used) in &self.list {
            let mut entry = entry.clone();
            // How often it is used, after its kinds, sum, tag and size.
            entry[8 + 24..8 + 28].copy_from_slice(&used.to_le_bytes());
            inside.extend(entry);
        }
        shape_part(
            (self.list.len().min(0xFFF) as u16) << 4 | 0x0F,
            0xF001,
            &inside,
        )
    }

    /// The number of `picture`, from one; `None` for one that cannot be
    /// written.
    fn add(&mut self, picture: &Arc<Picture>) -> Option<u32> {
        // A picture read stays while its workbook is written.
        let place = Arc::as_ptr(picture) as usize;
        if let Some(number) = self.numbers.get(&place) {
            let number = *number;
            self.used(number);
            return number;
        }
        let kept = self
            .parts
            .values()
            .flatten()
            .any(|p| Arc::ptr_eq(p, picture));
        let number = self.add_bytes(picture);
        if kept {
            self.numbers.insert(place, number);
        }
        number
    }

    fn used(&mut self, number: Option<u32>) {
        if let Some(entry) = number.and_then(|n| self.list.get_mut(n as usize - 1)) {
            entry.1 += 1;
        }
    }

    fn add_bytes(&mut self, picture: &Picture) -> Option<u32> {
        let sum: [u8; 16] = Md5::digest(&picture.bytes).into();
        if let Some(number) = self.known.get(&sum) {
            let number = *number;
            self.used(Some(number));
            return Some(number);
        }
        // More than a property could number are more than a workbook has.
        if self.list.len() >= 0xFFF {
            return None;
        }
        self.list.push((entry(picture, sum)?, 1));
        let number = self.list.len() as u32;
        self.known.insert(sum, number);
        Some(number)
    }
}

/// An image with what the workbook's list says of it.
fn entry(picture: &Picture, sum: [u8; 16]) -> Option<Vec<u8>> {
    // The kind in the list, that of the image's part, and the number that
    // says the same again.
    let (listed, kind, head, data) = match picture.format {
        PictureFormat::Png => (6, 0xF01E, 0x6E0, picture.bytes.to_vec()),
        PictureFormat::Jpeg => (5, 0xF01D, 0x46A, picture.bytes.to_vec()),
        PictureFormat::Emf => (2, 0xF01A, 0x3D4, metafile(picture, &picture.bytes)?),
        PictureFormat::Wmf => {
            // The header of the file says its size, which is said here.
            let has_size = picture.bytes.starts_with(b"\xd7\xcd\xc6\x9a");
            let data = &picture.bytes[if has_size { 22 } else { 0 }..];
            (3, 0xF01B, 0x216, metafile(picture, data)?)
        }
        // None of the others is one every version reads.
        _ => {
            let image = crate::raster::unpacked(&picture.bytes)?;
            let mut out = Cursor::new(Vec::new());
            image.write_to(&mut out, image::ImageFormat::Png).ok()?;
            (6, 0xF01E, 0x6E0, out.into_inner())
        }
    };
    let mut image = sum.to_vec();
    if matches!(listed, 5 | 6) {
        image.push(0xFF);
    }
    image.extend(data);
    let image = shape_part(head << 4, kind, &image);
    let mut out = vec![listed, listed];
    // The other system has a kind of metafile of its own.
    if matches!(listed, 2 | 3) {
        out[1] = 4;
    }
    out.extend(sum);
    out.u16(0xFF);
    out.u32(image.len() as u32);
    out.u32(0);
    out.u32(0);
    out.extend([0; 4]);
    out.extend(image);
    Some(shape_part(u16::from(listed) << 4 | 2, 0xF007, &out))
}

/// A metafile packed, after its size.
fn metafile(picture: &Picture, data: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = picture.pixel_size().unwrap_or((100, 100));
    let mut out = Vec::new();
    out.u32(data.len() as u32);
    // The box it is drawn in, in dots and in EMU.
    for side in [0, 0, w, h] {
        out.u32(side);
    }
    for side in [w, h] {
        out.u32((f64::from(side) * EMU).min(2e9) as u32);
    }
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(data).ok()?;
    let packed = packed.finish().ok()?;
    out.u32(packed.len() as u32);
    out.extend([0, 0xFE]);
    out.extend(packed);
    Some(out)
}

/// The numbered properties of a shape.
#[derive(Default)]
pub(super) struct Properties(Vec<(u16, u32, Vec<u8>)>);

impl Properties {
    pub(super) fn put(&mut self, id: u16, value: u32) {
        self.0.push((id, value, Vec::new()));
    }

    /// Puts a property in the place of what it was.
    pub(super) fn set(&mut self, id: u16, value: u32) {
        self.0.retain(|(known, ..)| *known != id);
        self.put(id, value);
    }

    fn signed(&mut self, id: u16, value: f64) {
        self.put(id, (value.clamp(-2e9, 2e9).round() as i32).cast_unsigned());
    }

    /// A number with 16 bits after its point.
    fn fixed(&mut self, id: u16, value: f64) {
        self.signed(id, value * 65_536.);
    }

    /// The number of an image.
    fn image(&mut self, id: u16, number: u32) {
        self.put(id | 0x4000, number);
    }

    fn data(&mut self, id: u16, data: Vec<u8>) {
        self.0.push((id | 0x8000, data.len() as u32, data));
    }

    fn text(&mut self, id: u16, text: &str) {
        let units = super::records::limited(text, 1000);
        if !units.is_empty() {
            let mut data = Vec::new();
            for unit in units.iter().chain([&0]) {
                data.u16(*unit);
            }
            self.data(id, data);
        }
    }

    fn array(&mut self, id: u16, size: u16, count: usize, data: Vec<u8>) {
        let mut out = Vec::new();
        out.u16(count as u16);
        out.u16(count as u16);
        out.u16(size);
        out.extend(data);
        self.data(id, out);
    }

    fn write(mut self, kind: u16) -> Vec<u8> {
        self.0.sort_by_key(|(id, ..)| id & 0x3FFF);
        let mut out = Vec::new();
        for (id, value, _) in &self.0 {
            out.u16(*id);
            out.u32(*value);
        }
        for (.., data) in &self.0 {
            out.extend(data);
        }
        shape_part((self.0.len() as u16) << 4 | 3, kind, &out)
    }
}

/// A colour as a property has it.
fn number_of(color: Rgba) -> u32 {
    let [_, r, g, b] = color.rgb.to_be_bytes();
    u32::from_le_bytes([r, g, b, 0])
}

/// A drawing being written: whose links its shapes have, and the names its
/// XML gives the namespaces.
#[derive(Clone)]
pub(super) struct Drawing<'a> {
    links: &'a HashMap<String, Link>,
    pub sheet: usize,
    sizes: &'a Sizes,
}

/// The namespaces declared about an element, by their names.
pub(super) type Spaces = Vec<(String, String)>;

/// Adds those `tag` declares.
fn declared(spaces: &Spaces, tag: &Tag) -> Spaces {
    let mut out = spaces.clone();
    for (name, value) in &tag.attrs {
        if name == "xmlns" || name.starts_with("xmlns:") {
            out.retain(|(known, _)| known != name);
            out.push((name.clone(), value.clone()));
        }
    }
    out
}

/// Where a shape is: over cells, or in a group.
pub(super) enum At {
    /// How it moves with its cells, its corners, and whether it is locked
    /// and printed, as its object says.
    Cells(u16, [u16; 8], u16),
    /// In the space of the group around it.
    Group,
}

impl At {
    pub(super) fn flags(&self) -> u16 {
        match self {
            Self::Cells(.., flags) => *flags,
            Self::Group => 0x11,
        }
    }
}

/// A connector and the shapes it joins: the piece it is, and at each end
/// the number of a shape in the XML and the point of it.
struct Joined {
    piece: usize,
    ends: [Option<(u32, u32)>; 2],
}

/// The shapes of a sheet as they are gathered.
#[derive(Default)]
pub(super) struct Gathered {
    pub pieces: Vec<Piece>,
    /// The piece each shape is, by its number in the XML.
    numbers: HashMap<u32, usize>,
    joined: Vec<Joined>,
    pub controls: Controls,
}

impl Gathered {
    /// Those of a sheet with no drawing part.
    pub(super) fn none(controls: Controls) -> Self {
        Self {
            controls,
            ..Self::default()
        }
    }

    /// What says which shapes connectors join, their numbers being those
    /// after `first`.
    pub(super) fn rules(&self, first: u32) -> Vec<u8> {
        let mut inside = Vec::new();
        for (i, joined) in self.joined.iter().enumerate() {
            let ends = joined
                .ends
                .map(|end| end.and_then(|(id, site)| Some((*self.numbers.get(&id)?, site))));
            let shape = |piece: usize| first + piece as u32;
            let mut data = Vec::new();
            data.u32(i as u32 + 1);
            for end in ends {
                data.u32(end.map_or(0, |(piece, _)| shape(piece)));
            }
            data.u32(shape(joined.piece));
            for end in ends {
                data.u32(end.map_or(u32::MAX, |(_, site)| site));
            }
            inside.extend(shape_part(1, 0xF012, &data));
        }
        if inside.is_empty() {
            return inside;
        }
        let count = self.joined.len().min(0xFFF) as u16;
        shape_part(count << 4 | 0x0F, 0xF005, &inside)
    }
}

impl Writer<'_> {
    /// The pictures and shapes of the drawing part `name`, at most `most`.
    pub(super) fn shapes(
        &mut self,
        name: &str,
        sheet: usize,
        sizes: &Sizes,
        most: usize,
        controls: Controls,
    ) -> Gathered {
        let mut out = Gathered::none(controls);
        let xml = bytes(self.archive, name).and_then(|xml| String::from_utf8(xml).ok());
        let Some(doc) = xml.as_deref().and_then(Doc::parse) else {
            return out;
        };
        let links = links(self.archive, name);
        let drawing = Drawing {
            links: &links,
            sheet,
            sizes,
        };
        let spaces = declared(&Spaces::new(), &doc.root);
        for anchor in doc.children {
            if out.pieces.len() >= most {
                self.lost.add("some shapes, of which there are too many");
                break;
            }
            self.anchor(&anchor, &drawing, &spaces, &mut out);
        }
        out
    }

    fn anchor(&mut self, anchor: &Child, drawing: &Drawing, spaces: &Spaces, out: &mut Gathered) {
        let kind = local(&anchor.name);
        let Some((tag, _)) = split_element(&anchor.xml) else {
            return;
        };
        let spaces = declared(spaces, &tag);
        if kind == "AlternateContent" {
            // The newer way to write an anchor, or what stands for it.
            for way in children(&anchor.xml) {
                let before = out.pieces.len();
                let spaces = match split_element(&way.xml) {
                    Some((tag, _)) => declared(&spaces, &tag),
                    None => continue,
                };
                for anchor in children(&way.xml) {
                    self.anchor(&anchor, drawing, &spaces, out);
                }
                if out.pieces.len() > before {
                    return;
                }
            }
            return;
        }
        if !matches!(kind, "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor") {
            return;
        }
        let parts = children(&anchor.xml);
        let Some(at) = place_of(&tag, &parts, drawing.sizes) else {
            // Only what is there is lost.
            if parts.iter().any(|p| is_object(local(&p.name))) {
                self.lost.add(BEYOND);
            }
            return;
        };
        let of = parts
            .iter()
            .find(|p| !matches!(local(&p.name), "from" | "to" | "ext" | "pos" | "clientData"));
        if let Some(element) = of {
            self.element(element, &at, drawing, &spaces, 0, out);
        }
    }

    /// Writes what an anchor or a group holds; whether it was anything
    /// that is written.
    fn element(
        &mut self,
        element: &Child,
        at: &At,
        drawing: &Drawing,
        spaces: &Spaces,
        deep: usize,
        out: &mut Gathered,
    ) -> bool {
        let Some((tag, _)) = split_element(&element.xml) else {
            return false;
        };
        match local(&element.name) {
            "AlternateContent" => {
                let spaces = declared(spaces, &tag);
                for way in children(&element.xml) {
                    let Some((tag, _)) = split_element(&way.xml) else {
                        continue;
                    };
                    let spaces = declared(&spaces, &tag);
                    let mut any = false;
                    for element in children(&way.xml) {
                        any |= self.element(&element, at, drawing, &spaces, deep, out);
                    }
                    // A chart or a slicer has a box of words to stand for
                    // it, which says that it cannot be shown.
                    if any || !element_is_ink(&way) {
                        return any;
                    }
                }
                false
            }
            "graphicFrame" => {
                let wrapped = wrapped(&element.xml, spaces);
                let object = shapes::frame(&wrapped);
                let of = |name: &str| {
                    let at = element.xml.find(name)?;
                    Tag::parse(&element.xml[element.xml[..at].rfind('<')?..])
                };
                let link = of(":chart ").and_then(|tag| drawing.links.get(&tag.get("r:id")?));
                let link = link.filter(|l| l.kind == "chart" && !l.external);
                if let (Some(object), Some(link)) = (&object, link) {
                    let found = Found {
                        element,
                        object,
                        spaces,
                    };
                    if self.chart_shape(&link.target, &found, at, drawing, out) {
                        return true;
                    }
                }
                let is_chart =
                    element.xml.contains("/chart\"") || element.xml.contains("/chartex\"");
                self.lost.add(if is_chart {
                    "charts"
                } else {
                    "SmartArt and slicers"
                });
                false
            }
            "contentPart" => {
                self.lost.add("ink, which becomes a picture");
                false
            }
            // What stands for a control, or for another program's object.
            "sp" if element.xml.contains(":compatExt ") => {
                let wrapped = wrapped(&element.xml, spaces);
                if let Some(object) = &self.read(&wrapped, drawing) {
                    let found = Found {
                        element,
                        object,
                        spaces,
                    };
                    self.control(&found, at, drawing, out);
                }
                true
            }
            "sp" | "cxnSp" | "pic" | "grpSp" => {
                let wrapped = wrapped(&element.xml, spaces);
                let Some(object) = self.read(&wrapped, drawing) else {
                    self.lost.add("some pictures");
                    return false;
                };
                let found = Found {
                    element,
                    object: &object,
                    spaces,
                };
                match &object.kind {
                    ObjectKind::Shape(shape) => self.shape(shape, &found, at, drawing, out),
                    ObjectKind::Group { space, .. } if deep < MOST_DEEP => {
                        self.group(*space, &found, at, drawing, deep, out);
                    }
                    ObjectKind::Group { .. } => {
                        self.lost.add("some shapes");
                        return false;
                    }
                    ObjectKind::Unknown(_) => return false,
                }
                true
            }
            _ => false,
        }
    }

    /// The object an anchor's XML holds, with its images.
    fn read(&mut self, anchor: &str, drawing: &Drawing) -> Option<Object> {
        let (archive, parts) = (self.archive, &mut self.drawings.images.parts);
        shapes::read(anchor, &mut |id: &str| {
            let link = drawing.links.get(id).filter(|l| !l.external)?;
            let known = parts.entry(link.target.clone()).or_insert_with(|| {
                let extension = link.target.rsplit_once('.').map(|(_, e)| e);
                Picture::from_bytes(bytes(archive, &link.target)?, extension).map(Arc::new)
            });
            known.clone()
        })
    }

    fn group(
        &mut self,
        space: [f64; 4],
        found: &Found,
        at: &At,
        drawing: &Drawing,
        deep: usize,
        out: &mut Gathered,
    ) {
        let place = out.pieces.len();
        found.note(place, out);
        out.pieces.push(Piece::default());
        let spaces = match split_element(&found.element.xml) {
            Some((tag, _)) => declared(found.spaces, &tag),
            None => return,
        };
        for element in children(&found.element.xml) {
            if is_object(local(&element.name)) {
                self.element(&element, &At::Group, drawing, &spaces, deep + 1, out);
            }
        }
        let [x, y, w, h] = space;
        let mut inside = Vec::new();
        for side in [x, y, x + w, y + h] {
            inside.u32((side.clamp(-2e9, 2e9).round() as i32).cast_unsigned());
        }
        let mut inside = shape_part(1, 0xF009, &inside);
        let number_at = 16 + inside.len() + 8;
        inside.extend(kind_part(0, 0x0001, found.object, at));
        let mut properties = Properties::default();
        self.common(&mut properties, found, drawing);
        inside.extend(properties.write(0xF00B));
        inside.extend(place_part(found.object, at));
        inside.extend(shape_part(0, 0xF011, &[]));
        let own = shape_part(0x0F, 0xF004, &inside);
        let members: usize = out.pieces[place + 1..].iter().map(Piece::own_size).sum();
        let mut art = part_of(0x0F, 0xF003, own.len() + members);
        art.extend(own);
        // What is empty has a part that ends its list of parts.
        let object = object(0, 0, 0x6000 | at.flags(), &[6, 0, 2, 0, 0, 0]);
        out.pieces[place] = Piece {
            art,
            object,
            number_at,
            ..Piece::default()
        };
    }

    /// What every object says: its name, what it is of, and whether it is
    /// hidden.
    pub(super) fn common(&mut self, properties: &mut Properties, found: &Found, drawing: &Drawing) {
        let object = found.object;
        let turn = object.place.turn;
        let turn = if object.place.flip_h != object.place.flip_v {
            -turn
        } else {
            turn
        };
        if turn != 0. {
            properties.fixed(0x0004, turn);
        }
        properties.text(0x0380, &object.name);
        if let Some(text) = &object.description {
            properties.text(0x0381, text);
        }
        if let Some((link, tip)) = found.link(drawing) {
            properties.data(0x0382, link);
            properties.text(0x038D, &tip);
        }
        let hidden = if object.hidden {
            0x0002_0002
        } else {
            0x0002_0000
        };
        properties.put(0x03BF, hidden);
    }

    /// The chart of the part `name`; whether it could be read.
    fn chart_shape(
        &mut self,
        name: &str,
        found: &Found,
        at: &At,
        drawing: &Drawing,
        out: &mut Gathered,
    ) -> bool {
        let size = match at {
            At::Cells(_, corners, _) => drawing.sizes.points(corners),
            At::Group => [found.object.place.w, found.object.place.h].map(|side| side / 12_700.),
        };
        let Some(chart) = self.chart(name, drawing.sheet, size, None) else {
            return false;
        };
        let mut properties = Properties::default();
        self.common(&mut properties, found, drawing);
        // It is not turned, and its inside and its line are the chart's.
        properties.put(0x007F, 0x0104_0104);
        properties.put(0x00BF, 0x0008_0008);
        properties.put(0x0181, 0x0800_004E);
        properties.put(0x01BF, 0x0010_0011);
        properties.put(0x01FF, 0x0008_0008);
        let mut inside = kind_part(201, 0, found.object, at);
        inside.extend(properties.write(0xF00B));
        inside.extend(place_part(found.object, at));
        inside.extend(shape_part(0, 0xF011, &[]));
        let mut art = part_of(0x0F, 0xF004, inside.len());
        art.extend(inside);
        found.note(out.pieces.len(), out);
        out.pieces.push(Piece {
            art,
            object: object(5, 0, 0x6000 | at.flags(), &self.macro_of(found)),
            chart,
            number_at: 16,
            ..Piece::default()
        });
        true
    }

    fn shape(
        &mut self,
        shape: &Shape,
        found: &Found,
        at: &At,
        drawing: &Drawing,
        out: &mut Gathered,
    ) {
        let mut properties = Properties::default();
        self.common(&mut properties, found, drawing);
        let connects = local(&found.element.name) == "cxnSp";
        let picture = shape.is_picture;
        // What the older properties of a picture do not say.
        let mut unsaid = Vec::new();
        let kind = if picture {
            if !shape.geometry.is_rect() {
                unsaid.push("the forms pictures are cut to");
            }
            75
        } else {
            form(shape, found.object, &mut properties)
        };
        let behind = if picture {
            Some(shape.behind.as_ref().unwrap_or(&Fill::None))
        } else {
            shape.fill.as_ref()
        };
        let styled = shape.style.as_ref();
        let asked = |color: Option<&ShapeColor>, looks: &Looks| {
            color.map_or(Rgba::BLACK, |c| looks.color(c, Rgba::BLACK))
        };
        let looks = &self.looks_of_shapes;
        let theme = styled.and_then(|s| match s.fill.0 {
            0 | 1000 => None,
            n @ 1..1000 => looks.theme.fills.get(n - 1).or(looks.theme.fills.last()),
            n => {
                let list = &looks.theme.backgrounds;
                list.get(n - 1001).or(list.last())
            }
        });
        let fill = behind.or(theme).cloned().unwrap_or(Fill::None);
        let of_fill = asked(styled.map(|s| &s.fill.1), looks);
        self.paint(&fill, of_fill, &mut properties);
        self.line(shape, &mut properties);
        if let Some(shadow) = &shape.effects.shadow {
            let color = self.looks_of_shapes.color(&shadow.color, Rgba::BLACK);
            let (sin, cos) = shadow.way.to_radians().sin_cos();
            properties.put(0x0201, number_of(color));
            properties.fixed(0x0204, color.alpha.into());
            properties.signed(0x0205, shadow.distance * cos);
            properties.signed(0x0206, shadow.distance * sin);
            properties.signed(0x021C, shadow.blur);
            properties.put(0x023F, 0x0002_0002);
        }
        let mut text = None;
        if picture {
            // Of a shadow they have less than there is to say.
            if !shape.effects.is_none() {
                unsaid.push(EFFECTS);
            }
            if found.element.xml.contains("<a:schemeClr ") {
                unsaid.push("the theme's colors in pictures");
            }
            if let Some(Fill::Picture(fill)) = &shape.fill {
                self.picture(fill, found, &mut properties, &mut unsaid);
            }
        } else if let Some(body) = &shape.text
            && (!body.is_empty() || shape.link.is_some())
        {
            text = Some(self.said(shape, body, &mut properties, drawing));
        }
        let mut more = Vec::new();
        if picture {
            // What is copied of it, and that its colours are its own.
            for word in [7, 2, 0xFFFF, 8, 2, 1] {
                more.u16(word);
            }
        }
        more.extend(self.macro_of(found));
        let number = match kind {
            75 => 0x08,
            20 if connects => 0x01,
            1 if shape.is_text_box => 0x06,
            1 if !connects => 0x02,
            3 => 0x03,
            _ => 0x1E,
        };
        let kind = if kind == 1 && shape.is_text_box {
            202
        } else {
            kind
        };
        let mut inside = kind_part(kind, if connects { 0x0100 } else { 0 }, found.object, at);
        inside.extend(properties.write(0xF00B));
        // The image is in it once more, so that a picture has it only for
        // what it says besides.
        let package = if picture && unsaid.is_empty() {
            None
        } else {
            if !picture {
                unsaid.push("some looks of shapes");
            }
            self.beside(found, at, drawing)
        };
        if package.is_none() {
            unsaid.iter().for_each(|what| self.lost.add(what));
        }
        if let Some(package) = package {
            let mut newer = Properties::default();
            // Marked as Excel marks it, which passes it over otherwise.
            newer.data(0x43A9, package);
            inside.extend(newer.write(0xF122));
        }
        inside.extend(place_part(found.object, at));
        // Its object comes after it, in a record of its own.
        inside.extend(shape_part(0, 0xF011, &[]));
        let mut art = part_of(
            0x0F,
            0xF004,
            inside.len()
                + if text.is_some() {
                    super::objects::TEXT.len()
                } else {
                    0
                },
        );
        art.extend(inside);
        let place = out.pieces.len();
        found.note(place, out);
        if connects {
            out.joined.push(Joined {
                piece: place,
                ends: found.ends(),
            });
        }
        out.pieces.push(Piece {
            art,
            object: object(number, 0, 0x6000 | at.flags(), &more),
            text,
            number_at: 16,
            ..Piece::default()
        });
    }

    fn paint(&mut self, fill: &Fill, asked: Rgba, to: &mut Properties) {
        let looks = &self.looks_of_shapes;
        let resolve = |color: &ShapeColor| looks.color(color, asked);
        let solid = |color: Rgba, to: &mut Properties| {
            to.put(0x0181, number_of(color));
            if color.alpha < 1. {
                to.fixed(0x0182, color.alpha.into());
            }
        };
        let mut filled = true;
        match fill {
            Fill::None | Fill::Group => filled = false,
            Fill::Solid(color) => solid(resolve(color), to),
            Fill::Gradient(gradient) => {
                let stops: Vec<(f64, Rgba)> = gradient
                    .stops
                    .iter()
                    .take(100)
                    .map(|(at, color)| (*at, resolve(color)))
                    .collect();
                if let (Some(first), Some(last)) = (stops.first(), stops.last()) {
                    solid(first.1, to);
                    to.put(0x0183, number_of(last.1));
                    if last.1.alpha < 1. {
                        to.fixed(0x0184, last.1.alpha.into());
                    }
                }
                // The first colour is where the way starts.
                to.put(0x018C, 100);
                if stops.len() > 2 {
                    let mut data = Vec::new();
                    for (at, color) in &stops {
                        data.u32(number_of(*color));
                        data.u32((at.clamp(0., 1.) * 65_536.).round() as u32);
                    }
                    to.array(0x0197, 8, stops.len(), data);
                }
                match gradient.way {
                    GradientWay::Linear { angle, .. } => {
                        to.put(0x0180, 7);
                        let turn = (90. - angle).rem_euclid(360.);
                        to.fixed(0x018B, if turn > 180. { turn - 360. } else { turn });
                    }
                    GradientWay::Rect([l, t, r, b])
                    | GradientWay::Circle([l, t, r, b])
                    | GradientWay::Outline([l, t, r, b]) => {
                        to.put(0x0180, 5);
                        for (id, side) in
                            [(0x018D, l), (0x018E, t), (0x018F, 1. - r), (0x0190, 1. - b)]
                        {
                            to.fixed(id, side);
                        }
                    }
                }
            }
            Fill::Picture(fill) => match self.drawings.images.add(&fill.picture) {
                Some(number) => {
                    let tiled = matches!(fill.lay, PictureLay::Tile { .. });
                    to.put(0x0180, if tiled { 2 } else { 3 });
                    to.image(0x0186, number);
                    if fill.alpha < 1. {
                        to.fixed(0x0182, fill.alpha.into());
                    }
                }
                None => filled = false,
            },
            Fill::Pattern { name, ink, ground } => {
                let (ink, ground) = (resolve(ink), resolve(ground));
                solid(ink, to);
                to.put(0x0183, number_of(ground));
                if let Some(number) = tile(name).and_then(|t| self.drawings.images.add_bytes(&t)) {
                    to.put(0x0180, 1);
                    to.image(0x0186, number);
                }
            }
        }
        to.put(0x01BF, if filled { 0x0010_0010 } else { 0x0010_0000 });
    }

    fn line(&self, shape: &Shape, to: &mut Properties) {
        let looks = &self.looks_of_shapes;
        let none = LineLook::default();
        let own = &shape.line;
        let styled = shape.style.as_ref();
        let theme = styled.filter(|s| s.line.0 > 0).and_then(|s| {
            let list = &looks.theme.lines;
            list.get(s.line.0 - 1).or(list.last())
        });
        let theme = theme.unwrap_or(&none);
        let asked = styled.map_or(Rgba::BLACK, |s| looks.color(&s.line.1, Rgba::BLACK));
        let color = match own.fill.as_ref().or(theme.fill.as_ref()) {
            Some(Fill::Solid(color)) => looks.color(color, asked),
            Some(Fill::Gradient(gradient)) => gradient
                .stops
                .first()
                .map_or(asked, |(_, c)| looks.color(c, asked)),
            Some(Fill::Pattern { ink, .. }) => looks.color(ink, asked),
            _ => return to.put(0x01FF, 0x0008_0000),
        };
        to.put(0x01C0, number_of(color));
        if color.alpha < 1. {
            to.fixed(0x01C1, color.alpha.into());
        }
        let width = own.width.or(theme.width).unwrap_or(9525.);
        to.signed(0x01CB, width.clamp(0., 20_116_800.));
        let compound = match own.compound.or(theme.compound).unwrap_or_default() {
            Compound::Single => 0,
            Compound::Double => 1,
            Compound::ThickThin => 2,
            Compound::ThinThick => 3,
            Compound::Triple => 4,
        };
        if compound > 0 {
            to.put(0x01CD, compound);
        }
        let dash = match own.dash.as_ref().or(theme.dash.as_ref()) {
            Some(Dash::Preset(name)) => match name.as_str() {
                "sysDash" => 1,
                "sysDot" => 2,
                "sysDashDot" => 3,
                "sysDashDotDot" => 4,
                "dot" => 5,
                "dash" => 6,
                "lgDash" => 7,
                "dashDot" => 8,
                "lgDashDot" => 9,
                "lgDashDotDot" => 10,
                _ => 0,
            },
            Some(Dash::Custom(shares)) if !shares.is_empty() => 6,
            _ => 0,
        };
        if dash > 0 {
            to.put(0x01CE, dash);
        }
        let mut head = |head: Option<Head>, kind: u16, width: u16| {
            let Some(head) = head else { return };
            let number = match head.kind {
                HeadKind::Triangle => 1,
                HeadKind::Stealth => 2,
                HeadKind::Diamond => 3,
                HeadKind::Oval => 4,
                HeadKind::Open => 5,
            };
            to.put(kind, number);
            to.put(width, head.width.into());
            to.put(width + 1, head.length.into());
        };
        head(own.start.or(theme.start), 0x01D0, 0x01D2);
        head(own.end.or(theme.end), 0x01D1, 0x01D4);
        let join = match own.join.or(theme.join).unwrap_or_default() {
            Join::Bevel => 0,
            Join::Miter => 1,
            Join::Round => 2,
        };
        to.put(0x01D6, join);
        let cap = match own.cap.or(theme.cap).unwrap_or_default() {
            Cap::Round => 0,
            Cap::Square => 1,
            Cap::Flat => 2,
        };
        to.put(0x01D7, cap);
        to.put(0x01FF, 0x0008_0008);
    }

    fn picture(
        &mut self,
        fill: &PictureFill,
        found: &Found,
        to: &mut Properties,
        unsaid: &mut Vec<&'static str>,
    ) {
        match self.drawings.images.add(&fill.picture) {
            Some(number) => to.image(0x0104, number),
            None => self.lost.add("some pictures"),
        }
        let [l, t, r, b] = fill.crop;
        for (id, side) in [(0x0100, t), (0x0101, b), (0x0102, l), (0x0103, r)] {
            if side != 0. {
                to.fixed(id, side);
            }
        }
        let mut colors = 0;
        for tone in &fill.tones {
            match tone {
                Tone::Light { bright, contrast } => {
                    let steep = if *contrast <= 0. {
                        1. + contrast
                    } else {
                        1. / (1. - contrast).max(1. / 32_768.)
                    };
                    to.fixed(0x0108, steep);
                    to.fixed(0x0109, bright / 2.);
                }
                Tone::Gray => colors |= 0x0004_0004,
                Tone::TwoLevel(least) => {
                    colors |= 0x0002_0002;
                    // They have the middle only.
                    if (*least - 0.5).abs() > 0.001 {
                        unsaid.push(EFFECTS);
                    }
                }
                Tone::Instead { from, to: other }
                    if self.looks_of_shapes.color(other, Rgba::BLACK).alpha == 0. =>
                {
                    let from = self.looks_of_shapes.color(from, Rgba::BLACK);
                    to.put(0x0107, number_of(from));
                }
                _ => unsaid.push(EFFECTS),
            }
        }
        if colors != 0 {
            to.put(0x013F, colors);
        }
        if fill.alpha < 1.
            || !fill.effects.is_empty()
            || found.element.xml.contains("artisticEffect")
        {
            unsaid.push(EFFECTS);
        }
        let xml = &found.element.xml;
        // Its title, that it says nothing, that its sides may change apart,
        // and its depth.
        if xml.contains(" title=\"")
            || xml.contains("decorative ")
            || !xml.contains(" noChangeAspect=\"1\"")
            || xml.contains("<a:scene3d")
            || xml.contains("<a:sp3d")
        {
            unsaid.push("some settings of pictures");
        }
        if found.element.xml.contains("svgBlip ") {
            unsaid.push("SVG pictures, which become plain ones");
        }
        if found.element.xml.contains(" r:link=") {
            unsaid.push("the files that pictures are linked to");
        }
        if found.element.xml.contains("cameraTool") {
            self.lost.add("the cells linked pictures show");
        }
    }

    /// The text of a shape, and how it lies.
    pub(super) fn said(
        &mut self,
        shape: &Shape,
        body: &TextBody,
        to: &mut Properties,
        drawing: &Drawing,
    ) -> Said {
        to.put(0x0080, 0);
        for (id, inset, usual) in [
            (0x0081, body.insets[0], 91_440),
            (0x0082, body.insets[1], 45_720),
            (0x0083, body.insets[2], 91_440),
            (0x0084, body.insets[3], 45_720),
        ] {
            if inset != usual {
                to.signed(id, inset as f64);
            }
        }
        to.put(0x0085, if body.wrap { 0 } else { 2 });
        // That a box grows with its text is only in its newer form: Excel
        // sizes one that has it here again when it opens the file.
        to.put(0x00BF, 0x001A_0010);
        let looks = &self.looks_of_shapes;
        let style = shape.style.as_ref();
        let asked = style.and_then(|s| s.text.as_ref());
        let asked = asked.map_or_else(
            || looks.color(&ShapeColor::theme(1), Rgba::BLACK),
            |color| looks.color(color, Rgba::BLACK),
        );
        let heading = style.is_some_and(|s| s.heading);
        // What is not said here is said beside it.
        let mut unsaid = Lost::default();
        let mut text = Text::default();
        let mut place = 0;
        for (i, paragraph) in body.paragraphs.iter().enumerate() {
            if i > 0 {
                text.text.push('\n');
                place += 1;
            }
            for run in &paragraph.runs {
                let Ok(at) = u16::try_from(place) else { break };
                let node = font_of(&run.look, looks, asked, heading);
                let font = self.styles.font_of_text(&node, &mut unsaid);
                text.runs.pop_if(|(last, _)| *last == at);
                if text.runs.last().is_none_or(|(_, last)| *last != font) {
                    text.runs.push((at, font));
                }
                text.text += &run.text;
                place += run.text.encode_utf16().count();
            }
        }
        let align = body.paragraphs.first().map_or(TextAlign::Left, |p| p.align);
        let align = match align {
            _ if body.centered => 2,
            TextAlign::Left => 1,
            TextAlign::Center => 2,
            TextAlign::Right => 3,
            TextAlign::Justify => 4,
            TextAlign::Distribute => 7,
        };
        let anchor = match body.anchor {
            TextAnchor::Top => 1,
            TextAnchor::Middle => 2,
            TextAnchor::Bottom => 3,
        };
        let link = shape.link.as_ref().and_then(|formula| {
            let place = Place::List {
                sheet: drawing.sheet,
                at: (0, 0),
            };
            let found = self.formulas.compile(formula, place)?;
            (!found.gone && !found.beyond && found.arrays.is_empty()).then_some(found.tokens)
        });
        if shape.link.is_some() && link.is_none() {
            self.lost.add("some cells whose text shapes show");
        }
        Said {
            text,
            flags: 0x0200 | align << 1 | anchor << 4,
            turned: match body.way {
                TextWay::Across => 0,
                TextWay::Stacked => 1,
                TextWay::Up => 2,
                TextWay::Down => 3,
            },
            link: link.unwrap_or_default(),
        }
    }

    /// The shape as the .xlsx package has it, in a package of its own.
    fn beside(&mut self, found: &Found, at: &At, drawing: &Drawing) -> Option<Vec<u8>> {
        // By the names Excel gives the elements.
        if !matches!(&*found.element.name, "xdr:sp" | "xdr:cxnSp" | "xdr:pic") {
            return None;
        }
        let room = MOST_BESIDE.saturating_sub(self.drawings.images.beside);
        let mut size = found.element.xml.len();
        if size > room {
            return None;
        }
        let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
        let mut relations = String::new();
        let mut kinds = String::new();
        let mut used: Vec<&str> = found.element.xml.split('"').skip(1).step_by(2).collect();
        used.sort_unstable();
        used.dedup();
        for id in used {
            let Some(link) = drawing.links.get(id) else {
                continue;
            };
            let (target, mode) = if link.external {
                (link.target.clone(), " TargetMode=\"External\"")
            } else if link.kind == "hyperlink" {
                let place = link.target.split_once('#')?.1;
                (format!("#{place}"), "")
            } else {
                let known = self.drawings.images.sizes.get(&link.target);
                if known.is_some_and(|known| size + known > room) {
                    return None;
                }
                let picture = bytes(self.archive, &link.target)?;
                let sizes = &mut self.drawings.images.sizes;
                sizes.insert(link.target.clone(), picture.len());
                size += picture.len();
                if size > room {
                    return None;
                }
                let extension = link.target.rsplit_once('.')?.1.to_ascii_lowercase();
                let name = format!("media/image{}.{extension}", parts.len() + 1);
                let kind = match &*extension {
                    "jpg" => "jpeg",
                    "tif" => "tiff",
                    "svg" => "svg+xml",
                    "emf" => "x-emf",
                    "wmf" => "x-wmf",
                    "wdp" => "vnd.ms-photo",
                    "png" | "jpeg" | "gif" | "bmp" | "tiff" | "webp" => &extension,
                    _ => return None,
                };
                let kind =
                    format!(r#"<Default Extension="{extension}" ContentType="image/{kind}"/>"#);
                if !kinds.contains(&kind) {
                    kinds += &kind;
                }
                parts.push((format!("drs/{name}"), picture));
                (name, "")
            };
            relations += &format!(
                r#"<Relationship Id="{}" Type="{}" Target="{}"{mode}/>"#,
                escape(id),
                escape(&link.whole),
                escape(&target)
            );
        }
        // Where it is, which is said again beside it: Excel does not read
        // one over cells without.
        let (shape, place) = match at {
            At::Group => (
                format!(
                    "<xdr:object{}>{}</xdr:object>",
                    names(found.spaces),
                    found.element.xml
                ),
                String::new(),
            ),
            At::Cells(moves, [c1, x1, r1, y1, c2, x2, r2, y2], _) => {
                // How it goes with its cells, which is told in both.
                let (edit, marks) = match moves & 3 {
                    0 => ("", ""),
                    1 | 2 => (r#" editAs="oneCell""#, r#" fResize="1""#),
                    _ => (r#" editAs="absolute""#, r#" fMove="1" fResize="1""#),
                };
                let sizes = drawing.sizes;
                let across = |c: u16, x: u16| {
                    (f64::from(sizes.width(c.into())) * f64::from(x) / 1024. * EMU).round()
                };
                let down = |r: u16, y: u16| {
                    (f64::from(sizes.height(r.into())) * f64::from(y) / 256. * EMU).round()
                };
                let corners = [
                    ("from", c1, across(*c1, *x1), r1, down(*r1, *y1)),
                    ("to", c2, across(*c2, *x2), r2, down(*r2, *y2)),
                ];
                let [from, to] = corners.map(|(name, c, x, r, y)| {
                    format!(
                        "<xdr:{name}><xdr:col>{c}</xdr:col><xdr:colOff>{x}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{y}</xdr:rowOff></xdr:{name}>"
                    )
                });
                let again = corners.map(|(name, c, x, r, y)| {
                    format!(r#"<a:{name} row="{r}" col="{c}" rowOffset="{y}" colOffset="{x}"/>"#)
                });
                (
                    format!(
                        "<xdr:anchor{}><xdr:twoCellAnchor{edit}>{from}{to}{}<xdr:clientData/></xdr:twoCellAnchor></xdr:anchor>",
                        names(found.spaces),
                        found.element.xml
                    ),
                    format!("<a:xlAnchor{marks}>{}</a:xlAnchor>", again.concat()),
                )
            }
        };
        const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
        const OWN: &str = "http://schemas.microsoft.com/office/2006/relationships";
        let (name, kind, relation) = match &*found.element.name {
            "xdr:cxnSp" => ("connectorxml", "DrsConnector", "connectorXml"),
            "xdr:pic" => ("picturexml", "DrsPicture", "pictureXml"),
            _ => ("shapexml", "DrsShape", "shapeXml"),
        };
        let mut all = vec![
            (
                "[Content_Types].xml".to_owned(),
                format!(
                    r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{kinds}<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/drs/{name}.xml" ContentType="application/vnd.ms-office.{kind}+xml"/><Override PartName="/drs/downrev.xml" ContentType="application/vnd.ms-office.DrsDownRev+xml"/></Types>"#
                )
                .into_bytes(),
            ),
            (
                "_rels/.rels".to_owned(),
                super::super::relationships(&format!(
                    r#"<Relationship Id="rId1" Type="{OWN}/{relation}" Target="drs/{name}.xml"/><Relationship Id="rId2" Type="{OWN}/downRev" Target="drs/downrev.xml"/>"#
                ))
                .into_bytes(),
            ),
            (format!("drs/{name}.xml"), format!("{HEAD}{shape}").into_bytes()),
            (
                // Without a sum of the older properties, Excel does not
                // compare them with what it would have written, and takes
                // this for the shape.
                "drs/downrev.xml".to_owned(),
                format!(
                    r#"{HEAD}<a:downRevStg xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" shapeCheckSum="" textCheckSum="" shapeId="{}" ver="1">{place}</a:downRevStg>"#,
                    found.number().unwrap_or(2)
                )
                .into_bytes(),
            ),
        ];
        if !relations.is_empty() {
            all.push((
                format!("drs/_rels/{name}.xml.rels"),
                super::super::relationships(&relations).into_bytes(),
            ));
        }
        all.extend(parts);
        let package = super::super::super::zip_parts(all.into_iter()).ok()?;
        self.drawings.images.beside += package.len();
        Some(package)
    }
}

/// An element of a drawing and the object it is.
pub(super) struct Found<'a> {
    pub element: &'a Child,
    pub object: &'a Object,
    pub spaces: &'a Spaces,
}

impl Found<'_> {
    /// The first tag of the XML whose name ends in `name`.
    pub(super) fn tag(&self, name: &str) -> Option<Tag> {
        let xml = &self.element.xml;
        let at = xml.find(name)?;
        Tag::parse(&xml[xml[..at].rfind('<')?..])
    }

    /// Its number in the XML.
    fn number(&self) -> Option<u32> {
        self.tag(":cNvPr ")?.get("id")?.parse().ok()
    }

    pub(super) fn note(&self, piece: usize, out: &mut Gathered) {
        if let Some(id) = self.number() {
            out.numbers.entry(id).or_insert(piece);
        }
    }

    /// What a connector joins.
    fn ends(&self) -> [Option<(u32, u32)>; 2] {
        ["stCxn ", "endCxn "].map(|name| {
            let tag = self.tag(name)?;
            let of = |name: &str| tag.get(name)?.parse().ok();
            Some((of("id")?, of("idx")?))
        })
    }

    /// Where a click on it leads, as its property has it, and the tip.
    fn link(&self, drawing: &Drawing) -> Option<(Vec<u8>, String)> {
        let whole = &self.element.xml;
        // Its own is in what names it first; text and members have others.
        let own = &whole[whole.find(":cNvPr ")?..];
        if own[..own.find('>')?].ends_with('/') {
            return None;
        }
        let head = &own[..own.find(":cNvPr>")?];
        let at = head.find(":hlinkClick ")?;
        let tag = Tag::parse(&head[head[..at].rfind('<')?..])?;
        let link = drawing.links.get(&tag.get("r:id")?)?;
        let (target, location) = match link.target.split_once('#') {
            Some((target, place)) => (target, Some(place)),
            None => (link.target.as_str(), None),
        };
        // One within the workbook has a place alone.
        let target = Some(target).filter(|t| link.external && !t.is_empty());
        let tip = tag.get("tooltip").unwrap_or_default();
        Some((rules::link(target, location, None), tip))
    }
}

/// Namespaces as attributes, with those every drawing has.
fn names(spaces: &Spaces) -> String {
    let mut out = String::new();
    for (name, value) in spaces {
        out += &format!(" {name}=\"{value}\"");
    }
    for (name, value) in [("xmlns:xdr", DRAWING), ("xmlns:r", RELATIONS)] {
        if !spaces.iter().any(|(known, _)| known == name) {
            out += &format!(" {name}=\"{value}\"");
        }
    }
    out
}

/// An element in an anchor, to be read.
fn wrapped(xml: &str, spaces: &Spaces) -> String {
    format!("<xdr:a{}>{xml}</xdr:a>", names(spaces))
}

fn is_object(name: &str) -> bool {
    matches!(
        name,
        "sp" | "cxnSp" | "pic" | "grpSp" | "graphicFrame" | "contentPart" | "AlternateContent"
    )
}

/// Whether a way of writing something holds ink, which has a picture of it
/// in the other way.
fn element_is_ink(way: &Child) -> bool {
    way.xml.contains("contentPart")
}

/// Where an anchor is; `None` for one past the last row or column.
fn place_of(tag: &Tag, parts: &[Child], sizes: &Sizes) -> Option<At> {
    let find = |name: &str| parts.iter().find(|p| local(&p.name) == name);
    let numbers = |name: &str, keys: [&str; 2]| {
        let tag = find(name).and_then(|p| split_element(&p.xml));
        keys.map(|key| {
            let value = tag.as_ref().and_then(|(tag, _)| tag.get(key));
            let value = value.and_then(|v| v.parse::<f64>().ok());
            value.filter(|v| v.is_finite()).unwrap_or(0.) / EMU
        })
    };
    let corner = |name: &str| -> Option<[(u32, f64); 2]> {
        let mut out = [(0, 0.); 2];
        for part in children(&find(name)?.xml) {
            let value = split_element(&part.xml)?.1.trim().parse::<f64>();
            let value = value.unwrap_or(0.).clamp(-1e13, 1e13);
            match local(&part.name) {
                "col" => out[0].0 = value.max(0.) as u32,
                "colOff" => out[0].1 = value / EMU,
                "row" => out[1].0 = value.max(0.) as u32,
                "rowOff" => out[1].1 = value / EMU,
                _ => {}
            }
        }
        Some(out)
    };
    // Goes on from a place by a length, cell by cell.
    let on = |[(mut c, mut x), (mut r, mut y)]: [(u32, f64); 2], [w, h]: [f64; 2]| {
        (x, y) = (x + w, y + h);
        while c < 256 && x > f64::from(sizes.width(c)) {
            x -= f64::from(sizes.width(c));
            c += 1;
        }
        if r < 65_536 && y > f64::from(sizes.height(r)) {
            (r, y) = sizes.below(r, y);
        }
        [(c, x), (r, y)]
    };
    let (moves, from, to) = match corner("from") {
        Some(from) => match corner("to") {
            Some(to) => {
                let moves = match tag.get("editAs").as_deref() {
                    Some("oneCell") => 2,
                    Some("absolute") => 3,
                    _ => 0,
                };
                (moves, from, to)
            }
            None => (2, from, on(from, numbers("ext", ["cx", "cy"]))),
        },
        None => {
            let from = on([(0, 0.); 2], numbers("pos", ["x", "y"]));
            (3, from, on(from, numbers("ext", ["cx", "cy"])))
        }
    };
    if from[0].0 > 255 || from[1].0 > 65_535 {
        return None;
    }
    let about = find("clientData").and_then(|p| split_element(&p.xml));
    let is = |name: &str| {
        let said = about.as_ref().and_then(|(tag, _)| tag.get(name));
        !matches!(said.as_deref(), Some("0" | "false"))
    };
    let flags = u16::from(is("fLocksWithSheet")) | u16::from(is("fPrintsWithSheet")) << 4;
    Some(At::Cells(moves, sizes.place(from, to), flags))
}

/// The part that says what kind of shape it is, and how it is flipped. Its
/// number is put in later.
fn kind_part(kind: u16, more: u32, object: &Object, at: &At) -> Vec<u8> {
    let mut flags = 0x0A00 | more;
    if kind == 0 && more & 1 != 0 {
        flags = 0x0201;
    }
    if matches!(at, At::Group) {
        flags |= 2;
    }
    flags |= u32::from(object.place.flip_h) << 6 | u32::from(object.place.flip_v) << 7;
    let mut data = Vec::new();
    data.u32(0);
    data.u32(flags);
    shape_part(kind << 4 | 2, 0xF00A, &data)
}

/// The piece of the shape `object` of a numbered kind.
pub(super) fn finished(
    kind: u16,
    object: &Object,
    at: &At,
    properties: Properties,
    record: Vec<u8>,
    text: Option<Said>,
) -> Piece {
    let mut inside = kind_part(kind, 0, object, at);
    inside.extend(properties.write(0xF00B));
    inside.extend(place_part(object, at));
    // Its object comes after it, in a record of its own.
    inside.extend(shape_part(0, 0xF011, &[]));
    let more = text.as_ref().map_or(0, |_| super::objects::TEXT.len());
    let mut art = part_of(0x0F, 0xF004, inside.len() + more);
    art.extend(inside);
    Piece {
        art,
        object: record,
        text,
        number_at: 16,
        ..Piece::default()
    }
}

/// Where the shape is, in the sheet or in its group.
fn place_part(object: &Object, at: &At) -> Vec<u8> {
    let mut data = Vec::new();
    match at {
        At::Cells(moves, corners, _) => {
            data.u16(*moves);
            for corner in corners {
                data.u16(*corner);
            }
            shape_part(0, 0xF010, &data)
        }
        At::Group => {
            let place = &object.place;
            let (mut x, mut y, mut w, mut h) = (place.x, place.y, place.w, place.h);
            // One on its side is said by the box it lies in.
            if place.is_sideways() {
                (x, y) = (x + (w - h) / 2., y + (h - w) / 2.);
                (w, h) = (h, w);
            }
            for side in [x, y, x + w, y + h] {
                data.u32((side.clamp(-2e9, 2e9).round() as i32).cast_unsigned());
            }
            shape_part(0, 0xF00F, &data)
        }
    }
}

/// The number of a shape's form, whose handles go among the properties; 0
/// for one that is drawn point by point.
fn form(shape: &Shape, object: &Object, to: &mut Properties) -> u16 {
    let (w, h) = (object.place.w.max(1.), object.place.h.max(1.));
    if let Geometry::Preset { name, adjusts } = &shape.geometry
        && let Some(kind) = shape_kinds::number(name)
        && let Some(older) = shape_kinds::older_adjusts(name, adjusts, w, h)
    {
        for (place, value) in older {
            to.signed(0x0147 + place as u16, value.into());
        }
        return kind;
    }
    let outline = shape.geometry.outline(w, h);
    let points: usize = outline.paths.iter().map(|p| p.segments.len() * 3).sum();
    if points == 0 || points > MOST_POINTS {
        return 1;
    }
    let (mut vertices, mut count) = (Vec::new(), 0);
    let (mut steps, mut number) = (Vec::new(), 0);
    let mut step = |step: u16| {
        steps.u16(step);
        number += 1;
    };
    let mut point = |(x, y): (f64, f64)| {
        for side in [x, y] {
            vertices.u32((side.clamp(-2e9, 2e9).round() as i32).cast_unsigned());
        }
        count += 1;
    };
    for path in &outline.paths {
        for (i, segment) in path.segments.iter().enumerate() {
            match segment {
                Segment::Move(at) => {
                    step(0x4000);
                    point(*at);
                }
                Segment::Line(at) => {
                    step(0x0001);
                    point(*at);
                }
                Segment::Cubic(a, b, c) => {
                    step(0x2001);
                    for at in [a, b, c] {
                        point(*at);
                    }
                }
                Segment::Close => step(0x6001),
            }
            if i == 0 {
                if path.fill == PathFill::None {
                    step(0xAA00);
                }
                if !path.stroke {
                    step(0xAB00);
                }
            }
        }
        step(0x8000);
    }
    to.put(0x0140, 0);
    to.put(0x0141, 0);
    to.signed(0x0142, w);
    to.signed(0x0143, h);
    // Its points and steps say its form.
    to.put(0x0144, 4);
    to.array(0x0145, 8, count, vertices);
    to.array(0x0146, 2, number, steps);
    0
}

/// A pattern as an image of the dots in front, black, and those behind.
fn tile(name: &str) -> Option<Picture> {
    let rows = pattern::tile(name);
    let image = image::GrayImage::from_fn(8, 8, |x, y| {
        let front = rows[y as usize] >> (7 - x) & 1 != 0;
        image::Luma([if front { 0 } else { 255 }])
    });
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Picture::from_bytes(out.into_inner(), None)
}

/// The font of a run, as a piece of a cell's text has it.
fn font_of(look: &RunLook, looks: &Looks, asked: Rgba, heading: bool) -> Node {
    let mut out = String::from("<rPr>");
    for (set, name) in [
        (look.bold, "b"),
        (look.italic, "i"),
        (look.strike, "strike"),
    ] {
        if set {
            out += &format!("<{name}/>");
        }
    }
    out += match look.underline {
        Underline::None => "",
        Underline::Double => r#"<u val="double"/>"#,
        Underline::Single => "<u/>",
    };
    if look.raised != 0. {
        let way = if look.raised > 0. { "super" } else { "sub" };
        out += &format!(r#"<vertAlign val="{way}script"/>"#);
    }
    let color = look.color.as_ref().map_or(asked, |c| looks.color(c, asked));
    let family = match look.family.as_deref() {
        Some("+mj-lt") => &looks.theme.major,
        Some("+mn-lt") => &looks.theme.minor,
        Some(name) if !name.is_empty() => name,
        _ if heading => &looks.theme.major,
        _ => &looks.theme.minor,
    };
    out += &format!(
        r#"<sz val="{}"/><color rgb="FF{:06X}"/><rFont val="{}"/></rPr>"#,
        look.size.clamp(1., 409.),
        color.rgb,
        escape(family)
    );
    root(Pull::new(&mut out.as_bytes()).all()).unwrap_or_default()
}
