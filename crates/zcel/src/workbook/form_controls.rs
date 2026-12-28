//! Form controls in the window: what a press on one does, the spin
//! buttons and bars that go on while they are held, the list a combo box
//! drops, and what each is to a screen reader. The grid does the work
//! (`state/form_controls.rs`); `shapes.rs` draws them.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role, Toggled};
use gpui::{
    AnyElement, Context, Div, MouseButton, MouseDownEvent, Pixels, Point, ScrollStrategy,
    SharedString, Stateful, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use zcel_core::control::{Checked, Control, ControlKind, ControlPart, ITEM_H, Picks};
use zcel_core::{Drawing, DrawingId, Pick, SheetId, Work};

use super::a11y_shell::{Access, NumberRange, Press, on_expand, on_press, on_set, on_steps};
use super::validation::{LIST_CONTEXT, LIST_ITEM_H, ShowListChoices};
use super::{
    Cancel, Confirm, Drag, MoveDown, MoveUp, REPEAT_DELAY, REPEAT_EVERY, Workbook, colors, dialog,
    tokens,
};
use crate::state::Rect;
use crate::workbook::tokens::TokenStyle;

/// A form control held down: an arrow or the track of a bar, which goes on
/// by itself, or the box of a bar, which follows the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Held {
    id: DrawingId,
    part: ControlPart,
    /// Where the pointer is in the control, in pixels at 100%.
    at: (f64, f64),
    /// Where it took hold of the box, and the bar's value then.
    grab: (f64, f64),
    from: i32,
    /// Whether a step to undo stands that this goes on with.
    more: bool,
}

/// A control under the pointer (see [`Workbook::control_under`]).
type UnderPointer = (Control, (f64, f64), (f64, f64), usize);

/// The open list of a combo box.
struct Dropped {
    sheet: SheetId,
    id: DrawingId,
    items: Vec<String>,
    lit: usize,
    scroll: UniformListScrollHandle,
}

#[derive(Default)]
pub(super) struct ControlUi {
    dropped: Option<Dropped>,
    focus: Option<gpui::FocusHandle>,
}

impl Workbook {
    /// Where a drawing of the sheet shown is in the window.
    pub(super) fn drawing_in_window(&self, drawing: &Drawing) -> Rect {
        let rect = self.state.drawing_rect(&drawing.anchor);
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        Rect {
            x: self.state.view_x(rect.x, rect.w) + dx + self.grid_left() + header_w,
            y: rect.y + dy + self.grid_top() + header_h,
            ..rect
        }
    }

    /// A control with its size and the pointer's place in it, both in
    /// pixels at 100%, and how many items it offers.
    fn control_under(&self, id: DrawingId, position: Point<Pixels>) -> Option<UnderPointer> {
        let control = self.state.control(id)?;
        let sheet = self.state.sheet();
        let rect = self.drawing_in_window(self.state.book.drawing(sheet, id)?);
        let zoom = self.state.zoom();
        let of = |v: f32| f64::from(v / zoom);
        let at = (
            of(f32::from(position.x) - rect.x),
            of(f32::from(position.y) - rect.y),
        );
        let items = self.state.book.control_item_count(sheet, &control);
        Some((control, (of(rect.w), of(rect.h)), at, items))
    }

    /// Whether a left press on a drawing works it as the form control it
    /// is. One that is selected is moved instead, and Ctrl selects it, but
    /// in a list Ctrl adds to what is chosen.
    fn is_worked(&self, id: DrawingId, control: bool) -> bool {
        self.state.is_control(id)
            && !self.selects_objects()
            && self.state.selected_drawing().is_none_or(|d| d.id != id)
            && (!control
                || self
                    .state
                    .control(id)
                    .is_some_and(|c| c.picks == Picks::Extended))
    }

    /// Whether a left press on a drawing is for the cells under it: one on
    /// the frame of a group box is.
    pub(super) fn lets_press_through(&self, id: DrawingId, event: &MouseDownEvent) -> bool {
        self.is_worked(id, event.modifiers.control)
            && self
                .state
                .control(id)
                .is_some_and(|c| c.kind == ControlKind::GroupBox)
    }

