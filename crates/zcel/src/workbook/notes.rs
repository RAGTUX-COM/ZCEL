//! Notes in the window: a red mark on cells that have one, the note shown
//! when the pointer rests on its cell, and the note bar for writing or
//! removing the active cell's note.

use gpui::{
    App, Context, Div, FocusHandle, KeyBinding, KeyDownEvent, MenuItem, MouseButton,
    MouseDownEvent, SharedString, Window, actions, div, prelude::*, px, rgb,
};
use zcel_core::{CellRef, Note, TextBuffer};

use super::document::Notice;
use super::{
    Backspace, CONTEXT, Cancel, Confirm, Copy, Cut, Delete, End, Home, JumpLeft, JumpRight,
    MoveLeft, MoveRight, Paste, SelectAll, TabNext, TabPrev, Workbook, colors, with_caret,
};

actions!(zcel, [EditNote, DeleteNote]);

const ROW_H: f32 = 32.;
const FIELD_W: f32 = 480.;
const FIELD_CONTEXT: &str = "NoteField";
/// Width of the note shown on hover.
const POPUP_W: f32 = 240.;
/// Side of the red mark in a cell's corner.
const MARK: f32 = 6.;

/// The bar under the formula bar for writing the active cell's note.
pub(super) struct NoteBar {
    open: bool,
    text: TextBuffer,
    focus: FocusHandle,
}

impl NoteBar {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            open: false,
            text: TextBuffer::default(),
            focus: cx.focus_handle(),
        }
    }

    /// Height the bar takes from the grid.
    pub(super) fn height(&self) -> f32 {
        if self.open { ROW_H } else { 0. }
    }
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Note…", EditNote),
        MenuItem::action("Delete Note", DeleteNote),
    ]
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("shift-f2", EditNote, Some(CONTEXT))]
}

