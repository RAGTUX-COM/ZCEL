//! Shapes, text boxes, connectors, groups and pictures of a sheet: the
//! other way round from `ods/shapes.rs`.
//!
//! OpenDocument has no theme and no preset shapes, so each is written as it
//! shows: its colours worked out, and its outline as a path for the size it
//! has. That is all Excel reads of one. The name of the preset and its
//! adjustments go beside the path, as LibreOffice writes them, so that zcel
//! has the shape itself back.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use zcel_core::Picture;
use zcel_core::print::HeaderPicture;
use zcel_core::shape::color::Rgba;
use zcel_core::shape::effect::Tone;
use zcel_core::shape::geometry::{Geometry, PathFill, preset_adjusts};
use zcel_core::shape::line::{Head, HeadKind, preset_dash};
use zcel_core::shape::mark::{Affine, Cap, Join, Segment};
use zcel_core::shape::text::{
    Bullet, Paragraph, RunLook, Spacing, TextAlign, TextAnchor, TextBody, TextFit, TextWay,
    Underline,
};
use zcel_core::shape::{
    Dash, Fill, Gradient, GradientWay, LineLook, Object, ObjectKind, PictureFill, PictureLay,
    Place, Shape, ShapeTheme,
};

use super::super::super::model::attr;
use super::super::super::source::{Link, is_set};
use super::super::super::xml::{Child, Node};
use super::rules::{local, part as child};
use super::{Writer, inches, put_text, xml_text};
use crate::package::escape;

/// EMU to the inch.
const INCH: f64 = 914_400.;

/// What is left out of shapes, in the words of the question.
pub(super) const LOOKS: &str = "effects, 3-D looks and other details of how shapes look";
pub(super) const PATTERNS: &str = "patterns in shapes, which become pictures";
const PICTURES: &str = "effects of pictures, the forms they are cut to and some recoloring";
const LINKS: &str = "links of shapes and pictures";
pub(super) const LOCKS: &str = "what of shapes and pictures is locked";

/// Where something is on the sheet, in inches from the corner of the cell
/// it is in: its middle and its size before it is flipped and then turned,
/// in degrees clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Spot {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub turn: f64,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Spot {
    /// Of an object that `place` says how it is turned, whose anchor has
    /// the box `x`, `y`, `w` and `h`.
    fn of(place: &Place, [x, y, w, h]: [f64; 4]) -> Self {
        let (own_w, own_h) = if place.is_sideways() { (h, w) } else { (w, h) };
        Self {
            x: x + w / 2.,
            y: y + h / 2.,
            w: own_w,
            h: own_h,
            turn: place.turn,
            flip_h: place.flip_h,
            flip_v: place.flip_v,
        }
    }

    /// Of a member of a group that is here, `space` being the plane its
    /// members are in.
    fn member(&self, place: &Place, [x, y, w, h]: [f64; 4]) -> Self {
        let scale = |of: f64, own: f64| if own > 0. { of / own } else { 1. / INCH };
        let (sx, sy) = (scale(self.w, w), scale(self.h, h));
        let (mx, my) = if place.is_sideways() {
            (sy, sx)
        } else {
            (sx, sy)
        };
        let at = (
            (place.x + place.w / 2. - x) * sx - self.w / 2.,
            (place.y + place.h / 2. - y) * sy - self.h / 2.,
        );
        let (x, y) = self.plane().apply(at);
        let mirrored = self.flip_h != self.flip_v;
        Self {
            x,
            y,
            w: place.w * mx,
            h: place.h * my,
            turn: self.turn + if mirrored { -place.turn } else { place.turn },
            flip_h: self.flip_h != place.flip_h,
            flip_v: self.flip_v != place.flip_v,
        }
    }

    /// From its own plane, whose origin is its middle, to the sheet.
    fn plane(&self) -> Affine {
        let sign = |flip| if flip { -1. } else { 1. };
        Affine::scale(sign(self.flip_h), sign(self.flip_v))
            .then(Affine::rotate(self.turn))
            .then(Affine::translate(self.x, self.y))
    }

    /// Whether it is turned nearer to a side than to how it was.
    fn is_sideways(&self) -> bool {
        let place = Place {
            turn: self.turn,
            ..Default::default()
        };
        place.is_sideways()
    }

    fn is_turned(&self) -> bool {
        self.turn.rem_euclid(360.) > 1e-6
    }

    /// Where it is, as attributes. Flips are said elsewhere.
    fn attributes(&self) -> String {
        let size = attr("svg:width", inches(self.w)) + &attr("svg:height", inches(self.h));
        if !self.is_turned() {
            return attr("svg:x", inches(self.x - self.w / 2.))
                + &attr("svg:y", inches(self.y - self.h / 2.))
                + &size;
        }
        // Angles go the other way here.
        let angle = -self.turn.rem_euclid(360.).to_radians();
        size + &attr(
            "draw:transform",
            format!(
                "translate({} {}) rotate({}) translate({} {})",
                inches(-self.w / 2.),
                inches(-self.h / 2.),
                (angle * 1e8).round() / 1e8,
                inches(self.x),
                inches(self.y)
            ),
        )
    }
}

/// What the shapes of a sheet need of each other.
pub(super) struct Around<'a> {
    pub targets: &'a HashMap<String, Link>,
    /// The place of the sheet's drawing among all.
    pub drawing: usize,
    /// How many points connectors can join each object at that can be
    /// joined, by its id.
    sites: HashMap<String, usize>,
}

impl<'a> Around<'a> {
    pub(super) fn new(drawing: &Node, targets: &'a HashMap<String, Link>, number: usize) -> Self {
        let mut out = Self {
            targets,
            drawing: number,
            sites: HashMap::new(),
        };
        if has(drawing, "cxnSp") {
            out.add_sites(drawing);
        }
        out
    }

    fn add_sites(&mut self, node: &Node) {
        for child in node.nodes() {
            if matches!(local(child), "sp" | "pic")
                && let Some(id) = about(child).and_then(|a| a.get("id"))
            {
                let look = self::child(child, "spPr");
                let count = match look.and_then(|l| self::child(l, "custGeom")) {
                    Some(own) => self::child(own, "cxnLst").map_or(0, |l| l.nodes().count()),
                    None => {
                        let name = look
                            .and_then(|l| self::child(l, "prstGeom"))
                            .and_then(|g| g.get("prst"));
                        let preset = Geometry::preset(name.unwrap_or("rect"));
                        preset.outline(1., 1.).sites.len()
                    }
                };
                self.sites.insert(id.to_owned(), count);
            }
            self.add_sites(child);
        }
    }

    /// The name an object has in the file.
    pub(super) fn id(&self, id: &str) -> String {
        let id: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
        format!("id{}_{id}", self.drawing)
    }

