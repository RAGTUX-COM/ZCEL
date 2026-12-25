//! Notes and threaded comments in the grid: putting a note on the active
//! cell or taking it off, and starting, answering, editing, resolving and
//! deleting a thread there, each as an undoable step.

use std::cell::RefCell;

use zcel_core::{
    Anchor, Book, BoxCorner, CellRange, CellRef, EMU_PER_PIXEL, Follows, Marker, Note, NoteBox,
    NoteSnapshot, SheetId,
};

use super::{Change, GridState, Rect};

/// Notes to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct NoteStep(NoteSnapshot);

impl NoteStep {
    pub(super) fn capture(state: &GridState) -> Self {
        Self(state.book.note_snapshot())
    }

    /// Puts these notes back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        Self(book.restore_notes(self.0))
    }
}

thread_local! {
    /// The user name of Options, for every window: they share the thread.
    static USER_NAME: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Has new notes, comments and workbooks be by `name`, or by the system's
/// account.
pub(crate) fn set_user_name(name: Option<String>) {
    USER_NAME.set(name);
}

/// Who new notes and workbooks are by: the user name of Options, as in
/// Excel, and the system's account until there is one.
pub(crate) fn account_name() -> Option<String> {
    USER_NAME.with_borrow(Clone::clone).or_else(|| {
        std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .filter(|u| !u.trim().is_empty())
    })
}

/// Who new comments in a thread are by. A thread needs a name; Excel signs
/// in as "Author" when it has none.
pub(crate) fn comment_author() -> String {
    account_name().unwrap_or_else(|| "Author".to_owned())
}

/// The size of a new note's box in pixels at 100%: 104 by 61.5 points.
const NOTE_W: i64 = 138;
const NOTE_H: i64 = 82;

fn marker(c: BoxCorner) -> Marker {
    Marker::new(
        c.col,
        i64::from(c.dx) * EMU_PER_PIXEL,
        c.row,
        i64::from(c.dy) * EMU_PER_PIXEL,
    )
}

/// The place of a note's box as a drawing's is written.
fn box_anchor(b: NoteBox) -> Anchor {
    Anchor::TwoCell {
        from: marker(b.from),
        to: marker(b.to),
        follows: Follows::Stay,
        size: None,
    }
}

const THREADED: &str = "This cell has a threaded comment; use the comment commands";
const NOT_THREADED: &str = "The active cell has no threaded comment";
const NO_TEXT: &str = "A comment needs some text";
const NO_COMMENT: &str = "The thread has no such comment";
const NOT_YOURS: &str = "You can only edit your own comments";

/// Refuses empty text for a comment.
fn needs_text(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        Err(NO_TEXT.to_owned())
    } else {
        Ok(())
    }
}

/// The most people offered for a mention being typed.
const MAX_CANDIDATES: usize = 6;

/// A mention being typed before `cursor` in `text`: where its `@` is and
/// what follows it. The `@` starts the text or a word; what follows is on
/// one line and does not start with a space.
pub fn mention_query(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = text.get(..cursor)?;
    let at = before.rfind('@')?;
    let starts_word = before[..at]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || "([{\"'".contains(c));
    let query = &before[at + 1..];
    let fits = !query.contains('\n') && !query.starts_with(' ') && query.chars().count() <= 40;
    (starts_word && fits).then_some((at, query))
}

/// `text` with the mention typed from byte `at` to `cursor` completed to
/// `@` and `name` and a space, and where the caret goes after it.
pub fn complete_mention(text: &str, at: usize, cursor: usize, name: &str) -> (String, usize) {
    let done = format!("@{name} ");
    let rest = text[cursor..].strip_prefix(' ').unwrap_or(&text[cursor..]);
    (format!("{}{done}{rest}", &text[..at]), at + done.len())
}

/// Who wrote comment `index` of a thread (0 is the first), if the thread
/// has that comment.
fn written_by(thread: &Note, index: usize) -> Option<Option<&str>> {
    match index {
        0 => Some(thread.author.as_deref()),
        i => thread.replies.get(i - 1).map(|r| r.author.as_deref()),
    }
}

impl GridState {
    /// The note on a cell of the current sheet.
    pub fn note_at(&self, at: CellRef) -> Option<&Note> {
        self.book.note_at(self.sheet, at)
    }

    /// Finishes a cell entry in progress, which can take the view back to
    /// the entry's own sheet and cell. An error, leaving the entry open
    /// with its own error shown, if the entry cannot be written.
    fn finish_entry(&mut self) -> Result<(), String> {
        if self.commit() {
            return Ok(());
        }
        Err(self
            .error
            .clone()
            .unwrap_or_else(|| "Finish the cell entry first".to_owned()))
    }

    /// Puts `text` on the active cell as a note, keeping the author of a
    /// note already there, as one undoable step. Empty text takes the note
    /// off. A threaded comment cannot be changed here.
    pub fn set_note(&mut self, text: &str) -> Result<(), String> {
        self.finish_entry()?;
        let existing = self.note_at(self.active);
        if existing.is_some_and(|n| n.threaded) {
            return Err(THREADED.to_owned());
        }
        let author = existing
            .and_then(|n| n.author.clone())
            .or_else(account_name);
        // The box stays where it was, as in Excel.
        let shape = existing.and_then(|n| n.shape);
        let note = (!text.trim().is_empty()).then(|| Note {
            shape,
            ..Note::new(text, author.as_deref())
        });
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        self.book.set_note(self.sheet, self.active, note);
        self.record_notes(before, undo_len);
        Ok(())
    }

    /// Takes the note off the active cell, and what the same cell has on
    /// the sheets grouped with this one, as one undoable step. Says
    /// whether there was one it could take off.
    pub fn delete_note(&mut self) -> Result<bool, String> {
        self.finish_entry()?;
        match self.note_at(self.active) {
            None => return Ok(false),
            Some(n) if n.threaded => return Err(THREADED.to_owned()),
            Some(_) => {}
        }
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        self.book.set_note(self.sheet, self.active, None);
        for sheet in self.group_others() {
            self.book.take_notes(sheet, CellRange::single(self.active));
        }
        self.record_notes(before, undo_len);
        Ok(true)
    }

