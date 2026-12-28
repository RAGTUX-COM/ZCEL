//! How a cell looks besides its number format: font family, size,
//! emphasis and colour, fill, alignment (including wrapping, indent,
//! rotation and shrinking) and borders; and what a file says of a cell's
//! format besides its look: the named style it is in and whether it is a
//! checkbox.

use std::sync::{OnceLock, RwLock};

/// Which of a theme's two fonts a font follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeFont {
    /// The heading font (`scheme="major"`).
    Major,
    /// The body font (`scheme="minor"`), which the Normal style is in.
    Minor,
}

/// A font family by name, such as `Arial`, which remembers the theme
/// font a file named it by, as a [`Color`] remembers its theme colour:
/// the body font and a font of the same name set by hand are two
/// families, and only the first changes with the theme. Names are
/// interned so a style stays small and copyable; a book sees a handful
/// of families at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontFamily(u16);

type FamilyTable = RwLock<Vec<(&'static str, Option<ThemeFont>)>>;

fn families() -> &'static FamilyTable {
    static FAMILIES: OnceLock<FamilyTable> = OnceLock::new();
    FAMILIES.get_or_init(|| RwLock::new(Vec::new()))
}

impl FontFamily {
    /// The family called `name`, as a menu names it or a file that does
    /// not name it by the theme.
    pub fn named(name: &str) -> Self {
        Self::of(name, None)
    }

    /// The family called `name` that is the theme's font `which`.
    pub fn themed(which: ThemeFont, name: &str) -> Self {
        Self::of(name, Some(which))
    }

    fn of(name: &str, theme: Option<ThemeFont>) -> Self {
        let name = name.trim();
        let is = |known: &(&'static str, Option<ThemeFont>)| known.0 == name && known.1 == theme;
        let found = families()
            .read()
            .expect("the font table is not poisoned")
            .iter()
            .position(is);
        if let Some(index) = found {
            return Self(index as u16);
        }
        let mut table = families().write().expect("the font table is not poisoned");
        // Another thread may have added it since the read.
        let index = match table.iter().position(is) {
            Some(index) => index,
            None => {
                table.push((Box::leak(name.to_owned().into_boxed_str()), theme));
                table.len() - 1
            }
        };
        Self(u16::try_from(index).expect("fewer than 65 536 font families"))
    }

    pub fn name(self) -> &'static str {
        families().read().expect("the font table is not poisoned")[usize::from(self.0)].0
    }

    /// The theme font the family was named by, if any.
    pub fn theme(self) -> Option<ThemeFont> {
        families().read().expect("the font table is not poisoned")[usize::from(self.0)].1
    }

    /// Whether this is the family `other` in name: the same letters,
    /// whether or not either follows the theme.
    pub fn same_name(self, other: Self) -> bool {
        self == other || self.name() == other.name()
    }
}

/// A named cell style, such as `Good`, `Heading 1` or one the user made,
/// by its name. A cell in the Normal style names none. Names are interned
/// as font families are; what a style looks like is in the file the book
/// came from, and each cell in it carries that look as its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StyleName(u16);

fn style_names() -> &'static RwLock<Vec<&'static str>> {
    static NAMES: OnceLock<RwLock<Vec<&'static str>>> = OnceLock::new();
    NAMES.get_or_init(|| RwLock::new(Vec::new()))
}

impl StyleName {
    /// The style called `name`, as a file's `cellStyles` names it.
    pub fn named(name: &str) -> Self {
        let found = style_names()
            .read()
            .expect("the style table is not poisoned")
            .iter()
            .position(|n| *n == name);
        if let Some(index) = found {
            return Self(index as u16);
        }
        let mut table = style_names()
            .write()
            .expect("the style table is not poisoned");
        // Another thread may have added it since the read.
        let index = match table.iter().position(|n| *n == name) {
            Some(index) => index,
            None => {
                table.push(Box::leak(name.to_owned().into_boxed_str()));
                table.len() - 1
            }
        };
        Self(u16::try_from(index).expect("fewer than 65 536 style names"))
    }

    pub fn name(self) -> &'static str {
        style_names()
            .read()
            .expect("the style table is not poisoned")[usize::from(self.0)]
    }
}

