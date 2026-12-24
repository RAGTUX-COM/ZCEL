//! Formulas written before dynamic arrays: in such a formula a range in a
//! place that needs one value gives the value in the formula's own row or
//! column (implicit intersection), and an array result shows only its
//! first value. Dynamic-array spreadsheets keep that meaning by writing
//! `@` where it applies; this module works out where, the way Excel does
//! when it opens an older file.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::{Expr, functions};

/// The names LAMBDA parameters and LET bindings give the formula, mapped
/// to whether each may hold several values: a parameter may hold anything,
/// a LET name bound to a LAMBDA holds one function.
fn bound_names(expr: &Expr, out: &mut HashMap<String, bool>) {
    match expr {
        Expr::Call(name, args) if name == "LAMBDA" => {
            for p in &args[..args.len().saturating_sub(1)] {
                if let Expr::Name(n) | Expr::Optional(n) = p {
                    out.insert(n.to_ascii_uppercase(), true);
                }
            }
            args.iter().for_each(|a| bound_names(a, out));
        }
        Expr::Call(name, args) if name == "LET" => {
            for pair in args.chunks(2) {
                if let [Expr::Name(n), value] = pair {
                    let lambda = matches!(value, Expr::Call(f, _) if f == "LAMBDA");
                    out.insert(n.to_ascii_uppercase(), !lambda);
                }
            }
            args.iter().for_each(|a| bound_names(a, out));
        }
        Expr::Call(_, args) | Expr::Union(args) => {
            args.iter().for_each(|a| bound_names(a, out));
        }
        Expr::Apply(callee, args) => {
            bound_names(callee, out);
            args.iter().for_each(|a| bound_names(a, out));
        }
        Expr::Unary(_, e) => bound_names(e, out),
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            bound_names(l, out);
            bound_names(r, out);
        }
        Expr::Array(rows) => rows.iter().flatten().for_each(|e| bound_names(e, out)),
        _ => {}
    }
}

/// What a function expects in one of its argument positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// One value: a range here is intersected with the formula's cell.
    Scalar,
    /// A range, passed whole; expressions inside still want single values.
    Reference,
    /// Anything, including arrays computed from ranges: nothing inside is
    /// intersected.
    Array,
}

/// Functions newer than dynamic arrays, whose arguments all take arrays.
fn is_modern(name: &str) -> bool {
    matches!(
        name,
        "FILTER"
            | "SORT"
            | "SORTBY"
            | "UNIQUE"
            | "SEQUENCE"
            | "RANDARRAY"
            | "XLOOKUP"
            | "XMATCH"
            | "LET"
            | "LAMBDA"
            | "MAP"
            | "REDUCE"
            | "SCAN"
            | "BYROW"
            | "BYCOL"
            | "MAKEARRAY"
            | "TEXTSPLIT"
            | "TEXTBEFORE"
            | "TEXTAFTER"
            | "VSTACK"
            | "HSTACK"
            | "TAKE"
            | "DROP"
            | "CHOOSEROWS"
            | "CHOOSECOLS"
            | "EXPAND"
            | "TOCOL"
            | "TOROW"
            | "WRAPROWS"
            | "WRAPCOLS"
            | "TRIMRANGE"
            | "GROUPBY"
            | "PIVOTBY"
            | "PERCENTOF"
            | "ANCHORARRAY"
            | "SINGLE"
            | "VALUETOTEXT"
            | "ARRAYTOTEXT"
            | "ISOMITTED"
            | "REGEXTEST"
            | "REGEXEXTRACT"
            | "REGEXREPLACE"
    )
}

/// Functions newer than dynamic arrays whose result is an array by nature.
fn modern_array_function(name: &str) -> bool {
    matches!(
        name,
        "FILTER"
            | "SORT"
            | "SORTBY"
            | "UNIQUE"
            | "SEQUENCE"
            | "RANDARRAY"
            | "TEXTSPLIT"
            | "VSTACK"
            | "HSTACK"
            | "TAKE"
            | "DROP"
            | "CHOOSEROWS"
            | "CHOOSECOLS"
            | "EXPAND"
            | "TOCOL"
            | "TOROW"
            | "WRAPROWS"
            | "WRAPCOLS"
            | "TRIMRANGE"
            | "MAP"
            | "SCAN"
            | "BYROW"
            | "BYCOL"
            | "MAKEARRAY"
            | "GROUPBY"
            | "PIVOTBY"
            | "REGEXEXTRACT"
    )
}

