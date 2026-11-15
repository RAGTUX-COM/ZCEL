//! Cell styles (font family, size, emphasis and colour, fill, alignment
//! with wrapping, indent, rotation and shrinking, borders) read from an
//! xlsx `styles.xml`, and turned back into writer formats.

use quick_xml::Reader;
use quick_xml::events::Event;
use rust_xlsxwriter::{
    Color as XlsxColor, Format as XlsxFormat, FormatAlign, FormatBorder, FormatDiagonalBorder,
    FormatPattern, FormatUnderline,
};
use zcel_core::{
    Border, BorderStyle, CellStyle, Color, Diagonal, FillPattern, FontFamily, FontSize, HAlign,
    Rotation, Side, StylePatch, Underline, VAlign,
};

use crate::layout::attributes;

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
    size: Option<FontSize>,
    bold: bool,
    italic: bool,
    underline: Underline,
    strikethrough: bool,
    color: Option<RawColor>,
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
    h_align: HAlign,
    v_align: VAlign,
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
    borders: Vec<RawBorders>,
    xfs: Vec<Xf>,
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
        Some("double" | "doubleAccounting") => Underline::Double,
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
    // The list being read: `fonts`, `fills`, `borders`, `cellXfs` or
    // `indexedColors`. Fonts and fills inside `dxfs` are not cell styles.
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
            "fonts" | "fills" | "borders" | "cellXfs" | "indexedColors"
        ) {
            if !empty {
                section = name.to_owned();
            }
            continue;
        }
        let a = attributes(&e);
        match (section.as_str(), name) {
            ("fonts", "font") => sheet.fonts.push(Font::default()),
            ("fonts", "b" | "i" | "strike" | "u" | "color" | "name" | "sz") => {
                let Some(font) = sheet.fonts.last_mut() else {
                    continue;
                };
                match name {
                    "b" => font.bold = flag(&a),
                    "i" => font.italic = flag(&a),
                    "strike" => font.strikethrough = flag(&a),
                    "u" => font.underline = underline_of(&a),
                    "name" => font.name = a.get("val").cloned(),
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
            ("cellXfs", "xf") => {
                let id = |key: &str| a.get(key).and_then(|v| v.parse().ok()).unwrap_or(0);
                sheet.xfs.push(Xf {
                    font: id("fontId"),
                    fill: id("fillId"),
                    border: id("borderId"),
                    ..Xf::default()
                });
            }
            ("cellXfs", "protection") => {
                if let Some(xf) = sheet.xfs.last_mut() {
                    xf.unlocked = a.get("locked").is_some_and(|v| !flag_value(v));
                    xf.formula_hidden = a.get("hidden").is_some_and(|v| flag_value(v));
                }
            }
            ("cellXfs", "alignment") => {
                let Some(xf) = sheet.xfs.last_mut() else {
                    continue;
                };
                xf.h_align = match a.get("horizontal").map(String::as_str) {
                    Some("left") => HAlign::Left,
                    Some("center" | "centerContinuous") => HAlign::Center,
                    Some("right") => HAlign::Right,
                    Some("justify") => HAlign::Justify,
                    Some("distributed") => HAlign::Distributed,
                    _ => HAlign::General,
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
        first
            .name
            .filter(|n| !n.trim().is_empty())
            .map_or(calibri.family, |n| FontFamily::named(&n)),
        first.size.unwrap_or(calibri.size),
    )
}

/// The writer format of text in `font` and nothing else: the format of
/// cells with no style. New books' Calibri 11 is the writer's own default,
/// named by the theme (`scheme="minor"`) as Excel names it.
pub fn default_format(font: &zcel_core::DefaultFont) -> XlsxFormat {
    if font.is_calibri_11() {
        XlsxFormat::new()
    } else {
        XlsxFormat::new()
            .set_font_name(font.family.name())
            .set_font_size(font.size.points())
    }
}

/// The style of each cell format (`s` attribute) in `styles.xml`, with
/// theme colours taken from `theme` (the package's `theme1.xml`).
pub fn cell_styles(styles: &str, theme: Option<&str>) -> Vec<CellStyle> {
    let sheet = parse(styles);
    let palette = Palette::of(&sheet, theme);
    let resolve = |c: RawColor| palette.resolve(c);
    // Text in the default font (the first one), its colour, family or
    // size, has none of its own.
    let default_font = sheet.fonts.first().cloned().unwrap_or_default();
    let default_text = default_font.color.and_then(resolve);
    sheet
        .xfs
        .iter()
        .map(|xf| {
            let font = sheet.fonts.get(xf.font).cloned().unwrap_or_default();
            let mut borders = zcel_core::Borders::default();
            if let Some(raw) = sheet.borders.get(xf.border) {
                let line = |line: RawLine| {
                    line.map(|(style, color)| Border {
                        style,
                        color: color.and_then(resolve),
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
            CellStyle {
                font_family: font
                    .name
                    .filter(|n| Some(n) != default_font.name.as_ref())
                    .map(|n| FontFamily::named(&n)),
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
                h_align: xf.h_align,
                v_align: xf.v_align,
                wrap: xf.wrap,
                shrink: xf.shrink,
                unlocked: xf.unlocked,
                formula_hidden: xf.formula_hidden,
                indent: xf.indent,
                rotation: xf.rotation,
                borders,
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
                        if let (Some(f), false) = (formats.last_mut(), none)
                            && let Some(c) = bg.or(fg)
                        {
                            f.patch.fill = Some(Some(c));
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

/// The writer format for a conditional format's `patch`: what the patch
/// turns on, colours and draws. Formats in files cannot turn things off.
pub fn dxf_format(patch: &StylePatch) -> XlsxFormat {
    let color = |c: Color| XlsxColor::RGB(c.to_rgb());
    let mut f = XlsxFormat::new();
    if patch.bold == Some(true) {
        f = f.set_bold();
    }
    if patch.italic == Some(true) {
        f = f.set_italic();
    }
    if let Some(kind) = patch.underline.and_then(underline_kind) {
        f = f.set_underline(kind);
    }
    if patch.strikethrough == Some(true) {
        f = f.set_font_strikethrough();
    }
    if let Some(Some(c)) = patch.font_color {
        f = f.set_font_color(color(c));
    }
    if let Some(Some(c)) = patch.fill {
        f = f.set_background_color(color(c));
    }
    if let Some(Some(b)) = patch.left {
        f = f.set_border_left(border_kind(b.style));
        if let Some(c) = b.color {
            f = f.set_border_left_color(color(c));
        }
    }
    if let Some(Some(b)) = patch.right {
        f = f.set_border_right(border_kind(b.style));
        if let Some(c) = b.color {
            f = f.set_border_right_color(color(c));
        }
    }
    if let Some(Some(b)) = patch.top {
        f = f.set_border_top(border_kind(b.style));
        if let Some(c) = b.color {
            f = f.set_border_top_color(color(c));
        }
    }
    if let Some(Some(b)) = patch.bottom {
        f = f.set_border_bottom(border_kind(b.style));
        if let Some(c) = b.color {
            f = f.set_border_bottom_color(color(c));
        }
    }
    f
}

fn underline_kind(underline: Underline) -> Option<FormatUnderline> {
    match underline {
        Underline::None => None,
        Underline::Single => Some(FormatUnderline::Single),
        Underline::Double => Some(FormatUnderline::Double),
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
/// in.
pub fn xlsx_format(code: Option<&str>, style: &CellStyle, base: &XlsxFormat) -> XlsxFormat {
    let color = |c: Color| XlsxColor::RGB(c.to_rgb());
    let mut f = base.clone();
    if let Some(code) = code {
        f = f.set_num_format(code);
    }
    if let Some(family) = style.font_family {
        f = f.set_font_name(family.name());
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
    if let Some(c) = style.font_color {
        f = f.set_font_color(color(c));
    }
    if let Some(c) = style.fill {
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
    };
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
        let calibri = (FontFamily::named("Calibri"), FontSize::from_points(11.));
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
