//! The border lines of the grid's cells: their weights, dashes and double
//! lines, and the diagonals.

use gpui::{
    AnyElement, Bounds, Hsla, PathBuilder, Pixels, Point, Window, canvas, div, fill, point,
    prelude::*, px, size,
};
use zcel_core::{Border, BorderStyle, CellRef, Side};

use super::{Workbook, colors, styling};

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

/// The stretches of a line `length` long that are drawn, as (start,
/// length), when its dashes began `phase` before it.
fn drawn(pattern: &[f32], length: f32, phase: f32) -> Vec<(f32, f32)> {
    let period: f32 = pattern.iter().sum();
    if period <= 0. {
        return vec![(0., length)];
    }
    let mut out = Vec::new();
    let (mut along, mut i) = (-phase.rem_euclid(period), 0);
    while along < length {
        let end = along + pattern[i % pattern.len()];
        let (from, to) = (along.max(0.), end.min(length));
        if i % 2 == 0 && to > from {
            out.push((from, to - from));
        }
        (along, i) = (end, i + 1);
    }
    out
}

/// Draws a line of `style`, `length` long, across or `down` from the
/// corner of the band it takes, which is [`BorderStyle::width`] thick.
fn paint_band(
    window: &mut Window,
    corner: Point<Pixels>,
    (length, phase): (f32, f32),
    down: bool,
    style: BorderStyle,
    color: Hsla,
) {
    let (thick, pattern) = dashes(style);
    let beside: &[f32] = match style {
        BorderStyle::Double => &[0., 2.],
        _ => &[0.],
    };
    let stretches = drawn(pattern, length, phase);
    for beside in beside {
        for (along, len) in &stretches {
            let (at, size) = if down {
                (point(px(*beside), px(*along)), size(px(thick), px(*len)))
            } else {
                (point(px(*along), px(*beside)), size(px(*len), px(thick)))
            };
            window.paint_quad(fill(Bounds::new(corner + at, size), color));
        }
    }
}

/// Draws a line of `style`, `length` long from the middle of its start at
/// `from`, across or `down`.
pub(super) fn paint_line(
    window: &mut Window,
    from: Point<Pixels>,
    length: f32,
    down: bool,
    style: BorderStyle,
    color: Hsla,
) {
    let half = px((style.width() / 2.).floor());
    let corner = if down {
        point(from.x - half, from.y)
    } else {
        point(from.x, from.y - half)
    };
    paint_band(window, corner, (length, 0.), down, style, color);
}

/// Draws a diagonal line of `style`.
pub(super) fn paint_slant(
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

/// The side of a cell as drawn that its `side` in the file is: on a
/// right-to-left sheet a cell's left border is at its right, where the
/// column before it is, as Excel 365 draws it.
pub(super) fn seen(side: Side, right_to_left: bool) -> Side {
    match (side, right_to_left) {
        (Side::Left, true) => Side::Right,
        (Side::Right, true) => Side::Left,
        _ => side,
    }
}

/// `border` on `side` of a cell `w` by `h` whose corner is `x` from the
/// left of what it is drawn in and at its top.
pub(super) fn side_line(border: Border, side: Side, x: f32, (w, h): (f32, f32)) -> AnyElement {
    let t = border.style.width();
    // A cell draws its gridlines on its right and bottom edges, so its
    // left and top lines sit on its neighbours'. Thicker lines grow into
    // the cell.
    let (left, top, width, height) = match side {
        Side::Left => (x - 1., -1., t, h + 1.),
        Side::Right => (x + w - t, -1., t, h + 1.),
        Side::Top => (x - 1., -1., w + 1., t),
        Side::Bottom => (x - 1., h - t, w + 1., t),
    };
    let color = border.color.map_or(colors::auto_border(), styling::color);
    let place = |el: gpui::Div| {
        let el = el.absolute().left(px(left)).top(px(top));
        el.w(px(width)).h(px(height))
    };
    let style = border.style;
    if dashes(style).1.is_empty() && style != BorderStyle::Double {
        return place(div()).bg(color).into_any_element();
    }
    let down = matches!(side, Side::Left | Side::Right);
    place(div())
        .child(
            canvas(
                |_, _, _| {},
                move |b, (), window, _| {
                    // The dashes are counted from the window's edge, so that
                    // they run on from cell to cell.
                    let (along, length) = if down {
                        (b.origin.y, b.size.height)
                    } else {
                        (b.origin.x, b.size.width)
                    };
                    let length = (f32::from(length), f32::from(along));
                    paint_band(window, b.origin, length, down, style, color.into());
                },
            )
            .size_full(),
        )
        .into_any_element()
}

impl Workbook {
    /// The border lines of the visible cells of `row`, drawn over the row
    /// (like spilled text) so they can sit on the gridlines they replace,
    /// and the diagonals across cells. `turned` is what the row draws of
    /// turned text.
    pub(super) fn border_lines(
        &self,
        row: u32,
        cols: &[u32],
        turned: &super::turned::TurnedRow,
    ) -> Vec<AnyElement> {
        let rtl = self.state.right_to_left();
        let mut lines = Vec::new();
        let h = self.state.row_height(row);
        for &col in cols {
            let borders = self.state.style_at(CellRef::new(row, col)).borders;
            if borders.is_empty() {
                continue;
            }
            let x = self.state.header_width() + self.state.col_left(col);
            let w = self.state.col_width(col);
            if let Some(d) = borders.diagonal {
                let color = d
                    .border
                    .color
                    .map_or_else(colors::auto_border, styling::color);
                lines.push(
                    canvas(
                        |_, _, _| (),
                        move |b, (), window, _| {
                            let style = d.border.style;
                            if d.down {
                                let to = b.bottom_right();
                                paint_slant(window, b.origin, to, style, color.into());
                            }
                            if d.up {
                                let (from, to) = (b.bottom_left(), b.top_right());
                                paint_slant(window, from, to, style, color.into());
                            }
                        },
                    )
                    .absolute()
                    .left(px(x))
                    .top(px(0.))
                    .w(px(w))
                    .h(px(h))
                    .into_any_element(),
                );
            }
            // What a cell with an edge that leans has over it and at that
            // edge is drawn with the turned text; an upright line it or
            // turned text runs over is hidden, as in Excel.
            let hidden = |across: f32| {
                !turned.hides.is_empty() && turned.hides(self.state.col_left(col) + across)
            };
            let leans = turned.leans.contains_key(&col);
            let sides = Side::ALL.into_iter().filter(|side| match seen(*side, rtl) {
                Side::Bottom => true,
                Side::Top => !leans,
                Side::Left => !hidden(0.),
                Side::Right => !hidden(w),
            });
            lines.extend(sides.filter_map(|side| {
                Some(side_line(borders.get(side)?, seen(side, rtl), x, (w, h)))
            }));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashes_run_on_from_one_cell_to_the_next() {
        let (_, pattern) = dashes(BorderStyle::DashDot);
        let whole = drawn(pattern, 28., 0.);
        assert_eq!(whole, [(0., 8.), (10., 2.), (14., 8.), (24., 2.)]);
        // Cut 5 along: a part of the dash on each side of the cut.
        assert_eq!(drawn(pattern, 5., 0.), [(0., 5.)]);
        assert_eq!(
            drawn(pattern, 23., 5.),
            [(0., 3.), (5., 2.), (9., 8.), (19., 2.)]
        );
        assert_eq!(drawn(&[], 9., 3.), [(0., 9.)]);
    }
}
