//! Notes on cells, the text that pops up when the pointer rests on a
//! cell, and threaded comments, Excel's newer conversations on a cell.
//! Both live in the same place, one per cell: a threaded comment is a
//! note marked `threaded`, with its replies and what the file needs to
//! keep it: each comment's id and person, the people it mentions, and
//! the parts of it zcel does not model (extensions), carried through as
//! they were.

use std::collections::BTreeMap;

use super::{Book, Grid};
use crate::{CellRange, CellRef, LineEdit, MAX_COLS, MAX_ROWS, SheetId};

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

/// The provider of a person picked from Excel's list to mention, as Excel
/// writes the people its mentions name.
const PICKED: &str = "PeoplePicker";

/// What a threaded comment or note carries besides its author and text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommentMeta {
    /// The comment's GUID in braces; a thread's is its first comment's.
    pub id: Option<String>,
    /// The person who wrote it (see [`Person`]).
    pub person_id: Option<String>,
    /// For a threaded comment, child elements zcel does not model
    /// (`extLst`), as the file had them. For a note, the runs of its text
    /// as the file had them, author line (if any) and fonts and all,
    /// written back while its text is still `kept_text`.
    pub kept: String,
    /// The text `kept` was read with: a note's runs no longer hold once
    /// its text changes.
    pub kept_text: String,
    /// The people a threaded comment mentions, in the order of their
    /// places in its text.
    pub mentions: Vec<Mention>,
}

/// A person mentioned in a threaded comment: `@` and their name in its
/// text, which Excel shows as a link to them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mention {
    /// The [`Person`] mentioned.
    pub person_id: String,
    /// The mention's own GUID in braces.
    pub id: String,
    /// Where the `@` is in the text and how long the mention is, `@`
    /// included, in UTF-16 code units as the file counts them.
    pub start: usize,
    pub len: usize,
}

/// The UTF-16 length of `s`.
fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The byte where UTF-16 unit `unit` of `text` starts, if one does.
fn byte_at_unit(text: &str, unit: usize) -> Option<usize> {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units == unit {
            return Some(i);
        }
        units += c.len_utf16();
    }
    (units == unit).then_some(text.len())
}

/// The text a mention covers in `text`, if it lies on whole characters.
fn mention_text<'a>(text: &'a str, m: &Mention) -> Option<&'a str> {
    let start = byte_at_unit(text, m.start)?;
    let end = byte_at_unit(text, m.start + m.len)?;
    text.get(start..end)
}

/// Each mention of `mentions`, made in `old`, found again in `new`: the
/// n-th mention of a name goes to the n-th `@Name` in the new text, so
/// one whose name was edited out is dropped and the rest keep their ids.
pub fn relocate_mentions(old: &str, mentions: &[Mention], new: &str) -> Vec<Mention> {
    let mut out: Vec<Mention> = Vec::new();
    let mut taken: Vec<(usize, usize)> = Vec::new();
    for m in mentions {
        let Some(label) = mention_text(old, m).filter(|l| !l.is_empty()) else {
            continue;
        };
        let mut from = 0;
        while let Some(found) = new[from..].find(label).map(|i| from + i) {
            let end = found + label.len();
            if !taken.iter().any(|&(a, b)| found < b && a < end) {
                taken.push((found, end));
                out.push(Mention {
                    start: utf16_len(&new[..found]),
                    len: utf16_len(label),
                    ..m.clone()
                });
                break;
            }
            from = end;
        }
    }
    out.sort_by_key(|m| m.start);
    out
}

/// `mentions` with a mention added for each `@Name` in `text` of the
/// people in `people` (id and display name) that no mention covers yet,
/// longer names first, so "@Ada Lovelace" is not taken for "@Ada".
pub fn add_mentions(text: &str, mentions: &[Mention], people: &[(&str, &str)]) -> Vec<Mention> {
    let mut out = mentions.to_vec();
    let mut people = people.to_vec();
    people.sort_by_key(|(_, name)| std::cmp::Reverse(name.len()));
    for (id, name) in people.into_iter().filter(|(_, n)| !n.is_empty()) {
        let label = format!("@{name}");
        let mut from = 0;
        while let Some(found) = text[from..].find(&label).map(|i| from + i) {
            from = found + label.len();
            let (start, len) = (utf16_len(&text[..found]), utf16_len(&label));
            if out
                .iter()
                .any(|m| start < m.start + m.len && m.start < start + len)
            {
                continue;
            }
            out.push(Mention {
                person_id: id.to_owned(),
                id: new_comment_id(),
                start,
                len,
            });
        }
    }
    out.sort_by_key(|m| m.start);
    out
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

/// One corner of a note's box: a column and row, and how far into each
/// it is, in pixels, as VML's `x:Anchor` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoxCorner {
    pub col: u32,
    pub dx: u32,
    pub row: u32,
    pub dy: u32,
}

