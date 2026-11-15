//! One tree for formulas that are copies of one another, as a filled
//! column holds: the first formula's tree, and which parts of its
//! references move when it is copied. The tree of a copy `(rows, cols)`
//! away is that tree with the moving parts moved, so the copies need no
//! tree of their own.

use super::parse::{parse_with, shift_references_checked};
use super::{Expr, SheetLookup};
use crate::{CellRange, CellRef, MAX_COLS, MAX_ROWS, SheetId};

/// A formula's text and tree, with what moves in them when it is copied.
#[derive(Debug, Clone)]
pub struct SharedTree {
    /// The formula's text, without its `=`.
    text: Box<str>,
    expr: Expr,
    /// For each row and column number in the tree's references, in the
    /// order [`visit`] meets them, whether a copy moves it (it was written
    /// without `$`).
    moves: Box<[bool]>,
    /// What the formula reads, as [`Expr::references`] finds it, with
    /// what moves.
    reads: Box<[Read]>,
}

/// A cell or range a shared formula reads, and which of its numbers move
/// in a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Read {
    /// The sheet a qualified reference names (`None`: the formula's own).
    pub sheet: Option<SheetId>,
    /// What the formula itself reads.
    pub range: CellRange,
    /// Whether a copy moves the first row, first column, last row and
    /// last column.
    pub moves: [bool; 4],
}

impl Read {
    /// What the copy `(rows, cols)` away reads, or `None` off the sheet.
    pub fn at(&self, rows: i64, cols: i64) -> Option<CellRange> {
        let line = |v: u32, moves: bool, d: i64, max: u32| {
            let v = i64::from(v) + if moves { d } else { 0 };
            u32::try_from(v).ok().filter(|v| *v < max)
        };
        let [r0, c0, r1, c1] = self.moves;
        let (start, end) = (self.range.start, self.range.end);
        Some(CellRange::new(
            CellRef::new(
                line(start.row, r0, rows, MAX_ROWS)?,
                line(start.col, c0, cols, MAX_COLS)?,
            ),
            CellRef::new(
                line(end.row, r1, rows, MAX_ROWS)?,
                line(end.col, c1, cols, MAX_COLS)?,
            ),
        ))
    }
}

impl SharedTree {
    /// The tree of formula text (without its `=`), ready to be shared by
    /// its copies, or `None` when it cannot be. Only formulas whose
    /// references are plain cells and ranges are shared: what defined
    /// names, structured references and runs of sheets read depends on
    /// more than the formula's text.
    ///
    /// Which parts move is learnt by parsing a copy one row and column
    /// away (or back, for a reference at the sheet's far edge) and
    /// comparing; the copy's tree must then be exactly this one with
    /// those parts moved.
    pub fn new(src: &str, sheets: SheetLookup<'_>) -> Option<Self> {
        let expr = parse_with(src, sheets).ok()?;
        let mut structured = false;
        expr.for_each_structured(&mut |_| structured = true);
        if structured || expr.uses_names() || !expr.sheet_spans().is_empty() {
            return None;
        }
        let here = coordinates(&expr);
        for step in [1i64, -1] {
            let Some(text) = shift_references_checked(src, step, step) else {
                continue;
            };
            let Ok(copy) = parse_with(&text, sheets) else {
                continue;
            };
            let there = coordinates(&copy);
            if there.len() != here.len() {
                continue;
            }
            let moves: Option<Box<[bool]>> = here
                .iter()
                .zip(&there)
                .map(|(a, b)| match i64::from(*b) - i64::from(*a) {
                    0 => Some(false),
                    d if d == step => Some(true),
                    _ => None,
                })
                .collect();
            let Some(moves) = moves else {
                continue;
            };
            let mut reads = Vec::new();
            collect_reads(&expr, &moves, &mut 0, true, &mut reads);
            let tree = Self {
                text: src.into(),
                expr: expr.clone(),
                moves,
                reads: reads.into(),
            };
            if tree.at(step, step).as_ref() == Some(&copy) {
                return Some(tree);
            }
        }
        None
    }

