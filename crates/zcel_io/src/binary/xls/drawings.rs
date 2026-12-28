//! Pictures and shapes ([MS-ODRAW]): what an .xls says of them in numbered
//! properties, as the drawing part an .xlsx has. Excel 2007 and later put
//! the shape as such a part has it beside the properties, which is what is
//! read where nothing else has changed the shape since.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::io::{Cursor, Read};
use std::sync::Arc;

use md5::{Digest, Md5};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::{Fill, Object as Drawn};
use zcel_core::{Picture, PictureFormat};

use super::super::model::{Color, DECLARATION, Font, Rich, attr};
use super::super::reader::Bytes;
use super::controls::{Control, Placed, Written};
use super::{Address, NOTE, shape_kinds};
use crate::package::{Child, Doc, local, shapes, split_element};

/// The kinds of parts of a drawing.
const GROUP: u16 = 0xF003;
const SHAPE: u16 = 0xF004;
/// How deep groups may stand in groups.
const MOST_DEEP: usize = 32;
/// How much what is packed in a file's drawings may become.
const MOST_UNPACKED: u64 = 256 << 20;
/// The most of one shape as an .xlsx has it.
const MOST_OF_SHAPE: u64 = 4 << 20;
/// EMU to the pixel.
pub(super) const EMU: f64 = 9525.;

/// The most namespaces taken from one tag.
const MOST_SPACES: usize = 100;

const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const CHART: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
const LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const HD_PHOTO: &str = "http://schemas.microsoft.com/office/2007/relationships/hdphoto";
/// What says that a shape stands for a control, and for whom it is.
const COMPATIBLE: &str = "{63B3BB69-23CF-44E3-9099-C40C66FF867C}";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const SPACES: &str = r#"xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// A part of a drawing.
#[derive(Clone, Copy)]
struct Part<'a> {
    /// Its version in four bits and its instance.
    head: u16,
    kind: u16,
    data: &'a [u8],
    /// Where its bytes start in the drawing.
    at: usize,
}

/// The parts one after another in `data`, which starts at `at`.
fn parts(mut data: &[u8], mut at: usize) -> impl Iterator<Item = Part<'_>> {
    std::iter::from_fn(move || {
        let mut r = Bytes(data);
        let (head, kind, size) = (r.u16()?, r.u16()?, r.u32()? as usize);
        let content = r.0.get(..size).unwrap_or(r.0);
        let part = Part {
            head,
            kind,
            data: content,
            at: at + 8,
        };
        data = &r.0[content.len()..];
        at += 8 + content.len();
        Some(part)
    })
}

impl<'a> Part<'a> {
    fn parts(self) -> impl Iterator<Item = Part<'a>> {
        parts(self.data, self.at)
    }

    fn end(self) -> usize {
        self.at + self.data.len()
    }
}

/// The images of a workbook, which its drawings number from one.
#[derive(Default)]
pub(super) struct Images {
    art: Vec<u8>,
    /// Each image's kind, instance and place in `art`.
    places: Vec<(u16, u16, std::ops::Range<usize>)>,
    /// The parts of those used.
    names: HashMap<usize, Option<String>>,
    /// The parts made, and the bytes of each.
    pub files: Vec<(String, Vec<u8>)>,
    /// Their names, by the sums of their bytes.
    known: HashMap<[u8; 16], String>,
    unpacked: u64,
}

impl Images {
    /// Takes one more of the workbook's drawing records.
    pub(super) fn add_art(&mut self, art: &[u8]) {
        self.art.extend(art);
    }

    /// Finds the images, once all the records are there.
    pub(super) fn read(&mut self) {
        let art = std::mem::take(&mut self.art);
        let all = parts(&art, 0).find(|p| p.kind == 0xF000);
        let store = all.and_then(|p| p.parts().find(|p| p.kind == 0xF001));
        let mut places = Vec::new();
        for entry in store.into_iter().flat_map(Part::parts) {
            // The image itself, or an entry that has it at its end, after
            // its name.
            let image = if entry.kind == 0xF007 {
                let name = usize::from(entry.data.get(33).copied().unwrap_or(0));
                let start = (36 + name).min(entry.data.len());
                parts(&entry.data[start..], entry.at + start).next()
            } else {
                Some(entry)
            };
            places.push(image.map_or((0, 0, 0..0), |image| {
                (image.kind, image.head >> 4, image.at..image.end())
            }));
        }
        self.places = places;
        self.art = art;
    }

    /// The part of the image numbered `number`, made when it is first
    /// asked for; `None` for one that cannot be read.
    fn part(&mut self, number: u32) -> Option<String> {
        let place = (number as usize).checked_sub(1)?;
        if let Some(known) = self.names.get(&place) {
            return known.clone();
        }
        let (kind, instance, bytes) = self.places.get(place)?.clone();
        let made = image(kind, instance, &self.art[bytes], &mut self.unpacked);
        let name = made.map(|(extension, data)| self.add(extension, data));
        self.names.insert(place, name.clone());
        name
    }

    fn add(&mut self, extension: &str, data: Vec<u8>) -> String {
        let sum = Md5::digest(&data).into();
        if let Some(name) = self.known.get(&sum) {
            return name.clone();
        }
        let name = format!("image{}.{extension}", self.files.len() + 1);
        self.files.push((format!("xl/media/{name}"), data));
        self.known.insert(sum, name.clone());
        name
    }
}

/// Inflates `data`, as long as there is room for what comes of it.
fn unpacked(data: impl Read, most: u64, used: &mut u64) -> Option<Vec<u8>> {
    let room = MOST_UNPACKED.saturating_sub(*used).min(most);
    let mut out = Vec::new();
    data.take(room + 1).read_to_end(&mut out).ok()?;
    *used += out.len() as u64;
    (out.len() as u64 <= room).then_some(out)
}

/// The file an image of the kind `kind` is, and how such files are called.
fn image(kind: u16, instance: u16, data: &[u8], used: &mut u64) -> Option<(&'static str, Vec<u8>)> {
    // One or two checksums come first: an odd instance has two.
    let sums = if instance & 1 == 1 { 32 } else { 16 };
    let mut r = Bytes(data);
    r.take(sums)?;
    let extension = match kind {
        0xF01A | 0xF01B => {
            let size = r.u32()?;
            r.take(16)?;
            let points = [r.u32()?, r.u32()?];
            r.u32()?;
            let packed = r.u8()? == 0;
            r.u8()?;
            let data = if packed {
                let most = u64::from(size).max(1 << 20);
                unpacked(flate2::read::ZlibDecoder::new(r.0), most, used)?
            } else {
                r.0.to_vec()
            };
            return Some(if kind == 0xF01A {
                ("emf", data)
            } else {
                ("wmf", with_size(data, points))
            });
        }
        0xF01D | 0xF02A => "jpeg",
        0xF01E => "png",
        0xF01F => "bmp",
        0xF029 => "tiff",
        _ => return None,
    };
    r.u8()?;
    if extension == "bmp" {
        return Some(("bmp", bitmap(r.0)?));
    }
    Some((extension, r.0.to_vec()))
}

/// A Windows metafile after the header that says how large it is, which
/// files have and drawings do not.
fn with_size(data: Vec<u8>, [w, h]: [u32; 2]) -> Vec<u8> {
    if data.starts_with(b"\xd7\xcd\xc6\x9a") {
        return data;
    }
    // In twentieths of a point, or as many to the inch as fit.
    let mut inch = 1440.;
    let most = f64::from(w.max(h)) / 914_400. * inch;
    if most > 32_000. {
        inch *= 32_000. / most;
    }
    let side = |emu: u32| (f64::from(emu) / 914_400. * inch).round() as u16;
    let words = [
        0xCDD7,
        0x9AC6,
        0,
        0,
        0,
        side(w),
        side(h),
        (inch as u16).max(1),
        0,
        0,
    ];
    let sum = words.iter().fold(0, |sum, word| sum ^ word);
    let mut out: Vec<u8> = words
        .iter()
        .chain([&sum])
        .flat_map(|w| w.to_le_bytes())
        .collect();
    out.extend(data);
    out
}

/// A bitmap with the header of a file, which says where its dots start.
fn bitmap(data: &[u8]) -> Option<Vec<u8>> {
    let mut r = Bytes(data);
    let head = r.u32()?;
    let (bits, packing, used) = if head == 12 {
        r.take(6)?;
        (r.u16()?, 0, 0)
    } else {
        r.take(10)?;
        let (bits, packing) = (r.u16()?, r.u32()?);
        r.take(12)?;
        (bits, packing, r.u32()?)
    };
    let colors = match (used, bits) {
        (0, 1..=8) => 1 << bits,
        (used, _) => used.min(256),
    };
    let masks = if packing == 3 && head == 40 { 12 } else { 0 };
    let start = head
        .checked_add(colors * if head == 12 { 3 } else { 4 } + masks)?
        .checked_add(14)?;
    let size = u32::try_from(data.len()).ok()?.checked_add(14)?;
    let mut out = b"BM".to_vec();
    out.extend(size.to_le_bytes());
    out.extend([0; 4]);
    out.extend(start.to_le_bytes());
    out.extend(data);
    Some(out)
}

/// A small image of two colours, `file`, with others for them: a pattern's
/// own say only which dots are in front, which are the dark ones.
fn tile_in(file: &[u8], [front, back]: [[u8; 3]; 2]) -> Option<Vec<u8>> {
    // Asked before it is unpacked: every pair of colours is.
    let size = Picture::from_bytes(file.to_vec(), None)?.pixel_size()?;
    if size.0 > 64 || size.1 > 64 {
        return None;
    }
    let mut image = crate::raster::unpacked(file)?.into_rgba8();
    for dot in image.pixels_mut() {
        let light: u32 = dot.0[..3].iter().map(|&c| u32::from(c)).sum();
        let [r, g, b] = if light < 384 { front } else { back };
        dot.0 = [r, g, b, 255];
    }
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The numbered properties of a shape.
#[derive(Default)]
struct Properties<'a>(HashMap<u16, (u32, &'a [u8])>);