    /// What end `end` of a connector is joined to. A shape with one point
    /// for joining at each side has the ones every shape has here, which
    /// are counted the other way round from the top.
    fn joined(&self, node: &Node, end: &str, name: &str) -> Option<String> {
        let joins = node
            .nodes()
            .find(|n| local(n).starts_with("nv"))
            .and_then(|n| child(n, "cNvCxnSpPr"))
            .and_then(|n| child(n, end))?;
        let id = joins.get("id")?;
        let sites = *self.sites.get(id)?;
        let at: usize = joins.get("idx")?.parse().ok().filter(|at| *at < sites)?;
        let at = if sites == 4 { (4 - at) % 4 } else { at + 4 };
        Some(
            attr(&format!("draw:{name}-shape"), self.id(id))
                + &attr(&format!("draw:{name}-glue-point"), at),
        )
    }
}

fn has(node: &Node, name: &str) -> bool {
    node.nodes().any(|n| local(n) == name || has(n, name))
}

/// The `cNvPr` of an object.
pub(super) fn about(object: &Node) -> Option<&Node> {
    object
        .nodes()
        .find(|n| local(n).starts_with("nv"))
        .and_then(|n| child(n, "cNvPr"))
}

/// The attribute of a style whose object says in its `cNvPr` that it is
/// decorative: LibreOffice's, as OpenDocument has one only from 1.4 on.
pub(super) fn decorative(about: &Node) -> &'static str {
    let mark = child(about, "extLst")
        .into_iter()
        .flat_map(Node::nodes)
        .find_map(|e| child(e, "decorative"));
    if mark.is_some_and(|m| is_set(m, "val", true)) {
        r#" loext:decorative="true""#
    } else {
        ""
    }
}

/// The object an element of a drawing is: of several ways to write one,
/// the first that is known here, which for ink is its picture.
pub(super) fn chosen(node: &Node) -> Option<&Node> {
    if local(node) != "AlternateContent" {
        return Some(node);
    }
    let mut ways = node.nodes().filter_map(|way| way.nodes().next());
    ways.find(|n| matches!(local(n), "sp" | "cxnSp" | "pic" | "grpSp" | "graphicFrame"))
}

