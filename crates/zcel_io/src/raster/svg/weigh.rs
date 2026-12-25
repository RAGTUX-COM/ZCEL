//! What an SVG comes to with all it repeats written out, from its XML.
//!
//! usvg writes a file out as it reads it: a `use` becomes a copy of what it
//! names, a marker one for every point of a line, a pattern one for each
//! shape it fills. Ten elements that each name the next ten times over are ten
//! thousand million. It also follows such names round in circles until the
//! stack is full, for it looks only two steps ahead. So the names are followed
//! here first, each element weighed once.
//!
//! Where it is hard to say what usvg makes of something, the heavier is
//! taken: a file is refused too soon rather than let through.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use resvg::usvg::roxmltree::{self, Document, Node, ParsingOptions};
use simplecss::{AttributeOperator, DeclarationTokenizer, PseudoClass, StyleSheet};

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// What a file comes to, or a part of it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Load {
    pub(super) elements: f64,
    /// Of its attributes: paths, and images written into it.
    pub(super) bytes: f64,
    /// Elements named by others: usvg compares each with all.
    pub(super) names: f64,
    /// Bytes of text to be set.
    pub(super) letters: f64,
    /// Points of paths. An arc becomes the more of them the larger or the
    /// flatter it is: thousands of millions for one of a few bytes.
    pub(super) points: f64,
    /// Steps of matching elements with its style sheet.
    pub(super) steps: f64,
}

/// The most a file may come to, with the SVGs within it. Drawings of a
/// hundred thousand shapes exist, maps among them.
const MOST: Load = Load {
    elements: 250_000.,
    bytes: (1 << 26) as f64,
    names: 30_000.,
    letters: 50_000.,
    points: 8e6,
    steps: 5e7,
};

/// How deep elements may lie in one another, with what they name.
const DEEPEST: u32 = 128;
/// The most names of other elements in a file.
const MOST_NAMES: usize = 1 << 20;
/// The most elements and texts in a file's XML.
const MOST_NODES: u32 = 500_000;
/// The most attributes of one element, which are compared with one another,
/// and of all.
const MOST_ATTRIBUTES: u32 = 512;
const MOST_ATTRIBUTES_IN_ALL: u32 = 2_000_000;
/// The most prefixes of namespaces, which elements hand down.
const MOST_PREFIXES: usize = 64;

/// The most curves of one arc: for a radius of some 1e13.
const MOST_IN_ARC: f64 = 300.;

/// Why an SVG is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refused {
    Damaged,
    TooMuch,
}
use Refused::{Damaged, TooMuch};

impl Load {
    fn plus(self, other: Self, times: f64) -> Self {
        Self {
            elements: self.elements + other.elements * times,
            bytes: self.bytes + other.bytes * times,
            names: self.names + other.names * times,
            letters: self.letters + other.letters * times,
            points: self.points + other.points * times,
            steps: self.steps + other.steps * times,
        }
    }

    /// Adds what an SVG within this one comes to; whether that may still be.
    pub(super) fn add(&mut self, other: &Self) -> bool {
        *self = self.plus(*other, 1.);
        self.elements <= MOST.elements
            && self.bytes <= MOST.bytes
            && self.names <= MOST.names
            && self.letters <= MOST.letters
            && self.points <= MOST.points
            && self.steps <= MOST.steps
    }
}

/// The XML of an SVG, unless reading it would take too much.
pub(super) fn read(text: &str) -> Result<Document<'_>, Refused> {
    scan(text)?;
    let options = ParsingOptions {
        allow_dtd: true,
        nodes_limit: MOST_NODES,
        ..Default::default()
    };
    Document::parse_with_options(text, options).map_err(|e| match e {
        roxmltree::Error::NodesLimitReached => TooMuch,
        _ => Damaged,
    })
}

