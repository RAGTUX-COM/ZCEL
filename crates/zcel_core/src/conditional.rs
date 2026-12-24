//! Conditional formatting: rules attached to ranges of a sheet that change
//! how cells look depending on their values.
//!
//! A sheet keeps its rules in priority order, first rule first. Rules
//! whose condition holds for a cell lay their format over the cell's own
//! style, a higher-priority rule winning where two set the same
//! attribute, and a rule marked "stop if true" keeps the rules after it
//! from applying to cells it matches, as in Excel.
//!
//! Formulas in a rule (the formula of an expression rule, the values a
//! cell is compared with, and thresholds) are kept as text without the
//! leading `=`, written for the rule's anchor: the top-left corner of its
//! ranges. Relative references move with the cell being formatted, so
//! `$B1>100` on `A1:D9` reads column B of each cell's own row.

use std::fmt;
use std::sync::Arc;

use crate::{CellRange, CellRef, Color, NumberFormat, StylePatch, column_name};

/// How a cell's value is compared in a [`Rule::CellIs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Comparison {
    Between,
    NotBetween,
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
}

impl Comparison {
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::Between, "between"),
        (Self::NotBetween, "notBetween"),
        (Self::Equal, "equal"),
        (Self::NotEqual, "notEqual"),
        (Self::Greater, "greaterThan"),
        (Self::Less, "lessThan"),
        (Self::GreaterOrEqual, "greaterThanOrEqual"),
        (Self::LessOrEqual, "lessThanOrEqual"),
    ];

    /// The operator as xlsx files name it (`greaterThan`, `between`, …).
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(c, _)| *c == self)
            .map_or("equal", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(c, _)| *c)
    }

    /// Whether the comparison takes two values.
    pub fn is_range(self) -> bool {
        matches!(self, Self::Between | Self::NotBetween)
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Between => "between",
            Self::NotBetween => "not between",
            Self::Equal => "=",
            Self::NotEqual => "<>",
            Self::Greater => ">",
            Self::Less => "<",
            Self::GreaterOrEqual => ">=",
            Self::LessOrEqual => "<=",
        }
    }
}

/// How a [`Rule::Text`] matches a cell's text, ignoring case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextMatch {
    Contains,
    NotContains,
    BeginsWith,
    EndsWith,
}

impl TextMatch {
    /// The rule type (and operator) as xlsx files name it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Contains => "containsText",
            Self::NotContains => "notContainsText",
            Self::BeginsWith => "beginsWith",
            Self::EndsWith => "endsWith",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "containsText" => Self::Contains,
            "notContainsText" | "notContains" => Self::NotContains,
            "beginsWith" => Self::BeginsWith,
            "endsWith" => Self::EndsWith,
            _ => return None,
        })
    }
}

/// Dates relative to today, for [`Rule::TimePeriod`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimePeriod {
    Yesterday,
    Today,
    Tomorrow,
    Last7Days,
    LastWeek,
    ThisWeek,
    NextWeek,
    LastMonth,
    ThisMonth,
    NextMonth,
}

impl TimePeriod {
    pub const ALL: [(Self, &'static str); 10] = [
        (Self::Yesterday, "yesterday"),
        (Self::Today, "today"),
        (Self::Tomorrow, "tomorrow"),
        (Self::Last7Days, "last7Days"),
        (Self::LastWeek, "lastWeek"),
        (Self::ThisWeek, "thisWeek"),
        (Self::NextWeek, "nextWeek"),
        (Self::LastMonth, "lastMonth"),
        (Self::ThisMonth, "thisMonth"),
        (Self::NextMonth, "nextMonth"),
    ];

    /// The period as xlsx files name it (`last7Days`, …).
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(p, _)| *p == self)
            .map_or("today", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(p, _)| *p)
    }
}

/// What a threshold of a colour scale, data bar or icon set is measured
/// against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThresholdKind {
    /// The lowest number in the rule's ranges.
    Min,
    /// The highest number in the rule's ranges.
    Max,
    /// A number (or formula) given in the threshold's value.
    Number,
    /// A percentage of the way from the lowest number to the highest.
    Percent,
    /// A percentile of the numbers in the rule's ranges.
    Percentile,
    /// The result of the threshold's formula.
    Formula,
    /// A data bar's automatic start (Excel 2010): the lowest number, or
    /// zero when every number is above it.
    AutoMin,
    /// A data bar's automatic end: the highest number, or zero when every
    /// number is below it.
    AutoMax,
}

impl ThresholdKind {
    const ALL: [(Self, &'static str); 8] = [
        (Self::Min, "min"),
        (Self::Max, "max"),
        (Self::Number, "num"),
        (Self::Percent, "percent"),
        (Self::Percentile, "percentile"),
        (Self::Formula, "formula"),
        (Self::AutoMin, "autoMin"),
        (Self::AutoMax, "autoMax"),
    ];

    /// The kind as xlsx files name it (`cfvo` types).
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(k, _)| *k == self)
            .map_or("min", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(k, _)| *k)
    }

    /// Whether the kind takes a value (a number or formula).
    pub fn has_value(self) -> bool {
        !matches!(self, Self::Min | Self::Max | Self::AutoMin | Self::AutoMax)
    }

    /// The kind as Excel 2007's part names it, which has no automatic
    /// ends: they are written as the lowest and highest numbers.
    pub fn name_2007(self) -> &'static str {
        match self {
            Self::AutoMin => "min",
            Self::AutoMax => "max",
            kind => kind.name(),
        }
    }
}

