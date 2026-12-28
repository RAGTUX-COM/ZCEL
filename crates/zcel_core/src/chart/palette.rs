//! Excel's Change Colors palettes (`Chart.ChartColor`, the chart's
//! `cs:colorStyle` part): which colour each series, or each point of a
//! chart whose points vary, takes when it has none of its own.
//!
//! Asked of Excel 365 for Windows (COM, each palette set on charts of one
//! to eight series): the four colourful palettes (10 to 13) and the grey
//! one (20) cycle through their colours by a series' index, a round of
//! variations after each pass; the monochromatic ones (14 to 19, and 21
//! to 26 reversed) spread shades and tints of one accent over the series
//! there are, darkest first, so adding a series recolours the others.
//! Excel writes each colour out in the series as a scheme colour with its
//! changes (`<a:schemeClr val="accent1"><a:shade val="65000"/>`).

use crate::shape::color::{ColorChange, ShapeColor};

/// A theme colour a palette names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// `accent1` to `accent6`, by place (0 to 5).
    Accent(u8),
    /// `dk1`, the theme's dark text colour.
    Dark1,
}

/// A colour as a chart part writes it: a theme colour and the changes to
/// it, each in thousandths of a percent as the file has them (100000 is
/// 100%).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    pub scheme: Scheme,
    pub lum_mod: Option<u32>,
    pub lum_off: Option<u32>,
    pub shade: Option<u32>,
    pub tint: Option<u32>,
}

impl Tone {
    pub const fn plain(scheme: Scheme) -> Self {
        Self {
            scheme,
            lum_mod: None,
            lum_off: None,
            shade: None,
            tint: None,
        }
    }

    /// The colour as `0xRRGGBB`, with `accents` the theme's: see
    /// [`changed`].
    pub fn rgb(&self, accents: &[u32; 6]) -> u32 {
        let base = match self.scheme {
            Scheme::Accent(i) => accents[usize::from(i).min(5)],
            Scheme::Dark1 => 0x000000,
        };
        changed(base, self.lum_mod, self.lum_off, self.shade, self.tint)
    }

    /// It as a colour picked for a shape is said.
    pub(super) fn picked(&self) -> ShapeColor {
        let part = |v: u32| f64::from(v) / 100_000.;
        let mut color = ShapeColor::theme(match self.scheme {
            Scheme::Accent(i) => 4 + i,
            Scheme::Dark1 => 1,
        });
        let changes = [
            self.lum_mod.map(|v| ColorChange::LumMod(part(v))),
            self.lum_off.map(|v| ColorChange::LumOff(part(v))),
            self.shade.map(|v| ColorChange::Shade(part(v))),
            self.tint.map(|v| ColorChange::Tint(part(v))),
        ];
        color.changes.extend(changes.into_iter().flatten());
        color
    }

