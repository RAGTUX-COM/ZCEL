//! View > Custom Views: the list of the workbook's views, to show, add
//! and delete, and Add View (`state/custom_views.rs`).

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, Window, WindowBounds,
    actions, div, prelude::*, px,
};
use zcel_core::TextBuffer;

use super::dialog_field::{column, error_line, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, widgets};
use crate::state::GridState;

actions!(zcel, [OpenCustomViews]);

const DIALOG_W: f32 = 326.;
const LIST_H: f32 = 118.;
const ADD_W: f32 = 290.;

/// The list of views, by name.
pub(super) struct CustomViewsDialog {
    /// Each view's name and id.
    views: Vec<(String, String)>,
    picked: usize,
}

pub(super) struct AddViewDialog {
    pub(super) name: TextBuffer,
    print: bool,
    hidden: bool,
    error: Option<String>,
}

impl CustomViewsDialog {
    fn of(state: &GridState, picked: usize) -> Self {
        let mut views: Vec<(String, String)> = state
            .book
            .custom_views()
            .iter()
            .map(|v| (v.name.clone(), v.id.clone()))
            .collect();
        views.sort_by_key(|(name, _)| name.to_lowercase());
        let picked = picked.min(views.len().saturating_sub(1));
        Self { views, picked }
    }

    fn id(&self) -> Option<String> {
        self.views.get(self.picked).map(|(_, id)| id.clone())
    }
}

/// Where `window` is, as a view in a file says it: in pixels.
fn window_place(window: &Window) -> Vec<(String, String)> {
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
    };
    let mut out = Vec::new();
    if maximized {
        out.push(("maximized".to_owned(), "1".to_owned()));
    }
    let scale = window.scale_factor();
    for (key, length) in [
        ("xWindow", bounds.origin.x),
        ("yWindow", bounds.origin.y),
        ("windowWidth", bounds.size.width),
        ("windowHeight", bounds.size.height),
    ] {
        let pixels = (f32::from(length) * scale).round() as i32;
        out.push((key.to_owned(), pixels.to_string()));
    }
    out
}

