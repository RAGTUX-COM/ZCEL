//! The Border page of Format Cells: the line, the presets, and the
//! selection's lines by place, on the picture and on the buttons round
//! it.

use std::cell::Cell;

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, point};

use super::*;
use crate::state::{Line, Zone};

const LINE_W: f32 = 54.;
const LINE_H_CELL: f32 = 18.;
const LINE_COLOR_W: f32 = 119.;
const SIDE: f32 = 25.;
const PICTURE_W: f32 = 158.;
const PICTURE_H: f32 = 107.;
/// The space round the cells of the picture.
const PICTURE_PAD: f32 = 12.;
/// How near a line of the picture a press has to be to set it.
const NEAR: f32 = 10.;
/// The Border page's lines, as Excel lays them out: down its first
/// column, then down its second.
const LINES: [(&str, Option<BorderStyle>); 14] = [
    ("None", None),
    ("Hair", Some(BorderStyle::Hair)),
    ("Dotted", Some(BorderStyle::Dotted)),
    ("Dash Dot Dot", Some(BorderStyle::DashDotDot)),
    ("Dash Dot", Some(BorderStyle::DashDot)),
    ("Dashed", Some(BorderStyle::Dashed)),
    ("Thin", Some(BorderStyle::Thin)),
    ("Medium Dash Dot Dot", Some(BorderStyle::MediumDashDotDot)),
    ("Slanted Dash Dot", Some(BorderStyle::SlantDashDot)),
    ("Medium Dash Dot", Some(BorderStyle::MediumDashDot)),
    ("Medium Dashed", Some(BorderStyle::MediumDashed)),
    ("Medium", Some(BorderStyle::Medium)),
    ("Thick", Some(BorderStyle::Thick)),
    ("Double", Some(BorderStyle::Double)),
];

const OUTLINE: [Zone; 4] = [Zone::Top, Zone::Bottom, Zone::Left, Zone::Right];

impl FormatDialog {
    /// The line the Border page draws now, or none to take lines away.
    fn line(&self) -> Option<Border> {
        self.border_style.map(|style| Border {
            style,
            color: self.border_color,
        })
    }

    /// Whether the selection has a place `zone` for a line: one cell has
    /// nothing inside.
    fn has_zone(&self, zone: Zone) -> bool {
        self.edges.get(zone) != Line::Unseen
    }

    /// Toggles the line at `zone`: off if it is the current line, else
    /// the current line.
    pub(super) fn toggle_zone(&mut self, zone: Zone) {
        let line = self.line();
        let same = self.edges.get(zone) == Line::Same(line);
        self.edges.set(zone, if same { None } else { line });
    }

    /// Toggles the diagonal that goes up, or the one that goes down.
    fn toggle_diagonal(&mut self, up: bool) {
        let now = self.edges.diagonal.line();
        let (was_up, was_down) = now.map_or((false, false), |d| (d.up, d.down));
        let (up, down) = if up {
            (!was_up, was_down)
        } else {
            (was_up, !was_down)
        };
        let border = self.line().filter(|_| up || down);
        let diagonal = border.map(|border| Diagonal { border, up, down });
        self.edges.diagonal = Line::Same(diagonal);
    }

    /// The presets: the current line at each of `zones` the selection has.
    fn preset(&mut self, zones: &[Zone], line: Option<Border>) {
        for zone in zones {
            if self.has_zone(*zone) {
                self.edges.set(*zone, line);
            }
        }
    }
}

impl Workbook {
    pub(super) fn fc_border_page(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        // Made in the order Tab takes them in, which is Excel's: the
        // line, its colour, the presets, then the sides.
        let line = Self::fc_border_line(d, cx);
        let presets = Self::fc_border_presets(d, cx);
        let sides = Self::fc_border_sides(d, cx);
        let right = stack()
            .flex_1()
            .gap_1p5()
            .child(heading("Presets"))
            .child(presets)
            .child(heading("Border"))
            .child(sides);
        stack()
            .gap_2()
            .child(div().flex().gap_2p5().child(line).child(right))
            .child(
                "The selected border style can be applied by clicking the presets, preview \
                 diagram or the buttons above.",
            )
    }

