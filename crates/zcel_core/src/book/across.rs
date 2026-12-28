//! Sheets copied within their workbook, and copied or moved to another.
//!
//! What a sheet takes along is Excel 365's, measured part for part on
//! copies of its own making. Its formulas, charts, conditional formats and
//! rules go on reading their own sheet as the copy, and so do those of
//! sheets copied together among themselves; what they read on a sheet left
//! behind they read there still, through a link when that is another
//! workbook. Tables and what filters them get new names, PivotTables read
//! the data they read, and their slicers filter the copies alone.
//!
//! Undoing any of it is [`Book::undo_sheets`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::drawings::DrawingParts;
use super::names::NewName;
use super::pivots::{PivotSource, PivotTable};
use super::slicers::{SlicerCache, SlicerSource};
use super::table_edit::renamed;
use super::timelines::TimelineCache;
use super::{
    Addr, Book, Cell, CellInput, Content, DrawingKind, ExternalBook, Grid, KeptFormula, Links,
    MAX_SHEET_NAME, RemovedSheet, SheetData, SheetError, SheetId, cell_styles, notes, sparklines,
    table_styles, tables,
};
use crate::formula::{self, ExternalRead, StructuredRef, external_reads};
use crate::theme::Retheme;
use crate::{CellRange, CellRef, StyleName};

/// Where a copied sheet has its part of a file from, for what a workbook
/// keeps without showing it (ActiveX controls, printer settings, queries).
/// A save copies that part for it.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetOrigin {
    /// The sheet of this number in the book's own file.
    Own(u32),
    /// A sheet of another workbook's file.
    Carried(Arc<CarriedSheet>),
}

/// A sheet's part of another workbook's file, with all it names.
#[derive(Debug, Clone, PartialEq)]
pub struct CarriedSheet {
    /// A package with the sheet in it.
    pub package: Arc<[u8]>,
    /// Its number there.
    pub sheet: u32,
    /// What its drawings are made of that the package has no more.
    pub drawings: Option<Arc<DrawingParts>>,
    /// Where the links of the workbook lead, in the order the package
    /// numbers them; empty for one to another program.
    pub links: Vec<String>,
}

/// What becomes of a name that a sheet brings to a workbook that has
/// another of that name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameChoice {
    /// The formulas brought read the workbook's own.
    UseTheirs,
    /// The one brought is called this.
    Rename(String),
}

/// How sheets of another workbook come to a book.
#[derive(Debug, Clone, Copy)]
pub struct Arrival<'a> {
    /// The workbook they are of.
    pub from: &'a Book,
    /// What links to it are to say: its path, or its name while it has none.
    pub from_path: &'a str,
    /// What its links to this book say.
    pub path: Option<&'a str>,
    /// They leave the other workbook.
    pub moved: bool,
    /// What to do about names the book has, by their names in lower case;
    /// one that is not here is read as the book's own.
    pub names: &'a HashMap<String, NameChoice>,
    /// The parts of the sheets in the other workbook's file.
    pub parts: &'a HashMap<SheetId, Arc<CarriedSheet>>,
}

/// What came of copying sheets.
#[derive(Debug, Clone)]
pub struct SheetsCopied {
    /// The sheets there were and the ones made of them, in tab order.
    pub sheets: Vec<(SheetId, SheetId)>,
    /// What the copies are without, each in a few words.
    pub left: Vec<&'static str>,
    /// Names that are called otherwise here, with what they were called.
    pub renamed: Vec<(String, String)>,
    pub undo: SheetsUndo,
}

/// Undoes what added or took away sheets ([`Book::undo_sheets`]).
#[derive(Debug, Clone)]
pub struct SheetsUndo {
    /// The sheets to take out.
    added: Vec<SheetId>,
    /// Those to put back, the last taken first.
    removed: Vec<RemovedSheet>,
    /// Cells of other sheets, as they were.
    cells: Vec<(Addr, CellInput)>,
    /// What other sheets had of formulas outside cells.
    parts: Vec<(SheetId, GridParts)>,
    tables: Option<tables::TableFormulas>,
    /// What PivotTables of other sheets read, by their sheets and names.
    pivots: Vec<(SheetId, String, PivotSource)>,
    shared: Box<Shared>,
}

impl SheetsUndo {
    /// Whether undoing it takes out or puts back `sheet`.
    pub fn touches(&self, sheet: SheetId) -> bool {
        self.added.contains(&sheet) || self.removed.iter().any(|r| r.id() == sheet)
    }

    /// The sheets undoing it takes out.
    pub fn added(&self) -> &[SheetId] {
        &self.added
    }

    /// The sheets undoing it puts back.
    pub fn removed(&self) -> impl Iterator<Item = SheetId> + '_ {
        self.removed.iter().map(RemovedSheet::id)
    }
}

/// What a sheet's grid holds of formulas besides its cells.
#[derive(Debug, Clone)]
struct GridParts {
    drawings: super::Drawings,
    sparklines: super::Sparklines,
    links: super::Indexed<(CellRange, super::Hyperlink)>,
    validations: super::Indexed<super::ValidationRule>,
    conditional: super::Indexed<super::ConditionalRule>,
    consolidation: Option<Box<super::consolidate::Consolidation>>,
}

impl GridParts {
    fn of(grid: &Grid) -> Self {
        Self {
            drawings: grid.drawings.clone(),
            sparklines: grid.sparklines.clone(),
            links: grid.links.clone(),
            validations: grid.validations.clone(),
            conditional: grid.conditional.clone(),
            consolidation: grid.consolidation.clone(),
        }
    }

    fn put(self, grid: &mut Grid) {
        grid.drawings = self.drawings;
        grid.sparklines = self.sparklines;
        grid.links = self.links;
        grid.validations = self.validations;
        grid.conditional = self.conditional;
        grid.consolidation = self.consolidation;
    }
}

/// What the sheets of a book share that copying one adds to.
#[derive(Debug, Clone)]
struct Shared {
    names: super::names::Names,
    styles: cell_styles::StylesSnapshot,
    table_styles: Vec<table_styles::TableStyleDef>,
    slicers: Vec<SlicerCache>,
    timelines: Vec<TimelineCache>,
    persons: Vec<notes::Person>,
    links: Arc<Links>,
}

/// What stands for something a formula names; `None` for that itself.
type Prefixes<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;
type Tables<'a> = Box<dyn Fn(&StructuredRef, Addr) -> Option<String> + 'a>;

/// How the formulas of a sheet are rewritten.
struct Rewrite<'a> {
    /// What stands for the sheets before a `!`; see
    /// [`formula::map_prefixes`].
    prefix: Prefixes<'a>,
    /// What stands for a table that is not where the formula goes.
    table: Option<Tables<'a>>,
    /// Tables and names with others.
    tables: Vec<(String, String)>,
    names: Renames<'a>,
}

/// A name called otherwise: whose it is, what it was called and what it is.
type Renamed = (Option<SheetId>, String, String);

/// Names called otherwise where a sheet goes, by the sheet they belong to or
/// `None` for the workbook's.
struct Renames<'a> {
    from: &'a Book,
    names: Vec<Renamed>,
}

impl Renames<'_> {
    /// What stands for `name` in a formula on `on`, written alone or after
    /// the sheet `prefix`. A sheet's own name comes before the workbook's.
    fn new_name(&self, on: SheetId, prefix: Option<&str>, name: &str) -> Option<String> {
        let on = match prefix {
            Some(sheet) => self.from.sheet_by_name(sheet)?,
            None => on,
        };
        let mut own = self.from.names().iter();
        let scope = own.any(|n| n.scope() == Some(on) && same(n.name(), name));
        let scope = scope.then_some(on);
        let mut names = self.names.iter();
        let found = names.find(|(s, old, _)| *s == scope && same(old, name));
        found.map(|(_, _, new)| new.clone())
    }
}

