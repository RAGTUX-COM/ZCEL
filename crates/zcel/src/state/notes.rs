//! Notes in the grid: putting one on the active cell, taking it off, as
//! undoable steps. Threaded comments are shown but left alone.

use zcel_core::{CellRef, Note, NoteSnapshot};

use super::{Change, GridState};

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

/// Who new notes are signed by: the user's account name, as Excel uses
/// the Office user name.
fn author() -> Option<String> {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .filter(|u| !u.trim().is_empty())
}

impl GridState {
    /// The note on a cell of the current sheet.
    pub fn note_at(&self, at: CellRef) -> Option<&Note> {
        self.book.note_at(self.sheet, at)
    }

    /// Puts `text` on the active cell as a note, keeping the author of a
    /// note already there, as one undoable step. Empty text takes the note
    /// off. A threaded comment cannot be changed here.
    pub fn set_note(&mut self, text: &str) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let existing = self.note_at(self.active);
        if existing.is_some_and(|n| n.threaded) {
            return Err("Threaded comments can\u{2019}t be edited in zcel yet".to_owned());
        }
        let author = existing.and_then(|n| n.author.clone()).or_else(author);
        let note = (!text.trim().is_empty()).then(|| Note::new(text, author.as_deref()));
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        self.book.set_note(self.sheet, self.active, note);
        self.record_notes(before, undo_len);
        Ok(())
    }

    /// Takes the note off the active cell, as one undoable step. Says
    /// whether there was one it could take off.
    pub fn delete_note(&mut self) -> Result<bool, String> {
        if !self.commit() {
            return Ok(false);
        }
        match self.note_at(self.active) {
            None => return Ok(false),
            Some(n) if n.threaded => {
                return Err("Threaded comments can\u{2019}t be deleted in zcel yet".to_owned());
            }
            Some(_) => {}
        }
        let before = NoteStep::capture(self);
        let undo_len = self.undo.len();
        self.book.set_note(self.sheet, self.active, None);
        self.record_notes(before, undo_len);
        Ok(true)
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
            edits: Vec::new(),
            formats: None,
            lines: None,
            data: None,
            names: Vec::new(),
            validation: None,
            links: None,
            notes: Some(before),
            size: None,
            sheet: None,
            view: self.view(),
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

        // Threaded comments are left alone.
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
}
