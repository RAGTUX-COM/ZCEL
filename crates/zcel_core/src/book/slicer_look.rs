//! How a slicer is laid out and coloured: where its header, buttons and
//! scroll bar are at a size, and the colours of Excel's slicer styles.
//! Lengths are pixels at 100% from the slicer's corner. The sizes were
//! measured in Excel 365's window, the colours read from the styles it
//! writes to a file.

use super::Slicer;
use crate::chart::Face;
use crate::chart::{Align, Mark};
use crate::style::tint_rgb;
use crate::theme::Theme;
use crate::{EMU_PER_PIXEL, SlicerItem};

/// Room between the border and what is in it, and between the buttons.
const MARGIN: f32 = 9.;
const GAP: f32 = 3.;
/// Where the line under the header is, and the first button below it.
const HEADER_LINE: f32 = 29.;
const UNDER_HEADER: f32 = 33.;
/// The scroll bar's width and its distance from the buttons.
const BAR: f32 = 18.;
const BAR_GAP: f32 = 4.;
/// The side of a header button, and the middle of each from the right
/// edge: Multi-Select and Clear Filter.
const HEADER_BUTTON: f32 = 24.;
const MULTI_FROM_RIGHT: f32 = 51.;
const CLEAR_FROM_RIGHT: f32 = 20.;
const HEADER_MIDDLE: f32 = 15.;
/// Text starts this far into a button.
const TEXT_INSET: f32 = 9.;
/// The size of the text, 11 points.
const TEXT: f32 = 44. / 3.;

/// A part of a slicer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SlicerBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl SlicerBox {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// The scroll bar of a slicer with more items than fit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlicerBar {
    pub track: SlicerBox,
    pub thumb: SlicerBox,
}

/// Where the parts of a slicer are.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlicerLayout {
    pub size: (f32, f32),
    /// The caption, the Multi-Select and Clear Filter buttons, and the
    /// height of the line under them; nothing without a header.
    pub header: Option<SlicerHeader>,
    /// The part the buttons are clipped to.
    pub body: SlicerBox,
    /// How wide a button is.
    pub button_width: f32,
    /// The buttons in view, each with its item.
    pub buttons: Vec<(usize, SlicerBox)>,
    pub bar: Option<SlicerBar>,
    /// The first row of buttons in view, and the last that can be first.
    pub first_row: usize,
    pub last_first_row: usize,
    /// How many rows fit whole.
    pub rows: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlicerHeader {
    pub caption: SlicerBox,
    pub multi: SlicerBox,
    pub clear: SlicerBox,
    pub line: f32,
}

/// Lays out `slicer` with `count` items at `size`, its buttons scrolled
/// down `first_row` rows.
pub fn slicer_layout(
    slicer: &Slicer,
    count: usize,
    size: (f32, f32),
    first_row: usize,
) -> SlicerLayout {
    let (w, h) = size;
    let button = |from_right: f32| SlicerBox {
        x: w - from_right - HEADER_BUTTON / 2.,
        y: HEADER_MIDDLE - HEADER_BUTTON / 2.,
        w: HEADER_BUTTON,
        h: HEADER_BUTTON,
    };
    let header = slicer.show_header.then(|| {
        let multi = button(MULTI_FROM_RIGHT);
        SlicerHeader {
            caption: SlicerBox {
                x: MARGIN,
                y: 0.,
                w: (multi.x - 2. * MARGIN).max(0.),
                h: HEADER_LINE,
            },
            multi,
            clear: button(CLEAR_FROM_RIGHT),
            line: HEADER_LINE,
        }
    });
    let top = if header.is_some() {
        UNDER_HEADER
    } else {
        MARGIN
    };
    let mut body = SlicerBox {
        x: MARGIN,
        y: top,
        w: (w - 2. * MARGIN).max(0.),
        h: (h - top - MARGIN).max(0.),
    };
    let columns = slicer.columns.max(1) as usize;
    let height = (slicer.button_height as f32 / EMU_PER_PIXEL as f32).max(1.);
    let all_rows = count.div_ceil(columns);
    let rows = (((body.h + GAP) / (height + GAP)).floor() as usize).max(1);
    let last_first_row = all_rows.saturating_sub(rows);
    let first_row = first_row.min(last_first_row);
    let bar = (last_first_row > 0).then(|| {
        let track = SlicerBox {
            x: body.x + body.w - BAR,
            w: BAR,
            ..body
        };
        let len = (track.h * rows as f32 / all_rows as f32)
            .max(BAR)
            .min(track.h);
        SlicerBar {
            track,
            thumb: SlicerBox {
                y: track.y + (track.h - len) * first_row as f32 / last_first_row as f32,
                h: len,
                ..track
            },
        }
    });
    if bar.is_some() {
        body.w = (body.w - BAR - BAR_GAP).max(0.);
    }
    let width = ((body.w - GAP * (columns - 1) as f32) / columns as f32).max(0.);
    let mut buttons = Vec::new();
    'rows: for row in first_row..all_rows {
        let y = body.y + (row - first_row) as f32 * (height + GAP);
        if y >= body.y + body.h {
            break;
        }
        for col in 0..columns {
            let item = row * columns + col;
            if item >= count {
                break 'rows;
            }
            let x = body.x + col as f32 * (width + GAP);
            buttons.push((
                item,
                SlicerBox {
                    x,
                    y,
                    w: width,
                    h: height,
                },
            ));
        }
    }
    SlicerLayout {
        size,
        header,
        body,
        button_width: width,
        buttons,
        bar,
        first_row,
        last_first_row,
        rows,
    }
}