    /// A left press on a drawing, if it is a form control to be worked.
    /// Says whether it was.
    pub(super) fn control_mouse_down(
        &mut self,
        id: DrawingId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_worked(id, event.modifiers.control) {
            return false;
        }
        // An entry in progress is taken first, as by a press on a cell.
        if !self.state.commit() {
            cx.notify();
            return true;
        }
        self.update_at_once(cx, |s| s.select_drawing(None));
        let Some((control, size, at, items)) = self.control_under(id, event.position) else {
            return true;
        };
        let Some(part) = control.part_at(size, at, items) else {
            return true;
        };
        match (control.kind, part) {
            (ControlKind::Check | ControlKind::Option, _) => self.press_choice(id, cx),
            (ControlKind::Drop, _) => self.drop_control_list(id, window, cx),
            (_, ControlPart::Item(item)) => {
                let pick = match control.picks {
                    Picks::Single => Pick::Only,
                    Picks::Multi => Pick::Toggle,
                    Picks::Extended if event.modifiers.shift => Pick::Through,
                    Picks::Extended if event.modifiers.control => Pick::Toggle,
                    Picks::Extended => Pick::Only,
                };
                self.update_at_once(cx, |s| {
                    s.work_control(id, Work::Item(item, pick), false);
                });
            }
            (ControlKind::Spin | ControlKind::Scroll | ControlKind::List, part)
                if part != ControlPart::Whole =>
            {
                let from = if control.kind == ControlKind::List {
                    control.first_shown(size.1, items)
                } else {
                    control.value
                };
                self.drag = Drag::Control(Held {
                    id,
                    part,
                    at,
                    grab: at,
                    from,
                    more: false,
                });
                if part != ControlPart::Thumb {
                    self.hold_control(window, cx);
                }
            }
            // A label, and a button with no macro to run.
            _ => {}
        }
        true
    }

    /// Presses a check box or an option button.
    fn press_choice(&mut self, id: DrawingId, cx: &mut Context<Self>) {
        self.update_at_once(cx, |s| {
            s.work_control(id, Work::Press, false);
        });
    }