/// A point of a colour scale, the ends of a data bar, or where an icon of
/// an icon set starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Threshold {
    pub kind: ThresholdKind,
    /// A number or formula (without `=`); empty for `Min` and `Max`.
    pub value: String,
}

impl Threshold {
    pub fn min() -> Self {
        Self::new(ThresholdKind::Min, "")
    }

    pub fn max() -> Self {
        Self::new(ThresholdKind::Max, "")
    }

    pub fn new(kind: ThresholdKind, value: impl Into<String>) -> Self {
        Self {
            kind,
            value: value.into(),
        }
    }

    pub fn percent(p: f64) -> Self {
        Self::new(ThresholdKind::Percent, crate::format_general(p))
    }

    pub fn percentile(p: f64) -> Self {
        Self::new(ThresholdKind::Percentile, crate::format_general(p))
    }

    fn has_formula(&self) -> bool {
        self.kind.has_value()
    }
}

/// One colour of a colour scale.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScalePoint {
    pub threshold: Threshold,
    pub color: Color,
}

/// A bar drawn in each cell, as long as its number is far along from the
/// `min` threshold to the `max` one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DataBar {
    pub min: Threshold,
    pub max: Threshold,
    pub color: Color,
    /// Show the cell's value over the bar.
    pub show_value: bool,
    /// Shortest and longest bars, as percentages of the cell's width.
    pub min_length: u8,
    pub max_length: u8,
    /// Excel 2010 options. The colour of bars for negative numbers
    /// (`None`: the same as positive ones), the bar's border (`None`: no
    /// border) and the border of negative bars, the axis colour (`None`:
    /// black) and where the axis goes.
    pub negative_color: Option<Color>,
    pub border_color: Option<Color>,
    pub negative_border_color: Option<Color>,
    pub axis_color: Option<Color>,
    pub axis: BarAxis,
    /// A gradient fill rather than a solid one.
    pub gradient: bool,
    /// Which way bars grow.
    pub direction: BarDirection,
}

/// Which way a data bar grows from its start (or its axis).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BarDirection {
    /// As the sheet runs: from the left, or from the right on a
    /// right-to-left sheet (see [`BarLook::on_sheet`]).
    #[default]
    Context,
    LeftToRight,
    RightToLeft,
}

impl BarDirection {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Context, "context"),
        (Self::LeftToRight, "leftToRight"),
        (Self::RightToLeft, "rightToLeft"),
    ];

    /// The direction as files name it.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(d, _)| *d == self)
            .map_or("context", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(d, _)| *d)
    }
}

/// Where a data bar's axis sits when there are negative numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BarAxis {
    /// Where the numbers put it.
    #[default]
    Automatic,
    /// In the middle of the cell.
    Midpoint,
    /// No axis: negative bars run the same way as positive ones, as every
    /// bar of an Excel 2007 file does.
    None,
}

impl DataBar {
    /// Shortest and longest bars, as fractions of the cell's width.
    pub const MIN_LENGTH: f32 = 0.1;
    pub const MAX_LENGTH: f32 = 0.9;

    /// A bar from the lowest number to the highest, as Excel 2007 draws
    /// one: from a tenth of the cell to nine tenths, a gradient, no
    /// border, no axis, negative bars the same colour.
    pub fn new(color: Color) -> Self {
        Self {
            min: Threshold::min(),
            max: Threshold::max(),
            color,
            show_value: true,
            min_length: 10,
            max_length: 90,
            negative_color: None,
            border_color: None,
            negative_border_color: None,
            axis_color: None,
            axis: BarAxis::None,
            gradient: true,
            direction: BarDirection::Context,
        }
    }

    /// The bar Excel's Data Bars menu adds (since Excel 2010): automatic
    /// ends, the whole cell's width, a gradient with a border of its own
    /// colour, red negative bars and a black axis where the numbers put it.
    pub fn excel(color: Color) -> Self {
        Self {
            min: Threshold::new(ThresholdKind::AutoMin, ""),
            max: Threshold::new(ThresholdKind::AutoMax, ""),
            min_length: 0,
            max_length: 100,
            negative_color: Some(Color::rgb(0xFF0000)),
            border_color: Some(color),
            negative_border_color: Some(Color::rgb(0xFF0000)),
            axis_color: Some(Color::rgb(0x000000)),
            axis: BarAxis::Automatic,
            ..Self::new(color)
        }
    }

    /// Whether the bar uses what only Excel 2010 files can say: lengths
    /// other than Excel 2007's, a border, a solid fill, negative colours,
    /// an axis, a direction or automatic ends.
    pub fn has_x14_options(&self) -> bool {
        (self.min_length, self.max_length) != (10, 90)
            || self.negative_color.is_some()
            || self.border_color.is_some()
            || self.negative_border_color.is_some()
            || self.axis_color.is_some()
            || self.axis != BarAxis::None
            || !self.gradient
            || self.direction != BarDirection::Context
            || self.min.kind == ThresholdKind::AutoMin
            || self.max.kind == ThresholdKind::AutoMax
    }
}

