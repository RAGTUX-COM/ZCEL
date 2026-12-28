//! Links to other workbooks: what the book knows of each workbook its
//! formulas read (where it is, its sheets and names, and the cells read
//! of it, as its file or the last update cached them), and the commands
//! of the Workbook Links pane, which update a link from its source,
//! change the source and break the link.
//!
//! Nothing here opens a file: whoever updates a link hands over the
//! source as a [`Book`]. The formulas call a linked workbook by its path
//! (see `formula/external.rs`); a file numbers them, in the order of
//! [`Book::external_books`].

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use super::{Addr, Book, CellInput};
use crate::formula::{self, Expr, ExternalPlace, ExternalRead, external_reads};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

/// Another workbook formulas read, and what is cached of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalBook {
    /// Where the workbook is: its whole path or address, or its file name
    /// alone where the folder is not known. Empty for a link zcel does
    /// not read, such as one to a program (DDE).
    pub path: String,
    pub sheets: Vec<ExternalSheet>,
    /// The workbook's own defined names.
    pub names: Vec<ExternalBookName>,
    /// Another place the file gives for the workbook, to look in when it
    /// is not at `path`.
    pub alternate: Option<String>,
    /// Which link of the file the book was read from this is, from 1.
    pub part: Option<usize>,
    /// What the link holds differs from what the file has for it.
    pub changed: bool,
    /// The link was broken; it keeps its number for whatever else in the
    /// file still reads it.
    pub broken: bool,
    /// A part of the file that is no cell and no name reads it: a chart,
    /// or a shape.
    pub elsewhere: bool,
}

impl ExternalBook {
    /// The workbook at `path`, nothing of it read yet.
    pub fn at(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Self::default()
        }
    }

    /// The workbook's file name.
    pub fn name(&self) -> &str {
        formula::book_file_name(&self.path)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalSheet {
    pub name: String,
    pub cells: HashMap<CellRef, CellValue>,
    /// The sheet could not be read when the link was last updated; its
    /// cells are `#REF!`.
    pub missing: bool,
}

/// A defined name of another workbook.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExternalBookName {
    pub name: String,
    /// What it stands for, without the `=`: `'Sheet1'!$A$1`.
    pub formula: String,
}

/// What a name of another workbook stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum ExternalTarget {
    Cells(String, CellRange),
    Value(CellValue),
}

/// What opening the workbook does about its links, as its file says
/// (`updateLinks`) and the pane's settings show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkUpdate {
    /// Ask before updating.
    #[default]
    Ask,
    /// Update without asking.
    Always,
    /// Neither ask nor update.
    Never,
}

/// The book's links as they were, to put back.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Links {
    books: Vec<ExternalBook>,
    update: LinkUpdate,
    places: Places,
}

impl Links {
    fn new(books: Vec<ExternalBook>, update: LinkUpdate) -> Self {
        Self {
            books,
            update,
            places: Places::default(),
        }
    }

    fn places(&self) -> &Index {
        self.places.0.get_or_init(|| Index::of(&self.books))
    }

    fn sheet(&self, book: usize, name: &str) -> Option<&ExternalSheet> {
        let at = self.places().sheets.get(book)?;
        self.books[book]
            .sheets
            .get(*at.get(&name.to_ascii_lowercase())?)
    }

    fn name(&self, book: usize, name: &str) -> Option<&ExternalBookName> {
        let at = self.places().names.get(book)?;
        self.books[book]
            .names
            .get(*at.get(&name.to_ascii_lowercase())?)
    }

    /// The books, to change them.
    pub(super) fn push(&mut self, links: &[ExternalBook]) {
        self.books_mut().extend_from_slice(links);
    }

    fn books_mut(&mut self) -> &mut Vec<ExternalBook> {
        self.places = Places::default();
        &mut self.books
    }
}

/// Where the links, their sheets and their names are, worked out when
/// first asked for: a file may have as many of each as it has formulas,
/// and every formula looks its own up.
#[derive(Debug, Default)]
struct Places(OnceLock<Index>);

impl Clone for Places {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// It follows from the links, so two of the same links are alike.
impl PartialEq for Places {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug, Default)]
struct Index {
    paths: HashMap<String, usize>,
    /// By path without capitals, the first of those alike.
    folded: HashMap<String, usize>,
    /// By file name; `None` where several links have it.
    named: HashMap<String, Option<usize>>,
    /// Of each link, by name without capitals.
    sheets: Vec<HashMap<String, usize>>,
    names: Vec<HashMap<String, usize>>,
}

impl Index {
    fn of(books: &[ExternalBook]) -> Self {
        fn first<'a>(names: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
            let mut out = HashMap::new();
            for (i, name) in names.enumerate() {
                out.entry(name.to_ascii_lowercase()).or_insert(i);
            }
            out
        }
        let mut out = Self::default();
        for (i, book) in books.iter().enumerate() {
            out.paths.entry(book.path.clone()).or_insert(i);
            let folded = book.path.to_ascii_lowercase();
            out.folded.entry(folded).or_insert(i);
            if !book.path.is_empty() {
                let name = book.name().to_ascii_lowercase();
                let named = out.named.entry(name);
                named.and_modify(|n| *n = None).or_insert(Some(i));
            }
            let sheets = book.sheets.iter().map(|s| s.name.as_str());
            out.sheets.push(first(sheets));
            let names = book.names.iter().map(|n| n.name.as_str());
            out.names.push(first(names));
        }
        out
    }
}

/// A link the book has, and what reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkUse {
    /// The link's place in [`Book::external_books`].
    pub index: usize,
    pub path: String,
    /// The cells whose formulas read it, in sheet and cell order.
    pub cells: Vec<(SheetId, CellRef)>,
    /// A defined name reads it.
    pub in_name: bool,
    /// Something zcel does not list reads it, such as a chart.
    pub elsewhere: bool,
}

