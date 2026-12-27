//! The Selection pane (Page Layout > Arrange, and the tabs of a selected
//! object): the drawings of the sheet by name, the front one first, to be
//! selected, named, hidden and shown, and moved forward and backward,
//! docked at the right (`task_pane.rs`).

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    ClickEvent, Context, Div, ElementId, KeyDownEvent, SharedString, Stateful, Window, actions,
    div, prelude::*, px,
};
use zcel_core::{DrawingId, TextBuffer};

use super::a11y_shell::{Access, Press, on_press};
use super::chrome::icon;
use super::controls::{self, Button};
use super::dialog_keys::Kind;
use super::task_pane::{self, PaneId};
use super::text_input::TextTarget;
use super::tokens;
use super::{Cancel, Confirm, EditCell, SaveAs, Workbook, colors, dialog};
use crate::state::GridState;

actions!(zcel, [ToggleSelectionPane]);

const ROW_ID: &str = "object-row";
const ROW_H: f32 = 28.;
const EYE: f32 = 24.;

/// What the pane of a window keeps: the row the keyboard is on, and the
/// name being typed.
#[derive(Default)]
pub(super) struct ObjectsUi {
    lit: Option<DrawingId>,
    pub(super) naming: Option<(DrawingId, TextBuffer)>,
}