/// The built-in families of icons an icon set chooses from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconStyle {
    Arrows3,
    ArrowsGray3,
    Flags3,
    TrafficLights3,
    TrafficLightsRimmed3,
    Signs3,
    Symbols3,
    SymbolsUncircled3,
    Arrows4,
    ArrowsGray4,
    RedToBlack4,
    Rating4,
    TrafficLights4,
    Arrows5,
    ArrowsGray5,
    Rating5,
    Quarters5,
    /// Excel 2010 styles, which files keep in the x14 extension.
    Triangles3,
    Stars3,
    Boxes5,
}

impl IconStyle {
    /// The icon a cell draws for icon `index` (lowest first) of this
    /// style, as a glyph and its colour (`0xRRGGBB`), for the grid and print.
    pub fn glyph(self, index: usize) -> (&'static str, u32) {
        const RED: u32 = 0xE0393E;
        const YELLOW: u32 = 0xF2B705;
        const GREEN: u32 = 0x2E9E44;
        const GRAY: u32 = 0x7F7F7F;
        const BLACK: u32 = 0x404040;
        const BLUE: u32 = 0x4472C4;
        let pick = |glyphs: &[&'static str], colors: &[u32]| {
            let i = index.min(glyphs.len() - 1);
            (glyphs[i], colors[i.min(colors.len() - 1)])
        };
        match self {
            Self::Arrows3 => pick(&["\u{2193}", "\u{2192}", "\u{2191}"], &[RED, YELLOW, GREEN]),
            Self::ArrowsGray3 => pick(&["\u{2193}", "\u{2192}", "\u{2191}"], &[GRAY]),
            Self::Flags3 => pick(&["\u{2691}"; 3], &[RED, YELLOW, GREEN]),
            Self::TrafficLights3 | Self::TrafficLightsRimmed3 => {
                pick(&["\u{25cf}"; 3], &[RED, YELLOW, GREEN])
            }
            Self::Signs3 => pick(&["\u{25c6}", "\u{25b2}", "\u{25cf}"], &[RED, YELLOW, GREEN]),
            Self::Symbols3 | Self::SymbolsUncircled3 => {
                pick(&["\u{2716}", "!", "\u{2714}"], &[RED, YELLOW, GREEN])
            }
            Self::Arrows4 => pick(
                &["\u{2193}", "\u{2198}", "\u{2197}", "\u{2191}"],
                &[RED, YELLOW, YELLOW, GREEN],
            ),
            Self::ArrowsGray4 => pick(&["\u{2193}", "\u{2198}", "\u{2197}", "\u{2191}"], &[GRAY]),
            Self::RedToBlack4 => pick(&["\u{25cf}"; 4], &[BLACK, GRAY, 0xF4A6A6, RED]),
            Self::Rating4 => pick(&["\u{2581}", "\u{2583}", "\u{2585}", "\u{2587}"], &[BLUE]),
            Self::TrafficLights4 => pick(&["\u{25cf}"; 4], &[BLACK, RED, YELLOW, GREEN]),
            Self::Arrows5 => pick(
                &["\u{2193}", "\u{2198}", "\u{2192}", "\u{2197}", "\u{2191}"],
                &[RED, YELLOW, YELLOW, YELLOW, GREEN],
            ),
            Self::ArrowsGray5 => pick(
                &["\u{2193}", "\u{2198}", "\u{2192}", "\u{2197}", "\u{2191}"],
                &[GRAY],
            ),
            Self::Rating5 => pick(
                &["\u{2581}", "\u{2582}", "\u{2584}", "\u{2586}", "\u{2588}"],
                &[BLUE],
            ),
            Self::Triangles3 => pick(&["\u{25bc}", "\u{25ac}", "\u{25b2}"], &[RED, YELLOW, GREEN]),
            Self::Stars3 => pick(&["\u{2606}", "\u{2bea}", "\u{2605}"], &[YELLOW]),
            Self::Boxes5 => pick(
                &["\u{25a1}", "\u{25a3}", "\u{25a3}", "\u{25a3}", "\u{25a0}"],
                &[BLUE],
            ),
            Self::Quarters5 => pick(
                &["\u{25cb}", "\u{25d4}", "\u{25d1}", "\u{25d5}", "\u{25cf}"],
                &[BLACK],
            ),
        }
    }

