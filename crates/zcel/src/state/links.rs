//! Hyperlinks in the grid: putting one on the selection, taking it off,
//! and following the one on a cell. Changes to links are undoable steps.

use zcel_core::formula::{self, Expr};
use zcel_core::{
    CellInput, CellRange, CellRef, Hyperlink, LineEdit, LinkSnapshot, LinkTarget, SheetId,
};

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

    /// Whether `sheet` now has a link on a cell these links did not have
    /// it on: a step that only takes links off adds none.
    pub(super) fn adds_to(&self, book: &zcel_core::Book, sheet: SheetId) -> bool {
        let before = self.0.of(sheet);
        book.hyperlinks(sheet).iter().any(|(range, link)| {
            !before
                .iter()
                .any(|(r, l)| l == link && r.contains(range.start) && r.contains(range.end))
        })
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
        // Excel offers no link for several areas.
        if !self.commit() || self.refuse_several_areas() {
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
                CellInput::text(text)
            } else {
                self.book.placed_into(self.sheet, self.active, text)
            };
            self.apply_inputs_with(vec![(self.sheet, self.active, input)], None);
        }
        self.book
            .set_hyperlink(self.sheet, self.selection(), Hyperlink::to(address));
        self.record_links(before, undo_len);
        Ok(())
    }

    /// Takes every link off the selection, on every sheet of a group, as
    /// one undoable step. The cells keep their text.
    pub fn clear_hyperlink(&mut self) {
        if !self.commit() || self.over_group(Self::clear_hyperlink) {
            return;
        }
        let before = LinkStep::capture(self);
        let undo_len = self.undo.len();
        for area in self.areas() {
            self.book.clear_hyperlink(self.sheet, area);
        }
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

    /// Whether links may be put on the current sheet's cells: not on a
    /// protected sheet that does not allow inserting them, where a paste or
    /// fill brings none, as in Excel.
    pub(super) fn may_insert_links(&self) -> bool {
        self.book
            .active_protection(self.sheet)
            .is_none_or(|p| p.insert_hyperlinks)
    }

    /// Takes off the links touching `range`, whole, as Excel's Clear
    /// Contents does, as part of the step pushed since the undo stack was
    /// `undo_len` long: unless a locked cell on a protected sheet is among
    /// them.
    pub(super) fn clear_links_touching(
        &mut self,
        range: CellRange,
        before: LinkStep,
        undo_len: usize,
    ) {
        if self.book.first_locked_in(self.sheet, range).is_some() {
            return;
        }
        if self.book.remove_links_touching(self.sheet, range) {
            self.record_links(before, undo_len);
        }
    }

    /// Puts back the links as `before` had them, then moves them as Excel
    /// moves links with Insert or Delete Cells (`edit` in the lanes
    /// `lanes`), recording the change in the step pushed since the undo
    /// stack was `undo_len` long. The cut and paste that moved the cells
    /// moves links otherwise.
    pub(super) fn shift_links_in_lanes(
        &mut self,
        before: LinkStep,
        undo_len: usize,
        edit: &LineEdit,
        lanes: (u32, u32),
    ) {
        let _ = before.clone().restore(&mut self.book);
        self.book.shift_links_in_lanes(self.sheet, edit, lanes);
        self.record_links(before, undo_len);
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
            links: Some(before),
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

    /// Every cell of A1:T20 with a link, and where the link goes.
    fn links_on(book: &Book, sheet: zcel_core::SheetId) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for row in 0..20 {
            for col in 0..20 {
                let at = CellRef::new(row, col);
                if let Some(link) = book.hyperlink_at(sheet, at) {
                    out.push((at.to_string(), link.target.address()));
                }
            }
        }
        out
    }

    fn pick(state: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        state.select(at(a), false);
        state.select(at(b), true);
    }

    fn excel_oracle(file: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle")
            .join(file)
    }

    /// What `make-excel-files.ps1` had Excel do to links-src.xlsx, done
    /// here: zcel's links land on the cells Excel's did.
    #[test]
    fn links_follow_their_cells_through_what_excel_did_to_them() {
        use super::super::PasteSpecial;
        let loaded = zcel_io::load(&excel_oracle("links-src.xlsx")).unwrap();
        let mut s = GridState::new(loaded.book);
        let sheet = s.sheet();
        s.sort_with_keys(
            CellRange::new(at("A1"), at("C6")),
            false,
            vec![zcel_core::SortKey::descending(0)],
        )
        .unwrap();
        pick(&mut s, "A2:B3");
        s.copy(false).unwrap();
        pick(&mut s, "F1");
        s.paste(None);
        pick(&mut s, "B3:B5");
        s.copy(false).unwrap();
        pick(&mut s, "H1");
        let clip = s.clip().cloned();
        s.try_paste_from(clip, None, &PasteSpecial::values())
            .unwrap();
        pick(&mut s, "F1:F4");
        s.fill_down();
        pick(&mut s, "A4:B5");
        s.copy(true).unwrap();
        pick(&mut s, "J10");
        s.paste(None);
        pick(&mut s, "B2");
        s.shift_cells(true, zcel_core::Axis::Rows).unwrap();
        pick(&mut s, "A1");
        s.shift_cells(false, zcel_core::Axis::Rows).unwrap();
        pick(&mut s, "A1:B1");
        s.copy(false).unwrap();
        pick(&mut s, "P1");
        let clip = s.clip().cloned();
        s.try_paste_from(clip, None, &PasteSpecial::transposed())
            .unwrap();
        pick(&mut s, "F3");
        s.delete();
        pick(&mut s, "N1:N2");
        s.fill_to(CellRange::new(at("N1"), at("N6")));

        let excel = zcel_io::load(&excel_oracle("links-edited.xlsx"))
            .unwrap()
            .book;
        let ours = links_on(&s.book, sheet);
        assert_eq!(ours, links_on(&excel, excel.first_sheet()));
        assert_eq!(ours.len(), 13, "{ours:?}");
    }

    #[test]
    fn delete_takes_links_and_a_protected_sheet_lets_links_go_but_pastes_none() {
        let mut s = GridState::new(Book::new());
        s.set_cell(at("A1"), "a").unwrap();
        for (cells, to) in [("A1", "a"), ("B1:B3", "b"), ("C1", "c")] {
            pick(&mut s, cells);
            s.set_hyperlink(&format!("https://{to}.example/"), None)
                .unwrap();
        }
        // Delete, as Excel's Clear Contents, takes a link it touches whole.
        pick(&mut s, "B2");
        s.delete();
        assert!(s.hyperlink_at(at("B1")).is_none());
        assert!(s.hyperlink_at(at("A1")).is_some());
        s.undo();
        assert!(s.hyperlink_at(at("B3")).is_some());

        pick(&mut s, "A1:C3");
        s.set_style(zcel_core::StylePatch {
            unlocked: Some(true),
            ..zcel_core::StylePatch::default()
        });
        // Formatting allowed, so a paste of everything may come.
        let protection = zcel_core::SheetProtection {
            format_cells: true,
            ..zcel_core::SheetProtection::default()
        };
        s.protect_sheet(protection, "");
        // Pasted there, the cell comes but its link does not; pasted over,
        // and deleted, links go.
        pick(&mut s, "A1");
        s.copy(false).unwrap();
        pick(&mut s, "A2");
        s.paste(None);
        assert_eq!(s.input(at("A2")).as_deref(), Some("a"));
        assert!(s.hyperlink_at(at("A2")).is_none());
        pick(&mut s, "C3");
        s.copy(false).unwrap();
        pick(&mut s, "C1");
        s.paste(None);
        assert!(s.hyperlink_at(at("C1")).is_none());
        pick(&mut s, "A1");
        s.delete();
        assert!(s.hyperlink_at(at("A1")).is_none());
        pick(&mut s, "B2");
        s.delete();
        assert!(s.hyperlink_at(at("B1")).is_none());
        assert!(s.take_refusal().is_none());
        // Putting one on is still refused.
        pick(&mut s, "C2");
        s.set_hyperlink("https://new.example/", None).unwrap();
        assert!(s.hyperlink_at(at("C2")).is_none());
        assert!(s.take_refusal().is_some());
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