/// Older functions that take arrays whole, so expressions inside them are
/// computed as arrays without Ctrl+Shift+Enter.
fn takes_arrays(name: &str) -> bool {
    matches!(
        name,
        "SUMPRODUCT"
            | "LOOKUP"
            | "MMULT"
            | "MINVERSE"
            | "MDETERM"
            | "AGGREGATE"
            | "INDEX"
            | "N"
            | "SUMX2MY2"
            | "SUMX2PY2"
            | "SUMXMY2"
            | "SERIESSUM"
            | "LINEST"
            | "LOGEST"
            | "TREND"
            | "GROWTH"
            | "CORREL"
            | "PEARSON"
            | "RSQ"
            | "COVARIANCE.S"
            | "COVARIANCE.P"
            | "COVAR"
            | "SLOPE"
            | "INTERCEPT"
            | "STEYX"
            | "FORECAST"
            | "FORECAST.ETS"
            | "FORECAST.ETS.CONFINT"
            | "FORECAST.ETS.SEASONALITY"
            | "FORECAST.ETS.STAT"
            | "FORECAST.LINEAR"
            | "CHISQ.TEST"
            | "CHITEST"
            | "F.TEST"
            | "FTEST"
            | "Z.TEST"
            | "ZTEST"
            | "T.TEST"
            | "TTEST"
            | "PROB"
    )
}

/// Functions that return a reference, which reducers read whole.
fn returns_reference(name: &str) -> bool {
    matches!(
        name,
        "INDEX" | "OFFSET" | "INDIRECT" | "CHOOSE" | "IF" | "IFS" | "SWITCH" | "ANCHORARRAY"
    )
}

/// Older functions whose result is an array, which a formula entered
/// without Ctrl+Shift+Enter shows only the first of.
fn legacy_array_function(name: &str) -> bool {
    matches!(
        name,
        "ROW"
            | "COLUMN"
            | "TRANSPOSE"
            | "MMULT"
            | "MINVERSE"
            | "MUNIT"
            | "FREQUENCY"
            | "LINEST"
            | "LOGEST"
            | "TREND"
            | "GROWTH"
            | "MODE.MULT"
    )
}

