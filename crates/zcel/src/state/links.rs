//! Hyperlinks in the grid: putting one on the selection, taking it off,
//! and following the one on a cell. Changes to links are undoable steps.

use zcel_core::formula::{self, Expr};
use zcel_core::{CellRange, CellRef, Hyperlink, LinkSnapshot, LinkTarget};

use super::{Change, GridState};

/// Links to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct LinkStep(LinkSnapshot);

impl LinkStep {
    pub(super) fn capture(state: &GridState) -> Self {
        Self(state.book.link_snapshot())
    }

    /// Puts these links back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        Self(book.restore_hyperlinks(self.0))
    }
}

/// What following a link came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    /// The cell has no link.
    None,
    /// The cells it points at were selected.
    Moved,
    /// An address outside the workbook, for the window to open.
    Open(String),
    /// A place this workbook does not have.
    Lost(String),
}

impl GridState {
    /// The link stored on a cell of the current sheet.
    pub fn hyperlink_at(&self, at: CellRef) -> Option<&Hyperlink> {
        self.book.hyperlink_at(self.sheet, at)
    }

    /// Where a click on the cell would go: its stored link, or the one
    /// its HYPERLINK formula gives.
    pub fn link_target(&self, at: CellRef) -> Option<LinkTarget> {
        self.book.link_target(self.sheet, at)
    }

    /// Puts a link to `address` on the selection, as one undoable step.
    /// With `text`, the active cell shows it (unless it already does), so
    /// a link has something to click on.
    pub fn set_hyperlink(&mut self, address: &str, text: Option<&str>) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let address = address.trim();
        if address.is_empty() {
            return Err("Type an address for the link".to_owned());
        }
        let before = LinkStep::capture(self);
        let undo_len = self.undo.len();
        if let Some(text) = text.map(str::trim).filter(|t| !t.is_empty())
            && self.display(self.active).as_deref() != Some(text)
        {
            // Text that would read as a formula stays text.
            let input = if text.starts_with(['=', '\'']) {
                format!("'{text}")
            } else {
                text.to_owned()
            };
            self.apply_with(vec![(self.sheet, self.active, input)], None);
        }
        self.book
            .set_hyperlink(self.sheet, self.selection(), Hyperlink::to(address));
        self.record_links(before, undo_len);
        Ok(())
    }

    /// Takes every link off the selection, as one undoable step. The
    /// cells keep their text.
    pub fn clear_hyperlink(&mut self) {
        if !self.commit() {
            return;
        }
        let before = LinkStep::capture(self);
        let undo_len = self.undo.len();
        self.book.clear_hyperlink(self.sheet, self.selection());
        self.record_links(before, undo_len);
    }

    /// Follows the link on `at`: cells in the workbook are selected, on
    /// their sheet; an address outside it is handed back to open.
    pub fn follow_link(&mut self, at: CellRef) -> Followed {
        let Some(target) = self.link_target(at) else {
            return Followed::None;
        };
        let location = match target {
            LinkTarget::Url(url) => return Followed::Open(url),
            LinkTarget::Location(location) => location,
        };
        if !self.commit() {
            return Followed::None;
        }
        let parsed = formula::parse_with(&location, &|name| self.book.sheet_by_name(name));
        let target = match &parsed {
            Ok(Expr::Ref(at)) => Some((self.sheet, CellRange::single(*at))),
            Ok(Expr::Range(r)) => Some((self.sheet, *r)),
            Ok(Expr::SheetRef(sheet, r)) => Some((*sheet, *r)),
            Ok(Expr::Name(name)) => self.book.name_target(self.sheet, name),
            _ => None,
        };
        let Some((sheet, range)) = target else {
            return Followed::Lost(location);
        };
        self.switch_sheet(sheet);
        if self.sheet != sheet {
            return Followed::Lost(location);
        }
        self.select_range(range);
        Followed::Moved
    }

    /// Makes a change to links (from `before`) undoable: as part of the
    /// step pushed since the undo stack was `undo_len` long, or as a step
    /// of its own. Does nothing if the links did not change.
    pub(super) fn record_links(&mut self, before: LinkStep, undo_len: usize) {
        if self.book.link_snapshot() == before.0 {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.links = Some(before);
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
            links: Some(before),
            notes: None,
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
    fn a_link_with_its_text_is_one_undoable_step() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        state
            .set_hyperlink("www.example.com", Some("Example"))
            .unwrap();
        assert_eq!(state.display(at("B2")).as_deref(), Some("Example"));
        assert_eq!(
            state.link_target(at("B2")),
            Some(LinkTarget::Url("https://www.example.com".into()))
        );
        state.undo();
        assert_eq!(state.display(at("B2")), None);
        assert_eq!(state.link_target(at("B2")), None);
        state.redo();
        assert_eq!(state.display(at("B2")).as_deref(), Some("Example"));
        assert!(state.hyperlink_at(at("B2")).is_some());

        // The text stays when the link goes.
        state.clear_hyperlink();
        assert_eq!(state.display(at("B2")).as_deref(), Some("Example"));
        assert_eq!(state.hyperlink_at(at("B2")), None);
        state.undo();
        assert!(state.hyperlink_at(at("B2")).is_some());

        assert!(state.set_hyperlink("  ", None).is_err());
        // Text that would be a formula is kept as text.
        state.select(at("C1"), false);
        state.set_hyperlink("#B2", Some("=SUM(1)")).unwrap();
        assert_eq!(state.display(at("C1")).as_deref(), Some("=SUM(1)"));
    }

    #[test]
    fn following_a_link_moves_or_hands_back_an_address() {
        let mut book = Book::new();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        book.define_name("Total", None, "Data!$C$3").unwrap();
        let mut state = GridState::new(book);
        state.select(at("A1"), false);
        state.set_hyperlink("Data!B2:C3", None).unwrap();
        state.select(at("A2"), false);
        state.set_hyperlink("#Total", None).unwrap();
        state.select(at("A3"), false);
        state.set_hyperlink("https://example.com/x", None).unwrap();
        state.select(at("A4"), false);
        state.set_hyperlink("#Nowhere!A1", None).unwrap();
        state
            .set_cell(at("A5"), "=HYPERLINK(\"#Data!A1\", \"go\")")
            .unwrap();

        assert_eq!(state.follow_link(at("A1")), Followed::Moved);
        assert_eq!(state.sheet(), data);
        assert_eq!(state.active(), at("B2"));
        assert_eq!(state.selection(), CellRange::new(at("B2"), at("C3")));
        let first = state.book.first_sheet();
        state.switch_sheet(first);
        assert_eq!(state.follow_link(at("A2")), Followed::Moved);
        assert_eq!((state.sheet(), state.active()), (data, at("C3")));
        state.switch_sheet(first);
        assert_eq!(
            state.follow_link(at("A3")),
            Followed::Open("https://example.com/x".into())
        );
        assert_eq!(
            state.follow_link(at("A4")),
            Followed::Lost("Nowhere!A1".into())
        );
        assert_eq!(state.follow_link(at("A5")), Followed::Moved);
        assert_eq!((state.sheet(), state.active()), (data, at("A1")));
        assert_eq!(state.follow_link(at("Z9")), Followed::None);
    }
}
