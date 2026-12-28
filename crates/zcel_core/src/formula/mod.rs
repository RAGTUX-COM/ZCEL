//! Formulas: parsing, evaluation and reference extraction.

mod apply_names;
mod arguments;
mod catalog;
mod editing;
mod eval;
mod external;
mod functions;
mod legacy;
mod locale;
mod locale_names;
mod mend;
mod parse;
mod r1c1;
mod reference_arguments;
mod relative;
mod rename_names;
mod shared;
mod structured;

pub use apply_names::NameChoices;
pub(crate) use apply_names::{NamedReference, with_names};
pub use editing::{
    CallContext, RefSpan, call_context, function_names, name_prefix_at, reference_spans, signature,
    toggle_absolute,
};
#[cfg(test)]
pub(crate) use eval::METER_SLICE;

pub use arguments::{ArgumentKind, CallText, call_text, call_to_edit};
pub use catalog::{Category, FunctionInfo, function_info, functions};
pub(crate) use external::split_prefix;
pub use external::{
    ExternalPlace, ExternalRead, book_file_name, external_reads, map_external_books, map_externals,
};
pub(crate) use functions::is_function;
pub use legacy::{NameIsMany, with_implicit_intersections};
pub use locale::FormulaLocale;
pub use mend::Mended;
pub(crate) use mend::mend;
pub use shared::{SharedTree, may_be_copy};
pub use structured::{
    map_structured, map_table_names, rename_in_structured, structured_to_file, tables_from_file,
};

pub use eval::{
    CellSource, Evaluation, LookupCache, PivotBody, Spilled, Watch, evaluate, evaluate_cell,
    evaluate_copy, pivot_data_at, pivot_data_formula, pivot_data_place, pivot_data_place_by_names,
};
pub(crate) use eval::{
    EqualCounts, Given, Laid, ListCriteria, MAX_NAME_DEPTH, Room, STACK, Spent, alone,
    call_function, evaluate_areas, is_out, list_headings, spend, text_as_number, wildcard_span,
    with_stack, within,
};
pub(crate) use external::prefix as external_prefix;
pub use parse::{
    FormulaError, SheetLookup, adjust_references, adjust_series_references, canonical, eta_to_file,
    formula_error, has_relative_references, implicit_from_file, implicit_to_file, move_references,
    move_references_onto, move_series_references, optional_params_from_file, params_from_file,
    params_to_file, parse, parse_spanned, parse_with, qualify_references, quote_sheet_name,
    relative_offsets, rename_sheet_references, shift_cells_references, shift_references,
    shift_references_checked, shift_references_wrapping, spill_refs_from_file, spill_refs_to_file,
    transpose_references, without_implicit,
};
pub(crate) use parse::{
    MAX_FORMULA_CHARS, follow_lines, looks_like_reference, map_names, map_prefixes, replace_names,
    sheet_prefix,
};
pub use r1c1::{A1Text, RefStyle, from_either_style, from_r1c1, to_r1c1};
pub(crate) use reference_arguments::check_references;
pub(crate) use relative::RelativeFormula;
pub(crate) use rename_names::{Renaming, rename_name};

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
    SheetName(SheetId, Box<str>),
    /// References joined with `,` inside parentheses, `(A1:B2,D4)`: a
    /// reference to several areas at once.
    Union(Box<[Expr]>),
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
    Call(FnName, Box<[Expr]>),
    /// A call of the function an expression computes: a LAMBDA written in
    /// place, `LAMBDA(x, x+1)(2)`, or the result of another call.
    Apply(Box<Expr>, Vec<Expr>),
    /// An optional LAMBDA parameter, `[y]`, in a LAMBDA's parameter list.
    Optional(String),
    /// Cells of another workbook, `[1]Sheet1!A1` or `'[Budget.xlsx]Sheet1'!A1`,
    /// read from the values the file cached for them.
    External(Box<ExternalRef>),
    /// A defined name of another workbook, `'C:\Money\Budget.xlsx'!Rate`.
    ExternalName(Box<ExternalName>),
    /// A structured reference into a table, `Sales[Q1]`, `Sales[[#Totals],[Q1]]`
    /// or `[@Q1]`, resolved against the book's tables when evaluated.
    Structured(Box<StructuredRef>),
}

/// Cells of another workbook: which book (its path, or its number in a
/// file), which of its sheets, which cells.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalRef {
    pub book: String,
    pub sheet: String,
    pub range: CellRange,
}

/// A defined name of another workbook.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalName {
    pub book: String,
    pub name: String,
}

/// The name of a called function. A formula's tree is kept for as long
/// as its cell is, by the tens of thousands, and the same few hundred
/// names are called over and over: each distinct name is stored once,
/// for good, and a call holds a pointer to it.
#[derive(Clone, Copy)]
pub struct FnName(&'static String);

impl FnName {
    pub fn new(name: &str) -> Self {
        static NAMES: std::sync::Mutex<Option<std::collections::HashMap<&'static str, FnName>>> =
            std::sync::Mutex::new(None);
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        let names = names.get_or_insert_with(Default::default);
        if let Some(known) = names.get(name) {
            return *known;
        }
        let kept: &'static String = Box::leak(Box::new(name.to_owned()));
        names.insert(kept.as_str(), Self(kept));
        Self(kept)
    }

    pub fn as_str(&self) -> &'static str {
        self.0.as_str()
    }
}