/// How a gradient runs across a cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientKind {
    /// Along a line at this many degrees, clockwise from left to right
    /// (90 runs from top to bottom), in a cell taken as square: at 45
    /// degrees the colours run from corner to corner whatever the cell's
    /// shape.
    Linear { degree: f64 },
    /// From an inner rectangle (the first stop) out to the cell's edges
    /// (the last). The rectangle's sides are fractions of the cell's
    /// width from its left edge and of its height from its top: all 0.5
    /// is the centre, all 0 the top left corner.
    Path {
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
    },
}

/// A gradient: its direction and the colours along it, each at a
/// position from 0 to 1, in rising order as files write them.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    pub stops: Vec<(f64, Color)>,
}

/// A rectangle of a cell a gradient paints, in the units the cell was
/// measured in from its top left corner: `from` at its left edge running
/// to `to` at its right, or from its top to its bottom when `down`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientBand {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub from: Color,
    pub to: Color,
    pub down: bool,
}

impl Gradient {
    /// The colour at `t` along the gradient, 0 to 1.
    pub fn color_at(&self, t: f64) -> Color {
        let Some(&(first_at, first)) = self.stops.first() else {
            return Color::rgb(0xFFFFFF);
        };
        if t <= first_at {
            return first;
        }
        for pair in self.stops.windows(2) {
            let ((a_at, a), (b_at, b)) = (pair[0], pair[1]);
            if t <= b_at {
                let span = b_at - a_at;
                let amount = if span > 0. { (t - a_at) / span } else { 1. };
                return b.blend(a, amount as f32);
            }
        }
        self.stops.last().map_or(first, |s| s.1)
    }

    /// How far along the gradient a point of the cell is, 0 to 1: `u` is
    /// the fraction of the cell's width it is from the left edge and `v`
    /// of its height from the top. Measured from Excel's drawing.
    pub fn position(&self, u: f64, v: f64) -> f64 {
        match self.kind {
            GradientKind::Linear { degree } => {
                let (sin, cos) = degree.to_radians().sin_cos();
                let span = cos.abs() + sin.abs();
                (((u - 0.5) * cos + (v - 0.5) * sin) / span + 0.5).clamp(0., 1.)
            }
            GradientKind::Path {
                left,
                right,
                top,
                bottom,
            } => {
                // How far outside the inner rectangle's span `at` is,
                // as a fraction of the way to the cell's edge.
                let outside = |at: f64, a: f64, b: f64| {
                    let (low, high) = (a.min(b).clamp(0., 1.), a.max(b).clamp(0., 1.));
                    if at < low {
                        (low - at) / low
                    } else if at > high {
                        (at - high) / (1. - high)
                    } else {
                        0.
                    }
                };
                outside(u, left, right)
                    .max(outside(v, top, bottom))
                    .clamp(0., 1.)
            }
        }
    }

