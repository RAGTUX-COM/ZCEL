//! Fonts, number formats, cell formats and styles. What is newer than the
//! format, a colour of the theme or a gradient, is in a record beside the
//! old one, which has the nearest of the 56 colours.

use std::collections::HashMap;

use zcel_core::style::tint_rgb;

use super::super::super::model::{Color, pattern_name};
use super::super::super::source::{Lost, is_set, number, whole};
use super::super::super::xlsb::write::styles::{
    color, horizontal, on, own_words, side, underline, upright, vertical, words,
};
use super::super::super::xml::Node;
use super::records::{Put, Records, parts_of};
use crate::cells::unescape_excel;

/// The colours numbered from 8, which a workbook may have others for.
const PALETTE: [u32; 56] = [
    0x00_0000, 0xFF_FFFF, 0xFF_0000, 0x00_FF00, 0x00_00FF, 0xFF_FF00, 0xFF_00FF, 0x00_FFFF,
    0x80_0000, 0x00_8000, 0x00_0080, 0x80_8000, 0x80_0080, 0x00_8080, 0xC0_C0C0, 0x80_8080,
    0x99_99FF, 0x99_3366, 0xFF_FFCC, 0xCC_FFFF, 0x66_0066, 0xFF_8080, 0x00_66CC, 0xCC_CCFF,
    0x00_0080, 0xFF_00FF, 0xFF_FF00, 0x00_FFFF, 0x80_0080, 0x80_0000, 0x00_8080, 0x00_00FF,
    0x00_CCFF, 0xCC_FFFF, 0xCC_FFCC, 0xFF_FF99, 0x99_CCFF, 0xFF_99CC, 0xCC_99FF, 0xFF_CC99,
    0x33_66FF, 0x33_CCCC, 0x99_CC00, 0xFF_CC00, 0xFF_9900, 0xFF_6600, 0x66_6699, 0x96_9696,
    0x00_3366, 0x33_9966, 0x00_3300, 0x33_3300, 0x99_3300, 0x99_3366, 0x33_3399, 0x33_3333,
];

/// The cell format a cell without one has; those before it are of styles.
const USUAL: usize = 15;
/// The most cell formats Excel takes in a file of this kind.
const MOST_FORMATS: usize = 4_050;
/// The numbers formats of the workbook's own may have.
const OWN_NUMBERS: std::ops::RangeInclusive<u16> = 164..=382;

const MANY_FORMATS: &str = "some cell formats, of which this format holds 4,050";
const MANY_NUMBERS: &str = "some number formats, of which this format holds 219";
const LOOSE_COLORS: &str = "the exact colors of some text within cells";

/// The 56 colours of the workbook and the theme's.
pub(super) struct Colors {
    /// Those from number 8 on.
    palette: [[u8; 3]; 56],
    /// The workbook has colours of its own there.
    own: bool,
    /// The theme's, in the order the numbers in formats have.
    theme: Vec<[u8; 3]>,
}

impl Colors {
    pub(super) fn new(styles: &Node, theme: &Node) -> Self {
        let mut palette = PALETTE.map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        let mut own = false;
        let list = styles
            .child("colors")
            .and_then(|c| c.child("indexedColors"))
            .into_iter()
            .flat_map(|c| c.all("rgbColor"));
        for (i, node) in list.enumerate().skip(8).take(56) {
            if let Some(rgb) = node.get("rgb").and_then(hex) {
                own |= palette[i - 8] != rgb;
                palette[i - 8] = rgb;
            }
        }
        let scheme = theme
            .child("a:themeElements")
            .and_then(|e| e.child("a:clrScheme"));
        let mut theme: Vec<[u8; 3]> = scheme
            .into_iter()
            .flat_map(Node::nodes)
            .map(|c| {
                let of = |name: &str, attribute: &str| {
                    c.child(name).and_then(|n| n.get(attribute)).and_then(hex)
                };
                of("a:srgbClr", "val")
                    .or_else(|| of("a:sysClr", "lastClr"))
                    .unwrap_or_default()
            })
            .collect();
        // Numbers have each light colour before its dark one.
        for pair in [0, 2] {
            if theme.len() > pair + 1 {
                theme.swap(pair, pair + 1);
            }
        }
        Self {
            palette,
            own,
            theme,
        }
    }

