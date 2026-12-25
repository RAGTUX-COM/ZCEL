//! Home > Find & Select > Select Objects: while it is on, the pointer
//! selects drawings and not cells. A press on one selects it, a drag over
//! the cells those the rectangle holds whole. Escape, or the command
//! again, turns it off.

use gpui::{Context, Div, MouseDownEvent, Pixels, Point, actions, div, prelude::*, px};
use zcel_core::{Drawing, DrawingId, DrawingKind};

use super::{Drag, Workbook, colors};
use crate::state::Rect;

actions!(zcel, [SelectObjects]);

/// The rectangle between two places of the sheet.
fn between(a: (f32, f32), b: (f32, f32)) -> Rect {
    Rect {
        x: a.0.min(b.0),
        y: a.1.min(b.1),
        w: (a.0 - b.0).abs(),
        h: (a.1 - b.1).abs(),
    }
}

/// `rect` as wide and as high as it is once turned about its middle.
fn turned_box(rect: Rect, degrees: f64) -> Rect {
    let (sin, cos) = (degrees.to_radians() as f32).sin_cos();
    let (w, h) = (
        rect.w * cos.abs() + rect.h * sin.abs(),
        rect.w * sin.abs() + rect.h * cos.abs(),
    );
    Rect {
        x: rect.x + (rect.w - w) / 2.,
        y: rect.y + (rect.h - h) / 2.,
        w,
        h,
    }
}

fn holds(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.w <= outer.x + outer.w
        && inner.y + inner.h <= outer.y + outer.h
}