/// Where a note's box is, as the file placed it: Excel places a note's
/// box by its anchor (the `style` beside it does not count), keeps it
/// where the user moved or sized it, and can show it all the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NoteBox {
    pub from: BoxCorner,
    pub to: BoxCorner,
    /// Shown all the time, not only while the pointer rests on its cell.
    pub visible: bool,
}

impl NoteBox {
    /// The eight numbers of VML's `x:Anchor`, `None` unless there are
    /// eight.
    pub fn from_anchor(anchor: &str, visible: bool) -> Option<Self> {
        let n: Vec<u32> = anchor
            .split(',')
            .map(|v| v.trim().parse().ok())
            .collect::<Option<_>>()?;
        let &[c1, dx1, r1, dy1, c2, dx2, r2, dy2] = n.as_slice() else {
            return None;
        };
        let corner = |col, dx, row, dy| BoxCorner { col, dx, row, dy };
        Some(Self {
            from: corner(c1, dx1, r1, dy1),
            to: corner(c2, dx2, r2, dy2),
            visible,
        })
    }

    /// The box as VML's `x:Anchor` writes it.
    pub fn anchor(&self) -> String {
        let (a, b) = (self.from, self.to);
        format!(
            "{}, {}, {}, {}, {}, {}, {}, {}",
            a.col, a.dx, a.row, a.dy, b.col, b.dx, b.row, b.dy
        )
    }

    /// The box moved by `rows` and `cols`, as a cut moves it with its
    /// cell; a corner stops at the sheet's edge.
    pub fn moved_by(&self, rows: i64, cols: i64) -> Self {
        let line = |v: u32, by: i64, max: u32| {
            u32::try_from((i64::from(v) + by).clamp(0, i64::from(max) - 1)).unwrap_or(0)
        };
        let corner = |c: BoxCorner| BoxCorner {
            col: line(c.col, cols, MAX_COLS),
            row: line(c.row, rows, MAX_ROWS),
            ..c
        };
        Self {
            from: corner(self.from),
            to: corner(self.to),
            ..*self
        }
    }

    /// The box put where Excel puts a pasted note's, beside `at` (a
    /// column to the right, a row up), keeping the columns and rows it
    /// spans and so its size.
    pub fn beside(&self, at: CellRef) -> Self {
        let col = (at.col + 1).min(MAX_COLS - 1);
        let (row, dy) = if at.row == 0 {
            (0, 2)
        } else {
            (at.row - 1, 12)
        };
        let from = BoxCorner {
            col,
            dx: 10,
            row,
            dy,
        };
        let to = BoxCorner {
            col: (col + self.to.col.saturating_sub(self.from.col)).min(MAX_COLS - 1),
            dx: self.to.dx,
            row: (row + self.to.row.saturating_sub(self.from.row)).min(MAX_ROWS - 1),
            dy: self.to.dy,
        };
        Self { from, to, ..*self }
    }

    /// The box after rows or columns are inserted or deleted: each corner
    /// moves with its line, and one on a deleted line goes to where the
    /// lines were.
    fn shifted(&self, edit: &LineEdit) -> Self {
        let line = |v: u32| {
            edit.map_line(v)
                .unwrap_or_else(|| edit.start.min(edit.axis.size() - 1))
        };
        let corner = |c: BoxCorner| match edit.axis {
            crate::Axis::Rows => BoxCorner {
                row: line(c.row),
                ..c
            },
            crate::Axis::Cols => BoxCorner {
                col: line(c.col),
                ..c
            },
        };
        Self {
            from: corner(self.from),
            to: corner(self.to),
            ..*self
        }
    }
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
    /// Where the note's box is, as the file placed it; `None` puts it
    /// where Excel puts a new note's, beside its cell.
    pub shape: Option<NoteBox>,
}