impl Workbook {
    /// Opens the note bar on the active cell's note, or empty for a new
    /// one. A threaded comment is shown but cannot be edited.
    pub(super) fn open_note_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let active = self.state.active();
        if self.state.note_at(active).is_some_and(|n| n.threaded) {
            self.notice = Some(Notice::info(
                "Threaded comments can\u{2019}t be edited in zcel yet".to_owned(),
            ));
            cx.notify();
            return;
        }
        let text = self
            .state
            .note_at(active)
            .map(|n| n.text.clone())
            .unwrap_or_default();
        self.notes.text = TextBuffer::new(text);
        self.notes.open = true;
        window.focus(&self.notes.focus);
        cx.notify();
    }

    fn close_note_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.open = false;
        window.focus(&self.focus);
        cx.notify();
    }

    /// Puts the bar's text on the active cell as its note and closes the
    /// bar; empty text takes the note off.
    fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.notes.text.text().to_owned();
        let mut result = Ok(());
        self.update(cx, |s| result = s.set_note(&text));
        match result {
            Ok(()) => self.close_note_bar(window, cx),
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn delete_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut result = Ok(false);
        self.update(cx, |s| result = s.delete_note());
        match result {
            Ok(true) => {}
            Ok(false) => {
                self.notice = Some(Notice::info("The active cell has no note".to_owned()));
            }
            Err(e) => self.notice = Some(Notice::error(e)),
        }
        if self.notes.open {
            self.close_note_bar(window, cx);
        }
        cx.notify();
    }

    /// Remembers which cell the pointer is over, redrawing when that
    /// changes what note is shown.
    pub(super) fn hover_cell(&mut self, cell: CellRef, cx: &mut Context<Self>) {
        if self.hover == Some(cell) {
            return;
        }
        let shown = |c: Option<CellRef>| c.is_some_and(|c| self.state.note_at(c).is_some());
        let redraw = shown(self.hover) || shown(Some(cell));
        self.hover = Some(cell);
        if redraw {
            cx.notify();
        }
    }

    /// The note actions, which work wherever the focus is.
    pub(super) fn note_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &EditNote, window, cx| {
            this.open_note_bar(window, cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteNote, window, cx| {
            this.delete_note(window, cx);
        }))
    }

    // ---- Marks on the grid ---------------------------------------------

    /// Whether `cell` is drawn where it is: not scrolled under frozen rows
    /// or columns, and not hidden.
    fn note_on_screen(&self, cell: CellRef) -> bool {
        let (origin, frozen) = (self.state.origin(), self.state.frozen());
        let under = (cell.row >= frozen.rows && cell.row < origin.row)
            || (cell.col >= frozen.cols && cell.col < origin.col);
        !under && !self.state.is_row_hidden(cell.row) && !self.state.is_col_hidden(cell.col)
    }

    /// A red mark in the corner of every cell with a note, and the note of
    /// the cell the pointer rests on, positioned in the cell area.
    pub(super) fn note_marks(&self, (w, h): (f32, f32)) -> Vec<Div> {
        let mut out = Vec::new();
        let Some(notes) = self.state.book.notes(self.state.sheet()) else {
            return out;
        };
        for (&cell, note) in notes {
            if !self.note_on_screen(cell) {
                continue;
            }
            let (x, y) = (self.col_x(cell.col), self.row_y(cell.row));
            if x > w || y > h {
                continue;
            }
            let right = x + self.state.col_width(cell.col);
            out.push(
                div()
                    .absolute()
                    .left(px(right - MARK - 1.))
                    .top(px(y + 1.))
                    .w(px(MARK))
                    .h(px(MARK))
                    .bg(if note.threaded {
                        rgb(0x7b3fd4)
                    } else {
                        colors::error()
                    }),
            );
            if self.hover == Some(cell) {
                let left = if right + 4. + POPUP_W <= w {
                    right + 4.
                } else {
                    (x - 4. - POPUP_W).max(0.)
                };
                out.push(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(y))
                        .w(px(POPUP_W))
                        .p_2()
                        .bg(rgb(0xffffe1))
                        .border_1()
                        .border_color(colors::header_border())
                        .shadow_md()
                        .text_xs()
                        .text_color(colors::text())
                        .child(note_body(note)),
                );
            }
        }
        out
    }

    // ---- Rendering -------------------------------------------------------

    pub(super) fn render_note_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.notes.open {
            return None;
        }
        let has_note = self.state.note_at(self.state.active()).is_some();
        let row = Self::row("Note")
            .child(self.render_note_field(window, cx))
            .child(div().w(px(8.)))
            .child(self.find_button("Save", true, cx, |this, window, cx| {
                this.save_note(window, cx)
            }))
            .child(
                self.find_button("Delete", has_note, cx, |this, window, cx| {
                    this.delete_note(window, cx)
                }),
            )
            .child(div().flex_1())
            .child(self.find_button("\u{d7}", true, cx, |this, window, cx| {
                this.close_note_bar(window, cx)
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .bg(colors::header_bg())
                .border_b_1()
                .border_color(colors::header_border())
                .child(row),
        )
    }

    fn render_note_field(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let focus = self.notes.focus.clone();
        let focused = focus.is_focused(window);
        let buffer = &self.notes.text;
        let content = if focused {
            with_caret(buffer.split_at_cursor())
        } else if buffer.text().is_empty() {
            div().text_color(colors::muted()).child("Text of the note")
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };
        div()
            .key_context(FIELD_CONTEXT)
            .track_focus(&focus)
            .w(px(FIELD_W))
            .h(px(ROW_H - 8.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(gpui::white())
            .border_1()
            .border_color(if focused {
                colors::accent()
            } else {
                colors::header_border()
            })
            .cursor_text()
            .child(content)
            .on_action(Self::note_edit_listener::<Backspace>(
                TextBuffer::backspace,
                cx,
            ))
            .on_action(Self::note_edit_listener::<Delete>(TextBuffer::delete, cx))
            .on_action(Self::note_edit_listener::<MoveLeft>(
                TextBuffer::move_left,
                cx,
            ))
            .on_action(Self::note_edit_listener::<MoveRight>(
                TextBuffer::move_right,
                cx,
            ))
            .on_action(Self::note_edit_listener::<Home>(TextBuffer::move_home, cx))
            .on_action(Self::note_edit_listener::<JumpLeft>(
                TextBuffer::move_home,
                cx,
            ))
            .on_action(Self::note_edit_listener::<End>(TextBuffer::move_end, cx))
            .on_action(Self::note_edit_listener::<JumpRight>(
                TextBuffer::move_end,
                cx,
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.notes.focus);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::note_field_key_down))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.save_note(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_note_bar(window, cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let Some(text) = text {
                    this.notes.text.insert(text.trim_end());
                    cx.notify();
                }
            }))
            // Keep these from reaching the grid while typing here.
            .on_action(cx.listener(|_, _: &Copy, _, _| {}))
            .on_action(cx.listener(|_, _: &Cut, _, _| {}))
            .on_action(cx.listener(|_, _: &SelectAll, _, _| {}))
            .on_action(cx.listener(|_, _: &TabNext, _, _| {}))
            .on_action(cx.listener(|_, _: &TabPrev, _, _| {}))
    }

    /// A listener that edits the note text with `f` when action `A` fires.
    fn note_edit_listener<A: gpui::Action>(
        f: fn(&mut TextBuffer),
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, _, cx| {
            f(&mut this.notes.text);
            cx.notify();
        })
    }

    fn note_field_key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        self.notes.text.insert(text);
        cx.stop_propagation();
        cx.notify();
    }
}

/// A note as shown on hover: the author in bold, the text line by line,
/// and each reply of a threaded comment after it.
fn note_body(note: &Note) -> Div {
    let mut body = div().flex().flex_col().gap_1();
    body = body.child(entry(note.author.as_deref(), None, &note.text));
    for reply in &note.replies {
        body = body.child(
            div()
                .pt_1()
                .border_t_1()
                .border_color(colors::header_border())
                .child(entry(
                    reply.author.as_deref(),
                    reply.date.as_deref(),
                    &reply.text,
                )),
        );
    }
    body
}

fn entry(author: Option<&str>, date: Option<&str>, text: &str) -> Div {
    let mut el = div().flex().flex_col();
    let heading = match (author, date) {
        (Some(a), Some(d)) => Some(format!("{a}  {}", d.get(..10).unwrap_or(d))),
        (Some(a), None) => Some(a.to_owned()),
        (None, Some(d)) => Some(d.get(..10).unwrap_or(d).to_owned()),
        (None, None) => None,
    };
    if let Some(heading) = heading {
        el = el.child(
            div()
                .font_weight(gpui::FontWeight::BOLD)
                .child(SharedString::from(heading)),
        );
    }
    for line in text.lines() {
        el = el.child(div().child(SharedString::from(line.to_owned())));
    }
    el
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_bindings_parse() {
        assert_eq!(key_bindings().len(), 1);
    }
}
