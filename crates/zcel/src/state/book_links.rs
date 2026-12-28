//! Links to other workbooks as the window works with them: how formulas
//! that read another workbook are shown and typed, which links have to be
//! read again, and the commands of the Workbook Links pane, each one step
//! to undo.
//!
//! Nothing here opens a file. The window reads the sources
//! (`workbook/links.rs`), and only those the person asked for: a link
//! typed, refreshed or changed here is read, and so is one of a workbook
//! that is open; one that came with a file is not, until they say so.
//!
//! A cell holds the whole path of the workbook it reads. While that
//! workbook is open its formulas show the file name alone, as Excel's do,
//! and a file name typed alone means the open workbook of that name.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use zcel_core::CellRef;
use zcel_core::formula::{ExternalPlace, book_file_name, external_reads, map_externals};
use zcel_core::{Book, LinkEdits, LinkUpdate, LinkUse, Links};

use super::names::NameStep;
use super::{Change, GridState};

/// Paths are one file whatever their case, as Windows and macOS have it.
fn key(path: &str) -> String {
    path.to_lowercase()
}

/// Which links may be read, and which should be.
#[derive(Debug, Clone, Default)]
pub(super) struct LinkReads {
    /// The other workbooks open, by path.
    open: Vec<String>,
    /// This one, by path, once it is a file.
    own: Option<String>,
    /// Those the person asked for since the workbook was opened.
    allowed: BTreeSet<String>,
    /// Those formulas read cells of that nobody has read, for the window
    /// to read.
    wanted: Vec<String>,
    /// The same, but not to be read before the person says so.
    unread: BTreeSet<String>,
    /// What reads each link, by the revision it was listed at.
    uses: RefCell<Option<(u64, Rc<Vec<LinkUse>>)>>,
}

impl LinkReads {
    /// What the windows on one workbook share of it.
    pub(super) fn shared(&self) -> Self {
        Self {
            allowed: self.allowed.clone(),
            unread: self.unread.clone(),
            ..Self::default()
        }
    }

    pub(super) fn adopt(&mut self, shared: Self) {
        self.allowed = shared.allowed;
        self.unread = shared.unread;
    }

    fn is_open(&self, path: &str) -> bool {
        self.open.iter().any(|p| key(p) == key(path))
    }

    /// The open workbook called `name`, where only one is.
    fn open_named(&self, name: &str) -> Option<&String> {
        let named = |p: &&String| key(book_file_name(p)) == key(name);
        let mut found = self.open.iter().filter(named);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }
}

impl GridState {
    /// Says which other workbooks are open.
    pub fn set_open_books(&mut self, paths: Vec<String>) {
        self.link_reads.open = paths;
    }

    /// Says where this workbook is, once it is somewhere.
    pub fn set_own_file(&mut self, path: Option<String>) {
        self.link_reads.own = path;
    }

    pub(super) fn own_file(&self) -> Option<&str> {
        self.link_reads.own.as_deref()
    }

