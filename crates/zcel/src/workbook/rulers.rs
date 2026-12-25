//! The rulers of Page Layout view: one across the top and one down the
//! left, measuring the page the active cell is on from where its margins
//! end, with the margins' ends to drag.
//!
//! Measured in Excel 365 for Windows at 175% (captures of its window):
//! the ruler across is 17 pixels high under 5 of the desk and lies
//! above the column headers, the one down is 18 wide right of 6 of the
//! desk and lies left of the row headers; a line of `#ABABAB` runs
//! along its outer edge as far as the paper goes; the part over the
//! margins is `#F2F2F2` and the part between them the desk's
//! `#F0F0F0`, with the active cell's column and row `#F4FBF7`; a short
//! tick every eighth of an inch and a line the ruler's whole depth at
//! each inch, its number before the line. A region that measures in centimetres
//! has a number at each and a tick every quarter.
//!
//! Where the ruler's parts lie is the state's (`GridState::ruler`), as
//! is what a drag makes of a margin (`GridState::margin_dragged`); this
//! file paints them and follows the pointer.

use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Rgba, Role, SharedString, Window, canvas, div, fill, point, prelude::*, px, size,
};

use super::a11y_shell::{Access, on_set};
use super::{Drag, Workbook, colors, styling, theme, tokens};
use crate::state::{MarginGrip, Ruler};
use zcel_core::Axis;

/// The height of the ruler across and the width of the one down.
const ACROSS_H: f32 = 17.;
const DOWN_W: f32 = 18.;
/// The desk above the ruler across and left of the one down.
const ACROSS_PAD: f32 = 5.;
const DOWN_PAD: f32 = 6.;
/// The size of the rulers' numbers.
const NUMBER_PX: f32 = 10.;
/// How far the place to take hold of a margin reaches.
const GRIP: f32 = 7.;
/// The centimetres in an inch.
const CM_PER_INCH: f32 = 2.54;

/// Whether the system's region measures in centimetres: all do but the
/// United States, Liberia and Myanmar.
pub(super) fn metric() -> bool {
    static METRIC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *METRIC.get_or_init(|| sys_locale::get_locale().is_none_or(|tag| metric_tag(&tag)))
}

fn metric_tag(tag: &str) -> bool {
    !tag.split(['-', '_'])
        .skip(1)
        .any(|part| matches!(part.to_ascii_uppercase().as_str(), "US" | "LR" | "MM"))
}

/// A margin's size as the tip of a drag says it: `inches` in the
/// region's unit.
pub(super) fn margin_text(name: &str, inches: f64, metric: bool) -> String {
    if metric {
        format!("{name}: {:.2} Centimeters", inches * 2.54)
    } else {
        format!("{name}: {inches:.2} Inches")
    }
}

/// The inches of a margin's size as it is typed: a number in the region's
/// unit, or with the unit after it, as [`margin_text`] says it.
fn margin_inches(text: &str, metric: bool) -> Option<f64> {
    let text = text.trim().to_lowercase();
    let unit = text.trim_start_matches(|c: char| !c.is_alphabetic() && c != '"');
    let number = text[..text.len() - unit.len()].trim();
    let number: f64 = number.replace(',', ".").parse().ok()?;
    let cm = match unit {
        "" => metric,
        "\"" | "in" | "inch" | "inches" => false,
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => true,
        _ => return None,
    };
    let per_inch = if cm { f64::from(CM_PER_INCH) } else { 1. };
    Some(number / per_inch)
}

/// The margin `grip` has hold of, by name and in inches. The one before
/// the columns is the right one on a right-to-left sheet.
fn grip_margin(
    grip: MarginGrip,
    m: &zcel_core::print::Margins,
    right_to_left: bool,
) -> (&'static str, f64) {
    match (grip.axis, grip.leading != right_to_left, grip.leading) {
        (Axis::Cols, true, _) => ("Left Margin", m.left),
        (Axis::Cols, false, _) => ("Right Margin", m.right),
        (Axis::Rows, _, true) => ("Top Margin", m.top),
        (Axis::Rows, _, false) => ("Bottom Margin", m.bottom),
    }
}

