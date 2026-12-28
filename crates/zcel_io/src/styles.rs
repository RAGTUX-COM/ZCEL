//! Cell styles (font family, size, emphasis and colour, fill, alignment
//! with wrapping, indent, rotation and shrinking, borders, the named
//! style, checkboxes) read from an xlsx `styles.xml`, and turned back
//! into writer formats. What the writer has no setting for, a cell's
//! named style and a gradient fill, is put into the saved package
//! afterwards ([`Marks`]).

use quick_xml::Reader;
use quick_xml::events::Event;
use rust_xlsxwriter::{
    Color as XlsxColor, FontScheme, Format as XlsxFormat, FormatAlign, FormatBorder,
    FormatDiagonalBorder, FormatPattern, FormatScript, FormatUnderline,
};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use zcel_core::{
    Border, BorderStyle, CellStyle, Color, ConditionalRule, Diagonal, FillPattern, FontFamily,
    FontSize, Gradient, GradientFill, GradientKind, HAlign, NumberFormat, ReadingOrder, Rotation,
    Script, Side, StyleName, StylePatch, ThemeFont, Underline, VAlign,
};

use crate::Error;
use crate::layout::attributes;
use crate::package::{Doc, Tag, children, local, split_element};

/// The cell formats of a package, by their numbers, that say the entry was
/// typed after an apostrophe (`quotePrefix`).
pub(crate) fn quoted_formats(archive: &crate::archive::Archive) -> HashSet<usize> {
    let mut quoted = HashSet::new();
    let xml = archive.read_entry("xl/styles.xml").unwrap_or_default();
    if !xml.contains("quotePrefix") {
        return quoted;
    }
    let mut reader = Reader::from_str(&xml);
    let mut formats = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "cellXfs" => formats = Some(0),
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "xf" => {
                let Some(n) = &mut formats else { continue };
                let attrs = attributes(&e);
                if matches!(
                    attrs.get("quotePrefix").map(String::as_str),
                    Some("1" | "true")
                ) {
                    quoted.insert(*n);
                }
                *n += 1;
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "cellXfs" => return quoted,
            Ok(Event::Eof) | Err(_) => return quoted,
            _ => {}
        }
    }
}

mod named;
pub(crate) mod number_codes;
pub(crate) use named::read as named_styles;

/// The default palette behind `indexed` colours.
const INDEXED: [u32; 64] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, //
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, //
    0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, //
    0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, //
    0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, //
    0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, //
    0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696, //
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333, //
];

/// Theme colours in the order files number them (light 1, dark 1, light 2,
/// dark 2, six accents, two hyperlink colours), for files without a theme.
const OFFICE_THEME: [u32; 12] = [
    0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5,
    0x70AD47, 0x0563C1, 0x954F72,
];

/// The scheme names in a theme, in the order files number them.
const THEME_SLOTS: [&str; 12] = [
    "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// A colour as a file writes it, before the theme and palette resolve it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum RawColor {
    Rgb(Color),
    Theme(usize, f64),
    Indexed(usize),
    Auto,
}

impl RawColor {
    fn parse(a: &std::collections::HashMap<String, String>) -> Option<Self> {
        let tint = a.get("tint").and_then(|t| t.parse().ok()).unwrap_or(0.);
        if let Some(rgb) = a.get("rgb") {
            return Color::from_hex(rgb).map(Self::Rgb);
        }
        if let Some(theme) = a.get("theme").and_then(|t| t.parse().ok()) {
            return Some(Self::Theme(theme, tint));
        }
        if let Some(index) = a.get("indexed").and_then(|t| t.parse().ok()) {
            return Some(Self::Indexed(index));
        }
        a.contains_key("auto").then_some(Self::Auto)
    }
}

#[derive(Debug, Default, Clone)]
struct Font {
    name: Option<String>,
    /// The theme font it is named by (`scheme`).
    scheme: Option<ThemeFont>,
    size: Option<FontSize>,
    bold: bool,
    italic: bool,
    underline: Underline,
    strikethrough: bool,
    script: Script,
    color: Option<RawColor>,
}

/// A gradient fill as written.
#[derive(Debug, Clone)]
struct RawGradient {
    kind: GradientKind,
    stops: Vec<(f64, Option<RawColor>)>,
}

/// A fill as written: its pattern and the pattern's two colours.
#[derive(Debug, Clone, Copy)]
struct RawFill {
    pattern: FillPattern,
    fg: Option<RawColor>,
    bg: Option<RawColor>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Xf {
    font: usize,
    fill: usize,
    border: usize,
    /// The number format's id, and for a cell format the named style's
    /// (its index in `cellStyleXfs`).
    num_fmt: u32,
    xf_id: usize,
    h_align: HAlign,
    v_align: VAlign,
    reading_order: ReadingOrder,
    checkbox: bool,
    wrap: bool,
    shrink: bool,
    unlocked: bool,
    formula_hidden: bool,
    indent: u8,
    rotation: Rotation,
}

/// A border line as written: a style and colour.
type RawLine = Option<(BorderStyle, Option<RawColor>)>;

/// Borders as written: a line per side, and the diagonal with which ways
/// it is drawn.
#[derive(Debug, Default, Clone, Copy)]
struct RawBorders {
    sides: [RawLine; 4],
    diagonal: RawLine,
    up: bool,
    down: bool,
}

/// The border line being read, whose `<color>` comes next.
#[derive(Debug, Clone, Copy)]
enum Edge {
    Side(Side),
    Diagonal,
}

/// The parts of `styles.xml` that make up cell styles.
#[derive(Debug, Default)]
struct Sheet {
    fonts: Vec<Font>,
    fills: Vec<Option<RawFill>>,
    /// The gradient of each fill that is one, by the fill's index.
    gradients: HashMap<usize, RawGradient>,
    borders: Vec<RawBorders>,
    xfs: Vec<Xf>,
    /// The formats of the named styles (`cellStyleXfs`).
    style_xfs: Vec<Xf>,
    /// The named styles: each one's format (its index in `style_xfs`), its
    /// name and whether it is the built-in Normal.
    names: Vec<(usize, String, bool)>,
    palette: Vec<u32>,
}

/// Whether a flag element such as `<b/>` or `<b val="0"/>` is on.
fn flag(a: &std::collections::HashMap<String, String>) -> bool {
    a.get("val").is_none_or(|v| flag_value(v))
}

/// Whether a boolean attribute value is on.
fn flag_value(value: &str) -> bool {
    !matches!(value, "0" | "false" | "none")
}

/// The underline a `<u>` element sets: single unless it says otherwise.
fn underline_of(a: &std::collections::HashMap<String, String>) -> Underline {
    match a.get("val").map(String::as_str) {
        Some("double") => Underline::Double,
        Some("singleAccounting") => Underline::SingleAccounting,
        Some("doubleAccounting") => Underline::DoubleAccounting,
        Some(v) if !flag_value(v) => Underline::None,
        _ => Underline::Single,
    }
}

fn side_of(name: &str) -> Option<Side> {
    Some(match name {
        "left" | "start" => Side::Left,
        "right" | "end" => Side::Right,
        "top" => Side::Top,
        "bottom" => Side::Bottom,
        _ => return None,
    })
}

fn side_index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
        Side::Top => 2,
        Side::Bottom => 3,
    }
}

