//! Shapes: the drawings DrawingML describes by an outline, a fill, a line
//! and text, alone or in groups. A shape is kept as its file has it, its
//! colours by their names in the theme, and drawn as a list of marks
//! ([`Object::draw`]) that the window and the PDF paint alike.

pub mod adjust;
pub mod color;
pub mod effect;
pub mod gallery;
pub mod geometry;
mod letters;
pub mod line;
pub mod mark;
pub mod pattern;
pub mod text;
pub mod warp;

use std::sync::Arc;

use crate::print::Measure;
use crate::{Picture, PictureFormat};
use adjust::PictureEffect;
use color::{Rgba, ShapeColor};
use effect::{Effects, Tone};
use geometry::{Geometry, PathFill};
use line::{Compound, Head, Pen, preset_dash};
use mark::{Affine, Cap, Join, Mark, Paint, Point, Spread};
use text::TextBody;

/// EMU to the pixel.
const EMU: f64 = 9525.;

/// How a shape's inside is painted.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Fill {
    #[default]
    None,
    Solid(ShapeColor),
    Gradient(Gradient),
    Picture(PictureFill),
    Pattern {
        name: String,
        ink: ShapeColor,
        ground: ShapeColor,
    },
    /// The fill of the group the shape is in.
    Group,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Places from 0 to 1, in order.
    pub stops: Vec<(f64, ShapeColor)>,
    pub way: GradientWay,
    /// Whether it turns with the shape.
    pub turns: bool,
}

/// The rectangles are left, top, right and bottom, as shares of the box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientWay {
    /// In degrees clockwise from left to right; scaled, the angle is that
    /// of a square stretched to the shape.
    Linear {
        angle: f64,
        scaled: bool,
    },
    Rect([f64; 4]),
    Circle([f64; 4]),
    /// Along the shape's own outline, which is drawn as a rectangle's.
    Outline([f64; 4]),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PictureFill {
    pub picture: Arc<Picture>,
    /// What the shape's element names the image by, in the file or among
    /// what the shape carries.
    pub rel: Arc<str>,
    /// The part of the image used: what is cut off at the left, top, right
    /// and bottom, as shares of it.
    pub crop: [f64; 4],
    pub lay: PictureLay,
    pub alpha: f32,
    /// What its colours are put through, in order.
    pub tones: Vec<Tone>,
    /// What `picture` was made with, from the image the file keeps beside
    /// it: it is in `picture` already.
    pub effects: Vec<PictureEffect>,
}

