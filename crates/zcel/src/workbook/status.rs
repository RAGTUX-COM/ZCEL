//! The status bar's right side: statistics of the selection, chosen from
//! a picker, and the zoom control.

use gpui::{
    Action, Context, Div, KeyBinding, MenuItem, MouseButton, MouseDownEvent, MouseMoveEvent,
    SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::format_general;

use super::{CONTEXT, Workbook, colors, primary};
use crate::state::{MAX_ZOOM, MIN_ZOOM};

actions!(zcel, [ZoomIn, ZoomOut, ZoomActual]);

/// Shows or hides one statistic.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ToggleStat {
    pub stat: Stat,
}

/// A statistic of the selected cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Average,
    Count,
    NumericalCount,
    Min,
    Max,
    Sum,
}

impl Stat {
    const ALL: [Self; 6] = [
        Self::Average,
        Self::Count,
        Self::NumericalCount,
        Self::Min,
        Self::Max,
        Self::Sum,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Average => "Average",
            Self::Count => "Count",
            Self::NumericalCount => "Numerical Count",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::Sum => "Sum",
        }
    }
}

/// The statistics shown unless the picker says otherwise, as Excel has
/// them.
pub(super) fn default_stats() -> Vec<Stat> {
    vec![Stat::Average, Stat::Count, Stat::Sum]
}

const SLIDER_W: f32 = 96.;

/// How long a large selection stays the same before its statistics are
/// worked out.
const STATS_DELAY: std::time::Duration = std::time::Duration::from_millis(120);

/// The selection whose statistics are due, and the task that will work
/// them out.
pub(super) type StatsDue = (
    (u64, zcel_core::SheetId, zcel_core::CellRange),
    gpui::Task<()>,
);

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(CONTEXT);
    vec![
        KeyBinding::new(&primary("="), ZoomIn, ctx),
        KeyBinding::new(&primary("_"), ZoomOut, ctx),
        KeyBinding::new(&primary("shift--"), ZoomOut, ctx),
    ]
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Zoom In", ZoomIn),
        MenuItem::action("Zoom Out", ZoomOut),
        MenuItem::action("Actual Size", ZoomActual),
    ]
}