    /// The rectangles to paint, in order, to draw the gradient over a cell
    /// `width` by `height`. Gradients across or down the cell are exact;
    /// slanted ones are painted in rows a unit high, and those from a
    /// rectangle in frames a unit wide, fewer for a large cell.
    pub fn bands(&self, width: f32, height: f32) -> Vec<GradientBand> {
        /// The most rows or frames a cell is painted in.
        const MOST: f32 = 128.;
        if width <= 0. || height <= 0. || self.stops.is_empty() {
            return Vec::new();
        }
        // A row of the cell from `y`, `tall` high, along which the
        // position runs evenly from `t0` at the left to `t1` at the
        // right: cut where a stop falls, each piece a plain run of colour.
        let row = |out: &mut Vec<GradientBand>, y: f32, tall: f32, t0: f64, t1: f64| {
            let mut cuts = vec![0., 1.];
            if t1 != t0 {
                for (at, _) in &self.stops {
                    let u = (at - t0) / (t1 - t0);
                    if u > 0. && u < 1. {
                        cuts.push(u);
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for pair in cuts.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if b <= a {
                    continue;
                }
                // Just inside each end, so a stop shared by two pieces
                // gives each the colour on its own side.
                let inside = (b - a) * 1e-6;
                out.push(GradientBand {
                    x: a as f32 * width,
                    y,
                    width: (b - a) as f32 * width,
                    height: tall,
                    from: self.color_at(t0 + (t1 - t0) * (a + inside)),
                    to: self.color_at(t0 + (t1 - t0) * (b - inside)),
                    down: false,
                });
            }
        };
        let mut out = Vec::new();
        match self.kind {
            GradientKind::Linear { degree } => {
                let (sin, cos) = degree.to_radians().sin_cos();
                if sin.abs() < 1e-9 {
                    row(
                        &mut out,
                        0.,
                        height,
                        self.position(0., 0.5),
                        self.position(1., 0.5),
                    );
                } else if cos.abs() < 1e-9 {
                    // Down the cell: the same cuts, turned.
                    let mut turned = Vec::new();
                    row(
                        &mut turned,
                        0.,
                        1.,
                        self.position(0.5, 0.),
                        self.position(0.5, 1.),
                    );
                    out.extend(turned.into_iter().map(|b| GradientBand {
                        x: 0.,
                        y: b.x / width * height,
                        width,
                        height: b.width / width * height,
                        down: true,
                        ..b
                    }));
                } else {
                    let rows = height.ceil().clamp(1., MOST);
                    let tall = height / rows;
                    for i in 0..rows as u32 {
                        let y = i as f32 * tall;
                        let v = f64::from((y + tall / 2.) / height);
                        row(
                            &mut out,
                            y,
                            tall,
                            self.position(0., v),
                            self.position(1., v),
                        );
                    }
                }
            }
            GradientKind::Path {
                left,
                right,
                top,
                bottom,
            } => {
                let (l, r) = (left.min(right).clamp(0., 1.), left.max(right).clamp(0., 1.));
                let (t, b) = (top.min(bottom).clamp(0., 1.), top.max(bottom).clamp(0., 1.));
                let (w, h) = (f64::from(width), f64::from(height));
                let widest = (l * w).max((1. - r) * w).max(t * h).max((1. - b) * h);
                let frames = (widest.ceil() as f32).clamp(1., MOST) as u32;
                // From the cell's edges inwards, each frame over the last.
                for i in (0..=frames).rev() {
                    let at = f64::from(i) / f64::from(frames);
                    let (x0, x1) = (l * (1. - at), r + (1. - r) * at);
                    let (y0, y1) = (t * (1. - at), b + (1. - b) * at);
                    let color = self.color_at(at);
                    out.push(GradientBand {
                        x: (x0 * w) as f32,
                        y: (y0 * h) as f32,
                        width: ((x1 - x0) * w) as f32,
                        height: ((y1 - y0) * h) as f32,
                        from: color,
                        to: color,
                        down: false,
                    });
                }
            }
        }
        out
    }
}

/// A cell's gradient fill. Gradients are interned as font families are, so
/// a style stays small and copyable; a book sees a handful at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GradientFill(u16);

fn gradients() -> &'static RwLock<Vec<&'static Gradient>> {
    static GRADIENTS: OnceLock<RwLock<Vec<&'static Gradient>>> = OnceLock::new();
    GRADIENTS.get_or_init(|| RwLock::new(Vec::new()))
}

impl GradientFill {
    /// The fill that is `gradient`.
    pub fn of(gradient: &Gradient) -> Self {
        let found = gradients()
            .read()
            .expect("the gradient table is not poisoned")
            .iter()
            .position(|g| *g == gradient);
        if let Some(index) = found {
            return Self(index as u16);
        }
        let mut table = gradients()
            .write()
            .expect("the gradient table is not poisoned");
        // Another thread may have added it since the read.
        let index = match table.iter().position(|g| *g == gradient) {
            Some(index) => index,
            None => {
                table.push(Box::leak(Box::new(gradient.clone())));
                table.len() - 1
            }
        };
        Self(u16::try_from(index).expect("fewer than 65 536 gradients"))
    }

    pub fn gradient(self) -> &'static Gradient {
        gradients()
            .read()
            .expect("the gradient table is not poisoned")[usize::from(self.0)]
    }
}

/// A font size in points, kept to a hundredth of a point as files write
/// sizes such as 10.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontSize(u16);

impl FontSize {
    /// The largest size files allow, in points.
    pub const MAX_POINTS: f32 = 409.5;

