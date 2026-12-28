//! The styles of an .ods file: a style is a name, its parent and what it
//! sets, and what a cell looks like is all of that along the way. Here
//! each becomes the fonts, fills, borders and formats an .xlsx file has.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;

use super::super::model::{
    ALIGNMENT, BORDER, Border, Color, FILL, FONT, Fill, Font, NUMBER, PROTECTION, StylesXml, Xf,
    attr, text_value,
};
use super::super::xml::Node;
use super::numbers;

/// A length in inches.
pub(super) fn inches(text: &str) -> Option<f64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let per_inch = match &text[split..] {
        "in" => 1.,
        "cm" => 2.54,
        "mm" => 25.4,
        "pt" => 72.,
        "pc" => 6.,
        "px" => 96.,
        _ => return None,
    };
    let value = text[..split].trim().parse::<f64>().ok()? / per_inch;
    // Larger than any page or sheet, and no length at all.
    (value.abs() < 1e6).then_some(value)
}

/// A length in twentieths of a point, as rows and fonts have theirs.
pub(super) fn twentieths(text: &str) -> Option<u16> {
    let value = (inches(text)? * 1440.).round();
    (0. ..65536.).contains(&value).then_some(value as u16)
}

/// `#RRGGBB`; `None` for `transparent` and the like.
pub(super) fn rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

/// What a cell looks like, all its styles together.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    font: Font,
    fill: Option<[u8; 3]>,
    down: bool,
    up: bool,
    sides: [(u8, Color); 5],
    rotation: u8,
    indent: u8,
    horizontal: u16,
    vertical: u16,
    wrap: bool,
    shrink: bool,
    reading: u16,
    locked: bool,
    hidden: bool,
    number: u16,
}

impl Look {
    fn new() -> Self {
        Self {
            font: Font {
                size: 220,
                family: 2,
                color: Color::Rgb([0, 0, 0]),
                name: "Calibri".into(),
                ..Font::default()
            },
            fill: None,
            down: false,
            up: false,
            sides: [(0, Color::None); 5],
            rotation: 0,
            indent: 0,
            horizontal: 0,
            vertical: 2,
            wrap: false,
            shrink: false,
            reading: 0,
            locked: true,
            hidden: false,
            number: 0,
        }
    }

    /// The parts in which it is not `other`, by the bits of [`Xf`].
    fn differs(&self, other: &Self) -> u8 {
        let mut parts = 0;
        for (bit, differs) in [
            (NUMBER, self.number != other.number),
            (FONT, self.font != other.font),
            (FILL, self.fill != other.fill),
            (
                BORDER,
                (self.sides, self.up, self.down) != (other.sides, other.up, other.down),
            ),
            (
                ALIGNMENT,
                (self.rotation, self.indent, self.horizontal, self.vertical)
                    != (
                        other.rotation,
                        other.indent,
                        other.horizontal,
                        other.vertical,
                    )
                    || (self.wrap, self.shrink, self.reading)
                        != (other.wrap, other.shrink, other.reading),
            ),
            (
                PROTECTION,
                (self.locked, self.hidden) != (other.locked, other.hidden),
            ),
        ] {
            if differs {
                parts |= bit;
            }
        }
        parts
    }
}

/// A cell's format, once worked out.
#[derive(Debug, Clone)]
pub(super) struct Format {
    /// The style's name.
    pub name: String,
    /// Its place among the cells' formats.
    pub xf: u32,
    /// Its font, a place among the fonts.
    pub font: usize,
    /// The style has conditions, or a parent of it does.
    pub conditional: bool,
}

/// A condition of a style: the style to take where it holds.
#[derive(Debug, Clone)]
pub(super) struct Map {
    pub condition: String,
    pub style: String,
    pub base: Option<String>,
}

/// Where a style is: named ones are in `styles.xml` and people choose
/// them, automatic ones are in `content.xml` and may have the same names.
const NAMED: usize = 0;
const AUTOMATIC: usize = 1;

#[derive(Default)]
pub(super) struct Looks {
    styles: [HashMap<String, Node>; 2],
    data: [HashMap<String, Node>; 2],
    /// Gradients, dashes, arrowheads and the like, by their elements and
    /// names.
    drawn: HashMap<String, Node>,
    /// The styles of lists, by their names.
    lists: [HashMap<String, Node>; 2],
    /// Font families by the name styles give them, and their kind.
    faces: HashMap<String, (String, u8)>,
    base: Option<Look>,
    looks: HashMap<(usize, String), Rc<Look>>,
    formats: HashMap<String, Rc<Format>>,
    /// The named styles as the file has them, but for the first of all.
    named: Vec<String>,
    /// The same in the order they get their numbers.
    order: Vec<String>,
    numbers: HashMap<String, u16>,
    dxfs: HashMap<String, u32>,
    codes: HashMap<String, u16>,
    fonts: Vec<Font>,
    font_places: HashMap<String, usize>,
    /// The fonts of text by that of its cell and the styles it has.
    text_fonts: HashMap<usize, HashMap<Vec<String>, usize>>,
    fills: Vec<[u8; 3]>,
    borders: Vec<String>,
    xfs: HashMap<String, u32>,
    out: StylesXml,
    /// More formats than Excel has room for.
    pub full: bool,
}

