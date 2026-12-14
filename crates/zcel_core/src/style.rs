//! How a cell looks besides its number format: font family, size,
//! emphasis and colour, fill, alignment (including wrapping, indent,
//! rotation and shrinking) and borders.

use std::sync::{OnceLock, RwLock};

/// A font family by name, such as `Arial`. Names are interned so a style
/// stays small and copyable; a book sees a handful of families at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontFamily(u16);

fn families() -> &'static RwLock<Vec<&'static str>> {
    static FAMILIES: OnceLock<RwLock<Vec<&'static str>>> = OnceLock::new();
    FAMILIES.get_or_init(|| RwLock::new(Vec::new()))
}

impl FontFamily {
    /// The family called `name`, as a file or a menu names it.
    pub fn named(name: &str) -> Self {
        let name = name.trim();
        let found = families()
            .read()
            .expect("the font table is not poisoned")
            .iter()
            .position(|n| *n == name);
        if let Some(index) = found {
            return Self(index as u16);
        }
        let mut table = families().write().expect("the font table is not poisoned");
        // Another thread may have added it since the read.
        let index = match table.iter().position(|n| *n == name) {
            Some(index) => index,
            None => {
                table.push(Box::leak(name.to_owned().into_boxed_str()));
                table.len() - 1
            }
        };
        Self(u16::try_from(index).expect("fewer than 65 536 font families"))
    }

    pub fn name(self) -> &'static str {
        families().read().expect("the font table is not poisoned")[usize::from(self.0)]
    }
}

/// A font size in points, kept to a hundredth of a point as files write
/// sizes such as 10.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontSize(u16);

impl FontSize {
    /// The largest size files allow, in points.
    pub const MAX_POINTS: f32 = 409.5;

    /// A size in points, rounded to a hundredth, at least one point.
    pub fn from_points(points: f32) -> Self {
        Self((points.clamp(1., Self::MAX_POINTS) * 100.).round() as u16)
    }

    pub fn points(self) -> f32 {
        f32::from(self.0) / 100.
    }
}

/// A workbook's default font: the Normal style's, which text whose style
/// names no family or size of its own is in, with the height a row takes
/// in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefaultFont {
    pub family: FontFamily,
    pub size: FontSize,
    /// The height of a row nobody has resized, in points: what Excel makes
    /// of the font on the screen it last saved on, as `defaultRowHeight`
    /// without `customHeight` records it.
    pub row_points: f32,
}

/// How wide a sheet's columns without a width of their own are, as a file
/// says it (`sheetFormatPr`). `width` (`defaultColWidth`) is in characters
/// as a column's own width is stored, padding included, and wins; else
/// `base` (`baseColWidth`) is a number of digits, padded and rounded up to
/// a multiple of eight pixels; with neither, eight digits.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DefaultColWidth {
    pub base: Option<u32>,
    pub width: Option<f32>,
}

impl DefaultFont {
    /// New books' font, Calibri 11, whose rows are 15 points.
    pub fn calibri() -> Self {
        Self {
            family: FontFamily::named("Calibri"),
            size: FontSize::from_points(11.),
            row_points: crate::DEFAULT_ROW_POINTS,
        }
    }

    /// Whether this is new books' font, in family and size.
    pub fn is_calibri_11(&self) -> bool {
        let calibri = Self::calibri();
        self.family == calibri.family && self.size == calibri.size
    }

    /// The family text with `family` of its own is in.
    pub fn family_of(&self, family: Option<FontFamily>) -> FontFamily {
        family.unwrap_or(self.family)
    }

    /// The size text with `size` of its own is in, in points.
    pub fn points_of(&self, size: Option<FontSize>) -> f32 {
        size.unwrap_or(self.size).points()
    }
}

impl Default for DefaultFont {
    fn default() -> Self {
        Self::calibri()
    }
}

/// Text rotation of a cell. Files store angles from -90 to 90 degrees
/// (counter-clockwise positive), or letters stacked one above the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Rotation {
    #[default]
    None,
    /// Text rotated by this many degrees, -90 to 90, never 0.
    Degrees(i16),
    /// Each letter upright, one above the other.
    Stacked,
}