/// Functions whose result is one value whatever their arguments hold.
fn reduces(name: &str) -> bool {
    matches!(
        name,
        "SUM"
            | "SUMPRODUCT"
            | "SUMSQ"
            | "COUNT"
            | "COUNTA"
            | "COUNTBLANK"
            | "AVERAGE"
            | "AVERAGEA"
            | "MIN"
            | "MINA"
            | "MAX"
            | "MAXA"
            | "PRODUCT"
            | "MEDIAN"
            | "MODE"
            | "MODE.SNGL"
            | "STDEV"
            | "STDEV.S"
            | "STDEV.P"
            | "STDEVP"
            | "VAR"
            | "VAR.S"
            | "VAR.P"
            | "VARP"
            | "AND"
            | "OR"
            | "XOR"
            | "CONCAT"
            | "CONCATENATE"
            | "TEXTJOIN"
            | "NPV"
            | "XNPV"
            | "IRR"
            | "XIRR"
            | "MDETERM"
            | "ROWS"
            | "COLUMNS"
            | "AREAS"
            | "SUMIF"
            | "SUMIFS"
            | "COUNTIF"
            | "COUNTIFS"
            | "AVERAGEIF"
            | "AVERAGEIFS"
            | "MAXIFS"
            | "MINIFS"
            | "MATCH"
            | "XMATCH"
            | "LOOKUP"
            | "AGGREGATE"
            | "SUBTOTAL"
            | "GCD"
            | "LCM"
            | "GEOMEAN"
            | "HARMEAN"
            | "TRIMMEAN"
            | "AVEDEV"
            | "DEVSQ"
            | "KURT"
            | "SKEW"
            | "SKEW.P"
            | "STDEVA"
            | "STDEVPA"
            | "VARA"
            | "VARPA"
            | "PERCENTRANK"
            | "PERCENTRANK.INC"
            | "PERCENTRANK.EXC"
            | "NETWORKDAYS"
            | "NETWORKDAYS.INTL"
            | "WORKDAY"
            | "WORKDAY.INTL"
            | "SHEET"
            | "SHEETS"
            | "CORREL"
            | "PEARSON"
            | "RSQ"
            | "COVARIANCE.S"
            | "COVARIANCE.P"
            | "COVAR"
            | "SLOPE"
            | "INTERCEPT"
            | "STEYX"
            | "FORECAST"
            | "FORECAST.ETS"
            | "FORECAST.ETS.CONFINT"
            | "FORECAST.ETS.SEASONALITY"
            | "FORECAST.ETS.STAT"
            | "FORECAST.LINEAR"
            | "CHISQ.TEST"
            | "CHITEST"
            | "F.TEST"
            | "FTEST"
            | "Z.TEST"
            | "ZTEST"
            | "T.TEST"
            | "TTEST"
            | "PROB"
            | "SUMX2MY2"
            | "SUMX2PY2"
            | "SUMXMY2"
            | "SERIESSUM"
            | "DSUM"
            | "DAVERAGE"
            | "DCOUNT"
            | "DCOUNTA"
            | "DGET"
            | "DMAX"
            | "DMIN"
            | "DPRODUCT"
            | "DSTDEV"
            | "DSTDEVP"
            | "DVAR"
            | "DVARP"
            | "MIRR"
            | "FVSCHEDULE"
            | "IMSUM"
            | "IMPRODUCT"
    )
}

fn kind(name: &str, i: usize) -> Kind {
    if is_modern(name) || takes_arrays(name) {
        return Kind::Array;
    }
    match name {
        "TRANSPOSE" => Kind::Scalar,
        "IF" | "CHOOSE" | "SWITCH" => {
            if i == 0 {
                Kind::Scalar
            } else {
                Kind::Reference
            }
        }
        "IFS" => {
            if i.is_multiple_of(2) {
                Kind::Scalar
            } else {
                Kind::Reference
            }
        }
        "IFERROR" | "IFNA" => {
            if i == 0 {
                Kind::Scalar
            } else {
                Kind::Reference
            }
        }
        _ if functions::lifts(name, i) => Kind::Scalar,
        _ => Kind::Reference,
    }
}

/// Decides whether a defined name stands for more than one cell.
pub type NameIsMany<'a> = &'a dyn Fn(Option<crate::SheetId>, &str) -> bool;

/// Every node of `expr` in post-order, the order [`parse_spanned`] lists
/// spans in.
///
/// [`parse_spanned`]: super::parse_spanned
fn post_order<'e>(expr: &'e Expr, out: &mut Vec<&'e Expr>) {
    match expr {
        Expr::Unary(_, e) => post_order(e, out),
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            post_order(l, out);
            post_order(r, out);
        }
        Expr::Call(_, args) | Expr::Union(args) => args.iter().for_each(|a| post_order(a, out)),
        Expr::Apply(callee, args) => {
            post_order(callee, out);
            args.iter().for_each(|a| post_order(a, out));
        }
        Expr::Array(rows) => rows.iter().flatten().for_each(|e| post_order(e, out)),
        _ => {}
    }
    out.push(expr);
}

struct Legacy<'a> {
    name_is_many: NameIsMany<'a>,
    /// Names LAMBDA parameters and LET bindings give the formula, and
    /// whether each may hold several values.
    bound: HashMap<String, bool>,
    /// Node address → its index in post-order.
    index: HashMap<*const Expr, usize>,
    /// Nodes (by index) that get `@` in front.
    wrapped: HashSet<usize>,
}

