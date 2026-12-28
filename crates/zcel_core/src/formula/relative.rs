//! Formulas read relative to a cell other than the one they were written
//! for, as those of conditional formats and of computed criteria are.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    CellSource, Expr, Room, evaluate_cell, parse_with, shift_references, shift_references_wrapping,
    within,
};
use crate::{CellError, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId};

/// A formula written for one cell (the first a rule covers, or a list's
/// first record), read for any other.
#[derive(Debug)]
pub(crate) struct RelativeFormula {
    text: String,
    anchor: CellRef,
    /// The formula at the anchor; `None` when it does not parse.
    base: Option<Expr>,
    /// The formula one row down and one column right, to tell relative
    /// references (which moved) from absolute ones.
    probe: Option<Expr>,
    /// Steps left for all the cells it is read for, which may be many.
    left: AtomicU64,
}

/// The steps a formula may take over all the cells it is read for, each
/// about a nanosecond, and those it may take for a cell once they are gone.
const STEPS: u64 = 1 << 33;
const STEPS_FOR_A_CELL: u64 = 1 << 24;

impl RelativeFormula {
    pub(crate) fn new(book: &dyn CellSource, text: &str, anchor: CellRef) -> Self {
        let parse = |src: &str| parse_with(src, &|name| book.sheet_by_name(name)).ok();
        // A reference that goes round the sheet's edge does not line up
        // with itself one cell on.
        let probe = shift_references(text, 1, 1);
        let lines_up = probe == shift_references_wrapping(text, 1, 1);
        Self {
            text: text.to_owned(),
            anchor,
            base: parse(text),
            probe: lines_up.then(|| parse(&probe)).flatten(),
            left: AtomicU64::new(STEPS),
        }
    }

    /// The formula as it reads for the cell at `at`.
    fn at(&self, book: &dyn CellSource, at: CellRef) -> Option<Cow<'_, Expr>> {
        let base = self.base.as_ref()?;
        let dr = i64::from(at.row) - i64::from(self.anchor.row);
        let dc = i64::from(at.col) - i64::from(self.anchor.col);
        if (dr, dc) == (0, 0) {
            return Some(Cow::Borrowed(base));
        }
        if let Some(e) = self
            .probe
            .as_ref()
            .and_then(|probe| relocate(base, probe, dr, dc, None))
        {
            return Some(Cow::Owned(e));
        }
        let text = shift_references_wrapping(&self.text, dr, dc);
        parse_with(&text, &|name| book.sheet_by_name(name))
            .ok()
            .map(Cow::Owned)
    }

    /// The formula as a list's criteria read it for the record whose first
    /// cell is `at`: a reference whose row moves with the record sees only
    /// the list's `records`, and is `#REF!` outside them. The others are
    /// left to the sheet the formula is evaluated on.
    pub(crate) fn for_record(
        &self,
        cells: &dyn CellSource,
        at: CellRef,
        records: (SheetId, CellRange),
    ) -> Option<Cow<'_, Expr>> {
        let (base, probe) = (self.base.as_ref()?, self.probe.as_ref());
        let dr = i64::from(at.row) - i64::from(self.anchor.row);
        let dc = i64::from(at.col) - i64::from(self.anchor.col);
        match probe.and_then(|probe| relocate(base, probe, dr, dc, Some(records))) {
            Some(e) => Some(Cow::Owned(e)),
            None => self.at(cells, at),
        }
    }

    /// The formula's result for the cell at `at`, which ROW() and COLUMN()
    /// without arguments give the place of.
    pub(crate) fn value(
        &self,
        book: &dyn CellSource,
        sheet: SheetId,
        at: CellRef,
    ) -> Option<CellValue> {
        let expr = self.at(book, at)?;
        let left = self.left.load(Ordering::Relaxed);
        let room = Room {
            steps: (left / 4).max(STEPS_FOR_A_CELL),
            bytes: Room::BYTES,
        };
        let (result, spent) = within(room, || evaluate_cell(&expr, book, sheet, at));
        let left = left.saturating_sub(spent.steps);
        self.left.store(left, Ordering::Relaxed);
        Some(result.value)
    }
}

