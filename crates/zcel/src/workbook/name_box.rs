//! The name box left of the formula bar. It shows the selection, or the
//! name standing for it; typing a reference or a name and pressing Enter
//! goes there, and typing a new name defines it for the selection.

use gpui::{
    App, Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use zcel_core::TextBuffer;

use super::document::Notice;
use super::{
    Backspace, Cancel, Confirm, Copy, Cut, Delete, End, HEADER_W, Home, JumpLeft, JumpRight,
    MoveLeft, MoveRight, NAME_BOX_W, Paste, SelectAll, TabNext, TabPrev, Workbook, colors,
    with_caret,
};

const NAME_BOX_CONTEXT: &str = "NameBox";

/// The name box while it is being typed in.
pub(super) struct NameBox {
    buffer: TextBuffer,
    /// The whole text is selected, as when the box opens: typing replaces
    /// it and Backspace clears it.
    selected: bool,
}

impl NameBox {
    fn edit(&mut self, f: fn(&mut TextBuffer)) {
        self.selected = false;
        f(&mut self.buffer);
    }

    /// Types `text`, replacing the whole text while it is selected.
    fn insert(&mut self, text: &str) {
        if std::mem::take(&mut self.selected) {
            self.buffer = TextBuffer::default();
        }
        self.buffer.insert(text);
    }

    /// Backspace or Delete: clears a selected text, else edits.
    fn erase(&mut self, f: fn(&mut TextBuffer)) {
        if std::mem::take(&mut self.selected) {
            self.buffer = TextBuffer::default();
        } else {
            f(&mut self.buffer);
        }
    }
}

impl Workbook {
    /// Puts the caret in the name box with its text selected (F5, or a
    /// click on the box). An edit in progress is committed first.
    pub(super) fn open_name_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        self.name_box = Some(NameBox {
            buffer: TextBuffer::new(self.state.name_box_text()),
            selected: true,
        });
        window.focus(&self.name_box_focus);
        cx.notify();
    }

    /// Closes the name box, going to (or defining) what it holds if `go`.
    /// When that fails the box stays open with the reason in the status bar.
    fn close_name_box(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name_box) = self.name_box.take() else {
            return;
        };
        if go {
            let mut result = Ok(());
            self.update(cx, |s| result = s.name_box_enter(name_box.buffer.text()));
            if let Err(e) = result {
                self.notice = Some(Notice::error(e));
                self.name_box = Some(name_box);
                window.focus(&self.name_box_focus);
                cx.notify();
                return;
            }
        }
        window.focus(&self.focus);
        cx.notify();
    }

    /// Clicking anywhere else abandons what was typed, as in other
    /// spreadsheets.
    pub(super) fn close_blurred_name_box(&mut self, window: &Window) {
        if self.name_box.is_some() && !self.name_box_focus.is_focused(window) {
            self.name_box = None;
        }
    }

    pub(super) fn render_name_box(&self, cx: &mut Context<Self>) -> Div {
        let field = div()
            .w(px(HEADER_W + NAME_BOX_W))
            .h_full()
            .px_2()
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .border_r_1()
            .border_color(colors::header_border())
            .cursor_text();

        let Some(name_box) = &self.name_box else {
            let text = SharedString::from(self.state.name_box_text());
            return field.child(text).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_name_box(window, cx);
                }),
            );
        };

        let content = if name_box.selected {
            div()
                .bg(colors::selection_bg())
                .child(SharedString::from(name_box.buffer.text().to_owned()))
        } else {
            with_caret(name_box.buffer.split_at_cursor())
        };
        let field = field
            .key_context(NAME_BOX_CONTEXT)
            .track_focus(&self.name_box_focus)
            .bg(gpui::white())
            .border_2()
            .border_color(colors::accent())
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
            )
            .on_key_down(cx.listener(Self::name_box_key_down))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.close_name_box(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_name_box(false, window, cx)),
            )
            .on_action(Self::name_box_listener::<Backspace>(
                |b| {
                    b.erase(TextBuffer::backspace);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<Delete>(
                |b| {
                    b.erase(TextBuffer::delete);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<MoveLeft>(
                |b| {
                    b.edit(TextBuffer::move_left);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<MoveRight>(
                |b| {
                    b.edit(TextBuffer::move_right);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<Home>(
                |b| {
                    b.edit(TextBuffer::move_home);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<JumpLeft>(
                |b| {
                    b.edit(TextBuffer::move_home);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<End>(
                |b| {
                    b.edit(TextBuffer::move_end);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<JumpRight>(
                |b| {
                    b.edit(TextBuffer::move_end);
                },
                cx,
            ))
            .on_action(Self::name_box_listener::<SelectAll>(
                |b| b.selected = true,
                cx,
            ));
        field
            .on_action(cx.listener(|this, _: &Paste, _, cx| {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let (Some(name_box), Some(line)) = (
                    &mut this.name_box,
                    text.as_deref().and_then(|t| t.lines().next()),
                ) {
                    name_box.insert(line.trim());
                    cx.notify();
                }
            }))
            // Keep these from reaching the grid while typing here.
            .on_action(cx.listener(|_, _: &Copy, _, _| {}))
            .on_action(cx.listener(|_, _: &Cut, _, _| {}))
            .on_action(cx.listener(|_, _: &TabNext, _, _| {}))
            .on_action(cx.listener(|_, _: &TabPrev, _, _| {}))
    }

    /// A listener that edits the open name box with `f` when action `A`
    /// fires.
    fn name_box_listener<A: gpui::Action>(
        f: fn(&mut NameBox),
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, _, cx| {
            if let Some(name_box) = &mut this.name_box {
                f(name_box);
                cx.notify();
            }
        })
    }

    fn name_box_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.platform {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        if let Some(name_box) = &mut self.name_box {
            name_box.insert(text);
        }
        cx.stop_propagation();
        cx.notify();
    }
}
