//! Notes and threaded comments in the window: a mark on cells that have
//! one, the note or thread shown when the pointer rests on its cell, and
//! the note bar for writing the active cell's note, or starting, replying
//! to or editing its thread. While the bar works on a thread, the thread
//! is shown beside its cell.

use gpui::{
    App, Context, Div, FocusHandle, KeyBinding, MenuItem, SharedString, Stateful, Window, actions,
    div, prelude::*, px,
};
use zcel_core::{CellRef, Note, TextBuffer};

use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{
    CONTEXT, Cancel, Confirm, FillSelection, LINE_H, MoveDown, MoveUp, SelectDown, SelectUp,
    TabNext, TabPrev, Workbook, colors,
};
use crate::workbook::tokens::{self, TokenStyle};

actions!(
    zcel,
    [
        EditNote,
        DeleteNote,
        NewComment,
        ReplyToComment,
        EditComment,
        DeleteComment,
        ResolveComment
    ]
);

const ROW_H: f32 = 32.;
/// The most lines the bar grows to; longer text scrolls in the field.
const MAX_LINES: usize = 6;
const FIELD_W: f32 = 480.;
const FIELD_CONTEXT: &str = "NoteField";
/// The keys that save the bar's text, Enter breaking the line.
const SAVE_KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd+Return"
} else {
    "Ctrl+Enter"
};
/// Width of the note shown on hover.
const POPUP_W: f32 = 240.;
/// Side of the mark in a cell's corner.
const MARK: f32 = 6.;

/// What the note bar is writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarMode {
    /// The active cell's note.
    Note,
    /// The first comment of a new thread.
    NewComment,
    /// A reply to the active cell's thread.
    Reply,
    /// A comment of the active cell's thread: 0 is the first.
    Edit(usize),
}

impl BarMode {
    fn label(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::NewComment => "Comment",
            Self::Reply => "Reply",
            Self::Edit(_) => "Edit",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Note => "Text of the note",
            Self::NewComment => "Start a conversation",
            Self::Reply => "Reply",
            Self::Edit(_) => "Text of the comment",
        }
    }
}

/// The bar under the formula bar for writing the active cell's note or
/// comment.
pub(super) struct NoteBar {
    open: bool,
    mode: BarMode,
    pub(super) text: TextBuffer,
    /// The people picked from the list `@` offers, by person id: posted,
    /// the comment mentions them where it has their names.
    mentioned: Vec<String>,
    pub(super) focus: FocusHandle,
}

impl NoteBar {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            open: false,
            mode: BarMode::Note,
            text: TextBuffer::default(),
            mentioned: Vec::new(),
            focus: cx.focus_handle(),
        }
    }

    /// Height the bar takes from the grid: a row, and a line more for
    /// each line of text after the first, up to [`MAX_LINES`].
    pub(super) fn height(&self) -> f32 {
        if self.open {
            ROW_H + self.extra_lines() as f32 * LINE_H
        } else {
            0.
        }
    }

    fn extra_lines(&self) -> usize {
        extra_lines(self.text.text())
    }

    /// Whether the bar is open on a thread.
    fn on_thread(&self) -> bool {
        self.open && self.mode != BarMode::Note
    }
}

/// The lines the bar grows by for `text`: one for each line after the
/// first, up to [`MAX_LINES`] in all.
fn extra_lines(text: &str) -> usize {
    text.split('\n').count().clamp(1, MAX_LINES) - 1
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Note…", EditNote),
        MenuItem::action("Delete Note", DeleteNote),
        MenuItem::separator(),
        MenuItem::action("New Comment…", NewComment),
        MenuItem::action("Reply to Comment…", ReplyToComment),
        MenuItem::action("Edit Comment…", EditComment),
        MenuItem::action("Resolve or Reopen Thread", ResolveComment),
        MenuItem::action("Delete Thread", DeleteComment),
    ]
}

/// The cell menu's entries for the note or thread on the active cell.
pub(super) fn context_items(note: Option<&Note>) -> Vec<MenuItem> {
    match note {
        None => vec![
            MenuItem::action("New Note", EditNote),
            MenuItem::action("New Comment", NewComment),
        ],
        Some(n) if !n.threaded => vec![
            MenuItem::action("Edit Note", EditNote),
            MenuItem::action("Delete Note", DeleteNote),
        ],
        Some(n) => vec![
            MenuItem::action("Reply to Comment", ReplyToComment),
            MenuItem::action("Edit Comment", EditComment),
            MenuItem::action(
                if n.done {
                    "Reopen Thread"
                } else {
                    "Resolve Thread"
                },
                ResolveComment,
            ),
            MenuItem::action("Delete Thread", DeleteComment),
        ],
    }
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("shift-f2", EditNote, Some(CONTEXT))]
}