impl Workbook {
    pub(super) fn status_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.update(cx, |s| s.zoom_by(1))))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.update(cx, |s| s.zoom_by(-1))))
            .on_action(
                cx.listener(|this, _: &ZoomActual, _, cx| this.update(cx, |s| s.set_zoom(1.))),
            )
            .on_action(cx.listener(|this, action: &ToggleStat, _, cx| {
                let stat = action.stat;
                if let Some(i) = this.stats_shown.iter().position(|s| *s == stat) {
                    this.stats_shown.remove(i);
                } else {
                    this.stats_shown.push(stat);
                    this.stats_shown
                        .sort_by_key(|s| Stat::ALL.iter().position(|a| a == s));
                }
                cx.notify();
            }))
    }

    /// Works out the selection's statistics for the status bar: at once
    /// for a small selection, and for a large one (whole columns, a long
    /// drag) once it has stayed the same for a moment, so dragging does
    /// not add up a column on every mouse move.
    pub(super) fn refresh_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.selection_is_cell() || self.state.known_selection_stats().is_some() {
            self.stats_due = None;
            return;
        }
        if self.state.stats_are_cheap() {
            self.state.selection_stats();
            self.stats_due = None;
            return;
        }
        let key = (
            self.state.revision(),
            self.state.sheet(),
            self.state.selection(),
        );
        if self.stats_due.as_ref().is_some_and(|(due, _)| *due == key) {
            return;
        }
        let timer = cx.background_executor().clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            timer.timer(STATS_DELAY).await;
            let _ = this.update(cx, |wb, cx| {
                wb.state.selection_stats();
                wb.stats_due = None;
                cx.notify();
            });
        });
        // Replacing the task drops, and so cancels, the one before.
        self.stats_due = Some((key, task));
    }

    /// The statistics of the selection the picker shows, as text; none
    /// while those of a large selection are still to be worked out.
    fn stat_texts(&self) -> Vec<String> {
        if self.state.selection_is_cell() {
            return Vec::new();
        }
        let Some(stats) = self.state.known_selection_stats() else {
            return Vec::new();
        };
        if stats.count == 0 {
            return Vec::new();
        }
        self.stats_shown
            .iter()
            .filter_map(|stat| {
                let value = match stat {
                    Stat::Count => stats.count.to_string(),
                    Stat::NumericalCount => stats.numbers.to_string(),
                    _ if stats.numbers == 0 => return None,
                    Stat::Average => format_general(stats.sum / stats.numbers as f64),
                    Stat::Min => format_general(stats.min),
                    Stat::Max => format_general(stats.max),
                    Stat::Sum => format_general(stats.sum),
                };
                Some(format!("{}: {value}", stat.label()))
            })
            .collect()
    }

    /// Opens the picker of statistics where the status bar was clicked.
    fn open_stats_picker(&mut self, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let items: Vec<MenuItem> = Stat::ALL
            .iter()
            .map(|stat| {
                let on = self.stats_shown.contains(stat);
                let label = format!(
                    "{} {}",
                    if on { "\u{2713}" } else { "\u{2003}" },
                    stat.label()
                );
                MenuItem::action(label, ToggleStat { stat: *stat })
            })
            .collect();
        let at = gpui::point(position.x, position.y - px(24. * items.len() as f32 + 12.));
        self.open_menu(items, at, cx);
    }

    /// The right side of the status bar: the statistics, then the zoom.
    pub(super) fn render_status_right(&self, cx: &mut Context<Self>) -> Div {
        let stats = self.stat_texts();
        let stats_el = div()
            .flex()
            .gap_3()
            .cursor_pointer()
            .children(stats.into_iter().map(SharedString::from))
            .when(self.stats_shown.is_empty(), |d| d.child("\u{2026}"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_stats_picker(event.position, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_stats_picker(event.position, cx);
                }),
            );
        let zoom = self.state.zoom();
        let fraction = ((zoom - MIN_ZOOM) / (MAX_ZOOM - MIN_ZOOM)).clamp(0., 1.);
        let set_from_x = |this: &mut Self, x: f32, cx: &mut Context<Self>| {
            let Some(track) = this.zoom_track_left else {
                return;
            };
            let f = ((x - track) / SLIDER_W).clamp(0., 1.);
            // Snap near 100% so it is easy to come back to.
            let mut z = MIN_ZOOM + f * (MAX_ZOOM - MIN_ZOOM);
            if (z - 1.).abs() < 0.08 {
                z = 1.;
            }
            this.update(cx, |s| s.set_zoom(z));
        };
        let entity = cx.entity();
        let track = div()
            .relative()
            .w(px(SLIDER_W))
            .h(px(14.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .rounded_full()
                    .bg(colors::header_border()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px((fraction * (SLIDER_W - 10.)).max(0.)))
                    .size(px(10.))
                    .rounded_full()
                    .bg(colors::accent()),
            )
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), _, cx| {
                        entity.update(cx, |wb, _| {
                            wb.zoom_track_left = Some(f32::from(bounds.origin.x))
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    set_from_x(this, f32::from(event.position.x), cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    set_from_x(this, f32::from(event.position.x), cx);
                }
            }));
        let button = |label: &'static str, steps: i32, cx: &mut Context<Self>| {
            div()
                .px_1()
                .cursor_pointer()
                .hover(|d| d.text_color(colors::text()))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.update(cx, |s| s.zoom_by(steps));
                    }),
                )
        };
        div().flex().items_center().gap_3().child(stats_el).child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(button("\u{2212}", -1, cx))
                .child(track)
                .child(button("+", 1, cx))
                .child(
                    div()
                        .w(px(40.))
                        .text_right()
                        .cursor_pointer()
                        .child(SharedString::from(format!("{}%", (zoom * 100.).round())))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.update(cx, |s| s.set_zoom(1.));
                            }),
                        ),
                ),
        )
    }
}
