//! Notes on cells, the text that pops up when the pointer rests on a
//! cell, and threaded comments, Excel's newer conversations on a cell.
//! Both live in the same place, one per cell: a threaded comment is a
//! note marked `threaded`, with its replies and what the file needs to
//! keep it: each comment's id and person, and the parts of it zcel does
//! not model (mentions, extensions), carried through as they were.

use std::collections::BTreeMap;

use super::{Book, Grid};
use crate::{CellRef, LineEdit, SheetId};

/// Who a threaded comment is by, as the workbook's list of persons has
/// them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Person {
    /// A GUID in braces, which comments refer to.
    pub id: String,
    pub display_name: String,
    /// The account, for the provider below; Excel writes the display name
    /// for a person with no provider.
    pub user_id: Option<String>,
    /// Who vouches for the account: `AD`, `Windows Live`, or `None` for a
    /// local name.
    pub provider_id: Option<String>,
    /// Child elements zcel does not model (`extLst`), as written.
    pub kept: String,
}

/// The provider Excel writes for a person who is only a name.
pub const NO_PROVIDER: &str = "None";

/// What a threaded comment or note carries besides its author and text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommentMeta {
    /// The comment's GUID in braces; a thread's is its first comment's.
    pub id: Option<String>,
    /// The person who wrote it (see [`Person`]).
    pub person_id: Option<String>,
    /// For a threaded comment, child elements zcel does not model
    /// (`mentions`, `extLst`), as the file had them. For a note, the runs
    /// of its text as the file had them, author line (if any) and fonts
    /// and all, written back while its text is still `kept_text`.
    pub kept: String,
    /// The text `kept` was read with: mentions point into it by position,
    /// so they are dropped once the text changes, and a note's runs no
    /// longer hold once its text does.
    pub kept_text: String,
}

/// One reply in a threaded comment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply {
    pub author: Option<String>,
    pub text: String,
    /// When it was written, as the file has it (ISO 8601).
    pub date: Option<String>,
    pub meta: CommentMeta,
}

/// A note on a cell, or a threaded comment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Note {
    pub author: Option<String>,
    pub text: String,
    /// Replies, for a threaded comment.
    pub replies: Vec<Reply>,
    /// A threaded comment rather than a note.
    pub threaded: bool,
    /// When a threaded comment was started (ISO 8601).
    pub date: Option<String>,
    /// Whether a threaded comment is resolved.
    pub done: bool,
    /// A threaded comment's first comment: its id, person and the rest.
    pub meta: CommentMeta,
}

impl Note {
    pub fn new(text: impl Into<String>, author: Option<&str>) -> Self {
        Self {
            author: author.map(str::to_owned),
            text: text.into(),
            ..Self::default()
        }
    }
}

/// A fresh GUID in braces, as Excel writes comment and person ids.
pub fn new_comment_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_err() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes.copy_from_slice(&now.to_le_bytes());
    }
    // A random (version 4) GUID.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "{{{}-{}-{}-{}-{}}}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// The time now, as Excel stamps a threaded comment: UTC to the
/// hundredth of a second, with no zone. Excel orders a thread's replies
/// by this stamp, so it must be UTC to sort with replies made in Excel.
pub fn comment_time_now() -> String {
    stamp(chrono::Utc::now().naive_utc())
}

fn stamp(at: chrono::NaiveDateTime) -> String {
    format!(
        "{}.{:02}",
        at.format("%Y-%m-%dT%H:%M:%S"),
        at.and_utc().timestamp_subsec_millis() / 10
    )
}

/// A threaded comment's stamp as shown: the date and time to the minute,
/// in local time. Excel stamps UTC with no zone; a stamp with a zone is
/// taken in it. A stamp that is not a time is shown as it is.
pub fn comment_time_shown(stamp: &str) -> String {
    shown_in(stamp, &chrono::Local)
}