impl Workbook {
    /// Opens the note bar on the active cell's note, or empty for a new
    /// one. On a thread it opens for a reply, as Shift+F2 does in Excel.
    pub(super) fn open_note_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let threaded = self
            .state
            .note_at(self.state.active())
            .is_some_and(|n| n.threaded);
        let mode = if threaded {
            BarMode::Reply
        } else {
            BarMode::Note
        };
        self.open_bar(mode, window, cx);
    }

    /// Opens the note bar to write what `mode` says, if the active cell
    /// allows it: a note or new thread on a cell without the other, a
    /// reply or edit on a thread.
    fn open_bar(&mut self, mode: BarMode, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let note = self.state.note_at(self.state.active());
        let threaded = note.is_some_and(|n| n.threaded);
        let (mode, text) = match mode {
            BarMode::Note if threaded => {
                return self.tell("The active cell has a threaded comment", cx);
            }
            BarMode::Note => (mode, note.map(|n| n.text.clone()).unwrap_or_default()),
            BarMode::NewComment if threaded => (BarMode::Reply, String::new()),
            BarMode::NewComment if note.is_some() => {
                return self.tell(
                    "The active cell has a note; a cell has one or the other",
                    cx,
                );
            }
            BarMode::NewComment => (mode, String::new()),
            _ if !threaded => return self.tell("The active cell has no threaded comment", cx),
            BarMode::Reply => (mode, String::new()),
            BarMode::Edit(_) => match self.state.comment_to_edit(self.state.active()) {
                Ok((index, text)) => (BarMode::Edit(index), text),
                Err(e) => return self.tell(&e, cx),
            },
        };
        self.notes.mode = mode;
        self.notes.text = TextBuffer::new(text);
        self.notes.mentioned.clear();
        self.notes.open = true;
        window.focus(&self.notes.focus, cx);
        cx.notify();
    }

    /// While editing a comment, opens the user's comment before it (or
    /// with `later`, after it) in the same thread instead. What was typed
    /// in the bar and not saved is dropped.
    fn step_own_comment(&mut self, later: bool, window: &mut Window, cx: &mut Context<Self>) {
        let BarMode::Edit(index) = self.notes.mode else {
            return;
        };
        if let Some((index, text)) =
            self.state
                .adjacent_own_comment(self.state.active(), index, later)
        {
            self.notes.mode = BarMode::Edit(index);
            self.notes.text = TextBuffer::new(text);
            window.focus(&self.notes.focus, cx);
            cx.notify();
        }
    }

    fn tell(&mut self, text: &str, cx: &mut Context<Self>) {
        self.notice = Some(Notice::info(text.to_owned()));
        cx.notify();
    }

    fn close_note_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Puts the bar's text where its mode says and closes the bar. Empty
    /// text takes a note off.
    fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.notes.text.text().to_owned();
        let mode = self.notes.mode;
        let people = std::mem::take(&mut self.notes.mentioned);
        let mut result = Ok(());
        self.update(cx, |s| {
            result = match mode {
                BarMode::Note => s.set_note(&text),
                BarMode::NewComment => s.start_thread_mentioning(&text, &people),
                BarMode::Reply => s.reply_mentioning(&text, &people),
                BarMode::Edit(index) => s.edit_comment_mentioning(index, &text, &people),
            }
        });
        match result {
            Ok(()) => self.close_note_bar(window, cx),
            Err(e) => {
                self.notes.mentioned = people;
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    /// The bar's Delete: the note, or the comment being edited (the whole
    /// thread for its first).
    fn delete_in_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.notes.mode {
            BarMode::Note => self.delete_note(window, cx),
            BarMode::Edit(index) => self.delete_comment(index, window, cx),
            BarMode::NewComment | BarMode::Reply => {}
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

    /// Deletes a comment of the active cell's thread, the whole thread
    /// for the first.
    fn delete_comment(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.delete_thread_comment(index));
        if let Err(e) = result {
            self.notice = Some(Notice::info(e));
        }
        if self.notes.open {
            self.close_note_bar(window, cx);
        }
        cx.notify();
    }

    fn toggle_resolved(&mut self, cx: &mut Context<Self>) {
        let mut result = Ok(false);
        self.update(cx, |s| result = s.toggle_thread_done());
        self.notice = Some(match result {
            Ok(true) => Notice::info("Thread resolved".to_owned()),
            Ok(false) => Notice::info("Thread reopened".to_owned()),
            Err(e) => Notice::info(e),
        });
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

    /// The note and comment actions, which work wherever the focus is.
    pub(super) fn note_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &EditNote, window, cx| {
            this.open_note_bar(window, cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteNote, window, cx| {
            this.delete_note(window, cx);
        }))
        .on_action(cx.listener(|this, _: &NewComment, window, cx| {
            this.open_bar(BarMode::NewComment, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ReplyToComment, window, cx| {
            this.open_bar(BarMode::Reply, window, cx);
        }))
        .on_action(cx.listener(|this, _: &EditComment, window, cx| {
            this.open_bar(BarMode::Edit(0), window, cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteComment, window, cx| {
            this.delete_comment(0, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ResolveComment, _, cx| {
            this.toggle_resolved(cx);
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

    /// A mark in the corner of every cell with a note or thread, and the
    /// note of the cell the pointer rests on, or the thread the note bar is
    /// working on, positioned in the cell area.
    pub(super) fn note_marks(&self, (w, h): (f32, f32)) -> Vec<Div> {
        let mut out = Vec::new();
        // Boxes go over every mark, so they are put after them.
        let mut boxes = Vec::new();
        let Some(notes) = self.state.book.notes(self.state.sheet()) else {
            return out;
        };
        let card = self.notes.on_thread().then(|| self.state.active());
        let editing = match self.notes.mode {
            BarMode::Edit(index) => Some(index),
            _ => None,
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
                    .bg(match (note.threaded, note.done) {
                        (true, true) => colors::fg3(),
                        (true, false) => colors::thread_mark(),
                        (false, _) => colors::danger_fg(),
                    }),
            );
            let shown = note.shape.is_some_and(|b| b.visible) && !note.threaded;
            if self.hover == Some(cell) || card == Some(cell) || shown {
                // A note's box goes where the file placed it, at its size;
                // a new note's, and a thread's card, beside the cell.
                let placed = self.state.note_box_rect(cell);
                let (left, top, width) = match placed {
                    Some(r) => (r.x, r.y, r.w.max(MARK)),
                    None if right + 4. + POPUP_W <= w => (right + 4., y, POPUP_W),
                    None => ((x - 4. - POPUP_W).max(0.), y, POPUP_W),
                };
                boxes.push(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(width))
                        .when_some(placed, |d, r| d.h(px(r.h.max(MARK))).overflow_hidden())
                        .p_2()
                        .bg(colors::note_bg())
                        .border_1()
                        .border_color(colors::stroke1())
                        .elevation(tokens::SHADOW8)
                        .type_body()
                        .text_color(colors::fg1())
                        .child(note_body(note, editing.filter(|_| card == Some(cell)))),
                );
            }
        }
        out.extend(boxes);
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
        let mode = self.notes.mode;
        let can_delete = match mode {
            BarMode::Note => self.state.note_at(self.state.active()).is_some(),
            BarMode::Edit(_) => true,
            BarMode::NewComment | BarMode::Reply => false,
        };
        let delete = match mode {
            BarMode::Edit(0) => "Delete Thread",
            _ => "Delete",
        };
        let row = Self::row(mode.label())
            .h(px(self.notes.height()))
            .child(self.render_note_field(window, cx))
            .child(div().w(px(8.)))
            .child(self.find_button("Save", true, cx, |this, window, cx| {
                this.save_note(window, cx)
            }))
            .child(
                self.find_button(delete, can_delete, cx, |this, window, cx| {
                    this.delete_in_bar(window, cx)
                }),
            );
        // Editing, the user steps through any of their own comments.
        let row = match mode {
            BarMode::Edit(index) => {
                let at = self.state.active();
                let earlier = self.state.adjacent_own_comment(at, index, false).is_some();
                let later = self.state.adjacent_own_comment(at, index, true).is_some();
                row.child(div().w(px(8.)))
                    .child(
                        self.find_button("Earlier", earlier, cx, |this, window, cx| {
                            this.step_own_comment(false, window, cx)
                        }),
                    )
                    .child(self.find_button("Later", later, cx, |this, window, cx| {
                        this.step_own_comment(true, window, cx)
                    }))
            }
            _ => row,
        };
        let row = row.child(div().flex_1()).child(self.find_button(
            "\u{d7}",
            true,
            cx,
            |this, window, cx| this.close_note_bar(window, cx),
        ));
        Some(
            div()
                .flex()
                .flex_col()
                .bg(colors::bg4())
                .border_b_1()
                .border_color(colors::stroke1())
                .child(row),
        )
    }

    /// The people offered for the mention being typed in the bar, if one
    /// is: in a comment, with `@` before the caret.
    fn mention_offers(&self) -> Vec<(String, String)> {
        if !self.notes.on_thread() {
            return Vec::new();
        }
        let buffer = &self.notes.text;
        match crate::state::mention_query(buffer.text(), buffer.cursor()) {
            Some((_, query)) => self.state.mention_candidates(query),
            None => Vec::new(),
        }
    }

    /// Completes the mention being typed to `name`, to mention that person
    /// when the comment is posted.
    fn pick_mention(
        &mut self,
        id: String,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let buffer = &self.notes.text;
        let cursor = buffer.cursor();
        let Some((at, _)) = crate::state::mention_query(buffer.text(), cursor) else {
            return;
        };
        let (text, caret) = crate::state::complete_mention(buffer.text(), at, cursor, name);
        self.notes.text = TextBuffer::new(text);
        self.notes.text.move_to(caret, false);
        if !self.notes.mentioned.contains(&id) {
            self.notes.mentioned.push(id);
        }
        window.focus(&self.notes.focus, cx);
        cx.notify();
    }

    /// The list of people `@` offers, under the bar's field.
    fn render_mention_offers(&self, cx: &mut Context<Self>) -> Option<Div> {
        let offers = self.mention_offers();
        if offers.is_empty() {
            return None;
        }
        let rows = offers.into_iter().enumerate().map(|(i, (id, name))| {
            let label = SharedString::from(format!("@{name}"));
            div()
                .id(("mention", i))
                .px_2()
                .py_1()
                .when(i == 0, |d| d.bg(colors::text_selection()))
                .hover(|d| d.bg(colors::text_selection()))
                .cursor_pointer()
                .child(label)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.pick_mention(id.clone(), &name, window, cx);
                    }),
                )
        });
        Some(
            div().absolute().top_full().left_0().child(gpui::deferred(
                gpui::anchored().child(
                    div()
                        .min_w(px(200.))
                        .py_1()
                        .flex()
                        .flex_col()
                        .bg(colors::bg1())
                        .border_1()
                        .border_color(colors::stroke_accessible())
                        .radius_medium()
                        .elevation(tokens::SHADOW16)
                        .text_color(colors::fg1())
                        .type_body()
                        .children(rows),
                ),
            )),
        )
    }

    fn render_note_field(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = self.notes.focus.clone();
        let focused = focus.is_focused(window);
        let buffer = &self.notes.text;
        let content = if focused {
            self.text_view(Surface::Field(TextTarget::Note), LINE_H, window, cx)
        } else if buffer.text().is_empty() {
            div().text_color(colors::fg3()).child(format!(
                "{} ({SAVE_KEYS} to save)",
                self.notes.mode.placeholder()
            ))
        } else {
            let mut lines = div().flex().flex_col();
            for line in buffer.text().split('\n') {
                lines = lines.child(
                    div()
                        .h(px(LINE_H))
                        .whitespace_nowrap()
                        .child(SharedString::from(line.to_owned())),
                );
            }
            lines
        };
        let el = div()
            .key_context(FIELD_CONTEXT)
            .track_focus(&focus)
            .w(px(FIELD_W))
            .h(px(ROW_H - 8. + self.notes.extra_lines() as f32 * LINE_H))
            .px_1()
            .flex()
            .when(self.notes.extra_lines() == 0, |d| d.items_center())
            .when(self.notes.extra_lines() > 0, |d| d.items_start().pt_1())
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if focused {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_text()
            .child(content)
            // As in Excel's comment box, Enter breaks the line (so does
            // Alt+Enter, as in a cell) and Ctrl+Enter, Cmd+Return on a
            // Mac, posts the comment or saves the note: the keys the
            // grid binds to Confirm and to filling the selection.
            .on_action(cx.listener(|this, _: &Confirm, _, cx| {
                this.edit_text_of(TextTarget::Note, cx, |b| b.insert("\n"));
            }))
            .on_action(
                cx.listener(|this, _: &FillSelection, window, cx| this.save_note(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_note_bar(window, cx)))
            // Up and Down move between the lines of the text, not the grid.
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.edit_text_of(TextTarget::Note, cx, |b| {
                    b.move_line(true, false);
                });
            }))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.edit_text_of(TextTarget::Note, cx, |b| {
                    b.move_line(false, false);
                });
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.edit_text_of(TextTarget::Note, cx, |b| {
                    b.move_line(true, true);
                });
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.edit_text_of(TextTarget::Note, cx, |b| {
                    b.move_line(false, true);
                });
            }))
            // Keep these from reaching the grid while typing here.
            // Tab takes the first person offered for a mention.
            .on_action(cx.listener(|this, _: &TabNext, window, cx| {
                if let Some((id, name)) = this.mention_offers().into_iter().next() {
                    this.pick_mention(id, &name, window, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &TabPrev, _, _| {}));
        let offers = focused.then(|| self.render_mention_offers(cx)).flatten();
        // The bar's field has GPUI's focus itself.
        let el = super::dialog::field(el, "Note", buffer.text(), false, false, cx, |_, _, _| {});
        self.text_field(el, TextTarget::Note, cx)
            .relative()
            .children(offers)
    }
}

/// A note as shown on hover: the author in bold, the text line by line,
/// and for a thread the date, each reply after it, and whether it is
/// resolved. The comment being edited, `editing` (0 is the first), is
/// marked at its side.
fn note_body(note: &Note, editing: Option<usize>) -> Div {
    let mut body = div().flex().flex_col().gap_1();
    if note.threaded && note.done {
        body = body.child(
            div()
                .text_color(colors::fg3())
                .child(SharedString::from("Resolved")),
        );
    }
    let mark = |el: Div, i: usize| {
        el.when(editing == Some(i), |d| {
            d.pl_1().border_l_2().border_color(colors::brand_stroke())
        })
    };
    body = body.child(mark(
        entry(note.author.as_deref(), note.date.as_deref(), &note.text),
        0,
    ));
    for (i, reply) in note.replies.iter().enumerate() {
        body = body.child(
            div()
                .pt_1()
                .border_t_1()
                .border_color(colors::stroke1())
                .child(mark(
                    entry(reply.author.as_deref(), reply.date.as_deref(), &reply.text),
                    i + 1,
                )),
        );
    }
    body
}

/// A comment's heading: its author and when it was written, in local
/// time (the file stamps UTC).
fn heading(author: Option<&str>, date: Option<&str>) -> Option<String> {
    let date = date.map(zcel_core::comment_time_shown);
    match (author, date) {
        (Some(a), Some(d)) => Some(format!("{a}  {d}")),
        (Some(a), None) => Some(a.to_owned()),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    }
}

fn entry(author: Option<&str>, date: Option<&str>, text: &str) -> Div {
    let mut el = div().flex().flex_col();
    let heading = heading(author, date);
    if let Some(heading) = heading {
        el = el.child(div().semibold().child(SharedString::from(heading)));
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

    #[test]
    fn the_bar_grows_with_the_lines_of_its_text() {
        assert_eq!(extra_lines(""), 0);
        assert_eq!(extra_lines("one line"), 0);
        assert_eq!(extra_lines("one\ntwo"), 1);
        assert_eq!(extra_lines("a\n\n\n"), 3, "empty lines count");
        assert_eq!(extra_lines(&"x\n".repeat(20)), MAX_LINES - 1);
    }

    #[test]
    fn the_cell_menu_offers_what_the_cell_allows() {
        let labels = |note: Option<&Note>| context_items(note).len();
        assert_eq!(labels(None), 2);
        assert_eq!(labels(Some(&Note::new("x", None))), 2);
        let thread = Note {
            threaded: true,
            ..Note::new("x", None)
        };
        assert_eq!(labels(Some(&thread)), 4);
    }

    #[test]
    fn headings_show_when_in_local_time() {
        let stamp = "2026-11-13T19:04:17.76";
        let local = zcel_core::comment_time_shown(stamp);
        assert_eq!(local.len(), 16, "date and time to the minute: {local}");
        assert_eq!(
            heading(Some("Ada"), Some(stamp)),
            Some(format!("Ada  {local}"))
        );
        assert_eq!(heading(None, Some(stamp)), Some(local));
        assert_eq!(heading(Some("Ada"), None).as_deref(), Some("Ada"));
        assert_eq!(heading(None, None), None);
    }
}
