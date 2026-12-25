//! How a timeline is laid out and coloured: where its header, labels,
//! blocks and scroll bar are at a size, and the colours of Excel's
//! timeline styles. Lengths are pixels at 100% from the timeline's corner,
//! days 1900 serials. The sizes were measured in Excel 365's window, the
//! colours read from the styles it writes to a file.

use super::slicer_look::shortened;
use super::timelines::{
    DEFAULT_TIMELINE_STYLE, Timeline, TimelineChoice, TimelineLevel, TimelineShown,
};
use crate::SlicerBox;
use crate::chart::Face;
use crate::chart::{Align, Mark};
use crate::style::tint_rgb;
use crate::theme::Theme;

/// Room between the border and what is in it.
const MARGIN: f32 = 8.;
/// The line under the header. Without a header its room stays, but for a
/// few pixels.
const HEADER_LINE: f32 = 25.7;
const NO_HEADER: f32 = 22.5;
/// The row of the selection label and the level, and the middle of each in
/// it; a pixel lower with the larger letters of the label.
const LABEL_ROW: f32 = 28.;
const LEVEL_ROW: f32 = 26.5;
/// The middles of the two lines of labels, the blocks and the scroll bar,
/// from the top of what is under that row.
const UPPER: f32 = 9.7;
const LOWER: f32 = 30.6;
const BLOCKS: f32 = 41.7;
const BLOCK: f32 = 16.6;
const BAR: f32 = 65.2;
/// A button of the scroll bar, and the room between it and the bar, or the
/// blocks when it is beside them.
const BUTTON: (f32, f32) = (15., 16.);
const BAR_GAP: f32 = 1.5;
const BESIDE: f32 = 6.;
const LEAST_THUMB: f32 = 16.;
/// The band that marks where the chosen days are along the scroll bar.
const BAND: f32 = 7.;
/// Between two blocks.
const GAP: f32 = 1.7;
/// How near an end of the chosen days the pointer takes hold of it.
const GRIP: f32 = 4.;
/// The Clear Filter button.
const CLEAR: f32 = 22.;
/// The sizes of the text: 11, 10 and 9 points.
const CAPTION_TEXT: f32 = 44. / 3.;
const LABEL_TEXT: f32 = 40. / 3.;
const SMALL_TEXT: f32 = 12.;
const LINE: f32 = 1.3;

/// How wide a day is.
fn day_width(level: TimelineLevel) -> f32 {
    match level {
        TimelineLevel::Years => 0.147,
        TimelineLevel::Quarters => 0.3772,
        TimelineLevel::Months => 1.4648,
        TimelineLevel::Days => 30.,
    }
}

/// One period of a timeline: its days, the last not among them, and where
/// its block is, cut off at the edges of the view.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineBlock {
    pub from: f64,
    pub to: f64,
    pub place: SlicerBox,
    pub label: String,
    /// Where the label starts, which may be left of the view.
    pub label_x: f32,
}

/// The scroll bar of a timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineBar {
    pub track: SlicerBox,
    /// Nothing where every day is in view.
    pub thumb: Option<SlicerBox>,
    /// Where the chosen days are, if they are one run.
    pub band: Option<SlicerBox>,
}

/// Where the parts of a timeline are.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineLayout {
    pub size: (f32, f32),
    /// The caption and the Clear Filter button; nothing without a header.
    pub header: Option<(SlicerBox, SlicerBox)>,
    pub header_line: f32,
    pub label: Option<SlicerBox>,
    pub level: Option<SlicerBox>,
    /// The part the blocks and their labels are cut off at.
    pub view: SlicerBox,
    /// The upper line of labels: each with where it starts.
    pub upper: Vec<(f32, String)>,
    pub upper_y: f32,
    pub lower_y: f32,
    pub blocks: Vec<TimelineBlock>,
    /// The parts of the bar that are chosen.
    pub chosen: Vec<SlicerBox>,
    /// The gaps between the chosen parts, and after the last.
    pub chosen_gaps: Vec<SlicerBox>,
    pub back: SlicerBox,
    pub forward: SlicerBox,
    pub bar: Option<TimelineBar>,
    /// The first day in view, the last that can be, and how wide a day is.
    pub first: f64,
    pub last_first: f64,
    pub day: f32,
}

