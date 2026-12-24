//! Formulas > Formula Auditing's arrows: Trace Precedents, Trace
//! Dependents, Trace Error and Remove Arrows, and the layer that draws
//! them over the cells. Which arrows there are is the grid's to know
//! (`state/tracing.rs`).

use gpui::{
    Context, Div, MenuItem, MouseDownEvent, Rgba, Window, actions, canvas, div, prelude::*, px,
};
use zcel_core::{CellRange, CellRef};

use super::{Workbook, sheet_look};
use crate::state::{GridState, TraceArrow, TraceDirection, TraceEnd};

actions!(
    zcel,
    [
        TracePrecedents,
        TraceDependents,
        TraceError,
        RemoveArrows,
        RemovePrecedentArrows,
        RemoveDependentArrows,
    ]
);

/// The measures of an arrow at 100 %, in pixels.
const DOT: f32 = 2.5;
const HEAD: f32 = 9.;
const HEAD_HALF: f32 = 3.5;
/// The picture of a sheet at the end of an arrow from or to another one,
/// and how far it stands off the cell.
const SHEET_W: f32 = 16.;
const SHEET_H: f32 = 12.;
const SHEET_OFF: f32 = 26.;
/// How far past the cell area a line is drawn: an end scrolled a million
/// rows away would be past what the renderer can place.
const REACH: f32 = 4_000.;
/// How near an arrow's line a double-click follows it.
const NEAR: f32 = 4.;

/// The Remove Arrows button's list.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Remove Arrows", RemoveArrows),
        MenuItem::action("Remove Precedent Arrows", RemovePrecedentArrows),
        MenuItem::action("Remove Dependent Arrows", RemoveDependentArrows),
    ]
}

type Point = (f32, f32);

/// An arrow laid out in the cell area.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    from: Point,
    to: Point,
    /// The box round the cells read, when there are several: left, top,
    /// width and height.
    around: Option<(f32, f32, f32, f32)>,
    /// Which end is a picture of another sheet.
    sheet: Option<Point>,
    error: bool,
}

/// The part of the line from `a` to `b` inside the cell area, `REACH`
/// past it on every side; `None` when none of it is.
fn clipped(a: Point, b: Point, (w, h): (f32, f32)) -> Option<(Point, Point)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut start, mut end) = (0f32, 1f32);
    for (by, room) in [
        (-dx, a.0 + REACH),
        (dx, w + REACH - a.0),
        (-dy, a.1 + REACH),
        (dy, h + REACH - a.1),
    ] {
        if by == 0. {
            if room < 0. {
                return None;
            }
        } else if by < 0. {
            start = start.max(room / by);
        } else {
            end = end.min(room / by);
        }
    }
    let at = |t: f32| (a.0 + dx * t, a.1 + dy * t);
    (start <= end).then(|| (at(start), at(end)))
}

/// How far `p` is from the line between `a` and `b`.
fn distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    let along = if length == 0. {
        0.
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length).clamp(0., 1.)
    };
    (p.0 - a.0 - dx * along).hypot(p.1 - a.1 - dy * along)
}