impl PictureFill {
    /// All of `picture`, as it is.
    pub fn whole(picture: Arc<Picture>, rel: &str) -> Self {
        Self {
            picture,
            rel: rel.into(),
            crop: [0.; 4],
            lay: PictureLay::Stretch([0.; 4]),
            alpha: 1.,
            tones: Vec::new(),
            effects: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PictureLay {
    /// Over the whole shape but for these shares at its sides.
    Stretch([f64; 4]),
    /// Again and again, from a point in EMU, at shares of its size.
    Tile {
        offset: (f64, f64),
        scale: (f64, f64),
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Dash {
    /// By the name DrawingML gives it.
    Preset(String),
    /// Dashes and gaps in turn, in widths of the line.
    Custom(Vec<f64>),
}

/// A shape's line as far as something says how it is: what is not said is
/// taken from the theme's style the shape names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineLook {
    /// In EMU.
    pub width: Option<f64>,
    pub fill: Option<Fill>,
    pub dash: Option<Dash>,
    pub cap: Option<Cap>,
    pub join: Option<Join>,
    pub compound: Option<Compound>,
    pub start: Option<Head>,
    pub end: Option<Head>,
}

/// Which of the theme's looks a shape takes, and in what colours, where it
/// says nothing itself. Zero is none of them.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeStyle {
    pub line: (usize, ShapeColor),
    /// From 1001 on, the background fills.
    pub fill: (usize, ShapeColor),
    /// Whether text is in the theme's heading font.
    pub heading: bool,
    pub text: Option<ShapeColor>,
}

/// The parts of a theme only shapes read: its fonts, and the lines and
/// fills its styles are numbered by.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeTheme {
    pub major: String,
    pub minor: String,
    pub lines: Vec<LineLook>,
    pub fills: Vec<Fill>,
    pub backgrounds: Vec<Fill>,
}

impl ShapeTheme {
    /// Takes the lines and fills of a theme's effects, those there are.
    pub fn take(&mut self, looks: crate::EffectLooks) {
        let crate::EffectLooks {
            lines,
            fills,
            backgrounds,
        } = looks;
        if !lines.is_empty() {
            self.lines = lines;
        }
        if !fills.is_empty() {
            self.fills = fills;
        }
        if !backgrounds.is_empty() {
            self.backgrounds = backgrounds;
        }
    }
}

impl Default for ShapeTheme {
    /// The Office theme's, plainly: solid fills, and lines of 1, 1.5 and 2
    /// points.
    fn default() -> Self {
        let asked = || {
            Fill::Solid(ShapeColor {
                base: color::ColorBase::Asked,
                changes: Vec::new(),
            })
        };
        let line = |width: f64| LineLook {
            width: Some(width),
            fill: Some(asked()),
            join: Some(Join::Miter),
            ..LineLook::default()
        };
        Self {
            major: "Aptos Display".to_owned(),
            minor: "Aptos Narrow".to_owned(),
            lines: vec![line(12_700.), line(19_050.), line(25_400.)],
            fills: vec![asked(), asked(), asked()],
            backgrounds: vec![asked(), asked(), asked()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shape {
    pub geometry: Geometry,
    /// The style decides when there is none.
    pub fill: Option<Fill>,
    pub line: LineLook,
    pub style: Option<ShapeStyle>,
    pub text: Option<TextBody>,
    /// The formula of the cell whose text it shows instead of its own; for
    /// a linked picture that of the cells it is a picture of.
    pub link: Option<String>,
    pub effects: Effects,
    /// Set for a picture, whose fill is its image: what is behind the
    /// image, if anything is. Its line lies around it, where a shape's
    /// lies on its edge.
    pub behind: Option<Fill>,
    pub is_picture: bool,
    /// Whether it was made as a text box, which only its name tells from a
    /// rectangle otherwise.
    pub is_text_box: bool,
    /// Degrees clockwise the camera of its 3-D look turns it by, which
    /// its box says nothing of.
    pub tilt: f64,
}

/// Where an object is in the plane it is in, in EMU, before it is flipped
/// and then turned about its middle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Degrees clockwise.
    pub turn: f64,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Place {
    /// Whether it lies closer to its side than upright, so that what is
    /// said of its width on the sheet is said of its height: from 45
    /// degrees up to 135, and opposite.
    pub fn is_sideways(&self) -> bool {
        (45. ..135.).contains(&self.turn.rem_euclid(180.))
    }
}

/// A shape, a picture in a group, or a group of objects.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub name: String,
    /// Alternative text. That of a drawing itself is the drawing's.
    pub description: Option<String>,
    pub hidden: bool,
    pub place: Place,
    pub kind: ObjectKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectKind {
    Shape(Box<Shape>),
    Group {
        /// The left, top, width and height of the plane its members are
        /// placed in, which is stretched to the group.
        space: [f64; 4],
        fill: Option<Fill>,
        members: Vec<Object>,
    },
    /// A member zcel does not draw, by its element's name in the file.
    Unknown(Box<str>),
}

/// What shapes are drawn with.
pub struct Scene<'a> {
    pub measure: &'a dyn Measure,
    pub theme: &'a ShapeTheme,
    /// The theme's colours in the order files number them.
    pub colors: &'a [u32],
    /// The text of the cell a formula names, for shapes linked to one.
    pub linked: &'a dyn Fn(&str) -> Option<String>,
    /// Where the equations of the text drawn are noted, for a caret in
    /// one; nothing is noted when nobody asks.
    pub equations: Option<&'a std::cell::RefCell<Vec<text::PlacedEquation>>>,
}

/// What the text of one shape is drawn with.
struct Look<'a> {
    measure: &'a dyn Measure,
    colors: &'a [u32],
    major: &'a str,
    minor: &'a str,
    /// The font of text that names none.
    family: Option<&'a str>,
    /// The colour of text that has none.
    text: Rgba,
    equations: Option<&'a std::cell::RefCell<Vec<text::PlacedEquation>>>,
}

impl Look<'_> {
    fn family(&self, name: Option<&str>) -> String {
        match name.or(self.family) {
            Some(name) if name.starts_with("+mj") => self.major,
            None => self.minor,
            Some(name) if name.starts_with("+mn") => self.minor,
            Some(name) => name,
        }
        .to_owned()
    }
}

impl Object {
    /// `picture` with nothing done to it.
    pub fn of_picture(picture: Arc<Picture>) -> Self {
        Self {
            name: String::new(),
            description: None,
            hidden: false,
            place: Place::default(),
            kind: ObjectKind::Shape(Box::new(Shape {
                geometry: Geometry::preset("rect"),
                fill: Some(Fill::Picture(PictureFill::whole(picture, "rId1"))),
                is_picture: true,
                ..Shape::default()
            })),
        }
    }

    /// The shape it is, unless it is a group.
    pub fn shape(&self) -> Option<&Shape> {
        match &self.kind {
            ObjectKind::Shape(shape) => Some(shape),
            _ => None,
        }
    }

    /// The image a picture shows, and how.
    pub fn picture(&self) -> Option<&PictureFill> {
        match self.shape()? {
            Shape {
                is_picture: true,
                fill: Some(Fill::Picture(fill)),
                ..
            } => Some(fill),
            _ => None,
        }
    }

    /// The image of a picture that is drawn as its image alone: not
    /// cropped, turned or changed in any way.
    pub fn plain_picture(&self) -> Option<&Arc<Picture>> {
        let (shape, fill) = (self.shape()?, self.picture()?);
        let place = &self.place;
        let plain = fill.crop == [0.; 4]
            && fill.lay == PictureLay::Stretch([0.; 4])
            && fill.alpha >= 1.
            && fill.tones.is_empty()
            && place.turn == 0.
            && !place.flip_h
            && !place.flip_v
            && shape.tilt == 0.
            && shape.geometry.is_rect()
            && matches!(shape.behind, None | Some(Fill::None))
            && matches!(shape.line.fill, None | Some(Fill::None))
            && shape.style.is_none()
            && shape.effects.is_none();
        // What only the window can draw it draws as it is; a metafile it
        // has no way to draw.
        let format = fill.picture.format;
        let outright = !format.is_metafile() && (plain || format == PictureFormat::Svg);
        outright.then_some(&fill.picture)
    }

    /// The marks that draw the object in a box `w` by `h` pixels, from the
    /// box's top-left corner. They can reach outside of it.
    pub fn draw(&self, (w, h): (f64, f64), scene: &Scene<'_>) -> Vec<Mark> {
        let mut out = Vec::new();
        // The box is around the object turned to the nearest quarter.
        let size = if self.place.is_sideways() {
            (h, w)
        } else {
            (w, h)
        };
        self.draw_at(
            (w / 2., h / 2.),
            size,
            Affine::IDENTITY,
            None,
            scene,
            &mut out,
        );
        out
    }

    /// A diagram, a group whose members are placed in EMU from the corner
    /// of its box, for a box of `size` pixels: as large as they say, or
    /// smaller where they would reach out of the box.
    ///
    /// Excel gives a diagram's text a size its longest word fits its place
    /// in. A font that stands in for one this computer lacks can be wider,
    /// so all of the text is made smaller until the words fit again.
    pub fn in_box(&self, size: (f64, f64), scene: &Scene<'_>) -> Self {
        let over = self.over_box(size);
        let mut out = self.clone();
        let ObjectKind::Group { space, members, .. } = &mut out.kind else {
            return out;
        };
        let (w, h) = (size.0 * EMU, size.1 * EMU);
        *space = [0., 0., w * over, h * over];

        let mut share: f64 = 1.;
        for member in members.iter() {
            member.visit(&mut |o| {
                if let ObjectKind::Shape(shape) = &o.kind {
                    share = share.min(shape.words_fit(o.place.w / over, scene));
                }
            });
        }
        if share < 1. {
            members.iter_mut().for_each(|m| m.scale_text(share));
        }
        out
    }

    /// How many times too large a diagram's shapes are for a box of `size`
    /// pixels, by which [`Self::in_box`] makes them smaller; 1 where they
    /// fit.
    fn over_box(&self, size: (f64, f64)) -> f64 {
        let ObjectKind::Group { members, .. } = &self.kind else {
            return 1.;
        };
        let far = |end: &dyn Fn(&Place) -> f64| {
            let ends = members.iter().map(|m| end(&m.place));
            ends.fold(0., f64::max)
        };
        let (w, h) = (size.0 * EMU, size.1 * EMU);
        let over = (far(&|p| p.x + p.w) / w.max(1.)).max(far(&|p| p.y + p.h) / h.max(1.));
        // Rounding to the pixels of the cells is no reason to shrink.
        if over > 1.02 { over } else { 1. }
    }

    /// Where a diagram's shapes are drawn in a box of `size` pixels, in
    /// their order: left, top, width and height, as they are unturned.
    pub fn places_in_box(&self, size: (f64, f64)) -> Vec<[f64; 4]> {
        let ObjectKind::Group { members, .. } = &self.kind else {
            return Vec::new();
        };
        let by = 1. / (EMU * self.over_box(size));
        let place = |m: &Self| [m.place.x, m.place.y, m.place.w, m.place.h].map(|v| v * by);
        members.iter().map(place).collect()
    }

    fn scale_text(&mut self, by: f64) {
        match &mut self.kind {
            ObjectKind::Shape(shape) => {
                if let Some(text) = &mut shape.text {
                    text.font_scale *= by;
                }
            }
            ObjectKind::Group { members, .. } => {
                members.iter_mut().for_each(|m| m.scale_text(by));
            }
            ObjectKind::Unknown(_) => {}
        }
    }

    /// Whether anything of it is drawn, in it or its members.
    pub fn is_drawn(&self) -> bool {
        !self.hidden
            && match &self.kind {
                ObjectKind::Shape(_) => true,
                ObjectKind::Group { members, .. } => members.iter().any(Self::is_drawn),
                ObjectKind::Unknown(_) => false,
            }
    }

    /// The same object with the formulas that link its shapes to cells put
    /// through `rewrite`, or `None` when none of them changes.
    pub fn with_links(&self, rewrite: &dyn Fn(&str) -> String) -> Option<Self> {
        let mut out = self.clone();
        out.rewrite_links(rewrite).then_some(out)
    }

    /// Whether any shape in it shows the text of a cell.
    pub fn is_linked(&self) -> bool {
        let mut linked = false;
        self.visit(&mut |o| {
            linked |= matches!(&o.kind, ObjectKind::Shape(shape) if shape.link.is_some());
        });
        linked
    }

    /// The object with no shape in it linked to a cell, each showing what
    /// `text` gives for its link; `None` when none is.
    pub fn unlinked(&self, text: &dyn Fn(&str) -> String) -> Option<Self> {
        fn unlink(object: &mut Object, text: &dyn Fn(&str) -> String) -> bool {
            match &mut object.kind {
                ObjectKind::Shape(shape) => shape.link.take().is_some_and(|link| {
                    let body = shape.text.clone().unwrap_or_default();
                    shape.text = Some(body.with_text(&text(&link)));
                    true
                }),
                ObjectKind::Group { members, .. } => {
                    let mut any = false;
                    for member in members {
                        any |= unlink(member, text);
                    }
                    any
                }
                ObjectKind::Unknown(_) => false,
            }
        }
        let mut out = self.clone();
        unlink(&mut out, text).then_some(out)
    }

    fn rewrite_links(&mut self, rewrite: &dyn Fn(&str) -> String) -> bool {
        match &mut self.kind {
            ObjectKind::Shape(shape) => shape.link.as_mut().is_some_and(|link| {
                let new = rewrite(link);
                let changed = new != *link;
                *link = new;
                changed
            }),
            ObjectKind::Group { members, .. } => {
                let mut changed = false;
                for member in members {
                    changed |= member.rewrite_links(rewrite);
                }
                changed
            }
            ObjectKind::Unknown(_) => false,
        }
    }

    /// Every object in it, itself first.
    pub fn visit<'a>(&'a self, see: &mut dyn FnMut(&'a Object)) {
        see(self);
        if let ObjectKind::Group { members, .. } = &self.kind {
            members.iter().for_each(|m| m.visit(see));
        }
    }

    /// Draws it `size` pixels big about `center`, `outer` taking the plane
    /// it is in to where that shows.
    fn draw_at(
        &self,
        center: Point,
        (w, h): (f64, f64),
        outer: Affine,
        group: Option<&(Paint, Option<Fill>)>,
        scene: &Scene<'_>,
        out: &mut Vec<Mark>,
    ) {
        if self.hidden {
            return;
        }
        let sign = |flip| if flip { -1. } else { 1. };
        let plane = Affine::translate(-w / 2., -h / 2.)
            .then(Affine::scale(
                sign(self.place.flip_h),
                sign(self.place.flip_v),
            ))
            .then(Affine::rotate(self.place.turn))
            .then(Affine::translate(center.0, center.1))
            .then(outer);
        match &self.kind {
            ObjectKind::Shape(shape) => shape.draw((w, h), plane, group, scene, out),
            ObjectKind::Group {
                space,
                fill,
                members,
            } => {
                let [x, y, sw, sh] = *space;
                let scale = |of: f64, own: f64| if own > 0. { of / own } else { 1. / EMU };
                let (sx, sy) = (scale(w, sw), scale(h, sh));
                // Members that take the group's fill share it as one.
                let own = match fill {
                    Some(Fill::Group) | None => None,
                    Some(fill) => paint(fill, (w, h), plane, scene.colors, Rgba::CLEAR, None)
                        .map(|p| (p, Some(fill.clone()))),
                };
                let group = own.as_ref().or(group);
                for member in members {
                    let p = &member.place;
                    // A member on its side is stretched the other way.
                    let (mx, my) = if p.is_sideways() { (sy, sx) } else { (sx, sy) };
                    let center = ((p.x + p.w / 2. - x) * sx, (p.y + p.h / 2. - y) * sy);
                    member.draw_at(center, (p.w * mx, p.h * my), plane, group, scene, out);
                }
            }
            ObjectKind::Unknown(_) => {}
        }
    }
}

impl Object {
    /// The size in pixels a shape of `size` has when it is made to fit its
    /// text (Resize shape to fit text): as high as its lines, or as wide
    /// where they run down; as wide too where they do not wrap. `None` for
    /// anything whose text does not make its size, as a text with a
    /// transform does not: that fills the size there is.
    pub fn grown(&self, (w, h): (f64, f64), scene: &Scene<'_>) -> Option<(f64, f64)> {
        let ObjectKind::Shape(shape) = &self.kind else {
            return None;
        };
        let body = shape
            .text
            .as_ref()
            .filter(|b| b.fit == text::TextFit::Grow && b.warp.is_none())?;
        let outline = shape.geometry.outline(w * EMU, h * EMU);
        let [l, t, r, b] = outline.text.map(|v| v / EMU);
        let (room_w, room_h) = ((r - l).max(1.), (b - t).max(1.));
        let look = shape.look(scene);
        let down = matches!(body.way, text::TextWay::Down | text::TextWay::Up);
        let (need_w, need_h) = match down {
            false => text::needed(body, room_w, &look),
            true => {
                let (along, across) = text::needed(body, room_h, &look);
                (across, along)
            }
        };
        // Text has the same share of a form at any size.
        let (all_w, all_h) = (need_w * w / room_w, need_h * h / room_h);
        Some(match (down, body.wrap) {
            (false, true) => (w, all_h),
            (true, true) => (all_w, h),
            (_, false) => (all_w, all_h),
        })
    }
}

impl Shape {
    /// The marks of a shape `size` pixels large that is in no group.
    pub(crate) fn marks(
        &self,
        size: (f64, f64),
        plane: Affine,
        scene: &Scene<'_>,
        out: &mut Vec<Mark>,
    ) {
        self.draw(size, plane, None, scene, out);
    }

    fn draw(
        &self,
        (w, h): (f64, f64),
        plane: Affine,
        group: Option<&(Paint, Option<Fill>)>,
        scene: &Scene<'_>,
        out: &mut Vec<Mark>,
    ) {
        let plane = match self.tilt {
            0. => plane,
            tilt => Affine::translate(-w / 2., -h / 2.)
                .then(Affine::rotate(tilt))
                .then(Affine::translate(w / 2., h / 2.))
                .then(plane),
        };
        // With effects, what is drawn so far stays out of them.
        let mut before = Vec::new();
        if !self.effects.is_none() {
            std::mem::swap(&mut before, out);
        }
        // Guides may count in EMU, so the outline is worked out in them.
        let outline = self.geometry.outline(w * EMU, h * EMU);
        let from_emu = Affine::scale(1. / EMU, 1. / EMU).then(plane);
        let style = self.style.as_ref();
        let resolve = |c: &ShapeColor| c.resolve(scene.colors, Rgba::BLACK);

        let (fill, asked) = match (&self.fill, style) {
            (Some(fill), _) => (Some(fill), Rgba::BLACK),
            (None, Some(style)) => {
                let (index, color) = &style.fill;
                let (list, index) = if *index > 1000 {
                    (&scene.theme.backgrounds, index - 1000)
                } else {
                    (&scene.theme.fills, *index)
                };
                (from_one(list, index), resolve(color))
            }
            (None, None) => (None, Rgba::BLACK),
        };
        let inside =
            fill.and_then(|f| paint(f, (w, h), plane, scene.colors, asked, group.map(|g| &g.0)));
        let pen = self.pen((w, h), plane, scene, group.map(|g| &g.0));

        if let Some(ground) = &self.behind
            && let Some(paint) = paint(ground, (w, h), plane, scene.colors, Rgba::BLACK, None)
                .filter(|p| !p.is_clear())
        {
            for path in outline.paths.iter().filter(|p| p.fill != PathFill::None) {
                out.push(Mark::Fill {
                    path: from_emu.path(&path.segments),
                    paint: paint.clone(),
                });
            }
        }
        // Excel fills every path before it draws the line of any.
        if let Some(paint) = inside.as_ref().filter(|p| !p.is_clear()) {
            for path in outline.paths.iter().filter(|p| p.fill != PathFill::None) {
                out.push(Mark::Fill {
                    path: from_emu.path(&path.segments),
                    paint: shaded(paint, path.fill),
                });
            }
        }
        if let Some(pen) = &pen {
            // A picture's line lies outside it, so that it covers nothing
            // of the image: the outline of a box larger by its width.
            let wide = if self.is_picture { pen.width } else { 0. };
            let around = (wide > 0.).then(|| {
                let outline = (self.geometry).outline((w + wide) * EMU, (h + wide) * EMU);
                let from_emu = Affine::scale(1. / EMU, 1. / EMU)
                    .then(Affine::translate(-wide / 2., -wide / 2.))
                    .then(plane);
                (outline, from_emu)
            });
            let (outline, from_emu) = around
                .as_ref()
                .map_or((&outline, &from_emu), |a| (&a.0, &a.1));
            for path in outline.paths.iter().filter(|p| p.stroke) {
                line::stroke(&from_emu.path(&path.segments), pen, out);
            }
        }
        if !self.effects.is_none() {
            let body = std::mem::replace(out, before);
            (self.effects).around(body, (w, h), None, plane, scene.colors, out);
        }

        let link = self.link.as_deref().filter(|_| !self.is_picture);
        let linked = link.and_then(|f| (scene.linked)(f));
        let body = match (&self.text, linked) {
            (body, Some(text)) => Some(std::borrow::Cow::Owned(
                body.clone().unwrap_or_default().with_text(&text),
            )),
            (Some(body), None) => Some(std::borrow::Cow::Borrowed(body)),
            (None, None) => None,
        };
        let Some(body) = body else { return };
        let look = self.look(scene);
        let mut rect = outline.text.map(|v| v / EMU);
        // Text is never mirrored. A flip across leaves it level, so the
        // rest of what the plane does is a turn.
        let mut level = plane;
        if plane.mirrors() {
            rect = [w - rect[2], rect[1], w - rect[0], rect[3]];
            level = Affine::translate(-w, 0.)
                .then(Affine::scale(-1., 1.))
                .then(plane);
        }
        if body.upright {
            let middle = ((rect[0] + rect[2]) / 2., (rect[1] + rect[3]) / 2.);
            let turn = level.b.atan2(level.a).to_degrees();
            let (x, y) = level.apply(middle);
            level = Affine::translate(x - middle.0, y - middle.1);
            if (45. ..135.).contains(&turn.rem_euclid(180.)) {
                let (hw, hh) = ((rect[2] - rect[0]) / 2., (rect[3] - rect[1]) / 2.);
                rect = [middle.0 - hh, middle.1 - hw, middle.0 + hh, middle.1 + hw];
            }
        }
        let text = text::draw(&body, rect, level, &look);
        // With nothing of the shape itself to be seen, it is the text its
        // shadow falls from.
        let bare = inside.is_none() && pen.is_none() && self.behind.is_none();
        let layered = text.iter().any(|m| matches!(m, Mark::Layer { .. }));
        if bare && !layered && !text.is_empty() && self.effects.shadow.is_some() {
            let shadow = Effects {
                shadow: self.effects.shadow.clone(),
                ..Effects::default()
            };
            shadow.around(text, (w, h), None, plane, scene.colors, out);
            return;
        }
        out.extend(text);
    }

    /// What its text is drawn with.
    fn look<'a>(&self, scene: &Scene<'a>) -> Look<'a> {
        let style = self.style.as_ref();
        let resolve = |c: &ShapeColor| c.resolve(scene.colors, Rgba::BLACK);
        Look {
            measure: scene.measure,
            colors: scene.colors,
            major: &scene.theme.major,
            minor: &scene.theme.minor,
            family: style.filter(|s| s.heading).map(|_| "+mj-lt"),
            text: style
                .and_then(|s| s.text.as_ref())
                .map_or_else(|| resolve(&ShapeColor::theme(1)), resolve),
            equations: scene.equations,
        }
    }

    /// The share of its size at which each word of its text fits between
    /// the sides of a shape `width` EMU wide; 1 when they all do.
    fn words_fit(&self, width: f64, scene: &Scene<'_>) -> f64 {
        let Some(body) = self.text.as_ref().filter(|b| b.wrap) else {
            return 1.;
        };
        let room = (width - (body.insets[0] + body.insets[2]) as f64) / EMU;
        let look = self.look(scene);
        let runs = body.paragraphs.iter().flat_map(|p| &p.runs);
        // An equation is no word to make fit.
        let runs = runs.filter(|run| run.math.is_none());
        let widths = runs.flat_map(|run| {
            let words = run.text.split_whitespace();
            words.map(|word| text::word_width(word, &run.look, body.font_scale, &look))
        });
        let widest = widths.fold(0., f64::max);
        if widest > room && room > 0. {
            // A little less, for a measure that rounds.
            room / widest * 0.99
        } else {
            1.
        }
    }

    /// The line with everything decided, if there is one.
    fn pen(
        &self,
        size: (f64, f64),
        plane: Affine,
        scene: &Scene<'_>,
        group: Option<&Paint>,
    ) -> Option<Pen> {
        let none = LineLook::default();
        let (theme, asked) = match &self.style {
            Some(style) => (
                from_one(&scene.theme.lines, style.line.0).unwrap_or(&none),
                style.line.1.resolve(scene.colors, Rgba::BLACK),
            ),
            None => (&none, Rgba::BLACK),
        };
        pen(&self.line, (theme, asked), size, plane, scene.colors, group)
    }
}

impl TextBody {
    /// The width of its widest word and the height of its lines, both with
    /// the margins, when it is `width` wide; all in points. For text that
    /// takes nothing from a shape's style.
    pub(crate) fn room(&self, width: f64, measure: &dyn Measure, theme: &ShapeTheme) -> (f64, f64) {
        const PIXELS: f64 = 96. / 72.;
        let look = Look {
            measure,
            colors: &[],
            major: &theme.major,
            minor: &theme.minor,
            family: None,
            text: Rgba::BLACK,
            equations: None,
        };
        let mut widest = 0f64;
        for paragraph in &self.paragraphs {
            let runs = paragraph.runs.iter().filter(|run| run.math.is_none());
            let left = paragraph.left as f64 / EMU;
            for word in runs.flat_map(|r| r.text.split_whitespace().map(move |w| (w, r))) {
                let width = text::word_width(word.0, &word.1.look, self.font_scale, &look);
                widest = widest.max(left + width);
            }
        }
        let margins = (self.insets[0] + self.insets[2]) as f64 / EMU;
        let (_, height) = text::needed(self, width * PIXELS, &look);
        ((widest + margins) / PIXELS, height / PIXELS)
    }
}

/// The widest line a file may ask for, in EMU.
const WIDEST_LINE: f64 = 20_116_800.;

/// The line `own` says, and `theme` where it says nothing, for a box of
/// `size` that `plane` takes to where it shows; `asked` is the colour the
/// theme is asked for it in.
fn pen(
    own: &LineLook,
    (theme, asked): (&LineLook, Rgba),
    size: (f64, f64),
    plane: Affine,
    colors: &[u32],
    group: Option<&Paint>,
) -> Option<Pen> {
    let fill = own.fill.as_ref().or(theme.fill.as_ref())?;
    let paint = paint(fill, size, plane, colors, asked, group).filter(|p| !p.is_clear())?;
    let width = own.width.or(theme.width).unwrap_or(9525.).min(WIDEST_LINE) / EMU;
    // The thinnest line is a pixel.
    let width = if width <= 0. { 1. } else { width };
    let cap = own.cap.or(theme.cap).unwrap_or_default();
    let shares = match own.dash.as_ref().or(theme.dash.as_ref()) {
        Some(Dash::Preset(name)) => preset_dash(name).to_vec(),
        Some(Dash::Custom(shares)) => shares.clone(),
        None => Vec::new(),
    };
    let dash = shares
        .iter()
        .enumerate()
        .map(|(i, share)| {
            // Rounded ends are part of the dash they are on.
            let share = match cap {
                Cap::Flat => *share,
                _ if i % 2 == 0 => (share - 1.).max(0.),
                _ => share + 1.,
            };
            share * width
        })
        .collect();
    Some(Pen {
        paint,
        width,
        dash,
        cap,
        join: own.join.or(theme.join).unwrap_or_default(),
        compound: own.compound.or(theme.compound).unwrap_or_default(),
        start: own.start.or(theme.start),
        end: own.end.or(theme.end),
    })
}

/// The item a style numbered from one names, the last for a number past
/// it.
fn from_one<T>(list: &[T], index: usize) -> Option<&T> {
    (index > 0)
        .then(|| list.get(index - 1).or_else(|| list.last()))
        .flatten()
}

/// The most stops of a gradient that are drawn; of more, some are passed
/// over.
const MOST_STOPS: usize = 256;

/// `fill` for a box `size` pixels big that `plane` takes to where it
/// shows; `asked` is the colour a style is asked for in.
fn paint(
    fill: &Fill,
    (w, h): (f64, f64),
    plane: Affine,
    colors: &[u32],
    asked: Rgba,
    group: Option<&Paint>,
) -> Option<Paint> {
    let resolve = |c: &ShapeColor| c.resolve(colors, asked);
    let (w, h) = (w.max(1e-3), h.max(1e-3));
    match fill {
        Fill::None => None,
        Fill::Solid(color) => Some(Paint::Solid(resolve(color))),
        Fill::Group => group.cloned(),
        Fill::Pattern { name, ink, ground } => Some(Paint::Pattern {
            rows: pattern::tile(name),
            ink: resolve(ink),
            ground: resolve(ground),
        }),
        Fill::Gradient(gradient) => {
            // One that does not turn fills the box around the shape.
            let (to_box, w, h) = if gradient.turns {
                (plane.inverse()?, w, h)
            } else {
                let corners = [(0., 0.), (w, 0.), (w, h), (0., h)].map(|p| plane.apply(p));
                let least =
                    |of: fn(&Point) -> f64| corners.iter().map(of).fold(f64::INFINITY, f64::min);
                let most = |of: fn(&Point) -> f64| {
                    corners.iter().map(of).fold(f64::NEG_INFINITY, f64::max)
                };
                let (l, t) = (least(|p| p.0), least(|p| p.1));
                (
                    Affine::translate(-l, -t),
                    most(|p| p.0) - l,
                    most(|p| p.1) - t,
                )
            };
            let spread = match gradient.way {
                GradientWay::Linear { angle, scaled } => {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    // What the way gains across and down the whole box.
                    let (across, down) = if scaled {
                        (cos, sin)
                    } else {
                        (cos * w, sin * h)
                    };
                    let whole = (across.abs() + down.abs()).max(1e-9);
                    Spread::Linear {
                        start: (-across.min(0.) - down.min(0.)) / whole,
                        across: across / whole,
                        down: down / whole,
                    }
                }
                GradientWay::Rect(focus) | GradientWay::Outline(focus) => Spread::Rect(focus),
                GradientWay::Circle(focus) => Spread::Circle(focus),
            };
            // A colour is looked for among the stops at every dot.
            let step = gradient.stops.len().div_ceil(MOST_STOPS).max(1);
            Some(Paint::Gradient {
                stops: gradient
                    .stops
                    .iter()
                    .step_by(step)
                    .map(|(at, color)| (*at, resolve(color)))
                    .collect(),
                spread,
                to_box: to_box.then(Affine::scale(1. / w, 1. / h)),
            })
        }
        Fill::Picture(fill) => {
            let [l, t, r, b] = fill.crop;
            let (cw, ch) = ((1. - l - r).max(1e-6), (1. - t - b).max(1e-6));
            let (to_part, tiled) = match fill.lay {
                PictureLay::Stretch([l, t, r, b]) => (
                    Affine::scale(1. / w, 1. / h)
                        .then(Affine::translate(-l, -t))
                        .then(Affine::scale(
                            1. / (1. - l - r).max(1e-6),
                            1. / (1. - t - b).max(1e-6),
                        )),
                    false,
                ),
                PictureLay::Tile { offset, scale } => {
                    let (pw, ph) = fill.picture.pixel_size().unwrap_or((64, 64));
                    let size = |of: u32, scale: f64| (f64::from(of) * scale.abs()).max(1.);
                    (
                        Affine::translate(-offset.0 / EMU, -offset.1 / EMU).then(Affine::scale(
                            1. / size(pw, scale.0),
                            1. / size(ph, scale.1),
                        )),
                        true,
                    )
                }
            };
            Some(Paint::Picture {
                picture: fill.picture.clone(),
                to_image: plane
                    .inverse()?
                    .then(to_part)
                    .then(Affine::scale(cw, ch))
                    .then(Affine::translate(l, t)),
                tiled,
                alpha: fill.alpha,
                tints: fill.tones.iter().map(|t| t.tint(colors)).collect(),
            })
        }
    }
}

/// A shape's fill as one of its paths takes it: lighter or darker, for the
/// sides of a cube and the like.
fn shaded(paint: &Paint, fill: PathFill) -> Paint {
    let (toward, share) = match fill {
        PathFill::None | PathFill::Norm => return paint.clone(),
        PathFill::Lighten => (0xff_ffff, 0.4),
        PathFill::LightenLess => (0xff_ffff, 0.2),
        PathFill::Darken => (0, 0.4),
        PathFill::DarkenLess => (0, 0.2),
    };
    let change = |c: Rgba| {
        c.mix(
            Rgba {
                rgb: toward,
                alpha: c.alpha,
            },
            share,
        )
    };
    match paint {
        Paint::Solid(color) => Paint::Solid(change(*color)),
        Paint::Gradient {
            stops,
            spread,
            to_box,
        } => Paint::Gradient {
            stops: stops.iter().map(|(at, c)| (*at, change(*c))).collect(),
            spread: *spread,
            to_box: *to_box,
        },
        Paint::Pattern { rows, ink, ground } => Paint::Pattern {
            rows: *rows,
            ink: change(*ink),
            ground: change(*ground),
        },
        Paint::Picture { .. } => paint.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::mark::{Segment, bounds};
    use super::text::{Paragraph, RunLook, TextRun};
    use super::*;
    use crate::print::ApproxMeasure;

    fn shape(name: &str) -> Shape {
        Shape {
            geometry: Geometry::preset(name),
            fill: Some(Fill::Solid(ShapeColor::rgb(0x336699))),
            ..Shape::default()
        }
    }

    fn object(place: Place, shape: Shape) -> Object {
        Object {
            name: "Shape 1".into(),
            description: None,
            hidden: false,
            place,
            kind: ObjectKind::Shape(Box::new(shape)),
        }
    }

    fn place(x: f64, y: f64, w: f64, h: f64, turn: f64) -> Place {
        Place {
            x: x * EMU,
            y: y * EMU,
            w: w * EMU,
            h: h * EMU,
            turn,
            ..Place::default()
        }
    }

    fn marks(object: &Object, size: (f64, f64)) -> Vec<Mark> {
        object.draw(
            size,
            &Scene {
                measure: &ApproxMeasure,
                theme: &ShapeTheme::default(),
                colors: &[0xffffff, 0, 0xe8e8e8, 0x0e2841, 0x156082],
                linked: &|f| (f == "$A$1").then(|| "from A1".to_owned()),
                equations: None,
            },
        )
    }

    fn rounded(marks: &[Mark]) -> [i64; 4] {
        bounds(marks).unwrap().map(|v| v.round() as i64)
    }

    #[test]
    fn a_shape_on_its_side_fills_its_box_sideways() {
        // Its anchor is given turned, 60 by 100 for a shape 100 by 60.
        let turned = object(place(0., 0., 100., 60., 90.), shape("rect"));
        assert_eq!(rounded(&marks(&turned, (60., 100.))), [0, 0, 60, 100]);
        let level = object(place(0., 0., 100., 60., 180.), shape("rect"));
        assert_eq!(rounded(&marks(&level, (100., 60.))), [0, 0, 100, 60]);
        let on = |turn| place(0., 0., 1., 1., turn).is_sideways();
        assert!(on(45.) && !on(135.) && !on(200.) && on(270.) && !on(315.));
    }

    #[test]
    fn a_group_stretches_and_turns_its_members() {
        let members = vec![
            object(place(10., 10., 10., 10., 0.), shape("rect")),
            object(place(20., 10., 10., 10., 90.), shape("rect")),
        ];
        let group = |turn, flip_h| Object {
            name: "Group 1".into(),
            description: None,
            hidden: false,
            place: Place {
                flip_h,
                ..place(0., 0., 40., 10., turn)
            },
            kind: ObjectKind::Group {
                space: [10., 10., 20., 10.].map(|v| v * EMU),
                fill: None,
                members: members.clone(),
            },
        };
        let first = |object: &Object, size| rounded(&marks(object, size)[..1]);
        assert_eq!(first(&group(0., false), (40., 10.)), [0, 0, 20, 10]);
        assert_eq!(
            rounded(&marks(&group(0., false), (40., 10.))[1..]),
            [20, 0, 40, 10]
        );
        assert_eq!(first(&group(0., true), (40., 10.)), [20, 0, 40, 10]);
        assert_eq!(first(&group(90., false), (10., 40.)), [0, 0, 10, 20]);
    }

    #[test]
    fn the_theme_decides_what_a_shape_does_not_say() {
        let style = ShapeStyle {
            line: (1, ShapeColor::rgb(0x112233)),
            fill: (1, ShapeColor::theme(4)),
            heading: false,
            text: Some(ShapeColor::theme(0)),
        };
        let mut plain = Shape {
            style: Some(style),
            ..Shape::default()
        };
        let drawn = marks(
            &object(place(0., 0., 10., 10., 0.), plain.clone()),
            (10., 10.),
        );
        assert!(
            matches!(&drawn[0], Mark::Fill { paint: Paint::Solid(c), .. } if c.rgb == 0x156082)
        );
        assert!(
            matches!(&drawn[1], Mark::Stroke { paint: Paint::Solid(c), width, .. }
                if c.rgb == 0x112233 && (*width - 4. / 3.).abs() < 1e-9)
        );
        // Its own say comes first.
        plain.fill = Some(Fill::None);
        plain.line.width = Some(3. * EMU);
        let drawn = marks(&object(place(0., 0., 10., 10., 0.), plain), (10., 10.));
        assert_eq!(drawn.len(), 1);
        assert!(matches!(&drawn[0], Mark::Stroke { width, .. } if *width == 3.));
    }

    #[test]
    fn text_is_never_mirrored_and_a_linked_cell_is_shown() {
        let mut with_text = shape("rect");
        with_text.text = Some(TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: "own".into(),
                    look: RunLook::default(),
                    math: None,
                }],
                ..Paragraph::default()
            }],
            ..TextBody::default()
        });
        let text = |shape: &Shape, flip_h, flip_v| {
            let at = Place {
                flip_h,
                flip_v,
                ..place(0., 0., 200., 50., 0.)
            };
            marks(&object(at, shape.clone()), (200., 50.))
                .into_iter()
                .find_map(|m| match m {
                    Mark::Text { text, place, .. } => {
                        Some((text, place.a.round(), place.d.round()))
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(text(&with_text, false, false), ("own".into(), 1., 1.));
        assert_eq!(text(&with_text, true, false), ("own".into(), 1., 1.));
        assert_eq!(text(&with_text, false, true), ("own".into(), -1., -1.));
        with_text.link = Some("$A$1".into());
        assert_eq!(text(&with_text, false, false).0, "from A1");
    }

    #[test]
    fn a_cubes_sides_are_lighter_and_darker() {
        let drawn = marks(
            &object(place(0., 0., 100., 50., 0.), shape("cube")),
            (100., 50.),
        );
        let colors: Vec<u32> = drawn
            .iter()
            .filter_map(|m| match m {
                Mark::Fill {
                    paint: Paint::Solid(c),
                    ..
                } => Some(c.rgb),
                _ => None,
            })
            .collect();
        assert_eq!(colors[0], 0x336699);
        assert!(colors.contains(&0x5C85AD), "{colors:x?}");
        assert!(colors.contains(&0x29527A), "{colors:x?}");
    }

    #[test]
    fn a_picture_is_cropped_and_stretched_over_its_shape() {
        let picture = Arc::new(Picture {
            format: crate::PictureFormat::Png,
            bytes: Arc::from(&b""[..]),
        });
        let mut filled = shape("rect");
        filled.fill = Some(Fill::Picture(PictureFill {
            rel: "rId1".into(),
            picture,
            crop: [0.25, 0., 0.25, 0.5],
            lay: PictureLay::Stretch([0.; 4]),
            alpha: 1.,
            tones: Vec::new(),
            effects: Vec::new(),
        }));
        let drawn = marks(&object(place(0., 0., 100., 50., 0.), filled), (100., 50.));
        let Mark::Fill {
            path,
            paint: Paint::Picture { to_image, .. },
        } = &drawn[0]
        else {
            panic!("{drawn:?}")
        };
        assert_eq!(path[0], Segment::Move((0., 0.)));
        let near = |a: Point, b: Point| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        assert!(near(to_image.apply((0., 0.)), (0.25, 0.)));
        assert!(near(to_image.apply((100., 50.)), (0.75, 0.5)));
    }

    #[test]
    fn a_pictures_line_lies_around_it_and_its_shadow_behind() {
        let picture = Arc::new(Picture {
            format: crate::PictureFormat::Png,
            bytes: Arc::from(&b""[..]),
        });
        let mut framed = Object::of_picture(picture);
        assert!(framed.plain_picture().is_some());
        framed.place = place(0., 0., 100., 50., 0.);
        assert_eq!(marks(&framed, (100., 50.)).len(), 1, "the image alone");
        let ObjectKind::Shape(shape) = &mut framed.kind else {
            unreachable!()
        };
        shape.line.fill = Some(Fill::Solid(ShapeColor::rgb(0x336699)));
        shape.line.width = Some(10.);
        shape.effects.shadow = Some(effect::Shadow {
            color: ShapeColor::rgb(0),
            blur: 0.,
            distance: 20. * EMU,
            way: 90.,
            scale: (1., 1.),
            skew: (0., 0.),
            fixed: (0., 0.),
            turns: true,
        });
        assert!(framed.plain_picture().is_none());
        let drawn = marks(&framed, (100., 50.));
        let Mark::Layer {
            effect: mark::Effect::Shadow { map, .. },
            ..
        } = &drawn[0]
        else {
            panic!("{drawn:?}")
        };
        let (x, y) = map.apply((0., 0.));
        assert!(x.abs() < 1e-6 && (y - 20.).abs() < 1e-6, "{x} {y}");
        assert!(matches!(drawn[1], Mark::Fill { .. }));
        let Mark::Stroke { path, .. } = &drawn[2] else {
            panic!("{drawn:?}")
        };
        let wide = shape_line_width(&drawn[2]);
        assert_eq!(path[0], Segment::Move((-wide / 2., -wide / 2.)));
    }

    fn shape_line_width(mark: &Mark) -> f64 {
        match mark {
            Mark::Stroke { width, .. } => *width,
            _ => 0.,
        }
    }
}