/// A part of a timeline the pointer can be on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimelineSpot {
    Clear,
    Level,
    Back,
    Forward,
    Thumb,
    /// The scroll bar before or after its thumb.
    Track {
        forward: bool,
    },
    /// The first or the last end of the chosen days.
    End {
        last: bool,
    },
    /// The period of these days, both in it.
    Period(f64, f64),
}

/// Lays out `timeline` showing `shown` at `size`, its first day in view
/// `first` or the last that can be.
pub fn timeline_layout(
    timeline: &Timeline,
    shown: &TimelineShown,
    size: (f32, f32),
    first: Option<f64>,
) -> TimelineLayout {
    let (w, h) = size;
    let inner = (w - 2. * MARGIN).max(0.);
    let header = timeline.show_header.then(|| {
        let clear = SlicerBox {
            x: w - MARGIN - CLEAR + 3.,
            y: (HEADER_LINE - CLEAR) / 2.,
            w: CLEAR,
            h: CLEAR,
        };
        let caption = SlicerBox {
            x: MARGIN,
            y: 1.,
            w: (clear.x - MARGIN - 4.).max(0.),
            h: HEADER_LINE - 2.,
        };
        (caption, clear)
    });
    let top = if timeline.show_header {
        HEADER_LINE
    } else {
        NO_HEADER
    };
    let row = match (timeline.show_label, timeline.show_level) {
        (true, _) => LABEL_ROW,
        (false, true) => LEVEL_ROW,
        (false, false) => 0.,
    };
    let half = inner / 2.;
    let on_row = |x: f32, w: f32| SlicerBox {
        x,
        y: top + 4.,
        w,
        h: row - 6.,
    };
    let level = timeline
        .show_level
        .then(|| on_row(w - MARGIN - half.min(96.), half.min(96.)));
    let label = timeline.show_label.then(|| {
        let right = level.map_or(w - MARGIN, |l| l.x);
        on_row(MARGIN, (right - MARGIN).max(0.))
    });
    let body = top + row;

    let bar_y = body + BAR;
    let blocks_y = body + BLOCKS;
    let button = |x: f32| SlicerBox {
        x,
        y: match timeline.show_bar {
            true => bar_y,
            false => blocks_y + (BLOCK - BUTTON.1) / 2.,
        },
        w: BUTTON.0,
        h: BUTTON.1,
    };
    let (back, forward) = (button(MARGIN), button(w - MARGIN - BUTTON.0));
    let inset = match timeline.show_bar {
        true => 0.,
        false => BUTTON.0 + BESIDE,
    };
    let view = SlicerBox {
        x: MARGIN + inset,
        y: blocks_y,
        w: (inner - 2. * inset).max(0.),
        h: BLOCK,
    };
    let day = day_width(timeline.level);
    let (start, end) = shown.bounds;
    let fit = f64::from(view.w / day).floor();
    let last_first = (end - fit).max(start);
    let first = first.unwrap_or(last_first).floor().clamp(start, last_first);
    let x_of = |at: f64| view.x + (at - first) as f32 * day;
    let right = view.x + view.w;

    let mut blocks = Vec::new();
    let mut at = timeline.level.start(first);
    while at < end && x_of(at) < right {
        let to = timeline.level.next(at);
        let (from_x, to_x) = (x_of(at).max(view.x), (x_of(to) - GAP).min(right));
        blocks.push(TimelineBlock {
            from: at,
            to,
            place: SlicerBox {
                x: from_x,
                w: (to_x - from_x).max(0.),
                ..view
            },
            label: timeline.level.label(at),
            label_x: x_of(at) + 1.,
        });
        at = to;
    }
    // Each upper label stands over the first of its periods in view whole.
    let mut upper: Vec<(f32, String)> = Vec::new();
    let mut last = None;
    let whole = blocks.iter().filter(|b| b.label_x >= view.x);
    for block in whole {
        if let Some((period, text)) = timeline.level.upper_label(block.from)
            && last != Some(period)
        {
            upper.push((block.label_x, text));
            last = Some(period);
        }
    }

    let days = match shown.choice {
        TimelineChoice::All => Some((start, end)),
        TimelineChoice::Days(from, to) => Some((from.max(start), (to + 1.).min(end))),
        TimelineChoice::Other => None,
    }
    .filter(|(from, to)| from < to);
    let (mut chosen, mut chosen_gaps) = (Vec::new(), Vec::new());
    if let Some((from, to)) = days {
        for block in &blocks {
            let (a, b) = (x_of(from.max(block.from)), x_of(to.min(block.to)));
            let ends = to.min(block.to) == block.to;
            let b = if ends { b - GAP } else { b };
            let part = |a: f32, b: f32| SlicerBox {
                x: a.max(view.x),
                w: b.min(right) - a.max(view.x),
                ..view
            };
            if from >= block.to || to <= block.from {
                continue;
            }
            let place = part(a, b.max(a + 1.));
            if place.w > 0. {
                chosen.push(place);
            }
            let gap = part(b, b + GAP);
            if ends && gap.w > 0. {
                chosen_gaps.push(gap);
            }
        }
    }

    let bar = timeline.show_bar.then(|| {
        let from = back.x + BUTTON.0 + BAR_GAP;
        let track = SlicerBox {
            x: from,
            y: bar_y,
            w: (forward.x - BAR_GAP - from).max(0.),
            h: BUTTON.1,
        };
        let all = (end - start).max(1.) as f32;
        let along = |at: f64| track.x + track.w * (at - start) as f32 / all;
        let thumb = (last_first > start && track.w >= LEAST_THUMB).then(|| {
            let len = (track.w * fit as f32 / all).max(LEAST_THUMB).min(track.w);
            let part = ((first - start) / (last_first - start)) as f32;
            SlicerBox {
                x: track.x + (track.w - len) * part,
                w: len,
                ..track
            }
        });
        TimelineBar {
            track,
            thumb,
            band: days.map(|(from, to)| SlicerBox {
                x: along(from),
                y: bar_y + (BUTTON.1 - BAND) / 2.,
                w: along(to) - along(from),
                h: BAND,
            }),
        }
    });
    TimelineLayout {
        size: (w, h),
        header,
        header_line: HEADER_LINE,
        label,
        level,
        view,
        upper,
        upper_y: body + UPPER,
        lower_y: body + LOWER,
        blocks,
        chosen,
        chosen_gaps,
        back,
        forward,
        bar,
        first,
        last_first,
        day,
    }
}

