//! Shapes, text boxes, connectors, groups and pictures: what a drawing on
//! a sheet is in DrawingML.
//!
//! A shape made by zcel or LibreOffice from one of Excel's says which
//! preset it is (`ooxml-star5`) and is that again. Any other is a path,
//! worked out for the size it has (`outline.rs`), as Excel reads them all.

use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

use zcel_core::shape::geometry::{Geometry, PathFill, preset_adjusts};
use zcel_core::shape::line::preset_dash;
use zcel_core::shape::mark::{Affine, Point, Segment};

use super::super::model::{attr, text_value};
use super::super::source::Lost;
use super::super::xml::{Child, Node};
use super::drawings::{Content, Crop, End, Frame, Hole};
use super::looks::{Looks, inches, rgb};
use super::outline::{self, MAX_PATH, MAX_SEGMENTS, Outline, Part, numbers, svg, view_box};
use super::rules;
use crate::package::escape;

/// The most XML written for the drawings of all sheets: a style stands in
/// a file once for any number of shapes.
const MAX_SHAPES: usize = 128 << 20;

/// Groups inside one another past this many are left out: a package with
/// them nested deeper than its limit would not be read.
const MAX_GROUPS: usize = 40;

/// The longest text of a shape.
const MAX_TEXT: usize = 32_767;

/// Spans inside one another whose styles count.
const MAX_STYLES: usize = 16;

/// What is left out of shapes, in the words of the message.
const DETAILS: &str = "3-D looks and other details of shapes";
const FILLS: &str = "the exact hatching and gradients of some shapes";
const LINKS: &str = "links of shapes and pictures";
const OUTLINES: &str = "the outlines of some shapes";
const TEXTS: &str = "some text of shapes and pictures";
const PRINTED: &str = "which shapes are only printed or only shown";

/// EMU to the inch.
const INCH: f64 = 914_400.;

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
    fn level([x, y, w, h]: [f64; 4]) -> Self {
        Self {
            x: x + w / 2.,
            y: y + h / 2.,
            w,
            h,
            turn: 0.,
            flip_h: false,
            flip_v: false,
        }
    }

    /// This once `map` moved it. What a map slants is not slanted.
    fn moved(mut self, map: &Affine) -> Self {
        (self.x, self.y) = map.apply((self.x, self.y));
        self.w *= map.a.hypot(map.b);
        self.h *= map.c.hypot(map.d);
        self.flip_v ^= map.mirrors();
        // As exact as DrawingML has it: a turn of half a quarter that is
        // written a little short would give its anchor another box.
        let turn = map.b.atan2(map.a).to_degrees() * 60_000.;
        self.turn = turn.round().rem_euclid(21_600_000.) / 60_000.;
        self
    }

    fn is_sideways(&self) -> bool {
        let place = zcel_core::shape::Place {
            turn: self.turn,
            ..Default::default()
        };
        place.is_sideways()
    }

    /// The box its anchor has, which is around it turned to the nearest
    /// quarter: left, top, width and height.
    pub(super) fn anchor(&self) -> [f64; 4] {
        let (w, h) = if self.is_sideways() {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        };
        [self.x - w / 2., self.y - h / 2., w, h]
    }

    fn xfrm(&self) -> String {
        let mut out = String::from("<a:xfrm");
        if self.turn != 0. {
            out += &attr("rot", (self.turn * 60_000.).round() as i64);
        }
        if self.flip_h {
            out += r#" flipH="1""#;
        }
        if self.flip_v {
            out += r#" flipV="1""#;
        }
        let _ = write!(
            out,
            r#"><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>"#,
            emu(self.x - self.w / 2.),
            emu(self.y - self.h / 2.),
            emu(self.w).max(0),
            emu(self.h).max(0)
        );
        out
    }
}

fn emu(inches: f64) -> i64 {
    (inches * INCH).round().clamp(-2e10, 2e10) as i64
}

/// `100%` or `1`, as a share.
fn share(text: &str) -> Option<f64> {
    let text = text.trim();
    let value = match text.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f64>().ok()? / 100.,
        None => text.parse().ok()?,
    };
    value.is_finite().then_some(value)
}

/// A share in thousandths of a percent.
fn thousandths(share: f64) -> i64 {
    (share * 1e5).round().clamp(-1e9, 1e9) as i64
}

/// What styles say that shapes and their text show. A style is read once
/// and only for these, so that many can have one parent with much in it.
const SAID: &[&str] = &[
    "draw:fill",
    "draw:fill-color",
    "draw:fill-gradient-name",
    "draw:fill-hatch-name",
    "draw:fill-hatch-solid",
    "draw:fill-image-name",
    "draw:opacity",
    "style:repeat",
    "draw:stroke",
    "draw:stroke-dash",
    "svg:stroke-width",
    "svg:stroke-color",
    "svg:stroke-opacity",
    "draw:stroke-linejoin",
    "svg:stroke-linecap",
    "draw:marker-start",
    "draw:marker-end",
    "draw:marker-start-width",
    "draw:marker-end-width",
    "draw:shadow",
    "draw:shadow-offset-x",
    "draw:shadow-offset-y",
    "draw:shadow-color",
    "draw:shadow-opacity",
    "loext:shadow-blur",
    "loext:glow-radius",
    "loext:glow-color",
    "loext:glow-transparency",
    "loext:softedge-radius",
    "loext:decorative",
    "draw:decorative",
    "fo:padding",
    "fo:padding-left",
    "fo:padding-top",
    "fo:padding-right",
    "fo:padding-bottom",
    "fo:wrap-option",
    "draw:textarea-vertical-align",
    "draw:textarea-horizontal-align",
    "draw:auto-grow-height",
    "draw:fit-to-size",
    "style:writing-mode",
    "loext:writing-mode",
    "fo:clip",
    "style:mirror",
    "draw:luminance",
    "draw:contrast",
    "draw:image-opacity",
    "draw:color-mode",
    "fo:text-align",
    "fo:margin-left",
    "fo:margin-right",
    "fo:margin-top",
    "fo:margin-bottom",
    "fo:text-indent",
    "fo:line-height",
    "fo:color",
    "loext:opacity",
    "style:font-name",
    "fo:font-family",
    "fo:font-size",
    "fo:font-weight",
    "fo:font-style",
    "style:text-underline-style",
    "style:text-underline-type",
    "style:text-underline-width",
    "style:text-line-through-style",
    "style:text-line-through-type",
    "style:text-position",
    "fo:letter-spacing",
    "fo:text-transform",
    "fo:font-variant",
    "style:use-window-font-color",
    "fo:min-height",
    "fo:min-width",
    "loext:reflection",
    "draw:opacity-name",
    "draw:gamma",
    "draw:red",
    "draw:green",
    "draw:blue",
    "draw:color-inversion",
    "style:columns",
    "fo:background-color",
    "style:text-outline",
    "fo:text-shadow",
    "style:font-relief",
    "style:text-emphasize",
    "style:text-scale",
    "loext:glow-text-radius",
];

/// Those of `SAID` that zcel has no form for, and what they say when they
/// ask for nothing.
const UNSHOWN: &[(&str, &[&str])] = &[
    ("loext:reflection", &["false"]),
    ("draw:opacity-name", &[""]),
    ("draw:gamma", &["100%", "1"]),
    ("draw:red", &["0%"]),
    ("draw:green", &["0%"]),
    ("draw:blue", &["0%"]),
    ("draw:color-inversion", &["false"]),
    ("draw:fit-to-size", &["false", "shrink-to-fit"]),
    ("style:columns", &["0", "1"]),
    ("fo:background-color", &["transparent"]),
    ("style:text-outline", &["false"]),
    ("fo:text-shadow", &["none"]),
    ("style:font-relief", &["none"]),
    ("style:text-emphasize", &["none"]),
    ("style:text-scale", &["100%"]),
    ("loext:glow-text-radius", &["0in", "0cm"]),
];

/// The longest value kept: a name of a style or a file, at most.
const MAX_VALUE: usize = 1024;

/// All a style and its parents say.
#[derive(Debug, Clone, Default)]
pub(super) struct Said {
    /// What this is known by, for what is made of it.
    number: usize,
    /// By their places in `SAID`.
    values: Vec<(u8, Rc<str>)>,
}

impl Said {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        let at = SAID.iter().position(|n| *n == name)?;
        let found = self.values.iter().find(|(n, _)| usize::from(*n) == at);
        found.map(|(_, value)| &**value)
    }

    fn length(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(inches)
    }

    fn share(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(share)
    }

    /// Whether it asks for something that has no form here.
    pub(super) fn is_more_than_shown(&self) -> bool {
        let asks = |(name, nothing): &(&str, &[&str])| {
            self.get(name).is_some_and(|v| !nothing.contains(&v))
        };
        UNSHOWN.iter().any(asks)
    }

    fn set(&mut self, at: u8, value: Rc<str>) {
        match self.values.iter_mut().find(|(n, _)| *n == at) {
            Some((_, old)) => *old = value,
            None => self.values.push((at, value)),
        }
    }

    /// Takes what an element with properties says.
    pub(super) fn put(&mut self, node: &Node) {
        // Room around a shape is no margin of its paragraphs, nor is theirs
        // room in it.
        let other = if node.is("style:graphic-properties") {
            "fo:margin"
        } else {
            "fo:padding"
        };
        for (name, value) in &node.tag.attrs {
            if let Some(at) = SAID.iter().position(|n| n == name)
                && value.len() <= MAX_VALUE
                && !name.starts_with(other)
            {
                self.set(at as u8, value.as_str().into());
            }
        }
        let columns = node.child("style:columns");
        if let Some(count) = columns.and_then(|c| c.get("fo:column-count"))
            && let Some(at) = SAID.iter().position(|n| *n == "style:columns")
        {
            self.set(at as u8, count.into());
        }
    }
}

/// How the inside of a shape is painted.
#[derive(Debug, Clone)]
pub(super) enum Fill {
    Xml(Rc<str>),
    /// A picture: where it is, what stands before and after its id.
    Picture(Rc<str>, Rc<str>),
}

/// How a shape of a style looks, in DrawingML.
#[derive(Debug)]
struct Look {
    fill: Fill,
    line: String,
    effects: String,
    /// `<a:bodyPr>`, whole but for how far the text is turned.
    body: String,
}