impl SlicerLayout {
    /// The item whose button is at a point, if one is.
    pub fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.body.contains(x, y) {
            return None;
        }
        let hit = self.buttons.iter().find(|(_, b)| b.contains(x, y));
        hit.map(|(item, _)| *item)
    }

    /// The item nearest a point, for a drag that has left the buttons.
    pub fn item_near(&self, x: f32, y: f32) -> Option<usize> {
        let away = |b: &SlicerBox| {
            let out = |at: f32, from: f32, len: f32| (from - at).max(at - from - len).max(0.);
            out(x, b.x, b.w).hypot(out(y, b.y, b.h))
        };
        self.buttons
            .iter()
            .min_by(|a, b| away(&a.1).total_cmp(&away(&b.1)))
            .map(|(item, _)| *item)
    }

    /// The first row in view that shows item `item` whole.
    pub fn row_to_show(&self, item: usize, columns: u32) -> usize {
        let row = item / columns.max(1) as usize;
        if row < self.first_row {
            row
        } else if row >= self.first_row + self.rows {
            row + 1 - self.rows
        } else {
            self.first_row
        }
    }
}

/// How one kind of button looks: its text, the colours at its top and
/// bottom, and its border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlicerButtonLook {
    pub text: u32,
    pub fill: (u32, u32),
    pub border: u32,
}

/// The colours of a slicer style in a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlicerLook {
    pub back: u32,
    pub border: u32,
    pub header_line: u32,
    pub header_text: u32,
    /// Buttons of items selected with and without data, then of those not
    /// selected.
    pub buttons: [SlicerButtonLook; 4],
    /// The button under the pointer.
    pub hover: SlicerButtonLook,
}

impl SlicerLook {
    pub fn button(&self, item: &SlicerItem) -> SlicerButtonLook {
        self.buttons[usize::from(!item.selected) * 2 + usize::from(!item.has_data)]
    }
}

/// The slicer styles Excel offers, in the order of its gallery.
pub const SLICER_STYLES: [&str; 14] = [
    "SlicerStyleLight1",
    "SlicerStyleLight2",
    "SlicerStyleLight3",
    "SlicerStyleLight4",
    "SlicerStyleLight5",
    "SlicerStyleLight6",
    "SlicerStyleOther1",
    "SlicerStyleOther2",
    "SlicerStyleDark1",
    "SlicerStyleDark2",
    "SlicerStyleDark3",
    "SlicerStyleDark4",
    "SlicerStyleDark5",
    "SlicerStyleDark6",
];