impl TimelineLayout {
    /// The part at a point, if one is; `shown` is what was laid out.
    pub fn spot_at(&self, shown: &TimelineShown, x: f32, y: f32) -> Option<TimelineSpot> {
        let on = |b: &SlicerBox| b.contains(x, y);
        if self.header.is_some_and(|(_, clear)| on(&clear)) {
            return Some(TimelineSpot::Clear);
        }
        if self.level.is_some_and(|l| on(&l)) {
            return Some(TimelineSpot::Level);
        }
        if on(&self.back) {
            return Some(TimelineSpot::Back);
        }
        if on(&self.forward) {
            return Some(TimelineSpot::Forward);
        }
        if let Some(bar) = &self.bar
            && let Some(thumb) = &bar.thumb
            && on(&bar.track)
        {
            return Some(match on(thumb) {
                true => TimelineSpot::Thumb,
                false => TimelineSpot::Track {
                    forward: x > thumb.x,
                },
            });
        }
        if !on(&self.view) {
            return None;
        }
        if let Some(last) = self.end_at(shown, x) {
            return Some(TimelineSpot::End { last });
        }
        let at = self.blocks.iter().find(|b| x < self.x_of(b.to))?;
        Some(TimelineSpot::Period(at.from, at.to - 1.))
    }

    /// Whether `x` is by the last or the first of the chosen days' ends.
    fn end_at(&self, shown: &TimelineShown, x: f32) -> Option<bool> {
        self.ends(shown)
            .into_iter()
            .rev()
            .find(|(_, at)| (at - x).abs() <= GRIP)
            .map(|(last, _)| last)
    }