/// `base` moved by `(dr, dc)`, moving the parts of references that differ
/// between `base` and `probe` (the relative ones). `None` when the two do
/// not line up, such as when the probe pushed a reference off the sheet.
/// With `records`, references whose rows move are to its sheet, and see
/// only the cells in it.
fn relocate(
    base: &Expr,
    probe: &Expr,
    dr: i64,
    dc: i64,
    records: Option<(SheetId, CellRange)>,
) -> Option<Expr> {
    // References past the sheet's edge go round it, as in Excel.
    let moved = |a: CellRef, b: CellRef| -> CellRef {
        let shift = |v: u32, p: u32, d: i64, max: u32| {
            let v = i64::from(v) + if p != v { d } else { 0 };
            v.rem_euclid(i64::from(max)) as u32
        };
        CellRef::new(
            shift(a.row, b.row, dr, MAX_ROWS),
            shift(a.col, b.col, dc, MAX_COLS),
        )
    };
    let range =
        |a: &CellRange, b: &CellRange| CellRange::new(moved(a.start, b.start), moved(a.end, b.end));
    let gone = Expr::Error(CellError::Ref);
    Some(match (base, probe) {
        (Expr::Ref(a), Expr::Ref(b)) => match (moved(*a, *b), records) {
            (at, Some((sheet, records))) if a.row != b.row => {
                if records.contains(at) {
                    Expr::SheetRef(sheet, CellRange::single(at))
                } else {
                    gone
                }
            }
            (at, _) => Expr::Ref(at),
        },
        (Expr::Range(a), Expr::Range(b)) => match (range(a, b), records) {
            (cells, Some((sheet, records)))
                if (a.start.row, a.end.row) != (b.start.row, b.end.row) =>
            {
                cells
                    .intersection(&records)
                    .map_or(gone, |cells| Expr::SheetRef(sheet, cells))
            }
            (cells, _) => Expr::Range(cells),
        },
        (Expr::SheetRef(s, a), Expr::SheetRef(t, b)) if s == t => Expr::SheetRef(*s, range(a, b)),
        (Expr::SheetSpan(s, t, a), Expr::SheetSpan(s2, t2, b)) if s == s2 && t == t2 => {
            Expr::SheetSpan(*s, *t, range(a, b))
        }
        (Expr::Spill(s, a), Expr::Spill(t, b)) if s == t => Expr::Spill(*s, moved(*a, *b)),
        (Expr::Intersect(l, r), Expr::Intersect(l2, r2)) => Expr::Intersect(
            Box::new(relocate(l, l2, dr, dc, records)?),
            Box::new(relocate(r, r2, dr, dc, records)?),
        ),
        (Expr::RangeOf(l, r), Expr::RangeOf(l2, r2)) => Expr::RangeOf(
            Box::new(relocate(l, l2, dr, dc, records)?),
            Box::new(relocate(r, r2, dr, dc, records)?),
        ),
        (Expr::Union(parts), Expr::Union(parts2)) if parts.len() == parts2.len() => {
            let parts = parts
                .iter()
                .zip(parts2)
                .map(|(a, b)| relocate(a, b, dr, dc, records))
                .collect::<Option<Vec<_>>>()?;
            Expr::Union(parts.into())
        }
        (Expr::Unary(op, e), Expr::Unary(op2, f)) if op == op2 => {
            Expr::Unary(*op, Box::new(relocate(e, f, dr, dc, records)?))
        }
        (Expr::Binary(op, l, r), Expr::Binary(op2, l2, r2)) if op == op2 => Expr::Binary(
            *op,
            Box::new(relocate(l, l2, dr, dc, records)?),
            Box::new(relocate(r, r2, dr, dc, records)?),
        ),
        (Expr::Call(name, args), Expr::Call(name2, args2))
            if name == name2 && args.len() == args2.len() =>
        {
            let args = args
                .iter()
                .zip(args2)
                .map(|(a, b)| relocate(a, b, dr, dc, records))
                .collect::<Option<Vec<_>>>()?;
            Expr::Call(*name, args.into())
        }
        (Expr::Apply(callee, args), Expr::Apply(callee2, args2)) if args.len() == args2.len() => {
            let args = args
                .iter()
                .zip(args2)
                .map(|(a, b)| relocate(a, b, dr, dc, records))
                .collect::<Option<Vec<_>>>()?;
            Expr::Apply(Box::new(relocate(callee, callee2, dr, dc, records)?), args)
        }
        (
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Error(_)
            | Expr::Name(_)
            | Expr::SheetName(..)
            | Expr::Array(_)
            | Expr::Optional(_)
            | Expr::External(_)
            | Expr::ExternalName(_)
            | Expr::Structured(_)
            | Expr::Empty,
            _,
        ) if base == probe => base.clone(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Book;

    #[test]
    fn moved_formulas_match_shifted_text() {
        let book = Book::new();
        let anchor = CellRef::new(1, 1);
        for text in [
            "$B2>100",
            "A1+B$1*$C$3",
            "SUM(A1:B2, $A$1:A1)>AVERAGE(B$1:B9)",
            "IF(ISTEXT(A1), -A1%, \"x\"&A1)",
            "Sheet1!A1=B1",
            "Limit<A1",
        ] {
            let f = RelativeFormula::new(&book, text, anchor);
            for (dr, dc) in [(0, 0), (1, 0), (0, 3), (7, 2)] {
                let to = CellRef::new(anchor.row + dr, anchor.col + dc);
                let want = crate::formula::parse_with(
                    &crate::formula::shift_references(text, i64::from(dr), i64::from(dc)),
                    &|name| book.sheet_by_name(name),
                )
                .unwrap();
                assert_eq!(*f.at(&book, to).unwrap(), want, "{text} at {to}");
            }
        }
        // References past the sheet's edge go round it, moved in the tree
        // or in the text.
        let f = RelativeFormula::new(&book, "A1>XFD1", CellRef::new(0, 0));
        let g = RelativeFormula::new(&book, "B1>A1", CellRef::new(0, 1));
        for at in ["A1", "B1", "C7", "XFD1048576"] {
            let at: CellRef = at.parse().unwrap();
            assert_eq!(f.at(&book, at), g.at(&book, at), "{at}");
        }
        let a1 = g.at(&book, CellRef::new(0, 0)).unwrap().into_owned();
        assert_eq!(a1, parse_with("A1>XFD1", &|_| None).unwrap());
    }
}