    /// A size in points, rounded to a hundredth, at least one point, as
    /// what is no number at all becomes.
    pub fn from_points(points: f32) -> Self {
        let points = if points.is_nan() { 1. } else { points };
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
    /// New books' font, Calibri 11 as the theme's body font, whose rows
    /// are 15 points.
    pub fn calibri() -> Self {
        Self {
            family: FontFamily::themed(ThemeFont::Minor, "Calibri"),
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
    /// Center Across Selection: the text is centred over this cell and
    /// the empty cells after it in the row that have the same alignment.
    CenterAcross,
    /// The cell's text is repeated to fill the cell's width.
    Fill,
}

/// Which way a cell's text reads: by its content (Excel's Context), or
/// set one way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ReadingOrder {
    #[default]
    Context,
    LeftToRight,
    RightToLeft,
}

/// Whether a cell's text is raised or lowered and drawn smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Script {
    #[default]
    None,
    Superscript,
    Subscript,
}

/// Where text sits from top to bottom of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VAlign {
    Top,
    Center,
    #[default]
    Bottom,
}

/// How text is underlined. The accounting underlines sit lower, clear of
/// the letters' descenders, and run the width of the cell under text
/// (under the figures alone for a number).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    SingleAccounting,
    DoubleAccounting,
}

impl Underline {
    /// Whether two lines are drawn.
    pub fn is_double(self) -> bool {
        matches!(self, Self::Double | Self::DoubleAccounting)
    }

    /// Whether this is one of the accounting underlines.
    pub fn is_accounting(self) -> bool {
        matches!(self, Self::SingleAccounting | Self::DoubleAccounting)
    }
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
    /// A gradient fill, which a cell has instead of a colour or pattern.
    pub gradient: Option<GradientFill>,
    /// The whole cell's text raised or lowered.
    pub script: Script,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub reading_order: ReadingOrder,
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
    /// The named style the cell is in; `None` is Normal. The look above
    /// is the cell's own whatever the style, as files store it.
    pub named_style: Option<StyleName>,
    /// The cell is a checkbox (Insert > Checkbox): TRUE shows as a ticked
    /// box and FALSE or nothing as an empty one.
    pub checkbox: bool,
    /// Room before the text for what is drawn there, in pixels: the
    /// button that collapses a PivotTable's item. Only a cell as it is
    /// shown has any; no file says so.
    pub lead: u8,
}

impl CellStyle {
    /// Changes every colour of the style but its gradient's to what
    /// `change` makes of it: the text's, the fill's two and the lines'.
    pub fn map_colors(&mut self, change: &mut dyn FnMut(Color) -> Color) {
        let colors = [
            &mut self.font_color,
            &mut self.fill,
            &mut self.fill_background,
        ];
        for color in colors {
            *color = color.map(&mut *change);
        }
        let b = &mut self.borders;
        for border in [&mut b.left, &mut b.right, &mut b.top, &mut b.bottom]
            .into_iter()
            .flatten()
        {
            border.color = border.color.map(&mut *change);
        }
        if let Some(diagonal) = &mut b.diagonal {
            diagonal.border.color = diagonal.border.color.map(&mut *change);
        }
    }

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
    /// A gradient replaces a fill colour and pattern, and a fill colour
    /// a gradient.
    pub gradient: Option<Option<GradientFill>>,
    pub script: Option<Script>,
    pub h_align: Option<HAlign>,
    pub v_align: Option<VAlign>,
    pub reading_order: Option<ReadingOrder>,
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
    pub named_style: Option<Option<StyleName>>,
    pub checkbox: Option<bool>,
}