/// The colours of the style `name` in `theme`; those of the first style
/// for one zcel does not know.
pub fn slicer_look(name: Option<&str>, theme: &Theme) -> SlicerLook {
    let color = |index: usize, tint: f64| {
        let base = theme.colors.colors.get(index).copied().unwrap_or(0);
        tint_rgb(base, tint)
    };
    let (white, black) = (color(0, 0.), color(1, 0.));
    let look = |text: u32, fill: u32, border: u32| SlicerButtonLook {
        text,
        fill: (fill, fill),
        border,
    };
    let faded = |text: u32, from: u32, to: u32, border: u32| SlicerButtonLook {
        text,
        fill: (from, to),
        border,
    };
    let hover = faded(0, 0xF8_E1_62, 0xFC_F7_E0, 0x99_99_99);
    let plain = [
        look(0, 0xFF_FF_FF, 0xCC_CC_CC),
        look(0x82_82_82, 0xFF_FF_FF, 0xE0_E0_E0),
    ];
    let name = name.unwrap_or(super::DEFAULT_SLICER_STYLE);
    let (kind, number) = name.split_at(name.trim_end_matches(|c: char| c.is_ascii_digit()).len());
    let number: usize = number.parse().unwrap_or(1);
    let accent = 3 + number.clamp(1, 6);
    let framed = |edge: u32, line: u32, buttons, hover| SlicerLook {
        back: white,
        border: edge,
        header_line: line,
        header_text: black,
        buttons,
        hover,
    };
    match (kind, number) {
        ("SlicerStyleOther", 1) => framed(
            color(0, -0.5),
            color(0, -0.35),
            [
                look(black, color(0, -0.25), 0x99_99_99),
                look(black, color(0, -0.15), 0xCC_CC_CC),
                look(black, white, 0xCC_CC_CC),
                look(0x95_95_95, white, 0xE0_E0_E0),
            ],
            hover,
        ),
        ("SlicerStyleOther", 2) => framed(
            0x4F_81_BD,
            0x4F_81_BD,
            [
                faded(0, 0xA3_BB_DF, 0xCA_DE_F6, 0x99_99_99),
                faded(0x82_82_82, 0xD1_E0_F5, 0xE9_F2_FB, 0xCC_CC_CC),
                faded(0, 0xE8_EB_EE, 0xF8_F8_FA, 0xCC_CC_CC),
                faded(0x82_82_82, 0xF2_F4_F6, 0xFE_FE_FE, 0xE0_E0_E0),
            ],
            faded(0, 0xF8_E1_62, 0xFC_F7_F4, 0x99_99_99),
        ),
        ("SlicerStyleDark", _) => {
            let alike = |text: u32, fill: u32| look(text, fill, fill);
            framed(
                color(accent, 0.),
                color(accent, 0.),
                [
                    alike(white, color(accent, 0.)),
                    alike(color(accent, -0.25), color(accent, 0.6)),
                    alike(0, 0xC0_C0_C0),
                    alike(0x95_95_95, 0xDF_DF_DF),
                ],
                hover,
            )
        }
        _ => {
            let accent = if kind == "SlicerStyleLight" {
                accent
            } else {
                4
            };
            framed(
                color(accent, 0.),
                color(accent, 0.),
                [
                    look(0, color(accent, 0.6), 0x99_99_99),
                    look(0x82_82_82, color(accent, 0.8), 0xCC_CC_CC),
                    plain[0],
                    plain[1],
                ],
                hover,
            )
        }
    }
}