impl Rotation {
    /// A rotation from the number an xlsx file stores: 0 to 90 for
    /// counter-clockwise angles, 91 to 180 for clockwise ones (as 90 plus
    /// the angle), 255 for stacked letters.
    pub fn from_file(value: u32) -> Self {
        match value {
            0 => Self::None,
            1..=90 => Self::Degrees(value as i16),
            91..=180 => Self::Degrees(90 - value as i16),
            255 => Self::Stacked,
            _ => Self::None,
        }
    }

    /// The number an xlsx file stores for this rotation.
    pub fn to_file(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Degrees(d) if d >= 0 => d.clamp(0, 90) as u32,
            Self::Degrees(d) => (90 - d.max(-90)) as u32,
            Self::Stacked => 255,
        }
    }

    /// The angle, -90 to 90, with stacked letters as 270: the way
    /// spreadsheet libraries take rotations.
    pub fn degrees(self) -> i16 {
        match self {
            Self::None => 0,
            Self::Degrees(d) => d,
            Self::Stacked => 270,
        }
    }
}

/// An opaque colour, `0xRRGGBB`, which remembers the theme colour a file
/// named it by, so a save can name it so again. Two colours are equal
/// only when they come from the same place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    rgb: u32,
    /// The theme colour's index and the tint applied to it, in millionths.
    theme: Option<(u8, i32)>,
}

impl Color {
    pub const BLACK: Self = Self {
        rgb: 0x000000,
        theme: None,
    };

    /// A colour from `0xRRGGBB`; higher bits are ignored.
    pub const fn rgb(rgb: u32) -> Self {
        Self {
            rgb: rgb & 0xff_ffff,
            theme: None,
        }
    }

    /// The colour `rgb` that theme colour `index` with `tint` (from -1 to
    /// 1) resolved to.
    pub fn themed(index: u8, tint: f64, rgb: u32) -> Self {
        Self {
            rgb: rgb & 0xff_ffff,
            theme: Some((index, (tint * 1_000_000.).round() as i32)),
        }
    }

    /// The theme colour and tint the colour was named by, if any.
    pub fn theme(self) -> Option<(u8, f64)> {
        self.theme
            .map(|(index, tint)| (index, f64::from(tint) / 1_000_000.))
    }

    /// The colour as `0xRRGGBB`.
    pub const fn to_rgb(self) -> u32 {
        self.rgb
    }

    /// Parses `RRGGBB`, or `AARRGGBB` as spreadsheet files write colours
    /// (the alpha is ignored).
    pub fn from_hex(hex: &str) -> Option<Self> {
        let digits = match hex.len() {
            6 => hex,
            8 => &hex[2..],
            _ => return None,
        };
        u32::from_str_radix(digits, 16).ok().map(Self::rgb)
    }

    /// This colour over `under`, covering `amount` of it (0 to 1).
    pub fn blend(self, under: Self, amount: f32) -> Self {
        let amount = amount.clamp(0., 1.);
        let mix = |shift: u32| {
            let (a, b) = ((self.rgb >> shift) & 0xff, (under.rgb >> shift) & 0xff);
            let c = (a as f32 * amount + b as f32 * (1. - amount)).round() as u32;
            c.min(0xff) << shift
        };
        Self::rgb(mix(16) | mix(8) | mix(0))
    }
}

/// `rgb` lightened (positive `tint`) or darkened (negative), the way
/// spreadsheet themes shade their colours.
pub fn tint_rgb(rgb: u32, tint: f64) -> u32 {
    if tint == 0. {
        return rgb;
    }
    let channel = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.;
    let (r, g, b) = (channel(16), channel(8), channel(0));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.;
    let d = max - min;
    let (h, s) = if d == 0. {
        (0., 0.)
    } else {
        let s = if l > 0.5 {
            d / (2. - max - min)
        } else {
            d / (max + min)
        };
        let h = if max == r {
            (g - b) / d + if g < b { 6. } else { 0. }
        } else if max == g {
            (b - r) / d + 2.
        } else {
            (r - g) / d + 4.
        };
        (h / 6., s)
    };
    let l = if tint < 0. {
        l * (1. + tint)
    } else {
        l * (1. - tint) + tint
    };
    let hue = |p: f64, q: f64, mut t: f64| {
        t = t.rem_euclid(1.);
        if t < 1. / 6. {
            p + (q - p) * 6. * t
        } else if t < 0.5 {
            q
        } else if t < 2. / 3. {
            p + (q - p) * (2. / 3. - t) * 6.
        } else {
            p
        }
    };
    let (r, g, b) = if s == 0. {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1. + s) } else { l + s - l * s };
        let p = 2. * l - q;
        (hue(p, q, h + 1. / 3.), hue(p, q, h), hue(p, q, h - 1. / 3.))
    };
    let byte = |v: f64| (v.clamp(0., 1.) * 255.).round() as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// Where text sits across a cell. General puts text on the left, numbers