impl Workbook {
    pub(super) fn selection_pane_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleSelectionPane, window, cx| {
            this.toggle_task_pane(PaneId::Selection, window, cx);
        }))
    }

    /// Selects the drawing of a row, or with `add` adds it to those that
    /// are or takes it from them, and brings it into view.
    fn pick_object(&mut self, id: DrawingId, add: bool, cx: &mut Context<Self>) {
        self.task_panes.objects.lit = Some(id);
        self.update(cx, |s| {
            if add {
                s.toggle_drawing(id);
            } else {
                s.select_drawing(Some(id));
            }
        });
    }

    fn name_object(&mut self, id: DrawingId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drawing) = self.state.book.drawing(self.state.sheet(), id) else {
            return;
        };
        let mut name = TextBuffer::new(drawing.name.clone());
        name.select_all();
        self.task_panes.objects.naming = Some((id, name));
        self.dialog_keys.enter_field();
        let focus = self.task_panes.focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Ends the typing of a name, which is the drawing's from now on.
    fn named_object(&mut self, cx: &mut Context<Self>) {
        if let Some((id, name)) = self.task_panes.objects.naming.take() {
            self.start_on_row(id);
            self.update(cx, |s| {
                s.name_drawing(id, name.text());
            });
            cx.notify();
        }
    }

    fn start_on_row(&mut self, id: DrawingId) {
        self.dialog_keys.start_on(row_id(id));
    }

    /// The drawing whose row has the keyboard.
    fn lit_object(&self) -> Option<DrawingId> {
        let on_row = matches!(self.focused_stop_kind(), Some(Kind::Row { .. }));
        self.task_panes.objects.lit.filter(|_| on_row)
    }

    fn object_row(
        &self,
        (index, count): (usize, usize),
        (id, name, hidden): (DrawingId, SharedString, bool),
        selected: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW_H))
            .w_full();
        if let Some((_, text)) = self
            .task_panes
            .objects
            .naming
            .as_ref()
            .filter(|(at, _)| *at == id)
        {
            let text = text.text().to_owned();
            let current = !self.dialog_keys.on_control();
            let target = TextTarget::ObjectName;
            let label = format!("Name of {name}");
            let field = self.dialog_field(
                target,
                &label,
                &text,
                current,
                false,
                window,
                cx,
                |this, _, cx| {
                    this.dialog_keys.enter_field();
                    cx.notify();
                },
            );
            return row.child(div().flex_1().child(field));
        }
        let select: Press = Rc::new(move |this, _, cx| {
            this.task_panes.objects.lit = Some(id);
            cx.notify();
        });
        let lit = self
            .task_panes
            .objects
            .lit
            .or(self.state.selected_drawing().map(|d| d.id));
        let kind = Kind::Row {
            selected: lit == Some(id),
            list: 0,
        };
        let element = row_id(id);
        let (focused, stop) = dialog::stop(&element, kind, false, select);
        let go: Press = Rc::new(move |this, _, cx| this.pick_object(id, false, cx));
        let access = Access::new(Role::ListBoxOption, name.clone())
            .selected(selected)
            .current(focused)
            .place(index, count)
            .description(if hidden { "Hidden" } else { "Shown" });
        let el = on_press(
            dialog::focusable(access.apply(div().id(element)), &stop, cx),
            cx,
            go,
        );
        let label = dialog::revealed(controls::list_row(el, selected, focused), focused)
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .px_2()
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    this.name_object(id, window, cx);
                    return;
                }
                let keys = event.modifiers();
                this.pick_object(id, keys.control || keys.platform, cx);
            }))
            .child(div().truncate().child(name.clone()));
        let what = if hidden { "Show" } else { "Hide" };
        // No stop of the keyboard, whose keys stay in the list: Ctrl+Shift+S
        // is Excel's for it.
        let toggle: Press = Rc::new(move |this, _, cx| {
            this.update(cx, |s| {
                s.show_drawing(id, hidden);
            });
        });
        let press = toggle.clone();
        let eye = Access::new(Role::Button, format!("{what} {name}"))
            .apply(div().id(("object-eye", u64::from(id.0))));
        let eye = controls::button(
            on_press(eye, cx, toggle),
            Button::Subtle { on: false },
            false,
            false,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| press(this, window, cx)))
        .size(px(EYE))
        .child(icon(
            if hidden { "eye_off" } else { "eye" },
            tokens::ICON,
            colors::fg2(),
        ));
        row.child(label).child(eye)
    }

    pub(super) fn render_selection_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = self.task_panes.focus.clone();
        let selected = self.state.selected_drawings();
        // The front one first, as Excel lists them.
        let all: Vec<(DrawingId, SharedString, bool)> = self
            .state
            .drawings()
            .rev()
            .map(|d| (d.id, d.name.clone().into(), d.hidden))
            .collect();
        let gone = |id: &DrawingId| !all.iter().any(|(d, _, _)| d == id);
        let ui = &mut self.task_panes.objects;
        ui.lit = ui.lit.filter(|id| !gone(id));
        ui.naming.take_if(|(id, _)| gone(id));
        let count = all.len();
        let wide = |label: &'static str, cx: &mut Context<Self>, shown: bool| {
            dialog::button(label, cx, move |this, _, cx| {
                this.update(cx, |s| {
                    s.show_drawings(shown);
                });
            })
        };
        let step = |id: &'static str, label, picture, forward: bool, cx: &mut Context<Self>| {
            task_pane::button(
                id,
                Access::new(Role::Button, label),
                Button::Subtle { on: false },
                cx,
                move |this, _, cx| {
                    this.update(cx, |s| {
                        s.step_drawings(forward);
                    });
                },
            )
            .size(px(EYE))
            .child(icon(picture, tokens::ICON, colors::fg2()))
        };
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px(px(task_pane::BODY_INSET))
            .mt(px(task_pane::BODY_INSET))
            .child(wide("Show All", cx, true))
            .child(wide("Hide All", cx, false))
            .child(div().flex_1())
            .child(step(
                "object-forward",
                "Bring Forward",
                "arrow_up",
                true,
                cx,
            ))
            .child(step(
                "object-backward",
                "Send Backward",
                "arrow_down",
                false,
                cx,
            ));
        dialog::new_set();
        let rows: Vec<Div> = all
            .into_iter()
            .enumerate()
            .map(|(i, object)| {
                let on = selected.contains(&object.0);
                self.object_row((i, count), object, on, window, cx)
            })
            .collect();
        let empty = (count == 0).then(|| {
            Access::new(Role::Label, "No objects on this sheet")
                .apply(div().id("no-objects"))
                .p_2()
                .text_color(colors::fg3())
                .child("No objects on this sheet")
        });
        let list = Access::new(Role::ListBox, "Objects on this sheet")
            .apply(task_pane::body("object-list"))
            .mt_1()
            .children(rows)
            .children(empty);
        let first = selected.last().map(|id| row_id(*id));
        let pane = self
            .task_pane(PaneId::Selection, &focus, first, window, cx)
            .child(tools)
            .child(list)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.task_panes.objects.naming.is_some() && !this.dialog_keys.on_control() {
                    this.named_object(cx);
                } else if let Some(id) = this.lit_object() {
                    this.pick_object(id, false, cx);
                } else {
                    this.dialog_space(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &SaveAs, _, cx| {
                if let Some(id) = this.lit_object() {
                    let hidden = |s: &GridState| s.drawings().any(|d| d.id == id && d.hidden);
                    this.update(cx, |s| {
                        let shown = hidden(s);
                        s.show_drawing(id, shown);
                    });
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &EditCell, window, cx| {
                if let Some(id) = this.lit_object() {
                    this.name_object(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                match this.task_panes.objects.naming.take() {
                    Some((id, _)) => {
                        this.start_on_row(id);
                        cx.notify();
                    }
                    None => this.leave_task_pane(window, cx),
                }
            }))
            // Space, which is typing and no command, selects the row; with
            // Ctrl it adds it.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key == "space"
                    && let Some(id) = this.lit_object()
                {
                    this.pick_object(id, keystroke.modifiers.control, cx);
                    cx.stop_propagation();
                }
            }));
        self.text_keys(pane, TextTarget::ObjectName, cx)
    }
}