fn shown_in<Tz: chrono::TimeZone>(stamp: &str, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let utc = chrono::DateTime::parse_from_rfc3339(stamp)
        .map(|t| t.naive_utc())
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S%.f"))
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M"));
    match utc {
        Ok(utc) => zone
            .from_utc_datetime(&utc)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        Err(_) => stamp.to_owned(),
    }
}

/// Every sheet's notes, kept to undo a change to them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteSnapshot(Vec<(SheetId, BTreeMap<CellRef, Note>)>);

impl Book {
    /// The notes of a sheet, by cell.
    pub fn notes(&self, sheet: SheetId) -> Option<&BTreeMap<CellRef, Note>> {
        self.grid(sheet).map(|g| &g.notes)
    }

    pub fn note_at(&self, sheet: SheetId, at: CellRef) -> Option<&Note> {
        self.notes(sheet).and_then(|notes| notes.get(&at))
    }

    /// Puts a note on a cell, or takes it off with `None`.
    pub fn set_note(&mut self, sheet: SheetId, at: CellRef, note: Option<Note>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match note {
                Some(note) => {
                    grid.notes.insert(at, note);
                }
                None => {
                    grid.notes.remove(&at);
                }
            }
        }
    }

    /// Whether the sheet has threaded comments.
    pub fn has_threaded_comments(&self, sheet: SheetId) -> bool {
        self.notes(sheet)
            .is_some_and(|notes| notes.values().any(|n| n.threaded))
    }

    // ---- Threaded comments -------------------------------------------

    /// The people threaded comments are by, as the file listed them and
    /// with those added since.
    pub fn persons(&self) -> &[Person] {
        &self.persons
    }

    pub fn set_persons(&mut self, persons: Vec<Person>) {
        self.persons = persons;
    }

    /// The id of the person `name` stands for when writing here: one the
    /// book has by that name with no provider, or one added for it, as
    /// Excel adds a person signed in to no account.
    pub fn person_for(&mut self, name: &str) -> String {
        let local = |p: &&Person| {
            p.display_name == name
                && p.provider_id
                    .as_deref()
                    .is_none_or(|provider| provider == NO_PROVIDER)
        };
        if let Some(person) = self.persons.iter().find(local) {
            return person.id.clone();
        }
        let id = new_comment_id();
        self.persons.push(Person {
            id: id.clone(),
            display_name: name.to_owned(),
            user_id: Some(name.to_owned()),
            provider_id: Some(NO_PROVIDER.to_owned()),
            kept: String::new(),
        });
        id
    }

    /// Starts a thread on a cell with its first comment, by `author` at
    /// `date`. False if the cell already has a note or thread, or the
    /// text is empty.
    pub fn start_thread(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        author: &str,
        text: &str,
        date: &str,
    ) -> bool {
        if text.trim().is_empty() || self.grid(sheet).is_none() || self.note_at(sheet, at).is_some()
        {
            return false;
        }
        let person = self.person_for(author);
        let note = Note {
            author: Some(author.to_owned()),
            text: text.to_owned(),
            threaded: true,
            date: Some(date.to_owned()),
            meta: CommentMeta {
                id: Some(new_comment_id()),
                person_id: Some(person),
                ..CommentMeta::default()
            },
            ..Note::default()
        };
        self.set_note(sheet, at, Some(note));
        true
    }

    /// Adds a reply to the thread on a cell. A reply reopens a resolved
    /// thread, as in Excel. False if there is no thread or the text is
    /// empty.
    pub fn reply_to_thread(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        author: &str,
        text: &str,
        date: &str,
    ) -> bool {
        if text.trim().is_empty() || !self.note_at(sheet, at).is_some_and(|n| n.threaded) {
            return false;
        }
        let person = self.person_for(author);
        let Some(thread) = self.thread_mut(sheet, at) else {
            return false;
        };
        thread.done = false;
        thread.replies.push(Reply {
            author: Some(author.to_owned()),
            text: text.to_owned(),
            date: Some(date.to_owned()),
            meta: CommentMeta {
                id: Some(new_comment_id()),
                person_id: Some(person),
                ..CommentMeta::default()
            },
        });
        true
    }

    /// Changes the text of a thread's comment: 0 is the first, 1 the first
    /// reply and so on. False if there is no such comment or the text is
    /// empty.
    pub fn edit_thread_comment(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        index: usize,
        text: &str,
    ) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let Some(thread) = self.thread_mut(sheet, at) else {
            return false;
        };
        let slot = match index {
            0 => &mut thread.text,
            i => match thread.replies.get_mut(i - 1) {
                Some(reply) => &mut reply.text,
                None => return false,
            },
        };
        text.clone_into(slot);
        true
    }

    /// Takes a reply (1 for the first) off a thread. The first comment is
    /// the thread itself, taken off with [`Book::set_note`].
    pub fn delete_thread_reply(&mut self, sheet: SheetId, at: CellRef, index: usize) -> bool {
        match self.thread_mut(sheet, at) {
            Some(thread) if index >= 1 && index <= thread.replies.len() => {
                thread.replies.remove(index - 1);
                true
            }
            _ => false,
        }
    }

    /// Marks a thread resolved, or reopens it. False if there is no thread
    /// or it already was.
    pub fn set_thread_done(&mut self, sheet: SheetId, at: CellRef, done: bool) -> bool {
        match self.thread_mut(sheet, at) {
            Some(thread) if thread.done != done => {
                thread.done = done;
                true
            }
            _ => false,
        }
    }

    fn thread_mut(&mut self, sheet: SheetId, at: CellRef) -> Option<&mut Note> {
        self.grid_mut(sheet)?
            .notes
            .get_mut(&at)
            .filter(|n| n.threaded)
    }

    /// Remembers every sheet's notes as they are now, as read from the
    /// file, for [`Book::notes_changed`].
    pub fn remember_loaded_notes(&mut self) {
        self.loaded_notes = Some(self.note_snapshot());
    }

    /// Remembers `saved`, the notes a book had when it was saved, as what
    /// the file holds now: the file just written is the one the next save
    /// carries the comment parts over from.
    pub fn remember_saved_notes(&mut self, saved: NoteSnapshot) {
        self.loaded_notes = Some(saved);
    }

    /// Forgets what the file's notes were, so every sheet's notes count as
    /// changed: for a book read from somewhere other than the file it is
    /// saved into, such as a recovery copy.
    pub fn forget_loaded_notes(&mut self) {
        self.loaded_notes = None;
    }

    /// Whether a sheet's notes or threads differ from what the file had:
    /// a sheet whose notes did not change keeps the file's comment parts
    /// on save. True for a book not read from a file.
    pub fn notes_changed(&self, sheet: SheetId) -> bool {
        let Some(loaded) = &self.loaded_notes else {
            return true;
        };
        let now = self.notes(sheet);
        match loaded.0.iter().find(|(s, _)| *s == sheet) {
            Some((_, notes)) => now != Some(notes),
            None => now.is_some_and(|n| !n.is_empty()),
        }
    }

    /// Every sheet's notes, to put back with [`Book::restore_notes`].
    pub fn note_snapshot(&self) -> NoteSnapshot {
        NoteSnapshot(
            self.sheets
                .iter()
                .map(|s| (s.id, s.grid.notes.clone()))
                .collect(),
        )
    }

    /// Puts back notes from a snapshot, returning the ones they replaced.
    pub fn restore_notes(&mut self, snapshot: NoteSnapshot) -> NoteSnapshot {
        let current = self.note_snapshot();
        for (sheet, notes) in snapshot.0 {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.notes = notes;
            }
        }
        current
    }
}

