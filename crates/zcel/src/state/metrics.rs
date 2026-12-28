//! Excel's arithmetic for the size of the grid: how points become pixels,
//! how tall a row of a font is, how wide a column of so many characters
//! is, and how wide the row headers are. All of it is measured from Excel
//! 365 for Windows (see `docs/design.md`, sections 3.6, 3.7 and 5.2) and
//! none of it needs a window, so it is tested here against Excel's own
//! numbers.
//!
//! Excel sizes everything from the workbook's default font: a column
//! width is counted in the widest digit of that font, and a row is as
//! tall as a line of it. Both are whole pixels.

/// Pixels in a point at 100 %: 96 to the inch, 72 points to the inch.
pub const PX_PER_POINT: f32 = 96. / 72.;

/// What Excel needs to know of a font, as shares of its em: how far it
/// rises above and falls below the baseline (the `OS/2` table's Windows
/// ascent and descent, which GDI reports), the room GDI asks for between
/// two lines of it (its external leading), and the advance of its widest
/// digit. `device` is the font's `VDMX` table for square pixels: at a
/// size listed there, GDI gives the ascent and descent the table says
/// and not the design ones scaled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub digit: f32,
    /// Pixels to the em, then the highest and the lowest pixel row of
    /// the font at that size (`yMax`, and `yMin`, which is negative).
    pub device: &'static [(u16, i16, i16)],
}

impl FontMetrics {
    /// Calibri's, which Aptos Narrow and Carlito share in digit width and
    /// line height: what a book is measured in before a window has told
    /// the state its font's own.
    pub const CALIBRI: Self = Self {
        ascent: 1950. / 2048.,
        descent: 550. / 2048.,
        leading: 0.,
        digit: 1038. / 2048.,
        device: &[],
    };

    /// The metrics of a font from its own tables, in its design units:
    /// `win` is the `OS/2` table's Windows ascent and descent, `hhea`
    /// the `hhea` table's ascender, descender (negative) and line gap.
    /// The external leading is GDI's: what of the line gap the Windows
    /// ascent and descent do not already hold. `digit` is the share of
    /// the em its widest digit advances by.
    pub fn from_tables(
        units_per_em: u16,
        win: (u16, u16),
        hhea: (i16, i16, i16),
        device: &'static [(u16, i16, i16)],
        digit: f32,
    ) -> Self {
        let units = f32::from(units_per_em.max(1));
        let (win_ascent, win_descent) = (f32::from(win.0), f32::from(win.1));
        let (ascender, descender, gap) = (f32::from(hhea.0), f32::from(hhea.1), f32::from(hhea.2));
        let held = (win_ascent + win_descent) - (ascender - descender);
        Self {
            ascent: win_ascent / units,
            descent: win_descent / units,
            leading: (gap - held).max(0.) / units,
            digit,
            device,
        }
    }
}

/// A size in points as pixels at 100 %, unrounded: 11 points are 14.67.
pub fn points_to_px(points: f32) -> f32 {
    points * PX_PER_POINT
}

