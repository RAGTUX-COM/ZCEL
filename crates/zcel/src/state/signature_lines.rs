//! Signature lines on the sheet (Insert > Signature Line): putting one
//! in and setting it up again, each one step. What one is and how it is
//! drawn is `zcel_core::signature`.

use std::sync::Arc;

use zcel_core::signature::{DESCRIPTION, SIZE, SignatureLine, SignatureSetup};
use zcel_core::{DrawingId, DrawingKind};

use super::GridState;

/// Why a line of another provider is not set up here.
const NOT_OURS: &str = "This signature line belongs to another program, which sets it up.";

impl GridState {
    /// Whether a signature line or another picture may be put on the
    /// sheet, before the person is asked about it; says why not.
    pub fn may_insert_object(&mut self) -> bool {
        self.commit() && self.may_add_drawing() && !self.refuse_final()
    }

    /// Puts a signature line with its corner at the active cell, and
    /// selects it. One undoable step.
    pub fn insert_signature_line(&mut self, setup: SignatureSetup) -> bool {
        let line = SignatureLine::new(setup);
        let (kind, size) = (
            DrawingKind::Signature(Arc::new(line)),
            (SIZE.0 as f32, SIZE.1 as f32),
        );
        self.commit()
            && self.add_drawings(|s| s.place_object(kind, size, Some(DESCRIPTION.to_owned())))
    }

    /// The signature line `id` of the sheet is, if it is one.
    pub fn signature_line(&self, id: DrawingId) -> Option<&SignatureLine> {
        match &self.book.drawing(self.sheet, id)?.kind {
            DrawingKind::Signature(line) => Some(line),
            _ => None,
        }
    }

    /// The signature line that alone is selected.
    pub fn selected_signature_line(&self) -> Option<DrawingId> {
        match self.selected_drawings()[..] {
            [id] => self.signature_line(id).map(|_| id),
            _ => None,
        }
    }

    /// Whether the signature line `id` may be set up again; says why not.
    pub fn may_set_up_signature_line(&mut self, id: DrawingId) -> bool {
        let Some(line) = self.signature_line(id) else {
            return false;
        };
        if !line.is_own() {
            self.refuse(NOT_OURS);
            return false;
        }
        self.may_change_all(&[id]) && !self.refuse_final()
    }

    /// Gives the signature line `id` another setup, as one undoable step.
    /// Says whether that changed it.
    pub fn set_up_signature_line(&mut self, id: DrawingId, setup: SignatureSetup) -> bool {
        self.may_set_up_signature_line(id)
            && self.drawing_step(|s| {
                s.book.set_signature_setup(s.sheet, id, setup);
            })
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Anchor, Book, Follows, SheetProtection};

    use super::*;

    fn setup(signer: &str) -> SignatureSetup {
        SignatureSetup {
            signer: signer.to_owned(),
            ..SignatureSetup::default()
        }
    }

    #[test]
    fn a_line_is_put_in_and_set_up_again_a_step_each() {
        let mut s = GridState::new(Book::new());
        s.select("C4".parse().unwrap(), false);
        assert!(s.insert_signature_line(setup("Ada")));
        let id = s.selected_signature_line().expect("selected");
        let drawing = s.book.drawing(s.sheet(), id).unwrap();
        assert_eq!(drawing.name, "Picture 1");
        assert_eq!(drawing.description.as_deref(), Some(DESCRIPTION));
        assert!(drawing.rules.keeps_ratio);
        let Anchor::TwoCell { from, follows, .. } = drawing.anchor else {
            panic!("it follows the cells");
        };
        assert_eq!((from.row, from.col, follows), (3, 2, Follows::Move));
        let rect = s.anchor_rect(&drawing.anchor);
        assert_eq!((rect.w.round(), rect.h.round()), (256., 128.));

        let was = s.signature_line(id).unwrap().id.clone();
        assert!(s.set_up_signature_line(id, setup("Grace")));
        // Set up as it is, it makes no step.
        assert!(!s.set_up_signature_line(id, setup("Grace")));
        let line = s.signature_line(id).unwrap();
        assert_eq!((&*line.setup.signer, &line.id), ("Grace", &was));
        s.undo();
        assert_eq!(s.signature_line(id).unwrap().setup.signer, "Ada");
        s.undo();
        assert_eq!(s.drawings().count(), 0);
        s.redo();
        s.redo();
        assert_eq!(s.signature_line(id).unwrap().setup.signer, "Grace");
    }

    #[test]
    fn protected_and_final_books_keep_their_lines() {
        let mut s = GridState::new(Book::new());
        assert!(s.insert_signature_line(setup("Ada")));
        let id = s.selected_signature_line().unwrap();
        s.protect_sheet(SheetProtection::default(), "");
        assert!(!s.insert_signature_line(setup("Bea")));
        assert!(s.take_refusal().is_some());
        assert!(!s.set_up_signature_line(id, setup("Bea")));
        assert!(s.take_refusal().is_some());
        s.unprotect_sheet("").unwrap();
        s.set_final(true);
        assert!(!s.insert_signature_line(setup("Bea")));
        assert!(!s.set_up_signature_line(id, setup("Bea")));
        assert!(s.take_refusal().is_some());
        assert_eq!(s.drawings().count(), 1);
        assert_eq!(s.signature_line(id).unwrap().setup.signer, "Ada");
    }

    #[test]
    fn a_line_on_a_copied_sheet_is_another_one() {
        let mut s = GridState::new(Book::new());
        assert!(s.insert_signature_line(setup("Ada")));
        let sheet = s.sheet();
        let copy = s.book.duplicate_sheet(sheet).unwrap();
        let line = |s: &GridState, sheet| match &s.book.drawings(sheet).next().unwrap().kind {
            DrawingKind::Signature(line) => line.clone(),
            _ => panic!("a signature line"),
        };
        let (one, other) = (line(&s, sheet), line(&s, copy));
        assert_eq!(one.setup, other.setup);
        assert_ne!(one.id, other.id);
    }

    #[test]
    fn a_line_of_another_provider_is_left_to_it() {
        let mut s = GridState::new(Book::new());
        assert!(s.insert_signature_line(setup("Ada")));
        let id = s.selected_signature_line().unwrap();
        let mut line = s.signature_line(id).unwrap().clone();
        "{11111111-2222-3333-4444-555555555555}".clone_into(&mut line.provider);
        let sheet = s.sheet();
        let kind = DrawingKind::Signature(Arc::new(line));
        let anchor = s.book.drawing(sheet, id).unwrap().anchor;
        let other = s.book.add_drawing(sheet, anchor, kind, None).unwrap();
        assert!(!s.set_up_signature_line(other, setup("Bea")));
        assert_eq!(s.take_refusal().as_deref(), Some(NOT_OURS));
    }

    /// Like form controls, a line is not on the clipboard.
    #[test]
    fn a_line_is_not_copied_or_cut() {
        let mut s = GridState::new(Book::new());
        assert!(s.insert_signature_line(setup("Ada")));
        assert!(!s.copies_drawing());
        assert!(!s.cut_drawing());
        assert_eq!(s.drawings().count(), 1);
    }
}