/// What changing a link or breaking it does to the book's cells and
/// names, for the caller to apply as one step.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkEdits {
    pub cells: Vec<(SheetId, CellRef, CellInput)>,
    /// Names and the definitions they take.
    pub names: Vec<(String, Option<SheetId>, String)>,
}

fn holds_all(sheet: &ExternalSheet, range: CellRange) -> bool {
    (range.start.row..=range.end.row).all(|row| {
        (range.start.col..=range.end.col)
            .all(|col| sheet.cells.contains_key(&CellRef::new(row, col)))
    })
}

/// Reads of a workbook gathered by sheet: its name without capitals, as it
/// is first written, and the ranges read of it.
fn by_sheet(reads: Vec<(String, CellRange)>) -> BTreeMap<String, (String, Vec<CellRange>)> {
    let mut out: BTreeMap<String, (String, Vec<CellRange>)> = BTreeMap::new();
    for (name, range) in reads {
        let key = name.to_ascii_lowercase();
        let (_, ranges) = out.entry(key).or_insert_with(|| (name, Vec::new()));
        ranges.push(range);
    }
    out
}

/// Those of `cells` that lie in one of `ranges`, going down the sheet once
/// with the columns the ranges cover there.
fn within(mut cells: Vec<CellRef>, mut ranges: Vec<CellRange>) -> Vec<CellRef> {
    cells.sort_unstable_by_key(|at| (at.row, at.col));
    let corners = |r: &CellRange| (r.start.row, r.end.row, r.start.col, r.end.col);
    ranges.sort_unstable_by_key(corners);
    ranges.dedup();
    let last = ranges.iter().map(|r| r.end.col).max().unwrap_or(0);
    // How many of the ranges that reach this row cover each column.
    let mut covered = vec![0_i32; last as usize + 1];
    let cover = |covered: &mut [i32], r: &CellRange, by: i32| {
        let columns = &mut covered[r.start.col as usize..=r.end.col as usize];
        columns.iter_mut().for_each(|c| *c += by);
    };
    let mut ends: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();
    let mut next = 0;
    let mut out = Vec::new();
    for row in cells.chunk_by(|a, b| a.row == b.row) {
        let at = row[0].row;
        while let Some(range) = ranges.get(next).filter(|r| r.start.row <= at) {
            if range.end.row >= at {
                cover(&mut covered, range, 1);
                ends.push(Reverse((range.end.row, next)));
            }
            next += 1;
        }
        while let Some(Reverse((_, i))) = ends.peek().copied().filter(|e| e.0.0 < at) {
            cover(&mut covered, &ranges[i], -1);
            ends.pop();
        }
        let is_read = |at: &&CellRef| covered.get(at.col as usize).is_some_and(|n| *n > 0);
        out.extend(row.iter().filter(is_read));
    }
    out
}

pub(super) fn reads_external(expr: &Expr) -> bool {
    super::inspect::reads(expr, &|e| {
        matches!(e, Expr::External(_) | Expr::ExternalName(_))
    })
}

/// The sheet of `source` a reference to `sheet` reads: the one of that
/// name, or the only one there is.
fn source_sheet(source: &Book, sheet: &str) -> Option<SheetId> {
    if let Some(found) = source.worksheet_by_name(sheet) {
        return Some(found);
    }
    match source.sheet_ids().as_slice() {
        [only] => source
            .worksheet_by_name(source.sheet_name(*only))
            .filter(|s| s == only),
        _ => None,
    }
}

impl Book {
    /// Replaces what the book knows of other workbooks.
    pub fn set_external_books(&mut self, books: Vec<ExternalBook>) {
        let update = self.links.update;
        self.set_links(Arc::new(Links::new(books, update)));
    }

    /// The other workbooks the book knows of, in the order files number
    /// them. One no formula reads any more stays among them, so that the
    /// others keep their numbers; see [`Book::link_uses`].
    pub fn external_books(&self) -> &[ExternalBook] {
        &self.links.books
    }

    /// The book's links, for [`Book::set_links`] to put back.
    pub fn links(&self) -> Arc<Links> {
        self.links.clone()
    }

    /// Puts the links back as they were, and works out again what reads
    /// them. Returns them as they are.
    pub fn set_links(&mut self, links: Arc<Links>) -> Arc<Links> {
        let was = std::mem::replace(&mut self.links, links);
        if !Arc::ptr_eq(&was, &self.links) && was.books != self.links.books {
            self.recalculate_links();
        }
        was
    }

    /// Puts the links back as they were in `was`, but with what has been
    /// read of the same workbooks since, which undoing a step does not
    /// take away. Returns them as they are.
    pub fn restore_links(&mut self, was: &Links) -> Arc<Links> {
        let mut back = was.clone();
        for book in &mut back.books {
            let now = self
                .links
                .books
                .iter()
                .find(|b| !b.path.is_empty() && b.path == book.path && !b.sheets.is_empty());
            if let Some(now) = now {
                book.sheets.clone_from(&now.sheets);
                book.names.clone_from(&now.names);
                book.changed |= now.changed;
            }
        }
        // A linked object that came with a sheet names its link by number,
        // which a save gave it.
        let now = &self.links.books;
        let kept = now.iter().rposition(|b| b.path.is_empty());
        if let Some(kept) = kept.filter(|last| *last >= back.books.len()) {
            let from = back.books.len();
            back.push(&now[from..=kept]);
        }
        self.set_links(Arc::new(back))
    }