    /// The line to draw with: its style and colour.
    fn fc_border_line(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let style_label = dialog::label("&Style:");
        let mut lines: Vec<Stateful<Div>> = LINES
            .iter()
            .map(|(name, style)| {
                let style = *style;
                widgets::radio_cell(
                    *name,
                    d.border_style == style,
                    line_sample(style),
                    cx,
                    move |this, _, cx| this.edit_format_cells(cx, |d| d.border_style = style),
                )
                .w(px(LINE_W))
                .h(px(LINE_H_CELL))
            })
            .collect();
        let ids: Vec<gpui::ElementId> = lines
            .iter_mut()
            .filter_map(|l| l.interactivity().element_id.clone())
            .collect();
        dialog::join_radios(&ids);
        let right = lines.split_off(LINES.len() / 2);
        let label = dialog::label("&Color:");
        let color = Self::fc_color("Color", d.border_color, LINE_COLOR_W, cx, |d, color| {
            d.border_color = color
        });
        let styles = div()
            .flex()
            .gap_1()
            .child(stack().gap_0().children(lines))
            .child(stack().gap_0().children(right));
        let content = stack()
            .gap_1p5()
            .child(style_label)
            .child(styles)
            .child(stack().child(label).child(color));
        framed("Line", content).flex_none()
    }

    fn fc_border_presets(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let none = dialog::button("&None", cx, |this, _, cx| {
            this.edit_format_cells(cx, |d| {
                d.preset(&Zone::ALL, None);
                d.edges.diagonal = Line::Same(None);
            });
        });
        let outline = dialog::button("&Outline", cx, |this, _, cx| {
            this.edit_format_cells(cx, |d| d.preset(&OUTLINE, d.line()));
        });
        let inside = if d.has_zone(Zone::Horizontal) || d.has_zone(Zone::Vertical) {
            dialog::button("&Inside", cx, |this, _, cx| {
                this.edit_format_cells(cx, |d| {
                    d.preset(&[Zone::Horizontal, Zone::Vertical], d.line())
                });
            })
        } else {
            dialog::disabled_button("&Inside")
        };
        div()
            .flex()
            .ml_2p5()
            .gap(px(controls::BUTTON_GAP))
            .children([none, outline, inside].map(|b| b.min_w(px(controls::BUTTON_W))))
    }

    /// The button of the line at `zone`: down when the selection has one,
    /// between the two when some of its cells have.
    fn fc_border_zone(
        d: &FormatDialog,
        label: &'static str,
        zone: Zone,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = match d.edges.get(zone) {
            Line::Unseen => {
                return widgets::disabled_toggle(label, side_picture(zone)).size(px(SIDE));
            }
            Line::Same(line) => Some(line.is_some()),
            Line::Mixed => None,
        };
        widgets::tri_toggle(label, on, side_picture(zone), cx, move |this, _, cx| {
            this.edit_format_cells(cx, |d| d.toggle_zone(zone));
        })
        .size(px(SIDE))
    }

    fn fc_border_slant(
        d: &FormatDialog,
        label: &'static str,
        up: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picture = if up { "\u{2571}" } else { "\u{2572}" };
        // A rule lays no diagonals over its cells.
        if d.purpose == Purpose::Conditional {
            return widgets::disabled_toggle(label, picture).size(px(SIDE));
        }
        let on = match d.edges.diagonal {
            Line::Mixed => None,
            line => Some(line.line().is_some_and(|d| if up { d.up } else { d.down })),
        };
        widgets::tri_toggle(label, on, picture, cx, move |this, _, cx| {
            this.edit_format_cells(cx, |d| d.toggle_diagonal(up));
        })
        .size(px(SIDE))
    }