impl Rewrite<'_> {
    fn text(&self, src: &str, at: Addr) -> String {
        let mut out = match &self.table {
            Some(table) => {
                let out = formula::map_structured(src, &mut |r| table(r, at));
                formula::map_table_names(&out, &mut |name| {
                    table(&StructuredRef::parse(Some(name.to_owned()), "")?, at)
                })
            }
            None => src.to_owned(),
        };
        for (old, new) in &self.tables {
            out = renamed(&out, old, new);
        }
        if !self.names.names.is_empty() {
            out = formula::map_names(&out, &|prefix, name| {
                self.names.new_name(at.sheet, prefix, name)
            });
        }
        formula::map_prefixes(&out, &*self.prefix)
    }

    /// What puts `cell` where the formulas are rewritten; `None` when its
    /// content says the same there. With `anew` every formula naming a sheet
    /// is read again, for another book's sheets are called by numbers of its
    /// own.
    fn cell(&self, cell: &Cell, at: Addr, anew: bool) -> Option<CellInput> {
        if let Some(kept) = cell.kept() {
            let formula = self.text(&kept.formula, at);
            return (formula != kept.formula).then(|| {
                CellInput::Kept(KeptFormula {
                    formula,
                    ..kept.clone()
                })
            });
        }
        cell.formula()?;
        let input = cell.input();
        let src = input.strip_prefix('=')?;
        let new = self.text(src, at);
        if new == src && !(anew && src.contains('!')) {
            return None;
        }
        let formula = format!("={new}");
        Some(match &cell.content {
            Content::Formula(f) if f.fixed.is_some() => {
                let (rows, cols) = f.fixed.expect("checked");
                CellInput::Array {
                    formula,
                    rows,
                    cols,
                }
            }
            _ => CellInput::Shown {
                formula,
                value: cell.value().clone(),
            },
        })
    }

    /// Rewrites what `grid`, that of `sheet`, has of formulas besides its
    /// cells. Conditional formats, rules and sparklines cannot read another
    /// workbook: those that would go, and what they are is added to `left`.
    fn grid(&self, grid: &mut Grid, sheet: SheetId, left: &mut Vec<&'static str>) {
        let corner = Addr {
            sheet,
            at: CellRef::new(0, 0),
        };
        let text = |src: &str| self.text(src, corner);
        let reads_elsewhere = |src: &str| !external_reads(src).is_empty();
        let mut note = |what: &'static str| {
            if !left.contains(&what) {
                left.push(what);
            }
        };
        let mut rules = grid.validations.as_slice().to_vec();
        let count = rules.len();
        rules.retain_mut(|rule| {
            for f in rule.validation.formulas_mut() {
                *f = text(f);
            }
            !(rule.validation.formulas_mut().iter()).any(|f| reads_elsewhere(f))
        });
        if rules.len() < count {
            note(LEFT_VALIDATION);
        }
        grid.validations = rules.into();
        let mut rules = grid.conditional.as_slice().to_vec();
        let count = rules.len();
        rules.retain_mut(|rule| {
            for f in rule.rule.formulas_mut() {
                *f = text(f);
            }
            !(rule.rule.formulas_mut().iter()).any(|f| reads_elsewhere(f))
        });
        if rules.len() < count {
            note(LEFT_CONDITIONAL);
        }
        grid.conditional = rules.into();
        let mut dropped = false;
        grid.sparklines = sparklines::rewritten(&grid.sparklines, &text, &mut |reads| {
            let goes = reads_elsewhere(reads);
            dropped |= goes;
            goes
        });
        if dropped {
            note(LEFT_SPARKLINES);
        }
        for drawing in grid.drawings.items_mut() {
            if let Some(kind) = drawing.kind.with_formulas(&text) {
                drawing.kind = kind;
            }
        }
        for source in grid.consolidation.iter_mut().flat_map(|c| &mut c.sources) {
            *source = text(source);
        }
    }
}

const LEFT_VALIDATION: &str = "data validation that reads a sheet left behind";
const LEFT_CONDITIONAL: &str = "conditional formats that read a sheet left behind";
const LEFT_SPARKLINES: &str = "sparklines of a sheet left behind";
const LEFT_LINKED: &str = "objects linked to other files";
const LEFT_SLICERS: &str = "slicers and timelines of tables left behind";

/// The names a formula uses, in lower case.
fn names_in(src: &str) -> Vec<String> {
    let found = std::cell::RefCell::new(Vec::new());
    formula::map_names(src, &|_, name| {
        found.borrow_mut().push(name.to_lowercase());
        None
    });
    found.into_inner()
}

/// Whether two names of sheets are the same to Excel.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Whether `name` is what links call the workbook at `path`: its path, or
/// its file name alone.
fn is_book(name: &str, path: &str) -> bool {
    let file = formula::book_file_name;
    same(name, path) || (same(name, file(path)) && file(name) == name)
}

/// What a sheet or a run of them, `first:last`, is called before a `!` once
/// its sheets have the names `own` gives, or `None` where one has none or
/// they are the names they had.
fn own_place(text: &str, own: &[(String, String)]) -> Option<String> {
    let new = text.split(':').map(|part| {
        let mut own = own.iter();
        own.find(|(old, _)| same(old, part)).map(|(_, n)| &**n)
    });
    let new: Vec<&str> = new.collect::<Option<_>>()?;
    (!text.split(':').eq(new.iter().copied())).then(|| formula::sheet_prefix(&new))
}

impl Book {
    /// Copies a sheet, cells, formatting, settings, drawings and all, to a
    /// new sheet right after it; see [`Book::copy_sheets`].
    pub fn duplicate_sheet(&mut self, sheet: SheetId) -> Result<SheetId, SheetError> {
        let index = self.sheet_index(sheet).ok_or(SheetError::NoSuchSheet)?;
        let copied = self.copy_sheets(&[sheet], index + 1)?;
        Ok(copied.sheets[0].1)
    }

    /// Copies sheets of the book to position `index` in tab order, in the
    /// order they are in, each called as Excel calls it: `Data (2)` for
    /// `Data`, or the next free number.
    ///
    /// What a sheet reads of its own the copy reads of the copy, and sheets
    /// copied together read each other's copies; the rest stays. Tables are
    /// copied under names of their own, and the copy has names of its own
    /// for those of the workbook that stand for cells of it, if it is copied
    /// alone. PivotTables read the data they read, and slicers on the sheet
    /// of their PivotTables filter the copies.
    pub fn copy_sheets(
        &mut self,
        sheets: &[SheetId],
        index: usize,
    ) -> Result<SheetsCopied, SheetError> {
        // A copy of the book shares its cells with it.
        let from = self.clone();
        self.place_sheets(&from, sheets, index, None)
    }

    /// Copies sheets of another workbook to position `index` in tab order.
    /// See [`Book::copy_sheets`] and [`Arrival`]. A sheet keeps its name
    /// where that is free. What its formulas read on sheets that did not come
    /// along they read through a link; the colours and fonts of the theme
    /// become this book's, and the styles its cells are in come along.
    pub fn bring_sheets(
        &mut self,
        arrival: &Arrival<'_>,
        sheets: &[SheetId],
        index: usize,
    ) -> Result<SheetsCopied, SheetError> {
        self.place_sheets(arrival.from, sheets, index, Some(arrival))
    }

    /// A new book of nothing but copies of sheets of another workbook, with
    /// the theme, the Normal style and the date system of that.
    pub fn of_sheets(
        arrival: &Arrival<'_>,
        sheets: &[SheetId],
    ) -> Result<(Self, SheetsCopied), SheetError> {
        let from = arrival.from;
        let mut book = Self::new();
        // Excel has these for all workbooks. Where circles are gone round in
        // the one, they are not to be faults in the other.
        book.set_calc_settings(from.calc_settings());
        book.set_theme(from.theme().clone());
        book.set_date_system(from.date_system());
        let normal = from.named_styles().iter().filter(|s| s.builtin == Some(0));
        book.set_named_styles(normal.cloned().collect());
        // Out of the way of the names that come.
        let blank = book.first_sheet();
        let taken = |n: &String| {
            let mut ids = from.sheet_ids().into_iter();
            ids.any(|s| same(from.sheet_name(s), n))
        };
        let mut names = (1..).map(|n| format!("blank {n}"));
        let name = names.find(|n| !taken(n)).expect("some number is free");
        book.rename_sheet(blank, &name)?;
        let made = book.bring_sheets(arrival, sheets, 0)?;
        book.take_sheet(blank)?;
        Ok((book, made))
    }