/// A slicer as marks, for paper: `measure` gives a text's width at a size
/// in pixels, in a face.
pub fn slicer_marks(
    slicer: &Slicer,
    items: &[SlicerItem],
    look: &SlicerLook,
    size: (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Vec<Mark> {
    let first_row = slicer.start_item / slicer.columns.max(1);
    let layout = slicer_layout(slicer, items.len(), size, first_row as usize);
    let rect = |b: &SlicerBox, fill: u32, stroke: u32| Mark::Rect {
        x: b.x,
        y: b.y,
        w: b.w,
        h: b.h,
        fill: Some(fill),
        stroke: Some((stroke, 1.)),
    };
    let text = |b: &SlicerBox, inset: f32, text: &str, bold: bool, color: u32| Mark::Text {
        x: b.x + inset,
        y: b.y + (b.h - TEXT * 1.3) / 2.,
        text: shortened(text, b.w - 2. * inset, &|t| {
            measure(t, TEXT, Face::weighted(bold))
        }),
        size: TEXT,
        face: Face::weighted(bold),
        color,
        align: Align::Start,
    };
    let whole = SlicerBox {
        x: 0.,
        y: 0.,
        w: size.0,
        h: size.1,
    };
    let mut marks = vec![rect(&whole, look.back, look.border)];
    if let Some(header) = &layout.header {
        marks.push(text(
            &header.caption,
            0.,
            &slicer.caption,
            true,
            look.header_text,
        ));
        marks.push(Mark::Line {
            points: vec![(MARGIN, header.line), (size.0 - MARGIN, header.line)],
            color: look.header_line,
            width: 1.,
        });
    }
    let bottom = layout.body.y + layout.body.h;
    for (item, b) in &layout.buttons {
        let (Some(item), true) = (items.get(*item), b.y + b.h <= bottom + 0.5) else {
            continue;
        };
        let button = look.button(item);
        marks.push(rect(b, button.fill.1, button.border));
        marks.push(text(b, TEXT_INSET, &item.label, false, button.text));
    }
    marks
}

/// `text`, or as much of its start as fits in `width` with "…" after it.
pub(super) fn shortened(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> String {
    if measure(text) <= width {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let short = |chars: usize| format!("{}\u{2026}", text[..ends[chars]].trim_end());
    let fits = ends.partition_point(|at| {
        let chars = ends.partition_point(|e| e < at);
        measure(&short(chars)) <= width
    });
    short(fits.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_slicer_are_where_excel_puts_them() {
        // Two inches by 2.76, as a new slicer.
        let mut slicer = Slicer::new("Region", "Slicer_Region", "Region");
        let layout = slicer_layout(&slicer, 4, (192., 265.), 0);
        let at: Vec<(f32, f32)> = layout.buttons.iter().map(|(_, b)| (b.x, b.y)).collect();
        assert_eq!(at[0], (9., 33.));
        assert!((at[1].1 - (33. + 25.333 + 3.)).abs() < 0.01, "{at:?}");
        assert_eq!(layout.buttons[0].1.w, 174.);
        assert_eq!(layout.bar, None);
        assert_eq!(layout.item_at(20., 40.), Some(0));
        assert_eq!(layout.item_at(20., 59.8), None, "between two buttons");
        assert_eq!(layout.item_near(-40., 500.), Some(3));
        // Without its header the items start at the margin; in columns
        // they go across, then down.
        slicer.show_header = false;
        slicer.columns = 3;
        let layout = slicer_layout(&slicer, 4, (192., 265.), 0);
        assert_eq!(layout.header, None);
        assert_eq!(layout.buttons[0].1.w, (174. - 6.) / 3.);
        assert_eq!((layout.buttons[3].1.x, layout.buttons[2].1.y), (9., 9.));
    }

    #[test]
    fn more_items_than_fit_scroll_by_the_row() {
        let slicer = Slicer::new("N", "Slicer_N", "N");
        let layout = slicer_layout(&slicer, 30, (192., 265.), 5);
        // 223 pixels of room, 28.33 a row: seven whole, and part of one.
        assert_eq!((layout.rows, layout.buttons.len()), (7, 8));
        assert_eq!((layout.first_row, layout.last_first_row), (5, 23));
        assert_eq!(layout.buttons[0].0, 5);
        assert_eq!(layout.buttons[0].1.w, 174. - 22.);
        let bar = layout.bar.unwrap();
        assert_eq!((bar.track.x, bar.track.w), (165., 18.));
        assert!(bar.thumb.y > bar.track.y);
        assert_eq!(layout.row_to_show(4, 1), 4);
        assert_eq!(layout.row_to_show(12, 1), 6);
        assert_eq!(layout.row_to_show(6, 1), 5);
        // Scrolled past the end, the last row stays at the bottom.
        let layout = slicer_layout(&slicer, 30, (192., 265.), 99);
        assert_eq!(layout.first_row, 23);
    }

    #[test]
    fn styles_take_their_colours_from_the_theme() {
        let theme = Theme::office_2013();
        let light = slicer_look(None, &theme);
        assert_eq!(light, slicer_look(Some("SlicerStyleLight1"), &theme));
        assert_eq!(light.border, theme.colors.colors[4]);
        let item = |selected, has_data| SlicerItem {
            item: "x".into(),
            label: "x".into(),
            selected,
            has_data,
        };
        assert_eq!(
            light.button(&item(true, true)).fill.0,
            tint_rgb(light.border, 0.6)
        );
        assert_eq!(light.button(&item(false, true)).fill.0, 0xFF_FF_FF);
        assert_eq!(light.button(&item(false, false)).text, 0x82_82_82);
        let dark = slicer_look(Some("SlicerStyleDark3"), &theme);
        assert_eq!(dark.border, theme.colors.colors[6]);
        assert_eq!(dark.button(&item(true, true)).fill.0, dark.border);
        assert_eq!(slicer_look(Some("Mine"), &theme), light);
    }

    #[test]
    fn text_too_long_for_a_button_ends_in_dots() {
        let width = |t: &str| t.chars().count() as f32 * 10.;
        assert_eq!(shortened("abcdef", 60., &width), "abcdef");
        assert_eq!(shortened("abcdefg", 60., &width), "abcde\u{2026}");
        assert_eq!(shortened("abc", 5., &width), "\u{2026}");
    }
}