impl Workbook {
    /// A press on the cells, before it selects one. The first of two
    /// notes the active cell, since the press moves it; the second, on
    /// an arrow, follows the arrow from there: to the cells at its
    /// other end, or to Go To's list of them when they are on other
    /// sheets. Says whether the press was taken.
    pub(super) fn arrow_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.click_count < 2 {
            self.traced_from = Some(self.state.active());
            return false;
        }
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        let at = (
            f32::from(event.position.x) - dx - self.grid_left() - header_w,
            f32::from(event.position.y) - dy - self.grid_top() - header_h,
        );
        let Some(arrow) = self.arrow_at(at) else {
            return false;
        };
        let from = self.traced_from.unwrap_or(self.state.active());
        let mut places = Vec::new();
        self.update(cx, |s| places = s.follow_arrow(&arrow, from));
        if !places.is_empty() {
            self.open_go_to_list(places, window, cx);
        }
        true
    }

    /// The arrow whose line passes nearest `at` of the cell area, within
    /// `NEAR` of it.
    fn arrow_at(&self, at: Point) -> Option<TraceArrow> {
        let near = NEAR * self.state.zoom().max(1.);
        self.state
            .trace_arrows()
            .into_iter()
            .filter_map(|arrow| {
                let drawn = self.lay_out_arrow(&arrow, (0., 0.))?;
                let off = distance(at, drawn.from, drawn.to);
                (off <= near).then_some((off, arrow))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, arrow)| arrow)
    }

    pub(super) fn on_tracing_actions(root: Div, cx: &mut Context<Self>) -> Div {
        use TraceDirection::{Dependents, Precedents};
        root.on_action(cx.listener(|this, _: &TracePrecedents, _, cx| {
            this.refusable(cx, |s| s.trace(Precedents));
        }))
        .on_action(cx.listener(|this, _: &TraceDependents, _, cx| {
            this.refusable(cx, |s| s.trace(Dependents));
        }))
        .on_action(cx.listener(|this, _: &TraceError, _, cx| {
            this.refusable(cx, GridState::trace_error);
        }))
        .on_action(cx.listener(|this, _: &RemoveArrows, _, cx| {
            this.update(cx, GridState::remove_arrows);
        }))
        .on_action(cx.listener(|this, _: &RemovePrecedentArrows, _, cx| {
            this.update(cx, |s| s.remove_trace_level(Precedents));
        }))
        .on_action(cx.listener(|this, _: &RemoveDependentArrows, _, cx| {
            this.update(cx, |s| s.remove_trace_level(Dependents));
        }))
    }

    /// Where an arrow meets `cell`: near its left edge, halfway down;
    /// near its right edge on a right-to-left sheet, as in Excel.
    fn trace_point(&self, cell: CellRef) -> Point {
        let width = self.state.shown_col_width(cell.col);
        let height = self.state.row_bottom(cell.row) - self.row_y(cell.row);
        let inset = (8. * self.state.zoom()).min(width / 2.);
        let inset = if self.state.right_to_left() {
            width - inset
        } else {
            inset
        };
        (
            self.col_x(cell.col) + inset,
            self.row_y(cell.row) + height / 2.,
        )
    }

    fn lay_out_arrow(&self, arrow: &TraceArrow, area: (f32, f32)) -> Option<Drawn> {
        let zoom = self.state.zoom();
        // Beside and above the cell at the other end, or below it where
        // there is no room above.
        let beside = |cell: CellRef| {
            let (x, y) = self.trace_point(cell);
            let off = SHEET_OFF * zoom;
            let above = y - off;
            (x + off, if above < 0. { y + off } else { above })
        };
        let single = |range: CellRange| self.trace_point(range.start);
        let (from, to, sheet) = match (arrow.from, arrow.to) {
            (TraceEnd::Cells(a), TraceEnd::Cells(b)) => (single(a), single(b), None),
            (TraceEnd::Elsewhere, TraceEnd::Cells(b)) => {
                let at = beside(b.start);
                (at, single(b), Some(at))
            }
            (TraceEnd::Cells(a), TraceEnd::Elsewhere) => {
                let at = beside(a.start);
                (single(a), at, Some(at))
            }
            (TraceEnd::Elsewhere, TraceEnd::Elsewhere) => return None,
        };
        let around = match arrow.from {
            TraceEnd::Cells(r) if !r.is_single() => {
                let (w, h) = area;
                let (left, width) = self.state.cols_left(r.start.col, r.end.col);
                let x0 = left.max(-REACH);
                let y0 = self.row_y(r.start.row).max(-REACH);
                let x1 = (left + width).min(w + REACH);
                let y1 = self.state.row_bottom(r.end.row).min(h + REACH);
                (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
            }
            _ => None,
        };
        Some(Drawn {
            from,
            to,
            around,
            sheet,
            error: arrow.error,
        })
    }

    /// The arrows of the sheet, over its cells.
    pub(super) fn trace_layer(&self, area: (f32, f32)) -> Option<Div> {
        let arrows = self.state.trace_arrows();
        if arrows.is_empty() {
            return None;
        }
        let drawn: Vec<Drawn> = arrows
            .iter()
            .filter_map(|a| self.lay_out_arrow(a, area))
            .collect();
        let zoom = self.state.zoom();
        let boxes: Vec<Div> = drawn
            .iter()
            .filter_map(|d| d.around)
            .map(|(x, y, w, h)| {
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .border_1()
                    .border_color(sheet_look::trace_color(false))
            })
            .collect();
        let lines = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                for arrow in &drawn {
                    paint_arrow(arrow, origin, area, zoom, window);
                }
            },
        )
        .absolute()
        .size_full();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .children(boxes)
                .child(lines),
        )
    }
}

