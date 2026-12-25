//! Dragging the parts of the selected chart: a title, the legend, the plot
//! area or a data label to another place, and the legend and the plot area
//! by their handles to another size. The chart stays as it is while the
//! pointer moves, a frame showing where the part would go, as in Excel;
//! letting go is one undoable step. Excel's arrow keys go from part to
//! part and move none, and so do these.

use gpui::{AnyElement, Context, MouseDownEvent, Pixels, Point, Window, div, prelude::*, px};
use zcel_core::DrawingId;
use zcel_core::chart::{Boxed, Chart, Part};

use super::theme::colors;
use super::{Drag, Workbook};
use crate::state::{Handle, Rect};

/// How far the pointer goes, in pixels, before a press is a drag.
const STARTS: f32 = 3.;
/// How near a handle's middle a press has to be to take it.
const REACH: f32 = 6.;
/// The least a side of the legend or the plot area is dragged to, in
/// pixels at 100%.
const LEAST: f32 = 12.;

/// A part being dragged. Boxes are in the chart's own pixels, at 100%.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PartDrag {
    pub(super) id: DrawingId,
    pub(super) part: Part,
    /// The handle pulled, or none for the part as a whole.
    handle: Option<Handle>,
    /// Where in the window the button went down.
    grab: (f32, f32),
    from: Boxed,
    pub(super) now: Boxed,
    /// The size the chart is laid out in, and how many times that it is
    /// drawn.
    size: (f32, f32),
    zoom: f32,
}

impl PartDrag {
    /// The box of the part with the pointer moved by `delta`, inside the
    /// chart.
    fn pulled(&self, delta: (f32, f32), keeps_shape: bool) -> Boxed {
        let (x, y, w, h) = self.from;
        let (right, bottom) = self.size;
        let Some(handle) = self.handle else {
            return (
                (x + delta.0).min(right - w).max(0.),
                (y + delta.1).min(bottom - h).max(0.),
                w,
                h,
            );
        };
        let now = handle.pull(Rect { x, y, w, h }, delta, keeps_shape, LEAST);
        let (l, t) = (now.x.max(0.), now.y.max(0.));
        let (r, b) = ((now.x + now.w).min(right), (now.y + now.h).min(bottom));
        (l, t, (r - l).max(LEAST), (b - t).max(LEAST))
    }
}

/// The handle of the box `of` within reach of `at`, `zoom` pixels of the
/// window being one of the chart's.
fn handle_at((x, y, w, h): Boxed, at: (f32, f32), zoom: f32) -> Option<Handle> {
    let along = |from: f32, length: f32, side: i8| from + length * f32::from(side + 1) / 2.;
    Handle::ALL.into_iter().find(|handle| {
        let (hx, hy) = (along(x, w, handle.dx), along(y, h, handle.dy));
        (at.0 - hx).abs().max((at.1 - hy).abs()) * zoom <= REACH
    })
}

impl Workbook {
    /// A press at `event` on a handle of the part selected of chart `id`:
    /// starts pulling it. Says whether one was pressed.
    pub(super) fn press_part_handle(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(part) = self.state.chart_part().filter(|p| p.sizes()) else {
            return false;
        };
        let Some((at, zoom)) = self.point_in_chart(id, event.position) else {
            return false;
        };
        let handle = self
            .part_box(id, chart, part, window)
            .and_then(|(of, _)| handle_at(of, at, zoom));
        handle.is_some() && self.take_part(id, chart, part, handle, event, window, cx)
    }

    /// Starts dragging `part` of chart `id`, or the `handle` of it, from
    /// the press `event`; `false` when it cannot be dragged.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn take_part(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        part: Part,
        handle: Option<Handle>,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !chart.moves_part(part) {
            return false;
        }
        let Some((from, (size, zoom))) = self.part_box(id, chart, part, window) else {
            return false;
        };
        // A drag protection would put back does not start.
        if !self.state.may_change_drawings() {
            self.apply(cx, |_| {});
            return false;
        }
        self.drag = Drag::ChartPart(PartDrag {
            id,
            part,
            handle,
            grab: (f32::from(event.position.x), f32::from(event.position.y)),
            from,
            now: from,
            size,
            zoom,
        });
        cx.notify();
        true
    }

    /// The box `part` of chart `id` is drawn in, with the size the chart
    /// is laid out in and how many times that it is drawn.
    #[allow(clippy::type_complexity)]
    fn part_box(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        part: Part,
        window: &Window,
    ) -> Option<(Boxed, ((f32, f32), f32))> {
        let drawn = self.chart_drawn_size(id)?;
        let of = self
            .chart_parts_of(id, chart, drawn.0, window)
            .bounds(part)?;
        Some((of, drawn))
    }

    /// Follows the pointer with the part being dragged. Says whether one
    /// is.
    pub(super) fn drag_chart_part(
        &mut self,
        position: Point<Pixels>,
        shift: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Drag::ChartPart(mut drag) = self.drag else {
            return false;
        };
        let moved = (
            f32::from(position.x) - drag.grab.0,
            f32::from(position.y) - drag.grab.1,
        );
        if drag.now == drag.from && moved.0.abs().max(moved.1.abs()) < STARTS {
            return true;
        }
        drag.now = drag.pulled((moved.0 / drag.zoom, moved.1 / drag.zoom), shift);
        self.drag = Drag::ChartPart(drag);
        cx.notify();
        true
    }

    /// Drops the part being dragged where it is.
    pub(super) fn drop_chart_part(&mut self, drag: PartDrag, cx: &mut Context<Self>) {
        if drag.now == drag.from {
            cx.notify();
            return;
        }
        self.update(cx, |s| {
            if s.selected_chart().is_some_and(|(id, _)| id == drag.id) {
                s.drop_chart_part(drag.part, drag.from, drag.now, drag.size);
            }
        });
    }

    /// The frame of the part of chart `id` being dragged, where it is now.
    pub(super) fn part_drag_frame(&self, id: DrawingId) -> Option<AnyElement> {
        let Drag::ChartPart(drag) = self.drag else {
            return None;
        };
        let (x, y, w, h) = Some(drag.now).filter(|now| drag.id == id && *now != drag.from)?;
        let frame = div()
            .absolute()
            .left(px(x * drag.zoom))
            .top(px(y * drag.zoom))
            .w(px(w * drag.zoom))
            .h(px(h * drag.zoom))
            .border_1()
            .border_dashed()
            .border_color(colors::grid_selection());
        Some(frame.into_any_element())
    }
}