/// The ticks of a ruler from `from` to `to` pixels: each with where it
/// is, how long it is (0 a short one, 1 a longer one, 2 the ruler's
/// whole depth) and the number it carries.
pub(super) fn ticks(ruler: &Ruler, metric: bool) -> Vec<(f32, u8, Option<u32>)> {
    // An eighth of an inch, or a quarter of a centimetre.
    let (step, per_unit) = if metric {
        (ruler.inch / CM_PER_INCH / 4., 4)
    } else {
        (ruler.inch / 8., 8)
    };
    if step < 1. {
        return Vec::new();
    }
    let first = ((ruler.paper.0 - ruler.zero) / step).ceil() as i32;
    let last = ((ruler.paper.1 - ruler.zero) / step).floor() as i32;
    // Numbers too close to read are thinned out.
    let every = (1..)
        .find(|n| *n as f32 * step * per_unit as f32 >= 2. * NUMBER_PX)
        .unwrap_or(1);
    (first..=last)
        .filter(|k| *k != 0)
        .filter_map(|k| {
            let at = ruler.zero + k as f32 * step;
            let n = k.unsigned_abs();
            if n % per_unit == 0 {
                let unit = n / per_unit;
                // A number at the paper's very start has no room.
                let room = at - ruler.paper.0 >= NUMBER_PX;
                Some((at, 2, (room && unit % every == 0).then_some(unit)))
            } else if n % (per_unit / 2) == 0 {
                Some((at, 1, None))
            } else {
                // Short ticks closer than three pixels are left out.
                (step >= 3.).then_some((at, 0, None))
            }
        })
        .collect()
}

struct Paint {
    ground: Hsla,
    margin: Hsla,
    body: Hsla,
    active: Hsla,
    line: Hsla,
    text: Hsla,
}

/// A colour Excel's ruler has in its light theme; in the dark theme and
/// a contrast theme, which were not measured, a token instead.
fn measured(excel: u32, instead: fn() -> Rgba) -> Hsla {
    let theme = theme::current();
    if theme.dark || theme.contrast {
        instead().into()
    } else {
        gpui::rgb(excel).into()
    }
}

impl Paint {
    fn now() -> Self {
        Self {
            ground: colors::bg4().into(),
            margin: measured(0xF2F2F2, colors::bg3),
            body: colors::bg4().into(),
            active: measured(0xF4FBF7, colors::grid_header_selected_bg),
            line: measured(0xABABAB, colors::fg4),
            text: colors::grid_header_text().into(),
        }
    }
}

impl Workbook {
    /// The room the rulers take left of the row headers and above the
    /// column headers.
    pub(super) fn ruler_gutter(&self) -> (f32, f32) {
        if self.state.rulers_shown() {
            (DOWN_PAD + DOWN_W, ACROSS_PAD + ACROSS_H)
        } else {
            (0., 0.)
        }
    }

    /// The grid with Page Layout view's rulers round it.
    pub(super) fn with_rulers(&mut self, grid: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        if !self.state.rulers_shown() {
            return grid;
        }
        let (header_w, header_h) = self.header_size();
        let ground: Hsla = colors::bg4().into();
        // On a right-to-left sheet the ruler down is at the right, past
        // the row headers, and the one across starts past the scroll bar.
        let rtl = self.state.right_to_left();
        let before = if rtl {
            super::SCROLL_BAR
        } else {
            DOWN_PAD + DOWN_W + header_w
        };
        let across = div()
            .flex()
            .flex_none()
            .h(px(ACROSS_PAD + ACROSS_H))
            .pt(px(ACROSS_PAD))
            .bg(ground)
            .child(div().flex_none().w(px(before)).h_full())
            .child(self.ruler(Axis::Cols, cx));
        let down = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(DOWN_PAD + DOWN_W))
            .pl(px(DOWN_PAD))
            .bg(ground)
            .child(div().flex_none().h(px(header_h)).w_full())
            .child(self.ruler(Axis::Rows, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(across)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(rtl, |d| d.flex_row_reverse())
                    .child(down)
                    .child(div().flex_1().min_w_0().flex().flex_col().child(grid)),
            )
            .into_any_element()
    }

