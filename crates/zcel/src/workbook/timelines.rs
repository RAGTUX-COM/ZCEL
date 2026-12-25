//! Timelines in the window: their header, level, periods and scroll bar
//! over the drawing's frame (`drawings.rs` moves and sizes it), the pointer
//! and the keys in them, and their commands. Where the parts are and their
//! colours are `zcel_core`'s (`timeline_look.rs`); what a choice does is the
//! grid's (`state/timelines.rs`). The dialogs are in `timeline_dialogs.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    AnyElement, Context, CursorStyle, Div, ElementId, Keystroke, MenuItem, MouseButton,
    MouseDownEvent, PathBuilder, Pixels, Point, ScrollDelta, Stateful, Window, actions, canvas,
    div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb,
};
use zcel_core::{
    DrawingId, SlicerBox, Timeline, TimelineChoice, TimelineLayout, TimelineLevel, TimelineLook,
    TimelineShown, TimelineSpot, timeline_layout, timeline_look,
};

use super::a11y_shell::{Access, on_expand, on_press};
use super::drawings::{BringToFront, DeleteDrawing, SendToBack};
use super::slicers::{ReportConnections, pressable};
use super::tokens::TokenStyle;
use super::{Drag, Workbook, controls};
use crate::state::{Rect, TimelineFocus, TimelinePart, TimelineStep, TimelineView, mirrored};

actions!(
    zcel,
    [
        InsertTimeline,
        TimelineStyles,
        ClearTimelineFilter,
        ToggleTimelineHeader,
        ToggleTimelineLabel,
        ToggleTimelineScrollbar,
        ToggleTimelineLevel
    ]
);

/// Shows the periods of the selected timeline in years, quarters, months or
/// days.
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = zcel, no_json)]
pub struct SetTimelineLevel {
    pub level: TimelineLevel,
}

/// The sizes of the text: 11, 10 and 9 points, in pixels.
const CAPTION_TEXT: f32 = 44. / 3.;
const LABEL_TEXT: f32 = 40. / 3.;
const SMALL_TEXT: f32 = 12.;
/// The scroll bar's buttons and thumb, on every style.
const BUTTON_BACK: u32 = 0xFF_FF_FF;
const BUTTON_LINE: u32 = 0xC6_C6_C6;
const BUTTON_MARK: u32 = 0x77_77_77;
/// Clear Filter's mark with something to clear and with nothing.
const CLEARS: u32 = 0xC4_2B_1C;
const OFF: u32 = 0xA6_A6_A6;
/// What the menu of the time levels is opened from.
const LEVEL_MENU: &str = "Time Level";
/// The dotted line round what the keyboard is on.
const FOCUS: u32 = 0x44_44_44;
/// A grip at an end of the chosen days.
const GRIP: (f32, f32) = (8., 20.);

/// Periods of a timeline being dragged over, or an end of its choice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TimelineRun {
    pub(super) id: DrawingId,
    /// The days that stay chosen, and those chosen were it let go now.
    held: (f64, f64),
    now: (f64, f64),
    /// Where the timeline's corner is in the window.
    corner: Point<Pixels>,
}

/// A timeline's scroll bar being dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TimelineScroll {
    id: DrawingId,
    /// Where the pointer took hold, and the day then first in view.
    grab: f32,
    first: f64,
}

/// A triangle pointing left, right or down, in the middle of its box.
#[derive(Clone, Copy)]
enum Arrow {
    Back,
    Forward,
    Down,
}

fn triangle(arrow: Arrow, (w, h): (f32, f32), color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let (l, t) = (b.origin.x, b.origin.y);
            let (r, d) = (l + b.size.width, t + b.size.height);
            let (x, y) = (l + b.size.width / 2., t + b.size.height / 2.);
            let corners = match arrow {
                Arrow::Back => [point(r, t), point(r, d), point(l, y)],
                Arrow::Forward => [point(l, t), point(l, d), point(r, y)],
                Arrow::Down => [point(l, t), point(r, t), point(x, d)],
            };
            let mut path = PathBuilder::fill();
            path.move_to(corners[0]);
            path.line_to(corners[1]);
            path.line_to(corners[2]);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .w(px(w))
    .h(px(h))
}

/// `el` where `at` is in the timeline's frame, whose border is a pixel.
fn placed<E: Styled>(el: E, at: &SlicerBox, zoom: f32) -> E {
    el.absolute()
        .left(px((at.x - 1.) * zoom))
        .top(px((at.y - 1.) * zoom))
        .w(px(at.w * zoom))
        .h(px(at.h * zoom))
}

/// Where `at` is in a timeline `width` wide: mirrored on a sheet that runs
/// from right to left, as Excel draws it, its first dates at the right.
fn across(rtl: bool, width: f32, at: &SlicerBox) -> SlicerBox {
    SlicerBox {
        x: mirrored(rtl, width, at.x, at.w),
        ..*at
    }
}

/// The whole name of the period from day `from`, as a screen reader says
/// it: `Feb 2024`.
fn period_name(level: TimelineLevel, from: f64) -> String {
    zcel_core::timeline_days_label(from, level.next(from) - 1.)
}

fn focus_line() -> Div {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_dashed()
        .border_color(rgb(FOCUS))
}