fn parse(xml: &str) -> Sheet {
    let mut reader = Reader::from_str(xml);
    let mut sheet = Sheet::default();
    // The list being read: `fonts`, `fills`, `borders`, `cellStyleXfs`,
    // `cellXfs`, `cellStyles` or `indexedColors`. Fonts and fills inside
    // `dxfs` are not cell styles.
    let mut section = String::new();
    let mut edge: Option<Edge> = None;
    let mut in_pattern = false;
    loop {
        let (e, empty) = match reader.read_event() {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::End(e)) => {
                let name = e.local_name();
                let name = name.as_ref();
                if name == section.as_str() {
                    section.clear();
                } else if side_of(name).is_some() || name == "diagonal" {
                    edge = None;
                } else if name == "patternFill" {
                    in_pattern = false;
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => return sheet,
            _ => continue,
        };
        let name = e.local_name();
        let name = name.as_ref();
        if matches!(
            name,
            "fonts"
                | "fills"
                | "borders"
                | "cellStyleXfs"
                | "cellXfs"
                | "cellStyles"
                | "indexedColors"
        ) {
            if !empty {
                section = name.to_owned();
            }
            continue;
        }
        let a = attributes(&e);
        match (section.as_str(), name) {
            ("fonts", "font") => sheet.fonts.push(Font::default()),
            (
                "fonts",
                "b" | "i" | "strike" | "u" | "vertAlign" | "color" | "name" | "sz" | "scheme",
            ) => {
                let Some(font) = sheet.fonts.last_mut() else {
                    continue;
                };
                match name {
                    "b" => font.bold = flag(&a),
                    "i" => font.italic = flag(&a),
                    "strike" => font.strikethrough = flag(&a),
                    "u" => font.underline = underline_of(&a),
                    "vertAlign" => {
                        font.script = match a.get("val").map(String::as_str) {
                            Some("superscript") => Script::Superscript,
                            Some("subscript") => Script::Subscript,
                            _ => Script::None,
                        };
                    }
                    "name" => font.name = a.get("val").cloned(),
                    "scheme" => {
                        font.scheme = match a.get("val").map(String::as_str) {
                            Some("major") => Some(ThemeFont::Major),
                            Some("minor") => Some(ThemeFont::Minor),
                            _ => None,
                        };
                    }
                    "sz" => {
                        font.size = a
                            .get("val")
                            .and_then(|v| v.parse::<f32>().ok())
                            .filter(|s| *s > 0.)
                            .map(FontSize::from_points);
                    }
                    _ => font.color = RawColor::parse(&a),
                }
            }
            ("fills", "fill") => sheet.fills.push(None),
            ("fills", "patternFill") => {
                // No `patternType`, like `none`, is no fill.
                let pattern = a.get("patternType").and_then(|p| FillPattern::from_name(p));
                if let (Some(pattern), Some(fill)) = (pattern, sheet.fills.last_mut()) {
                    *fill = Some(RawFill {
                        pattern,
                        fg: None,
                        bg: None,
                    });
                }
                in_pattern = !empty && pattern.is_some();
            }
            ("fills", "fgColor" | "bgColor") if in_pattern => {
                if let Some(Some(fill)) = sheet.fills.last_mut() {
                    let color = RawColor::parse(&a);
                    if name == "fgColor" {
                        fill.fg = color;
                    } else {
                        fill.bg = color;
                    }
                }
            }
            ("fills", "gradientFill") => {
                let number = |key: &str| {
                    a.get(key)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.)
                };
                let kind = if a.get("type").map(String::as_str) == Some("path") {
                    GradientKind::Path {
                        left: number("left"),
                        right: number("right"),
                        top: number("top"),
                        bottom: number("bottom"),
                    }
                } else {
                    GradientKind::Linear {
                        degree: number("degree"),
                    }
                };
                if let Some(index) = sheet.fills.len().checked_sub(1) {
                    sheet.gradients.insert(
                        index,
                        RawGradient {
                            kind,
                            stops: Vec::new(),
                        },
                    );
                }
            }
            ("fills", "stop" | "color") => {
                let Some(gradient) = sheet
                    .fills
                    .len()
                    .checked_sub(1)
                    .and_then(|i| sheet.gradients.get_mut(&i))
                else {
                    continue;
                };
                if name == "stop" {
                    let at = a
                        .get("position")
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.);
                    gradient.stops.push((at, None));
                } else if let Some(stop) = gradient.stops.last_mut() {
                    stop.1 = RawColor::parse(&a);
                }
            }
            ("borders", "border") => sheet.borders.push(RawBorders {
                up: a.get("diagonalUp").is_some_and(|v| flag_value(v)),
                down: a.get("diagonalDown").is_some_and(|v| flag_value(v)),
                ..RawBorders::default()
            }),
            ("borders", _) if side_of(name).is_some() || name == "diagonal" => {
                let style = a.get("style").and_then(|s| BorderStyle::from_name(s));
                let Some(border) = sheet.borders.last_mut() else {
                    continue;
                };
                let line = style.map(|style| (style, None));
                let at = match side_of(name) {
                    Some(s) => {
                        border.sides[side_index(s)] = line;
                        Edge::Side(s)
                    }
                    None => {
                        border.diagonal = line;
                        Edge::Diagonal
                    }
                };
                edge = (!empty && style.is_some()).then_some(at);
            }
            ("borders", "color") => {
                if let (Some(at), Some(border)) = (edge, sheet.borders.last_mut()) {
                    let line = match at {
                        Edge::Side(s) => &mut border.sides[side_index(s)],
                        Edge::Diagonal => &mut border.diagonal,
                    };
                    if let Some((_, color)) = line {
                        *color = RawColor::parse(&a);
                    }
                }
            }
            ("cellXfs" | "cellStyleXfs", "xf") => {
                let id = |key: &str| a.get(key).and_then(|v| v.parse().ok()).unwrap_or(0);
                let xf = Xf {
                    font: id("fontId"),
                    fill: id("fillId"),
                    border: id("borderId"),
                    num_fmt: a.get("numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0),
                    xf_id: id("xfId"),
                    ..Xf::default()
                };
                if section == "cellXfs" {
                    sheet.xfs.push(xf);
                } else {
                    sheet.style_xfs.push(xf);
                }
            }
            ("cellStyles", "cellStyle") => {
                if let (Some(xf), Some(name)) = (
                    a.get("xfId").and_then(|v| v.parse().ok()),
                    a.get("name").cloned(),
                ) {
                    let normal = a.get("builtinId").map(String::as_str) == Some("0");
                    sheet.names.push((xf, name, normal));
                }
            }
            // A cell made a checkbox (Insert > Checkbox): Excel writes one
            // kind of complement, the checkbox.
            ("cellXfs", "xfComplement") => {
                if let Some(xf) = sheet.xfs.last_mut() {
                    xf.checkbox = true;
                }
            }
            ("cellXfs" | "cellStyleXfs", "protection") => {
                let list = if section == "cellXfs" {
                    &mut sheet.xfs
                } else {
                    &mut sheet.style_xfs
                };
                if let Some(xf) = list.last_mut() {
                    xf.unlocked = a.get("locked").is_some_and(|v| !flag_value(v));
                    xf.formula_hidden = a.get("hidden").is_some_and(|v| flag_value(v));
                }
            }
            ("cellXfs" | "cellStyleXfs", "alignment") => {
                let list = if section == "cellXfs" {
                    &mut sheet.xfs
                } else {
                    &mut sheet.style_xfs
                };
                let Some(xf) = list.last_mut() else {
                    continue;
                };
                xf.h_align = match a.get("horizontal").map(String::as_str) {
                    Some("left") => HAlign::Left,
                    Some("center") => HAlign::Center,
                    Some("centerContinuous") => HAlign::CenterAcross,
                    Some("fill") => HAlign::Fill,
                    Some("right") => HAlign::Right,
                    Some("justify") => HAlign::Justify,
                    Some("distributed") => HAlign::Distributed,
                    _ => HAlign::General,
                };
                xf.reading_order = match a.get("readingOrder").map(String::as_str) {
                    Some("1") => ReadingOrder::LeftToRight,
                    Some("2") => ReadingOrder::RightToLeft,
                    _ => ReadingOrder::Context,
                };
                xf.v_align = match a.get("vertical").map(String::as_str) {
                    Some("top") => VAlign::Top,
                    Some("center" | "justify" | "distributed") => VAlign::Center,
                    _ => VAlign::Bottom,
                };
                xf.wrap = a.get("wrapText").is_some_and(|v| flag_value(v));
                xf.shrink = a.get("shrinkToFit").is_some_and(|v| flag_value(v));
                xf.indent = a
                    .get("indent")
                    .and_then(|v| v.parse::<u32>().ok())
                    .map_or(0, |i| i.min(250) as u8);
                xf.rotation = a
                    .get("textRotation")
                    .and_then(|v| v.parse::<u32>().ok())
                    .map_or(Rotation::None, Rotation::from_file);
            }
            ("indexedColors", "rgbColor") => {
                if let Some(c) = a.get("rgb").and_then(|c| Color::from_hex(c)) {
                    sheet.palette.push(c.to_rgb());
                }
            }
            _ => {}
        }
    }
}

/// The six accent colours of a package's theme (the Office theme's when
/// it has none), which charts colour their series with.
pub(crate) fn theme_accents(theme: Option<&str>) -> [u32; 6] {
    let colors = theme.map_or_else(|| OFFICE_THEME.to_vec(), theme_colors);
    std::array::from_fn(|i| colors[4 + i])
}

/// The theme's lights and darks: light 1, dark 1, light 2 and dark 2.
pub(crate) fn theme_grounds(theme: Option<&str>) -> [u32; 4] {
    let colors = theme.map_or_else(|| OFFICE_THEME.to_vec(), theme_colors);
    std::array::from_fn(|i| colors[i])
}