    pub const ALL: [(Self, &'static str); 20] = [
        (Self::Arrows3, "3Arrows"),
        (Self::ArrowsGray3, "3ArrowsGray"),
        (Self::Flags3, "3Flags"),
        (Self::TrafficLights3, "3TrafficLights1"),
        (Self::TrafficLightsRimmed3, "3TrafficLights2"),
        (Self::Signs3, "3Signs"),
        (Self::Symbols3, "3Symbols"),
        (Self::SymbolsUncircled3, "3Symbols2"),
        (Self::Arrows4, "4Arrows"),
        (Self::ArrowsGray4, "4ArrowsGray"),
        (Self::RedToBlack4, "4RedToBlack"),
        (Self::Rating4, "4Rating"),
        (Self::TrafficLights4, "4TrafficLights"),
        (Self::Arrows5, "5Arrows"),
        (Self::ArrowsGray5, "5ArrowsGray"),
        (Self::Rating5, "5Rating"),
        (Self::Quarters5, "5Quarters"),
        (Self::Triangles3, "3Triangles"),
        (Self::Stars3, "3Stars"),
        (Self::Boxes5, "5Boxes"),
    ];

    /// Whether only Excel 2010 files can hold the style.
    pub fn is_x14(self) -> bool {
        matches!(self, Self::Triangles3 | Self::Stars3 | Self::Boxes5)
    }

    /// The style as xlsx files name it (`3TrafficLights1`, …).
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(s, _)| *s == self)
            .map_or("3TrafficLights1", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(s, _)| *s)
    }

    /// How many icons the style has.
    pub fn count(self) -> usize {
        match self.name().as_bytes()[0] {
            b'4' => 4,
            b'5' => 5,
            _ => 3,
        }
    }
}

/// Where one icon of an icon set starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconThreshold {
    pub threshold: Threshold,
    /// Whether a value equal to the threshold gets this icon (`>=`) rather
    /// than the one before (`>`).
    pub inclusive: bool,
}

/// An icon in each cell, chosen by where its number falls among the
/// thresholds.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconSet {
    pub style: IconStyle,
    /// One per icon, lowest first; the first one's value is not used.
    pub thresholds: Vec<IconThreshold>,
    /// Use the icons highest first.
    pub reverse: bool,
    /// Show the cell's value beside the icon.
    pub show_value: bool,
    /// Icons picked one by one (an Excel 2010 custom set): for each
    /// threshold, lowest first, the style and the icon in it, or `None`
    /// for no icon. `None` as a whole uses the style's own icons.
    pub custom: Option<Vec<Option<(IconStyle, u8)>>>,
}

impl IconSet {
    /// The style with icons evenly spread by percent, as Excel offers them.
    pub fn new(style: IconStyle) -> Self {
        let n = style.count();
        let thresholds = (0..n)
            .map(|i| IconThreshold {
                threshold: Threshold::percent((100. * i as f64 / n as f64).round()),
                inclusive: true,
            })
            .collect();
        Self {
            style,
            thresholds,
            reverse: false,
            show_value: true,
            custom: None,
        }
    }

    /// Whether only Excel 2010 files can hold the set.
    pub fn is_x14(&self) -> bool {
        self.style.is_x14() || self.custom.is_some()
    }

    /// The icon drawn for the `index`-th threshold, or `None` for none.
    pub fn icon(&self, index: usize) -> Option<(IconStyle, usize)> {
        match &self.custom {
            Some(custom) => custom
                .get(index)
                .copied()
                .flatten()
                .map(|(style, i)| (style, usize::from(i))),
            None => Some((self.style, index)),
        }
    }
}

/// When a rule applies to a cell.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Rule {
    /// The cell's value compares with one value (or with two, for
    /// `Between` and `NotBetween`). Values are formulas such as `100`,
    /// `"text"` or `$B$1`.
    CellIs {
        op: Comparison,
        value: String,
        second: Option<String>,
    },
    /// The cell's text contains, lacks, begins or ends with `text`.
    Text {
        op: TextMatch,
        text: String,
    },
    /// A formula that is true for the cells to format.
    Expression(String),
    /// The `rank` highest (or lowest) numbers, or that percentage of them.
    Top {
        bottom: bool,
        percent: bool,
        rank: u32,
    },
    /// Numbers above (or below) the average of the rule's ranges, or that
    /// many standard deviations from it.
    Average {
        below: bool,
        or_equal: bool,
        std_dev: u32,
    },
    /// Values that occur more than once in the rule's ranges (or with
    /// `unique`, exactly once), ignoring case.
    Duplicates {
        unique: bool,
    },
    /// Empty cells, or text of only spaces (with `not`, everything else).
    Blanks {
        not: bool,
    },
    /// Error values (with `not`, everything else).
    Errors {
        not: bool,
    },
    /// Dates in a period relative to today.
    TimePeriod(TimePeriod),
    /// A fill blended between two or three colours by each number.
    ColorScale(Vec<ScalePoint>),
    DataBar(DataBar),
    IconSet(IconSet),
    /// A rule of a kind zcel does not know, kept as the file had it: the
    /// `type`, the other attributes (each with a leading space) and the
    /// element's content. Its format is kept with it. It never matches.
    Foreign {
        kind: String,
        attrs: String,
        body: String,
    },
    /// A rule only the Excel 2010 extension holds, of a kind zcel does
    /// not know, as the file had it (an `x14:cfRule` element).
    ForeignX14(String),
}

impl Rule {
    /// Whether the rule sets the cell's format rather than drawing a
    /// scale, bar or icon (and so can stop the rules after it).
    pub fn has_format(&self) -> bool {
        !matches!(
            self,
            Self::ColorScale(_) | Self::DataBar(_) | Self::IconSet(_) | Self::ForeignX14(_)
        )
    }