    /// Clear > Clear Comments and Notes: takes every note and thread
    /// off the cells selected, in every area and on every sheet of a
    /// group, as one undoable step.
    pub fn clear_notes(&mut self) -> Result<(), String> {
        self.finish_entry()?;
        if self.over_group(|s| {
            let _ = s.clear_notes();
        }) {
            return Ok(());
        }
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        for area in self.areas() {
            self.book.take_notes(self.sheet, area);
        }
        self.record_notes(before, undo_len);
        Ok(())
    }

    /// Next Note and Previous Note (`threaded` false), Next Comment and
    /// Previous Comment: the cell of the one after the active cell, or
    /// before it, as Excel goes through them: along each row and down
    /// the sheet, then on through the sheets that are shown, and round
    /// to the first again. `None` when the book has none.
    pub fn note_beside(&self, forward: bool, threaded: bool) -> Option<(SheetId, CellRef)> {
        let sheets: Vec<SheetId> = self
            .book
            .sheet_ids()
            .into_iter()
            .filter(|s| {
                *s == self.sheet
                    || self.book.sheet_visibility(*s) == zcel_core::SheetVisibility::Visible
            })
            .collect();
        let here = sheets.iter().position(|s| *s == self.sheet)?;
        let on = |sheet: SheetId| {
            let notes = self.book.notes(sheet).into_iter().flatten();
            notes
                .filter(|(_, note)| note.threaded == threaded)
                .map(|(at, _)| *at)
                .collect::<Vec<CellRef>>()
        };
        // On this sheet past the active cell, else on the sheets after
        // (before) it, and last this sheet again from its other end.
        let own = on(self.sheet);
        let near = if forward {
            own.iter().copied().find(|at| *at > self.active)
        } else {
            own.iter().rev().copied().find(|at| *at < self.active)
        };
        if let Some(at) = near {
            return Some((self.sheet, at));
        }
        let count = sheets.len();
        (1..=count).find_map(|step| {
            let index = if forward {
                (here + step) % count
            } else {
                (here + count - step) % count
            };
            let cells = on(sheets[index]);
            let at = if forward { cells.first() } else { cells.last() };
            at.map(|at| (sheets[index], *at))
        })
    }

    /// Goes to the note or comment [`GridState::note_beside`] finds, on
    /// its sheet. Says whether there was one.
    pub fn go_to_note(&mut self, forward: bool, threaded: bool) -> bool {
        if !self.commit() {
            return false;
        }
        let Some((sheet, at)) = self.note_beside(forward, threaded) else {
            return false;
        };
        if sheet != self.sheet {
            self.switch_sheet(sheet);
        }
        self.select(at, false);
        true
    }

    /// Starts a thread mentioning no one.
    #[cfg(test)]
    pub fn start_thread(&mut self, text: &str) -> Result<(), String> {
        self.start_thread_mentioning(text, &[])
    }

    /// Starts a thread on the active cell, signed by the user, as one
    /// undoable step; it mentions `people`, ids of the book's persons,
    /// wherever it has `@` and their name. A cell has a note or a thread,
    /// not both.
    pub fn start_thread_mentioning(&mut self, text: &str, people: &[String]) -> Result<(), String> {
        needs_text(text)?;
        // Finishing an entry can move the view, so the cell is read after.
        self.finish_entry()?;
        match self.note_at(self.active) {
            Some(n) if n.threaded => {
                return Err("The active cell has a comment already; reply to it".to_owned());
            }
            Some(_) => {
                return Err("The active cell has a note; a cell has a note or a comment".to_owned());
            }
            None => {}
        }
        let author = comment_author();
        let date = zcel_core::comment_time_now();
        self.edit_thread(true, |book, sheet, at| {
            if !book.start_thread(sheet, at, &author, text, &date) {
                return Err("The comment could not be started here".to_owned());
            }
            book.mention_in_comment(sheet, at, 0, people);
            Ok(())
        })
    }

    /// Replies mentioning no one.
    #[cfg(test)]
    pub fn reply_to_thread(&mut self, text: &str) -> Result<(), String> {
        self.reply_mentioning(text, &[])
    }

    /// Replies to the thread on the active cell, mentioning `people` as a
    /// new thread does, as one undoable step.
    pub fn reply_mentioning(&mut self, text: &str, people: &[String]) -> Result<(), String> {
        needs_text(text)?;
        self.finish_entry()?;
        let author = comment_author();
        let date = zcel_core::comment_time_now();
        self.edit_thread(false, |book, sheet, at| {
            if !book.reply_to_thread(sheet, at, &author, text, &date) {
                return Err(NOT_THREADED.to_owned());
            }
            let last = book.thread_len(sheet, at) - 1;
            book.mention_in_comment(sheet, at, last, people);
            Ok(())
        })
    }

    /// Edits a comment mentioning no one new.
    #[cfg(test)]
    pub fn edit_thread_comment(&mut self, index: usize, text: &str) -> Result<(), String> {
        self.edit_comment_mentioning(index, text, &[])
    }

    /// Changes the text of one of the user's own comments in the thread on
    /// the active cell (0 is the first), as one undoable step. As in Excel,
    /// a comment someone else wrote cannot be edited. The people it
    /// mentioned stay mentioned where their names still are, and `people`
    /// are mentioned too.
    pub fn edit_comment_mentioning(
        &mut self,
        index: usize,
        text: &str,
        people: &[String],
    ) -> Result<(), String> {
        needs_text(text)?;
        self.finish_entry()?;
        let me = comment_author();
        if let Some(thread) = self.note_at(self.active).filter(|n| n.threaded) {
            match written_by(thread, index) {
                None => return Err(NO_COMMENT.to_owned()),
                Some(by) if by != Some(me.as_str()) => return Err(NOT_YOURS.to_owned()),
                Some(_) => {}
            }
        }
        self.edit_thread(false, |book, sheet, at| {
            if !book.edit_thread_comment(sheet, at, index, text) {
                return Err(NO_COMMENT.to_owned());
            }
            book.mention_in_comment(sheet, at, index, people);
            Ok(())
        })
    }