impl Workbook {
    pub(super) fn on_timeline_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertTimeline, window, cx| {
            this.open_insert_timelines(window, cx);
        }))
        .on_action(cx.listener(|this, _: &TimelineStyles, window, cx| {
            this.open_timeline_styles(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ClearTimelineFilter, _, cx| {
            if let Some((id, _)) = this.state.selected_timeline() {
                this.refusable(cx, |s| s.choose_in_timeline(id, None));
            }
        }))
        .on_action(cx.listener(|this, set: &SetTimelineLevel, _, cx| {
            if let Some((id, _)) = this.state.selected_timeline() {
                this.set_timeline_level(id, set.level, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ToggleTimelineHeader, _, cx| {
            this.toggle_timeline_part(TimelinePart::Header, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleTimelineLabel, _, cx| {
            this.toggle_timeline_part(TimelinePart::Label, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleTimelineScrollbar, _, cx| {
            this.toggle_timeline_part(TimelinePart::Bar, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleTimelineLevel, _, cx| {
            this.toggle_timeline_part(TimelinePart::Level, cx);
        }))
    }

    fn toggle_timeline_part(&mut self, part: TimelinePart, cx: &mut Context<Self>) {
        if let Some((id, timeline)) = self.state.selected_timeline() {
            let on = !part.is_shown(&timeline);
            self.update(cx, |s| s.show_timeline_part(id, part, on));
        }
    }

    /// Sets the time level, with what is chosen in view after it.
    fn set_timeline_level(&mut self, id: DrawingId, level: TimelineLevel, cx: &mut Context<Self>) {
        self.update(cx, |s| s.set_timeline_level(id, level));
        self.show_timeline_choice(id);
    }

    /// Scrolls timeline `id` to what is chosen in it.
    fn show_timeline_choice(&mut self, id: DrawingId) {
        if let Some((view, layout)) = self.timeline_laid_out(id, None)
            && let TimelineChoice::Days(from, to) = view.shown.choice
        {
            let first = layout.first_to_show(&view.shown, from, to);
            self.state.scroll_timeline(id, first);
        }
    }

    /// The colours of `timeline`'s style in this workbook's theme.
    pub(super) fn timeline_colors(&self, timeline: &Timeline) -> TimelineLook {
        timeline_look(timeline.style.as_deref(), self.state.book.theme())
    }

    /// Timeline `id` as it stands, laid out at `size` in pixels at 100%.
    fn timeline_laid_out(
        &self,
        id: DrawingId,
        size: Option<(f32, f32)>,
    ) -> Option<(TimelineView, TimelineLayout)> {
        let mut view = self.state.timeline_view(id)?;
        let size = size.or_else(|| self.state.slicer_size(id))?;
        // While the pointer is held, what letting go would choose.
        if let Drag::Timeline(run) = self.drag
            && run.id == id
        {
            view.shown = Rc::new(TimelineShown {
                choice: TimelineChoice::Days(run.now.0, run.now.1),
                label: zcel_core::timeline_days_label(run.now.0, run.now.1),
                ..(*view.shown).clone()
            });
        }
        let layout = timeline_layout(&view.timeline, &view.shown, size, view.first);
        Some((view, layout))
    }

    /// The menu of a timeline, with Excel's names.
    pub(super) fn timeline_menu(&self, timeline: &Arc<Timeline>) -> Vec<MenuItem> {
        let clear = format!("Clear Filter from \u{201c}{}\u{201d}", timeline.caption);
        let remove = format!("Remove \u{201c}{}\u{201d}", timeline.caption);
        vec![
            MenuItem::action("Cut", super::Cut),
            MenuItem::action("Copy", super::Copy),
            MenuItem::action("Paste", super::Paste),
            MenuItem::separator(),
            MenuItem::action(clear, ClearTimelineFilter),
            MenuItem::separator(),
            MenuItem::action("Report Connections\u{2026}", ReportConnections),
            MenuItem::action(remove, DeleteDrawing),
            MenuItem::separator(),
            MenuItem::action("Bring to Front", BringToFront),
            MenuItem::action("Send to Back", SendToBack),
            MenuItem::separator(),
            MenuItem::action(
                "Size and Properties\u{2026}",
                super::format_pane::FormatObjectOn {
                    page: crate::state::format_object::FormatPage::Size,
                },
            ),
        ]
    }

    /// The menu of the time levels, the one shown ticked.
    fn level_menu(timeline: &Timeline) -> Vec<MenuItem> {
        TimelineLevel::ALL
            .into_iter()
            .map(|level| {
                MenuItem::action(level.name(), SetTimelineLevel { level })
                    .checked(level == timeline.level)
            })
            .collect()
    }

    /// The inside of timeline `id`, `rect` large on screen.
    pub(super) fn timeline_element(
        &mut self,
        id: DrawingId,
        rect: Rect,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let zoom = self.state.zoom();
        let size = (rect.w / zoom, rect.h / zoom);
        let (view, layout) = self.timeline_laid_out(id, Some(size))?;
        let rtl = self.state.right_to_left();
        let look = self.timeline_colors(&view.timeline);
        let family = super::styling::shown_name(&self.state.book.theme().fonts.minor);
        // Where the timeline is in the window, for the listeners below.
        let corner: Rc<Cell<Point<Pixels>>> = Rc::default();
        let place = {
            let corner = corner.clone();
            let selected = self
                .state
                .selected_timeline()
                .is_some_and(|(at, _)| at == id);
            let kept = selected.then(|| self.drawings.timeline_at.clone());
            canvas(
                move |b, _, _| {
                    corner.set(b.origin);
                    if let Some(kept) = kept {
                        kept.set(b.origin);
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        };
        let header = self.timeline_header(id, &view, &layout, &look, size.0, zoom, cx);
        let label = layout.label.map(|at| {
            Access::new(Role::Label, view.shown.label.clone())
                .apply(placed(div().id("label"), &across(rtl, size.0, &at), zoom))
                .flex()
                .items_center()
                .text_size(px(LABEL_TEXT * zoom))
                .text_color(rgb(look.label))
                .when(rtl, |d| d.text_right())
                .child(div().w_full().truncate().child(view.shown.label.clone()))
        });
        let level = self.timeline_level(id, &view, &layout, &look, &corner, size.0, zoom, cx);
        let periods = self.timeline_periods(id, &view, &layout, &look, &corner, size.0, zoom, cx);
        let bar = Self::timeline_bar(id, &view, &layout, &look, (rtl, size.0), zoom, cx);
        let shown = view.shown.clone();
        let (first, day) = (layout.first, layout.day * zoom);
        let last = layout.last_first;
        // Later dates are to the left on a sheet from right to left.
        let way = if rtl { -1. } else { 1. };
        // The frame round it is the group a screen reader hears it as.
        Some(
            div()
                .id(("timeline", id.0 as usize))
                .size_full()
                .relative()
                .overflow_hidden()
                .bg(rgb(look.back))
                .border_1()
                .border_color(rgb(look.border))
                .font_family(family)
                .when(last > shown.bounds.0, |d| {
                    d.on_scroll(cx.listener(move |this, e: &gpui::ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let by = match e.delta {
                            ScrollDelta::Lines(l) => -(way * l.x + l.y) * 20.,
                            ScrollDelta::Pixels(p) => -(way * f32::from(p.x) + f32::from(p.y)),
                        };
                        let days = f64::from(by / day);
                        let days = if days < 0. { days.floor() } else { days.ceil() };
                        let to = (first + days).clamp(shown.bounds.0, last);
                        this.state.scroll_timeline(id, to);
                        cx.notify();
                    }))
                })
                .child(place)
                .children(header)
                .children(label)
                .children(level)
                .children(periods)
                .children(bar)
                .into_any_element(),
        )
    }

    /// The caption with Clear Filter beside it, and the line under them.
    #[allow(clippy::too_many_arguments)]
    fn timeline_header(
        &self,
        id: DrawingId,
        view: &TimelineView,
        layout: &TimelineLayout,
        look: &TimelineLook,
        width: f32,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (caption, clear) = layout.header?;
        let rtl = self.state.right_to_left();
        let clear = across(rtl, width, &clear);
        let caption_el = placed(div(), &across(rtl, width, &caption), zoom)
            .when(rtl, |d| d.text_right())
            .flex()
            .items_center()
            .font_weight(gpui::FontWeight::BOLD)
            .text_size(px(CAPTION_TEXT * zoom))
            .text_color(rgb(look.header_text))
            .child(
                div()
                    .w_full()
                    .truncate()
                    .child(view.timeline.caption.clone()),
            );
        let line = div()
            .absolute()
            .left(px((caption.x - 1.) * zoom))
            .right(px((caption.x - 1.) * zoom))
            .top(px((layout.header_line - 1.) * zoom))
            .h(px(1.))
            .bg(rgb(look.header_line));
        let filtered = view.filtered();
        let focused = view.focus == Some(TimelineFocus::Clear);
        let button = Access::new(Role::Button, "Clear Filter")
            .disabled(!filtered)
            .shortcut(Some("Alt+C"))
            .current(focused)
            .apply(placed(
                div().id(ElementId::NamedInteger(
                    "timeline-clear".into(),
                    id.0.into(),
                )),
                &clear,
                zoom,
            ))
            .flex()
            .items_center()
            .justify_center()
            .when(filtered, |d| d.hover(|d| d.bg(rgb(look.other))))
            .children(controls::icon("filter_dismiss", false).map(|icon| {
                icon.size(px(16. * zoom))
                    .text_color(rgb(if filtered { CLEARS } else { OFF }))
            }))
            .when(focused, |d| d.child(focus_line()));
        let button = pressable(button, cx, move |this, cx| {
            this.refusable(cx, |s| s.choose_in_timeline(id, None));
        });
        Some(
            div()
                .child(caption_el)
                .child(line)
                .child(controls::tooltip(button, "Clear Filter (Alt+C)")),
        )
    }

    /// The time level with the arrow that opens its menu.
    #[allow(clippy::too_many_arguments)]
    fn timeline_level(
        &self,
        id: DrawingId,
        view: &TimelineView,
        layout: &TimelineLayout,
        look: &TimelineLook,
        corner: &Rc<Cell<Point<Pixels>>>,
        width: f32,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let at = layout.level?;
        let rtl = self.state.right_to_left();
        let focused = view.focus == Some(TimelineFocus::Level);
        let selected = self.state.selected_timeline().map(|(at, _)| at);
        let open_now = selected == Some(id) && self.menu_of(LEVEL_MENU);
        let el = Access::new(Role::ComboBox, "Time Level")
            .value(view.timeline.level.name())
            .popup(HasPopup::Menu)
            .expanded(open_now)
            .current(focused)
            .apply(placed(div().id("level"), &across(rtl, width, &at), zoom))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(7. * zoom))
            .map(|d| match rtl {
                true => d.flex_row_reverse().justify_start().pl(px(4. * zoom)),
                false => d.pr(px(4. * zoom)),
            })
            .text_size(px(SMALL_TEXT * zoom))
            .text_color(rgb(look.level))
            .cursor_pointer()
            .child(view.timeline.level.name())
            .child(triangle(Arrow::Down, (7. * zoom, 4. * zoom), OFF))
            .when(focused, |d| d.child(focus_line()));
        let under = corner.clone();
        let open = move |this: &mut Self, cx: &mut Context<Self>| {
            if open_now {
                return this.close_menu(cx);
            }
            this.open_timeline_levels(id, under.get(), cx);
        };
        let by_reader = open.clone();
        let el = on_expand(
            el,
            open_now,
            cx,
            Rc::new(move |this, _, cx| by_reader(this, cx)),
        );
        Some(controls::tooltip(
            el.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if this.is_modal() {
                        return;
                    }
                    window.focus(&this.focus, cx);
                    open(this, cx);
                }),
            ),
            "Time Level",
        ))
    }

    /// Opens the menu of the time levels under where they are said, the
    /// timeline's corner being at `corner`.
    fn open_timeline_levels(
        &mut self,
        id: DrawingId,
        corner: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some((view, layout)) = self.timeline_laid_out(id, None) else {
            return;
        };
        let (Some(at), Some((width, _))) = (layout.level, self.state.slicer_size(id)) else {
            return;
        };
        let zoom = self.state.zoom();
        self.update(cx, |s| s.select_drawing(Some(id)));
        let under = point(
            corner.x + px(mirrored(self.state.right_to_left(), width, at.x, at.w) * zoom),
            corner.y + px((at.y + at.h) * zoom),
        );
        self.open_menu_from(LEVEL_MENU, Self::level_menu(&view.timeline), under, cx);
    }

    /// The labels and the blocks of the periods in view, cut off at its
    /// edges, and the ends of what is chosen.
    #[allow(clippy::too_many_arguments)]
    fn timeline_periods(
        &self,
        id: DrawingId,
        view: &TimelineView,
        layout: &TimelineLayout,
        look: &TimelineLook,
        corner: &Rc<Cell<Point<Pixels>>>,
        width: f32,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> [Div; 2] {
        let area = layout.view;
        let rtl = self.state.right_to_left();
        let left = move |x: f32, w: f32| px(mirrored(rtl, area.w, x - area.x, w) * zoom);
        let label = |x: f32, middle: f32, text: String| {
            // It starts at `x`, which mirrored is its right.
            let at = px((x - area.x) * zoom);
            div()
                .absolute()
                .map(|d| if rtl { d.right(at) } else { d.left(at) })
                .top(px((middle - layout.upper_y) * zoom))
                .h(px(16. * zoom))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(text)
        };
        let upper = layout.upper.iter().cloned();
        let upper = upper.map(|(x, text)| label(x, layout.upper_y, text));
        let lower = layout.blocks.iter();
        let lower = lower.map(|b| label(b.label_x, layout.lower_y, b.label.clone()));
        let labels = div()
            .absolute()
            .left(px((mirrored(rtl, width, area.x, area.w) - 1.) * zoom))
            .top(px((layout.upper_y - 9.) * zoom))
            .w(px(area.w * zoom))
            .h(px((layout.lower_y - layout.upper_y + 16.) * zoom))
            .overflow_hidden()
            .text_size(px(SMALL_TEXT * zoom))
            .text_color(rgb(look.periods))
            .children(upper)
            .children(lower);

        let level = view.timeline.level;
        let shown = view.shown.clone();
        let choice = shown.choice;
        let is_chosen = move |from: f64, to: f64| match choice {
            TimelineChoice::All => true,
            TimelineChoice::Days(a, b) => a < to && b >= from,
            TimelineChoice::Other => false,
        };
        let held = matches!(self.drag, Drag::Timeline(run) if run.id == id);
        let on = match view.focus {
            Some(TimelineFocus::Period(day)) => Some(day as f64),
            _ => None,
        };
        let blocks = layout.blocks.iter().map(|b| {
            let name = period_name(level, b.from);
            let days = (b.from, b.to - 1.);
            let el = Access::new(Role::Button, name)
                .toggled(is_chosen(b.from, b.to))
                .current(on == Some(b.from))
                .apply(div().id(("period", b.from as usize)))
                .absolute()
                .left(left(b.place.x, b.place.w))
                .top_0()
                .w(px(b.place.w * zoom))
                .h_full()
                .bg(rgb(look.other));
            on_press(
                el,
                cx,
                Rc::new(move |this: &mut Self, _, cx| {
                    this.refusable(cx, |s| s.choose_in_timeline(id, Some(days)));
                }),
            )
        });
        let blocks: Vec<_> = blocks.collect();
        let shade = linear_gradient(
            180.,
            linear_color_stop(rgb(look.chosen.0), 0.),
            linear_color_stop(rgb(look.chosen.1), 1.),
        );
        let part = |b: &SlicerBox| {
            div()
                .absolute()
                .left(left(b.x, b.w))
                .top_0()
                .w(px(b.w * zoom))
                .h_full()
        };
        let chosen = layout.chosen.iter().map(|b| part(b).bg(shade));
        let gaps = layout.chosen_gaps.iter();
        let gaps = gaps.map(|b| part(b).bg(rgb(look.chosen_gap)));
        // The keyboard's, and while the pointer is held, that of what
        // letting go chooses.
        let focused = layout.blocks.iter().find(|b| on == Some(b.from));
        let around = (held || focused.is_some()).then(|| {
            let ends = match focused {
                Some(b) if !held => Some((&b.place, &b.place)),
                _ => layout.chosen.first().zip(layout.chosen.last()),
            };
            let (from, to) = ends.map_or((area.x, area.x + area.w), |(a, b)| (a.x, b.x + b.w));
            div()
                .absolute()
                .left(left(from, to - from))
                .top_0()
                .w(px((to - from) * zoom))
                .h_full()
                .border_1()
                .border_dashed()
                .border_color(rgb(FOCUS))
        });
        let grips = layout.ends(&shown).into_iter().map(|(last, x)| {
            div()
                .id(("end", usize::from(last)))
                .absolute()
                .left(left(x - GRIP.0 / 2., GRIP.0))
                .top(px((area.h - GRIP.1) / 2. * zoom))
                .w(px(GRIP.0 * zoom))
                .h(px(GRIP.1 * zoom))
                .cursor(CursorStyle::ResizeLeftRight)
                .radius_small_at(zoom)
                .border_1()
                .border_color(gpui::transparent_black())
                .hover(|d| d.bg(rgb(BUTTON_BACK)).border_color(rgb(BUTTON_MARK)))
        });
        let grips: Vec<_> = grips.collect();
        let corner = corner.clone();
        let laid = layout.clone();
        let chosen_name = shown.label.clone();
        let bar = Access::new(Role::Group, "Periods")
            .value(chosen_name)
            .apply(placed(
                div().id("periods"),
                &across(rtl, width, &area),
                zoom,
            ))
            .cursor_pointer()
            .children(blocks)
            .children(chosen)
            .children(gaps)
            .children(around)
            .children(grips)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if this.is_modal() {
                        return;
                    }
                    window.focus(&this.focus, cx);
                    this.close_menu(cx);
                    this.state.leave_timeline();
                    // As a click in Excel does, it selects the timeline.
                    this.state.select_drawing(Some(id));
                    let corner = corner.get();
                    let x = f32::from(event.position.x - corner.x) / zoom;
                    let x = mirrored(rtl, width, x, 0.);
                    let y = f32::from(event.position.y - corner.y) / zoom;
                    let run = match (laid.spot_at(&shown, x, y), shown.choice) {
                        (Some(TimelineSpot::End { last }), TimelineChoice::Days(a, b)) => {
                            // The other end's period stays chosen.
                            let held = match last {
                                true => (a, (level.next(a) - 1.).min(b)),
                                false => (level.start(b).max(a), b),
                            };
                            Some((held, (a, b)))
                        }
                        (Some(TimelineSpot::Period(a, b)), choice) => match choice {
                            TimelineChoice::Days(from, to) if event.modifiers.shift => {
                                Some(((from, to), (from.min(a), to.max(b))))
                            }
                            _ => Some(((a, b), (a, b))),
                        },
                        _ => None,
                    };
                    if let Some((held, now)) = run {
                        this.drag = Drag::Timeline(TimelineRun {
                            id,
                            held,
                            now,
                            corner,
                        });
                    }
                    cx.notify();
                }),
            );
        [labels, div().child(bar)]
    }

    /// The buttons that scroll a period, and the scroll bar between them: a
    /// press beside its thumb goes a page that way, and the thumb is
    /// dragged.
    fn timeline_bar(
        id: DrawingId,
        view: &TimelineView,
        layout: &TimelineLayout,
        look: &TimelineLook,
        (rtl, width): (bool, f32),
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let level = view.timeline.level;
        let moves = layout.last_first > view.shown.bounds.0;
        let button = |forward: bool, cx: &mut Context<Self>| {
            let at = match forward {
                true => across(rtl, width, &layout.forward),
                false => across(rtl, width, &layout.back),
            };
            let (name, arrow) = match forward != rtl {
                true => ("Scroll Right", Arrow::Forward),
                false => ("Scroll Left", Arrow::Back),
            };
            let to = layout.stepped(&view.shown, level, forward);
            let el = Access::new(Role::Button, name)
                .disabled(to == layout.first)
                .apply(placed(div().id(name), &at, zoom))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(BUTTON_BACK))
                .border_1()
                .border_color(rgb(BUTTON_LINE))
                .hover(|d| d.border_color(rgb(BUTTON_MARK)))
                .child(triangle(arrow, (5. * zoom, 9. * zoom), BUTTON_MARK));
            pressable(el, cx, move |this, cx| {
                this.state.scroll_timeline(id, to);
                cx.notify();
            })
            .into_any_element()
        };
        let mut out = vec![button(false, cx), button(true, cx)];
        let Some(bar) = layout.bar else {
            return out;
        };
        let inside = |b: &SlicerBox| {
            div()
                .absolute()
                .left(px(mirrored(rtl, bar.track.w, b.x - bar.track.x, b.w) * zoom))
                .top(px((b.y - bar.track.y) * zoom))
                .w(px(b.w * zoom))
                .h(px(b.h * zoom))
        };
        let first = layout.first;
        let thumb = bar.thumb.map(|at| {
            inside(&at)
                .id("thumb")
                .bg(rgb(BUTTON_BACK))
                .border_1()
                .border_color(rgb(BUTTON_LINE))
                .hover(|d| d.border_color(rgb(BUTTON_MARK)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if !this.is_modal() {
                            this.drag = Drag::TimelineScroll(TimelineScroll {
                                id,
                                grab: event.position.x.into(),
                                first,
                            });
                        }
                    }),
                )
        });
        // Where the bar starts in the window, for a press beside the thumb.
        let left: Rc<Cell<Pixels>> = Rc::default();
        let seen = left.clone();
        let thumb_x = bar.thumb.map_or(0., |t| {
            mirrored(rtl, bar.track.w, t.x - bar.track.x, t.w) * zoom
        });
        let (back, forward) = (
            layout.paged(&view.shown, false),
            layout.paged(&view.shown, true),
        );
        out.push(
            Access::new(Role::ScrollBar, "Dates")
                .value(period_name(level, level.start(first)))
                .apply(placed(
                    div().id("bar"),
                    &across(rtl, width, &bar.track),
                    zoom,
                ))
                .children(bar.band.map(|b| inside(&b).bg(rgb(look.band))))
                .when(moves, |d| {
                    d.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if this.is_modal() {
                                return;
                            }
                            let before = f32::from(event.position.x - left.get()) < thumb_x;
                            let to = if before != rtl { back } else { forward };
                            this.state.scroll_timeline(id, to);
                            cx.notify();
                        }),
                    )
                })
                .child(
                    canvas(move |b, _, _| seen.set(b.origin.x), |_, (), _, _| {})
                        .absolute()
                        .size_full(),
                )
                .children(thumb)
                .into_any_element(),
        );
        out
    }

    /// Follows the pointer with the days, or the scroll bar, being dragged
    /// in a timeline. Says whether one is.
    pub(super) fn drag_timeline(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let zoom = self.state.zoom();
        match self.drag {
            Drag::Timeline(run) => {
                let Some((view, layout)) = self.timeline_laid_out(run.id, None) else {
                    return true;
                };
                let x = f32::from(position.x - run.corner.x) / zoom;
                let width = self.state.slicer_size(run.id).map_or(0., |s| s.0);
                let x = mirrored(self.state.right_to_left(), width, x, 0.);
                let (from, to) = layout.period_near(&view.shown, view.timeline.level, x);
                let now = (run.held.0.min(from), run.held.1.max(to));
                // Past an edge the days there come into view.
                let area = layout.view;
                if x < area.x || x > area.x + area.w {
                    let first = layout.first_to_show(&view.shown, from, to);
                    self.state.scroll_timeline(run.id, first);
                    cx.notify();
                }
                if now != run.now {
                    self.drag = Drag::Timeline(TimelineRun { now, ..run });
                    cx.notify();
                }
                true
            }
            Drag::TimelineScroll(s) => {
                if let Some((view, layout)) = self.timeline_laid_out(s.id, None) {
                    let by = (f32::from(position.x) - s.grab) / zoom;
                    let by = if self.state.right_to_left() { -by } else { by };
                    let to = layout.first_after_pull(&view.shown, s.first, by);
                    self.state.scroll_timeline(s.id, to);
                    cx.notify();
                }
                true
            }
            _ => false,
        }
    }

    /// The pointer let go of a run of a timeline's days: they are chosen.
    pub(super) fn drop_timeline_run(&mut self, run: TimelineRun, cx: &mut Context<Self>) {
        self.refusable(cx, |s| s.choose_in_timeline(run.id, Some(run.now)));
    }

    /// A key while a timeline is selected and the grid has the keyboard:
    /// Alt+C clears its filter and Tab goes into it, to its parts in turn
    /// and on to the next drawing. On a period the arrows, Home, End and the
    /// page keys move and Enter and Space choose; elsewhere the arrows move
    /// the timeline. All as in Excel, but for Shift with an arrow. Says
    /// whether the timeline took it.
    pub(super) fn timeline_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_modal() || !self.focus.is_focused(window) || self.state.editor().is_some() {
            return false;
        }
        let Some((id, _)) = self.state.selected_timeline() else {
            return false;
        };
        let m = keystroke.modifiers;
        let control = m.control || m.platform;
        let key = keystroke.key.as_str();
        if m.alt {
            if key != "c" || control || m.shift {
                return false;
            }
            self.refusable(cx, |s| s.choose_in_timeline(id, None));
            return true;
        }
        if key == "tab" && !control {
            let first = self.timeline_laid_out(id, None).map(|(_, l)| l.first);
            let mut stays = false;
            self.update(cx, |s| stays = s.timeline_tab(m.shift, first.unwrap_or(0.)));
            self.show_timeline_focus(id);
            return stays;
        }
        let Some((_, focus)) = self.state.timeline_focus() else {
            // Enter does nothing to a timeline that is only selected.
            return key == "enter" && !control && !m.shift;
        };
        let step = match key {
            "left" | "right" if (key == "right") == self.state.right_to_left() => {
                Some(TimelineStep::Back)
            }
            "left" | "right" => Some(TimelineStep::On),
            "home" => Some(TimelineStep::First),
            "end" => Some(TimelineStep::Last),
            "pageup" => Some(TimelineStep::PageBack),
            "pagedown" => Some(TimelineStep::PageOn),
            _ => None,
        };
        match (key, focus) {
            ("left" | "right", TimelineFocus::Period(_)) if m.shift && !control => {
                let on = step == Some(TimelineStep::On);
                self.refusable(cx, |s| s.extend_in_timeline(on));
            }
            (_, TimelineFocus::Period(_)) if step.is_some() && !control => {
                let page = self
                    .timeline_laid_out(id, None)
                    .map_or(1, |(view, layout)| {
                        let fit = f64::from(layout.view.w / layout.day);
                        let mut periods = 0;
                        let mut at = layout.first;
                        // Whole ones, and one at the least.
                        while view.timeline.level.next(at) <= layout.first + fit {
                            at = view.timeline.level.next(at);
                            periods += 1;
                        }
                        periods.max(1)
                    });
                if let Some(step) = step {
                    self.update(cx, |s| s.move_in_timeline(step, page));
                }
            }
            ("up" | "down", TimelineFocus::Period(_)) if !control => {}
            ("enter" | "space", TimelineFocus::Clear) => {
                self.refusable(cx, |s| s.choose_in_timeline(id, None));
            }
            ("enter" | "space", TimelineFocus::Level) => {
                let corner = self.drawings.timeline_at.get();
                self.open_timeline_levels(id, corner, cx);
            }
            ("enter" | "space", TimelineFocus::Period(_)) => {
                self.refusable(cx, |s| s.choose_period_in_focus());
            }
            // Escape leaves the timeline for the cells.
            ("escape", _) => {
                self.update(cx, |s| s.leave_timeline());
                return false;
            }
            _ => return false,
        }
        self.show_timeline_focus(id);
        true
    }

    /// Scrolls timeline `id` so that the period the keyboard is on is in
    /// view.
    fn show_timeline_focus(&mut self, id: DrawingId) {
        if let Some((view, layout)) = self.timeline_laid_out(id, None)
            && let Some(TimelineFocus::Period(day)) = view.focus
        {
            let (from, to) = view.period(day as f64);
            let first = layout.first_to_show(&view.shown, from, to);
            if first != layout.first {
                self.state.scroll_timeline(id, first);
            }
        }
    }

    /// Timeline style `name` as a small timeline: its header line, periods
    /// chosen and not, and the band along the scroll bar.
    pub(super) fn timeline_style_swatch(&self, name: &str, (w, h): (f32, f32)) -> Div {
        let look = timeline_look(Some(name), self.state.book.theme());
        let line = |width: f32, color: u32| div().h(px(2.)).w(px(w * width)).bg(rgb(color));
        let shade = linear_gradient(
            180.,
            linear_color_stop(rgb(look.chosen.0), 0.),
            linear_color_stop(rgb(look.chosen.1), 1.),
        );
        let blocks = (0..4).map(|n| {
            let block = div().flex_1().h_full();
            match n {
                1 | 2 => block.bg(shade),
                _ => block.bg(rgb(look.other)),
            }
        });
        div()
            .w(px(w))
            .h(px(h))
            .p(px(4.))
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(look.back))
            .border_1()
            .border_color(rgb(look.border))
            .child(line(0.4, look.header_text))
            .child(div().w_full().h(px(1.)).bg(rgb(look.header_line)))
            .child(line(0.5, look.label))
            .child(
                div()
                    .w_full()
                    .h(px(h * 0.25))
                    .flex()
                    .gap(px(1.))
                    .children(blocks),
            )
            .child(line(0.6, look.band))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, Toggled, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::slicers::TypeInSlicerBox;
    use crate::workbook::{Copy, Cut, Paste, key_bindings};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A window with a PivotTable of dated amounts, and the timeline of them
    /// made through its dialog.
    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext, DrawingId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("C1", "When"),
            ("A2", "North"),
            ("B2", "1"),
            ("C2", "2024-01-15"),
            ("A3", "South"),
            ("B3", "2"),
            ("C3", "2024-02-20"),
            ("A4", "East"),
            ("B4", "4"),
            ("C4", "2025-11-02"),
        ] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at("A1"), false);
                s.insert_pivot_table().unwrap();
                s.select(at("A4"), false);
            });
        });
        vcx.dispatch_action(InsertTimeline);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let choices = wb.state.timeline_choices().unwrap();
            assert_eq!(choices, ["When"], "only the dates are offered");
        });
        vcx.simulate_keystrokes("tab space enter");
        vcx.run_until_parked();
        let id = wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            wb.state.selected_timeline().unwrap().0
        });
        // From the start of the dates.
        wb.update(vcx, |wb, cx| {
            wb.state.scroll_timeline(id, 0.);
            cx.notify();
        });
        vcx.run_until_parked();
        (wb, vcx, id)
    }

    fn said(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, id: DrawingId) -> String {
        wb.read_with(vcx, |wb, _| {
            wb.state.timeline_view(id).unwrap().shown.label.clone()
        })
    }

    /// The periods a screen reader hears as chosen.
    fn heard() -> Vec<String> {
        let all = seen::last_frame();
        let on = all.iter().filter(|a| {
            a.role == Role::Button && a.toggled == Some(Toggled::True) && a.label.contains(" 20")
        });
        on.map(|a| a.label.to_string()).collect()
    }

    /// The middle of the period in place `at` of those in view.
    fn middle(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        id: DrawingId,
        at: usize,
    ) -> Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let (_, layout) = wb.timeline_laid_out(id, None).unwrap();
            let b = layout.blocks[at].place;
            let corner = wb.drawings.timeline_at.get();
            let width = wb.state.slicer_size(id).unwrap().0;
            let x = mirrored(wb.state.right_to_left(), width, b.x, b.w);
            point(corner.x + px(x + b.w / 2.), corner.y + px(b.y + b.h / 2.))
        })
    }

    #[gpui::test]
    fn periods_are_clicked_and_dragged_over_and_heard(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        assert_eq!(said(&wb, vcx, id), "All Periods");
        let feb = middle(&wb, vcx, id, 1);
        vcx.simulate_click(feb, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(heard(), ["Feb 2024"]);
        let apr = middle(&wb, vcx, id, 3);
        vcx.simulate_mouse_down(feb, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(apr, Some(MouseButton::Left), Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(heard(), ["Feb 2024", "Mar 2024", "Apr 2024"], "while held");
        assert_eq!(said(&wb, vcx, id), "Feb 2024");
        vcx.simulate_mouse_up(apr, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Feb - Apr 2024");
        // The end is pulled back a period.
        let end = wb.read_with(vcx, |wb, _| {
            let (view, layout) = wb.timeline_laid_out(id, None).unwrap();
            let x = layout.ends(&view.shown)[1].1;
            wb.drawings.timeline_at.get().x + px(x)
        });
        let end = point(end, apr.y);
        let mar = middle(&wb, vcx, id, 2);
        vcx.simulate_mouse_down(end, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(mar, Some(MouseButton::Left), Modifiers::none());
        vcx.simulate_mouse_up(mar, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Feb - Mar 2024");
    }

    #[gpui::test]
    fn on_a_sheet_from_right_to_left_a_timeline_is_mirrored(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.toggle_right_to_left());
            wb.state.select_drawing(Some(id));
            wb.state.scroll_timeline(id, 0.);
            cx.notify();
        });
        vcx.run_until_parked();
        let (feb, apr) = (middle(&wb, vcx, id, 1), middle(&wb, vcx, id, 3));
        assert!(feb.x > apr.x, "the first dates are at the right");
        vcx.simulate_mouse_down(feb, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(apr, Some(MouseButton::Left), Modifiers::none());
        vcx.simulate_mouse_up(apr, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Feb - Apr 2024");
        vcx.simulate_keystrokes("tab tab tab left enter");
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Feb 2024");
    }

    #[gpui::test]
    fn the_keys_and_the_level_menu_work_without_the_pointer(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        vcx.simulate_keystrokes("enter tab tab tab");
        vcx.run_until_parked();
        let current = || {
            let all = seen::last_frame();
            let current = all.iter().find(|a| a.role == Role::Button && a.current);
            current.map(|a| a.label.to_string())
        };
        assert_eq!(current().as_deref(), Some("Jan 2024"));
        vcx.simulate_keystrokes("right");
        vcx.run_until_parked();
        assert_eq!(current().as_deref(), Some("Feb 2024"));
        assert_eq!(said(&wb, vcx, id), "All Periods", "the arrows only move");
        vcx.simulate_keystrokes("left enter");
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Jan 2024");
        vcx.simulate_keystrokes("shift-right shift-right");
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Q1 2024");
        vcx.simulate_keystrokes("end space");
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "Dec 2025");
        assert_eq!(current().as_deref(), Some("Dec 2025"), "it is scrolled to");
        vcx.simulate_keystrokes("alt-c");
        vcx.run_until_parked();
        assert_eq!(said(&wb, vcx, id), "All Periods");
        vcx.simulate_keystrokes("shift-tab enter");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("up enter");
        vcx.run_until_parked();
        let level = |wb: &Workbook| wb.state.timeline_view(id).unwrap().timeline.level;
        wb.read_with(vcx, |wb, _| assert_eq!(level(wb), TimelineLevel::Days));
        vcx.dispatch_action(SetTimelineLevel {
            level: TimelineLevel::Years,
        });
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| level(wb)), TimelineLevel::Years);
        vcx.simulate_keystrokes("escape");
        wb.update(vcx, |wb, _| {
            assert!(wb.state.selected_drawing().is_none());
            wb.state.select_drawing(Some(id));
        });
        vcx.simulate_keystrokes("delete");
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.book.timelines().count()),
            0
        );
    }

    #[gpui::test]
    fn it_is_cut_copied_and_pasted_as_a_drawing(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        let feb = middle(&wb, vcx, id, 1);
        vcx.simulate_click(feb, Modifiers::none());
        vcx.dispatch_action(Copy);
        vcx.run_until_parked();
        let item = vcx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        assert!(
            matches!(item.entries()[0], gpui::ClipboardEntry::Image(_)),
            "other programs get a picture of it"
        );
        vcx.dispatch_action(Paste);
        vcx.run_until_parked();
        let count = |wb: &Workbook| wb.state.book.timelines().count();
        assert_eq!(wb.read_with(vcx, |wb, _| count(wb)), 2);
        wb.update(vcx, |wb, _| {
            wb.state.undo();
            wb.state.select_drawing(Some(id));
        });
        vcx.dispatch_action(Cut);
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| count(wb)), 0);
        vcx.dispatch_action(Paste);
        vcx.run_until_parked();
        let id = wb.read_with(vcx, |wb, _| wb.state.selected_timeline().unwrap().0);
        assert_eq!(said(&wb, vcx, id), "Feb 2024");
    }

    #[gpui::test]
    fn the_tab_names_sizes_and_shows_its_parts(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        vcx.dispatch_action(TypeInSlicerBox {
            id: "timeline.timeline.timeline_caption",
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("ctrl-a");
        vcx.simulate_input("Sold on");
        vcx.simulate_keystrokes("enter");
        vcx.dispatch_action(ToggleTimelineScrollbar);
        vcx.dispatch_action(TimelineStyles);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            wb.pick_timeline_style(7, cx);
            wb.close_data_dialog(window, cx);
        });
        wb.read_with(vcx, |wb, _| {
            let t = wb.state.timeline_view(id).unwrap().timeline;
            assert_eq!(t.caption, "Sold on");
            assert!(!t.show_bar);
            assert_eq!(t.style.as_deref(), Some("TimeSlicerStyleDark2"));
        });
        vcx.dispatch_action(ReportConnections);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_some()));
    }
}