    /// The workbooks the formula in `at` reads something of that is not
    /// known here, by path: a sheet never read, or cells not among those
    /// read, which may only be empty there.
    pub fn unread_links_at(&self, sheet: SheetId, at: CellRef) -> Vec<String> {
        let reads = self
            .cell(Addr { sheet, at })
            .and_then(|c| c.formula())
            .is_some_and(|f| reads_external(f.shape()));
        if !reads {
            return Vec::new();
        }
        self.unread_links_in(&self.input(sheet, at).unwrap_or_default())
    }

    /// The same for the text of a formula.
    pub fn unread_links_in(&self, formula: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for read in external_reads(formula) {
            let link = self
                .external_index(read.book())
                .map(|i| (i, &self.links.books[i]));
            let known = link.is_some_and(|(index, _)| {
                let cells = match &read {
                    ExternalRead::Cells { sheet, range, .. } => Some((sheet.clone(), *range)),
                    ExternalRead::Name { name, .. } => {
                        let of = self.links.name(index, name);
                        let of = of.filter(|n| !n.formula.is_empty());
                        match of.map(|n| name_target(&n.formula)) {
                            Some(Some(ExternalTarget::Cells(sheet, range))) => Some((sheet, range)),
                            Some(_) => return true,
                            None => None,
                        }
                    }
                };
                cells.is_some_and(|(sheet, range)| {
                    self.links.sheet(index, &sheet).is_some_and(|s| {
                        // No more cells are looked at than are there.
                        let size = u64::from(range.rows()) * u64::from(range.cols());
                        s.missing || size <= s.cells.len() as u64 && holds_all(s, range)
                    })
                })
            });
            let path = link.map_or(read.book(), |(_, l)| &l.path);
            if !known && !path.is_empty() && !out.iter().any(|p| p == path) {
                out.push(path.to_owned());
            }
        }
        out
    }

    /// What opening the book does about its links.
    pub fn link_update(&self) -> LinkUpdate {
        self.links.update
    }

    pub fn set_link_update(&mut self, update: LinkUpdate) {
        Arc::make_mut(&mut self.links).update = update;
    }

    /// The link to the workbook formulas call `book`: by its number, its
    /// path, or its file name where only one link has it.
    pub fn external_index(&self, book: &str) -> Option<usize> {
        let books = &self.links.books;
        if let Ok(n) = book.parse::<usize>() {
            return n.checked_sub(1).filter(|i| *i < books.len());
        }
        let places = self.links.places();
        if let Some(index) = places.paths.get(book) {
            return Some(*index);
        }
        let folded = book.to_ascii_lowercase();
        let path = places.folded.get(&folded).copied();
        path.or_else(|| places.named.get(&folded).copied().flatten())
    }

    /// Whether a formula reads what another program gives (a DDE or OLE
    /// link of a file), which only the file knows the value of.
    pub(super) fn reads_program(&self, expr: &Expr) -> bool {
        let is_program = |book: &str| {
            let index = self.external_index(book);
            index.is_some_and(|i| self.links.books[i].path.is_empty())
        };
        super::inspect::reads(expr, &|e| match e {
            Expr::External(e) => is_program(&e.book),
            Expr::ExternalName(n) => is_program(&n.book),
            _ => false,
        })
    }

    /// Adds a link to the workbook at `path`, or finds the one there is.
    pub fn add_external(&mut self, path: &str) -> usize {
        if let Some(index) = self.external_index(path) {
            if self.links.books[index].broken {
                let book = &mut Arc::make_mut(&mut self.links).books_mut()[index];
                book.broken = false;
                book.changed = true;
            }
            return index;
        }
        let books = Arc::make_mut(&mut self.links).books_mut();
        books.push(ExternalBook {
            changed: true,
            ..ExternalBook::at(path)
        });
        books.len() - 1
    }

    /// A sheet of another workbook: `None` when the workbook or sheet is
    /// not known.
    pub(crate) fn external_sheet(&self, book: &str, sheet: &str) -> Option<&ExternalSheet> {
        self.links
            .sheet(self.external_index(book)?, sheet)
            .filter(|s| !s.missing)
    }

    /// What a name of another workbook stands for.
    pub(crate) fn external_name(&self, book: &str, name: &str) -> Option<ExternalTarget> {
        match self.links.name(self.external_index(book)?, name) {
            Some(found) if !found.formula.is_empty() => name_target(&found.formula),
            // The workbook has no such name that is known of.
            _ => Some(ExternalTarget::Value(CellValue::Error(CellError::Name))),
        }
    }

    /// Whether a formula reads a name of another workbook of which nothing
    /// but the name is known, or not even that.
    pub fn reads_unread_name(&self, formula: &str) -> bool {
        if self.links.books.is_empty() {
            return false;
        }
        external_reads(formula).iter().any(|read| match read {
            ExternalRead::Name { book, name } => self.external_index(book).is_some_and(|i| {
                let known = self.links.name(i, name);
                known.is_none_or(|n| n.formula.is_empty())
            }),
            ExternalRead::Cells { .. } => false,
        })
    }

    /// The cells of formulas that read another workbook, with the text of
    /// each, kept formulas included.
    fn external_formulas(&self) -> Vec<(Addr, String)> {
        let mut out = Vec::new();
        for sheet in &self.sheets {
            for (at, cell) in sheet.grid.cells.iter() {
                let reads = match cell.formula() {
                    Some(f) => reads_external(f.shape()),
                    None => cell.kept().is_some_and(|k| k.formula.contains('!')),
                };
                if !reads {
                    continue;
                }
                let addr = Addr {
                    sheet: sheet.id,
                    at,
                };
                let text = match cell.kept() {
                    Some(kept) => kept.formula.clone(),
                    None => {
                        let input = self.input(sheet.id, at).unwrap_or_default();
                        input.strip_prefix('=').unwrap_or(&input).to_owned()
                    }
                };
                out.push((addr, text));
            }
        }
        out
    }