    fn rgb(&self, color: Color) -> Option<[u8; 3]> {
        match color {
            Color::Rgb(rgb) => Some(rgb),
            Color::Theme(place, tint) => {
                let [r, g, b] = *self.theme.get(place as usize)?;
                let tinted = tint_rgb(u32::from_be_bytes([0, r, g, b]), tint);
                let [_, r, g, b] = tinted.to_be_bytes();
                Some([r, g, b])
            }
            Color::Indexed(i @ 0..=7) => Some(self.palette[i as usize]),
            Color::Indexed(i) => self.palette.get(i as usize - 8).copied(),
            Color::None | Color::Auto => None,
        }
    }

    /// The number of the colour nearest to `color`, or `other` for none.
    pub(super) fn nearest(&self, color: Color, other: u16) -> u16 {
        match color {
            Color::None | Color::Auto => return other,
            Color::Indexed(index @ 0..=65) => return index as u16,
            Color::Indexed(_) => return other,
            _ => {}
        }
        let Some(wanted) = self.rgb(color) else {
            return other;
        };
        let far = |c: &[u8; 3]| -> i32 {
            c.iter()
                .zip(wanted)
                .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
                .sum()
        };
        let place = (0..56).min_by_key(|i| far(&self.palette[*i])).unwrap_or(0);
        place as u16 + 8
    }

    /// Whether the number of `color` says all of it.
    fn is_exact(&self, color: Color) -> bool {
        self.rgb(color)
            .is_none_or(|rgb| self.palette.contains(&rgb))
    }
}

