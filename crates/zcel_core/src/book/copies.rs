//! Formulas that are copies of their neighbours share one tree.
//!
//! Filling a column, or loading a file's shared formula, leaves thousands
//! of formulas that differ only in where their relative references point.
//! A formula written next to one it is a copy of (its text is what
//! copying the neighbour there would write) keeps no tree of its own: it
//! holds the neighbour's [`SharedTree`] and how far it is from the
//! formula that tree was made from. It is evaluated from the shared tree,
//! each reference moved as it is read, and its own tree is made only when
//! something asks for it. Its text stays the cell's input, and its
//! dependencies are what parsing that text would give, so nothing else in
//! the book needs to know which formulas share.
//!
//! What a copy reads through its references is worked out from the tree,
//! and copies in a line are linked as one run (see `runs.rs`). A formula
//! that also reads through defined names, table references or runs of
//! sheets (`SharedTree::reads_more`) reads what the book makes of those,
//! and a `[@Col]` reads the copy's own row, so each such copy keeps the
//! list of what it reads and is linked by it, as a formula with its own
//! tree is.

use std::borrow::Cow;
use std::sync::Arc;

use super::{Addr, Book, Content, Formula};
use crate::formula::{self, CellSource, Evaluation, Expr, SharedTree};
use crate::{CellRange, CellRef, CellValue, SheetId};

/// A formula that is a copy of its neighbour's, as filling a column
/// makes, sharing one tree with the formulas it was copied from and to
/// rather than holding its own (see [`SharedTree`]). Its text is still
/// the cell's input; what is shared is everything parsed from it.
#[derive(Debug, Clone)]
pub(super) struct Copied {
    pub(super) tree: Arc<SharedTree>,
    /// How far this copy is from the formula the tree was made from, in
    /// `(rows, cols)`. Not where the cell is: a cell moved without its
    /// text changing still holds the same formula.
    pub(super) offset: (i32, i32),
    /// The last computed result.
    pub(super) value: CellValue,
    /// For a tree that [reads more](SharedTree::reads_more) than its
    /// references, everything this copy reads, as [`Formula::deps`]
    /// holds it, and as it is linked. Boxed twice to keep the copies that
    /// do not need it small.
    #[allow(clippy::box_collection)]
    pub(super) deps: Option<Box<Vec<(SheetId, CellRange)>>>,
}

impl Copied {
    /// The formula's text, without its `=`.
    pub(super) fn text(&self) -> Cow<'_, str> {
        let (rows, cols) = self.offset;
        self.tree
            .text_at(rows.into(), cols.into())
            .expect("a copy's references were checked to stay on the sheet")
    }

    /// The formula's own tree.
    pub(super) fn expr(&self) -> Cow<'_, Expr> {
        match self.offset {
            (0, 0) => Cow::Borrowed(self.tree.expr()),
            (rows, cols) => Cow::Owned(
                self.tree
                    .at(i64::from(rows), i64::from(cols))
                    .expect("a copy's references were checked to stay on the sheet"),
            ),
        }
    }

    /// What the formula reads, as [`Formula::deps`] holds it: what it
    /// keeps, or else its references alone.
    pub(super) fn deps(&self, sheet: SheetId) -> Vec<(SheetId, CellRange)> {
        if let Some(deps) = &self.deps {
            return deps.to_vec();
        }
        let (rows, cols) = self.offset;
        let mut out: Vec<(SheetId, CellRange)> = self
            .tree
            .references_at(rows.into(), cols.into())
            .expect("a copy's references were checked to stay on the sheet")
            .into_iter()
            .map(|(s, r)| (s.unwrap_or(sheet), r))
            .collect();
        out.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
        out.dedup();
        out
    }
}