    /// Every colour the rule draws with: a scale's points, a bar's fill
    /// and its Excel 2010 colours.
    pub fn colors(&self) -> Vec<Color> {
        match self {
            Self::ColorScale(points) => points.iter().map(|p| p.color).collect(),
            Self::DataBar(bar) => [
                Some(bar.color),
                bar.negative_color,
                bar.border_color,
                bar.negative_border_color,
                bar.axis_color,
            ]
            .into_iter()
            .flatten()
            .collect(),
            _ => Vec::new(),
        }
    }

    /// Changes every colour [`Rule::colors`] gives to what `change`
    /// makes of it.
    pub fn map_colors(&mut self, change: &mut dyn FnMut(Color) -> Color) {
        match self {
            Self::ColorScale(points) => {
                for point in points {
                    point.color = change(point.color);
                }
            }
            Self::DataBar(bar) => {
                bar.color = change(bar.color);
                for color in [
                    &mut bar.negative_color,
                    &mut bar.border_color,
                    &mut bar.negative_border_color,
                    &mut bar.axis_color,
                ] {
                    *color = color.map(&mut *change);
                }
            }
            _ => {}
        }
    }

    /// Every formula the rule holds, for checking and moving them.
    pub fn formulas(&self) -> Vec<&String> {
        let mut out = Vec::new();
        match self {
            Self::CellIs { value, second, .. } => {
                out.push(value);
                out.extend(second);
            }
            Self::Expression(f) => out.push(f),
            Self::ColorScale(points) => out.extend(
                points
                    .iter()
                    .map(|p| &p.threshold)
                    .filter(|t| t.has_formula())
                    .map(|t| &t.value),
            ),
            Self::DataBar(bar) => out.extend(
                [&bar.min, &bar.max]
                    .into_iter()
                    .filter(|t| t.has_formula())
                    .map(|t| &t.value),
            ),
            Self::IconSet(set) => out.extend(
                set.thresholds
                    .iter()
                    .map(|t| &t.threshold)
                    .filter(|t| t.has_formula())
                    .map(|t| &t.value),
            ),
            _ => {}
        }
        out
    }

    /// Every formula the rule holds, to rewrite.
    pub fn formulas_mut(&mut self) -> Vec<&mut String> {
        let mut out = Vec::new();
        match self {
            Self::CellIs { value, second, .. } => {
                out.push(value);
                out.extend(second);
            }
            Self::Expression(f) => out.push(f),
            Self::ColorScale(points) => out.extend(
                points
                    .iter_mut()
                    .map(|p| &mut p.threshold)
                    .filter(|t| t.has_formula())
                    .map(|t| &mut t.value),
            ),
            Self::DataBar(bar) => out.extend(
                [&mut bar.min, &mut bar.max]
                    .into_iter()
                    .filter(|t| t.has_formula())
                    .map(|t| &mut t.value),
            ),
            Self::IconSet(set) => out.extend(
                set.thresholds
                    .iter_mut()
                    .map(|t| &mut t.threshold)
                    .filter(|t| t.has_formula())
                    .map(|t| &mut t.value),
            ),
            _ => {}
        }
        out
    }

    /// The formula Excel writes for rules that test one cell with a
    /// formula of their own (text, blanks and errors), for the cell at
    /// `anchor`.
    pub fn implied_formula(&self, anchor: CellRef) -> Option<String> {
        let cell = format!("{}{}", column_name(anchor.col), anchor.row + 1);
        let quoted = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
        Some(match self {
            Self::Text { op, text } => {
                let t = quoted(text);
                match op {
                    TextMatch::Contains => format!("NOT(ISERROR(SEARCH({t},{cell})))"),
                    TextMatch::NotContains => format!("ISERROR(SEARCH({t},{cell}))"),
                    TextMatch::BeginsWith => format!("LEFT({cell},LEN({t}))={t}"),
                    TextMatch::EndsWith => format!("RIGHT({cell},LEN({t}))={t}"),
                }
            }
            Self::Blanks { not: false } => format!("LEN(TRIM({cell}))=0"),
            Self::Blanks { not: true } => format!("LEN(TRIM({cell}))>0"),
            Self::Errors { not: false } => format!("ISERROR({cell})"),
            Self::Errors { not: true } => format!("NOT(ISERROR({cell}))"),
            _ => return None,
        })
    }
}