    /// A cell's input as it is shown and typed: a formula in the formula
    /// language and in the workbook's reference style, for a formula in
    /// `at`, with the workbooks that are open called by file name.
    pub fn shown_input<'a>(&self, input: &'a str, at: CellRef) -> Cow<'a, str> {
        if self.is_r1c1() && input.starts_with('=') {
            let own = self.shown_a1(&self.in_style(input, at)).into_owned();
            return Cow::Owned(own);
        }
        self.shown_a1(input)
    }

    fn shown_a1<'a>(&self, input: &'a str) -> Cow<'a, str> {
        let Some(formula) = input.strip_prefix('=') else {
            return self.formula_locale.localize_input(input);
        };
        if self.link_reads.open.is_empty() || !formula.contains('!') {
            return self.formula_locale.localize_input(input);
        }
        let short = map_externals(formula, &|book, _| {
            let name = book_file_name(book);
            let open = self.link_reads.open_named(name)?;
            (key(open) == key(book)).then(|| ExternalPlace {
                book: name.to_owned(),
                sheet: None,
            })
        });
        let short = format!("={short}");
        Cow::Owned(self.formula_locale.localize_input(&short).into_owned())
    }

    /// What was typed for a formula in `at` as a cell holds it: the other
    /// way round.
    pub fn typed_input(&self, typed: &str, at: CellRef) -> String {
        // `+RC[-1]` is a formula as `+A1` is. It is told here, as the text
        // reads otherwise in A1: `+RC1` is a cell there.
        if self.is_r1c1() && typed.starts_with(['+', '-', '@']) {
            let formula = format!("={}", typed.strip_prefix('@').unwrap_or(typed));
            if self.typed_in_a1_at(&formula, at) != formula {
                let sign = if typed.starts_with('@') { "@" } else { "" };
                let entry = format!("{sign}{}", &self.typed_input(&formula, at)[1..]);
                if let Some(input) = self.book.signed_formula(&entry) {
                    return input;
                }
            }
        }
        let typed = if typed.starts_with('=') {
            self.typed_in_a1_at(typed, at)
        } else {
            typed.into()
        };
        let input = self.formula_locale.delocalize_input(&typed).into_owned();
        match input.strip_prefix('=') {
            Some(formula) if formula.contains('!') => {
                let whole = map_externals(formula, &|book, _| {
                    let path = self.whole_path(book)?;
                    (path != book).then_some(ExternalPlace {
                        book: path,
                        sheet: None,
                    })
                });
                format!("={whole}")
            }
            _ => input,
        }
    }

    /// Where the workbook a formula calls `book` is, where that is known.
    fn whole_path(&self, book: &str) -> Option<String> {
        if zcel_io::links::is_absolute(book) {
            // Excel takes either slash.
            let web = zcel_io::links::is_web(book);
            return Some(match book.as_bytes().get(1) {
                Some(b':') if !web => book.replace('/', "\\"),
                _ => book.to_owned(),
            });
        }
        if let Some(open) = self.link_reads.open_named(book) {
            return Some(open.clone());
        }
        let index = self.book.external_index(book)?;
        // A bare number is a file's way to call a link.
        let numbered = book.bytes().all(|b| b.is_ascii_digit());
        (!numbered).then(|| self.book.external_books()[index].path.clone())
    }

    /// Notes that the person typed `input`, so that the workbooks it reads
    /// may be read. Says why not when one cannot be found.
    pub(super) fn type_links(&mut self, input: &str) -> Result<(), String> {
        let Some(formula) = input.strip_prefix('=') else {
            return Ok(());
        };
        for read in external_reads(formula) {
            let Some(path) = self.whole_path(read.book()) else {
                return Err(format!(
                    "zcel can\u{2019}t find {}. Save and open that workbook, or type its whole \
                     path, as in 'C:\\Budget\\[Plan.xlsx]Sheet1'!A1.",
                    read.book()
                ));
            };
            self.link_reads.allowed.insert(key(&path));
        }
        Ok(())
    }

    /// Finds what the cells and names a step wrote read of other
    /// workbooks that nobody has read yet.
    pub(super) fn touch_links(&mut self, change: &Change) {
        let mut paths = BTreeSet::new();
        for (sheet, at, _) in &change.edits {
            paths.extend(self.book.unread_links_at(*sheet, *at));
        }
        for step in &change.names {
            if let Some(formula) = step.definition_in(&self.book) {
                paths.extend(self.book.unread_links_in(formula));
            }
        }
        for path in paths {
            // Numbered, it is a link the file has no part for.
            if path.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            self.book.add_external(&path);
            let known = key(&path);
            if self.link_reads.allowed.contains(&known) || self.link_reads.is_open(&path) {
                if !self.link_reads.wanted.contains(&path) {
                    self.link_reads.wanted.push(path);
                }
            } else {
                self.link_reads.unread.insert(path);
            }
        }
    }

    /// The workbooks to read now, by path.
    pub fn take_wanted_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.link_reads.wanted)
    }

    /// Whether formulas read cells of other workbooks that wait for the
    /// person to have them read.
    pub fn has_unread_links(&self) -> bool {
        !self.link_reads.unread.is_empty()
    }

    /// The person would rather not have them read.
    pub fn leave_links_unread(&mut self) {
        self.link_reads.unread.clear();
    }

    /// The links the workbook has, in the order of their file names.
    pub fn book_links(&self) -> Rc<Vec<LinkUse>> {
        let mut kept = self.link_reads.uses.borrow_mut();
        if let Some((revision, uses)) = &*kept
            && *revision == self.revision
        {
            return uses.clone();
        }
        let mut uses = self.book.link_uses();
        uses.sort_by_key(|u| (key(book_file_name(&u.path)), key(&u.path)));
        let uses = Rc::new(uses);
        *kept = Some((self.revision, uses.clone()));
        uses
    }

    /// Reads the link to the workbook at `path` again from `source`. No
    /// step to undo, as in Excel. Returns whether anything changed.
    pub fn refresh_link(&mut self, path: &str, source: &Book) -> bool {
        self.link_reads.allowed.insert(key(path));
        self.link_reads.unread.retain(|p| key(p) != key(path));
        let Some(index) = self.book.external_index(path) else {
            return false;
        };
        let was = self.book.links();
        self.book.update_link(index, source);
        let changed = !Arc::ptr_eq(&was, &self.book.links());
        if changed {
            self.revision += 1;
        }
        changed
    }

    /// Change Source: leads the link to the workbook at `path`, which is
    /// `source`, and reads it.
    pub fn change_link_source(&mut self, index: usize, path: &str, source: &Book) {
        if !self.commit() || index >= self.book.external_books().len() {
            return;
        }
        self.link_reads.allowed.insert(key(path));
        let was = self.book.links();
        let edits = self.book.change_link(index, path, source);
        self.link_step(was, edits, |book| {
            if let Some(index) = book.external_index(path) {
                book.update_link(index, source);
            }
        });
    }

    /// Break Links: every formula that reads one of the links becomes the
    /// value it shows. Names keep reading them, as in Excel.
    pub fn break_links(&mut self, links: &[usize]) {
        if !self.commit() {
            return;
        }
        let was = self.book.links();
        let edits = self.book.break_links(links);
        self.link_step(was, edits, |_| ());
    }

    fn link_step(&mut self, was: Arc<Links>, edits: LinkEdits, then: impl FnOnce(&mut Book)) {
        let view = self.view();
        let inverse = self.book.apply_inputs(&edits.cells);
        let mut names = Vec::new();
        for (name, scope, formula) in edits.names {
            if let Ok(previous) = self.book.define_name(&name, scope, &formula) {
                names.push(NameStep::new(name, scope, previous));
            }
        }
        then(&mut self.book);
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            edits: inverse,
            names,
            book_links: Some(was),
            ..Change::at(view)
        });
    }

    /// Refresh settings: what opening the workbook does about its links.
    pub fn set_link_update(&mut self, update: LinkUpdate) {
        if update == self.book.link_update() || !self.commit() {
            return;
        }
        let was = self.book.links();
        self.book.set_link_update(update);
        self.revision += 1;
        self.push_change(Change {
            book_links: Some(was),
            ..Change::at(self.view())
        });
    }

    /// Find next: goes to the next cell that reads the link, after the
    /// active cell, round the workbook. `false` when no cell on a sheet
    /// that shows reads it.
    pub fn find_next_link(&mut self, index: usize) -> bool {
        if !self.commit() {
            return false;
        }
        let uses = self.book_links();
        let Some(link) = uses.iter().find(|u| u.index == index) else {
            return false;
        };
        let order = self.book.sheet_ids();
        let place = |sheet| order.iter().position(|s| *s == sheet);
        let mut cells: Vec<_> = link
            .cells
            .iter()
            .filter(|(s, _)| self.book.sheet_visibility(*s) == zcel_core::SheetVisibility::Visible)
            .map(|(s, at)| (place(*s), at.row, at.col, *s, *at))
            .collect();
        cells.sort_unstable_by_key(|(sheet, row, col, ..)| (*sheet, *row, *col));
        let here = (place(self.sheet), self.active.row, self.active.col);
        let next = cells
            .iter()
            .find(|(sheet, row, col, ..)| (*sheet, *row, *col) > here)
            .or(cells.first());
        let Some((.., sheet, at)) = next.copied() else {
            return false;
        };
        self.switch_sheet(sheet);
        self.select(at, false);
        self.scroll_into_view(at);
        true
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{CellRef, SheetId};

    use super::*;

    const PLAN: &str = r"C:\money\Plan.xlsx";
    const OTHER: &str = r"C:\money\Other one.xlsx";

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn source(scale: f64) -> Book {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, n) in [("A1", 1.), ("A2", 2.), ("A3", 3.)] {
            book.set_input(s, at(cell), &(n * scale).to_string())
                .unwrap();
        }
        book.define_name("Rate", None, "Sheet1!$A$2").unwrap();
        book
    }

    fn enter(s: &mut GridState, cell: &str, text: &str) {
        s.select(at(cell), false);
        s.type_text(text);
        s.commit();
    }

    fn show(s: &GridState, cell: &str) -> String {
        s.book
            .get(s.sheet(), at(cell))
            .map_or_else(String::new, ToString::to_string)
    }

    fn held(s: &GridState, cell: &str) -> String {
        s.book
            .input(s.sheet(), at(cell))
            .unwrap_or_default()
            .into_owned()
    }

    fn read_wanted(s: &mut GridState, source: &Book) -> Vec<String> {
        let wanted = s.take_wanted_links();
        for path in &wanted {
            s.refresh_link(path, source);
        }
        wanted
    }

    fn linked() -> GridState {
        let mut s = GridState::new(Book::new());
        enter(&mut s, "A1", r"='C:\money\[Plan.xlsx]Sheet1'!A1");
        enter(&mut s, "B2", r"=SUM('C:\money\[Plan.xlsx]Sheet1'!A1:A3)");
        enter(&mut s, "C1", r"='C:\money\Plan.xlsx'!Rate");
        read_wanted(&mut s, &source(1.));
        s
    }

    #[test]
    fn a_reference_typed_to_a_closed_workbook_is_read_and_shows_its_path() {
        let mut s = GridState::new(Book::new());
        enter(&mut s, "A1", r"='C:/money/[Plan.xlsx]Sheet1'!A1");
        assert_eq!(s.error(), None);
        assert_eq!(read_wanted(&mut s, &source(1.)), [PLAN]);
        assert_eq!(show(&s, "A1"), "1");
        s.select(at("A1"), false);
        assert_eq!(s.formula_text(), r"='C:\money\[Plan.xlsx]Sheet1'!A1");
        // The same cell again needs no reading; another does.
        enter(&mut s, "A2", r"='C:\money\[Plan.xlsx]Sheet1'!A1*2");
        assert!(s.take_wanted_links().is_empty());
        assert_eq!(show(&s, "A2"), "2");
        enter(&mut s, "A3", r"='C:\money\[Plan.xlsx]Sheet1'!A3");
        assert_eq!(read_wanted(&mut s, &source(1.)), [PLAN]);
        assert_eq!(show(&s, "A3"), "3");
        assert_eq!(s.book_links().len(), 1);
        assert_eq!(s.book_links()[0].cells.len(), 3);
    }

    #[test]
    fn an_open_workbook_is_called_by_its_file_name() {
        let mut s = GridState::new(Book::new());
        s.set_open_books(vec![PLAN.into(), OTHER.into()]);
        enter(&mut s, "A1", "=[plan.xlsx]Sheet1!A1+Plan.xlsx!Rate");
        assert_eq!(
            held(&s, "A1"),
            r"='C:\money\[Plan.xlsx]Sheet1'!A1+'C:\money\Plan.xlsx'!Rate"
        );
        read_wanted(&mut s, &source(1.));
        assert_eq!(show(&s, "A1"), "3");
        s.select(at("A1"), false);
        assert_eq!(s.formula_text(), "=[Plan.xlsx]Sheet1!A1+Plan.xlsx!Rate");
        enter(&mut s, "A2", "='[Other one.xlsx]Sheet1'!A1");
        assert_eq!(held(&s, "A2"), r"='C:\money\[Other one.xlsx]Sheet1'!A1");
        // Editing starts from the same text and changes nothing.
        s.select(at("A1"), false);
        let before = s.revision();
        s.begin_edit();
        assert_eq!(s.formula_text(), "=[Plan.xlsx]Sheet1!A1+Plan.xlsx!Rate");
        assert!(s.commit());
        assert_eq!(s.revision(), before);
        // Closed, it shows where it is.
        s.set_open_books(Vec::new());
        assert_eq!(
            s.formula_text(),
            r"='C:\money\[Plan.xlsx]Sheet1'!A1+'C:\money\Plan.xlsx'!Rate"
        );
        // Two of one name are told apart by their folders.
        s.set_open_books(vec![PLAN.into(), r"D:\Plan.xlsx".into()]);
        assert!(s.formula_text().contains(r"C:\money\"));
    }

    #[test]
    fn a_workbook_that_cannot_be_found_is_refused() {
        let mut s = GridState::new(Book::new());
        s.select(at("A1"), false);
        s.type_text("=[Nowhere.xlsx]Sheet1!A1");
        assert!(!s.commit());
        assert!(s.error().unwrap().contains("Nowhere.xlsx"));
        assert!(s.take_wanted_links().is_empty());
    }

    #[test]
    fn a_link_that_came_with_a_file_is_read_only_when_asked() {
        let mut s = GridState::new(linked().book);
        assert!(s.take_wanted_links().is_empty());
        assert!(!s.has_unread_links());
        // A copy that reads a cell the file has no value for waits.
        s.book
            .set_input(s.sheet(), at("A9"), r"='C:\money\[Plan.xlsx]Sheet1'!B1")
            .unwrap();
        s.select(at("A9"), false);
        s.copy(false);
        s.select(at("C9"), false);
        s.paste(None);
        assert!(s.take_wanted_links().is_empty());
        assert!(s.has_unread_links());
        s.refresh_link(PLAN, &source(1.));
        assert!(!s.has_unread_links());
        // From then on it is read as needed.
        s.select(at("A9"), false);
        s.copy(false);
        s.select(at("D9"), false);
        s.paste(None);
        assert_eq!(s.take_wanted_links(), [PLAN]);
    }

    #[test]
    fn a_refresh_is_no_step_but_changes_the_workbook() {
        let mut s = linked();
        let (revision, steps) = (s.revision(), s.undo.len());
        assert!(!s.refresh_link(PLAN, &source(1.)));
        assert_eq!(s.revision(), revision);
        assert!(s.refresh_link(PLAN, &source(10.)));
        assert_ne!(s.revision(), revision);
        assert_eq!(s.undo.len(), steps);
        assert_eq!((show(&s, "B2"), show(&s, "C1")), ("60".into(), "20".into()));
    }

    #[test]
    fn changing_the_source_is_one_step() {
        let mut s = linked();
        s.define_name("Far", None, r"'C:\money\[Plan.xlsx]Sheet1'!$A$1")
            .unwrap();
        read_wanted(&mut s, &source(1.));
        let index = s.book_links()[0].index;
        s.change_link_source(index, OTHER, &source(5.));
        assert_eq!(show(&s, "B2"), "30");
        assert_eq!(held(&s, "A1"), r"='C:\money\[Other one.xlsx]Sheet1'!A1");
        let far = |s: &GridState| s.book.name_formula("Far", None).unwrap().to_owned();
        assert!(far(&s).contains("Other one"));
        assert_eq!(s.book_links()[0].path, OTHER);
        s.undo();
        assert_eq!(show(&s, "B2"), "6");
        assert_eq!(held(&s, "A1"), r"='C:\money\[Plan.xlsx]Sheet1'!A1");
        assert!(far(&s).contains("Plan"));
        assert_eq!(s.book_links()[0].path, PLAN);
        s.redo();
        assert_eq!(show(&s, "B2"), "30");
        assert_eq!(s.book_links()[0].path, OTHER);
        assert_eq!(s.book_links().len(), 1);
    }

    #[test]
    fn breaking_links_is_one_step() {
        let mut s = linked();
        enter(
            &mut s,
            "D1",
            r"='C:\money\[Other one.xlsx]Sheet1'!A1+'C:\money\[Plan.xlsx]Sheet1'!A1",
        );
        read_wanted(&mut s, &source(4.));
        assert_eq!(show(&s, "D1"), "5");
        let all: Vec<_> = s.book_links().iter().map(|u| u.index).collect();
        assert_eq!(all.len(), 2);
        s.break_links(&all);
        assert!(s.book_links().is_empty());
        assert_eq!((held(&s, "B2"), held(&s, "D1")), ("6".into(), "5".into()));
        s.undo();
        assert_eq!(s.book_links().len(), 2);
        assert_eq!(show(&s, "D1"), "5");
        assert!(held(&s, "D1").starts_with('='));
        s.redo();
        assert!(s.book_links().is_empty());
        assert_eq!(held(&s, "D1"), "5");
    }

    #[test]
    fn undoing_a_step_with_links_puts_arrays_back_whole() {
        let mut s = linked();
        let far = r"'C:\money\[Plan.xlsx]Sheet1'!A1:A3";
        enter(&mut s, "E1", &format!("={far}"));
        let sheet = s.sheet();
        let block = zcel_core::CellRange::new(at("G1"), at("G3"));
        s.book
            .set_array_formula(sheet, block, &format!("={far}*2"))
            .unwrap();
        s.define_name("Far", None, r"'C:\money\[Plan.xlsx]Sheet1'!$A$1")
            .unwrap();
        read_wanted(&mut s, &source(1.));
        let cells = [
            "A1", "B2", "C1", "E1", "E2", "E3", "G1", "G2", "G3", "E4", "G4",
        ];
        let state = |s: &GridState| {
            let each = cells.map(|c| (held(s, c), show(s, c)));
            let blocks = ["E1", "G1"].map(|c| {
                let fixed = s.book.fixed_array(s.sheet(), at(c));
                (fixed, s.book.spill_range(s.sheet(), at(c)))
            });
            let far = s.book.name_formula("Far", None).map(ToOwned::to_owned);
            (each, blocks, far, s.book.links())
        };
        let before = state(&s);
        assert_eq!((show(&s, "E3"), show(&s, "G3")), ("3".into(), "6".into()));
        let index = s.book_links()[0].index;

        s.break_links(&[index]);
        assert_eq!((held(&s, "E3"), held(&s, "G3")), ("3".into(), "6".into()));
        let broken = state(&s);
        s.undo();
        assert_eq!(state(&s), before);
        s.redo();
        assert_eq!(state(&s), broken);
        s.undo();

        s.change_link_source(index, OTHER, &source(5.));
        assert_eq!((show(&s, "E3"), show(&s, "G3")), ("15".into(), "30".into()));
        let changed = state(&s);
        s.undo();
        assert_eq!(state(&s), before);
        s.redo();
        assert_eq!(state(&s), changed);
    }

    #[test]
    fn a_refresh_after_a_step_outlives_undoing_it() {
        let mut s = linked();
        s.set_link_update(LinkUpdate::Always);
        s.refresh_link(PLAN, &source(10.));
        s.undo();
        assert_eq!(s.book.link_update(), LinkUpdate::Ask);
        assert_eq!(show(&s, "B2"), "60");
    }

    #[test]
    fn find_next_goes_round_the_cells_that_read_the_link() {
        let mut s = linked();
        let first = s.sheet();
        s.add_sheet();
        let second = s.sheet();
        enter(&mut s, "B7", r"='C:\money\[Plan.xlsx]Sheet1'!A1");
        let index = s.book_links()[0].index;
        let mut seen: Vec<(SheetId, String)> = Vec::new();
        for _ in 0..4 {
            assert!(s.find_next_link(index));
            seen.push((s.sheet(), s.active().to_string()));
        }
        let place = |s, at: &str| (s, at.to_owned());
        assert_eq!(
            seen,
            [
                place(first, "A1"),
                place(first, "C1"),
                place(first, "B2"),
                place(second, "B7"),
            ]
        );
    }
}
