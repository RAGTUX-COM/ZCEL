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
/// ascent and descent, which GDI and DirectWrite report), and the advance
/// of its widest digit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub digit: f32,
}

impl FontMetrics {
    /// Calibri's, which Aptos Narrow and Carlito share in digit width and
    /// line height: what a book is measured in before a window has told
    /// the state its font's own.
    pub const CALIBRI: Self = Self {
        ascent: 1950. / 2048.,
        descent: 550. / 2048.,
        digit: 1038. / 2048.,
    };
}

/// A size in points as pixels at 100 %, unrounded: 11 points are 14.67.
pub fn points_to_px(points: f32) -> f32 {
    points * PX_PER_POINT
}

/// Rounds half up, as GDI rounds a size to whole pixels.
fn round(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// The height in pixels of a row of text in a font of `points`, on a
/// screen of `px_per_point`: Excel's rule, which is the font's em or its
/// ascent, whichever is taller, then its descent, then a pixel for the
/// gridline, each in whole pixels of the font at its whole-pixel size.
/// Calibri 11 at 100 % is 15 + 4 + 1 = 20 pixels, Excel's 15 points.
///
/// Excel takes the ascent and descent from GDI, which hints some fonts
/// (Arial, Times New Roman, Courier New, Segoe UI) to other values at
/// some sizes than their design metrics give, so for those this is a
/// pixel or two off at some sizes; for Calibri it is exact at every size
/// measured.
pub fn row_px(font: FontMetrics, points: f32, px_per_point: f32) -> f32 {
    let em = round(points * px_per_point).max(1.);
    let ascent = round(font.ascent * em);
    let descent = round(font.descent * em);
    em.max(ascent) + descent + 1.
}

/// The width in pixels of the widest digit of a font of `points` at
/// 100 %, whole and at least one: 7 for Calibri 11.
pub fn digit_px(font: FontMetrics, points: f32) -> f32 {
    round(font.digit * points_to_px(points)).max(1.)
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
    ((digits as f32 * digit + col_padding(digit)) / 8.).ceil() * 8.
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
        digit: 1139. / 2048.,
    };
    const TAHOMA: FontMetrics = FontMetrics {
        ascent: 2049. / 2048.,
        descent: 423. / 2048.,
        digit: 1118. / 2048.,
    };
    const CAMBRIA: FontMetrics = FontMetrics {
        ascent: 1946. / 2048.,
        descent: 455. / 2048.,
        digit: 1134. / 2048.,
    };
    const CONSOLAS: FontMetrics = FontMetrics {
        ascent: 1884. / 2048.,
        descent: 514. / 2048.,
        digit: 1126. / 2048.,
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
        // Arial is hinted, and GDI's ascent and descent for it are not
        // its design metrics at every size: within a pixel up to 32
        // points, and Excel's rows are up to five pixels taller above.
        let arial: Vec<f32> = rows(ARIAL)
            .iter()
            .zip(ARIAL_ROWS)
            .map(|(ours, excel)| excel - ours)
            .collect();
        assert!(
            arial[..22].iter().all(|d| (0. ..=1.).contains(d)),
            "{arial:?}"
        );
        assert!(arial.iter().all(|d| (0. ..=5.).contains(d)), "{arial:?}");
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
        assert_eq!(digit_px(FontMetrics::CALIBRI, 11.), 7.);
        assert_eq!(col_padding(7.), 5.);
        assert_eq!(default_col_px(7.), 64.);
        assert_eq!(px_to_stored(64., 7.), 9.140_625);
        assert_eq!(stored_to_px(9.140_625, 7.), 64.);
        assert_eq!(px_to_chars(64., 7.), 8.43);
        // Arial 11's digit is a pixel wider, and its sheets an eighth.
        assert_eq!(digit_px(ARIAL, 11.), 8.);
        assert_eq!(default_col_px(8.), 72.);
        // Read from Excel as the rows above were, at 4/7 of each size:
        // 64 pixels and 8.43 characters for Calibri 11, 72 for Arial 11,
        // and three digits of row header 26 pixels wide (their edge found
        // on the screen), seven more for each further digit.
        assert_eq!(header_px(3, digit_px(FontMetrics::CALIBRI, 11.)), 26.);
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
            let digit = digit_px(FontMetrics::CALIBRI, size);
            assert_eq!(default_col_px(digit), column, "Calibri {size}");
        }
        // At 14 points (19 pixels to the em) GDI's hinted digit is 10
        // pixels where the design width rounds to 9, and Excel's column
        // is 88 where the rule gives 80; at 8 points (11 to the em) it is
        // 6 where the rule has 5, and the column 56 where the rule has 48.
        assert_eq!(default_col_px(digit_px(FontMetrics::CALIBRI, 14.)), 80.);
        assert_eq!(default_col_px(10.), 88.);
        assert_eq!(default_col_px(digit_px(FontMetrics::CALIBRI, 8.)), 48.);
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
}