/// The theme's colours, in the order files number them.
pub(crate) fn theme_colors(xml: &str) -> Vec<u32> {
    let mut found = [None; 12];
    let mut reader = Reader::from_str(xml);
    let mut slot: Option<usize> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name = e.local_name();
                let name = name.as_ref();
                if let Some(i) = THEME_SLOTS.iter().position(|s| *s == name) {
                    slot = Some(i);
                } else if let Some(i) = slot {
                    let a = attributes(&e);
                    let hex = match name {
                        "srgbClr" => a.get("val"),
                        "sysClr" => a.get("lastClr"),
                        _ => None,
                    };
                    if let Some(c) = hex.and_then(|h| Color::from_hex(h)) {
                        found[i].get_or_insert(c.to_rgb());
                    }
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "clrScheme" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    found
        .iter()
        .zip(OFFICE_THEME)
        .map(|(c, default)| c.unwrap_or(default))
        .collect()
}

/// `rgb` lightened (positive `tint`) or darkened (negative), the way
/// spreadsheet themes shade their colours.
fn apply_tint(rgb: u32, tint: f64) -> u32 {
    zcel_core::style::tint_rgb(rgb, tint)
}

/// Turns colours as files write them into colours: theme colours from the
/// package's theme, indexed ones from the file's palette (or the default).
#[derive(Debug, Default, Clone)]
pub(crate) struct Palette {
    theme: Vec<u32>,
    indexed: Vec<u32>,
}

impl Palette {
    /// The palette of `styles.xml` and the package's `theme1.xml`.
    pub(crate) fn new(styles: &str, theme: Option<&str>) -> Self {
        Self::of(&parse(styles), theme)
    }

    fn of(sheet: &Sheet, theme: Option<&str>) -> Self {
        Self {
            theme: theme.map_or_else(|| OFFICE_THEME.to_vec(), theme_colors),
            indexed: sheet.palette.clone(),
        }
    }

    /// The colour a `<color>`-like element's attributes name; `None` for
    /// automatic.
    pub(crate) fn color(&self, a: &std::collections::HashMap<String, String>) -> Option<Color> {
        RawColor::parse(a).and_then(|c| self.resolve(c))
    }

    fn resolve(&self, c: RawColor) -> Option<Color> {
        match c {
            RawColor::Rgb(c) => Some(c),
            // The tint is kept in millionths, so the colour is resolved from
            // that rounding and comes out the same after a save.
            RawColor::Theme(i, tint) => {
                let tint = (tint * 1_000_000.).round() / 1_000_000.;
                self.theme
                    .get(i)
                    .map(|rgb| Color::themed(i as u8, tint, apply_tint(*rgb, tint)))
            }
            // 64 is the system text colour, i.e. automatic.
            RawColor::Indexed(i) => self
                .indexed
                .get(i)
                .or_else(|| INDEXED.get(i).filter(|_| self.indexed.is_empty()))
                .map(|rgb| Color::rgb(*rgb)),
            RawColor::Auto => None,
        }
    }
}

/// The family and size of the book's default font in `styles.xml`: the
/// first font, which the Normal style and cells without a font of their
/// own use. What it leaves out is Calibri 11's.
pub fn default_font(styles: &str) -> (FontFamily, FontSize) {
    let calibri = zcel_core::DefaultFont::calibri();
    let first = parse(styles).fonts.into_iter().next().unwrap_or_default();
    (
        first.family().unwrap_or(calibri.family),
        first.size.unwrap_or(calibri.size),
    )
}

impl Font {
    /// The font's family, the theme's where the file names it so.
    fn family(&self) -> Option<FontFamily> {
        let name = self.name.as_ref().filter(|n| !n.trim().is_empty())?;
        Some(match self.scheme {
            Some(which) => FontFamily::themed(which, name),
            None => FontFamily::named(name),
        })
    }
}

/// `format` in `family`, named by the theme where the family is.
fn in_family(format: XlsxFormat, family: FontFamily) -> XlsxFormat {
    let format = format.set_font_name(family.name());
    match family.theme() {
        Some(ThemeFont::Major) => format.set_font_scheme(FontScheme::Headings),
        Some(ThemeFont::Minor) => format.set_font_scheme(FontScheme::Body),
        None => format,
    }
}

/// The writer format of text in `font` and nothing else: the format of
/// cells with no style. New books' Calibri 11 is the writer's own default,
/// named by the theme (`scheme="minor"`) as Excel names it.
pub fn default_format(font: &zcel_core::DefaultFont) -> XlsxFormat {
    if font.is_calibri_11() {
        XlsxFormat::new()
    } else {
        in_family(XlsxFormat::new(), font.family).set_font_size(font.size.points())
    }
}

/// The style of each cell format (`s` attribute) in `styles.xml`, with
/// theme colours taken from `theme` (the package's `theme1.xml`).
pub fn cell_styles(styles: &str, theme: Option<&str>) -> Vec<CellStyle> {
    let sheet = parse(styles);
    let palette = Palette::of(&sheet, theme);
    looks(&sheet, &palette, &sheet.xfs, true)
}

/// The style each of `xfs` gives a cell. Cell formats (`cells`) name the
/// style they are in; the formats of the styles themselves do not.
fn looks(sheet: &Sheet, palette: &Palette, xfs: &[Xf], cells: bool) -> Vec<CellStyle> {
    let resolve = |c: RawColor| palette.resolve(c);
    // Text in the default font (the first one), its colour, family or
    // size, has none of its own.
    let default_font = sheet.fonts.first().cloned().unwrap_or_default();
    let default_family = default_font.family();
    let default_text = default_font.color.and_then(resolve);
    xfs.iter()
        .map(|xf| {
            let font = sheet.fonts.get(xf.font).cloned().unwrap_or_default();
            let mut borders = zcel_core::Borders::default();
            if let Some(raw) = sheet.borders.get(xf.border) {
                let line = |line: RawLine| {
                    line.map(|(style, color)| Border {
                        style,
                        color: match color {
                            // The window's background: the lines within
                            // the frame of an empty PivotTable.
                            Some(RawColor::Indexed(65)) => Some(Color::rgb(0xFFFFFF)),
                            color => color.and_then(resolve),
                        },
                    })
                };
                for side in Side::ALL {
                    borders.set(side, line(raw.sides[side_index(side)]));
                }
                // A diagonal line drawn neither way is not drawn.
                borders.diagonal =
                    line(raw.diagonal)
                        .filter(|_| raw.up || raw.down)
                        .map(|border| Diagonal {
                            border,
                            up: raw.up,
                            down: raw.down,
                        });
            }
            let raw_fill = sheet.fills.get(xf.fill).copied().flatten();
            let fill_pattern = raw_fill.map_or(FillPattern::Solid, |f| f.pattern);
            let fill = raw_fill.and_then(|f| match f.fg.and_then(resolve) {
                Some(c) => Some(c),
                // A pattern with no colour of its own is drawn in black.
                None if f.pattern != FillPattern::Solid => Some(Color::BLACK),
                None => None,
            });
            let fill_background = raw_fill
                .filter(|f| f.pattern != FillPattern::Solid)
                .and_then(|f| f.bg)
                .and_then(resolve);
            let gradient = sheet.gradients.get(&xf.fill).map(|raw| {
                GradientFill::of(&Gradient {
                    kind: raw.kind,
                    // A stop with no colour, or the automatic one, is black.
                    stops: raw
                        .stops
                        .iter()
                        .map(|(at, c)| (*at, c.and_then(resolve).unwrap_or(Color::BLACK)))
                        .collect(),
                })
            });
            // The style the format is in, unless it is Normal.
            let named_style = sheet
                .names
                .iter()
                .find(|(id, _, _)| cells && *id == xf.xf_id)
                .filter(|(_, _, normal)| !normal)
                .map(|(_, name, _)| StyleName::named(name));
            CellStyle {
                // A font of the default's name that does not follow the
                // theme as the default does is the cell's own.
                font_family: font.family().filter(|f| Some(*f) != default_family),
                font_size: font.size.filter(|s| Some(*s) != default_font.size),
                bold: font.bold,
                italic: font.italic,
                underline: font.underline,
                strikethrough: font.strikethrough,
                font_color: font
                    .color
                    .and_then(resolve)
                    .filter(|c| Some(*c) != default_text),
                fill,
                fill_pattern,
                fill_background,
                gradient,
                script: font.script,
                h_align: xf.h_align,
                v_align: xf.v_align,
                reading_order: xf.reading_order,
                wrap: xf.wrap,
                shrink: xf.shrink,
                unlocked: xf.unlocked,
                formula_hidden: xf.formula_hidden,
                indent: xf.indent,
                rotation: xf.rotation,
                borders,
                named_style,
                checkbox: cells && xf.checkbox,
                lead: 0,
            }
        })
        .collect()
}

/// The formats of `<dxfs>` in `styles.xml`, which conditional formats
/// refer to by index: only what each sets. A solid fill's colour is its
/// `bgColor` in these formats, as Excel writes them.
pub(crate) fn dxf_styles(styles: &str, palette: &Palette) -> Vec<StylePatch> {
    dxf_formats(styles, palette)
        .into_iter()
        .map(|f| f.patch)
        .collect()
}

/// [`dxf_styles`] with the borders between cells that table styles give:
/// `vertical` and `horizontal`.
pub(crate) fn dxf_formats(styles: &str, palette: &Palette) -> Vec<zcel_core::TableFormat> {
    dxf_formats_and_fills(styles, palette).0
}

/// The colour each format of `<dxfs>` names for a colour filter: Excel
/// writes a filter's colour, a font's too, as a solid fill's `fgColor`
/// with white behind it (`None` for no fill or the automatic colour).
/// Formats written otherwise name their fill's colour, else their
/// font's.
pub(crate) fn dxf_filter_colors(styles: &str, palette: &Palette) -> Vec<Option<Color>> {
    let (formats, solid) = dxf_formats_and_fills(styles, palette);
    formats
        .iter()
        .zip(solid)
        .map(|(f, solid)| {
            solid
                .unwrap_or(f.patch.fill.flatten())
                .or(f.patch.font_color.flatten())
        })
        .collect()
}

/// [`dxf_formats`], and for each format with a solid fill (`patternType`
/// given as solid) its `fgColor`.
fn dxf_formats_and_fills(
    styles: &str,
    palette: &Palette,
) -> (Vec<zcel_core::TableFormat>, Vec<Option<Option<Color>>>) {
    let mut reader = Reader::from_str(styles);
    let mut formats: Vec<zcel_core::TableFormat> = Vec::new();
    let mut solid_fills: Vec<Option<Option<Color>>> = Vec::new();
    let mut solid = false;
    let mut in_dxfs = false;
    // The part of the format being read: `font`, `fill` or `border`.
    let mut part = String::new();
    let mut side: Option<Side> = None;
    // An inner line being read: vertical (true) or horizontal.
    let mut inner: Option<bool> = None;
    // A fill's foreground and background colours, and whether it is none.
    let mut fill: (Option<Color>, Option<Color>, bool) = (None, None, false);
    loop {
        let (e, empty) = match reader.read_event() {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::End(e)) => {
                let name = e.local_name();
                match name.as_ref() {
                    "dxfs" => return (formats, solid_fills),
                    "fill" if part == "fill" => {
                        let (fg, bg, none) = std::mem::take(&mut fill);
                        if std::mem::take(&mut solid)
                            && let Some(last) = solid_fills.last_mut()
                        {
                            *last = Some(fg);
                        }
                        if let Some(f) = formats.last_mut() {
                            // No fill at all takes the cell's away.
                            f.patch.fill = match none {
                                true => Some(None),
                                false => bg.or(fg).map(Some),
                            };
                        }
                        part.clear();
                    }
                    "font" | "border" => part.clear(),
                    "vertical" | "horizontal" => inner = None,
                    n if side_of(n).is_some() => side = None,
                    _ => {}
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => return (formats, solid_fills),
            _ => continue,
        };
        let name = e.local_name();
        let name = name.as_ref();
        if name == "dxfs" {
            if empty {
                return (formats, solid_fills);
            }
            in_dxfs = true;
            continue;
        }
        if !in_dxfs {
            continue;
        }
        if name == "dxf" {
            formats.push(zcel_core::TableFormat::default());
            solid_fills.push(None);
            continue;
        }
        let a = attributes(&e);
        let Some(format) = formats.last_mut() else {
            continue;
        };
        if part == "border" && matches!(name, "vertical" | "horizontal") {
            let vertical = name == "vertical";
            let style = a.get("style").and_then(|s| BorderStyle::from_name(s));
            let line = if vertical {
                &mut format.vertical
            } else {
                &mut format.horizontal
            };
            *line = style.map(|style| Border { style, color: None });
            inner = (!empty && style.is_some()).then_some(vertical);
            continue;
        }
        if part == "border" && name == "color" && inner.is_some() {
            let line = if inner == Some(true) {
                &mut format.vertical
            } else {
                &mut format.horizontal
            };
            if let Some(border) = line {
                border.color = palette.color(&a);
            }
            continue;
        }
        let patch = &mut format.patch;
        match (part.as_str(), name) {
            (_, "font" | "fill" | "border") => {
                if !empty {
                    part = name.to_owned();
                    fill = (None, None, false);
                }
            }
            ("font", "b") => patch.bold = Some(flag(&a)),
            ("font", "i") => patch.italic = Some(flag(&a)),
            ("font", "strike") => patch.strikethrough = Some(flag(&a)),
            ("font", "u") => patch.underline = Some(underline_of(&a)),
            ("font", "color") => patch.font_color = Some(palette.color(&a)),
            ("fill", "patternFill") => {
                let pattern = a.get("patternType").map(String::as_str);
                fill.2 = pattern == Some("none");
                solid = pattern == Some("solid");
            }
            ("fill", "fgColor") => fill.0 = palette.color(&a),
            ("fill", "bgColor") => fill.1 = palette.color(&a),
            ("border", _) if side_of(name).is_some() => {
                let s = side_of(name).expect("checked");
                let style = a.get("style").and_then(|s| BorderStyle::from_name(s));
                if let Some(style) = style {
                    *patch_side(patch, s) = Some(Some(Border { style, color: None }));
                }
                side = (!empty && style.is_some()).then_some(s);
            }
            ("border", "color") => {
                if let Some(s) = side
                    && let Some(Some(border)) = patch_side(patch, s)
                {
                    border.color = palette.color(&a);
                }
            }
            _ => {}
        }
    }
}

fn patch_side(patch: &mut StylePatch, side: Side) -> &mut Option<Option<Border>> {
    match side {
        Side::Left => &mut patch.left,
        Side::Right => &mut patch.right,
        Side::Top => &mut patch.top,
        Side::Bottom => &mut patch.bottom,
    }
}

/// What a conditional format's `<dxf>` says.
#[derive(Debug, Clone, Default)]
pub(crate) struct RuleFormat {
    pub(crate) patch: StylePatch,
    pub(crate) number_format: Option<NumberFormat>,
    /// The element as written, when it says more than zcel would write of
    /// the two; else nothing.
    pub(crate) text: String,
}

/// The formats of `<dxfs>` in `styles.xml` as conditional formats have
/// them: [`dxf_styles`] with their number formats and pattern fills.
pub(crate) fn rule_formats(styles: &str, palette: &Palette) -> Vec<RuleFormat> {
    let patches = dxf_styles(styles, palette);
    let written = Doc::parse(styles).map_or_else(Vec::new, |doc| {
        if local(&doc.root.name) == "dxfs" {
            return doc.children;
        }
        doc.child("dxfs")
            .map_or_else(Vec::new, |d| children(&d.xml))
    });
    let written = written.into_iter().map(Some).chain(std::iter::repeat(None));
    patches
        .into_iter()
        .zip(written)
        .map(|(mut patch, written)| {
            let text = written.map(|c| c.xml).unwrap_or_default();
            let mut number_format = None;
            for part in children(&text) {
                match local(&part.name) {
                    "numFmt" => {
                        let Some(tag) = Tag::parse(&part.xml) else {
                            continue;
                        };
                        let id = tag.get("numFmtId").and_then(|v| v.parse().ok());
                        let builtin = || match id? {
                            0u32 => Some("General"),
                            id => crate::layout::builtin_format(id),
                        };
                        let code = tag
                            .get("formatCode")
                            .map(|code| number_codes::shown(&code))
                            .or_else(|| builtin().map(str::to_owned));
                        number_format = code.map(NumberFormat::new);
                    }
                    "fill" => {
                        let Some(fill) = children(&part.xml)
                            .into_iter()
                            .find(|c| local(&c.name) == "patternFill")
                        else {
                            continue;
                        };
                        let pattern = Tag::parse(&fill.xml)
                            .and_then(|t| FillPattern::from_name(&t.get("patternType")?))
                            .filter(|p| *p != FillPattern::Solid);
                        let Some(pattern) = pattern else {
                            continue;
                        };
                        let color = |name: &str| {
                            let colors = children(&fill.xml);
                            let color = colors.iter().find(|c| local(&c.name) == name)?;
                            let tag = Tag::parse(&color.xml)?;
                            palette.color(&tag.attrs.iter().cloned().collect())
                        };
                        // A pattern with no colour is drawn in black.
                        patch.fill = Some(Some(color("fgColor").unwrap_or(Color::BLACK)));
                        patch.fill_pattern = Some(pattern);
                        patch.fill_background = Some(color("bgColor"));
                    }
                    _ => {}
                }
            }
            let own = rule_dxf(patch, number_format.as_ref());
            let text = match without_format_id(&own) == without_format_id(&text) {
                true => String::new(),
                false => text,
            };
            RuleFormat {
                patch,
                number_format,
                text,
            }
        })
        .collect()
}

/// A conditional format's `<dxf>` as zcel writes it.
fn rule_dxf(patch: StylePatch, number_format: Option<&NumberFormat>) -> String {
    let format = zcel_core::TableFormat {
        patch,
        ..Default::default()
    };
    dxf_with_number_format(&format, number_format)
}

/// A `<dxf>` without the id of its number format, which is each file's
/// own.
fn without_format_id(dxf: &str) -> String {
    let id = "numFmtId=\"";
    match dxf.split_once(id) {
        Some((head, tail)) => {
            let rest = tail.split_once('"').map_or("", |(_, rest)| rest);
            format!("{head}{id}{rest}")
        }
        None => dxf.to_owned(),
    }
}

/// The `<dxf>` elements of the book's conditional formats, which the
/// writer cannot say in full: it is given a number format standing for
/// each, and [`RuleFormats::apply`] puts them in once it is done.
#[derive(Debug, Default)]
pub(crate) struct RuleFormats {
    texts: Vec<String>,
    index: HashMap<String, usize>,
}

/// What the code of a number format standing for a `<dxf>` starts with.
const STANDS: &str = "zcel-dxf-";

impl RuleFormats {
    /// The format to give the writer for `rule`, or `None` when the rule
    /// sets nothing.
    pub(crate) fn mark(&mut self, rule: &ConditionalRule) -> Option<XlsxFormat> {
        let text = match rule.kept_format() {
            Some(text) => text.to_owned(),
            None if rule.format.is_empty() && rule.number_format.is_none() => return None,
            None => rule_dxf(rule.format, rule.number_format.as_ref()),
        };
        let next = self.texts.len();
        let index = *self.index.entry(text.clone()).or_insert(next);
        if index == next {
            self.texts.push(text);
        }
        Some(XlsxFormat::new().set_num_format(format!("{STANDS}{index}")))
    }

    /// The `generated` package with the formats in their places.
    pub(crate) fn apply(&self, generated: &[u8]) -> Result<Vec<u8>, crate::Error> {
        if self.texts.is_empty() {
            return Ok(generated.to_vec());
        }
        crate::patched(generated, |name, xml| {
            (name == "xl/styles.xml").then(|| self.replaced(xml))
        })
    }

    fn replaced(&self, styles: &str) -> String {
        let code = format!(r#"formatCode="{STANDS}"#);
        let mut out = String::with_capacity(styles.len());
        let mut rest = styles;
        while let Some(at) = rest.find(&code) {
            let Some((start, end)) = rest[..at]
                .rfind("<dxf>")
                .zip(rest[at..].find("</dxf>").map(|e| at + e + "</dxf>".len()))
            else {
                break;
            };
            let number: String = rest[at + code.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let text = number.parse::<usize>().ok().and_then(|i| self.texts.get(i));
            out.push_str(&rest[..start]);
            match text {
                // The writer gave the number format an id of its own.
                Some(text) => out.push_str(&with_format_id(text, &rest[start..end])),
                None => out.push_str(&rest[start..end]),
            }
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }
}

/// The `<dxf>` `text`, its number format under the id that of `written`
/// has, unless it is a built-in one.
fn with_format_id(text: &str, written: &str) -> String {
    let format_of = |dxf: &str| {
        let formats = children(dxf);
        formats.into_iter().find(|c| local(&c.name) == "numFmt")
    };
    let id_of = |xml: &str| Tag::parse(xml)?.get("numFmtId");
    let ids = format_of(text).zip(format_of(written)).and_then(|(a, b)| {
        let (own, new) = (id_of(&a.xml)?, id_of(&b.xml)?);
        let custom = own.parse::<u32>().is_ok_and(|id| id >= 164);
        custom.then_some((a.xml, own, new))
    });
    let Some((xml, own, new)) = ids else {
        return text.to_owned();
    };
    let named = xml.replacen(
        &format!(r#"numFmtId="{own}""#),
        &format!(r#"numFmtId="{new}""#),
        1,
    );
    text.replacen(&xml, &named, 1)
}

fn underline_kind(underline: Underline) -> Option<FormatUnderline> {
    match underline {
        Underline::None => None,
        Underline::Single => Some(FormatUnderline::Single),
        Underline::Double => Some(FormatUnderline::Double),
        Underline::SingleAccounting => Some(FormatUnderline::SingleAccounting),
        Underline::DoubleAccounting => Some(FormatUnderline::DoubleAccounting),
    }
}

fn pattern_kind(pattern: FillPattern) -> FormatPattern {
    match pattern {
        FillPattern::Solid => FormatPattern::Solid,
        FillPattern::DarkGray => FormatPattern::DarkGray,
        FillPattern::MediumGray => FormatPattern::MediumGray,
        FillPattern::LightGray => FormatPattern::LightGray,
        FillPattern::Gray125 => FormatPattern::Gray125,
        FillPattern::Gray0625 => FormatPattern::Gray0625,
        FillPattern::DarkHorizontal => FormatPattern::DarkHorizontal,
        FillPattern::DarkVertical => FormatPattern::DarkVertical,
        FillPattern::DarkDown => FormatPattern::DarkDown,
        FillPattern::DarkUp => FormatPattern::DarkUp,
        FillPattern::DarkGrid => FormatPattern::DarkGrid,
        FillPattern::DarkTrellis => FormatPattern::DarkTrellis,
        FillPattern::LightHorizontal => FormatPattern::LightHorizontal,
        FillPattern::LightVertical => FormatPattern::LightVertical,
        FillPattern::LightDown => FormatPattern::LightDown,
        FillPattern::LightUp => FormatPattern::LightUp,
        FillPattern::LightGrid => FormatPattern::LightGrid,
        FillPattern::LightTrellis => FormatPattern::LightTrellis,
    }
}

fn border_kind(style: BorderStyle) -> FormatBorder {
    match style {
        BorderStyle::Thin => FormatBorder::Thin,
        BorderStyle::Medium => FormatBorder::Medium,
        BorderStyle::Thick => FormatBorder::Thick,
        BorderStyle::Double => FormatBorder::Double,
        BorderStyle::Hair => FormatBorder::Hair,
        BorderStyle::Dotted => FormatBorder::Dotted,
        BorderStyle::Dashed => FormatBorder::Dashed,
        BorderStyle::DashDot => FormatBorder::DashDot,
        BorderStyle::DashDotDot => FormatBorder::DashDotDot,
        BorderStyle::MediumDashed => FormatBorder::MediumDashed,
        BorderStyle::MediumDashDot => FormatBorder::MediumDashDot,
        BorderStyle::MediumDashDotDot => FormatBorder::MediumDashDotDot,
        BorderStyle::SlantDashDot => FormatBorder::SlantDashDot,
    }
}

/// The writer format for a cell with number format `code` and `style`,
/// from `base`, the format of the book's default font
/// ([`default_format`]), which text with no family or size of its own is
/// in. The style's named style and gradient fill are not in it: see
/// [`Marks::format`].
pub fn xlsx_format(code: Option<&str>, style: &CellStyle, base: &XlsxFormat) -> XlsxFormat {
    let color = |c: Color| XlsxColor::RGB(c.to_rgb());
    let mut f = base.clone();
    if let Some(code) = code {
        f = f.set_num_format(code);
    }
    if let Some(family) = style.font_family {
        f = in_family(f, family);
    }
    if let Some(size) = style.font_size {
        f = f.set_font_size(size.points());
    }
    if style.bold {
        f = f.set_bold();
    }
    if style.italic {
        f = f.set_italic();
    }
    if let Some(kind) = underline_kind(style.underline) {
        f = f.set_underline(kind);
    }
    if style.strikethrough {
        f = f.set_font_strikethrough();
    }
    f = match style.script {
        Script::None => f,
        Script::Superscript => f.set_font_script(FormatScript::Superscript),
        Script::Subscript => f.set_font_script(FormatScript::Subscript),
    };
    if let Some(c) = style.font_color {
        f = f.set_font_color(color(c));
    }
    if let Some(c) = style.fill.filter(|_| style.gradient.is_none()) {
        if style.fill_pattern == FillPattern::Solid {
            f = f.set_background_color(color(c));
        } else {
            f = f
                .set_pattern(pattern_kind(style.fill_pattern))
                .set_foreground_color(color(c));
            if let Some(bg) = style.fill_background {
                f = f.set_background_color(color(bg));
            }
        }
    }
    f = match style.h_align {
        HAlign::General => f,
        HAlign::Left => f.set_align(FormatAlign::Left),
        HAlign::Center => f.set_align(FormatAlign::Center),
        HAlign::Right => f.set_align(FormatAlign::Right),
        HAlign::Justify => f.set_align(FormatAlign::Justify),
        HAlign::Distributed => f.set_align(FormatAlign::Distributed),
        HAlign::CenterAcross => f.set_align(FormatAlign::CenterAcross),
        HAlign::Fill => f.set_align(FormatAlign::Fill),
    };
    f = match style.reading_order {
        ReadingOrder::Context => f,
        ReadingOrder::LeftToRight => f.set_reading_direction(1),
        ReadingOrder::RightToLeft => f.set_reading_direction(2),
    };
    if style.checkbox {
        f = f.set_checkbox();
    }
    f = match style.v_align {
        VAlign::Bottom => f,
        VAlign::Center => f.set_align(FormatAlign::VerticalCenter),
        VAlign::Top => f.set_align(FormatAlign::Top),
    };
    if style.wrap {
        f = f.set_text_wrap();
    }
    if style.shrink {
        f = f.set_shrink();
    }
    if style.unlocked {
        f = f.set_unlocked();
    }
    if style.formula_hidden {
        f = f.set_hidden();
    }
    if style.indent > 0 {
        f = f.set_indent(style.indent);
    }
    if style.rotation != Rotation::None {
        f = f.set_rotation(style.rotation.degrees());
    }
    let b = &style.borders;
    if let Some(border) = b.left {
        f = f.set_border_left(border_kind(border.style));
        if let Some(c) = border.color {
            f = f.set_border_left_color(color(c));
        }
    }
    if let Some(border) = b.right {
        f = f.set_border_right(border_kind(border.style));
        if let Some(c) = border.color {
            f = f.set_border_right_color(color(c));
        }
    }
    if let Some(border) = b.top {
        f = f.set_border_top(border_kind(border.style));
        if let Some(c) = border.color {
            f = f.set_border_top_color(color(c));
        }
    }
    if let Some(border) = b.bottom {
        f = f.set_border_bottom(border_kind(border.style));
        if let Some(c) = border.color {
            f = f.set_border_bottom_color(color(c));
        }
    }
    if let Some(d) = b.diagonal {
        let ways = match (d.up, d.down) {
            (true, true) => FormatDiagonalBorder::BorderUpDown,
            (true, false) => FormatDiagonalBorder::BorderUp,
            _ => FormatDiagonalBorder::BorderDown,
        };
        f = f
            .set_border_diagonal(border_kind(d.border.style))
            .set_border_diagonal_type(ways);
        if let Some(c) = d.border.color {
            f = f.set_border_diagonal_color(color(c));
        }
    }
    f
}

// ---- What the writer has no setting for --------------------------------

/// How many formats [`Marks`] can tell apart: a mark is a font character
/// set from 1 to 255 and a font family from 3 to 255.
const MOST_MARKS: usize = 255 * 253;

const STYLES_PART: &str = "xl/styles.xml";
const FEATURE_BAG_PART: &str = "xl/featurePropertyBag/featurePropertyBag.xml";
const FEATURE_BAG_REL: &str =
    "http://schemas.microsoft.com/office/2022/11/relationships/FeaturePropertyBag";
const FEATURE_BAG_TYPE: &str = "application/vnd.ms-excel.featurepropertybag+xml";
/// The feature property bag Excel writes for a book whose only cell
/// controls are checkboxes, which complement 0 of a cell format names.
const FEATURE_BAG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<FeaturePropertyBags xmlns="http://schemas.microsoft.com/office/spreadsheetml/2022/featurepropertybag"><bag type="Checkbox"/><bag type="XFControls"><bagId k="CellControl">0</bagId></bag><bag type="XFComplement"><bagId k="XFControls">1</bagId></bag><bag type="XFComplements" extRef="XFComplementsMapperExtRef"><a k="MappedFeaturePropertyBags"><bagId>2</bagId></a></bag></FeaturePropertyBags>"#;

/// The cell formats of a book being written that are in a named style or
/// have a gradient fill, neither of which the writer can say. Each such
/// format is written with a mark, a character set and family on its font
/// that zcel writes on no other, and [`Marks::apply`] puts the style and
/// the gradient into the saved package in the mark's place.
#[derive(Debug, Default)]
pub(crate) struct Marks {
    marks: Vec<(Option<StyleName>, Option<GradientFill>)>,
    /// The book's named styles, with the built-in ones its cells are in.
    styles: Vec<named::BookStyle>,
}

impl Marks {
    /// Takes `book`'s named styles, once its cells' formats are marked.
    pub(crate) fn take_styles(&mut self, book: &zcel_core::Book) {
        let mut styles = book.named_styles().to_vec();
        for name in self.marks.iter().filter_map(|(name, _)| *name) {
            if !styles.iter().any(|s| s.name == name) {
                styles.extend(book.named_style(name.name()));
            }
        }
        let book_style = |style: zcel_core::NamedStyle| {
            let preset = style.builtin.and_then(|id| book.builtin_style(id));
            let changed = preset.is_some_and(|preset| preset != style);
            named::BookStyle { style, changed }
        };
        self.styles = styles.into_iter().map(book_style).collect();
    }

    /// [`xlsx_format`], marked when `style` is in a named style or has a
    /// gradient fill.
    pub(crate) fn format(
        &mut self,
        code: Option<&str>,
        style: &CellStyle,
        base: &XlsxFormat,
    ) -> XlsxFormat {
        let format = xlsx_format(code, style, base);
        let mark = (style.named_style, style.gradient);
        if mark == (None, None) {
            return format;
        }
        let index = match self.marks.iter().position(|m| *m == mark) {
            Some(index) => index,
            // More than the marks can number: these cells keep their look
            // without the style or the gradient.
            None if self.marks.len() >= MOST_MARKS => return format,
            None => {
                self.marks.push(mark);
                self.marks.len() - 1
            }
        };
        format
            .set_font_charset((index % 255) as u8 + 1)
            .set_font_family((index / 255) as u8 + 3)
    }

    /// The saved `package` with the book's named styles, with each marked
    /// format in its style and filled with its
    /// gradient, its number formats as Excel writes them, and with the part cell checkboxes need when the package
    /// has checkboxes and not the part. Run on the finished package,
    /// whose named styles are those of the file a book is saved into, if
    /// it is saved into one (`package::merge` carries them over).
    pub(crate) fn apply(&self, package: &[u8]) -> Result<Vec<u8>, Error> {
        let zip_error = |e: zip::result::ZipError| Error::Xlsx(e.to_string());
        let mut zip = zip::ZipArchive::new(Cursor::new(package)).map_err(zip_error)?;
        // A PivotTable names the number formats of its values too.
        let has_pivots = (0..zip.len()).any(|i| {
            let entry = zip.by_index(i).ok();
            entry.is_some_and(|e| e.name().is_ok_and(|name| name.starts_with("xl/pivot")))
        });
        let mut text = |name: &str| -> Option<String> {
            let mut out = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).ok()?, &mut out).ok()?;
            Some(out)
        };
        let Some(styles) = text(STYLES_PART) else {
            return Ok(package.to_vec());
        };
        let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
        let mut added = Vec::new();
        let theme = text(crate::package::THEME);
        let named = named::write(&styles, theme.as_deref(), &self.styles);
        let mut finished = named.unwrap_or_else(|| styles.clone());
        if !self.marks.is_empty()
            && let Some(marked) = with_marks(&finished, theme.as_deref(), &self.marks)
        {
            finished = marked;
        }
        if let Some(written) = number_codes::write(&finished, has_pivots) {
            finished = written;
        }
        if finished != styles {
            replaced.insert(STYLES_PART.to_owned(), finished.into_bytes());
        }
        // A checkbox in a book saved into a file that had none: the part
        // is the writer's, which the file's parts do not include.
        if styles.contains("xfComplement") && text(FEATURE_BAG_PART).is_none() {
            const RELS: &str = "xl/_rels/workbook.xml.rels";
            const TYPES: &str = "[Content_Types].xml";
            if let (Some(rels), Some(types)) = (text(RELS), text(TYPES))
                && let (Some(rels_end), Some(types_end)) =
                    (rels.rfind("</Relationships>"), types.rfind("</Types>"))
            {
                let mut n = 1;
                while rels.contains(&format!("Id=\"rId{n}\"")) {
                    n += 1;
                }
                let rel = format!(
                    r#"<Relationship Id="rId{n}" Type="{FEATURE_BAG_REL}" Target="featurePropertyBag/featurePropertyBag.xml"/>"#
                );
                let kind = format!(
                    r#"<Override PartName="/{FEATURE_BAG_PART}" ContentType="{FEATURE_BAG_TYPE}"/>"#
                );
                let insert = |xml: &str, at: usize, what: &str| {
                    format!("{}{what}{}", &xml[..at], &xml[at..]).into_bytes()
                };
                replaced.insert(RELS.to_owned(), insert(&rels, rels_end, &rel));
                if !types.contains(FEATURE_BAG_PART) {
                    replaced.insert(TYPES.to_owned(), insert(&types, types_end, &kind));
                }
                added.push((FEATURE_BAG_PART.to_owned(), FEATURE_BAG.as_bytes().to_vec()));
            }
        }
        if replaced.is_empty() && added.is_empty() {
            return Ok(package.to_vec());
        }
        crate::package::rewrite_zip(&mut zip, replaced, &HashSet::new(), added)
    }
}

/// The order the schema gives the stylesheet's children.
const STYLES_ORDER: &[&str] = &[
    "numFmts",
    "fonts",
    "fills",
    "borders",
    "cellStyleXfs",
    "cellXfs",
    "cellStyles",
    "dxfs",
    "tableStyles",
    "colors",
    "extLst",
];

/// The index of the mark a font carries, if it carries one.
fn mark_of(font: &str) -> Option<usize> {
    let value = |name: &str| -> Option<usize> {
        children(font)
            .iter()
            .find(|c| c.name == name)
            .and_then(|c| Tag::parse(&c.xml)?.get("val")?.parse().ok())
    };
    let (charset, family) = (value("charset")?, value("family")?);
    (charset >= 1 && family >= 3).then(|| (family - 3) * 255 + charset - 1)
}

/// A marked font as the writer writes it unmarked: no character set, and
/// the family it gives every font.
fn without_mark(font: &str) -> String {
    let Some((tag, _)) = split_element(font) else {
        return font.to_owned();
    };
    let inner: String = children(font)
        .into_iter()
        .filter(|c| c.name != "charset")
        .map(|c| {
            if c.name == "family" {
                r#"<family val="2"/>"#.to_owned()
            } else {
                c.xml
            }
        })
        .collect();
    tag.to_xml(&inner)
}

/// A colour as a `<color>` element names it: by theme where the colour
/// remembers one.
pub(crate) fn color_xml(color: Color) -> String {
    match color.theme() {
        Some((index, tint)) if tint != 0. => {
            format!(r#"<color theme="{index}" tint="{tint}"/>"#)
        }
        Some((index, _)) => format!(r#"<color theme="{index}"/>"#),
        None => format!(r#"<color rgb="FF{:06X}"/>"#, color.to_rgb()),
    }
}

/// A differential format as a `<dxf>` element, the way Excel writes the
/// formats of a table style's elements: only what the format sets, a
/// solid fill as a pattern fill's `bgColor`, and the lines on the edges
/// of the element before those between its cells.
pub(crate) fn dxf_xml(format: &zcel_core::TableFormat) -> String {
    dxf_with_number_format(format, None)
}

/// [`dxf_xml`] with a number format too, as a conditional format may have.
fn dxf_with_number_format(
    format: &zcel_core::TableFormat,
    number_format: Option<&NumberFormat>,
) -> String {
    let patch = &format.patch;
    let mut font = String::new();
    for (name, on) in [
        ("b", patch.bold),
        ("i", patch.italic),
        ("strike", patch.strikethrough),
    ] {
        font.push_str(&match on {
            Some(true) => format!("<{name}/>"),
            Some(false) => format!(r#"<{name} val="0"/>"#),
            None => String::new(),
        });
    }
    font.push_str(match patch.underline {
        Some(Underline::None) => r#"<u val="none"/>"#,
        Some(Underline::Single) => "<u/>",
        Some(Underline::Double) => r#"<u val="double"/>"#,
        Some(Underline::SingleAccounting) => r#"<u val="singleAccounting"/>"#,
        Some(Underline::DoubleAccounting) => r#"<u val="doubleAccounting"/>"#,
        None => "",
    });
    font.push_str(&match patch.font_color {
        Some(Some(color)) => color_xml(color),
        Some(None) => r#"<color auto="1"/>"#.to_owned(),
        None => String::new(),
    });
    let mut out = String::from("<dxf>");
    if !font.is_empty() {
        out.push_str(&format!("<font>{font}</font>"));
    }
    if let Some(format) = number_format {
        let code = quick_xml::escape::escape(format.code());
        out.push_str(&format!(r#"<numFmt numFmtId="164" formatCode="{code}"/>"#));
    }
    let named = |color: Color, name: &str| color_xml(color).replacen("color", name, 1);
    match patch.fill {
        Some(Some(color)) if patch.fill_pattern.is_some_and(|p| p != FillPattern::Solid) => {
            let pattern = patch.fill_pattern.unwrap_or_default().name();
            let back = patch.fill_background.flatten();
            let back = back.map_or_else(String::new, |c| named(c, "bgColor"));
            out.push_str(&format!(
                r#"<fill><patternFill patternType="{pattern}">{}{back}</patternFill></fill>"#,
                named(color, "fgColor")
            ));
        }
        Some(Some(color)) => {
            let color = named(color, "bgColor");
            out.push_str(&format!("<fill><patternFill>{color}</patternFill></fill>"));
        }
        Some(None) => out.push_str(r#"<fill><patternFill patternType="none"/></fill>"#),
        None => {}
    }
    let line = |name: &str, border: Option<Border>| {
        border.map_or_else(String::new, |b| {
            let color = b.color.map_or_else(String::new, color_xml);
            format!(r#"<{name} style="{}">{color}</{name}>"#, b.style.name())
        })
    };
    let lines: String = [
        ("left", patch.left.flatten()),
        ("right", patch.right.flatten()),
        ("top", patch.top.flatten()),
        ("bottom", patch.bottom.flatten()),
        ("vertical", format.vertical),
        ("horizontal", format.horizontal),
    ]
    .into_iter()
    .map(|(name, border)| line(name, border))
    .collect();
    if !lines.is_empty() {
        out.push_str(&format!("<border>{lines}</border>"));
    }
    out.push_str("</dxf>");
    out
}

/// A gradient as a `<fill>` element, the way Excel writes one.
fn gradient_xml(gradient: &Gradient) -> String {
    let mut attrs = String::new();
    match gradient.kind {
        GradientKind::Linear { degree } => {
            if degree != 0. {
                attrs.push_str(&format!(r#" degree="{degree}""#));
            }
        }
        GradientKind::Path {
            left,
            right,
            top,
            bottom,
        } => {
            attrs.push_str(r#" type="path""#);
            for (name, value) in [
                ("left", left),
                ("right", right),
                ("top", top),
                ("bottom", bottom),
            ] {
                if value != 0. {
                    attrs.push_str(&format!(r#" {name}="{value}""#));
                }
            }
        }
    }
    let stops: String = gradient
        .stops
        .iter()
        .map(|(at, color)| format!(r#"<stop position="{at}">{}</stop>"#, color_xml(*color)))
        .collect();
    format!("<fill><gradientFill{attrs}>{stops}</gradientFill></fill>")
}

/// `style` with its colours as they show, not as the theme names them.
fn shown_colors(mut style: CellStyle) -> CellStyle {
    let plain = |c: &mut Option<Color>| *c = c.map(|c| Color::rgb(c.to_rgb()));
    plain(&mut style.font_color);
    plain(&mut style.fill);
    plain(&mut style.fill_background);
    for side in Side::ALL {
        let mut line = style.borders.get(side);
        if let Some(line) = &mut line {
            plain(&mut line.color);
        }
        style.borders.set(side, line);
    }
    if let Some(diagonal) = &mut style.borders.diagonal {
        plain(&mut diagonal.border.color);
    }
    style
}

/// `styles` (a `styles.xml`) with each cell format whose font carries a
/// mark given the mark's named style and gradient fill and its font
/// unmarked; `None` if the stylesheet cannot be read. A format in a named
/// style says which of its parts are its own (`applyFont` and the rest)
/// by where it differs from the style, as Excel does: what is the
/// style's follows the style when Excel changes it.
fn with_marks(
    styles: &str,
    theme: Option<&str>,
    marks: &[(Option<StyleName>, Option<GradientFill>)],
) -> Option<String> {
    let doc = Doc::parse(styles)?;
    let list = |name: &str| -> Vec<String> {
        doc.child(name)
            .map(|c| children(&c.xml).into_iter().map(|k| k.xml).collect())
            .unwrap_or_default()
    };
    let (mut fonts, mut fills, mut xfs) = (list("fonts"), list("fills"), list("cellXfs"));
    let style_xfs = list("cellStyleXfs");
    let sheet = parse(styles);
    let palette = Palette::of(&sheet, theme);
    let cells = looks(&sheet, &palette, &sheet.xfs, false);
    let named = looks(&sheet, &palette, &sheet.style_xfs, false);
    // A number format by its code, so two ids for one code are the same.
    let codes = named::format_codes(&list("numFmts"));
    let code = |id: u32| {
        let code = codes.get(&id).map(String::as_str);
        code.or_else(|| crate::layout::builtin_format(id))
            .map_or_else(|| format!("#{id}"), named::plain_code)
    };

    // Only the cell formats' fonts are the writer's, and so can be marked:
    // a font of the file's named styles may have a character set of its
    // own.
    let font_of = |xf: &str| -> Option<usize> { Tag::parse(xf)?.get("fontId")?.parse().ok() };
    let marked: HashMap<usize, usize> = xfs
        .iter()
        .filter_map(|xf| font_of(xf))
        .collect::<HashSet<usize>>()
        .into_iter()
        .filter_map(|id| Some((id, mark_of(fonts.get(id)?)?)))
        .filter(|(_, mark)| *mark < marks.len())
        .collect();
    if marked.is_empty() {
        return Some(styles.to_owned());
    }
    for id in marked.keys() {
        fonts[*id] = without_mark(&fonts[*id]);
    }
    for (i, xf) in xfs.iter_mut().enumerate() {
        let Some((style, gradient)) = font_of(xf)
            .and_then(|id| marked.get(&id))
            .map(|mark| marks[*mark])
        else {
            continue;
        };
        let Some((mut tag, inner)) = split_element(xf) else {
            continue;
        };
        if let Some(gradient) = gradient {
            let fill = gradient_xml(gradient.gradient());
            let id = fills.iter().position(|f| *f == fill).unwrap_or_else(|| {
                fills.push(fill);
                fills.len() - 1
            });
            tag.set("fillId", id.to_string());
            tag.set("applyFill", "1");
        }
        let font = |s: &CellStyle| {
            (
                (s.font_family, s.font_size, s.bold, s.italic),
                (s.underline, s.strikethrough, s.script, s.font_color),
            )
        };
        // Text in the default font is in the first font, as it would be
        // had its format not been marked.
        if cells
            .get(i)
            .is_some_and(|cell| font(cell) == font(&CellStyle::default()))
        {
            tag.set("fontId", "0");
            tag.attrs.retain(|(key, _)| key != "applyFont");
        }
        let style_xf = style.and_then(|style| {
            sheet
                .names
                .iter()
                .find(|(id, name, _)| name == style.name() && *id < named.len())
                .map(|(id, _, _)| *id)
        });
        if let (Some(id), Some(cell)) = (style_xf, cells.get(i)) {
            // Colours are the same when they show the same: those the
            // writer put down are named by theme afterwards, by their rgb,
            // whether or not the cell named them so.
            let cell = shown_colors(CellStyle { gradient, ..*cell });
            let of = shown_colors(named[id]);
            let fill = |s: &CellStyle| (s.fill, s.fill_pattern, s.fill_background, s.gradient);
            let alignment = |s: &CellStyle| {
                (
                    (s.h_align, s.v_align, s.reading_order, s.wrap),
                    (s.shrink, s.indent, s.rotation),
                )
            };
            let protection = |s: &CellStyle| (s.unlocked, s.formula_hidden);
            let own = [
                (
                    "applyNumberFormat",
                    code(sheet.xfs[i].num_fmt) != code(sheet.style_xfs[id].num_fmt),
                ),
                ("applyFont", font(&cell) != font(&of)),
                ("applyFill", fill(&cell) != fill(&of)),
                ("applyBorder", cell.borders != of.borders),
                ("applyAlignment", alignment(&cell) != alignment(&of)),
                ("applyProtection", protection(&cell) != protection(&of)),
            ];
            tag.set("xfId", id.to_string());
            tag.attrs.retain(|(key, _)| !key.starts_with("apply"));
            // What is the style's is the style's own record, not one like
            // it: Excel takes a font that only looks the same (written
            // without the theme's `scheme`, say) for the cell's own.
            let of_style = style_xfs.get(id).and_then(|xf| Tag::parse(xf));
            for ((key, differs), record) in own.into_iter().zip([
                Some("numFmtId"),
                Some("fontId"),
                Some("fillId"),
                Some("borderId"),
                None,
                None,
            ]) {
                if differs {
                    tag.set(key, "1");
                } else if let Some(record) = record
                    && let Some(value) = of_style.as_ref().and_then(|t| t.get(record))
                {
                    tag.set(record, value);
                }
            }
        }
        *xf = tag.to_xml(inner);
    }
    // The fonts that were marked and that no format is left in go, and
    // the fonts after them move up.
    let mut style_xfs = style_xfs;
    let used: HashSet<usize> = xfs
        .iter()
        .chain(&style_xfs)
        .filter_map(|xf| font_of(xf))
        .collect();
    let mut moved: Vec<Option<usize>> = Vec::with_capacity(fonts.len());
    let mut kept = Vec::with_capacity(fonts.len());
    for (id, font) in fonts.into_iter().enumerate() {
        if id > 0 && marked.contains_key(&id) && !used.contains(&id) {
            moved.push(None);
        } else {
            moved.push(Some(kept.len()));
            kept.push(font);
        }
    }
    let fonts = kept;
    for xf in xfs.iter_mut().chain(style_xfs.iter_mut()) {
        let Some(new) = font_of(xf).and_then(|id| moved.get(id).copied().flatten()) else {
            continue;
        };
        if font_of(xf) != Some(new)
            && let Some((mut tag, inner)) = split_element(xf)
        {
            tag.set("fontId", new.to_string());
            *xf = tag.to_xml(inner);
        }
    }
    let wrap = |name: &str, items: &[String]| -> Vec<String> {
        let tag = doc
            .child(name)
            .and_then(|c| Tag::parse(&c.xml))
            .map(|mut tag| {
                tag.set("count", items.len().to_string());
                tag
            });
        tag.map(|tag| tag.to_xml(&items.concat()))
            .into_iter()
            .collect()
    };
    let mut replace: std::collections::BTreeMap<&str, Vec<String>> =
        std::collections::BTreeMap::new();
    replace.insert("fonts", wrap("fonts", &fonts));
    replace.insert("fills", wrap("fills", &fills));
    replace.insert("cellStyleXfs", wrap("cellStyleXfs", &style_xfs));
    replace.insert("cellXfs", wrap("cellXfs", &xfs));
    let body = crate::package::merge_children(&doc.children, &replace, STYLES_ORDER);
    Some(format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Styles as Excel writes them: a theme-coloured default font, a bold
    /// red font, a tinted theme fill, an indexed fill and borders.
    const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <fonts count="3">
          <font><sz val="12"/><color theme="1"/><name val="Aptos Narrow"/></font>
          <font><b/><i val="0"/><u/><sz val="12"/><color rgb="FFFF0000"/><name val="Aptos Narrow"/></font>
          <font><i/><strike/><sz val="12"/><color theme="1"/><name val="Aptos Narrow"/></font>
          <font><sz val="9.5"/><color theme="1"/><name val="Courier New"/><family val="3"/></font>
        </fonts>
        <fills count="4">
          <fill><patternFill patternType="none"/></fill>
          <fill><patternFill patternType="gray125"/></fill>
          <fill><patternFill patternType="solid"><fgColor theme="4" tint="0.79998168889431442"/><bgColor indexed="64"/></patternFill></fill>
          <fill><patternFill patternType="solid"><fgColor indexed="13"/><bgColor indexed="64"/></patternFill></fill>
        </fills>
        <borders count="2">
          <border><left/><right/><top/><bottom/><diagonal/></border>
          <border><left style="thin"><color indexed="64"/></left><right style="medium"><color rgb="FF0070C0"/></right><top/><bottom style="double"><color auto="1"/></bottom><diagonal/></border>
        </borders>
        <cellStyleXfs count="1"><xf numFmtId="0" fontId="1" fillId="2" borderId="1"/></cellStyleXfs>
        <cellXfs count="4">
          <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
          <xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1"/>
          <xf numFmtId="0" fontId="2" fillId="3" borderId="1" xfId="0" applyAlignment="1"><alignment horizontal="center" vertical="top"/></xf>
          <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="right" vertical="center" wrapText="1"/></xf>
          <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="left" indent="2" shrinkToFit="true" textRotation="135"/></xf>
          <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment textRotation="255" wrapText="0"/></xf>
          <xf numFmtId="0" fontId="3" fillId="0" borderId="0" xfId="0" applyFont="1"/>
        </cellXfs>
        <dxfs count="1"><dxf><font><b/><color rgb="FF00FF00"/></font><fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill></dxf></dxfs>
        </styleSheet>"#;

    #[test]
    fn reads_patterns_diagonals_double_underlines_and_spread_alignment() {
        let xml = r#"<styleSheet>
            <fonts>
              <font><sz val="11"/><name val="Calibri"/></font>
              <font><u val="double"/><sz val="11"/><name val="Calibri"/></font>
              <font><u val="none"/><sz val="11"/><name val="Calibri"/></font>
            </fonts>
            <fills>
              <fill><patternFill patternType="none"/></fill>
              <fill><patternFill patternType="gray125"/></fill>
              <fill><patternFill patternType="lightUp"><fgColor rgb="FFFF0000"/><bgColor rgb="FFFFFF00"/></patternFill></fill>
              <fill><patternFill patternType="solid"><fgColor rgb="FF00FF00"/><bgColor indexed="64"/></patternFill></fill>
              <fill><patternFill/></fill>
            </fills>
            <borders>
              <border><left/><right/><top/><bottom/><diagonal/></border>
              <border diagonalUp="1"><left/><right/><top/><bottom/><diagonal style="thin"><color rgb="FF0070C0"/></diagonal></border>
              <border diagonalUp="1" diagonalDown="1"><left/><diagonal style="medium"/></border>
              <border><diagonal style="thin"/></border>
            </borders>
            <cellXfs>
              <xf fontId="1" fillId="1" borderId="1"/>
              <xf fontId="2" fillId="2" borderId="2"><alignment horizontal="justify"/></xf>
              <xf fontId="0" fillId="3" borderId="3"><alignment horizontal="distributed"/></xf>
              <xf fontId="0" fillId="4" borderId="0"/>
            </cellXfs>
            </styleSheet>"#;
        let styles = cell_styles(xml, None);
        assert_eq!(styles[0].underline, Underline::Double);
        assert_eq!(styles[1].underline, Underline::None);
        assert_eq!(
            (
                styles[0].fill,
                styles[0].fill_pattern,
                styles[0].fill_background
            ),
            (Some(Color::BLACK), FillPattern::Gray125, None),
            "a bare pattern is black on white"
        );
        assert_eq!(
            (
                styles[1].fill,
                styles[1].fill_pattern,
                styles[1].fill_background
            ),
            (
                Some(Color::rgb(0xFF0000)),
                FillPattern::LightUp,
                Some(Color::rgb(0xFFFF00))
            )
        );
        assert_eq!(
            (
                styles[2].fill,
                styles[2].fill_pattern,
                styles[2].fill_background
            ),
            (Some(Color::rgb(0x00FF00)), FillPattern::Solid, None),
            "a solid fill's automatic background is nothing"
        );
        assert_eq!(styles[3].fill, None, "no pattern type is no fill");
        assert_eq!(
            styles[0].borders.diagonal,
            Some(Diagonal {
                border: Border {
                    style: BorderStyle::Thin,
                    color: Some(Color::rgb(0x0070C0)),
                },
                up: true,
                down: false,
            })
        );
        let both = styles[1].borders.diagonal.unwrap();
        assert!(both.up && both.down && both.border.style == BorderStyle::Medium);
        assert_eq!(styles[2].borders.diagonal, None, "drawn neither way");
        assert_eq!(styles[1].h_align, HAlign::Justify);
        assert_eq!(styles[2].h_align, HAlign::Distributed);
        assert!(styles[1].wraps() && styles[2].wraps());
    }

    #[test]
    fn reads_named_styles_gradients_checkboxes_and_the_rarer_formats() {
        let xml = r#"<styleSheet>
            <fonts>
              <font><sz val="11"/><name val="Calibri"/></font>
              <font><u val="singleAccounting"/><sz val="11"/><name val="Calibri"/></font>
              <font><u val="doubleAccounting"/><vertAlign val="superscript"/><sz val="11"/><name val="Calibri"/></font>
              <font><vertAlign val="subscript"/><sz val="11"/><name val="Calibri"/></font>
            </fonts>
            <fills>
              <fill><patternFill patternType="none"/></fill>
              <fill><patternFill patternType="gray125"/></fill>
              <fill><gradientFill degree="45"><stop position="0"><color rgb="FFFF0000"/></stop><stop position="0.25"><color theme="4" tint="-0.25"/></stop><stop position="1"><color auto="1"/></stop></gradientFill></fill>
              <fill><gradientFill type="path" left="0.5" right="0.5" top="0.2" bottom="0.8"><stop position="0"><color rgb="FFFFFFFF"/></stop><stop position="1"><color rgb="FF0000FF"/></stop></gradientFill></fill>
            </fills>
            <cellStyleXfs>
              <xf fontId="0"/>
              <xf fontId="1"><alignment horizontal="fill"/></xf>
              <xf fontId="0"/>
            </cellStyleXfs>
            <cellXfs>
              <xf fontId="0" xfId="0"><alignment horizontal="centerContinuous" readingOrder="2"/></xf>
              <xf fontId="1" fillId="2" xfId="1"><alignment horizontal="fill" readingOrder="1"/></xf>
              <xf fontId="2" fillId="3" xfId="2"><extLst><ext uri="{C7286773-470A-42A8-94C5-96B5CB345126}" xmlns:xfpb="http://schemas.microsoft.com/office/spreadsheetml/2022/featurepropertybag"><xfpb:xfComplement i="0"/></ext></extLst></xf>
              <xf fontId="3" xfId="7"/>
            </cellXfs>
            <cellStyles>
              <cellStyle name="Standard" xfId="0" builtinId="0"/>
              <cellStyle name="Totals &amp; sums" xfId="1"/>
              <cellStyle name="Good" xfId="2" builtinId="26"/>
            </cellStyles>
            </styleSheet>"#;
        let styles = cell_styles(xml, None);
        assert_eq!(styles[0].h_align, HAlign::CenterAcross);
        assert_eq!(styles[0].reading_order, ReadingOrder::RightToLeft);
        assert_eq!(styles[0].named_style, None, "Normal, whatever it is called");
        assert_eq!(styles[1].h_align, HAlign::Fill);
        assert_eq!(styles[1].reading_order, ReadingOrder::LeftToRight);
        assert_eq!(styles[1].underline, Underline::SingleAccounting);
        assert_eq!(
            styles[1].named_style.map(StyleName::name),
            Some("Totals & sums")
        );
        assert_eq!(styles[2].underline, Underline::DoubleAccounting);
        assert_eq!(styles[2].script, Script::Superscript);
        assert_eq!(styles[2].named_style, Some(StyleName::named("Good")));
        assert!(styles[2].checkbox && !styles[1].checkbox);
        assert_eq!(styles[3].script, Script::Subscript);
        assert_eq!(
            styles[3].named_style, None,
            "a style the file does not have"
        );

        let linear = styles[1].gradient.unwrap().gradient();
        assert_eq!(linear.kind, GradientKind::Linear { degree: 45. });
        assert_eq!(
            linear.stops,
            [
                (0., Color::rgb(0xFF0000)),
                (0.25, Color::themed(4, -0.25, 0x2F5597)),
                (1., Color::BLACK),
            ]
        );
        assert_eq!(styles[1].fill, None, "a gradient is not a colour");
        assert_eq!(
            styles[2].gradient.unwrap().gradient().kind,
            GradientKind::Path {
                left: 0.5,
                right: 0.5,
                top: 0.2,
                bottom: 0.8
            }
        );
        assert_eq!(styles[0].gradient, None);
        // And written as Excel writes them.
        assert_eq!(
            gradient_xml(linear),
            r#"<fill><gradientFill degree="45"><stop position="0"><color rgb="FFFF0000"/></stop><stop position="0.25"><color theme="4" tint="-0.25"/></stop><stop position="1"><color rgb="FF000000"/></stop></gradientFill></fill>"#
        );
        assert_eq!(
            gradient_xml(styles[2].gradient.unwrap().gradient()),
            r#"<fill><gradientFill type="path" left="0.5" right="0.5" top="0.2" bottom="0.8"><stop position="0"><color rgb="FFFFFFFF"/></stop><stop position="1"><color rgb="FF0000FF"/></stop></gradientFill></fill>"#
        );
    }

    #[test]
    fn writer_formats_say_what_the_writer_can_and_mark_the_rest() {
        let base = XlsxFormat::new();
        let style = CellStyle {
            h_align: HAlign::CenterAcross,
            underline: Underline::DoubleAccounting,
            script: Script::Subscript,
            reading_order: ReadingOrder::RightToLeft,
            checkbox: true,
            ..CellStyle::default()
        };
        assert_eq!(
            xlsx_format(None, &style, &base),
            XlsxFormat::new()
                .set_underline(FormatUnderline::DoubleAccounting)
                .set_font_script(FormatScript::Subscript)
                .set_align(FormatAlign::CenterAcross)
                .set_reading_direction(2)
                .set_checkbox()
        );
        let fill = CellStyle {
            h_align: HAlign::Fill,
            ..CellStyle::default()
        };
        assert_eq!(
            xlsx_format(None, &fill, &base),
            XlsxFormat::new().set_align(FormatAlign::Fill)
        );

        // A named style and a gradient are a mark each pair, numbered in
        // the order met; a format with neither is not marked.
        let mut marks = Marks::default();
        assert_eq!(
            marks.format(None, &style, &base),
            xlsx_format(None, &style, &base)
        );
        let good = CellStyle {
            named_style: Some(StyleName::named("Good")),
            ..CellStyle::default()
        };
        let gradient = GradientFill::of(&Gradient {
            kind: GradientKind::Linear { degree: 90. },
            stops: vec![(0., Color::BLACK), (1., Color::rgb(0xFFFFFF))],
        });
        let shaded = CellStyle {
            gradient: Some(gradient),
            bold: true,
            ..good
        };
        assert_eq!(
            marks.format(None, &good, &base),
            XlsxFormat::new().set_font_charset(1).set_font_family(3)
        );
        assert_eq!(
            marks.format(Some("0.0"), &shaded, &base),
            XlsxFormat::new()
                .set_num_format("0.0")
                .set_bold()
                .set_font_charset(2)
                .set_font_family(3)
        );
        assert_eq!(
            marks.format(
                None,
                &CellStyle {
                    italic: true,
                    ..good
                },
                &base
            ),
            XlsxFormat::new()
                .set_italic()
                .set_font_charset(1)
                .set_font_family(3),
            "the same mark for the same style"
        );
        assert_eq!(marks.marks.len(), 2);
        assert_eq!(
            mark_of(
                r#"<font><sz val="11"/><name val="Calibri"/><family val="4"/><charset val="2"/></font>"#
            ),
            Some(256)
        );
        assert_eq!(
            mark_of(
                r#"<font><sz val="11"/><name val="Calibri"/><family val="2"/><charset val="128"/></font>"#
            ),
            None,
            "a font's own character set"
        );
        assert_eq!(
            mark_of(r#"<font><sz val="11"/><family val="3"/></font>"#),
            None
        );
    }

    /// A stylesheet as a save into a file leaves it before the marks are
    /// applied: the writer's fonts and formats, two of them marked, with
    /// the file's two named styles and their fonts after.
    const MARKED: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="0.0"/></numFmts><fonts count="6"><font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font><font><sz val="11"/><color rgb="FF006100"/><name val="Calibri"/><family val="3"/><charset val="1"/><scheme val="minor"/></font><font><b/><sz val="11"/><color rgb="FF006100"/><name val="Calibri"/><family val="3"/><charset val="1"/><scheme val="minor"/></font><font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="3"/><charset val="2"/><scheme val="minor"/></font><font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font><font><sz val="11"/><color rgb="FF006100"/><name val="Calibri"/><family val="2"/><charset val="1"/><scheme val="minor"/></font></fonts><fills count="4"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFC6EFCE"/><bgColor rgb="FFC6EFCE"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFC6EFCE"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="2"><xf numFmtId="0" fontId="4" fillId="0" borderId="0"/><xf numFmtId="0" fontId="5" fillId="3" borderId="0" applyNumberFormat="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1"/><xf numFmtId="164" fontId="2" fillId="2" borderId="0" xfId="0" applyNumberFormat="1" applyFont="1" applyFill="1" applyAlignment="1"><alignment horizontal="center"/></xf><xf numFmtId="0" fontId="3" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="2"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Good" xfId="1" builtinId="26"/></cellStyles></styleSheet>"#;

    #[test]
    fn marks_become_the_style_and_the_gradient() {
        let gradient = GradientFill::of(&Gradient {
            kind: GradientKind::Linear { degree: 90. },
            stops: vec![(0., Color::BLACK), (1., Color::rgb(0xFFFFFF))],
        });
        let marks = [
            (Some(StyleName::named("Good")), None),
            (Some(StyleName::named("Gone")), Some(gradient)),
        ];
        let out = with_marks(MARKED, None, &marks).unwrap();
        let doc = Doc::parse(&out).unwrap();
        let list = |name: &str| -> Vec<String> {
            children(&doc.child(name).unwrap().xml)
                .into_iter()
                .map(|c| c.xml)
                .collect()
        };
        let xfs = list("cellXfs");
        assert_eq!(
            xfs[0],
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#
        );
        // Wholly Good's: the style's own font and fill, nothing its own.
        assert_eq!(
            xfs[1],
            r#"<xf numFmtId="0" fontId="3" fillId="3" borderId="0" xfId="1"/>"#
        );
        // Good made bold, centred and given a number format.
        assert_eq!(
            xfs[2],
            r#"<xf numFmtId="164" fontId="1" fillId="3" borderId="0" xfId="1" applyNumberFormat="1" applyFont="1" applyAlignment="1"><alignment horizontal="center"/></xf>"#
        );
        // A style the file does not have: the look alone, in the default
        // font again, with its gradient.
        assert_eq!(
            xfs[3],
            r#"<xf numFmtId="0" fontId="0" fillId="4" borderId="0" xfId="0" applyFill="1"/>"#
        );
        let fonts = list("fonts");
        assert_eq!(fonts.len(), 4, "the marked fonts nothing is in are gone");
        assert_eq!(
            fonts[1],
            r#"<font><b/><sz val="11"/><color rgb="FF006100"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#
        );
        assert!(
            fonts[3].contains(r#"<charset val="1"/>"#),
            "a style's font keeps a character set of its own"
        );
        assert_eq!(
            list("cellStyleXfs"),
            [
                r#"<xf numFmtId="0" fontId="2" fillId="0" borderId="0"/>"#,
                r#"<xf numFmtId="0" fontId="3" fillId="3" borderId="0" applyNumberFormat="0"/>"#
            ]
        );
        assert_eq!(list("fills")[4], gradient_xml(gradient.gradient()));
        assert!(out.contains(r#"<fonts count="4">"#) && out.contains(r#"<fills count="5">"#));
        // Nothing marked, nothing changed.
        let plain = MARKED
            .replace(r#"<charset val="1"/>"#, "")
            .replace(r#"<charset val="2"/>"#, "");
        assert_eq!(
            with_marks(&plain, None, &marks).as_deref(),
            Some(plain.as_str())
        );
    }

    #[test]
    fn reads_fonts_fills_borders_and_alignment() {
        let styles = cell_styles(STYLES, None);
        assert_eq!(styles.len(), 7);
        assert!(styles[0].is_default());

        let red_bold = styles[1];
        assert!(red_bold.bold && red_bold.underline == Underline::Single && !red_bold.italic);
        assert_eq!(
            (red_bold.font_family, red_bold.font_size),
            (None, None),
            "the default family and size are not a cell's own"
        );
        assert_eq!(red_bold.font_color, Some(Color::rgb(0xFF0000)));
        // Accent 1 of the Office theme, lightened 80%, remembered as such.
        assert_eq!(red_bold.fill.map(|c| c.to_rgb()), Some(0xDAE3F3));
        assert_eq!(
            red_bold
                .fill
                .and_then(|c| c.theme())
                .map(|(i, t)| (i, (t * 100.).round())),
            Some((4, 80.))
        );

        let boxed = styles[2];
        assert!(boxed.italic && boxed.strikethrough && !boxed.bold);
        assert_eq!(boxed.font_color, None, "the default font's colour");
        assert_eq!(boxed.fill, Some(Color::rgb(0xFFFF00)), "indexed 13");
        assert_eq!(
            (boxed.h_align, boxed.v_align),
            (HAlign::Center, VAlign::Top)
        );
        let b = boxed.borders;
        assert_eq!(b.left, Some(Border::thin()), "indexed 64 is automatic");
        assert_eq!(
            b.right,
            Some(Border {
                style: BorderStyle::Medium,
                color: Some(Color::rgb(0x0070C0)),
            })
        );
        assert_eq!(b.top, None);
        assert_eq!(
            b.bottom.map(|b| (b.style, b.color)),
            Some((BorderStyle::Double, None))
        );

        assert_eq!(
            (styles[3].h_align, styles[3].v_align),
            (HAlign::Right, VAlign::Center)
        );
        assert!(styles[3].wrap && !styles[3].shrink);
        assert_eq!(styles[3].indent, 0);

        let indented = styles[4];
        assert!(indented.shrink && !indented.wrap);
        assert_eq!(indented.indent, 2);
        assert_eq!(indented.rotation, Rotation::Degrees(-45));
        assert_eq!(styles[5].rotation, Rotation::Stacked);
        assert!(!styles[5].wrap);

        let courier = styles[6];
        assert_eq!(courier.font_family, Some(FontFamily::named("Courier New")));
        assert_eq!(courier.font_size, Some(FontSize::from_points(9.5)));
        assert!(!courier.bold && courier.font_color.is_none());
    }

    #[test]
    fn the_default_font_is_the_first_and_calibri_11_where_it_says_nothing() {
        assert_eq!(
            default_font(STYLES),
            (
                FontFamily::named("Aptos Narrow"),
                FontSize::from_points(12.)
            )
        );
        // Calibri as the theme's body font, as a new book has it.
        let calibri = zcel_core::DefaultFont::calibri();
        let calibri = (calibri.family, calibri.size);
        assert_eq!(calibri.0.theme(), Some(ThemeFont::Minor));
        assert_eq!(default_font(""), calibri);
        assert_eq!(
            default_font(r#"<styleSheet><fonts><font><b/></font></fonts></styleSheet>"#),
            calibri
        );
        assert_eq!(
            default_font(r#"<styleSheet><fonts><font><sz val="10"/></font></fonts></styleSheet>"#),
            (calibri.0, FontSize::from_points(10.))
        );
    }

    #[test]
    fn cells_without_a_font_of_their_own_are_written_in_the_default_one() {
        let arial = zcel_core::DefaultFont {
            family: FontFamily::named("Arial"),
            size: FontSize::from_points(10.),
            row_points: 12.75,
        };
        let base = default_format(&arial);
        assert_eq!(
            base,
            XlsxFormat::new().set_font_name("Arial").set_font_size(10)
        );
        assert_eq!(xlsx_format(None, &CellStyle::default(), &base), base);
        let bold = CellStyle {
            bold: true,
            ..CellStyle::default()
        };
        assert_eq!(xlsx_format(None, &bold, &base), base.clone().set_bold());
        let large = CellStyle {
            font_family: Some(FontFamily::named("Calibri")),
            font_size: Some(FontSize::from_points(14.)),
            ..CellStyle::default()
        };
        assert_eq!(
            xlsx_format(None, &large, &base),
            XlsxFormat::new().set_font_name("Calibri").set_font_size(14)
        );
        assert_eq!(
            default_format(&zcel_core::DefaultFont::calibri()),
            XlsxFormat::new(),
            "new books' font is the writer's own"
        );
    }

    #[test]
    fn reads_differential_formats() {
        let xml = r#"<styleSheet><fonts count="1"><font><b/><color theme="1"/></font></fonts>
            <dxfs count="4">
              <dxf><font><b/><i val="0"/><color rgb="FF9C0006"/></font><fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill></dxf>
              <dxf><fill><patternFill patternType="solid"><fgColor theme="4"/></patternFill></fill><border><left style="thin"><color rgb="FF0070C0"/></left><right/><top style="double"/></border></dxf>
              <dxf><font><strike/><u/><color theme="1"/></font><numFmt numFmtId="164" formatCode="0.0"/></dxf>
              <dxf/>
            </dxfs></styleSheet>"#;
        let palette = Palette::new(xml, None);
        let dxfs = dxf_styles(xml, &palette);
        assert_eq!(dxfs.len(), 4);
        assert_eq!(
            dxfs[0],
            StylePatch {
                bold: Some(true),
                italic: Some(false),
                font_color: Some(Some(Color::rgb(0x9C0006))),
                fill: Some(Some(Color::rgb(0xFFC7CE))),
                ..StylePatch::default()
            }
        );
        assert_eq!(
            dxfs[1].fill.flatten().map(|c| c.to_rgb()),
            Some(0x4472C4),
            "fgColor alone"
        );
        assert_eq!(
            dxfs[1].left,
            Some(Some(Border {
                style: BorderStyle::Thin,
                color: Some(Color::rgb(0x0070C0))
            }))
        );
        assert_eq!(dxfs[1].right, None, "no line, not removed");
        assert_eq!(
            dxfs[1].top.flatten().map(|b| b.style),
            Some(BorderStyle::Double)
        );
        assert_eq!(dxfs[1].bold, None, "fonts outside dxfs do not count");
        assert!(
            dxfs[2].strikethrough == Some(true) && dxfs[2].underline == Some(Underline::Single)
        );
        assert_eq!(
            dxfs[2].font_color.flatten().map(|c| c.to_rgb()),
            Some(0x000000)
        );
        assert!(dxfs[3].is_empty());
    }

    #[test]
    fn theme_colors_come_from_the_package_theme() {
        let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="0E2841"/></a:dk2><a:lt2><a:srgbClr val="E8E8E8"/></a:lt2><a:accent1><a:srgbClr val="156082"/></a:accent1></a:clrScheme></a:themeElements></a:theme>"#;
        let colors = theme_colors(theme);
        assert_eq!(
            &colors[..5],
            [0xFFFFFF, 0x000000, 0xE8E8E8, 0x0E2841, 0x156082]
        );
        assert_eq!(colors[5], OFFICE_THEME[5], "missing slots fall back");
    }

    #[test]
    fn tints_lighten_and_darken() {
        assert_eq!(apply_tint(0x4472C4, 0.), 0x4472C4);
        assert_eq!(apply_tint(0x000000, 0.5), 0x808080);
        assert_eq!(apply_tint(0xFFFFFF, -0.5), 0x808080);
        assert_eq!(apply_tint(0x4472C4, -0.25), 0x2F5597);
    }
}