/// Fonts, fills, borders and formats past this many are the first one.
/// Excel's own limit is near it.
const MAX_FORMATS: usize = 65_000;

impl Looks {
    /// Takes the styles out of `styles.xml`, or with `automatic` out of
    /// `content.xml`.
    pub(super) fn add(&mut self, list: Node, automatic: bool) {
        let space = usize::from(automatic);
        for child in list.children {
            let super::super::xml::Child::Node(node) = child else {
                continue;
            };
            match node.tag.name.as_str() {
                "style:default-style" if node.get("style:family") == Some("table-cell") => {
                    let mut look = Look::new();
                    // Only the font: Excel wraps every cell of a file from
                    // LibreOffice, which says so here and does not mean it.
                    if let Some(text) = node.child("style:text-properties") {
                        self.font(&mut look.font, text);
                    }
                    self.base = Some(look);
                }
                "style:style" | "style:default-style" => {
                    let family = node.get("style:family").unwrap_or_default();
                    let name = node.get("style:name").unwrap_or_default();
                    if family == "table-cell" && !automatic && name != "Default" {
                        self.named.push(name.to_owned());
                    }
                    let key = key(family, name);
                    self.styles[space].insert(key, node);
                }
                "draw:gradient" | "draw:hatch" | "draw:fill-image" | "draw:stroke-dash" => {
                    if let Some(name) = node.get("draw:name") {
                        self.drawn.insert(key(&node.tag.name, name), node);
                    }
                }
                "text:list-style" => {
                    if let Some(name) = node.get("style:name") {
                        self.lists[space].insert(name.to_owned(), node);
                    }
                }
                kind if kind.starts_with("number:") => {
                    if let Some(name) = node.get("style:name") {
                        self.data[space].insert(name.to_owned(), node);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn add_faces(&mut self, list: &Node) {
        for face in list.all("style:font-face") {
            let (Some(name), Some(family)) = (face.get("style:name"), face.get("svg:font-family"))
            else {
                continue;
            };
            let kind = kind_of(face.get("style:font-family-generic"));
            self.faces
                .insert(name.to_owned(), (family_name(family), kind));
        }
    }

    /// Everything is known: the first of each list is what a cell without
    /// a style has.
    pub(super) fn start(&mut self) {
        let look = self.cell_look(NAMED, "Default");
        self.order.push("Default".into());
        self.numbers.insert("Default".into(), 0);
        for name in std::mem::take(&mut self.named) {
            self.number_of(&name);
        }
        let xf = self.xf(&look, Some(0), 0);
        self.format_place(&xf);
    }

    fn style(&self, family: &str, name: &str) -> Option<&Node> {
        let key = key(family, name);
        self.styles[AUTOMATIC]
            .get(&key)
            .or_else(|| self.styles[NAMED].get(&key))
    }

    /// What a row's, column's or sheet's style says: the attribute `name`
    /// of the element `group` in it.
    pub(super) fn property(
        &self,
        family: &str,
        style: Option<&str>,
        group: &str,
        name: &str,
    ) -> Option<&str> {
        self.style(family, style?)?.child(group)?.get(name)
    }

    /// The style `name` of a family among the automatic or the named ones;
    /// that without a name is what the others of its family start from.
    pub(super) fn node(&self, automatic: bool, family: &str, name: &str) -> Option<&Node> {
        self.styles[usize::from(automatic)].get(&key(family, name))
    }

    pub(super) fn is_automatic(&self, family: &str, name: &str) -> bool {
        self.styles[AUTOMATIC].contains_key(&key(family, name))
    }

    /// The gradient, dash or the like `name`.
    pub(super) fn drawn(&self, kind: &str, name: &str) -> Option<&Node> {
        self.drawn.get(&key(kind, name))
    }

    /// What a list of the style `name` has at a level, counted from 1.
    pub(super) fn list_level(&self, name: &str, level: u32) -> Option<&Node> {
        let list = self.lists[AUTOMATIC]
            .get(name)
            .or_else(|| self.lists[NAMED].get(name))?;
        // No list has more of them.
        let mut levels = list.nodes().take(10);
        levels.find(|n| n.tag.count("text:level") == level)
    }

    /// The font family that styles call `name`.
    pub(super) fn face(&self, name: &str) -> String {
        let known = self.faces.get(name).map(|(family, _)| family);
        known.map_or_else(|| family_name(name), Clone::clone)
    }

    pub(super) fn master_page(&self, sheet_style: Option<&str>) -> Option<&str> {
        self.style("table", sheet_style?)?
            .get("style:master-page-name")
    }

    /// The conditions of a cell's style, its parents' with them.
    pub(super) fn conditions(&self, style: &str) -> Vec<Map> {
        let mut out = Vec::new();
        for (space, name) in self.chain(self.space_of(style), style) {
            let Some(node) = self.styles[space].get(&key("table-cell", &name)) else {
                continue;
            };
            out.extend(node.all("style:map").filter_map(|m| {
                Some(Map {
                    condition: m.get("style:condition")?.to_owned(),
                    style: m.get("style:apply-style-name")?.to_owned(),
                    base: m.get("style:base-cell-address").map(str::to_owned),
                })
            }));
        }
        out
    }

    fn space_of(&self, name: &str) -> usize {
        usize::from(self.styles[AUTOMATIC].contains_key(&key("table-cell", name)))
    }

    /// A style and its parents, each once, and no more of them than any
    /// program has.
    fn chain(&self, space: usize, name: &str) -> Vec<(usize, String)> {
        let mut out = vec![(space, name.to_owned())];
        let mut seen: HashSet<&str> = HashSet::new();
        let mut at = self.styles[space].get(&key("table-cell", name));
        while let Some(parent) = at.and_then(|n| n.get("style:parent-style-name")) {
            if !seen.insert(parent) || seen.len() > 64 {
                break;
            }
            out.push((NAMED, parent.to_owned()));
            at = self.styles[NAMED].get(&key("table-cell", parent));
        }
        // Excel writes no parents and means the style of all other cells.
        if self.base.is_none() && out.iter().all(|(_, name)| name != "Default") {
            out.push((NAMED, "Default".into()));
        }
        out
    }

    fn cell_look(&mut self, space: usize, name: &str) -> Rc<Look> {
        let mut waiting = Vec::new();
        let mut look = None;
        for link in self.chain(space, name) {
            if let Some(known) = self.looks.get(&link) {
                look = Some(known.clone());
                break;
            }
            waiting.push(link);
        }
        let mut look = look.unwrap_or_else(|| Rc::new(self.base.clone().unwrap_or_else(Look::new)));
        for link in waiting.into_iter().rev() {
            if let Some(node) = self.styles[link.0].remove(&key("table-cell", &link.1)) {
                let mut own = (*look).clone();
                self.apply(&mut own, &node, link.0);
                self.styles[link.0].insert(key("table-cell", &link.1), node);
                look = Rc::new(own);
            }
            self.looks.insert(link, look.clone());
        }
        look
    }

    /// The format of cells of the style `name`.
    pub(super) fn format(&mut self, name: &str) -> Rc<Format> {
        if let Some(format) = self.formats.get(name) {
            return format.clone();
        }
        let space = self.space_of(name);
        let look = self.cell_look(space, name);
        // The named style nearest to it.
        let chain = self.chain(space, name);
        let named = chain
            .iter()
            .find(|(s, n)| *s == NAMED && self.styles[NAMED].contains_key(&key("table-cell", n)))
            .map_or("Default", |(_, n)| n.as_str())
            .to_owned();
        let conditional = chain.iter().any(|(s, n)| {
            self.styles[*s]
                .get(&key("table-cell", n))
                .is_some_and(|n| n.child("style:map").is_some())
        });
        let style = self.number_of(&named);
        let of_style = self.cell_look(NAMED, &named);
        let xf = self.xf(&look, Some(style), look.differs(&of_style));
        let format = Rc::new(Format {
            name: name.to_owned(),
            xf: self.format_place(&xf),
            font: usize::from(xf.font),
            conditional,
        });
        self.formats.insert(name.to_owned(), format.clone());
        format
    }

    fn number_of(&mut self, named: &str) -> u16 {
        if let Some(number) = self.numbers.get(named) {
            return *number;
        }
        if self.order.len() >= MAX_FORMATS {
            self.full = true;
            return 0;
        }
        let number = self.order.len() as u16;
        self.order.push(named.to_owned());
        self.numbers.insert(named.to_owned(), number);
        number
    }

    fn format_place(&mut self, xf: &Xf) -> u32 {
        let xml = xf.xml();
        if let Some(place) = self.xfs.get(&xml) {
            return *place;
        }
        if self.out.formats.len() >= MAX_FORMATS {
            self.full = true;
            return 0;
        }
        let place = self.out.formats.len() as u32;
        self.out.formats.push(xml.clone());
        self.xfs.insert(xml, place);
        place
    }

    fn xf(&mut self, look: &Look, style: Option<u16>, applied: u8) -> Xf {
        let border = Border {
            down: look.down,
            up: look.up,
            sides: look.sides,
        };
        let border = place(&mut self.borders, border.xml(), &mut self.full);
        // Fills begin with none and one Excel keeps for itself.
        let fill = look
            .fill
            .map_or(0, |f| place(&mut self.fills, f, &mut self.full) + 2);
        Xf {
            style,
            number: look.number,
            font: self.font_place(&look.font) as u16,
            fill,
            border,
            rotation: look.rotation,
            indent: look.indent,
            horizontal: look.horizontal,
            vertical: look.vertical,
            wrap: look.wrap,
            shrink: look.shrink,
            reading: look.reading,
            locked: look.locked,
            hidden: look.hidden,
            applied,
            ..Xf::default()
        }
    }

    fn font_place(&mut self, font: &Font) -> usize {
        let key = font.xml("font", "name");
        if let Some(place) = self.font_places.get(&key) {
            return *place;
        }
        if self.fonts.len() >= MAX_FORMATS {
            self.full = true;
            return 0;
        }
        self.fonts.push(font.clone());
        self.font_places.insert(key, self.fonts.len() - 1);
        self.fonts.len() - 1
    }

    /// The font of text styled `styles`, the innermost last, in a cell
    /// whose own is `font`.
    pub(super) fn text_font(&mut self, font: usize, styles: &[String]) -> usize {
        if let Some(place) = self.text_fonts.get(&font).and_then(|of| of.get(styles)) {
            return *place;
        }
        let place = self.make_text_font(font, styles);
        let of_font = self.text_fonts.entry(font).or_default();
        // A file has no more than this of them that is not made to.
        if of_font.len() < MAX_FORMATS {
            of_font.insert(styles.to_vec(), place);
        }
        place
    }

    fn make_text_font(&mut self, font: usize, styles: &[String]) -> usize {
        let mut own = self.fonts[font].clone();
        for style in styles {
            let mut links = Vec::new();
            let mut at = Some(style.as_str());
            while let Some(node) = at.and_then(|name| self.style("text", name)) {
                links.push(node);
                at = node.get("style:parent-style-name");
                if links.len() == 16 {
                    break;
                }
            }
            for node in links.into_iter().rev() {
                if let Some(text) = node.child("style:text-properties") {
                    self.font(&mut own, text);
                }
            }
        }
        self.font_place(&own)
    }

    pub(super) fn fonts(&self) -> &[Font] {
        &self.fonts
    }

    /// The look a condition gives, a place among the `dxfs`.
    pub(super) fn dxf(&mut self, name: &str) -> u32 {
        if let Some(place) = self.dxfs.get(name) {
            return *place;
        }
        let place = self.out.conditional.len() as u32;
        let xml = self.dxf_xml(name);
        self.out.conditional.push(xml);
        self.dxfs.insert(name.to_owned(), place);
        place
    }

    pub(super) fn dxf_at(&self, place: u32) -> &str {
        &self.out.conditional[place as usize]
    }

    fn dxf_xml(&mut self, name: &str) -> String {
        // LibreOffice calls the style by the name people see.
        let name = if self.style("table-cell", name).is_some() {
            name.to_owned()
        } else {
            self.styles[NAMED]
                .iter()
                .filter(|(k, _)| k.starts_with("table-cell\0"))
                .find(|(_, n)| n.get("style:display-name") == Some(name))
                .and_then(|(_, n)| n.get("style:name"))
                .unwrap_or(name)
                .to_owned()
        };
        let space = self.space_of(&name);
        let look = self.cell_look(space, &name);
        let from_default = self.chain(space, &name).iter().any(|(_, n)| n == "Default");
        let before = if from_default {
            self.cell_look(NAMED, "Default")
        } else {
            Rc::new(self.base.clone().unwrap_or_else(Look::new))
        };
        let mut out = String::from("<dxf>");
        let (new, old) = (&look.font, &before.font);
        let mut font = String::new();
        for (tag, new, old) in [
            ("b", new.bold, old.bold),
            ("i", new.italic, old.italic),
            ("strike", new.strike, old.strike),
        ] {
            if new != old {
                font += &if new {
                    format!("<{tag}/>")
                } else {
                    format!(r#"<{tag} val="0"/>"#)
                };
            }
        }
        if new.underline != old.underline {
            font += &super::super::model::underline_xml(new.underline.into());
        }
        if new.color != old.color {
            font += &new.color.xml("color");
        }
        if !font.is_empty() {
            let _ = write!(out, "<font>{font}</font>");
        }
        if look.number != before.number {
            let code = self
                .codes
                .iter()
                .find(|(_, id)| **id == look.number)
                .map(|(code, _)| code.as_str())
                .or_else(|| crate::layout::builtin_format(look.number.into()))
                .unwrap_or("General");
            let _ = write!(
                out,
                r#"<numFmt numFmtId="{}" formatCode="{}"/>"#,
                look.number,
                text_value(code)
            );
        }
        if let Some(fill) = look.fill.filter(|_| look.fill != before.fill) {
            out += &Fill::Pattern {
                pattern: 1,
                front: Color::Rgb(fill),
                back: Color::Rgb(fill),
            }
            .xml();
        }
        if look.sides != before.sides {
            out.push_str("<border>");
            for (name, (line, color)) in ["left", "right", "top", "bottom"].iter().zip(look.sides) {
                if line != 0 {
                    out += &super::super::model::side_xml(name, line, color);
                }
            }
            out.push_str("</border>");
        }
        out + "</dxf>"
    }

    /// Sets what `node`, a style in `space`, sets.
    fn apply(&mut self, look: &mut Look, node: &Node, space: usize) {
        if let Some(name) = node.get("style:data-style-name") {
            look.number = self.number(space, name);
        }
        let cell = node.child("style:table-cell-properties");
        let paragraph = node.child("style:paragraph-properties");
        if let Some(p) = paragraph {
            if let Some(align) = p.get("fo:text-align") {
                look.horizontal = match align {
                    "start" | "left" => 1,
                    "center" => 2,
                    "end" | "right" => 3,
                    "justify" if p.get("css3t:text-justify") == Some("distribute") => 7,
                    "justify" => 5,
                    _ => 0,
                };
            }
            if let Some(margin) = p.get("fo:margin-left").and_then(inches) {
                // Three spaces' width each.
                look.indent = (margin * 2.54 / 0.353).round().clamp(0., 250.) as u8;
            }
            match p.get("style:writing-mode") {
                Some("rl" | "rl-tb") => look.reading = 2,
                Some("lr" | "lr-tb") => look.reading = 1,
                Some(_) => look.reading = 0,
                None => {}
            }
        }
        if let Some(cell) = cell {
            for (name, value) in &cell.tag.attrs {
                let value = value.as_str();
                match name.as_str() {
                    "fo:background-color" => look.fill = rgb(value),
                    "fo:border" => look.sides[..4].fill(side(value)),
                    "fo:wrap-option" => look.wrap = value == "wrap",
                    "style:shrink-to-fit" => look.shrink = value == "true",
                    "style:vertical-align" => {
                        look.vertical = match value {
                            "top" => 0,
                            "middle" => 1,
                            "justify" => 3,
                            _ => 2,
                        }
                    }
                    "css3t:vertical-justify" if value == "distribute" => look.vertical = 4,
                    "style:rotation-angle" => {
                        // Down from the line is past 90 in Excel.
                        let turn = value
                            .trim_end_matches("deg")
                            .parse::<f64>()
                            .unwrap_or(0.)
                            .rem_euclid(360.)
                            .round();
                        look.rotation = match turn as u16 {
                            0..=90 => turn as u8,
                            270..=359 => (450. - turn) as u8,
                            _ => 0,
                        };
                    }
                    "style:cell-protect" => {
                        look.locked = value != "none" && value != "formula-hidden";
                        look.hidden = value.contains("hidden");
                    }
                    _ => {}
                }
            }
            // One side's after all sides', in whatever order they come.
            for (i, name) in [
                "fo:border-left",
                "fo:border-right",
                "fo:border-top",
                "fo:border-bottom",
            ]
            .iter()
            .enumerate()
            {
                if let Some(value) = cell.get(name) {
                    look.sides[i] = side(value);
                }
            }
            for (name, up) in [
                ("style:diagonal-bl-tr", true),
                ("style:diagonal-tl-br", false),
            ] {
                if let Some(value) = cell.get(name) {
                    let line = side(value);
                    let set = line.0 != 0;
                    if up {
                        look.up = set;
                    } else {
                        look.down = set;
                    }
                    if set {
                        look.sides[4] = line;
                    }
                }
            }
            if !look.up && !look.down {
                look.sides[4] = (0, Color::None);
            }
            match cell.get("style:direction") {
                Some("ttb") => look.rotation = 255,
                _ if look.rotation == 255 => look.rotation = 0,
                _ => {}
            }
            // The alignment is only the cell's when it says it is.
            if cell.get("style:text-align-source") == Some("value-type") {
                look.horizontal = 0;
            }
            match cell.get("style:repeat-content") {
                Some("true") => look.horizontal = 4,
                _ if look.horizontal == 4 && cell.get("style:repeat-content").is_some() => {
                    look.horizontal = 0;
                }
                _ => {}
            }
        }
        if !matches!(look.horizontal, 1 | 3 | 7) {
            look.indent = 0;
        }
        if let Some(text) = node.child("style:text-properties") {
            self.font(&mut look.font, text);
        }
    }

    /// Sets what `text`, a style's `<style:text-properties>`, sets.
    fn font(&self, font: &mut Font, text: &Node) {
        // A family written out goes before one by its name.
        let family = text
            .get("fo:font-family")
            .map(|f| (family_name(f), None))
            .or_else(|| {
                let name = text.get("style:font-name")?;
                Some(match self.faces.get(name) {
                    Some((family, kind)) => (family.clone(), Some(*kind)),
                    None => (name.to_owned(), None),
                })
            });
        if let Some((name, kind)) = family.filter(|(name, _)| !name.is_empty()) {
            if font.name != name {
                font.family = kind.unwrap_or(2);
            }
            font.name = name;
        }
        if text.get("style:font-family-generic").is_some() {
            font.family = kind_of(text.get("style:font-family-generic"));
        }
        for (name, value) in &text.tag.attrs {
            let value = value.as_str();
            match name.as_str() {
                "fo:font-size" => {
                    if let Some(size) = twentieths(value) {
                        // Excel's sizes are from 1 to 409 points.
                        font.size = size.clamp(20, 409 * 20);
                    }
                }
                "fo:font-weight" => {
                    font.bold = value == "bold" || value.parse::<u32>().is_ok_and(|w| w >= 600);
                }
                "fo:font-style" => font.italic = matches!(value, "italic" | "oblique"),
                "style:text-outline" => font.outline = value == "true",
                "fo:text-shadow" => font.shadow = value != "none",
                "style:text-line-through-style" => font.strike = value != "none",
                "style:text-line-through-type" => font.strike = value != "none",
                "fo:color" => {
                    if let Some(color) = rgb(value) {
                        font.color = Color::Rgb(color);
                    }
                }
                "style:text-position" => {
                    let place = value.split_ascii_whitespace().next().unwrap_or_default();
                    let shift = place.trim_end_matches('%').parse::<f64>().unwrap_or(0.);
                    font.vertical = match place {
                        "super" => 1,
                        "sub" => 2,
                        _ if shift > 0. => 1,
                        _ if shift < 0. => 2,
                        _ => 0,
                    };
                }
                _ => {}
            }
        }
        match (
            text.get("style:text-underline-style"),
            text.get("style:text-underline-type"),
        ) {
            (Some("none"), _) | (None, Some("none")) => font.underline = 0,
            (_, Some("double")) => font.underline = 2,
            (Some(_), _) | (None, Some(_)) => font.underline = 1,
            (None, None) => {}
        }
    }

    /// The number format the data style `name` is; `None` for General.
    pub(super) fn code(&self, name: &str) -> Option<String> {
        let find = |name: &str| self.data.iter().rev().find_map(|space| space.get(name));
        numbers::code(find(name)?, &find)
    }

    /// The number of the format the data style `name` is.
    fn number(&mut self, space: usize, name: &str) -> u16 {
        let find = |name: &str| {
            self.data[space]
                .get(name)
                .or_else(|| self.data[1 - space].get(name))
        };
        let Some(code) = find(name).and_then(|style| numbers::code(style, &find)) else {
            return 0;
        };
        let plain = code.replace("\\-", "-").replace("\\ ", " ");
        let builtin = (1..=4)
            .chain(9..=17)
            .chain([49])
            .find(|id| crate::layout::builtin_format(*id) == Some(plain.as_str()));
        if let Some(id) = builtin {
            return id as u16;
        }
        if let Some(id) = self.codes.get(&code) {
            return *id;
        }
        // The first number Excel leaves for a file's own.
        let id = 164 + self.codes.len();
        if self.codes.len() >= MAX_FORMATS {
            self.full = true;
            return 0;
        }
        self.out.numbers.push(format!(
            r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
            text_value(&code)
        ));
        self.codes.insert(code, id as u16);
        id as u16
    }

    /// The styles part, when no more cells come.
    pub(super) fn finish(&mut self) -> String {
        let mut used = HashSet::new();
        // The last number put after a name that many styles have.
        let mut numbered: HashMap<String, usize> = HashMap::new();
        let default = self.cell_look(NAMED, "Default");
        for (i, name) in self.order.clone().into_iter().enumerate() {
            let look = self.cell_look(NAMED, &name);
            let mut applied = if i == 0 { 63 } else { look.differs(&default) };
            let node = self.styles[NAMED].get(&key("table-cell", &name));
            if let Some(node) = node {
                for (bit, set) in [
                    (NUMBER, node.get("style:data-style-name").is_some()),
                    (FONT, node.child("style:text-properties").is_some()),
                ] {
                    if set && i > 0 && look.differs(&default) & bit != 0 {
                        applied |= bit;
                    }
                }
                let set = node
                    .child("style:table-cell-properties")
                    .is_some_and(|p| p.get("style:vertical-align").is_some());
                applied |= if set { ALIGNMENT } else { 0 };
            }
            let shown = node
                .and_then(|n| n.get("style:display-name"))
                .unwrap_or(&name);
            // As LibreOffice calls the ones it took from Excel.
            let shown = shown.strip_prefix("Excel Built-in ").unwrap_or(shown);
            let mut shown = if i == 0 { "Normal" } else { shown }.to_owned();
            // After a few, a number goes on: a file may give thousands
            // of styles one name.
            let given = shown.clone();
            let mut tries = 0;
            while !used.insert(shown.to_lowercase()) {
                tries += 1;
                if tries <= 4 {
                    shown.push('_');
                } else {
                    let next = numbered.entry(given.to_lowercase()).or_insert(1_usize);
                    *next += 1;
                    shown = format!("{given}_{next}");
                }
            }
            let xf = self.xf(&look, None, applied);
            self.out.style_formats.push(xf.xml());
            let mut xml = String::from("<cellStyle");
            let _ = write!(xml, r#" name="{}""#, text_value(&shown));
            xml += &attr("xfId", i);
            if let Some(id) = builtin_style(&shown) {
                xml += &attr("builtinId", id);
                xml += &attr("customBuiltin", 1);
            }
            self.out.styles.push(xml + "/>");
        }
        let mut out = std::mem::take(&mut self.out);
        out.fonts = std::mem::take(&mut self.fonts);
        out.fills = ["none", "gray125"]
            .iter()
            .map(|p| format!(r#"<fill><patternFill patternType="{p}"/></fill>"#))
            .collect();
        out.fills.extend(self.fills.iter().map(|f| {
            Fill::Pattern {
                pattern: 1,
                front: Color::Rgb(*f),
                back: Color::Rgb(*f),
            }
            .xml()
        }));
        out.borders = std::mem::take(&mut self.borders);
        out.xml()
    }
}

/// The place of `item` in `list`, where it is put if it is new.
fn place<T: PartialEq>(list: &mut Vec<T>, item: T, full: &mut bool) -> u16 {
    if let Some(at) = list.iter().position(|i| *i == item) {
        return at as u16;
    }
    // Looked through one by one, so fewer than there is room for.
    if list.len() >= 4000 {
        *full = true;
        return 0;
    }
    list.push(item);
    (list.len() - 1) as u16
}

fn key(family: &str, name: &str) -> String {
    format!("{family}\0{name}")
}

/// A family as styles write it: the first of a list, without quotes.
pub(super) fn family_name(text: &str) -> String {
    let first = text.split(',').next().unwrap_or_default().trim();
    first.trim_matches(['\'', '"']).to_owned()
}

/// The number Excel has for a kind of font.
fn kind_of(generic: Option<&str>) -> u8 {
    match generic {
        Some("roman") => 1,
        Some("modern") => 3,
        Some("script") => 4,
        Some("decorative") => 5,
        _ => 2,
    }
}

/// One side of a border: how wide, what kind of line and its colour, in
/// any order.
fn side(text: &str) -> (u8, Color) {
    let (mut width, mut line, mut color) = (0.75, None, [0, 0, 0]);
    for word in text.split_ascii_whitespace() {
        match word {
            "none" | "hidden" => return (0, Color::None),
            "thin" => width = 0.75,
            "medium" => width = 1.75,
            "thick" => width = 2.5,
            _ if word.starts_with('#') => color = rgb(word).unwrap_or(color),
            _ => match inches(word) {
                Some(length) => width = length * 72.,
                None => line = Some(word),
            },
        }
    }
    let Some(line) = line.filter(|_| width > 0.) else {
        return (0, Color::None);
    };
    let wide = width > 1.25;
    let number = match line {
        "double" | "double-thin" => 6,
        "dashed" | "fine-dashed" => {
            if wide {
                8
            } else {
                3
            }
        }
        "dotted" => 4,
        "dash-dot" => {
            if wide {
                10
            } else {
                9
            }
        }
        "dash-dot-dot" => {
            if wide {
                12
            } else {
                11
            }
        }
        _ if width < 0.4 => 7,
        _ if width > 2.2 => 5,
        _ if wide => 2,
        _ => 1,
    };
    (number, Color::Rgb(color))
}

/// The number of a style Excel has itself.
fn builtin_style(name: &str) -> Option<u32> {
    const NAMES: [(&str, u32); 28] = [
        ("Normal", 0),
        ("Comma", 3),
        ("Currency", 4),
        ("Percent", 5),
        ("Comma [0]", 6),
        ("Currency [0]", 7),
        ("Hyperlink", 8),
        ("Followed Hyperlink", 9),
        ("Note", 10),
        ("Warning Text", 11),
        ("Title", 15),
        ("Heading 1", 16),
        ("Heading 2", 17),
        ("Heading 3", 18),
        ("Heading 4", 19),
        ("Input", 20),
        ("Output", 21),
        ("Calculation", 22),
        ("Check Cell", 23),
        ("Linked Cell", 24),
        ("Total", 25),
        ("Good", 26),
        ("Bad", 27),
        ("Neutral", 28),
        ("Explanatory Text", 53),
        ("Accent1", 29),
        ("Accent2", 33),
        ("Accent3", 37),
    ];
    if let Some((_, id)) = NAMES.iter().find(|(n, _)| *n == name) {
        return Some(*id);
    }
    // `20% - Accent1` and its kin: four to an accent.
    let (shade, accent) = match name.split_once("% - Accent") {
        Some(("20", accent)) => (1, accent),
        Some(("40", accent)) => (2, accent),
        Some(("60", accent)) => (3, accent),
        Some(_) => return None,
        None => (0, name.strip_prefix("Accent")?),
    };
    let accent: u32 = accent.parse().ok().filter(|a| (1..=6).contains(a))?;
    Some(29 + (accent - 1) * 4 + shade)
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    fn looks(named: &str, automatic: &str) -> Looks {
        let list = |xml: &str| {
            let whole = Pull::new(format!("<a>{xml}</a>").as_bytes()).all();
            let super::super::super::xml::Child::Node(node) =
                whole.children.into_iter().next().unwrap()
            else {
                panic!("no element");
            };
            node
        };
        let mut looks = Looks::default();
        looks.add(list(named), false);
        looks.add(list(automatic), true);
        looks.start();
        looks
    }

    #[test]
    fn lengths_are_inches() {
        for (text, value) in [
            ("1in", Some(1.)),
            ("2.54cm", Some(1.)),
            ("36pt", Some(0.5)),
            ("48px", Some(0.5)),
            ("5%", None),
            ("in", None),
            ("1e300in", None),
            ("NaNin", None),
        ] {
            assert_eq!(inches(text), value, "{text}");
        }
    }

    #[test]
    fn borders_are_lines_by_width_and_kind() {
        let black = Color::Rgb([0, 0, 0]);
        for (text, line) in [
            ("0.74pt solid #000000", (1, black)),
            ("0.05pt solid #000000", (7, black)),
            ("1.76pt solid #000000", (2, black)),
            ("2.49pt solid #ff0000", (5, Color::Rgb([255, 0, 0]))),
            ("thick solid #000000", (5, black)),
            ("1.76pt double-thin #000000", (6, black)),
            ("0.74pt fine-dashed #000000", (3, black)),
            ("1.76pt dash-dot #000000", (10, black)),
            ("none", (0, Color::None)),
            ("", (0, Color::None)),
        ] {
            assert_eq!(side(text), line, "{text}");
        }
    }

    #[test]
    fn a_style_has_what_its_parents_set() {
        let mut looks = looks(
            r##"<style:style style:name="Default" style:family="table-cell"><style:text-properties fo:font-size="10pt" fo:font-family="Arial"/></style:style>
            <style:style style:name="Loud" style:family="table-cell" style:parent-style-name="Default"><style:text-properties fo:font-weight="bold"/></style:style>"##,
            r##"<style:style style:name="ce1" style:family="table-cell" style:parent-style-name="Loud"><style:table-cell-properties fo:background-color="#ff0000"/></style:style>"##,
        );
        let format = looks.format("ce1");
        assert_eq!(format.xf, 1);
        let xml = looks.finish();
        assert!(
            xml.contains(r#"fillId="2" borderId="0" xfId="1" applyFill="1"/>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<cellStyle name="Loud" xfId="1"/>"#),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<b/><sz val="10"/><color rgb="FF000000"/><name val="Arial"/>"#),
            "{xml}"
        );
    }

    #[test]
    fn styles_that_are_their_own_parents_end() {
        let many: String = (0..50_000)
            .map(|i| {
                format!(
                    r#"<style:style style:name="s{i}" style:family="table-cell" style:parent-style-name="s{}"/>"#,
                    (i + 1) % 50_000
                )
            })
            .collect();
        let mut looks = looks(&many, "");
        for i in 0..100 {
            looks.format(&format!("s{i}"));
        }
        looks.dxf("s7");
        assert!(looks.conditions("s7").is_empty());
    }
}
