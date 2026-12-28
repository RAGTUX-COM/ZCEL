//! The status bar (`docs/design.md`, 3.10): the mode and the notices at
//! the left; at the right the statistics of the selection, chosen from a
//! picker, the three view buttons and the zoom controls.
//!
//! zcel has the normal view only, so Normal is the current view and Page
//! Layout and Page Break Preview are there, disabled. The zoom slider has
//! 100% at its middle tick as Excel's has: its left half runs from the
//! least zoom to 100%, its right half from 100% to the most
//! ([`zoom_at`], [`slider_fraction`]).

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Action, Context, Div, KeyBinding, MenuItem, MouseButton, MouseDownEvent, SharedString,
    Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::format_general;

use super::a11y_shell::{Access, Press, on_expand};
use super::chrome::{BarButton, Look, icon};
use super::shell_keys::Control;
use super::title_bar::CornerSides;
use super::tokens::{self, TokenStyle};
use super::{CONTEXT, Drag, Workbook, colors, dialog, document, primary};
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
    pub(super) const ALL: [Self; 6] = [
        Self::Average,
        Self::Count,
        Self::NumericalCount,
        Self::Min,
        Self::Max,
        Self::Sum,
    ];
    /// Those shown until somebody chooses, as Excel has them.
    pub(super) const DEFAULT: [Self; 3] = [Self::Average, Self::Count, Self::Sum];

    /// The word for it in the settings.
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Average => "average",
            Self::Count => "count",
            Self::NumericalCount => "numerical-count",
            Self::Min => "minimum",
            Self::Max => "maximum",
            Self::Sum => "sum",
        }
    }

    /// Its name in the menu, where there is room.
    fn name(self) -> &'static str {
        match self {
            Self::Min => "Minimum",
            Self::Max => "Maximum",
            other => other.label(),
        }
    }

    /// Its name on the bar.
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

/// Height of the bar.
pub(super) const STATUS_H: f32 = 22.;
/// Where the mode's text starts, and the gap between the items after it.
const MODE_LEFT: f32 = 11.;
const ITEM_GAP: f32 = 12.;
/// Height of the bar's controls, under the line along its top.
const CONTROL_H: f32 = STATUS_H - tokens::STROKE_THIN;
/// A view button, and its glyph.
const VIEW_W: f32 = 40.;
const VIEW_GLYPH: f32 = 14.;
/// The gap between the view buttons and the zoom controls.
const VIEW_GAP: f32 = 2.;
/// A zoom button (minus, plus), and its glyph.
const ZOOM_BUTTON_W: f32 = 18.;
const ZOOM_GLYPH: f32 = 8.;
/// The zoom slider: its width, its thumb, and the tick at its middle.
const SLIDER_W: f32 = 100.;
const THUMB_W: f32 = 5.;
const THUMB_H: f32 = 11.;
const TICK_H: f32 = 7.;
/// Width of the zoom percentage.
const PERCENT_W: f32 = 42.;
/// The room at the right edge where Excel has the resize grip.
const GRIP_W: f32 = 11.;
/// How near 100% (as a part of the slider) a drag snaps to it.
const SNAP: f32 = 0.04;

/// The zoom at `fraction` of the slider: 100% at the middle, the least
/// zoom at the left end and the most at the right, evenly in each half.
/// Near the middle it is 100% exactly, so it is easy to come back to.
pub(super) fn zoom_at(fraction: f32) -> f32 {
    let f = fraction.clamp(0., 1.);
    if (f - 0.5).abs() < SNAP {
        1.
    } else if f < 0.5 {
        MIN_ZOOM + (1. - MIN_ZOOM) * f * 2.
    } else {
        1. + (MAX_ZOOM - 1.) * (f - 0.5) * 2.
    }
}

/// Where along the slider the thumb is at `zoom`; the opposite of
/// [`zoom_at`].
pub(super) fn slider_fraction(zoom: f32) -> f32 {
    let z = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    if z < 1. {
        (z - MIN_ZOOM) / (1. - MIN_ZOOM) / 2.
    } else {
        0.5 + (z - 1.) / (MAX_ZOOM - 1.) / 2.
    }
}