    /// The ends of the chosen days that are in view, the last one `true`,
    /// and where they are.
    pub fn ends(&self, shown: &TimelineShown) -> Vec<(bool, f32)> {
        let TimelineChoice::Days(from, to) = shown.choice else {
            return Vec::new();
        };
        let ends = [(false, self.x_of(from)), (true, self.x_of(to + 1.) - GAP)];
        let seen = |x: f32| x >= self.view.x - 0.5 && x <= self.view.x + self.view.w + 0.5;
        ends.into_iter().filter(|(_, x)| seen(*x)).collect()
    }

    /// Where the start of day `at` is.
    pub fn x_of(&self, at: f64) -> f32 {
        self.view.x + (at - self.first) as f32 * self.day
    }

    /// The period of `level` at or nearest to `x`, which may be outside the
    /// view: its first and last days, within what `shown` has.
    pub fn period_near(&self, shown: &TimelineShown, level: TimelineLevel, x: f32) -> (f64, f64) {
        let at = self.first + f64::from((x - self.view.x) / self.day);
        let at = at.floor().clamp(shown.bounds.0, shown.bounds.1 - 1.);
        (level.start(at), level.next(at) - 1.)
    }

    /// The first day in view once the scroll bar's thumb has been pulled
    /// `by` pixels from where `from` was the first.
    pub fn first_after_pull(&self, shown: &TimelineShown, from: f64, by: f32) -> f64 {
        let Some(TimelineBar {
            track,
            thumb: Some(thumb),
            ..
        }) = self.bar
        else {
            return from;
        };
        let room = (track.w - thumb.w).max(1.);
        let start = shown.bounds.0;
        let days = f64::from(by / room) * (self.last_first - start);
        (from + days).round().clamp(start, self.last_first)
    }

    /// The first day in view a page on or back.
    pub fn paged(&self, shown: &TimelineShown, forward: bool) -> f64 {
        let page = f64::from(self.view.w / self.day).floor().max(1.);
        let to = self.first + if forward { page } else { -page };
        to.clamp(shown.bounds.0, self.last_first)
    }

    /// The first day in view a period of `level` on or back, periods whole
    /// at the left edge.
    pub fn stepped(&self, shown: &TimelineShown, level: TimelineLevel, forward: bool) -> f64 {
        let to = match forward {
            true => level.next(self.first),
            false => level.start(self.first - 1.),
        };
        to.clamp(shown.bounds.0, self.last_first)
    }

    /// The first day in view that shows the days `from..=to`, or their
    /// start when they are more than fit.
    pub fn first_to_show(&self, shown: &TimelineShown, from: f64, to: f64) -> f64 {
        let fit = f64::from(self.view.w / self.day).floor();
        let first = if from < self.first {
            from
        } else if to + 1. > self.first + fit {
            (to + 1. - fit).min(from)
        } else {
            self.first
        };
        first.clamp(shown.bounds.0, self.last_first)
    }
}

/// The colours of a timeline style in a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineLook {
    pub back: u32,
    pub border: u32,
    pub header_line: u32,
    pub header_text: u32,
    pub label: u32,
    pub level: u32,
    pub periods: u32,
    /// The colours at the top and the bottom of the chosen blocks.
    pub chosen: (u32, u32),
    pub chosen_gap: u32,
    pub other: u32,
    /// The band along the scroll bar where the chosen days are.
    pub band: u32,
}

/// The timeline styles Excel offers, in the order of its gallery.
pub const TIMELINE_STYLES: [&str; 12] = [
    "TimeSlicerStyleLight1",
    "TimeSlicerStyleLight2",
    "TimeSlicerStyleLight3",
    "TimeSlicerStyleLight4",
    "TimeSlicerStyleLight5",
    "TimeSlicerStyleLight6",
    "TimeSlicerStyleDark1",
    "TimeSlicerStyleDark2",
    "TimeSlicerStyleDark3",
    "TimeSlicerStyleDark4",
    "TimeSlicerStyleDark5",
    "TimeSlicerStyleDark6",
];