/// Moves a sheet's notes with its rows and columns; a note on a deleted
/// line goes with it.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.notes = std::mem::take(&mut grid.notes)
        .into_iter()
        .filter_map(|(at, note)| Some((edit.map_cell(at)?, note)))
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn notes_sit_on_cells_and_move_with_them() {
        let mut book = Book::new();
        book.set_note(S, at("B2"), Some(Note::new("The answer.", Some("zcel"))));
        book.set_note(S, at("B4"), Some(Note::new("Lower", None)));
        assert_eq!(
            book.note_at(S, at("B2")).map(|n| n.text.as_str()),
            Some("The answer.")
        );
        assert_eq!(
            book.note_at(S, at("B2")).and_then(|n| n.author.as_deref()),
            Some("zcel")
        );
        assert!(!book.has_threaded_comments(S));

        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(
            book.note_at(S, at("B3")).map(|n| n.text.as_str()),
            Some("The answer.")
        );
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 2, 1))
            .unwrap();
        assert_eq!(book.note_at(S, at("B3")), None, "deleted with its row");
        assert_eq!(
            book.note_at(S, at("B4")).map(|n| n.text.as_str()),
            Some("Lower")
        );
        book.undo_lines(undo);
        assert!(book.note_at(S, at("B3")).is_some());
        assert_eq!(
            book.note_at(S, at("B5")).map(|n| n.text.as_str()),
            Some("Lower")
        );

        let before = book.note_snapshot();
        book.set_note(S, at("B3"), None);
        assert_eq!(book.notes(S).map(BTreeMap::len), Some(1));
        book.restore_notes(before);
        assert_eq!(book.notes(S).map(BTreeMap::len), Some(2));

        let mut thread = Note::new("Question?", Some("A"));
        thread.threaded = true;
        thread.replies.push(Reply {
            author: Some("B".into()),
            text: "Answer.".into(),
            date: Some("2026-11-09T10:00:00Z".into()),
            ..Reply::default()
        });
        book.set_note(S, at("C1"), Some(thread));
        assert!(book.has_threaded_comments(S));
    }

    #[test]
    fn notes_are_compared_with_what_was_loaded() {
        let mut book = Book::new();
        assert!(book.notes_changed(S), "not loaded");
        book.set_note(S, at("A1"), Some(Note::new("Read", None)));
        book.remember_loaded_notes();
        assert!(!book.notes_changed(S));
        book.set_note(S, at("A1"), Some(Note::new("Edited", None)));
        assert!(book.notes_changed(S));
        book.set_note(S, at("A1"), Some(Note::new("Read", None)));
        assert!(!book.notes_changed(S), "changed back");
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert!(book.notes_changed(S), "moved");
    }

    #[test]
    fn saved_notes_become_what_the_file_holds() {
        let mut book = Book::new();
        book.set_note(S, at("A1"), Some(Note::new("x", None)));
        book.remember_loaded_notes();
        book.set_note(S, at("A1"), Some(Note::new("y", None)));
        let saved = book.note_snapshot();
        // Edited while the save ran: compared with what was saved.
        book.set_note(S, at("A1"), Some(Note::new("z", None)));
        book.remember_saved_notes(saved);
        assert!(book.notes_changed(S));
        book.set_note(S, at("A1"), Some(Note::new("y", None)));
        assert!(!book.notes_changed(S), "as saved");
        book.set_note(S, at("A1"), Some(Note::new("x", None)));
        assert!(book.notes_changed(S), "as loaded, not as saved");
        book.forget_loaded_notes();
        assert!(book.notes_changed(S));
    }

    #[test]
    fn threads_are_started_answered_edited_and_resolved() {
        let mut book = Book::new();
        let date = "2026-11-13T09:30:00.00";
        assert!(!book.start_thread(S, at("B2"), "Ada", "  ", date));
        assert!(book.start_thread(S, at("B2"), "Ada", "Is this right?", date));
        assert!(
            !book.start_thread(S, at("B2"), "Ada", "Again", date),
            "one per cell"
        );
        let thread = book.note_at(S, at("B2")).unwrap();
        assert!(thread.threaded && !thread.done);
        let id = thread.meta.id.clone().unwrap();
        assert_eq!(id.len(), 38);
        assert!(id.starts_with('{') && id.ends_with('}'));
        let ada = thread.meta.person_id.clone().unwrap();
        assert_eq!(book.persons().len(), 1);
        assert_eq!(book.persons()[0].display_name, "Ada");
        assert_eq!(book.persons()[0].user_id.as_deref(), Some("Ada"));
        assert_eq!(book.persons()[0].provider_id.as_deref(), Some(NO_PROVIDER));

        assert!(book.set_thread_done(S, at("B2"), true));
        assert!(!book.set_thread_done(S, at("B2"), true));
        assert!(book.reply_to_thread(S, at("B2"), "Bob", "Yes.", date));
        assert!(book.reply_to_thread(S, at("B2"), "Ada", "Thanks.", date));
        let thread = book.note_at(S, at("B2")).unwrap();
        assert!(!thread.done, "a reply reopens it");
        assert_eq!(thread.replies.len(), 2);
        assert_eq!(
            thread.replies[1].meta.person_id.as_deref(),
            Some(ada.as_str())
        );
        assert_eq!(book.persons().len(), 2, "Ada is not added twice");
        assert_ne!(thread.replies[0].meta.id, thread.replies[1].meta.id);

        assert!(book.edit_thread_comment(S, at("B2"), 0, "Is this right now?"));
        assert!(book.edit_thread_comment(S, at("B2"), 2, "Thank you."));
        assert!(!book.edit_thread_comment(S, at("B2"), 3, "None"));
        assert!(book.delete_thread_reply(S, at("B2"), 1));
        assert!(!book.delete_thread_reply(S, at("B2"), 0));
        let thread = book.note_at(S, at("B2")).unwrap();
        assert_eq!(thread.text, "Is this right now?");
        assert_eq!(thread.replies.len(), 1);
        assert_eq!(thread.replies[0].text, "Thank you.");

        // A plain note is not a thread.
        book.set_note(S, at("C1"), Some(Note::new("Plain", None)));
        assert!(!book.reply_to_thread(S, at("C1"), "Ada", "x", date));
        assert!(!book.set_thread_done(S, at("C1"), true));
    }

    #[test]
    fn comments_are_stamped_in_utc_as_excel_stamps_them() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 11, 13)
            .unwrap()
            .and_hms_milli_opt(19, 4, 17, 768)
            .unwrap();
        assert_eq!(stamp(at), "2026-11-13T19:04:17.76");
        let now = comment_time_now();
        assert_eq!(now.len(), 22);
        assert!(!now.ends_with('Z') && !now.contains('+'), "no zone");
        let parsed = chrono::NaiveDateTime::parse_from_str(&now, "%Y-%m-%dT%H:%M:%S%.f").unwrap();
        let off = chrono::Utc::now().naive_utc() - parsed;
        assert!(off.num_minutes().abs() < 5, "UTC, not local: {now}");
    }

    #[test]
    fn stamps_are_shown_in_local_time() {
        // Excel in UTC-6 stamped a comment made at 13:04 local.
        let central = chrono::FixedOffset::west_opt(6 * 3600).unwrap();
        assert_eq!(
            shown_in("2026-11-13T19:04:17.76", &central),
            "2026-11-13 13:04"
        );
        assert_eq!(
            shown_in("2026-11-14T02:30:00.00", &central),
            "2026-11-13 20:30",
            "the day turns back too"
        );
        assert_eq!(
            shown_in("2026-11-13T19:04:17Z", &central),
            "2026-11-13 13:04"
        );
        assert_eq!(
            shown_in("2026-11-13T19:04:17+01:00", &central),
            "2026-11-13 12:04"
        );
        assert_eq!(
            shown_in("2026-11-13T19:04", &chrono::Utc),
            "2026-11-13 19:04"
        );
        assert_eq!(shown_in("yesterday", &central), "yesterday");
    }
}