    /// The ruler along `axis`, its start where the cell area's is.
    fn ruler(&self, axis: Axis, cx: &mut Context<Self>) -> AnyElement {
        let band = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        let Some(ruler) = self.state.ruler(axis) else {
            return band.into_any_element();
        };
        let marks = ticks(&ruler, metric());
        let paint = Paint::now();
        let across = axis == Axis::Cols;
        // The ruler across is counted the way the sheet runs, and drawn
        // from the right on a right-to-left one.
        let rtl = self.state.right_to_left();
        let mirror = (across && rtl).then(|| self.state.viewport_width());
        let painted = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                paint_ruler(&ruler, &marks, &paint, (across, mirror), bounds, window, cx);
            },
        );
        let setup = self.state.page_setup();
        let m = setup.margins;
        let grips = [(true, ruler.zero), (false, ruler.end)].map(|(leading, at)| {
            let grip = MarginGrip { axis, leading };
            let (name, inches) = grip_margin(grip, &m, rtl);
            let value = margin_text(name, inches, metric());
            let value = value
                .split_once(": ")
                .map_or_else(String::new, |v| v.1.to_owned());
            let el = Access::new(Role::Slider, name)
                .value(value)
                .editable()
                .apply(div().id((
                    "margin-grip",
                    usize::from(across) * 2 + usize::from(leading),
                )))
                .absolute();
            let el = on_set(
                el,
                cx,
                Rc::new(move |this, text, _, cx| {
                    if let Some(inches) = margin_inches(text, metric()) {
                        this.apply(cx, |s| s.set_margin(grip, inches));
                    }
                }),
            );
            let el = if across {
                el.left(px(self.state.sheet_x(at) - GRIP / 2.))
                    .top_0()
                    .w(px(GRIP))
                    .h_full()
                    .cursor(CursorStyle::ResizeLeftRight)
            } else {
                el.top(px(at - GRIP / 2.))
                    .left_0()
                    .h(px(GRIP))
                    .w_full()
                    .cursor(CursorStyle::ResizeUpDown)
            };
            el.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if this.is_modal() {
                        return;
                    }
                    this.update(cx, |s| {
                        s.commit();
                    });
                    this.drag = Drag::Margin { grip, to: at };
                    cx.notify();
                }),
            )
        });
        band.child(painted.absolute().size_full())
            .children(grips)
            .into_any_element()
    }

    /// Follows the pointer with the margin taken hold of; whether one
    /// is.
    pub(super) fn drag_margin(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let Drag::Margin { grip, .. } = self.drag else {
            return false;
        };
        let (header_w, header_h) = self.header_size();
        let to = match grip.axis {
            Axis::Cols => self
                .state
                .sheet_x(f32::from(event.position.x) - self.grid_left() - header_w),
            Axis::Rows => f32::from(event.position.y) - self.grid_top() - header_h,
        };
        self.drag = Drag::Margin { grip, to };
        cx.notify();
        true
    }

    /// Lets the margin go where it was dragged to.
    pub(super) fn drop_margin(&mut self, grip: MarginGrip, to: f32, cx: &mut Context<Self>) {
        self.state.drag_margin(grip, to);
        self.sync_siblings(cx);
        cx.notify();
    }

    /// While a margin is dragged: a line across the cells where it would
    /// be let go, and beside the pointer what the margin would measure.
    pub(super) fn margin_guide(&self) -> Option<AnyElement> {
        let Drag::Margin { grip, to } = self.drag else {
            return None;
        };
        let margins = self.state.margin_dragged(grip, to)?;
        let ruler = self.state.ruler(grip.axis)?;
        let (name, inches) = grip_margin(grip, &margins, self.state.right_to_left());
        let from_edge = inches as f32 * ruler.inch;
        let at = if grip.leading {
            ruler.paper.0 + from_edge
        } else {
            ruler.paper.1 - from_edge
        };
        let hairline = styling::hairline();
        let line = div().absolute().bg(colors::fg2());
        let tip = div()
            .absolute()
            .px_1()
            .bg(colors::bg1())
            .border(px(hairline))
            .border_color(colors::stroke_control())
            .text_size(px(tokens::TYPE_BODY.size))
            .text_color(colors::fg1())
            .whitespace_nowrap()
            .child(SharedString::from(margin_text(name, inches, metric())));
        let (line, tip) = match grip.axis {
            Axis::Cols => {
                let at = self.state.sheet_x(at);
                (
                    line.left(px(at)).top_0().w(px(hairline)).h_full(),
                    tip.left(px(at + 6.)).top(px(4.)),
                )
            }
            Axis::Rows => (
                line.top(px(at)).left_0().h(px(hairline)).w_full(),
                tip.top(px(at + 6.)).left(px(4.)),
            ),
        };
        Some(
            div()
                .absolute()
                .size_full()
                .child(line)
                .child(tip)
                .into_any_element(),
        )
    }
}