impl Workbook {
    pub(super) fn on_select_objects_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SelectObjects, window, cx| {
            if this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            this.select_objects = !this.selects_objects();
            window.focus(&this.focus, cx);
            cx.notify();
        }))
    }

    /// Whether the pointer selects drawings. Not while sheets are grouped,
    /// when none can be selected, nor on a chart sheet.
    pub(super) fn selects_objects(&self) -> bool {
        self.select_objects && !self.state.is_grouped() && !self.state.on_chart_sheet()
    }

    /// Escape turns it off. Says whether it was on.
    pub(super) fn leave_select_objects(&mut self, cx: &mut Context<Self>) -> bool {
        let on = self.selects_objects();
        if on {
            self.select_objects = false;
            if matches!(self.drag, Drag::Objects { .. }) {
                self.drag = Drag::None;
            }
            cx.notify();
        }
        on
    }

    /// A press on the cells begins the rectangle while Select Objects is
    /// on. Says whether it is.
    pub(super) fn begin_objects(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if !self.selects_objects() {
            return false;
        }
        let from = self.on_sheet(event.position);
        let keys = event.modifiers;
        self.drag = Drag::Objects {
            from,
            to: from,
            add: keys.shift || keys.control,
        };
        cx.notify();
        true
    }

    /// Follows the pointer with the rectangle. Says whether there is one.
    pub(super) fn drag_objects(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Drag::Objects { from, add, .. } = self.drag else {
            return false;
        };
        let to = self.on_sheet(position);
        self.drag = Drag::Objects { from, to, add };
        cx.notify();
        true
    }

    /// Selects the drawings the rectangle holds whole, besides those
    /// selected when Shift or Ctrl was held as it began.
    pub(super) fn drop_objects(
        &mut self,
        from: (f32, f32),
        to: (f32, f32),
        add: bool,
        cx: &mut Context<Self>,
    ) {
        let area = between(from, to);
        let whole = |d: &&Drawing| {
            let rect = self.state.anchor_rect(&d.anchor);
            let turn = match &d.kind {
                DrawingKind::Shape(o) | DrawingKind::Picture(o) => o.place.turn,
                _ => 0.,
            };
            // What is on its side stands in the box it takes already.
            let turn = match &d.kind {
                DrawingKind::Shape(o) | DrawingKind::Picture(o) if o.place.is_sideways() => {
                    turn - 90.
                }
                _ => turn,
            };
            !d.hidden && holds(area, turned_box(rect, turn))
        };
        let had = match add {
            true => self.state.selected_drawings(),
            false => Vec::new(),
        };
        let found = self.state.drawings().filter(whole).map(|d| d.id);
        let mut ids: Vec<DrawingId> = had.clone();
        ids.extend(found.filter(|id| !had.contains(id)));
        self.update(cx, |s| s.select_drawings(&ids));
    }

    /// The rectangle being dragged, over the cells.
    pub(super) fn objects_layer(&self) -> Option<Div> {
        let Drag::Objects { from, to, .. } = self.drag else {
            return None;
        };
        let rect = between(from, to);
        let (sx, sy) = self.state.scrolled();
        let (still_w, still_h) = (self.state.frozen_width(), self.state.frozen_height());
        let x = rect.x - if from.0 < still_w { 0. } else { sx };
        let y = rect.y - if from.1 < still_h { 0. } else { sy };
        Some(
            div()
                .absolute()
                .left(px(self.state.view_x(x, rect.w)))
                .top(px(y))
                .w(px(rect.w.max(1.)))
                .h(px(rect.h.max(1.)))
                .border_1()
                .border_color(colors::grid_selection()),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, size};
    use zcel_core::Book;
    use zcel_core::shape::gallery::by_label;

    use super::*;
    use crate::workbook::key_bindings;

    fn at(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, x: f32, y: f32) -> Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let (w, h) = wb.header_size();
            point(px(wb.grid_left() + w + x), px(wb.grid_top() + h + y))
        })
    }

    fn drag(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        from: (f32, f32),
        to: (f32, f32),
        keys: Modifiers,
    ) {
        let (from, to) = (at(wb, vcx, from.0, from.1), at(wb, vcx, to.0, to.1));
        vcx.simulate_mouse_down(from, MouseButton::Left, keys);
        vcx.simulate_mouse_move(to, MouseButton::Left, keys);
        vcx.simulate_mouse_up(to, MouseButton::Left, keys);
        vcx.run_until_parked();
    }

    #[test]
    fn a_turned_shape_takes_the_box_it_stands_in() {
        let rect = Rect {
            x: 10.,
            y: 10.,
            w: 40.,
            h: 20.,
        };
        assert_eq!(turned_box(rect, 0.), rect);
        let turned = turned_box(rect, 45.);
        assert!((turned.w - 42.43).abs() < 0.01 && (turned.h - 42.43).abs() < 0.01);
        assert!((turned.x + turned.w / 2. - 30.).abs() < 0.01);
    }

    #[gpui::test]
    fn a_rectangle_selects_the_drawings_it_holds_and_no_cells(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            for x in [50., 150., 250.] {
                let rect = Rect {
                    x,
                    y: 60.,
                    w: 40.,
                    h: 40.,
                };
                let shape = by_label("Rectangle").unwrap();
                wb.state.insert_shape(shape, rect, (false, false));
            }
            wb.state.select_drawing(None);
        });
        vcx.run_until_parked();
        let count = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.selected_drawings().len())
        };
        let cells = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.selection().to_string())
        };
        let steps = wb.read_with(vcx, |wb, _| wb.state.revision());
        vcx.dispatch_action(SelectObjects);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.ribbon_facts_for_tests().selects_objects));
        // The third is held in part only.
        let none = Modifiers::default();
        drag(&wb, vcx, (30., 30.), (270., 130.), none);
        assert_eq!((count(vcx), cells(vcx)), (2, "A1".to_owned()));
        // Shift adds what is held to what is selected, from any corner.
        drag(&wb, vcx, (310., 130.), (230., 30.), Modifiers::shift());
        assert_eq!(count(vcx), 3);
        // A press selects the one under it, and one on nothing none.
        drag(&wb, vcx, (170., 80.), (170., 80.), none);
        assert_eq!(count(vcx), 1);
        drag(&wb, vcx, (400., 200.), (400., 200.), none);
        assert_eq!((count(vcx), cells(vcx)), (0, "A1".to_owned()));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.revision()), steps);
        // Escape leaves it, and a drag selects cells again.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.selects_objects()));
        drag(&wb, vcx, (400., 200.), (480., 240.), none);
        assert_eq!(count(vcx), 0);
        assert_ne!(cells(vcx), "A1");
    }
}