    /// The formula's own text, without its `=`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text of the copy `(rows, cols)` away: what copying the formula
    /// there writes (see [`super::shift_references`]), the formula's own
    /// text as it was for no move at all. `None` when a reference would
    /// leave the sheet.
    pub fn text_at(&self, rows: i64, cols: i64) -> Option<std::borrow::Cow<'_, str>> {
        if (rows, cols) == (0, 0) {
            return Some(std::borrow::Cow::Borrowed(&self.text));
        }
        shift_references_checked(&self.text, rows, cols).map(std::borrow::Cow::Owned)
    }

    /// The same tree for the formula's text written anew, as renaming a
    /// sheet it names writes it; what it reads is unchanged.
    pub fn with_text(&self, text: &str) -> Self {
        Self {
            text: text.into(),
            ..self.clone()
        }
    }

    /// The tree of the formula itself.
    pub fn expr(&self) -> &Expr {
        &self.expr
    }

    /// What the formula reads, and what of it moves in a copy.
    pub fn reads(&self) -> &[Read] {
        &self.reads
    }

    /// What the copy `(rows, cols)` away reads, as [`Expr::references`]
    /// of its tree would have it, without making the tree. `None` when
    /// a reference would leave the sheet.
    pub fn references_at(&self, rows: i64, cols: i64) -> Option<Vec<(Option<SheetId>, CellRange)>> {
        let mut out = self
            .reads
            .iter()
            .map(|r| Some((r.sheet, r.at(rows, cols)?)))
            .collect::<Option<Vec<_>>>()?;
        out.sort_by_key(|(s, r)| (*s, r.start, r.end));
        out.dedup();
        Some(out)
    }

    /// The tree of the copy `(rows, cols)` away, or `None` when one of
    /// its references would leave the sheet.
    pub fn at(&self, rows: i64, cols: i64) -> Option<Expr> {
        let mut expr = self.expr.clone();
        let mut i = 0;
        let mut inside = true;
        visit(&mut expr, &mut |v, is_row| {
            if self.moves[i] {
                let (d, max) = if is_row {
                    (rows, MAX_ROWS)
                } else {
                    (cols, MAX_COLS)
                };
                match u32::try_from(i64::from(*v) + d) {
                    Ok(moved) if moved < max => *v = moved,
                    _ => inside = false,
                }
            }
            i += 1;
        });
        debug_assert_eq!(i, self.moves.len(), "the same tree is visited");
        inside.then_some(expr)
    }
}

/// Whether formula text `copy` (without `=`) could be `src` copied
/// elsewhere: a cheap test that never says no to a true copy, since a
/// copy only changes the letters and digits of references. Lets the
/// exact test, [`shift_references_checked`], run only when it might pass.
pub fn may_be_copy(src: &str, copy: &str) -> bool {
    let shape = |s: &str| {
        s.bytes()
            .filter(|b| !b.is_ascii_alphanumeric())
            .collect::<Vec<u8>>()
    };
    shape(src) == shape(copy)
}

/// The row and column numbers in the tree's references, in visiting order.
fn coordinates(expr: &Expr) -> Vec<u32> {
    let mut expr = expr.clone();
    let mut out = Vec::new();
    visit(&mut expr, &mut |v, _| out.push(*v));
    out
}

/// Adds the references of the tree `Expr::references` finds, `moves`
/// being indexed as [`visit`] meets the numbers (`next` counting them).
/// Array constants are visited but read nothing, as there.
fn collect_reads(expr: &Expr, moves: &[bool], next: &mut usize, reads: bool, out: &mut Vec<Read>) {
    // A reference's numbers, and the sheets it is read on.
    let mut add = |range: CellRange, single: bool, sheets: &[Option<SheetId>]| {
        let i = *next;
        let m = |k: usize| moves.get(i + k).copied().unwrap_or(false);
        let flags = if single {
            [m(0), m(1), m(0), m(1)]
        } else {
            [m(0), m(1), m(2), m(3)]
        };
        *next += if single { 2 } else { 4 };
        if reads {
            out.extend(sheets.iter().map(|&sheet| Read {
                sheet,
                range,
                moves: flags,
            }));
        }
    };
    match expr {
        Expr::Ref(at) => add(CellRange::single(*at), true, &[None]),
        Expr::Spill(sheet, at) => add(CellRange::single(*at), true, &[*sheet]),
        Expr::Range(r) => add(*r, false, &[None]),
        Expr::SheetRef(sheet, r) => add(*r, false, &[Some(*sheet)]),
        Expr::SheetSpan(a, b, r) => add(*r, false, &[Some(*a), Some(*b)]),
        // What other books hold is read from their cached values.
        Expr::External(e) => add(e.range, false, &[]),
        Expr::Unary(_, e) => collect_reads(e, moves, next, reads, out),
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            collect_reads(l, moves, next, reads, out);
            collect_reads(r, moves, next, reads, out);
        }
        Expr::Call(_, args) | Expr::Union(args) => {
            for a in args.iter() {
                collect_reads(a, moves, next, reads, out);
            }
        }
        Expr::Apply(callee, args) => {
            collect_reads(callee, moves, next, reads, out);
            for a in args {
                collect_reads(a, moves, next, reads, out);
            }
        }
        Expr::Array(rows) => {
            for e in rows.iter().flatten() {
                collect_reads(e, moves, next, false, out);
            }
        }
        Expr::Number(_)
        | Expr::Text(_)
        | Expr::Bool(_)
        | Expr::Error(_)
        | Expr::SheetName(..)
        | Expr::Name(_)
        | Expr::Empty
        | Expr::Optional(_)
        | Expr::Structured(_) => {}
    }
}