/// What reads the shapes of a file.
#[derive(Default)]
pub(super) struct Shapes {
    /// By whether they are automatic, their families and names.
    styles: HashMap<(bool, &'static str, String), Rc<Said>>,
    /// One over another, by their numbers.
    over: HashMap<(usize, usize), Rc<Said>>,
    looks: HashMap<(usize, bool), Rc<Look>>,
    runs: HashMap<usize, Rc<str>>,
    count: usize,
    written: usize,
}

/// What the shapes of one sheet share.
#[derive(Debug, Default)]
pub(super) struct Ids {
    /// The objects that connectors can be joined to, by their names in the
    /// file: their ids and how many points they can be joined at.
    pub known: HashMap<String, (usize, usize)>,
    last: usize,
}

impl Ids {
    fn next(&mut self) -> usize {
        // One is the sheet's own.
        self.last = self.last.max(1) + 1;
        self.last
    }
}

/// An object made: its element and where it is.
struct Made {
    xml: String,
    spot: Spot,
}

/// The outline a shape gets, and how many points there are to join at.
struct Form {
    xml: String,
    sites: usize,
}

impl Form {
    fn preset(name: &str, adjusts: &[(&str, f64)]) -> Self {
        let mut xml = format!(r#"<a:prstGeom prst="{name}"><a:avLst>"#);
        for (name, value) in adjusts {
            let value = value.round().clamp(-2e9, 2e9) as i64;
            let _ = write!(xml, r#"<a:gd name="{name}" fmla="val {value}"/>"#);
        }
        xml += "</a:avLst></a:prstGeom>";
        let outline = Geometry::preset(name).outline(1., 1.);
        Self {
            xml,
            sites: outline.sites.len(),
        }
    }

    /// An outline of its own for a shape `w` by `h` EMU.
    fn custom(outline: &Outline, w: f64, h: f64) -> Self {
        if is_rect(outline, w, h) {
            return Self::preset("rect", &[]);
        }
        let n = |v: f64| v.round().clamp(-2e10, 2e10) as i64;
        let at = |(x, y): Point| format!(r#"<a:pt x="{}" y="{}"/>"#, n(x), n(y));
        let mut xml = String::from("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst>");
        for (x, y) in &outline.sites {
            // Lines leave by the side that is nearest.
            let (across, down) = (x / w - 0.5, y / h - 0.5);
            let quarters = match (across.abs() > down.abs(), across > 0., down > 0.) {
                (true, true, _) => 0,
                (true, false, _) => 2,
                (false, _, true) => 1,
                (false, _, false) => 3,
            };
            let _ = write!(
                xml,
                r#"<a:cxn ang="{}"><a:pos x="{}" y="{}"/></a:cxn>"#,
                quarters * 5_400_000,
                n(*x),
                n(*y)
            );
        }
        let [l, t, r, b] = outline.text.map(n);
        let _ = write!(
            xml,
            r#"</a:cxnLst><a:rect l="{l}" t="{t}" r="{r}" b="{b}"/><a:pathLst>"#
        );
        for part in &outline.parts {
            let _ = write!(xml, r#"<a:path w="{}" h="{}""#, n(w), n(h));
            xml += match part.fill {
                PathFill::None => r#" fill="none""#,
                PathFill::Norm => "",
                PathFill::Lighten => r#" fill="lighten""#,
                PathFill::LightenLess => r#" fill="lightenLess""#,
                PathFill::Darken => r#" fill="darken""#,
                PathFill::DarkenLess => r#" fill="darkenLess""#,
            };
            if !part.stroked {
                xml += r#" stroke="0""#;
            }
            xml.push('>');
            // Every path starts by going somewhere.
            if !matches!(part.segments.first(), Some(Segment::Move(_))) {
                let _ = write!(xml, "<a:moveTo>{}</a:moveTo>", at((0., 0.)));
            }
            for segment in &part.segments {
                let _ = match segment {
                    Segment::Move(p) => write!(xml, "<a:moveTo>{}</a:moveTo>", at(*p)),
                    Segment::Line(p) => write!(xml, "<a:lnTo>{}</a:lnTo>", at(*p)),
                    Segment::Cubic(a, b, c) => write!(
                        xml,
                        "<a:cubicBezTo>{}{}{}</a:cubicBezTo>",
                        at(*a),
                        at(*b),
                        at(*c)
                    ),
                    Segment::Close => write!(xml, "<a:close/>"),
                };
            }
            xml += "</a:path>";
        }
        xml += "</a:pathLst></a:custGeom>";
        Self {
            xml,
            sites: outline.sites.len(),
        }
    }
}

/// Where lines are joined to a shape that does not say it: the middles of
/// its sides, as Excel counts them.
fn sides(w: f64, h: f64) -> Vec<Point> {
    vec![(w / 2., 0.), (0., h / 2.), (w / 2., h), (w, h / 2.)]
}

/// Whether an outline is all of a box `w` by `h`.
fn is_rect(outline: &Outline, w: f64, h: f64) -> bool {
    let near = |a: Point, b: Point| (a.0 - b.0).abs() < 2. && (a.1 - b.1).abs() < 2.;
    let [
        Part {
            fill: PathFill::Norm,
            stroked: true,
            segments,
            ..
        },
    ] = &outline.parts[..]
    else {
        return false;
    };
    let corners = match segments[..] {
        [
            Segment::Move(a),
            Segment::Line(b),
            Segment::Line(c),
            Segment::Line(d),
            Segment::Close,
        ] => [a, b, c, d],
        // Some go back to the start before they close.
        [
            Segment::Move(a),
            Segment::Line(b),
            Segment::Line(c),
            Segment::Line(d),
            Segment::Line(e),
            Segment::Close,
        ] if near(a, e) => [a, b, c, d],
        _ => return false,
    };
    let [l, t, r, b2] = outline.text;
    let box_of = [(0., 0.), (w, 0.), (w, h), (0., h)];
    corners.iter().zip(box_of).all(|(a, b)| near(*a, b))
        && near((l, t), (0., 0.))
        && near((r, b2), (w, h))
}

/// What reads the shapes in one anchor.
pub(super) struct Reader<'a> {
    pub shapes: &'a mut Shapes,
    pub looks: &'a Looks,
    pub lost: &'a mut Lost,
    pub ids: &'a mut Ids,
    pub cell: Option<(u32, u32)>,
    /// What is only known once the whole file is read, in the order the
    /// XML has places for it.
    holes: Vec<Hole>,
    frames: Vec<Frame>,
}

impl<'a> Reader<'a> {
    pub(super) fn new(
        shapes: &'a mut Shapes,
        looks: &'a Looks,
        lost: &'a mut Lost,
        ids: &'a mut Ids,
        cell: Option<(u32, u32)>,
    ) -> Self {
        Self {
            shapes,
            looks,
            lost,
            ids,
            cell,
            holes: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// What `node`, a drawing, shows. What zcel has no form for goes to
    /// `lost`.
    pub(super) fn read(mut self, node: &Node) -> Vec<Frame> {
        // A link around drawings, which no drawing has here.
        if node.is("draw:a") {
            self.lost.add(LINKS);
            let mut out = Vec::new();
            for node in node.nodes() {
                let (shapes, lost, ids) = (&mut *self.shapes, &mut *self.lost, &mut *self.ids);
                out.extend(Reader::new(shapes, self.looks, lost, ids, self.cell).read(node));
            }
            return out;
        }
        if let Some(made) = self.object(node, 0) {
            let content = Content::Object(made.xml, std::mem::take(&mut self.holes));
            let frame = self.frame(node, &made.spot, content);
            self.frames.insert(0, frame);
        }
        self.frames
    }

    fn frame(&self, node: &Node, spot: &Spot, content: Content) -> Frame {
        let cells = node.get("table:end-cell-address");
        let cells = cells.filter(|a| a.len() <= MAX_VALUE);
        let end = cells.and_then(rules::cells).map(|[_, row, _, col]| {
            // The end is that of the shape before it is turned, which only
            // on its side has another box, and that of all a group shows,
            // where here its members count as they are before they turn.
            if spot.is_sideways() || (node.is("draw:g") && has_turned(node)) {
                return End::Box;
            }
            let far = |name: &str| node.get(name).and_then(inches).unwrap_or(0.);
            End::Cell(row, col, [far("table:end-x"), far("table:end-y")])
        });
        Frame {
            cell: self.cell,
            rect: spot.anchor(),
            order: node.get("draw:z-index").and_then(|z| z.parse().ok()),
            end,
            prints: display(node) != Some("screen"),
            content,
        }
    }

    fn object(&mut self, node: &Node, depth: usize) -> Option<Made> {
        if self.shapes.written > MAX_SHAPES {
            self.lost.add("some shapes");
            return None;
        }
        let holes = self.holes.len();
        let made = match node.tag.name.as_str() {
            "draw:control" => {
                self.lost.add("form controls");
                None
            }
            "draw:g" => self.group(node, depth),
            "draw:connector" => self.connector(node),
            "draw:line" | "draw:measure" => self.line(node),
            "draw:frame" => match node.child("draw:text-box") {
                Some(text) => self.shape(node, text),
                None => self.picture(node, depth),
            },
            "draw:custom-shape"
            | "draw:rect"
            | "draw:ellipse"
            | "draw:circle"
            | "draw:polygon"
            | "draw:polyline"
            | "draw:path"
            | "draw:regular-polygon"
            | "draw:caption" => self.shape(node, node),
            "svg:title"
            | "svg:desc"
            | "draw:glue-point"
            | "office:event-listeners"
            | "office:annotation" => None,
            _ => {
                self.lost.add("some shapes");
                None
            }
        };
        match &made {
            Some(made) => self.shapes.written += made.xml.len(),
            None => self.holes.truncate(holes),
        }
        made
    }

    /// The `cNvPr` of an object, whose id others can name.
    fn about(&mut self, node: &Node, sites: usize) -> String {
        let id = self.ids.next();
        if let Some(name) = node.get("draw:id").or_else(|| node.get("xml:id"))
            && name.len() <= MAX_VALUE
        {
            self.ids.known.entry(name.to_owned()).or_insert((id, sites));
        }
        if display(node) == Some("printer") {
            self.lost.add(PRINTED);
        }
        if node.get("table:table-background") == Some("true") {
            self.lost.add("that some shapes are behind the cells");
        }
        let events = node.child("office:event-listeners");
        if events.is_some_and(|e| e.nodes().next().is_some()) {
            self.lost.add("macros");
        }
        if node.child("draw:image-map").is_some() {
            self.lost.add(LINKS);
        }
        let said = self.said(node);
        let decorative = ["loext:decorative", "draw:decorative"]
            .iter()
            .any(|n| node.get(n).or_else(|| said.get(n)) == Some("true"));
        about(node, id, decorative)
    }

    fn group(&mut self, node: &Node, depth: usize) -> Option<Made> {
        if depth >= MAX_GROUPS {
            self.lost.add("some groups of shapes");
            return None;
        }
        let about = self.about(node, 0);
        let mut inside = String::new();
        let mut around: Option<[f64; 4]> = None;
        for member in node.nodes() {
            // Printed or not is said of all of it.
            if display(member) == Some("screen") {
                self.lost.add(PRINTED);
            }
            let Some(made) = self.object(member, depth + 1) else {
                continue;
            };
            inside += &made.xml;
            let [x, y, w, h] = made.spot.anchor();
            around = Some(match around {
                None => [x, y, x + w, y + h],
                Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x + w), b.max(y + h)],
            });
        }
        let [l, t, r, b] = around?;
        let spot = Spot::level([l, t, r - l, b - t]);
        let place = spot.xfrm();
        let own = place
            .replace("a:off", "a:chOff")
            .replace("a:ext", "a:chExt");
        // The plane its members are in is the sheet's.
        let own = own
            .trim_start_matches("<a:xfrm>")
            .trim_end_matches("</a:xfrm>");
        let place = place.trim_end_matches("</a:xfrm>");
        Some(Made {
            xml: format!(
                "<xdr:grpSp><xdr:nvGrpSpPr>{about}<xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>{place}{own}</a:xfrm></xdr:grpSpPr>{inside}</xdr:grpSp>"
            ),
            spot,
        })
    }

    /// The place of an object with a box.
    fn spot(&mut self, node: &Node, said: &Said) -> Spot {
        let get = |name: &str| node.get(name).and_then(inches);
        let round = |small: &str| get(small).or_else(|| get("svg:r")).map(|r| r * 2.);
        let text = node.child("draw:text-box");
        let least = |name: &str| {
            let own = text.and_then(|t| t.get(name)).and_then(inches);
            own.or_else(|| said.length(name)).unwrap_or(0.)
        };
        let width = get("svg:width").or_else(|| round("svg:rx"));
        let height = get("svg:height").or_else(|| round("svg:ry"));
        let width = width.unwrap_or_else(|| least("fo:min-width")).max(0.);
        let height = height.unwrap_or_else(|| least("fo:min-height")).max(0.);
        let start = |edge: &str, middle: &str, size: f64| {
            get(edge).or_else(|| get(middle).map(|m| m - size / 2.))
        };
        let level = Spot::level([
            start("svg:x", "svg:cx", width).unwrap_or(0.),
            start("svg:y", "svg:cy", height).unwrap_or(0.),
            width,
            height,
        ]);
        match node.get("draw:transform") {
            Some(map) => {
                let map = transform(map);
                if map.slants {
                    self.lost.add(DETAILS);
                }
                level.moved(&map.step)
            }
            None => level,
        }
    }

    /// The style of a drawing.
    fn said(&mut self, node: &Node) -> Rc<Said> {
        let name = node.get("draw:style-name").unwrap_or_default();
        self.shapes.style(self.looks, "graphic", name)
    }

    /// A shape or a text box, whose text is in `text`.
    fn shape(&mut self, node: &Node, text: &Node) -> Option<Made> {
        let said = self.said(node);
        let mut spot = self.spot(node, &said);
        let (w, h) = (spot.w * INCH, spot.h * INCH);
        let is_box = !std::ptr::eq(node, text);
        let form = if is_box {
            Form::preset("rect", &[])
        } else {
            self.form(node, &mut spot, (w, h))
        };
        let about = self.about(node, form.sites);
        let look = self.look(&said, is_box);
        let fill = self.fill(&look.fill);
        // LibreOffice says apart what all the text of a shape looks like.
        let base = match node.get("draw:text-style-name") {
            Some(name) => {
                let own = self.shapes.style(self.looks, "paragraph", name);
                self.shapes.join(&said, &own)
            }
            None => said,
        };
        let words = self.text(text, &base);
        // How far the text is turned in the shape, against the clock.
        let turned = node
            .child("draw:enhanced-geometry")
            .and_then(|g| g.get("draw:text-rotate-angle"))
            .and_then(|a| a.parse::<f64>().ok())
            .map(|a| (-a).rem_euclid(360.) * 60_000.)
            .filter(|a| a.is_finite() && *a != 0.);
        let turned = turned.map_or(String::new(), |a| attr("rot", a.round() as i64));
        let body = look
            .body
            .replacen("<a:bodyPr", &format!("<a:bodyPr{turned}"), 1);
        let kind = if is_box { r#" txBox="1""# } else { "" };
        Some(Made {
            xml: format!(
                r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr>{about}<xdr:cNvSpPr{kind}/></xdr:nvSpPr><xdr:spPr>{}{}{fill}{}{}</xdr:spPr><xdr:txBody>{}<a:lstStyle/>{words}</xdr:txBody></xdr:sp>"#,
                spot.xfrm(),
                form.xml,
                look.line,
                look.effects,
                body
            ),
            spot,
        })
    }

    /// The outline of a shape `w` by `h` EMU.
    fn form(&mut self, node: &Node, spot: &mut Spot, (w, h): (f64, f64)) -> Form {
        let mut long = ["draw:points", "svg:d"]
            .iter()
            .any(|n| node.get(n).is_some_and(|t| t.len() > MAX_PATH));
        let points = node.get("draw:points").filter(|_| !long);
        let mut list = |segments: Vec<Segment>, filled: bool| {
            long |= segments.len() > MAX_SEGMENTS
                || (segments.is_empty()
                    && node.get("svg:d").is_some_and(|d| d.len() >= outline::LONG));
            if long {
                return Form::preset("rect", &[]);
            }
            let fill = if filled {
                PathFill::Norm
            } else {
                PathFill::None
            };
            let outline = Outline {
                parts: vec![Part::of(fill, segments)],
                text: [0., 0., w, h],
                sites: sides(w, h),
            };
            Form::custom(&outline, w, h)
        };
        // From the space of a view box to the shape.
        let from_box = |segments: &[Segment]| {
            let [x, y, own_w, own_h] = view_box(node.get("svg:viewBox")).unwrap_or([0., 0., w, h]);
            Affine::translate(-x, -y)
                .then(Affine::scale(w / own_w.max(1e-9), h / own_h.max(1e-9)))
                .path(segments)
        };
        let form = match node.tag.name.as_str() {
            "draw:custom-shape" => {
                let Some(geometry) = node.child("draw:enhanced-geometry") else {
                    return Form::preset("rect", &[]);
                };
                let is = |name: &str| geometry.get(name) == Some("true");
                spot.flip_h ^= is("draw:mirror-horizontal");
                spot.flip_v ^= is("draw:mirror-vertical");
                self.enhanced(geometry, w, h)
            }
            "draw:ellipse" | "draw:circle" => {
                let kind = match node.get("draw:kind") {
                    Some("section") => "pie",
                    Some("cut") => "chord",
                    Some("arc") => "arc",
                    _ => return Form::preset("ellipse", &[]),
                };
                // Degrees against the clock, where Excel counts with it.
                let angle = |name: &str| {
                    let degrees = node.get(name).and_then(|a| a.parse::<f64>().ok());
                    let degrees = degrees.filter(|d| d.is_finite()).unwrap_or(0.);
                    (-degrees).rem_euclid(360.) * 60_000.
                };
                let ends = [
                    ("adj1", angle("draw:end-angle")),
                    ("adj2", angle("draw:start-angle")),
                ];
                Form::preset(kind, &ends)
            }
            "draw:polygon" | "draw:polyline" => {
                let closed = node.is("draw:polygon");
                let list_of = numbers(points.unwrap_or_default());
                let mut segments: Vec<Segment> = list_of
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(i, p)| match i {
                        0 => Segment::Move((p[0], p[1])),
                        _ => Segment::Line((p[0], p[1])),
                    })
                    .collect();
                if closed {
                    segments.push(Segment::Close);
                }
                list(from_box(&segments), closed)
            }
            "draw:path" => {
                let segments = svg(node.get("svg:d").unwrap_or_default());
                let closed = matches!(segments.last(), Some(Segment::Close));
                list(from_box(&segments), closed)
            }
            "draw:regular-polygon" => {
                let corners = node.tag.count("draw:corners").clamp(3, 1000);
                let concave = node.get("draw:concave") == Some("true");
                let sharp = node.get("draw:sharpness").and_then(share).unwrap_or(0.);
                let inner = 1. - sharp.clamp(0., 1.);
                let count = if concave { corners * 2 } else { corners };
                let mut segments: Vec<Segment> = (0..count)
                    .map(|i| {
                        let angle = f64::from(i) / f64::from(count) * std::f64::consts::TAU;
                        let far = if concave && i % 2 == 1 { inner } else { 1. };
                        let at = (
                            w / 2. * (1. + far * angle.sin()),
                            h / 2. * (1. - far * angle.cos()),
                        );
                        if i == 0 {
                            Segment::Move(at)
                        } else {
                            Segment::Line(at)
                        }
                    })
                    .collect();
                segments.push(Segment::Close);
                list(segments, true)
            }
            "draw:caption" => {
                let to = |name: &str, size: f64| {
                    let at = node.get(name).and_then(inches).unwrap_or(0.) * INCH;
                    if size > 0. { at / size * 1e5 } else { 0. }
                };
                let (x, y) = (to("draw:caption-point-x", w), to("draw:caption-point-y", h));
                let from = if x < 0. {
                    0.
                } else if x > 1e5 {
                    1e5
                } else {
                    5e4
                };
                let side = if (0. ..=1e5).contains(&x) {
                    if y < 0. { 0. } else { 1e5 }
                } else {
                    5e4
                };
                let ends = [("adj1", side), ("adj2", from), ("adj3", y), ("adj4", x)];
                Form::preset("borderCallout1", &ends)
            }
            _ => {
                let round = node.get("draw:corner-radius").and_then(inches);
                match round.filter(|r| *r > 0. && w > 0. && h > 0.) {
                    Some(radius) => {
                        let share = (radius * INCH / w.min(h) * 1e5).min(5e4);
                        Form::preset("roundRect", &[("adj", share)])
                    }
                    None => Form::preset("rect", &[]),
                }
            }
        };
        if long {
            self.lost.add(OUTLINES);
        }
        form
    }

    fn enhanced(&mut self, geometry: &Node, w: f64, h: f64) -> Form {
        let kind = geometry.get("draw:type").unwrap_or_default();
        let is = |name: &str| geometry.get(name) == Some("true");
        if is("draw:extrusion") || is("draw:text-path") {
            self.lost.add(DETAILS);
        }
        let values = || numbers(geometry.get("draw:modifiers").unwrap_or_default());
        if let Some(name) = kind.strip_prefix("ooxml-")
            && let Some(usual) = preset_adjusts(name)
        {
            let values = values();
            let given: Vec<(&str, f64)> = usual
                .iter()
                .zip(&values)
                .filter(|((_, usual), value)| usual != *value)
                .map(|((name, _), value)| (name.as_str(), *value))
                .collect();
            return Form::preset(name, &given);
        }
        let outline = (w > 0. && h > 0.)
            .then(|| outline::enhanced(geometry, w, h))
            .flatten();
        if let Some(mut outline) = outline.filter(|o| !o.parts.is_empty()) {
            if outline.sites.is_empty() {
                outline.sites = sides(w, h);
            }
            return Form::custom(&outline, w, h);
        }
        let path = geometry.get("draw:enhanced-path").unwrap_or_default();
        if path.len() >= outline::LONG && w > 0. && h > 0. {
            self.lost.add(OUTLINES);
        }
        // Without a path it is known by its name.
        let first = values().first().copied();
        let adjusted = |name: &str, form: &str, usual: f64| {
            let value = first.unwrap_or(usual) / 21_600. * 1e5;
            Form::preset(form, &[(name, value)])
        };
        match kind {
            "ellipse" => Form::preset("ellipse", &[]),
            "diamond" => Form::preset("diamond", &[]),
            "right-triangle" => Form::preset("rtTriangle", &[]),
            "isosceles-triangle" => adjusted("adj", "triangle", 10_800.),
            "round-rectangle" => adjusted("adj", "roundRect", 3600.),
            "rectangle" => Form::preset("rect", &[]),
            _ => {
                if geometry.get("draw:enhanced-path").is_none() {
                    self.lost.add(OUTLINES);
                }
                Form::preset("rect", &[])
            }
        }
    }

    /// The ends of a line, in inches.
    fn ends(&self, node: &Node) -> (Point, Point) {
        let get = |name: &str| node.get(name).and_then(inches).unwrap_or(0.);
        let ends = (
            (get("svg:x1"), get("svg:y1")),
            (get("svg:x2"), get("svg:y2")),
        );
        match node.get("draw:transform") {
            Some(map) => {
                let map = transform(map).step;
                (map.apply(ends.0), map.apply(ends.1))
            }
            None => ends,
        }
    }

    fn line(&mut self, node: &Node) -> Option<Made> {
        let (from, to) = self.ends(node);
        let spot = between(from, to);
        let said = self.said(node);
        let about = self.about(node, 0);
        let look = self.look(&said, false);
        self.words_lost(node);
        Some(Made {
            xml: format!(
                r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr>{about}<xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{}{}<a:noFill/>{}{}</xdr:spPr></xdr:sp>"#,
                spot.xfrm(),
                Form::preset("line", &[]).xml,
                look.line,
                look.effects
            ),
            spot,
        })
    }

    /// Lines have no text here.
    fn words_lost(&mut self, node: &Node) {
        let mut texts = node.all("text:p").map(Node::text);
        // A measure without any shows how long it is.
        if node.is("draw:measure") || texts.any(|t| !t.trim().is_empty()) {
            self.lost.add("the text of lines");
        }
    }

    fn connector(&mut self, node: &Node) -> Option<Made> {
        let (from, to) = self.ends(node);
        let mut route = svg(node.get("svg:d").unwrap_or_default());
        let curved = node.get("draw:type") == Some("curve");
        if route.is_empty() {
            // The points at the top and the bottom are even.
            let down = |name: &str| matches!(node.get(name), Some("0" | "2"));
            let ways = (down("draw:start-glue-point"), down("draw:end-glue-point"));
            route = shortest(from, to, ways, curved);
        }
        let (form, spot) = match node.get("draw:type") {
            Some("line") => (Form::preset("straightConnector1", &[]), between(from, to)),
            _ => routed(&route, curved, from, to),
        };
        let said = self.said(node);
        let about = self.about(node, 0);
        let look = self.look(&said, false);
        self.words_lost(node);
        let mut joins = String::new();
        for (end, name) in [("stCxn", "start"), ("endCxn", "end")] {
            let shape = node.get(&format!("draw:{name}-shape"));
            let point = node.get(&format!("draw:{name}-glue-point"));
            let point = point.and_then(|p| p.parse::<usize>().ok());
            if let (Some(shape), Some(point)) = (shape, point)
                && shape.len() <= MAX_VALUE
            {
                joins.push(Hole::MARK);
                self.holes.push(Hole::Join {
                    end,
                    shape: shape.to_owned(),
                    point,
                });
            }
        }
        Some(Made {
            xml: format!(
                r#"<xdr:cxnSp macro=""><xdr:nvCxnSpPr>{about}<xdr:cNvCxnSpPr>{joins}</xdr:cNvCxnSpPr></xdr:nvCxnSpPr><xdr:spPr>{}{}{}{}</xdr:spPr></xdr:cxnSp>"#,
                spot.xfrm(),
                form.xml,
                look.line,
                look.effects
            ),
            spot,
        })
    }

    /// A picture, or a chart, which is a drawing of its own even in a
    /// group.
    fn picture(&mut self, node: &Node, depth: usize) -> Option<Made> {
        let said = self.said(node);
        let mut spot = self.spot(node, &said);
        let href = |n: &Node| n.get("xlink:href").map(str::to_owned);
        if let Some(chart) = node.child("draw:object").and_then(href) {
            if depth > 0 {
                self.lost.add("that some charts are in groups");
            }
            let about = self.about(node, 4);
            let content = Content::Chart {
                href: chart,
                id: self.ids.last,
                about,
            };
            self.frames.push(self.frame(node, &spot, content));
            return None;
        }
        for way in said
            .get("style:mirror")
            .unwrap_or_default()
            .split_ascii_whitespace()
        {
            match way {
                "horizontal" => spot.flip_h = !spot.flip_h,
                "vertical" => spot.flip_v = !spot.flip_v,
                _ => {}
            }
        }
        let mut texts = node.all("draw:image").flat_map(|i| i.all("text:p"));
        if texts.any(|t| !t.text().trim().is_empty()) {
            self.lost.add(TEXTS);
        }
        let about = self.about(node, 4);
        let id = self.ids.last;
        let look = self.look(&said, true);
        let mut inside = String::new();
        if let Some(alpha) = said.share("draw:image-opacity").filter(|a| *a < 1.) {
            let _ = write!(
                inside,
                r#"<a:alphaModFix amt="{}"/>"#,
                thousandths(alpha.max(0.))
            );
        }
        match said.get("draw:color-mode") {
            Some("greyscale") => inside += "<a:grayscl/>",
            Some("mono") => inside += r#"<a:biLevel thresh="50000"/>"#,
            Some("watermark") => inside += r#"<a:lum bright="70000" contrast="-70000"/>"#,
            _ => {}
        }
        let light = |name: &str| said.share(name).unwrap_or(0.).clamp(-1., 1.);
        let (bright, contrast) = (light("draw:luminance"), light("draw:contrast"));
        if (bright, contrast) != (0., 0.) {
            let _ = write!(
                inside,
                r#"<a:lum bright="{}" contrast="{}"/>"#,
                thousandths(bright),
                thousandths(contrast)
            );
        }
        let before = format!(
            r#"<xdr:pic><xdr:nvPicPr>{about}<xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed=""#
        );
        self.holes.push(Hole::Image {
            hrefs: node.all("draw:image").filter_map(href).collect(),
            before,
            after: format!(r#"">{inside}</a:blip>"#),
            crop: said.get("fo:clip").and_then(clip),
            instead: None,
            id,
        });
        let fill = self.fill(&look.fill);
        // Every picture of a file with none of this said looks as it did.
        let fill = if fill == "<a:noFill/>" { "" } else { &fill };
        let line = look.line.as_str();
        let line = if line == NO_LINE { "" } else { line };
        // The rest is in the hole too: without its image there is no
        // picture.
        let xml = format!(
            r#"{}<a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr>{}{}{fill}{line}{}</xdr:spPr></xdr:pic>"#,
            Hole::MARK,
            spot.xfrm(),
            Form::preset("rect", &[]).xml,
            look.effects
        );
        Some(Made { xml, spot })
    }

    /// The XML of a fill, with a hole for its picture.
    fn fill(&mut self, fill: &Fill) -> String {
        match fill {
            Fill::Xml(xml) => xml.to_string(),
            Fill::Picture(href, after) => {
                self.holes.push(Hole::Image {
                    hrefs: vec![href.to_string()],
                    before: r#"<a:blipFill><a:blip r:embed=""#.into(),
                    after: after.to_string(),
                    crop: None,
                    instead: Some("<a:noFill/>"),
                    id: 0,
                });
                Hole::MARK.to_string()
            }
        }
    }

    fn look(&mut self, said: &Rc<Said>, is_frame: bool) -> Rc<Look> {
        if fills_nearly(said, self.looks) {
            self.lost.add(FILLS);
        }
        if said.is_more_than_shown() {
            self.lost.add(DETAILS);
        }
        if let Some(look) = self.shapes.looks.get(&(said.number, is_frame)) {
            return look.clone();
        }
        forget(&mut self.shapes.looks);
        let look = Rc::new(Look {
            fill: fill_of(said, is_frame, self.looks),
            line: line_of(said, is_frame, self.looks),
            effects: effects_of(said),
            body: body_of(said),
        });
        self.shapes
            .looks
            .insert((said.number, is_frame), look.clone());
        look
    }

    /// The paragraphs in a shape.
    fn text(&mut self, node: &Node, shape: &Rc<Said>) -> String {
        let mut out = Text {
            out: String::new(),
            left: MAX_TEXT,
            run: None,
        };
        self.blocks(node, shape, None, &mut out);
        if out.left == 0 {
            self.lost.add("the end of some long texts");
        }
        if out.out.is_empty() {
            let look = self.shapes.run(shape, self.looks, "a:endParaRPr");
            out.out = format!("<a:p>{look}</a:p>");
        }
        out.out
    }

    /// Paragraphs and lists. `list` is the style of the list around and how
    /// deep it is.
    fn blocks(&mut self, node: &Node, shape: &Rc<Said>, list: Option<(&str, u32)>, out: &mut Text) {
        for child in node.nodes() {
            match child.tag.name.as_str() {
                "text:p" | "text:h" => self.paragraph(child, shape, list, out),
                "text:list" => {
                    let around = list.unwrap_or(("", 0));
                    let style = child.get("text:style-name").unwrap_or(around.0);
                    self.blocks(child, shape, Some((style, around.1 + 1)), out);
                }
                "text:list-item" => self.blocks(child, shape, list, out),
                // A header of a list has no bullet.
                "text:list-header" => self.blocks(child, shape, None, out),
                "draw:text-box" => self.blocks(child, shape, list, out),
                "svg:title" | "svg:desc" => {}
                _ => {
                    if !child.text().trim().is_empty() {
                        self.lost.add(TEXTS);
                    }
                }
            }
        }
    }

    fn paragraph(
        &mut self,
        node: &Node,
        shape: &Rc<Said>,
        list: Option<(&str, u32)>,
        out: &mut Text,
    ) {
        if self.shapes.written + out.out.len() > MAX_SHAPES {
            self.lost.add("some shapes");
            return;
        }
        let name = node.get("text:style-name").unwrap_or_default();
        let own = self.shapes.style(self.looks, "paragraph", name);
        let said = self.shapes.join(shape, &own);
        let level = list.and_then(|(style, level)| self.looks.list_level(style, level));
        out.out += "<a:p>";
        out.out += &paragraph_of(&said, level);
        let mut line = Line {
            spaced: true,
            links: false,
        };
        let before = out.out.len();
        self.inline(node, &said, 0, &mut line, out);
        if line.links {
            self.lost.add(LINKS);
        }
        if out.out.len() == before {
            out.out += &self.shapes.run(&said, self.looks, "a:endParaRPr");
        }
        out.out += "</a:p>";
    }

    /// What is in a paragraph, a run for each piece of text.
    fn inline(
        &mut self,
        node: &Node,
        said: &Rc<Said>,
        depth: usize,
        line: &mut Line,
        out: &mut Text,
    ) {
        for child in &node.children {
            let node = match child {
                Child::Text(text) => {
                    let text = line.words(text);
                    self.run(&text, said, out);
                    continue;
                }
                Child::Node(node) => node,
            };
            match node.tag.name.as_str() {
                "text:s" => {
                    let count = node.tag.count("text:c") as usize;
                    self.run(&" ".repeat(count.min(out.left)), said, out);
                    line.spaced = false;
                }
                "text:tab" => {
                    self.run("\t", said, out);
                    line.spaced = false;
                }
                "text:line-break" => {
                    if out.left > 0 {
                        out.left -= 1;
                        let look = self.shapes.run(said, self.looks, "a:rPr");
                        let _ = write!(out.out, "<a:br>{look}</a:br>");
                    }
                    line.spaced = true;
                }
                "text:span" => {
                    let name = node.get("text:style-name").filter(|_| depth < MAX_STYLES);
                    let said = match name {
                        Some(name) => {
                            let own = self.shapes.style(self.looks, "text", name);
                            self.shapes.join(said, &own)
                        }
                        None => said.clone(),
                    };
                    self.inline(node, &said, depth + 1, line, out);
                }
                "text:ruby-text" | "office:annotation" | "text:note" => {}
                name if name.starts_with("draw:") => self.lost.add("some shapes"),
                name => {
                    line.links |= name == "text:a";
                    self.inline(node, said, depth, line, out);
                }
            }
        }
    }

    fn run(&mut self, text: &str, said: &Rc<Said>, out: &mut Text) {
        // What is no character of XML is none here either.
        let shown = |c: &char| (*c >= ' ' || *c == '\t') && !matches!(c, '\u{FFFE}' | '\u{FFFF}');
        let text: String = text.chars().filter(shown).take(out.left).collect();
        if text.is_empty() {
            return;
        }
        if said.is_more_than_shown() {
            self.lost.add(DETAILS);
        }
        out.left -= text.chars().count();
        // Spaces that are spelled out are no runs of their own.
        const END: &str = "</a:t></a:r>";
        if out.run == Some((said.number, out.out.len())) {
            out.out.truncate(out.out.len() - END.len());
            out.out += &escape(&text);
        } else {
            let look = self.shapes.run(said, self.looks, "a:rPr");
            let _ = write!(out.out, "<a:r>{look}<a:t>{}", escape(&text));
        }
        out.out += END;
        out.run = Some((said.number, out.out.len()));
    }
}

/// The text of a shape as it is written, and how much more there is room
/// for.
struct Text {
    out: String,
    left: usize,
    /// The look of the run last written and where it ends.
    run: Option<(usize, usize)>,
}

/// A paragraph as it is read.
struct Line {
    /// White space here adds nothing.
    spaced: bool,
    links: bool,
}

impl Line {
    /// Text in which any white space is one space.
    fn words(&mut self, text: &str) -> String {
        let mut out = String::new();
        for c in text.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                if !self.spaced {
                    out.push(' ');
                }
                self.spaced = true;
            } else {
                out.push(c);
                self.spaced = false;
            }
        }
        out
    }
}

impl Shapes {
    fn number(&mut self) -> usize {
        self.count += 1;
        self.count
    }

    /// The style `name` of a family with its parents.
    fn style(&mut self, looks: &Looks, family: &'static str, name: &str) -> Rc<Said> {
        let name = if name.len() > MAX_VALUE { "" } else { name };
        // The way up, as far as nothing is known.
        forget(&mut self.styles);
        let mut waiting = Vec::new();
        let mut at = Some((looks.is_automatic(family, name), name.to_owned()));
        let mut said: Option<Rc<Said>> = None;
        while let Some((automatic, name)) = at.take() {
            // Only those of shapes start from what their family does: text
            // starts from that of its shape.
            if name.is_empty() && family != "graphic" {
                break;
            }
            let key = (automatic, family, name);
            if let Some(known) = self.styles.get(&key) {
                said = Some(known.clone());
                break;
            }
            let node = looks.node(automatic, family, &key.2);
            // The last is what styles without a parent start from.
            if !key.2.is_empty() && waiting.len() < 64 {
                let parent = node.and_then(|n| n.get("style:parent-style-name"));
                let parent = parent.filter(|p| p.len() <= MAX_VALUE).unwrap_or_default();
                at = Some((false, parent.to_owned()));
            }
            waiting.push((key, node));
        }
        for (key, node) in waiting.into_iter().rev() {
            let mut own = Said {
                number: self.number(),
                values: said.map_or_else(Vec::new, |said| said.values.clone()),
            };
            for group in node.into_iter().flat_map(Node::nodes) {
                if group.tag.name.ends_with("-properties") {
                    own.put(group);
                }
            }
            let own = Rc::new(own);
            self.styles.insert(key, own.clone());
            said = Some(own);
        }
        said.unwrap_or_default()
    }

    /// `under` with what `over` says instead.
    fn join(&mut self, under: &Rc<Said>, over: &Rc<Said>) -> Rc<Said> {
        let key = (under.number, over.number);
        if let Some(known) = self.over.get(&key) {
            return known.clone();
        }
        if over.values.is_empty() {
            return under.clone();
        }
        let mut out = Said {
            number: self.number(),
            values: under.values.clone(),
        };
        for (at, value) in &over.values {
            out.set(*at, value.clone());
        }
        forget(&mut self.over);
        let out = Rc::new(out);
        self.over.insert(key, out.clone());
        out
    }

    /// How a run looks, as the element `tag`.
    fn run(&mut self, said: &Rc<Said>, looks: &Looks, tag: &str) -> String {
        forget(&mut self.runs);
        let look = self
            .runs
            .entry(said.number)
            .or_insert_with(|| run_of(said, looks).into());
        let out = element(look, tag);
        // Counted here, as one style can be that of any number of runs.
        self.written += out.len();
        out
    }
}

/// Makes room in a list of what is worked out already: a file can have a
/// style for each of its shapes.
fn forget<K, V>(known: &mut HashMap<K, V>) {
    if known.len() > 20_000 {
        known.clear();
    }
}

/// Whether a group has members that are turned.
fn has_turned(group: &Node) -> bool {
    let turned = |n: &Node| n.get("draw:transform").is_some() || has_turned(n);
    group.nodes().any(turned)
}

/// Where a drawing shows: LibreOffice says it in a word of its own.
fn display(node: &Node) -> Option<&str> {
    let own = node.get("drawooo:display");
    own.or_else(|| node.get("draw:display"))
}

/// The `cNvPr` of the object `node` is.
fn about(node: &Node, id: usize, decorative: bool) -> String {
    let name = node.get("draw:name").filter(|n| !n.is_empty());
    let name = name.map_or_else(|| format!("Object {id}"), str::to_owned);
    let mut out = format!(r#"<xdr:cNvPr id="{id}" name="{}""#, text_value(&name));
    let text = |name: &str| node.child(name).map(Node::text).filter(|t| !t.is_empty());
    let (title, words) = (text("svg:title"), text("svg:desc"));
    // zcel tells a title only where there is no more.
    if let Some(words) = words.as_ref().or(title.as_ref()) {
        let _ = write!(out, r#" descr="{}""#, text_value(words));
    }
    if matches!(display(node), Some("none" | "printer")) {
        out += r#" hidden="1""#;
    }
    if let Some(title) = title {
        let _ = write!(out, r#" title="{}""#, text_value(&title));
    }
    if decorative {
        return out
            + r#"><a:extLst><a:ext uri="{C183D7F6-B498-43B3-948B-1728B52AA6E4}"><adec:decorative xmlns:adec="http://schemas.microsoft.com/office/drawing/2017/decorative" val="1"/></a:ext></a:extLst></xdr:cNvPr>"#;
    }
    out + "/>"
}

/// The box between two points, from the first to the second.
fn between(from: Point, to: Point) -> Spot {
    Spot {
        x: (from.0 + to.0) / 2.,
        y: (from.1 + to.1) / 2.,
        w: (to.0 - from.0).abs(),
        h: (to.1 - from.1).abs(),
        turn: 0.,
        flip_h: to.0 < from.0,
        flip_v: to.1 < from.1,
    }
}

/// The way a connector goes that does not say it, as Excel's do not: out
/// of the sides it is joined at, which go up or `down` or do not.
fn shortest(from: Point, to: Point, down: (bool, bool), curved: bool) -> Vec<Segment> {
    let middle = ((from.0 + to.0) / 2., (from.1 + to.1) / 2.);
    let (a, b) = match down {
        (false, false) => ((middle.0, from.1), (middle.0, to.1)),
        (true, true) => ((from.0, middle.1), (to.0, middle.1)),
        (false, true) => ((to.0, from.1), (to.0, from.1)),
        (true, false) => ((from.0, to.1), (from.0, to.1)),
    };
    let mut out = vec![Segment::Move(from)];
    match (curved, a == b) {
        (true, true) => out.push(Segment::Cubic(a, b, to)),
        (true, false) => out.extend([Segment::Cubic(a, a, middle), Segment::Cubic(b, b, to)]),
        (false, true) => out.extend([Segment::Line(a), Segment::Line(to)]),
        (false, false) => out.extend([Segment::Line(a), Segment::Line(b), Segment::Line(to)]),
    }
    out
}

/// A connector that bends, by the way it goes: Excel's go across first,
/// so one that goes down first is one of those on its side.
fn routed(route: &[Segment], curved: bool, from: Point, to: Point) -> (Form, Spot) {
    let point = |s: &Segment| match s {
        Segment::Move(p) | Segment::Line(p) | Segment::Cubic(_, _, p) => Some(*p),
        Segment::Close => None,
    };
    let points: Vec<Point> = route.iter().filter_map(point).collect();
    let name = |bends: usize| {
        let kind = if curved { "curved" } else { "bent" };
        format!("{kind}Connector{bends}")
    };
    let usual = || (Form::preset(&name(3), &[]), between(from, to));
    let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
        return usual();
    };
    // Where it goes first: a curve to the point it is pulled to.
    let next = match route.get(1) {
        Some(Segment::Cubic(pulled, ..)) => *pulled,
        Some(Segment::Line(p)) => *p,
        _ => return usual(),
    };
    let down = (next.1 - first.1).abs() > (next.0 - first.0).abs();
    let bends = match (curved, points.len()) {
        (true, 2) => 2,
        (true, 3) => 3,
        (false, n @ 3..=6) => n - 1,
        _ => return usual(),
    };
    let along = |p: Point| {
        let (at, all) = if down {
            (p.1 - first.1, last.1 - first.1)
        } else {
            (p.0 - first.0, last.0 - first.0)
        };
        if all.abs() < 1e-9 { 0.5 } else { at / all }
    };
    let across = |p: Point| {
        let (at, all) = if down {
            (p.0 - first.0, last.0 - first.0)
        } else {
            (p.1 - first.1, last.1 - first.1)
        };
        if all.abs() < 1e-9 { 0.5 } else { at / all }
    };
    let mut adjusts = Vec::new();
    if bends > 2 {
        adjusts.push(("adj1", along(points[1]) * 1e5));
    }
    if bends > 3 {
        adjusts.push(("adj2", across(points[2]) * 1e5));
    }
    if bends > 4 {
        adjusts.push(("adj3", along(points[3]) * 1e5));
    }
    let mut spot = between(from, to);
    if down {
        spot = Spot {
            w: spot.h,
            h: spot.w,
            turn: 90.,
            flip_h: to.1 < from.1,
            flip_v: to.0 >= from.0,
            ..spot
        };
    }
    (Form::preset(&name(bends), &adjusts), spot)
}

/// What a `draw:transform` does.
struct Transform {
    step: Affine,
    /// It slants too, which nothing here can.
    slants: bool,
}

/// A `draw:transform`: its steps are made in order, and turn against the
/// clock. Lengths are in inches.
fn transform(text: &str) -> Transform {
    let mut out = Affine::IDENTITY;
    let mut slants = false;
    let mut rest = text;
    while let Some((name, after)) = rest.split_once('(') {
        let Some((inside, next)) = after.split_once(')') else {
            break;
        };
        rest = next;
        let length = |t: &str| inches(t).or_else(|| t.parse().ok().filter(|v: &f64| v.is_finite()));
        let list: Vec<f64> = inside
            .split([' ', ',', '\t', '\n'])
            .filter(|w| !w.is_empty())
            .filter_map(length)
            .collect();
        let at = |i: usize| list.get(i).copied();
        let step = match name.trim_matches([' ', ',', '\t', '\n']) {
            "translate" => Affine::translate(at(0).unwrap_or(0.), at(1).unwrap_or(0.)),
            "rotate" => Affine::rotate(-at(0).unwrap_or(0.).to_degrees()),
            "scale" => {
                let x = at(0).unwrap_or(1.);
                Affine::scale(x, at(1).unwrap_or(x))
            }
            "matrix" => match list[..] {
                [a, b, c, d, e, f] => Affine { a, b, c, d, e, f },
                _ => continue,
            },
            // Excel passes over these as well.
            "skewX" | "skewY" => {
                slants |= at(0).is_some_and(|angle| angle.abs() > 1e-6);
                continue;
            }
            _ => continue,
        };
        out = out.then(step);
    }
    // Its axes are square to each other unless it does.
    let (across, down) = (out.a.hypot(out.b), out.c.hypot(out.d));
    slants |= (out.a * out.c + out.b * out.d).abs() > 1e-6 * across * down;
    Transform { step: out, slants }
}

/// `rect(top, right, bottom, left)`: what is cut off at the left, top,
/// right and bottom, in inches of the picture's own size.
fn clip(text: &str) -> Option<Crop> {
    let inside = text.trim().strip_prefix("rect(")?.strip_suffix(')')?;
    let sides: Vec<f64> = inside
        .split([',', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| inches(w).unwrap_or(0.))
        .collect();
    let [t, r, b, l] = sides[..] else { return None };
    (sides.iter().any(|s| *s != 0.)).then_some([l, t, r, b])
}

pub(super) fn color_of(color: [u8; 3], alpha: f64) -> String {
    let [r, g, b] = color;
    if alpha >= 1. {
        return format!(r#"<a:srgbClr val="{r:02X}{g:02X}{b:02X}"/>"#);
    }
    format!(
        r#"<a:srgbClr val="{r:02X}{g:02X}{b:02X}"><a:alpha val="{}"/></a:srgbClr>"#,
        thousandths(alpha.max(0.))
    )
}

/// Whether a fill is only near to what the style says: the lines of a
/// hatch have the pattern nearest to them, and an oval or a square of
/// colours is a circle or a rectangle.
pub(super) fn fills_nearly(said: &Said, looks: &Looks) -> bool {
    let named = |kind: &str, name: &str| looks.drawn(kind, said.get(name)?);
    match said.get("draw:fill") {
        Some("hatch") => named("draw:hatch", "draw:fill-hatch-name").is_some(),
        Some("gradient") => named("draw:gradient", "draw:fill-gradient-name")
            .and_then(|node| node.get("draw:style"))
            .is_some_and(|style| matches!(style, "ellipsoid" | "square")),
        _ => false,
    }
}

/// What a shape is filled with. One whose style says nothing is blue, as
/// in Excel and LibreOffice, and a frame is empty.
pub(super) fn fill_of(said: &Said, is_frame: bool, looks: &Looks) -> Fill {
    let xml = |xml: String| Fill::Xml(xml.into());
    let none = || Fill::Xml("<a:noFill/>".into());
    let alpha = said.share("draw:opacity").unwrap_or(1.);
    let color = said.get("draw:fill-color").and_then(rgb);
    let solid = || match color {
        Some(color) => xml(format!(
            "<a:solidFill>{}</a:solidFill>",
            color_of(color, alpha)
        )),
        None => xml(r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#.into()),
    };
    let named = |kind: &str, name: &str| looks.drawn(kind, said.get(name)?);
    match said.get("draw:fill") {
        None if is_frame => none(),
        None | Some("solid") => solid(),
        Some("gradient") => named("draw:gradient", "draw:fill-gradient-name")
            .and_then(|node| gradient(node, alpha))
            .map_or_else(solid, xml),
        Some("hatch") => named("draw:hatch", "draw:fill-hatch-name").map_or_else(solid, |node| {
            let ground = color.filter(|_| said.get("draw:fill-hatch-solid") == Some("true"));
            xml(hatch(node, ground))
        }),
        Some("bitmap") => {
            let image = named("draw:fill-image", "draw:fill-image-name");
            let Some(href) = image
                .and_then(|n| n.get("xlink:href"))
                .filter(|h| h.len() <= MAX_VALUE)
            else {
                return none();
            };
            let mut after = String::from(r#"">"#);
            if alpha < 1. {
                let _ = write!(
                    after,
                    r#"<a:alphaModFix amt="{}"/>"#,
                    thousandths(alpha.max(0.))
                );
            }
            after += match said.get("style:repeat") {
                Some("stretch" | "no-repeat") => {
                    "</a:blip><a:stretch><a:fillRect/></a:stretch></a:blipFill>"
                }
                _ => {
                    r#"</a:blip><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill>"#
                }
            };
            Fill::Picture(href.into(), after.into())
        }
        Some(_) => none(),
    }
}

/// The most colours of a gradient that are read.
const MAX_STOPS: usize = 100;

/// A colour of a gradient and how much of it there is.
type Stop = ([u8; 3], f64);

fn gradient(node: &Node, alpha: f64) -> Option<String> {
    let color = |name: &str, usual| node.get(name).and_then(rgb).unwrap_or(usual);
    // How strong a colour is, which for Excel is how much of it there is.
    let strength = |name: &str| node.get(name).and_then(share).unwrap_or(1.).clamp(0., 1.);
    let (from, to) = (
        (
            color("draw:start-color", [0; 3]),
            strength("draw:start-intensity"),
        ),
        (
            color("draw:end-color", [255; 3]),
            strength("draw:end-intensity"),
        ),
    );
    let style = node.get("draw:style").unwrap_or("linear");
    let own: Vec<(f64, Stop)> = node
        .all("loext:gradient-stop")
        .take(MAX_STOPS)
        .filter_map(|stop| {
            let at = stop.get("svg:offset").and_then(share)?.clamp(0., 1.);
            let color = stop.get("loext:color-value").and_then(rgb)?;
            Some((at, (color, from.1 + (to.1 - from.1) * at)))
        })
        .collect();
    let border = node.get("draw:border").and_then(share).unwrap_or(0.);
    let mut stops = match own.len() {
        0 | 1 => vec![(border.clamp(0., 1.), from), (1., to)],
        _ => own,
    };
    let share_at = |name: &str| node.get(name).and_then(share).unwrap_or(0.5).clamp(0., 1.);
    let way = match style {
        "linear" | "axial" => {
            let angle = angle(node.get("draw:angle").unwrap_or_default());
            if style == "axial" {
                // From the middle to both sides.
                let half = |(at, color): &(f64, Stop)| (at / 2., *color);
                let near: Vec<_> = stops.iter().map(half).collect();
                stops = near
                    .iter()
                    .rev()
                    .map(|(at, c)| (0.5 - at, *c))
                    .chain(near.iter().map(|(at, c)| (0.5 + at, *c)))
                    .collect();
                stops.dedup();
            }
            format!(
                r#"<a:lin ang="{}" scaled="0"/>"#,
                ((90. - angle).rem_euclid(360.) * 60_000.).round() as i64
            )
        }
        _ => {
            // These start at the edge, and DrawingML's in the middle.
            stops.reverse();
            stops.iter_mut().for_each(|(at, _)| *at = 1. - *at);
            let (x, y) = (share_at("draw:cx"), share_at("draw:cy"));
            let path = if matches!(style, "radial" | "ellipsoid") {
                "circle"
            } else {
                "rect"
            };
            format!(
                r#"<a:path path="{path}"><a:fillToRect l="{}" t="{}" r="{}" b="{}"/></a:path>"#,
                thousandths(x),
                thousandths(y),
                thousandths(1. - x),
                thousandths(1. - y)
            )
        }
    };
    let mut out = String::from(r#"<a:gradFill rotWithShape="1"><a:gsLst>"#);
    for (at, color) in stops {
        let _ = write!(
            out,
            r#"<a:gs pos="{}">{}</a:gs>"#,
            thousandths(at),
            color_of(color.0, color.1 * alpha)
        );
    }
    Some(out + "</a:gsLst>" + &way + "</a:gradFill>")
}

/// An angle in degrees: a number alone is in their tenths.
fn angle(text: &str) -> f64 {
    let text = text.trim();
    let (number, scale) = if let Some(n) = text.strip_suffix("deg") {
        (n, 1.)
    } else if let Some(n) = text.strip_suffix("grad") {
        (n, 0.9)
    } else if let Some(n) = text.strip_suffix("rad") {
        (n, 180. / std::f64::consts::PI)
    } else {
        (text, 0.1)
    };
    let value = number.trim().parse::<f64>().unwrap_or(0.) * scale;
    if value.is_finite() { value } else { 0. }
}

/// Lines across a shape, as the pattern nearest to them.
fn hatch(node: &Node, ground: Option<[u8; 3]>) -> String {
    let turn = angle(node.get("draw:rotation").unwrap_or_default()).rem_euclid(180.);
    let slanted = (22.5..67.5).contains(&turn) || (112.5..157.5).contains(&turn);
    let crossed = node.get("draw:style").is_some_and(|s| s != "single");
    let name = match (crossed, slanted) {
        (true, false) => "smGrid",
        (true, true) => "openDmnd",
        (false, true) if turn < 90. => "ltUpDiag",
        (false, true) => "ltDnDiag",
        (false, false) if (67.5..112.5).contains(&turn) => "ltVert",
        (false, false) => "ltHorz",
    };
    let ink = node.get("draw:color").and_then(rgb).unwrap_or([0; 3]);
    format!(
        r#"<a:pattFill prst="{name}"><a:fgClr>{}</a:fgClr><a:bgClr>{}</a:bgClr></a:pattFill>"#,
        color_of(ink, 1.),
        color_of(ground.unwrap_or([255; 3]), 1.)
    )
}

const NO_LINE: &str = "<a:ln><a:noFill/></a:ln>";

pub(super) fn line_of(said: &Said, is_frame: bool, looks: &Looks) -> String {
    let kind = match said.get("draw:stroke") {
        None if is_frame => return NO_LINE.into(),
        None => "solid",
        Some("none") => return NO_LINE.into(),
        Some(kind) => kind,
    };
    let width = said.length("svg:stroke-width").unwrap_or(0.).max(0.);
    let mut out = format!(r#"<a:ln w="{}""#, emu(width).min(20_116_800));
    match said.get("svg:stroke-linecap") {
        Some("round") => out += r#" cap="rnd""#,
        Some("square") => out += r#" cap="sq""#,
        _ => {}
    }
    let alpha = said.share("svg:stroke-opacity").unwrap_or(1.);
    let color = said.get("svg:stroke-color").and_then(rgb);
    let _ = write!(
        out,
        "><a:solidFill>{}</a:solidFill>",
        color.map_or_else(
            || r#"<a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr>"#.into(),
            |c| color_of(c, alpha)
        )
    );
    if kind == "dash" {
        let dash = said
            .get("draw:stroke-dash")
            .and_then(|name| looks.drawn("draw:stroke-dash", name));
        out += &dash.map_or_else(
            || r#"<a:prstDash val="dash"/>"#.into(),
            |node| dashes(node, width),
        );
    }
    match said.get("draw:stroke-linejoin") {
        Some("miter") => out += r#"<a:miter lim="800000"/>"#,
        Some("bevel") => out += "<a:bevel/>",
        Some("round") => out += "<a:round/>",
        _ => {}
    }
    for (tag, name) in [("headEnd", "start"), ("tailEnd", "end")] {
        let marker = said.get(&format!("draw:marker-{name}"));
        if let Some(marker) = marker.filter(|m| !m.is_empty()) {
            let wide = said.length(&format!("draw:marker-{name}-width"));
            out += &head(tag, marker, wide, width);
        }
    }
    out + "</a:ln>"
}

/// An arrowhead by the name of its marker: those zcel and LibreOffice give
/// Excel's say how large they are too.
fn head(tag: &str, marker: &str, wide: Option<f64>, line: f64) -> String {
    const SIZES: [&str; 3] = ["sm", "med", "lg"];
    let name = marker.replace("_20_", " ");
    let lower = name.to_lowercase();
    let kind = match lower.as_str() {
        n if n.contains("stealth") => "stealth",
        n if n.contains("diamond") || n.contains("square") => "diamond",
        n if n.contains("oval") || n.contains("circle") => "oval",
        n if n.contains("open") || n.contains("line") => "arrow",
        _ => "triangle",
    };
    let number = name
        .strip_prefix("ms")
        .and_then(|n| n.rsplit_once(' '))
        .and_then(|(_, n)| n.parse::<usize>().ok())
        .filter(|n| (1..=9).contains(n));
    let (w, len) = match number {
        Some(n) => ((n - 1) / 3, (n - 1) % 3),
        None => {
            let share = wide.unwrap_or(0.) / line.max(2. / 72.);
            let size = if share == 0. || (2.5..4.).contains(&share) {
                1
            } else {
                usize::from(share >= 4.) * 2
            };
            (size, size)
        }
    };
    format!(
        r#"<a:{tag} type="{kind}" w="{}" len="{}"/>"#,
        SIZES[w], SIZES[len]
    )
}

/// The most dashes of a line before they repeat.
const MAX_DASHES: u32 = 20;

fn dashes(node: &Node, width: f64) -> String {
    // Lengths are of the line's width, or lengths; a line without a width
    // is as thin as one shows.
    let width = width.max(0.01);
    let long = |name: &str| {
        let text = node.get(name)?;
        let value = if text.trim_end().ends_with('%') {
            share(text)?
        } else {
            inches(text)? / width
        };
        Some((value * 1e3).round() / 1e3)
    };
    let gap = long("draw:distance").unwrap_or(1.).max(0.);
    let mut shares = Vec::new();
    for (count, name) in [
        ("draw:dots1", "draw:dots1-length"),
        ("draw:dots2", "draw:dots2-length"),
    ] {
        let count = node.get(count).and_then(|n| n.parse::<u32>().ok());
        let dash = long(name).filter(|d| *d > 0.).unwrap_or(1.);
        for _ in 0..count.unwrap_or(0).min(MAX_DASHES) {
            shares.extend([dash, gap]);
        }
    }
    if shares.is_empty() {
        return String::new();
    }
    let known = [
        "dot",
        "dash",
        "lgDash",
        "dashDot",
        "lgDashDot",
        "lgDashDotDot",
        "sysDash",
        "sysDot",
        "sysDashDot",
        "sysDashDotDot",
    ];
    // Excel writes lengths, which are not quite the shares they were.
    let alike = |name: &&&str| {
        let of = preset_dash(name);
        of.len() == shares.len() && of.iter().zip(&shares).all(|(a, b)| (a - b).abs() < 0.02)
    };
    if let Some(name) = known.iter().find(alike) {
        return format!(r#"<a:prstDash val="{name}"/>"#);
    }
    let list: String = shares
        .as_chunks::<2>()
        .0
        .iter()
        .map(|d| {
            format!(
                r#"<a:ds d="{}" sp="{}"/>"#,
                thousandths(d[0]),
                thousandths(d[1])
            )
        })
        .collect();
    format!("<a:custDash>{list}</a:custDash>")
}

pub(super) fn effects_of(said: &Said) -> String {
    let mut out = String::new();
    if let Some(far) = said.length("loext:glow-radius").filter(|r| *r > 0.) {
        let color = said.get("loext:glow-color").and_then(rgb);
        let through = said.share("loext:glow-transparency").unwrap_or(0.);
        let _ = write!(
            out,
            r#"<a:glow rad="{}">{}</a:glow>"#,
            emu(far),
            color_of(color.unwrap_or_default(), 1. - through)
        );
    }
    if said.get("draw:shadow") == Some("visible") {
        out += &shadow_of(said);
    }
    if let Some(far) = said.length("loext:softedge-radius").filter(|r| *r > 0.) {
        let _ = write!(out, r#"<a:softEdge rad="{}"/>"#, emu(far));
    }
    if out.is_empty() {
        return out;
    }
    format!("<a:effectLst>{out}</a:effectLst>")
}

fn shadow_of(said: &Said) -> String {
    let length = |name: &str| said.length(name).unwrap_or(0.);
    let (x, y) = (
        length("draw:shadow-offset-x"),
        length("draw:shadow-offset-y"),
    );
    let color = said.get("draw:shadow-color").and_then(rgb);
    format!(
        r#"<a:outerShdw blurRad="{}" dist="{}" dir="{}" algn="ctr" rotWithShape="0">{}</a:outerShdw>"#,
        emu(length("loext:shadow-blur").max(0.)),
        emu(x.hypot(y)),
        (y.atan2(x).to_degrees().rem_euclid(360.) * 60_000.).round() as i64 % 21_600_000,
        color_of(
            color.unwrap_or([128; 3]),
            said.share("draw:shadow-opacity").unwrap_or(1.)
        )
    )
}

fn body_of(said: &Said) -> String {
    let mut out = String::from("<a:bodyPr");
    let way = said
        .get("loext:writing-mode")
        .or_else(|| said.get("style:writing-mode"));
    match way {
        Some("tb-rl" | "tb-lr" | "tb" | "tb-rl90") => out += r#" vert="vert""#,
        Some("bt-lr") => out += r#" vert="vert270""#,
        _ => {}
    }
    if said.get("fo:wrap-option") == Some("no-wrap") {
        out += r#" wrap="none""#;
    } else {
        out += r#" wrap="square""#;
    }
    let all = said.length("fo:padding");
    for (key, side) in [
        ("lIns", "left"),
        ("tIns", "top"),
        ("rIns", "right"),
        ("bIns", "bottom"),
    ] {
        let own = said.length(&format!("fo:padding-{side}"));
        out += &attr(key, emu(own.or(all).unwrap_or(0.).clamp(0., 50.)));
    }
    out += &attr(
        "anchor",
        match said.get("draw:textarea-vertical-align") {
            Some("middle") => "ctr",
            Some("bottom") => "b",
            _ => "t",
        },
    );
    if said.get("draw:textarea-horizontal-align") == Some("center") {
        out += r#" anchorCtr="1""#;
    }
    if said.get("draw:auto-grow-height") == Some("true") {
        out + "><a:spAutoFit/></a:bodyPr>"
    } else if said.get("draw:fit-to-size") == Some("shrink-to-fit") {
        out + "><a:normAutofit/></a:bodyPr>"
    } else {
        out + "/>"
    }
}

/// `<a:pPr>` for what a paragraph's own style says; `level` is that of the
/// list it is in.
fn paragraph_of(said: &Said, level: Option<&Node>) -> String {
    let mut out = String::from("<a:pPr");
    let mut left = said.length("fo:margin-left").unwrap_or(0.);
    let mut first = said.length("fo:text-indent").unwrap_or(0.);
    let mut bullet = String::new();
    if let Some(level) = level {
        let place = level.child("style:list-level-properties");
        let get = |name: &str| place.and_then(|p| p.get(name)).and_then(inches);
        let sign = get("text:min-label-width").unwrap_or(0.);
        // Excel says the place twice, and means it once.
        if left == 0. {
            left = get("text:space-before").unwrap_or(0.) + sign;
            first -= sign;
        }
        bullet = bullet_of(level);
    }
    if let Some(align) = said.get("fo:text-align") {
        let align = match align {
            "center" => "ctr",
            "right" | "end" => "r",
            "justify" => "just",
            _ => "l",
        };
        out += &attr("algn", align);
    }
    if matches!(said.get("style:writing-mode"), Some("rl-tb" | "rl")) {
        out += r#" rtl="1""#;
    }
    // The most and least a paragraph can have.
    let within = |length: f64, least: i64| emu(length).clamp(least, 51_206_400);
    if left != 0. {
        out += &attr("marL", within(left, 0));
    }
    if let Some(right) = said.length("fo:margin-right").filter(|r| *r != 0.) {
        out += &attr("marR", within(right, 0));
    }
    if first != 0. {
        out += &attr("indent", within(first, -51_206_400));
    }
    out.push('>');
    let points = |length: f64| (length * 7200.).round().clamp(0., 158_400.) as i64;
    if let Some(line) = said.get("fo:line-height") {
        if line.trim_end().ends_with('%') {
            if let Some(share) = share(line).filter(|s| (*s - 1.).abs() > 1e-6) {
                let _ = write!(
                    out,
                    r#"<a:lnSpc><a:spcPct val="{}"/></a:lnSpc>"#,
                    thousandths(share.clamp(0., 132.))
                );
            }
        } else if let Some(length) = inches(line) {
            let _ = write!(
                out,
                r#"<a:lnSpc><a:spcPts val="{}"/></a:lnSpc>"#,
                points(length)
            );
        }
    }
    for (tag, name) in [("spcBef", "fo:margin-top"), ("spcAft", "fo:margin-bottom")] {
        if let Some(length) = said.length(name).filter(|l| *l > 0.) {
            let _ = write!(
                out,
                r#"<a:{tag}><a:spcPts val="{}"/></a:{tag}>"#,
                points(length)
            );
        }
    }
    out + &bullet + "</a:pPr>"
}

fn bullet_of(level: &Node) -> String {
    if level.is("text:list-level-style-bullet") {
        let sign: String = level
            .get("text:bullet-char")
            .unwrap_or_default()
            .chars()
            .take(4)
            .collect();
        if sign.is_empty() {
            return String::new();
        }
        let font = level
            .child("style:text-properties")
            .and_then(|t| t.get("style:font-name").or_else(|| t.get("fo:font-family")))
            .filter(|f| f.len() <= MAX_FACE);
        let font = font.map_or(String::new(), |f| {
            format!(r#"<a:buFont typeface="{}"/>"#, text_value(f))
        });
        return format!(r#"{font}<a:buChar char="{}"/>"#, text_value(&sign));
    }
    if !level.is("text:list-level-style-number") {
        return String::new();
    }
    let kind = match level.get("style:num-format") {
        Some("a") => "alphaLc",
        Some("A") => "alphaUc",
        Some("i") => "romanLc",
        Some("I") => "romanUc",
        Some("") => return String::new(),
        _ => "arabic",
    };
    let after = level.get("style:num-suffix").unwrap_or_default();
    let way = match (level.get("style:num-prefix"), after) {
        (Some("("), ")") => "ParenBoth",
        (_, ")") => "ParenR",
        (_, "") if kind == "arabic" => "Plain",
        _ => "Period",
    };
    let start = level.tag.count("text:start-value").clamp(1, 32_767);
    let start = if start > 1 {
        attr("startAt", start)
    } else {
        String::new()
    };
    format!(r#"<a:buAutoNum type="{kind}{way}"{start}/>"#)
}

/// The longest name of a font that is kept, past which it is none.
const MAX_FACE: usize = 255;

/// How a run looks, as the element `tag`.
pub(super) fn run_xml(said: &Said, looks: &Looks, tag: &str) -> String {
    element(&run_of(said, looks), tag)
}

/// The element `tag` with what [`run_of`] says of it.
fn element(look: &str, tag: &str) -> String {
    match look.split_once('\u{1}') {
        Some((attributes, "")) => format!("<{tag}{attributes}/>"),
        Some((attributes, inside)) => format!("<{tag}{attributes}>{inside}</{tag}>"),
        None => format!("<{tag}/>"),
    }
}

/// The attributes of a run's look, a mark, and what is inside it.
fn run_of(said: &Said, looks: &Looks) -> String {
    let mut out = String::new();
    if let Some(size) = said.length("fo:font-size") {
        let size = (size * 7200.).round().clamp(100., 400_000.) as i64;
        out += &attr("sz", size);
    }
    if let Some(weight) = said.get("fo:font-weight") {
        let bold = weight == "bold" || weight.parse::<u32>().is_ok_and(|w| w >= 600);
        out += &attr("b", u8::from(bold));
    }
    if let Some(slant) = said.get("fo:font-style") {
        out += &attr("i", u8::from(matches!(slant, "italic" | "oblique")));
    }
    let line = (
        said.get("style:text-underline-style"),
        said.get("style:text-underline-type"),
    );
    match line {
        (None, None) => {}
        (Some("none"), _) | (None, Some("none")) => out += r#" u="none""#,
        (style, kind) => {
            let double = kind == Some("double");
            let thick = matches!(
                said.get("style:text-underline-width"),
                Some("bold" | "thick")
            );
            let own = match style.unwrap_or("solid") {
                "wave" if double => "wavyDbl",
                "wave" if thick => "wavyHeavy",
                "wave" => "wavy",
                _ if double => "dbl",
                "dotted" if thick => "dottedHeavy",
                "dotted" => "dotted",
                "dash" if thick => "dashHeavy",
                "dash" => "dash",
                "long-dash" if thick => "dashLongHeavy",
                "long-dash" => "dashLong",
                "dot-dash" if thick => "dotDashHeavy",
                "dot-dash" => "dotDash",
                "dot-dot-dash" if thick => "dotDotDashHeavy",
                "dot-dot-dash" => "dotDotDash",
                _ if thick => "heavy",
                _ => "sng",
            };
            out += &attr("u", own);
        }
    }
    let through = (
        said.get("style:text-line-through-style"),
        said.get("style:text-line-through-type"),
    );
    match through {
        (None, None) => {}
        (Some("none"), _) | (None, Some("none")) => out += r#" strike="noStrike""#,
        (_, Some("double")) => out += r#" strike="dblStrike""#,
        _ => out += r#" strike="sngStrike""#,
    }
    match (said.get("fo:text-transform"), said.get("fo:font-variant")) {
        (Some("uppercase"), _) => out += r#" cap="all""#,
        (_, Some("small-caps")) => out += r#" cap="small""#,
        _ => {}
    }
    if let Some(space) = said.length("fo:letter-spacing").filter(|s| *s != 0.) {
        let space = (space * 7200.).round().clamp(-400_000., 400_000.) as i64;
        out += &attr("spc", space);
    }
    let raised = said
        .get("style:text-position")
        .and_then(|p| p.split_ascii_whitespace().next())
        .and_then(|p| match p {
            "super" => Some(0.3),
            "sub" => Some(-0.25),
            _ => share(p),
        });
    if let Some(raised) = raised.filter(|r| *r != 0.) {
        out += &attr("baseline", thousandths(raised.clamp(-4., 4.)));
    }
    out.push('\u{1}');
    let automatic = said.get("style:use-window-font-color") == Some("true");
    if let Some(color) = said.get("fo:color").and_then(rgb).filter(|_| !automatic) {
        let alpha = said.share("loext:opacity").unwrap_or(1.);
        let _ = write!(out, "<a:solidFill>{}</a:solidFill>", color_of(color, alpha));
    }
    let face = said
        .get("style:font-name")
        .map(|name| looks.face(name))
        .or_else(|| said.get("fo:font-family").map(super::looks::family_name))
        .filter(|f| !f.is_empty() && f.len() <= MAX_FACE);
    if let Some(face) = face {
        let face = text_value(&face);
        let _ = write!(
            out,
            r#"<a:latin typeface="{face}"/><a:ea typeface="{face}"/><a:cs typeface="{face}"/>"#
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_are_made_in_order() {
        // As LibreOffice writes one and as Excel does.
        for text in [
            "rotate (-0.523598775598299) translate (1in 2in)",
            "translate(0in 0in) rotate(-0.523598775598299) translate(1in 2in)",
        ] {
            let spot = Spot::level([0., 0., 2., 1.]).moved(&transform(text).step);
            assert!((spot.turn - 30.).abs() < 1e-9, "{text}");
            assert!((spot.w - 2.).abs() < 1e-9 && (spot.h - 1.).abs() < 1e-9);
            // Its corner is what is at an inch and two.
            let half = Affine::rotate(30.).apply((-1., -0.5));
            assert!((spot.x + half.0 - 1.).abs() < 1e-9);
            assert!((spot.y + half.1 - 2.).abs() < 1e-9);
        }
        let mirrored = Spot::level([0., 0., 2., 1.]).moved(&transform("scale(-1 1)").step);
        assert_eq!(
            (mirrored.turn, mirrored.flip_h, mirrored.flip_v),
            (180., false, true)
        );
        let slanted = transform("skewX(1) nothing");
        assert!(slanted.slants && slanted.step == Affine::IDENTITY);
        assert!(transform("matrix(1 0 1 1 0in 0in)").slants);
    }

    #[test]
    fn a_connector_that_goes_down_first_is_on_its_side() {
        let route = svg("M0 0V50H100V100");
        let (form, spot) = routed(&route, false, (1., 1.), (3., 2.));
        assert!(form.xml.contains("bentConnector3"), "{}", form.xml);
        assert!(form.xml.contains("val 50000"), "{}", form.xml);
        assert_eq!((spot.w, spot.h, spot.turn), (1., 2., 90.));
        // From its top left corner to its bottom right one.
        let sign = |flip| if flip { -1. } else { 1. };
        let plane = Affine::scale(sign(spot.flip_h), sign(spot.flip_v))
            .then(Affine::rotate(spot.turn))
            .then(Affine::translate(spot.x, spot.y));
        assert_eq!(plane.apply((-spot.w / 2., -spot.h / 2.)), (1., 1.));
        assert_eq!(plane.apply((spot.w / 2., spot.h / 2.)), (3., 2.));
    }

    #[test]
    fn arrowheads_are_known_by_their_names() {
        let head = |marker: &str, wide: f64| head("tailEnd", marker, Some(wide), 0.1);
        assert_eq!(
            head("msArrowStealthEnd_20_8", 0.),
            r#"<a:tailEnd type="stealth" w="lg" len="med"/>"#
        );
        assert_eq!(
            head("Arrow_20_concave", 0.5),
            r#"<a:tailEnd type="triangle" w="lg" len="lg"/>"#
        );
        assert_eq!(
            head("Circle", 0.2),
            r#"<a:tailEnd type="oval" w="sm" len="sm"/>"#
        );
    }
}