impl fmt::Display for Rule {
    /// A short description, as a list of rules shows it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CellIs { op, value, second } => match second {
                Some(second) if op.is_range() => {
                    write!(f, "Cell value {} {value} and {second}", op.symbol())
                }
                _ => write!(f, "Cell value {} {value}", op.symbol()),
            },
            Self::Text { op, text } => {
                let how = match op {
                    TextMatch::Contains => "contains",
                    TextMatch::NotContains => "does not contain",
                    TextMatch::BeginsWith => "begins with",
                    TextMatch::EndsWith => "ends with",
                };
                write!(f, "Text {how} \u{201c}{text}\u{201d}")
            }
            Self::Expression(formula) => write!(f, "Formula: ={formula}"),
            Self::Top {
                bottom,
                percent,
                rank,
            } => write!(
                f,
                "{} {rank}{}",
                if *bottom { "Bottom" } else { "Top" },
                if *percent { "%" } else { "" }
            ),
            Self::Average {
                below,
                or_equal,
                std_dev,
            } => {
                let side = if *below { "below" } else { "above" };
                match (std_dev, or_equal) {
                    (0, false) => write!(f, "Values {side} average"),
                    (0, true) => write!(f, "Values equal to or {side} average"),
                    (n, _) => write!(f, "Values {n} std dev {side} average"),
                }
            }
            Self::Duplicates { unique: false } => f.write_str("Duplicate values"),
            Self::Duplicates { unique: true } => f.write_str("Unique values"),
            Self::Blanks { not: false } => f.write_str("Blanks"),
            Self::Blanks { not: true } => f.write_str("No blanks"),
            Self::Errors { not: false } => f.write_str("Errors"),
            Self::Errors { not: true } => f.write_str("No errors"),
            Self::TimePeriod(p) => write!(f, "Dates: {}", p.name()),
            Self::ColorScale(points) => write!(f, "{}-color scale", points.len()),
            Self::DataBar(_) => f.write_str("Data bar"),
            Self::IconSet(set) if set.custom.is_some() => f.write_str("Icon set (custom)"),
            Self::IconSet(set) => write!(f, "Icon set ({})", set.style.name()),
            Self::Foreign { kind, .. } => write!(f, "Rule zcel cannot show ({kind})"),
            Self::ForeignX14(_) => f.write_str("Rule zcel cannot show (Excel 2010)"),
        }
    }
}

/// A conditional format: a rule, the ranges it applies to and the format
/// it lays over the cells it matches.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConditionalRule {
    /// Never empty for a rule on a sheet.
    pub ranges: Vec<CellRange>,
    pub rule: Rule,
    /// What the rule sets on matching cells. Scales, bars and icon sets
    /// draw instead and leave this empty.
    pub format: StylePatch,
    /// The number format the rule gives matching cells, if it sets one.
    pub number_format: Option<NumberFormat>,
    /// Keep the rules after this one from applying where it matches.
    pub stop_if_true: bool,
    /// The rule is a pivot table's conditional format (`pivot="1"`),
    /// which the table names by this (the priority the file gave it) and
    /// whose ranges it sets when it is refreshed.
    pub pivot: Option<u32>,
    /// What the file said of the format.
    pub kept: Option<KeptFormat>,
}

/// A conditional format's format as a file wrote it, which may hold what
/// the model does not (a gradient fill, alignment): a save gives it back
/// until the format is changed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeptFormat {
    /// What the model read from it.
    pub format: StylePatch,
    pub number_format: Option<NumberFormat>,
    /// The file's text of it.
    pub text: Arc<str>,
}

impl ConditionalRule {
    pub fn new(ranges: Vec<CellRange>, rule: Rule, format: StylePatch) -> Self {
        Self {
            ranges,
            rule,
            format,
            stop_if_true: false,
            pivot: None,
            number_format: None,
            kept: None,
        }
    }

    /// The file's text of the rule's format, while that is the one read
    /// from it.
    pub fn kept_format(&self) -> Option<&str> {
        let kept = self.kept.as_ref()?;
        let same = kept.format == self.format && kept.number_format == self.number_format;
        same.then_some(&*kept.text)
    }

    /// The cell the rule's formulas are written for: the top-left corner
    /// of its ranges.
    pub fn anchor(&self) -> CellRef {
        anchor_of(&self.ranges)
    }

    pub fn contains(&self, at: CellRef) -> bool {
        self.ranges.iter().any(|r| r.contains(at))
    }

    /// The ranges as files list them: `A1:B5 D2`.
    pub fn ranges_text(&self) -> String {
        let parts: Vec<String> = self.ranges.iter().map(ToString::to_string).collect();
        parts.join(" ")
    }
}

/// The top-left corner of `ranges` (which need not be a cell of any).
pub(crate) fn anchor_of(ranges: &[CellRange]) -> CellRef {
    let row = ranges.iter().map(|r| r.start.row).min().unwrap_or(0);
    let col = ranges.iter().map(|r| r.start.col).min().unwrap_or(0);
    CellRef::new(row, col)
}

/// What conditional formats do to one cell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConditionalLook {
    /// Laid over the cell's own style.
    pub style: StylePatch,
    /// The number format the cell shows in instead of its own.
    pub number_format: Option<NumberFormat>,
    pub bar: Option<BarLook>,
    pub icon: Option<IconLook>,
    /// A bar or icon set asks for the value not to be shown.
    pub hide_value: bool,
}

impl ConditionalLook {
    /// Whether it colours the cell's text: then the colour of the number
    /// format's section (`[Red]`), which goes before the cell's own font
    /// colour, does not show, as in Excel.
    pub fn colors_text(&self) -> bool {
        matches!(self.style.font_color, Some(Some(_)))
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A data bar as one cell draws it. Places across the cell run from 0 at
/// its left edge to 1 at its right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLook {
    /// Where the bar starts and ends (`start <= end`).
    pub start: f32,
    pub end: f32,
    pub color: Color,
    /// The bar's outline, if it has one.
    pub border: Option<Color>,
    /// A gradient from the bar's colour at its base to nearly white at its
    /// tip, rather than a solid fill.
    pub gradient: bool,
    /// The bar grows to the left (its base is at `end`).
    pub leftward: bool,
    /// The bar grows the way its sheet runs, having no direction of its
    /// own: it is given here as on a sheet from left to right.
    pub with_sheet: bool,
    /// Where the axis is drawn across the cell, and its colour.
    pub axis: Option<(f32, Color)>,
}

impl BarLook {
    /// The bar as a sheet that runs `right_to_left` or not draws it: one
    /// that grows the way its sheet runs starts at the cell's right
    /// there, as Excel 365 draws it.
    #[must_use]
    pub fn on_sheet(mut self, right_to_left: bool) -> Self {
        if self.with_sheet && right_to_left {
            (self.start, self.end) = (1. - self.end, 1. - self.start);
            self.leftward = !self.leftward;
            self.axis = self.axis.map(|(at, color)| (1. - at, color));
        }
        self
    }