/// on the right and booleans and errors in the middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HAlign {
    #[default]
    General,
    Left,
    Center,
    Right,
    /// Lines spread to both edges, and text wraps.
    Justify,
    /// Like [`HAlign::Justify`], with the last line spread too.
    Distributed,
}

/// Where text sits from top to bottom of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VAlign {
    Top,
    Center,
    #[default]
    Bottom,
}

/// How text is underlined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
}

/// The pattern a cell's fill is drawn in: a solid colour, or a pattern of
/// the fill's colour over a background colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FillPattern {
    #[default]
    Solid,
    DarkGray,
    MediumGray,
    LightGray,
    Gray125,
    Gray0625,
    DarkHorizontal,
    DarkVertical,
    DarkDown,
    DarkUp,
    DarkGrid,
    DarkTrellis,
    LightHorizontal,
    LightVertical,
    LightDown,
    LightUp,
    LightGrid,
    LightTrellis,
}

impl FillPattern {
    const ALL: [(Self, &'static str, f32); 18] = [
        (Self::Solid, "solid", 1.),
        (Self::DarkGray, "darkGray", 0.75),
        (Self::MediumGray, "mediumGray", 0.5),
        (Self::LightGray, "lightGray", 0.25),
        (Self::Gray125, "gray125", 0.125),
        (Self::Gray0625, "gray0625", 0.0625),
        (Self::DarkHorizontal, "darkHorizontal", 0.5),
        (Self::DarkVertical, "darkVertical", 0.5),
        (Self::DarkDown, "darkDown", 0.5),
        (Self::DarkUp, "darkUp", 0.5),
        (Self::DarkGrid, "darkGrid", 0.5),
        (Self::DarkTrellis, "darkTrellis", 0.75),
        (Self::LightHorizontal, "lightHorizontal", 0.25),
        (Self::LightVertical, "lightVertical", 0.25),
        (Self::LightDown, "lightDown", 0.25),
        (Self::LightUp, "lightUp", 0.25),
        (Self::LightGrid, "lightGrid", 0.375),
        (Self::LightTrellis, "lightTrellis", 0.5),
    ];

    /// The pattern as xlsx files name it (`solid`, `gray125`, …).
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(p, _, _)| *p == self)
            .map_or("solid", |(_, n, _)| n)
    }

    /// The pattern an xlsx name stands for; `None` for `none` and unknown
    /// names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, n, _)| *n == name)
            .map(|(p, _, _)| *p)
    }

    /// How much of the cell the pattern covers with the fill colour, 0 to
    /// 1, for drawing the pattern as one blended colour.
    pub fn density(self) -> f32 {
        Self::ALL
            .iter()
            .find(|(p, _, _)| *p == self)
            .map_or(1., |(_, _, d)| *d)
    }
}

/// The line kinds spreadsheet files know for borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BorderStyle {
    #[default]
    Thin,
    Medium,
    Thick,
    Double,
    Hair,
    Dotted,
    Dashed,
    DashDot,
    DashDotDot,
    MediumDashed,
    MediumDashDot,
    MediumDashDotDot,
    SlantDashDot,
}

impl BorderStyle {
    const ALL: [(Self, &'static str); 13] = [
        (Self::Thin, "thin"),
        (Self::Medium, "medium"),
        (Self::Thick, "thick"),
        (Self::Double, "double"),
        (Self::Hair, "hair"),
        (Self::Dotted, "dotted"),
        (Self::Dashed, "dashed"),
        (Self::DashDot, "dashDot"),
        (Self::DashDotDot, "dashDotDot"),
        (Self::MediumDashed, "mediumDashed"),
        (Self::MediumDashDot, "mediumDashDot"),
        (Self::MediumDashDotDot, "mediumDashDotDot"),
        (Self::SlantDashDot, "slantDashDot"),
    ];

    /// The style as xlsx files name it (`thin`, `mediumDashed`, …).
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("thin", |(_, n)| n)
    }

