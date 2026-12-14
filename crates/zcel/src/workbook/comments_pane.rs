//! The Comments pane (Review > Show Comments): the threads of the sheet
//! shown, each in a card with its comments, a box to reply in and its
//! commands, docked at the right (`task_pane.rs`; Excel's measures are in
//! `docs/design.md`, 3.17). As in Excel it lists threaded comments, not
//! notes. A card's commands are the ones the cell's menu has, run on the
//! card's cell: each selects the cell and is one undo step.

use gpui::accesskit::Role;
use gpui::{
    Context, Div, ElementId, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use zcel_core::{CellRef, Note, TextBuffer};

use super::a11y_shell::Access;
use super::controls::{self, Button};
use super::document::Notice;
use super::notes::{NewComment, entry};
use super::task_pane::{self, PaneId};
use super::text_input::{Surface, TextTarget};
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, LINE_H, Workbook, colors, dialog};
use crate::state::GridState;

/// Room between the pane's top row and the cards, and between cards.
const CARD_GAP: f32 = 12.;
/// A card's padding, and the height of its reply box (3.17).
const CARD_PAD: f32 = 9.;
const REPLY_H: f32 = 33.;

/// How many threads the pane lists, in Excel's words.
pub(super) fn count_label(threads: usize) -> String {
    match threads {
        0 => "No comments on this sheet".to_owned(),
        1 => "1 item".to_owned(),
        n => format!("{n} items"),
    }
}

/// The threads among a sheet's notes, in the order of their cells: row
/// by row. Notes are not comments and are left out, as Excel's pane
/// leaves them.
pub(super) fn threads<'a>(
    notes: impl IntoIterator<Item = (&'a CellRef, &'a Note)>,
) -> Vec<(CellRef, &'a Note)> {
    let mut found: Vec<(CellRef, &Note)> = notes
        .into_iter()
        .filter(|(_, note)| note.threaded)
        .map(|(cell, note)| (*cell, note))
        .collect();
    found.sort_by_key(|(cell, _)| (cell.row, cell.col));
    found
}

/// What a card is read as: whose thread it is and where.
pub(super) fn card_name(cell: CellRef, note: &Note) -> String {
    match note.author.as_deref() {
        Some(author) => format!("Comment thread at {cell} by {author}"),
        None => format!("Comment thread at {cell}"),
    }
}

