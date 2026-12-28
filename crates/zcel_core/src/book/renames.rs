//! Renaming what formulas call by a word: a defined name, and what of a
//! renamed table the cells' own rewriting (`table_edit.rs`) leaves.
//!
//! Every text of the book that uses the name is written anew: formulas in
//! cells, those kept from a file, the definitions of other names, the
//! columns of tables, conditional formats, validation rules, charts,
//! shapes, pictures, form controls and sparklines. As in Excel, a pivot
//! table's source, a hyperlink, Consolidate's sources and text a formula
//! makes a reference of (`INDIRECT("Rate")`) keep the old name.
//!
//! The formulas mean what they did, so they keep their trees' places in
//! the dependency index and their values. Only those that a changed name
//! hides or uncovers something for are worked out again.

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::Arc;

use super::deps::{FastMap, FastSet};
use super::drawings::{DrawingId, DrawingKind};
use super::names::Names;
use super::pivots::PivotSource;
use super::sparklines::Sparklines;
use super::spatial::Indexed;
use super::tables::TableFormulas;
use super::{Addr, Book, CellInput, Content, KeptFormula};
use crate::formula::{self, Expr, Renaming, SharedTree};
use crate::{ConditionalRule, NameError, SheetId, ValidationRule};

/// What gives the text of a formula anew, for the sheet it is on (`None`:
/// the definition of a name of the whole book), or `None` to leave it.
type Rewrite<'a> = &'a dyn Fn(Option<SheetId>, &str) -> Option<String>;

/// The texts a renaming wrote anew, as they were, for
/// [`Book::swap_rewritten`] to put back.
#[derive(Debug, Clone, Default)]
pub struct Rewritten {
    cells: Vec<(Addr, CellText)>,
    kept: Vec<(Addr, KeptFormula)>,
    names: Option<Names>,
    tables: Option<TableFormulas>,
    pivots: Vec<(usize, PivotSource)>,
    sheets: Vec<SheetTexts>,
    /// The formulas that may give something else for it.
    affected: Vec<Addr>,
}

#[derive(Debug, Clone)]
enum CellText {
    /// Of a formula with a tree of its own: its text, with the `=`.
    Own(Box<str>, Box<Expr>),
    /// Of a copy: the tree it shares, how far it is from the formula that
    /// was made from, and the tree it shares now.
    Shared {
        tree: Arc<SharedTree>,
        offset: (i32, i32),
        now: Arc<SharedTree>,
    },
}

/// The texts of a sheet outside its cells; those that did not change are
/// not there.
#[derive(Debug, Clone)]
struct SheetTexts {
    sheet: SheetId,
    conditional: Option<Indexed<ConditionalRule>>,
    validations: Option<Indexed<ValidationRule>>,
    sparklines: Option<Sparklines>,
    drawings: Vec<(DrawingId, DrawingKind)>,
}

impl Rewritten {
    /// Whether nothing was written anew.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
            && self.kept.is_empty()
            && self.names.is_none()
            && self.tables.is_none()
            && self.pivots.is_empty()
            && self.sheets.is_empty()
    }
}

impl Book {
    /// Checks that the name `old` of `scope` can be called `new`, and says
    /// where it is among [`Book::names`].
    pub fn check_name_change(
        &self,
        old: &str,
        scope: Option<SheetId>,
        new: &str,
    ) -> Result<usize, NameError> {
        super::names::check_name(new)?;
        let place = self.names.find(old, scope).ok_or(NameError::NoSuchName)?;
        match self.names.find(new, scope) {
            Some(at) if at != place => Err(NameError::Taken),
            _ => Ok(place),
        }
    }