    /// The style an xlsx name stands for; `None` for `none` and unknown names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(s, _)| *s)
    }

    /// How many pixels wide the line draws.
    pub fn width(self) -> f32 {
        match self {
            Self::Thick | Self::Double => 3.,
            Self::Medium | Self::MediumDashed | Self::MediumDashDot | Self::MediumDashDotDot => 2.,
            _ => 1.,
        }
    }
}

/// One side's border line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Border {
    pub style: BorderStyle,
    /// `None` is automatic: black.
    pub color: Option<Color>,
}

impl Border {
    /// A thin automatic-coloured line.
    pub const fn thin() -> Self {
        Self {
            style: BorderStyle::Thin,
            color: None,
        }
    }
}

/// Which side of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];
}

/// A line across a cell from corner to corner: `down` from the top left,
/// `up` from the bottom left, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Diagonal {
    pub border: Border,
    pub up: bool,
    pub down: bool,
}

/// The border on each side of a cell, if any, and across it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Borders {
    pub left: Option<Border>,
    pub right: Option<Border>,
    pub top: Option<Border>,
    pub bottom: Option<Border>,
    pub diagonal: Option<Diagonal>,
}

impl Borders {
    pub fn get(&self, side: Side) -> Option<Border> {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
            Side::Top => self.top,
            Side::Bottom => self.bottom,
        }
    }

    pub fn set(&mut self, side: Side, border: Option<Border>) {
        match side {
            Side::Left => self.left = border,
            Side::Right => self.right = border,
            Side::Top => self.top = border,
            Side::Bottom => self.bottom = border,
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Everything about how a cell looks except its number format. The default
/// is plain text in the default colour, no fill, general alignment and no
/// borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CellStyle {
    /// `None` is the book's default font (see [`DefaultFont`]; Calibri in
    /// new books).
    pub font_family: Option<FontFamily>,
    /// `None` is the default font's size (11 points in new books).
    pub font_size: Option<FontSize>,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strikethrough: bool,
    /// `None` is the default text colour.
    pub font_color: Option<Color>,
    /// The fill's colour: the whole cell for a solid fill, the pattern's
    /// lines or dots otherwise. `None` is no fill.
    pub fill: Option<Color>,
    pub fill_pattern: FillPattern,
    /// The colour behind a patterned fill; `None` is white.
    pub fill_background: Option<Color>,
    pub h_align: HAlign,
    pub v_align: VAlign,
    /// Long text wraps onto more lines inside the cell instead of running
    /// on over its neighbours.
    pub wrap: bool,
    /// Text is shrunk to fit the cell's width.
    pub shrink: bool,
    /// The cell may be edited while its sheet is protected (Excel's
    /// "locked" box unticked). Nothing enforces protection yet; the flag
    /// is kept for the file.
    pub unlocked: bool,
    /// The cell's formula is hidden while its sheet is protected.
    pub formula_hidden: bool,
    /// How many steps the text is indented from the side it is aligned to.
    pub indent: u8,
    pub rotation: Rotation,
    pub borders: Borders,
}

impl CellStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Whether long text wraps inside the cell: when told to, and for the
    /// alignments that spread text over lines.
    pub fn wraps(&self) -> bool {
        self.wrap || matches!(self.h_align, HAlign::Justify | HAlign::Distributed)
    }

    /// The one colour the cell is painted: the fill, or for a pattern the
    /// fill blended into the background as densely as the pattern is.
    pub fn shown_fill(&self) -> Option<Color> {
        let fill = self.fill?;
        Some(match self.fill_pattern {
            FillPattern::Solid => fill,
            pattern => fill.blend(
                self.fill_background.unwrap_or(Color::rgb(0xFFFFFF)),
                pattern.density(),
            ),
        })
    }
}

