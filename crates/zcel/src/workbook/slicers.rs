//! Slicers in the window: their header, buttons and scroll bar over the
//! drawing's frame (`drawings.rs` moves and sizes it), the pointer and
//! the keys in them, and their commands. Where the parts are and their
//! colours are `zcel_core`'s (`slicer_look.rs`); what a click does is the
//! grid's (`state/slicers.rs`). The dialogs are in `slicer_dialogs.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, ElementId, Keystroke, MenuItem, MouseButton, MouseDownEvent, Pixels,
    Point, ScrollDelta, Stateful, Window, actions, canvas, div, linear_color_stop, linear_gradient,
    prelude::*, px, rgb,
};
use zcel_core::{
    Direction, DrawingId, Slicer, SlicerButtonLook, SlicerLayout, SlicerLook, slicer_layout,
    slicer_look,
};

use super::a11y_shell::{Access, on_press};
use super::drawings::{BringToFront, DeleteDrawing, SendToBack};
use super::tokens::TokenStyle;
use super::{Drag, Workbook, controls};
use crate::state::{Rect, SlicerKeys, SlicerSpot, SlicerView, mirrored};

actions!(
    zcel,
    [
        InsertSlicer,
        SlicerSettingsDialog,
        ReportConnections,
        FilterConnections,
        SlicerStyles,
        ClearSlicerFilter,
        SlicerMultiSelect
    ]
);

/// Starts typing in the box `id` of the Slicer tab: what the command
/// search runs for it, as a click in the box does.
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = zcel, no_json)]
pub struct TypeInSlicerBox {
    pub id: &'static str,
}

/// The size of the text on a slicer: 11 points, in pixels.
const TEXT: f32 = 44. / 3.;
const TEXT_INSET: f32 = 9.;
/// The colour of the scroll bar's track and thumb, on every style.
const TRACK: u32 = 0xF0_F0_F0;
const THUMB: u32 = 0xB9_B9_B9;
/// Clear Filter's mark while nothing is filtered, and Multi-Select's.
const OFF: u32 = 0xA6_A6_A6;
const ON: u32 = 0x44_44_44;

/// What Alt+C and Alt+S are told as.
const CLEAR_KEYS: &str = "Alt+C";
const MULTI_KEYS: &str = "Alt+S";

/// A run of a slicer's items being dragged over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SlicerRun {
    pub(super) id: DrawingId,
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) keys: SlicerKeys,
    /// Where the slicer's corner is in the window.
    corner: Point<Pixels>,
}

/// A slicer's scroll bar being dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SlicerScroll {
    id: DrawingId,
    /// Where the pointer took hold, and the row then first in view.
    grab: f32,
    row: usize,
    /// How many pixels of the window a row is.
    per_row: f32,
}

fn gradient(look: &SlicerButtonLook) -> gpui::Background {
    linear_gradient(
        180.,
        linear_color_stop(rgb(look.fill.0), 0.),
        linear_color_stop(rgb(look.fill.1), 1.),
    )
}

/// The mark of the Multi-Select button: a list with ticks.
fn multi_mark(zoom: f32) -> impl IntoElement {
    let row = move || {
        div()
            .flex()
            .items_center()
            .gap(px(2. * zoom))
            .child(div().size(px(3. * zoom)).bg(rgb(ON)))
            .child(div().w(px(8. * zoom)).h(px(1.5 * zoom)).bg(rgb(ON)))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(2.5 * zoom))
        .child(row())
        .child(row())
        .child(row())
}