    /// Renames the name `old` of `scope` (`None`: the whole book), and
    /// writes what uses it anew. `file` is what the book's file is called,
    /// by which formulas may name it. Returns what puts everything back.
    pub fn rename_name(
        &mut self,
        old: &str,
        scope: Option<SheetId>,
        new: &str,
        file: Option<&str>,
    ) -> Result<Rewritten, NameError> {
        let place = self.check_name_change(old, scope, new)?;
        let old = self.names[place].name().to_owned();
        if old == new {
            return Ok(Rewritten::default());
        }
        let lower = old.to_lowercase();
        let renamed = lower != new.to_lowercase();
        // The new name of the whole book is not seen from sheets that have
        // one of their own spelt so. What uses it there says a sheet from
        // which it is, or it would come to mean the sheet's.
        let hides =
            |s: SheetId| renamed && scope.is_none() && self.names.find(new, Some(s)).is_some();
        let all = self.sheet_ids();
        let hidden = all.iter().any(|&s| hides(s));
        let lone = all.iter().copied().find(|&s| !hides(s));
        let (affected_names, affected) = match renamed {
            true => self.names_unsettled(&lower, &new.to_lowercase(), hidden && lone.is_none()),
            false => (HashSet::new(), HashSet::new()),
        };
        let file = file.map(str::to_lowercase);
        // The only one of its spelling is meant by the definitions of the
        // whole book too, which have no sheet to look on first.
        let only = self
            .names
            .iter()
            .filter(|n| n.name().to_lowercase() == lower)
            .count()
            == 1;
        let sheets = |name: &str| self.worksheet_by_name(name);
        // Excel takes such a name, and then cannot save the workbook as
        // .xlsx. Here the formula could not be read again.
        let too_long = Cell::new(false);
        let rewrite = |on: Option<SheetId>, src: &str| {
            let seen = |sheet| self.resolve_name(sheet, &old) == Some(place);
            let ours = |prefix: Option<&str>| {
                let Some(prefix) = prefix else {
                    return on.map_or(scope.is_none() || only, seen);
                };
                if let Some(sheet) = self.sheet_by_name(prefix) {
                    return seen(sheet);
                }
                match formula::split_prefix(prefix) {
                    Some((book, sheet)) if self.is_own_file(&book, file.as_deref()) => {
                        match sheet {
                            None => scope.is_none(),
                            Some(sheet) => self.sheet_by_name(sheet).is_some_and(seen),
                        }
                    }
                    _ => false,
                }
            };
            let hidden = |prefix: Option<&str>| {
                lone.is_some()
                    && match prefix {
                        Some(prefix) => self.sheet_by_name(prefix).is_some_and(hides),
                        None => on.map_or(hidden, hides),
                    }
            };
            let seen_from = on.or(scope).filter(|&s| !hides(s)).or(lone);
            let renaming = Renaming {
                old: &old,
                new,
                ours: &ours,
                hidden: &hidden,
                sheets: &sheets,
                seen_from: self.sheet_name(seen_from.unwrap_or_else(|| self.first_sheet())),
                tables: false,
            };
            let text = formula::rename_name(src, &renaming)?;
            too_long.set(too_long.get() || text.chars().count() > formula::MAX_FORMULA_CHARS);
            Some(text)
        };
        let uses = |expr: &Expr| {
            let mut found = false;
            expr.for_each_name(&mut |_, name| found |= name.to_lowercase() == lower);
            // `[0]!Rate`, and a name after the file's own.
            found || super::external::reads_external(expr)
        };
        let mut after = self.texts_rewritten(&rewrite, &uses, true);
        if too_long.get() {
            return Err(NameError::FormulaTooLong);
        }
        let names = after.names.get_or_insert_with(|| self.names.clone());
        names.rename(place, new);
        after.affected = self.formulas_naming(&affected, &affected_names);
        Ok(self.swap_rewritten(after))
    }

    /// Whether formulas call this book `book`: by its number among those
    /// its own file knows, or by the name of the file.
    fn is_own_file(&self, book: &str, file: Option<&str>) -> bool {
        let book = book.to_lowercase();
        book == "0" || file.is_some_and(|f| f == book || formula::book_file_name(f) == book)
    }

    /// The words that may mean something else once the name `old` is
    /// called `new` (both lower-cased): `new` in formulas, and, in either,
    /// the names whose definitions depend on that. For `hidden`, every sheet
    /// has a name called `new` already, which what uses `old` comes to mean.
    fn names_unsettled(
        &self,
        old: &str,
        new: &str,
        hidden: bool,
    ) -> (HashSet<String>, HashSet<String>) {
        let alike = |n: &&super::DefinedName| n.name().to_lowercase() == old;
        // A definition of the whole book means one of several by who uses it.
        let several = hidden || self.names.iter().filter(alike).count() > 1;
        let mut unsettled: HashSet<String> = HashSet::new();
        loop {
            let before = unsettled.len();
            for name in self.names.iter() {
                let mut found = false;
                name.expr.for_each_name(&mut |_, used| {
                    let used = used.to_lowercase();
                    found |= used == new || several && used == old || unsettled.contains(&used);
                });
                if found {
                    unsettled.insert(name.name().to_lowercase());
                }
            }
            if unsettled.len() == before {
                break;
            }
        }
        // The name itself goes by what it is called now.
        if unsettled.contains(old) {
            unsettled.insert(new.to_owned());
        }
        let mut used = HashSet::from([new.to_owned()]);
        if hidden {
            used.insert(old.to_owned());
        }
        (unsettled, used)
    }

    /// The formulas in cells that use one of these names (lower-cased).
    fn formulas_naming(&self, words: &HashSet<String>, names: &HashSet<String>) -> Vec<Addr> {
        if words.is_empty() && names.is_empty() {
            return Vec::new();
        }
        self.formulas_whose(&|expr| {
            let mut found = false;
            expr.for_each_name(&mut |_, name| {
                if !found {
                    let name = name.to_lowercase();
                    found = words.contains(&name) || names.contains(&name);
                }
            });
            found
        })
    }

    /// The formulas in cells whose trees `test` passes, asked once for all
    /// the copies of one.
    fn formulas_whose(&self, test: &dyn Fn(&Expr) -> bool) -> Vec<Addr> {
        let mut known: FastMap<usize, bool> = FastMap::default();
        let mut out = Vec::new();
        for data in &self.sheets {
            for (at, cell) in data.grid.cells.iter() {
                let passes = match &cell.content {
                    Content::Formula(f) => test(&f.expr),
                    Content::Copy(c) => *known
                        .entry(Arc::as_ptr(&c.tree) as usize)
                        .or_insert_with(|| test(c.tree.expr())),
                    _ => false,
                };
                if passes {
                    out.push(Addr { sheet: data.id, at });
                }
            }
        }
        out
    }

