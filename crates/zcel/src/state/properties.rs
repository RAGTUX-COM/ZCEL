//! The workbook's document properties, as File > Info edits them: each
//! edit is one undo step.

use zcel_core::{DocProperties, DocProperty};

use super::{Change, GridState};

impl GridState {
    /// Sets one document property to `text`, without the spaces round it.
    pub fn set_doc_property(&mut self, property: DocProperty, text: &str) {
        let mut properties = self.book.properties().clone();
        properties.set(property, text.trim());
        self.set_doc_properties(properties);
    }

    /// Replaces the document properties.
    pub fn set_doc_properties(&mut self, properties: DocProperties) {
        if properties == *self.book.properties() || !self.commit() {
            return;
        }
        let was = self.book.set_properties(properties);
        self.revision += 1;
        self.push_change(Change {
            properties: Some(Box::new(was)),
            ..Change::at(self.view())
        });
    }

    /// Puts properties back. What a save has written since then of the
    /// person and the dates stays.
    pub(super) fn revert_properties(&mut self, was: Box<DocProperties>) -> Box<DocProperties> {
        let now = self.book.properties().clone();
        self.book.set_properties(DocProperties {
            last_modified_by: now.last_modified_by.clone(),
            created: now.created.clone(),
            modified: now.modified.clone(),
            printed: now.printed.clone(),
            ..*was
        });
        Box::new(now)
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    #[test]
    fn a_property_is_one_undo_step() {
        let mut s = GridState::new(Book::new());
        let before = s.revision();
        s.set_doc_property(DocProperty::Title, "  Budget ");
        assert_eq!(s.book.properties().title, "Budget");
        assert_ne!(s.revision(), before);
        s.set_doc_property(DocProperty::Title, "Budget");
        s.undo();
        assert_eq!(s.book.properties().title, "");
        s.redo();
        assert_eq!(s.book.properties().title, "Budget");
        s.undo();
        assert!(!s.can_undo());
    }
}