    /// The links something in the book reads, in the order files number
    /// them.
    pub fn link_uses(&self) -> Vec<LinkUse> {
        let books = &self.links.books;
        if books.is_empty() {
            return Vec::new();
        }
        let mut uses: Vec<LinkUse> = books
            .iter()
            .enumerate()
            .map(|(index, b)| LinkUse {
                index,
                path: b.path.clone(),
                cells: Vec::new(),
                in_name: false,
                elsewhere: b.elsewhere,
            })
            .collect();
        for (addr, text) in self.external_formulas() {
            for read in external_reads(&text) {
                if let Some(i) = self.external_index(read.book()) {
                    let cells = &mut uses[i].cells;
                    if cells.last() != Some(&(addr.sheet, addr.at)) {
                        cells.push((addr.sheet, addr.at));
                    }
                }
            }
        }
        for name in self.names() {
            for read in external_reads(name.formula()) {
                if let Some(i) = self.external_index(read.book()) {
                    uses[i].in_name = true;
                }
            }
        }
        uses.retain(|u| !u.path.is_empty() && (!u.cells.is_empty() || u.in_name || u.elsewhere));
        uses
    }

    /// Works out again every formula that reads another workbook, itself
    /// or through a name.
    fn recalculate_links(&mut self) {
        let through_names = self.names().iter().any(|n| reads_external(&n.expr));
        let cells: Vec<Addr> = self
            .sheets
            .iter()
            .flat_map(|s| {
                let formulas = s.grid.cells.iter().filter(|(_, c)| {
                    c.formula().is_some_and(|f| {
                        reads_external(f.shape()) || through_names && f.shape().uses_names()
                    })
                });
                formulas.map(|(at, _)| Addr { sheet: s.id, at })
            })
            .collect();
        self.recalculate(&cells);
    }

    /// Reads again from `source`, the workbook link `index` leads to, the
    /// cells and names the book reads there. Formulas that read them are
    /// worked out again.
    pub fn update_link(&mut self, index: usize, source: &Book) {
        if index >= self.links.books.len() {
            return;
        }
        let read = self.read_link(index, source);
        let mut links = (*self.links).clone();
        let same = {
            let was = &links.books[index];
            (&was.sheets, &was.names) == (&read.sheets, &read.names)
        };
        if !same {
            links.books_mut()[index] = read;
            self.set_links(Arc::new(links));
        }
    }

    /// The sheets and cells of link `index` that formulas and names read,
    /// its own names standing for what `names` says.
    fn link_reads(&self, index: usize, names: &[ExternalBookName]) -> Vec<(String, CellRange)> {
        let mut by_name: HashMap<String, &ExternalBookName> = HashMap::new();
        for name in names {
            by_name
                .entry(name.name.to_ascii_lowercase())
                .or_insert(name);
        }
        let mut wanted: Vec<(String, CellRange)> = Vec::new();
        let formulas = self.external_formulas();
        let texts = formulas
            .iter()
            .map(|(_, text)| text.as_str())
            .chain(self.names().iter().map(|n| n.formula()));
        for read in texts.flat_map(external_reads) {
            if self.external_index(read.book()) != Some(index) {
                continue;
            }
            match read {
                ExternalRead::Cells { sheet, range, .. } => wanted.push((sheet, range)),
                ExternalRead::Name { name, .. } => {
                    let of = by_name.get(&name.to_ascii_lowercase());
                    if let Some(ExternalTarget::Cells(sheet, range)) =
                        of.and_then(|n| name_target(&n.formula))
                    {
                        wanted.push((sheet, range));
                    }
                }
            }
        }
        wanted.sort_unstable_by(|a, b| {
            let corner = |r: &CellRange| (r.start.row, r.start.col, r.end.row, r.end.col);
            (&a.0, corner(&a.1)).cmp(&(&b.0, corner(&b.1)))
        });
        wanted.dedup();
        wanted
    }

    /// Link `index` as a file has it: with the cells that are read alone,
    /// unless something reads it that is not listed here.
    pub fn link_to_save(&self, index: usize) -> ExternalBook {
        let mut link = self.links.books[index].clone();
        if link.elsewhere {
            return link;
        }
        let mut reads = by_sheet(self.link_reads(index, &link.names));
        for sheet in &mut link.sheets {
            let ranges = reads.remove(&sheet.name.to_ascii_lowercase());
            let ranges = ranges.map(|(_, ranges)| ranges).unwrap_or_default();
            let cells = sheet.cells.keys().copied().collect();
            let mut kept = HashMap::new();
            for at in within(cells, ranges) {
                kept.extend(sheet.cells.remove_entry(&at));
            }
            sheet.cells = kept;
        }
        link
    }