    /// Follows the name `old` of the workbook at `path` to its new name:
    /// a defined name of the whole of it or of its sheet `scope`, or a
    /// table. Nothing is worked out again before the link is read again.
    /// Returns whether anything here used it.
    pub fn follow_name_of(
        &mut self,
        path: &str,
        scope: Option<&str>,
        old: &str,
        new: &str,
    ) -> bool {
        let Some(index) = self.external_index(path) else {
            return false;
        };
        let sheets = |name: &str| self.worksheet_by_name(name);
        let ours = |prefix: Option<&str>| {
            let Some((book, sheet)) = prefix.and_then(formula::split_prefix) else {
                return false;
            };
            let same_sheet = match (sheet, scope) {
                (Some(a), Some(b)) => a.to_lowercase() == b.to_lowercase(),
                (a, b) => a.is_none() && b.is_none(),
            };
            same_sheet && self.external_index(&book) == Some(index)
        };
        let renaming = Renaming {
            old,
            new,
            ours: &ours,
            hidden: &|_| false,
            sheets: &sheets,
            seen_from: "",
            tables: true,
        };
        let rewrite = |_: Option<SheetId>, src: &str| formula::rename_name(src, &renaming);
        let after = self.texts_rewritten(&rewrite, &super::external::reads_external, true);
        let any = !after.is_empty();
        self.swap_rewritten(after);
        any
    }

    /// Has what [`Book::plan_rename`] does not list follow a table's new
    /// name: formulas kept from a file, conditional formats, validation
    /// rules, charts and other drawings, sparklines, and pivot tables made
    /// of the table. Returns what puts it back, if there is anything.
    pub fn rename_table_elsewhere(&mut self, old: &str, new: &str) -> Option<Rewritten> {
        let rewrite = |_: Option<SheetId>, src: &str| {
            let text = super::table_edit::renamed(src, old, new);
            (text != src).then_some(text)
        };
        let mut after = self.texts_rewritten(&rewrite, &|_| false, false);
        for (i, pivot) in self.pivots.iter().enumerate() {
            let name = pivot.source.name.as_deref();
            if name.is_some_and(|n| n.to_lowercase() == old.to_lowercase()) {
                let source = PivotSource {
                    name: Some(new.to_owned()),
                    ..pivot.source.clone()
                };
                after.pivots.push((i, source));
            }
        }
        (!after.is_empty()).then(|| self.swap_rewritten(after))
    }

    /// The same for a table's column, in the formulas of every table's
    /// readers but the cells, tables and names, which
    /// `follow_table_headers` sees to. `within` is the table's sheet and
    /// range, in whose cells a column may be named alone.
    pub(super) fn rename_table_column_elsewhere(
        &mut self,
        table: &str,
        within: (SheetId, crate::CellRange),
        (old, new): (&str, &str),
    ) {
        let rename = |src: &str, inside: bool| {
            let text = formula::rename_in_structured(src, table, inside, None, Some((old, new)));
            (text != src).then_some(text)
        };
        let mut after = self.texts_rewritten(&|_, src| rename(src, false), &|_| false, false);
        // A kept formula stands in a cell, maybe one of the table's.
        after.kept.clear();
        for addr in self.kept_cells() {
            let inside = addr.sheet == within.0 && within.1.contains(addr.at);
            if let Some(kept) = self.kept_at(addr)
                && let Some(formula) = rename(&kept.formula, inside)
            {
                let kept = kept.clone();
                after.kept.push((addr, KeptFormula { formula, ..kept }));
            }
        }
        if !after.is_empty() {
            self.swap_rewritten(after);
        }
    }

    /// Everything `rewrite` changes, as it becomes: the formulas in cells
    /// among those whose trees `uses` passes, and, for `all`, the names'
    /// definitions and tables' formulas too.
    fn texts_rewritten(
        &self,
        rewrite: Rewrite,
        uses: &dyn Fn(&Expr) -> bool,
        all: bool,
    ) -> Rewritten {
        let mut out = Rewritten {
            cells: self.rewritten_cells(rewrite, uses),
            ..Rewritten::default()
        };
        for addr in self.kept_cells() {
            if let Some(kept) = self.kept_at(addr)
                && let Some(formula) = rewrite(Some(addr.sheet), &kept.formula)
            {
                let kept = kept.clone();
                out.kept.push((addr, KeptFormula { formula, ..kept }));
            }
        }
        if all {
            let mut names = None;
            for (i, name) in self.names.iter().enumerate() {
                if let Some(text) = rewrite(name.scope(), name.formula()) {
                    names.get_or_insert_with(|| self.names.clone()).rewrite(
                        i,
                        text,
                        &|src: &str| self.read_definition(src).ok(),
                    );
                }
            }
            out.names = names;
            let mut formulas = self.table_formulas();
            let mut any = false;
            for (table, (_, columns)) in self.tables.iter().zip(&mut formulas) {
                for f in columns.iter_mut().flat_map(|(a, b)| [a, b]).flatten() {
                    if let Some(text) = rewrite(Some(table.sheet), f) {
                        *f = text;
                        any = true;
                    }
                }
            }
            out.tables = any.then_some(formulas);
        }
        for data in &self.sheets {
            let rewrite = |src: &str| rewrite(Some(data.id), src);
            let mut texts = SheetTexts {
                sheet: data.id,
                conditional: None,
                validations: None,
                sparklines: None,
                drawings: Vec::new(),
            };
            let grid = &data.grid;
            let mut rules = grid.conditional.to_vec();
            let formulas = rules.iter_mut().flat_map(|r| r.rule.formulas_mut());
            if rewrite_each(formulas, &rewrite) {
                texts.conditional = Some(rules.into());
            }
            let mut rules = grid.validations.to_vec();
            let formulas = rules.iter_mut().flat_map(|r| r.validation.formulas_mut());
            if rewrite_each(formulas, &rewrite) {
                texts.validations = Some(rules.into());
            }
            texts.sparklines = grid.sparklines.with_formulas(&rewrite);
            for drawing in grid.drawings.iter() {
                let plain = |src: &str| rewrite(src).unwrap_or_else(|| src.to_owned());
                if let Some(kind) = drawing.kind.with_formulas(&plain) {
                    texts.drawings.push((drawing.id, kind));
                }
            }
            if texts.conditional.is_some()
                || texts.validations.is_some()
                || texts.sparklines.is_some()
                || !texts.drawings.is_empty()
            {
                out.sheets.push(texts);
            }
        }
        out
    }