/// Looks for what roxmltree takes long over, or much memory.
fn scan(text: &str) -> Result<(), Refused> {
    let bytes = text.as_bytes();
    let (mut here, mut all) = (0, 0);
    let mut prefixes = HashSet::new();
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'<' => here = 0,
            b'=' => {
                let mut after = bytes[i + 1..].iter().take(64);
                if !matches!(
                    after.find(|b| !b.is_ascii_whitespace()),
                    Some(b'"' | b'\'') | None
                ) {
                    continue;
                }
                (here, all) = (here + 1, all + 1);
                if here > MOST_ATTRIBUTES || all > MOST_ATTRIBUTES_IN_ALL {
                    return Err(TooMuch);
                }
            }
            b'x' if bytes[i..].starts_with(b"xmlns") => {
                let name = bytes[i..].split(|b| *b == b'=').next().unwrap_or_default();
                prefixes.insert(&name[..name.len().min(64)]);
                if prefixes.len() > MOST_PREFIXES {
                    return Err(TooMuch);
                }
            }
            _ => {}
        }
    }
    // Entities stand for text, and could for elements or one another: those
    // that drawing programs write are addresses of namespaces.
    if text.contains("<!ENTITY") {
        let from = text.find("<!DOCTYPE").unwrap_or(0);
        let to = text[from..].find("]").map_or(text.len(), |to| from + to);
        let last = text.rfind("<!ENTITY").unwrap_or(0);
        let kind = &text[from..to.max(last)];
        let mut quote = None;
        for c in kind.chars() {
            match (quote, c) {
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), _) if q == c => quote = None,
                (Some(_), '<' | '&') => return Err(TooMuch),
                _ => {}
            }
        }
        let uses = bytes.iter().filter(|b| **b == b'&').count();
        if uses.saturating_mul(kind.len()) > MOST.bytes as usize {
            return Err(TooMuch);
        }
    }
    Ok(())
}

/// The elements usvg knows; it passes over any other with all in it.
fn is_known(node: Node) -> bool {
    let tag = node.tag_name();
    node.is_element()
        && matches!(tag.namespace(), None | Some(SVG))
        && matches!(
            tag.name(),
            "a" | "circle"
                | "clipPath"
                | "defs"
                | "ellipse"
                | "feBlend"
                | "feColorMatrix"
                | "feComponentTransfer"
                | "feComposite"
                | "feConvolveMatrix"
                | "feDiffuseLighting"
                | "feDisplacementMap"
                | "feDistantLight"
                | "feDropShadow"
                | "feFlood"
                | "feFuncA"
                | "feFuncB"
                | "feFuncG"
                | "feFuncR"
                | "feGaussianBlur"
                | "feImage"
                | "feMerge"
                | "feMergeNode"
                | "feMorphology"
                | "feOffset"
                | "fePointLight"
                | "feSpecularLighting"
                | "feSpotLight"
                | "feTile"
                | "feTurbulence"
                | "filter"
                | "g"
                | "image"
                | "line"
                | "linearGradient"
                | "marker"
                | "mask"
                | "path"
                | "pattern"
                | "polygon"
                | "polyline"
                | "radialGradient"
                | "rect"
                | "stop"
                | "svg"
                | "switch"
                | "symbol"
                | "text"
                | "textPath"
                | "tref"
                | "tspan"
                | "use"
        )
}

/// The properties that name elements and are handed down to what is inside.
const HANDED_DOWN: [&str; 5] = ["fill", "stroke", "marker-start", "marker-mid", "marker-end"];

/// Elements, by their places in the document.
type Named = Rc<[usize]>;

/// What is known of an element before what it names is followed.
#[derive(Default)]
struct Element {
    /// Its own, without what is in it.
    own: Load,
    /// What it draws, uses or is cut by, once for each time it is there.
    parts: Vec<usize>,
    /// What it fills and strokes with, and the markers at its points.
    paints: Vec<usize>,
    markers: Vec<usize>,
    /// The points markers stand at, of a shape.
    points: f64,
    /// Whether what it paints with goes to all in what it uses.
    is_use: bool,
}

/// An element weighed with all in it and all it names.
#[derive(Clone, Copy)]
struct Weight {
    load: Load,
    points: f64,
    depth: u32,
}

