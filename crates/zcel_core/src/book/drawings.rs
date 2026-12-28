//! Drawings: the pictures, charts and shapes that float over a sheet's
//! cells, each anchored to the cells under it. A picture holds its image;
//! a chart holds what its part describes (see `chart.rs`); a shape or a
//! group holds what is drawn of it (see `shape.rs`); anything else is only
//! known to be there, so a save keeps it where the file had it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use super::drawing_list::DrawingList;
use super::{Book, Grid};
use crate::chart::{Chart, Datum, Source};
use crate::control::Control;
use crate::print::Measure;
use crate::shape::mark::Mark;
use crate::shape::text::{TextBody, TextFit};
use crate::shape::{Fill, Object, ObjectKind, Scene, ShapeTheme};
use crate::signature::SignatureLine;
use crate::{Axis, CellRange, CellRef, LineEdit, SheetId};

/// English Metric Units, which drawings measure in, per pixel at 96 dpi.
pub const EMU_PER_PIXEL: i64 = 9525;

/// A point on the sheet: a cell and how far into it, in EMU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marker {
    pub col: u32,
    pub col_off: i64,
    pub row: u32,
    pub row_off: i64,
}

impl Marker {
    pub const fn new(col: u32, col_off: i64, row: u32, row_off: i64) -> Self {
        Self {
            col,
            col_off,
            row,
            row_off,
        }
    }

    fn line(&mut self, axis: Axis) -> (&mut u32, &mut i64) {
        match axis {
            Axis::Cols => (&mut self.col, &mut self.col_off),
            Axis::Rows => (&mut self.row, &mut self.row_off),
        }
    }

    /// Follows its cell through a line edit; a point on a deleted line
    /// lands at the start of the line that takes its place.
    fn shift(&mut self, edit: &LineEdit) {
        let (line, off) = self.line(edit.axis);
        match edit.map_line(*line) {
            Some(to) => *line = to,
            None if edit.insert => *line = edit.axis.size() - 1,
            None => {
                *line = edit.start;
                *off = 0;
            }
        }
    }
}

/// What a drawing does when the cells under it move or change size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Follows {
    /// Moves and sizes with the cells.
    #[default]
    MoveAndSize,
    /// Moves with the cell its corner is in, keeping its size.
    Move,
    /// Stays where it is on the sheet.
    Stay,
}

/// Where a drawing sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// From one point in the cells to another. `size` is the extent the
    /// file gave beside the corners, in EMU, which is what counts when the
    /// drawing does not size with its cells.
    TwoCell {
        from: Marker,
        to: Marker,
        follows: Follows,
        size: Option<(i64, i64)>,
    },
    /// At a point in the cells, with a size in EMU.
    OneCell { from: Marker, size: (i64, i64) },
    /// At a position on the sheet in EMU, whatever the cells do.
    Absolute { pos: (i64, i64), size: (i64, i64) },
}

impl Anchor {
    /// The top-left point, for the anchors that have one in the cells.
    pub fn from(&self) -> Option<Marker> {
        match self {
            Self::TwoCell { from, .. } | Self::OneCell { from, .. } => Some(*from),
            Self::Absolute { .. } => None,
        }
    }

    /// How large the file says the drawing is, in EMU.
    pub fn size(&self) -> Option<(i64, i64)> {
        match self {
            Self::TwoCell { size, .. } => size.filter(|(w, h)| *w > 0 && *h > 0),
            Self::OneCell { size, .. } | Self::Absolute { size, .. } => Some(*size),
        }
    }

    fn shift(&mut self, edit: &LineEdit) {
        match self {
            Self::TwoCell {
                from, to, follows, ..
            } => {
                if *follows == Follows::Stay {
                    return;
                }
                from.shift(edit);
                to.shift(edit);
                // A drawing never ends before it starts.
                let (f, fo) = from.line(edit.axis);
                let (f, fo) = (*f, *fo);
                let (t, to_off) = to.line(edit.axis);
                if (*t, *to_off) < (f, fo) {
                    (*t, *to_off) = (f, fo);
                }
            }
            Self::OneCell { from, .. } => from.shift(edit),
            Self::Absolute { .. } => {}
        }
    }
}

/// The kinds of image a picture can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureFormat {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Tiff,
    Webp,
    Svg,
    /// Windows metafiles: drawings, which are drawn again at each size.
    Emf,
    Wmf,
}

impl PictureFormat {
    /// The format a file extension names.
    pub fn from_extension(extension: &str) -> Option<Self> {
        Some(match extension.to_ascii_lowercase().as_str() {
            "png" => Self::Png,
            "jpg" | "jpeg" | "jpe" => Self::Jpeg,
            "gif" => Self::Gif,
            "bmp" => Self::Bmp,
            "tif" | "tiff" => Self::Tiff,
            "webp" => Self::Webp,
            "svg" => Self::Svg,
            "emf" => Self::Emf,
            "wmf" => Self::Wmf,
            _ => return None,
        })
    }

    /// The format the first bytes of an image say it is.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        let starts = |magic: &[u8]| bytes.starts_with(magic);
        if starts(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if starts(b"\xff\xd8\xff") {
            Some(Self::Jpeg)
        } else if starts(b"GIF87a") || starts(b"GIF89a") {
            Some(Self::Gif)
        } else if starts(b"BM") {
            Some(Self::Bmp)
        } else if starts(b"II*\0") || starts(b"MM\0*") {
            Some(Self::Tiff)
        } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Self::Webp)
        } else if starts(b"\x01\0\0\0") && bytes.get(40..44) == Some(b" EMF") {
            Some(Self::Emf)
        } else if starts(b"\xd7\xcd\xc6\x9a") {
            Some(Self::Wmf)
        } else {
            None
        }
    }

    /// Whether it is a list of things to draw, for GDI, and no image.
    pub const fn is_metafile(self) -> bool {
        matches!(self, Self::Emf | Self::Wmf)
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Webp => "webp",
            Self::Svg => "svg",
            Self::Emf => "emf",
            Self::Wmf => "wmf",
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Tiff => "image/tiff",
            Self::Webp => "image/webp",
            Self::Svg => "image/svg+xml",
            Self::Emf => "image/x-emf",
            Self::Wmf => "image/x-wmf",
        }
    }
}

/// An image as its file holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub format: PictureFormat,
    pub bytes: Arc<[u8]>,
}

impl Picture {
    /// A picture from the bytes of an image file, if they are an image
    /// zcel knows; `extension` settles what the bytes do not say.
    pub fn from_bytes(bytes: Vec<u8>, extension: Option<&str>) -> Option<Self> {
        let format = PictureFormat::sniff(&bytes)
            .or_else(|| extension.and_then(PictureFormat::from_extension))?;
        Some(Self {
            format,
            bytes: bytes.into(),
        })
    }

    /// Width and height in pixels, read from the image's header (PNG, GIF,
    /// BMP and JPEG), or for a metafile, at 96 to the inch, from the size
    /// it says it has.
    pub fn pixel_size(&self) -> Option<(u32, u32)> {
        let b = &self.bytes[..];
        let be16 = |at: usize| {
            Some(u32::from(u16::from_be_bytes([
                *b.get(at)?,
                *b.get(at + 1)?,
            ])))
        };
        let le16 = |at: usize| {
            Some(u32::from(u16::from_le_bytes([
                *b.get(at)?,
                *b.get(at + 1)?,
            ])))
        };
        let be32 = |at: usize| Some(be16(at)? << 16 | be16(at + 2)?);
        let le32 = |at: usize| Some(le16(at + 2)? << 16 | le16(at)?);
        let size = match self.format {
            PictureFormat::Png => (be32(16)?, be32(20)?),
            PictureFormat::Gif => (le16(6)?, le16(8)?),
            PictureFormat::Bmp => (le32(18)?, le32(22)? & 0x7fff_ffff),
            PictureFormat::Jpeg => {
                // Segments until a start-of-frame, which holds the size.
                let mut at = 2;
                loop {
                    if *b.get(at)? != 0xff {
                        return None;
                    }
                    let marker = *b.get(at + 1)?;
                    if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                        break (be16(at + 7)?, be16(at + 5)?);
                    }
                    at += 2 + be16(at + 2)? as usize;
                }
            }
            PictureFormat::Emf => {
                // Its frame, in hundredths of a millimetre.
                let side = |from: usize, to: usize| {
                    let long = |at: usize| Some(f64::from(le32(at)?.cast_signed()));
                    Some(((long(to)? - long(from)?) / 2540. * 96.).round() as u32)
                };
                (side(24, 32)?, side(28, 36)?)
            }
            PictureFormat::Wmf if b.starts_with(b"\xd7\xcd\xc6\x9a") => {
                // Its box, in units it says how many make an inch.
                let inch = f64::from(le16(14)?.max(1));
                let side = |from: usize, to: usize| {
                    let short = |at: usize| Some(f64::from(le16(at)? as u16 as i16));
                    Some(((short(to)? - short(from)?).abs() / inch * 96.).round() as u32)
                };
                (side(6, 10)?, side(8, 12)?)
            }
            _ => return None,
        };
        (size.0 > 0 && size.1 > 0).then_some(size)
    }
}