fn paint_arrow(arrow: &Drawn, origin: Point, area: (f32, f32), zoom: f32, window: &mut Window) {
    let at = |(x, y): Point| gpui::point(px(origin.0 + x), px(origin.1 + y));
    let color = match arrow.sheet {
        Some(_) => sheet_look::trace_elsewhere(),
        None => sheet_look::trace_color(arrow.error),
    };
    if let Some((a, b)) = clipped(arrow.from, arrow.to, area) {
        let mut line = gpui::PathBuilder::stroke(px(zoom.max(1.)));
        if arrow.sheet.is_some() {
            line = line.dash_array(&[px(4. * zoom), px(3. * zoom)]);
        }
        line.move_to(at(a));
        line.line_to(at(b));
        paint(line, color, window);
    }
    let seen = |(x, y): Point| {
        (-REACH..area.0 + REACH).contains(&x) && (-REACH..area.1 + REACH).contains(&y)
    };
    let (from, to) = (arrow.from, arrow.to);
    let length = (to.0 - from.0).hypot(to.1 - from.1);
    // The head, at the formula.
    if seen(to) && length > 0. {
        let (ux, uy) = ((to.0 - from.0) / length, (to.1 - from.1) / length);
        let (back, half) = (HEAD * zoom, HEAD_HALF * zoom);
        let (bx, by) = (to.0 - ux * back, to.1 - uy * back);
        let mut head = gpui::PathBuilder::fill();
        head.move_to(at(to));
        head.line_to(at((bx - uy * half, by + ux * half)));
        head.line_to(at((bx + uy * half, by - ux * half)));
        head.close();
        paint(head, color, window);
    }
    // The dot, at what is read.
    if seen(from) && arrow.sheet != Some(from) {
        let r = DOT * zoom;
        let mut dot = gpui::PathBuilder::fill();
        for i in 0..12u8 {
            let angle = f32::from(i) * std::f32::consts::TAU / 12.;
            let p = at((from.0 + r * angle.cos(), from.1 + r * angle.sin()));
            if i == 0 {
                dot.move_to(p);
            } else {
                dot.line_to(p);
            }
        }
        dot.close();
        paint(dot, color, window);
    }
    if let Some((x, y)) = arrow.sheet.filter(|p| seen(*p)) {
        paint_sheet((x, y), zoom, color, &at, window);
    }
}

/// A small sheet with its centre at `(x, y)`: a frame, a heading row and
/// two columns.
fn paint_sheet(
    (x, y): Point,
    zoom: f32,
    color: Rgba,
    at: &dyn Fn(Point) -> gpui::Point<gpui::Pixels>,
    window: &mut Window,
) {
    let (w, h) = (SHEET_W * zoom, SHEET_H * zoom);
    let (left, top) = (x - w / 2., y - h / 2.);
    window.paint_quad(gpui::fill(
        gpui::Bounds::new(at((left, top)), gpui::size(px(w), px(h))),
        sheet_look::trace_sheet_fill(),
    ));
    let mut lines = gpui::PathBuilder::stroke(px(zoom.max(1.)));
    let mut stroke = |a: Point, b: Point| {
        lines.move_to(at(a));
        lines.line_to(at(b));
    };
    for part in [0., 1. / 3., 1.] {
        stroke((left, top + h * part), (left + w, top + h * part));
    }
    for part in [0., 1. / 3., 2. / 3., 1.] {
        stroke((left + w * part, top), (left + w * part, top + h));
    }
    paint(lines, color, window);
}