impl<'a> Properties<'a> {
    fn add(&mut self, part: Part<'a>) {
        let count = usize::from(part.head >> 4);
        let mut r = Bytes(part.data);
        let mut more = part.data.get(count * 6..).unwrap_or_default();
        for _ in 0..count {
            let (Some(id), Some(value)) = (r.u16(), r.u32()) else {
                return;
            };
            let mut data: &[u8] = &[];
            if id & 0x8000 != 0 {
                let size = (value as usize).min(more.len());
                (data, more) = more.split_at(size);
            }
            // What the older properties say comes first.
            self.0.entry(id & 0x3FFF).or_insert((value, data));
        }
    }

    fn get(&self, id: u16) -> Option<u32> {
        self.0.get(&id).map(|(value, _)| *value)
    }

    fn signed(&self, id: u16) -> Option<i32> {
        self.get(id).map(u32::cast_signed)
    }

    /// A number with 16 bits after its point.
    fn fixed(&self, id: u16) -> Option<f64> {
        self.signed(id).map(|v| f64::from(v) / 65_536.)
    }

    fn data(&self, id: u16) -> &'a [u8] {
        self.0.get(&id).map_or(&[], |(_, data)| data)
    }

    /// One of the settings that share the property `id`; `usual` when
    /// nothing is said of it.
    fn is(&self, id: u16, bit: u32, usual: bool) -> bool {
        match self.get(id) {
            Some(value) if value >> (bit + 16) & 1 != 0 => value >> bit & 1 != 0,
            _ => usual,
        }
    }

    fn text(&self, id: u16) -> String {
        let (pairs, _) = self.data(id).as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|p| u16::from_le_bytes(*p)).collect();
        let text = String::from_utf16_lossy(&units);
        text.trim_end_matches('\0').to_owned()
    }

    /// The numbers of an array, of `wide` in each of its elements.
    fn array(&self, id: u16, wide: usize) -> Vec<Vec<i64>> {
        let mut r = Bytes(self.data(id));
        let head = (|| Some((r.u16()?, r.u16()?, r.u16()?)))();
        let Some((count, _, size)) = head else {
            return Vec::new();
        };
        // A size of less than nothing is that of numbers cut in half.
        let size = if size == 0xFFF0 { 4 } else { usize::from(size) };
        if size == 0 || !size.is_multiple_of(wide) {
            return Vec::new();
        }
        let elements = r.0.chunks_exact(size).take(count.into());
        elements
            .map(|element| {
                let numbers = element.chunks_exact(size / wide);
                numbers
                    .map(|n| match *n {
                        [a, b] => i64::from(u16::from_le_bytes([a, b])),
                        [a, b, c, d] => i64::from(i32::from_le_bytes([a, b, c, d])),
                        _ => 0,
                    })
                    .collect()
            })
            .collect()
    }
}

/// What a sheet's records say an object is.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Kind {
    pub kind: u16,
    pub number: u16,
    /// Another program's document, or a picture of cells.
    pub linked: bool,
    /// The second of the two.
    pub camera: bool,
    /// Whether it may be changed on a protected sheet, and whether it is
    /// left out on paper.
    pub unlocked: bool,
    pub unprinted: bool,
}

impl Kind {
    /// The kind of what is the program's own, such as a filter's arrow.
    pub(super) const NOTHING: u16 = 0xFFFF;
}

/// The text of a shape, and how it lies.
#[derive(Default)]
pub(super) struct Words {
    pub rich: Rich,
    pub flags: u16,
    pub turned: u16,
    /// The cell whose text it is.
    pub link: Option<String>,
}

/// The drawing of a sheet as its records are read.
#[derive(Default)]
pub(super) struct Art {
    pub bytes: Vec<u8>,
    /// The objects and the texts, by where in the bytes they come.
    pub objects: Vec<(usize, Kind)>,
    pub words: Vec<(usize, Words)>,
    /// The parts of the charts, by the places of their objects among them.
    pub charts: HashMap<usize, String>,
    /// The controls among the objects, by their places, and the macros
    /// that objects run.
    pub controls: HashMap<usize, Control>,
    pub macros: HashMap<usize, String>,
}

/// Where a sheet's columns and rows start, in pixels, and after the last
/// where that ends.
pub(super) struct Cells {
    pub lefts: Vec<f64>,
    pub tops: Vec<f64>,
}

/// Where the cell numbered `at` starts, and how large it is.
fn span(starts: &[f64], at: u16) -> (f64, f64) {
    let last = starts.len().saturating_sub(2);
    let at = usize::from(at).min(last);
    let start = starts.get(at).copied().unwrap_or(0.);
    let end = starts.get(at + 1).copied().unwrap_or(start);
    (start * EMU, (end - start) * EMU)
}

/// What drawings are made with.
pub(super) struct Making<'a> {
    pub images: &'a mut Images,
    pub fonts: &'a [Font],
    pub palette: &'a [[u8; 3]],
    /// The theme's colours, in the order files number them.
    pub theme: &'a [u32],
    pub cells: Cells,
    /// The number of the first shape of the sheet's legacy drawing.
    pub first: u32,
    pub lost: &'a mut dyn FnMut(&'static str),
}

/// A note's box: its corners as the record has them, and its colour if it
/// is not the usual one.
pub(super) type NoteBox = ([u16; 8], Option<String>);

/// What became of a sheet's drawing.
#[derive(Default)]
pub(super) struct Made {
    /// The drawing part, unless there is nothing in it.
    pub part: Option<String>,
    pub relations: String,
    /// The box of each note, by the number of its object, and its colour.
    pub notes: HashMap<u16, NoteBox>,
    pub controls: Vec<Written>,
}

/// A shape on its way.
#[derive(Default)]
struct Shape<'a> {
    kind: u16,
    number: u32,
    flags: u32,
    properties: Properties<'a>,
    /// How it moves with its cells, and the cells it is over.
    anchor: Option<[u16; 9]>,
    /// Its left, top, right and bottom in the group it is in.
    child: Option<[i32; 4]>,
    /// Those of the space of its members, for a group.
    space: Option<[i32; 4]>,
    object: Option<Kind>,
    /// The part of the chart it is.
    chart: Option<&'a str>,
    words: Option<&'a Words>,
    control: Option<&'a Control>,
    /// The macro it runs, or the group it is in.
    runs: Option<&'a str>,
}

/// A box in EMU: its left, top, width and height.
type Place = [f64; 4];

fn corners(data: &[u8]) -> Option<[i32; 4]> {
    let mut r = Bytes(data);
    let mut out = [0; 4];
    for value in &mut out {
        *value = r.u32()?.cast_signed();
    }
    Some(out)
}

impl Art {
    /// Whatever its records say; what is not in the drawing they make is
    /// named.
    pub(super) fn make(&self, with: &mut Making) -> Made {
        let mut maker = Maker::new(self, with);
        let mut xml = String::new();
        let sheet = parts(&self.bytes, 0).find(|p| p.kind == 0xF002);
        let all = sheet.and_then(|p| p.parts().find(|p| p.kind == GROUP));
        // The first is the sheet's own, which the others are in.
        for part in all.into_iter().flat_map(Part::parts).skip(1) {
            maker.anchor(part, &mut xml);
        }
        for (i, (_, object)) in self.objects.iter().enumerate() {
            if !maker.found.contains(&i) {
                maker.miss(*object);
            }
        }
        let rules = sheet.and_then(|p| p.parts().find(|p| p.kind == 0xF005));
        let xml = joints(&xml, rules, &maker.numbers);
        let mut out = maker.out;
        if !xml.is_empty() {
            out.part = Some(format!("{DECLARATION}<xdr:wsDr {SPACES}>{xml}</xdr:wsDr>"));
        }
        out
    }
}

fn is_picture(shape: &Shape) -> bool {
    shape.kind == 75 || shape.object.is_some_and(|o| o.kind == 0x08)
}

/// Whether what the older properties cut off a picture, if they cut
/// anything, is what `drawn` does.
fn is_cut_the_same(shape: &Shape, drawn: &Drawn) -> bool {
    let Some(fill) = drawn.picture() else {
        return false;
    };
    let p = &shape.properties;
    let old = [0x0102, 0x0100, 0x0103, 0x0101].map(|id| p.fixed(id).unwrap_or(0.));
    let far = |(a, b): (f64, f64)| (a - b).abs() > 0.01;
    old == [0.; 4] || !old.into_iter().zip(fill.crop).any(far)
}

/// `xml` with what each connector joins in the place kept for it, as the
/// drawing's rules say: `numbers` are the shapes' in the part.
fn joints(xml: &str, rules: Option<Part>, numbers: &HashMap<u32, u32>) -> String {
    let mut ends: HashMap<u32, String> = HashMap::new();
    for rule in rules.into_iter().flat_map(Part::parts) {
        if rule.kind != 0xF012 {
            continue;
        }
        let mut r = Bytes(rule.data);
        let mut all = [0; 6];
        for value in &mut all {
            *value = r.u32().unwrap_or(0);
        }
        let [_, first, last, connector, start, end] = all;
        let mut said = String::new();
        for (name, shape, site) in [("stCxn", first, start), ("endCxn", last, end)] {
            if let Some(id) = numbers.get(&shape).filter(|_| shape != 0 && site < 1000) {
                let _ = write!(said, r#"<a:{name} id="{id}" idx="{site}"/>"#);
            }
        }
        ends.insert(connector, said);
    }
    let mut pieces = xml.split(PLACE);
    let mut out = pieces.next().unwrap_or_default().to_owned();
    while let (Some(number), Some(rest)) = (pieces.next(), pieces.next()) {
        let said = number.parse().ok().and_then(|n: u32| ends.get(&n));
        out += said.map_or("", String::as_str);
        out += rest;
    }
    out
}

/// What is about the number of a connector, in the place of what it joins
/// until all shapes have their numbers. No text of a file has it.
const PLACE: char = '\u{1}';

struct Maker<'a, 'b, 'c> {
    art: &'a Art,
    /// The objects that a shape was found for.
    found: HashSet<usize>,
    /// The numbers shapes have in the part made, and the next one free.
    ids: HashSet<u32>,
    next: u32,
    /// The number in the part of each shape read by its older properties,
    /// or by its newer form, by its number in the drawing.
    numbers: HashMap<u32, u32>,
    /// The relationship of each thing referred to, by its kind and that.
    relations: HashMap<(String, String), String>,
    /// How many relationships there are.
    links: u32,
    /// The corners of a picture that says them itself.
    corners: Option<String>,
    /// How the drawing at hand moves with its cells, and the cells it is
    /// over, with how far in each of its corners is.
    over: (u16, [(u16, f64); 4]),
    /// What a place in the group at hand is on the sheet: how much larger
    /// that is across and where it starts, and the same down. `None` when
    /// not in a group.
    within: Option<[f64; 4]>,
    out: Made,
    with: &'b mut Making<'c>,
}

