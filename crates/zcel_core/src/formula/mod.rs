//! Formulas: parsing, evaluation and reference extraction.

mod editing;
mod eval;
mod functions;
mod legacy;
mod parse;

pub use editing::{
    CallContext, RefSpan, call_context, function_names, name_prefix_at, reference_spans, signature,
    toggle_absolute,
};

pub use legacy::{NameIsMany, with_implicit_intersections};

pub(crate) use eval::wildcard_span;
pub use eval::{CellSource, Evaluation, Spilled, evaluate, evaluate_cell};
pub(crate) use parse::looks_like_reference;
pub use parse::{
    FormulaError, SheetLookup, adjust_references, canonical, eta_to_file, has_relative_references,
    implicit_from_file, implicit_to_file, move_references, optional_params_from_file,
    params_to_file, parse, parse_spanned, parse_with, quote_sheet_name, rename_sheet_references,
    shift_references, shift_references_wrapping, spill_refs_from_file, spill_refs_to_file,
};

use crate::{CellError, CellRange, CellRef, SheetId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Plus,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl BinaryOp {
    fn from_symbol(op: &str) -> Self {
        match op {
            "+" => Self::Add,
            "-" => Self::Sub,
            "*" => Self::Mul,
            "/" => Self::Div,
            "^" => Self::Pow,
            "&" => Self::Concat,
            "=" => Self::Eq,
            "<>" => Self::Ne,
            "<" => Self::Lt,
            ">" => Self::Gt,
            "<=" => Self::Le,
            ">=" => Self::Ge,
            _ => unreachable!("tokenizer only produces known operators: {op}"),
        }
    }
}

/// A parsed formula.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(CellError),
    Ref(CellRef),
    Range(CellRange),
    /// A cell or range on a named sheet, as in `Sheet2!A1:B3`.
    SheetRef(SheetId, CellRange),
    /// The same cells on every sheet from one to another in tab order, as
    /// in `Sheet1:Sheet3!A1`.
    SheetSpan(SheetId, SheetId, CellRange),
    /// A defined name looked up on a named sheet, `Sheet1!Total`: the
    /// sheet's own name, or else the book's.
    SheetName(SheetId, String),
    /// References joined with `,` inside parentheses, `(A1:B2,D4)`: a
    /// reference to several areas at once.
    Union(Vec<Expr>),
    /// The cells two references share, written with a space between them,
    /// `A1:B5 B3:C9`; `#NULL!` when there are none.
    Intersect(Box<Expr>, Box<Expr>),
    /// A range between two references that are computed, as in
    /// `A1:INDEX(B1:B9, 3)`.
    RangeOf(Box<Expr>, Box<Expr>),
    /// The cells a formula spills into, `A1#`, on the formula's own sheet
    /// (`None`) or a named one.
    Spill(Option<SheetId>, CellRef),
    /// An array constant, `{1,2;3,4}`, row by row.
    Array(Vec<Vec<Expr>>),
    /// An identifier that is not a function, reference or boolean.
    Name(String),
    /// An omitted function argument, as in `IF(A1,,1)`.
    Empty,
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// A function call; the name is upper-cased.
    Call(String, Vec<Expr>),
    /// A call of the function an expression computes: a LAMBDA written in
    /// place, `LAMBDA(x, x+1)(2)`, or the result of another call.
    Apply(Box<Expr>, Vec<Expr>),
    /// An optional LAMBDA parameter, `[y]`, in a LAMBDA's parameter list.
    Optional(String),
}

impl Expr {
    /// Every cell and range this formula reads, single cells as 1x1 ranges,
    /// with the sheet for qualified references (`None`: the formula's own).
    pub fn references(&self) -> Vec<(Option<SheetId>, CellRange)> {
        let mut out = Vec::new();
        self.collect_references(&mut out);
        out.sort_by_key(|(s, r)| (*s, r.start, r.end));
        out.dedup();
        out
    }