impl Note {
    pub fn new(text: impl Into<String>, author: Option<&str>) -> Self {
        Self {
            author: author.map(str::to_owned),
            text: text.into(),
            ..Self::default()
        }
    }

    /// The note as a copy of it is pasted: a threaded comment gets fresh
    /// ids for itself, its replies and its mentions, as Excel gives the
    /// copy of a thread, since a file may not hold one id twice. A note
    /// is copied as it is.
    pub fn copied(&self) -> Self {
        let mut copy = self.clone();
        if copy.threaded {
            copy.meta.fresh_ids();
            for reply in &mut copy.replies {
                reply.meta.fresh_ids();
            }
        }
        copy
    }
}

impl CommentMeta {
    fn fresh_ids(&mut self) {
        self.id = Some(new_comment_id());
        self.kept = fresh_mention_ids(&self.kept);
        for m in &mut self.mentions {
            m.id = new_comment_id();
        }
    }
}

/// Unmodelled comment XML with each `mentionId` given a fresh GUID.
fn fresh_mention_ids(kept: &str) -> String {
    const ATTR: &str = "mentionId=\"";
    let mut out = String::with_capacity(kept.len());
    let mut rest = kept;
    while let Some(i) = rest.find(ATTR) {
        let (head, tail) = rest.split_at(i + ATTR.len());
        out.push_str(head);
        let Some(end) = tail.find('"') else {
            rest = tail;
            break;
        };
        out.push_str(&new_comment_id());
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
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
    /// reply and so on. Its mentions follow their names in the new text;
    /// one whose name is gone is dropped. False if there is no such
    /// comment or the text is empty.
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
        let Some((slot, meta)) = comment_mut(thread, index) else {
            return false;
        };
        meta.mentions = relocate_mentions(slot, &meta.mentions, text);
        text.clone_into(slot);
        true
    }

    /// Mentions `people` (ids of the book's persons) in a thread's comment
    /// (0 is the first) wherever its text has `@` and their name and no
    /// mention is yet. As Excel does, a mention names the person as picked
    /// from a list (provider `PeoplePicker`), added for them if the book
    /// has none. False if there is no such comment.
    pub fn mention_in_comment(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        index: usize,
        people: &[String],
    ) -> bool {
        let Some((text, old)) = self
            .thread_mut(sheet, at)
            .and_then(|t| comment_mut(t, index))
            .map(|(text, meta)| (text.clone(), meta.mentions.clone()))
        else {
            return false;
        };
        let named: Vec<(&str, &str)> = self
            .persons
            .iter()
            .filter(|p| people.contains(&p.id))
            .map(|p| (p.id.as_str(), p.display_name.as_str()))
            .collect();
        let mut mentions = add_mentions(&text, &old, &named);
        for m in &mut mentions {
            if !old.iter().any(|o| o.id == m.id) {
                m.person_id = self.picked_person(&m.person_id);
            }
        }
        if let Some((_, meta)) = self
            .thread_mut(sheet, at)
            .and_then(|t| comment_mut(t, index))
        {
            meta.mentions = mentions;
        }
        true
    }

    /// The person Excel names in a mention of `id`: that one if it was
    /// picked from a list, or the one by the same name that was, added
    /// with the same account if there is none.
    fn picked_person(&mut self, id: &str) -> String {
        let Some(person) = self.persons.iter().find(|p| p.id == id) else {
            return id.to_owned();
        };
        if person.provider_id.as_deref() == Some(PICKED) {
            return id.to_owned();
        }
        let name = person.display_name.clone();
        let user = person.user_id.clone().unwrap_or_else(|| name.clone());
        if let Some(picked) = self
            .persons
            .iter()
            .find(|p| p.display_name == name && p.provider_id.as_deref() == Some(PICKED))
        {
            return picked.id.clone();
        }
        let id = new_comment_id();
        self.persons.push(Person {
            id: id.clone(),
            display_name: name,
            user_id: Some(user),
            provider_id: Some(PICKED.to_owned()),
            kept: String::new(),
        });
        id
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

    /// The number of comments in the thread on a cell, the first and its
    /// replies; 0 without a thread.
    pub fn thread_len(&self, sheet: SheetId, at: CellRef) -> usize {
        self.note_at(sheet, at)
            .filter(|n| n.threaded)
            .map_or(0, |n| n.replies.len() + 1)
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

    /// The notes on the cells of `range`, for a copy.
    pub fn notes_in(&self, sheet: SheetId, range: CellRange) -> Vec<(CellRef, Note)> {
        let Some(notes) = self.notes(sheet) else {
            return Vec::new();
        };
        let last = CellRef::new(range.end.row, u32::MAX);
        notes
            .range(CellRef::new(range.start.row, 0)..=last)
            .filter(|(at, _)| range.contains_col(at.col))
            .map(|(at, note)| (*at, note.clone()))
            .collect()
    }

    /// Takes the notes off the cells of `range`, returning them, for a
    /// cut.
    pub fn take_notes(&mut self, sheet: SheetId, range: CellRange) -> Vec<(CellRef, Note)> {
        let notes = self.notes_in(sheet, range);
        if let Some(grid) = self.grid_mut(sheet) {
            for (at, _) in &notes {
                grid.notes.remove(at);
            }
        }
        notes
    }

    /// Pastes `notes` into `dest`, once for each of `offsets` (rows and
    /// columns from where each note was): as Excel's Paste does, the notes
    /// in `dest` go first, unless `skip_blanks` keeps those where nothing
    /// lands on them. With `copy`, each threaded comment pasted is a new
    /// one (see [`Note::copied`]); a cut keeps them as they were.
    pub fn paste_notes(
        &mut self,
        sheet: SheetId,
        dest: CellRange,
        notes: &[(CellRef, Note)],
        offsets: &[(i64, i64)],
        skip_blanks: bool,
        copy: bool,
    ) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        if !skip_blanks {
            grid.notes.retain(|at, _| !dest.contains(*at));
        }
        for &(rows, cols) in offsets {
            for (at, note) in notes {
                let (row, col) = (i64::from(at.row) + rows, i64::from(at.col) + cols);
                let (Ok(row), Ok(col)) = (u32::try_from(row), u32::try_from(col)) else {
                    continue;
                };
                if row >= MAX_ROWS || col >= MAX_COLS {
                    continue;
                }
                let to = CellRef::new(row, col);
                // A cut takes the box along with its cell; a copy's is put
                // beside its new cell, keeping its size, as in Excel.
                let mut note = if copy { note.copied() } else { note.clone() };
                note.shape = note.shape.map(|b| {
                    if copy {
                        b.beside(to)
                    } else {
                        b.moved_by(rows, cols)
                    }
                });
                grid.notes.insert(to, note);
            }
        }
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

/// The text and meta of a thread's comment, 0 being the first.
fn comment_mut(thread: &mut Note, index: usize) -> Option<(&mut String, &mut CommentMeta)> {
    match index {
        0 => Some((&mut thread.text, &mut thread.meta)),
        i => thread
            .replies
            .get_mut(i - 1)
            .map(|r| (&mut r.text, &mut r.meta)),
    }
}

/// Moves a sheet's notes with its rows and columns; a note on a deleted
/// line goes with it.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    grid.notes = std::mem::take(&mut grid.notes)
        .into_iter()
        .filter_map(|(at, mut note)| {
            note.shape = note.shape.map(|b| b.shifted(edit));
            Some((edit.map_cell(at)?, note))
        })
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
    fn pasted_notes_replace_those_where_they_land_and_threads_are_new() {
        let mut book = Book::new();
        let mut thread = Note::new("Why?", Some("Ada"));
        thread.threaded = true;
        thread.meta.id = Some("{T}".into());
        thread.meta.kept =
            r#"<mentions><mention mentionId="{M}" startIndex="0" length="2"/></mentions>"#.into();
        thread.replies.push(Reply {
            text: "Because.".into(),
            meta: CommentMeta {
                id: Some("{R}".into()),
                ..CommentMeta::default()
            },
            ..Reply::default()
        });
        book.set_note(S, at("A1"), Some(Note::new("Plain", Some("Ada"))));
        book.set_note(S, at("B1"), Some(thread));
        for cell in ["A3", "C3", "D4"] {
            book.set_note(S, at(cell), Some(Note::new(cell, None)));
        }
        let copied = book.notes_in(S, CellRange::new(at("A1"), at("C1")));
        assert_eq!(copied.len(), 2);

        // Pasted on A3:C3: what was there goes, C3's too, but not D4's.
        book.paste_notes(
            S,
            CellRange::new(at("A3"), at("C3")),
            &copied,
            &[(2, 0)],
            false,
            true,
        );
        let texts = |book: &Book| -> Vec<(String, String)> {
            book.notes(S)
                .unwrap()
                .iter()
                .map(|(at, n)| (at.to_string(), n.text.clone()))
                .collect()
        };
        assert_eq!(
            texts(&book)[2..],
            [
                ("A3".to_owned(), "Plain".to_owned()),
                ("B3".to_owned(), "Why?".to_owned()),
                ("D4".to_owned(), "D4".to_owned()),
            ]
        );
        let copy = book.note_at(S, at("B3")).unwrap();
        let ids = |n: &Note| (n.meta.id.clone(), n.replies[0].meta.id.clone());
        assert_ne!(ids(copy), (Some("{T}".into()), Some("{R}".into())));
        assert_ne!(copy.meta.id, copy.replies[0].meta.id);
        assert!(!copy.meta.kept.contains("{M}") && copy.meta.kept.contains("startIndex=\"0\""));
        assert_eq!(copy.replies[0].text, "Because.");

        // Skipping blanks keeps the notes nothing lands on.
        book.paste_notes(
            S,
            CellRange::new(at("B4"), at("D4")),
            &copied,
            &[(3, 0)],
            true,
            true,
        );
        assert_eq!(book.note_at(S, at("D4")).unwrap().text, "D4");
        assert_eq!(book.note_at(S, at("A4")).unwrap().text, "Plain");

        // A cut takes them off and keeps a thread as it was.
        let moved = book.take_notes(S, CellRange::new(at("A1"), at("B1")));
        assert!(book.note_at(S, at("B1")).is_none());
        book.paste_notes(
            S,
            CellRange::new(at("A9"), at("B9")),
            &moved,
            &[(8, 0)],
            false,
            false,
        );
        assert_eq!(
            book.note_at(S, at("B9")).unwrap().meta.id.as_deref(),
            Some("{T}")
        );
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
    fn note_boxes_move_as_excel_moves_them() {
        // Excel's B2 note, moved and resized (notes-src.xlsx).
        let placed = NoteBox::from_anchor("\n 6, 16, 6, 17, 10, 26, 13, 2", false).unwrap();
        assert_eq!(placed.anchor(), "6, 16, 6, 17, 10, 26, 13, 2");
        assert_eq!(NoteBox::from_anchor("1, 2, 3", false), None);
        assert_eq!(NoteBox::from_anchor("1, 2, 3, 4, 5, 6, 7, x", false), None);

        let mut book = Book::new();
        let note = Note {
            shape: Some(placed),
            ..Note::new("Boxed", None)
        };
        book.set_note(S, at("B2"), Some(note));
        let shape = |book: &Book, cell: &str| book.note_at(S, at(cell)).unwrap().shape.unwrap();

        // Rows inserted above move it down; columns deleted under its left
        // edge take that edge to where they were.
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(shape(&book, "B4").anchor(), "6, 16, 8, 17, 10, 26, 15, 2");
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 5, 3))
            .unwrap();
        assert_eq!(shape(&book, "B4").anchor(), "5, 16, 8, 17, 7, 26, 15, 2");

        // A cut takes the box along; a copy's goes beside its new cell,
        // spanning as many columns and rows, as Excel pastes it.
        let notes = book.notes_in(S, CellRange::new(at("B4"), at("B4")));
        let dest = CellRange::new(at("H20"), at("H20"));
        book.paste_notes(S, dest, &notes, &[(16, 6)], false, true);
        assert_eq!(shape(&book, "H20").anchor(), "8, 10, 18, 12, 10, 26, 25, 2");
        let cut = book.take_notes(S, CellRange::new(at("B4"), at("B4")));
        let dest = CellRange::new(at("D5"), at("D5"));
        book.paste_notes(S, dest, &cut, &[(1, 2)], false, false);
        assert_eq!(shape(&book, "D5").anchor(), "7, 16, 9, 17, 9, 26, 16, 2");

        // At the top row a copy's box sits on row 1.
        let notes = book.notes_in(S, dest);
        let top = CellRange::new(at("A1"), at("A1"));
        book.paste_notes(S, top, &notes, &[(-4, -3)], false, true);
        assert_eq!(shape(&book, "A1").from.row, 0);
        assert_eq!(shape(&book, "A1").from.col, 1);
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