/// What a drawing is.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawingKind {
    /// A picture: the shape its image fills (see [`Object::picture`]).
    Picture(Arc<Object>),
    Chart(Arc<Chart>),
    /// Buttons that filter a table or PivotTables (see `slicers.rs`).
    Slicer(Arc<super::slicers::Slicer>),
    /// A bar of dates that filters PivotTables (see `timelines.rs`).
    Timeline(Arc<super::timelines::Timeline>),
    /// A shape, a text box, a connector or a group of them.
    Shape(Arc<Object>),
    /// A form control.
    Control(Arc<Control>),
    /// A SmartArt diagram.
    Diagram(Arc<Diagram>),
    /// Another program's document or control in the sheet.
    Embedded(Arc<Embedded>),
    /// A signature line (see `signature.rs`).
    Signature(Arc<SignatureLine>),
    /// Something zcel does not draw: the element's name in the file
    /// (`graphicFrame`, a `pic` without its image, `contentPart`...).
    Other(Box<str>),
}

impl DrawingKind {
    /// `picture` as it is, with nothing done to it.
    pub fn picture(picture: Arc<Picture>) -> Self {
        Self::Picture(Arc::new(Object::of_picture(picture)))
    }

    /// The image of a picture.
    pub fn image(&self) -> Option<&Arc<Picture>> {
        match self {
            Self::Picture(object) => object.picture().map(|fill| &fill.picture),
            _ => None,
        }
    }

    /// What a shape or a picture is drawn from.
    pub fn object(&self) -> Option<&Arc<Object>> {
        match self {
            Self::Shape(object) | Self::Picture(object) => Some(object),
            _ => None,
        }
    }

    /// The image of a picture that is drawn as its image alone, stretched
    /// to the drawing's box.
    pub fn plain_picture(&self) -> Option<&Arc<Picture>> {
        match self {
            Self::Picture(object) => object.plain_picture(),
            _ => None,
        }
    }

    /// The formula of the cells a linked picture shows, as the Camera and
    /// Paste > Linked Picture make them.
    pub fn pictured_cells(&self) -> Option<&str> {
        match self {
            Self::Picture(object) => object.shape()?.link.as_deref(),
            _ => None,
        }
    }

    /// Makes a picture one of the cells `formula` names, or with `None`
    /// one of nothing that changes.
    pub fn set_pictured_cells(&mut self, formula: Option<String>) {
        if let Self::Picture(object) = self
            && let ObjectKind::Shape(shape) = &mut Arc::make_mut(object).kind
        {
            shape.link = formula;
        }
    }

    /// Whether it is drawn from marks (see [`Book::drawing_marks`]).
    pub fn has_marks(&self) -> bool {
        match self {
            Self::Shape(_) | Self::Control(_) | Self::Diagram(_) | Self::Signature(_) => true,
            Self::Embedded(object) => object.picture.is_some(),
            Self::Picture(object) => object.plain_picture().is_none(),
            _ => false,
        }
    }

    /// The same, to change.
    pub fn object_mut(&mut self) -> Option<&mut Object> {
        match self {
            Self::Shape(object) | Self::Picture(object) => Some(Arc::make_mut(object)),
            _ => None,
        }
    }

    /// The same drawing with its formulas put through `rewrite`, or `None`
    /// when none of them changes.
    pub(super) fn with_formulas(&self, rewrite: &dyn Fn(&str) -> String) -> Option<Self> {
        match self {
            Self::Chart(chart) => Some(Self::Chart(Arc::new(chart.with_formulas(rewrite)?))),
            Self::Shape(object) => Some(Self::Shape(Arc::new(object.with_links(rewrite)?))),
            Self::Control(control) => Some(Self::Control(Arc::new(control.with_links(rewrite)?))),
            Self::Picture(object) => Some(Self::Picture(Arc::new(object.with_links(rewrite)?))),
            Self::Slicer(_)
            | Self::Timeline(_)
            | Self::Diagram(_)
            | Self::Embedded(_)
            | Self::Signature(_)
            | Self::Other(_) => None,
        }
    }

    /// Whether the two are one and the same object.
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Picture(a), Self::Picture(b)) => Arc::ptr_eq(a, b),
            (Self::Embedded(a), Self::Embedded(b)) => Arc::ptr_eq(a, b),
            (Self::Signature(a), Self::Signature(b)) => Arc::ptr_eq(a, b),
            (Self::Chart(a), Self::Chart(b)) => Arc::ptr_eq(a, b),
            (Self::Shape(a), Self::Shape(b)) => Arc::ptr_eq(a, b),
            (Self::Control(a), Self::Control(b)) => Arc::ptr_eq(a, b),
            (Self::Diagram(a), Self::Diagram(b)) => Arc::ptr_eq(a, b),
            (Self::Other(a), Self::Other(b)) => a == b,
            _ => false,
        }
    }
}

/// Identifies a drawing for as long as its book is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DrawingId(pub u32);

/// What may be done with a drawing: Properties of the Format Shape pane,
/// and Lock aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// Printed with the sheet.
    pub prints: bool,
    /// Kept from being moved and changed while the sheet is protected.
    pub locked: bool,
    /// Its text kept from being changed then.
    pub text_locked: bool,
    /// Width and height change together.
    pub keeps_ratio: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            prints: true,
            locked: true,
            text_locked: true,
            keeps_ratio: false,
        }
    }
}

impl Rules {
    /// What an anchor element says of its object.
    pub fn of(xml: &str) -> Self {
        let mut out = Self::default();
        let says = |tag: &str, key: &str, yes: bool| {
            let Some((_, rest)) = tag.split_once(&format!(" {key}=\"")) else {
                return false;
            };
            let value = rest.split('"').next().unwrap_or_default();
            matches!(value, "1" | "true") == yes
        };
        // The object's own properties come before its look.
        let mut own = true;
        for tag in xml.split('<').skip(1) {
            let tag = tag.split('>').next().unwrap_or_default();
            let name = tag.split([' ', '/', '\r', '\n', '\t']).next();
            let name = name.unwrap_or_default();
            match name.rsplit(':').next().unwrap_or_default() {
                "sp" if own => out.text_locked = !says(tag, "fLocksText", false),
                "clientData" => {
                    out.prints = !says(tag, "fPrintsWithSheet", false);
                    out.locked = !says(tag, "fLocksWithSheet", false);
                }
                "spPr" | "grpSpPr" | "blipFill" | "xfrm" => own = false,
                name if own && name.ends_with("Locks") => {
                    out.keeps_ratio = says(tag, "noChangeAspect", true);
                }
                _ => {}
            }
        }
        out
    }
}

impl Rules {
    /// What a picture's shape of a legacy drawing says of it.
    pub fn of_vml(xml: &str) -> Self {
        let says_no = |name: &str| {
            let field = xml.split_once(&format!("<x:{name}>"));
            field.is_some_and(|(_, rest)| {
                let value = rest.split('<').next().unwrap_or_default();
                ["false", "f", "0"].contains(&value.trim().to_ascii_lowercase().as_str())
            })
        };
        Self {
            prints: !says_no("PrintObject"),
            locked: !says_no("Locked"),
            keeps_ratio: true,
            ..Self::default()
        }
    }
}

impl Drawing {
    /// Whether it is kept from being selected, moved and changed while its
    /// sheet is protected.
    pub fn is_locked(&self) -> bool {
        match &self.kind {
            DrawingKind::Control(control) => control.locked,
            _ => self.rules.locked,
        }
    }

    /// Whether its text is kept from being changed then.
    pub fn is_text_locked(&self) -> bool {
        match &self.kind {
            DrawingKind::Control(control) => control.text_locked,
            _ => self.rules.text_locked,
        }
    }

    /// The texts in it, those of a group's members one after another.
    fn texts(&self) -> Vec<Option<&TextBody>> {
        fn of<'a>(object: &'a Object, out: &mut Vec<Option<&'a TextBody>>) {
            match &object.kind {
                ObjectKind::Shape(shape) => out.push(shape.text.as_ref()),
                ObjectKind::Group { members, .. } => members.iter().for_each(|m| of(m, out)),
                ObjectKind::Unknown(_) => {}
            }
        }
        let mut out = Vec::new();
        match &self.kind {
            DrawingKind::Shape(object) => of(object, &mut out),
            DrawingKind::Control(control) => out.push(control.look.text.as_ref()),
            _ => {}
        }
        out
    }

    /// Whether the protection of a sheet lets it become `now`: an unlocked
    /// one may change, the text goes by a rule of its own, and what is
    /// chosen in a form control is no change.
    fn may_become(&self, now: &Self) -> bool {
        if let (DrawingKind::Control(a), DrawingKind::Control(b)) = (&self.kind, &now.kind)
            && a.same_but_state(b)
        {
            // Its name and whether it shows are changes like any other's.
            let as_was = Self {
                kind: self.kind.clone(),
                ..now.clone()
            };
            if *self == as_was {
                return true;
            }
        }
        let same_text = self.texts() == now.texts();
        if !same_text && self.is_text_locked() {
            return false;
        }
        if !self.is_locked() || self == now {
            return true;
        }
        // Locked, with its text free: nothing but that is another.
        let DrawingKind::Shape(object) = &now.kind else {
            return false;
        };
        let mut object = Object::clone(object);
        // A shape as high as its text grows with it.
        let grows = matches!(&object.kind, ObjectKind::Shape(shape)
            if shape.text.as_ref().is_some_and(|t| t.fit == TextFit::Grow));
        let anchor = match grows && !same_text {
            true => self.anchor,
            false => now.anchor,
        };
        if let (ObjectKind::Shape(shape), [text]) = (&mut object.kind, &self.texts()[..]) {
            shape.text = text.cloned();
        }
        // The drawing's own name and hiding count, not what the object
        // was last read with.
        if let Some(was) = self.kind.object() {
            object.name.clone_from(&was.name);
            object.description.clone_from(&was.description);
            object.hidden = was.hidden;
        }
        // The element it is written with has the text too.
        *self
            == Self {
                kind: DrawingKind::Shape(Arc::new(object)),
                source: self.source.clone(),
                carried: self.carried.clone(),
                anchor,
                ..now.clone()
            }
    }
}