    /// Whether a sheet, or the one it was copied from, is in a file.
    pub fn has_file_part(&self, sheet: SheetId) -> bool {
        self.file_sheet_id(sheet).is_some() || self.sheet_origin(sheet).is_some()
    }

    /// The names sheets of `from` would bring that this book has with
    /// another meaning, as they are spelt there.
    pub fn name_clashes(&self, from: &Book, sheets: &[SheetId]) -> Vec<String> {
        let brought: HashSet<String> = sheets
            .iter()
            .map(|s| from.sheet_name(*s).to_lowercase())
            .collect();
        let alike = |a: &str, b: &str| {
            // One that reads a sheet that comes is of that sheet.
            let reads_it = std::cell::Cell::new(false);
            formula::map_prefixes(a, &|text| {
                let mut parts = text.split(':');
                reads_it.set(reads_it.get() | parts.any(|p| brought.contains(&p.to_lowercase())));
                None
            });
            a == b && !a.contains('!') && !reads_it.get()
        };
        let mut alikes: Vec<NewName> = Vec::new();
        let mut clashes: Vec<String> = Vec::new();
        let names = from.names_to_bring(sheets).into_iter();
        for name in names.filter(|n| n.scope.is_none()) {
            match self.name_formula(&name.name, None) {
                Some(own) if alike(&name.formula, own) => alikes.push(name),
                Some(_) => clashes.push(name.name),
                None => {}
            }
        }
        // One of the same text means something else where a name in it does.
        let mut seen = 0;
        while seen < clashes.len() {
            let other = clashes[seen].clone();
            seen += 1;
            let reads = |n: &mut NewName| names_in(&n.formula).iter().any(|r| same(r, &other));
            clashes.extend(alikes.extract_if(.., reads).map(|n| n.name));
        }
        clashes
    }

    /// The names that go with sheets to another workbook: their own, and of
    /// the workbook's those that stand for cells of theirs or for no cells at
    /// all, and those their formulas use.
    fn names_to_bring(&self, sheets: &[SheetId]) -> Vec<NewName> {
        let names: Vec<&str> = sheets.iter().map(|s| self.sheet_name(*s)).collect();
        // Names formulas use, and names those use in turn.
        let mut used: HashSet<String> = HashSet::new();
        let mut next: Vec<String> = Vec::new();
        let note = |src: &str, next: &mut Vec<String>| next.extend(names_in(src));
        if !self.names.is_empty() {
            for data in self.sheets.iter().filter(|s| sheets.contains(&s.id)) {
                for (_, cell) in data.grid.cells.iter() {
                    match (cell.formula(), cell.kept()) {
                        (Some(f), _) if f.shape().uses_names() => note(&cell.input(), &mut next),
                        (_, Some(kept)) => note(&kept.formula, &mut next),
                        _ => {}
                    }
                }
                let mut grid = data.grid.clone();
                for rule in &mut grid.validations {
                    let formulas = rule.validation.formulas_mut();
                    formulas.into_iter().for_each(|f| note(f, &mut next));
                }
                for rule in &mut grid.conditional {
                    let formulas = rule.rule.formulas_mut();
                    formulas.into_iter().for_each(|f| note(f, &mut next));
                }
                let texts = std::cell::RefCell::new(Vec::new());
                let text = |f: &str| {
                    texts.borrow_mut().push(f.to_owned());
                    f.to_owned()
                };
                for drawing in grid.drawings.iter() {
                    let _ = drawing.kind.with_formulas(&text);
                }
                let _ = sparklines::rewritten(&grid.sparklines, &text, &mut |_| false);
                texts.into_inner().iter().for_each(|f| note(f, &mut next));
            }
        }
        // What stands for no cells goes whether it is used or not, and with
        // it what it reads.
        for name in self.names() {
            if !name.formula().contains('!') || name.scope().is_some_and(|s| sheets.contains(&s)) {
                note(name.formula(), &mut next);
            }
        }
        while let Some(name) = next.pop() {
            if !used.insert(name.clone()) {
                continue;
            }
            for n in self.names().iter() {
                if n.name().to_lowercase() == name {
                    note(n.formula(), &mut next);
                }
            }
        }
        let goes = |n: &super::DefinedName| match n.scope() {
            Some(scope) => sheets.contains(&scope),
            None => {
                let (reads, reads_it) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
                formula::map_prefixes(n.formula(), &|text| {
                    reads.set(true);
                    let mut parts = text.split(':');
                    let it = parts.any(|p| names.iter().any(|n| same(n, p)));
                    reads_it.set(reads_it.get() | it);
                    None
                });
                reads_it.get() || !reads.get() || used.contains(&n.name().to_lowercase())
            }
        };
        let names = self.names().iter().filter(|n| goes(n));
        names.map(NewName::of).collect()
    }

    /// The name a copy of a sheet called `name` gets: with ` (2)` after it,
    /// or with the next free number where it ends with one in brackets, and
    /// shortened to what a name may have.
    fn fresh_sheet_name(&self, name: &str) -> String {
        let numbered = name.strip_suffix(')').and_then(|n| {
            let (stem, number) = n.rsplit_once('(')?;
            let is_number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
            Some((stem, number.parse::<u32>().ok().filter(|_| is_number)?))
        });
        let (stem, first) = match numbered {
            Some((stem, n)) => (stem.to_owned(), n.saturating_add(1)),
            None => (format!("{name} "), 2),
        };
        (first..)
            .chain(2..first)
            .map(|n| {
                let end = format!("({n})");
                let room = MAX_SHEET_NAME - end.chars().count();
                if stem.chars().count() <= room {
                    return format!("{stem}{end}");
                }
                let cut: String = stem.trim_end().chars().take(room - 1).collect();
                format!("{cut} {end}")
            })
            .find(|n| self.validate_name(n, None).is_ok())
            .expect("some number is free")
    }