/// `over` seen through at `part` on `back`.
fn mixed(over: u32, back: u32, part: f32) -> u32 {
    let channel = |shift: u32| {
        let (a, b) = ((over >> shift) & 0xff, (back >> shift) & 0xff);
        ((a as f32 * part + b as f32 * (1. - part)).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// The colours of the style `name` in `theme`; those of the first style for
/// one zcel does not know.
pub fn timeline_look(name: Option<&str>, theme: &Theme) -> TimelineLook {
    let color = |index: usize, tint: f64| {
        let base = theme.colors.colors.get(index).copied().unwrap_or(0);
        tint_rgb(base, tint)
    };
    let name = name.unwrap_or(DEFAULT_TIMELINE_STYLE);
    let known = TIMELINE_STYLES.iter().position(|s| *s == name).unwrap_or(0);
    let (dark, accent) = (known >= 6, 4 + known % 6);
    let back = color(0, 0.);
    let gap = color(accent, 0.4);
    TimelineLook {
        back,
        border: color(accent, 0.),
        header_line: color(accent, 0.),
        header_text: color(1, 0.),
        label: color(accent, -0.25),
        level: color(1, 0.5),
        periods: color(1, 0.5),
        chosen: match dark {
            true => (color(accent, 0.), color(accent, -0.5)),
            false => (color(accent, 0.6), color(accent, 0.)),
        },
        chosen_gap: gap,
        other: color(0, if dark { -0.25 } else { -0.15 }),
        band: mixed(gap, back, 0.235),
    }
}

/// A timeline as marks, for paper: `measure` gives a text's width at a size
/// in pixels, in a face. What is below its frame is the caller's to cut
/// off.
pub fn timeline_marks(
    timeline: &Timeline,
    shown: &TimelineShown,
    look: &TimelineLook,
    size: (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Vec<Mark> {
    let layout = timeline_layout(timeline, shown, size, timeline.scroll);
    let (w, h) = size;
    let rect = |b: &SlicerBox, fill: u32, stroke: Option<u32>| Mark::Rect {
        x: b.x,
        y: b.y,
        w: b.w,
        h: b.h,
        fill: Some(fill),
        stroke: stroke.map(|c| (c, 1.)),
    };
    let text = |x: f32, middle: f32, text: String, size: f32, color: u32| Mark::Text {
        x,
        y: middle - size * LINE / 2.,
        text,
        size,
        face: Face::weighted(size == CAPTION_TEXT),
        color,
        align: Align::Start,
    };
    let whole = SlicerBox { x: 0., y: 0., w, h };
    let mut marks = vec![rect(&whole, look.back, Some(look.border))];
    if let Some((caption, _)) = &layout.header {
        let fits = |t: &str| measure(t, CAPTION_TEXT, Face::weighted(true));
        marks.push(text(
            caption.x,
            caption.y + caption.h / 2.,
            shortened(&timeline.caption, caption.w, &fits),
            CAPTION_TEXT,
            look.header_text,
        ));
        marks.push(Mark::Line {
            points: vec![
                (MARGIN, layout.header_line),
                (w - MARGIN, layout.header_line),
            ],
            color: look.header_line,
            width: 1.,
        });
    }
    if let Some(b) = &layout.label {
        let fits = |t: &str| measure(t, LABEL_TEXT, Face::PLAIN);
        let said = shortened(&shown.label, b.w, &fits);
        marks.push(text(b.x, b.y + b.h / 2., said, LABEL_TEXT, look.label));
    }
    if let Some(b) = &layout.level {
        let name = timeline.level.name().to_owned();
        let x = b.x + b.w - 18. - measure(&name, SMALL_TEXT, Face::PLAIN);
        marks.push(text(x, b.y + b.h / 2., name, SMALL_TEXT, look.level));
    }
    let view = &layout.view;
    let lower = layout
        .blocks
        .iter()
        .map(|b| (b.label_x, &b.label, layout.lower_y));
    let upper = layout.upper.iter().map(|(x, t)| (*x, t, layout.upper_y));
    for (x, label, y) in upper.chain(lower) {
        // A label cut off at an edge is left out.
        if x >= view.x && x + measure(label, SMALL_TEXT, Face::PLAIN) <= view.x + view.w {
            marks.push(text(x, y, label.clone(), SMALL_TEXT, look.periods));
        }
    }
    marks.extend(
        layout
            .blocks
            .iter()
            .map(|b| rect(&b.place, look.other, None)),
    );
    // The shade from the top of a chosen block to its bottom, in bands.
    const BANDS: u32 = 8;
    for place in &layout.chosen {
        for n in 0..BANDS {
            let part = SlicerBox {
                y: place.y + place.h * n as f32 / BANDS as f32,
                h: place.h / BANDS as f32,
                ..*place
            };
            let shade = mixed(
                look.chosen.1,
                look.chosen.0,
                (n as f32 + 0.5) / BANDS as f32,
            );
            marks.push(rect(&part, shade, None));
        }
    }
    marks.extend(
        layout
            .chosen_gaps
            .iter()
            .map(|b| rect(b, look.chosen_gap, None)),
    );
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::date_serial;

    fn day(y: i64, m: i64, d: i64) -> f64 {
        date_serial(y, m, d)
    }

    fn shown(choice: TimelineChoice) -> TimelineShown {
        TimelineShown {
            bounds: (day(2024, 1, 1), day(2026, 1, 1)),
            choice,
            label: String::new(),
        }
    }

    const SIZE: (f32, f32) = (350.3, 144.);

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.2
    }

    #[test]
    fn the_blocks_are_where_excel_puts_them() {
        let mut t = Timeline::new("When", "NativeTimeline_When", "When");
        // Excel's window at 175%, March to May chosen: where the blocks of
        // January to August start.
        let spring = shown(TimelineChoice::Days(day(2024, 3, 1), day(2024, 5, 31)));
        let layout = timeline_layout(&t, &spring, SIZE, Some(day(2024, 1, 1)));
        let found: Vec<f32> = layout.blocks.iter().map(|b| b.place.x).collect();
        let excel = [14., 93., 168., 247., 324., 404., 481., 560.].map(|x| x / 1.75);
        assert_eq!(found.len(), excel.len());
        assert!(
            found.iter().zip(excel).all(|(a, b)| near(*a, b)),
            "{found:?}"
        );
        assert_eq!((layout.chosen.len(), layout.chosen_gaps.len()), (3, 3));
        assert!(near(layout.view.y, 167. / 1.75) && near(layout.view.h, 29. / 1.75));
        let bar = layout.bar.unwrap();
        let thumb = bar.thumb.unwrap();
        assert!(near(thumb.x, 43. / 1.75) && near(thumb.w, 165. / 1.75));
        assert!(near(thumb.y, 209. / 1.75));
        let labels: Vec<&str> = layout.blocks.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(
            labels,
            ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG"]
        );
        assert_eq!(layout.upper.len(), 1);
        assert_eq!(layout.upper[0].1, "2024");
        // Quarters and years.
        for (level, excel) in [
            (
                TimelineLevel::Quarters,
                &[14., 74., 134., 195., 255., 315., 375., 436.][..],
            ),
            (TimelineLevel::Years, &[14., 108.]),
        ] {
            t.level = level;
            let layout = timeline_layout(&t, &spring, SIZE, None);
            let found: Vec<f32> = layout.blocks.iter().map(|b| b.place.x * 1.75).collect();
            assert_eq!(found.len(), excel.len());
            let same = |(a, b): (&f32, &f32)| (a - b).abs() < 2.5;
            assert!(found.iter().zip(excel).all(same), "{found:?}");
            assert_eq!(layout.bar.unwrap().thumb, None, "every day is in view");
        }
    }

    #[test]
    fn a_new_timeline_is_scrolled_to_its_end() {
        let t = Timeline::new("When", "NativeTimeline_When", "When");
        let all = shown(TimelineChoice::All);
        let layout = timeline_layout(&t, &all, SIZE, None);
        // Excel writes 2025-05-18 or the day after to the file.
        assert_eq!(layout.first, day(2025, 5, 18));
        let upper: Vec<&str> = layout.upper.iter().map(|u| u.1.as_str()).collect();
        assert_eq!(upper, ["2025"]);
        assert!(layout.blocks[0].label_x < layout.view.x, "May is cut off");
        assert!(layout.upper[0].0 > layout.view.x + 10., "over June");
        assert_eq!(layout.chosen.len(), layout.blocks.len());
        // Pages and steps stay within the data.
        assert_eq!(layout.paged(&all, true), layout.first);
        let step = |on| layout.stepped(&all, TimelineLevel::Months, on);
        assert_eq!((step(false), step(true)), (day(2025, 5, 1), layout.first));
        assert_eq!(
            layout.first_after_pull(&all, layout.first, -1000.),
            day(2024, 1, 1)
        );
    }

    #[test]
    fn the_rows_close_up_as_excel_s_do() {
        let all = shown(TimelineChoice::All);
        let rows = |change: fn(&mut Timeline)| {
            let mut t = Timeline::new("When", "NativeTimeline_When", "When");
            change(&mut t);
            let l = timeline_layout(&t, &all, SIZE, None);
            (l.upper_y, l.view.y, l.back.y, l.view.x)
        };
        let close = |found: (f32, f32, f32, f32), excel: [f32; 4]| {
            let excel = excel.map(|v| v / 1.75);
            let found = [found.0, found.1, found.2, found.3];
            assert!(
                found.iter().zip(excel).all(|(a, b)| near(*a, b)),
                "{found:?} {excel:?}"
            );
        };
        close(rows(|_| ()), [111., 167., 209., 14.]);
        close(rows(|t| t.show_header = false), [106., 161., 203., 14.]);
        close(
            rows(|t| (t.show_label, t.show_level) = (false, false)),
            [62., 118., 160., 14.],
        );
        close(rows(|t| t.show_bar = false), [111., 167., 167., 51.]);
    }

    #[test]
    fn the_pointer_finds_the_parts() {
        let t = Timeline::new("When", "NativeTimeline_When", "When");
        let feb = shown(TimelineChoice::Days(day(2024, 2, 1), day(2024, 2, 29)));
        let layout = timeline_layout(&t, &feb, SIZE, Some(day(2024, 1, 1)));
        let at = |x: f32, y: f32| layout.spot_at(&feb, x, y);
        let y = layout.view.y + 5.;
        assert_eq!(
            at(30., y),
            Some(TimelineSpot::Period(day(2024, 1, 1), day(2024, 1, 31)))
        );
        assert_eq!(at(53., y), Some(TimelineSpot::End { last: false }));
        assert_eq!(at(95., y), Some(TimelineSpot::End { last: true }));
        assert_eq!(at(338., 13.), Some(TimelineSpot::Clear));
        assert_eq!(at(320., 40.), Some(TimelineSpot::Level));
        assert_eq!(at(12., 127.), Some(TimelineSpot::Back));
        assert_eq!(at(40., 127.), Some(TimelineSpot::Thumb));
        assert_eq!(at(200., 127.), Some(TimelineSpot::Track { forward: true }));
        assert_eq!(at(100., 40.), None);
        // Past the end, the last period there is.
        let last = layout.period_near(&feb, TimelineLevel::Months, 5000.);
        assert_eq!(last, (day(2025, 12, 1), day(2025, 12, 31)));
    }

    #[test]
    fn styles_have_excel_s_colours() {
        let mut theme = Theme::office_2013();
        let colors = [0x15_60_82, 0x00E9_7132, 0x19_6B_24, 0x0F_9E_D5];
        theme.colors.colors[4..8].copy_from_slice(&colors);
        let light = timeline_look(None, &theme);
        assert_eq!((light.border, light.other), (0x15_60_82, 0xD9_D9_D9));
        // Excel's own rounding makes the first 83CCEB and the gap 44B3E1.
        assert_eq!(light.chosen, (0x83_CB_EB, 0x15_60_82));
        assert_eq!((light.chosen_gap, light.level), (0x46_B1_E1, 0x80_80_80));
        assert_eq!((light.label, light.band), (0x10_48_62, 0xD4_ED_F8));
        let dark = timeline_look(Some("TimeSlicerStyleDark4"), &theme);
        assert_eq!((dark.border, dark.other), (0x0F_9E_D5, 0xBF_BF_BF));
    }
}