/// The element as text, with those of its children that `keep` takes.
fn put_xml(node: &Node, keep: &dyn Fn(&Node) -> bool, out: &mut String) {
    let _ = write!(out, "<{}", node.tag.name);
    for (name, value) in &node.tag.attrs {
        let _ = write!(out, r#" {name}="{}""#, escape(value));
    }
    out.push('>');
    for child in &node.children {
        match child {
            Child::Text(text) => out.push_str(&escape(text)),
            Child::Node(node) if keep(node) => put_xml(node, &|_| true, out),
            Child::Node(_) => {}
        }
    }
    let _ = write!(out, "</{}>", node.tag.name);
}

/// The element as text, whole.
pub(super) fn own_xml(node: &Node, out: &mut String) {
    put_xml(node, &|_| true, out);
}

/// The object of an element, with none of its members if it is a group.
/// Its pictures are no pictures: what they are is read from the element.
fn object(node: &Node) -> Option<Object> {
    let group = local(node) == "grpSp";
    let mut xml = String::from("<anchor>");
    put_xml(node, &|n| !group || local(n) == "grpSpPr", &mut xml);
    xml += "</anchor>";
    parsed(&xml)
}

fn parsed(xml: &str) -> Option<Object> {
    let blank = Arc::new(Picture::from_bytes(b"GIF89a".to_vec(), Some("gif"))?);
    crate::package::shapes::read(xml, &mut |_| Some(blank.clone()))
}

fn percent(share: f64) -> String {
    format!("{}%", (share * 1e4).round() / 1e2)
}

fn hex(color: Rgba) -> String {
    format!("#{:06x}", color.rgb)
}

/// The item a style numbered from one names, the last for a number past
/// it.
fn from_one<T>(list: &[T], index: usize) -> Option<&T> {
    let index = index.checked_sub(1)?;
    list.get(index).or_else(|| list.last())
}

impl Writer<'_> {
    /// An object that is no chart, `rect` being the box of its anchor, and
    /// whether it is on its side; `None` for one that has no form here,
    /// which is noted.
    pub(super) fn shape(
        &mut self,
        node: &Node,
        rect: [f64; 4],
        around: &Around<'_>,
    ) -> Option<(String, bool)> {
        let mut out = String::new();
        let sideways = std::cell::Cell::new(false);
        let spot = |place: &Place| {
            let spot = Spot::of(place, rect);
            sideways.set(spot.is_sideways());
            spot
        };
        self.put_shape(node, &spot, &Fill::None, around, &mut out);
        // A group has the box around its members, whose turns are theirs.
        let sideways = sideways.get() && !out.starts_with("<draw:g ");
        (!out.is_empty()).then_some((out, sideways))
    }

    fn put_shape(
        &mut self,
        node: &Node,
        spot: &dyn Fn(&Place) -> Spot,
        group_fill: &Fill,
        around: &Around<'_>,
        out: &mut String,
    ) {
        let kind = chosen(node).map(|node| (node, local(node)));
        let Some((node, "sp" | "cxnSp" | "pic" | "grpSp")) = kind else {
            self.lost.add("some charts, shapes and slicers");
            return;
        };
        let about = about(node);
        // What stands for a form control, which is said by its own part.
        if about.is_some_and(|a| has(a, "compatExt")) {
            self.lost.add("form controls");
            return;
        }
        let linked = |n: &Node| child(n, "hlinkClick").or(child(n, "hlinkHover")).is_some();
        if about.is_some_and(linked) {
            self.lost.add(LINKS);
        }
        let Some(object) = object(node) else {
            self.lost.add("some charts, shapes and slicers");
            return;
        };
        let spot = spot(&object.place);
        let looks = child(node, "spPr").or_else(|| child(node, "grpSpPr"));
        if looks.is_some_and(|l| {
            ["scene3d", "sp3d", "effectDag"]
                .iter()
                .any(|n| child(l, n).is_some())
        }) {
            self.lost.add(LOOKS);
        }
        self.unsaid(node, &object);
        self.shown += 1;
        let get = |name: &str| about.and_then(|a| a.get(name)).unwrap_or_default();
        let named = attr("draw:z-index", self.shown)
            + &attr("draw:id", around.id(get("id")))
            + &attr("draw:name", get("name"))
            + if object.hidden {
                r#" draw:display="none""#
            } else {
                ""
            };
        let words = format!(
            "<svg:title>{}</svg:title><svg:desc>{}</svg:desc>",
            xml_text(get("title")),
            xml_text(get("descr"))
        );
        match &object.kind {
            ObjectKind::Group { space, fill, .. } => {
                let fill = match fill {
                    None | Some(Fill::Group) => group_fill,
                    Some(fill) => fill,
                };
                if child(node, "grpSpPr").is_some_and(|l| child(l, "effectLst").is_some()) {
                    self.lost.add(LOOKS);
                }
                let mut inside = String::new();
                for member in node
                    .nodes()
                    .filter(|n| !matches!(local(n), "nvGrpSpPr" | "grpSpPr" | "extLst"))
                {
                    let place = |place: &Place| spot.member(place, *space);
                    self.put_shape(member, &place, fill, around, &mut inside);
                }
                if !inside.is_empty() {
                    let style = match about.map(decorative) {
                        Some(mark) if !mark.is_empty() => {
                            let look = format!("<style:graphic-properties{mark}/>");
                            let style = self.styles.other("gr", "graphic", "", &look);
                            attr("draw:style-name", style)
                        }
                        _ => String::new(),
                    };
                    let _ = write!(out, "<draw:g{named}{style}>{words}{inside}</draw:g>");
                }
            }
            ObjectKind::Shape(shape) if shape.is_picture => {
                let frame = self.picture(node, shape, &spot, around);
                if let Some((attributes, image)) = frame {
                    let _ = write!(
                        out,
                        "<draw:frame{named}{attributes}>{image}{words}</draw:frame>"
                    );
                }
            }
            ObjectKind::Shape(shape) => {
                *out += &self.drawn(node, shape, &spot, group_fill, around, (&named, &words));
            }
            ObjectKind::Unknown(_) => {}
        }
    }

    /// Names what an object's element says that its form here does not and
    /// the object it was read as does not tell.
    fn unsaid(&mut self, node: &Node, object: &Object) {
        let picture = object.shape().is_some_and(|s| s.is_picture);
        let locks = node
            .nodes()
            .find(|n| local(n).starts_with("nv"))
            .into_iter()
            .flat_map(Node::nodes)
            .flat_map(Node::nodes)
            .find(|n| local(n).ends_with("Locks"));
        // A picture read again keeps its proportions, and nothing else.
        let keeps = locks.is_some_and(|l| is_set(l, "noChangeAspect", false));
        if keeps != picture || !is_set(node, "fLocksText", true) {
            self.lost.add(LOCKS);
        }
        let handles = child(node, "spPr")
            .and_then(|p| child(p, "custGeom"))
            .and_then(|g| child(g, "ahLst"));
        if handles.is_some_and(|h| h.nodes().next().is_some()) {
            self.lost
                .add("the handles that change the form of freeforms");
        }
        if has(node, "svgBlip") {
            self.lost
                .add("pictures drawn as lines, of which an image stays");
        }
        let fill = ["spPr", "blipFill"]
            .iter()
            .filter_map(|n| child(node, n))
            .flat_map(|l| child(l, "blipFill").or(Some(l)))
            .find_map(|b| child(b, "tile"));
        if fill.is_some_and(|t| {
            t.get("flip").is_some_and(|f| f != "none") || t.get("algn").is_some_and(|a| a != "tl")
        }) {
            self.lost.add(LOOKS);
        }
        if let Some(text) = child(node, "txBody") {
            self.unsaid_text(text);
        }
    }

    fn unsaid_text(&mut self, node: &Node) {
        match local(node) {
            "hlinkClick" | "hlinkHover" => self.lost.add(LINKS),
            "highlight" | "uLn" | "uFill" | "tabLst" | "buBlip" | "buClr" | "buSzPct"
            | "buSzPts" => self.lost.add(LOOKS),
            "rPr" | "endParaRPr" | "pPr" => {
                let one_of = |name: &str, all: &[&str]| {
                    node.get(name).is_none_or(|value| all.contains(&value))
                };
                if !one_of("u", &["none", "sng", "dbl"])
                    || !one_of("strike", &["noStrike", "sngStrike"])
                    || !one_of("cap", &["none", "all"])
                    || !one_of("rtl", &["0", "false"])
                    || !one_of("algn", &["l", "ctr", "r", "just"])
                {
                    self.lost.add(LOOKS);
                }
            }
            // Its letters are written as small as they are, and stay so.
            "normAutofit" if node.get("fontScale").is_some_and(|s| s != "100000") => {
                self.lost.add(LOOKS);
            }
            _ => {}
        }
        node.nodes().for_each(|child| self.unsaid_text(child));
    }

    /// A shape, text box, line or connector.
    fn drawn(
        &mut self,
        node: &Node,
        shape: &Shape,
        spot: &Spot,
        group_fill: &Fill,
        around: &Around<'_>,
        (named, words): (&str, &str),
    ) -> String {
        if shape.link.is_some() {
            self.lost.add("the cells that shapes take their text from");
        }
        let line = self.line(shape) + about(node).map_or("", decorative);
        let preset = match &shape.geometry {
            Geometry::Preset { name, .. } => name.as_str(),
            Geometry::Custom(_) => "",
        };
        let connector = match preset {
            "line" | "straightConnector1" => Some("line"),
            name if name.starts_with("bentConnector") => Some("standard"),
            name if name.starts_with("curvedConnector") => Some("curve"),
            _ => None,
        };
        let has_text = shape.text.as_ref().is_some_and(|t| !t.is_empty());
        if let Some(kind) = connector.filter(|_| !has_text) {
            let shadow = self.effects(shape, LOOKS);
            let style = self.styles.other(
                "gr",
                "graphic",
                "",
                &format!(r#"<style:graphic-properties draw:fill="none"{line}{shadow}/>"#),
            );
            let plane = Affine::translate(-spot.w / 2., -spot.h / 2.).then(spot.plane());
            let (from, to) = (plane.apply((0., 0.)), plane.apply((spot.w, spot.h)));
            let mut route = String::new();
            if kind != "line" {
                // In hundredths of a millimetre, as LibreOffice counts.
                let outline = shape.geometry.outline(spot.w * INCH, spot.h * INCH);
                let to_unit = Affine::scale(1. / INCH, 1. / INCH)
                    .then(plane)
                    .then(Affine::scale(2540., 2540.));
                if let Some(path) = outline.paths.first() {
                    route = attr("svg:d", path_text(&to_unit.path(&path.segments)).trim());
                    let size = |a: f64, b: f64| ((a - b).abs() * 2540.).round() + 1.;
                    route += &attr(
                        "svg:viewBox",
                        format!("0 0 {} {}", size(from.0, to.0), size(from.1, to.1)),
                    );
                }
            }
            return format!(
                "<draw:connector{named}{}{}{}{}{}{}{}{}{route}>{words}</draw:connector>",
                attr("draw:type", kind),
                attr("draw:style-name", style),
                attr("svg:x1", inches(from.0)),
                attr("svg:y1", inches(from.1)),
                around.joined(node, "stCxn", "start").unwrap_or_default(),
                attr("svg:x2", inches(to.0)),
                attr("svg:y2", inches(to.1)),
                around.joined(node, "endCxn", "end").unwrap_or_default(),
            );
        }

        let style = shape.style.as_ref();
        let none = Fill::None;
        let (fill, asked) = match (&shape.fill, style) {
            (Some(Fill::Group), _) => (group_fill.clone(), Rgba::BLACK),
            (Some(fill), _) => (fill.clone(), Rgba::BLACK),
            (None, Some(style)) => {
                let (index, color) = &style.fill;
                let found = if *index > 1000 {
                    from_one(&self.shapes.backgrounds, index - 1000)
                } else {
                    from_one(&self.shapes.fills, *index)
                };
                let asked = color.resolve(&self.colors, Rgba::BLACK);
                (found.unwrap_or(&none).clone(), asked)
            }
            (None, None) => (Fill::None, Rgba::BLACK),
        };
        let mut look = self.fill(&fill, asked, around);
        look += &line;
        look += &self.effects(shape, LOOKS);
        let empty = TextBody::default();
        let body = shape.text.as_ref().unwrap_or(&empty);
        let (body_look, writing) = self.body(body);
        look += &body_look;
        let style = self.styles.other(
            "gr",
            "graphic",
            "",
            &format!("<style:graphic-properties{look}/>{writing}"),
        );
        let start = format!(
            "{named}{}{}",
            attr("draw:style-name", style),
            spot.attributes()
        );
        let text = self.paragraphs(shape, body);
        let flips = spot.flip_h || spot.flip_v;
        if shape.is_text_box && shape.geometry.is_rect() && !flips {
            return format!(
                "<draw:frame{start}><draw:text-box>{text}</draw:text-box>{words}</draw:frame>"
            );
        }
        format!(
            "<draw:custom-shape{start}>{words}{text}{}</draw:custom-shape>",
            geometry(&shape.geometry, spot)
        )
    }

    /// The attributes of what a shape is filled with.
    /// The attributes of a style that show what `look` says, the children
    /// of an `spPr`; `targets` is where its pictures are.
    pub(super) fn surface(&mut self, look: &str, targets: &HashMap<String, Link>) -> String {
        let xml = format!(
            r#"<anchor><sp><nvSpPr><cNvPr id="1" name=""/><cNvSpPr/></nvSpPr><spPr>{look}</spPr></sp></anchor>"#
        );
        let Some(ObjectKind::Shape(shape)) = parsed(&xml).map(|o| o.kind) else {
            return String::new();
        };
        let around = Around::new(&Node::default(), targets, 0);
        let fill = shape.fill.as_ref().unwrap_or(&Fill::None);
        self.fill(fill, Rgba::BLACK, &around) + &self.line(&shape) + &self.effects(&shape, LOOKS)
    }

    fn fill(&mut self, fill: &Fill, asked: Rgba, around: &Around<'_>) -> String {
        match fill {
            Fill::None | Fill::Group => r#" draw:fill="none""#.into(),
            Fill::Solid(color) => {
                let color = color.resolve(&self.colors, asked);
                r#" draw:fill="solid""#.to_owned()
                    + &attr("draw:fill-color", hex(color))
                    + &attr("draw:opacity", percent(f64::from(color.alpha)))
            }
            Fill::Gradient(gradient) => self.gradient(gradient, asked),
            Fill::Pattern { name, ink, ground } => {
                let of = |c: &zcel_core::shape::color::ShapeColor| c.resolve(&self.colors, asked);
                self.lost.add(PATTERNS);
                let file = self.objects.pattern(name, of(ink), of(ground));
                match file {
                    Some(file) => self.bitmap(&file, 1., "repeat", ""),
                    None => r#" draw:fill="none""#.into(),
                }
            }
            Fill::Picture(picture) => {
                let link = around.targets.get(&*picture.rel).filter(|l| !l.external);
                let file = link.and_then(|l| self.objects.picture(&l.target));
                let Some(file) = file else {
                    self.lost.add("some pictures");
                    return r#" draw:fill="none""#.into();
                };
                if picture.crop != [0.; 4] || !picture.tones.is_empty() {
                    self.lost.add(LOOKS);
                }
                let (repeat, size) = match picture.lay {
                    PictureLay::Stretch(sides) => {
                        if sides != [0.; 4] {
                            self.lost.add(LOOKS);
                        }
                        ("stretch", String::new())
                    }
                    PictureLay::Tile { offset, scale } => {
                        if offset != (0., 0.) {
                            self.lost.add(LOOKS);
                        }
                        let size = link
                            .filter(|_| scale != (1., 1.))
                            .and_then(|l| self.picture_size(&l.target));
                        let size = size.map_or(String::new(), |(w, h)| {
                            attr("draw:fill-image-width", inches(w * scale.0))
                                + &attr("draw:fill-image-height", inches(h * scale.1))
                        });
                        ("repeat", size)
                    }
                };
                self.bitmap(&file, f64::from(picture.alpha), repeat, &size)
            }
        }
    }

    fn bitmap(&mut self, file: &str, alpha: f64, repeat: &str, size: &str) -> String {
        let rest = attr("xlink:href", file)
            + r#" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>"#;
        let name = self.styles.drawn("draw:fill-image", None, &rest);
        r#" draw:fill="bitmap""#.to_owned()
            + &attr("draw:fill-image-name", name)
            + &attr("draw:opacity", percent(alpha))
            + &attr("style:repeat", repeat)
            + size
    }

    /// Two colours are all a gradient has here; LibreOffice has a place
    /// for more, which Excel passes over.
    fn gradient(&mut self, gradient: &Gradient, asked: Rgba) -> String {
        let mut stops: Vec<(f64, Rgba)> = gradient
            .stops
            .iter()
            .map(|(at, color)| (*at, color.resolve(&self.colors, asked)))
            .collect();
        let (style, more) = match gradient.way {
            GradientWay::Linear { angle, .. } => {
                // From the top down, and the other way round.
                let angle = ((90. - angle).rem_euclid(360.) * 10.).round();
                ("linear", attr("draw:angle", angle))
            }
            GradientWay::Circle(focus) => ("radial", middle(focus)),
            GradientWay::Rect(focus) | GradientWay::Outline(focus) => {
                ("rectangular", middle(focus))
            }
        };
        if style != "linear" {
            // These start at the edge.
            stops.reverse();
            stops.iter_mut().for_each(|(at, _)| *at = 1. - *at);
        }
        let (Some(first), Some(last)) = (stops.first().copied(), stops.last().copied()) else {
            return r#" draw:fill="none""#.into();
        };
        let axial = style == "linear"
            && matches!(stops[..], [(a, x), (m, _), (b, y)]
                if a == 0. && (m - 0.5).abs() < 1e-6 && b == 1. && x == y);
        let (style, from, to) = if axial {
            ("axial", stops[1].1, first.1)
        } else {
            (style, first.1, last.1)
        };
        let between = |at: f64| from.alpha + (to.alpha - from.alpha) * at as f32;
        if !axial
            && stops
                .iter()
                .any(|(at, c)| (c.alpha - between(*at)).abs() > 0.01)
        {
            self.lost.add(LOOKS);
        }
        // Excel takes how strong a colour is for how much of it there is,
        // and passes over the opacity of a gradient.
        let mut rest = attr("draw:style", style)
            + &more
            + &attr("draw:start-color", hex(from))
            + &attr("draw:end-color", hex(to))
            + &attr("draw:start-intensity", percent(f64::from(from.alpha)))
            + &attr("draw:end-intensity", percent(f64::from(to.alpha)))
            + r#" draw:border="0%""#;
        if axial || (stops.len() == 2 && first.0 == 0. && last.0 == 1.) {
            rest += "/>";
        } else {
            rest.push('>');
            for (at, color) in &stops {
                let _ = write!(
                    rest,
                    r#"<loext:gradient-stop svg:offset="{}" loext:color-type="rgb" loext:color-value="{}"/>"#,
                    (at * 1e5).round() / 1e5,
                    hex(*color)
                );
            }
            rest += "</draw:gradient>";
        }
        let name = self.styles.drawn("draw:gradient", None, &rest);
        r#" draw:fill="gradient""#.to_owned()
            + &attr("draw:fill-color", hex(from))
            + &attr("draw:fill-gradient-name", name)
    }

    /// The attributes of a shape's line.
    fn line(&mut self, shape: &Shape) -> String {
        const NONE: &str = r#" draw:stroke="none""#;
        let own = &shape.line;
        let none = LineLook::default();
        let (theme, asked) = match &shape.style {
            Some(style) => (
                from_one(&self.shapes.lines, style.line.0)
                    .unwrap_or(&none)
                    .clone(),
                style.line.1.resolve(&self.colors, Rgba::BLACK),
            ),
            None => (none, Rgba::BLACK),
        };
        let color = match own.fill.as_ref().or(theme.fill.as_ref()) {
            None | Some(Fill::None | Fill::Group | Fill::Picture(_)) => return NONE.into(),
            Some(Fill::Solid(color)) => color.clone(),
            Some(Fill::Gradient(gradient)) => {
                self.lost.add(LOOKS);
                match gradient.stops.first() {
                    Some((_, color)) => color.clone(),
                    None => return NONE.into(),
                }
            }
            Some(Fill::Pattern { ink, .. }) => {
                self.lost.add(LOOKS);
                ink.clone()
            }
        };
        let color = color.resolve(&self.colors, asked);
        if own.compound.or(theme.compound).unwrap_or_default() != Default::default() {
            self.lost.add(LOOKS);
        }
        let width = own.width.or(theme.width).unwrap_or(9525.).max(0.) / INCH;
        let cap = own.cap.or(theme.cap).unwrap_or_default();
        let shares = match own.dash.as_ref().or(theme.dash.as_ref()) {
            Some(Dash::Preset(name)) => preset_dash(name).to_vec(),
            Some(Dash::Custom(shares)) => shares.clone(),
            None => Vec::new(),
        };
        let mut out = match self.dash(&shares, cap) {
            Some(name) => r#" draw:stroke="dash""#.to_owned() + &attr("draw:stroke-dash", name),
            None => r#" draw:stroke="solid""#.into(),
        };
        out += &attr("svg:stroke-width", inches(width));
        out += &attr("svg:stroke-color", hex(color));
        out += &attr("svg:stroke-opacity", percent(f64::from(color.alpha)));
        out += &attr(
            "draw:stroke-linejoin",
            match own.join.or(theme.join).unwrap_or_default() {
                Join::Round => "round",
                Join::Bevel => "bevel",
                Join::Miter => "miter",
            },
        );
        out += &attr(
            "svg:stroke-linecap",
            match cap {
                Cap::Flat => "butt",
                Cap::Round => "round",
                Cap::Square => "square",
            },
        );
        for (name, head) in [
            ("start", own.start.or(theme.start)),
            ("end", own.end.or(theme.end)),
        ] {
            if let Some(head) = head {
                let marker = self.marker(head);
                // Of lines under two points Excel draws those of two.
                let wide = width.max(2. / 72.) * SIZES[usize::from(head.width.min(2))];
                out += &attr(&format!("draw:marker-{name}"), marker);
                out += &attr(&format!("draw:marker-{name}-width"), inches(wide));
            }
        }
        out
    }

    /// The name of the dashes and gaps `shares` says, in widths of the
    /// line: here dashes of two lengths, with one length of gap.
    fn dash(&mut self, shares: &[f64], cap: Cap) -> Option<String> {
        let (first, gap) = (*shares.first()?, *shares.get(1)?);
        let dashes: Vec<f64> = shares.iter().step_by(2).copied().collect();
        let one = dashes.iter().take_while(|d| **d == first).count();
        let two = dashes.len() - one;
        let other = dashes.get(one).copied().unwrap_or(0.);
        let same = dashes[one..].iter().all(|d| *d == other)
            && shares.iter().skip(1).step_by(2).all(|g| *g == gap);
        if !same {
            self.lost.add(LOOKS);
        }
        let kind = if cap == Cap::Round { "round" } else { "rect" };
        let mut rest = attr("draw:style", kind)
            + &attr("draw:dots1", one)
            + &attr("draw:dots1-length", percent(first));
        if two > 0 {
            rest += &attr("draw:dots2", two);
            rest += &attr("draw:dots2-length", percent(other));
        }
        rest += &attr("draw:distance", percent(gap));
        Some(self.styles.drawn("draw:stroke-dash", None, &(rest + "/>")))
    }

    /// The name of an arrowhead, which is what LibreOffice calls those it
    /// takes from Excel's files.
    fn marker(&mut self, head: Head) -> String {
        let (kind, path) = match head.kind {
            HeadKind::Triangle => ("Arrow", "M 50 0 L 100 100 0 100 Z"),
            HeadKind::Stealth => ("ArrowStealth", "M 50 0 L 100 100 50 60 0 100 Z"),
            HeadKind::Diamond => ("ArrowDiamond", "M 50 0 L 100 50 50 100 0 50 Z"),
            HeadKind::Oval => (
                "ArrowOval",
                "M 100 50 C 100 78 78 100 50 100 22 100 0 78 0 50 0 22 22 0 50 0 78 0 100 22 100 50 Z",
            ),
            HeadKind::Open => ("ArrowOpen", "M 50 0 L 100 88 86 100 50 35 14 100 0 88 Z"),
        };
        let number = head.width.min(2) * 3 + head.length.min(2) + 1;
        let (across, along) = (
            SIZES[usize::from(head.width.min(2))] * 100.,
            SIZES[usize::from(head.length.min(2))] * 100.,
        );
        // Across and along in turn, in a box of a hundred by a hundred.
        let mut at = 0;
        let scaled: Vec<String> = path
            .split(' ')
            .map(|word| match word.parse::<f64>() {
                Ok(n) => {
                    at += 1;
                    let of = if at % 2 == 1 { across } else { along };
                    (n * of / 100.).round().to_string()
                }
                Err(_) => word.to_owned(),
            })
            .collect();
        let rest = attr("draw:display-name", format!("ms{kind}End {number}"))
            + &attr("svg:viewBox", format!("0 0 {across} {along}"))
            + &attr("svg:d", scaled.join(" "))
            + "/>";
        self.styles.drawn(
            "draw:marker",
            Some(&format!("ms{kind}End_20_{number}")),
            &rest,
        )
    }

    /// The shadow, which is all of a shape's effects that is kept;
    /// `others` is what the rest of them are called.
    fn effects(&mut self, shape: &Shape, others: &'static str) -> String {
        let effects = &shape.effects;
        let Some(shadow) = &effects.shadow else {
            if !effects.is_none() {
                self.lost.add(others);
            }
            return String::new();
        };
        let more = effects.inner.is_some()
            || effects.glow.is_some()
            || effects.soft.is_some()
            || effects.reflection.is_some();
        if more || shadow.scale != (1., 1.) || shadow.skew != (0., 0.) {
            self.lost.add(others);
        }
        let color = shadow.color.resolve(&self.colors, Rgba::BLACK);
        let (sin, cos) = shadow.way.to_radians().sin_cos();
        let mut out = r#" draw:shadow="visible""#.to_owned()
            + &attr("draw:shadow-offset-x", inches(shadow.distance * cos / INCH))
            + &attr("draw:shadow-offset-y", inches(shadow.distance * sin / INCH))
            + &attr("draw:shadow-color", hex(color))
            + &attr("draw:shadow-opacity", percent(f64::from(color.alpha)));
        if shadow.blur > 0. {
            out += &attr("loext:shadow-blur", inches(shadow.blur / INCH));
        }
        out
    }

    /// How text is laid in a shape: attributes of the shape's look, and
    /// what stands beside them.
    fn body(&mut self, body: &TextBody) -> (String, &'static str) {
        if body.warp.is_some()
            || body.columns > 1
            || body.turned != 0.
            || body.upright
            || body.way == TextWay::Stacked
        {
            self.lost.add(LOOKS);
        }
        let mut out = attr("fo:wrap-option", if body.wrap { "wrap" } else { "no-wrap" });
        for (side, inset) in ["left", "top", "right", "bottom"].iter().zip(body.insets) {
            out += &attr(&format!("fo:padding-{side}"), inches(inset as f64 / INCH));
        }
        out += &attr(
            "draw:textarea-vertical-align",
            match body.anchor {
                TextAnchor::Top => "top",
                TextAnchor::Middle => "middle",
                TextAnchor::Bottom => "bottom",
            },
        );
        out += &attr(
            "draw:textarea-horizontal-align",
            if body.centered { "center" } else { "justify" },
        );
        let grows = body.fit == TextFit::Grow;
        out += &attr("draw:auto-grow-height", grows);
        out += &attr("draw:auto-grow-width", grows && !body.wrap);
        if body.fit == TextFit::Shrink && body.font_scale >= 1. {
            out += r#" draw:fit-to-size="shrink-to-fit""#;
        }
        let writing = match body.way {
            TextWay::Down => r#"<style:paragraph-properties style:writing-mode="tb-rl"/>"#,
            TextWay::Up => r#"<style:paragraph-properties loext:writing-mode="bt-lr"/>"#,
            _ => "",
        };
        (out, writing)
    }

    /// The text of a shape. Paragraphs next to each other with the same
    /// bullet are one list, which counts them.
    fn paragraphs(&mut self, shape: &Shape, body: &TextBody) -> String {
        let mut out = String::new();
        let mut open: Option<&Bullet> = None;
        for paragraph in &body.paragraphs {
            let bullet = paragraph.bullet.as_ref();
            if bullet != open {
                if open.is_some() {
                    out += "</text:list>";
                }
                if let Some(bullet) = bullet {
                    let style = self.bullet(bullet, paragraph.bullet_font.as_deref());
                    let _ = write!(out, "<text:list{}>", attr("text:style-name", style));
                }
                open = bullet;
            }
            let text = self.paragraph(shape, body, paragraph);
            if bullet.is_some() {
                let _ = write!(out, "<text:list-item>{text}</text:list-item>");
            } else {
                out += &text;
            }
        }
        if open.is_some() {
            out += "</text:list>";
        }
        out
    }

    fn bullet(&mut self, bullet: &Bullet, font: Option<&str>) -> String {
        const PLACE: &str =
            r#"<style:list-level-properties text:space-before="0in" text:min-label-width="0in"/>"#;
        let inside = match bullet {
            Bullet::Char(sign) => {
                let font = font.filter(|f| !f.starts_with('+')).map(|f| {
                    self.styles.face(f);
                    format!(
                        "<style:text-properties{}/>",
                        attr("style:font-name", xml_text(f))
                    )
                });
                format!(
                    r#"<text:list-level-style-bullet text:level="1"{}>{PLACE}{}</text:list-level-style-bullet>"#,
                    attr("text:bullet-char", xml_text(sign)),
                    font.unwrap_or_default()
                )
            }
            Bullet::Number(kind, start) => {
                let format = match kind.get(..5).unwrap_or(kind) {
                    "alpha" if kind.contains("Lc") => "a",
                    "alpha" => "A",
                    "roman" if kind.contains("Lc") => "i",
                    "roman" => "I",
                    _ => "1",
                };
                let before = if kind.ends_with("ParenBoth") { "(" } else { "" };
                let after = if kind.contains("Paren") {
                    ")"
                } else if kind.ends_with("Period") {
                    "."
                } else {
                    ""
                };
                format!(
                    r#"<text:list-level-style-number text:level="1"{}{}{}{}>{PLACE}</text:list-level-style-number>"#,
                    attr("style:num-format", format),
                    attr("style:num-prefix", before),
                    attr("style:num-suffix", after),
                    attr("text:start-value", (*start).max(1))
                )
            }
        };
        self.styles.list(&inside)
    }

    fn paragraph(&mut self, shape: &Shape, body: &TextBody, paragraph: &Paragraph) -> String {
        let mut look = attr(
            "fo:text-align",
            match paragraph.align {
                TextAlign::Left => "left",
                TextAlign::Center => "center",
                TextAlign::Right => "right",
                TextAlign::Justify | TextAlign::Distribute => "justify",
            },
        );
        for (name, length) in [
            ("fo:margin-left", paragraph.left),
            ("fo:margin-right", paragraph.right),
            ("fo:text-indent", paragraph.first),
        ] {
            look += &attr(name, inches(length as f64 / INCH));
        }
        let size = |look: &RunLook| look.size * body.font_scale;
        let own = paragraph
            .runs
            .first()
            .map_or(size(&paragraph.end), |r| size(&r.look));
        for (name, space) in [
            ("fo:margin-top", paragraph.before),
            ("fo:margin-bottom", paragraph.after),
        ] {
            let points = match space {
                Spacing::Points(points) => points,
                // Of a line, which is a fifth higher than its letters.
                Spacing::Share(share) => share * own * 1.2,
            };
            look += &attr(name, inches(points / 72.));
        }
        look += &match paragraph.line {
            Spacing::Share(share) => attr("fo:line-height", percent(share * body.line_scale)),
            Spacing::Points(points) => attr("fo:line-height", inches(points / 72.)),
        };
        // An empty paragraph is as high as what would be typed in it.
        let end = self.run_look(shape, body, &paragraph.end);
        let style = self.styles.other(
            "P",
            "paragraph",
            "",
            &format!("<style:paragraph-properties{look}/><style:text-properties{end}/>"),
        );
        let mut out = format!("<text:p{}>", attr("text:style-name", style));
        let mut first = true;
        for run in &paragraph.runs {
            if run.math.is_some() {
                self.lost.add("equations in shapes, which become text");
            }
            let look = self.run_look(shape, body, &run.look);
            let style =
                self.styles
                    .other("T", "text", "", &format!("<style:text-properties{look}/>"));
            let _ = write!(out, "<text:span{}>", attr("text:style-name", style));
            let text = match &run.math {
                Some(equation) => zcel_core::math::linear::write(equation),
                None => run.text.clone(),
            };
            put_text(&mut out, &text, "<text:line-break/>", first);
            first = text.is_empty() && first;
            out += "</text:span>";
        }
        out + "</text:p>"
    }

    fn run_look(&mut self, shape: &Shape, body: &TextBody, look: &RunLook) -> String {
        if look.outline.is_some()
            || !look.effects.is_none()
            || !matches!(look.fill.as_deref(), None | Some(Fill::Solid(_)))
        {
            self.lost.add(LOOKS);
        }
        let style = shape.style.as_ref();
        let color = match (&look.color, style.and_then(|s| s.text.as_ref())) {
            (Some(color), _) | (None, Some(color)) => color.resolve(&self.colors, Rgba::BLACK),
            (None, None) => Rgba::solid(self.colors[1]),
        };
        let heading = style.is_some_and(|s| s.heading);
        let family = match look.family.as_deref() {
            Some(name) if name.starts_with("+mj") => &self.shapes.major,
            None if heading => &self.shapes.major,
            Some(name) if !name.starts_with("+mn") => name,
            _ => &self.shapes.minor,
        }
        .to_owned();
        self.styles.face(&family);
        let mut out = attr("fo:color", hex(color));
        if color.alpha < 1. {
            out += &attr("loext:opacity", percent(f64::from(color.alpha)));
        }
        let family = xml_text(&family);
        let size = format!("{}pt", (look.size * body.font_scale * 100.).round() / 100.);
        let weight = if look.bold { "bold" } else { "normal" };
        let slant = if look.italic { "italic" } else { "normal" };
        for (space, name, value) in [
            ("style", "font-name", family.as_str()),
            ("fo", "font-size", &size),
            ("fo", "font-weight", weight),
            ("fo", "font-style", slant),
        ] {
            let _ = write!(
                out,
                r#" {space}:{name}="{value}" style:{name}-asian="{value}" style:{name}-complex="{value}""#
            );
        }
        let (line, kind) = match look.underline {
            Underline::None => ("none", "none"),
            Underline::Single => ("solid", "single"),
            Underline::Double => ("solid", "double"),
        };
        out += &attr("style:text-underline-style", line);
        out += &attr("style:text-underline-type", kind);
        let (line, kind) = if look.strike {
            ("solid", "single")
        } else {
            ("none", "none")
        };
        out += &attr("style:text-line-through-style", line);
        out += &attr("style:text-line-through-type", kind);
        if look.raised != 0. {
            // Letters that are raised are two thirds as large.
            let place = format!("{} 66%", percent(look.raised));
            out += &attr("style:text-position", place);
        }
        if look.spacing != 0. {
            out += &attr("fo:letter-spacing", inches(look.spacing / 72.));
        }
        if look.capitals {
            out += r#" fo:text-transform="uppercase""#;
        }
        out
    }

    /// The attributes of a picture's frame and what is in it.
    fn picture(
        &mut self,
        node: &Node,
        shape: &Shape,
        spot: &Spot,
        around: &Around<'_>,
    ) -> Option<(String, String)> {
        let source = child(node, "blipFill")
            .and_then(|b| child(b, "blip"))
            .and_then(|b| around.targets.get(b.get("r:embed")?))
            .filter(|l| !l.external);
        let file = source.and_then(|l| self.objects.picture(&l.target));
        let (Some(source), Some(file)) = (source, file) else {
            self.lost.add("some pictures");
            return None;
        };
        let mut look = match &shape.behind {
            Some(fill) => self.fill(fill, Rgba::BLACK, around),
            None => r#" draw:fill="none""#.into(),
        };
        look += &self.line(shape);
        look += about(node).map_or("", decorative);
        look += &self.effects(shape, PICTURES);
        if !shape.geometry.is_rect() {
            self.lost.add(PICTURES);
        }
        if let Some(Fill::Picture(fill)) = &shape.fill {
            look += &self.picture_look(fill, &source.target);
        }
        let mirror = match (spot.flip_h, spot.flip_v) {
            (false, false) => "none",
            (true, false) => "horizontal",
            (false, true) => "vertical",
            (true, true) => "horizontal vertical",
        };
        look += &attr("style:mirror", mirror);
        let style = self.styles.other(
            "gr",
            "graphic",
            "",
            &format!("<style:graphic-properties{look}/>"),
        );
        Some((
            attr("draw:style-name", style) + &spot.attributes(),
            format!(
                r#"<draw:image{} xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>"#,
                attr("xlink:href", file)
            ),
        ))
    }

    /// How the image of a picture is cropped and coloured.
    fn picture_look(&mut self, fill: &PictureFill, source: &str) -> String {
        let mut out = String::new();
        if fill.crop != [0.; 4] {
            match self.picture_size(source) {
                Some((w, h)) => {
                    let [l, t, r, b] = fill.crop;
                    let sides = [t * h, r * w, b * h, l * w].map(inches);
                    out += &attr("fo:clip", format!("rect({})", sides.join(", ")));
                }
                None => self.lost.add("how some pictures are cropped"),
            }
        }
        if fill.alpha < 1. {
            out += &attr("draw:image-opacity", percent(f64::from(fill.alpha)));
        }
        if fill.lay != PictureLay::Stretch([0.; 4]) || !fill.effects.is_empty() {
            self.lost.add(PICTURES);
        }
        let mut light = false;
        let mut mode = None;
        for tone in &fill.tones {
            match tone {
                Tone::Light { bright, contrast } if !light => {
                    light = true;
                    out += &attr("draw:luminance", percent(*bright));
                    out += &attr("draw:contrast", percent(*contrast));
                }
                Tone::Gray if mode.is_none() => mode = Some("greyscale"),
                Tone::TwoLevel(share) if mode.is_none() && *share == 0.5 => mode = Some("mono"),
                _ => self.lost.add(PICTURES),
            }
        }
        if let Some(mode) = mode {
            out += &attr("draw:color-mode", mode);
        }
        out
    }

    /// The size a picture has of itself, in inches.
    fn picture_size(&mut self, source: &str) -> Option<(f64, f64)> {
        if let Some(size) = self.objects.sizes.get(source) {
            return *size;
        }
        let bytes = self.archive.stream(source, |r| {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(r, &mut bytes)
                .ok()
                .map(|_| bytes)
        });
        let end = source.rsplit_once('.').map(|(_, end)| end);
        let size = bytes
            .flatten()
            .and_then(|b| Picture::from_bytes(b, end))
            .filter(|p| p.pixel_size().is_some_and(|(w, h)| w > 0 && h > 0))
            .map(|p| natural_size(&p));
        self.objects.sizes.insert(source.to_owned(), size);
        size
    }
}

/// How large a picture is at the dots per inch its file says, in inches.
pub(in super::super) fn natural_size(picture: &Picture) -> (f64, f64) {
    let whole = HeaderPicture::new(Arc::new(picture.clone()), String::new());
    (f64::from(whole.width) / 72., f64::from(whole.height) / 72.)
}

/// How wide and how long arrowheads are, in widths of the line.
const SIZES: [f64; 3] = [2., 3., 5.];

/// Where the middle of a gradient is.
fn middle([l, t, r, b]: [f64; 4]) -> String {
    attr("draw:cx", percent((l + r) / 2.)) + &attr("draw:cy", percent((t + b) / 2.))
}

/// A path in whole numbers, with a space after each word.
fn path_text(segments: &[Segment]) -> String {
    let mut out = String::new();
    let n = |v: f64| v.round() as i64;
    for segment in segments {
        let _ = match segment {
            Segment::Move(p) => write!(out, "M {} {} ", n(p.0), n(p.1)),
            Segment::Line(p) => write!(out, "L {} {} ", n(p.0), n(p.1)),
            Segment::Cubic(a, b, c) => write!(
                out,
                "C {} {} {} {} {} {} ",
                n(a.0),
                n(a.1),
                n(b.0),
                n(b.1),
                n(c.0),
                n(c.1)
            ),
            Segment::Close => write!(out, "Z "),
        };
    }
    out
}

/// The outline of a shape, as large as it is.
fn geometry(geometry: &Geometry, spot: &Spot) -> String {
    let mut flips = String::new();
    if spot.flip_h {
        flips += r#" draw:mirror-horizontal="true""#;
    }
    if spot.flip_v {
        flips += r#" draw:mirror-vertical="true""#;
    }
    if geometry.is_rect() {
        // Said so, Excel has a rectangle again and not a form of its own.
        return format!(
            r#"<draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="non-primitive"{flips} draw:enhanced-path="M 0 0 L 21600 0 21600 21600 0 21600 Z N"/>"#
        );
    }
    let (w, h) = (
        (spot.w * INCH).round().max(1.),
        (spot.h * INCH).round().max(1.),
    );
    let outline = geometry.outline(w, h);
    let mut path = String::new();
    for part in &outline.paths {
        if part.fill == PathFill::None {
            path += "F ";
        }
        if !part.stroke {
            path += "S ";
        }
        path += &path_text(&part.segments);
        path += "N ";
    }
    // How much darker or lighter each path is LibreOffice says in a path
    // of its own; Excel reads no further than such a command.
    let shades = outline.paths.iter().map(|p| match p.fill {
        PathFill::None | PathFill::Norm => "",
        PathFill::Darken => "H ",
        PathFill::DarkenLess => "I ",
        PathFill::Lighten => "J ",
        PathFill::LightenLess => "K ",
    });
    let shaded: String = path
        .split_inclusive("N ")
        .zip(shades)
        .flat_map(|(path, shade)| [shade, path])
        .collect();
    let numbers = |list: &[f64]| {
        let list: Vec<String> = list
            .iter()
            .map(|v| (v.round() as i64).to_string())
            .collect();
        list.join(" ")
    };
    let mut out = format!(
        "<draw:enhanced-geometry{}",
        attr("svg:viewBox", format!("0 0 {w} {h}"))
    );
    let known = match geometry {
        Geometry::Preset { name, adjusts } => preset_adjusts(name).map(|all| (name, adjusts, all)),
        Geometry::Custom(_) => None,
    };
    if let Some((name, adjusts, all)) = known {
        out += &attr("draw:type", format!("ooxml-{name}"));
        let values: Vec<String> = all
            .iter()
            .map(|(name, usual)| {
                // Older files call the only adjustment one or the other.
                let twin = match name.as_str() {
                    "adj" => "adj1",
                    "adj1" => "adj",
                    other => other,
                };
                let given = |n: &str| adjusts.iter().find(|(a, _)| a == n).map(|(_, v)| *v);
                given(name).or_else(|| given(twin)).unwrap_or(*usual)
            })
            .map(|v| v.to_string())
            .collect();
        if !values.is_empty() {
            out += &attr("draw:modifiers", values.join(" "));
        }
    } else {
        out += r#" draw:type="non-primitive""#;
    }
    out += &flips;
    out += &attr("draw:enhanced-path", path.trim_end());
    if known.is_none() && shaded != path {
        out += &attr("drawooo:enhanced-path", shaded.trim_end());
    }
    out += &attr("draw:text-areas", numbers(&outline.text));
    if !outline.sites.is_empty() {
        let sites: Vec<f64> = outline
            .sites
            .iter()
            .flat_map(|(x, y, _)| [*x, *y])
            .collect();
        out += &attr("draw:glue-points", numbers(&sites));
    }
    out + "/>"
}

/// What the writer keeps of the theme for shapes.
pub(super) fn theme(xml: Option<&str>) -> ShapeTheme {
    xml.and_then(crate::package::shapes::theme)
        .unwrap_or_default()
}