fn paint(path: gpui::PathBuilder, color: Rgba, window: &mut Window) {
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;

    use super::*;

    #[test]
    fn a_line_is_cut_at_the_reach_of_the_cell_area() {
        let area = (100., 100.);
        let inside = ((10., 10.), (90., 50.));
        assert_eq!(clipped(inside.0, inside.1, area), Some(inside));
        // Straight up out of the view, from a cell far below it.
        let (a, b) = clipped((50., 1e7), (50., 20.), area).unwrap();
        assert_eq!(b, (50., 20.));
        assert!((a.1 - (100. + REACH)).abs() < 2., "{a:?}");
        // Wholly to the right of it.
        assert_eq!(clipped((1e6, 0.), (1e6, 50.), area), None);
    }

    #[gpui::test]
    fn arrows_are_laid_out_from_the_commands(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let other = book.add_sheet(None, None).unwrap();
        let name = book.sheet_name(other).to_owned();
        for (cell, input) in [
            ("A1", "1".to_owned()),
            ("A2", "2".to_owned()),
            ("C1", format!("=SUM(A1:A2)+{name}!A1")),
        ] {
            book.set_input(sheet, cell.parse().unwrap(), &input)
                .unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(TracePrecedents);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            assert!(wb.notice.take().unwrap().text.contains("Trace Precedents"));
            wb.update(cx, |s| s.select("C1".parse().unwrap(), false));
        });
        vcx.dispatch_action(TracePrecedents);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.notice.is_none());
            let drawn: Vec<Drawn> = wb
                .state
                .trace_arrows()
                .iter()
                .filter_map(|a| wb.lay_out_arrow(a, (800., 600.)))
                .collect();
            assert_eq!(drawn.len(), 2);
            let c1 = wb.trace_point("C1".parse().unwrap());
            assert!(drawn.iter().all(|d| d.to == c1));
            // Both cells summed are in one box, as tall as two rows.
            let (x, y, _, h) = drawn[0].around.unwrap();
            assert_eq!((x, y), (0., 0.));
            assert!((h - wb.row_y(2)).abs() < 0.01);
            // C1 is in the first row: the sheet's picture is below it.
            assert!(drawn[1].sheet.unwrap().1 > c1.1);
        });
        // A point on the line from the cells summed is on that arrow,
        // and one well off both lines is on none.
        wb.read_with(vcx, |wb, _| {
            let a1 = wb.trace_point("A1".parse().unwrap());
            let c1 = wb.trace_point("C1".parse().unwrap());
            let middle = ((a1.0 + c1.0) / 2., (a1.1 + c1.1) / 2. + 2.);
            let arrow = wb.arrow_at(middle).unwrap();
            assert_eq!(
                arrow.to,
                TraceEnd::Cells(CellRange::single("C1".parse().unwrap()))
            );
            assert!(matches!(arrow.from, TraceEnd::Cells(r) if !r.is_single()));
            assert!(wb.arrow_at((middle.0, middle.1 + 60.)).is_none());
        });
        // Two presses on the line go to the cells summed, and two more
        // from there back to the formula.
        wb.update_in(vcx, |wb, window, cx| {
            let a1 = wb.trace_point("A1".parse().unwrap());
            let c1 = wb.trace_point("C1".parse().unwrap());
            let (dx, dy) = wb.pane_shift();
            let (header_w, header_h) = wb.header_size();
            let position = gpui::point(
                px((a1.0 + c1.0) / 2. + dx + wb.grid_left() + header_w),
                px((a1.1 + c1.1) / 2. + dy + wb.grid_top() + header_h),
            );
            let mut press = |wb: &mut Workbook, click_count| {
                let event = MouseDownEvent {
                    button: gpui::MouseButton::Left,
                    position,
                    modifiers: gpui::Modifiers::default(),
                    click_count,
                    first_mouse: false,
                };
                wb.cell_mouse_down("B1".parse().unwrap(), &event, window, cx);
            };
            press(wb, 1);
            press(wb, 2);
            assert_eq!(wb.state.selection().to_string(), "A1:A2");
            assert!(wb.state.editor().is_none());
            press(wb, 1);
            press(wb, 2);
            assert_eq!(wb.state.selection().to_string(), "C1");
            wb.drag = crate::workbook::Drag::None;
        });
        // Following the arrow from another sheet lists where it leads,
        // and OK goes there.
        wb.update_in(vcx, |wb, window, cx| {
            let elsewhere = wb.state.trace_arrows()[1];
            let places = wb.state.follow_arrow(&elsewhere, "C1".parse().unwrap());
            assert_eq!(places, [format!("{name}!$A$1")]);
            wb.open_go_to_list(places, window, cx);
        });
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.pick_go_to(0, cx));
        vcx.dispatch_action(crate::workbook::Confirm);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.go_to_ui.dialog.is_none());
            assert_eq!(wb.state.sheet(), other);
            assert_eq!(wb.state.active(), "A1".parse().unwrap());
        });
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.switch_sheet(sheet)));
        assert!(!wb.read_with(vcx, |wb, _| wb.state.trace_arrows().is_empty()));
        vcx.dispatch_action(RemoveArrows);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.state.trace_arrows().is_empty()));
    }
}