    /// Calls `f` with every defined name the formula uses, in order and
    /// with repeats, and the sheet it is qualified with (`None`: looked
    /// up from the formula's own sheet).
    pub fn for_each_name<'a>(&'a self, f: &mut dyn FnMut(Option<SheetId>, &'a str)) {
        match self {
            Self::Name(name) => f(None, name),
            Self::SheetName(sheet, name) => f(Some(*sheet), name),
            Self::Unary(_, e) => e.for_each_name(f),
            Self::Binary(_, l, r) | Self::Intersect(l, r) | Self::RangeOf(l, r) => {
                l.for_each_name(f);
                r.for_each_name(f);
            }
            // A call of something that is not a function is a call of a
            // name (a LAMBDA defined as one) or of a LET or LAMBDA local.
            Self::Call(name, args) => {
                if !functions::is_function(name) {
                    f(None, name);
                }
                args.iter().for_each(|a| a.for_each_name(f));
            }
            Self::Union(args) => {
                args.iter().for_each(|a| a.for_each_name(f));
            }
            Self::Apply(callee, args) => {
                callee.for_each_name(f);
                args.iter().for_each(|a| a.for_each_name(f));
            }
            Self::Optional(_)
            | Self::Number(_)
            | Self::Text(_)
            | Self::Bool(_)
            | Self::Error(_)
            | Self::Ref(_)
            | Self::Range(_)
            | Self::SheetRef(..)
            | Self::SheetSpan(..)
            | Self::Spill(..)
            | Self::Array(_)
            | Self::Empty => {}
        }
    }

    /// Whether the formula uses any defined name.
    pub fn uses_names(&self) -> bool {
        let mut any = false;
        self.for_each_name(&mut |_, _| any = true);
        any
    }

    /// Every run of sheets the formula reads across, `Sheet1:Sheet3!A1`,
    /// whose sheets in between only the book knows.
    pub fn sheet_spans(&self) -> Vec<(SheetId, SheetId, CellRange)> {
        let mut out = Vec::new();
        self.collect_spans(&mut out);
        out
    }

    fn collect_spans(&self, out: &mut Vec<(SheetId, SheetId, CellRange)>) {
        match self {
            Self::SheetSpan(a, b, r) => out.push((*a, *b, *r)),
            Self::Unary(_, e) => e.collect_spans(out),
            Self::Binary(_, l, r) | Self::Intersect(l, r) | Self::RangeOf(l, r) => {
                l.collect_spans(out);
                r.collect_spans(out);
            }
            Self::Call(_, args) | Self::Union(args) => {
                args.iter().for_each(|a| a.collect_spans(out));
            }
            Self::Apply(callee, args) => {
                callee.collect_spans(out);
                args.iter().for_each(|a| a.collect_spans(out));
            }
            _ => {}
        }
    }

    fn collect_references(&self, out: &mut Vec<(Option<SheetId>, CellRange)>) {
        match self {
            Self::Ref(at) => out.push((None, CellRange::single(*at))),
            Self::Range(r) => out.push((None, *r)),
            Self::SheetRef(sheet, r) => out.push((Some(*sheet), *r)),
            // The sheets in between are added by whoever knows their order.
            Self::SheetSpan(a, b, r) => {
                out.push((Some(*a), *r));
                out.push((Some(*b), *r));
            }
            // The spilled cells themselves depend on the formula there.
            Self::Spill(sheet, at) => out.push((*sheet, CellRange::single(*at))),
            Self::Unary(_, e) => e.collect_references(out),
            Self::Binary(_, l, r) | Self::Intersect(l, r) | Self::RangeOf(l, r) => {
                l.collect_references(out);
                r.collect_references(out);
            }
            Self::Call(_, args) | Self::Union(args) => {
                args.iter().for_each(|a| a.collect_references(out));
            }
            Self::Apply(callee, args) => {
                callee.collect_references(out);
                args.iter().for_each(|a| a.collect_references(out));
            }
            Self::Number(_)
            | Self::Text(_)
            | Self::Bool(_)
            | Self::Error(_)
            | Self::Name(_)
            | Self::SheetName(..)
            | Self::Array(_)
            | Self::Optional(_)
            | Self::Empty => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_references() {
        let expr = parse("SUM(A1:B2, C3) + C3 * IF(D4, 1, A1:B2)").unwrap();
        let refs: Vec<String> = expr
            .references()
            .iter()
            .map(|(_, r)| r.to_string())
            .collect();
        assert_eq!(refs, ["A1:B2", "C3", "D4"]);
        let expr = parse("SUM((A1:A3,C1:C3) 2:2, A:A)").unwrap();
        let refs: Vec<String> = expr
            .references()
            .iter()
            .map(|(_, r)| r.to_string())
            .collect();
        assert_eq!(refs, ["A1:A3", "A:A", "C1:C3", "2:2"]);
    }
}