/// One object floating over a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub id: DrawingId,
    pub name: String,
    /// Alternative text.
    pub description: Option<String>,
    /// Hidden in the Selection Pane: neither shown nor printed.
    pub hidden: bool,
    /// Marked as decorative: there is nothing in it to describe.
    pub decorative: bool,
    pub rules: Rules,
    pub anchor: Anchor,
    pub kind: DrawingKind,
    /// The anchor element this was read from, as the file wrote it, and
    /// where that put it; `None` for one made since. A save writes the
    /// element back as it was, moved if the anchor changed, so what zcel
    /// does not model in it is kept.
    pub source: Option<(Arc<str>, Anchor)>,
    /// For a copy, what its element names in the file it was read from,
    /// which a save writes along with it; `None` for a drawing that is
    /// where its file has it, or that names nothing.
    pub carried: Option<Arc<Carried>>,
    /// For a chart moved here from another sheet: that sheet's number in
    /// the file and the anchor element it had there, whose part a save
    /// brings along.
    pub moved_from: Option<(u32, Arc<str>)>,
}

/// The parts of a file a copied drawing takes with it: a chart's part with
/// its style and colours, the image a shape is filled with, the address a
/// picture links to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Carried {
    /// What the drawing's element names.
    pub rels: Vec<CarriedRel>,
    pub parts: Vec<CarriedPart>,
}

/// What the drawings of a sheet were made of in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingParts {
    /// The namespaces declared around their elements.
    pub names: Vec<(String, String)>,
    /// All that those name.
    pub carried: Carried,
    pub gone: Gone,
}

/// Which of the relationships a drawing part had are not in the file any
/// more, or are others now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gone {
    All,
    Some(BTreeSet<String>),
}

/// A relationship of a copied drawing, or of a part it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedRel {
    pub id: String,
    /// The relationship's type.
    pub kind: String,
    pub target: CarriedTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarriedTarget {
    /// An address outside the file.
    External(String),
    /// One of [`Carried::parts`].
    Part(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedPart {
    /// Its name in the file it comes from.
    pub name: String,
    pub content_type: Option<String>,
    pub bytes: Arc<[u8]>,
    pub rels: Vec<CarriedRel>,
}

/// Another program's document (`oleObject`) or control (ActiveX) in a
/// sheet. zcel shows the picture it left of itself and keeps the rest as
/// the file has it, so that one deleted, saved without and put back is
/// written whole again, as is one on a copy of its sheet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Embedded {
    /// `None` when it left none that can be read.
    pub picture: Option<Arc<Picture>>,
    /// Whether it is a control, which a sheet lists apart from documents.
    pub is_control: bool,
    /// Its element in the sheet.
    pub element: Arc<str>,
    /// What that names: the document itself and the picture.
    pub carried: Carried,
    /// Its shape in the sheet's legacy drawing, with the shape type that
    /// is of.
    pub shape: Option<Arc<str>>,
    pub shape_type: Option<Arc<str>>,
    /// What the shape names.
    pub shape_carried: Carried,
}

/// A SmartArt diagram: what it says, how that was last drawn, and the
/// parts of the file both are in. It keeps those so that one changed, one
/// deleted and put back after a save, or one on a copy of its sheet is
/// written whole.
#[derive(Debug, Clone)]
pub struct Diagram {
    /// The shapes the program that saved it drew, a group in EMU from the
    /// corner of the diagram's box.
    pub object: Arc<Object>,
    /// Its text, line by line; empty when its data cannot be read.
    pub outline: crate::diagram::Outline,
    /// What its element names: its data, layout, colours, style and
    /// drawing. Empty when some of it is missing from the file.
    pub parts: Arc<Carried>,
    /// The namespaces the drawing part it was read from declares, which
    /// its element may use.
    pub names: Arc<Vec<(String, String)>>,
}

impl PartialEq for Diagram {
    /// Whether they show the same: a save may name their parts otherwise.
    fn eq(&self, other: &Self) -> bool {
        self.object == other.object && self.outline == other.outline
    }
}

/// Whether an anchor element says of its object, in the first properties
/// in it, that it is decorative.
pub fn marked_decorative(xml: &str) -> bool {
    let own = xml.find("cNvPr ").map_or("", |at| {
        let rest = &xml[at..];
        let tag = rest.find('>').unwrap_or(rest.len());
        if rest[..tag].ends_with('/') {
            return "";
        }
        &rest[..rest.find("cNvPr>").unwrap_or(rest.len())]
    });
    own.find(":decorative ").is_some_and(|at| {
        let tag = own[at..].split('>').next().unwrap_or_default();
        tag.contains("val=\"1\"") || tag.contains("val=\"true\"")
    })
}

/// A drawing as a file has it: what [`Book::load_drawings`] takes.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedDrawing {
    pub name: String,
    pub description: Option<String>,
    pub anchor: Anchor,
    pub kind: DrawingKind,
    /// Whether another part hides it than its anchor element: a form
    /// control and an embedded object are hidden in the legacy drawing.
    pub hidden: bool,
    /// The anchor element as written.
    pub xml: Arc<str>,
}

/// Whether the element `xml` hides its object (Selection Pane, or
/// `Visible` in VBA). The shape a form control keeps for newer versions is
/// hidden too, while the control shows; it does not count.
fn hides(xml: &str) -> bool {
    let own = xml
        .split('<')
        .find(|tag| {
            let name = tag.split([' ', '>', '/']).next().unwrap_or_default();
            name.rsplit(':').next() == Some("cNvPr")
        })
        .and_then(|tag| tag.split('>').next())
        .unwrap_or_default();
    (own.contains(" hidden=\"1\"") || own.contains(" hidden=\"true\""))
        && !xml.contains("compatExt")
}

/// A sheet's drawings, back to front.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawings {
    items: DrawingList,
}

impl Drawings {
    pub(super) fn list(&self) -> &DrawingList {
        &self.items
    }