fn row_id(id: DrawingId) -> ElementId {
    ElementId::from((ROW_ID, u64::from(id.0)))
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, size};
    use zcel_core::Book;
    use zcel_core::shape::gallery::by_label;

    use super::*;
    use crate::state::Rect;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn rows() -> Vec<(String, bool, bool)> {
        let is_row = |a: &&Access| a.role == Role::ListBoxOption && a.place.is_some();
        seen::last_frame()
            .iter()
            .filter(is_row)
            .map(|a| (a.label.to_string(), a.selected == Some(true), a.current))
            .collect()
    }

    #[gpui::test]
    fn the_pane_selects_names_hides_and_orders(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            wb.update(cx, |s| {
                for (n, label) in ["Oval", "Rectangle", "Diamond"].into_iter().enumerate() {
                    let rect = Rect {
                        x: 20. + 100. * n as f32,
                        y: 20.,
                        w: 60.,
                        h: 40.,
                    };
                    s.insert_shape(by_label(label).unwrap(), rect, (false, false));
                }
            });
        });
        vcx.dispatch_action(ToggleSelectionPane);
        vcx.run_until_parked();
        let row = |name: &str, on: bool| (name.to_owned(), on, on);
        // The front one first, and the keyboard on the selected one.
        assert_eq!(
            rows(),
            [
                row("Diamond 1", true),
                row("Rectangle 1", false),
                row("Oval 1", false)
            ]
        );
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        assert!(rows()[1].2, "{:?}", rows());
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(rows()[1], row("Rectangle 1", true));
        // F2 names it.
        vcx.simulate_keystrokes("f2");
        vcx.run_until_parked();
        vcx.simulate_input("Box");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(rows()[1].0, "Box");
        // Ctrl+Shift+S hides it and shows it again.
        let hidden = |wb: &Workbook| wb.state.drawings().filter(|d| d.hidden).count();
        for left in [1, 0] {
            vcx.simulate_keystrokes(crate::workbook::primary("shift-s"));
            vcx.run_until_parked();
            assert_eq!(wb.read_with(vcx, |wb, _| hidden(wb)), left);
        }
        // Ctrl+Space adds another, and both go behind.
        vcx.simulate_keystrokes("down ctrl-space");
        vcx.run_until_parked();
        let selected = |wb: &Workbook| wb.state.selected_drawings().len();
        assert_eq!(wb.read_with(vcx, |wb, _| selected(wb)), 2);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                assert!(!s.step_drawings(false));
                assert!(s.step_drawings(true));
            });
        });
        vcx.run_until_parked();
        let names: Vec<_> = rows().into_iter().map(|r| r.0).collect();
        assert_eq!(names, ["Box", "Oval 1", "Diamond 1"]);
    }
}