    /// Link `index` as an update from `source` leaves it.
    fn read_link(&self, index: usize, source: &Book) -> ExternalBook {
        let was = &self.links.books[index];
        let names: Vec<ExternalBookName> = source
            .names()
            .iter()
            .filter(|n| n.scope().is_none() && !n.hidden())
            .map(|n| ExternalBookName {
                name: n.name().to_owned(),
                formula: n.formula().to_owned(),
            })
            .collect();
        let mut sheets: Vec<ExternalSheet> = source
            .sheet_ids()
            .into_iter()
            .filter(|s| source.worksheet_by_name(source.sheet_name(*s)) == Some(*s))
            .map(|s| ExternalSheet {
                name: source.sheet_name(s).to_owned(),
                ..ExternalSheet::default()
            })
            .collect();
        // What the formulas and names read, and what was cached before:
        // for whatever else reads the link, and for undo.
        let mut wanted = self.link_reads(index, &names);
        for sheet in &was.sheets {
            let cells = sheet.cells.keys();
            wanted.extend(cells.map(|at| (sheet.name.clone(), CellRange::single(*at))));
        }
        let mut places: HashMap<String, usize> = HashMap::new();
        for (i, sheet) in sheets.iter().enumerate() {
            places.entry(sheet.name.to_ascii_lowercase()).or_insert(i);
        }
        for (key, (name, ranges)) in by_sheet(wanted) {
            let from = source_sheet(source, &name);
            let i = *places.entry(key).or_insert_with(|| {
                sheets.push(ExternalSheet {
                    name,
                    missing: from.is_none(),
                    ..ExternalSheet::default()
                });
                sheets.len() - 1
            });
            let Some(from) = from else {
                continue;
            };
            // By the cells that are there and not by those asked for: a
            // few formulas can ask for whole sheets over and over.
            let bounds = ranges.iter().copied().reduce(|a, b| {
                CellRange::new(
                    CellRef::new(a.start.row.min(b.start.row), a.start.col.min(b.start.col)),
                    CellRef::new(a.end.row.max(b.end.row), a.end.col.max(b.end.col)),
                )
            });
            let mut there: Vec<CellRef> = bounds
                .into_iter()
                .flat_map(|bounds| source.values_in(from, bounds))
                .map(|(at, _)| at)
                .collect();
            for area in source.spill_areas(from) {
                let rows = area.start.row..=area.end.row;
                let cols = area.start.col..=area.end.col;
                there.extend(rows.flat_map(|r| cols.clone().map(move |c| CellRef::new(r, c))));
            }
            for at in within(there, ranges) {
                if let Some(value) = source.get(from, at) {
                    sheets[i].cells.insert(at, value.clone());
                }
            }
        }
        ExternalBook {
            sheets,
            names,
            changed: true,
            ..was.clone()
        }
    }

    /// Adds to link `index` what another book knew of the same workbook, but
    /// for what is known here.
    pub(super) fn learn_link(&mut self, index: usize, known: &ExternalBook) {
        let link = &mut Arc::make_mut(&mut self.links).books_mut()[index];
        for sheet in &known.sheets {
            let mut sheets = link.sheets.iter_mut();
            match sheets.find(|s| s.name.eq_ignore_ascii_case(&sheet.name)) {
                Some(own) => {
                    for (at, value) in &sheet.cells {
                        own.cells.entry(*at).or_insert_with(|| value.clone());
                    }
                }
                None => link.sheets.push(sheet.clone()),
            }
        }
        for name in &known.names {
            let mut names = link.names.iter();
            if !names.any(|n| n.name.eq_ignore_ascii_case(&name.name)) {
                link.names.push(name.clone());
            }
        }
        if link.alternate.is_none() {
            link.alternate.clone_from(&known.alternate);
        }
        link.changed = true;
    }

    /// Says that something other than a cell or a name reads link `index`.
    pub(super) fn link_read_elsewhere(&mut self, index: usize) {
        Arc::make_mut(&mut self.links).books_mut()[index].elsewhere = true;
    }

    /// Leads link `index` to the workbook at `path`, which is `source`,
    /// and gives the edits that make the formulas read it. A sheet the
    /// workbook does not have is its only sheet, if it has one.
    pub fn change_link(&mut self, index: usize, path: &str, source: &Book) -> LinkEdits {
        if index >= self.links.books.len() {
            return LinkEdits::default();
        }
        let same = self.external_index(path) == Some(index);
        let edits = self.link_edits(&[index], |_, _, _, text| {
            let text = formula::map_externals(text, &|book, sheet| {
                (self.external_index(book) == Some(index)).then(|| ExternalPlace {
                    book: path.to_owned(),
                    sheet: sheet.and_then(|name| {
                        let found = source_sheet(source, name)?;
                        let name_there = source.sheet_name(found);
                        (!name_there.eq_ignore_ascii_case(name)).then(|| name_there.to_owned())
                    }),
                })
            });
            Some(CellInput::Typed(format!("={text}")))
        });
        if !same {
            let known = self
                .links
                .books
                .iter()
                .position(|b| b.path.eq_ignore_ascii_case(path));
            let book = &mut Arc::make_mut(&mut self.links).books_mut()[index];
            match known {
                // The formulas go over to the link there already is.
                Some(known) => {
                    book.broken = true;
                    self.add_external(path);
                    debug_assert_ne!(known, index);
                }
                None => {
                    book.path = path.to_owned();
                    book.alternate = None;
                    book.changed = true;
                    book.broken = false;
                }
            }
        }
        edits
    }

    /// Breaks link `index` alone; see [`Self::break_links`].
    pub fn break_link(&mut self, index: usize) -> LinkEdits {
        self.break_links(&[index])
    }

    /// Breaks links: gives the edits that put, for every formula that
    /// reads one of them, the value it shows, a formula that reads two
    /// showing what it showed. Defined names keep reading them, as in
    /// Excel.
    pub fn break_links(&mut self, links: &[usize]) -> LinkEdits {
        let mut edits = self.link_edits(links, |_, _, _, _| None);
        edits.names.clear();
        let uses = self.link_uses();
        let in_name: HashSet<usize> = uses.iter().filter(|u| u.in_name).map(|u| u.index).collect();
        let books = Arc::make_mut(&mut self.links).books_mut();
        for index in links.iter().filter(|i| !in_name.contains(i)) {
            if let Some(book) = books.get_mut(*index) {
                book.broken = true;
            }
        }
        edits
    }

