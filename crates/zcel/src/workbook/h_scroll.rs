//! The horizontal scroll bar in the sheet-tab bar, as Excel has it: right
//! of the tabs, ending under the vertical bar, with a grip between them
//! that is dragged to give the tabs more room or the bar. With panes side
//! by side each band of columns has a bar of its own, as wide as its share
//! of the cells.

use super::{Drag, SCROLL_BAR, Workbook, colors};
use crate::state::SPLIT_BAR;
use gpui::{
    Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Window, div,
    prelude::*, px,
};
use zcel_core::{Axis, PaneId};

/// The share of the bar's width the tabs take in a new window, Excel's
/// `TabRatio` (0.6, `tabRatio="600"` in a file).
pub(super) const TAB_RATIO: f32 = 0.6;
/// Width of the grip between the tabs and the scroll bar.
const GRIP_W: f32 = 9.;
/// Side of each of the grip's three dots.
const GRIP_DOT: f32 = 2.;
/// The narrowest the scroll bar is dragged: its two buttons and a lane.
const MIN_BAR: f32 = 3. * SCROLL_BAR;

impl Workbook {
    /// How much of a window `width` wide the sheet tabs have, before the
    /// grip and the scroll bar: [`Workbook::tab_ratio`] of what is left
    /// of the corner under the vertical bar.
    pub(super) fn tab_area_width(&self, width: f32) -> f32 {
        tab_area(width, self.tab_ratio)
    }

    /// The grip and the horizontal scroll bars, right-aligned in the
    /// rest of the sheet-tab bar, with the corner under the vertical bar
    /// left blank.
    pub(super) fn tab_bar_scroll(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let width = self.sheet_width(window);
        let start = self.tab_area_width(width) + GRIP_W;
        let bars_w = (width - SCROLL_BAR - start).max(0.);
        let mut row = div()
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .w(px(width - start + GRIP_W))
            .child(self.tab_grip(cx));
        // A chart sheet is all in view.
        if self.state.on_chart_sheet() {
            return row;
        }
        match self.state.split().filter(|s| s.x > 0) {
            None => {
                row = row.child(self.band_bar(None, (start, bars_w), cx));
            }
            Some(_) => {
                // Each band's bar is its share of the cells' width.
                let left = self.state.pane_bounds(PaneId::TopLeft).width;
                let right = self.state.pane_bounds(PaneId::TopRight).width;
                let both = (bars_w - SPLIT_BAR).max(0.);
                let left_w = (both * left / (left + right).max(1.)).round();
                let right_w = both - left_w;
                // The band of the first columns is at the right on a
                // right-to-left sheet.
                let (first, second) = if self.state.right_to_left() {
                    let far = self.band_bar(Some(PaneId::BottomRight), (start, right_w), cx);
                    let near = self.band_bar(
                        Some(PaneId::BottomLeft),
                        (start + right_w + SPLIT_BAR, left_w),
                        cx,
                    );
                    (far, near)
                } else {
                    let near = self.band_bar(Some(PaneId::BottomLeft), (start, left_w), cx);
                    let far = self.band_bar(
                        Some(PaneId::BottomRight),
                        (start + left_w + SPLIT_BAR, right_w),
                        cx,
                    );
                    (near, far)
                };
                row = row
                    .child(first)
                    .child(
                        div()
                            .flex_none()
                            .w(px(SPLIT_BAR))
                            .h(px(SCROLL_BAR))
                            .bg(colors::grid_freeze_line()),
                    )
                    .child(second);
            }
        }
        row.child(div().flex_none().w(px(SCROLL_BAR)))
    }

    /// The horizontal bar of `pane`'s band of columns (the only one when
    /// `None`), `track.1` wide from `track.0` across the window. A press
    /// on it makes that pane the active one first, so it scrolls that
    /// band.
    fn band_bar(
        &mut self,
        pane: Option<PaneId>,
        track: (f32, f32),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let active = self.state.active_pane();
        if let Some(pane) = pane {
            self.state.enter_pane(pane);
        }
        let bar = self.scroll_bar(Axis::Cols, track, cx);
        if pane.is_some() {
            self.state.enter_pane(active);
        }
        let id = match pane {
            Some(PaneId::BottomLeft) => "h-scroll-left",
            _ => "h-scroll",
        };
        div()
            .id(id)
            .flex_none()
            .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, _| {
                if let Some(pane) = pane {
                    this.state.activate_pane(pane);
                }
            }))
            .child(bar)
    }

    /// The grip between the tabs and the scroll bar: three dots down,
    /// dragged sideways to share the bar out again.
    fn tab_grip(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let dot = || div().size(px(GRIP_DOT)).rounded_full().bg(colors::fg2());
        crate::workbook::a11y_shell::Access::new(gpui::Role::Splitter, "Tab bar splitter")
            .apply(div().id("tab-split-grip"))
            .flex_none()
            .w(px(GRIP_W))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(GRIP_DOT))
            .cursor(CursorStyle::ResizeColumn)
            .child(dot())
            .child(dot())
            .child(dot())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.drag = Drag::TabSplit;
                    cx.notify();
                }),
            )
    }

    /// Moves the grip under the pointer while it is dragged. True if it
    /// was.
    pub(super) fn drag_tab_split(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.drag != Drag::TabSplit {
            return false;
        }
        let width = self.sheet_width(window);
        self.tab_ratio = tab_ratio_at(f32::from(event.position.x) - GRIP_W / 2., width);
        cx.notify();
        true
    }
}

/// The tab ratio that puts the grip's left edge `x` pixels into a window
/// `width` wide.
fn tab_ratio_at(x: f32, width: f32) -> f32 {
    let room = (width - SCROLL_BAR).max(1.);
    (x / room).clamp(0., 1.)
}

/// [`Workbook::tab_area_width`] for a tab ratio of `ratio`.
fn tab_area(width: f32, ratio: f32) -> f32 {
    let most = (width - SCROLL_BAR - GRIP_W - MIN_BAR).max(0.);
    ((width - SCROLL_BAR) * ratio).round().clamp(0., most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grip_follows_the_pointer_and_the_bar_keeps_room() {
        // A ratio puts the grip where the pointer took it.
        let width = 1000.;
        assert_eq!(tab_area(width, tab_ratio_at(500., width)), 500.);
        // A new window gives the tabs 60 % of the bar beside the corner.
        assert_eq!(tab_area(width, TAB_RATIO), 590.);
        // Dragged off either end, the tabs keep nothing and the bar keeps
        // its buttons and a lane.
        assert_eq!(tab_area(width, tab_ratio_at(-40., width)), 0.);
        let most = tab_area(width, tab_ratio_at(4000., width));
        assert_eq!(width - SCROLL_BAR - GRIP_W - most, MIN_BAR);
    }
}