    /// The picture with the buttons of its lines round it.
    fn fc_border_sides(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let left = Self::fc_border_zone(d, "&Left", Zone::Left, cx);
        let top = Self::fc_border_zone(d, "&Top", Zone::Top, cx);
        let bottom = Self::fc_border_zone(d, "&Bottom", Zone::Bottom, cx);
        let right = Self::fc_border_zone(d, "&Right", Zone::Right, cx);
        let vertical = Self::fc_border_zone(d, "&Vertical", Zone::Vertical, cx);
        let horizontal = Self::fc_border_zone(d, "&Horizontal", Zone::Horizontal, cx);
        let down = Self::fc_border_slant(d, "&Diagonal Down", false, cx);
        let up = Self::fc_border_slant(d, "Diagonal &Up", true, cx);
        let beside = stack()
            .h(px(PICTURE_H))
            .justify_between()
            .child(top)
            .child(horizontal)
            .child(bottom);
        let under = div()
            .w(px(PICTURE_W))
            .flex()
            .justify_between()
            .child(left)
            .child(vertical)
            .child(right);
        let picture = border_picture(d, cx);
        stack()
            .ml_2p5()
            .gap_1()
            .child(div().flex().gap_1().child(beside).child(picture))
            .child(div().flex().gap_1().child(up).child(under).child(down))
    }
}

/// Where the lines of the picture are, from its own corner, across and
/// down: the place of each and whether it runs down.
fn zone_line(zone: Zone) -> (f32, bool) {
    let (w, h) = (PICTURE_W - 2., PICTURE_H - 2.);
    match zone {
        Zone::Top => (PICTURE_PAD, false),
        Zone::Horizontal => (h / 2., false),
        Zone::Bottom => (h - PICTURE_PAD, false),
        Zone::Left => (PICTURE_PAD, true),
        Zone::Vertical => (w / 2., true),
        Zone::Right => (w - PICTURE_PAD, true),
    }
}

/// The line of the picture nearest to a press at `(x, y)`, of the
/// `zones` there are, if one is near.
fn zone_at(zones: &[Zone], x: f32, y: f32) -> Option<Zone> {
    let away = |zone: Zone| {
        let (place, down) = zone_line(zone);
        (place - if down { x } else { y }).abs()
    };
    zones
        .iter()
        .copied()
        .min_by(|a, b| away(*a).total_cmp(&away(*b)))
        .filter(|z| away(*z) <= NEAR)
}

/// The selection as one cell, or as four where it has rows and columns,
/// with its lines. A press on a line's place sets it, as Excel's does.
fn border_picture(d: &FormatDialog, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let zones: Vec<Zone> = Zone::ALL.into_iter().filter(|z| d.has_zone(*z)).collect();
    let (edges, drawn) = (d.edges, zones.clone());
    let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let measured = place.clone();
    let lines = gpui::canvas(
        move |at, _, _| measured.set(at),
        move |bounds, (), window, _| paint_lines(window, bounds, &edges, &drawn),
    );
    let rows = 1 + usize::from(d.has_zone(Zone::Horizontal));
    let cols = 1 + usize::from(d.has_zone(Zone::Vertical));
    let cell = || {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child("Text")
    };
    let cells = (0..rows).map(|_| div().flex_1().flex().children((0..cols).map(|_| cell())));
    div()
        .id("border picture")
        .relative()
        .w(px(PICTURE_W))
        .h(px(PICTURE_H))
        .flex_none()
        .p(px(PICTURE_PAD))
        .flex()
        .flex_col()
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke1())
        .text_color(colors::fg3())
        .children(cells)
        .child(lines.absolute().top_0().left_0().size_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let at = event.position - place.get().origin;
                if let Some(zone) = zone_at(&zones, at.x.into(), at.y.into()) {
                    this.edit_format_cells(cx, |d| d.toggle_zone(zone));
                }
            }),
        )
}