impl StylePatch {
    /// Changes every colour the patch sets, but a gradient's, to what
    /// `change` makes of it.
    pub fn map_colors(&mut self, change: &mut dyn FnMut(Color) -> Color) {
        let colors = [
            &mut self.font_color,
            &mut self.fill,
            &mut self.fill_background,
        ];
        for color in colors.into_iter().flatten() {
            *color = color.map(&mut *change);
        }
        let sides = [
            &mut self.left,
            &mut self.right,
            &mut self.top,
            &mut self.bottom,
        ];
        for border in sides.into_iter().flatten().flatten() {
            border.color = border.color.map(&mut *change);
        }
        if let Some(Some(diagonal)) = &mut self.diagonal {
            diagonal.border.color = diagonal.border.color.map(&mut *change);
        }
    }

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
            gradient: Some(style.gradient),
            script: Some(style.script),
            h_align: Some(style.h_align),
            v_align: Some(style.v_align),
            reading_order: Some(style.reading_order),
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
            named_style: Some(style.named_style),
            checkbox: Some(style.checkbox),
        }
    }

    /// A patch that resets every attribute to the default.
    pub fn clear() -> Self {
        Self::from_style(CellStyle::default())
    }

    /// This patch, leaving every border as it is.
    pub fn without_borders(mut self) -> Self {
        (self.left, self.right, self.top, self.bottom) = (None, None, None, None);
        self.diagonal = None;
        self
    }

    /// What this patch does to the borders, and nothing else.
    pub fn borders_alone(self) -> Self {
        Self {
            left: self.left,
            right: self.right,
            top: self.top,
            bottom: self.bottom,
            diagonal: self.diagonal,
            ..Self::default()
        }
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

    /// This patch with what `changes` sets in place of its own: what it
    /// does not set stays as this patch has it, set or not.
    #[must_use]
    pub fn changed_by(self, changes: &Self) -> Self {
        Self {
            font_family: changes.font_family.or(self.font_family),
            font_size: changes.font_size.or(self.font_size),
            bold: changes.bold.or(self.bold),
            italic: changes.italic.or(self.italic),
            underline: changes.underline.or(self.underline),
            strikethrough: changes.strikethrough.or(self.strikethrough),
            font_color: changes.font_color.or(self.font_color),
            fill: changes.fill.or(self.fill),
            fill_pattern: changes.fill_pattern.or(self.fill_pattern),
            fill_background: changes.fill_background.or(self.fill_background),
            gradient: changes.gradient.or(self.gradient),
            script: changes.script.or(self.script),
            h_align: changes.h_align.or(self.h_align),
            v_align: changes.v_align.or(self.v_align),
            reading_order: changes.reading_order.or(self.reading_order),
            wrap: changes.wrap.or(self.wrap),
            shrink: changes.shrink.or(self.shrink),
            unlocked: changes.unlocked.or(self.unlocked),
            formula_hidden: changes.formula_hidden.or(self.formula_hidden),
            indent: changes.indent.or(self.indent),
            rotation: changes.rotation.or(self.rotation),
            left: changes.left.or(self.left),
            right: changes.right.or(self.right),
            top: changes.top.or(self.top),
            bottom: changes.bottom.or(self.bottom),
            diagonal: changes.diagonal.or(self.diagonal),
            named_style: changes.named_style.or(self.named_style),
            checkbox: changes.checkbox.or(self.checkbox),
        }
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
            // A colour takes a gradient's place, unless the patch sets one.
            style.gradient = None;
        } else {
            set(&mut style.fill_pattern, self.fill_pattern);
            set(&mut style.fill_background, self.fill_background);
        }
        set(&mut style.gradient, self.gradient);
        set(&mut style.script, self.script);
        set(&mut style.h_align, self.h_align);
        set(&mut style.v_align, self.v_align);
        set(&mut style.reading_order, self.reading_order);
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
        set(&mut style.named_style, self.named_style);
        set(&mut style.checkbox, self.checkbox);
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
        unset(&mut self.gradient, &newer.gradient);
        unset(&mut self.script, &newer.script);
        unset(&mut self.h_align, &newer.h_align);
        unset(&mut self.v_align, &newer.v_align);
        unset(&mut self.reading_order, &newer.reading_order);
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
        unset(&mut self.named_style, &newer.named_style);
        unset(&mut self.checkbox, &newer.checkbox);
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
mod gradient_tests {
    use super::*;

    fn grey(g: &Gradient, u: f64, v: f64) -> u32 {
        g.color_at(g.position(u, v)).to_rgb() & 0xff
    }

    fn black_to_white(kind: GradientKind) -> Gradient {
        Gradient {
            kind,
            stops: vec![(0., Color::BLACK), (1., Color::rgb(0xFFFFFF))],
        }
    }

    /// The greys Excel 365 draws at points of a cell 529 by 140 pixels
    /// filled from black to white, read from pictures of the cell.
    #[test]
    fn positions_are_where_excel_draws_them() {
        let near = |got: u32, want: u32| got.abs_diff(want) <= 2;
        let linear = |degree| black_to_white(GradientKind::Linear { degree });
        for (degree, u, v, want) in [
            (90., 0.5, 0.25, 64),
            (90., 0.125, 0.75, 192),
            (180., 0.25, 0.5, 191),
            (270., 0.5, 0.25, 191),
            (45., 0.125, 0.25, 48),
            (45., 0.5, 0.25, 96),
            (45., 0.875, 0.75, 208),
            (30., 0.125, 0.25, 44),
            (30., 0.5, 0.25, 105),
            (30., 0.875, 0.75, 212),
            (135., 0.125, 0.25, 143),
            (135., 0.75, 0.5, 97),
            (60., 0.25, 0.25, 64),
            (60., 0.875, 0.5, 163),
        ] {
            let got = grey(&linear(degree), u, v);
            assert!(near(got, want), "{degree} at {u},{v}: {got} for {want}");
        }
        let path = |left, right, top, bottom| {
            black_to_white(GradientKind::Path {
                left,
                right,
                top,
                bottom,
            })
        };
        for (sides, u, v, want) in [
            ((0.5, 0.5, 0.5, 0.5), 0.5, 0.5, 0),
            ((0.5, 0.5, 0.5, 0.5), 0.25, 0.5, 128),
            ((0.5, 0.5, 0.5, 0.5), 0.125, 0.25, 191),
            ((0., 0., 0., 0.), 0.125, 0.25, 64),
            ((0., 0., 0., 0.), 0.5, 0.25, 128),
            ((1., 1., 1., 1.), 0.75, 0.5, 128),
            ((1., 1., 0., 0.), 0.75, 0.25, 64),
            ((0.2, 0.8, 0.2, 0.8), 0.125, 0.25, 96),
            ((0.2, 0.8, 0.2, 0.8), 0.5, 0.5, 0),
        ] {
            let got = grey(&path(sides.0, sides.1, sides.2, sides.3), u, v);
            assert!(near(got, want), "{sides:?} at {u},{v}: {got} for {want}");
        }
    }

    #[test]
    fn stops_blend_between_their_positions() {
        let g = Gradient {
            kind: GradientKind::Linear { degree: 0. },
            stops: vec![
                (0., Color::rgb(0xFF0000)),
                (0.5, Color::rgb(0xFFFFFF)),
                (1., Color::rgb(0x0000FF)),
            ],
        };
        assert_eq!(g.color_at(0.), Color::rgb(0xFF0000));
        assert_eq!(g.color_at(0.25), Color::rgb(0xFF8080));
        assert_eq!(g.color_at(0.5), Color::rgb(0xFFFFFF));
        assert_eq!(g.color_at(0.75), Color::rgb(0x8080FF));
        assert_eq!(g.color_at(2.), Color::rgb(0x0000FF));
        // Across the cell, one band between each pair of stops.
        let bands = g.bands(100., 20.);
        assert_eq!(bands.len(), 2);
        assert_eq!(
            (bands[0].x, bands[0].width, bands[0].height, bands[0].down),
            (0., 50., 20., false)
        );
        assert_eq!(bands[1].x, 50.);
        assert_eq!(bands[0].from.to_rgb(), 0xFF0000);
        assert_eq!(bands[1].to.to_rgb(), 0x0000FF);
        // Down the cell the bands are turned; 270 degrees runs upwards.
        let down = Gradient {
            kind: GradientKind::Linear { degree: 270. },
            ..g.clone()
        };
        let bands = down.bands(100., 20.);
        assert_eq!(bands.len(), 2);
        assert!(bands[0].down && bands[0].width == 100. && bands[0].height == 10.);
        assert_eq!(bands[0].from.to_rgb(), 0x0000FF, "the last stop is on top");
    }

    #[test]
    fn slanted_and_path_gradients_paint_in_rows_and_frames() {
        let slanted = black_to_white(GradientKind::Linear { degree: 45. });
        let bands = slanted.bands(64., 20.);
        assert_eq!(bands.len(), 20, "a row to each unit of height");
        assert!(bands.iter().all(|b| !b.down && b.width == 64.));
        assert!(bands[0].from.to_rgb() < bands[19].from.to_rgb());
        let centre = black_to_white(GradientKind::Path {
            left: 0.5,
            right: 0.5,
            top: 0.5,
            bottom: 0.5,
        });
        let frames = centre.bands(64., 20.);
        assert_eq!(frames.len(), 33);
        let (outer, inner) = (frames[0], frames[32]);
        assert_eq!(
            (outer.x, outer.y, outer.width, outer.height),
            (0., 0., 64., 20.)
        );
        assert_eq!(outer.from.to_rgb(), 0xFFFFFF, "the last stop at the edges");
        assert_eq!(inner.from.to_rgb(), 0x000000);
        assert_eq!((inner.x, inner.y, inner.width), (32., 10., 0.));
        assert!(
            Gradient {
                stops: Vec::new(),
                ..centre
            }
            .bands(64., 20.)
            .is_empty()
        );
    }

    #[test]
    fn gradients_and_style_names_are_interned() {
        let g = black_to_white(GradientKind::Linear { degree: 90. });
        let fill = GradientFill::of(&g);
        assert_eq!(GradientFill::of(&g.clone()), fill);
        assert_eq!(fill.gradient(), &g);
        assert_ne!(
            GradientFill::of(&black_to_white(GradientKind::Linear { degree: 45. })),
            fill
        );
        let good = StyleName::named("Good");
        assert_eq!(StyleName::named("Good"), good);
        assert_eq!(good.name(), "Good");
        assert_ne!(StyleName::named("good"), good, "names are exact");
    }

    #[test]
    fn a_fill_colour_takes_a_gradients_place() {
        let g = GradientFill::of(&black_to_white(GradientKind::Linear { degree: 0. }));
        let mut style = CellStyle {
            gradient: Some(g),
            named_style: Some(StyleName::named("Good")),
            checkbox: true,
            script: Script::Superscript,
            reading_order: ReadingOrder::RightToLeft,
            ..CellStyle::default()
        };
        StylePatch {
            fill: Some(Some(Color::rgb(0xFFFF00))),
            ..StylePatch::default()
        }
        .apply(&mut style);
        assert_eq!(style.gradient, None);
        assert_eq!(style.named_style, Some(StyleName::named("Good")));
        StylePatch {
            gradient: Some(Some(g)),
            ..StylePatch::default()
        }
        .apply(&mut style);
        assert_eq!(style.gradient, Some(g));
        // Clearing formats puts the cell back in Normal, as Excel does.
        StylePatch::clear().apply(&mut style);
        assert!(style.is_default());
        assert!(Underline::DoubleAccounting.is_double() && Underline::Double.is_double());
        assert!(Underline::SingleAccounting.is_accounting() && !Underline::Single.is_accounting());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_changed_by_another_keeps_what_the_other_does_not_set() {
        let was = StylePatch {
            bold: Some(false),
            italic: Some(true),
            fill: Some(Some(Color::rgb(0x112233))),
            ..StylePatch::default().with_border(&[Side::Top], Some(Border::thin()))
        };
        let changes = StylePatch {
            italic: Some(false),
            fill: Some(None),
            ..StylePatch::default().with_border(&[Side::Left], None)
        };
        let now = was.changed_by(&changes);
        assert_eq!(now.bold, Some(false));
        assert_eq!(now.italic, Some(false));
        assert_eq!(now.fill, Some(None));
        assert_eq!(now.top, Some(Some(Border::thin())));
        assert_eq!(now.left, Some(None));
        assert_eq!(was.changed_by(&StylePatch::default()), was);
    }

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
    fn a_font_size_is_in_bounds_whatever_a_file_says() {
        let points = |said: f32| FontSize::from_points(said).points();
        assert_eq!([f32::NAN, -3., 0., f32::NEG_INFINITY].map(points), [1.; 4]);
        assert_eq!(points(f32::INFINITY), FontSize::MAX_POINTS);
        assert_eq!(points(10.5), 10.5);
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