/// The zoom as the bar shows it.
fn percent(zoom: f32) -> String {
    format!("{}%", (zoom * 100.).round())
}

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
    let mut bindings = vec![KeyBinding::new(primary("="), ZoomIn, ctx)];
    // Elsewhere Ctrl+Shift+- takes the borders off, as in Excel, and
    // Ctrl+Alt+- zooms out (`excel_keys.rs`).
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new(primary("_"), ZoomOut, ctx));
        bindings.push(KeyBinding::new(primary("shift--"), ZoomOut, ctx));
    }
    bindings
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Zoom In", ZoomIn),
        MenuItem::action("Zoom Out", ZoomOut),
        MenuItem::action("Actual Size", ZoomActual),
        MenuItem::action("Zoom\u{2026}", super::zoom_dialog::OpenZoom),
        MenuItem::action("Zoom to Selection", super::zoom_dialog::ZoomToSelection),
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
                let shown = this.stats_shown.clone();
                cx.notify();
                // Deferred: this window is being updated now.
                cx.defer(move |cx| super::settings::set_status_stats(&shown, cx));
            }))
    }

    /// Works out the selection's statistics for the status bar: at once
    /// for a small selection, and for a large one (whole columns, a long
    /// drag) once it has stayed the same for a moment, so dragging does
    /// not add up a column on every mouse move.
    pub(super) fn refresh_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.one_cell_selected() || self.state.known_selection_stats().is_some() {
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

    /// Whether one cell is all there is selected, which has no statistics.
    fn one_cell_selected(&self) -> bool {
        self.state.selection_is_cell() && !self.state.several_areas()
    }

    /// The statistics of the selection the picker shows, as text, numbers
    /// in the active cell's number format; none while those of a large
    /// selection are still to be worked out. One the format cannot show
    /// is left out.
    pub(super) fn stat_texts(&self) -> Vec<String> {
        if self.one_cell_selected() {
            return Vec::new();
        }
        let Some(stats) = self.state.known_selection_stats() else {
            return Vec::new();
        };
        if stats.count == 0 {
            return Vec::new();
        }
        let format = self.state.shown_format(self.state.active());
        let system = self.state.book.date_system();
        let shown = |n: f64| match &format {
            Some(format) => format.summary(n, system),
            None => Some(format_general(n)),
        };
        self.stats_shown
            .iter()
            .filter_map(|stat| {
                let value = match stat {
                    Stat::Count => stats.count.to_string(),
                    Stat::NumericalCount => stats.numbers.to_string(),
                    // As in Excel, with an error among them there is
                    // nothing to say of the numbers but how many.
                    _ if stats.numbers == 0 || stats.errors => return None,
                    // A sum past what a number can be.
                    Stat::Average | Stat::Sum if !stats.sum.is_finite() => return None,
                    Stat::Average => shown(stats.sum / stats.numbers as f64)?,
                    Stat::Min => shown(stats.min)?,
                    Stat::Max => shown(stats.max)?,
                    Stat::Sum => shown(stats.sum)?,
                };
                Some(format!("{}: {value}", stat.label()))
            })
            .collect()
    }

    /// Opens the picker of statistics with its foot at `position`, where the
    /// status bar was clicked.
    fn open_stats_picker(&mut self, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let items: Vec<MenuItem> = Stat::ALL
            .iter()
            .map(|stat| {
                // Checked items draw their tick, and read as checked.
                let on = self.stats_shown.contains(stat);
                MenuItem::action(stat.name(), ToggleStat { stat: *stat }).checked(on)
            })
            .collect();
        let at = gpui::point(position.x, position.y - px(24. * items.len() as f32 + 12.));
        self.open_menu(items, at, cx);
    }

    /// Opens the picker from the keyboard, over the zoom controls.
    pub(super) fn open_stats_picker_by_keys(&mut self, window: &Window, cx: &mut Context<Self>) {
        let y = window.viewport_size().height - px(STATUS_H);
        let x = px(self.zoom_track_left.unwrap_or_default());
        self.open_stats_picker(gpui::point(x, y), cx);
        self.show_menu_cues();
    }

    /// The right side of the status bar: the statistics, the view
    /// buttons, then the zoom.
    fn render_status_right(&self, cx: &mut Context<Self>) -> Div {
        let stats = self.stat_texts();
        let open: Press = Rc::new(|this, window, cx| this.open_stats_picker_by_keys(window, cx));
        let stats_el = Access::new(Role::Button, "Selection Statistics")
            .value(stats.join(", "))
            .popup(gpui::accesskit::HasPopup::Menu)
            .apply(div().id("selection-statistics"));
        let stats_el = on_expand(stats_el, false, cx, open)
            .flex()
            .gap(px(ITEM_GAP))
            .mr(px(ITEM_GAP))
            .cursor_pointer()
            .children(stats.into_iter().map(SharedString::from))
            .when(self.stats_shown.is_empty(), |d| d.child("\u{2026}"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_stats_picker(event.position, cx);
                }),
            );
        let preview = self.state.in_break_preview();
        let layout = self.state.in_page_layout();
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(stats_el)
            .child(self.view_button(Control::Normal, "Normal", "grid", !preview && !layout, cx))
            .child(self.view_button(
                Control::PageLayout,
                "Page Layout",
                "document_one_page",
                layout,
                cx,
            ))
            .child(self.view_button(
                Control::PageBreakPreview,
                "Page Break Preview",
                "document_page_break",
                preview,
                cx,
            ))
            .child(div().w(px(VIEW_GAP)).flex_none())
            .child(self.zoom_button(Control::ZoomOut, "Zoom Out", "subtract", -1, cx))
            .child(self.render_zoom_slider(cx))
            .child(self.zoom_button(Control::ZoomIn, "Zoom In", "add", 1, cx))
            .child(self.render_zoom_level(cx))
            .child(div().w(px(GRIP_W)).flex_none())
    }

    /// One of the three view buttons, pressed in while the sheet is in
    /// its view.
    fn view_button(
        &self,
        control: Control,
        name: &'static str,
        glyph: &'static str,
        current: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enabled = self.control_enabled(control);
        let press: Press = Rc::new(move |this, window, cx| {
            window.focus(&this.focus, cx);
            let mode = match control {
                Control::PageBreakPreview => zcel_core::SheetViewMode::PageBreakPreview,
                // Page Layout asks before it unfreezes panes.
                Control::PageLayout => return this.view_page_layout(false, window, cx),
                _ => zcel_core::SheetViewMode::Normal,
            };
            this.update(cx, |s| s.set_view_mode(mode));
        });
        let button = BarButton::new(
            Access::new(Role::Button, name).toggled(current),
            (VIEW_W, CONTROL_H),
        )
        .enabled(enabled)
        .ring(self.ring_on(control))
        .look(Look::Status);
        let color = if enabled {
            colors::fg1()
        } else {
            colors::fg_disabled()
        };
        self.chrome_button(name, button, press, cx)
            .when(current, |d| d.bg(colors::status_selected()))
            .child(icon(glyph, VIEW_GLYPH, color))
    }

    /// Zoom Out or Zoom In, either side of the slider.
    fn zoom_button(
        &self,
        control: Control,
        name: &'static str,
        glyph: &'static str,
        steps: i32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let press: Press = Rc::new(move |this, _, cx| this.update(cx, |s| s.zoom_by(steps)));
        let button = BarButton::new(Access::new(Role::Button, name), (ZOOM_BUTTON_W, CONTROL_H))
            .ring(self.ring_on(control))
            .look(Look::Status);
        self.chrome_button(name, button, press, cx)
            .child(icon(glyph, ZOOM_GLYPH, colors::fg1()))
    }

    /// The zoom slider: a slider named "Zoom" whose value is the zoom,
    /// dragged or clicked, and moved by Up and Down while the keyboard's
    /// ring is on it.
    fn render_zoom_slider(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let zoom = self.state.zoom();
        let ring = self.ring_on(Control::ZoomSlider);
        let set_from_x = |this: &mut Self, x: f32, cx: &mut Context<Self>| {
            let Some(track) = this.zoom_track_left else {
                return;
            };
            // The thumb's middle follows the pointer.
            let fraction = (x - track - THUMB_W / 2.) / (SLIDER_W - THUMB_W);
            this.update(cx, |s| s.set_zoom(zoom_at(fraction)));
        };
        let entity = cx.entity();
        let thumb_left = (slider_fraction(zoom) * (SLIDER_W - THUMB_W)).round();
        let el = Access::new(Role::Slider, "Zoom")
            .value(percent(zoom))
            .current(ring)
            .apply(div().id("zoom-slider"));
        dialog::focus_ring(el, ring)
            .relative()
            .w(px(SLIDER_W))
            .h(px(CONTROL_H))
            .flex()
            .flex_none()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(px(tokens::STROKE_THIN))
                    .bg(colors::slider()),
            )
            .child(
                // The tick at 100%.
                div()
                    .absolute()
                    .top(px((CONTROL_H - TICK_H) / 2.))
                    .left(px((SLIDER_W - tokens::STROKE_THIN) / 2.))
                    .w(px(tokens::STROKE_THIN))
                    .h(px(TICK_H))
                    .bg(colors::slider()),
            )
            .child(
                div()
                    .absolute()
                    .top(px((CONTROL_H - THUMB_H) / 2.))
                    .left(px(thumb_left))
                    .w(px(THUMB_W))
                    .h(px(THUMB_H))
                    .bg(colors::slider()),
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
                    this.drag = Drag::Zoom;
                    set_from_x(this, f32::from(event.position.x), cx);
                }),
            )
            // Only a drag begun on the slider moves it: a scroll bar's
            // thumb dragged down over it must not zoom.
            .when(self.drag == Drag::Zoom, |d| {
                d.child(super::pointer_capture(cx, move |this, position, cx| {
                    set_from_x(this, f32::from(position.x), cx);
                }))
            })
    }

    /// The zoom as a percentage: a button that opens the Zoom dialog.
    fn render_zoom_level(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let text = percent(self.state.zoom());
        let press: Press = Rc::new(|this, window, cx| this.open_zoom(window, cx));
        let button = BarButton::new(
            Access::new(Role::Button, "Zoom Level").value(text.clone()),
            (PERCENT_W, CONTROL_H),
        )
        .ring(self.ring_on(Control::ZoomLevel))
        .look(Look::Status);
        self.chrome_button("zoom-level", button, press, cx)
            .child(SharedString::from(text))
    }

    /// The status bar: the mode and the notices at the left, the
    /// statistics, the views and the zoom at the right.
    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Access::new(Role::Status, "Status Bar")
            .apply(div().id("status-bar"))
            .h(px(STATUS_H))
            .pl(px(MODE_LEFT))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .bg(colors::bg3())
            .border_t_1()
            .border_color(colors::status_top())
            .radius_window(self.window_corners().bottom())
            .type_caption()
            .text_color(colors::fg1())
            // The bar's menu opens from anywhere on it.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_stats_picker(event.position, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .gap(px(ITEM_GAP))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(self.state.mode_label())
                    .children(
                        self.state
                            .is_final()
                            .then_some(match self.state.is_signed() {
                                true => "Signed",
                                false => "Marked as Final",
                            }),
                    )
                    .children(self.calculating_hint().or_else(|| self.calculate_hint()))
                    .children(self.circular_hint().map(|h| {
                        div()
                            .text_color(colors::warning_fg())
                            .child(SharedString::from(h))
                    }))
                    .children(self.kept_hint().map(SharedString::from))
                    .children(self.link_hint().map(SharedString::from))
                    .children(self.state.error().map(|e| {
                        div()
                            .text_color(colors::danger_fg())
                            .child(SharedString::from(e.to_owned()))
                    }))
                    .children(self.notice.as_ref().map(|n| {
                        div()
                            .truncate()
                            .text_color(match n.level {
                                document::Level::Info => colors::fg3(),
                                document::Level::Warning => colors::warning_fg(),
                                document::Level::Error => colors::danger_fg(),
                            })
                            .child(SharedString::from(n.text.clone()))
                    })),
            )
            .child(self.render_status_right(cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[test]
    fn the_bar_and_its_controls_are_the_measured_sizes() {
        assert_eq!((STATUS_H, VIEW_W, CONTROL_H), (22., 40., 21.));
        assert_eq!((ZOOM_BUTTON_W, SLIDER_W, PERCENT_W), (18., 100., 42.));
        assert_eq!((THUMB_W, THUMB_H), (5., 11.));
        // The view buttons end 191 from the right edge.
        let after = VIEW_GAP + 2. * ZOOM_BUTTON_W + SLIDER_W + PERCENT_W + GRIP_W;
        assert_eq!(after, 191.);
    }

    #[test]
    fn the_slider_has_100_percent_at_its_middle() {
        assert_eq!(zoom_at(0.), MIN_ZOOM);
        assert_eq!(zoom_at(0.5), 1.);
        assert_eq!(zoom_at(1.), MAX_ZOOM);
        // Past the ends is the ends.
        assert_eq!(zoom_at(-3.), MIN_ZOOM);
        assert_eq!(zoom_at(7.), MAX_ZOOM);
        // Evenly in each half.
        assert!((zoom_at(0.25) - (MIN_ZOOM + 1.) / 2.).abs() < 1e-6);
        assert!((zoom_at(0.75) - (1. + MAX_ZOOM) / 2.).abs() < 1e-6);
        // Near the middle snaps to 100%.
        assert_eq!(zoom_at(0.52), 1.);
        assert_eq!(zoom_at(0.47), 1.);
        assert!(zoom_at(0.6) > 1. && zoom_at(0.4) < 1.);
    }

    #[test]
    fn the_thumb_sits_where_its_zoom_is() {
        assert_eq!(slider_fraction(MIN_ZOOM), 0.);
        assert_eq!(slider_fraction(1.), 0.5);
        assert_eq!(slider_fraction(MAX_ZOOM), 1.);
        assert_eq!(slider_fraction(0.01), 0.);
        assert_eq!(slider_fraction(99.), 1.);
        for zoom in [0.3, 0.5, 0.8, 1.5, 2., 3.7] {
            let back = zoom_at(slider_fraction(zoom));
            assert!((back - zoom).abs() < 1e-5, "{zoom} comes back as {back}");
        }
        assert_eq!(percent(1.), "100%");
        assert_eq!(percent(0.25), "25%");
    }

    #[gpui::test]
    fn the_statistics_are_in_the_active_cells_number_format(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, input) in [
            ("A1", "$1.50"),
            ("A2", "$2.25"),
            ("A3", "$100.00"),
            ("B1", "3/15/2023"),
            ("B2", "3/16/2023"),
            ("B3", "3/25/2023"),
            ("C1", "1.5"),
            ("C2", "x"),
            ("C3", "2"),
            ("D1", "1"),
            ("D2", "2"),
            ("D3", "#N/A"),
            ("E1", "1e308"),
            ("E2", "1e308"),
            ("E3", "1e308"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.run_until_parked();
        let texts = |vcx: &mut gpui::VisualTestContext, from: &str, to: &str| {
            wb.update(vcx, |wb, cx| {
                wb.update(cx, |s| {
                    s.select(from.parse().unwrap(), false);
                    s.select(to.parse().unwrap(), true);
                });
            });
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| wb.stat_texts())
        };
        assert_eq!(
            texts(vcx, "A1", "A3"),
            ["Average: $34.58", "Count: 3", "Sum: $103.75"]
        );
        assert_eq!(
            texts(vcx, "B1", "B3"),
            ["Average: 3/18/2023", "Count: 3", "Sum: 8/23/2269"]
        );
        assert_eq!(
            texts(vcx, "C1", "C3"),
            ["Average: 1.75", "Count: 3", "Sum: 3.5"]
        );
        // With an error among them only the count is left, and with a sum
        // past the largest number.
        assert_eq!(texts(vcx, "D1", "D3"), ["Count: 3"]);
        assert_eq!(texts(vcx, "E1", "E3"), ["Count: 3"]);
        // The active cell's, whatever the others have.
        assert_eq!(texts(vcx, "C1", "A3")[2], "Sum: 135118.25");

        // The menu says which are shown, all of them if asked.
        vcx.update(|window, cx| window.focus(&wb.read(cx).focus.clone(), cx));
        texts(vcx, "A1", "A3");
        for stat in [Stat::NumericalCount, Stat::Min, Stat::Max] {
            vcx.dispatch_action(ToggleStat { stat });
        }
        vcx.run_until_parked();
        let all = [
            "Average: $34.58",
            "Count: 3",
            "Numerical Count: 3",
            "Min: $1.50",
            "Max: $100.00",
            "Sum: $103.75",
        ];
        assert_eq!(wb.read_with(vcx, |wb, _| wb.stat_texts()), all);
        assert_eq!(
            find("Selection Statistics").value.as_deref(),
            Some(all.join(", ").as_str())
        );
    }

    #[gpui::test]
    fn the_status_bars_menu_opens_from_its_controls_by_keys(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| window.focus(&wb.read(cx).focus.clone(), cx));
        vcx.simulate_keystrokes("f6 shift-f10");
        vcx.run_until_parked();
        let on = |name: &str| find(name).toggled == Some(gpui::Toggled::True);
        assert!(on("Average") && on("Count") && on("Sum"));
        assert!(!on("Numerical Count") && !on("Minimum") && !on("Maximum"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let shown = wb.read_with(vcx, |wb, _| wb.stats_shown.clone());
        assert_eq!(shown, [Stat::Count, Stat::Sum]);
    }

    fn find(name: &str) -> Access {
        seen::last_frame_but_previews()
            .into_iter()
            .find(|a| a.label == name)
            .unwrap_or_else(|| panic!("nothing named {name:?}"))
    }

    #[gpui::test]
    fn the_views_and_the_zoom_read_as_what_they_are(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();

        // Normal is the view shown.
        let view = |name: &str| {
            // (The ribbon has a Page Layout tab.)
            seen::last_frame()
                .into_iter()
                .find(|a| a.label == name && a.role == Role::Button)
                .unwrap_or_else(|| panic!("no button named {name:?}"))
        };
        let pressed = |name: &str| view(name).toggled == Some(gpui::Toggled::True);
        assert!(pressed("Normal") && !view("Normal").disabled);
        assert!(!pressed("Page Layout") && !view("Page Layout").disabled);
        assert!(!pressed("Page Break Preview") && !view("Page Break Preview").disabled);
        for name in ["Zoom Out", "Zoom In", "Zoom Level"] {
            let button = find(name);
            assert_eq!(button.role, Role::Button, "{name}");
            assert!(!button.disabled, "{name}");
        }
        let slider = find("Zoom");
        assert_eq!(slider.role, Role::Slider);
        assert_eq!(slider.value.as_deref(), Some("100%"));
        assert_eq!(find("Zoom Level").value.as_deref(), Some("100%"));

        // The slider says the zoom as it changes.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.set_zoom(1.5)));
        vcx.run_until_parked();
        assert_eq!(find("Zoom").value.as_deref(), Some("150%"));
        assert_eq!(find("Zoom Level").value.as_deref(), Some("150%"));
    }
}