    /// How much of the cell's width the bar covers.
    pub fn length(&self) -> f32 {
        self.end - self.start
    }

    /// The colour of the bar's tip, which a gradient fades to: nine
    /// tenths of the way to white, as Excel draws it.
    pub fn tip_color(&self) -> Color {
        if self.gradient {
            blend(self.color, Color::rgb(0xFFFFFF), 0.9)
        } else {
            self.color
        }
    }
}

/// An icon as one cell draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconLook {
    pub style: IconStyle,
    /// Which icon of the style, lowest first.
    pub index: usize,
}

/// Fills in the attributes `from` sets that `into` does not yet.
pub(crate) fn fill_missing(into: &mut StylePatch, from: &StylePatch) {
    fn fill<T: Copy>(into: &mut Option<T>, from: Option<T>) {
        if into.is_none() {
            *into = from;
        }
    }
    fill(&mut into.bold, from.bold);
    fill(&mut into.italic, from.italic);
    fill(&mut into.underline, from.underline);
    fill(&mut into.strikethrough, from.strikethrough);
    fill(&mut into.font_color, from.font_color);
    // A fill comes whole: not one's colour in another's pattern.
    if (into.fill, into.fill_pattern) == (None, None) {
        into.fill = from.fill;
        into.fill_pattern = from.fill_pattern;
        into.fill_background = from.fill_background;
    }
    fill(&mut into.h_align, from.h_align);
    fill(&mut into.v_align, from.v_align);
    fill(&mut into.left, from.left);
    fill(&mut into.right, from.right);
    fill(&mut into.top, from.top);
    fill(&mut into.bottom, from.bottom);
}

/// The colour `t` (0 to 1) of the way from `a` to `b`.
pub(crate) fn blend(a: Color, b: Color, t: f64) -> Color {
    let t = t.clamp(0., 1.);
    let channel = |shift: u32| {
        let (x, y) = (
            f64::from((a.to_rgb() >> shift) & 0xff),
            f64::from((b.to_rgb() >> shift) & 0xff),
        );
        ((x + (y - x) * t).round() as u32) << shift
    };
    Color::rgb(channel(16) | channel(8) | channel(0))
}

/// The `p`-th percentile (0 to 1) of sorted numbers, interpolating
/// between neighbours as `PERCENTILE.INC` does.
pub(crate) fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = p.clamp(0., 1.) * (sorted.len() - 1) as f64;
    let (lo, hi) = (rank.floor() as usize, rank.ceil() as usize);
    let (a, b) = (sorted[lo], sorted[hi]);
    Some(a + (b - a) * (rank - lo as f64))
}