    fn rewritten_cells(
        &self,
        rewrite: Rewrite,
        uses: &dyn Fn(&Expr) -> bool,
    ) -> Vec<(Addr, CellText)> {
        let parse = |src: &str| formula::parse_with(src, &|n| self.worksheet_by_name(n)).ok();
        // One tree, whose copies may be on several sheets.
        let mut trees: FastMap<(usize, SheetId), Option<Arc<SharedTree>>> = FastMap::default();
        let mut out = Vec::new();
        for addr in self.formulas_whose(uses) {
            let cell = self.cell(addr).expect("formula cells exist");
            match &cell.content {
                Content::Copy(c) => {
                    let key = (Arc::as_ptr(&c.tree) as usize, addr.sheet);
                    let tree = trees.entry(key).or_insert_with(|| {
                        let text = rewrite(Some(addr.sheet), c.tree.text())?;
                        Some(Arc::new(c.tree.renamed(&text, parse(&text)?)))
                    });
                    if let Some(tree) = tree {
                        let text = CellText::Shared {
                            tree: tree.clone(),
                            offset: c.offset,
                            now: c.tree.clone(),
                        };
                        out.push((addr, text));
                    }
                }
                Content::Formula(_) => {
                    let Some(src) = cell.text.strip_prefix('=') else {
                        continue;
                    };
                    if let Some(text) = rewrite(Some(addr.sheet), src)
                        && let Some(expr) = parse(&text)
                    {
                        let text = CellText::Own(format!("={text}").into(), Box::new(expr));
                        out.push((addr, text));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Puts the texts of `rewritten` in the place of those there are, and
    /// returns those. The formulas it may change the results of are worked
    /// out again, with everything that reads them; the others keep theirs.
    pub fn swap_rewritten(&mut self, rewritten: Rewritten) -> Rewritten {
        let mut written = Vec::new();
        let mut was = Rewritten {
            cells: Vec::with_capacity(rewritten.cells.len()),
            ..Rewritten::default()
        };
        for (addr, text) in rewritten.cells {
            match self.swap_cell_text(addr, text) {
                Ok(old) => was.cells.push((addr, old)),
                Err(input) => {
                    // It came to hold its formula another way since.
                    if let Some(cell) = self.cell(addr) {
                        let old = match cell.formula() {
                            Some(f) => (cell.input().into(), Box::new(f.expr().into_owned())),
                            None => continue,
                        };
                        was.cells.push((addr, CellText::Own(old.0, old.1)));
                    }
                    self.write_cell_input(addr, &input);
                    written.push(addr);
                }
            }
        }
        for (addr, kept) in rewritten.kept {
            if let Some(old) = self.kept_at(addr).cloned() {
                self.replace_kept(addr, kept);
                was.kept.push((addr, old));
            }
        }
        if let Some(names) = rewritten.names {
            was.names = Some(std::mem::replace(&mut self.names, names));
        }
        if let Some(formulas) = rewritten.tables {
            was.tables = Some(self.table_formulas());
            self.restore_table_formulas(formulas);
        }
        for (i, source) in rewritten.pivots {
            if let Some(pivot) = self.pivots.get_mut(i) {
                was.pivots
                    .push((i, std::mem::replace(&mut pivot.source, source)));
                pivot.refreshed = true;
            }
        }
        for texts in rewritten.sheets {
            let Some(grid) = self.grid_mut(texts.sheet) else {
                continue;
            };
            let swap_kind = |(id, kind)| {
                let drawing = grid.drawings.one_mut(id)?;
                Some((id, std::mem::replace(&mut drawing.kind, kind)))
            };
            let drawings = texts.drawings.into_iter().filter_map(swap_kind).collect();
            was.sheets.push(SheetTexts {
                sheet: texts.sheet,
                conditional: (texts.conditional)
                    .map(|new| std::mem::replace(&mut grid.conditional, new)),
                validations: (texts.validations)
                    .map(|new| std::mem::replace(&mut grid.validations, new)),
                sparklines: (texts.sparklines)
                    .map(|new| std::mem::replace(&mut grid.sparklines, new)),
                drawings,
            });
        }
        if was.names.is_some() {
            let mut seen: FastSet<Addr> = written.iter().copied().collect();
            for &addr in &rewritten.affected {
                if self.relink_formula(addr) && seen.insert(addr) {
                    written.push(addr);
                }
            }
            // Among the rest, INDIRECT may have asked for the name.
            self.recalculate(&written);
        } else if !written.is_empty() {
            self.recalculate(&written);
        }
        was.affected = rewritten.affected;
        was
    }

    /// Gives a cell's formula another text of the same meaning, and returns
    /// the one it had; or what to write there, when the formula is not held
    /// the way it was when the text was made.
    fn swap_cell_text(&mut self, addr: Addr, text: CellText) -> Result<CellText, CellInput> {
        let content = self.cell_mut(addr);
        match (content, text) {
            (Some(cell), CellText::Own(text, expr)) => match &mut cell.content {
                Content::Formula(f) => {
                    let old = std::mem::replace(&mut f.expr, *expr);
                    let text = std::mem::replace(&mut cell.text, text);
                    Ok(CellText::Own(text, Box::new(old)))
                }
                _ => Err(CellInput::Typed(text.into())),
            },
            (Some(cell), CellText::Shared { tree, offset, now }) => match &mut cell.content {
                Content::Copy(c) if Arc::ptr_eq(&c.tree, &now) && c.offset == offset => {
                    c.tree = tree.clone();
                    Ok(CellText::Shared {
                        tree: now,
                        offset,
                        now: tree,
                    })
                }
                _ => Err(shared_input(&tree, offset)),
            },
            (None, CellText::Own(text, _)) => Err(CellInput::Typed(text.into())),
            (None, CellText::Shared { tree, offset, .. }) => Err(shared_input(&tree, offset)),
        }
    }
}

/// What a copy `offset` away from the formula of `tree` is typed as.
fn shared_input(tree: &SharedTree, (rows, cols): (i32, i32)) -> CellInput {
    let text = tree.text_at(rows.into(), cols.into()).unwrap_or_default();
    CellInput::Typed(format!("={text}"))
}

/// Writes each of `formulas` as `rewrite` has it; says whether any changed.
fn rewrite_each<'a>(
    formulas: impl Iterator<Item = &'a mut String>,
    rewrite: &dyn Fn(&str) -> Option<String>,
) -> bool {
    let mut any = false;
    for f in formulas {
        if let Some(text) = rewrite(f) {
            *f = text;
            any = true;
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CellRef, CellValue};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn input(book: &Book, sheet: SheetId, cell: &str) -> String {
        book.input(sheet, at(cell)).unwrap_or_default().to_string()
    }

    fn show(book: &Book, sheet: SheetId, cell: &str) -> String {
        book.display(sheet, at(cell)).unwrap_or_default()
    }

    /// Sheet1 with 1..=3 in A1:A3 and the name Rate for them.
    fn book() -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, n) in [("A1", "1"), ("A2", "2"), ("A3", "3")] {
            book.set_input(s, at(cell), n).unwrap();
        }
        book.define_name("Rate", None, "Sheet1!$A$1:$A$3").unwrap();
        (book, s)
    }

    #[test]
    fn formulas_follow_a_name_and_keep_their_values() {
        let (mut book, s) = book();
        for (cell, formula) in [
            ("C1", "=SUM(Rate)*A1"),
            ("C2", "=SUM(Rate)*A2"),
            ("C3", "=SUM(Rate)*A3"),
            ("E1", "=SUM(rate)&\"Rate\""),
            ("E2", "=LET(Rate,5,Rate)+SUM(Sheet1!Rate)"),
            ("E3", "=SUM(INDIRECT(\"Rate\"))"),
        ] {
            book.set_input(s, at(cell), formula).unwrap();
        }
        book.apply_inputs(&[(
            s,
            at("G1"),
            CellInput::Array {
                formula: "=Rate*2".to_owned(),
                rows: 3,
                cols: 1,
            },
        )]);
        let was = book.rename_name("rate", None, "Tax", None).unwrap();
        for (cell, formula, shown) in [
            ("C1", "=SUM(Tax)*A1", "6"),
            ("C3", "=SUM(Tax)*A3", "18"),
            ("E1", "=SUM(Tax)&\"Rate\"", "6Rate"),
            ("E2", "=LET(Rate,5,Rate)+SUM(Sheet1!Tax)", "11"),
            ("E3", "=SUM(INDIRECT(\"Rate\"))", "#REF!"),
            ("G1", "=Tax*2", "2"),
            ("G3", "", "6"),
        ] {
            assert_eq!(input(&book, s, cell), formula, "{cell}");
            assert_eq!(show(&book, s, cell), shown, "{cell}");
        }
        assert_eq!(book.name_formula("Rate", None), None);
        // They still read the cells.
        book.set_input(s, at("A1"), "11").unwrap();
        assert_eq!(show(&book, s, "C3"), "48");
        assert_eq!(show(&book, s, "G1"), "22");
        // And back, and there again.
        let there = book.swap_rewritten(was);
        assert_eq!(input(&book, s, "C2"), "=SUM(Rate)*A2");
        assert_eq!(input(&book, s, "E1"), "=SUM(rate)&\"Rate\"");
        assert_eq!(show(&book, s, "E3"), "16");
        assert_eq!(show(&book, s, "G1"), "22");
        book.swap_rewritten(there);
        assert_eq!(input(&book, s, "C2"), "=SUM(Tax)*A2");
        assert_eq!(show(&book, s, "E3"), "#REF!");
        // Copies made of them share what they are now.
        book.set_input(s, at("C4"), "=SUM(Tax)*A4").unwrap();
        assert_eq!(show(&book, s, "C4"), "0");
    }

    /// Excel 16 (build 20625): the name of the sheet comes first there, so
    /// each of the two takes its own formulas along.
    #[test]
    fn a_book_and_a_sheet_name_of_one_spelling_are_told_apart() {
        let make = || {
            let (mut book, one) = book();
            let two = book.add_sheet(None, None).unwrap();
            book.define_name("Rate", None, "10").unwrap();
            book.define_name("Rate", Some(one), "20").unwrap();
            book.define_name("Uses", None, "Rate+1").unwrap();
            book.define_name("Own", Some(one), "Rate+1").unwrap();
            for sheet in [one, two] {
                book.set_input(sheet, at("C1"), "=Rate").unwrap();
                book.set_input(sheet, at("C2"), "=Sheet1!Rate").unwrap();
            }
            (book, one, two)
        };
        let (mut book, one, two) = make();
        book.rename_name("Rate", None, "Tax", None).unwrap();
        assert_eq!(input(&book, one, "C1"), "=Rate");
        assert_eq!(input(&book, two, "C1"), "=Tax");
        assert_eq!(input(&book, two, "C2"), "=Sheet1!Rate");
        assert_eq!(book.name_formula("Uses", None), Some("Tax+1"));
        assert_eq!(book.name_formula("Own", Some(one)), Some("Rate+1"));
        assert_eq!(show(&book, two, "C1"), "10");

        let (mut book, one, two) = make();
        book.rename_name("Rate", Some(one), "Tax", None).unwrap();
        assert_eq!(input(&book, one, "C1"), "=Tax");
        assert_eq!(input(&book, one, "C2"), "=Sheet1!Tax");
        assert_eq!(input(&book, two, "C1"), "=Rate");
        assert_eq!(input(&book, two, "C2"), "=Sheet1!Tax");
        assert_eq!(book.name_formula("Uses", None), Some("Rate+1"));
        assert_eq!(book.name_formula("Own", Some(one)), Some("Tax+1"));
        assert_eq!(show(&book, two, "C2"), "20");
    }

    #[test]
    fn a_name_that_comes_to_hide_another_is_read_at_once() {
        let (mut book, one) = book();
        let two = book.add_sheet(None, None).unwrap();
        book.define_name("Rate", None, "10").unwrap();
        book.define_name("Mine", Some(one), "20").unwrap();
        book.define_name("Uses", None, "Rate*2").unwrap();
        for sheet in [one, two] {
            book.set_input(sheet, at("C1"), "=Rate").unwrap();
            book.set_input(sheet, at("C2"), "=Uses").unwrap();
            book.set_input(sheet, at("C3"), "=C1+C2").unwrap();
        }
        let was = book.rename_name("Mine", Some(one), "Rate", None).unwrap();
        assert_eq!(show(&book, one, "C1"), "20");
        assert_eq!(show(&book, one, "C3"), "60");
        assert_eq!(show(&book, two, "C3"), "30");
        book.swap_rewritten(was);
        assert_eq!(show(&book, one, "C3"), "30");
        assert_eq!(input(&book, one, "C1"), "=Rate");
    }

    #[test]
    fn a_name_formulas_waited_for_is_found() {
        let (mut book, s) = book();
        book.set_input(s, at("C1"), "=SUM(Tax)").unwrap();
        assert_eq!(show(&book, s, "C1"), "#NAME?");
        let was = book.rename_name("Rate", None, "Tax", None).unwrap();
        assert_eq!(show(&book, s, "C1"), "6");
        book.swap_rewritten(was);
        assert_eq!(show(&book, s, "C1"), "#NAME?");
    }

    #[test]
    fn a_change_of_case_and_the_names_refused() {
        let (mut book, s) = book();
        book.define_name("Other", None, "1").unwrap();
        book.set_input(s, at("C1"), "=SUM(rate)").unwrap();
        book.rename_name("Rate", None, "RATE", None).unwrap();
        assert_eq!(input(&book, s, "C1"), "=SUM(RATE)");
        assert_eq!(book.names()[0].name(), "RATE");
        let refused = |book: &mut Book, new| book.rename_name("Rate", None, new, None).unwrap_err();
        assert_eq!(refused(&mut book, "other"), NameError::Taken);
        assert_eq!(refused(&mut book, "A1"), NameError::Reserved("A1".into()));
        let gone = book.rename_name("Nope", None, "X", None).unwrap_err();
        assert_eq!(gone, NameError::NoSuchName);
        assert_eq!(input(&book, s, "C1"), "=SUM(RATE)");
    }

    /// A LAMBDA that calls itself, hidden names, and a definition zcel does
    /// not read.
    #[test]
    fn definitions_follow_and_keep_what_they_have() {
        let (mut book, s) = book();
        book.define_name("Fct", None, "LAMBDA(n,IF(n<=1,1,n*Fct(n-1)))")
            .unwrap();
        book.set_name_details("Fct", None, false, Some("n!"));
        book.define_name("solver_adj", Some(s), "Rate").unwrap();
        book.set_name_details("solver_adj", Some(s), true, None);
        book.define_opaque_name("Odd", None, "Rate+[1]Data!$A$1")
            .unwrap();
        book.set_input(s, at("C1"), "=Fct(5)").unwrap();
        book.rename_name("Fct", None, "Fak", None).unwrap();
        book.rename_name("Rate", None, "Tax", None).unwrap();
        let fak = &book.names()[1];
        assert_eq!(fak.formula(), "LAMBDA(n,IF(n<=1,1,n*Fak(n-1)))");
        assert_eq!((fak.name(), fak.comment()), ("Fak", Some("n!")));
        assert_eq!(book.name_formula("solver_adj", Some(s)), Some("Tax"));
        assert!(book.names()[2].hidden());
        assert_eq!(book.name_formula("Odd", None), Some("Tax+[1]Data!$A$1"));
        assert!(book.names()[3].is_opaque());
        assert_eq!(input(&book, s, "C1"), "=Fak(5)");
        book.calculate_all();
        assert_eq!(show(&book, s, "C1"), "120");
    }

    /// Two hundred thousand formulas, half of them copies of one, take the
    /// new name without one of them being worked out again.
    #[test]
    fn many_formulas_follow_without_being_calculated() {
        const ROWS: u32 = 100_000;
        let (mut book, s) = book();
        let mut edits = Vec::new();
        for row in 0..ROWS {
            let copy = format!("=SUM(Rate)+A{}", row + 1);
            edits.push((s, CellRef::new(row, 3), CellInput::Typed(copy)));
            let own = format!("=SUM(Rate)+{row}");
            edits.push((s, CellRef::new(row, 5), CellInput::Typed(own)));
        }
        book.apply_inputs(&edits);
        // A result nothing worked out stays, so none was.
        let last = CellRef::new(ROWS - 1, 5);
        let odd = CellValue::Number(-1.);
        book.set_result(Addr { sheet: s, at: last }, odd.clone());
        let start = std::time::Instant::now();
        let was = book.rename_name("Rate", None, "Tax", None).unwrap();
        println!("renamed in {:?}", start.elapsed());
        assert_eq!(book.get(s, last), Some(&odd));
        assert_eq!(book.input(s, last).unwrap(), "=SUM(Tax)+99999");
        assert_eq!(input(&book, s, "D99999"), "=SUM(Tax)+A99999");
        let start = std::time::Instant::now();
        book.swap_rewritten(was);
        println!("taken back in {:?}", start.elapsed());
        assert_eq!(book.get(s, last), Some(&odd));
        assert_eq!(input(&book, s, "D99999"), "=SUM(Rate)+A99999");
    }

    /// Excel 16 (build 20625) goes on giving what the formulas gave; there
    /// they read `=Tax`, and mean the sheet's once saved and opened again.
    #[test]
    fn a_name_that_a_sheet_has_too_keeps_its_formulas_values() {
        let (mut book, one) = book();
        let two = book.add_sheet(None, None).unwrap();
        book.define_name("Rate", None, "1").unwrap();
        book.define_name("Tax", Some(one), "20").unwrap();
        book.define_name("Uses", None, "Rate+1").unwrap();
        let cells = [
            ("C1", "=Rate", "=Sheet2!Tax", "1"),
            ("C2", "=Sheet1!Rate+Tax", "=Sheet2!Tax+Tax", "21"),
            ("C3", "=Uses", "=Uses", "2"),
        ];
        for (cell, formula, _, _) in cells {
            book.set_input(one, at(cell), formula).unwrap();
        }
        book.set_input(two, at("C1"), "=Rate").unwrap();
        let was = book.rename_name("Rate", None, "Tax", None).unwrap();
        for _ in 0..2 {
            for (cell, _, formula, shown) in cells {
                assert_eq!(input(&book, one, cell), formula);
                assert_eq!(show(&book, one, cell), shown, "{cell}");
            }
            assert_eq!(input(&book, two, "C1"), "=Tax");
            assert_eq!(book.name_formula("Uses", None), Some("Sheet2!Tax+1"));
            book.calculate_all();
        }
        book.swap_rewritten(was);
        assert_eq!(input(&book, one, "C2"), "=Sheet1!Rate+Tax");
    }

    #[test]
    fn a_name_that_makes_a_formula_too_long_is_refused() {
        // Two thousand signs in a row go deep, unoptimised above all.
        let run = std::thread::Builder::new().stack_size(64 << 20);
        run.spawn(rename_in_a_long_formula).unwrap().join().unwrap();
    }

    fn rename_in_a_long_formula() {
        let (mut book, s) = book();
        book.define_name("q_", None, "1").unwrap();
        let long = format!("=q_{}", "+q_".repeat(2700));
        book.set_input(s, at("C1"), &long).unwrap();
        book.set_input(s, at("C2"), "=q_").unwrap();
        let err = book.rename_name("q_", None, "quota", None).unwrap_err();
        assert_eq!(err, NameError::FormulaTooLong);
        assert_eq!(input(&book, s, "C2"), "=q_");
        assert_eq!(show(&book, s, "C1"), "2701");
        book.rename_name("q_", None, "qt", None).unwrap();
        assert_eq!(input(&book, s, "C2"), "=qt");
    }

    /// Only what means the renamed name of that very workbook follows.
    #[test]
    fn another_workbook_follows_its_own_link_alone() {
        const A: &str = r"C:\a\Source.xlsx";
        let (mut book, s) = book();
        for path in [A, r"C:\b\Source.xlsx"] {
            book.add_external(path);
        }
        // Its own of that spelling, and one that comes to be spelt so.
        book.define_name("Tax", None, "1").unwrap();
        for (cell, formula, new) in [
            (
                "C1",
                r"='C:\a\Source.xlsx'!Rate*2",
                r"='C:\a\Source.xlsx'!Tax*2",
            ),
            (
                "C2",
                r"='C:\b\Source.xlsx'!Rate",
                r"='C:\b\Source.xlsx'!Rate",
            ),
            ("C3", "=SUM(Rate,Sheet1!Rate)", "=SUM(Rate,Sheet1!Rate)"),
            (
                "C4",
                r#"="'C:\a\Source.xlsx'!Rate"&'C:\a\Source.xlsx'!Rate2"#,
                r#"="'C:\a\Source.xlsx'!Rate"&'C:\a\Source.xlsx'!Rate2"#,
            ),
            (
                "C5",
                r"=LET(Rate,5,Rate+'C:\a\Source.xlsx'!Rate+Tax)",
                r"=LET(Rate,5,Rate+'C:\a\Source.xlsx'!Tax+Tax)",
            ),
            (
                "C6",
                r"='C:\a\[Source.xlsx]Rate'!A1",
                r"='C:\a\[Source.xlsx]Rate'!A1",
            ),
        ] {
            book.set_input(s, at(cell), formula).unwrap();
            let was = input(&book, s, cell);
            assert!(
                !book.follow_name_of(A, Some("Sheet1"), "Rate", "Tax"),
                "{cell}"
            );
            let follows = formula != new;
            assert_eq!(
                book.follow_name_of(A, None, "Rate", "Tax"),
                follows,
                "{cell}"
            );
            assert_eq!(input(&book, s, cell), new, "{cell}");
            // Taken back there, it is taken back here.
            book.follow_name_of(A, None, "Tax", "Rate");
            assert_eq!(input(&book, s, cell), was, "{cell}");
            assert_eq!(book.names().len(), 2);
            book.set_input(s, at(cell), "").unwrap();
        }
    }

    /// Names of cells, of formulas and of one another, on two sheets,
    /// renamed one after another and taken back: every value is what a full
    /// calculation gives, and every text what it was.
    #[test]
    fn values_are_those_of_a_full_calculation() {
        // Names that call one another go deep, unoptimised above all.
        let run = std::thread::Builder::new().stack_size(256 << 20);
        run.spawn(rename_at_random).unwrap().join().unwrap();
    }

    fn rename_at_random() {
        let mut seed = 7u64;
        let mut pick = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        const WORDS: [&str; 6] = ["Aa", "Bb", "Cc", "Tax", "R_1", "\u{e9}t\u{e9}"];
        let all = |book: &Book| -> Vec<String> {
            let mut out = Vec::new();
            for sheet in book.sheet_ids() {
                for row in 0..12 {
                    let cell = CellRef::new(row, 3);
                    let text = book.input(sheet, cell).unwrap_or_default();
                    out.push(format!("{text} {:?}", book.get(sheet, cell)));
                }
            }
            out.extend(
                book.names()
                    .iter()
                    .map(|n| format!("{} {}", n.name(), n.formula())),
            );
            out
        };
        let mut done = 0;
        for _ in 0..60 {
            let (mut book, one) = book();
            let two = book.add_sheet(None, None).unwrap();
            let scopes = [None, Some(one), Some(two)];
            for _ in 0..5 {
                let (w, v) = (WORDS[pick(6)], WORDS[pick(6)]);
                let text = match pick(4) {
                    0 => format!("Sheet1!$A${}", pick(3) + 1),
                    1 => format!("{}*2", pick(9)),
                    2 => format!("LAMBDA({v},{v}+{w})(1)"),
                    _ => format!("{v}+1"),
                };
                book.define_name(w, scopes[pick(3)], &text).unwrap();
            }
            for sheet in [one, two] {
                for row in 0..12 {
                    let (w, v) = (WORDS[pick(6)], WORDS[pick(6)]);
                    let text = match pick(6) {
                        0 => format!("={w}+{v}"),
                        1 => format!("=LET({w},{{1,2}},{v},{v}+1,SUM({w})+{v}+Sheet1!{w})"),
                        2 => format!("=Sheet1!{w}&\"{w}\"&{v}"),
                        3 => format!("=IFERROR({w},D{}+1)", (row + 5) % 12 + 1),
                        4 => format!("=INDIRECT(\"{w}\")"),
                        _ => format!("=SUM({w},Sheet1!A1)"),
                    };
                    book.set_input(sheet, CellRef::new(row, 3), &text).unwrap();
                }
            }
            book.calculate_all();
            let mut steps = Vec::new();
            for _ in 0..6 {
                let (old, new, scope) = (WORDS[pick(6)], WORDS[pick(6)], scopes[pick(3)]);
                let was = all(&book);
                if let Ok(step) = book.rename_name(old, scope, new, None) {
                    done += 1;
                    let shown = all(&book);
                    let mut full = book.clone();
                    full.calculate_all();
                    assert_eq!(shown, all(&full), "{old} to {new} in {scope:?}");
                    steps.push((step, was));
                }
            }
            for (step, was) in steps.into_iter().rev() {
                book.swap_rewritten(step);
                assert_eq!(all(&book), was, "taken back");
            }
        }
        assert!(done > 40, "{done}");
    }

    /// Under manual calculation what is not worked out shows what it did.
    #[test]
    fn manual_calculation_keeps_what_waits_waiting() {
        let (mut book, s) = book();
        book.set_input(s, at("C1"), "=SUM(Rate)").unwrap();
        let mut settings = book.calc_settings();
        settings.automatic = false;
        book.set_calc_settings(settings);
        book.set_input(s, at("A1"), "100").unwrap();
        book.rename_name("Rate", None, "Tax", None).unwrap();
        assert_eq!(show(&book, s, "C1"), "6");
        book.calculate_now();
        assert_eq!(book.get(s, at("C1")), Some(&CellValue::Number(105.)));
    }
}