/// Rounds half up, as GDI rounds a size to whole pixels.
pub fn round(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// The height in pixels of a row of text in a font of `points`, on a
/// screen of `px_per_point`: Excel's rule, found from 790 rows measured
/// in Excel 365 (`tools/themes/row-heights.tsv` and
/// `row-heights-by-size.tsv`), in whole pixels of the font at its
/// whole-pixel size, as GDI gives them.
///
/// Above the baseline the row keeps the em or the ascent, whichever is
/// taller, with the font's external leading less a pixel shared out: the
/// smaller half over the em, the larger over the ascent. Below it keeps
/// the descent and as much again as the top is taller than the em. Then
/// a pixel for the gridline. Calibri 11 at 100 % has no leading and an
/// ascent under its em: 15 + 4 + 1 = 20 pixels, Excel's 15 points.
///
/// GDI's ascent and descent are the font's `VDMX` row for the size where
/// it has one, and its Windows ascent and descent scaled and rounded
/// where it has none.
pub fn row_px(font: FontMetrics, points: f32, px_per_point: f32) -> f32 {
    let em = round(points * px_per_point).max(1.);
    let listed = font.device.iter().find(|row| f32::from(row.0) == em);
    let (ascent, descent) = match listed {
        Some((_, highest, lowest)) => (f32::from(*highest), -f32::from(*lowest)),
        None => (round(font.ascent * em), round(font.descent * em)),
    };
    let leading = (round(font.leading * em) - 1.).max(0.);
    let top = (em + (leading / 2.).floor()).max(ascent + (leading / 2.).ceil());
    2. * top - em + descent + 1.
}

/// The width in device pixels of the widest digit of a font of `points`
/// on a screen of `scale` device pixels to the logical one, whole and at
/// least one: 7 for Calibri 11 at 100 % and 13 at 175 %.
pub fn digit_px(font: FontMetrics, points: f32, scale: f32) -> f32 {
    round(font.digit * points_to_px(points) * scale).max(1.)
}

/// What a column spends besides its characters when a digit is `digit`
/// pixels wide: two pixels of padding to the quarter digit on each side
/// and the gridline. Five pixels for a 7-pixel digit.
pub fn col_padding(digit: f32) -> f32 {
    2. * (digit / 4.).ceil() + 1.
}

/// The width in pixels of a column nobody has resized: eight digits and
/// the padding, rounded up to a multiple of eight pixels. 64 for a
/// 7-pixel digit.
pub fn default_col_px(digit: f32) -> f32 {
    base_col_px(8, digit)
}

/// The width in pixels of a column nobody has resized on a sheet whose
/// file sets `baseColWidth` to `digits`: as [`default_col_px`], which is
/// the base of eight.
pub fn base_col_px(digits: u32, digit: f32) -> f32 {
    zcel_core::print::base_col_px(digits, digit)
}

/// The pixels a column takes whose width a file stores as `stored`
/// (characters of the default font's digit, padding included, to a
/// 256th): `Truncate((256 * width + Truncate(128 / digit)) / 256 * digit)`,
/// the formula of ECMA-376 that Excel follows.
pub fn stored_to_px(stored: f32, digit: f32) -> f32 {
    ((256. * stored + (128. / digit).floor()) / 256. * digit).floor()
}

/// The width a file stores for a column `px` pixels wide: its pixels in
/// digits, cut to a 256th, as Excel writes it. [`stored_to_px`] gives the
/// same pixels back.
pub fn px_to_stored(px: f32, digit: f32) -> f32 {
    (px / digit * 256.).floor() / 256.
}

/// The pixels a column of `chars` characters takes, as Excel's Column
/// Width dialog counts them: whole pixels of digits, then the padding. A
/// width below one character is that share of a one-character column.
pub fn chars_to_px(chars: f32, digit: f32) -> f32 {
    let padding = col_padding(digit);
    if chars < 1. {
        round(chars * (digit + padding))
    } else {
        round(chars * digit) + padding
    }
}

/// The characters Excel's Column Width dialog shows for a column `px`
/// pixels wide, to a hundredth: 8.43 for 64 pixels of a 7-pixel digit.
pub fn px_to_chars(px: f32, digit: f32) -> f32 {
    let padding = col_padding(digit);
    let chars = if px < digit + padding {
        px / (digit + padding)
    } else {
        (px - padding) / digit
    };
    (chars * 100.).round() / 100.
}

/// The pixels a row of `points` takes at 100 %; see [`cut`].
pub fn height_px(points: f32) -> f32 {
    cut(points_to_px(points))
}

/// A height in pixels cut to whole pixels as Excel cuts it: down, unless
/// it is nearly the next pixel. Of heights loaded from a file on a 168
/// dpi screen, 23.80 pixels showed as 23, 24.85 as 24 and 47.83 as 47,
/// but 23.92 as 24 and 46.90 as 47: the turn is between .85 and .90 of
/// a pixel, and is taken here as seven eighths.
pub fn cut(px: f32) -> f32 {
    (px + 0.125).floor()
}

/// The points of a row `px` pixels high at 100 %.
pub fn px_to_points(px: f32) -> f32 {
    px / PX_PER_POINT
}

/// The room kept before and after a line of turned text along it, in
/// device pixels, where the font's widest digit is `digit` of them.
pub fn turned_pad(digit: f32) -> f32 {
    (digit / 4.).ceil()
}

/// The device pixels a row takes for a line of text turned by `degrees`:
/// `width` is the letters' advances, each in whole pixels, and `line` the
/// height of the line. Excel's rule, found from 1344 rows it fitted at
/// 175 % (`tools/themes/turned-row-heights.tsv` holds those of the fonts
/// whose advances are known to the pixel).
pub fn turned_px(degrees: i16, width: f32, line: f32, digit: f32) -> f32 {
    let pad = turned_pad(digit);
    if degrees.abs() == 90 {
        return width + 2. * pad + 1. + (width / 52.).floor().max(2.);
    }
    let angle = f32::from(degrees.abs()).to_radians();
    // A half stays one, whatever the sine of 30 degrees comes out as.
    let round = |v: f32| round(v + 1e-3);
    round(width * angle.sin() + line * angle.cos()) + 2. * round(pad * angle.sin()) + 1.
}

/// The device pixels a row takes for stacked letters whose lines are
/// `letters` high together, raised by an indent of `indent` steps on a
/// screen of `scale` device pixels to the logical one.
pub fn stacked_px(letters: f32, indent: u8, scale: f32) -> f32 {
    letters + 2. + f32::from(indent) * (9. * scale).floor()
}

/// How much wider than its letters GDI's slanted text of a font of
/// `points` is taken to be on each side: Excel's columns and rows have
/// that much more room for italics, to two pixels.
pub fn italic_overhang(font: FontMetrics, points: f32, px_per_point: f32) -> f32 {
    let em = round(points * px_per_point).max(1.);
    round(round(font.ascent * em) * 11.0_f32.to_radians().tan())
}

/// The device pixels of a column Excel fits to a line of level or slanted
/// text that takes `across` of them: the padding of its font, whose widest
/// digit is `digit` of them, the gridline, and a fiftieth more. Measured
/// at 175 % (`tools/themes/fitted-col-widths.tsv`).
pub fn fitted_col_px(across: f32, digit: f32) -> f32 {
    let across = round(across);
    across + (across / 52.).floor().max(2.) + 2. * turned_pad(digit) + 1.
}

/// How far across a line of text turned by `degrees` takes, from its
/// `width`, its `line`'s height and the overhang of its italics.
pub fn turned_across(degrees: i16, width: f32, line: f32, overhang: f32) -> f32 {
    let (sin, cos) = f32::from(degrees.abs()).to_radians().sin_cos();
    (width + 1.5 * overhang) * cos + (line + overhang) * sin
}

/// The device pixels of a column Excel fits to `lines` lines of upright
/// text side by side, or columns of `stacked` letters.
pub fn upright_col_px(lines: usize, line: f32, digit: f32, stacked: bool) -> f32 {
    let gridline = if stacked && lines == 1 { 1. } else { 2. };
    lines as f32 * line + 2. * turned_pad(digit) + gridline
}

/// How many lines of upright or stacked text, each `line` high, a column
/// of `col` device pixels has room for side by side: at least one.
pub fn turned_lines(col: f32, line: f32, digit: f32) -> usize {
    ((col - 2. * turned_pad(digit) - 1.) / line).floor().max(1.) as usize
}

/// How many lines text takes at a width of `room`: broken after spaces,
/// and inside a word that has a line to itself. `letters` are its letters
/// and their advances.
fn lines_at(letters: &[(char, f32)], room: f32) -> usize {
    broken(letters, room).0
}

/// [`lines_at`], and how wide the widest line is without the spaces it
/// ends in. A line break ends a line at any width.
pub fn broken(letters: &[(char, f32)], room: f32) -> (usize, f32) {
    let (mut lines, mut widest) = (0, 0.0_f32);
    for paragraph in letters.split(|(c, _)| *c == '\n') {
        lines += 1;
        let mut x = 0.;
        for word in paragraph.split_inclusive(|(c, _)| *c == ' ') {
            let shown: f32 = word.iter().filter(|(c, _)| *c != ' ').map(|l| l.1).sum();
            if x > 0. && x + shown > room {
                lines += 1;
                x = 0.;
            }
            for (c, wide) in word {
                if x > 0. && x + wide > room && *c != ' ' {
                    lines += 1;
                    x = 0.;
                }
                x += wide;
                if *c != ' ' {
                    widest = widest.max(x);
                }
            }
        }
    }
    (lines, widest)
}

/// The least width at which upright text wraps into no more than `lines`
/// lines, in whole pixels: what Excel makes a row tall enough for.
pub fn narrowest(letters: &[(char, f32)], lines: usize) -> f32 {
    let whole: f32 = letters.iter().map(|l| l.1).sum();
    let widest = letters.iter().map(|l| l.1).fold(0., f32::max);
    let (mut low, mut high) = (widest.floor(), whole.ceil());
    while low < high {
        let middle = ((low + high) / 2.).floor();
        if lines_at(letters, middle) <= lines {
            high = middle;
        } else {
            low = middle + 1.;
        }
    }
    low
}

/// The most letters a column of wrapped stacked `text` holds when it is
/// broken into as few letters a column as `lines` columns allow.
pub fn stacked_letters(text: &str, lines: usize) -> usize {
    let (mut low, mut high) = (1, text.chars().count().max(1));
    while low < high {
        let middle = usize::midpoint(low, high);
        if zcel_core::turned::stack_columns(text, middle).len() <= lines {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

/// How many digits the row headers have room for when `last_row` (from
/// one) is the last row on screen: its digits, and never fewer than
/// three.
pub fn header_digits(last_row: u32) -> u32 {
    (last_row.max(1).ilog10() + 1).max(3)
}

/// The width in pixels of the row headers: a column of `digits`
/// characters. 26 pixels for three 7-pixel digits, and 7 more for each
/// further digit.
pub fn header_px(digits: u32, digit: f32) -> f32 {
    digits as f32 * digit + col_padding(digit)
}

/// The space between the outline bar's buttons and its edges, in device
/// pixels (`docs/design.md`, 3.18).
pub const OUTLINE_MARGIN_D: f32 = 2.;

/// How thick a bracket of the outline bar is and how wide a dot, in
/// device pixels.
pub const OUTLINE_LINE_D: f32 = 2.;

/// How long the foot at the end of a bracket is, in device pixels.
pub const OUTLINE_TICK_D: f32 = 6.;

/// The side in device pixels of a button of the outline bar at `zoom` on
/// a screen of `scale` device pixels to the logical one, where the column
/// headers are `header` device pixels high: a face of 16.5 logical pixels
/// that grows with the zoom, inside two lines of one device pixel on each
/// side, and never taller than a header less a pixel. Measured in Excel
/// at 175 %: 33 at 100 % zoom, 62 at 200 % and 16 at 50 %.
pub fn outline_button_d(zoom: f32, scale: f32, header: f32) -> f32 {
    (round(16.5 * zoom * scale) + 4.).min(header - 1.).max(5.)
}

/// How far into a button's square of `side` device pixels the bracket of
/// its level runs: 13 of 33, 28 of 62, 5 of 16.
pub fn outline_rail_d(side: f32) -> f32 {
    ((side - 7.) / 2.).ceil().max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screen Excel was measured on: 168 dpi (175 %).
    const MEASURED: f32 = 168. / 72.;

    const ARIAL: FontMetrics = FontMetrics {
        ascent: 1854. / 2048.,
        descent: 434. / 2048.,
        leading: 0.,
        digit: 1139. / 2048.,
        device: &[],
    };
    const TAHOMA: FontMetrics = FontMetrics {
        ascent: 2049. / 2048.,
        descent: 423. / 2048.,
        leading: 0.,
        digit: 1118. / 2048.,
        device: &[],
    };
    const CAMBRIA: FontMetrics = FontMetrics {
        ascent: 1946. / 2048.,
        descent: 455. / 2048.,
        leading: 0.,
        digit: 1134. / 2048.,
        device: &[],
    };
    const CONSOLAS: FontMetrics = FontMetrics {
        ascent: 1884. / 2048.,
        descent: 514. / 2048.,
        leading: 0.,
        digit: 1126. / 2048.,
        device: &[],
    };

    /// Font sizes in points, and beside them the height in device pixels
    /// Excel 16.0.20625 gave a row of a new workbook whose Normal style
    /// was set to the font at that size, read through COM as
    /// `Range.Height` on a 168 dpi screen on 2026-12-14.
    const SIZES: [f32; 30] = [
        6., 7., 8., 9., 10., 10.5, 11., 12., 13., 14., 15., 16., 17., 18., 19., 20., 22., 24., 26.,
        28., 30., 32., 36., 40., 44., 48., 54., 60., 66., 72.,
    ];
    const CALIBRI_ROWS: [f32; 30] = [
        19., 21., 25., 28., 30., 33., 34., 37., 39., 43., 45., 48., 52., 54., 57., 61., 66., 72.,
        78., 83., 90., 96., 108., 119., 132., 143., 161., 179., 196., 214.,
    ];
    const TAHOMA_ROWS: [f32; 30] = [
        18., 20., 24., 26., 29., 31., 32., 35., 37., 41., 43., 46., 49., 52., 54., 58., 63., 69.,
        75., 79., 85., 91., 102., 113., 125., 136., 153., 170., 187., 204.,
    ];
    const CAMBRIA_ROWS: [f32; 30] = [
        18., 21., 24., 27., 29., 32., 33., 35., 38., 41., 44., 46., 50., 52., 55., 58., 63., 69.,
        76., 80., 87., 93., 104., 115., 127., 138., 155., 172., 189., 206.,
    ];
    const CONSOLAS_ROWS: [f32; 30] = [
        19., 21., 25., 27., 30., 32., 34., 36., 39., 42., 45., 47., 51., 54., 56., 60., 65., 71.,
        77., 82., 89., 95., 106., 117., 130., 141., 159., 176., 194., 211.,
    ];
    const ARIAL_ROWS: [f32; 30] = [
        18., 20., 24., 27., 29., 31., 33., 35., 38., 41., 44., 46., 50., 52., 55., 58., 63., 70.,
        75., 80., 87., 92., 106., 116., 129., 140., 157., 176., 193., 210.,
    ];

    fn rows(font: FontMetrics) -> Vec<f32> {
        SIZES.iter().map(|s| row_px(font, *s, MEASURED)).collect()
    }

    #[test]
    fn a_row_of_calibri_is_as_tall_as_excel_makes_it_at_every_size() {
        assert_eq!(rows(FontMetrics::CALIBRI), CALIBRI_ROWS);
    }

    #[test]
    fn rows_of_other_fonts_follow_the_same_rule() {
        assert_eq!(rows(TAHOMA), TAHOMA_ROWS);
        assert_eq!(rows(CONSOLAS), CONSOLAS_ROWS);
        assert_eq!(rows(CAMBRIA), CAMBRIA_ROWS);
        // Arial is hinted, and GDI's ascent and descent for it are its
        // table's, not its design metrics at every size.
        let fonts = listed_fonts();
        let arial = fonts.iter().find(|(name, _)| name == "Arial").unwrap().1;
        assert_eq!(rows(arial), ARIAL_ROWS);
    }

    /// A font's tables as `tools/themes/font-lines.tsv` lists them.
    fn listed_fonts() -> Vec<(String, FontMetrics)> {
        let lines = include_str!("../../../../tools/themes/font-lines.tsv").lines();
        let fonts = lines.skip(1).map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let n = |i: usize| cells[i].parse::<i32>().unwrap();
            let device = cells.get(7).copied().unwrap_or_default();
            let device = device.split(',').filter(|row| !row.is_empty()).map(|row| {
                let row: Vec<i16> = row.split(':').map(|v| v.parse().unwrap()).collect();
                (u16::try_from(row[0]).unwrap(), row[1], row[2])
            });
            let device: &'static [(u16, i16, i16)] = Vec::leak(device.collect());
            let unsigned = |i| u16::try_from(n(i)).unwrap();
            let signed = |i| i16::try_from(n(i)).unwrap();
            let metrics = FontMetrics::from_tables(
                unsigned(1),
                (unsigned(2), unsigned(3)),
                (signed(4), signed(5), signed(6)),
                device,
                0.5,
            );
            (cells[0].to_owned(), metrics)
        });
        fonts.collect()
    }

    /// The rows measured in Excel: a font, its size in points and the
    /// height in pixels of a row nobody resized, on the 168 dpi screen.
    fn measured_rows() -> Vec<(String, f32, f32)> {
        let by_theme = include_str!("../../../../tools/themes/row-heights.tsv");
        let by_size = include_str!("../../../../tools/themes/row-heights-by-size.tsv");
        let mut rows = Vec::new();
        for line in by_theme.lines().chain(by_size.lines()) {
            let cells: Vec<&str> = line.split('\t').collect();
            let (font, size, height) = match cells[0] {
                "theme" | "fonts" => (cells[2], cells[3], cells[5]),
                "size" => (cells[1], cells[2], cells[3]),
                _ => continue,
            };
            let height: f32 = height.parse().unwrap();
            rows.push((
                font.to_owned(),
                size.parse().unwrap(),
                (height * MEASURED).round(),
            ));
        }
        rows
    }

    #[test]
    fn a_row_of_every_measured_font_is_as_tall_as_excel_makes_it() {
        let fonts = listed_fonts();
        let mut checked = 0;
        let mut unlisted = std::collections::BTreeSet::new();
        for (font, size, excel) in measured_rows() {
            let Some((_, metrics)) = fonts.iter().find(|(name, _)| *name == font) else {
                unlisted.insert(font);
                continue;
            };
            assert_eq!(
                row_px(*metrics, size, MEASURED),
                excel,
                "{font} {size}: {metrics:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 790);
        // Office downloads these when a book names them; their tables
        // were not there to be read.
        assert_eq!(
            unlisted.into_iter().collect::<Vec<_>>(),
            [
                "Aptos",
                "Aptos Light",
                "Aptos Narrow",
                "Arial Nova Light",
                "Neue Haas Grotesk Text Pro",
                "Raleway",
                "Trade Gothic Next Light",
                "Univers Condensed Light",
            ]
        );
    }

    #[test]
    fn a_font_hinted_for_a_size_is_as_tall_as_its_table_says_there() {
        let fonts = listed_fonts();
        let font = |name: &str| fonts.iter().find(|(n, _)| n == name).unwrap().1;
        let scaled = |font: FontMetrics| FontMetrics {
            device: &[],
            ..font
        };
        // Trebuchet MS 11, 26 pixels to the em: its design ascent and
        // descent scaled are 24 and 6, its table says 26 and 7.
        let trebuchet = font("Trebuchet MS");
        assert_eq!(row_px(trebuchet, 11., MEASURED), 34.);
        assert_eq!(row_px(scaled(trebuchet), 11., MEASURED), 33.);
        // Gill Sans MT rises over its em there, 27 pixels and 8 under:
        // the row is a pixel taller above and so a pixel taller below.
        assert_eq!(row_px(font("Gill Sans MT"), 11., MEASURED), 37.);
        // Arial 36, 84 pixels to the em, has three pixels of leading, of
        // which the row keeps two: one over the em and so one under the
        // descent, which its table makes 19.
        let arial = font("Arial");
        assert!(arial.leading > 0.);
        assert_eq!(row_px(arial, 36., MEASURED), 106.);
        assert_eq!(row_px(scaled(arial), 36., MEASURED), 105.);
        // Tahoma's table is for another character set, and is not used.
        assert!(font("Tahoma").device.is_empty());
    }

    #[test]
    fn rows_at_100_percent_are_the_heights_excel_gives() {
        // The heights Excel gives Calibri at 96 dpi, in points. Excel
        // cannot be put on a 96 dpi screen on this machine (it reads the
        // screen's 168 dpi even when Windows scales it as unaware), so
        // they were read on the 168 dpi screen from a font 4/7 the size,
        // which GDI draws at the same pixel size: Calibri 6.29 there is
        // Calibri 11 here, both 15 pixels to the em. Read through COM on
        // 2026-12-14; the rule gives every one but the smallest.
        let points = |size: f32| px_to_points(row_px(FontMetrics::CALIBRI, size, PX_PER_POINT));
        // At 11 pixels to the em (8 points) Excel's row is a pixel
        // shorter than the rule makes it, 14 pixels where the rule gives
        // 15; so it is at 10 pixels (13, not 14), and a pixel taller at 7
        // (11, not 10). The rule holds from 12 pixels up, which is every
        // size from 9 points at 96 dpi and from 6 points at 168.
        assert_eq!(points(8.), 11.25, "the rule, a pixel over Excel's 10.5");
        let known = [
            (9., 12.),
            (10., 12.75),
            (11., 15.),
            (12., 15.75),
            (14., 18.75),
            (16., 21.),
            (18., 23.25),
            (20., 26.25),
            (24., 31.5),
            (28., 36.),
            (36., 46.5),
            (48., 61.5),
            (72., 92.25),
        ];
        for (size, height) in known {
            assert_eq!(points(size), height, "Calibri {size}");
        }
        assert_eq!(row_px(FontMetrics::CALIBRI, 11., PX_PER_POINT), 20.);
    }

    #[test]
    fn the_default_column_is_64_pixels_of_a_7_pixel_digit() {
        assert_eq!(points_to_px(11.), 44. / 3.);
        assert_eq!(digit_px(FontMetrics::CALIBRI, 11., 1.), 7.);
        assert_eq!(col_padding(7.), 5.);
        assert_eq!(default_col_px(7.), 64.);
        assert_eq!(px_to_stored(64., 7.), 9.140_625);
        assert_eq!(stored_to_px(9.140_625, 7.), 64.);
        assert_eq!(px_to_chars(64., 7.), 8.43);
        // Arial 11's digit is a pixel wider, and its sheets an eighth.
        assert_eq!(digit_px(ARIAL, 11., 1.), 8.);
        assert_eq!(default_col_px(8.), 72.);
        // Read from Excel as the rows above were, at 4/7 of each size:
        // 64 pixels and 8.43 characters for Calibri 11, 72 for Arial 11,
        // and three digits of row header 26 pixels wide (their edge found
        // on the screen), seven more for each further digit.
        assert_eq!(header_px(3, digit_px(FontMetrics::CALIBRI, 11., 1.)), 26.);
    }

    #[test]
    fn default_columns_at_100_percent_are_as_wide_as_excel_makes_them() {
        // The width of a new workbook's column in pixels at 96 dpi for
        // Calibri at each size, read from Excel at 4/7 of the size on the
        // 168 dpi screen (see the rows' test above).
        let measured = [
            (9., 56.),
            (10., 64.),
            (11., 64.),
            (12., 72.),
            (16., 96.),
            (18., 104.),
            (20., 128.),
            (24., 144.),
            (28., 168.),
            (36., 208.),
            (48., 280.),
            (72., 424.),
        ];
        for (size, column) in measured {
            let digit = digit_px(FontMetrics::CALIBRI, size, 1.);
            assert_eq!(default_col_px(digit), column, "Calibri {size}");
        }
        // At 14 points (19 pixels to the em) GDI's hinted digit is 10
        // pixels where the design width rounds to 9, and Excel's column
        // is 88 where the rule gives 80; at 8 points (11 to the em) it is
        // 6 where the rule has 5, and the column 56 where the rule has 48.
        assert_eq!(default_col_px(digit_px(FontMetrics::CALIBRI, 14., 1.)), 80.);
        assert_eq!(default_col_px(10.), 88.);
        assert_eq!(default_col_px(digit_px(FontMetrics::CALIBRI, 8., 1.)), 48.);
        assert_eq!(default_col_px(6.), 56.);
    }

    #[test]
    fn default_columns_are_as_wide_as_excel_made_them_at_175_percent() {
        // `Range.Width` in device pixels of a column of a new workbook
        // whose Normal style was set to Calibri at each of `SIZES`, on
        // the 168 dpi screen.
        let measured = [
            64., 72., 88., 96., 104., 120., 120., 128., 136., 152., 160., 168., 176., 184., 192.,
            208., 224., 240., 272., 288., 304., 328., 368., 408., 448., 488., 552., 608., 672.,
            728.,
        ];
        for (i, (size, column)) in SIZES.into_iter().zip(measured).enumerate() {
            let digit = round(FontMetrics::CALIBRI.digit * size * MEASURED);
            // At 8 and 10.5 points GDI's hinted digit is a pixel wider
            // than the font's design width rounds to, and Excel's column
            // the wider for it.
            let digit = if i == 2 || i == 5 { digit + 1. } else { digit };
            assert_eq!(default_col_px(digit), column, "Calibri {size}");
        }
    }

    #[test]
    fn typed_widths_become_the_pixels_excel_gives_them() {
        // Typed into Excel's Column Width at 175 %, where the digit is
        // 13 pixels: the width in device pixels and the characters shown.
        let measured = [
            (0.1, 2., 0.09),
            (0.5, 11., 0.5),
            (1., 22., 1.),
            (2., 35., 2.),
            (5., 74., 5.),
            (8., 113., 8.),
            (8.43, 119., 8.46),
            (8.54, 120., 8.54),
            (10., 139., 10.),
            (12.3, 169., 12.31),
            (20., 269., 20.),
            (25.5, 341., 25.54),
            (100., 1309., 100.),
            (255., 3324., 255.),
        ];
        for (typed, px, shown) in measured {
            assert_eq!(chars_to_px(typed, 13.), px, "{typed} characters");
            assert_eq!(px_to_chars(px, 13.), shown, "{typed} characters");
        }
    }

    #[test]
    fn stored_widths_become_the_pixels_excel_gives_them() {
        // Forty columns of a file with widths from 5 in steps of a 16th,
        // opened in Excel at 175 % (a 13-pixel digit): `Range.Width` in
        // device pixels.
        let measured = [
            65., 66., 67., 67., 68., 69., 70., 71., 71., 72., 73., 74., 75., 76., 76., 77., 78.,
            79., 80., 80., 81., 82., 83., 84., 84., 85., 86., 87., 88., 89., 89., 90., 91., 92.,
            93., 93., 94., 95., 96., 97.,
        ];
        for (i, px) in measured.into_iter().enumerate() {
            let stored = 5. + i as f32 / 16.;
            assert_eq!(stored_to_px(stored, 13.), px, "width {stored}");
        }
        // The corpus's own widths at that digit, as Excel showed them.
        assert_eq!(stored_to_px(8.832_031, 13.), 115.);
        assert_eq!(stored_to_px(25.832_031, 14.), 362.);
    }

    #[test]
    fn heights_are_cut_to_whole_pixels_as_excel_cuts_them() {
        // Heights in points whose pixels at 168 dpi Excel showed as the
        // second number; the same cut is made at 96 dpi.
        let at_168 = |points: f32| cut(points * MEASURED);
        for (points, px) in [
            (10., 23.),
            (10.2, 23.),
            (10.25, 24.),
            (10.65, 24.),
            (10.7, 25.),
            (20.1, 47.),
            (20.5, 47.),
            (20.6, 48.),
            (39.75, 92.),
            (14.57, 34.),
        ] {
            assert_eq!(at_168(points), px, "{points} points");
        }
        // At 96 dpi, checked by giving rows on the 168 dpi screen 4/7 of
        // these heights, which are as many pixels there, fractions and all.
        assert_eq!(height_px(15.), 20.);
        assert_eq!(height_px(12.75), 17.);
        assert_eq!(height_px(39.75), 53.);
        // A default height saved on a 120 or a 168 dpi screen.
        assert_eq!(height_px(14.4), 19.);
        assert_eq!(height_px(14.57), 19.);
        assert_eq!(px_to_points(20.), 15.);
    }

    #[test]
    fn the_outline_bars_buttons_are_as_big_as_excel_draws_them() {
        // Excel at 175 %, by zoom: the header's height, the button's side
        // and where its level's bracket runs, in device pixels.
        for (zoom, header, side, rail) in [
            (1., 34., 33., 13.),
            (2., 68., 62., 28.),
            (0.5, 17., 16., 5.),
        ] {
            assert_eq!(outline_button_d(zoom, 1.75, header), side, "zoom {zoom}");
            assert_eq!(outline_rail_d(side), rail, "zoom {zoom}");
        }
        // At 100 % scale the header's 20 pixels cap it at 19.
        assert_eq!(outline_button_d(1., 1., 20.), 19.);
    }

    #[test]
    fn row_headers_widen_with_the_digits_of_the_last_row_on_screen() {
        assert_eq!(header_digits(1), 3);
        assert_eq!(header_digits(999), 3);
        assert_eq!(header_digits(1000), 4);
        assert_eq!(header_digits(1_048_576), 7);
        // Excel at 175 %, a 13-pixel digit: 48, 61, 74, 87 and 100
        // device pixels for three to seven digits.
        let widths: Vec<f32> = (3..=7).map(|d| header_px(d, 13.)).collect();
        assert_eq!(widths, [48., 61., 74., 87., 100.]);
        assert_eq!(header_px(3, 7.), 26.);
    }

    /// The rows Excel fitted to a line of turned and of stacked text, in
    /// device pixels.
    #[test]
    fn rows_of_turned_text_are_as_tall_as_excels() {
        let measured = include_str!("../../../../tools/themes/turned-row-heights.tsv");
        let mut advances = std::collections::HashMap::new();
        let mut lines = std::collections::HashMap::new();
        let (mut checked, mut exact) = (0, 0);
        for row in measured.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = row.split('\t').collect();
            let number = |i: usize| f[i].parse::<f32>().unwrap();
            match f[0] {
                "letter" => {
                    let letter = f[2].chars().next().unwrap();
                    advances.insert((f[1], letter), number(3) / 2048.);
                }
                "line" => {
                    lines.insert((f[1], f[2]), number(3));
                }
                _ => {
                    let (font, size, angle, text) = (f[1], f[2], f[3], f[4]);
                    let em = round(number(2) * MEASURED);
                    let advance = |c: char| round(advances[&(font, c)] * em);
                    let width: f32 = text.chars().map(advance).sum();
                    let line = lines[&(font, size)];
                    let px = match angle {
                        "stacked" => stacked_px(text.chars().count() as f32 * line, 0, 1.75),
                        _ => turned_px(angle.parse().unwrap(), width, line, advance('0')),
                    };
                    // No row is lower than a line of the default font, or
                    // higher than 409.5 points.
                    let off = px.clamp(34., 956.) - number(5);
                    assert!(off.abs() <= 1., "{row}: {px}");
                    exact += u32::from(off == 0.);
                    checked += 1;
                }
            }
        }
        // GDI draws one letter of Quarter in Calibri 11 a pixel wider than
        // the font says, so its eight rows are a pixel out.
        assert_eq!((checked, exact), (624, 616));
    }

    /// The columns Excel fitted to a line of level, turned and stacked
    /// text, in device pixels.
    #[test]
    fn columns_are_fitted_as_wide_as_excels() {
        let measured = include_str!("../../../../tools/themes/fitted-col-widths.tsv");
        let mut advances = std::collections::HashMap::new();
        let mut lines = std::collections::HashMap::new();
        let mut ascents = std::collections::HashMap::new();
        let (mut checked, mut exact) = (0, 0);
        for row in measured.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = row.split('\t').collect();
            let number = |i: usize| f[i].parse::<f32>().unwrap();
            match f[0] {
                "letter" => {
                    let letter = f[3].chars().next().unwrap();
                    advances.insert((f[1], f[2], letter), number(4) / 2048.);
                }
                "font" => {
                    ascents.insert(f[1], number(2) / 2048.);
                }
                "line" => {
                    lines.insert((f[1], f[2]), number(3));
                }
                _ => {
                    let (font, face, size, angle, text) = (f[1], f[2], f[3], f[4], f[5]);
                    let em = round(number(3) * MEASURED);
                    let advance = |c: char| round(advances[&(font, face, c)] * em);
                    let width: f32 = text.chars().map(advance).sum();
                    let digit = advance('0');
                    let line = lines.get(&(font, size)).copied().unwrap_or_default();
                    let overhang = if face == "italic" {
                        let font = FontMetrics {
                            ascent: ascents[font],
                            ..FontMetrics::CALIBRI
                        };
                        italic_overhang(font, number(3), MEASURED)
                    } else {
                        0.
                    };
                    let px = match angle {
                        "0" => fitted_col_px(width + 2. * overhang, digit),
                        "90" | "-90" => upright_col_px(1, line, digit, false),
                        "stacked" => upright_col_px(1, line, digit, true),
                        _ => {
                            let degrees = angle.parse().unwrap();
                            fitted_col_px(turned_across(degrees, width, line, overhang), digit)
                        }
                    };
                    let off = px - number(6);
                    // One W of Segoe UI Bold 36 is three pixels narrower in
                    // GDI than the font says.
                    let known = font == "Segoe UI" && face == "bold" && text.starts_with("WW");
                    assert!(off.abs() <= 3. || known, "{row}: {px}");
                    exact += u32::from(off == 0.);
                    checked += 1;
                }
            }
        }
        assert_eq!((checked, exact), (414, 392));
    }

    /// Rows of wrapped upright and stacked Courier New 11, by the width
    /// of their column in device pixels.
    #[test]
    fn wrapped_upright_text_takes_the_lines_its_column_has_room_for() {
        let digit = 16.;
        let upright = |text: &str, col: f32| {
            let letters: Vec<(char, f32)> = text.chars().map(|c| (c, digit)).collect();
            let width = narrowest(&letters, turned_lines(col, 34., digit));
            turned_px(90, width, 34., digit).max(34.)
        };
        for (col, px) in [
            (74., 204.),
            (87., 107.),
            (113., 75.),
            (165., 59.),
            (217., 43.),
        ] {
            assert_eq!(upright("abcdefghijkl", col), px, "{col}");
        }
        for (col, px) in [
            (74., 400.),
            (87., 237.),
            (113., 155.),
            (191., 75.),
            (425., 43.),
        ] {
            assert_eq!(upright("aaaa bbbb cccc dddd eeee", col), px, "{col}");
        }
        let stacked = |text: &str, col: f32| {
            let letters = stacked_letters(text, turned_lines(col, 34., digit));
            stacked_px(letters as f32 * 34., 0, 1.75)
        };
        for (col, px) in [
            (74., 818.),
            (87., 478.),
            (113., 308.),
            (191., 138.),
            (373., 70.),
        ] {
            assert_eq!(stacked("aaaa bbbb cccc dddd eeee", col), px, "{col}");
        }
        // A line break in the text ends a line, as in Excel.
        let letters: Vec<(char, f32)> = "First\nSecond line".chars().map(|c| (c, digit)).collect();
        assert_eq!(narrowest(&letters, 2), 11. * digit);
        assert_eq!(narrowest(&letters, 3), 6. * digit);
        // An indent raises stacked text: 15 pixels a step at 175 %.
        assert_eq!(stacked_px(748., 3, 1.75), 795.);
    }
}