/// What `xml` comes to with everything it repeats written out.
pub(super) fn weigh(xml: &Document) -> Result<Load, Refused> {
    let elements = elements(xml)?;
    let root = xml.root().id().get_usize();
    let mut weights: Vec<Option<Weight>> = vec![None; elements.len()];
    // Those being weighed, each with whether what it needs has been asked
    // for; one asked for again while it is there names itself in the end.
    let mut open = vec![false; elements.len()];
    let mut stack = vec![(root, false)];
    while let Some((at, asked)) = stack.pop() {
        if weights[at].is_some() {
            continue;
        }
        let element = &elements[at];
        let needs = || element.parts.iter().chain(&element.paints);
        let needs = || needs().chain(&element.markers).copied();
        if !asked {
            if std::mem::replace(&mut open[at], true) {
                return Err(TooMuch);
            }
            stack.push((at, true));
            for part in needs() {
                if weights[part].is_none() {
                    if open[part] {
                        return Err(TooMuch);
                    }
                    stack.push((part, false));
                }
            }
            continue;
        }
        let of = |part: usize| weights[part].expect("weighed before");
        let mut load = element.own;
        let mut points = element.points;
        let mut depth = 0;
        for part in needs() {
            depth = depth.max(of(part).depth + 1);
        }
        for &part in &element.parts {
            load = load.plus(of(part).load, 1.);
            points += of(part).points;
        }
        let mut paint = Load::default();
        for &part in &element.paints {
            paint = paint.plus(of(part).load, 1.);
        }
        let shapes = if element.is_use { load.elements } else { 1. };
        load = load.plus(paint, shapes);
        for &part in &element.markers {
            // What is in a marker can take the paint of the line it is on.
            let marker = of(part).load;
            load = load.plus(marker.plus(paint, marker.elements), points);
        }
        if depth > DEEPEST || !Load::default().add(&load) {
            return Err(TooMuch);
        }
        weights[at] = Some(Weight {
            load,
            points,
            depth,
        });
    }
    Ok(weights[root].map_or(Load::default(), |w| w.load))
}