    /// Edits of every formula and name that reads one of `links`: `text`
    /// gives a cell's new input from its formula, or `None` for the values
    /// the formula shows.
    fn link_edits(
        &self,
        links: &[usize],
        text: impl Fn(&Self, SheetId, CellRef, &str) -> Option<CellInput>,
    ) -> LinkEdits {
        let links: HashSet<usize> = links.iter().copied().collect();
        let reads = |text: &str| {
            external_reads(text).iter().any(|r| {
                let index = self.external_index(r.book());
                index.is_some_and(|i| links.contains(&i))
            })
        };
        let mut out = LinkEdits::default();
        for (Addr { sheet, at }, formula) in self.external_formulas() {
            if !reads(&formula) {
                continue;
            }
            let Some(input) = text(self, sheet, at, &formula) else {
                out.cells.extend(self.shown_inputs(sheet, at));
                continue;
            };
            let input = match (
                input,
                self.fixed_array(sheet, at),
                self.kept_formula(sheet, at),
            ) {
                (CellInput::Typed(formula), _, Some(kept)) => {
                    let mut kept = kept.clone();
                    formula
                        .trim_start_matches('=')
                        .clone_into(&mut kept.formula);
                    CellInput::Kept(kept)
                }
                (CellInput::Typed(formula), Some(block), None) => CellInput::Array {
                    formula,
                    rows: block.rows(),
                    cols: block.cols(),
                },
                (input, ..) => input,
            };
            out.cells.push((sheet, at, input));
        }
        for name in self.names() {
            if !reads(name.formula()) {
                continue;
            }
            if let Some(CellInput::Typed(formula)) =
                text(self, self.first_sheet(), CellRef::new(0, 0), name.formula())
            {
                out.names.push((
                    name.name().to_owned(),
                    name.scope(),
                    formula.trim_start_matches('=').to_owned(),
                ));
            }
        }
        out
    }

    /// The values the formula in `at` shows, in it and in the cells its
    /// array fills, as inputs.
    fn shown_inputs(&self, sheet: SheetId, at: CellRef) -> Vec<(SheetId, CellRef, CellInput)> {
        let area = self
            .fixed_array(sheet, at)
            .or_else(|| self.spill_range(sheet, at))
            .unwrap_or(CellRange::single(at));
        // The number format the formula took from what it read stays.
        let format = self
            .cell(Addr { sheet, at })
            .and_then(|c| c.implicit.clone());
        let rows = area.start.row..=area.end.row;
        rows.flat_map(|row| (area.start.col..=area.end.col).map(move |col| CellRef::new(row, col)))
            .map(|cell| {
                let input = match self.get(sheet, cell) {
                    None => CellInput::Typed(String::new()),
                    Some(CellValue::Number(value)) => CellInput::Number {
                        value: *value,
                        format: format.clone(),
                    },
                    Some(CellValue::Text(text)) => CellInput::text(text),
                    Some(CellValue::Bool(b)) => {
                        CellInput::Typed(if *b { "TRUE" } else { "FALSE" }.to_owned())
                    }
                    Some(CellValue::Error(e)) => CellInput::Typed(e.as_str().to_owned()),
                    Some(CellValue::Picture(p)) => CellInput::Picture(p.clone()),
                };
                (sheet, cell, input)
            })
            .collect()
    }
}