    /// Deletes a comment of the thread on the active cell, the whole thread
    /// for the first one, as one undoable step. A whole thread goes from
    /// every sheet of a group, with whatever thread or note the others have
    /// on that cell, as in Excel.
    pub fn delete_thread_comment(&mut self, index: usize) -> Result<(), String> {
        self.finish_entry()?;
        let others = self.group_others();
        self.edit_thread(false, |book, sheet, at| {
            if index == 0 {
                book.set_note(sheet, at, None);
                for other in others {
                    book.take_notes(other, CellRange::single(at));
                }
                Ok(())
            } else {
                book.delete_thread_reply(sheet, at, index)
                    .then_some(())
                    .ok_or_else(|| NO_COMMENT.to_owned())
            }
        })
    }

    /// Resolves the thread on the active cell, or reopens a resolved one,
    /// as one undoable step. Says whether it is resolved now.
    pub fn toggle_thread_done(&mut self) -> Result<bool, String> {
        // Finishing an entry can move the view, so the thread is read after.
        self.finish_entry()?;
        let done = !self.note_at(self.active).is_some_and(|n| n.done);
        self.edit_thread(false, |book, sheet, at| {
            // False only when it already was so: nothing to change.
            book.set_thread_done(sheet, at, done);
            Ok(())
        })?;
        Ok(done)
    }

    /// The comment of the thread on `at` that "Edit Comment" opens: the
    /// user's last comment there. As in Excel, users edit only their own
    /// comments, so an error if they wrote none in the thread.
    pub fn comment_to_edit(&self, at: CellRef) -> Result<(usize, String), String> {
        let thread = self
            .note_at(at)
            .filter(|n| n.threaded)
            .ok_or_else(|| NOT_THREADED.to_owned())?;
        let me = comment_author();
        let mine = |by: Option<&str>| by == Some(me.as_str());
        if let Some(i) = thread
            .replies
            .iter()
            .rposition(|r| mine(r.author.as_deref()))
        {
            return Ok((i + 1, thread.replies[i].text.clone()));
        }
        if mine(thread.author.as_deref()) {
            return Ok((0, thread.text.clone()));
        }
        Err("You can only edit your own comments; reply to this thread instead".to_owned())
    }

    /// The people a mention typed as `query` may be, as ids and names: the
    /// book's persons whose name, or a word of it, starts with `query`,
    /// ignoring case; each name once.
    pub fn mention_candidates(&self, query: &str) -> Vec<(String, String)> {
        let query = query.to_lowercase();
        let mut out: Vec<(String, String)> = Vec::new();
        for p in self.book.persons() {
            let name = p.display_name.to_lowercase();
            let fits =
                name.starts_with(&query) || name.split_whitespace().any(|w| w.starts_with(&query));
            if fits && !p.display_name.is_empty() && !out.iter().any(|(_, n)| *n == p.display_name)
            {
                out.push((p.id.clone(), p.display_name.clone()));
            }
        }
        out.truncate(MAX_CANDIDATES);
        out
    }

    /// Where the box of the note on `at` is drawn in the cell area, in
    /// pixels, when the file placed it: across the cells its anchor
    /// names, as Excel draws it. `None` for a note placed by default,
    /// which goes beside its cell, and for a thread, whose card does.
    pub fn note_box_rect(&self, at: CellRef) -> Option<Rect> {
        let note = self.note_at(at).filter(|n| !n.threaded)?;
        Some(self.drawing_rect(&box_anchor(note.shape?)))
    }

    /// The place on the sheet, in pixels from its corner, of the box of
    /// the note on `at`: where it was put, or where a new note's goes.
    pub fn note_box_on_sheet(&self, at: CellRef) -> Option<Rect> {
        let note = self.note_at(at).filter(|n| !n.threaded)?;
        let shape = note.shape.unwrap_or_else(|| self.new_note_box(at));
        Some(self.anchor_rect(&box_anchor(shape)))
    }

    /// Where Excel puts the box of a new note on `at`: a column to the
    /// right and a row up, 104 by 61.5 points.
    fn new_note_box(&self, at: CellRef) -> NoteBox {
        let corner = NoteBox::default().beside(at).from;
        let from = self.anchor_rect(&Anchor::OneCell {
            from: marker(corner),
            size: (NOTE_W * EMU_PER_PIXEL, NOTE_H * EMU_PER_PIXEL),
        });
        NoteBox {
            from: corner,
            ..self.box_at(from, false)
        }
    }

    /// The box across the cells under `rect`, in pixels of the sheet.
    fn box_at(&self, rect: Rect, visible: bool) -> NoteBox {
        let empty = box_anchor(NoteBox::default());
        let corner = |m: Marker| {
            let pixels = |emu: i64| {
                u32::try_from((emu as f64 / EMU_PER_PIXEL as f64).round() as i64).unwrap_or(0)
            };
            BoxCorner {
                col: m.col,
                dx: pixels(m.col_off),
                row: m.row,
                dy: pixels(m.row_off),
            }
        };
        match self.anchor_at(&empty, rect) {
            Anchor::TwoCell { from, to, .. } => NoteBox {
                from: corner(from),
                to: corner(to),
                visible,
            },
            _ => NoteBox::default(),
        }
    }

    /// Whether the box of the note on `at` is shown all the time.
    pub fn note_is_shown(&self, at: CellRef) -> bool {
        self.note_at(at)
            .is_some_and(|n| !n.threaded && n.shape.is_some_and(|b| b.visible))
    }