/// Every element of `xml` with the places of those it names, in the order of
/// the document.
fn elements(xml: &Document) -> Result<Vec<Element>, Refused> {
    let mut ids: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut count = 0;
    for node in xml.descendants() {
        count = count.max(node.id().get_usize() + 1);
        if let Some(id) = node.attribute("id") {
            // Of several with one name usvg takes the first here, the last
            // there.
            ids.entry(id).or_default().push(node.id().get_usize());
        }
    }
    let mut sheet = StyleSheet::new();
    for style in xml.descendants().filter(|n| n.has_tag_name("style")) {
        if let Some(text) = style.text() {
            sheet.parse_more(text);
        }
    }
    let steps = Cell::new(0u32);
    let mut out: Vec<Element> = Vec::new();
    out.resize_with(count, Element::default);
    // What each element hands down.
    let mut down: Vec<[Option<Named>; 5]> = vec![Default::default(); count];
    // The bytes of text in each.
    let mut texts = vec![0usize; count];
    let nodes: Vec<Node> = xml.descendants().collect();
    for node in nodes.iter().rev() {
        let own = match node.is_text() {
            true => node.text().map_or(0, str::len),
            false => 0,
        };
        let at = node.id().get_usize();
        texts[at] += own;
        if let Some(parent) = node.parent() {
            texts[parent.id().get_usize()] += texts[at];
        }
    }
    let mut names = 0;
    let mut sizes = Sizes::default();
    // The lengths of each shape that is made of arcs, for when all sizes
    // are known.
    let mut round: Vec<(usize, bool, Vec<Length>)> = Vec::new();
    for &node in &nodes {
        let at = node.id().get_usize();
        let mut element = Element {
            parts: node
                .children()
                .filter(|n| is_known(*n))
                .map(|n| n.id().get_usize())
                .collect(),
            ..Default::default()
        };
        if !node.is_element() {
            out[at] = element;
            continue;
        }
        let tag = node.tag_name().name();
        let before = steps.get();
        let mut own: [Option<Vec<usize>>; 5] = Default::default();
        let mut inherited = [false; 5];
        let mut bytes = 0;
        let mut lengths = Vec::new();
        let mut look = |name: &str, value: &str| {
            bytes += name.len() + value.len();
            sizes.look(tag, name, value);
            if matches!(
                name,
                "x" | "y" | "width" | "height" | "cx" | "cy" | "r" | "rx" | "ry"
            ) {
                let is_radius = !matches!(name, "x" | "y" | "cx" | "cy");
                lengths.push(Length::read(value, is_radius));
            }
            let found = named(value, &ids);
            names += found.len();
            let place = HANDED_DOWN.iter().position(|n| *n == name);
            let places = match (place, name) {
                (Some(place), _) => place..place + 1,
                (None, "marker") => 2..5,
                _ => {
                    element.parts.extend(&found);
                    return;
                }
            };
            for place in places {
                own[place].get_or_insert_default().extend(&found);
                inherited[place] |= value.trim() == "inherit";
            }
        };
        for attribute in node.attributes() {
            look(attribute.name(), attribute.value());
        }
        for rule in &sheet.rules {
            if rule.selector.matches(&Styled(node, &steps)) {
                for d in &rule.declarations {
                    look(d.name, d.value);
                }
            }
            if f64::from(steps.get()) > MOST.steps {
                return Err(TooMuch);
            }
        }
        if let Some(style) = node.attribute("style") {
            for d in DeclarationTokenizer::from(style) {
                look(d.name, d.value);
            }
        }
        let parent = node.parent().map(|p| p.id().get_usize());
        for place in 0..HANDED_DOWN.len() {
            let above = parent.and_then(|p| down[p][place].clone());
            down[at][place] = match own[place].take() {
                None => above,
                Some(mut own) => {
                    if inherited[place] {
                        own.extend(above.iter().flat_map(|a| a.iter()));
                    }
                    Some(own.into())
                }
            };
        }
        let given = |places: std::ops::Range<usize>| {
            let given = down[at][places].iter().flatten();
            given.flat_map(|n| n.iter().copied()).collect::<Vec<_>>()
        };
        element.points = points(node, tag);
        element.is_use = tag == "use";
        if element.is_use || element.points > 0. || matches!(tag, "text" | "tspan" | "textPath") {
            element.paints = given(0..2);
            element.markers = given(2..5);
        }
        // A link goes elsewhere and draws nothing.
        let href = node
            .attribute((XLINK, "href"))
            .into_iter()
            .chain(node.attribute("href"));
        let mut letters = 0;
        for link in href.filter(|_| tag != "a") {
            let link = link.trim();
            if let Some(found) = link.strip_prefix('#').and_then(|id| ids.get(id)) {
                names += found.len();
                if tag == "tref" {
                    letters += found.iter().map(|f| texts[*f]).sum::<usize>();
                }
                element.parts.extend(found);
            }
        }
        if tag == "text" {
            letters += texts[at];
        }
        if names > MOST_NAMES {
            return Err(TooMuch);
        }
        let inside = node.children().filter(|n| is_known(*n)).count();
        element.own = Load {
            elements: 1.,
            bytes: bytes as f64,
            names: (element.parts.len() - inside) as f64
                + (element.paints.len() + element.markers.len()) as f64,
            letters: letters as f64,
            points: match (tag, node.attribute("d")) {
                ("path", Some(d)) => path_points(d),
                ("rect" | "line", _) => 5.,
                ("polyline" | "polygon", _) => element.points,
                _ => 0.,
            },
            steps: f64::from(steps.get() - before),
        };
        let is_round = matches!(tag, "circle" | "ellipse")
            || tag == "rect" && (node.has_attribute("rx") || node.has_attribute("ry"));
        if is_round {
            round.push((at, tag == "circle", lengths));
        }
        out[at] = element;
    }
    for (at, is_circle, lengths) in round {
        out[at].own.points += sizes.points(&lengths, is_circle);
    }
    Ok(out)
}

/// A length as a shape gives it.
#[derive(Clone, Copy)]
struct Length {
    value: f64,
    unit: Unit,
    is_radius: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Pixel,
    /// Inches and the like.
    Own,
    Percent,
    /// Of the letters: em and ex.
    Letter,
}