/// What the definition of another workbook's name stands for: cells of
/// one sheet or a constant.
fn name_target(definition: &str) -> Option<ExternalTarget> {
    let definition = definition.trim().trim_start_matches('=');
    // Read as if it named a sheet of a workbook, which is what it does.
    let place = |text: &str| match external_reads(text).pop()? {
        ExternalRead::Cells { sheet, range, .. } => Some(ExternalTarget::Cells(sheet, range)),
        ExternalRead::Name { .. } => None,
    };
    if let Some(quoted) = definition.strip_prefix('\'') {
        return place(&format!("'[1]{quoted}"));
    }
    if definition.contains('!') {
        return place(&format!("[1]{definition}"));
    }
    CellValue::parse_input(definition)
        .map(|v| match v {
            CellValue::Text(t) => {
                let inner = t.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
                CellValue::Text(inner.map_or(t.clone(), |t| t.replace("\"\"", "\"")))
            }
            v => v,
        })
        .map(ExternalTarget::Value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r"C:\money\Source.xlsx";

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn show(book: &Book, cell: &str) -> String {
        book.get(book.first_sheet(), at(cell))
            .map_or_else(String::new, ToString::to_string)
    }

    fn text(book: &Book, cell: &str) -> String {
        book.input(book.first_sheet(), at(cell))
            .unwrap_or_default()
            .into_owned()
    }

    /// The source of `make-links.ps1`, its numbers `scale` times as large.
    fn source(scale: f64) -> Book {
        let mut b = Book::new();
        let s = b.first_sheet();
        for (cell, input) in [
            ("A1", format!("{}", 1.5 * scale)),
            ("A2", format!("{}", 20. * scale)),
            ("A3", "=A1*A2".into()),
            ("A4", "hello".into()),
            ("A5", "TRUE".into()),
            ("A6", "=1/0".into()),
            ("A7", "#N/A".into()),
            ("A9", "46085".into()),
        ] {
            b.set_input(s, at(cell), &input).unwrap();
        }
        for r in 1..=4 {
            b.set_input(s, at(&format!("C{r}")), &format!("k{r}"))
                .unwrap();
            let v = format!("{}", f64::from(r) * 10. * scale);
            b.set_input(s, at(&format!("D{r}")), &v).unwrap();
        }
        let t = b.add_sheet(Some("My Data's"), None).unwrap();
        b.set_input(t, at("B2"), &format!("{}", 7. * scale))
            .unwrap();
        b.define_name("Rate", None, "Sheet1!$A$1").unwrap();
        b.define_name("Pair", None, "Sheet1!$A$1:$A$2").unwrap();
        b
    }

    /// A formula of the linked workbook, `S` standing for the source.
    fn linked(formulas: &[(&str, &str)]) -> Book {
        let mut b = Book::new();
        let s = b.first_sheet();
        b.add_external(SOURCE);
        for (cell, f) in formulas {
            let f = f
                .replace("[S]", r"'C:\money\[Source.xlsx]Sheet1'")
                .replace("[S names]", r"'C:\money\Source.xlsx'");
            b.set_input(s, at(cell), &f).unwrap();
        }
        b
    }

    /// Excel's answers for the pair (`make-links.ps1`), before the source
    /// changed and after an update.
    const CASES: [(&str, &str, &str, &str); 19] = [
        ("A1", "=[S]!A1", "1.5", "3"),
        ("A2", "=[S]!A2*2", "40", "80"),
        ("A3", "=[S]!A3", "30", "120"),
        ("A4", "=[S]!A4", "hello", "hello"),
        ("A5", "=[S]!A5", "TRUE", "TRUE"),
        ("A6", "=[S]!A6", "#DIV/0!", "#DIV/0!"),
        ("A7", "=[S]!A7", "#N/A", "#N/A"),
        ("A8", "=[S]!A8", "0", "0"),
        ("A10", "=SUM([S]!A1:A3)", "51.5", "163"),
        ("A11", "=VLOOKUP(\"k3\",[S]!$C$1:$D$4,2,FALSE)", "30", "60"),
        ("A13", "=[S names]!Rate", "1.5", "3"),
        ("A14", "=SUM([S names]!Pair)", "21.5", "43"),
        ("A16", "=SUM([S]!D:D)", "100", "200"),
        ("A18", "=COUNTA([S]!A1:A9)", "8", "8"),
        ("A19", "=ROWS([S]!A1:A9)", "9", "9"),
        // A text or an empty cell adds nothing, as a cell of the book.
        ("B1", "=SUM([S]!A4,[S]!A8,1)", "1", "1"),
        ("B2", "=COUNTA([S]!A8,[S]!A4)", "1", "1"),
        ("B3", "=AVERAGE([S]!A8)", "#DIV/0!", "#DIV/0!"),
        ("B4", "=COUNT([S]!A1:A9)", "4", "4"),
    ];

    #[test]
    fn an_update_gives_excels_values() {
        let formulas: Vec<_> = CASES.iter().map(|(c, f, ..)| (*c, *f)).collect();
        let mut book = linked(&formulas);
        // Nothing has been read of the workbook yet.
        assert_eq!(show(&book, "A1"), "#REF!");
        book.update_link(0, &source(1.));
        for (cell, f, first, _) in CASES {
            assert_eq!(show(&book, cell), first, "{f}");
        }
        book.update_link(0, &source(2.));
        for (cell, f, _, then) in CASES {
            assert_eq!(show(&book, cell), then, "{f}");
        }
        // Only what is read is cached, as in Excel's file.
        let sheets = &book.external_books()[0].sheets;
        assert_eq!((sheets[0].cells.len(), sheets[0].missing), (16, false));
        assert!(sheets[1].cells.is_empty());
    }

    #[test]
    fn names_that_read_a_link_follow_it() {
        let mut book = linked(&[("A1", "=1")]);
        book.define_name("Far", None, r"'C:\money\[Source.xlsx]Sheet1'!$A$2")
            .unwrap();
        let s = book.first_sheet();
        book.set_input(s, at("B1"), "=Far+1").unwrap();
        book.update_link(0, &source(1.));
        assert_eq!(show(&book, "B1"), "21");
        let uses = book.link_uses();
        assert_eq!(uses.len(), 1);
        assert!(uses[0].in_name && uses[0].cells.is_empty());
        // Breaking the link leaves the name reading it.
        let edits = book.break_link(0);
        assert_eq!(edits, LinkEdits::default());
        assert_eq!(book.link_uses().len(), 1);
    }

    #[test]
    fn a_sheet_that_went_is_a_reference_error_unless_one_is_left() {
        let mut book = linked(&[("A1", r"='C:\money\[Source.xlsx]Gone'!A1")]);
        book.update_link(0, &source(1.));
        assert_eq!(show(&book, "A1"), "#REF!");
        let mut one = Book::new();
        let s = one.first_sheet();
        one.set_input(s, at("A1"), "9").unwrap();
        book.update_link(0, &one);
        assert_eq!(show(&book, "A1"), "9");
    }

    #[test]
    fn changing_the_source_rewrites_formulas_and_names() {
        let mut book = linked(&[
            ("A1", "=[S]!A1"),
            ("A2", "=SUM([S names]!Pair)"),
            ("A3", "=[S]!A1:A2"),
        ]);
        book.define_name("Far", None, r"'C:\money\[Source.xlsx]Sheet1'!$A$2")
            .unwrap();
        book.update_link(0, &source(1.));
        let other = source(3.);
        let edits = book.change_link(0, r"C:\money\Changed.xlsx", &other);
        assert_eq!(
            edits.names,
            [(
                "Far".to_owned(),
                None,
                r"'C:\money\[Changed.xlsx]Sheet1'!$A$2".to_owned()
            )]
        );
        book.apply_inputs(&edits.cells);
        for (name, scope, formula) in &edits.names {
            book.define_name(name, *scope, formula).unwrap();
        }
        book.update_link(0, &other);
        assert_eq!(text(&book, "A1"), r"='C:\money\[Changed.xlsx]Sheet1'!A1");
        assert_eq!(text(&book, "A2"), r"=SUM('C:\money\Changed.xlsx'!Pair)");
        assert_eq!(show(&book, "A1"), "4.5");
        assert_eq!(show(&book, "A2"), "64.5");
        assert_eq!(show(&book, "A4"), "60");
        assert_eq!(book.link_uses().len(), 1);
    }

    #[test]
    fn a_link_changed_to_another_there_is_joins_it() {
        let mut book = linked(&[("A1", "=[S]!A1"), ("A2", r"='C:\money\[B.xlsx]Sheet1'!A1")]);
        book.add_external(r"C:\money\B.xlsx");
        let edits = book.change_link(0, r"C:\money\B.xlsx", &source(3.));
        book.apply_inputs(&edits.cells);
        book.update_link(1, &source(3.));
        let uses = book.link_uses();
        assert_eq!(uses.len(), 1);
        assert_eq!((uses[0].index, uses[0].cells.len()), (1, 2));
        assert_eq!(show(&book, "A1"), "4.5");
    }

    #[test]
    fn a_broken_link_leaves_the_values() {
        let mut book = linked(&[
            ("A1", "=[S]!A1"),
            ("A4", "=[S]!A4"),
            ("A6", "=[S]!A6"),
            ("A7", "=1+1"),
            ("C1", "=[S]!C1:D4"),
        ]);
        book.update_link(0, &source(1.));
        assert_eq!(show(&book, "D4"), "40");
        let edits = book.break_link(0);
        let undo = book.apply_inputs(&edits.cells);
        for (cell, input) in [
            ("A1", "1.5"),
            ("A4", "hello"),
            ("A6", "#DIV/0!"),
            ("A7", "=1+1"),
            ("C1", "k1"),
            ("D4", "40"),
        ] {
            assert_eq!(text(&book, cell), input, "{cell}");
        }
        assert_eq!(book.link_uses(), []);
        book.apply_inputs(&undo);
        assert_eq!(text(&book, "C1"), r"='C:\money\[Source.xlsx]Sheet1'!C1:D4");
        assert_eq!(show(&book, "D4"), "40");
    }

    #[test]
    fn a_workbook_is_found_by_number_path_or_name() {
        let mut book = Book::new();
        book.set_external_books(vec![
            ExternalBook::at(r"C:\a\B.xlsx"),
            ExternalBook::at(r"C:\b\B.xlsx"),
            ExternalBook::at("/home/x/C.xlsx"),
        ]);
        assert_eq!(book.external_index("2"), Some(1));
        assert_eq!(book.external_index("4"), None);
        assert_eq!(book.external_index(r"c:\B\b.XLSX"), Some(1));
        assert_eq!(book.external_index("B.xlsx"), None, "either could be meant");
        assert_eq!(book.external_index("C.xlsx"), Some(2));
    }

    #[test]
    fn what_names_stand_for() {
        let cells = |s: &str, r: &str| {
            Some(ExternalTarget::Cells(
                s.to_owned(),
                CellRange::single(at(r)),
            ))
        };
        assert_eq!(name_target("='Sheet1'!$A$1"), cells("Sheet1", "A1"));
        assert_eq!(name_target("My_Sheet!$B$2"), cells("My_Sheet", "B2"));
        assert_eq!(name_target("'My Data''s'!B2"), cells("My Data's", "B2"));
        assert_eq!(
            name_target("=0.2"),
            Some(ExternalTarget::Value(CellValue::Number(0.2)))
        );
        assert_eq!(
            name_target("=\"a\"\"b\""),
            Some(ExternalTarget::Value(CellValue::Text("a\"b".into())))
        );
    }

    #[test]
    fn whole_sheets_asked_for_over_and_over_cost_what_is_there() {
        let mut from = Book::new();
        let s = from.first_sheet();
        // Two cells as far apart as a sheet goes, and an array's.
        for (cell, input) in [("A1", "1"), ("XFD1048576", "2"), ("C5", "=SEQUENCE(3)")] {
            from.set_input(s, at(cell), input).unwrap();
        }
        let mut b = Book::new();
        let s = b.first_sheet();
        let index = b.add_external(SOURCE);
        for row in 1..400 {
            let f = format!(r"=SUM('C:\money\[Source.xlsx]Sheet1'!A{row}:XFD1048576)");
            b.set_input(s, at(&format!("B{row}")), &f).unwrap();
        }
        let started = std::time::Instant::now();
        b.update_link(index, &from);
        assert_eq!(b.link_to_save(index).sheets[0].cells.len(), 5);
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }

    #[test]
    fn cells_are_found_in_the_ranges_that_hold_them() {
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        let ranges = vec![
            range("B2", "C3"),
            range("B2", "B9"),
            range("A5", "A5"),
            range("E1", "E1"),
        ];
        for row in 0..10 {
            for col in 0..7 {
                let cell = CellRef::new(row, col);
                let found = within(vec![cell], ranges.clone()) == [cell];
                let is_in = ranges.iter().any(|r| r.contains(cell));
                assert_eq!(found, is_in, "{cell}");
            }
        }
        let all = (0..10).flat_map(|r| (0..7).map(move |c| CellRef::new(r, c)));
        let found = within(all.collect(), ranges).len();
        assert_eq!(found, 4 + 6 + 2);
        assert!(within(vec![at("A1")], Vec::new()).is_empty());
    }

    #[test]
    fn many_links_are_each_found_at_once() {
        let mut b = Book::new();
        let s = b.first_sheet();
        let path = |i: usize| format!(r"C:\Money\B{i}.xlsx");
        let books = (0..30_000).map(|i| ExternalBook::at(path(i))).collect();
        b.set_external_books(books);
        let started = std::time::Instant::now();
        for i in 0..30_000 {
            assert_eq!(b.external_index(&path(i).to_uppercase()), Some(i));
        }
        assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
        assert_eq!(b.external_index("b7.xlsx"), Some(7));
        assert_eq!(b.external_index("3"), Some(2));
        // One changed is found where it is now, and by a name two have no
        // more.
        b.add_external(r"D:\B7.xlsx");
        assert_eq!(b.external_index("B7.xlsx"), None);
        assert_eq!(b.external_index(r"d:\b7.xlsx"), Some(30_000));
        b.set_input(s, at("A1"), r"='D:\[B7.xlsx]S'!A1").unwrap();
        assert_eq!(b.link_uses().len(), 1);
    }
}