    /// The drawing `id`, to change anything of it but its id.
    pub(super) fn one_mut(&mut self, id: DrawingId) -> Option<&mut Drawing> {
        self.items.one_mut(id)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Drawing> {
        self.items.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Every sheet's drawings, kept to undo a change to them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawingSnapshot(
    Vec<(SheetId, Drawings)>,
    /// What the slicers among them filter.
    Vec<super::slicers::SlicerCache>,
    /// And the timelines.
    Vec<super::timelines::TimelineCache>,
);

impl DrawingSnapshot {
    /// The drawings `sheet` had, back to front.
    pub fn drawings(&self, sheet: SheetId) -> impl Iterator<Item = &Drawing> {
        self.0
            .iter()
            .filter(move |(id, _)| *id == sheet)
            .flat_map(|(_, drawings)| drawings.iter())
    }

    /// Whether a protected `sheet` whose objects may not be edited allows
    /// what became of its drawings since: the unlocked ones changed or
    /// taken away, or put together or apart, the text of others changed
    /// where it is not locked, form controls worked, and nothing new.
    pub fn allows_locked(&self, book: &Book, sheet: SheetId) -> bool {
        let now: HashMap<DrawingId, &Drawing> = book.drawings(sheet).map(|d| (d.id, d)).collect();
        let mut free = false;
        for was in self.drawings(sheet) {
            match now.get(&was.id) {
                Some(now) if was.may_become(now) => {}
                None if !was.is_locked() => free = true,
                _ => return false,
            }
        }
        // Only what takes the place of others may come.
        if !free && now.len() > self.drawings(sheet).count() {
            return false;
        }
        // Nothing moves a locked one in front of another.
        let locked = |d: &&Drawing| d.is_locked();
        let order: Vec<DrawingId> = self.drawings(sheet).filter(locked).map(|d| d.id).collect();
        let kept: HashSet<DrawingId> = order.iter().copied().collect();
        let ids = book.drawings(sheet).map(|d| d.id);
        ids.filter(|id| kept.contains(id)).eq(order)
    }
}

impl Book {
    /// The drawings of a sheet, back to front.
    pub fn drawings(&self, sheet: SheetId) -> impl DoubleEndedIterator<Item = &Drawing> {
        self.grid(sheet).into_iter().flat_map(|g| g.drawings.iter())
    }

    pub fn drawing(&self, sheet: SheetId, id: DrawingId) -> Option<&Drawing> {
        let items = &self.grid(sheet)?.drawings.items;
        items.get(items.place(id)?)
    }

    /// Sets the drawings a sheet's file has, in the order of its drawing
    /// part, each with the element it was read from.
    pub fn load_drawings(&mut self, sheet: SheetId, drawings: Vec<LoadedDrawing>) {
        let mut next = self.next_drawing;
        let items: Vec<Drawing> = drawings
            .into_iter()
            .map(|loaded| {
                let LoadedDrawing {
                    name,
                    description,
                    anchor,
                    kind,
                    hidden,
                    xml,
                } = loaded;
                next += 1;
                // The element a signature line has is a shape of the legacy
                // drawing, which it keeps itself.
                let is_line = matches!(kind, DrawingKind::Signature(_));
                let rules = match is_line {
                    true => Rules::of_vml(&xml),
                    false => Rules::of(&xml),
                };
                Drawing {
                    id: DrawingId(next),
                    name,
                    description,
                    hidden: hidden || hides(&xml),
                    decorative: marked_decorative(&xml),
                    rules,
                    anchor,
                    kind,
                    source: (!is_line).then_some((xml, anchor)),
                    carried: None,
                    moved_from: None,
                }
            })
            .collect();
        self.next_drawing = next;
        if let Some(grid) = self.grid_mut(sheet) {
            grid.drawings = Drawings {
                items: items.into(),
            };
        }
    }

    /// Puts a new drawing in front of a sheet's others, named after its
    /// kind and number as Excel names them ("Picture 3").
    pub fn add_drawing(
        &mut self,
        sheet: SheetId,
        anchor: Anchor,
        kind: DrawingKind,
        description: Option<String>,
    ) -> Option<DrawingId> {
        let word = match &kind {
            // Excel names a signature line as the picture it is drawn as.
            DrawingKind::Picture(_) | DrawingKind::Signature(_) => "Picture",
            DrawingKind::Chart(_) => "Chart",
            DrawingKind::Slicer(_) => "Slicer",
            DrawingKind::Diagram(_) => "Diagram",
            DrawingKind::Timeline(_) => "Timeline",
            DrawingKind::Shape(_) | DrawingKind::Other(_) => "Shape",
            DrawingKind::Embedded(_) => "Object",
            DrawingKind::Control(control) => control.kind.name(),
        };
        self.paste_drawing(
            sheet,
            Drawing {
                id: DrawingId(0),
                name: format!("{word} 0"),
                description,
                hidden: false,
                decorative: false,
                rules: Rules {
                    keeps_ratio: matches!(
                        kind,
                        DrawingKind::Picture(_) | DrawingKind::Signature(_)
                    ),
                    ..Rules::default()
                },
                anchor,
                kind,
                source: None,
                carried: None,
                moved_from: None,
            },
        )
    }

    /// Puts a copy of a drawing in front of a sheet's others, with an id
    /// of its own. One with a name and number ("Picture 3") is given the
    /// first number free on the sheet; a name the user gave is kept, as
    /// Excel does both.
    pub fn paste_drawing(&mut self, sheet: SheetId, mut drawing: Drawing) -> Option<DrawingId> {
        let id = DrawingId(self.next_drawing + 1);
        self.grid_mut(sheet)?;
        self.number_pivot_chart(&mut drawing);
        let grid = self.grid_mut(sheet)?;
        let numbered = drawing
            .name
            .rsplit_once(' ')
            .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if let Some((word, _)) = numbered {
            drawing.name = (1..)
                .map(|n| format!("{word} {n}"))
                .find(|name| !grid.drawings.items.iter().any(|d| d.name == *name))
                .expect("some number is free");
        }
        drawing.id = id;
        grid.drawings.items.push(drawing);
        self.next_drawing += 1;
        Some(id)
    }

    /// `chart` of `sheet` reading no cells, with the values it draws now
    /// written in it.
    pub fn chart_alone(&self, sheet: SheetId, chart: &Chart) -> Chart {
        self.with_values(sheet, chart.without_pivot(), usize::MAX)
    }

    /// `chart` as [`Self::chart_alone`] gives it, with no more than the
    /// first `points` of each series and about `series` of them, some of
    /// each plot: what a small picture of it is drawn from, whatever the
    /// chart's size.
    pub fn chart_sample(
        &self,
        sheet: SheetId,
        chart: &Chart,
        series: usize,
        points: usize,
    ) -> Chart {
        /// A chart of Excel's has one for each kind and pair of axes.
        const PLOTS: usize = 12;
        /// A stock chart is nothing without its four.
        const LEAST: usize = 4;
        let mut chart = chart.without_pivot();
        chart.plots.truncate(PLOTS);
        let each = (series / chart.plots.len().max(1)).max(LEAST);
        for plot in &mut chart.plots {
            plot.series.truncate(each);
            for series in &mut plot.series {
                let sources = [
                    &mut series.name,
                    &mut series.categories,
                    &mut series.values,
                    &mut series.sizes,
                ];
                let labels = series.detail.labels.as_mut();
                let notes = labels.and_then(|l| l.cells.as_mut());
                for source in sources.into_iter().flatten().chain(notes) {
                    source.cached.truncate(points);
                }
            }
        }
        self.with_values(sheet, chart, points)
    }

    /// `chart` with the first `most` values of what it reads written in it.
    fn with_values(&self, sheet: SheetId, mut chart: Chart, most: usize) -> Chart {
        chart.write_values_in(&|source, text| {
            let (items, format) = self.chart_start(sheet, source, false, most);
            let whole = |(number, shown): (Option<f64>, String)| match number {
                Some(n) if !text => Some(Datum::Number(n)),
                _ if shown.is_empty() => None,
                _ => Some(Datum::Text(shown)),
            };
            Source {
                formula: None,
                slot: None,
                cached: items.into_iter().map(whole).collect(),
                format: format.map(|f| f.code().to_owned()),
            }
        });
        chart
    }

    /// What `drawing` of `sheet` is on its own, for a copy in a book that
    /// does not have the cells it reads: a chart with the values it draws
    /// now written in it, a shape with the text of the cell it is linked
    /// to.
    pub fn drawing_alone(&self, sheet: SheetId, drawing: &Drawing) -> DrawingKind {
        match &drawing.kind {
            DrawingKind::Chart(chart) => {
                DrawingKind::Chart(Arc::new(self.chart_alone(sheet, chart)))
            }
            DrawingKind::Shape(object) => {
                let text = |link: &str| {
                    let source = Source {
                        formula: Some(link.to_owned()),
                        ..Source::default()
                    };
                    let first = self.chart_source(sheet, &source, false).0.into_iter();
                    first.map(|(_, text)| text).next().unwrap_or_default()
                };
                match object.unlinked(&text) {
                    Some(object) => DrawingKind::Shape(Arc::new(object)),
                    None => drawing.kind.clone(),
                }
            }
            // As the cells were when it was copied.
            DrawingKind::Picture(_) if drawing.kind.pictured_cells().is_some() => {
                let mut kind = drawing.kind.clone();
                kind.set_pictured_cells(None);
                kind
            }
            kind => kind.clone(),
        }
    }

    /// The cells a linked picture of `sheet` shows: `None` for any other
    /// drawing, and for one whose cells were deleted or are in another
    /// workbook, which stays as it was drawn last.
    pub fn pictured_range(
        &self,
        sheet: SheetId,
        drawing: &Drawing,
    ) -> Option<(SheetId, CellRange)> {
        self.control_target(sheet, drawing.kind.pictured_cells()?)
    }

    /// Gives a linked picture the image its cells make now, and the place
    /// it has with it. This is no change to the workbook, which says only
    /// which cells it shows: it is what recalculating is to a formula.
    pub fn redraw_linked_picture(
        &mut self,
        sheet: SheetId,
        id: DrawingId,
        image: Arc<Picture>,
        anchor: Anchor,
    ) {
        let Some(drawing) = self.drawing_mut(sheet, id) else {
            return;
        };
        if let DrawingKind::Picture(object) = &mut drawing.kind
            && let ObjectKind::Shape(shape) = &mut Arc::make_mut(object).kind
            && let Some(Fill::Picture(fill)) = &mut shape.fill
        {
            fill.picture = image;
            drawing.anchor = anchor;
        }
    }

    /// `kind`, a drawing of `sheet`, with the formulas that name no sheet
    /// naming that one, so that it reads the same cells from another.
    pub fn naming_sheet(&self, sheet: SheetId, kind: &DrawingKind) -> DrawingKind {
        let name = self.sheet_name(sheet);
        let qualified = |formula: &str| {
            if formula.contains('!') || !formula.contains(['$', ':']) {
                return formula.to_owned();
            }
            let bare = formula.trim_start_matches('=');
            match crate::print::parse_range(bare) {
                Some(_) => format!("{}!{bare}", crate::formula::quote_sheet_name(name)),
                None => formula.to_owned(),
            }
        };
        kind.with_formulas(&qualified)
            .unwrap_or_else(|| kind.clone())
    }

    /// Puts a new drawing called `name` in front of a sheet's others.
    pub(super) fn push_drawing(
        &mut self,
        sheet: SheetId,
        name: String,
        anchor: Anchor,
        kind: DrawingKind,
    ) -> Option<DrawingId> {
        let id = self.add_drawing(sheet, anchor, kind, None)?;
        self.drawing_mut(sheet, id)?.name = name;
        Some(id)
    }

    /// Says what a drawing read from a file is, once the parts it names
    /// are read.
    pub fn set_drawing_kind(&mut self, sheet: SheetId, id: DrawingId, kind: DrawingKind) {
        if let Some(drawing) = self.drawing_mut(sheet, id) {
            drawing.kind = kind;
        }
    }

    /// Gives a drawing the element `xml` in the place of the one it was
    /// read from, with what that names.
    pub fn bind_drawing(&mut self, sheet: SheetId, id: DrawingId, xml: Arc<str>, with: Carried) {
        if let Some(drawing) = self.drawing_mut(sheet, id)
            && let Some((element, _)) = &mut drawing.source
        {
            *element = xml;
            drawing.carried = Some(Arc::new(with));
        }
    }

    /// Gives the drawing `to`, just made from what `from` shows on another
    /// sheet, what else belongs to it: its alternative text, the part the
    /// file has of it and, between worksheets, its name, as Excel's Move
    /// Chart does.
    pub fn carry_drawing(&mut self, from: (SheetId, DrawingId), to: (SheetId, DrawingId)) {
        let Some(old) = self.drawing(from.0, from.1).cloned() else {
            return;
        };
        // A copy from another book has its part with it.
        let copy = old.source.clone().filter(|_| old.carried.is_some());
        let moved_from = old.moved_from.filter(|_| copy.is_none()).or_else(|| {
            if copy.is_some() {
                return None;
            }
            let (xml, _) = old.source?;
            Some((self.drawings_file_sheet(from.0)?, xml))
        });
        let named = !self.is_chart_sheet(from.0) && !self.is_chart_sheet(to.0);
        if let Some(new) = self.drawing_mut(to.0, to.1) {
            new.description = old.description;
            new.decorative = old.decorative;
            new.rules = old.rules;
            new.moved_from = moved_from;
            new.hidden = old.hidden;
            if copy.is_some() {
                (new.source, new.carried) = (copy, old.carried);
            }
            if named {
                new.name = old.name;
            }
        }
    }

    /// Sets a drawing's alternative text, or marks it as decorative,
    /// which has none. Says whether that changed it.
    pub fn set_alt_text(
        &mut self,
        sheet: SheetId,
        id: DrawingId,
        text: Option<String>,
        decorative: bool,
    ) -> bool {
        let text = text.filter(|t| !t.is_empty() && !decorative);
        match self.drawing_mut(sheet, id) {
            Some(d) if d.description != text || d.decorative != decorative => {
                (d.description, d.decorative) = (text, decorative);
                true
            }
            _ => false,
        }
    }

    /// Moves or resizes a drawing. Says whether it was there.
    pub fn set_drawing_anchor(&mut self, sheet: SheetId, id: DrawingId, anchor: Anchor) -> bool {
        self.drawing_mut(sheet, id)
            .map(|d| d.anchor = anchor)
            .is_some()
    }

    /// The drawings on `sheet` that a sort of `range` takes along, moving
    /// the rows of `dest` to those it gives, and where each goes: as in
    /// Excel, those in one row of the range, whatever they do when cells
    /// move otherwise.
    pub(super) fn sorted_drawings(
        &self,
        sheet: SheetId,
        range: CellRange,
        dest: &HashMap<u32, u32>,
    ) -> Vec<(DrawingId, Anchor)> {
        let points = |rows: std::ops::Range<u32>| -> f64 {
            rows.filter(|r| !self.is_row_hidden(sheet, *r))
                .map(|r| f64::from(self.row_points(sheet, r)))
                .sum()
        };
        self.drawings(sheet)
            .filter_map(|d| {
                let start = self.drawing_cell(sheet, &d.anchor);
                let end = self.drawing_end(sheet, &d.anchor)?;
                if start.row != end.row || !range.contains(start) || !range.contains(end) {
                    return None;
                }
                let to = *dest.get(&start.row)?;
                let by = i64::from(to) - i64::from(start.row);
                let moved = |m: Marker| Marker {
                    row: (i64::from(m.row) + by) as u32,
                    ..m
                };
                let anchor = match d.anchor {
                    Anchor::TwoCell {
                        from,
                        to,
                        follows,
                        size,
                    } => Anchor::TwoCell {
                        from: moved(from),
                        to: moved(to),
                        follows,
                        size,
                    },
                    Anchor::OneCell { from, size } => Anchor::OneCell {
                        from: moved(from),
                        size,
                    },
                    Anchor::Absolute { pos: (x, y), size } => {
                        let down = if to > start.row {
                            points(start.row..to)
                        } else {
                            -points(to..start.row)
                        };
                        let emu = (down * 96. / 72. * EMU_PER_PIXEL as f64) as i64;
                        Anchor::Absolute {
                            pos: (x, y + emu),
                            size,
                        }
                    }
                };
                Some((d.id, anchor))
            })
            .collect()
    }

    /// Moves drawings to the anchors given, and returns those they had.
    pub(super) fn swap_anchors(
        &mut self,
        sheet: SheetId,
        anchors: Vec<(DrawingId, Anchor)>,
    ) -> Vec<(DrawingId, Anchor)> {
        anchors
            .into_iter()
            .filter_map(|(id, anchor)| {
                let drawing = self.drawing_mut(sheet, id)?;
                Some((id, std::mem::replace(&mut drawing.anchor, anchor)))
            })
            .collect()
    }

    /// Gives a signature line another setup. Says whether that changed it.
    pub fn set_signature_setup(
        &mut self,
        sheet: SheetId,
        id: DrawingId,
        setup: crate::signature::SignatureSetup,
    ) -> bool {
        let Some(drawing) = self.drawing_mut(sheet, id) else {
            return false;
        };
        let DrawingKind::Signature(line) = &drawing.kind else {
            return false;
        };
        if line.setup == setup {
            return false;
        }
        drawing.kind = DrawingKind::Signature(Arc::new(line.with_setup(setup)));
        true
    }

    /// Puts `chart` in place of what a chart drawing shows. Says whether
    /// the drawing is a chart.
    pub fn set_chart(&mut self, sheet: SheetId, id: DrawingId, mut chart: Chart) -> bool {
        match self.drawing_mut(sheet, id) {
            Some(drawing) => {
                let DrawingKind::Chart(was) = &drawing.kind else {
                    return false;
                };
                chart.settle_parts(was);
                drawing.kind = DrawingKind::Chart(Arc::new(chart));
                true
            }
            None => false,
        }
    }

    /// The accent colours of the book's theme, which a new chart's series
    /// take in turn.
    pub fn chart_accents(&self) -> [u32; 6] {
        self.chart_accents
    }

    /// Sets the accent colours of the theme the book's file has.
    pub fn set_chart_accents(&mut self, accents: [u32; 6]) {
        self.chart_accents = accents;
    }

    /// The parts of the book's theme that shapes take, but its colours,
    /// which are in [`Book::table_looks`].
    pub fn shape_theme(&self) -> &ShapeTheme {
        &self.shape_theme
    }

    pub fn set_shape_theme(&mut self, theme: ShapeTheme) {
        self.shape_theme = Arc::new(theme);
    }

    /// What draws `object` of `sheet` in a box `size` pixels big (at 100%),
    /// in the book's theme, a shape linked to a cell showing the cell's
    /// text.
    pub fn shape_marks(
        &self,
        sheet: SheetId,
        object: &Object,
        size: (f64, f64),
        measure: &dyn Measure,
    ) -> Vec<Mark> {
        self.with_scene(sheet, measure, |scene| object.draw(size, scene))
    }

    /// Where the equations in the text of a shape `size` pixels large are
    /// drawn, each with the rows a caret can stand in.
    pub fn shape_equations(
        &self,
        sheet: SheetId,
        object: &Object,
        size: (f64, f64),
        measure: &dyn Measure,
    ) -> Vec<crate::shape::text::PlacedEquation> {
        let noted = std::cell::RefCell::new(Vec::new());
        self.with_scene_noting(sheet, measure, Some(&noted), |scene| {
            object.draw(size, scene)
        });
        noted.into_inner()
    }

    /// Runs `draw` with what the shapes of `sheet` are drawn with.
    pub(super) fn with_scene<T>(
        &self,
        sheet: SheetId,
        measure: &dyn Measure,
        draw: impl FnOnce(&Scene<'_>) -> T,
    ) -> T {
        self.with_scene_noting(sheet, measure, None, draw)
    }

    fn with_scene_noting<T>(
        &self,
        sheet: SheetId,
        measure: &dyn Measure,
        equations: Option<&std::cell::RefCell<Vec<crate::shape::text::PlacedEquation>>>,
        draw: impl FnOnce(&Scene<'_>) -> T,
    ) -> T {
        let linked = |formula: &str| {
            let source = Source {
                formula: Some(formula.to_owned()),
                ..Source::default()
            };
            // Of a range it shows the first cell.
            self.chart_source(sheet, &source, false)
                .0
                .into_iter()
                .next()
                .map(|(_, text)| text)
        };
        let colors = match &self.table_looks().theme[..] {
            [] => &crate::book::table_styles::OFFICE_THEME[..],
            colors => colors,
        };
        draw(&Scene {
            measure,
            theme: &self.shape_theme,
            colors,
            linked: &linked,
            equations,
        })
    }

    /// Takes a drawing off its sheet.
    pub fn remove_drawing(&mut self, sheet: SheetId, id: DrawingId) -> Option<Drawing> {
        let items = &mut self.grid_mut(sheet)?.drawings.items;
        let index = items.iter().position(|d| d.id == id)?;
        Some(items.remove(index))
    }

    /// Brings a drawing in front of the others, or sends it behind them.
    pub fn reorder_drawing(&mut self, sheet: SheetId, id: DrawingId, to_front: bool) -> bool {
        let Some(items) = self.grid_mut(sheet).map(|g| &mut g.drawings.items) else {
            return false;
        };
        let Some(index) = items.iter().position(|d| d.id == id) else {
            return false;
        };
        let drawing = items.remove(index);
        if to_front {
            items.push(drawing);
        } else {
            items.insert(0, drawing);
        }
        true
    }

    /// Puts a drawing in front of the next one, or behind the one before
    /// it. Says whether it moved.
    pub fn step_drawing(&mut self, sheet: SheetId, id: DrawingId, forward: bool) -> bool {
        let Some(items) = self.grid_mut(sheet).map(|g| &mut g.drawings.items) else {
            return false;
        };
        let Some(at) = items.iter().position(|d| d.id == id) else {
            return false;
        };
        let to = if forward { at + 1 } else { at.wrapping_sub(1) };
        let moves = to < items.len();
        if moves {
            items.swap(at, to);
        }
        moves
    }

    /// Puts `drawing` in the place of the one with its id. Says whether
    /// there was one.
    pub fn set_drawing(&mut self, sheet: SheetId, drawing: Drawing) -> bool {
        self.drawing_mut(sheet, drawing.id)
            .map(|d| *d = drawing)
            .is_some()
    }

    /// Takes the drawings `gone` off a sheet and puts `new` where the front
    /// one of them was, with ids of their own and the names they have.
    pub fn replace_drawings(
        &mut self,
        sheet: SheetId,
        gone: &[DrawingId],
        new: Vec<Drawing>,
    ) -> Vec<DrawingId> {
        let mut next = self.next_drawing;
        let Some(items) = self.grid_mut(sheet).map(|g| &mut g.drawings.items) else {
            return Vec::new();
        };
        let front = items.iter().rposition(|d| gone.contains(&d.id));
        let behind = |d: &&Drawing| !gone.contains(&d.id);
        let at = front.map_or(items.len(), |front| {
            items[..front].iter().filter(behind).count()
        });
        items.retain(|d| !gone.contains(&d.id));
        let ids: Vec<DrawingId> = new
            .iter()
            .map(|_| {
                next += 1;
                DrawingId(next)
            })
            .collect();
        let new = new
            .into_iter()
            .zip(&ids)
            .map(|(d, id)| Drawing { id: *id, ..d });
        items.splice(at..at, new);
        self.next_drawing = next;
        ids
    }

    /// The first name of `word` and a number no drawing of a sheet has.
    pub fn free_drawing_name(&self, sheet: SheetId, word: &str) -> String {
        (1..)
            .map(|n| format!("{word} {n}"))
            .find(|name| !self.drawings(sheet).any(|d| d.name == *name))
            .expect("some number is free")
    }

    pub(super) fn drawing_mut(&mut self, sheet: SheetId, id: DrawingId) -> Option<&mut Drawing> {
        self.grid_mut(sheet)?.drawings.items.one_mut(id)
    }

    /// Puts every formula of every chart in the book, and the ones shapes
    /// are linked to cells by, through `rewrite`, which is given the sheet
    /// the drawing is on.
    fn rewrite_chart_formulas(&mut self, rewrite: &dyn Fn(SheetId, &str) -> String) {
        let mut changes = Vec::new();
        for data in &self.sheets {
            for (index, drawing) in data.grid.drawings.items.iter().enumerate() {
                let rewrite = |f: &str| rewrite(data.id, f);
                if let Some(kind) = drawing.kind.with_formulas(&rewrite) {
                    changes.push((data.id, index, kind));
                }
            }
        }
        for (sheet, index, kind) in changes {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.drawings.items[index].kind = kind;
            }
        }
    }

    /// Moves the ranges charts read with the rows and columns of `sheet`.
    pub(super) fn edit_lines_in_charts(&mut self, sheet: SheetId, edit: &LineEdit) {
        self.edit_chart_ranges(sheet, edit, None);
    }

    /// Moves the ranges charts read with cells inserted or deleted in some
    /// lanes of `sheet`, as Excel's Insert and Delete Cells do: `edit`
    /// inserts or deletes along its axis, in the columns (for rows) or
    /// rows (for columns) `lanes`. A range wholly in the lanes moves, grows
    /// or shrinks, and one whose cells are all deleted becomes
    /// `Sheet!#REF!`; the rest read what they read.
    pub fn shift_cells_in_charts(&mut self, sheet: SheetId, edit: &LineEdit, lanes: (u32, u32)) {
        self.edit_chart_ranges(sheet, edit, Some(lanes));
    }

    fn edit_chart_ranges(&mut self, sheet: SheetId, edit: &LineEdit, lanes: Option<(u32, u32)>) {
        let name = self.sheet_name(sheet).to_owned();
        self.rewrite_chart_formulas(&|chart_sheet, formula| {
            let on_sheet = |prefix: Option<&str>| match prefix {
                None => chart_sheet == sheet,
                Some(prefix) => prefix.eq_ignore_ascii_case(&name),
            };
            crate::formula::adjust_series_references(formula, edit, &on_sheet, lanes)
        });
    }

    /// Moves the ranges charts read with cells cut from `source` on `from`
    /// and pasted at `to` on `sheet`, as Excel does: a range that reads
    /// only cut cells follows them (onto another sheet too, where the chart
    /// stays), and one that reads only cells pasted over, without moving,
    /// becomes `Sheet!#REF!`. A range partly cut or pasted over stays.
    pub fn move_chart_ranges(
        &mut self,
        from: SheetId,
        source: CellRange,
        sheet: SheetId,
        to: CellRef,
    ) {
        let delta = (
            i64::from(to.row) - i64::from(source.start.row),
            i64::from(to.col) - i64::from(source.start.col),
        );
        if !self.contains_sheet(from) || !self.contains_sheet(sheet) {
            return;
        }
        let dest = CellRange::new(to, source.end.offset(delta.0, delta.1));
        let from_name = self.sheet_name(from).to_owned();
        let dest_name = self.sheet_name(sheet).to_owned();
        self.rewrite_chart_formulas(&|chart_sheet, formula| {
            let on_source = |prefix: Option<&str>| match prefix {
                None => chart_sheet == from,
                Some(prefix) => prefix.eq_ignore_ascii_case(&from_name),
            };
            let on_dest = |prefix: Option<&str>| match prefix {
                None => chart_sheet == sheet,
                Some(prefix) => prefix.eq_ignore_ascii_case(&dest_name),
            };
            crate::formula::move_series_references(
                formula, &on_source, source, delta, &dest_name, &on_dest, dest,
            )
        });
    }

    /// Follows a sheet's new name in the ranges charts read.
    pub(super) fn rename_sheet_in_charts(&mut self, old: &str, new: Option<&str>) {
        self.rewrite_chart_formulas(&|_, formula| {
            crate::formula::rename_sheet_references(formula, old, new)
        });
    }

    /// Gives the charts' references to a deleted sheet `#REF!`, as Excel
    /// does, returning the charts that changed as they were, for
    /// [`Book::restore_charts`].
    pub(super) fn delete_sheet_in_charts(
        &mut self,
        old: &str,
    ) -> Vec<(SheetId, DrawingId, DrawingKind)> {
        let charts = |book: &Self| {
            book.sheets
                .iter()
                .flat_map(|s| {
                    let items = s.grid.drawings.items.iter();
                    items.map(move |d| (s.id, d.id, d.kind.clone()))
                })
                .collect::<Vec<_>>()
        };
        let before = charts(self);
        self.rename_sheet_in_charts(old, None);
        let after = charts(self);
        before
            .into_iter()
            .zip(after)
            .filter(|(was, now)| !was.2.is_same(&now.2))
            .map(|(was, _)| was)
            .collect()
    }

    /// Puts back charts [`Book::delete_sheet_in_charts`] changed, where
    /// they still are.
    pub(super) fn restore_charts(&mut self, charts: Vec<(SheetId, DrawingId, DrawingKind)>) {
        for (sheet, id, kind) in charts {
            if let Some(drawing) = self.drawing_mut(sheet, id)
                && std::mem::discriminant(&drawing.kind) == std::mem::discriminant(&kind)
            {
                drawing.kind = kind;
            }
        }
    }

    /// Every sheet's drawings, to put back with [`Book::restore_drawings`].
    pub fn drawing_snapshot(&self) -> DrawingSnapshot {
        DrawingSnapshot(
            self.sheets
                .iter()
                .map(|s| (s.id, s.grid.drawings.clone()))
                .collect(),
            self.slicer_caches.clone(),
            self.timeline_caches.clone(),
        )
    }

    /// Puts back drawings from a snapshot, returning the ones they
    /// replaced.
    pub fn restore_drawings(&mut self, snapshot: DrawingSnapshot) -> DrawingSnapshot {
        let current = self.drawing_snapshot();
        for (sheet, drawings) in snapshot.0 {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.drawings = drawings;
            }
        }
        self.slicer_caches = snapshot.1;
        self.timeline_caches = snapshot.2;
        current
    }
}

/// Moves a sheet's drawings with its rows and columns.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    for drawing in grid.drawings.items.iter_mut() {
        drawing.anchor.shift(edit);
    }
}