/// Formula text `src` (without `=`), parsed as `expr` with the node spans
/// of [`parse_spanned`], rewritten as a dynamic-array formula with the
/// meaning it had as a legacy one: `@` wherever implicit intersection
/// applied, and in front of the whole formula when it would otherwise
/// spill. `None` when nothing needed adding.
///
/// [`parse_spanned`]: super::parse_spanned
pub fn with_implicit_intersections(
    src: &str,
    expr: &Expr,
    spans: &[Range<usize>],
    name_is_many: NameIsMany<'_>,
) -> Option<String> {
    let mut nodes = Vec::new();
    post_order(expr, &mut nodes);
    if nodes.len() != spans.len() {
        return None;
    }
    let mut bound = HashMap::new();
    bound_names(expr, &mut bound);
    let mut legacy = Legacy {
        name_is_many,
        bound,
        index: nodes
            .iter()
            .enumerate()
            .map(|(i, e)| (*e as *const Expr, i))
            .collect(),
        wrapped: HashSet::new(),
    };
    legacy.visit(expr, Kind::Scalar);
    if !legacy.scalar(expr) {
        legacy.wrap(expr);
    }
    if legacy.wrapped.is_empty() {
        return None;
    }
    // Insertions from the back keep earlier offsets valid.
    let mut edits: Vec<(usize, &str)> = Vec::new();
    for &i in &legacy.wrapped {
        let span = &spans[i];
        // An operator expression or an intersection needs brackets after
        // the `@`, which binds tighter than they do.
        let compound = matches!(
            nodes[i],
            Expr::Unary(..) | Expr::Binary(..) | Expr::Intersect(..) | Expr::RangeOf(..)
        );
        if compound {
            edits.push((span.start, "@("));
            edits.push((span.end, ")"));
        } else {
            edits.push((span.start, "@"));
        }
    }
    // At one offset, closing brackets go before opening ones.
    edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut out = src.to_owned();
    for (at, text) in edits {
        out.insert_str(at, text);
    }
    Some(out)
}