fn hex(text: &str) -> Option<[u8; 3]> {
    let [_, r, g, b] = u32::from_str_radix(text, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// A font as its record has it.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Font(Vec<u8>);

/// The formats of the workbook, and what numbers their records have.
pub(super) struct Styles {
    pub colors: Colors,
    fonts: Vec<Font>,
    /// Each font's place, for the texts that have fonts of their own.
    known: HashMap<Font, u16>,
    numbers: Records,
    /// The formats, and what is newer about each.
    formats: Vec<Vec<u8>>,
    newer: Vec<(u16, Vec<u8>)>,
    /// The number of each of the workbook's cell formats.
    cells: Vec<u16>,
    named: Records,
}

impl Styles {
    pub(super) fn new(root: &Node, theme: &Node, lost: &mut Lost) -> Self {
        let of = |name: &str| root.child(name).into_iter().flat_map(Node::nodes);
        let mut out = Self {
            colors: Colors::new(root, theme),
            fonts: Vec::new(),
            known: HashMap::new(),
            numbers: Records::default(),
            formats: Vec::new(),
            newer: Vec::new(),
            cells: Vec::new(),
            named: Records::default(),
        };
        let nothing = Node::default();
        let mut fonts: Vec<&Node> = of("fonts").collect();
        if fonts.is_empty() {
            fonts.push(&nothing);
        }
        for node in &fonts {
            let font = out.font(node);
            let place = out.fonts.len() as u16;
            out.known.entry(font.clone()).or_insert(place);
            out.fonts.push(font);
        }
        // Number 4 is never used, and those before it are always there.
        while out.fonts.len() < 4 {
            out.fonts.push(out.fonts[0].clone());
        }
        let numbers = out.numbers_of(root, lost);

        let made = |out: &mut Self, node: &Node, parent: Option<usize>| {
            let fill = whole::<usize>(node, "fillId").and_then(|i| of("fills").nth(i));
            let border = whole::<usize>(node, "borderId").and_then(|i| of("borders").nth(i));
            let place = whole::<usize>(node, "fontId").unwrap_or(0);
            let number = whole::<u16>(node, "numFmtId").unwrap_or(0);
            let look = Look {
                font: place.min(fonts.len() - 1),
                font_node: fonts.get(place).copied().unwrap_or(&nothing),
                number: numbers.get(&number).copied().unwrap_or(number),
                fill: fill.unwrap_or(&nothing),
                border: border.unwrap_or(&nothing),
            };
            out.format(node, &look, parent);
        };
        let of_styles: Vec<&Node> = of("cellStyleXfs").collect();
        let of_cells: Vec<&Node> = of("cellXfs").collect();
        // The style every workbook has, and the levels of outlines, which
        // look like it.
        let first = of_styles.first().copied().unwrap_or(&nothing);
        for _ in 0..USUAL {
            made(&mut out, first, None);
        }
        let place_of_style = |i: usize| if i == 0 { 0 } else { USUAL + i };
        let parent = |node: &Node| {
            let place = whole::<usize>(node, "xfId").filter(|i| *i < of_styles.len());
            place_of_style(place.unwrap_or(0).min(MOST_FORMATS / 2))
        };
        let usual = of_cells.first().copied().unwrap_or(&nothing);
        made(&mut out, usual, Some(parent(usual)));
        out.cells.push(USUAL as u16);
        for node in of_styles.iter().skip(1).take(MOST_FORMATS / 2) {
            made(&mut out, node, None);
        }
        for node in of_cells.iter().skip(1) {
            if out.formats.len() >= MOST_FORMATS {
                lost.add(MANY_FORMATS);
                break;
            }
            out.cells.push(out.formats.len() as u16);
            made(&mut out, node, Some(parent(node)));
        }
        if of_styles.len() > MOST_FORMATS / 2 + 1 {
            lost.add(MANY_FORMATS);
        }
        let mut has_normal = false;
        for node in of("cellStyles") {
            let place = whole::<usize>(node, "xfId").unwrap_or(0);
            if place < of_styles.len().max(1) && place <= MOST_FORMATS / 2 {
                has_normal |= node.get("builtinId") == Some("0");
                out.style(node, place_of_style(place) as u16);
            }
        }
        if !has_normal {
            out.named.put(0x0293, &[0, 0x80, 0, 0xFF]);
        }
        out
    }

    /// The record's number of the workbook's cell format `place`.
    pub(super) fn cell(&self, place: u32) -> u16 {
        self.cells
            .get(place as usize)
            .copied()
            .unwrap_or(USUAL as u16)
    }

    /// The number formats' records; and the numbers of those that have
    /// another here, of which there are fewer.
    fn numbers_of(&mut self, root: &Node, lost: &mut Lost) -> HashMap<u16, u16> {
        let mut out = HashMap::new();
        let mut next = *OWN_NUMBERS.start();
        for node in root
            .child("numFmts")
            .into_iter()
            .flat_map(|n| n.all("numFmt"))
        {
            let (Some(id), Some(code)) = (whole::<u16>(node, "numFmtId"), node.get("formatCode"))
            else {
                continue;
            };
            let number = if id < *OWN_NUMBERS.start() {
                id
            } else if next > *OWN_NUMBERS.end() {
                lost.add(MANY_NUMBERS);
                out.insert(id, 0);
                continue;
            } else {
                next += 1;
                next - 1
            };
            out.insert(id, number);
            let mut data = Vec::new();
            data.u16(number);
            data.long(&unescape_excel(code));
            self.numbers.put(0x041E, &data);
        }
        out
    }

    fn font(&self, node: &Node) -> Font {
        let val = |name: &str| node.child(name).and_then(|n| n.get("val"));
        let small = |name: &str| val(name).and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
        let mut flags = 0;
        for (bit, name) in [
            (2, "i"),
            (8, "strike"),
            (16, "outline"),
            (32, "shadow"),
            (64, "condense"),
            (128, "extend"),
        ] {
            if on(node, name) == Some(true) {
                flags |= bit;
            }
        }
        let size = node.child("sz").and_then(|n| number(n, "val"));
        let mut out = Vec::new();
        out.u16((size.unwrap_or(11.) * 20.).round() as u16);
        out.u16(flags);
        out.u16(self.colors.nearest(color(node.child("color")), 0x7FFF));
        out.u16(if on(node, "b") == Some(true) {
            700
        } else {
            400
        });
        out.u16(node.child("vertAlign").map_or(0, vertical));
        out.push(node.child("u").map_or(0, underline));
        out.extend([small("family"), small("charset"), 0]);
        let name = val("name").or(val("rFont")).unwrap_or("Calibri");
        // Excel has the name in two bytes a character whatever it is.
        let units = super::records::limited(&unescape_excel(name), 255);
        out.extend([units.len() as u8, 1]);
        out.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
        Font(out)
    }

    /// The number of the font a piece of text has as `node`.
    fn font_of_text(&mut self, node: &Node, lost: &mut Lost) -> u16 {
        let color = color(node.child("color"));
        if !self.colors.is_exact(color) {
            lost.add(LOOSE_COLORS);
        }
        let font = self.font(node);
        let place = match self.known.get(&font) {
            Some(place) => *place,
            None if self.fonts.len() >= usize::from(u16::MAX) => 0,
            None => {
                let place = self.fonts.len() as u16;
                self.fonts.push(font.clone());
                self.known.insert(font, place);
                place
            }
        };
        number_of_font(place)
    }

    /// A text and where its fonts change. `always` writes the fonts of a
    /// text of one, too.
    pub(super) fn rich(&mut self, node: &Node, always: bool, lost: &mut Lost) -> Text {
        if node.child("rPh").is_some() {
            lost.add("phonetic guides");
        }
        let mut out = Text::default();
        let mut place = 0;
        for run in node.all("r") {
            let look = run.child("rPr");
            // Text before the first change has the cell's font.
            if look.is_some() || !out.runs.is_empty() || always {
                let font = look.map_or(0, |look| self.font_of_text(look, lost));
                if let Ok(at) = u16::try_from(place)
                    && out.runs.last().is_none_or(|(_, last)| *last != font)
                {
                    out.runs.push((at, font));
                }
            }
            place += own_words(run).encode_utf16().count();
        }
        out.text = words(node);
        out
    }

    /// Adds a cell's or a style's format.
    fn format(&mut self, node: &Node, look: &Look, parent: Option<usize>) {
        let nothing = Node::default();
        let alignment = node.child("alignment").unwrap_or(&nothing);
        let protection = node.child("protection").unwrap_or(&nothing);
        let of_style = parent.is_none();
        let mut newer: Vec<(u16, Vec<u8>)> = Vec::new();
        let mut out = Vec::new();
        out.u16(number_of_font(look.font as u16));
        out.u16(look.number);
        let quote = is_set(node, "quotePrefix", false);
        out.u16(
            u16::from(is_set(protection, "locked", true))
                | u16::from(is_set(protection, "hidden", false)) << 1
                | u16::from(of_style) << 2
                | u16::from(quote) << 3
                | (parent.unwrap_or(0xFFF) as u16) << 4,
        );
        out.push(
            horizontal(alignment) as u8
                | u8::from(is_set(alignment, "wrapText", false)) << 3
                | (upright(alignment) as u8) << 4
                | u8::from(is_set(alignment, "justifyLastLine", false)) << 7,
        );
        out.push(whole(alignment, "textRotation").unwrap_or(0));
        let indent = whole::<u16>(alignment, "indent").unwrap_or(0);
        let reading = whole::<u8>(alignment, "readingOrder").unwrap_or(0) & 3;
        out.push(
            indent.min(15) as u8
                | u8::from(is_set(alignment, "shrinkToFit", false)) << 4
                | reading << 6,
        );
        let mut applied = 0;
        for (bit, name) in [
            "applyNumberFormat",
            "applyFont",
            "applyAlignment",
            "applyBorder",
            "applyFill",
            "applyProtection",
        ]
        .iter()
        .enumerate()
        {
            // For a style the bits say what it leaves alone.
            applied |= u8::from(is_set(node, name, of_style) != of_style) << bit;
        }
        out.push(applied << 2);

        let sides = [
            (["left", "start"], 9),
            (["right", "end"], 10),
            (["top", "top"], 7),
            (["bottom", "bottom"], 8),
            (["diagonal", "diagonal"], 11),
        ]
        .map(|(names, kind)| {
            let node = names.iter().find_map(|name| look.border.child(name));
            let (line, color) = side(node);
            if line == 0 {
                return (0, 0);
            }
            if is_newer(color) {
                newer.push((kind, full(color)));
            }
            (u32::from(line), u32::from(self.colors.nearest(color, 64)))
        });
        let [left, right, top, bottom, diagonal] = sides;
        let down = is_set(look.border, "diagonalDown", false);
        let up = is_set(look.border, "diagonalUp", false);
        out.u32(
            left.0
                | right.0 << 4
                | top.0 << 8
                | bottom.0 << 12
                | left.1 << 16
                | right.1 << 23
                | u32::from(down) << 30
                | u32::from(up) << 31,
        );
        let fill = self.fill(look.fill, &mut newer);
        let own_font = color(look.font_node.child("color"));
        if is_newer(own_font) {
            newer.push((13, full(own_font)));
        }
        match look
            .font_node
            .child("scheme")
            .and_then(|scheme| scheme.get("val"))
        {
            Some("major") => newer.push((14, vec![1])),
            Some("minor") => newer.push((14, vec![2])),
            _ => {}
        }
        if indent > 15 {
            newer.push((15, indent.to_le_bytes().to_vec()));
        }
        out.u32(
            top.1
                | bottom.1 << 7
                | diagonal.1 << 14
                | diagonal.0 << 21
                | u32::from(!newer.is_empty()) << 25
                | fill.0 << 26,
        );
        out.u16(fill.1 | u16::from(is_set(node, "pivotButton", false)) << 14);
        if !newer.is_empty() {
            newer.sort_by_key(|(kind, _)| *kind);
            self.newer
                .push((self.formats.len() as u16, properties(&newer)));
        }
        self.formats.push(out);
    }

    /// A fill's pattern and its two colours.
    fn fill(&self, node: &Node, newer: &mut Vec<(u16, Vec<u8>)>) -> (u32, u16) {
        const NONE: (u32, u16) = (0, 64 | 65 << 7);
        if let Some(gradient) = node.child("gradientFill") {
            newer.push((6, gradient_of(gradient)));
            // An older Excel shows its first colour.
            let first = gradient.all("stop").next();
            let first = color(first.and_then(|stop| stop.child("color")));
            return (1, self.colors.nearest(first, 64) | 64 << 7);
        }
        let Some(pattern) = node.child("patternFill") else {
            return NONE;
        };
        let name = pattern.get("patternType").unwrap_or("none");
        let kind = pattern_of(name);
        if kind == 0 {
            return NONE;
        }
        let [front, back] = [("fgColor", 4, 64), ("bgColor", 5, 65)].map(|(name, kind, usual)| {
            let color = color(pattern.child(name));
            if is_newer(color) {
                newer.push((kind, full(color)));
            }
            self.colors.nearest(color, usual)
        });
        (kind, front | back << 7)
    }

    fn style(&mut self, node: &Node, place: u16) {
        let Some(name) = node.get("name").map(unescape_excel) else {
            return;
        };
        let builtin = whole::<u8>(node, "builtinId");
        let level = whole::<u8>(node, "iLevel");
        let mut data = Vec::new();
        // The styles after the first ten are newer than the format, which
        // has them as those of the workbook.
        if let Some(id @ 0..=9) = builtin {
            data.u16(place | 0x8000);
            data.extend([id, level.unwrap_or(0xFF)]);
        } else {
            data.u16(place);
            data.long(&name);
        }
        self.named.put(0x0293, &data);
        let kind = match builtin {
            None => 0,
            Some(3..=7) => 5,
            Some(16..=19 | 21 | 25) => 3,
            Some(26..=28) | Some(0) => 1,
            Some(30..=52) => 4,
            Some(_) => 2,
        };
        let mut data = vec![
            u8::from(builtin.is_some())
                | u8::from(is_set(node, "hidden", false)) << 1
                | u8::from(is_set(node, "customBuiltin", false)) << 2,
            kind,
            builtin.unwrap_or(0xFF),
            level.unwrap_or(0xFF),
        ];
        data.u16(name.encode_utf16().count() as u16);
        data.utf16(&name);
        // No properties: they are the format's.
        data.u32(0);
        self.named.newer(0x0892, &data);
    }

    /// All the records, in the order they have in a workbook.
    pub(super) fn write(&self, root: &Node, out: &mut Records) {
        for font in &self.fonts {
            out.put(0x0031, &font.0);
        }
        out.0.extend(&self.numbers.0);
        for format in &self.formats {
            out.put(0x00E0, format);
        }
        // What is newer is only believed when the formats before it are
        // those it was written for.
        let mut data = Vec::new();
        data.u16(0);
        data.u16(self.formats.len() as u16);
        data.u32(checksum(self.formats.iter().flatten()));
        out.newer(0x087C, &data);
        for (place, properties) in &self.newer {
            let mut data = Vec::new();
            data.u16(0);
            data.u16(*place);
            data.u16(0);
            data.extend(properties);
            out.newer(0x087D, &data);
        }
        out.0.extend(&self.named.0);
        let tables = root.child("tableStyles");
        let usual = |name: &str, other: &str| {
            let name = tables.and_then(|t| t.get(name)).unwrap_or(other);
            unescape_excel(name).into_owned()
        };
        let names = [
            usual("defaultTableStyle", "TableStyleMedium2"),
            usual("defaultPivotStyle", "PivotStyleLight16"),
        ];
        let mut data = Vec::new();
        // The styles every Excel has.
        data.u32(144);
        for name in &names {
            data.u16(name.encode_utf16().count() as u16);
        }
        for name in &names {
            data.utf16(name);
        }
        out.newer(0x088E, &data);
        if self.colors.own {
            let mut data = Vec::new();
            data.u16(56);
            for [r, g, b] in self.colors.palette {
                data.extend([r, g, b, 0]);
            }
            out.put(0x0092, &data);
        }
    }
}

/// A text and where its fonts change, by their records' numbers.
#[derive(Debug, Default)]
pub(super) struct Text {
    pub text: String,
    pub runs: Vec<(u16, u16)>,
}

/// What a format is made of besides its own element.
struct Look<'a> {
    font: usize,
    font_node: &'a Node,
    number: u16,
    fill: &'a Node,
    border: &'a Node,
}

/// The number of the font at `place`: no font has number 4.
fn number_of_font(place: u16) -> u16 {
    if place < 4 {
        place
    } else {
        place.saturating_add(1)
    }
}

/// The number of a fill's pattern.
pub(super) fn pattern_of(name: &str) -> u32 {
    (0..19).find(|i| pattern_name(*i) == name).unwrap_or(0)
}

/// Whether the format's own colours cannot say it.
pub(super) fn is_newer(color: Color) -> bool {
    matches!(color, Color::Rgb(_) | Color::Theme(..))
}

pub(super) fn full(color: Color) -> Vec<u8> {
    let mut out = Vec::new();
    out.full_color(color);
    out
}

/// Properties newer than the format, after their number.
pub(super) fn properties(list: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.u16(list.len() as u16);
    for (kind, data) in list {
        out.u16(*kind);
        out.u16(data.len() as u16 + 4);
        out.extend(data);
    }
    out
}

/// The property that is a gradient.
pub(super) fn gradient_of(node: &Node) -> Vec<u8> {
    let mut out = Vec::new();
    out.u32(u32::from(node.get("type") == Some("path")));
    for name in ["degree", "left", "right", "top", "bottom"] {
        out.f64(number(node, name).unwrap_or(0.));
    }
    // More than Excel has, which would not fit in the record.
    let stops: Vec<&Node> = node.all("stop").take(256).collect();
    out.u32(stops.len() as u32);
    for stop in stops {
        let (kind, value, tint) = parts_of(color(stop.child("color")));
        out.u16(kind);
        out.u32(value);
        out.f64(number(stop, "position").unwrap_or(0.));
        out.f64(tint);
    }
    out
}

/// The checksum of the formats' records ([MS-OSHARED] 2.4.3).
fn checksum<'a>(bytes: impl Iterator<Item = &'a u8>) -> u32 {
    let mut table = [0_u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut value = (i as u32) << 24;
        for _ in 0..8 {
            value = if value & 0x8000_0000 != 0 {
                value << 1 ^ 0xAF
            } else {
                value << 1
            };
        }
        *entry = value & 0xFFFF;
    }
    bytes.fold(0, |sum, byte| {
        sum << 8 ^ table[usize::from((sum >> 24) as u8 ^ byte)]
    })
}