/// Makes ordinary charts of the PivotCharts of a copied sheet whose
/// tables were on it, `from`: the copy has the tables' cells alone.
pub(super) fn leave_pivots(grid: &mut Grid, from: SheetId) {
    for drawing in grid.drawings.items.iter_mut() {
        if let DrawingKind::Chart(chart) = &drawing.kind
            && let Some((on, _)) = chart.pivot.as_ref().and_then(|l| l.table.as_ref())
            && *on == from
        {
            drawing.kind = DrawingKind::Chart(Arc::new(chart.without_pivot()));
        }
    }
}

/// Makes a copied sheet's drawings its own: its charts and the shapes
/// linked to a cell read the copy where they read the sheet it was copied
/// from, named `from`, and what they read elsewhere stays. Each keeps the
/// element it was read from, which a save writes into the copy's own
/// drawing part.
pub(super) fn retarget(grid: &mut Grid, from: &str, to: &str) {
    super::slicers::leave_behind(&mut grid.drawings.items);
    super::timelines::leave_behind(&mut grid.drawings.items);
    for drawing in grid.drawings.items.iter_mut() {
        let rewrite = |f: &str| crate::formula::rename_sheet_references(f, from, Some(to));
        if let Some(kind) = drawing.kind.with_formulas(&rewrite) {
            drawing.kind = kind;
        }
        // A signature names one line of the workbook.
        if let DrawingKind::Signature(line) = &drawing.kind {
            drawing.kind = DrawingKind::Signature(Arc::new(line.copied()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    /// The smallest PNG header that says 3 by 2 pixels.
    fn png() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend([0, 0, 0, 3, 0, 0, 0, 2]);
        bytes
    }

    fn picture() -> DrawingKind {
        DrawingKind::picture(Arc::new(Picture::from_bytes(png(), None).unwrap()))
    }

    fn two_cell(from: (u32, u32), to: (u32, u32)) -> Anchor {
        Anchor::TwoCell {
            from: Marker::new(from.0, 0, from.1, 0),
            to: Marker::new(to.0, 100, to.1, 200),
            follows: Follows::MoveAndSize,
            size: None,
        }
    }

    #[test]
    fn pictures_know_their_format_and_size() {
        let picture = Picture::from_bytes(png(), Some("jpg")).unwrap();
        assert_eq!(picture.format, PictureFormat::Png, "the bytes decide");
        assert_eq!(picture.pixel_size(), Some((3, 2)));
        let gif = Picture::from_bytes(b"GIF89a\x05\0\x04\0".to_vec(), None).unwrap();
        assert_eq!(gif.pixel_size(), Some((5, 4)));
        // A JPEG: start of image, an APP0 segment, then the frame header.
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0];
        jpeg.extend([0xff, 0xc0, 0, 11, 8, 0, 7, 0, 9, 3]);
        let jpeg = Picture::from_bytes(jpeg, None).unwrap();
        assert_eq!(jpeg.format, PictureFormat::Jpeg);
        assert_eq!(jpeg.pixel_size(), Some((9, 7)));
        assert!(Picture::from_bytes(b"hello".to_vec(), Some("txt")).is_none());
        assert_eq!(
            Picture::from_bytes(b"<svg/>".to_vec(), Some("SVG")).map(|p| p.format),
            Some(PictureFormat::Svg)
        );
    }

    #[test]
    fn drawings_are_added_named_reordered_and_removed() {
        let mut book = Book::new();
        let a = book
            .add_drawing(S, two_cell((1, 1), (3, 4)), picture(), None)
            .unwrap();
        let b = book
            .add_drawing(S, two_cell((2, 2), (4, 5)), picture(), Some("alt".into()))
            .unwrap();
        assert_ne!(a, b);
        let names: Vec<&str> = book.drawings(S).map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Picture 1", "Picture 2"]);

        assert!(book.reorder_drawing(S, b, false));
        let order: Vec<DrawingId> = book.drawings(S).map(|d| d.id).collect();
        assert_eq!(order, [b, a]);

        let before = book.drawing_snapshot();
        assert!(book.remove_drawing(S, a).is_some());
        assert!(book.drawing(S, a).is_none());
        book.restore_drawings(before);
        assert!(book.drawing(S, a).is_some());
        // A freed name is used again.
        book.remove_drawing(S, a);
        book.add_drawing(S, two_cell((0, 0), (1, 1)), picture(), None);
        assert!(book.drawings(S).any(|d| d.name == "Picture 1"));
    }

    /// A book whose sheet `Data` holds the data Excel was asked about,
    /// months in A2:A5 and two series in B and C, with a column chart of
    /// A1:C5 on it. With `by_rows` its first series reads along row 2
    /// instead, as Excel's chart of the same cells by rows does.
    fn charted(by_rows: bool) -> (Book, DrawingId) {
        use crate::chart::ChartType;
        let mut book = Book::new();
        book.rename_sheet(S, "Data").unwrap();
        let rows = [
            ["Month", "North", "South"],
            ["Jan", "1", "5"],
            ["Feb", "2", "6"],
            ["Mar", "3", "7"],
            ["Apr", "4", "8"],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                book.set_input(S, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        book.set_input(S, at("F1"), "99").unwrap();
        let range = CellRange::new(at("A1"), at("C5"));
        let mut chart = book.chart_from_range(S, range, ChartType::Column).unwrap();
        if by_rows {
            let first = &mut chart.plots[0].series[0];
            for (source, formula) in [
                (&mut first.name, "Data!$A$2"),
                (&mut first.categories, "Data!$B$1:$C$1"),
                (&mut first.values, "Data!$B$2:$C$2"),
            ] {
                source.as_mut().unwrap().formula = Some(formula.into());
            }
        }
        let anchor = two_cell((6, 0), (12, 8));
        let id = book
            .add_drawing(S, anchor, DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        (book, id)
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn chart_of(book: &Book, sheet: SheetId, id: DrawingId) -> Arc<Chart> {
        match &book.drawing(sheet, id).unwrap().kind {
            DrawingKind::Chart(chart) => chart.clone(),
            _ => unreachable!(),
        }
    }

    /// Each series' name, categories and values, as Excel's `SERIES`
    /// formula lists them.
    fn series(book: &Book, sheet: SheetId, id: DrawingId) -> Vec<String> {
        chart_of(book, sheet, id)
            .all_series()
            .map(|s| {
                [&s.name, &s.categories, &s.values]
                    .map(|s| {
                        s.as_ref()
                            .and_then(|s| s.formula.clone())
                            .unwrap_or_default()
                    })
                    .join(",")
            })
            .collect()
    }

    const SERIES: [&str; 2] = [
        "Data!$B$1,Data!$A$2:$A$5,Data!$B$2:$B$5",
        "Data!$C$1,Data!$A$2:$A$5,Data!$C$2:$C$5",
    ];

    /// What Excel 365 for Windows did to the same chart's `SERIES`
    /// formulas, cut by cut (`Range.Cut Destination`, as a drag does).
    #[test]
    fn chart_ranges_follow_cut_cells_as_in_excel() {
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        let cut = |source: CellRange, to: &str| {
            let (mut book, id) = charted(false);
            book.move_chart_ranges(S, source, S, at(to));
            series(&book, S, id)
        };
        assert_eq!(
            cut(range("B1", "B5"), "E1"),
            ["Data!$E$1,Data!$A$2:$A$5,Data!$E$2:$E$5", SERIES[1]]
        );
        // A range cut in part stays.
        assert_eq!(cut(range("B2", "B3"), "E2"), SERIES);
        assert_eq!(
            cut(range("B2", "B5"), "E2"),
            ["Data!$B$1,Data!$A$2:$A$5,Data!$E$2:$E$5", SERIES[1]]
        );
        assert_eq!(
            cut(range("A1", "C5"), "A10"),
            [
                "Data!$B$10,Data!$A$11:$A$14,Data!$B$11:$B$14",
                "Data!$C$10,Data!$A$11:$A$14,Data!$C$11:$C$14"
            ]
        );
        // Onto cells of its own.
        assert_eq!(
            cut(range("B1", "B5"), "B2"),
            ["Data!$B$2,Data!$A$2:$A$5,Data!$B$3:$B$6", SERIES[1]]
        );
        // Pasting over all the cells a range reads loses it; over some of
        // them, it stays.
        assert_eq!(cut(range("F1", "F1"), "B3"), SERIES);
        assert_eq!(
            cut(range("F1", "F1"), "B1"),
            ["Data!#REF!,Data!$A$2:$A$5,Data!$B$2:$B$5", SERIES[1]]
        );
        assert_eq!(
            cut(range("E1", "E5"), "B1"),
            ["Data!#REF!,Data!$A$2:$A$5,Data!#REF!", SERIES[1]]
        );
        // Onto another sheet, the chart stays and reads them there.
        let (mut book, id) = charted(false);
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.move_chart_ranges(S, range("B1", "B5"), other, at("A1"));
        assert_eq!(
            series(&book, S, id),
            ["Other!$A$1,Data!$A$2:$A$5,Other!$A$2:$A$5", SERIES[1]]
        );
    }

    /// A range that is gone holds what Excel caches for it: `#REF!` for a
    /// name, the number 1 for values, nothing for categories.
    #[test]
    fn a_lost_chart_range_holds_what_excel_caches_for_it() {
        use crate::chart::Datum;
        let (mut book, id) = charted(false);
        let empty = |col: &str| CellRange::new(at(&format!("{col}1")), at(&format!("{col}5")));
        book.move_chart_ranges(S, empty("E"), S, at("B1"));
        book.move_chart_ranges(S, empty("G"), S, at("A1"));
        let chart = chart_of(&book, S, id);
        let first = chart.all_series().next().unwrap();
        assert_eq!(
            first.name.as_ref().unwrap().cached,
            [Some(Datum::Text("#REF!".into()))]
        );
        assert!(first.categories.as_ref().unwrap().cached.is_empty());
        let values = first.values.as_ref().unwrap();
        assert_eq!(values.cached, [Some(Datum::Number(1.))]);
        // Which is what the chart draws, as Excel does.
        let (points, _) = book.chart_source(S, values, true);
        assert_eq!(points, [(Some(1.), "1".to_owned())]);
    }

    /// What Excel 365 for Windows did to the same chart's `SERIES`
    /// formulas on Insert and Delete Cells (`Range.Insert` and
    /// `Range.Delete` with a shift).
    #[test]
    fn chart_ranges_follow_inserted_and_deleted_cells_as_in_excel() {
        let shift = |by_rows: bool, edit: LineEdit, lanes: (u32, u32)| {
            let (mut book, id) = charted(by_rows);
            book.shift_cells_in_charts(S, &edit, lanes);
            series(&book, S, id)
        };
        let (b, c) = (1, 2);
        let down = |row, n| LineEdit::insert(Axis::Rows, row, n);
        let up = |row, n| LineEdit::delete(Axis::Rows, row, n);
        // Insert B3, shifting down: B2:B5 grows.
        assert_eq!(
            shift(false, down(2, 1), (b, b)),
            ["Data!$B$1,Data!$A$2:$A$5,Data!$B$2:$B$6", SERIES[1]]
        );
        assert_eq!(
            shift(false, down(1, 1), (b, b)),
            ["Data!$B$1,Data!$A$2:$A$5,Data!$B$3:$B$6", SERIES[1]]
        );
        assert_eq!(shift(false, down(5, 1), (b, b)), SERIES);
        assert_eq!(
            shift(false, down(0, 1), (b, c)),
            [
                "Data!$B$2,Data!$A$2:$A$5,Data!$B$3:$B$6",
                "Data!$C$2,Data!$A$2:$A$5,Data!$C$3:$C$6"
            ]
        );
        // Insert B1:B5, shifting right.
        assert_eq!(
            shift(false, LineEdit::insert(Axis::Cols, b, 1), (0, 4)),
            [
                "Data!$C$1,Data!$A$2:$A$5,Data!$C$2:$C$5",
                "Data!$D$1,Data!$A$2:$A$5,Data!$D$2:$D$5"
            ]
        );
        // B3:B4 only: the series' cells move in part, so it stays.
        assert_eq!(
            shift(false, LineEdit::insert(Axis::Cols, b, 1), (2, 3)),
            SERIES
        );
        assert_eq!(
            shift(false, up(2, 1), (b, b)),
            ["Data!$B$1,Data!$A$2:$A$5,Data!$B$2:$B$4", SERIES[1]]
        );
        assert_eq!(
            shift(false, up(4, 1), (b, b)),
            ["Data!$B$1,Data!$A$2:$A$5,Data!$B$2:$B$4", SERIES[1]]
        );
        assert_eq!(
            shift(false, up(1, 4), (b, b)),
            ["Data!$B$1,Data!$A$2:$A$5,Data!#REF!", SERIES[1]]
        );
        // A series along a row moves only with cells across all of it.
        let first = |edit, lanes| shift(true, edit, lanes)[0].clone();
        assert_eq!(
            first(LineEdit::insert(Axis::Rows, 2, 1), (c, c)),
            "Data!$A$2,Data!$B$1:$C$1,Data!$B$2:$C$2"
        );
        assert_eq!(
            first(LineEdit::insert(Axis::Rows, 1, 1), (b, c)),
            "Data!$A$2,Data!$B$1:$C$1,Data!$B$3:$C$3"
        );
        assert_eq!(
            first(LineEdit::insert(Axis::Cols, c, 1), (1, 1)),
            "Data!$A$2,Data!$B$1:$C$1,Data!$B$2:$D$2"
        );
        assert_eq!(
            first(LineEdit::delete(Axis::Cols, c, 1), (1, 1)),
            "Data!$A$2,Data!$B$1:$C$1,Data!$B$2:$B$2"
        );
    }

    /// Excel writes `Data!#REF!` in the part for rows deleted under a
    /// chart's range, keeping the sheet.
    #[test]
    fn deleted_rows_leave_a_chart_range_naming_its_sheet() {
        let (mut book, id) = charted(false);
        book.edit_lines(S, LineEdit::delete(Axis::Rows, 1, 4))
            .unwrap();
        assert_eq!(
            series(&book, S, id),
            [
                "Data!$B$1,Data!#REF!,Data!#REF!",
                "Data!$C$1,Data!#REF!,Data!#REF!"
            ]
        );
    }

    /// Excel writes `#REF!` for every range on a deleted sheet; putting
    /// the sheet back (undo) gives the charts their ranges back.
    #[test]
    fn a_deleted_sheets_chart_ranges_become_ref_errors_and_come_back_with_it() {
        let (mut book, id) = charted(false);
        let charts = book.add_sheet(Some("Charts"), None).unwrap();
        let chart = (*chart_of(&book, S, id)).clone();
        let anchor = two_cell((0, 0), (5, 5));
        let there = book
            .add_drawing(charts, anchor, DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        let removed = book.take_sheet(S).unwrap();
        assert_eq!(series(&book, charts, there), ["#REF!,#REF!,#REF!"; 2]);
        book.restore_sheet(removed);
        assert_eq!(series(&book, charts, there), SERIES);
        assert_eq!(series(&book, S, id), SERIES);
    }

    #[test]
    fn drawings_move_with_rows_and_columns() {
        let mut book = Book::new();
        let id = book
            .add_drawing(S, two_cell((2, 3), (4, 6)), picture(), None)
            .unwrap();
        let ends = |book: &Book| match book.drawing(S, id).unwrap().anchor {
            Anchor::TwoCell { from, to, .. } => ((from.col, from.row), (to.col, to.row)),
            _ => unreachable!(),
        };
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(ends(&book), ((2, 5), (4, 8)));
        // Inserting inside stretches it.
        book.edit_lines(S, LineEdit::insert(Axis::Cols, 3, 1))
            .unwrap();
        assert_eq!(ends(&book), ((2, 5), (5, 8)));
        // Deleting the rows it starts in pulls its top to the cut.
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 4, 3))
            .unwrap();
        assert_eq!(ends(&book), ((2, 4), (5, 5)));
        book.undo_lines(undo);
        assert_eq!(ends(&book), ((2, 5), (5, 8)));
        // Deleting all of it leaves it collapsed, not gone.
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 1, 6))
            .unwrap();
        assert_eq!(ends(&book), ((1, 5), (1, 8)));
        assert!(matches!(
            book.drawing(S, id).unwrap().anchor,
            Anchor::TwoCell { from, to, .. } if (to.col, to.col_off) >= (from.col, from.col_off)
        ));
    }

    #[test]
    fn a_copied_sheet_takes_its_drawings_along_and_its_charts_read_the_copy() {
        use crate::chart::ChartType;
        use crate::{CellRange, CellRef};
        let mut book = Book::new();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        for (cell, text) in [("A1", "x"), ("B1", "y"), ("A2", "1"), ("B2", "2")] {
            book.set_input(S, cell.parse().unwrap(), text).unwrap();
            book.set_input(other, cell.parse().unwrap(), text).unwrap();
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 1));
        let own = book.chart_from_range(S, range, ChartType::Column).unwrap();
        let elsewhere = book
            .chart_from_range(other, range, ChartType::Line)
            .unwrap();
        let anchor = two_cell((1, 1), (3, 4));
        let loaded = |name: &str, kind: DrawingKind, xml: &str| LoadedDrawing {
            name: name.into(),
            description: None,
            anchor,
            kind,
            hidden: false,
            xml: xml.into(),
        };
        book.load_drawings(
            S,
            vec![
                loaded("Picture 1", picture(), "<a/>"),
                loaded("Shape 2", DrawingKind::Other("sp".into()), "<b/>"),
                loaded("Chart 3", DrawingKind::Chart(Arc::new(own)), "<c/>"),
                loaded("Chart 4", DrawingKind::Chart(Arc::new(elsewhere)), "<d/>"),
            ],
        );
        book.set_file_sheet_id(S, Some(7));
        let copy = book.duplicate_sheet(S).unwrap();
        assert_eq!(book.sheet_name(copy), "Sheet1 (2)");
        assert_eq!(book.drawings_file_sheet(copy), Some(7));
        assert_eq!(book.file_sheet_id(copy), None);
        let copied: Vec<&Drawing> = book.drawings(copy).collect();
        assert_eq!(copied.len(), 4, "pictures, shapes and charts all go along");
        assert!(copied.iter().all(|d| d.source.is_some()));
        let formulas = |d: &Drawing| match &d.kind {
            DrawingKind::Chart(chart) => chart
                .all_series()
                .flat_map(|s| [&s.name, &s.categories, &s.values])
                .filter_map(|s| s.as_ref()?.formula.clone())
                .collect::<Vec<_>>(),
            _ => unreachable!(),
        };
        let own = formulas(copied[2]);
        assert!(!own.is_empty());
        assert!(
            own.iter().all(|f| f.starts_with("'Sheet1 (2)'!")),
            "{own:?}"
        );
        let elsewhere = formulas(copied[3]);
        assert!(
            elsewhere.iter().all(|f| f.starts_with("Other!")),
            "{elsewhere:?}"
        );
        // The original's charts still read the original.
        let first = book.drawings(S).nth(2).unwrap();
        assert!(formulas(first).iter().all(|f| f.starts_with("Sheet1!")));
        // A copy of the copy reads from the same drawing part.
        let again = book.duplicate_sheet(copy).unwrap();
        assert_eq!(book.drawings_file_sheet(again), Some(7));
        assert_eq!(book.drawings_file_sheet(other), None);
    }

    #[test]
    fn a_sample_of_a_chart_has_some_of_each_plot() {
        use crate::chart::ChartType;

        let mut book = Book::new();
        for row in 0..100 {
            for col in 0..60 {
                let at = CellRef::new(row, col);
                book.set_input(S, at, "2").unwrap();
            }
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(99, 59));
        let mut chart = book.chart_from_range(S, range, ChartType::Column).unwrap();
        let lines = book.chart_from_range(S, range, ChartType::Line).unwrap();
        chart.plots.extend(lines.plots);
        let few = book.chart_sample(S, &chart, 24, 10);
        assert_eq!(few.plots.len(), 2);
        for plot in &few.plots {
            assert_eq!(plot.series.len(), 12);
            for series in &plot.series {
                let values = series.values.as_ref().unwrap();
                assert_eq!((values.cached.len(), &values.formula), (10, &None));
            }
        }
        // Where there is less, it is the whole chart.
        let whole = book.chart_sample(S, &chart, 1000, 1000);
        assert_eq!(whole, book.chart_alone(S, &chart));
        assert!(whole.plots[0].series.len() > 24);
    }
}
