//! Notes on cells: the text that pops up when the pointer rests on a
//! cell, what Excel once called comments. A threaded comment, Excel's
//! newer conversation on a cell, is read into the same place with its
//! replies, but zcel does not edit those yet: they are shown and carried
//! through a save as they were.

use std::collections::BTreeMap;

use super::{Book, Grid};
use crate::{CellRef, LineEdit, SheetId};

/// One reply in a threaded comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub author: Option<String>,
    pub text: String,
    /// When it was written, as the file has it (ISO 8601).
    pub date: Option<String>,
}

/// A note on a cell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Note {
    pub author: Option<String>,
    pub text: String,
    /// Replies, for a threaded comment.
    pub replies: Vec<Reply>,
    /// A threaded comment, which zcel shows but does not edit.
    pub threaded: bool,
}

impl Note {
    pub fn new(text: impl Into<String>, author: Option<&str>) -> Self {
        Self {
            author: author.map(str::to_owned),
            text: text.into(),
            replies: Vec::new(),
            threaded: false,
        }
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

    /// Whether the sheet has threaded comments, which a save keeps as
    /// the file had them rather than writing the sheet's notes afresh.
    pub fn has_threaded_comments(&self, sheet: SheetId) -> bool {
        self.notes(sheet)
            .is_some_and(|notes| notes.values().any(|n| n.threaded))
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
        });
        book.set_note(S, at("C1"), Some(thread));
        assert!(book.has_threaded_comments(S));
    }
}