    /// Shows or hides the boxes of the notes on `cells`, as one undoable
    /// step.
    fn show_notes(&mut self, cells: &[(SheetId, CellRef)], visible: bool) {
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        for &(sheet, at) in cells {
            let Some(mut note) = self.book.note_at(sheet, at).cloned() else {
                continue;
            };
            // The box of a note never moved is measured on its own sheet
            // only, where its columns and rows are known.
            let shape = match note.shape {
                Some(shape) => shape,
                None => self.on_sheet(sheet, |s| s.new_note_box(at)),
            };
            note.shape = Some(NoteBox { visible, ..shape });
            self.book.set_note(sheet, at, Some(note));
        }
        self.record_notes(before, undo_len);
    }

    /// Reads the grid as if `sheet` were the one in front.
    fn on_sheet<T>(&mut self, sheet: SheetId, read: impl FnOnce(&Self) -> T) -> T {
        let now = std::mem::replace(&mut self.sheet, sheet);
        let out = read(self);
        self.sheet = now;
        out
    }

    /// Show/Hide Note: the active cell's note is shown all the time, or
    /// again only under the pointer. Says which.
    pub fn toggle_note_shown(&mut self) -> Result<bool, String> {
        self.finish_entry()?;
        match self.note_at(self.active) {
            Some(n) if n.threaded => return Err(THREADED.to_owned()),
            Some(_) => {}
            None => return Err("The active cell has no note".to_owned()),
        }
        let shown = !self.note_is_shown(self.active);
        self.show_notes(&[(self.sheet, self.active)], shown);
        Ok(shown)
    }

    /// The cells with a note, on every sheet, and whether it is shown all
    /// the time.
    fn every_note(&self) -> Vec<((SheetId, CellRef), bool)> {
        self.book
            .sheet_ids()
            .into_iter()
            .flat_map(|sheet| {
                self.book
                    .notes(sheet)
                    .into_iter()
                    .flatten()
                    .filter(|(_, n)| !n.threaded)
                    .map(move |(at, n)| ((sheet, *at), n.shape.is_some_and(|b| b.visible)))
            })
            .collect()
    }

    /// Whether the workbook has notes and all of them are shown.
    pub fn all_notes_shown(&self) -> bool {
        let notes = self.every_note();
        !notes.is_empty() && notes.iter().all(|(_, shown)| *shown)
    }

    /// Show All Notes: shows every note of the workbook all the time, as
    /// Excel does on every sheet, or hides them when all are shown.
    pub fn toggle_all_notes(&mut self) -> Result<(), String> {
        self.finish_entry()?;
        let shown = !self.all_notes_shown();
        let cells: Vec<_> = self.every_note().into_iter().map(|(at, _)| at).collect();
        if cells.is_empty() {
            return Err("The workbook has no notes".to_owned());
        }
        self.show_notes(&cells, shown);
        Ok(())
    }

    /// Moves or sizes the box of the note on `at` to `rect`, in pixels of
    /// the sheet, as one undoable step.
    pub fn place_note(&mut self, at: CellRef, rect: Rect) {
        let Some(mut note) = self.note_at(at).filter(|n| !n.threaded).cloned() else {
            return;
        };
        let rect = Rect {
            x: rect.x.max(0.),
            y: rect.y.max(0.),
            ..rect
        };
        let visible = note.shape.is_some_and(|b| b.visible);
        note.shape = Some(self.box_at(rect, visible));
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        self.book.set_note(self.sheet, at, Some(note));
        self.record_notes(before, undo_len);
    }

    /// Convert to Comments: every note of the sheet becomes a thread by
    /// its author, as one undoable step. Returns how many did.
    pub fn convert_notes(&mut self) -> Result<usize, String> {
        self.finish_entry()?;
        let notes: Vec<(CellRef, Note)> = self
            .book
            .notes(self.sheet)
            .into_iter()
            .flatten()
            .filter(|(_, n)| !n.threaded && !n.text.trim().is_empty())
            .map(|(at, n)| (*at, n.clone()))
            .collect();
        if notes.is_empty() {
            return Err("The sheet has no notes".to_owned());
        }
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        let date = zcel_core::comment_time_now();
        for (at, note) in &notes {
            let author = note.author.clone().filter(|a| !a.trim().is_empty());
            let author = author.unwrap_or_else(comment_author);
            self.book.set_note(self.sheet, *at, None);
            self.book
                .start_thread(self.sheet, *at, &author, &note.text, &date);
        }
        self.record_notes(before, undo_len);
        Ok(notes.len())
    }

    /// The comments of the thread on `at` the user wrote, first to last
    /// (0 is the first comment): the ones "Edit Comment" can open, any of
    /// them, not only the last.
    pub fn own_comments(&self, at: CellRef) -> Vec<usize> {
        let Some(thread) = self.note_at(at).filter(|n| n.threaded) else {
            return Vec::new();
        };
        let me = comment_author();
        (0..=thread.replies.len())
            .filter(|&i| written_by(thread, i).flatten() == Some(me.as_str()))
            .collect()
    }

    /// The user's comment before (or with `later`, after) comment `index`
    /// of the thread on `at`, with its text, for stepping through them
    /// while editing. `None` at either end.
    pub fn adjacent_own_comment(
        &self,
        at: CellRef,
        index: usize,
        later: bool,
    ) -> Option<(usize, String)> {
        let own = self.own_comments(at);
        let next = if later {
            own.into_iter().find(|&i| i > index)
        } else {
            own.into_iter().rev().find(|&i| i < index)
        }?;
        let thread = self.note_at(at)?;
        let text = match next {
            0 => thread.text.clone(),
            i => thread.replies[i - 1].text.clone(),
        };
        Some((next, text))
    }