/// A cell's formula, whether it has a tree of its own or shares one.
#[derive(Debug, Clone, Copy)]
pub(super) enum FormulaOf<'a> {
    Own(&'a Formula),
    Copy(&'a Copied),
}

impl<'a> FormulaOf<'a> {
    /// The formula's tree, made for the occasion for a copy.
    pub(super) fn expr(self) -> Cow<'a, Expr> {
        match self {
            Self::Own(f) => Cow::Borrowed(&f.expr),
            Self::Copy(c) => c.expr(),
        }
    }

    /// The tree's shape: its functions, names and table references, but
    /// for a copy not where its references point. For questions about
    /// what a formula calls or uses, not what it reads.
    pub(super) fn shape(self) -> &'a Expr {
        match self {
            Self::Own(f) => &f.expr,
            Self::Copy(c) => c.tree.expr(),
        }
    }

    /// Everything the formula reads (see [`Formula::deps`]), for a formula
    /// in a cell on `sheet`.
    pub(super) fn deps(self, sheet: SheetId) -> Cow<'a, [(SheetId, CellRange)]> {
        match self.linked() {
            Some(deps) => Cow::Borrowed(deps),
            None => match self {
                Self::Copy(c) => Cow::Owned(c.deps(sheet)),
                Self::Own(f) => Cow::Borrowed(&f.deps),
            },
        }
    }

    /// What the formula is linked by in the dependency index, for one
    /// linked by what it reads: one with a tree of its own, or a copy that
    /// keeps what it reads. `None` for a copy linked through its run.
    pub(super) fn linked(self) -> Option<&'a [(SheetId, CellRange)]> {
        match self {
            Self::Own(f) => Some(&f.deps),
            Self::Copy(c) => c.deps.as_deref().map(Vec::as_slice),
        }
    }

    /// Evaluates the formula in `at` on `sheet`; a copy from its shared
    /// tree.
    pub(super) fn evaluate(
        self,
        cells: &dyn CellSource,
        sheet: SheetId,
        at: CellRef,
    ) -> Evaluation {
        match self {
            Self::Own(f) => formula::evaluate_cell(&f.expr, cells, sheet, at),
            Self::Copy(c) => {
                let (rows, cols) = c.offset;
                formula::evaluate_copy(&c.tree, (rows.into(), cols.into()), cells, sheet, at)
            }
        }
    }

    pub(super) fn fixed(self) -> Option<(u32, u32)> {
        match self {
            Self::Own(f) => f.fixed,
            Self::Copy(_) => None,
        }
    }

    pub(super) fn value(self) -> &'a CellValue {
        match self {
            Self::Own(f) => &f.value,
            Self::Copy(c) => &c.value,
        }
    }
}