    fn place_sheets(
        &mut self,
        from: &Book,
        sheets: &[SheetId],
        index: usize,
        far: Option<&Arrival<'_>>,
    ) -> Result<SheetsCopied, SheetError> {
        // In tab order, whatever order they were picked in.
        let sheets: Vec<SheetId> = (from.sheet_ids().into_iter())
            .filter(|s| sheets.contains(s))
            .collect();
        if sheets.is_empty() {
            return Err(SheetError::NoSuchSheet);
        }
        let mut left: Vec<&'static str> = Vec::new();
        let shared = Box::new(self.shared());
        let index = index.min(self.sheets.len());
        let mut placed: Vec<(SheetId, SheetId)> = Vec::new();
        let mut cells: Vec<(SheetId, Vec<(CellRef, Cell)>)> = Vec::new();
        for (i, &sheet) in sheets.iter().enumerate() {
            let mut data = from.data(sheet).ok_or(SheetError::NoSuchSheet)?.clone();
            let id = SheetId(self.next_id);
            self.next_id += 1;
            data.id = id;
            if far.is_none() || self.validate_name(&data.name, None).is_err() {
                data.name = self.fresh_sheet_name(&data.name);
            }
            match far {
                None => {
                    data.origin = match data.file_id.filter(|f| !self.is_file_sheet_gone(*f)) {
                        Some(file_id) => Some(SheetOrigin::Own(file_id)),
                        None => data.origin,
                    };
                    // The copy has no part in the file the original came
                    // from, but what its drawings refer to is in the
                    // original's.
                    data.drawings_from = data.drawings_from.or(data.file_id);
                }
                Some(far) => {
                    let parts = far.parts.get(&sheet).cloned();
                    data.origin = parts.map(SheetOrigin::Carried);
                    data.drawings_from = None;
                    // Views are the workbook's, and stay with it.
                    data.grid.custom_views.clear();
                    self.adopt_looks(far.from, sheet, &mut data);
                    for drawing in data.grid.drawings.items_mut() {
                        drawing.moved_from = None;
                    }
                    if data.origin.is_none()
                        && data.grid.drawings.drop_linked()
                        && !left.contains(&LEFT_LINKED)
                    {
                        left.push(LEFT_LINKED);
                    }
                }
            }
            data.file_id = None;
            // Excel's copy of a sheet is not watched.
            data.grid.watches.clear();
            for note in data.grid.notes.values_mut() {
                *note = note.copied();
            }
            for drawing in data.grid.drawings.items_mut() {
                // A signature names one line of the workbook.
                if let DrawingKind::Signature(line) = &drawing.kind {
                    drawing.kind = DrawingKind::Signature(Arc::new(line.copied()));
                }
            }
            cells.push((
                id,
                std::mem::take(&mut data.grid.cells).into_iter().collect(),
            ));
            self.sheets.insert(index + i, data);
            placed.push((sheet, id));
        }
        self.next_drawing = self.next_drawing.max(from.next_drawing);

        let mut renames: Vec<(String, String)> = Vec::new();
        let mut table_ids: HashMap<u32, u32> = HashMap::new();
        for &(old, new) in &placed {
            let mut ids = HashMap::new();
            renames.extend(self.bring_tables(from, old, new, far.is_some(), &mut ids));
            if let Some(data) = self.sheets.iter_mut().find(|s| s.id == new) {
                data.origin_tables = match from.file_sheet_id(old) {
                    Some(_) => ids.iter().map(|(a, b)| (*a, *b)).collect(),
                    // A copy of a copy: what the first has from the file.
                    None => (data.origin_tables.iter())
                        .filter_map(|(file, now)| Some((*file, *ids.get(now)?)))
                        .collect(),
                };
            }
            table_ids.extend(ids);
        }
        let own: Vec<(String, String)> = placed
            .iter()
            .map(|(old, new)| {
                let now = self.sheet_name(*new).to_owned();
                (from.sheet_name(*old).to_owned(), now)
            })
            .collect();
        // Names come first, for what they are called the formulas say.
        let (new_names, name_renames) = self.plan_names(from, &placed, far);
        let mut renamed: Vec<(String, String)> = Vec::new();
        for (_, old, new) in &name_renames {
            if !renamed.iter().any(|(_, n)| n == new) {
                renamed.push((old.clone(), new.clone()));
            }
        }
        let rewrite = Rewrite {
            prefix: Box::new(|text| match far {
                None => own_place(text, &own),
                Some(far) => arrived_place(text, &own, far),
            }),
            table: far.map(|far| {
                let renames = &renames;
                let left: Tables<'_> = Box::new(move |sref, at| {
                    let name = sref.table.as_ref()?;
                    if renames.iter().any(|(old, _)| same(old, name)) {
                        return None;
                    }
                    linked_table(far.from, sref, at, far.from_path, &|s| s.to_owned())
                });
                left
            }),
            tables: renames.iter().filter(|(a, b)| a != b).cloned().collect(),
            names: Renames {
                from,
                names: name_renames,
            },
        };
        let new_names = new_names
            .into_iter()
            .map(|mut name| {
                // The workbook's names read no sheet's own.
                let was = placed.iter().find(|p| Some(p.1) == name.scope);
                let at = Addr {
                    sheet: was.map_or(SheetId(u32::MAX), |p| p.0),
                    at: CellRef::new(0, 0),
                };
                name.formula = rewrite.text(&name.formula, at);
                name
            })
            .collect::<Vec<_>>();
        let names_came = !new_names.is_empty();
        self.add_names(new_names);

        for &(old, new) in &placed {
            let Some(grid) = self.grid_mut(new) else {
                continue;
            };
            let mut grid = std::mem::take(grid);
            rewrite.grid(&mut grid, old, &mut left);
            // Places in this workbook stay such, wherever they lead now.
            for (_, link) in &mut grid.links {
                if let super::LinkTarget::Location(place) = &mut link.target {
                    *place = formula::map_prefixes(place, &|text| own_place(text, &own));
                }
            }
            if let Some(slot) = self.grid_mut(new) {
                *slot = grid;
            }
            let at = Addr {
                sheet: old,
                at: CellRef::new(0, 0),
            };
            let columns = self.tables.iter_mut().filter(|t| t.sheet == new);
            for f in columns.flat_map(|t| &mut t.columns).flat_map(|c| {
                let formulas = [&mut c.calculated_formula, &mut c.totals_formula];
                formulas.into_iter().flatten()
            }) {
                *f = rewrite.text(f, at);
            }
        }
        self.bring_pivots(from, &placed, &renames, far);
        self.bring_filters(from, &placed, &table_ids, far.is_some(), &mut left);

        let mut touched = Vec::new();
        for ((id, cells), &(old, _)) in cells.into_iter().zip(&placed) {
            for (at, cell) in cells {
                let addr = Addr { sheet: id, at };
                touched.push(addr);
                self.place_cell(addr, cell, &rewrite, old, far.is_some());
            }
        }
        drop(rewrite);
        if let Some(far) = far {
            self.follow_links_of(far.from, far.from_path, &placed);
            for person in &far.from.persons {
                if !self.persons.iter().any(|p| p.id == person.id) {
                    self.persons.push(person.clone());
                }
            }
        }
        if names_came {
            self.names_changed(touched);
        } else {
            self.recalculate(&touched);
        }
        for &(_, new) in &placed {
            self.lead_pivot_charts(new, &placed, far.is_some());
            self.renumber_pivot_charts(new);
        }
        let added = placed.iter().map(|p| p.1).collect();
        Ok(SheetsCopied {
            sheets: placed,
            left,
            renamed,
            undo: SheetsUndo {
                added,
                removed: Vec::new(),
                cells: Vec::new(),
                parts: Vec::new(),
                tables: None,
                pivots: Vec::new(),
                shared,
            },
        })
    }

    /// Puts a cell of the sheet `old` at `addr`, its formula rewritten.
    fn place_cell(
        &mut self,
        addr: Addr,
        mut cell: Cell,
        rewrite: &Rewrite<'_>,
        old: SheetId,
        anew: bool,
    ) {
        let was = Addr { sheet: old, ..addr };
        if let Some(input) = rewrite.cell(&cell, was, anew) {
            // One that reads what zcel has no way to read keeps its value.
            let input = match input {
                CellInput::Shown { formula, value } if self.is_unreadable(&formula) => {
                    CellInput::Kept(KeptFormula {
                        formula: formula[1..].to_owned(),
                        value,
                        array: None,
                        dynamic: false,
                    })
                }
                input => input,
            };
            self.write_cell_input(addr, &input);
            if let Some(c) = self.cell_mut(addr) {
                c.implicit = cell.implicit;
            }
            return;
        }
        // What the copy's formulas read on their own sheet is on the copy.
        match &mut cell.content {
            Content::Formula(f) => {
                f.deps = self.dependencies(addr.sheet, Some(addr.at), &f.expr);
            }
            Content::Copy(c) if c.deps.is_some() => {
                c.deps = Some(Box::new(self.dependencies(
                    addr.sheet,
                    Some(addr.at),
                    &c.expr(),
                )));
            }
            Content::Kept(_) => self.has_kept = true,
            _ => {}
        }
        self.put(addr, cell);
    }

    /// Whether zcel has no way to work a formula out: it does not parse, or
    /// reads a run of another workbook's sheets.
    fn is_unreadable(&self, input: &str) -> bool {
        let run = |read: &ExternalRead| match read {
            ExternalRead::Cells { sheet, .. } => sheet.contains(':'),
            ExternalRead::Name { .. } => false,
        };
        input.strip_prefix('=').is_some_and(|src| {
            external_reads(src).iter().any(run) || self.parse_entry(src).is_err()
        })
    }

    /// Gives a sheet of `from` the looks it has in this book: its theme's
    /// colours and fonts, and the styles its cells and tables are in.
    fn adopt_looks(&mut self, from: &Book, old: SheetId, data: &mut SheetData) {
        let theme = self.theme().clone();
        let change = Retheme {
            from: from.theme(),
            to: &theme,
        };
        data.tab_color = data.tab_color.map(|c| change.color(c));
        super::theme::retheme_grid(&mut data.grid, &change);
        // The styles the cells are in, by name.
        let mut used: Vec<StyleName> = Vec::new();
        super::cell_styles::map_style_names(&mut data.grid, &mut |name| {
            if !used.contains(&name) {
                used.push(name);
            }
            name
        });
        let mut now: HashMap<StyleName, StyleName> = HashMap::new();
        for name in used {
            let Some(mut style) = from.named_style(name.name()) else {
                continue;
            };
            change.style(&mut style.look);
            let own = self.named_style(name.name());
            match own {
                Some(own)
                    if (&own.look, &own.format, own.parts)
                        != (&style.look, &style.format, style.parts) =>
                {
                    // Excel's `Mine 2`.
                    let alike = |s: &cell_styles::NamedStyle| {
                        (&s.look, &s.format, s.parts) == (&style.look, &style.format, style.parts)
                    };
                    for n in 2.. {
                        let new = format!("{} {n}", name.name());
                        match self.named_style(&new) {
                            Some(there) if !alike(&there) => continue,
                            Some(there) => {
                                now.insert(name, there.name);
                            }
                            None => {
                                style.name = StyleName::named(&new);
                                style.builtin = None;
                                now.insert(name, style.name);
                                self.add_named_style(&style);
                            }
                        }
                        break;
                    }
                }
                Some(own) => {
                    now.insert(name, own.name);
                    self.add_named_style(&own);
                }
                None => self.add_named_style(&style),
            }
        }
        super::cell_styles::map_style_names(&mut data.grid, &mut |name| {
            now.get(&name).copied().unwrap_or(name)
        });
        // Table styles of the workbook's own; which are used is not looked
        // for beyond their names, that a book has once.
        let mut wanted: Vec<&str> = Vec::new();
        for table in from.tables_on(old) {
            wanted.extend(table.style.as_ref().map(|s| s.name.as_str()));
        }
        for pivot in from.pivots.iter().filter(|p| p.sheet == old) {
            wanted.extend(pivot.style.name.as_deref());
        }
        for name in wanted {
            let has = |looks: &table_styles::TableLooks| {
                looks.custom.iter().find(|s| same(&s.name, name)).cloned()
            };
            if let (Some(mut style), None) = (has(from.table_looks()), has(self.table_looks())) {
                super::theme::retheme_table_style(&mut style, &change);
                self.table_looks.custom.push(style);
            }
        }
    }

    /// A name like `name` that neither this book nor `from` has: `Rate_2`.
    pub fn free_name(&self, from: &Book, name: &str) -> String {
        let is_taken = |new: &String| {
            [self, from].iter().any(|book| {
                book.names().iter().any(|n| same(n.name(), new))
                    || book.tables.iter().any(|t| same(&t.name, new))
            })
        };
        let mut names = (2..).map(|n| format!("{name}_{n}"));
        names.find(|n| !is_taken(n)).expect("some number is free")
    }

    /// The names a copy brings, called as they will be here, and those that
    /// have another name than they had.
    fn plan_names(
        &self,
        from: &Book,
        placed: &[(SheetId, SheetId)],
        far: Option<&Arrival<'_>>,
    ) -> (Vec<NewName>, Vec<Renamed>) {
        let new_of = |old: SheetId| placed.iter().find(|p| p.0 == old).map(|p| p.1);
        let mut renames: Vec<Renamed> = Vec::new();
        let mut out: Vec<NewName> = Vec::new();
        match far {
            None => {
                for name in from.names() {
                    if let Some(new) = name.scope().and_then(new_of) {
                        let mut name = NewName::of(name);
                        name.scope = Some(new);
                        out.push(name);
                    }
                }
                // Those of the workbook that stand for cells of the sheet:
                // the copy has its own, but where it has one so called.
                if let [(old, new)] = placed {
                    let sheet = from.sheet_name(*old);
                    for name in from.names().iter().filter(|n| n.scope().is_none()) {
                        let reads = std::cell::Cell::new(false);
                        formula::map_prefixes(name.formula(), &|text| {
                            reads.set(reads.get() | same(text, sheet));
                            None
                        });
                        if reads.get() && !out.iter().any(|n| same(&n.name, name.name())) {
                            let mut name = NewName::of(name);
                            name.scope = Some(*new);
                            out.push(name);
                        }
                    }
                }
            }
            Some(far) => {
                let sheets: Vec<SheetId> = placed.iter().map(|p| p.0).collect();
                let clashes = self.name_clashes(from, &sheets);
                for mut name in from.names_to_bring(&sheets) {
                    // Excel asks for another name where a table has it, also
                    // for a name of one sheet.
                    if self.tables.iter().any(|t| same(&t.name, &name.name)) {
                        let new = self.free_name(from, &name.name);
                        renames.push((name.scope, name.name.clone(), new.clone()));
                        name.name = new;
                    }
                    if let Some(scope) = name.scope {
                        name.scope = new_of(scope);
                        out.push(name);
                        continue;
                    }
                    if clashes.contains(&name.name) {
                        match far.names.get(&name.name.to_lowercase()) {
                            Some(NameChoice::Rename(new)) => {
                                renames.push((None, name.name.clone(), new.clone()));
                                name.name.clone_from(new);
                            }
                            _ => continue,
                        }
                    } else if self.name_formula(&name.name, None).is_some() {
                        continue;
                    }
                    out.push(name);
                }
            }
        }
        (out, renames)
    }

    /// Copies the PivotTables of the sheets `placed` were.
    fn bring_pivots(
        &mut self,
        from: &Book,
        placed: &[(SheetId, SheetId)],
        tables: &[(String, String)],
        far: Option<&Arrival<'_>>,
    ) {
        for &(old, new) in placed {
            for pivot in from.pivots.iter().filter(|p| p.sheet == old) {
                let mut copy = pivot.clone();
                copy.sheet = new;
                copy.copied_from = copy.part.take().or(copy.copied_from);
                (copy.slicers, copy.timelines) = (Vec::new(), Vec::new());
                if copy.source.sheet.is_none() && copy.source.range.is_some() {
                    copy.source.sheet = Some(from.sheet_name(old).to_owned());
                }
                if let Some(far) = far {
                    // Those of one cache there have one here, once a save
                    // has brought it.
                    copy.cache_part = (copy.cache_part)
                        .filter(|_| far.parts.contains_key(&old))
                        .map(|part| format!("{}/{part}", far.from_path));
                    self.lead_source(&mut copy, pivot, far, placed, tables);
                }
                self.pivots.push(copy);
            }
        }
    }

    /// Has the PivotCharts of `sheet`, a copy, show the copies of their
    /// PivotTables. One whose table was not copied shows that still, or, from
    /// another workbook, is an ordinary chart of what it showed.
    fn lead_pivot_charts(&mut self, sheet: SheetId, placed: &[(SheetId, SheetId)], far: bool) {
        let charts: Vec<_> = (self.drawings(sheet))
            .filter_map(|d| match &d.kind {
                DrawingKind::Chart(chart) => {
                    Some((d.id, chart.clone(), chart.pivot.as_ref()?.table.clone()))
                }
                _ => None,
            })
            .collect();
        for (id, chart, table) in charts {
            let on = table.and_then(|(old, name)| {
                let new = placed.iter().find(|p| p.0 == old)?.1;
                Some((new, name))
            });
            let mut chart = (*chart).clone();
            match (on, &mut chart.pivot) {
                (Some(on), Some(link)) => link.table = Some(on),
                _ if far => chart = chart.without_pivot(),
                _ => continue,
            }
            self.set_drawing_kind(sheet, id, DrawingKind::Chart(Arc::new(chart)));
        }
    }

    /// Has a PivotTable from another workbook read its data there, or here
    /// where that moved along.
    fn lead_source(
        &self,
        copy: &mut PivotTable,
        pivot: &PivotTable,
        far: &Arrival<'_>,
        placed: &[(SheetId, SheetId)],
        tables: &[(String, String)],
    ) {
        let source = &mut copy.source;
        // One that read this workbook has its data here.
        let own = |book: &String| far.path.is_some_and(|path| is_book(book, path));
        if source.book.take_if(|book| own(book)).is_some() {
            copy.refreshed = true;
            return;
        }
        if source.book.is_some() || (source.range.is_none() && source.name.is_none()) {
            return;
        }
        let reads = far.from.pivot_source(pivot).map(|(sheet, _)| sheet);
        let came = reads.and_then(|s| placed.iter().find(|p| p.0 == s));
        match came.filter(|_| far.moved) {
            Some((_, new)) => {
                if source.sheet.is_some() {
                    source.sheet = Some(self.sheet_name(*new).to_owned());
                }
                if let Some(name) = &mut source.name
                    && let Some((_, new)) = tables.iter().find(|(old, _)| same(old, name))
                {
                    name.clone_from(new);
                }
                copy.refreshed = true;
            }
            None => {
                source.book = Some(far.from_path.to_owned());
            }
        }
    }

    /// Gives the slicers and timelines of copied sheets caches of their own
    /// where what they filter was copied too.
    fn bring_filters(
        &mut self,
        from: &Book,
        placed: &[(SheetId, SheetId)],
        tables: &HashMap<u32, u32>,
        far: bool,
        left: &mut Vec<&'static str>,
    ) {
        // The copied tables a cache filters, by where they are here.
        let copies = |book: &Book, of: Vec<usize>| -> Vec<usize> {
            of.into_iter()
                .filter_map(|i| {
                    let pivot = &from.pivots[i];
                    let on = placed.iter().find(|p| p.0 == pivot.sheet)?.1;
                    let mut all = book.pivots.iter();
                    all.position(|p| p.sheet == on && p.name == pivot.name)
                })
                .collect()
        };
        let mut slicers: HashMap<String, Option<String>> = HashMap::new();
        let mut timelines: HashMap<String, Option<String>> = HashMap::new();
        for &(_, new) in placed {
            let drawings: Vec<_> = self.drawings(new).cloned().collect();
            for drawing in drawings {
                match &drawing.kind {
                    DrawingKind::Slicer(slicer) => {
                        let old = &slicer.cache;
                        let cache = match slicers.get(old) {
                            Some(cache) => cache.clone(),
                            None => {
                                let cache =
                                    self.bring_slicer_cache(from, old, tables, far, &copies);
                                slicers.insert(old.clone(), cache.clone());
                                cache
                            }
                        };
                        let Some(cache) = cache else {
                            self.remove_drawing(new, drawing.id);
                            if !left.contains(&LEFT_SLICERS) {
                                left.push(LEFT_SLICERS);
                            }
                            continue;
                        };
                        let name = self.copy_name(&slicer.name, (new, drawing.id));
                        self.change_slicer(new, drawing.id, |s| {
                            (s.name, s.cache, s.file_name) = (name, cache, None);
                        });
                    }
                    DrawingKind::Timeline(timeline) => {
                        let old = &timeline.cache;
                        let cache = match timelines.get(old) {
                            Some(cache) => cache.clone(),
                            None => {
                                let cache = self.bring_timeline_cache(from, old, far, &copies);
                                timelines.insert(old.clone(), cache.clone());
                                cache
                            }
                        };
                        let Some(cache) = cache else {
                            self.remove_drawing(new, drawing.id);
                            if !left.contains(&LEFT_SLICERS) {
                                left.push(LEFT_SLICERS);
                            }
                            continue;
                        };
                        let name = self.copy_name(&timeline.name, (new, drawing.id));
                        self.change_timeline(new, drawing.id, |t| {
                            (t.name, t.cache, t.file_name) = (name, cache, None);
                        });
                    }
                    _ => {}
                }
            }
        }
        if far {
            return;
        }
        // A copy none of whose slicers came is filtered by those there are,
        // as its original is.
        for &(old, new) in placed {
            for pivot in from.pivots.iter().filter(|p| p.sheet == old) {
                let of = |p: &&mut PivotTable| p.sheet == new && p.name == pivot.name;
                let Some(copy) = self.pivots.iter_mut().find(of) else {
                    continue;
                };
                if copy.slicers.is_empty() {
                    copy.slicers.clone_from(&pivot.slicers);
                }
                if copy.timelines.is_empty() {
                    copy.timelines.clone_from(&pivot.timelines);
                }
            }
        }
    }

    /// The name a copied slicer or timeline gets, its own counting for
    /// taken only where another has it.
    fn copy_name(&self, name: &str, but: (SheetId, super::DrawingId)) -> String {
        match self.is_slicer_name_taken(name, Some(but)) {
            true => self.fresh_copy_name(name),
            false => name.to_owned(),
        }
    }

    /// A free name for the copy of a cache: its own, or with a number after.
    fn copy_cache_name(&self, name: &str) -> String {
        std::iter::once(name.to_owned())
            .chain((1..).map(|n| format!("{name}{n}")))
            .find(|n| !self.is_cache_name_taken(n))
            .expect("some number is free")
    }

    /// The cache the copies of slicers of `old` are of; `None` when they
    /// cannot be here.
    fn bring_slicer_cache(
        &mut self,
        from: &Book,
        old: &str,
        tables: &HashMap<u32, u32>,
        far: bool,
        copies: &dyn Fn(&Book, Vec<usize>) -> Vec<usize>,
    ) -> Option<String> {
        let mut cache = from.slicer_cache(old)?.clone();
        let filters = match &mut cache.source {
            SlicerSource::Table { table, .. } => {
                match tables.get(table) {
                    Some(new) => *table = *new,
                    None if far => return None,
                    None => return Some(old.to_owned()),
                }
                Vec::new()
            }
            SlicerSource::Pivot => {
                let filters = copies(self, from.slicer_pivots(old));
                if filters.is_empty() {
                    // Excel keeps one that filters nothing; no file of
                    // zcel's could.
                    return (!far).then(|| old.to_owned());
                }
                filters
            }
            SlicerSource::Unknown => return if far { None } else { Some(old.to_owned()) },
        };
        cache.name = self.copy_cache_name(old);
        (cache.part, cache.bare) = (None, false);
        let name = cache.name.clone();
        self.slicer_caches.push(cache);
        // Each is filtered already as the cache says.
        for index in filters {
            self.pivots[index].slicers.push(name.clone());
        }
        Some(name)
    }

    fn bring_timeline_cache(
        &mut self,
        from: &Book,
        old: &str,
        far: bool,
        copies: &dyn Fn(&Book, Vec<usize>) -> Vec<usize>,
    ) -> Option<String> {
        let mut cache = from.timeline_cache(old)?.clone();
        let filters = copies(self, from.timeline_pivots(old));
        if filters.is_empty() {
            return (!far).then(|| old.to_owned());
        }
        cache.name = self.copy_cache_name(old);
        (cache.part, cache.bare) = (None, false);
        let name = cache.name.clone();
        self.timeline_caches.push(cache);
        for index in filters {
            self.pivots[index].timelines.push(name.clone());
        }
        Some(name)
    }

    /// Links the workbooks the sheets that came read: `from`, called `path`,
    /// with the values it has, and others with what it knew of them.
    fn follow_links_of(&mut self, from: &Book, path: &str, placed: &[(SheetId, SheetId)]) {
        let mut books: Vec<(String, bool)> = Vec::new();
        let note = |src: &str, listed: bool, books: &mut Vec<(String, bool)>| {
            for read in external_reads(src) {
                match books.iter_mut().find(|(b, _)| b == read.book()) {
                    Some((_, l)) => *l &= listed,
                    None => books.push((read.book().to_owned(), listed)),
                }
            }
        };
        for &(_, new) in placed {
            let Some(grid) = self.grid(new) else {
                continue;
            };
            for (_, cell) in grid.cells.iter() {
                match cell.kept() {
                    Some(kept) => note(&kept.formula, false, &mut books),
                    None if cell.formula().is_some() => note(&cell.input(), true, &mut books),
                    None => {}
                }
            }
            let texts = std::cell::RefCell::new(Vec::new());
            for drawing in grid.drawings.iter() {
                let _ = drawing.kind.with_formulas(&|f| {
                    texts.borrow_mut().push(f.to_owned());
                    f.to_owned()
                });
            }
            for text in texts.into_inner() {
                note(&text, false, &mut books);
            }
        }
        for name in self.names() {
            note(name.formula(), true, &mut books);
        }
        for (book, listed) in books {
            let index = self.add_external(&book);
            if is_book(&book, path) {
                self.update_link(index, from);
            } else if let Some(known) = from.external_index(&book) {
                self.learn_link(index, &from.external_books()[known]);
            }
            if !listed {
                self.link_read_elsewhere(index);
            }
        }
    }

    /// Takes sheets out of the book that went to another, `to`, which links
    /// call `path`: `sheets` says which went and what they are there. What
    /// the sheets that stay read of them they read there, but for
    /// conditional formats, rules and sparklines, which cannot, and are left
    /// with `#REF!` as in Excel.
    pub fn give_sheets(
        &mut self,
        sheets: &[(SheetId, SheetId)],
        to: &Book,
        path: &str,
    ) -> Result<SheetsUndo, SheetError> {
        let goes = |s: SheetId| sheets.iter().any(|p| p.0 == s);
        let staying: Vec<SheetId> = (self.sheet_ids().into_iter())
            .filter(|s| !goes(*s))
            .collect();
        if !(staying.iter()).any(|s| self.sheet_visibility(*s) == super::SheetVisibility::Visible) {
            return Err(SheetError::LastSheet);
        }
        let from = self.clone();
        let own: Vec<(String, String)> = sheets
            .iter()
            .map(|(old, new)| {
                let there = to.sheet_name(*new).to_owned();
                (self.sheet_name(*old).to_owned(), there)
            })
            .collect();
        let order: Vec<String> = (self.sheet_ids().iter())
            .map(|s| self.sheet_name(*s).to_owned())
            .collect();
        let there = |name: &str| {
            let found = own.iter().find(|(old, _)| same(old, name));
            found.map_or(name, |(_, new)| new).to_owned()
        };
        let rewrite = Rewrite {
            prefix: Box::new(|text| left_place(text, &own, &order, path)),
            table: Some(Box::new(|sref, at| {
                let name = sref.table.as_ref()?;
                let table = from.table_named(name)?;
                if !goes(table.sheet) {
                    return None;
                }
                linked_table(&from, sref, at, path, &there)
            })),
            tables: Vec::new(),
            names: Renames {
                from: &from,
                names: Vec::new(),
            },
        };
        let mut undo = SheetsUndo {
            added: Vec::new(),
            removed: Vec::new(),
            cells: Vec::new(),
            parts: (self.sheets.iter())
                .filter(|s| !goes(s.id))
                .map(|s| (s.id, GridParts::of(&s.grid)))
                .collect(),
            tables: Some(self.table_formulas()),
            pivots: Vec::new(),
            shared: Box::new(self.shared()),
        };
        // The cells that read them, those kept as they were in a file too.
        let mut readers: Vec<Addr> = Vec::new();
        for (sheet, _) in sheets {
            readers.extend(self.formulas_reading(*sheet));
        }
        readers.extend(self.kept_cells());
        readers.retain(|a| !goes(a.sheet));
        readers.sort_unstable_by_key(|a| (a.sheet, a.at.row, a.at.col));
        readers.dedup();
        let mut touched = Vec::new();
        for addr in readers {
            let Some(cell) = self.cell(addr).cloned() else {
                continue;
            };
            if let Some(input) = rewrite.cell(&cell, addr, false) {
                undo.cells.push((addr, cell.to_input()));
                let input = match input {
                    CellInput::Shown { formula, value } if self.is_unreadable(&formula) => {
                        CellInput::Kept(KeptFormula {
                            formula: formula[1..].to_owned(),
                            value,
                            array: None,
                            dynamic: false,
                        })
                    }
                    input => input,
                };
                self.write_cell_input(addr, &input);
                if let Some(c) = self.cell_mut(addr) {
                    c.implicit = cell.implicit;
                }
                touched.push(addr);
            }
        }
        // A name that goes with its sheet needs no link.
        let corner = CellRef::new(0, 0);
        self.redefine_names(&|name| {
            if name.scope().is_some_and(goes) {
                return None;
            }
            let at = Addr {
                sheet: name.scope().unwrap_or(staying[0]),
                at: corner,
            };
            Some(rewrite.text(name.formula(), at))
        });
        let sheets_of: HashMap<u32, SheetId> =
            self.tables.iter().map(|t| (t.id, t.sheet)).collect();
        for table in self.tables.iter_mut().filter(|t| !goes(t.sheet)) {
            let at = Addr {
                sheet: sheets_of[&table.id],
                at: corner,
            };
            for f in table.columns.iter_mut().flat_map(|c| {
                let formulas = [&mut c.calculated_formula, &mut c.totals_formula];
                formulas.into_iter().flatten()
            }) {
                *f = rewrite.text(f, at);
            }
        }
        for data in self.sheets.iter_mut().filter(|s| !goes(s.id)) {
            let at = Addr {
                sheet: data.id,
                at: corner,
            };
            for drawing in data.grid.drawings.items_mut() {
                if let Some(kind) = drawing.kind.with_formulas(&|f| rewrite.text(f, at)) {
                    drawing.kind = kind;
                }
            }
            for source in (data.grid.consolidation.iter_mut()).flat_map(|c| &mut c.sources) {
                *source = rewrite.text(source, at);
            }
        }
        for i in 0..self.pivots.len() {
            let pivot = &from.pivots[i];
            if goes(pivot.sheet) || pivot.source.book.is_some() {
                continue;
            }
            let reads = from.pivot_source(pivot).map(|(sheet, _)| sheet);
            let Some((_, new)) = reads.and_then(|s| sheets.iter().find(|p| p.0 == s)) else {
                continue;
            };
            let was = (pivot.sheet, pivot.name.clone(), pivot.source.clone());
            undo.pivots.push(was);
            let source = &mut self.pivots[i].source;
            source.book = Some(path.to_owned());
            if source.range.is_some() {
                source.sheet = Some(to.sheet_name(*new).to_owned());
            }
            self.pivots[i].refreshed = true;
        }
        drop(rewrite);
        for (sheet, _) in sheets {
            // Never the last: that one stays visible was seen to.
            undo.removed.insert(0, self.take_sheet(*sheet)?);
        }
        let stayed: Vec<(SheetId, SheetId)> = staying.iter().map(|s| (*s, *s)).collect();
        self.follow_links_of(to, path, &stayed);
        self.names_changed(touched);
        Ok(undo)
    }

    fn shared(&self) -> Shared {
        Shared {
            names: self.names.clone(),
            styles: self.styles_snapshot(),
            table_styles: self.table_looks.custom.clone(),
            slicers: self.slicer_caches.clone(),
            timelines: self.timeline_caches.clone(),
            persons: self.persons.clone(),
            links: self.links(),
        }
    }

    /// Undoes copying, bringing or giving sheets, or does it again. Returns
    /// what does the opposite.
    pub fn undo_sheets(&mut self, undo: SheetsUndo) -> SheetsUndo {
        let mut now = SheetsUndo {
            added: Vec::new(),
            removed: Vec::new(),
            cells: Vec::new(),
            parts: Vec::new(),
            tables: undo.tables.is_some().then(|| self.table_formulas()),
            pivots: Vec::new(),
            shared: Box::new(self.shared()),
        };
        for (sheet, _) in &undo.parts {
            now.parts
                .extend(self.grid(*sheet).map(|g| (*sheet, GridParts::of(g))));
        }
        for (addr, _) in &undo.cells {
            let input = self.cell(*addr).map(Cell::to_input);
            let input = input.unwrap_or_else(|| CellInput::Typed(String::new()));
            now.cells.push((*addr, input));
        }
        for removed in undo.removed {
            now.added.insert(0, removed.id());
            self.restore_sheet(removed);
        }
        for sheet in undo.added {
            // The book had other sheets before these came.
            if let Ok(removed) = self.take_sheet(sheet) {
                now.removed.insert(0, removed);
            }
        }
        // A sheet deleted since took its names, which nothing undoes.
        let there: HashSet<SheetId> = self.sheets.iter().map(|s| s.id).collect();
        let is_left = |n: &&super::DefinedName| n.scope().is_none_or(|s| there.contains(&s));
        let names: Vec<_> = undo.shared.names.iter().filter(is_left).cloned().collect();
        self.names = names.into();
        self.swap_named_styles(undo.shared.styles);
        self.table_looks.custom = undo.shared.table_styles;
        self.slicer_caches = undo.shared.slicers;
        self.timeline_caches = undo.shared.timelines;
        self.persons = undo.shared.persons;
        if let Some(formulas) = undo.tables {
            self.restore_table_formulas(formulas);
        }
        for (sheet, name, source) in undo.pivots {
            let mut pivots = self.pivots.iter_mut();
            if let Some(pivot) = pivots.find(|p| p.sheet == sheet && p.name == name) {
                // The file may have been saved with the other.
                pivot.refreshed = true;
                let source = std::mem::replace(&mut pivot.source, source);
                now.pivots.push((sheet, name, source));
            }
        }
        for (sheet, parts) in undo.parts {
            if let Some(grid) = self.grid_mut(sheet) {
                parts.put(grid);
            }
        }
        let mut touched = Vec::new();
        for (addr, input) in &undo.cells {
            self.write_cell_input(*addr, input);
            touched.push(*addr);
        }
        self.restore_links(&undo.shared.links);
        self.names_changed(touched);
        now
    }

    /// Adds links that parts of sheets brought from another workbook read.
    pub fn add_links(&mut self, links: &[ExternalBook]) {
        if !links.is_empty() {
            Arc::make_mut(&mut self.links).push(links);
        }
    }

    /// Where a sheet that was copied has its part of a file from, until a
    /// save has given it one.
    pub fn sheet_origin(&self, sheet: SheetId) -> Option<&SheetOrigin> {
        self.data(sheet)?.origin.as_ref()
    }

    /// The tables on a sheet that was copied, by their numbers in the part
    /// [`Book::sheet_origin`] names and here.
    pub fn origin_tables(&self, sheet: SheetId) -> &[(u32, u32)] {
        self.data(sheet).map_or(&[], |s| &s.origin_tables)
    }

    /// Says that the file has the part of `sheet`, a copy, as `file_sheet`
    /// now, its drawings as those of `drawings` were. `numbered` gives the
    /// elements of drawings the numbers their shapes have there, `relinked`
    /// those of linked objects the numbers of their links.
    pub fn settle_sheet(
        &mut self,
        sheet: SheetId,
        file_sheet: u32,
        drawings: Option<Arc<DrawingParts>>,
        numbered: &dyn Fn(&str) -> Option<String>,
        relinked: &dyn Fn(&str) -> Option<String>,
    ) {
        let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) else {
            return;
        };
        (data.file_id, data.drawings_from) = (Some(file_sheet), None);
        for drawing in data.grid.drawings.items_mut() {
            if let Some((xml, _)) = &mut drawing.source
                && let Some(new) = numbered(xml)
            {
                *xml = new.into();
            }
            if let DrawingKind::Embedded(object) = &mut drawing.kind
                && let Some(new) = relinked(&object.element)
            {
                Arc::make_mut(object).element = new.into();
            }
        }
        self.file_sheets.insert(file_sheet);
        self.gone_file_sheets.remove(&file_sheet);
        match drawings {
            Some(drawings) => self.drawing_parts.insert(file_sheet, drawings),
            None => self.drawing_parts.remove(&file_sheet),
        };
    }

    /// Says which parts of the file PivotTable `index` has: its own and that
    /// of its cache.
    pub fn settle_pivot_part(&mut self, index: usize, part: String, cache: Option<String>) {
        if let Some(pivot) = self.pivots.get_mut(index) {
            pivot.part = Some(part);
            pivot.cache_part = cache;
        }
    }
}