    /// The `a:schemeClr` element naming it.
    pub fn xml(&self) -> String {
        let name = match self.scheme {
            Scheme::Accent(i) => format!("accent{}", i + 1),
            Scheme::Dark1 => "dk1".to_owned(),
        };
        let changes: String = [
            ("lumMod", self.lum_mod),
            ("lumOff", self.lum_off),
            ("shade", self.shade),
            ("tint", self.tint),
        ]
        .iter()
        .filter_map(|(k, v)| v.map(|v| format!(r#"<a:{k} val="{v}"/>"#)))
        .collect();
        if changes.is_empty() {
            format!(r#"<a:schemeClr val="{name}"/>"#)
        } else {
            format!(r#"<a:schemeClr val="{name}">{changes}</a:schemeClr>"#)
        }
    }
}

/// `base` (`0xRRGGBB`) with a colour's changes, each in thousandths of a
/// percent: luminance scaled and lifted, then shaded and tinted. See
/// [`changed_by`].
pub fn changed(
    base: u32,
    lum_mod: Option<u32>,
    lum_off: Option<u32>,
    shade: Option<u32>,
    tint: Option<u32>,
) -> u32 {
    let share = |v: u32| v as f32 / 100_000.;
    let changes: Vec<Change> = [
        lum_mod.map(|v| Change::LumMod(share(v))),
        lum_off.map(|v| Change::LumOff(share(v))),
        shade.map(|v| Change::Shade(share(v))),
        tint.map(|v| Change::Tint(share(v))),
    ]
    .into_iter()
    .flatten()
    .collect();
    changed_by(base, &changes)
}

/// A change a file asks of a colour, as a share (1 is 100%).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    /// Its lightness, of hue, saturation and lightness, times this.
    LumMod(f32),
    /// Its lightness and this.
    LumOff(f32),
    /// Its saturation times this.
    SatMod(f32),
    /// Towards black.
    Shade(f32),
    /// Towards white.
    Tint(f32),
}

/// `base` with `changes` made to it in order. Shades and tints mix in
/// linear light, as Excel draws them (asked with `Chart.Export` and
/// `ForeColor.RGB`: a 65% shade of `#156082` is `#0F4E6A`, a 65% tint
/// `#A1AFBB`); lightness is that of hue, saturation and lightness (60% of
/// `#4472C4` is `#264478`).
pub fn changed_by(base: u32, changes: &[Change]) -> u32 {
    let linear = |c: f64| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let gamma = |c: f64| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    };
    let mut c = [16, 8, 0].map(|shift| f64::from((base >> shift) & 0xff) / 255.);
    // A share is a file's hundred thousandths.
    let share = |by: f32| (f64::from(by) * 100_000.).round() / 100_000.;
    for change in changes {
        c = match *change {
            Change::Shade(by) => c.map(|v| gamma((linear(v) * share(by)).clamp(0., 1.))),
            Change::Tint(by) => {
                c.map(|v| gamma((linear(v) * share(by) + 1. - share(by)).clamp(0., 1.)))
            }
            Change::LumMod(by) => with_hsl(c, |s, l| (s, l * share(by))),
            Change::LumOff(by) => with_hsl(c, |s, l| (s, l + share(by))),
            Change::SatMod(by) => with_hsl(c, |s, l| (s * share(by), l)),
        };
    }
    c.iter().fold(0, |out, v| {
        (out << 8) | (v * 255.).round().clamp(0., 255.) as u32
    })
}

/// The colour `rgb` with its saturation and lightness as `change` makes
/// them.
fn with_hsl(rgb: [f64; 3], change: impl Fn(f64, f64) -> (f64, f64)) -> [f64; 3] {
    let high = rgb.into_iter().fold(0., f64::max);
    let low = rgb.into_iter().fold(1., f64::min);
    let (span, l) = (high - low, (high + low) / 2.);
    let s = if span > 0. {
        span / (1. - (2. * l - 1.).abs()).max(1e-6)
    } else {
        0.
    };
    let (s, to) = change(s, l);
    let (s, to) = (s.clamp(0., 1.), to.clamp(0., 1.));
    // How far each channel is above the lowest keeps its proportion.
    let wide = s * (1. - (2. * to - 1.).abs());
    rgb.map(|v| {
        let share = if span > 0. { (v - low) / span } else { 0. };
        to - wide / 2. + wide * share
    })
}

/// The palette a chart has unless told otherwise: Colorful Palette 1, the
/// six accents in turn.
pub const DEFAULT_PALETTE: u32 = 10;

/// Excel's palettes, by number, in the order Change Colors lists them.
pub const PALETTES: [u32; 17] = [
    10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
];

/// The variations each round of a colourful palette takes, as
/// (`lumMod`, `lumOff`): the first round plain.
const ROUNDS: [(Option<u32>, Option<u32>); 9] = [
    (None, None),
    (Some(60_000), None),
    (Some(80_000), Some(20_000)),
    (Some(80_000), None),
    (Some(60_000), Some(40_000)),
    (Some(50_000), None),
    (Some(70_000), Some(30_000)),
    (Some(70_000), None),
    (Some(50_000), Some(50_000)),
];

/// The tints the grey palette (20) runs through.
const GREYS: [u32; 7] = [88_500, 55_000, 75_000, 98_500, 30_000, 60_000, 80_000];

/// How a palette gives out its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Its colours in turn by index, then again with variations.
    Cycle,
    /// Shades to tints of one colour over the series there are.
    WithinLinear,
    /// Tints to shades.
    WithinLinearReversed,
}

/// Whether `id` is one of Excel's palettes.
pub fn is_palette(id: u32) -> bool {
    PALETTES.contains(&id)
}

pub fn method(id: u32) -> Method {
    match id {
        14..=19 => Method::WithinLinear,
        21..=26 => Method::WithinLinearReversed,
        _ => Method::Cycle,
    }
}

/// The palette's colours before any variation.
fn colors(id: u32) -> Vec<Scheme> {
    let accents = |list: &[u8]| list.iter().map(|&a| Scheme::Accent(a)).collect();
    match id {
        11 => accents(&[0, 2, 4]),
        12 => accents(&[1, 3, 5]),
        13 => accents(&[5, 4, 3]),
        14..=19 => accents(&[(id - 14) as u8]),
        20 => vec![Scheme::Dark1],
        21..=26 => accents(&[(id - 21) as u8]),
        _ => accents(&[0, 1, 2, 3, 4, 5]),
    }
}

/// Change Colors' name for the palette.
pub fn name(id: u32) -> String {
    match id {
        10..=13 => format!("Colorful Palette {}", id - 9),
        14..=26 => format!("Monochromatic Palette {}", id - 13),
        _ => "Automatic".to_owned(),
    }
}

/// The colour palette `id` gives the series (or point) of index `index`,
/// at place `place` of `count`: by index for a cycling palette, by place
/// for a monochromatic one.
pub fn tone(id: u32, index: u32, place: u32, count: u32) -> Tone {
    let list = colors(id);
    match method(id) {
        Method::Cycle if id == 20 => Tone {
            tint: Some(GREYS[(index as usize) % GREYS.len()]),
            ..Tone::plain(Scheme::Dark1)
        },
        Method::Cycle => {
            let len = list.len() as u32;
            let (lum_mod, lum_off) = ROUNDS[((index / len) as usize) % ROUNDS.len()];
            Tone {
                lum_mod,
                lum_off,
                ..Tone::plain(list[(index % len) as usize])
            }
        }
        m => {
            let count = count.max(1);
            let place = place.min(count - 1);
            let place = if m == Method::WithinLinearReversed {
                count - 1 - place
            } else {
                place
            };
            linear(list[0], place, count)
        }
    }
}

/// Place `place` of `count` on a ramp from a 30% shade through the plain
/// colour to a 30% tint, evenly spaced with the ends left out, as Excel
/// spreads a monochromatic palette: the shades rounded down to a whole
/// percent and the tints up.
fn linear(scheme: Scheme, place: u32, count: u32) -> Tone {
    // Distance from the middle, in steps of 1 / (count + 1) of the way
    // to either end.
    let (from_middle, steps) = (
        2 * (i64::from(place) + 1) - (i64::from(count) + 1),
        i64::from(count) + 1,
    );
    let dark = from_middle < 0;
    let away = 70 * from_middle.abs();
    let percent = if dark {
        100 - (away + steps - 1) / steps
    } else {
        100 - away / steps
    };
    // A point past the last a file counts is as dark as any gets.
    let value = percent.clamp(0, 100) as u32 * 1000;
    let mut tone = Tone::plain(scheme);
    if from_middle == 0 {
        return tone;
    }
    if dark {
        tone.shade = Some(value);
    } else {
        tone.tint = Some(value);
    }
    tone
}

/// The legacy chart style (`c:style`) Excel writes beside a palette; the
/// `c14:style` it also writes is this plus 100.
pub fn legacy_style(id: u32) -> u32 {
    match id {
        14..=19 => id - 11,
        21..=26 => id - 18,
        20 => 1,
        _ => 2,
    }
}

/// The chart's colours part (`cs:colorStyle`) for palette `id`, as Excel
/// writes it.
pub fn colors_part(id: u32) -> String {
    let meth = match method(id) {
        Method::Cycle => "cycle",
        Method::WithinLinear => "withinLinear",
        Method::WithinLinearReversed => "withinLinearReversed",
    };
    let mut out = format!(
        r#"<cs:colorStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" meth="{meth}" id="{id}">"#
    );
    for scheme in colors(id) {
        out += &Tone::plain(scheme).xml();
    }
    if id == 20 {
        for tint in GREYS {
            out += &format!(r#"<cs:variation><a:tint val="{tint}"/></cs:variation>"#);
        }
    } else if method(id) == Method::Cycle {
        for (lum_mod, lum_off) in ROUNDS {
            let changes: String = [("lumMod", lum_mod), ("lumOff", lum_off)]
                .iter()
                .filter_map(|(k, v)| v.map(|v| format!(r#"<a:{k} val="{v}"/>"#)))
                .collect();
            out += &if changes.is_empty() {
                "<cs:variation/>".to_owned()
            } else {
                format!("<cs:variation>{changes}</cs:variation>")
            };
        }
    }
    out + "</cs:colorStyle>"
}

/// The palette a colours part names (its `id`), if it is one of Excel's.
pub fn read_colors_part(xml: &str) -> Option<u32> {
    let start = xml.find("colorStyle")?;
    let tag = &xml[start..start + xml[start..].find('>')?];
    let at = tag.find(" id=\"")? + 5;
    let id: u32 = tag[at..at + tag[at..].find('"')?].parse().ok()?;
    is_palette(id).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shades(id: u32, count: u32) -> Vec<String> {
        (0..count)
            .map(|i| {
                let t = tone(id, i, i, count);
                match (t.shade, t.tint) {
                    (Some(s), _) => format!("shade{}", s / 1000),
                    (_, Some(t)) => format!("tint{}", t / 1000),
                    _ => "plain".to_owned(),
                }
            })
            .collect()
    }

    #[test]
    fn monochromatic_palettes_spread_shades_and_tints_as_excel_does() {
        // What Excel 365 wrote for palette 14 over one to eight series.
        assert_eq!(shades(14, 1), ["plain"]);
        assert_eq!(shades(14, 2), ["shade76", "tint77"]);
        assert_eq!(shades(14, 3), ["shade65", "plain", "tint65"]);
        assert_eq!(shades(14, 4), ["shade58", "shade86", "tint86", "tint58"]);
        assert_eq!(
            shades(14, 5),
            ["shade53", "shade76", "plain", "tint77", "tint54"]
        );
        assert_eq!(
            shades(14, 6),
            [
                "shade50", "shade70", "shade90", "tint90", "tint70", "tint50"
            ]
        );
        assert_eq!(
            shades(14, 7),
            [
                "shade47", "shade65", "shade82", "plain", "tint83", "tint65", "tint48"
            ]
        );
        assert_eq!(
            shades(14, 8),
            [
                "shade45", "shade61", "shade76", "shade92", "tint93", "tint77", "tint62", "tint46"
            ]
        );
        assert_eq!(shades(21, 4), ["tint58", "tint86", "shade86", "shade58"]);
        assert_eq!(tone(18, 0, 0, 1).scheme, Scheme::Accent(4));
    }

    #[test]
    fn colourful_palettes_cycle_by_index_with_excels_variations() {
        let t = tone(11, 3, 3, 8);
        assert_eq!(
            t.xml(),
            r#"<a:schemeClr val="accent1"><a:lumMod val="60000"/></a:schemeClr>"#
        );
        assert_eq!(
            tone(11, 7, 7, 8).xml(),
            r#"<a:schemeClr val="accent3"><a:lumMod val="80000"/><a:lumOff val="20000"/></a:schemeClr>"#
        );
        assert_eq!(tone(13, 1, 1, 3).xml(), r#"<a:schemeClr val="accent5"/>"#);
        assert_eq!(
            tone(10, 6, 6, 8).xml(),
            r#"<a:schemeClr val="accent1"><a:lumMod val="60000"/></a:schemeClr>"#
        );
        assert_eq!(
            tone(20, 0, 0, 8).xml(),
            r#"<a:schemeClr val="dk1"><a:tint val="88500"/></a:schemeClr>"#
        );
        assert_eq!(tone(20, 7, 7, 8).tint, Some(88_500));
    }

    #[test]
    fn shades_and_tints_come_out_as_excel_draws_them() {
        // ForeColor.RGB of the Office 2023 theme's accent1 in palettes 14
        // and 11, from Excel 365.
        assert_eq!(changed(0x156082, None, None, Some(65_000), None), 0x0F4E6A);
        assert_eq!(changed(0x156082, None, None, None, Some(65_000)), 0xA1AFBB);
        assert_eq!(changed(0x156082, Some(60_000), None, None, None), 0x0D3A4E);
        assert_eq!(changed(0x156082, None, None, None, None), 0x156082);
    }

    #[test]
    fn colours_parts_are_written_and_read_as_excel_writes_them() {
        assert_eq!(
            colors_part(14),
            r#"<cs:colorStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" meth="withinLinear" id="14"><a:schemeClr val="accent1"/></cs:colorStyle>"#
        );
        let ten = colors_part(10);
        assert!(ten.contains(r#"meth="cycle" id="10"><a:schemeClr val="accent1"/>"#));
        assert!(ten.contains(r#"<a:schemeClr val="accent6"/><cs:variation/><cs:variation><a:lumMod val="60000"/></cs:variation>"#));
        assert!(ten.ends_with(r#"<cs:variation><a:lumMod val="50000"/><a:lumOff val="50000"/></cs:variation></cs:colorStyle>"#));
        assert!(colors_part(20).contains(
            r#"<a:schemeClr val="dk1"/><cs:variation><a:tint val="88500"/></cs:variation>"#
        ));
        for id in PALETTES {
            assert_eq!(read_colors_part(&colors_part(id)), Some(id));
        }
        assert_eq!(
            (legacy_style(10), legacy_style(14), legacy_style(19)),
            (2, 3, 8)
        );
        assert_eq!(
            (legacy_style(20), legacy_style(21), legacy_style(26)),
            (1, 3, 8)
        );
    }
}