impl std::ops::Deref for FnName {
    type Target = str;

    fn deref(&self) -> &str {
        self.0
    }
}

impl PartialEq for FnName {
    fn eq(&self, other: &Self) -> bool {
        // One allocation per name, so the same name is the same pointer.
        std::ptr::eq(self.0, other.0)
    }
}

impl PartialEq<str> for FnName {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for FnName {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl std::fmt::Debug for FnName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.0, f)
    }
}

impl std::fmt::Display for FnName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl From<&str> for FnName {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for FnName {
    fn from(name: String) -> Self {
        Self::new(&name)
    }
}

/// A structured reference: a table (or the one around the formula), which
/// of its parts, and which columns.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StructuredRef {
    pub table: Option<String>,
    pub items: TableItems,
    /// One column, or a run of columns from the first to the second.
    pub columns: Option<(String, Option<String>)>,
}

/// Which rows of a table a structured reference covers; none means the
/// data rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TableItems {
    pub all: bool,
    pub data: bool,
    pub headers: bool,
    pub totals: bool,
    /// `[@...]` or `[#This Row]`: the formula's own row.
    pub this_row: bool,
}

impl StructuredRef {
    /// Parses what stands between a table's brackets, `Q1`,
    /// `[#Totals],[Q1]`, `@Q1` or `[Q1]:[Q2]`.
    pub fn parse(table: Option<String>, inner: &str) -> Option<Self> {
        let mut out = Self {
            table,
            ..Self::default()
        };
        let inner = inner.trim();
        let body = match inner.strip_prefix('@') {
            Some(rest) => {
                out.items.this_row = true;
                rest.trim()
            }
            None => inner,
        };
        if body.is_empty() {
            return Some(out);
        }
        // Items in brackets, separated by commas; `[a]:[b]` is a run.
        let parts: Vec<String> = if body.starts_with('[') {
            split_bracketed(body)?
        } else {
            vec![body.to_owned()]
        };
        let mut columns: Vec<String> = Vec::new();
        for part in parts {
            let raw = part.trim();
            if let Some((a, b)) = raw.split_once("]:[") {
                columns.push(unescape(a.trim_start_matches('[')));
                columns.push(unescape(b.trim_end_matches(']')));
                continue;
            }
            let item = raw.trim_matches(['[', ']']).trim();
            if let Some(name) = item.strip_prefix('#') {
                match name.trim().to_ascii_lowercase().as_str() {
                    "all" => out.items.all = true,
                    "data" => out.items.data = true,
                    "headers" => out.items.headers = true,
                    "totals" => out.items.totals = true,
                    "this row" => out.items.this_row = true,
                    _ => return None,
                }
            } else {
                columns.push(unescape(item));
            }
        }
        out.columns = match columns.len() {
            0 => None,
            1 => Some((columns.remove(0), None)),
            2 => {
                let last = columns.pop();
                Some((columns.remove(0), last))
            }
            _ => return None,
        };
        Some(out)
    }
}

/// `[a],[b]:[c]` split at the commas outside brackets, each item with its
/// brackets.
fn split_bracketed(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                current.push(c);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            '[' => {
                depth += 1;
                current.push(c);
            }
            ']' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut current));
            }
            c => current.push(c),
        }
    }
    if depth != 0 {
        return None;
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    Some(out)
}

/// A column name with its `'` escapes removed.
fn unescape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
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
            Self::External(_)
            | Self::ExternalName(_)
            | Self::Structured(_)
            | Self::Optional(_)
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

    /// Calls `f` with every structured reference in the formula.
    pub fn for_each_structured<'a>(&'a self, f: &mut dyn FnMut(&'a StructuredRef)) {
        match self {
            Self::Structured(s) => f(s),
            Self::Unary(_, e) => e.for_each_structured(f),
            Self::Binary(_, l, r) | Self::Intersect(l, r) | Self::RangeOf(l, r) => {
                l.for_each_structured(f);
                r.for_each_structured(f);
            }
            Self::Call(_, args) | Self::Union(args) => {
                args.iter().for_each(|a| a.for_each_structured(f));
            }
            Self::Apply(callee, args) => {
                callee.for_each_structured(f);
                args.iter().for_each(|a| a.for_each_structured(f));
            }
            Self::Array(rows) => rows.iter().flatten().for_each(|e| e.for_each_structured(f)),
            _ => {}
        }
    }

    /// Whether the formula joins references with `:`, a space or a comma,
    /// reads a run of sheets or holds an array constant: what Excel does
    /// not take in the formula of a rule.
    pub fn joins_references(&self) -> bool {
        match self {
            Self::RangeOf(..)
            | Self::Intersect(..)
            | Self::Union(_)
            | Self::SheetSpan(..)
            | Self::Array(_) => true,
            Self::Unary(_, e) => e.joins_references(),
            Self::Binary(_, l, r) => l.joins_references() || r.joins_references(),
            Self::Call(_, args) => args.iter().any(Self::joins_references),
            Self::Apply(callee, args) => {
                callee.joins_references() || args.iter().any(Self::joins_references)
            }
            _ => false,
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
            // Structured references resolve through the book's tables;
            // see `Expr::for_each_structured`.
            Self::External(_)
            | Self::ExternalName(_)
            | Self::Structured(_)
            | Self::Number(_)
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
