//! Excel's 36 sparkline styles, the gallery on its Sparkline tab: seven
//! of a group's colours each (all but the axis), most of them theme
//! colours. Read from Excel 365 for Windows, which wrote each style's
//! colours into a file when the gallery item was picked
//! (`tools/oracle/windows/make-sparklines.ps1`).

// The tints are spelt as Excel writes them.
#![allow(clippy::excessive_precision)]

use crate::{Color, SparklineColors};

/// A colour of a style: a theme colour with its tint, as Excel writes
/// it, or a fixed one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StyleColor {
    Theme(u8, f64),
    Rgb(u32),
}

impl StyleColor {
    /// The colour in the theme `theme` (light 1, dark 1, light 2, dark 2,
    /// six accents, in the order files number them).
    pub fn resolve(self, theme: &[u32]) -> Color {
        match self {
            Self::Rgb(rgb) => Color::rgb(rgb),
            Self::Theme(index, tint) => {
                let base = theme
                    .get(usize::from(index))
                    .copied()
                    .unwrap_or(super::table_styles::OFFICE_THEME[usize::from(index) % 12]);
                Color::themed(index, tint, crate::style::tint_rgb(base, tint))
            }
        }
    }
}

/// One style of the gallery.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SparklineStyle {
    /// As Excel's gallery names it, after "Sparkline Style".
    pub name: &'static str,
    pub series: StyleColor,
    pub negative: StyleColor,
    pub markers: StyleColor,
    pub first: StyleColor,
    pub last: StyleColor,
    pub high: StyleColor,
    pub low: StyleColor,
}

impl SparklineStyle {
    /// `colors` with this style's seven colours in the theme `theme`; the
    /// axis keeps its colour, as in Excel.
    pub fn apply(&self, colors: SparklineColors, theme: &[u32]) -> SparklineColors {
        let c = |s: StyleColor| s.resolve(theme);
        SparklineColors {
            series: c(self.series),
            negative: c(self.negative),
            axis: colors.axis,
            markers: c(self.markers),
            first: c(self.first),
            last: c(self.last),
            high: c(self.high),
            low: c(self.low),
        }
    }
}

// The tints Excel writes for its shades.
const DARKER_50: f64 = -0.499984740745262;
const DARKER_25: f64 = -0.249977111117893;
const LIGHTER_25: f64 = 0.249977111117893;
const LIGHTER_35: f64 = 0.34998626667073579;
const LIGHTER_40: f64 = 0.39997558519241921;
const LIGHTER_50: f64 = 0.499984740745262;
const LIGHTER_80: f64 = 0.79998168889431442;

const fn theme(index: u8, tint: f64) -> StyleColor {
    StyleColor::Theme(index, tint)
}

const fn rgb(rgb: u32) -> StyleColor {
    StyleColor::Rgb(rgb)
}

/// One style in the colours listed: series, negative, markers, first,
/// last, high and low.
const fn style(name: &'static str, c: [StyleColor; 7]) -> SparklineStyle {
    SparklineStyle {
        name,
        series: c[0],
        negative: c[1],
        markers: c[2],
        first: c[3],
        last: c[4],
        high: c[5],
        low: c[6],
    }
}

/// Accent `n` (0 to 5) and the one after it, as theme colour numbers.
const fn accents(n: u8) -> (u8, u8) {
    (4 + n, 4 + (n + 1) % 6)
}

const fn darker_50(name: &'static str, n: u8) -> SparklineStyle {
    let (a, next) = accents(n);
    style(
        name,
        [
            theme(a, DARKER_50),
            theme(next, 0.),
            theme(a, DARKER_50),
            theme(a, LIGHTER_40),
            theme(a, LIGHTER_40),
            theme(a, 0.),
            theme(a, 0.),
        ],
    )
}

const fn darker_25(name: &'static str, n: u8) -> SparklineStyle {
    let (a, next) = accents(n);
    let points = theme(next, DARKER_25);
    style(
        name,
        [
            theme(a, DARKER_25),
            theme(next, 0.),
            points,
            points,
            points,
            points,
            points,
        ],
    )
}

const fn plain(name: &'static str, n: u8) -> SparklineStyle {
    let (a, next) = accents(n);
    let points = theme(a, DARKER_25);
    style(
        name,
        [
            theme(a, 0.),
            theme(next, 0.),
            points,
            points,
            points,
            points,
            points,
        ],
    )
}

const fn lighter_40(name: &'static str, n: u8) -> SparklineStyle {
    let (a, _) = accents(n);
    style(
        name,
        [
            theme(a, LIGHTER_40),
            theme(0, DARKER_50),
            theme(a, LIGHTER_80),
            theme(a, DARKER_25),
            theme(a, DARKER_25),
            theme(a, DARKER_50),
            theme(a, DARKER_50),
        ],
    )
}

/// A series colour with every point in one other colour.
const fn two(name: &'static str, series: StyleColor, points: StyleColor) -> SparklineStyle {
    style(
        name,
        [series, points, points, points, points, points, points],
    )
}

