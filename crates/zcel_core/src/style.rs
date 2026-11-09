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

/// An opaque colour, `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(u32);

impl Color {
    pub const BLACK: Self = Self(0x000000);

    /// A colour from `0xRRGGBB`; higher bits are ignored.
    pub const fn rgb(rgb: u32) -> Self {
        Self(rgb & 0xff_ffff)
    }

    /// The colour as `0xRRGGBB`.
    pub const fn to_rgb(self) -> u32 {
        self.0
    }

    /// Parses `RRGGBB`, or `AARRGGBB` as spreadsheet files write colours
    /// (the alpha is ignored).
    pub fn from_hex(hex: &str) -> Option<Self> {
        let digits = match hex.len() {
            6 => hex,
            8 => &hex[2..],
            _ => return None,
        };
        u32::from_str_radix(digits, 16).ok().map(Self)
    }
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
}

/// Where text sits from top to bottom of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VAlign {
    Top,
    Center,
    #[default]
    Bottom,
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

/// The border on each side of a cell, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Borders {
    pub left: Option<Border>,
    pub right: Option<Border>,
    pub top: Option<Border>,
    pub bottom: Option<Border>,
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
    /// `None` is the book's default font (Calibri in new books).
    pub font_family: Option<FontFamily>,
    /// `None` is the default size (11 points in new books).
    pub font_size: Option<FontSize>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// `None` is the default text colour.
    pub font_color: Option<Color>,
    /// Solid background colour; `None` is no fill.
    pub fill: Option<Color>,
    pub h_align: HAlign,
    pub v_align: VAlign,
    /// Long text wraps onto more lines inside the cell instead of running
    /// on over its neighbours.
    pub wrap: bool,
    /// Text is shrunk to fit the cell's width.
    pub shrink: bool,
    /// How many steps the text is indented from the side it is aligned to.
    pub indent: u8,
    pub rotation: Rotation,
    pub borders: Borders,
}

impl CellStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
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
    pub underline: Option<bool>,
    pub strikethrough: Option<bool>,
    pub font_color: Option<Option<Color>>,
    pub fill: Option<Option<Color>>,
    pub h_align: Option<HAlign>,
    pub v_align: Option<VAlign>,
    pub wrap: Option<bool>,
    pub shrink: Option<bool>,
    pub indent: Option<u8>,
    pub rotation: Option<Rotation>,
    pub left: Option<Option<Border>>,
    pub right: Option<Option<Border>>,
    pub top: Option<Option<Border>>,
    pub bottom: Option<Option<Border>>,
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
            h_align: Some(style.h_align),
            v_align: Some(style.v_align),
            wrap: Some(style.wrap),
            shrink: Some(style.shrink),
            indent: Some(style.indent),
            rotation: Some(style.rotation),
            left: Some(style.borders.left),
            right: Some(style.borders.right),
            top: Some(style.borders.top),
            bottom: Some(style.borders.bottom),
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
        set(&mut style.fill, self.fill);
        set(&mut style.h_align, self.h_align);
        set(&mut style.v_align, self.v_align);
        set(&mut style.wrap, self.wrap);
        set(&mut style.shrink, self.shrink);
        set(&mut style.indent, self.indent);
        set(&mut style.rotation, self.rotation);
        set(&mut style.borders.left, self.left);
        set(&mut style.borders.right, self.right);
        set(&mut style.borders.top, self.top);
        set(&mut style.borders.bottom, self.bottom);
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
        unset(&mut self.h_align, &newer.h_align);
        unset(&mut self.v_align, &newer.v_align);
        unset(&mut self.wrap, &newer.wrap);
        unset(&mut self.shrink, &newer.shrink);
        unset(&mut self.indent, &newer.indent);
        unset(&mut self.rotation, &newer.rotation);
        unset(&mut self.left, &newer.left);
        unset(&mut self.right, &newer.right);
        unset(&mut self.top, &newer.top);
        unset(&mut self.bottom, &newer.bottom);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