/// What stands before the `!` for `text` in a formula that came with the
/// sheets `own` from the workbook of `far`.
fn arrived_place(text: &str, own: &[(String, String)], far: &Arrival<'_>) -> Option<String> {
    if let Some((book, sheet)) = formula::split_prefix(text) {
        // A link to this very workbook leads to its own sheets.
        far.path.filter(|path| is_book(&book, path))?;
        return Some(sheet.map_or_else(String::new, |s| {
            let parts: Vec<&str> = s.split(':').collect();
            formula::sheet_prefix(&parts)
        }));
    }
    let came = |name: &str| own.iter().any(|(old, _)| same(old, name));
    let all = match text.split_once(':') {
        Some((first, last)) => {
            let at = |n: &str| {
                far.from
                    .sheet_by_name(n)
                    .and_then(|s| far.from.sheet_index(s))
            };
            match (at(first), at(last)) {
                (Some(a), Some(b)) => {
                    let ids = far.from.sheet_ids();
                    let mut run = ids[a.min(b)..=a.max(b)].iter();
                    run.all(|s| came(far.from.sheet_name(*s)))
                }
                _ => false,
            }
        }
        None => came(text),
    };
    match all {
        true => own_place(text, own),
        false => Some(formula::external_prefix(far.from_path, Some(text))),
    }
}