/// A change to some attributes of cell styles, applied over a range: every
/// `Some` field replaces that attribute, `None` fields leave it alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct StylePatch {
    pub font_family: Option<Option<FontFamily>>,
    pub font_size: Option<Option<FontSize>>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<Underline>,
    pub strikethrough: Option<bool>,
    pub font_color: Option<Option<Color>>,
    /// A fill colour on its own makes a solid fill; with `fill_pattern`
    /// and `fill_background` it is the pattern's colour.
    pub fill: Option<Option<Color>>,
    pub fill_pattern: Option<FillPattern>,
    pub fill_background: Option<Option<Color>>,
    pub h_align: Option<HAlign>,
    pub v_align: Option<VAlign>,
    pub wrap: Option<bool>,
    pub shrink: Option<bool>,
    pub unlocked: Option<bool>,
    pub formula_hidden: Option<bool>,
    pub indent: Option<u8>,
    pub rotation: Option<Rotation>,
    pub left: Option<Option<Border>>,
    pub right: Option<Option<Border>>,
    pub top: Option<Option<Border>>,
    pub bottom: Option<Option<Border>>,
    pub diagonal: Option<Option<Diagonal>>,
}

impl StylePatch {
    /// A patch that sets every attribute to `style`'s.
    pub fn from_style(style: CellStyle) -> Self {
        Self {
            font_family: Some(style.font_family),
            font_size: Some(style.font_size),
            bold: Some(style.bold),
            italic: Some(style.italic),
            underline: Some(style.underline),
            strikethrough: Some(style.strikethrough),
            font_color: Some(style.font_color),
            fill: Some(style.fill),
            fill_pattern: Some(style.fill_pattern),
            fill_background: Some(style.fill_background),
            h_align: Some(style.h_align),
            v_align: Some(style.v_align),
            wrap: Some(style.wrap),
            shrink: Some(style.shrink),
            unlocked: Some(style.unlocked),
            formula_hidden: Some(style.formula_hidden),
            indent: Some(style.indent),
            rotation: Some(style.rotation),
            left: Some(style.borders.left),
            right: Some(style.borders.right),
            top: Some(style.borders.top),
            bottom: Some(style.borders.bottom),
            diagonal: Some(style.borders.diagonal),
        }
    }

    /// A patch that resets every attribute to the default.
    pub fn clear() -> Self {
        Self::from_style(CellStyle::default())
    }

    /// A patch that sets the borders on every side (`None` removes them).
    pub fn borders(border: Option<Border>) -> Self {
        Self::default().with_border(&Side::ALL, border)
    }

    /// This patch, also setting the borders on `sides`.
    pub fn with_border(mut self, sides: &[Side], border: Option<Border>) -> Self {
        for side in sides {
            *self.side_mut(*side) = Some(border);
        }
        self
    }