/// Calls `f` with every row (`true`) and column number of every reference
/// in the tree, in one fixed order, letting it change them. A range is put
/// back in order (top left to bottom right) after its numbers change, as
/// the parser orders one.
fn visit(expr: &mut Expr, f: &mut dyn FnMut(&mut u32, bool)) {
    fn cell(at: &mut CellRef, f: &mut dyn FnMut(&mut u32, bool)) {
        f(&mut at.row, true);
        f(&mut at.col, false);
    }
    fn range(r: &mut CellRange, f: &mut dyn FnMut(&mut u32, bool)) {
        cell(&mut r.start, f);
        cell(&mut r.end, f);
        *r = CellRange::new(r.start, r.end);
    }
    match expr {
        Expr::Ref(at) | Expr::Spill(_, at) => cell(at, f),
        Expr::Range(r) | Expr::SheetRef(_, r) | Expr::SheetSpan(_, _, r) => range(r, f),
        Expr::External(e) => range(&mut e.range, f),
        Expr::Unary(_, e) => visit(e, f),
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            visit(l, f);
            visit(r, f);
        }
        Expr::Call(_, args) | Expr::Union(args) => {
            args.iter_mut().for_each(|a| visit(a, f));
        }
        Expr::Apply(callee, args) => {
            visit(callee, f);
            args.iter_mut().for_each(|a| visit(a, f));
        }
        Expr::Array(rows) => rows.iter_mut().flatten().for_each(|e| visit(e, f)),
        Expr::Number(_)
        | Expr::Text(_)
        | Expr::Bool(_)
        | Expr::Error(_)
        | Expr::SheetName(..)
        | Expr::Name(_)
        | Expr::Empty
        | Expr::Optional(_)
        | Expr::Structured(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SheetId;
    use crate::formula::{parse, shift_references};

    fn sheets(name: &str) -> Option<SheetId> {
        match name.to_ascii_lowercase().as_str() {
            "other" => Some(SheetId(7)),
            "third" => Some(SheetId(8)),
            _ => None,
        }
    }

    /// The shared tree moved by `(rows, cols)` is the tree of the text
    /// the fill handle writes there, for every offset tried.
    fn check(src: &str) {
        let tree = SharedTree::new(src, &sheets).unwrap_or_else(|| panic!("shares {src}"));
        for (rows, cols) in [
            (0, 0),
            (1, 0),
            (0, 1),
            (5, 3),
            (40, 0),
            (2, 700),
            (99_999, 0),
        ] {
            let text = shift_references_checked(src, rows, cols).expect("stays on the sheet");
            assert_eq!(text, shift_references(src, rows, cols), "{src}");
            let want = parse_with(&text, &sheets).unwrap();
            assert_eq!(
                tree.references_at(rows, cols),
                Some(want.references()),
                "what {src} moved {rows},{cols} reads"
            );
            assert_eq!(tree.at(rows, cols), Some(want), "{src} moved {rows},{cols}");
        }
    }

    #[test]
    fn a_copy_of_the_tree_is_the_tree_of_the_copy() {
        for src in [
            "A1*B1+C1",
            "SUM(A1:D1)",
            r#"IF(A1>0,VLOOKUP(A1,$X$1:$Y$100,2,FALSE),"")"#,
            "$A1+A$1+$A$1",
            "SUM($A$5:A1)",
            "SUM(A1:$A$5)",
            "SUM(A:A)+SUM($B:C)+SUM(3:3)+SUM($4:$4)",
            "Other!B2*2+'Other'!$C$3",
            "A1#",
            "SUM((A1:A3,C1:C3))",
            "SUM(A1:B5 B3:C9)",
            "A1:INDEX(B1:B9,3)",
            "ROW()+COLUMN(B7)",
            r#""A1"&B1"#,
            "{1,2;3,4}*A1",
        ] {
            check(src);
        }
    }

    #[test]
    fn what_is_not_shared() {
        // Names, tables and runs of sheets read more than the text says.
        assert!(SharedTree::new("Total*2", &sheets).is_none());
        assert!(SharedTree::new("LET(x,A1,x+1)", &sheets).is_none());
        assert!(SharedTree::new("LAMBDA(x,x+1)(A1)", &sheets).is_none());
        assert!(SharedTree::new("Sales[Q1]", &sheets).is_none());
        assert!(SharedTree::new("SUM(Other:Third!A1)", &sheets).is_none());
        assert!(SharedTree::new("A1+", &sheets).is_none());
    }

    #[test]
    fn references_at_the_edges() {
        // At the last row a copy one row down leaves the sheet; what moves
        // is learnt from a copy one row up instead.
        let tree = SharedTree::new("B1048576+C2", &sheets).expect("learnt going back");
        assert_eq!(tree.at(-1, 0), Some(parse("B1048575+C1").unwrap()));
        assert_eq!(tree.at(1, 0), None);
        assert_eq!(tree.at(-2, 0), None);
    }

    #[test]
    fn copies_look_alike() {
        assert!(may_be_copy("A1*B1+C1", "A2*B2+C2"));
        assert!(may_be_copy("SUM(A9:D9)", "SUM(AA10:AD10)"));
        assert!(!may_be_copy("A1*B1+C1", "A2*B2-C2"));
        assert!(!may_be_copy("SUM(A1)", "SUM($A1)"));
    }
}