impl Legacy<'_> {
    fn id(&self, expr: &Expr) -> usize {
        self.index[&(expr as *const Expr)]
    }

    fn wrap(&mut self, expr: &Expr) {
        let id = self.id(expr);
        self.wrapped.insert(id);
    }

    fn is_wrapped(&self, expr: &Expr) -> bool {
        self.wrapped.contains(&self.id(expr))
    }

    /// Walks `expr` where its position wants `kind`, marking what gets `@`.
    fn visit(&mut self, expr: &Expr, kind: Kind) {
        match expr {
            Expr::Unary(_, e) => {
                // Operands want one value, except inside array-taking functions.
                let inner = if kind == Kind::Array {
                    Kind::Array
                } else {
                    Kind::Scalar
                };
                self.visit(e, inner);
            }
            Expr::Binary(_, l, r) => {
                let inner = if kind == Kind::Array {
                    Kind::Array
                } else {
                    Kind::Scalar
                };
                self.visit(l, inner);
                self.visit(r, inner);
            }
            Expr::Call(name, _) if name == "SINGLE" => {}
            // A LAMBDA's body is a formula of its own: operands inside want
            // one value, and a parameter may hold several.
            Expr::Call(name, args) if name == "LAMBDA" => {
                if let Some(body) = args.last() {
                    self.visit(body, Kind::Reference);
                }
            }
            Expr::Apply(callee, args) => {
                self.visit(callee, Kind::Array);
                for a in args {
                    self.visit(a, Kind::Reference);
                }
                self.wrap_if_needed(expr, kind);
            }
            Expr::Call(name, args) => {
                for (i, a) in args.iter().enumerate() {
                    let k = if kind == Kind::Array {
                        Kind::Array
                    } else {
                        self::kind(name, i)
                    };
                    self.visit(a, k);
                }
                self.wrap_if_needed(expr, kind);
            }
            Expr::Union(parts) => {
                for p in parts {
                    self.visit(p, Kind::Reference);
                }
                self.wrap_if_needed(expr, kind);
            }
            Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
                self.visit(l, Kind::Reference);
                self.visit(r, Kind::Reference);
                self.wrap_if_needed(expr, kind);
            }
            _ => self.wrap_if_needed(expr, kind),
        }
    }

    /// Marks a visited expression for `@` when its position wants one
    /// value and it may give several.
    fn wrap_if_needed(&mut self, expr: &Expr, kind: Kind) {
        let wrap = match kind {
            Kind::Array => false,
            Kind::Scalar => self.many_in_scalar_place(expr),
            Kind::Reference => self.many_in_reference_place(expr),
        };
        if wrap {
            self.wrap(expr);
        }
    }

    /// Whether, where one value is wanted, `expr` is intersected: ranges,
    /// names standing for ranges and calls that return references or
    /// legacy arrays are; array constants and modern array functions are
    /// not (the formula as a whole takes their first value instead).
    fn many_in_scalar_place(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Array(_) => false,
            Expr::Call(name, _) if is_modern(name) => false,
            _ => !self.scalar(expr),
        }
    }

    /// Whether, where a range is taken whole, `expr` is still cut down to
    /// one value. Excel does that only to ROW and COLUMN: FREQUENCY, MMULT,
    /// LINEST and the other array functions pass their arrays on, as do
    /// scalar functions lifted over array constants (`SUM(LEN({"a","bb"}))`
    /// is 3).
    fn many_in_reference_place(&self, expr: &Expr) -> bool {
        matches!(expr, Expr::Call(name, _) if matches!(name.as_str(), "ROW" | "COLUMN"))
    }

    /// Whether `expr`, with the `@`s marked so far, always gives one value.
    fn scalar(&self, expr: &Expr) -> bool {
        if self.is_wrapped(expr) {
            return true;
        }
        match expr {
            Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) | Expr::Empty => true,
            Expr::Ref(_) => true,
            Expr::Range(r) | Expr::SheetRef(_, r) => r.is_single(),
            Expr::SheetSpan(..) | Expr::Spill(..) | Expr::Array(_) => false,
            Expr::Union(_) | Expr::Intersect(..) | Expr::RangeOf(..) => false,
            Expr::Name(name) => match self.bound.get(&name.to_ascii_uppercase()) {
                Some(many) => !many,
                None => !(self.name_is_many)(None, name),
            },
            Expr::SheetName(sheet, name) => !(self.name_is_many)(Some(*sheet), name),
            Expr::Optional(_) => true,
            // What a computed function returns is not known here.
            Expr::Apply(..) => false,
            Expr::External(e) => e.range.is_single(),
            // How much the name covers is the other workbook's to say.
            Expr::ExternalName(_) => false,
            // A structured reference is a range unless it names one
            // column's cell in a single row: the formula's own row, the
            // header row or the totals row.
            Expr::Structured(s) => {
                let i = s.items;
                let one_row = match (i.this_row, i.headers, i.totals) {
                    (true, false, false) | (false, true, false) | (false, false, true) => {
                        !i.all && !i.data
                    }
                    _ => false,
                };
                one_row && s.columns.as_ref().is_some_and(|(_, to)| to.is_none())
            }
            Expr::Unary(_, e) => self.scalar(e),
            Expr::Binary(_, l, r) => self.scalar(l) && self.scalar(r),
            Expr::Call(name, args) => self.scalar_call(name, args),
        }
    }

    fn scalar_call(&self, name: &str, args: &[Expr]) -> bool {
        let literal = |i: usize| match args.get(i) {
            Some(Expr::Number(n)) => Some(*n),
            _ => None,
        };
        match name {
            "SINGLE" | "LAMBDA" => true,
            // A call of a name or parameter: whatever its LAMBDA returns.
            _ if !functions::is_function(name) => false,
            _ if reduces(name) => true,
            _ if legacy_array_function(name) => false,
            "INDEX" => {
                // One cell when both indexes are given and not 0, or one
                // index into a single row or column.
                let nonzero = |i: usize| literal(i).is_some_and(|n| n != 0.);
                match args.len() {
                    // A name is taken to stand for a single row or column.
                    2 => {
                        nonzero(1)
                            && match &args[0] {
                                Expr::Range(r) | Expr::SheetRef(_, r) => {
                                    r.rows() == 1 || r.cols() == 1
                                }
                                Expr::Name(_) | Expr::SheetName(..) => true,
                                // Excel 365 adds no `@` over any table
                                // reference: a column, several, the
                                // headers, or all of a column.
                                Expr::Structured(_) => true,
                                _ => false,
                            }
                    }
                    _ => nonzero(1) && nonzero(2),
                }
            }
            "OFFSET" => {
                let one = |i: usize| match args.get(i) {
                    None | Some(Expr::Empty) => true,
                    Some(Expr::Number(n)) => *n == 1.,
                    _ => false,
                };
                self.scalar(&args[0]) && one(3) && one(4)
            }
            "CHOOSE" | "IF" => args[1..].iter().all(|a| self.scalar(a)),
            "IFS" => args.iter().skip(1).step_by(2).all(|a| self.scalar(a)),
            "SWITCH" => args.iter().skip(2).step_by(2).all(|a| self.scalar(a)),
            "IFERROR" | "IFNA" => args.iter().all(|a| self.scalar(a)),
            "INDIRECT" | "ANCHORARRAY" => false,
            _ if modern_array_function(name) => false,
            // A modern function's shape follows its arguments.
            _ if is_modern(name) => args.iter().all(|a| !self.array_like(a)),
            // A legacy function of single values gives one; an array in a
            // scalar place lifts it.
            _ => args.iter().enumerate().all(|(i, a)| match kind(name, i) {
                Kind::Scalar => self.scalar(a),
                Kind::Reference | Kind::Array => !self.array_like(a),
            }),
        }
    }

    /// Whether an argument taken whole is an array rather than a range:
    /// a constant, an arithmetic result or an array function's result.
    fn array_like(&self, expr: &Expr) -> bool {
        if self.is_wrapped(expr) {
            return false;
        }
        match expr {
            Expr::Array(_) => true,
            Expr::Unary(_, e) => !self.scalar(e),
            Expr::Binary(_, l, r) => !self.scalar(l) || !self.scalar(r),
            Expr::Call(name, args) => !returns_reference(name) && !self.scalar_call(name, args),
            Expr::Apply(..) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SheetId;
    use crate::formula::parse_spanned;

    /// What Excel 16.114 shows (`formula2`) for each legacy formula over
    /// A1:A3 = 1, 2, 3 and B1:B3 = 10, 20, 30, with `MyName` standing for
    /// A1:A3 and `One` for A1 (the `Sales` table's from Excel 365 for
    /// Windows, on `table-src.xlsx`).
    #[test]
    fn inserts_implicit_intersection_where_excel_does() {
        let many = |_: Option<SheetId>, name: &str| name == "MyName";
        for (src, want) in [
            ("SEQUENCE(3)", "@SEQUENCE(3)"),
            ("{1,2,3}", "@{1,2,3}"),
            ("UNIQUE(A1:A3)", "@UNIQUE(A1:A3)"),
            ("TRANSPOSE(A1:A3)", "@TRANSPOSE(@A1:A3)"),
            ("A1:A3*2", "@A1:A3*2"),
            ("SUM(A1:A3*2)", "SUM(@A1:A3*2)"),
            ("SUM(A1:A3)", "SUM(A1:A3)"),
            ("INDEX(A1:A3,0)", "@INDEX(A1:A3,0)"),
            ("SUM(INDEX(A1:A3,0))", "SUM(INDEX(A1:A3,0))"),
            ("INDEX(A1:A3,2)", "INDEX(A1:A3,2)"),
            ("OFFSET(A1,1,0)", "OFFSET(A1,1,0)"),
            ("SUM(OFFSET(A1,0,0,3))", "SUM(OFFSET(A1,0,0,3))"),
            ("LEN(A1:A3)", "LEN(@A1:A3)"),
            ("IF(A1:A3>1,1,0)", "IF(@A1:A3>1,1,0)"),
            ("IF(A1>1,A1:A3,B1:B3)", "@IF(A1>1,A1:A3,B1:B3)"),
            ("SUM(IF(A1>1,A1:A3,B1:B3))", "SUM(IF(A1>1,A1:A3,B1:B3))"),
            ("MyName", "@MyName"),
            ("SUM(MyName)", "SUM(MyName)"),
            ("MyName*2", "@MyName*2"),
            ("One*2", "One*2"),
            ("VLOOKUP(A1,A1:B3,2)", "VLOOKUP(A1,A1:B3,2)"),
            ("MATCH(2,A1:A3,0)", "MATCH(2,A1:A3,0)"),
            ("SUMIF(A1:A3,\">1\",B1:B3)", "SUMIF(A1:A3,\">1\",B1:B3)"),
            ("COUNTIF(A1:A3,A1:A3)", "COUNTIF(A1:A3,@A1:A3)"),
            ("CHOOSE(1,A1:A3,B1:B3)", "@CHOOSE(1,A1:A3,B1:B3)"),
            ("SUM(CHOOSE(1,A1:A3,B1:B3))", "SUM(CHOOSE(1,A1:A3,B1:B3))"),
            ("ROW(A1:A3)", "@ROW(A1:A3)"),
            ("SUM(ROW(A1:A3))", "SUM(@ROW(A1:A3))"),
            ("SUM(FREQUENCY(A1:A3,{1,2}))", "SUM(FREQUENCY(A1:A3,{1,2}))"),
            (
                "SUM(MMULT({1,2;3,4},{1,0;0,1}))",
                "SUM(MMULT({1,2;3,4},{1,0;0,1}))",
            ),
            ("SUM(TRANSPOSE(A1:A3))", "SUM(TRANSPOSE(@A1:A3))"),
            (
                "INDEX(FREQUENCY(A1:A3,{1,2}),3)",
                "@INDEX(FREQUENCY(A1:A3,{1,2}),3)",
            ),
            ("SUM(LEN({\"a\",\"bb\"}))", "SUM(LEN({\"a\",\"bb\"}))"),
            ("SUM(ROW(A1:A3)*1)", "SUM(@ROW(A1:A3)*1)"),
            ("SUM(IF({1,0,1},A1:A3))", "SUM(IF({1,0,1},A1:A3))"),
            ("INDIRECT(\"A1:A3\")", "@INDIRECT(\"A1:A3\")"),
            ("SUM(INDIRECT(\"A1:A3\"))", "SUM(INDIRECT(\"A1:A3\"))"),
            ("A1:A3", "@A1:A3"),
            ("SUMPRODUCT(A1:A3*B1:B3)", "SUMPRODUCT(A1:A3*B1:B3)"),
            ("LOOKUP(2,A1:A3,B1:B3)", "LOOKUP(2,A1:A3,B1:B3)"),
            ("XLOOKUP(2,A1:A3,B1:B3)", "XLOOKUP(2,A1:A3,B1:B3)"),
            ("MAX(IF(A1:A3>1,B1:B3))", "MAX(IF(@A1:A3>1,B1:B3))"),
            ("TEXT(A1:A3,\"0\")", "TEXT(@A1:A3,\"0\")"),
            ("ROUND(A1:A3,0)", "ROUND(@A1:A3,0)"),
            ("N(A1:A3)", "N(A1:A3)"),
            ("ISNUMBER(A1:A3)", "ISNUMBER(@A1:A3)"),
            ("COUNT(A1:A3*1)", "COUNT(@A1:A3*1)"),
            ("AND(A1:A3>0)", "AND(@A1:A3>0)"),
            ("MMULT(A1:A3,{1,2,3})", "@MMULT(A1:A3,{1,2,3})"),
            ("SUM(A1:A3+B1:B3)", "SUM(@A1:A3+@B1:B3)"),
            ("INDEX(A1:B3,2,0)", "@INDEX(A1:B3,2,0)"),
            ("SUM(INDEX(A1:B3,2,0))", "SUM(INDEX(A1:B3,2,0))"),
            ("A1", "A1"),
            ("SUM(A1:A3)+A1:A3", "SUM(A1:A3)+@A1:A3"),
            ("XLOOKUP(2,A1:A3*1,B1:B3)", "@XLOOKUP(2,A1:A3*1,B1:B3)"),
            ("SUMPRODUCT(MyName)", "SUMPRODUCT(MyName)"),
            ("IFERROR(A1:A3,0)", "IFERROR(@A1:A3,0)"),
            ("SUM(IFERROR(A1:A3,0))", "SUM(IFERROR(@A1:A3,0))"),
            ("IFS(A1>0,A1:A3)", "@IFS(A1>0,A1:A3)"),
            ("COUNTIFS(A1:A3,\">1\")", "COUNTIFS(A1:A3,\">1\")"),
            ("LARGE(A1:A3,1)", "LARGE(A1:A3,1)"),
            ("RANK(A1,A1:A3)", "RANK(A1,A1:A3)"),
            ("SUMIF(A1:A3,A1:A3)", "SUMIF(A1:A3,@A1:A3)"),
            ("HYPERLINK(A1:A3)", "HYPERLINK(@A1:A3)"),
            ("@A1:A3", "@A1:A3"),
            ("INDEX(SEQUENCE(3),2)", "@INDEX(SEQUENCE(3),2)"),
            ("COUNT(SEQUENCE(3))", "COUNT(SEQUENCE(3))"),
            ("SUM(SEQUENCE(3)*A1:A3)", "SUM(SEQUENCE(3)*@A1:A3)"),
            ("SUM({1,2,3}*A1:A3)", "SUM({1,2,3}*@A1:A3)"),
            ("CONCAT(A1:A3)", "CONCAT(A1:A3)"),
            ("TEXTJOIN(\",\",TRUE,A1:A3)", "TEXTJOIN(\",\",TRUE,A1:A3)"),
            ("NPV(0.1,A1:A3)", "NPV(0.1,A1:A3)"),
            ("SUM(MyName*2)", "SUM(@MyName*2)"),
            ("INDEX(MyName,2)", "INDEX(MyName,2)"),
            ("INDEX(Sales[Region],2)", "INDEX(Sales[Region],2)"),
            (
                "INDEX(Sales[[Qty]:[Price]],2)",
                "INDEX(Sales[[Qty]:[Price]],2)",
            ),
            ("INDEX(Sales[#Headers],2)", "INDEX(Sales[#Headers],2)"),
            ("SUM(A:A 2:2)", "SUM(A:A 2:2)"),
            ("A:A 2:2", "@(A:A 2:2)"),
            ("A1:A3 2:2", "@(A1:A3 2:2)"),
        ] {
            let (expr, spans) =
                parse_spanned(src, &|_| None).unwrap_or_else(|e| panic!("{src:?}: {e}"));
            let got = with_implicit_intersections(src, &expr, &spans, &many)
                .unwrap_or_else(|| src.to_owned());
            assert_eq!(got, want, "{src:?}");
        }
    }

    #[test]
    fn keeps_the_text_as_written() {
        let many = |_: Option<SheetId>, _: &str| false;
        for (src, want) in [
            ("sum( $A$1:$A$3 * 2 )", "sum( @$A$1:$A$3 * 2 )"),
            ("{1,2,3}*2", "@({1,2,3}*2)"),
            ("(A1:B5 B3:C9)", "(@(A1:B5 B3:C9))"),
            ("Sheet1!A1:A3", "@Sheet1!A1:A3"),
        ] {
            let lookup = |name: &str| (name == "Sheet1").then_some(SheetId(1));
            let (expr, spans) = parse_spanned(src, &lookup).unwrap();
            let got = with_implicit_intersections(src, &expr, &spans, &many)
                .unwrap_or_else(|| src.to_owned());
            assert_eq!(got, want, "{src:?}");
        }
    }
}