/// Draws the lines of `edges` on the picture in `bounds`, and the corners
/// its cells meet at.
fn paint_lines(window: &mut Window, bounds: Bounds<Pixels>, edges: &Edges, zones: &[Zone]) {
    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
    let (left, right) = (zone_line(Zone::Left).0, zone_line(Zone::Right).0);
    let (top, bottom) = (zone_line(Zone::Top).0, zone_line(Zone::Bottom).0);
    let places = |down: bool| -> Vec<f32> {
        let on = zones.iter().map(|z| zone_line(*z));
        on.filter(|(_, d)| *d == down).map(|(at, _)| at).collect()
    };
    let (downs, acrosses) = (places(true), places(false));
    if let Line::Same(Some(d)) = edges.diagonal {
        let color = line_color(d.border.color);
        for x in downs.windows(2) {
            for y in acrosses.windows(2) {
                let corners = [
                    (d.down, at(x[0], y[0]), at(x[1], y[1])),
                    (d.up, at(x[0], y[1]), at(x[1], y[0])),
                ];
                for (_, from, to) in corners.into_iter().filter(|(on, ..)| *on) {
                    paint_slant(window, from, to, d.border.style, color);
                }
            }
        }
    }
    // The corners, drawn grey, say where lines can go.
    let mark: Hsla = colors::stroke_accessible().into();
    for (x, outer_x) in ends(&downs) {
        for (y, outer_y) in ends(&acrosses) {
            let (dx, dy) = (
                if outer_x { -6. } else { 1. },
                if outer_y { -6. } else { 1. },
            );
            let across = Bounds::new(at(x + dx, y), gpui::size(px(5.), px(1.)));
            let down = Bounds::new(at(x, y + dy), gpui::size(px(1.), px(5.)));
            window.paint_quad(gpui::fill(across, mark));
            window.paint_quad(gpui::fill(down, mark));
        }
    }
    for zone in zones {
        let (place, down) = zone_line(*zone);
        let (from, length) = if down {
            (at(place, top), bottom - top)
        } else {
            (at(left, place), right - left)
        };
        match edges.get(*zone) {
            Line::Same(Some(b)) => {
                paint_line(window, from, length, down, b.style, line_color(b.color));
            }
            Line::Mixed => {
                let grey = colors::stroke1().into();
                paint_line(window, from, length, down, BorderStyle::Thick, grey);
            }
            _ => {}
        }
    }
}

/// The first and the last of `places`, each with whether it is the first.
fn ends(places: &[f32]) -> Vec<(f32, bool)> {
    let first = places.first().map(|p| (*p, true));
    let last = places.last().map(|p| (*p, false));
    first.into_iter().chain(last).collect()
}

fn line_color(color: Option<Color>) -> Hsla {
    match color {
        Some(c) => super::super::styling::color(c).into(),
        None => colors::fg1().into(),
    }
}

/// How thick a line is, and the lengths of its dashes and the gaps
/// between them, none for an unbroken one.
fn dashes(style: BorderStyle) -> (f32, &'static [f32]) {
    match style {
        BorderStyle::Hair => (1., &[1., 1.]),
        BorderStyle::Dotted => (1., &[2., 2.]),
        BorderStyle::DashDotDot => (1., &[8., 2., 2., 2., 2., 2.]),
        BorderStyle::DashDot => (1., &[8., 2., 2., 2.]),
        BorderStyle::Dashed => (1., &[4., 2.]),
        BorderStyle::Thin | BorderStyle::Double => (1., &[]),
        BorderStyle::MediumDashDotDot => (2., &[8., 2., 2., 2., 2., 2.]),
        BorderStyle::SlantDashDot => (2., &[10., 2., 4., 2.]),
        BorderStyle::MediumDashDot => (2., &[8., 2., 2., 2.]),
        BorderStyle::MediumDashed => (2., &[6., 3.]),
        BorderStyle::Medium => (2., &[]),
        BorderStyle::Thick => (3., &[]),
    }
}