    /// Changes the thread on the active cell with `change`, as one
    /// undoable step: one the cell has, or with `starting` a new one.
    /// Callers finish any cell entry first, as that can move the view. An
    /// error, `change`'s own, if it could not make the change.
    fn edit_thread(
        &mut self,
        starting: bool,
        change: impl FnOnce(&mut Book, SheetId, CellRef) -> Result<(), String>,
    ) -> Result<(), String> {
        let (sheet, at) = (self.sheet, self.active);
        if !starting && !self.note_at(at).is_some_and(|n| n.threaded) {
            return Err(NOT_THREADED.to_owned());
        }
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        change(&mut self.book, sheet, at)?;
        self.record_notes(before, undo_len);
        Ok(())
    }

    /// Makes a change to notes (from `before`) undoable: as part of the
    /// step pushed since the undo stack was `undo_len` long, or as a step
    /// of its own. Does nothing if the notes did not change.
    pub(super) fn record_notes(&mut self, before: NoteStep, undo_len: usize) {
        if self.book.note_snapshot() == before.0 {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.notes = Some(before);
            return;
        }
        self.revision += 1;
        self.push_change(Change {
            notes: Some(before),
            ..Change::at(self.view())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The corners and widths are those of the anchors Excel 365 writes
    /// for new notes on these cells (`excel-oracle/threads-src.xlsx`,
    /// whose rows are lower than a new book's).
    #[test]
    fn a_shown_note_goes_where_excel_puts_it() {
        let mut state = GridState::new(Book::new());
        for (cell, anchor) in [
            ("B2", "2, 10, 0, 12, 4, 20, 4, 14"),
            ("C3", "3, 10, 1, 12, 5, 20, 5, 14"),
        ] {
            state.select(at(cell), false);
            state.set_note("Look").unwrap();
            assert!(!state.note_is_shown(at(cell)));
            assert_eq!(state.toggle_note_shown(), Ok(true));
            let shape = state.note_at(at(cell)).unwrap().shape.unwrap();
            assert_eq!(shape.anchor(), anchor, "{cell}");
        }
        assert!(state.all_notes_shown());
        assert_eq!(state.toggle_note_shown(), Ok(false));
        assert!(!state.all_notes_shown());
        state.undo();
        assert!(state.all_notes_shown());
        state.select(at("F9"), false);
        assert!(state.toggle_note_shown().is_err());
    }

    #[test]
    fn show_all_notes_is_every_sheets() {
        let mut state = GridState::new(Book::new());
        let first = state.sheet();
        state.set_note("One").unwrap();
        let second = state.book.add_sheet(None, None).unwrap();
        state.switch_sheet(second);
        assert!(!state.all_notes_shown());
        state.set_note("Two").unwrap();
        state.toggle_all_notes().unwrap();
        assert!(state.all_notes_shown());
        let shape = state.book.note_at(first, at("A1")).unwrap().shape.unwrap();
        assert!(shape.visible);
        state.toggle_all_notes().unwrap();
        assert!(!state.note_is_shown(at("A1")));
        state.undo();
        state.undo();
        assert_eq!(state.note_at(at("A1")).unwrap().shape, None);
    }

    #[test]
    fn a_box_moved_is_one_step_and_keeps_showing() {
        let mut state = GridState::new(Book::new());
        state.set_note("Move me").unwrap();
        state.toggle_note_shown().unwrap();
        let was = state.note_box_on_sheet(at("A1")).unwrap();
        let to = Rect {
            x: was.x + 100.,
            y: was.y + 50.,
            w: was.w + 20.,
            ..was
        };
        state.place_note(at("A1"), to);
        let now = state.note_box_on_sheet(at("A1")).unwrap();
        for (a, b) in [(now.x, to.x), (now.y, to.y), (now.w, to.w), (now.h, to.h)] {
            assert!((a - b).abs() <= 1., "{now:?} for {to:?}");
        }
        assert!(state.note_is_shown(at("A1")));
        state.undo();
        assert_eq!(state.note_box_on_sheet(at("A1")), Some(was));
    }

    #[test]
    fn notes_become_comments_by_their_authors() {
        let mut state = GridState::new(Book::new());
        let sheet = state.sheet();
        let by = |who| Some(Note::new("Hello", who));
        state.book.set_note(sheet, at("A1"), by(Some("Ann")));
        state.book.set_note(sheet, at("B1"), by(None));
        assert_eq!(state.convert_notes(), Ok(2));
        let thread = state.note_at(at("A1")).unwrap();
        assert!(thread.threaded && thread.author.as_deref() == Some("Ann"));
        assert_eq!(thread.text, "Hello");
        assert!(state.note_at(at("B1")).unwrap().threaded);
        assert!(state.convert_notes().is_err());
        state.undo();
        assert!(!state.note_at(at("A1")).unwrap().threaded);
    }

    #[test]
    fn next_and_previous_go_through_the_notes_as_excels_do() {
        // The order `ExecuteMso("ReviewNextComment")` took over two
        // sheets: along the rows, on to the next sheet, and round.
        let mut state = GridState::new(Book::new());
        let first = state.sheet();
        for cell in ["B2", "D2", "A5", "C1"] {
            state.select(at(cell), false);
            state.set_note(cell).unwrap();
        }
        state.select(at("D4"), false);
        state.start_thread("a thread is no note").unwrap();
        state.add_sheet();
        let second = state.sheet();
        state.select(at("B3"), false);
        state.set_note("on the second").unwrap();
        state.switch_sheet(first);
        state.select(at("A1"), false);
        let mut seen = Vec::new();
        for _ in 0..7 {
            assert!(state.go_to_note(true, false));
            seen.push((state.sheet() == second, state.active().to_string()));
        }
        let on = |cells: &[(bool, &str)]| -> Vec<(bool, String)> {
            cells.iter().map(|(s, c)| (*s, (*c).to_owned())).collect()
        };
        assert_eq!(
            seen,
            on(&[
                (false, "C1"),
                (false, "B2"),
                (false, "D2"),
                (false, "A5"),
                (true, "B3"),
                (false, "C1"),
                (false, "B2"),
            ])
        );
        seen.clear();
        for _ in 0..4 {
            assert!(state.go_to_note(false, false));
            seen.push((state.sheet() == second, state.active().to_string()));
        }
        assert_eq!(
            seen,
            on(&[(false, "C1"), (true, "B3"), (false, "A5"), (false, "D2")])
        );
        // From a cell without one: the one after it, or before it.
        state.select(at("C3"), false);
        assert_eq!(state.note_beside(true, false), Some((first, at("A5"))));
        assert_eq!(state.note_beside(false, false), Some((first, at("D2"))));
        // Comments are gone through by themselves.
        assert_eq!(state.note_beside(true, true), Some((first, at("D4"))));
        state.select(at("D4"), false);
        assert_eq!(state.note_beside(true, true), Some((first, at("D4"))));
        assert!(!GridState::new(Book::new()).go_to_note(true, false));
    }

    #[test]
    fn notes_are_set_cleared_and_undone() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        state.set_note("Check this").unwrap();
        let note = state.note_at(at("B2")).unwrap();
        assert_eq!(note.text, "Check this");
        assert!(!note.threaded);
        let revision = state.revision();
        state.undo();
        assert_eq!(state.note_at(at("B2")), None);
        state.redo();
        assert_eq!(
            state.note_at(at("B2")).map(|n| n.text.as_str()),
            Some("Check this")
        );
        assert_ne!(state.revision(), revision);

        // Editing keeps the author; empty text removes the note.
        let mut signed = Note::new("Signed", Some("Ada"));
        signed.threaded = false;
        state.book.set_note(state.sheet(), at("B2"), Some(signed));
        state.set_note("Changed").unwrap();
        assert_eq!(
            state.note_at(at("B2")).and_then(|n| n.author.as_deref()),
            Some("Ada")
        );
        state.set_note("   ").unwrap();
        assert_eq!(state.note_at(at("B2")), None);
        assert_eq!(state.delete_note(), Ok(false));

        // The note commands leave a thread alone.
        let mut thread = Note::new("Question", Some("Bob"));
        thread.threaded = true;
        state.book.set_note(state.sheet(), at("B2"), Some(thread));
        assert!(state.set_note("x").is_err());
        assert!(state.delete_note().is_err());
        assert_eq!(
            state.note_at(at("B2")).map(|n| n.text.as_str()),
            Some("Question")
        );
    }

    #[test]
    fn threads_are_started_answered_resolved_and_undone() {
        let mut state = GridState::new(Book::new());
        state.select(at("C3"), false);
        assert!(state.reply_to_thread("No thread").is_err());
        assert!(state.start_thread("  ").is_err());
        assert_eq!(state.note_at(at("C3")), None);
        state.start_thread("Why this number?").unwrap();
        assert!(state.start_thread("Again").is_err());
        let me = comment_author();
        let thread = state.note_at(at("C3")).unwrap();
        assert!(thread.threaded);
        assert_eq!(thread.author.as_deref(), Some(me.as_str()));
        assert_eq!(
            state.comment_to_edit(at("C3")),
            Ok((0, "Why this number?".to_owned()))
        );

        state.reply_to_thread("Because.").unwrap();
        assert_eq!(
            state.comment_to_edit(at("C3")),
            Ok((1, "Because.".to_owned()))
        );
        state.edit_thread_comment(1, "Because of B2.").unwrap();
        assert_eq!(state.toggle_thread_done(), Ok(true));
        assert!(state.note_at(at("C3")).unwrap().done);
        assert_eq!(state.toggle_thread_done(), Ok(false));
        assert!(state.edit_thread_comment(5, "x").is_err());
        assert!(state.set_note("A note").is_err(), "a thread is not a note");

        // Each change is a step of its own.
        state.undo();
        assert!(state.note_at(at("C3")).unwrap().done);
        state.undo();
        state.undo();
        assert_eq!(state.note_at(at("C3")).unwrap().replies[0].text, "Because.");
        state.undo();
        assert!(state.note_at(at("C3")).unwrap().replies.is_empty());
        state.redo();
        state.delete_thread_comment(1).unwrap();
        assert!(state.note_at(at("C3")).unwrap().replies.is_empty());
        state.delete_thread_comment(0).unwrap();
        assert_eq!(state.note_at(at("C3")), None);
        state.undo();
        assert!(state.note_at(at("C3")).is_some());

        // A note's cell takes no thread.
        state.select(at("D4"), false);
        state.set_note("Plain").unwrap();
        assert!(state.start_thread("x").is_err());
        assert!(state.reply_to_thread("x").is_err());
        assert!(state.toggle_thread_done().is_err());
    }

    fn thread_by(author: &str, text: &str) -> Note {
        let mut thread = Note::new(text, Some(author));
        thread.threaded = true;
        thread
    }

    #[test]
    fn a_comment_waits_for_an_entry_that_cannot_be_written() {
        let mut state = GridState::new(Book::new());
        state.start_thread("Question").unwrap();
        state.type_text("=SUM(1,");
        let refused = state.reply_to_thread("An answer");
        assert!(refused.is_err(), "the reply is not posted");
        assert_eq!(refused.err().as_deref(), state.error());
        assert!(state.note_at(at("A1")).unwrap().replies.is_empty());
        assert!(state.set_note("x").is_err());
        assert!(state.toggle_thread_done().is_err());
        assert!(!state.note_at(at("A1")).unwrap().done);
    }

    #[test]
    fn a_refused_comment_says_why() {
        let mut state = GridState::new(Book::new());
        assert_eq!(state.start_thread(" "), Err(NO_TEXT.to_owned()));
        state.start_thread("Question").unwrap();
        assert_eq!(state.reply_to_thread(""), Err(NO_TEXT.to_owned()));
        assert_eq!(state.edit_thread_comment(0, ""), Err(NO_TEXT.to_owned()));
        assert_eq!(
            state.edit_thread_comment(3, "x"),
            Err(NO_COMMENT.to_owned())
        );
        assert_eq!(state.delete_thread_comment(3), Err(NO_COMMENT.to_owned()));
        // The same text again is no change and no error.
        let undo = state.undo.len();
        assert_eq!(state.edit_thread_comment(0, "Question"), Ok(()));
        assert_eq!(state.undo.len(), undo);
    }

    #[test]
    fn finishing_an_entry_elsewhere_comes_home_before_the_comment() {
        let mut state = GridState::new(Book::new());
        let first = state.sheet();
        state.add_sheet();
        let second = state.sheet();
        state.switch_sheet(first);
        state
            .book
            .set_note(first, at("A1"), Some(thread_by("Bob", "Home")));
        state.type_text("=1+");
        state.switch_sheet(second);
        state.click(at("B2"), false);
        let away = state.active();
        let mut done = thread_by("Bob", "Away");
        done.done = true;
        state.book.set_note(second, away, Some(done));

        // The entry is written and the view goes home first, so the
        // thread toggled is the one on the entry's own cell.
        assert_eq!(state.toggle_thread_done(), Ok(true));
        assert_eq!(state.sheet(), first);
        assert!(state.book.note_at(first, at("A1")).unwrap().done);
        assert!(state.book.note_at(second, away).unwrap().done);

        // Likewise a new thread goes on the entry's cell, though the cell
        // in view had a note.
        state.select(at("C3"), false);
        state.type_text("=1+");
        state.switch_sheet(second);
        state.click(at("B2"), false);
        let away = state.active();
        state
            .book
            .set_note(second, away, Some(Note::new("A note", Some("Bob"))));
        state.start_thread("New").unwrap();
        assert_eq!(state.sheet(), first);
        assert!(state.book.note_at(first, at("C3")).unwrap().threaded);
    }

    #[test]
    fn only_your_own_comments_are_edited() {
        let mut state = GridState::new(Book::new());
        let me = comment_author();
        let other = format!("{me} (someone else)");
        state
            .book
            .set_note(state.sheet(), at("A1"), Some(thread_by(&other, "Theirs")));
        assert_eq!(
            state
                .comment_to_edit(at("A1"))
                .map(|(i, _)| i)
                .map_err(|_| ()),
            Err(())
        );
        assert_eq!(
            state.edit_thread_comment(0, "Mine now"),
            Err(NOT_YOURS.to_owned())
        );
        assert_eq!(state.note_at(at("A1")).unwrap().text, "Theirs");

        state.reply_to_thread("Mine").unwrap();
        assert_eq!(state.comment_to_edit(at("A1")), Ok((1, "Mine".to_owned())));
        state.edit_thread_comment(1, "Mine, edited").unwrap();
        assert_eq!(
            state.note_at(at("A1")).unwrap().replies[0].text,
            "Mine, edited"
        );
        assert!(state.comment_to_edit(at("B1")).is_err());
    }

    #[test]
    fn a_placed_note_box_is_drawn_where_the_file_put_it_and_kept() {
        let mut state = GridState::new(Book::new());
        // From the top-left of B2 to the middle of D4 in Excel's pixels
        // (a column is 64 of them, a row 20).
        let placed = zcel_core::NoteBox::from_anchor("1, 0, 1, 0, 3, 32, 3, 10", true).unwrap();
        let boxed = Note {
            shape: Some(placed),
            ..Note::new("Boxed", Some("Ada"))
        };
        state.book.set_note(state.sheet(), at("A1"), Some(boxed));
        state.book.set_note(
            state.sheet(),
            at("A5"),
            Some(Note::new("Default", Some("Ada"))),
        );
        let rect = state.note_box_rect(at("A1")).unwrap();
        let (col, row) = (state.shown_col_width(1), state.shown_row_height(1));
        assert!((rect.x - state.shown_col_width(0)).abs() < 0.01, "{rect:?}");
        assert!(
            (rect.y - state.shown_row_height(0)).abs() < 0.01,
            "{rect:?}"
        );
        assert!((rect.w - 2.5 * col).abs() < 0.5, "{rect:?}");
        assert!((rect.h - 2.5 * row).abs() < 0.5, "{rect:?}");
        assert_eq!(state.note_box_rect(at("A5")), None, "beside its cell");

        // Editing the text keeps the box, as in Excel.
        state.select(at("A1"), false);
        state.set_note("Boxed\nover two lines").unwrap();
        let note = state.note_at(at("A1")).unwrap();
        assert_eq!(note.shape, Some(placed));
        assert_eq!(note.text, "Boxed\nover two lines");
    }

    #[test]
    fn a_mention_is_offered_while_typed_and_written_when_posted() {
        assert_eq!(mention_query("Ask @Ad", 7), Some((4, "Ad")));
        assert_eq!(mention_query("@", 1), Some((0, "")));
        assert_eq!(mention_query("(@Bo", 4), Some((1, "Bo")));
        assert_eq!(mention_query("mail@host", 9), None, "not a word's start");
        assert_eq!(mention_query("@Ada\nnext", 10), None, "on one line");
        assert_eq!(mention_query("@ Ada", 5), None);
        assert_eq!(mention_query("@Ada Lo", 7), Some((0, "Ada Lo")));
        assert_eq!(
            complete_mention("Ask @Ad please", 4, 7, "Ada Lovelace"),
            ("Ask @Ada Lovelace please".to_owned(), 18)
        );

        let mut state = GridState::new(Book::new());
        let ada = state.book.person_for("Ada Lovelace");
        let bob = state.book.person_for("Bob");
        assert_eq!(
            state.mention_candidates("lo"),
            [(ada.clone(), "Ada Lovelace".to_owned())],
            "a later word matches"
        );
        assert_eq!(state.mention_candidates("").len(), 2);
        assert_eq!(
            state.mention_candidates("B"),
            [(bob.clone(), "Bob".to_owned())]
        );
        assert!(state.mention_candidates("x").is_empty());

        // Posted, the picked people are mentioned where their names are,
        // in UTF-16 units as Excel counts them.
        state
            .start_thread_mentioning(
                "\u{e9}t\u{e9} @Ada Lovelace, see @Bob",
                std::slice::from_ref(&ada),
            )
            .unwrap();
        let thread = state.note_at(at("A1")).unwrap();
        let m = &thread.meta.mentions;
        assert_eq!(m.len(), 1, "Bob was not picked");
        assert_eq!((m[0].start, m[0].len), (4, 13));
        // Named as a person picked from a list, as Excel names them.
        let picked = state.book.persons().iter().find(|p| p.id == m[0].person_id);
        let picked = picked.unwrap();
        assert_ne!(picked.id, ada);
        assert_eq!(picked.display_name, "Ada Lovelace");
        assert_eq!(picked.provider_id.as_deref(), Some("PeoplePicker"));
        assert_eq!(
            state.mention_candidates("Ada").len(),
            1,
            "offered once by name"
        );
        state
            .reply_mentioning("@Bob and @Bob", std::slice::from_ref(&bob))
            .unwrap();
        let reply = &state.note_at(at("A1")).unwrap().replies[0];
        let starts: Vec<usize> = reply.meta.mentions.iter().map(|m| m.start).collect();
        assert_eq!(starts, [0, 9]);

        // Edited, a mention follows its name and goes when the name does.
        let id = reply.meta.mentions[1].id.clone();
        state
            .edit_comment_mentioning(1, "Thanks @Bob", &[])
            .unwrap();
        let reply = &state.note_at(at("A1")).unwrap().replies[0];
        assert_eq!(reply.meta.mentions.len(), 1);
        assert_eq!(reply.meta.mentions[0].start, 7);
        assert_ne!(
            reply.meta.mentions[0].id, id,
            "the first one kept its place"
        );
        state.edit_comment_mentioning(1, "Thanks", &[]).unwrap();
        assert!(
            state.note_at(at("A1")).unwrap().replies[0]
                .meta
                .mentions
                .is_empty()
        );
        state.undo();
        assert_eq!(
            state.note_at(at("A1")).unwrap().replies[0]
                .meta
                .mentions
                .len(),
            1
        );
    }

    #[test]
    fn any_of_your_own_replies_can_be_edited() {
        let mut state = GridState::new(Book::new());
        let me = comment_author();
        let other = format!("{me} (someone else)");
        let mut thread = thread_by(&me, "Mine first");
        for (by, text) in [
            (&other, "Theirs"),
            (&me, "Mine second"),
            (&other, "Theirs again"),
            (&me, "Mine last"),
        ] {
            thread.replies.push(zcel_core::Reply {
                author: Some(by.clone()),
                text: text.into(),
                ..zcel_core::Reply::default()
            });
        }
        state.book.set_note(state.sheet(), at("A1"), Some(thread));
        assert_eq!(state.own_comments(at("A1")), [0, 2, 4]);
        assert_eq!(state.comment_to_edit(at("A1")), Ok((4, "Mine last".into())));
        assert_eq!(
            state.adjacent_own_comment(at("A1"), 4, false),
            Some((2, "Mine second".into()))
        );
        assert_eq!(
            state.adjacent_own_comment(at("A1"), 2, false),
            Some((0, "Mine first".into()))
        );
        assert_eq!(state.adjacent_own_comment(at("A1"), 0, false), None);
        assert_eq!(
            state.adjacent_own_comment(at("A1"), 0, true),
            Some((2, "Mine second".into()))
        );
        assert_eq!(state.adjacent_own_comment(at("A1"), 4, true), None);

        // An earlier reply of yours is edited in place, line breaks and
        // all, and the replies around it stay as they were.
        state
            .edit_thread_comment(2, "Mine second,\nedited")
            .unwrap();
        let thread = state.note_at(at("A1")).unwrap();
        assert_eq!(thread.replies[1].text, "Mine second,\nedited");
        assert_eq!(thread.replies[3].text, "Mine last");
        assert_eq!(thread.replies[0].text, "Theirs");
        assert_eq!(
            state.edit_thread_comment(3, "Not mine"),
            Err(NOT_YOURS.to_owned())
        );
        assert!(state.own_comments(at("B1")).is_empty());
    }

    #[test]
    fn clear_comments_and_notes_takes_them_off_every_cell_selected() {
        let mut s = GridState::new(Book::new());
        for cell in ["A1", "A2", "C1", "E1"] {
            s.select(cell.parse().unwrap(), false);
            s.set_note("a note").unwrap();
        }
        s.select("C1".parse().unwrap(), false);
        s.set_cell("C1".parse().unwrap(), "kept").unwrap();
        crate::state::areas::tests::selecting(&mut s, "A1:A2,C1");
        let steps = s.undo_len();
        s.clear_notes().unwrap();
        let has = |s: &GridState, cell: &str| s.note_at(cell.parse().unwrap()).is_some();
        assert!(!has(&s, "A1") && !has(&s, "A2") && !has(&s, "C1"));
        assert!(has(&s, "E1"), "outside the selection");
        assert_eq!(s.input("C1".parse().unwrap()).as_deref(), Some("kept"));
        assert_eq!(s.undo_len(), steps + 1, "one step");
        s.undo();
        assert!(has(&s, "A1") && has(&s, "A2") && has(&s, "C1"));
        // Nothing to take off is no step.
        s.select("G1".parse().unwrap(), false);
        let steps = s.undo_len();
        s.clear_notes().unwrap();
        assert_eq!(s.undo_len(), steps);
    }
}
