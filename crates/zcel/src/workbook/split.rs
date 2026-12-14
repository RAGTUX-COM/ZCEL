//! Split panes in the window: View > Split and Remove Split, each pane
//! drawn as a grid of its own clipped to its place (so a cell, a drawing
//! or the entry shows in every pane scrolled to it), and the bars between
//! them, dragged to move the split (and off an edge to take a bar away).
//! The scrolling itself is `state/split.rs`.

use super::{Drag, H_SCROLL_UNDER_CELLS, SCROLL_BAR, Workbook, colors};
use crate::state::{SPLIT_BAR, Split};
use gpui::{
    Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Window,
    actions, div, prelude::*, px,
};

actions!(zcel, [SplitPanes, RemoveSplit]);

/// The View menu's split commands.
pub(super) fn menu_items() -> Vec<gpui::MenuItem> {
    vec![
        gpui::MenuItem::action("Split", SplitPanes),
        gpui::MenuItem::action("Remove Split", RemoveSplit),
    ]
}

impl Workbook {
    pub(super) fn on_split_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SplitPanes, _, cx| {
            this.update(cx, |s| {
                if s.split().is_some() {
                    s.remove_split();
                } else {
                    s.split_view();
                }
            });
        }))
        .on_action(cx.listener(|this, _: &RemoveSplit, _, cx| {
            this.update(cx, |s| s.remove_split());
        }))
    }

    /// Where the active pane's cell area is, from the whole cell area's
    /// top-left corner, for turning window positions into cells.
    pub(super) fn pane_shift(&self) -> (f32, f32) {
        let b = self.state.pane_bounds(self.state.active_pane());
        (b.left, b.top)
    }

    /// The grid cut into panes. Each pane draws a whole grid, headers and
    /// all, placed so that only its own part shows: its column headers
    /// when it is at the top, its row headers when it is at the left.
    pub(super) fn render_split(
        &mut self,
        split: Split,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.state.active_pane();
        let (header_w, header_h) = self.header_size();
        let mut panes = Vec::new();
        for pane in split.panes() {
            self.state.enter_pane(pane);
            let b = self.state.pane_bounds(pane);
            let area = self.render_grid_area(Some(pane), window, cx);
            // A pane past a bar drops its own headers off its left or top.
            // The panes at the right and at the bottom have the scroll
            // bars beside their cells.
            let bar_w = if pane.is_right() { SCROLL_BAR } else { 0. };
            let bar_h = if pane.is_bottom() {
                H_SCROLL_UNDER_CELLS
            } else {
                0.
            };
            let (left, width, shift_x) = if b.left > 0. {
                (header_w + b.left, b.width + bar_w, -header_w)
            } else {
                (0., header_w + b.width + bar_w, 0.)
            };
            let (top, height, shift_y) = if b.top > 0. {
                (header_h + b.top, b.height + bar_h, -header_h)
            } else {
                (0., header_h + b.height + bar_h, 0.)
            };
            panes.push(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .h(px(height))
                    .overflow_hidden()
                    // A press anywhere in a pane makes it the active one
                    // before the cell under it takes the press.
                    .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, _| {
                        this.state.activate_pane(pane);
                    }))
                    .child(
                        area.absolute()
                            .left(px(shift_x))
                            .top(px(shift_y))
                            .w(px(header_w + b.width + bar_w))
                            .h(px(header_h + b.height + bar_h)),
                    ),
            );
        }
        self.state.enter_pane(active);
        let bars = self.split_bars(split, cx);
        div()
            .flex_1()
            .relative()
            .overflow_hidden()
            .children(panes)
            .children(bars)
    }

    /// The bars between the panes, across the headers too.
    fn split_bars(&self, split: Split, cx: &mut Context<Self>) -> Vec<Div> {
        let mut bars = Vec::new();
        for down in [true, false] {
            let at = if down { split.x } else { split.y };
            if at == 0 {
                continue;
            }
            let bar = div()
                .absolute()
                .bg(colors::grid_freeze_line())
                .border_color(colors::stroke1())
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.drag = Drag::Split { down };
                        cx.notify();
                    }),
                )
                // The bar stays under the pointer, and an occluding element
                // keeps the root's move and release from it: forward them.
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                    this.drag_split(event, window, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.drag = Drag::None;
                        cx.notify();
                    }),
                );
            bars.push(if down {
                bar.top_0()
                    .left(px(self.state.header_width() + at as f32))
                    .w(px(SPLIT_BAR))
                    .h_full()
                    .border_l_1()
                    .border_r_1()
                    .cursor(CursorStyle::ResizeLeftRight)
            } else {
                bar.left_0()
                    .top(px(self.state.header_height() + at as f32))
                    .h(px(SPLIT_BAR))
                    .w_full()
                    .border_t_1()
                    .border_b_1()
                    .cursor(CursorStyle::ResizeUpDown)
            });
        }
        bars
    }

    /// The pointer moving with a split bar held: the bar follows it.
    /// Returns whether a bar is being dragged.
    pub(super) fn drag_split(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Drag::Split { down } = self.drag else {
            return false;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = Drag::None;
            return true;
        }
        let (header_w, header_h) = self.header_size();
        let x = f32::from(event.position.x) - header_w - SPLIT_BAR / 2.;
        let y = f32::from(event.position.y) - self.grid_top() - header_h - SPLIT_BAR / 2.;
        if down {
            self.state.move_split(Some(x), None);
        } else {
            self.state.move_split(None, Some(y));
        }
        if self.state.split().is_none() {
            self.drag = Drag::None;
        }
        cx.notify();
        true
    }
}