impl Length {
    fn read(text: &str, is_radius: bool) -> Self {
        let text = text.trim_start();
        let mut numbers = Numbers(text.as_bytes());
        let value = numbers.next_number().unwrap_or(0.).abs();
        let unit = match numbers.0 {
            [b'%', ..] => Unit::Percent,
            [b'e', b'm' | b'x', ..] => Unit::Letter,
            [] => Unit::Pixel,
            _ => Unit::Own,
        };
        Self {
            value,
            unit,
            is_radius,
        }
    }
}

/// The largest and the smallest that lengths given as a share of something
/// can come to, whatever it is that they lie in.
struct Sizes {
    letters: (f64, f64),
    pages: (f64, f64),
}

impl Default for Sizes {
    fn default() -> Self {
        // The size of letters where none is given, and of an inch.
        Self {
            letters: (1e3, 1e-1),
            pages: (1e3, 1e-1),
        }
    }
}

impl Sizes {
    fn look(&mut self, tag: &str, name: &str, value: &str) {
        let is_page = matches!(
            tag,
            "svg" | "symbol" | "use" | "image" | "marker" | "pattern"
        );
        let of = match name {
            "font-size" | "font" => &mut self.letters,
            "viewBox" => &mut self.pages,
            "width" | "height" if is_page => &mut self.pages,
            _ => return,
        };
        for part in value.split([' ', ',', '/']) {
            let length = Length::read(part, false);
            if length.value == 0. {
                continue;
            }
            if matches!(length.unit, Unit::Own | Unit::Pixel) {
                of.0 = of.0.max(length.value * 100.);
                of.1 = of.1.min(length.value);
            } else {
                // A share of a share: any may lie in any other.
                let share = match length.unit {
                    Unit::Percent => length.value / 100.,
                    _ => length.value,
                };
                of.0 *= share.max(1.);
                of.1 *= share.min(1.);
            }
        }
    }

    /// The points of a shape with these lengths, of four arcs.
    fn points(&self, lengths: &[Length], is_circle: bool) -> f64 {
        let (mut far, mut most, mut least) = (1f64, 0f64, f64::INFINITY);
        for length in lengths.iter().filter(|l| l.value > 0.) {
            let (up, down) = match length.unit {
                Unit::Pixel => (1., 1.),
                Unit::Own => (100., 1.),
                Unit::Percent => (self.pages.0 / 100., self.pages.1 / 100.),
                Unit::Letter => (self.letters.0, self.letters.1 / 2.),
            };
            far += length.value * up;
            if length.is_radius {
                most = most.max(length.value * up);
                least = least.min(length.value * down);
            }
        }
        if most == 0. {
            return 0.;
        }
        // However large, a circle is not flat.
        let least = if is_circle { most } else { least };
        4. * arc_points(far, most, least, 0.25)
    }
}

/// The most points usvg makes an arc of, with ends no farther than `far` from
/// the middle. One too small to join its ends grows until it does.
/// It is `share` of the way round.
fn arc_points(far: f64, most: f64, least: f64, share: f64) -> f64 {
    let long = (far * (most / least)).max(most);
    let round = (12. * 4. * long).powf(1. / 6.).max(4.);
    // The time goes by the square of them; one this large is no drawing's.
    if round > MOST_IN_ARC {
        return f64::INFINITY;
    }
    3. * (1. + round * share)
}

/// The points of the path `d`, at most.
fn path_points(d: &str) -> f64 {
    let mut numbers = Numbers(d.as_bytes());
    let (mut count, mut far) = (0., 0.);
    let mut arcs = Vec::new();
    let mut kind = b'M';
    while let Some(&b) = numbers.0.first() {
        if b.is_ascii_alphabetic() {
            kind = b;
            count += 1.;
            numbers.0 = &numbers.0[1..];
            continue;
        }
        if b.is_ascii_whitespace() || b == b',' {
            numbers.0 = &numbers.0[1..];
            continue;
        }
        if matches!(kind, b'a' | b'A') {
            let Some(arc) = numbers.next_arc() else {
                // usvg stops here as well.
                break;
            };
            far += arc[2].abs() + arc[3].abs();
            arcs.push((arc[0].abs(), arc[1].abs()));
        } else if let Some(number) = numbers.next_number() {
            far += number.abs();
            count += 0.5;
        } else {
            numbers.0 = &numbers.0[1..];
        }
    }
    for (rx, ry) in arcs {
        // One without a radius is a line.
        if rx > 0. && ry > 0. {
            count += arc_points(far, rx.max(ry), rx.min(ry), 1.);
        }
    }
    count
}