    /// Steps the control held now and, while the press lasts, again and
    /// again, at the pace of the window's own scroll bars.
    fn hold_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step_held(cx);
        let timer = cx.background_executor().clone();
        self.scroll_repeat = Some(cx.spawn_in(window, async move |this, cx| {
            timer.timer(REPEAT_DELAY).await;
            while this.update(cx, |wb, cx| wb.step_held(cx)).unwrap_or(false) {
                timer.timer(REPEAT_EVERY).await;
            }
        }));
    }

    /// One step of a control held down. False once the press is over, the
    /// box of the bar has come to the pointer, or the sheet refused it.
    fn step_held(&mut self, cx: &mut Context<Self>) -> bool {
        let Drag::Control(held) = self.drag else {
            return false;
        };
        let Some((control, size, _, items)) = self.control_under(held.id, Point::default()) else {
            return false;
        };
        // Off the part that was pressed it waits.
        if control.part_at(size, held.at, items) != Some(held.part) {
            return !matches!(held.part, ControlPart::PageLess | ControlPart::PageMore);
        }
        let list = control.kind == ControlKind::List;
        let page = if list {
            Control::rows_shown(size.1)
        } else {
            control.page
        };
        let step = if list { 1 } else { control.step };
        let by = match held.part {
            ControlPart::Less => step.saturating_neg(),
            ControlPart::More => step,
            ControlPart::PageLess => page.saturating_neg(),
            ControlPart::PageMore => page,
            _ => return false,
        };
        // The arrow at the top of a spin button makes more.
        let by = if control.kind == ControlKind::Spin {
            by.saturating_neg()
        } else {
            by
        };
        let now = if list {
            control.first_shown(size.1, items)
        } else {
            control.value
        };
        self.set_held(&control, size, items, now.saturating_add(by), cx)
    }

    /// Gives the control held a value, or the list held its first item.
    fn set_held(
        &mut self,
        control: &Control,
        size: (f64, f64),
        items: usize,
        value: i32,
        cx: &mut Context<Self>,
    ) -> bool {
        let Drag::Control(held) = self.drag else {
            return false;
        };
        if control.kind == ControlKind::List {
            let last = (items as i32 - Control::rows_shown(size.1)).max(0);
            self.update_at_once(cx, |s| s.scroll_control(held.id, value.clamp(0, last)));
            return true;
        }
        let mut stands = None;
        self.update_at_once(cx, |s| {
            stands = s.work_control(held.id, Work::Value(value), held.more);
        });
        match stands {
            Some(more) => {
                self.drag = Drag::Control(Held { more, ..held });
                true
            }
            None => {
                self.drag = Drag::None;
                false
            }
        }
    }

    /// Follows the pointer with the control held. Says whether one is.
    pub(super) fn drag_control(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Drag::Control(held) = self.drag else {
            return false;
        };
        let Some((control, size, at, items)) = self.control_under(held.id, position) else {
            return true;
        };
        self.drag = Drag::Control(Held { at, ..held });
        if held.part == ControlPart::Thumb {
            let by = if control.across {
                at.0 - held.grab.0
            } else {
                at.1 - held.grab.1
            };
            let value = control.pulled(size, held.from, by, items);
            self.set_held(&control, size, items, value, cx);
        }
        true
    }

    /// What a form control is to a screen reader, on the element that
    /// draws it.
    pub(super) fn control_access(
        &self,
        drawing: &Drawing,
        el: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = drawing.id;
        let Some(control) = self.state.control(id) else {
            return el;
        };
        let words = control.look.text.as_ref().map(|t| t.plain());
        let name = words
            .filter(|w| !w.trim().is_empty())
            .unwrap_or_else(|| drawing.name.clone());
        let role = match control.kind {
            ControlKind::Button => Role::Button,
            ControlKind::Check => Role::CheckBox,
            ControlKind::Option => Role::RadioButton,
            ControlKind::GroupBox => Role::Group,
            ControlKind::Label => Role::Label,
            ControlKind::List => Role::ListBox,
            ControlKind::Drop => Role::ComboBox,
            ControlKind::Spin => Role::SpinButton,
            // It picks a number and scrolls nothing, and accesskit lets no
            // reader set a scroll bar.
            ControlKind::Scroll => Role::Slider,
        };
        let selected = self.state.selected_drawings().contains(&id);
        let mut access = Access::new(role, name).current(selected);
        if let Some(description) = &drawing.description {
            access = access.description(description.clone());
        }
        match control.kind {
            ControlKind::Check | ControlKind::Option => {
                access.toggled = Some(match control.checked {
                    Checked::Off => Toggled::False,
                    Checked::On => Toggled::True,
                    Checked::Mixed => Toggled::Mixed,
                });
                let press = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    this.work_told(id, Work::Press, cx);
                };
                on_press(access.apply(el), cx, Rc::new(press))
            }
            ControlKind::List | ControlKind::Drop => {
                let items = self.state.book.control_items(self.state.sheet(), &control);
                let chosen: Vec<_> = (1..)
                    .zip(&items)
                    .filter(|(i, _)| control.is_picked(*i))
                    .map(|(_, item)| item.as_str())
                    .collect();
                let access = access.value(chosen.join(", "));
                if control.kind == ControlKind::List {
                    let several = control.picks != Picks::Single;
                    return access.takes_several(several).apply(el);
                }
                let open = self
                    .control_ui
                    .dropped
                    .as_ref()
                    .is_some_and(|d| d.id == id && d.sheet == self.state.sheet());
                let el = access.expanded(open).popup(HasPopup::Listbox).apply(el);
                let toggle = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    if this.control_ui.dropped.is_some() {
                        this.close_control_list(window, cx);
                    } else {
                        this.drop_control_list(id, window, cx);
                    }
                };
                on_expand(el, open, cx, Rc::new(toggle))
            }
            ControlKind::Spin | ControlKind::Scroll => {
                let range = NumberRange {
                    value: control.value.into(),
                    min: control.min.into(),
                    max: control.max.into(),
                    step: control.step.into(),
                    page: control.page.into(),
                };
                let access = access.value(control.value.to_string()).range(range);
                let el = access.editable().apply(el);
                let set =
                    move |this: &mut Self, text: &str, _: &mut Window, cx: &mut Context<Self>| {
                        if let Ok(number) = text.trim().parse::<f64>() {
                            this.work_told(id, Work::Value(number.round() as i32), cx);
                        }
                    };
                let el = on_set(el, cx, Rc::new(set));
                let by = |step: i32| -> Press {
                    Rc::new(move |this, _, cx| {
                        if let Some(now) = this.state.control(id).map(|c| c.value) {
                            this.work_told(id, Work::Value(now.saturating_add(step)), cx);
                        }
                    })
                };
                on_steps(el, cx, by(control.step.saturating_neg()), by(control.step))
            }
            // A button runs a macro, and zcel runs none.
            _ => access.apply(el),
        }
    }

    /// Works a control for a screen reader, as a press on it does: an
    /// entry in progress is taken first.
    fn work_told(&mut self, id: DrawingId, work: Work, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.update_at_once(cx, |s| {
            s.work_control(id, work, false);
        });
    }

    /// The items of a list box drawn `rect` large, for a screen reader
    /// alone: those shown, and so many before and after that it can go on
    /// from one to the next. One it chooses comes into view.
    pub(super) fn control_options(
        &self,
        id: DrawingId,
        rect: Rect,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        const AROUND: usize = 50;
        let control = self.state.control(id);
        let Some(control) = control.filter(|c| c.kind == ControlKind::List) else {
            return Vec::new();
        };
        let items = self.state.book.control_items(self.state.sheet(), &control);
        let zoom = self.state.zoom();
        let height = f64::from(rect.h / zoom);
        let shown = Control::rows_shown(height) as usize;
        let first = control.first_shown(height, items.len()) as usize;
        let told = first.saturating_sub(AROUND)..(first + shown + AROUND).min(items.len());
        let several = control.picks == Picks::Multi;
        told.map(|at| {
            let item = at as i32 + 1;
            let choose = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                let pick = if several { Pick::Toggle } else { Pick::Only };
                this.work_told(id, Work::Item(item, pick), cx);
                if !(first..first + shown).contains(&at) {
                    this.apply(cx, |s| s.scroll_control(id, at as i32));
                }
            };
            let access = Access::new(Role::ListBoxOption, items[at].clone())
                .selected(control.is_picked(item))
                .place(at, items.len());
            let top = (at as f64 - first as f64) * ITEM_H + 1.;
            on_press(access.apply(div().id(("item", at))), cx, Rc::new(choose))
                .absolute()
                .left_0()
                .top(px(top as f32 * zoom))
                .w(px(rect.w))
                .h(px(ITEM_H as f32 * zoom))
                .into_any_element()
        })
        .collect()
    }

    // ---- The list of a combo box -------------------------------------------

    fn drop_control_list(&mut self, id: DrawingId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(control) = self.state.control(id) else {
            return;
        };
        let sheet = self.state.sheet();
        let items = self.state.book.control_items(sheet, &control);
        let lit = usize::try_from(control.value.saturating_sub(1)).unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(lit, ScrollStrategy::Center);
        let focus = self
            .control_ui
            .focus
            .get_or_insert_with(|| cx.focus_handle());
        window.focus(focus, cx);
        self.control_ui.dropped = Some(Dropped {
            sheet,
            id,
            items,
            lit,
            scroll,
        });
        cx.notify();
    }

    fn close_control_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.control_ui.dropped = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn pick_control_item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.control_ui.dropped.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        let item = i32::try_from(i + 1).unwrap_or(0);
        self.update_at_once(cx, |s| {
            s.work_control(list.id, Work::Item(item, Pick::Only), false);
        });
    }

    fn move_control_item(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(list) = &mut self.control_ui.dropped {
            let last = list.items.len().saturating_sub(1);
            list.lit = list.lit.saturating_add_signed(by).min(last);
            list.scroll.scroll_to_item(list.lit, ScrollStrategy::Top);
            cx.notify();
        }
    }

    /// The list a combo box has dropped, under it, or over it where the
    /// window ends.
    pub(super) fn render_control_list(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let list = self.control_ui.dropped.as_ref()?;
        let control = (list.sheet == self.state.sheet())
            .then(|| self.state.control(list.id))
            .flatten();
        let drawing = self.state.book.drawing(list.sheet, list.id);
        let (Some(control), Some(drawing)) = (control, drawing) else {
            self.control_ui.dropped = None;
            return None;
        };
        let name = drawing.name.clone();
        let rect = self.drawing_in_window(drawing);
        let (above, below) = (rect.y, rect.y + rect.h);
        let room = f32::from(window.viewport_size().height);
        // A file may ask for any number of lines: no more are laid out
        // than the window has room for.
        let most = ((room / LIST_ITEM_H) as usize).max(1);
        let rows = (list.items.len().max(1)).min(control.lines.max(1) as usize);
        let height = LIST_ITEM_H * rows.min(most) as f32;
        let top = if below + height > room && above - height > self.grid_top() {
            above - height
        } else {
            below
        };
        let rows = uniform_list(
            "control-list",
            list.items.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let Some(list) = &this.control_ui.dropped else {
                    return Vec::new();
                };
                range
                    .map(|i| {
                        let pick =
                            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                                this.pick_control_item(i, window, cx);
                            };
                        let option = Access::new(Role::ListBoxOption, list.items[i].clone())
                            .selected(i == list.lit)
                            .current(i == list.lit)
                            .place(i, list.items.len())
                            .apply(div().id(i));
                        on_press(option, cx, Rc::new(pick))
                            .h(px(LIST_ITEM_H))
                            .px_2()
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .cursor_pointer()
                            .when(i == list.lit, |d| d.bg(colors::bg1_hover()))
                            .hover(|d| d.bg(colors::bg1_hover()))
                            .child(SharedString::from(list.items[i].clone()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.pick_control_item(i, window, cx);
                                }),
                            )
                    })
                    .collect()
            }),
        )
        .track_scroll(&list.scroll)
        .h(px(height));
        let focus = self.control_ui.focus.clone()?;
        let panel = Access::new(Role::ListBox, name)
            .apply(div().id("control-list-box"))
            .key_context(LIST_CONTEXT)
            .track_focus(&focus)
            .absolute()
            .left(px(rect.x))
            .top(px(top))
            .w(px(rect.w))
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_accessible())
            .elevation(tokens::SHADOW16)
            .type_body()
            .text_color(colors::fg1())
            .occlude()
            .child(rows)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
            )
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.move_control_item(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.move_control_item(1, cx)))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                let i = this.control_ui.dropped.as_ref().map_or(0, |d| d.lit);
                this.pick_control_item(i, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_control_list(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowListChoices, window, cx| {
                this.close_control_list(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_control_list))
                .child(panel),
        )
    }

    /// [`Self::render_control_list`] as a layer of the window.
    pub(super) fn control_list_layer(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        dialog::scope(|| self.render_control_list(window, cx)).map(IntoElement::into_any_element)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::format_control::FormatControl;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/form-controls.xlsx");
        let book = zcel_io::load(&file).unwrap().book;
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        for _ in 0..3 {
            vcx.run_until_parked();
            wb.update(vcx, |_, cx| cx.notify());
        }
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// Where a point of a control, `across` and `down` its pixels at 100%
    /// from its corner (from the far side when negative), is in the window.
    fn at(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        name: &str,
        (across, down): (f32, f32),
    ) -> Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let drawing = wb.state.drawings().find(|d| d.name == name).unwrap();
            let rect = wb.drawing_in_window(drawing);
            let zoom = wb.state.zoom();
            let of = |v: f32, size: f32| if v < 0. { size + v * zoom } else { v * zoom };
            point(
                px(rect.x + of(across, rect.w)),
                px(rect.y + of(down, rect.h)),
            )
        })
    }

    fn shown(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
        wb.read_with(vcx, |wb, _| {
            wb.state.display(cell.parse().unwrap()).unwrap_or_default()
        })
    }

    /// A screen reader's press of the control `label`.
    fn press(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, label: &str) {
        let (_, press) = seen::presses()
            .into_iter()
            .rfind(|(name, _)| name == label)
            .unwrap_or_else(|| panic!("no {label}"));
        wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
        vcx.run_until_parked();
    }

    /// The same presses as `click-form-controls.ps1` makes in Excel, with
    /// what Excel's linked cells hold after them.
    #[gpui::test]
    fn each_control_pressed_changes_its_cell(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let active = wb.read_with(vcx, |wb, _| wb.state.active());
        for (name, place, cell, then) in [
            ("Check on", (6., 12.), "K2", "FALSE"),
            ("Check on", (90., 12.), "K2", "TRUE"),
            ("Check mixed", (6., 12.), "K3", "FALSE"),
            ("Check off", (6., 12.), "K1", "TRUE"),
            // Through the group boxes around them.
            ("One a", (6., 12.), "K5", "1"),
            ("One a", (6., 12.), "K5", "1"),
            ("Two b", (6., 12.), "K6", "2"),
            ("Free b", (6., 12.), "K7", "2"),
            ("List single", (20., 8.), "K8", "1"),
            ("List multi", (20., 8.), "K9", "0"),
            ("Spin", (10., 10.), "K12", "25"),
            ("Spin", (10., -10.), "K12", "20"),
            ("Scroll down", (10., -6.), "K13", "31"),
            ("Scroll across", (6., 10.), "K14", "73"),
        ] {
            let place = at(&wb, vcx, name, place);
            vcx.simulate_click(place, Modifiers::default());
            assert_eq!(shown(&wb, vcx, cell), then, "{name}");
            wb.read_with(vcx, |wb, _| {
                assert_eq!(wb.state.active(), active, "{name}");
                assert!(wb.state.selected_drawing().is_none(), "{name}");
            });
        }
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(shown(&wb, vcx, "K14"), "75");
        // A label and a button keep the press; a group box does not.
        for name in ["A label", "A button"] {
            let place = at(&wb, vcx, name, (20., 10.));
            vcx.simulate_click(place, Modifiers::default());
            wb.read_with(vcx, |wb, _| assert_eq!(wb.state.active(), active, "{name}"));
        }
        let place = at(&wb, vcx, "Box one", (130., 80.));
        vcx.simulate_click(place, Modifiers::default());
        wb.read_with(vcx, |wb, _| assert_ne!(wb.state.active(), active));
    }

    /// It is an entry in its cell, and what reads the cell is worked out
    /// beside the window.
    #[gpui::test]
    fn a_control_is_pressed_while_a_calculation_goes_on(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                let sheet = s.sheet();
                let cell = "M12".parse().unwrap();
                s.book.set_input(sheet, cell, "=K12*2").unwrap();
            });
        });
        vcx.update(|_, cx| super::super::calculating::all_last_long(cx));
        let up = at(&wb, vcx, "Spin", (10., 10.));
        for (pressed, read) in [("25", "40"), ("30", "40")] {
            vcx.simulate_click(up, Modifiers::default());
            assert_eq!(shown(&wb, vcx, "K12"), pressed);
            assert_eq!(shown(&wb, vcx, "M12"), read);
        }
        for _ in 0..3 {
            vcx.executor()
                .advance_clock(std::time::Duration::from_secs(2));
            vcx.run_until_parked();
        }
        assert_eq!(shown(&wb, vcx, "M12"), "60");
    }

    #[gpui::test]
    fn a_combo_box_drops_its_list(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let combo = at(&wb, vcx, "Combo empty", (20., 10.));
        vcx.simulate_click(combo, Modifiers::default());
        let dropped = |vcx: &mut VisualTestContext| {
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| wb.control_ui.dropped.is_some())
        };
        assert!(dropped(vcx));
        let option = |a: &Access| a.role == Role::ListBoxOption && &*a.label == "Banana";
        assert!(seen::last_frame().iter().any(option));
        vcx.simulate_keystrokes("down down enter");
        assert_eq!(shown(&wb, vcx, "K11"), "3");
        assert!(!dropped(vcx));
        // Pressed with the mouse, and left as it was with Escape.
        vcx.simulate_click(combo, Modifiers::default());
        vcx.simulate_keystrokes("up escape");
        assert_eq!(shown(&wb, vcx, "K11"), "3");
        vcx.simulate_click(combo, Modifiers::default());
        let first = combo + point(px(0.), px(24.));
        vcx.simulate_click(first, Modifiers::default());
        assert_eq!(shown(&wb, vcx, "K11"), "1");
    }

    #[gpui::test]
    fn a_bar_held_goes_on_and_its_box_is_pulled(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let up = at(&wb, vcx, "Spin", (10., 10.));
        vcx.simulate_mouse_down(up, MouseButton::Left, Modifiers::default());
        assert_eq!(shown(&wb, vcx, "K12"), "25");
        vcx.executor()
            .advance_clock(REPEAT_DELAY + REPEAT_EVERY + REPEAT_EVERY / 2);
        vcx.run_until_parked();
        assert_eq!(shown(&wb, vcx, "K12"), "35");
        vcx.simulate_mouse_up(up, MouseButton::Left, Modifiers::default());
        vcx.executor().advance_clock(REPEAT_DELAY * 2);
        vcx.run_until_parked();
        assert_eq!(shown(&wb, vcx, "K12"), "35");
        // All of the press is one step.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(shown(&wb, vcx, "K12"), "20");
        // The box of a bar, pulled to its end and past it.
        let thumb = at(&wb, vcx, "Scroll down", (10., 53.));
        vcx.simulate_mouse_down(thumb, MouseButton::Left, Modifiers::default());
        for by in [20., 60., 400.] {
            let to = thumb + point(px(0.), px(by));
            vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        }
        let end = thumb + point(px(0.), px(400.));
        vcx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        assert_eq!(shown(&wb, vcx, "K13"), "100");
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(shown(&wb, vcx, "K13"), "30");
        // A list scrolls by its bar, and no step is made of it.
        let down = at(&wb, vcx, "List single", (-6., -6.));
        vcx.simulate_click(down, Modifiers::default());
        let first = at(&wb, vcx, "List single", (20., 8.));
        vcx.simulate_click(first, Modifiers::default());
        assert_eq!(shown(&wb, vcx, "K8"), "2");
    }

    #[gpui::test]
    fn a_control_is_selected_and_formatted(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let place = at(&wb, vcx, "Spin", (10., 10.));
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        vcx.simulate_click(place, control);
        assert_eq!(shown(&wb, vcx, "K12"), "20");
        let name = |wb: &Workbook| wb.state.selected_drawing().map(|d| d.name.clone());
        wb.read_with(vcx, |wb, _| assert_eq!(name(wb).as_deref(), Some("Spin")));
        vcx.simulate_keystrokes("ctrl-1");
        vcx.run_until_parked();
        let fields: Vec<_> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::TextInput)
            .map(|a| (a.label.to_string(), a.value.unwrap_or_default().to_string()))
            .collect();
        assert!(
            fields.contains(&("Maximum value".into(), "50".into())),
            "{fields:?}"
        );
        assert!(
            fields.contains(&("Cell link".into(), "$K$12".into())),
            "{fields:?}"
        );
        // The value, then one Excel does not take, then a cell pointed at.
        vcx.simulate_input("40000");
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.forms.dialog.is_some()));
        vcx.simulate_input("45");
        vcx.simulate_keystrokes("alt-l");
        wb.update_in(vcx, |wb, window, cx| {
            wb.point_what_if("M2".parse().unwrap(), window, cx);
        });
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.forms.dialog.is_none()));
        assert_eq!(shown(&wb, vcx, "M2"), "45");
        assert_eq!(shown(&wb, vcx, "K12"), "20");
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(shown(&wb, vcx, "M2"), "");
    }

    #[gpui::test]
    fn a_control_is_unlocked_in_its_dialog(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let id = wb.update(vcx, |wb, cx| {
            let id = wb.state.drawings().find(|d| d.name == "Check on");
            let id = id.unwrap().id;
            wb.update(cx, |s| s.select_drawing(Some(id)));
            id
        });
        vcx.dispatch_action(FormatControl);
        vcx.run_until_parked();
        for label in ["Protection", "Locked"] {
            press(&wb, vcx, label);
        }
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            let control = wb.state.control(id).unwrap();
            assert!(!control.locked && control.text_locked);
        });
    }

    #[gpui::test]
    fn a_minimum_above_the_maximum_is_not_taken(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                let spin = s.drawings().find(|d| d.name == "Spin").unwrap().id;
                s.select_drawing(Some(spin));
            });
        });
        vcx.dispatch_action(FormatControl);
        vcx.simulate_keystrokes("alt-m");
        vcx.simulate_input("60");
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.forms.dialog.is_some()));
        // The same as the maximum will do.
        vcx.simulate_input("50");
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.forms.dialog.is_none()));
        assert_eq!(shown(&wb, vcx, "K12"), "50");
    }

    #[gpui::test]
    fn a_control_says_what_it_is(cx: &mut TestAppContext) {
        let (_wb, _vcx) = open(cx);
        let frame = seen::last_frame();
        let find = |role: Role, label: &str| {
            frame
                .iter()
                .find(|a| a.role == role && &*a.label == label)
                .unwrap_or_else(|| panic!("no {role:?} {label}"))
        };
        assert_eq!(find(Role::CheckBox, "On").toggled, Some(Toggled::True));
        assert_eq!(find(Role::CheckBox, "Mixed").toggled, Some(Toggled::Mixed));
        assert_eq!(
            find(Role::RadioButton, "One b").toggled,
            Some(Toggled::True)
        );
        assert_eq!(
            find(Role::ListBox, "List multi").value.as_deref(),
            Some("Banana, Damson")
        );
        assert_eq!(find(Role::SpinButton, "Spin").value.as_deref(), Some("20"));
        assert_eq!(find(Role::ComboBox, "Combo").expanded, Some(false));
        let range = find(Role::SpinButton, "Spin").range.unwrap();
        assert_eq!(
            (range.value, range.min, range.max, range.step),
            (20., 5., 50., 5.)
        );
        // A slider can be set, which a scroll bar cannot.
        let bar = find(Role::Slider, "Scroll down");
        assert!(bar.range.is_some() && !bar.is_read_only());
        let list = find(Role::ListBox, "List multi");
        assert!(list.takes_several && !find(Role::ListBox, "List single").takes_several);
    }

    /// What a screen reader does with each kind: an option of a list is
    /// chosen, a bar stepped and set.
    #[gpui::test]
    fn a_screen_reader_works_the_controls(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // The second item of each list, in the order they are drawn.
        let lists = wb.read_with(vcx, |wb, _| {
            let lists = wb.state.drawings().filter_map(|d| {
                let control = wb.state.control(d.id)?;
                let items = wb.state.book.control_items(wb.state.sheet(), &control);
                let is_list = control.kind == ControlKind::List && items.len() > 1;
                is_list.then_some((d.id, items))
            });
            lists.collect::<Vec<_>>()
        });
        assert!(lists.len() > 2);
        for (i, (id, items)) in lists.iter().enumerate() {
            let before = lists[..i].iter().flat_map(|(_, items)| items);
            let before = before.filter(|item| **item == items[1]).count();
            let was = wb.read_with(vcx, |wb, _| wb.state.control(*id).unwrap());
            let options = seen::presses().into_iter();
            let mut options = options.filter(|(name, _)| **name == items[1]);
            let press = options.nth(before).expect("an option in each list").1;
            wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
            vcx.run_until_parked();
            let now = wb.read_with(vcx, |wb, _| wb.state.control(*id).unwrap());
            match was.picks {
                Picks::Single => assert_eq!(now.value, 2),
                Picks::Multi => assert_ne!(now.is_picked(2), was.is_picked(2)),
                Picks::Extended => assert_eq!(now.picked, [2]),
            }
        }
        let step = |vcx: &mut VisualTestContext, more: usize| {
            let steps = seen::steps().into_iter();
            let mut spin = steps.filter(|(name, _)| name == "Spin");
            let press = spin.next().unwrap().1[more].clone();
            wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
            vcx.run_until_parked();
        };
        step(vcx, 1);
        assert_eq!(shown(&wb, vcx, "K12"), "25");
        step(vcx, 0);
        step(vcx, 0);
        assert_eq!(shown(&wb, vcx, "K12"), "15");
        let set = |vcx: &mut VisualTestContext, text: &str| {
            let mut sets = seen::sets().into_iter();
            let (_, _, set) = sets.find(|(_, a, _)| a.label == "Spin").unwrap();
            wb.update_in(vcx, |wb, window, cx| set(wb, text, window, cx));
            vcx.run_until_parked();
        };
        set(vcx, "40");
        assert_eq!(shown(&wb, vcx, "K12"), "40");
        set(vcx, "4000");
        assert_eq!(shown(&wb, vcx, "K12"), "50");
    }

    /// Ctrl+Alt+5 goes to the objects, and Tab from one to the next; a
    /// control that is reached says it has the keyboard.
    #[gpui::test]
    fn objects_are_reached_from_the_keyboard(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let reached = |vcx: &mut VisualTestContext, keys: &str| {
            vcx.simulate_keystrokes(keys);
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| {
                wb.state.selected_drawing().map(|d| d.name.clone())
            })
        };
        let names = wb.read_with(vcx, |wb, _| {
            let names = wb.state.drawings().map(|d| d.name.clone());
            names.collect::<Vec<_>>()
        });
        assert_eq!(reached(vcx, "ctrl-alt-5").as_ref(), Some(&names[0]));
        let current = seen::last_frame().into_iter().filter(|a| a.current).count();
        assert_eq!(current, 1);
        assert_eq!(reached(vcx, "ctrl-alt-5").as_ref(), Some(&names[0]));
        assert_eq!(reached(vcx, "tab").as_ref(), Some(&names[1]));
        assert_eq!(reached(vcx, "escape"), None);
    }
}