/// The gallery, in Excel's order: six rows of six, left to right.
pub const SPARKLINE_STYLES: [SparklineStyle; 36] = [
    darker_50("Accent 1, Darker 50%", 0),
    darker_50("Accent 2, Darker 50%", 1),
    darker_50("Accent 3, Darker 50%", 2),
    darker_50("Accent 4, Darker 50%", 3),
    darker_50("Accent 5, Darker 50%", 4),
    darker_50("Accent 6, Darker 50%", 5),
    darker_25("Accent 1, Darker 25%", 0),
    darker_25("Accent 2, Darker 25%", 1),
    darker_25("Accent 3, Darker 25%", 2),
    darker_25("Accent 4, Darker 25%", 3),
    darker_25("Accent 5, Darker 25%", 4),
    darker_25("Accent 6, Darker 25%", 5),
    plain("Accent 1", 0),
    plain("Accent 2", 1),
    plain("Accent 3", 2),
    plain("Accent 4", 3),
    plain("Accent 5", 4),
    plain("Accent 6", 5),
    lighter_40("Accent 1, Lighter 40%", 0),
    lighter_40("Accent 2, Lighter 40%", 1),
    lighter_40("Accent 3, Lighter 40%", 2),
    lighter_40("Accent 4, Lighter 40%", 3),
    lighter_40("Accent 5, Lighter 40%", 4),
    lighter_40("Accent 6, Lighter 40%", 5),
    two("Dark #1", theme(3, LIGHTER_50), theme(1, LIGHTER_25)),
    two("Dark #2", theme(3, LIGHTER_35), theme(0, DARKER_25)),
    two("Dark #3", rgb(0x323232), rgb(0xD00000)),
    two("Dark #4", rgb(0x000000), rgb(0x0070C0)),
    two("Dark #5", rgb(0x376092), rgb(0xD00000)),
    two("Dark #6", rgb(0x0070C0), rgb(0x000000)),
    style(
        "Colorful #1",
        [
            rgb(0x5F5F5F),
            rgb(0xFFB620),
            rgb(0xD70077),
            rgb(0x5687C2),
            rgb(0x359CEB),
            rgb(0x56BE79),
            rgb(0xFF5055),
        ],
    ),
    style(
        "Colorful #2",
        [
            rgb(0x5687C2),
            rgb(0xFFB620),
            rgb(0xD70077),
            rgb(0x777777),
            rgb(0x359CEB),
            rgb(0x56BE79),
            rgb(0xFF5055),
        ],
    ),
    style(
        "Colorful #3",
        [
            rgb(0xC6EFCE),
            rgb(0xFFC7CE),
            rgb(0x8CADD6),
            rgb(0xFFDC47),
            rgb(0xFFEB9C),
            rgb(0x60D276),
            rgb(0xFF5367),
        ],
    ),
    style(
        "Colorful #4",
        [
            rgb(0x00B050),
            rgb(0xFF0000),
            rgb(0x0070C0),
            rgb(0xFFC000),
            rgb(0xFFC000),
            rgb(0x00B050),
            rgb(0xFF0000),
        ],
    ),
    style(
        "Colorful #5",
        [
            theme(3, 0.),
            theme(9, 0.),
            theme(8, 0.),
            theme(4, 0.),
            theme(5, 0.),
            theme(6, 0.),
            theme(7, 0.),
        ],
    ),
    style(
        "Colorful #6",
        [
            theme(3, 0.),
            theme(4, 0.),
            theme(9, 0.),
            theme(5, 0.),
            theme(6, 0.),
            theme(7, 0.),
            theme(8, 0.),
        ],
    ),
];

/// The tints of each column of Excel's theme colour palette, light 1,
/// dark 1, light 2, dark 2 and the accents, under the colour itself: the
/// shades the palette offers, as Excel writes them.
pub fn theme_palette_tints(index: u8) -> [f64; 5] {
    match index {
        0 => [
            -0.049989318521683403,
            -0.14999847407452621,
            DARKER_25,
            -0.34998626667073579,
            DARKER_50,
        ],
        1 => [
            LIGHTER_50,
            LIGHTER_35,
            LIGHTER_25,
            0.14999847407452621,
            0.049989318521683403,
        ],
        2 => [
            -0.099978637043366805,
            DARKER_25,
            DARKER_50,
            -0.749992370372631,
            -0.89999084444715716,
        ],
        _ => [
            LIGHTER_80,
            0.59999389629810485,
            LIGHTER_40,
            DARKER_25,
            DARKER_50,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::table_styles::OFFICE_THEME;

    #[test]
    fn the_default_colours_are_the_dark_5_style() {
        let style = SPARKLINE_STYLES
            .iter()
            .find(|s| s.name == "Dark #5")
            .unwrap();
        let colors = SparklineColors::default();
        assert_eq!(style.apply(colors, &OFFICE_THEME), colors);
    }

    #[test]
    fn a_style_resolves_theme_colours_with_their_tints_and_keeps_the_axis() {
        let colors = SparklineColors {
            axis: Color::rgb(0xFF0000),
            ..SparklineColors::default()
        };
        let styled = SPARKLINE_STYLES[0].apply(colors, &OFFICE_THEME);
        assert_eq!(styled.axis.to_rgb(), 0xFF0000);
        let (index, tint) = styled.series.theme().unwrap();
        assert_eq!(index, 4);
        assert!((tint - DARKER_50).abs() < 1e-6);
        assert_eq!(
            styled.series.to_rgb(),
            crate::style::tint_rgb(0x4472C4, tint)
        );
        // Accent 6's negative points wrap round to accent 1.
        assert_eq!(SPARKLINE_STYLES[5].negative, StyleColor::Theme(4, 0.));
        // Another theme gives other colours.
        let mut other = OFFICE_THEME;
        other[4] = 0x123456;
        let styled = SPARKLINE_STYLES[12].apply(colors, &other);
        assert_eq!(styled.series.to_rgb(), 0x123456);
    }
}