impl Workbook {
    pub(super) fn on_slicer_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertSlicer, window, cx| {
            this.open_insert_slicers(window, cx);
        }))
        .on_action(cx.listener(|this, _: &SlicerSettingsDialog, window, cx| {
            this.open_slicer_settings(window, cx);
        }))
        .on_action(cx.listener(|this, on: &TypeInSlicerBox, window, cx| {
            this.type_in_slicer_box(on.id, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ReportConnections, window, cx| {
            this.open_report_connections(window, cx);
        }))
        .on_action(cx.listener(|this, _: &FilterConnections, window, cx| {
            this.open_filter_connections(window, cx);
        }))
        .on_action(cx.listener(|this, _: &SlicerStyles, window, cx| {
            this.open_slicer_styles(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ClearSlicerFilter, _, cx| {
            if let Some((id, _)) = this.state.selected_slicer() {
                this.refusable(cx, |s| s.clear_slicer(id));
            }
        }))
        .on_action(cx.listener(|this, _: &SlicerMultiSelect, _, cx| {
            if let Some((id, _)) = this.state.selected_slicer() {
                this.update(cx, |s| s.toggle_slicer_multi(id));
            }
        }))
    }

    /// The colours of `slicer`'s style in this workbook's theme.
    pub(super) fn slicer_colors(&self, slicer: &Slicer) -> SlicerLook {
        slicer_look(slicer.style.as_deref(), self.state.book.theme())
    }

    /// Slicer `id` as it stands, laid out at `size` in pixels at 100%.
    fn slicer_laid_out(
        &self,
        id: DrawingId,
        size: Option<(f32, f32)>,
    ) -> Option<(SlicerView, SlicerLayout)> {
        let view = self.state.slicer_view(id)?;
        let size = size.or_else(|| self.state.slicer_size(id))?;
        let layout = slicer_layout(&view.slicer, view.items.len(), size, view.first_row);
        Some((view, layout))
    }

    /// The menu of slicer `id`, with Excel's names.
    pub(super) fn slicer_menu(&self, slicer: &Arc<Slicer>) -> Vec<MenuItem> {
        let of_pivot = self
            .state
            .book
            .slicer_cache(&slicer.cache)
            .is_some_and(|c| c.source == zcel_core::SlicerSource::Pivot);
        let clear = format!("Clear Filter from \u{201c}{}\u{201d}", slicer.caption);
        let remove = format!("Remove \u{201c}{}\u{201d}", slicer.caption);
        let mut items = vec![
            MenuItem::action("Cut", super::Cut),
            MenuItem::action("Copy", super::Copy),
            MenuItem::action("Paste", super::Paste),
            MenuItem::separator(),
            MenuItem::action(clear, ClearSlicerFilter),
            MenuItem::action("Multi-Select", SlicerMultiSelect),
            MenuItem::separator(),
        ];
        if of_pivot {
            items.push(MenuItem::action(
                "Report Connections\u{2026}",
                ReportConnections,
            ));
        }
        items.extend([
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
            MenuItem::action("Slicer Settings\u{2026}", SlicerSettingsDialog),
        ]);
        items
    }

    /// The inside of slicer `id`, `rect` large on screen.
    pub(super) fn slicer_element(
        &mut self,
        id: DrawingId,
        rect: Rect,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let zoom = self.state.zoom();
        let size = (rect.w / zoom, rect.h / zoom);
        let (view, layout) = self.slicer_laid_out(id, Some(size))?;
        let rtl = self.state.right_to_left();
        let look = self.slicer_colors(&view.slicer);
        let family = super::styling::shown_name(&self.state.book.theme().fonts.minor);
        // Where the slicer is in the window, for the listeners below.
        let corner: Rc<Cell<Point<Pixels>>> = Rc::default();
        let place = {
            let corner = corner.clone();
            #[cfg(test)]
            let seen = self.slicer_corner.clone();
            canvas(
                move |b, _, _| {
                    corner.set(b.origin);
                    #[cfg(test)]
                    seen.set(b.origin);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        };
        let header = self.slicer_header(id, &view, &layout, &look, zoom, cx);
        let buttons = self.slicer_buttons(id, &view, &layout, &look, &corner, zoom, cx);
        let bar = slicer_bar(id, &layout, rtl, zoom, cx);
        let last = layout.last_first_row;
        let first = layout.first_row;
        let row = (view.slicer.button_height as f32 / zcel_core::EMU_PER_PIXEL as f32) * zoom;
        // The frame round it is the group a screen reader hears it as.
        Some(
            div()
                .id(("slicer", id.0 as usize))
                .size_full()
                .relative()
                .overflow_hidden()
                .bg(rgb(look.back))
                .border_1()
                .border_color(rgb(look.border))
                .font_family(family)
                .text_size(px(TEXT * zoom))
                .when(last > 0, |d| {
                    d.on_scroll(cx.listener(move |this, e: &gpui::ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let rows = match e.delta {
                            ScrollDelta::Lines(l) => -l.y,
                            ScrollDelta::Pixels(p) => -f32::from(p.y) / row.max(1.),
                        };
                        let step = if rows < 0. { rows.floor() } else { rows.ceil() };
                        let to = (first as f32 + step).clamp(0., last as f32) as usize;
                        this.state.scroll_slicer(id, to);
                        cx.notify();
                    }))
                })
                .child(place)
                .children(header)
                .child(buttons)
                .children(bar)
                .into_any_element(),
        )
    }

    /// The caption with the two buttons beside it, and the line under them.
    fn slicer_header(
        &self,
        id: DrawingId,
        view: &SlicerView,
        layout: &SlicerLayout,
        look: &SlicerLook,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let header = layout.header?;
        // On a sheet from right to left everything in it is mirrored.
        let rtl = self.state.right_to_left();
        let from_left = move |b: &zcel_core::SlicerBox| mirrored(rtl, layout.size.0, b.x, b.w);
        let caption = div()
            .absolute()
            .left(px((from_left(&header.caption) - 1.) * zoom))
            .top_0()
            .w(px(header.caption.w * zoom))
            .h(px(header.caption.h * zoom))
            .flex()
            .items_center()
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(look.header_text))
            .when(rtl, |d| d.text_right())
            .child(div().w_full().truncate().child(view.slicer.caption.clone()));
        let line = div()
            .absolute()
            .left(px(header.caption.x * zoom))
            .right(px(header.caption.x * zoom))
            .top(px((header.line - 1.) * zoom))
            .h(px(1.))
            .bg(rgb(look.header_line));
        let hover = look.hover;
        let part = |spot: SlicerSpot, at: zcel_core::SlicerBox, access: Access, on: bool| {
            let focused = view.focus == Some(spot);
            let name = match spot {
                SlicerSpot::Multi => "slicer-multi",
                _ => "slicer-clear",
            };
            access
                .current(focused)
                .apply(div().id(ElementId::NamedInteger(name.into(), id.0.into())))
                .absolute()
                .left(px((from_left(&at) - 1.) * zoom))
                .top(px((at.y - 1.) * zoom))
                .w(px(at.w * zoom))
                .h(px(at.h * zoom))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(gpui::transparent_black())
                .when(on, |d| {
                    d.bg(gradient(&hover)).border_color(rgb(hover.border))
                })
                .when(focused, |d| d.border_dashed().border_color(rgb(ON)))
        };
        let multi = part(
            SlicerSpot::Multi,
            header.multi,
            Access::new(Role::Button, "Multi-Select")
                .toggled(view.multi)
                .shortcut(Some(MULTI_KEYS)),
            view.multi,
        )
        .hover(|d| d.bg(gradient(&hover)).border_color(rgb(hover.border)))
        .child(multi_mark(zoom));
        let multi = pressable(multi, cx, move |this, cx| {
            this.update(cx, |s| s.toggle_slicer_multi(id));
        });
        let clear = part(
            SlicerSpot::Clear,
            header.clear,
            Access::new(Role::Button, "Clear Filter")
                .disabled(!view.filtered)
                .shortcut(Some(CLEAR_KEYS)),
            false,
        )
        .when(view.filtered, |d| {
            d.hover(|d| d.bg(gradient(&hover)).border_color(rgb(hover.border)))
        })
        .children(controls::icon("filter_dismiss", false).map(|icon| {
            icon.size(px(16. * zoom))
                .text_color(rgb(if view.filtered { 0xC4_2B_1C } else { OFF }))
        }));
        let clear = pressable(clear, cx, move |this, cx| {
            this.refusable(cx, |s| s.clear_slicer(id));
        });
        let tip = |el: Stateful<Div>, text: &'static str| controls::tooltip(el, text);
        Some(
            div()
                .child(caption)
                .child(line)
                .child(tip(multi, "Multi-Select (Alt+S)"))
                .child(tip(clear, "Clear Filter (Alt+C)")),
        )
    }

    /// The buttons in view.
    #[allow(clippy::too_many_arguments)]
    fn slicer_buttons(
        &self,
        id: DrawingId,
        view: &SlicerView,
        layout: &SlicerLayout,
        look: &SlicerLook,
        corner: &Rc<Cell<Point<Pixels>>>,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        // While the pointer runs over items, what letting go would choose.
        let chosen = match self.drag {
            Drag::Slicer(run) if run.id == id => {
                self.state.slicer_preview(id, run.from, run.to, run.keys)
            }
            _ => view.items.iter().map(|i| i.selected).collect(),
        };
        let hover = look.hover;
        let hovers = matches!(self.drag, Drag::None);
        let body = layout.body;
        let rtl = self.state.right_to_left();
        let count = view.items.len();
        let buttons = layout.buttons.iter().filter_map(|&(at, b)| {
            let mut item = view.items.get(at)?.clone();
            item.selected = chosen.get(at).copied().unwrap_or(item.selected);
            let button = look.button(&item);
            let focused = view.focus == Some(SlicerSpot::Item(at));
            let mut access = Access::new(Role::Button, item.label.clone())
                .toggled(item.selected)
                .place(at + 1, count)
                .current(focused);
            if !item.has_data {
                access = access.description("No data");
            }
            let el = access
                .apply(div().id(at))
                .absolute()
                .left(px(mirrored(rtl, body.w, b.x - body.x, b.w) * zoom))
                .top(px((b.y - body.y) * zoom))
                .w(px(b.w * zoom))
                .h(px(b.h * zoom))
                .px(px(TEXT_INSET * zoom - 1.))
                .flex()
                .items_center()
                .bg(gradient(&button))
                .radius_small_at(zoom)
                .border_1()
                .border_color(rgb(button.border))
                .text_color(rgb(button.text))
                .when(hovers, |d| {
                    d.hover(|d| {
                        d.bg(gradient(&hover))
                            .border_color(rgb(hover.border))
                            .text_color(rgb(hover.text))
                    })
                })
                .when(rtl, |d| d.text_right())
                .child(div().w_full().truncate().child(item.label.clone()))
                .when(focused, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset(px(1.))
                            .border_1()
                            .border_dashed()
                            .border_color(rgb(button.text)),
                    )
                });
            let el = on_press(
                el,
                cx,
                Rc::new(move |this: &mut Workbook, _, cx| {
                    let keys = SlicerKeys::default();
                    this.refusable(cx, |s| s.choose_in_slicer(id, at, at, keys));
                }),
            );
            let corner = corner.clone();
            Some(el.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if this.is_modal() {
                        return;
                    }
                    window.focus(&this.focus, cx);
                    this.close_menu(cx);
                    this.state.leave_slicer();
                    this.drag = Drag::Slicer(SlicerRun {
                        id,
                        from: at,
                        to: at,
                        keys: SlicerKeys {
                            control: event.modifiers.control || event.modifiers.platform,
                            shift: event.modifiers.shift,
                        },
                        corner: corner.get(),
                    });
                    cx.notify();
                }),
            ))
        });
        div()
            .absolute()
            .left(px(
                (mirrored(rtl, layout.size.0, body.x, body.w) - 1.) * zoom
            ))
            .top(px((body.y - 1.) * zoom))
            .w(px(body.w * zoom))
            .h(px(body.h * zoom))
            .overflow_hidden()
            .children(buttons)
    }

    /// Follows the pointer with the run of items, or the scroll bar, being
    /// dragged in a slicer. Says whether one is.
    pub(super) fn drag_slicer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        match self.drag {
            Drag::Slicer(run) => {
                let zoom = self.state.zoom();
                let x = f32::from(position.x - run.corner.x) / zoom;
                let y = f32::from(position.y - run.corner.y) / zoom;
                let rtl = self.state.right_to_left();
                let over = self.slicer_laid_out(run.id, None);
                let near = over.and_then(|(_, layout)| {
                    layout.item_near(mirrored(rtl, layout.size.0, x, 0.), y)
                });
                if let Some(to) = near
                    && to != run.to
                {
                    self.drag = Drag::Slicer(SlicerRun { to, ..run });
                    cx.notify();
                }
                true
            }
            Drag::SlicerScroll(s) => {
                let moved = (f32::from(position.y) - s.grab) / s.per_row.max(0.01);
                let last = self
                    .slicer_laid_out(s.id, None)
                    .map_or(0, |(_, l)| l.last_first_row);
                let to = (s.row as f32 + moved).round().clamp(0., last as f32);
                self.state.scroll_slicer(s.id, to as usize);
                cx.notify();
                true
            }
            _ => false,
        }
    }

    /// The pointer let go of a run of a slicer's items: they are chosen.
    pub(super) fn drop_slicer_run(&mut self, run: SlicerRun, cx: &mut Context<Self>) {
        self.refusable(cx, |s| {
            s.choose_in_slicer(run.id, run.from, run.to, run.keys)
        });
    }

    /// Scrolls the slicer the keyboard is in to the button it is on.
    fn show_slicer_focus(&mut self) {
        let Some((id, SlicerSpot::Item(at))) = self.state.slicer_focus() else {
            return;
        };
        if let Some((view, layout)) = self.slicer_laid_out(id, None) {
            let row = layout.row_to_show(at, view.slicer.columns);
            self.state.scroll_slicer(id, row);
        }
    }

    /// A key while a slicer is selected and the grid has the keyboard:
    /// Alt+C and Alt+S press the buttons of its header, and Tab goes into
    /// it, to those buttons, its first item and on to the next drawing, as
    /// in Excel. In it the arrows, Home, End, the page keys, Enter and Space
    /// are its own. Says whether the slicer took it.
    pub(super) fn slicer_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_modal() || !self.focus.is_focused(window) || self.state.editor().is_some() {
            return false;
        }
        let Some((id, _)) = self.state.selected_slicer() else {
            return false;
        };
        let m = keystroke.modifiers;
        let control = m.control || m.platform;
        if m.alt {
            match keystroke.key.as_str() {
                "c" if !control && !m.shift => self.refusable(cx, |s| s.clear_slicer(id)),
                "s" if !control && !m.shift => self.update(cx, |s| s.toggle_slicer_multi(id)),
                _ => return false,
            }
            return true;
        }
        if keystroke.key == "tab" && !control {
            let mut stays = false;
            self.update(cx, |s| stays = s.slicer_tab(m.shift));
            self.show_slicer_focus();
            return stays;
        }
        let Some((_, spot)) = self.state.slicer_focus() else {
            // Enter does nothing to a slicer that is only selected.
            return keystroke.key == "enter" && !control && !m.shift;
        };
        if let SlicerSpot::Item(at) = spot
            && !control
            && !m.shift
        {
            let page = self.slicer_laid_out(id, None).map_or(1, |(view, layout)| {
                layout.rows.max(1) * view.slicer.columns.max(1) as usize
            });
            let to = match keystroke.key.as_str() {
                "home" => Some(0),
                "end" => Some(usize::MAX),
                "pageup" => Some(at.saturating_sub(page)),
                "pagedown" => Some(at.saturating_add(page)),
                _ => None,
            };
            if let Some(to) = to {
                self.update(cx, |s| {
                    s.slicer_to(to);
                });
                self.show_slicer_focus();
                return true;
            }
        }
        let arrow = match keystroke.key.as_str() {
            "left" => Some(Direction::Left),
            "right" => Some(Direction::Right),
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            _ => None,
        };
        match (keystroke.key.as_str(), arrow) {
            (_, Some(dir)) if !control => {
                let dir = self.state.turned(dir);
                self.refusable(cx, |s| s.slicer_arrow(dir, m.shift).map(|_| ()));
            }
            ("enter" | "space", _) => {
                self.refusable(cx, |s| s.press_in_slicer(control).map(|_| ()));
            }
            // Escape leaves the slicer for the cells.
            ("escape", _) => {
                self.update(cx, |s| {
                    s.leave_slicer();
                });
                return false;
            }
            _ => return false,
        }
        self.show_slicer_focus();
        true
    }

    /// Slicer `name`'s style as a small slicer: its header line and four
    /// buttons, selected and not, with data and without.
    pub(super) fn slicer_style_swatch(&self, name: &str, (w, h): (f32, f32)) -> Div {
        let look = slicer_look(Some(name), self.state.book.theme());
        div()
            .w(px(w))
            .h(px(h))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .bg(rgb(look.back))
            .border_1()
            .border_color(rgb(look.border))
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .flex_none()
                    .bg(rgb(look.header_line)),
            )
            .children(look.buttons.iter().map(|b| {
                div()
                    .w_full()
                    .flex_1()
                    .bg(gradient(b))
                    .border_1()
                    .border_color(rgb(b.border))
            }))
    }
}