    fn side_mut(&mut self, side: Side) -> &mut Option<Option<Border>> {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Top => &mut self.top,
            Side::Bottom => &mut self.bottom,
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Applies the attributes this patch sets to `style`.
    pub fn apply(&self, style: &mut CellStyle) {
        fn set<T: Copy>(to: &mut T, from: Option<T>) {
            if let Some(v) = from {
                *to = v;
            }
        }
        set(&mut style.font_family, self.font_family);
        set(&mut style.font_size, self.font_size);
        set(&mut style.bold, self.bold);
        set(&mut style.italic, self.italic);
        set(&mut style.underline, self.underline);
        set(&mut style.strikethrough, self.strikethrough);
        set(&mut style.font_color, self.font_color);
        if let Some(fill) = self.fill {
            style.fill = fill;
            style.fill_pattern = self.fill_pattern.unwrap_or_default();
            style.fill_background = self.fill_background.unwrap_or_default();
        } else {
            set(&mut style.fill_pattern, self.fill_pattern);
            set(&mut style.fill_background, self.fill_background);
        }
        set(&mut style.h_align, self.h_align);
        set(&mut style.v_align, self.v_align);
        set(&mut style.wrap, self.wrap);
        set(&mut style.shrink, self.shrink);
        set(&mut style.unlocked, self.unlocked);
        set(&mut style.formula_hidden, self.formula_hidden);
        set(&mut style.indent, self.indent);
        set(&mut style.rotation, self.rotation);
        set(&mut style.borders.left, self.left);
        set(&mut style.borders.right, self.right);
        set(&mut style.borders.top, self.top);
        set(&mut style.borders.bottom, self.bottom);
        set(&mut style.borders.diagonal, self.diagonal);
    }

    /// Forgets the attributes `newer` sets, which hide this patch's.
    pub(crate) fn hide(&mut self, newer: &Self) {
        fn unset<T>(own: &mut Option<T>, newer: &Option<T>) {
            if newer.is_some() {
                *own = None;
            }
        }
        unset(&mut self.font_family, &newer.font_family);
        unset(&mut self.font_size, &newer.font_size);
        unset(&mut self.bold, &newer.bold);
        unset(&mut self.italic, &newer.italic);
        unset(&mut self.underline, &newer.underline);
        unset(&mut self.strikethrough, &newer.strikethrough);
        unset(&mut self.font_color, &newer.font_color);
        unset(&mut self.fill, &newer.fill);
        unset(&mut self.fill_pattern, &newer.fill_pattern);
        unset(&mut self.fill_background, &newer.fill_background);
        unset(&mut self.h_align, &newer.h_align);
        unset(&mut self.v_align, &newer.v_align);
        unset(&mut self.wrap, &newer.wrap);
        unset(&mut self.shrink, &newer.shrink);
        unset(&mut self.unlocked, &newer.unlocked);
        unset(&mut self.formula_hidden, &newer.formula_hidden);
        unset(&mut self.indent, &newer.indent);
        unset(&mut self.rotation, &newer.rotation);
        unset(&mut self.left, &newer.left);
        unset(&mut self.right, &newer.right);
        unset(&mut self.top, &newer.top);
        unset(&mut self.bottom, &newer.bottom);
        unset(&mut self.diagonal, &newer.diagonal);
    }
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn patterns_blend_into_one_colour() {
        let mut style = CellStyle {
            fill: Some(Color::BLACK),
            fill_pattern: FillPattern::Gray125,
            ..CellStyle::default()
        };
        assert_eq!(
            style.shown_fill(),
            Some(Color::rgb(0xDFDFDF)),
            "an eighth black on white"
        );
        style.fill_background = Some(Color::rgb(0x0000FF));
        assert_eq!(style.shown_fill(), Some(Color::rgb(0x0000DF)));
        style.fill_pattern = FillPattern::Solid;
        assert_eq!(style.shown_fill(), Some(Color::BLACK));
        assert_eq!(
            FillPattern::from_name("gray125"),
            Some(FillPattern::Gray125)
        );
        assert_eq!(FillPattern::from_name("none"), None);
        assert_eq!(FillPattern::LightUp.name(), "lightUp");
    }

    #[test]
    fn a_colour_patch_makes_a_solid_fill() {
        let mut style = CellStyle {
            fill: Some(Color::BLACK),
            fill_pattern: FillPattern::Gray125,
            fill_background: Some(Color::rgb(0x0000FF)),
            ..CellStyle::default()
        };
        StylePatch {
            fill: Some(Some(Color::rgb(0xFFFF00))),
            ..StylePatch::default()
        }
        .apply(&mut style);
        assert_eq!(style.fill_pattern, FillPattern::Solid);
        assert_eq!(style.fill_background, None);
        // A patch that only changes the pattern keeps the colour.
        StylePatch {
            fill_pattern: Some(FillPattern::DarkGray),
            ..StylePatch::default()
        }
        .apply(&mut style);
        assert_eq!(
            (style.fill, style.fill_pattern),
            (Some(Color::rgb(0xFFFF00)), FillPattern::DarkGray)
        );
    }

    #[test]
    fn spread_alignments_wrap() {
        let mut style = CellStyle::default();
        assert!(!style.wraps());
        style.h_align = HAlign::Justify;
        assert!(style.wraps());
        style.h_align = HAlign::Distributed;
        assert!(style.wraps());
        style.h_align = HAlign::Right;
        style.wrap = true;
        assert!(style.wraps());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_remember_the_theme_they_came_from() {
        let plain = Color::rgb(0x4472C4);
        let themed = Color::themed(4, -0.249977, 0x4472C4);
        assert_eq!(plain.to_rgb(), themed.to_rgb());
        assert_ne!(plain, themed, "where a colour came from is part of it");
        assert_eq!(plain.theme(), None);
        let (index, tint) = themed.theme().unwrap();
        assert_eq!(index, 4);
        assert!((tint + 0.249977).abs() < 1e-6);
        assert_eq!(
            Color::themed(1, 0., 0xFFFFFF)
                .blend(Color::BLACK, 1.)
                .theme(),
            None
        );
        assert_eq!(Color::from_hex("FF4472C4"), Some(plain));
    }

    #[test]
    fn colors_parse_from_files() {
        assert_eq!(Color::from_hex("FFFF0000"), Some(Color::rgb(0xff0000)));
        assert_eq!(Color::from_hex("00b050"), Some(Color::rgb(0x00b050)));
        assert_eq!(Color::from_hex("red"), None);
        assert_eq!(Color::rgb(0x12_345678).to_rgb(), 0x345678);
    }

    #[test]
    fn border_names_round_trip() {
        for (style, name) in BorderStyle::ALL {
            assert_eq!(style.name(), name);
            assert_eq!(BorderStyle::from_name(name), Some(style));
        }
        assert_eq!(BorderStyle::from_name("none"), None);
    }

    #[test]
    fn patches_set_only_what_they_name() {
        let mut style = CellStyle {
            italic: true,
            fill: Some(Color::rgb(0xffff00)),
            ..CellStyle::default()
        };
        let bold = StylePatch {
            bold: Some(true),
            fill: Some(None),
            ..StylePatch::default()
        };
        bold.apply(&mut style);
        assert!(style.bold && style.italic);
        assert_eq!(style.fill, None);

        StylePatch::borders(Some(Border::thin())).apply(&mut style);
        assert_eq!(style.borders.get(Side::Top), Some(Border::thin()));
        StylePatch::clear().apply(&mut style);
        assert!(style.is_default());

        let mut older = StylePatch {
            italic: Some(true),
            ..bold
        };
        older.hide(&bold);
        assert_eq!(
            older,
            StylePatch {
                italic: Some(true),
                ..StylePatch::default()
            }
        );
        older.hide(&StylePatch::clear());
        assert!(older.is_empty());

        let mut style = CellStyle::default();
        StylePatch {
            wrap: Some(true),
            indent: Some(2),
            rotation: Some(Rotation::Degrees(-45)),
            ..StylePatch::default()
        }
        .apply(&mut style);
        assert!(style.wrap && !style.shrink);
        assert_eq!((style.indent, style.rotation), (2, Rotation::Degrees(-45)));
    }

    #[test]
    fn font_families_are_interned_and_sizes_kept_to_a_hundredth() {
        let arial = FontFamily::named("Arial");
        assert_eq!(FontFamily::named(" Arial "), arial);
        assert_eq!(arial.name(), "Arial");
        assert_ne!(FontFamily::named("arial"), arial, "names are exact");
        assert_eq!(FontSize::from_points(10.5).points(), 10.5);
        assert_eq!(FontSize::from_points(11.004).points(), 11.);
        assert_eq!(FontSize::from_points(0.).points(), 1.);
        assert_eq!(FontSize::from_points(1000.).points(), FontSize::MAX_POINTS);
        assert!(FontSize::from_points(9.) < FontSize::from_points(14.));

        let mut style = CellStyle::default();
        StylePatch {
            font_family: Some(Some(arial)),
            font_size: Some(Some(FontSize::from_points(14.))),
            ..StylePatch::default()
        }
        .apply(&mut style);
        assert_eq!(style.font_family, Some(arial));
        assert_eq!(style.font_size.map(FontSize::points), Some(14.));
        StylePatch::clear().apply(&mut style);
        assert!(style.is_default());
    }

    #[test]
    fn rotations_round_trip_through_the_file_numbers() {
        for (value, rotation) in [
            (0, Rotation::None),
            (45, Rotation::Degrees(45)),
            (90, Rotation::Degrees(90)),
            (135, Rotation::Degrees(-45)),
            (180, Rotation::Degrees(-90)),
            (255, Rotation::Stacked),
        ] {
            assert_eq!(Rotation::from_file(value), rotation, "{value}");
            assert_eq!(rotation.to_file(), value, "{rotation:?}");
        }
        assert_eq!(Rotation::from_file(200), Rotation::None, "out of range");
        assert_eq!(Rotation::Degrees(-45).degrees(), -45);
        assert_eq!(Rotation::Stacked.degrees(), 270);
    }
}
