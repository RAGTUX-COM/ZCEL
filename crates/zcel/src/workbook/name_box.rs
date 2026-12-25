//! The name box, the first of the formula bar's three boxes. It shows the
//! selection, or the name standing for it; typing a reference or a name and pressing Enter
//! goes there, and typing a new name defines it for the selection.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px,
};
use zcel_core::TextBuffer;

use super::a11y_shell::{Access, Press, on_set_text};
use super::document::Notice;
use super::formula_bar::{BOX_H, TEXT_PAD};
use super::text_input::{Surface, TextTarget};
use super::tokens::TokenStyle;
use super::{Cancel, Confirm, LINE_H, Redo, TabNext, TabPrev, Undo, Workbook, colors};

const NAME_BOX_CONTEXT: &str = "NameBox";

impl Workbook {
    /// Puts the caret in the name box with its text selected (F5, or a
    /// click on the box), so typing replaces it. An edit in progress is
    /// committed first.
    pub(super) fn open_name_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let mut buffer = TextBuffer::new(self.state.name_box_text());
        buffer.select_all();
        self.name_box = Some(buffer);
        window.focus(&self.name_box_focus, cx);
        cx.notify();
    }

    /// Closes the name box, going to (or defining) what it holds if `go`.
    /// When that fails the box stays open with the reason in the status bar.
    fn close_name_box(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buffer) = self.name_box.take() else {
            return;
        };
        if go {
            let mut result = Ok(());
            self.update(cx, |s| result = s.name_box_enter(buffer.text()));
            if let Err(e) = result {
                self.notice = Some(Notice::error(e));
                self.name_box = Some(buffer);
                window.focus(&self.name_box_focus, cx);
                cx.notify();
                return;
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Clicking anywhere else abandons what was typed, as in other
    /// spreadsheets.
    pub(super) fn close_blurred_name_box(&mut self, window: &Window) {
        if self.name_box.is_some() && !self.name_box_focus.is_focused(window) {
            self.name_box = None;
        }
    }

    /// The name box: a text field named "Name Box" whose value is the
    /// selection's reference or name, or what is typed in it. It has the
    /// focus while it is open.
    pub(super) fn render_name_box(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let text = match &self.name_box {
            Some(buffer) => buffer.text().to_owned(),
            None => self.state.name_box_text(),
        };
        let field = Access::new(Role::TextInput, "Name Box")
            .value(text.clone())
            .editable()
            .apply(div().id("name-box"));
        let enter: Press = Rc::new(|this, window, cx| {
            if this.name_box.is_none() {
                this.open_name_box(window, cx);
            } else {
                window.focus(&this.name_box_focus, cx);
            }
        });
        let field = on_set_text(field, cx, enter)
            .w(px(self.formula_bar.name_w))
            .h(px(BOX_H))
            .pl(px(TEXT_PAD))
            .flex()
            .flex_none()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .bg(colors::bg1())
            .hairline(window)
            .border_color(colors::stroke1())
            .radius_medium()
            .cursor_text();

        if self.name_box.is_none() {
            let text = SharedString::from(text);
            return field
                .justify_between()
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .child(text)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_name_box(window, cx);
                            }),
                        ),
                )
                .child(self.render_name_dropdown_button(cx));
        }

        let field = field
            .key_context(NAME_BOX_CONTEXT)
            .track_focus(&self.name_box_focus)
            .border_color(colors::stroke_focus())
            .child(self.text_view(Surface::Field(TextTarget::NameBox), LINE_H, window, cx))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.close_name_box(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_name_box(false, window, cx)),
            )
            // Keep these from reaching the grid while typing here.
            .on_action(cx.listener(|_, _: &TabNext, _, _| {}))
            .on_action(cx.listener(|_, _: &TabPrev, _, _| {}))
            .on_action(cx.listener(|_, _: &Undo, _, _| {}))
            .on_action(cx.listener(|_, _: &Redo, _, _| {}));
        self.text_field(field, TextTarget::NameBox, cx)
    }
}