/// `el` pressed with the pointer or by a screen reader, without the press
/// reaching the drawing under it.
pub(super) fn pressable(
    el: Stateful<Div>,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Context<Workbook>) + Clone + 'static,
) -> Stateful<Div> {
    let by_reader = press.clone();
    on_press(el, cx, Rc::new(move |this, _, cx| by_reader(this, cx))).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            if this.is_modal() {
                return;
            }
            window.focus(&this.focus, cx);
            this.close_menu(cx);
            press(this, cx);
        }),
    )
}

/// The scroll bar, when there are more items than fit: a press on its
/// track goes a page that way, and its thumb is dragged.
fn slicer_bar(
    id: DrawingId,
    layout: &SlicerLayout,
    rtl: bool,
    zoom: f32,
    cx: &mut Context<Workbook>,
) -> Option<Stateful<Div>> {
    let bar = layout.bar?;
    let (row, page, last) = (layout.first_row, layout.rows, layout.last_first_row);
    let per_row = (bar.track.h - bar.thumb.h) * zoom / last.max(1) as f32;
    let thumb = div()
        .id("thumb")
        .absolute()
        .left(px(4. * zoom))
        .right(px(4. * zoom))
        .top(px((bar.thumb.y - bar.track.y) * zoom))
        .h(px(bar.thumb.h * zoom))
        .radius_small()
        .bg(rgb(THUMB))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if !this.is_modal() {
                    this.drag = Drag::SlicerScroll(SlicerScroll {
                        id,
                        grab: event.position.y.into(),
                        row,
                        per_row,
                    });
                }
            }),
        );
    // Where the thumb starts in the window, for a press beside it.
    let top: Rc<Cell<Pixels>> = Rc::default();
    let seen = top.clone();
    let thumb_y = (bar.thumb.y - bar.track.y) * zoom;
    Some(
        Access::new(Role::ScrollBar, "Items")
            .value(format!("{} of {}", row + 1, last + 1))
            .apply(div().id("bar"))
            .absolute()
            .left(px((mirrored(rtl, layout.size.0, bar.track.x, bar.track.w)
                - 1.)
                * zoom))
            .top(px((bar.track.y - 1.) * zoom))
            .w(px(bar.track.w * zoom))
            .h(px(bar.track.h * zoom))
            .bg(rgb(TRACK))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if this.is_modal() {
                        return;
                    }
                    let up = f32::from(event.position.y - top.get()) < thumb_y;
                    let to = match up {
                        true => row.saturating_sub(page),
                        false => (row + page).min(last),
                    };
                    this.state.scroll_slicer(id, to);
                    cx.notify();
                }),
            )
            .child(
                canvas(move |b, _, _| seen.set(b.origin.y), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(thumb),
    )
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, Toggled, VisualTestContext, point};
    use zcel_core::{Book, CellRange, CellRef};

    use super::*;
    use crate::state::SlicerMeasure;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A window with a table of regions, and the slicer of them made
    /// through its dialog.
    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext, DrawingId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("A2", "North"),
            ("B2", "1"),
            ("A3", "South"),
            ("B3", "2"),
            ("A4", "East"),
            ("B4", "3"),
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
                let range = CellRange::new(at("A1"), at("B4"));
                s.insert_table(range, true).unwrap();
            });
        });
        vcx.dispatch_action(InsertSlicer);
        vcx.run_until_parked();
        let checks = seen::last_frame();
        let ticks = checks.iter().filter(|a| a.role == Role::CheckBox);
        let ticks: Vec<_> = ticks.map(|a| a.label.to_string()).collect();
        assert!(
            ticks.starts_with(&["Region".into(), "Amount".into()]),
            "{ticks:?}"
        );
        vcx.simulate_keystrokes("tab space enter");
        vcx.run_until_parked();
        let id = wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            wb.state.selected_slicer().unwrap().0
        });
        (wb, vcx, id)
    }

    /// The slicer's buttons as a screen reader hears them, `+` pressed.
    fn heard() -> String {
        let all = seen::last_frame();
        let names = ["East", "North", "South"];
        let items = all
            .iter()
            .filter(|a| a.role == Role::Button && names.contains(&a.label.as_ref()));
        let one = |a: &Access| {
            let on = a.toggled == Some(Toggled::True);
            format!("{}{}", if on { "+" } else { "-" }, a.label)
        };
        items.map(one).collect::<Vec<_>>().join(" ")
    }

    /// The middle of item `item`'s button in the window.
    fn middle(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        id: DrawingId,
        item: usize,
    ) -> Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let (_, layout) = wb.slicer_laid_out(id, None).unwrap();
            let b = layout.buttons[item].1;
            let corner = wb.slicer_corner.get();
            let x = mirrored(wb.state.right_to_left(), layout.size.0, b.x, b.w);
            point(corner.x + px(x + b.w / 2.), corner.y + px(b.y + b.h / 2.))
        })
    }

    #[gpui::test]
    fn items_are_clicked_and_dragged_over_and_heard(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        assert_eq!(heard(), "+East +North +South");
        let north = middle(&wb, vcx, id, 1);
        vcx.simulate_click(north, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(heard(), "-East +North -South");
        let (first, last) = (middle(&wb, vcx, id, 0), middle(&wb, vcx, id, 1));
        vcx.simulate_mouse_down(first, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(last, Some(MouseButton::Left), Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(heard(), "+East +North -South", "while the pointer is held");
        assert!(!wb.read_with(vcx, |wb, _| {
            wb.state.slicer_view(id).unwrap().items[0].selected
        }));
        vcx.simulate_mouse_up(last, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(heard(), "+East +North -South");
        // The rows shown again moved the slicer down with its cells.
        let last = middle(&wb, vcx, id, 1);
        vcx.simulate_click(last, Modifiers::control());
        vcx.run_until_parked();
        assert_eq!(heard(), "+East -North -South");
        assert!(wb.read_with(vcx, |wb, _| {
            wb.state.book.is_row_hidden(wb.state.sheet(), 1)
        }));
    }

    #[gpui::test]
    fn on_a_sheet_from_right_to_left_a_slicer_is_mirrored(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.toggle_right_to_left();
                s.set_slicer_measure(id, SlicerMeasure::Columns, 3.);
                s.select_drawing(Some(id));
            });
        });
        vcx.run_until_parked();
        let (first, second) = (middle(&wb, vcx, id, 0), middle(&wb, vcx, id, 1));
        assert!(first.x > second.x, "the first is at the right");
        vcx.simulate_click(second, Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(heard(), "-East +North -South");
        // As in Excel the Left key goes to the next item there.
        vcx.simulate_keystrokes("tab tab tab left left enter");
        vcx.run_until_parked();
        assert_eq!(heard(), "-East -North +South");
    }

    #[gpui::test]
    fn the_keys_of_a_selected_slicer_are_excels(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        vcx.simulate_keystrokes("enter tab tab tab down enter");
        vcx.run_until_parked();
        assert_eq!(heard(), "-East +North -South");
        vcx.simulate_keystrokes("shift-down");
        vcx.run_until_parked();
        assert_eq!(heard(), "-East +North +South");
        let focus = || {
            let all = seen::last_frame();
            let current = all.iter().find(|a| a.role == Role::Button && a.current);
            current.map(|a| a.label.to_string())
        };
        assert_eq!(focus().as_deref(), Some("South"));
        vcx.simulate_keystrokes("alt-c");
        vcx.run_until_parked();
        assert_eq!(heard(), "+East +North +South");
        vcx.simulate_keystrokes("alt-s home end ctrl-enter escape");
        vcx.run_until_parked();
        assert_eq!(heard(), "+East +North -South");
        wb.update(vcx, |wb, _| {
            assert!(wb.state.slicer_view(id).unwrap().multi);
            assert!(wb.state.slicer_focus().is_none());
            assert!(wb.state.selected_slicer().is_none());
            wb.state.select_drawing(Some(id));
        });
        // Out of it, the arrows move the slicer and Delete takes it away.
        let left = |wb: &Workbook| {
            let d = wb.state.selected_drawing().unwrap();
            wb.state.anchor_rect(&d.anchor).x
        };
        let was = wb.read_with(vcx, |wb, _| left(wb));
        vcx.simulate_keystrokes("right");
        assert_eq!(wb.read_with(vcx, |wb, _| left(wb)), was + 1.);
        vcx.simulate_keystrokes("delete");
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.book.slicers().count()),
            0
        );
    }

    #[gpui::test]
    fn settings_and_styles_go_through_their_dialogs(cx: &mut TestAppContext) {
        let (wb, vcx, id) = window(cx);
        vcx.dispatch_action(SlicerSettingsDialog);
        vcx.run_until_parked();
        vcx.simulate_input("Areas");
        vcx.simulate_keystrokes("alt-g alt-d alt-c");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("ctrl-a");
        vcx.simulate_input("Area");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let slicer = |wb: &Workbook| wb.state.slicer_view(id).unwrap().slicer;
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            let s = slicer(wb);
            assert_eq!((s.name.as_str(), s.caption.as_str()), ("Areas", "Area"));
            assert!(!s.show_header);
        });
        assert_eq!(heard(), "+South +North +East");
        vcx.dispatch_action(SlicerStyles);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            wb.pick_slicer_style(9, cx);
            wb.close_data_dialog(window, cx);
        });
        wb.read_with(vcx, |wb, _| {
            assert_eq!(slicer(wb).style.as_deref(), Some("SlicerStyleDark2"));
        });
        // A table's slicer has no reports to connect to.
        vcx.dispatch_action(ReportConnections);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_none()));
    }
}