/// Reads the numbers of a path or a length, one after another.
struct Numbers<'a>(&'a [u8]);

impl Numbers<'_> {
    fn next_number(&mut self) -> Option<f64> {
        let is_gap = |b: &u8| b.is_ascii_whitespace() || *b == b',';
        let gap = self.0.iter().take_while(|b| is_gap(b)).count();
        let text = &self.0[gap..];
        let digits = |from: usize| {
            let digits = text[from..].iter().take_while(|b| b.is_ascii_digit());
            from + digits.count()
        };
        let start = usize::from(matches!(text.first(), Some(b'+' | b'-')));
        let mut end = digits(start);
        if text.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(text.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(text.get(end + 1), Some(b'+' | b'-')));
            let power = digits(end + 1 + sign);
            if power > end + 1 + sign {
                end = power;
            }
        }
        let number = std::str::from_utf8(&text[..end]).ok()?.parse().ok()?;
        self.0 = &text[end..];
        Some(number)
    }

    /// Both radii of an arc, and where it ends. Its two flags may be
    /// written without a gap.
    fn next_arc(&mut self) -> Option<[f64; 4]> {
        let radii = [self.next_number()?, self.next_number()?];
        self.next_number()?;
        for _ in 0..2 {
            let is_flag = |b: &u8| matches!(b, b'0' | b'1');
            let at = self.0.iter().position(is_flag)?;
            self.0 = &self.0[at + 1..];
        }
        let end = [self.next_number()?, self.next_number()?];
        Some([radii[0], radii[1], end[0], end[1]])
    }
}

/// The elements a value names with `url(#...)`.
fn named(value: &str, ids: &HashMap<&str, Vec<usize>>) -> Vec<usize> {
    let mut out = Vec::new();
    for part in value.split("url(").skip(1) {
        let is_edge = |c: char| c.is_whitespace() || matches!(c, '"' | '\'');
        let part = part.trim_start_matches(is_edge);
        let Some(part) = part.strip_prefix('#') else {
            continue;
        };
        let end = part.find(|c| is_edge(c) || c == ')').unwrap_or(part.len());
        out.extend(ids.get(&part[..end]).into_iter().flatten());
    }
    out
}

/// At how many points of a shape a marker can stand; none for what is not a
/// shape.
fn points(node: Node, tag: &str) -> f64 {
    let list = match tag {
        "path" => node.attribute("d"),
        "polyline" | "polygon" => node.attribute("points"),
        "rect" | "circle" | "ellipse" | "line" => return 16.,
        _ => return 0.,
    };
    // As many as it has numbers, and those that close it.
    let mut in_number = false;
    let mut count = 4;
    for b in list.unwrap_or_default().bytes() {
        let digit = b.is_ascii_digit();
        count += usize::from(digit && !in_number) + usize::from(matches!(b, b'z' | b'Z' | b'.'));
        in_number = digit;
    }
    count as f64
}

/// An element as a style sheet is matched with it, counting the steps.
struct Styled<'a, 'input>(Node<'a, 'input>, &'a Cell<u32>);

impl Styled<'_, '_> {
    /// Whether there may be more steps.
    fn step(&self) -> bool {
        self.1.set(self.1.get().saturating_add(1));
        f64::from(self.1.get()) <= MOST.steps
    }
}

impl simplecss::Element for Styled<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        let parent = self.0.parent_element().filter(|_| self.step())?;
        Some(Self(parent, self.1))
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        let prev = self.0.prev_sibling_element().filter(|_| self.step())?;
        Some(Self(prev, self.1))
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.step() && self.0.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator<'_>) -> bool {
        self.step() && self.0.attribute(name).is_some_and(|v| operator.matches(v))
    }

    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        self.step()
            && matches!(class, PseudoClass::FirstChild)
            && self.0.prev_sibling_element().is_none()
    }
}