/// The parts of `range` outside `cut`, top band first, then the left and
/// right of the rows they share, then the bottom band.
pub(crate) fn subtract(range: CellRange, cut: CellRange) -> Vec<CellRange> {
    let rows = (
        range.start.row.max(cut.start.row),
        range.end.row.min(cut.end.row),
    );
    let cols = (
        range.start.col.max(cut.start.col),
        range.end.col.min(cut.end.col),
    );
    if rows.0 > rows.1 || cols.0 > cols.1 {
        return vec![range];
    }
    let mut out = Vec::new();
    let block = |r0, c0, r1, c1| CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
    if range.start.row < rows.0 {
        out.push(block(
            range.start.row,
            range.start.col,
            rows.0 - 1,
            range.end.col,
        ));
    }
    if range.start.col < cols.0 {
        out.push(block(rows.0, range.start.col, rows.1, cols.0 - 1));
    }
    if cols.1 < range.end.col {
        out.push(block(rows.0, cols.1 + 1, rows.1, range.end.col));
    }
    if rows.1 < range.end.row {
        out.push(block(
            rows.1 + 1,
            range.start.col,
            range.end.row,
            range.end.col,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    #[test]
    fn names_round_trip() {
        for (c, name) in Comparison::ALL {
            assert_eq!(Comparison::from_name(name), Some(c));
            assert_eq!(c.name(), name);
        }
        for (p, name) in TimePeriod::ALL {
            assert_eq!(TimePeriod::from_name(name), Some(p));
        }
        for (k, name) in ThresholdKind::ALL {
            assert_eq!(ThresholdKind::from_name(name), Some(k));
            assert_eq!(k.name(), name);
        }
        for (s, name) in IconStyle::ALL {
            assert_eq!(IconStyle::from_name(name), Some(s));
            assert_eq!(s.name(), name);
        }
        for m in [
            TextMatch::Contains,
            TextMatch::NotContains,
            TextMatch::BeginsWith,
            TextMatch::EndsWith,
        ] {
            assert_eq!(TextMatch::from_name(m.name()), Some(m));
        }
        assert_eq!(IconStyle::Quarters5.count(), 5);
        assert_eq!(IconStyle::Rating4.count(), 4);
        assert_eq!(IconStyle::Flags3.count(), 3);
    }

    #[test]
    fn icon_sets_spread_by_percent() {
        let set = IconSet::new(IconStyle::Arrows3);
        let values: Vec<&str> = set
            .thresholds
            .iter()
            .map(|t| t.threshold.value.as_str())
            .collect();
        assert_eq!(values, ["0", "33", "67"]);
        assert_eq!(IconSet::new(IconStyle::Rating5).thresholds.len(), 5);
    }

    #[test]
    fn implied_formulas_are_excels() {
        let a = CellRef::new(1, 0); // A2
        let contains = Rule::Text {
            op: TextMatch::Contains,
            text: "say \"hi\"".into(),
        };
        assert_eq!(
            contains.implied_formula(a).unwrap(),
            "NOT(ISERROR(SEARCH(\"say \"\"hi\"\"\",A2)))"
        );
        let begins = Rule::Text {
            op: TextMatch::BeginsWith,
            text: "ab".into(),
        };
        assert_eq!(
            begins.implied_formula(a).unwrap(),
            "LEFT(A2,LEN(\"ab\"))=\"ab\""
        );
        assert_eq!(
            Rule::Blanks { not: false }.implied_formula(a).unwrap(),
            "LEN(TRIM(A2))=0"
        );
        assert_eq!(Rule::Expression("A1".into()).implied_formula(a), None);
    }

    #[test]
    fn rules_describe_themselves() {
        let between = Rule::CellIs {
            op: Comparison::Between,
            value: "1".into(),
            second: Some("5".into()),
        };
        assert_eq!(between.to_string(), "Cell value between 1 and 5");
        let gt = Rule::CellIs {
            op: Comparison::Greater,
            value: "100".into(),
            second: None,
        };
        assert_eq!(gt.to_string(), "Cell value > 100");
        let top = Rule::Top {
            bottom: false,
            percent: true,
            rank: 10,
        };
        assert_eq!(top.to_string(), "Top 10%");
        assert_eq!(
            Rule::Expression("$B2>100".into()).to_string(),
            "Formula: =$B2>100"
        );
    }

    #[test]
    fn formulas_are_listed_for_moving() {
        let mut scale = Rule::ColorScale(vec![
            ScalePoint {
                threshold: Threshold::min(),
                color: Color::rgb(0xff0000),
            },
            ScalePoint {
                threshold: Threshold::new(ThresholdKind::Formula, "$A$1"),
                color: Color::rgb(0x00ff00),
            },
        ]);
        assert_eq!(scale.formulas(), [&"$A$1".to_owned()]);
        for f in scale.formulas_mut() {
            *f = "$B$1".into();
        }
        assert_eq!(scale.formulas(), [&"$B$1".to_owned()]);
        assert!(!scale.has_format());
    }

    #[test]
    fn anchors_are_the_top_left_corner() {
        let rule = ConditionalRule::new(
            vec![range("C3:D9"), range("B5:B6")],
            Rule::Blanks { not: false },
            StylePatch::default(),
        );
        assert_eq!(rule.anchor().to_string(), "B3");
        assert_eq!(rule.ranges_text(), "C3:D9 B5:B6");
        assert!(rule.contains("B6".parse().unwrap()));
        assert!(!rule.contains("B3".parse().unwrap()));
    }

    #[test]
    fn subtracting_ranges() {
        let parts = |a: &str, b: &str| -> Vec<String> {
            subtract(range(a), range(b))
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(parts("A1:C3", "E5"), ["A1:C3"]);
        assert_eq!(parts("A1:C3", "B2"), ["A1:C1", "A2", "C2", "A3:C3"]);
        assert_eq!(parts("A1:C3", "A1:C1"), ["A2:C3"]);
        assert_eq!(parts("A1:C3", "A1:Z9"), Vec::<String>::new());
        assert_eq!(parts("B2:B9", "A5:C5"), ["B2:B4", "B6:B9"]);
    }

    #[test]
    fn blending_and_percentiles() {
        let (a, b) = (Color::rgb(0x000000), Color::rgb(0xff8040));
        assert_eq!(blend(a, b, 0.), a);
        assert_eq!(blend(a, b, 1.), b);
        assert_eq!(blend(a, b, 0.5), Color::rgb(0x804020));
        let sorted = [1., 2., 3., 4., 5.];
        assert_eq!(percentile(&sorted, 0.5), Some(3.));
        assert_eq!(percentile(&sorted, 0.1), Some(1.4));
        assert_eq!(percentile(&[], 0.5), None);

        let mut patch = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        fill_missing(
            &mut patch,
            &StylePatch {
                bold: Some(false),
                italic: Some(true),
                ..StylePatch::default()
            },
        );
        assert_eq!((patch.bold, patch.italic), (Some(true), Some(true)));
    }
}