impl<'a, 'b, 'c> Maker<'a, 'b, 'c> {
    fn new(art: &'a Art, with: &'b mut Making<'c>) -> Self {
        Self {
            art,
            found: HashSet::new(),
            ids: HashSet::new(),
            next: 2,
            relations: HashMap::new(),
            links: 0,
            corners: None,
            over: Default::default(),
            within: None,
            numbers: HashMap::new(),
            out: Made::default(),
            with,
        }
    }

    /// Names an object nothing is made of.
    fn miss(&mut self, object: Kind) {
        match object.kind {
            0x05 => (self.with.lost)("charts"),
            0x08 => (self.with.lost)("pictures"),
            0x07 | 0x0B..=0x14 => (self.with.lost)("form controls"),
            NOTE | Kind::NOTHING => {}
            _ => (self.with.lost)("some shapes"),
        }
    }

    fn shape(&mut self, part: Part<'a>) -> Shape<'a> {
        let mut out = Shape::default();
        for part in part.parts() {
            match part.kind {
                0xF009 => out.space = corners(part.data),
                0xF00A => {
                    out.kind = part.head >> 4;
                    let mut r = Bytes(part.data);
                    out.number = r.u32().unwrap_or(0);
                    out.flags = r.u32().unwrap_or(0);
                }
                0xF00B | 0xF121 | 0xF122 => out.properties.add(part),
                0xF00F => out.child = corners(part.data),
                0xF010 => {
                    let (pairs, _) = part.data.as_chunks::<2>();
                    let mut all = pairs.iter().map(|p| u16::from_le_bytes(*p));
                    let anchor: [u16; 9] = std::array::from_fn(|_| all.next().unwrap_or(0));
                    out.anchor = (pairs.len() >= 9).then_some(anchor);
                }
                // What says more of these two is in the records after them.
                0xF011 => {
                    let at = self.art.objects.partition_point(|(at, _)| *at < part.end());
                    if let Some((_, object)) =
                        self.art.objects.get(at).filter(|o| o.0 == part.end())
                    {
                        self.found.insert(at);
                        out.object = Some(*object);
                        out.chart = self.art.charts.get(&at).map(String::as_str);
                        out.control = self.art.controls.get(&at);
                        out.runs = self.art.macros.get(&at).map(String::as_str);
                    }
                }
                0xF00D => {
                    let at = self.art.words.partition_point(|(at, _)| *at < part.end());
                    let words = self.art.words.get(at).filter(|w| w.0 == part.end());
                    out.words = words.map(|(_, words)| words);
                }
                _ => {}
            }
        }
        out
    }

    /// An object of the sheet's own: a shape, a picture or a group.
    fn anchor(&mut self, part: Part<'a>, out: &mut String) {
        let shape = match part.kind {
            SHAPE => self.shape(part),
            GROUP => match part.parts().next() {
                Some(first) if first.kind == SHAPE => self.shape(first),
                _ => return,
            },
            _ => return,
        };
        // One that was deleted.
        if shape.flags & 8 != 0 {
            return;
        }
        let Some([moves, c1, dx1, r1, dy1, c2, dx2, r2, dy2]) = shape.anchor else {
            if let Some(object) = shape.object {
                self.miss(object);
            }
            return;
        };
        let Some(object) = shape.object else { return };
        match object.kind {
            NOTE => {
                let corners = [c1, dx1, r1, dy1, c2, dx2, r2, dy2];
                let color = shape.properties.get(0x0181);
                // The colour of tips says nothing of its own.
                let color = color.filter(|c| *c != 0x0800_0050);
                let color = color.map(|c| hex(self.color(c, [255; 3])));
                self.out.notes.insert(object.number, (corners, color));
                return;
            }
            Kind::NOTHING => return,
            _ => {}
        }
        let cells = &self.with.cells;
        // Each corner's place on the sheet, and in its cell.
        let across = |c: u16, dx: u16| {
            let (start, size) = span(&cells.lefts, c);
            let inside = (f64::from(dx.min(1024)) / 1024. * size).round();
            (start + inside, inside)
        };
        let down = |r: u16, dy: u16| {
            let (start, size) = span(&cells.tops, r);
            let inside = (f64::from(dy.min(256)) / 256. * size).round();
            (start + inside, inside)
        };
        let (left, top) = (across(c1, dx1), down(r1, dy1));
        let (right, bottom) = (across(c2, dx2), down(r2, dy2));
        let mut place = [
            left.0,
            top.0,
            (right.0 - left.0).max(0.),
            (bottom.0 - top.0).max(0.),
        ];
        // The cells are those of the box as it lies.
        if is_sideways(turn_of(&shape)) {
            place = on_its_side(place);
        }
        let mut inside = String::new();
        self.corners = None;
        self.over = (
            moves,
            [(c1, left.1), (r1, top.1), (c2, right.1), (r2, bottom.1)],
        );
        let before = self.out.controls.len();
        self.object(part, &shape, place, 0, &mut inside);
        if inside.is_empty() {
            return;
        }
        let kind = match moves & 3 {
            0 => "",
            1 | 2 => r#" editAs="oneCell""#,
            _ => r#" editAs="absolute""#,
        };
        let mut about = String::new();
        for (set, name) in [
            (object.unlocked, "fLocksWithSheet"),
            (object.unprinted, "fPrintsWithSheet"),
        ] {
            if set {
                about += &attr(name, 0);
            }
        }
        let corner = |name: &str, c: u16, r: u16, (x, y): (f64, f64)| {
            format!(
                "<xdr:{name}><xdr:col>{c}</xdr:col><xdr:colOff>{x}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{y}</xdr:rowOff></xdr:{name}>"
            )
        };
        let corners = self.corners.take().unwrap_or_else(|| {
            corner("from", c1, r1, (left.1, top.1)) + &corner("to", c2, r2, (right.1, bottom.1))
        });
        // What has a control in it is for the programs that know them so.
        let (before, after) = if self.out.controls.len() > before {
            (
                format!(
                    r#"<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice xmlns:a14="{A14}" Requires="a14">"#
                ),
                "</mc:Choice><mc:Fallback/></mc:AlternateContent>",
            )
        } else {
            Default::default()
        };
        let _ = write!(
            out,
            "{before}<xdr:twoCellAnchor{kind}>{corners}{inside}<xdr:clientData{about}/></xdr:twoCellAnchor>{after}"
        );
    }

    /// The cell a place of the group at hand is in, and how far in it is:
    /// `x` across and `y` down.
    fn cell_at(&self, x: f64, y: f64) -> [(u16, f64); 2] {
        let [wide, left, high, top] = self.within.unwrap_or([1., 0., 1., 0.]);
        let cells = &self.with.cells;
        [
            (&cells.lefts, x * wide + left),
            (&cells.tops, y * high + top),
        ]
        .map(|(starts, at)| {
            let cell = starts.partition_point(|start| start * EMU <= at).max(1) - 1;
            let cell = cell.min(starts.len().saturating_sub(2));
            let start = starts.get(cell).copied().unwrap_or(0.) * EMU;
            (cell as u16, (at - start).max(0.))
        })
    }

    /// Writes what stands for a control, and keeps the rest of it.
    fn control(&mut self, shape: &Shape, control: &Control, place: Place, out: &mut String) {
        let p = &shape.properties;
        let number = self.with.first + self.out.controls.len() as u32;
        let id = self.id(number);
        self.numbers.entry(shape.number).or_insert(id);
        let (moves, corners) = self.over;
        let corners = if self.within.is_some() {
            let [x, y, w, h] = place;
            let [a, b] = self.cell_at(x, y);
            let [c, d] = self.cell_at(x + w, y + h);
            [a, b, c, d]
        } else {
            corners
        };
        let mut look = String::new();
        let color = |id: u16, usual: u32| {
            let value = p.get(id).unwrap_or(0x0800_0000 | usual);
            let [_, _, _, flags] = value.to_le_bytes();
            let name = match value & 0xFFFF {
                _ if flags & 8 == 0 => return format!("#{}", hex(self.color(value, [255; 3]))),
                64 => "windowText".to_owned(),
                65 => "window".to_owned(),
                67 => "buttonFace".to_owned(),
                _ => format!("#{}", hex(self.color(value, [255; 3]))),
            };
            format!("{name} [{}]", value & 0xFFFF)
        };
        if !p.is(0x01BF, 4, true) {
            look += r#" filled="f""#;
        }
        look += &attr("fillcolor", color(0x0181, 65));
        if !p.is(0x01FF, 3, true) {
            look += r#" stroked="f""#;
        }
        look += &attr("strokecolor", color(0x01C0, 64));
        if let Some(width) = p.get(0x01CB).filter(|w| *w != 9525) {
            look += &attr("strokeweight", format!("{}pt", f64::from(width) / 12_700.));
        }
        let words = shape.words;
        let placed = Placed {
            control,
            number,
            name: p.text(0x0380),
            about: p.text(0x0381),
            hidden: p.is(0x03BF, 1, false),
            moves,
            corners,
            runs: shape.runs,
            words: words.map_or(0, |w| w.flags),
            text: words.map(|w| &w.rich),
            look,
            back: color(0x0183, 65),
        };
        let about = if placed.about.is_empty() {
            String::new()
        } else {
            attr("descr", &placed.about)
        };
        // The colours all of its kind have are the program's to draw.
        let is_usual = |id: u16, usual: &[u32]| {
            p.get(id)
                .is_none_or(|c| usual.iter().any(|u| c == 0x0800_0000 | *u))
        };
        let fill = if is_usual(0x0181, &[64, 65, 67]) {
            "<a:noFill/>".into()
        } else {
            self.fill(shape)
        };
        let line = if p.is(0x01FF, 3, true) && is_usual(0x01C0, &[64]) {
            r#"<a:ln w="9525"><a:miter lim="800000"/></a:ln>"#.into()
        } else {
            self.line(shape)
        };
        // Its margins go by the size of its letters, which Excel says.
        let margins = if control.is_button() {
            r#" lIns="45720" tIns="41148" rIns="45720" bIns="41148""#
        } else {
            r#" lIns="36576" tIns="36576" rIns="0" bIns="36576""#
        };
        let text = self.text(shape).replacen(
            "<a:bodyPr",
            &format!(r#"<a:bodyPr vertOverflow="clip"{margins}"#),
            1,
        );
        let _ = write!(
            out,
            r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{id}"{}{about} hidden="1"><a:extLst><a:ext uri="{COMPATIBLE}"><a14:compatExt spid="_x0000_s{number}"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr bwMode="auto"><a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}{line}</xdr:spPr>{text}</xdr:sp>"#,
            attr("name", &placed.name),
            boxed(place),
        );
        let made = placed.write(self.out.controls.len(), self.with.fonts);
        self.out.controls.push(made);
    }

    /// Writes what `part` is, whose first shape is `shape`, at `place`.
    fn object(
        &mut self,
        part: Part<'a>,
        shape: &Shape<'a>,
        place: Place,
        deep: usize,
        out: &mut String,
    ) {
        if let Some(target) = shape.chart {
            return self.chart(shape, target, place, deep, out);
        }
        if let Some(object) = shape.object {
            if let Some(control) = shape.control {
                return self.control(shape, control, place, out);
            }
            if matches!(object.kind, 0x05 | 0x07 | 0x0B..=0x14) {
                return self.miss(object);
            }
            // What shows of it is a picture.
            if object.camera {
                (self.with.lost)("the cells linked pictures show");
            } else if object.linked {
                (self.with.lost)("embedded objects");
            }
        }
        if shape.properties.is(0x07BF, 0, false) {
            (self.with.lost)("signature lines");
        }
        if part.kind != GROUP {
            if self.newer(shape, out) {
                return;
            }
            if is_picture(shape) {
                self.picture(shape, place, out);
            } else {
                self.older(shape, place, out);
            }
            return;
        }
        if deep == MOST_DEEP {
            (self.with.lost)("some shapes");
            return;
        }
        let [l, t, r, b] = shape.space.unwrap_or_default().map(f64::from);
        let outside = self.within;
        self.within = {
            let [wide, left, high, top] = outside.unwrap_or([1., 0., 1., 0.]);
            let part = |size: f64, of: f64| if of == 0. { 0. } else { size / of };
            let (x, y) = (part(place[2], r - l), part(place[3], b - t));
            Some([
                wide * x,
                wide * (place[0] - l * x) + left,
                high * y,
                high * (place[1] - t * y) + top,
            ])
        };
        let mut inside = String::new();
        for part in part.parts().skip(1) {
            let mut member = match part.kind {
                SHAPE => self.shape(part),
                GROUP => match part.parts().next() {
                    Some(first) if first.kind == SHAPE => self.shape(first),
                    _ => continue,
                },
                _ => continue,
            };
            // A group in the part runs none: its members do.
            member.runs = member.runs.or(shape.runs);
            let shape = member;
            let [l, t, r, b] = shape.child.unwrap_or_default().map(f64::from);
            let mut place = [l, t, r - l, b - t];
            if is_sideways(turn_of(&shape)) {
                place = on_its_side(place);
            }
            self.object(part, &shape, place, deep + 1, &mut inside);
        }
        self.within = outside;
        let _ = write!(
            out,
            r#"<xdr:grpSp><xdr:nvGrpSpPr>{}<xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm{}>{}<a:chOff x="{l}" y="{t}"/><a:chExt cx="{}" cy="{}"/></a:xfrm></xdr:grpSpPr>{inside}</xdr:grpSp>"#,
            self.named(shape),
            turned(shape),
            boxed(place),
            r - l,
            b - t
        );
    }

    /// Writes the frame a chart is in.
    fn chart(&mut self, shape: &Shape, target: &str, place: Place, deep: usize, out: &mut String) {
        let name = self.named(shape);
        let id = self.relation(CHART, target, false);
        // One over cells has its place in the anchor.
        let place = if deep == 0 { [0.; 4] } else { place };
        let _ = write!(
            out,
            r#"<xdr:graphicFrame{}><xdr:nvGraphicFramePr>{name}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm>{}</xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{id}"/></a:graphicData></a:graphic></xdr:graphicFrame>"#,
            attr("macro", shape.runs.unwrap_or_default()),
            boxed(place)
        );
    }

    /// What says a shape's name and its number in the part.
    fn named(&mut self, shape: &Shape) -> String {
        let id = self.id((shape.number & 0x3FF) + 1);
        self.numbers.entry(shape.number).or_insert(id);
        let mut out = format!("<xdr:cNvPr{}", attr("id", id));
        out += &attr("name", shape.properties.text(0x0380));
        let about = shape.properties.text(0x0381);
        if !about.is_empty() {
            out += &attr("descr", about);
        }
        if shape.properties.is(0x03BF, 1, false) {
            out += &attr("hidden", 1);
        }
        let link = shape.properties.data(0x0382);
        if link.is_empty() {
            return out + "/>";
        }
        let Some(link) = Address::read(&mut Bytes(link)) else {
            (self.with.lost)("some hyperlinks");
            return out + "/>";
        };
        let place = link.location.map(|place| format!("#{place}"));
        let target = link.target.unwrap_or_default();
        let outside = !target.is_empty();
        let whole = target + &place.unwrap_or_default();
        let id = self.relation(LINK, &whole, outside);
        let tip = shape.properties.text(0x038D);
        let tip = if tip.is_empty() {
            String::new()
        } else {
            attr("tooltip", tip)
        };
        let _ = write!(out, r#"><a:hlinkClick r:id="{id}"{tip}/></xdr:cNvPr>"#);
        out
    }

    /// The number `wanted`, or another that no shape has.
    fn id(&mut self, wanted: u32) -> u32 {
        let mut id = wanted.max(2);
        if self.ids.contains(&id) {
            self.next = self.next.max(1 << 16);
            id = self.next;
        }
        self.next = self.next.max(id) + 1;
        self.ids.insert(id);
        id
    }

    /// The relationship to `target`, of the kind `kind`.
    fn relation(&mut self, kind: &str, target: &str, external: bool) -> String {
        let key = (kind.to_owned(), target.to_owned());
        if let Some(id) = self.relations.get(&key) {
            return id.clone();
        }
        self.links += 1;
        let id = format!("rId{}", self.links);
        let mode = if external {
            r#" TargetMode="External""#
        } else {
            ""
        };
        let _ = write!(
            self.out.relations,
            r#"<Relationship Id="{id}" Type="{kind}"{}{mode}/>"#,
            attr("Target", target)
        );
        self.relations.insert(key, id.clone());
        id
    }

    /// The relationship to the image numbered `number`.
    fn image(&mut self, number: Option<u32>) -> Option<String> {
        let name = self.with.images.part(number.filter(|n| *n > 0)?)?;
        Some(self.relation(IMAGE, &format!("../media/{name}"), false))
    }

    /// The relationship to a tile of the pattern that the image numbered
    /// `number` has in two colours, in the colours `front` and `back`.
    fn pattern(&mut self, number: Option<u32>, colors: [[u8; 3]; 2]) -> Option<String> {
        let place = (number? as usize).checked_sub(1)?;
        let [front, back] = colors.map(hex);
        let key = ("pattern".to_owned(), format!("{place} {front} {back}"));
        if let Some(id) = self.relations.get(&key) {
            return Some(id.clone());
        }
        let images = &mut self.with.images;
        let (kind, instance, bytes) = images.places.get(place)?.clone();
        let (_, data) = image(kind, instance, &images.art[bytes], &mut images.unpacked)?;
        let name = images.add("png", tile_in(&data, colors)?);
        let id = self.relation(IMAGE, &format!("../media/{name}"), false);
        self.relations.insert(key, id.clone());
        Some(id)
    }

    // What newer versions put beside a shape.

    /// Writes the shape as a newer Excel says it is, if it says so and the
    /// older properties still say the same.
    fn newer(&mut self, shape: &Shape, out: &mut String) -> bool {
        let found = self.newer_shape(shape);
        out.push_str(found.as_deref().unwrap_or_default());
        found.is_some()
    }

    fn newer_shape(&mut self, shape: &Shape) -> Option<String> {
        let blob = shape.properties.data(0x03A9);
        if blob.is_empty() {
            return None;
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(blob)).ok()?;
        if zip.index_for_name("drs/e2oDoc.xml").is_some() {
            (self.with.lost)("SmartArt, which is a picture now,");
        }
        // Its parts have the names Excel gives them.
        let names = [
            "drs/shapexml.xml",
            "drs/connectorxml.xml",
            "drs/picturexml.xml",
        ];
        let name = names.iter().find(|n| zip.index_for_name(n).is_some())?;
        let used = &mut self.with.images.unpacked;
        let xml = unpacked(zip.by_name(name).ok()?, MOST_OF_SHAPE, used)?;
        let xml = String::from_utf8(xml).ok()?.replace(PLACE, "");
        let root = Doc::parse(&xml)?;
        let mut spaces = Vec::new();
        // Those of what is further in come later, and hold.
        let mut add = |tag: &crate::package::Tag| {
            for (name, value) in tag.attrs.iter().take(MOST_SPACES) {
                if let Some(prefix) = name.strip_prefix("xmlns:")
                    && !matches!(prefix, "xdr" | "a" | "r")
                {
                    spaces.retain(|(known, _): &(String, String)| known != name);
                    spaces.push((name.clone(), value.clone()));
                }
            }
        };
        add(&root.root);
        let mut element = root.children.into_iter().next()?;
        let mut corners = None;
        if element.name == "xdr:twoCellAnchor" {
            let anchor = Doc::parse(&element.xml)?;
            add(&anchor.root);
            if is_picture(shape) {
                let place = unpacked(zip.by_name("drs/downrev.xml").ok()?, MOST_OF_SHAPE, used)?;
                if !self.is_still_at(shape, &String::from_utf8(place).ok()?) {
                    return None;
                }
                let of = |name: &str| anchor.children.iter().find(|c| c.name == name);
                corners = Some(format!("{}{}", of("xdr:from")?.xml, of("xdr:to")?.xml));
            }
            let is_shape = |c: &Child| matches!(local(&c.name), "sp" | "cxnSp" | "pic");
            element = anchor.children.into_iter().find(is_shape)?;
        }
        let known = match &*element.name {
            "xdr:sp" | "xdr:cxnSp" => !is_picture(shape),
            "xdr:pic" => is_picture(shape),
            _ => false,
        };
        if !known {
            return None;
        }
        let mut xml = element.xml;
        // What it refers to is in the package with it.
        let related = name.replace("drs/", "drs/_rels/") + ".rels";
        if zip.index_for_name(&related).is_some() {
            let used = &mut self.with.images.unpacked;
            let list = unpacked(zip.by_name(&related).ok()?, MOST_OF_SHAPE, used)?;
            let mut names = HashMap::new();
            for relation in crate::package::children(&String::from_utf8(list).ok()?) {
                let (tag, _) = split_element(&relation.xml)?;
                let (id, target) = (tag.get("Id")?, tag.get("Target")?);
                let kind = tag.get("Type")?;
                let outside = tag.get("TargetMode").as_deref() == Some("External");
                let new = if kind.ends_with("/hyperlink") {
                    self.relation(LINK, &target, outside)
                } else if outside {
                    // Another file, which is named and not read.
                    self.relation(IMAGE, &target, true)
                } else {
                    let extension = target.rsplit_once('.')?.1.to_ascii_lowercase();
                    let known = [
                        "png", "jpeg", "jpg", "gif", "bmp", "tiff", "tif", "emf", "wmf", "svg",
                        "wdp",
                    ];
                    let extension = known.iter().find(|k| **k == extension)?;
                    let part = match target.strip_prefix('/') {
                        Some(whole) => whole.to_owned(),
                        None => within("drs", &target),
                    };
                    let used = &mut self.with.images.unpacked;
                    let data = unpacked(zip.by_name(&part).ok()?, MOST_UNPACKED, used)?;
                    let name = self.with.images.add(extension, data);
                    // The image a picture's effects were made from.
                    let kind = if kind.ends_with("/hdphoto") {
                        HD_PHOTO
                    } else {
                        IMAGE
                    };
                    self.relation(kind, &format!("../media/{name}"), false)
                };
                names.insert(id, new);
            }
            xml = renamed(&xml, &names);
        }
        let anchor = format!("<xdr:a {SPACES}>{xml}</xdr:a>");
        // What a picture shows does not matter here, only that it is there.
        let shown = is_picture(shape).then(|| {
            Arc::new(Picture {
                format: PictureFormat::Png,
                bytes: Vec::new().into(),
            })
        });
        let mut any = |_: &str| shown.clone();
        let drawn = shapes::read(&anchor, &mut any)?;
        let same = if is_picture(shape) {
            is_cut_the_same(shape, &drawn)
        } else {
            self.says_the_same(shape, &drawn)
        };
        if !same {
            return None;
        }
        // Its number, and the names of what it uses, are this part's.
        let start = xml.find("<xdr:cNvPr ")?;
        let end = start + xml[start..].find('>')?;
        let (tag, _) = split_element(&format!("{}/>", xml[start..end].trim_end_matches('/')))?;
        let wanted = tag.get("id")?.parse().ok()?;
        let id = self.id(wanted);
        self.numbers.entry(shape.number).or_insert(id);
        if id != wanted {
            let of = format!(r#" id="{wanted}""#);
            let new = xml[start..end].replacen(&of, &format!(r#" id="{id}""#), 1);
            xml.replace_range(start..end, &new);
        }
        // The macro it runs is a name of this workbook, which only the
        // older record gives as one.
        let open = xml.find('>')? + 1;
        let alone = format!("{}/>", xml[..open].trim_end_matches(['/', '>']));
        let (mut tag, _) = split_element(&alone)?;
        if tag.get("macro").unwrap_or_default() != shape.runs.unwrap_or_default() {
            tag.set(
                "macro",
                crate::package::escape(&said(shape.runs.unwrap_or_default())),
            );
            let whole = tag.to_xml(" ");
            let end = whole.find('>')? + 1;
            xml.replace_range(..open, &whole[..end]);
        }
        let head = element.name.len() + 1;
        let spaces: String = spaces
            .iter()
            .filter(|(name, _)| !xml[..xml.find('>').unwrap_or(0)].contains(&format!("{name}=")))
            .map(|(name, value)| format!(r#" {name}="{value}""#))
            .collect();
        xml.insert_str(head, &spaces);
        self.corners = corners;
        Some(xml)
    }

    /// Whether a picture is over the cells it was over when `place`, which
    /// is kept beside it, was written. Excel makes another image of one with
    /// effects for older programs, larger or turned, so that nothing else
    /// of the two is the same.
    fn is_still_at(&self, shape: &Shape, place: &str) -> bool {
        let Some([_, c1, dx1, r1, dy1, c2, dx2, r2, dy2]) = shape.anchor else {
            return false;
        };
        let cells = &self.with.cells;
        let is_at = |name: &str, c: u16, dx: u16, r: u16, dy: u16| {
            let at = place.find(&format!("<a:{name} "))?;
            let end = at + place[at..].find('>')?;
            let tag = format!("{}/>", place[at..end].trim_end_matches('/'));
            let (tag, _) = split_element(&tag)?;
            let of = |name: &str| tag.get(name)?.parse::<f64>().ok();
            // The cells had other sizes on the screen of who saved it, so
            // that only about the same part of a cell is asked for.
            let near = |start: f64, size: f64, part: f64, line: &str, off: &str, lines: &[f64]| {
                let line = of(line)?.clamp(0., 65_535.) as u16;
                let said = span(lines, line).0 + of(off)?;
                Some((start + size * part - said).abs() < 2. * EMU + size / 10.)
            };
            let (left, width) = span(&cells.lefts, c);
            let (top, height) = span(&cells.tops, r);
            let across = f64::from(dx.min(1024)) / 1024.;
            let down = f64::from(dy.min(256)) / 256.;
            Some(
                near(left, width, across, "col", "colOffset", &cells.lefts)?
                    && near(top, height, down, "row", "rowOffset", &cells.tops)?,
            )
        };
        is_at("from", c1, dx1, r1, dy1) == Some(true) && is_at("to", c2, dx2, r2, dy2) == Some(true)
    }

    /// Whether the older properties say what `drawn` is: a program that
    /// knows only those may have changed them.
    fn says_the_same(&self, shape: &Shape, drawn: &Drawn) -> bool {
        let Some(newer) = drawn.shape() else {
            return false;
        };
        let p = &shape.properties;
        let turn = (turn_of(shape) - drawn.place.turn).rem_euclid(360.);
        if turn.min(360. - turn) > 1.
            || (shape.flags & 0x40 != 0) != drawn.place.flip_h
            || (shape.flags & 0x80 != 0) != drawn.place.flip_v
        {
            return false;
        }
        if let Geometry::Preset { name, .. } = &newer.geometry
            && let Some(old) = shape_kinds::name(shape.kind)
            && shape_kinds::number(name).is_some()
            && old != name
        {
            return false;
        }
        let alike = |color: u32, other: Rgba| {
            let [_, r, g, b] = other.rgb.to_be_bytes();
            let far = |(a, b): (u8, u8)| a.abs_diff(b) > 12;
            !self
                .color(color, [0; 3])
                .into_iter()
                .zip([r, g, b])
                .any(far)
        };
        if p.is(0x01BF, 4, true) {
            if matches!(newer.fill, Some(Fill::None)) {
                return false;
            }
            let color = match (&newer.fill, &newer.style) {
                (Some(Fill::Solid(color)), _) => Some(color),
                (None, Some(style)) if (1..1000).contains(&style.fill.0) => Some(&style.fill.1),
                _ => None,
            };
            if p.get(0x0180).unwrap_or(0) == 0
                && let (Some(old), Some(color)) = (p.get(0x0181), color)
                && !alike(old, color.resolve(self.with.theme, Rgba::BLACK))
            {
                return false;
            }
        } else if matches!(newer.fill, Some(Fill::Solid(_) | Fill::Gradient(_))) {
            return false;
        }
        if p.is(0x01FF, 3, true) {
            if matches!(newer.line.fill, Some(Fill::None)) {
                return false;
            }
            let color = match (&newer.line.fill, &newer.style) {
                (Some(Fill::Solid(color)), _) => Some(color),
                (None, Some(style)) if style.line.0 > 0 => Some(&style.line.1),
                _ => None,
            };
            if let (Some(old), Some(color)) = (p.get(0x01C0), color)
                && !alike(old, color.resolve(self.with.theme, Rgba::BLACK))
            {
                return false;
            }
            if let (Some(old), Some(width)) = (p.get(0x01CB), newer.line.width)
                && (f64::from(old) - width).abs() > 1000.
            {
                return false;
            }
        } else if matches!(newer.line.fill, Some(Fill::Solid(_))) {
            return false;
        }
        let said = newer.text.as_ref().map(|t| t.plain()).unwrap_or_default();
        match shape.words {
            _ if newer.link.is_some() => true,
            Some(words) => one_line(&words.rich.text) == one_line(&said),
            // Its text may be in no record when it has none.
            None => one_line(&said).is_empty() || shape.properties.get(0x0080).is_none(),
        }
    }

    // What the older properties say.

    /// A colour of a property; `own` for one that says it is the shape's.
    fn color(&self, value: u32, own: [u8; 3]) -> [u8; 3] {
        let [r, g, b, flags] = value.to_le_bytes();
        if flags & 0x08 != 0 {
            return match value & 0xFFFF {
                // Black, white, red, green, blue, yellow and so on.
                n @ 0..=7 => {
                    const FIRST: [u32; 8] = [
                        0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF,
                        0x00FFFF,
                    ];
                    let [_, r, g, b] = FIRST[n as usize].to_be_bytes();
                    [r, g, b]
                }
                n @ 8..=63 => {
                    let place = n as usize - 8;
                    self.with.palette.get(place).copied().unwrap_or([0; 3])
                }
                65 => [255; 3],
                67 => [240; 3],
                80 => [255, 255, 225],
                _ => [0; 3],
            };
        }
        if flags & 0x10 != 0 {
            // One of Windows's, or one of the shape's own made darker or
            // lighter.
            let from = match r {
                5 => [255; 3],
                15 => [240; 3],
                16 => [160; 3],
                0xF0..=0xF7 => own,
                _ => [0; 3],
            };
            let share = f64::from(b) / 255.;
            let part = |c: u8| match g & 0x0F {
                1 => (f64::from(c) * share).round() as u8,
                2 => 255 - (f64::from(255 - c) * share).round() as u8,
                _ => c,
            };
            return from.map(part);
        }
        [r, g, b]
    }

    /// A colour as an element, with how opaque it is.
    fn painted(&self, value: u32, own: [u8; 3], opaque: Option<f64>) -> String {
        let color = hex(self.color(value, own));
        match opaque.filter(|o| *o < 1.) {
            Some(opaque) => format!(
                r#"<a:srgbClr val="{color}"><a:alpha val="{}"/></a:srgbClr>"#,
                share(opaque)
            ),
            None => format!(r#"<a:srgbClr val="{color}"/>"#),
        }
    }

    fn fill(&mut self, shape: &Shape) -> String {
        let p = &shape.properties;
        // A picture and a line have none unless they say so.
        if !p.is(0x01BF, 4, !matches!(shape.kind, 20 | 32..=40 | 75)) {
            return "<a:noFill/>".into();
        }
        const FRONT: u32 = 0x0800_0041;
        let front = p.get(0x0181).unwrap_or(FRONT);
        let own = self.color(front, [255; 3]);
        let back = p.get(0x0183).unwrap_or(FRONT);
        let opaque = [p.fixed(0x0182), p.fixed(0x0184)];
        let solid = |maker: &Self| {
            let color = maker.painted(front, own, opaque[0]);
            format!("<a:solidFill>{color}</a:solidFill>")
        };
        match p.get(0x0180).unwrap_or(0) {
            1 => {
                let colors = [front, back].map(|c| self.color(c, own));
                let Some(id) = self.pattern(p.get(0x0186), colors) else {
                    (self.with.lost)("some patterns shapes are filled with");
                    return solid(self);
                };
                format!(
                    r#"<a:blipFill dpi="0" rotWithShape="0"><a:blip r:embed="{id}"/><a:srcRect/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill>"#
                )
            }
            kind @ (2 | 3) => {
                let Some(id) = self.image(p.get(0x0186)) else {
                    (self.with.lost)("some pictures shapes are filled with");
                    return solid(self);
                };
                let lay = if kind == 2 {
                    r#"<a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/>"#
                } else {
                    "<a:stretch><a:fillRect/></a:stretch>"
                };
                format!(
                    r#"<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="{id}">{}</a:blip><a:srcRect/>{lay}</a:blipFill>"#,
                    alpha_of(opaque[0])
                )
            }
            kind @ 4..=8 => {
                let mut stops: Vec<(f64, String)> = p
                    .array(0x0197, 2)
                    .iter()
                    .take(100)
                    .map(|stop| {
                        let color = self.painted(stop[0] as u32, own, None);
                        ((stop[1] as f64 / 65_536.).clamp(0., 1.), color)
                    })
                    .collect();
                if stops.len() < 2 {
                    stops = vec![
                        (0., self.painted(front, own, opaque[0])),
                        (1., self.painted(back, own, opaque[1])),
                    ];
                }
                // The first colour is that of the middle, or of the end
                // the percent say: a full one has it at the start.
                let focus = f64::from(p.signed(0x018C).unwrap_or(0)).clamp(-100., 100.) / 100.;
                let path = matches!(kind, 5 | 6);
                let list: String = along(stops, focus)
                    .iter()
                    .map(|(at, color)| format!(r#"<a:gs pos="{}">{color}</a:gs>"#, share(*at)))
                    .collect();
                let way = if path {
                    let side = |id: u16| p.fixed(id).unwrap_or(0.).clamp(0., 1.);
                    format!(
                        r#"<a:path path="{}"><a:fillToRect l="{}" t="{}" r="{}" b="{}"/></a:path>"#,
                        if kind == 5 { "rect" } else { "shape" },
                        share(side(0x018D)),
                        share(side(0x018E)),
                        share(1. - side(0x018F)),
                        share(1. - side(0x0190))
                    )
                } else {
                    let angle = p.fixed(0x018B).unwrap_or(0.);
                    let angle = (90. - angle).rem_euclid(360.) * 60_000.;
                    format!(r#"<a:lin ang="{}" scaled="1"/>"#, angle.round())
                };
                format!(
                    r#"<a:gradFill rotWithShape="1"><a:gsLst>{list}</a:gsLst>{way}</a:gradFill>"#
                )
            }
            9 => "<a:noFill/>".into(),
            _ => solid(self),
        }
    }

    fn line(&mut self, shape: &Shape) -> String {
        let p = &shape.properties;
        if !p.is(0x01FF, 3, shape.kind != 75) {
            return "<a:ln><a:noFill/></a:ln>".into();
        }
        let width = p.get(0x01CB).unwrap_or(9525).min(20_116_800);
        let word = |id: u16, words: &[&'static str], usual: usize| {
            let place = p.get(id).map_or(usual, |v| v as usize);
            words.get(place).or(words.get(usual)).copied().unwrap_or("")
        };
        let mut out = format!(
            r#"<a:ln w="{width}" cap="{}" cmpd="{}">"#,
            word(0x01D7, &["rnd", "sq", "flat"], 2),
            word(0x01CD, &["sng", "dbl", "thickThin", "thinThick", "tri"], 0)
        );
        let fill = self.color(p.get(0x0181).unwrap_or(0x0800_0041), [255; 3]);
        let color = p.get(0x01C0).unwrap_or(0x0800_0040);
        let _ = write!(
            out,
            "<a:solidFill>{}</a:solidFill>",
            self.painted(color, fill, p.fixed(0x01C1))
        );
        const DASHES: [&str; 11] = [
            "solid",
            "sysDash",
            "sysDot",
            "sysDashDot",
            "sysDashDotDot",
            "dot",
            "dash",
            "lgDash",
            "dashDot",
            "lgDashDot",
            "lgDashDotDot",
        ];
        let _ = write!(out, r#"<a:prstDash val="{}"/>"#, word(0x01CE, &DASHES, 0));
        out += match word(0x01D6, &["bevel", "miter", "round"], 2) {
            "bevel" => "<a:bevel/>",
            "miter" => r#"<a:miter lim="800000"/>"#,
            _ => "<a:round/>",
        };
        const HEADS: [&str; 6] = ["none", "triangle", "stealth", "diamond", "oval", "arrow"];
        const SIZES: [&str; 3] = ["sm", "med", "lg"];
        for (name, kind, wide, long) in [
            ("headEnd", 0x01D0, 0x01D2, 0x01D3),
            ("tailEnd", 0x01D1, 0x01D4, 0x01D5),
        ] {
            let kind = word(kind, &HEADS, 0);
            if kind != "none" {
                let _ = write!(
                    out,
                    r#"<a:{name} type="{kind}" w="{}" len="{}"/>"#,
                    word(wide, &SIZES, 1),
                    word(long, &SIZES, 1)
                );
            }
        }
        out + "</a:ln>"
    }

    fn shadow(&self, shape: &Shape) -> String {
        let p = &shape.properties;
        if !p.is(0x023F, 1, false) {
            return String::new();
        }
        let (x, y) = (
            f64::from(p.signed(0x0205).unwrap_or(25_400)),
            f64::from(p.signed(0x0206).unwrap_or(25_400)),
        );
        let fill = self.color(p.get(0x0181).unwrap_or(0x0800_0041), [255; 3]);
        let color = p.get(0x0201).unwrap_or(0x0080_8080);
        format!(
            r#"<a:effectLst><a:outerShdw blurRad="{}" dist="{}" dir="{}" algn="ctr" rotWithShape="0">{}</a:outerShdw></a:effectLst>"#,
            p.get(0x021C).unwrap_or(0).min(27_273_042),
            x.hypot(y).round(),
            (y.atan2(x).to_degrees().rem_euclid(360.) * 60_000.).round(),
            self.painted(color, fill, p.fixed(0x0204))
        )
    }

    fn picture(&mut self, shape: &Shape, place: Place, out: &mut String) {
        let p = &shape.properties;
        let Some(id) = self.image(p.get(0x0104)) else {
            (self.with.lost)("some pictures");
            return;
        };
        // Of a file, or of an address.
        if p.get(0x0106).is_some_and(|flags| flags & 3 != 0) {
            (self.with.lost)("the files that pictures are linked to");
        }
        let mut changes = String::new();
        if let Some(from) = p.get(0x0107).filter(|c| *c != u32::MAX) {
            let color = hex(self.color(from, [255; 3]));
            let _ = write!(
                changes,
                r#"<a:clrChange><a:clrFrom><a:srgbClr val="{color}"/></a:clrFrom><a:clrTo><a:srgbClr val="{color}"><a:alpha val="0"/></a:srgbClr></a:clrTo></a:clrChange>"#
            );
        }
        if p.is(0x013F, 2, false) {
            changes += "<a:grayscl/>";
        }
        if p.is(0x013F, 1, false) {
            changes += r#"<a:biLevel thresh="50000"/>"#;
        }
        let contrast = match p.fixed(0x0108).unwrap_or(1.) {
            c if c <= 1. => c.max(0.) - 1.,
            c => 1. - 1. / c,
        };
        let bright = p.signed(0x0109).unwrap_or(0).clamp(-32_768, 32_768);
        let bright = f64::from(bright) / 32_768.;
        if contrast != 0. || bright != 0. {
            let _ = write!(
                changes,
                r#"<a:lum bright="{}" contrast="{}"/>"#,
                share(whole(bright)),
                share(whole(contrast))
            );
        }
        let mut crop = String::new();
        for (side, id) in [("l", 0x0102), ("t", 0x0100), ("r", 0x0103), ("b", 0x0101)] {
            if let Some(part) = p.fixed(id).filter(|part| *part != 0.) {
                crop += &attr(side, share(part));
            }
        }
        let form = shape_kinds::name(shape.kind)
            .filter(|_| shape.kind != 75)
            .unwrap_or("rect");
        let name = self.named(shape);
        let (fill, line) = (self.fill(shape), self.line(shape));
        let _ = write!(
            out,
            r#"<xdr:pic{}><xdr:nvPicPr>{name}<xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="{id}">{changes}</a:blip><a:srcRect{crop}/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm{}>{}</a:xfrm><a:prstGeom prst="{form}"><a:avLst/></a:prstGeom>{fill}{line}{}</xdr:spPr></xdr:pic>"#,
            shape
                .runs
                .map_or_else(String::new, |name| attr("macro", name)),
            turned(shape),
            boxed(place),
            self.shadow(shape)
        );
    }

    /// Writes a shape as the older properties say it is.
    fn older(&mut self, shape: &Shape, place: Place, out: &mut String) {
        let p = &shape.properties;
        let connects = shape.flags & 0x100 != 0 && matches!(shape.kind, 20 | 32..=40);
        let words = p.text(0x00C0);
        // Words as a picture of themselves, and what is not a shape at all.
        let art = !words.is_empty() && (24..=31).contains(&shape.kind)
            || (136..=175).contains(&shape.kind);
        if art {
            (self.with.lost)("the form of WordArt");
        }
        let form = self.form(shape, place);
        let name = self.named(shape);
        let (fill, line) = if art {
            ("<a:noFill/>".into(), "<a:ln><a:noFill/></a:ln>".into())
        } else {
            (self.fill(shape), self.line(shape))
        };
        let look = format!(
            "<xdr:spPr><a:xfrm{}>{}</a:xfrm>{form}{fill}{line}{}</xdr:spPr>",
            turned(shape),
            boxed(place),
            self.shadow(shape)
        );
        if connects {
            let _ = write!(
                out,
                r#"<xdr:cxnSp{}><xdr:nvCxnSpPr>{name}<xdr:cNvCxnSpPr>{PLACE}{}{PLACE}</xdr:cNvCxnSpPr></xdr:nvCxnSpPr>{look}</xdr:cxnSp>"#,
                attr("macro", shape.runs.unwrap_or_default()),
                shape.number
            );
            return;
        }
        let text = if art {
            let size = p.fixed(0x00C3).unwrap_or(36.).clamp(1., 4000.);
            let paint = self.fill(shape);
            let line = |line: &str| {
                format!(
                    r#"<a:p><a:pPr algn="ctr"/><a:r><a:rPr sz="{}">{paint}</a:rPr><a:t>{}</a:t></a:r></a:p>"#,
                    (size * 100.).round(),
                    plain(line)
                )
            };
            let lines: String = lines_of(&words).map(line).collect();
            format!(
                r#"<xdr:txBody><a:bodyPr wrap="none" anchor="ctr"/><a:lstStyle/>{lines}</xdr:txBody>"#
            )
        } else {
            self.text(shape)
        };
        let link = shape.words.and_then(|w| w.link.as_deref());
        let boxes = if shape.kind == 202 {
            r#" txBox="1""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<xdr:sp{}{}><xdr:nvSpPr>{name}<xdr:cNvSpPr{boxes}/></xdr:nvSpPr>{look}{text}</xdr:sp>"#,
            attr("macro", shape.runs.unwrap_or_default()),
            attr("textlink", link.unwrap_or_default())
        );
    }

    /// The outline of a shape.
    fn form(&mut self, shape: &Shape, place: Place) -> String {
        let p = &shape.properties;
        if let Some(path) = drawn_path(p) {
            return path;
        }
        let Some(name) = shape_kinds::name(shape.kind) else {
            if shape.kind != 0 || !p.data(0x0145).is_empty() {
                (self.with.lost)("the form of some shapes");
            }
            return r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#.into();
        };
        let given: Vec<Option<i32>> = (0..8).map(|n| p.signed(0x0147 + n)).collect();
        let mut list = String::new();
        if given.iter().any(Option::is_some) {
            match shape_kinds::adjusts(name, &given, place[2], place[3]) {
                Some(values) => {
                    for (name, value) in values {
                        let _ = write!(
                            list,
                            r#"<a:gd name="{name}" fmla="val {}"/>"#,
                            value.round()
                        );
                    }
                }
                None => (self.with.lost)("the form of some shapes"),
            }
        }
        format!(r#"<a:prstGeom prst="{name}"><a:avLst>{list}</a:avLst></a:prstGeom>"#)
    }

    fn text(&self, shape: &Shape) -> String {
        let Some(words) = shape.words else {
            return String::new();
        };
        let p = &shape.properties;
        let mut body = String::from("<a:bodyPr");
        body += match words.turned {
            1 => r#" vert="wordArtVert""#,
            2 => r#" vert="vert270""#,
            3 => r#" vert="vert""#,
            _ => "",
        };
        if p.get(0x0085) == Some(2) {
            body += r#" wrap="none""#;
        }
        // Margins the program chooses are the usual ones.
        if !p.is(0x00BF, 3, false) {
            for (name, id, usual) in [
                ("lIns", 0x0081, 91_440),
                ("tIns", 0x0082, 45_720),
                ("rIns", 0x0083, 91_440),
                ("bIns", 0x0084, 45_720),
            ] {
                if let Some(inset) = p.signed(id).filter(|i| *i != usual) {
                    body += &attr(name, inset);
                }
            }
        }
        body += match words.flags >> 4 & 7 {
            2 => r#" anchor="ctr""#,
            3 => r#" anchor="b""#,
            4 => r#" anchor="just""#,
            _ => r#" anchor="t""#,
        };
        body += if p.is(0x00BF, 1, false) {
            "><a:spAutoFit/></a:bodyPr>"
        } else {
            "/>"
        };
        let align = match words.flags >> 1 & 7 {
            2 => "ctr",
            3 => "r",
            4 => "just",
            7 => "dist",
            _ => "l",
        };
        // The text in pieces of one font, and those in lines.
        let units: Vec<u16> = words.rich.text.encode_utf16().collect();
        let mut pieces = Vec::new();
        let runs = &words.rich.runs;
        let first = runs.first().map_or(units.len(), |r| r.0);
        let starts = [(0, Some(0))].into_iter().filter(|_| first > 0);
        let mut starts: Vec<(usize, Option<usize>)> = starts.chain(runs.iter().copied()).collect();
        starts.push((units.len(), None));
        let mut done = 0;
        for pair in starts.windows(2) {
            let (start, end) = (pair[0].0.max(done), pair[1].0.min(units.len()));
            if start < end {
                done = end;
                let text = String::from_utf16_lossy(&units[start..end]);
                pieces.push((text, pair[0].1));
            }
        }
        let head = format!(r#"<a:p><a:pPr algn="{align}"/>"#);
        let mut out = format!("<xdr:txBody>{body}<a:lstStyle/>{head}");
        for (text, font) in &pieces {
            let look = font.and_then(|f| self.with.fonts.get(f));
            let look = look.map(|f| self.face(f)).unwrap_or_default();
            for (i, line) in lines_of(&text.replace("\r\n", "\n")).enumerate() {
                if i > 0 {
                    let _ = write!(out, "</a:p>{head}");
                }
                if !line.is_empty() {
                    let _ = write!(out, "<a:r>{look}<a:t>{}</a:t></a:r>", plain(line));
                }
            }
        }
        out + "</a:p></xdr:txBody>"
    }

    /// A font as text in shapes has it.
    fn face(&self, font: &Font) -> String {
        let mut out = format!(
            r#"<a:rPr lang="en-US" sz="{}""#,
            (u32::from(font.size) * 5).clamp(100, 400_000)
        );
        for (set, attribute) in [
            (font.bold, r#" b="1""#),
            (font.italic, r#" i="1""#),
            (font.strike, r#" strike="sngStrike""#),
        ] {
            if set {
                out += attribute;
            }
        }
        out += match font.underline {
            0 => "",
            2 | 34 => r#" u="dbl""#,
            _ => r#" u="sng""#,
        };
        out += match font.vertical {
            1 => r#" baseline="30000""#,
            2 => r#" baseline="-25000""#,
            _ => "",
        };
        out.push('>');
        let color = match font.color {
            Color::Rgb(rgb) => Some(rgb),
            Color::Indexed(n) => Some(self.color(0x0800_0000 | n & 0xFFFF, [0; 3])),
            Color::Theme(..) | Color::Auto | Color::None => None,
        };
        if let Color::Theme(place, tint) = font.color
            && let Some(name) = THEME.get(place as usize)
        {
            let change = if tint < 0. {
                format!(r#"<a:lumMod val="{}"/>"#, share(1. + tint))
            } else if tint > 0. {
                format!(
                    r#"<a:lumMod val="{}"/><a:lumOff val="{}"/>"#,
                    share(1. - tint),
                    share(tint)
                )
            } else {
                String::new()
            };
            let _ = write!(
                out,
                r#"<a:solidFill><a:schemeClr val="{name}">{change}</a:schemeClr></a:solidFill>"#
            );
        } else {
            let _ = write!(
                out,
                r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
                hex(color.unwrap_or([0; 3]))
            );
        }
        match font.scheme {
            1 => out += r#"<a:latin typeface="+mj-lt"/>"#,
            2 => out += r#"<a:latin typeface="+mn-lt"/>"#,
            _ if font.name.len() <= 255 && !font.name.is_empty() => {
                let _ = write!(out, "<a:latin{}/>", attr("typeface", &font.name));
            }
            _ => {}
        }
        out + "</a:rPr>"
    }
}

/// `xml` with other names for its relationships: all at once, as one's new
/// name may be another's old one.
fn renamed(xml: &str, names: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(at) = rest.find(" r:") {
        let (before, tail) = rest.split_at(at);
        out += before;
        let value = tail.split_once("=\"").and_then(|(name, value)| {
            let is_name = name[3..].bytes().all(|b| b.is_ascii_alphanumeric());
            let end = value.find('"').filter(|_| is_name)?;
            Some((name, &value[..end], &value[end..]))
        });
        let Some((name, value, after)) = value else {
            out += " r:";
            rest = &tail[3..];
            continue;
        };
        out += name;
        out += "=\"";
        out += names.get(value).map_or(value, String::as_str);
        rest = after;
    }
    out + rest
}

/// The drawing of a sheet that is a chart alone.
pub(super) fn of_chart_sheet() -> String {
    format!(
        r#"{DECLARATION}<xdr:wsDr {SPACES}><xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="9296400" cy="6069600"/><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></xdr:cNvGraphicFramePr></xdr:nvGraphicFramePr><xdr:xfrm>{}</xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"#,
        boxed([0.; 4])
    )
}

/// The properties a chart has for the inside of a box.
fn filled(gel: &[u8]) -> Properties<'_> {
    let mut out = Properties::default();
    for part in parts(gel, 0) {
        if matches!(part.kind, 0xF00B | 0xF122) {
            out.add(part);
        }
    }
    out
}

/// What kind of inside a chart's box has, by its numbered properties: 0 for
/// one colour, 1 to 3 for a pattern or a picture, and more for a gradient.
pub(super) fn fill_kind(gel: &[u8]) -> u32 {
    filled(gel).get(0x0180).unwrap_or(0)
}

/// The gradient a chart's box has.
pub(super) fn gradient(gel: &[u8], with: &mut Making) -> String {
    let art = Art::default();
    let mut maker = Maker::new(&art, with);
    maker.fill(&Shape {
        properties: filled(gel),
        ..Shape::default()
    })
}

/// The names of the theme's colours, by the numbers fonts have for them.
const THEME: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// Text without what XML has no place for.
pub(super) fn plain(text: &str) -> String {
    crate::package::escape(&said(text))
}

/// `text` without the characters no XML can have.
pub(super) fn said(text: &str) -> String {
    text.chars()
        .filter(|c| (*c >= ' ' || *c == '\t') && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .collect()
}

pub(super) fn lines_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{b}'])
}

/// The letters of a text alone, to tell whether two are one.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("{r:02X}{g:02X}{b:02X}")
}

/// The tenth of a percent that `part`, which the file has in parts of
/// 65,536, was before it was rounded to one.
fn whole(part: f64) -> f64 {
    let near = (part * 1000.).round() / 1000.;
    if (near - part).abs() < 4. / 65_536. {
        near
    } else {
        part
    }
}

/// A share as drawings write it, in thousandths of a percent.
fn share(value: f64) -> i64 {
    (value * 100_000.).round() as i64
}

fn alpha_of(opaque: Option<f64>) -> String {
    let opaque = opaque.filter(|o| *o < 1.);
    opaque.map_or_else(String::new, |o| {
        format!(r#"<a:alphaModFix amt="{}"/>"#, share(whole(o.max(0.))))
    })
}

/// `part` as said from the folder `folder`.
fn within(folder: &str, part: &str) -> String {
    let mut path = vec![folder];
    for step in part.split('/') {
        match step {
            ".." => drop(path.pop()),
            "." => {}
            step => path.push(step),
        }
    }
    path.join("/")
}

fn backwards(stops: Vec<(f64, String)>) -> Vec<(f64, String)> {
    let turned = stops.into_iter().rev();
    turned.map(|(at, color)| (1. - at, color)).collect()
}

/// The colours of a gradient from its start to its end, `focus` saying
/// where the last of them is: at the start for none, at the end for one,
/// and between them the colours go there and back.
fn along(stops: Vec<(f64, String)>, focus: f64) -> Vec<(f64, String)> {
    if focus == 0. {
        return backwards(stops);
    }
    if focus.abs() >= 1. {
        return if focus > 0. { stops } else { backwards(stops) };
    }
    // Less than none has the first colour in the middle.
    let (stops, middle) = if focus > 0. {
        (stops, focus)
    } else {
        (backwards(stops), 1. + focus)
    };
    let there = stops.iter().map(|(at, c)| (at * middle, c.clone()));
    let back = stops.iter().rev().skip(1);
    let back = back.map(|(at, c)| (1. - at * (1. - middle), c.clone()));
    there.chain(back).collect()
}

fn is_sideways(turn: f64) -> bool {
    (45. ..135.).contains(&turn.rem_euclid(180.))
}

/// A box turned a quarter about its middle.
fn on_its_side([x, y, w, h]: Place) -> Place {
    [x + (w - h) / 2., y + (h - w) / 2., h, w]
}

fn boxed([x, y, w, h]: Place) -> String {
    format!(
        r#"<a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/>"#,
        x.round(),
        y.round(),
        w.max(0.).round(),
        h.max(0.).round()
    )
}

/// How far a shape is turned after it is flipped, in degrees. The older
/// property is how far it is before, which a single flip turns about.
fn turn_of(shape: &Shape) -> f64 {
    let turn = shape.properties.fixed(0x0004).unwrap_or(0.);
    let mirrored = (shape.flags & 0x40 != 0) != (shape.flags & 0x80 != 0);
    if mirrored { -turn } else { turn }.rem_euclid(360.)
}

/// How a shape is turned and flipped.
fn turned(shape: &Shape) -> String {
    let turn = turn_of(shape);
    let mut out = String::new();
    if turn != 0. {
        out += &attr("rot", (turn * 60_000.).round());
    }
    for (bit, name) in [(0x40, "flipH"), (0x80, "flipV")] {
        if shape.flags & bit != 0 {
            out += &attr(name, 1);
        }
    }
    out
}

/// The path of a shape drawn by hand, or `None` for one that has none or
/// one with what only the older formulas say.
fn drawn_path(p: &Properties) -> Option<String> {
    let points = p.array(0x0145, 2);
    if points.len() < 2 {
        return None;
    }
    let side = |id: u16, usual: i32| i64::from(p.signed(id).unwrap_or(usual));
    let (l, t) = (side(0x0140, 0), side(0x0141, 0));
    let (w, h) = (side(0x0142, 21_600) - l, side(0x0143, 21_600) - t);
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut points = points.iter().map(|point| {
        // Numbers that are the places of formulas are none here.
        let known = |n: i64| (-0x7FFF_0000..0x7FFF_0000).contains(&n).then_some(n);
        let (x, y) = (known(point[0])? - l, known(point[1])? - t);
        Some(format!(r#"<a:pt x="{x}" y="{y}"/>"#))
    });
    let mut path = String::new();
    let mut open = false;
    let steps = p.array(0x0146, 1);
    let mut filled = true;
    let mut lined = true;
    let mut paths = String::new();
    let mut close = |path: &mut String, filled: &mut bool, lined: &mut bool| {
        if !path.is_empty() {
            let _ = write!(
                paths,
                r#"<a:path w="{w}" h="{h}"{}{}>{path}</a:path>"#,
                if *filled { "" } else { r#" fill="none""# },
                if *lined { "" } else { r#" stroke="0""# }
            );
        }
        path.clear();
        (*filled, *lined) = (true, true);
    };
    if steps.is_empty() {
        // Lines from each to the next.
        for (i, point) in points.by_ref().enumerate() {
            let step = if i == 0 { "moveTo" } else { "lnTo" };
            let _ = write!(path, "<a:{step}>{}</a:{step}>", point?);
        }
    }
    for step in &steps {
        let step = step[0];
        let count = (step & 0x1FFF).max(1);
        match step >> 13 & 7 {
            0 => {
                for _ in 0..count {
                    let _ = write!(path, "<a:lnTo>{}</a:lnTo>", points.next()??);
                }
            }
            1 => {
                for _ in 0..count {
                    let three = [points.next()??, points.next()??, points.next()??];
                    let _ = write!(path, "<a:cubicBezTo>{}</a:cubicBezTo>", three.concat());
                }
            }
            2 => {
                let _ = write!(path, "<a:moveTo>{}</a:moveTo>", points.next()??);
                open = true;
            }
            3 if open => {
                path += "<a:close/>";
            }
            3 => {}
            4 => {
                close(&mut path, &mut filled, &mut lined);
                open = false;
            }
            // Settings of the path, and arcs, which are not made.
            _ => match step >> 8 & 0x1F {
                0x0A => filled = false,
                0x0B => lined = false,
                0x0C..=0x1F => {}
                0 => {}
                _ => return None,
            },
        }
        // Every path starts at a point of its own.
        if !path.is_empty() && !path.starts_with("<a:moveTo>") {
            return None;
        }
    }
    close(&mut path, &mut filled, &mut lined);
    if paths.is_empty() {
        return None;
    }
    Some(format!(
        r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst>{paths}</a:pathLst></a:custGeom>"#
    ))
}