impl Workbook {
    /// Runs a command of a card on its cell: the cell is selected, as a
    /// press on the card selects it, and what the command refuses is
    /// said.
    pub(super) fn on_thread(
        &mut self,
        cell: CellRef,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState) -> Result<(), String>,
    ) {
        let mut result = Ok(());
        self.update(cx, |s| {
            s.select(cell, false);
            result = f(s);
        });
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
            cx.notify();
        }
    }

    /// Posts the reply typed in the card of `reply_at`.
    fn post_reply(&mut self, cx: &mut Context<Self>) {
        let Some(cell) = self.task_panes.reply_at else {
            return;
        };
        let text = self.task_panes.reply.text().to_owned();
        if text.trim().is_empty() {
            return;
        }
        let before = self.state.revision();
        self.on_thread(cell, cx, |s| s.reply_mentioning(&text, &[]));
        if self.state.revision() != before {
            self.task_panes.reply = TextBuffer::default();
        }
    }

    /// The text being typed in the pane: the reply of the card that has
    /// the caret.
    pub(super) fn reply_buffer(&mut self) -> Option<&mut TextBuffer> {
        self.task_panes
            .reply_at
            .is_some()
            .then_some(&mut self.task_panes.reply)
    }

    pub(super) fn reply_buffer_ref(&self) -> Option<&TextBuffer> {
        self.task_panes
            .reply_at
            .is_some()
            .then_some(&self.task_panes.reply)
    }

    /// Makes the reply box of the card at `cell` the one typed in. The
    /// text typed for another card is dropped with it.
    pub(super) fn enter_reply(&mut self, cell: CellRef, cx: &mut Context<Self>) {
        if self.task_panes.reply_at != Some(cell) {
            self.task_panes.reply = TextBuffer::default();
            self.task_panes.reply_at = Some(cell);
        }
        cx.notify();
    }

    /// The reply box of the card at `cell`.
    fn reply_field(&self, cell: CellRef, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let current = self.task_panes.reply_at == Some(cell);
        let active =
            current && self.task_panes.focus.is_focused(window) && !self.dialog_keys.on_control();
        let content = if active {
            self.text_view(Surface::Field(TextTarget::CommentReply), LINE_H, window, cx)
        } else if current && !self.task_panes.reply.text().is_empty() {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(self.task_panes.reply.text().to_owned()))
        } else {
            div().text_color(colors::fg3()).child("Reply")
        };
        let content = div().w_full().child(content).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.task_panes.focus, cx);
                this.dialog_keys.enter_field();
                let same = this.task_panes.reply_at == Some(cell);
                this.enter_reply(cell, cx);
                if same {
                    this.text_mouse_down(
                        Surface::Field(TextTarget::CommentReply),
                        event,
                        window,
                        cx,
                    );
                }
            }),
        );
        let text = if current {
            self.task_panes.reply.text().to_owned()
        } else {
            String::new()
        };
        let el = dialog::field(
            content,
            &format!("Reply to {cell}"),
            &text,
            false,
            current,
            cx,
            // Tab, or a screen reader's SetFocus, which moves only the
            // ring: the keyboard comes into the pane with it.
            move |this, window, cx| {
                window.focus(&this.task_panes.focus, cx);
                this.enter_reply(cell, cx);
            },
        );
        controls::text_field(el, active, false)
            .h(px(REPLY_H))
            .w_full()
    }

    /// The card of the thread at `cell`: where it is, its commands, its
    /// comments and its reply box.
    fn comment_card(
        &self,
        index: usize,
        cell: CellRef,
        note: &Note,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let at = cell.to_string();
        let active = self.state.active() == cell;
        let go = task_pane::button(
            ("comment-go", index),
            Access::new(Role::Button, format!("Go to {at}")),
            Button::Subtle { on: false },
            cx,
            move |this, _, cx| this.on_thread(cell, cx, |_| Ok(())),
        )
        .type_caption()
        .text_color(colors::fg2())
        .child(SharedString::from(at.clone()));
        let resolve = if note.done { "Reopen" } else { "Resolve" };
        let resolve = task_pane::button(
            ("comment-resolve", index),
            Access::new(Role::Button, format!("{resolve} thread at {at}")),
            Button::Subtle { on: false },
            cx,
            move |this, _, cx| this.on_thread(cell, cx, |s| s.toggle_thread_done().map(|_| ())),
        )
        .child(resolve);
        let delete = task_pane::button(
            ("comment-delete", index),
            Access::new(Role::Button, format!("Delete thread at {at}")),
            Button::Subtle { on: false },
            cx,
            move |this, _, cx| this.on_thread(cell, cx, |s| s.delete_thread_comment(0)),
        )
        .child("Delete");
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(go)
            .child(div().flex().items_center().child(resolve).child(delete));
        let mut comments = div().flex().flex_col().gap(px(tokens::SPACE_4));
        if note.done {
            comments = comments.child(div().text_color(colors::fg3()).child("Resolved"));
        }
        comments = comments.child(entry(
            note.author.as_deref(),
            note.date.as_deref(),
            &note.text,
        ));
        for reply in &note.replies {
            comments = comments.child(
                div()
                    .pt(px(tokens::SPACE_4))
                    .border_t_1()
                    .border_color(colors::stroke1())
                    .child(entry(
                        reply.author.as_deref(),
                        reply.date.as_deref(),
                        &reply.text,
                    )),
            );
        }
        // A resolved thread takes no replies until it is reopened.
        let reply = (!note.done).then(|| self.reply_field(cell, window, cx));
        Access::new(Role::Group, card_name(cell, note))
            .apply(div().id(("comment-card", index)))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(tokens::SPACE_6))
            .p(px(CARD_PAD))
            .bg(colors::bg1())
            .border_1()
            .border_color(if active {
                colors::brand_stroke()
            } else {
                colors::stroke1()
            })
            .radius_medium()
            .child(head)
            .child(comments)
            .children(reply)
    }

    /// The Comments pane.
    pub(super) fn render_comments_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sheet = self.state.sheet();
        let notes = self.state.book.notes(sheet).cloned().unwrap_or_default();
        let found = threads(&notes);
        // The thread replied to may have gone (deleted, another sheet).
        if let Some(at) = self.task_panes.reply_at
            && !found.iter().any(|(cell, note)| *cell == at && !note.done)
        {
            self.task_panes.reply_at = None;
        }
        let scroll = self.task_panes.scroll.clone();
        let new_id = ElementId::from("comments-new");
        let (top, cards) = dialog::scrolled(&scroll, || {
            let new = task_pane::button(
                new_id.clone(),
                Access::new(Role::Button, "New Comment"),
                Button::Standard,
                cx,
                |this, window, cx| {
                    // The comment is typed in the bar over the grid, for
                    // the active cell.
                    this.leave_task_pane(window, cx);
                    window.dispatch_action(Box::new(NewComment), cx);
                },
            )
            .child("New");
            let top = div()
                .mt(px(task_pane::BODY_INSET))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_12))
                .child(new)
                .child(
                    Access::new(Role::Label, count_label(found.len()))
                        .apply(div().id("comments-count"))
                        .text_color(colors::fg2())
                        .child(SharedString::from(count_label(found.len()))),
                );
            let cards: Vec<Stateful<Div>> = found
                .iter()
                .enumerate()
                .map(|(i, (cell, note))| self.comment_card(i, *cell, note, window, cx))
                .collect();
            (top, cards)
        });
        let list = Access::new(Role::List, "Comment threads")
            .apply(div().id("comment-threads"))
            .mt(px(CARD_GAP))
            .flex()
            .flex_col()
            .gap(px(CARD_GAP))
            .children(cards);
        let body = task_pane::body("comments-body")
            .track_scroll(&scroll)
            .child(top)
            .child(list);
        let focus = self.task_panes.focus.clone();
        let pane = self
            .task_pane(PaneId::Comments, &focus, Some(new_id), window, cx)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                // Enter presses the control the ring is on; in a reply
                // box it posts the reply.
                if this.dialog_keys.on_control() {
                    this.dialog_space(window, cx);
                } else {
                    this.post_reply(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_task_pane(window, cx);
            }));
        self.text_keys(pane, TextTarget::CommentReply, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn thread(author: &str, text: &str) -> Note {
        Note {
            threaded: true,
            ..Note::new(text, Some(author))
        }
    }

    #[test]
    fn the_pane_lists_threads_row_by_row_and_no_notes() {
        let mut notes = BTreeMap::new();
        notes.insert(CellRef::new(4, 0), thread("Lee", "third"));
        notes.insert(CellRef::new(1, 5), thread("Dana", "second"));
        notes.insert(CellRef::new(1, 1), thread("Kim", "first"));
        notes.insert(CellRef::new(0, 0), Note::new("a note", Some("Kim")));
        let found = threads(&notes);
        let texts: Vec<&str> = found.iter().map(|(_, n)| n.text.as_str()).collect();
        assert_eq!(texts, ["first", "second", "third"]);
        assert!(threads(&BTreeMap::new()).is_empty());
    }

    #[test]
    fn the_count_is_worded_as_excels() {
        assert_eq!(count_label(0), "No comments on this sheet");
        assert_eq!(count_label(1), "1 item");
        assert_eq!(count_label(12), "12 items");
    }

    #[test]
    fn a_card_is_named_by_its_cell_and_author() {
        let cell = CellRef::new(1, 5);
        assert_eq!(
            card_name(cell, &thread("Dana", "x")),
            "Comment thread at F2 by Dana"
        );
        let anonymous = Note {
            threaded: true,
            ..Note::new("x", None)
        };
        assert_eq!(card_name(cell, &anonymous), "Comment thread at F2");
    }
}