impl Workbook {
    pub(super) fn custom_view_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &OpenCustomViews, window, cx| {
            // Excel has no custom views in a workbook with a table.
            if this.state.book.custom_views_allowed() {
                let form = Form::CustomViews(CustomViewsDialog::of(&this.state, 0));
                this.open_form(form, window, cx);
            }
        }))
    }

    fn pick_view(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(Form::CustomViews(d)) = &mut self.forms.dialog {
            d.picked = at;
            cx.notify();
        }
    }

    /// Show, or with no view to show, Add.
    fn show_picked_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CustomViews(d)) = &self.forms.dialog else {
            return;
        };
        let Some(id) = d.id() else {
            self.open_add_view(window, cx);
            return;
        };
        self.close_form(window, cx);
        self.update(cx, |s| s.show_custom_view(&id));
    }

    fn delete_picked_view(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CustomViews(d)) = &self.forms.dialog else {
            return;
        };
        let (picked, Some(id)) = (d.picked, d.id()) else {
            return;
        };
        self.apply(cx, |s| s.delete_custom_view(&id));
        let left = CustomViewsDialog::of(&self.state, picked);
        self.forms.dialog = Some(Form::CustomViews(left));
    }

    fn open_add_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = Form::AddView(AddViewDialog {
            name: TextBuffer::default(),
            print: true,
            hidden: true,
            error: None,
        });
        self.show_form(form, None, window, cx);
    }

    fn edit_add_view(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AddViewDialog)) {
        if let Some(Form::AddView(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_add_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::AddView(d)) = &mut self.forms.dialog else {
            return;
        };
        let name = d.name.text().trim().to_owned();
        if name.is_empty() {
            d.error = Some("Type a name for the view.".to_owned());
            cx.notify();
            return;
        }
        let (print, hidden) = (d.print, d.hidden);
        let place = window_place(window);
        self.close_form(window, cx);
        self.update(cx, |s| s.add_custom_view(&name, print, hidden, place));
    }

    pub(super) fn custom_views_panel(
        &self,
        d: &CustomViewsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = dialog::label("Vie&ws:");
        let rows: Vec<_> = d
            .views
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                let name = SharedString::from(name.clone());
                let picked = d.picked == i;
                let option = dialog::option(
                    div(),
                    i,
                    name.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| {
                        this.pick_view(i, cx);
                    },
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(name)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.pick_view(i, cx);
                            if event.click_count >= 2 {
                                this.show_picked_view(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let list = widgets::list_box("Views", LIST_H).children(rows);
        let close = dialog::button("&Close", cx, Self::close_form);
        let (show, add, delete) = if d.views.is_empty() {
            (
                dialog::disabled_button("&Show"),
                dialog::default_button("&Add...", cx, Self::open_add_view),
                dialog::disabled_button("&Delete"),
            )
        } else {
            (
                dialog::default_button("&Show", cx, Self::show_picked_view),
                dialog::button("&Add...", cx, Self::open_add_view),
                dialog::button("&Delete", cx, Self::delete_picked_view),
            )
        };
        let buttons = [show, close, add, delete].map(|b| b.min_w(px(controls::BUTTON_W)));
        self.form_panel("Custom Views", DIALOG_W, window, cx)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(column().flex_1().min_w_0().gap_1().child(label).child(list))
                    .child(column().flex_none().gap_2().mt_6().children(buttons)),
            )
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.show_picked_view(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    pub(super) fn add_view_panel(
        &self,
        d: &AddViewDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = dialog::label("&Name:");
        let name = self.dialog_field(
            TextTarget::Form,
            "Name",
            d.name.text(),
            true,
            d.error.is_some(),
            window,
            cx,
            |_, _, _| {},
        );
        let include = dialog::group(
            "Include in view",
            [
                dialog::checkbox("&Print settings", d.print, cx, |this, _, cx| {
                    this.edit_add_view(cx, |d| d.print = !d.print);
                }),
                dialog::checkbox(
                    "Hidden &rows, columns and filter settings",
                    d.hidden,
                    cx,
                    |this, _, cx| this.edit_add_view(cx, |d| d.hidden = !d.hidden),
                ),
            ],
        )
        .flex_col()
        .items_start()
        .gap_0p5();
        self.form_panel("Add View", ADD_W, window, cx)
            .child(row().gap_2().child(label).child(name.flex_1()))
            .child(div().mt_2().child("Include in view"))
            .child(include.mt_1().ml_2())
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_add_view),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_add_view(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn views_are_added_shown_and_deleted(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let zoom = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                assert!(wb.forms.dialog.is_none());
                (wb.state.zoom() * 100.).round()
            })
        };
        let set_zoom = |vcx: &mut VisualTestContext, zoom: f32| {
            wb.update(vcx, |wb, cx| wb.update(cx, |s| s.set_zoom(zoom)));
        };
        let listed = || -> Vec<String> {
            seen::last_frame()
                .into_iter()
                .filter(|a| a.role == Role::ListBoxOption)
                .map(|a| a.label.to_string())
                // The ribbon's cell styles are options too.
                .filter(|name| ["Big", "Small"].contains(&&**name))
                .collect()
        };
        // With no view yet Enter adds one, which needs a name.
        set_zoom(vcx, 0.7);
        vcx.dispatch_action(OpenCustomViews);
        vcx.simulate_keystrokes("enter enter");
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_some()));
        vcx.simulate_input("Small");
        vcx.simulate_keystrokes("alt-p enter");
        assert_eq!(zoom(vcx), 70.);
        wb.read_with(vcx, |wb, _| {
            let [view] = wb.state.book.custom_views() else {
                panic!("one view");
            };
            assert_eq!(
                (&*view.name, view.print, view.hidden),
                ("Small", false, true)
            );
            assert!(view.other.iter().any(|(k, _)| k == "windowWidth"));
        });
        set_zoom(vcx, 2.);
        vcx.dispatch_action(OpenCustomViews);
        vcx.simulate_keystrokes("alt-a");
        vcx.simulate_input("Big");
        vcx.simulate_keystrokes("enter");
        vcx.dispatch_action(OpenCustomViews);
        vcx.run_until_parked();
        assert_eq!(listed(), ["Big", "Small"]);
        vcx.simulate_keystrokes("down enter");
        assert_eq!(zoom(vcx), 70.);
        vcx.dispatch_action(OpenCustomViews);
        vcx.simulate_keystrokes("enter");
        assert_eq!(zoom(vcx), 200.);
        vcx.dispatch_action(OpenCustomViews);
        vcx.simulate_keystrokes("alt-d");
        vcx.run_until_parked();
        assert_eq!(listed(), ["Small"]);
        vcx.simulate_keystrokes("escape");
        assert_eq!(zoom(vcx), 200.);
    }

    #[gpui::test]
    fn a_workbook_with_a_table_has_none(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, "A1".parse().unwrap(), "n").unwrap();
        book.set_input(sheet, "A2".parse().unwrap(), "1").unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let open = |vcx: &mut VisualTestContext| {
            vcx.dispatch_action(OpenCustomViews);
            wb.read_with(vcx, |wb, _| wb.forms.dialog.is_some())
        };
        vcx.dispatch_action(super::super::tables::InsertTable);
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert_eq!(wb.state.book.tables().len(), 1));
        assert!(!open(vcx));
        wb.update(vcx, |wb, cx| wb.update(cx, GridState::undo));
        assert!(open(vcx));
    }
}