/// Paints a ruler into `bounds`, whose start is the cell area's: the
/// one `across` or the one down, the one across from the right edge of a
/// cell area `mirror` wide when the sheet runs from right to left.
fn paint_ruler(
    ruler: &Ruler,
    marks: &[(f32, u8, Option<u32>)],
    paint: &Paint,
    (across, mirror): (bool, Option<f32>),
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let scale = window.scale_factor();
    let hairline = px(1. / scale);
    let snap = |v: f32| px((v * scale).round() / scale);
    let depth = if across {
        bounds.size.height
    } else {
        bounds.size.width
    };
    // The part of the ruler from `a` to `b` pixels along it, `d` deep
    // from its outer edge.
    // With `mirror`, the width of the cell area, the ruler is drawn from
    // its right edge.
    let part = |a: Pixels, b: Pixels, d: Pixels| {
        if let Some(extent) = mirror {
            Bounds::new(
                bounds.origin + point(px(extent) - b, px(0.)),
                size(b - a, d),
            )
        } else if across {
            Bounds::new(bounds.origin + point(a, px(0.)), size(b - a, d))
        } else {
            Bounds::new(bounds.origin + point(px(0.), a), size(d, b - a))
        }
    };
    let span = |a: f32, b: f32| part(snap(a), snap(b), depth);
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        window.paint_quad(fill(bounds, paint.ground));
        window.paint_quad(fill(span(ruler.paper.0, ruler.paper.1), paint.margin));
        window.paint_quad(fill(span(ruler.zero, ruler.end), paint.body));
        let edge = part(snap(ruler.paper.0), snap(ruler.paper.1), hairline);
        window.paint_quad(fill(edge, paint.line));
        let (from, to) = ruler.active;
        window.paint_quad(fill(
            span(from.max(ruler.zero), to.min(ruler.end)),
            paint.active,
        ));
        for (at, length, number) in marks {
            let at = snap(*at);
            let deep = match length {
                0 => px(3.),
                1 => px(5.),
                _ => depth,
            };
            window.paint_quad(fill(part(at, at + hairline, deep), paint.line));
            let Some(number) = number else {
                continue;
            };
            let mut style = window.text_style();
            style.color = paint.text;
            let text = SharedString::from(number.to_string());
            let run = style.to_run(text.len());
            let line = window
                .text_system()
                .shape_line(text, px(NUMBER_PX), &[run], None);
            // The number stands before its line: left of it on the
            // ruler across, above it on the one down.
            let origin = if let Some(extent) = mirror {
                bounds.origin + point(px(extent) - at + px(2.), depth - px(NUMBER_PX + 3.))
            } else if across {
                bounds.origin + point(at - line.width - px(2.), depth - px(NUMBER_PX + 3.))
            } else {
                bounds.origin
                    + point(
                        (depth - line.width).max(px(0.)) - px(2.),
                        at - px(NUMBER_PX + 3.),
                    )
            };
            let _ = line.paint(
                origin,
                px(NUMBER_PX + 2.),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_says_the_unit() {
        assert!(!metric_tag("en-US"));
        assert!(!metric_tag("es_US"));
        assert!(metric_tag("en-GB"));
        assert!(metric_tag("de-DE"));
        assert!(metric_tag("sr-Latn-RS"));
        assert!(metric_tag("en"));
        assert_eq!(
            margin_text("Left Margin", 0.7, false),
            "Left Margin: 0.70 Inches"
        );
        assert_eq!(
            margin_text("Top Margin", 0.7, true),
            "Top Margin: 1.78 Centimeters"
        );
    }

    #[test]
    fn a_ruler_ticks_eighths_and_numbers_the_inches() {
        let ruler = Ruler {
            paper: (10., 10. + 816.),
            zero: 10. + 96.,
            end: 10. + 816. - 96.,
            inch: 96.,
            active: (106., 170.),
        };
        let marks = ticks(&ruler, false);
        // Eight to the inch over eight and a half inches, less the zero.
        assert_eq!(marks.len(), 68);
        let numbered: Vec<(f32, u32)> = marks
            .iter()
            .filter_map(|(at, _, n)| Some((*at, (*n)?)))
            .collect();
        // The margin's inch counts back from the zero, and has no number
        // where the paper starts.
        assert!(marks.contains(&(10., 2, None)));
        assert_eq!(numbered[0], (202., 1));
        assert_eq!(numbered.last(), Some(&(106. + 7. * 96., 7)));
        assert!(marks.contains(&(106. + 48., 1, None)));
        assert!(marks.contains(&(106. + 12., 0, None)));
        // In centimetres: a number at each, a tick every quarter.
        let marks = ticks(&ruler, true);
        let cm = 96. / 2.54;
        assert!(
            marks
                .iter()
                .any(|m| (m.0 - (106. + cm)).abs() < 0.01 && m.2 == Some(1))
        );
        // A small page's numbers are thinned and its short ticks dropped.
        let small = Ruler {
            inch: 9.6,
            paper: (0., 81.6),
            zero: 9.6,
            end: 72.,
            active: (0., 0.),
        };
        let marks = ticks(&small, false);
        assert!(marks.iter().all(|m| m.1 > 0));
        assert!(marks.iter().filter_map(|m| m.2).all(|n| n % 3 == 0));
    }

    #[test]
    fn a_margins_size_is_read_as_it_is_said() {
        for (text, metric, inches) in [
            ("1.5", false, Some(1.5)),
            ("2.54", true, Some(1.)),
            ("2,54", true, Some(1.)),
            ("0.70 Inches", true, Some(0.7)),
            ("2.54 Centimeters", false, Some(1.)),
            ("2.54cm", false, Some(1.)),
            ("1\"", true, Some(1.)),
            ("", false, None),
            ("wide", false, None),
            ("3 feet", false, None),
        ] {
            let read = margin_inches(text, metric);
            assert!(
                match (read, inches) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    (a, b) => a == b,
                },
                "{text}: {read:?}"
            );
        }
    }
}