/// What stands before the `!` for `text` in the workbook the sheets `own`
/// have left for the one at `path`; `order` are the sheets there were.
fn left_place(
    text: &str,
    own: &[(String, String)],
    order: &[String],
    path: &str,
) -> Option<String> {
    if formula::split_prefix(text).is_some() {
        return None;
    }
    let there = |name: &str| own.iter().find(|(old, _)| same(old, name)).map(|p| &*p.1);
    let Some((first, last)) = text.split_once(':') else {
        return Some(formula::external_prefix(path, Some(there(text)?)));
    };
    if there(first).is_none() && there(last).is_none() {
        return None;
    }
    let at = |n: &str| order.iter().position(|o| same(o, n));
    let (a, b) = (at(first)?, at(last)?);
    // The run is of the sheets of it that stay.
    let run = &order[a.min(b)..=a.max(b)];
    let mut stay = run.iter().filter(|n| there(n).is_none());
    match (stay.next(), stay.next_back()) {
        (Some(one), None) => Some(formula::sheet_prefix(&[one])),
        (Some(first), Some(last)) => Some(formula::sheet_prefix(&[first, last])),
        _ => {
            let run = format!("{}:{}", there(first)?, there(last)?);
            Some(formula::external_prefix(path, Some(&run)))
        }
    }
}

/// The cells a reference to a table of `from` covers, as a link to the
/// workbook at `path` where its sheet is called as `there` says.
fn linked_table(
    from: &Book,
    sref: &StructuredRef,
    at: Addr,
    path: &str,
    there: &dyn Fn(&str) -> String,
) -> Option<String> {
    let (sheet, range) = from.resolve_structured(sref, at.sheet, Some(at.at)).ok()?;
    let place = formula::external_prefix(path, Some(&there(from.sheet_name(sheet))));
    let cell = |c: CellRef| format!("${}${}", crate::column_name(c.col), c.row + 1);
    Some(match range.start == range.end {
        true => format!("{place}!{}", cell(range.start)),
        false => format!("{place}!{}:{}", cell(range.start), cell(range.end)),
    })
}