impl Book {
    /// When formula text `input` for `addr` is what copying the formula of
    /// the cell above, to the left, below or to the right would write there
    /// (see [`formula::shift_references`]), the formula that shares that
    /// neighbour's tree. A neighbour with a tree of its own starts sharing
    /// it then. The text decides, so a copy reads exactly what parsing its
    /// text would have it read.
    pub(super) fn copy_of_neighbour(&mut self, addr: Addr, input: &str) -> Option<Copied> {
        #[cfg(test)]
        if !tests::SHARING.get() {
            return None;
        }
        let src = input.strip_prefix('=')?;
        for (rows, cols) in [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)] {
            // The neighbour is `(rows, cols)` back from the cell.
            let (Some(row), Some(col)) = (
                addr.at.row.checked_add_signed(-rows),
                addr.at.col.checked_add_signed(-cols),
            ) else {
                continue;
            };
            let from = Addr {
                sheet: addr.sheet,
                at: CellRef::new(row, col),
            };
            let Some(cell) = self.cell(from) else {
                continue;
            };
            // A copy's text is what copying its tree's formula there
            // writes, so the cell's must be that too.
            let (tree, offset) = match &cell.content {
                Content::Copy(c) => {
                    let offset = (c.offset.0 + rows, c.offset.1 + cols);
                    let text = c.tree.text_at(offset.0.into(), offset.1.into());
                    if !formula::may_be_copy(c.tree.text(), src) || text.as_deref() != Some(src) {
                        continue;
                    }
                    (c.tree.clone(), offset)
                }
                Content::Formula(f) if f.fixed.is_none() => {
                    let Some(from_src) = cell.text.strip_prefix('=') else {
                        continue;
                    };
                    let text =
                        formula::shift_references_checked(from_src, rows.into(), cols.into());
                    if !formula::may_be_copy(from_src, src) || text.as_deref() != Some(src) {
                        continue;
                    }
                    let Some(tree) =
                        SharedTree::new(from_src, &|name| self.worksheet_by_name(name))
                    else {
                        continue;
                    };
                    // Made from the neighbour's text, the tree must be
                    // the one the neighbour has.
                    if cell.formula().map(FormulaOf::shape) != Some(tree.expr()) {
                        continue;
                    }
                    let tree = Arc::new(tree);
                    self.start_sharing(from, tree.clone());
                    (tree, (rows, cols))
                }
                _ => continue,
            };
            // Copies stay on the sheet, since the text did.
            let expr = tree.at(offset.0.into(), offset.1.into())?;
            let deps = tree
                .reads_more()
                .then(|| Box::new(self.dependencies(addr.sheet, Some(addr.at), &expr)));
            return Some(Copied {
                tree,
                offset,
                value: CellValue::Number(0.),
                deps,
            });
        }
        None
    }

    /// Has the formula in `addr`, with a tree of its own and linked by
    /// what it reads, share the tree of a neighbour it is a copy of, if it
    /// is one. A copy of a tree that reads only its references is left out
    /// of the runs, for the caller to add with others: what it gives back.
    pub(super) fn share_if_copy(
        &mut self,
        addr: Addr,
    ) -> Option<(Addr, Arc<SharedTree>, (i32, i32))> {
        let cell = self.cell(addr)?;
        let Content::Formula(f) = &cell.content else {
            return None;
        };
        if f.fixed.is_some() {
            return None;
        }
        let input = cell.text.clone();
        let mut copy = self.copy_of_neighbour(addr, &input)?;
        let cell = self.cell_mut(addr)?;
        let Content::Formula(f) = &mut cell.content else {
            return None;
        };
        copy.value = std::mem::replace(&mut f.value, CellValue::Number(0.));
        let old = std::mem::take(&mut f.deps);
        let (tree, offset) = (copy.tree.clone(), copy.offset);
        let kept = copy.deps.clone();
        cell.content = Content::Copy(Box::new(copy));
        cell.text = Box::default();
        self.unlink(addr, &old);
        // One that keeps what it reads is linked by it.
        if let Some(deps) = kept {
            self.link(addr, &deps);
            return None;
        }
        Some((addr, tree, offset))
    }

    /// Has the formula in `addr`, whose tree `tree` was made from, share
    /// it. What it reads and computes stays as it was.
    fn start_sharing(&mut self, addr: Addr, tree: Arc<SharedTree>) {
        let Some(cell) = self.cell_mut(addr) else {
            return;
        };
        let Content::Formula(f) = &mut cell.content else {
            return;
        };
        let value = std::mem::replace(&mut f.value, CellValue::Number(0.));
        let deps = std::mem::take(&mut f.deps);
        let reads_more = tree.reads_more();
        let copy = Copied {
            tree: tree.clone(),
            offset: (0, 0),
            value,
            // Still linked by what it reads.
            deps: reads_more.then(|| Box::new(deps.clone())),
        };
        debug_assert_eq!(copy.deps(addr.sheet), deps, "a copy reads the same");
        debug_assert_eq!(
            format!("={}", copy.text()),
            &*cell.text,
            "a copy reads the same"
        );
        cell.content = Content::Copy(Box::new(copy));
        cell.text = Box::default();
        if !reads_more {
            // Linked now through its run rather than its references.
            self.unlink(addr, &deps);
            self.join_run(addr, &tree, (0, 0));
        }
    }

    /// Works out again what the formula in `addr` reads, for names or
    /// tables that changed, and links it by that, if it is linked by what
    /// it reads. Returns whether it is.
    pub(super) fn relink_formula(&mut self, addr: Addr) -> bool {
        let Some(f) = self.cell(addr).and_then(|c| c.formula()) else {
            return false;
        };
        let Some(old) = f.linked() else {
            return false;
        };
        let new = self.dependencies(addr.sheet, Some(addr.at), &f.expr());
        if old == new.as_slice() {
            return true;
        }
        let old = old.to_vec();
        self.unlink(addr, &old);
        self.link(addr, &new);
        match self.cell_mut(addr).map(|c| &mut c.content) {
            Some(Content::Formula(f)) => f.deps = new,
            Some(Content::Copy(c)) => c.deps = Some(Box::new(new)),
            _ => {}
        }
        true
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::{Axis, LineEdit, SortKey};

    thread_local! {
        /// Off in the twin book every test compares with, whose formulas
        /// each keep a tree of their own.
        pub(in crate::book) static SHARING: Cell<bool> = const { Cell::new(true) };
    }

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The same edits made to a book whose formulas share trees and to
    /// one whose formulas do not.
    struct Twins {
        shared: Book,
        plain: Book,
    }

    impl Twins {
        fn new() -> Self {
            Self {
                shared: Book::new(),
                plain: Book::new(),
            }
        }

        fn run<T>(&mut self, f: impl Fn(&mut Book) -> T) -> (T, T) {
            let shared = f(&mut self.shared);
            SHARING.set(false);
            let plain = f(&mut self.plain);
            SHARING.set(true);
            (shared, plain)
        }

        /// Undoes on each book what it handed back.
        fn undo<T>(&mut self, (shared, plain): (T, T), f: impl Fn(&mut Book, T)) {
            f(&mut self.shared, shared);
            SHARING.set(false);
            f(&mut self.plain, plain);
            SHARING.set(true);
        }

        fn fill(&mut self, sheet: SheetId, cells: &[(CellRef, String)]) {
            let edits: Vec<(SheetId, CellRef, String)> = cells
                .iter()
                .map(|(at, input)| (sheet, *at, input.clone()))
                .collect();
            self.run(|book| book.apply(&edits));
        }

        /// Both books hold and show the same, and every shared formula
        /// is exactly what parsing its text gives.
        fn check(&self, context: &str) {
            assert_eq!(dump(&self.shared), dump(&self.plain), "{context}");
            for sheet in self.shared.sheet_ids() {
                assert_eq!(
                    self.shared.formulas_reading(sheet),
                    self.plain.formulas_reading(sheet),
                    "{context}: the readers of {sheet:?}"
                );
            }
            // Every cell reads the same formulas, through runs or not.
            for data in &self.shared.sheets {
                for row in 0..40 {
                    for col in 0..30 {
                        let addr = Addr {
                            sheet: data.id,
                            at: CellRef::new(row, col),
                        };
                        assert_eq!(
                            self.shared.dependents_of(addr),
                            self.plain.dependents_of(addr),
                            "{context}: the readers of {}",
                            addr.at
                        );
                    }
                }
            }
            for data in &self.shared.sheets {
                for (at, cell) in data.grid.cells.iter() {
                    let Some(f) = cell.formula() else {
                        continue;
                    };
                    let input = cell.input();
                    let src = input.strip_prefix('=').expect("a formula");
                    let parsed =
                        formula::parse_with(src, &|n| self.shared.worksheet_by_name(n)).unwrap();
                    assert_eq!(*f.expr(), parsed, "{context}: {at} {src}");
                    let deps = self.shared.dependencies(data.id, Some(at), &parsed);
                    assert_eq!(*f.deps(data.id), deps, "{context}: what {at} reads");
                }
            }
            let mut fresh = self.shared.clone();
            fresh.calculate_all();
            assert_eq!(dump(&fresh), dump(&self.shared), "{context}: recalculated");
        }
    }

    /// Every cell of every sheet: its input and what it shows.
    fn dump(book: &Book) -> Vec<String> {
        let mut out = Vec::new();
        for data in &book.sheets {
            out.push(data.name.clone());
            let mut cells: Vec<CellRef> = data.grid.cells.keys().collect();
            cells.sort_unstable();
            for at in cells {
                let shown = book.display(data.id, at);
                out.push(format!("{at} {:?} {shown:?}", book.input(data.id, at)));
            }
        }
        out
    }

    /// How many formulas on `sheet` share a tree.
    fn copies(book: &Book, sheet: SheetId) -> usize {
        book.grid(sheet).map_or(0, |g| {
            g.cells
                .values()
                .filter(|c| matches!(c.content, Content::Copy(_)))
                .count()
        })
    }

    fn formulas(book: &Book, sheet: SheetId) -> usize {
        book.grid(sheet).map_or(0, |g| {
            g.cells.values().filter(|c| c.formula().is_some()).count()
        })
    }

    /// A sheet of numbers in A1:C20, a lookup table in X1:Y5, and two
    /// filled columns: D reads its row, E looks its row up.
    fn sheet_with_filled_columns() -> Twins {
        let mut twins = Twins::new();
        let mut cells = Vec::new();
        for r in 1..=20 {
            cells.push((at(&format!("A{r}")), (r % 7).to_string()));
            cells.push((at(&format!("B{r}")), (r * 3).to_string()));
            cells.push((at(&format!("C{r}")), (r % 4).to_string()));
        }
        for r in 1..=5 {
            cells.push((at(&format!("X{r}")), r.to_string()));
            cells.push((at(&format!("Y{r}")), format!("item {r}")));
        }
        twins.fill(S, &cells);
        let column = |r: u32| {
            [
                (at(&format!("D{r}")), format!("=A{r}*B{r}+C{r}")),
                (
                    at(&format!("E{r}")),
                    format!(r#"=IF(A{r}>0,VLOOKUP(A{r},$X$1:$Y$5,2,FALSE),"")"#),
                ),
            ]
        };
        let filled: Vec<(CellRef, String)> = (1..=20).flat_map(column).collect();
        twins.fill(S, &filled);
        twins
    }

    #[test]
    fn a_filled_column_shares_one_tree() {
        let twins = sheet_with_filled_columns();
        twins.check("filled");
        assert_eq!(copies(&twins.shared, S), 40);
        assert_eq!(copies(&twins.plain, S), 0);
        let tree = |cell: &str| {
            let addr = Addr {
                sheet: S,
                at: at(cell),
            };
            match &twins.shared.cell(addr).unwrap().content {
                Content::Copy(c) => c.tree.clone(),
                _ => panic!("{cell} shares"),
            }
        };
        assert!(Arc::ptr_eq(&tree("D1"), &tree("D20")));
        assert!(Arc::ptr_eq(&tree("E1"), &tree("E20")));
        assert!(!Arc::ptr_eq(&tree("D1"), &tree("E1")));
        assert_eq!(twins.shared.display(S, at("D8")).as_deref(), Some("24"));
        assert_eq!(twins.shared.display(S, at("E3")).as_deref(), Some("item 3"));
    }

    #[test]
    fn lines_inserted_and_deleted_in_and_around_filled_columns() {
        let edits = [
            LineEdit::insert(Axis::Rows, 0, 2),
            LineEdit::insert(Axis::Rows, 5, 1),
            LineEdit::insert(Axis::Rows, 19, 3),
            LineEdit::insert(Axis::Rows, 30, 1),
            LineEdit::delete(Axis::Rows, 0, 1),
            LineEdit::delete(Axis::Rows, 4, 3),
            LineEdit::delete(Axis::Rows, 17, 6),
            LineEdit::insert(Axis::Cols, 0, 1),
            LineEdit::insert(Axis::Cols, 2, 2),
            LineEdit::insert(Axis::Cols, 4, 1),
            LineEdit::delete(Axis::Cols, 1, 1),
            LineEdit::delete(Axis::Cols, 3, 1),
            LineEdit::delete(Axis::Cols, 23, 1),
        ];
        for edit in edits {
            let mut twins = sheet_with_filled_columns();
            let undo = twins.run(|book| book.edit_lines(S, edit).unwrap());
            twins.check(&format!("{edit:?}"));
            // Rewritten formulas share again, deleting a column they read
            // leaves `#REF!`s that still do; only a row pushed away from
            // the rest, with no copy beside it, has a tree of its own.
            let alone = if edit == LineEdit::insert(Axis::Rows, 19, 3) {
                2
            } else {
                0
            };
            assert_eq!(
                copies(&twins.shared, S) + alone,
                formulas(&twins.shared, S),
                "{edit:?} keeps sharing"
            );
            twins.undo(undo, |book, undo| {
                book.undo_lines(undo);
            });
            twins.check(&format!("{edit:?} undone"));
        }
    }

    #[test]
    fn editing_one_copy_leaves_the_others_shared() {
        let mut twins = sheet_with_filled_columns();
        let (before, _) = twins.run(|book| book.apply(&[(S, at("D5"), "=A5-1".to_owned())]));
        twins.check("D5 edited");
        assert_eq!(copies(&twins.shared, S), 39);
        twins.run(|book| book.apply_inputs(&before));
        twins.check("D5 put back");
        assert_eq!(copies(&twins.shared, S), 40);
        // Clearing the first copies, whose formula the tree was made from,
        // changes nothing for the rest.
        twins.run(|book| book.clear_range(S, CellRange::new(at("D1"), at("E2"))));
        twins.check("D1:E2 cleared");
        assert_eq!(copies(&twins.shared, S), 36);
        twins.run(|book| book.set_input(S, at("D2"), "=A2*B2+C2").unwrap());
        twins.check("D2 typed again");
        assert_eq!(copies(&twins.shared, S), 37);
    }

    #[test]
    fn copies_keep_the_text_they_were_given() {
        let mut twins = sheet_with_filled_columns();
        // Typed in lower case and with spaces; its copies are written as
        // the fill handle writes them.
        let cells: Vec<(CellRef, String)> = (1..=6)
            .map(|r| {
                let text = match r {
                    1 => "=a1 * b1 + $c$1".to_owned(),
                    r => format!("=A{r} * B{r} + $C$1"),
                };
                (at(&format!("H{r}")), text)
            })
            .collect();
        twins.fill(S, &cells);
        twins.check("typed");
        assert_eq!(
            twins.shared.input(S, at("H1")).as_deref(),
            Some("=a1 * b1 + $c$1")
        );
        assert_eq!(
            twins.shared.input(S, at("H6")).as_deref(),
            Some("=A6 * B6 + $C$1")
        );
        assert_eq!(copies(&twins.shared, S), 46);
        // Written again from below, the first is no longer the text the
        // tree was made from, so it keeps its own.
        twins.run(|book| book.clear_range(S, CellRange::single(at("H1"))));
        twins.fill(S, &[(at("H1"), "=A1 * B1 + $C$1".to_owned())]);
        twins.check("written again");
        assert_eq!(
            twins.shared.input(S, at("H1")).as_deref(),
            Some("=A1 * B1 + $C$1")
        );
    }

    #[test]
    fn fills_in_every_direction() {
        let mut twins = sheet_with_filled_columns();
        // Upwards, cell by cell from the bottom; across a row; a block.
        let up: Vec<(CellRef, String)> = (1..=20)
            .rev()
            .map(|r| (at(&format!("G{r}")), format!("=SUM($A$1:A{r})")))
            .collect();
        twins.fill(S, &up);
        let across: Vec<(CellRef, String)> = (0..6)
            .map(|c| {
                let col = crate::column_name(c + 7);
                let read = crate::column_name(c);
                (at(&format!("{col}22")), format!("={read}$1+{read}2"))
            })
            .collect();
        twins.fill(S, &across);
        let block: Vec<(CellRef, String)> = (30..34)
            .flat_map(|r| {
                (0..3).map(move |c| {
                    let col = crate::column_name(c);
                    (at(&format!("{col}{r}")), format!("={col}{}*2", r - 29))
                })
            })
            .collect();
        twins.fill(S, &block);
        twins.check("filled");
        assert_eq!(copies(&twins.shared, S), 40 + 20 + 6 + 12);
    }

    #[test]
    fn sorting_filled_rows() {
        let mut twins = sheet_with_filled_columns();
        let keys = [SortKey::ascending(0)];
        let range = CellRange::new(at("A1"), at("E20"));
        let undo = twins.run(|book| book.sort(S, range, &keys).unwrap());
        twins.check("sorted");
        assert_eq!(copies(&twins.shared, S), 40);
        twins.undo(undo, |book, undo| {
            book.undo_sort(undo);
        });
        twins.check("sort undone");
    }

    #[test]
    fn sheets_renamed_removed_and_copied() {
        let mut twins = Twins::new();
        let (other, _) = twins.run(|book| book.add_sheet(Some("Other"), None).unwrap());
        let values: Vec<(CellRef, String)> = (1..=11)
            .map(|r| (at(&format!("A{r}")), r.to_string()))
            .collect();
        twins.fill(other, &values);
        let reads: Vec<(CellRef, String)> = (1..=10)
            .map(|r| (at(&format!("B{r}")), format!("=Other!A{r}*2+A{r}")))
            .collect();
        twins.fill(S, &reads);
        twins.check("reading Other");
        assert_eq!(copies(&twins.shared, S), 10);
        twins.run(|book| book.rename_sheet(other, "Data 2").unwrap());
        twins.check("renamed");
        // Text that names the sheet as it is now still joins the copies.
        twins.fill(S, &[(at("B11"), "='Data 2'!A11*2+A11".to_owned())]);
        twins.check("one more");
        assert_eq!(copies(&twins.shared, S), 11);
        let (copy, _) = twins.run(|book| book.duplicate_sheet(S).unwrap());
        twins.check("copied");
        assert_eq!(copies(&twins.shared, copy), 11);
        // The copy's formulas read the copy.
        twins.fill(copy, &[(at("A3"), "100".to_owned())]);
        twins.check("copy edited");
        assert_eq!(twins.shared.display(copy, at("B3")).as_deref(), Some("106"));
        let removed = twins.run(|book| book.take_sheet(other).unwrap());
        twins.check("removed");
        twins.undo(removed, Book::restore_sheet);
        twins.check("restored");
    }

    #[test]
    fn copies_match_their_twins_through_random_edits() {
        random_edits(0x9e37_79b9_7f4a_7c15);
    }

    #[test]
    #[ignore = "slow: more seeds of the random edits"]
    fn copies_match_their_twins_through_random_edits_of_many_seeds() {
        for seed in 1..=40u64 {
            random_edits(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
        }
    }

    fn random_edits(seed: u64) {
        let mut state = seed;
        let mut next = move |below: u32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % u64::from(below)) as u32
        };
        let mut twins = Twins::new();
        let (other, _) = twins.run(|book| book.add_sheet(Some("Other"), None).unwrap());
        let (third, _) = twins.run(|book| book.add_sheet(Some("Third"), None).unwrap());
        let (rows, cols) = (30u32, 8u32);
        // Numbers on Third, which runs of sheets and names read; a table on
        // the first sheet right of the formulas, which `[@Q1]` reads in the
        // formula's own row; a name and a name relative to the row.
        let numbers: Vec<(CellRef, String)> = (0..rows + 5)
            .flat_map(|r| (0..4).map(move |c| (CellRef::new(r, c), (r * 4 + c).to_string())))
            .collect();
        twins.fill(third, &numbers);
        let mut table = vec![(at("M1"), "Q1".to_owned()), (at("N1"), "Q2".to_owned())];
        for r in 2..=25 {
            table.push((at(&format!("M{r}")), (r * 3).to_string()));
            table.push((at(&format!("N{r}")), (r % 5).to_string()));
        }
        twins.fill(S, &table);
        twins.run(|book| {
            let columns = ["Q1", "Q2"]
                .map(|name| crate::TableColumn {
                    name: name.to_owned(),
                    ..Default::default()
                })
                .to_vec();
            let range = CellRange::new(at("M1"), at("N25"));
            book.add_table(crate::Table::new(S, "Sales", range, columns))
                .unwrap();
            book.define_name("Rate", None, "=Third!$A$2").unwrap();
            book.define_name("Here", None, "=Third!$B1").unwrap();
        });
        let mut undo = None;
        for step in 0..600 {
            let sheet = if next(4) == 0 { other } else { S };
            match next(14) {
                0..=5 => {
                    // A formula filled down or across from a random cell;
                    // formulas read only columns to their left, so there
                    // are no cycles.
                    let start = CellRef::new(next(rows), 1 + next(cols - 1));
                    let left = crate::column_name(next(start.col));
                    let dollar = |n: u32| if n == 0 { "$" } else { "" };
                    let row = next(rows) + 1;
                    let src = match next(12) {
                        0 => format!("{left}{row}*2"),
                        1 => format!(
                            "SUM({}{left}{}{row}:{left}{})",
                            dollar(next(3)),
                            dollar(next(3)),
                            row + 2
                        ),
                        2 => format!("{left}{row}+Other!A{}", next(rows) + 1),
                        3 => format!("COUNT({left}:{left})+{left}{row}"),
                        // Names, defined and bound by LET and LAMBDA.
                        4 => format!("{left}{row}*Rate+Here"),
                        5 => format!("LET(x,{left}{row},y,{left}$1,x*x+y)"),
                        6 => format!("LAMBDA(v,[w],v+{left}{row})({left}{})", row + 1),
                        7 => format!("MAP({left}{row}:{left}{},LAMBDA(v,v*Rate))", row + 1),
                        // A table's row and column, and a run of sheets.
                        8 => format!("Sales[@Q1]+{left}{row}"),
                        9 => format!("SUM(Sales[Q2])-Sales[[#This Row],[Q2]]*{left}{row}"),
                        10 => format!("SUM(Other:Third!{left}{row}:{left}{})", row + 1),
                        _ => format!("IF({left}{row}>3,{left}{row},-{left}{row})"),
                    };
                    let down = next(2) == 0;
                    let len = 1 + next(8);
                    let cells: Vec<(CellRef, String)> = (0..len)
                        .filter_map(|i| {
                            let (dr, dc) = if down { (i, 0) } else { (0, i) };
                            let to = CellRef::new(start.row + dr, start.col + dc);
                            let text = formula::shift_references(&src, dr.into(), dc.into());
                            (to.col < cols + 3).then(|| (to, format!("={text}")))
                        })
                        .collect();
                    twins.fill(sheet, &cells);
                    undo = None;
                }
                6 => {
                    let at = CellRef::new(next(rows), next(cols));
                    let input = next(100).to_string();
                    twins.fill(sheet, &[(at, input)]);
                    undo = None;
                }
                7 => {
                    let range = CellRange::new(
                        CellRef::new(next(rows), next(cols)),
                        CellRef::new(next(rows), next(cols)),
                    );
                    twins.run(|book| book.clear_range(sheet, range));
                    undo = None;
                }
                8..=10 => {
                    let axis = if next(3) == 0 { Axis::Cols } else { Axis::Rows };
                    let start = next(if axis == Axis::Rows { rows } else { cols });
                    let count = 1 + next(3);
                    let edit = if next(2) == 0 {
                        LineEdit::insert(axis, start, count)
                    } else {
                        LineEdit::delete(axis, start, count)
                    };
                    let (a, b) = twins.run(|book| book.edit_lines(sheet, edit).ok());
                    undo = a.zip(b);
                }
                11 => {
                    // What names, tables and runs of sheets read changes.
                    let at = CellRef::new(next(rows), next(4));
                    let input = next(100).to_string();
                    twins.fill(third, &[(at, input)]);
                    let at = CellRef::new(1 + next(20), 12 + next(2));
                    let input = next(100).to_string();
                    twins.fill(S, &[(at, input)]);
                    undo = None;
                }
                12 => {
                    let to = format!("=Third!$A${}", 1 + next(rows));
                    twins.run(|book| book.define_name("Rate", None, &to).unwrap());
                    undo = None;
                }
                _ => {
                    if let Some(u) = undo.take() {
                        twins.undo(u, |book, u| {
                            book.undo_lines(u);
                        });
                    }
                }
            }
            if step % 5 == 0 {
                twins.check(&format!("step {step}"));
            }
        }
        twins.check("at the end");
        assert!(copies(&twins.shared, S) > 0);
        // Some of them read through names, tables or runs of sheets.
        let reading_more = twins.shared.grid(S).map_or(0, |g| {
            g.cells
                .values()
                .filter(|c| matches!(&c.content, Content::Copy(c) if c.deps.is_some()))
                .count()
        });
        assert!(reading_more > 0);
    }
}