/// Draws a line of `style`, `length` long from the middle of its start at
/// `from`, across or `down`.
fn paint_line(
    window: &mut Window,
    from: Point<Pixels>,
    length: f32,
    down: bool,
    style: BorderStyle,
    color: Hsla,
) {
    let (thick, dashes) = dashes(style);
    let offsets: &[f32] = if style == BorderStyle::Double {
        &[-1., 1.]
    } else {
        &[0.]
    };
    for offset in offsets {
        let beside = offset - (thick / 2.).floor();
        let mut paint = |along: f32, len: f32| {
            let (at, size) = if down {
                (point(px(beside), px(along)), gpui::size(px(thick), px(len)))
            } else {
                (point(px(along), px(beside)), gpui::size(px(len), px(thick)))
            };
            window.paint_quad(gpui::fill(Bounds::new(from + at, size), color));
        };
        if dashes.is_empty() {
            paint(0., length);
            continue;
        }
        let (mut along, mut i) = (0., 0);
        while along < length {
            let len = dashes[i % dashes.len()].min(length - along);
            if i % 2 == 0 {
                paint(along, len);
            }
            along += len;
            i += 1;
        }
    }
}

/// Draws a diagonal line of `style`.
fn paint_slant(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    style: BorderStyle,
    color: Hsla,
) {
    let (thick, dashes) = dashes(style);
    let mut path = PathBuilder::stroke(px(thick));
    if !dashes.is_empty() {
        let dashes: Vec<Pixels> = dashes.iter().map(|d| px(*d)).collect();
        path = path.dash_array(&dashes);
    }
    path.move_to(from);
    path.line_to(to);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A line of the Border page drawn as it is: its weight, and its dashes.
fn line_sample(style: Option<BorderStyle>) -> gpui::AnyElement {
    let Some(style) = style else {
        return "None".into_any_element();
    };
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let color = window.text_style().color;
            let middle = (bounds.size.height / 2.).floor();
            let from = bounds.origin + point(px(0.), middle);
            paint_line(window, from, bounds.size.width.into(), false, style, color);
        },
    )
    .w(px(LINE_W - 12.))
    .h(px(tokens::SPACE_10))
    .into_any_element()
}

/// The picture on a button of the Border page: cells with the line it
/// draws heavy.
fn side_picture(zone: Zone) -> Div {
    let bar = div().absolute().bg(colors::fg1());
    let down = matches!(zone, Zone::Left | Zone::Vertical | Zone::Right);
    let bar = if down {
        bar.top_0().bottom_0().w(px(tokens::STROKE_THICK))
    } else {
        bar.left_0().right_0().h(px(tokens::STROKE_THICK))
    };
    let middle = px(tokens::SPACE_12 / 2. - tokens::STROKE_THICK);
    let bar = match zone {
        Zone::Top => bar.top_0(),
        Zone::Horizontal => bar.top(middle),
        Zone::Bottom => bar.bottom_0(),
        Zone::Left => bar.left_0(),
        Zone::Vertical => bar.left(middle),
        Zone::Right => bar.right_0(),
    };
    div()
        .relative()
        .size(px(tokens::SPACE_12))
        .border_1()
        .border_color(colors::stroke1())
        .child(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_on_the_picture_finds_the_line_there() {
        let one = [Zone::Top, Zone::Bottom, Zone::Left, Zone::Right];
        assert_eq!(zone_at(&one, 70., 14.), Some(Zone::Top));
        assert_eq!(zone_at(&one, 70., 52.), None);
        assert_eq!(zone_at(&Zone::ALL, 40., 52.), Some(Zone::Horizontal));
        assert_eq!(zone_at(&Zone::ALL, 78., 30.), Some(Zone::Vertical));
        assert_eq!(zone_at(&Zone::ALL, 150., 70.), Some(Zone::Right));
    }
}
