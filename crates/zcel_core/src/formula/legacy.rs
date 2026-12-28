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
/// and what a LET name holds is found out when its value is visited.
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
                if let [Expr::Name(n), _] = pair {
                    out.insert(n.to_ascii_uppercase(), true);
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

/// Functions newer than dynamic arrays.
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
            | "REDUCE"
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

/// Functions Excel cuts down to one value also where a range is taken
/// whole, when what they look at may be several cells. CELL always is.
fn cut_everywhere(name: &str) -> bool {
    matches!(
        name,
        "ROW" | "COLUMN" | "FORMULATEXT" | "ISFORMULA" | "CELL"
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
            | "N"
            | "T"
            | "TYPE"
            | "ARRAYTOTEXT"
    )
}

fn kind(name: &str, i: usize) -> Kind {
    if takes_arrays(name) {
        return Kind::Array;
    }
    match name {
        "TRANSPOSE" | "SEQUENCE" | "RANDARRAY" | "TEXTSPLIT" | "TEXTBEFORE" | "TEXTAFTER"
        | "VALUETOTEXT" | "REGEXTEST" | "REGEXEXTRACT" | "REGEXREPLACE" | "TYPE" | "IMAGE" => {
            Kind::Scalar
        }
        "LET" | "N" | "T" => Kind::Reference,
        "INDEX" | "TAKE" | "DROP" if i > 0 => Kind::Scalar,
        "OFFSET" if i > 0 => Kind::Scalar,
        "XLOOKUP" | "XMATCH" if i == 0 => Kind::Scalar,
        "XLOOKUP" if i == 3 => Kind::Reference,
        "INDEX" => Kind::Array,
        _ if is_modern(name) => Kind::Array,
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
    legacy.visit(expr, Kind::Scalar, true);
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
            Expr::Unary(..) | Expr::Binary(..) | Expr::Intersect(..)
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
    /// `shown` says that nothing around it takes arrays whole, so that what
    /// it gives is what the cell shows.
    fn visit(&mut self, expr: &Expr, kind: Kind, shown: bool) {
        // Operands want one value, except inside array-taking functions.
        let operand = if kind == Kind::Array {
            Kind::Array
        } else {
            Kind::Scalar
        };
        let shown = shown && kind == Kind::Scalar;
        match expr {
            Expr::Unary(_, e) => self.visit(e, operand, shown),
            Expr::Binary(_, l, r) => {
                self.visit(l, operand, shown);
                self.visit(r, operand, shown);
            }
            Expr::Call(name, _) if name == "SINGLE" => {}
            // A LAMBDA's body is a formula of its own: operands inside want
            // one value, and a parameter may hold several.
            Expr::Call(name, args) if name == "LAMBDA" => {
                if let Some(body) = args.last() {
                    self.visit(body, Kind::Reference, false);
                }
            }
            Expr::Apply(callee, args) => {
                self.visit(callee, Kind::Array, false);
                for a in args {
                    self.visit(a, Kind::Reference, false);
                }
                self.wrap_if_needed(expr, kind, shown);
            }
            // The values and what is made of them are formulas like a
            // LAMBDA's body, and the names hold what the values give.
            Expr::Call(name, args) if name == "LET" => {
                for pair in args.chunks(2) {
                    match pair {
                        [Expr::Name(n), value] => {
                            self.visit(value, Kind::Reference, false);
                            let many = !self.scalar(value);
                            self.bound.insert(n.to_ascii_uppercase(), many);
                        }
                        other => {
                            for e in other {
                                self.visit(e, Kind::Reference, false);
                            }
                        }
                    }
                }
                self.wrap_if_needed(expr, kind, shown);
            }
            Expr::Call(name, args) => {
                for (i, a) in args.iter().enumerate() {
                    // What IF asks is one value even in SUMPRODUCT.
                    let asks = name == "IF" && i == 0;
                    let k = if kind == Kind::Array && !asks {
                        Kind::Array
                    } else {
                        self::kind(name, i)
                    };
                    self.visit(a, k, shown && !asks);
                }
                self.wrap_if_needed(expr, kind, shown);
            }
            Expr::Union(parts) => {
                for p in parts {
                    self.visit(p, Kind::Reference, false);
                }
                self.wrap_if_needed(expr, kind, shown);
            }
            Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
                self.visit(l, Kind::Reference, false);
                self.visit(r, Kind::Reference, false);
                self.wrap_if_needed(expr, kind, shown);
            }
            _ => self.wrap_if_needed(expr, kind, shown),
        }
    }

    /// Marks a visited expression for `@` when its position wants one
    /// value and it may give several.
    fn wrap_if_needed(&mut self, expr: &Expr, kind: Kind, shown: bool) {
        let wrap = match kind {
            Kind::Array => false,
            Kind::Scalar => self.many_in_scalar_place(expr, shown),
            Kind::Reference => self.many_in_reference_place(expr),
        };
        if wrap {
            self.wrap(expr);
        }
    }

    /// Whether, where one value is wanted, `expr` is intersected: ranges,
    /// names standing for ranges and calls that return references or
    /// legacy arrays are, and modern array functions where the cell shows
    /// what they give. Array constants are not (the formula as a whole
    /// takes their first value instead).
    fn many_in_scalar_place(&self, expr: &Expr, shown: bool) -> bool {
        match expr {
            Expr::Array(_) => false,
            Expr::Call(name, _) if name != "LET" && is_modern(name) && !shown => false,
            _ => !self.scalar(expr),
        }
    }

    /// Whether, where a range is taken whole, `expr` is still cut down to
    /// one value. Excel does that only to a few functions: FREQUENCY, MMULT,
    /// LINEST and the other array functions pass their arrays on, as do
    /// scalar functions lifted over array constants (`SUM(LEN({"a","bb"}))`
    /// is 3).
    fn many_in_reference_place(&self, expr: &Expr) -> bool {
        matches!(expr, Expr::Call(name, _) if cut_everywhere(name)) && !self.scalar(expr)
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
            "IMAGE" => args.iter().all(|a| self.scalar(a)),
            // A call of a name or parameter: whatever its LAMBDA returns.
            _ if !functions::is_function(name) => false,
            _ if reduces(name) => true,
            "CELL" => false,
            // The cell of one reference, or the formula's own.
            _ if cut_everywhere(name) => args.iter().all(|a| self.scalar(a)),
            _ if legacy_array_function(name) => false,
            "INDEX" => {
                // One cell when each index is a number that is not 0, or
                // comes from MATCH, which never gives 0. One index alone
                // does over a reference only.
                let given = |i: usize| match args.get(i) {
                    Some(Expr::Call(name, _)) => name == "MATCH",
                    _ => literal(i).is_some_and(|n| n != 0.),
                };
                let reference = match &args[0] {
                    Expr::Ref(_) => return true,
                    Expr::Range(r) | Expr::SheetRef(_, r) if r.is_single() => return true,
                    Expr::Range(_) | Expr::SheetRef(..) | Expr::External(_) => true,
                    // A name is taken to stand for a reference. Excel 365
                    // adds no `@` over any table reference: a column,
                    // several, the headers, or all of a column.
                    Expr::Name(_) | Expr::SheetName(..) | Expr::Structured(_) => true,
                    _ => false,
                };
                given(1) && if args.len() == 2 { reference } else { given(2) }
            }
            "OFFSET" => {
                let one = |i: usize| match args.get(i) {
                    None | Some(Expr::Empty) => true,
                    Some(Expr::Number(n)) => *n == 1.,
                    _ => false,
                };
                self.scalar(&args[0]) && one(3) && one(4)
            }
            "CHOOSE" | "IF" => args.iter().all(|a| self.scalar(a)),
            // Excel marks these two whatever they choose from.
            "IFS" | "SWITCH" => false,
            "LET" => args.last().is_none_or(|body| self.scalar(body)),
            "XLOOKUP" => {
                let block = |e: &Expr| match e {
                    Expr::Range(r) | Expr::SheetRef(_, r) => r.rows() > 1 && r.cols() > 1,
                    e => self.array_like(e),
                };
                !args.iter().take(3).any(block) && args.get(3).is_none_or(|a| self.scalar(a))
            }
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

    /// What Excel 16.0 for Windows makes of formulas set as the older ones
    /// were (`Range.Formula`), nothing for those it leaves as they are. The
    /// functions of the Analysis ToolPak, `EDATE(A1:A3,1)`, are not here:
    /// Excel leaves them too, and gives `#VALUE!` for a range.
    #[test]
    fn excel_marks_these_and_no_others() {
        let many = |_: Option<SheetId>, _: &str| true;
        let mut wrong = Vec::new();
        for (src, want) in [
            (r#"IFS(A1>5,"a",TRUE,"b")"#, r#"@IFS(A1>5,"a",TRUE,"b")"#),
            ("IFS(A1>5,A1,TRUE,B1)", "@IFS(A1>5,A1,TRUE,B1)"),
            ("SUM(IFS(A1>5,1,TRUE,2))", ""),
            (
                r#"IFS(A1>5,"a",TRUE,"b")&"x""#,
                r#"@IFS(A1>5,"a",TRUE,"b")&"x""#,
            ),
            (
                r#"LEN(IFS(A1>5,"a",TRUE,"b"))"#,
                r#"LEN(@IFS(A1>5,"a",TRUE,"b"))"#,
            ),
            (r#"SWITCH(A1,1,"a","b")"#, r#"@SWITCH(A1,1,"a","b")"#),
            (r#"SWITCH(A1,1,A1:A3,"b")"#, r#"@SWITCH(A1,1,A1:A3,"b")"#),
            (
                r#"LEN(SWITCH(A1,1,"a","b"))"#,
                r#"LEN(@SWITCH(A1,1,"a","b"))"#,
            ),
            ("LET(x,A1,x*2)", ""),
            ("LET(x,A1:A3,SUM(x))", ""),
            ("SUM(LET(x,A1,x*2))", ""),
            ("SUM(LET(a,2,a)+A2)", ""),
            ("SUM(LET(x,A1:A3,x*2))", "SUM(LET(x,A1:A3,@x*2))"),
            ("LAMBDA(n,n+1)(A1)", "@LAMBDA(n,@n+1)(A1)"),
            ("SUM(LAMBDA(n,n+1)(A1))", "SUM(LAMBDA(n,@n+1)(A1))"),
            ("XLOOKUP(1,A1:A3,B1:B3)", ""),
            ("XLOOKUP(1,A1:A3,B1:B3)*2", ""),
            ("XMATCH(1,A1:A3)", ""),
            ("CONCAT(A1:A3)", ""),
            (r#"MAXIFS(A1:A3,B1:B3,">1")"#, ""),
            (r#"REGEXEXTRACT("a1","\d")"#, r#"@REGEXEXTRACT("a1","\d")"#),
            (r#"REGEXTEST("a1","\d")"#, ""),
            (r#"REGEXREPLACE("a1","\d","b")"#, ""),
            (
                r#"LEN(REGEXEXTRACT("a1","\d"))"#,
                r#"LEN(@REGEXEXTRACT("a1","\d"))"#,
            ),
            ("ROW()", ""),
            ("COLUMN()", ""),
            ("$A2*COLUMN()", ""),
            ("ROW(A1)", ""),
            ("COLUMN(A1:B1)", "@COLUMN(A1:B1)"),
            ("INDEX(A1:A5,B1)", "@INDEX(A1:A5,B1)"),
            ("INDEX(A1:A5,2)", ""),
            ("INDEX(A1:A5,MATCH(2,A1:A5,0))", ""),
            ("INDEX(A1:A5,ROW())", "@INDEX(A1:A5,ROW())"),
            ("INDEX(A1:B5,2,B1)", "@INDEX(A1:B5,2,B1)"),
            ("INDEX(A1:B5,2,1)", ""),
            ("SUM(INDEX(A1:A5,B1))", ""),
            ("LEN(INDEX(A1:A5,B1))", "LEN(@INDEX(A1:A5,B1))"),
            ("INDEX(A1:A5,B1)*2", "@INDEX(A1:A5,B1)*2"),
            (r#"INDEX(A1:A5,B1)&"x""#, r#"@INDEX(A1:A5,B1)&"x""#),
            (r#"CHOOSE(1,"a","b")"#, ""),
            ("CHOOSE(1,A1,B1)", ""),
            ("CHOOSE(A1,A1:A3,2)", "@CHOOSE(A1,A1:A3,2)"),
            ("IF(A1>1,A1,B1)", ""),
            (r#"IF(A1>1,"a","b")"#, ""),
            ("IFERROR(A1,0)", ""),
            ("IFNA(A1,0)", ""),
            (r#"INDIRECT("A1")"#, r#"@INDIRECT("A1")"#),
            (r#"INDIRECT("A1")*2"#, r#"@INDIRECT("A1")*2"#),
            (r#"SUM(INDIRECT("A1"))"#, ""),
            ("OFFSET(A1,1,0)", ""),
            ("OFFSET(A1,B1,0)", ""),
            ("OFFSET(A1,B1,0)*2", ""),
            (r#"CELL("type",A1)"#, r#"@CELL("type",A1)"#),
            (r#"CELL("row")"#, r#"@CELL("row")"#),
            (r#"TEXTSPLIT("a b"," ")"#, r#"@TEXTSPLIT("a b"," ")"#),
            (r#"TEXTBEFORE("a b"," ")"#, ""),
            (r#"TEXTJOIN(",",TRUE,A1:A3)"#, ""),
            ("SUBTOTAL(9,A1:A3)", ""),
            ("AGGREGATE(9,6,A1:A3)", ""),
            ("AGGREGATE(14,6,A1:A3,1)", ""),
            ("AGGREGATE(14,6,A1:A3*2,1)", ""),
            ("FREQUENCY(A1:A3,2)", "@FREQUENCY(A1:A3,2)"),
            ("SUM(FREQUENCY(A1:A3,{2,4}))", ""),
            ("MMULT(A1,B1)", "@MMULT(A1,B1)"),
            ("MDETERM(A1:B2)", ""),
            ("SUMPRODUCT(A1:A3*B1:B3)", ""),
            ("MIRR({-12,3,9},0.1,0.12)", ""),
            ("FVSCHEDULE(1,{0.09,0.11,0.1})", ""),
            ("NOSUCHFUNCTION()", "@NOSUCHFUNCTION()"),
            ("NOSUCHNAME", "@NOSUCHNAME"),
            ("NOSUCHNAME*2", "@NOSUCHNAME*2"),
            ("TRANSPOSE(A1)", "@TRANSPOSE(A1)"),
            ("RANDARRAY()", "@RANDARRAY()"),
            ("UNIQUE(A1:A3)", "@UNIQUE(A1:A3)"),
            ("SUM(UNIQUE(A1:A3))", ""),
            ("SORT(A1:A3)", "@SORT(A1:A3)"),
            ("FILTER(A1:A3,B1:B3>1)", "@FILTER(A1:A3,B1:B3>1)"),
            ("TAKE(A1:A3,1)", "@TAKE(A1:A3,1)"),
            ("VSTACK(A1,B1)", "@VSTACK(A1,B1)"),
            ("MAP(A1:A3,LAMBDA(x,x))", "@MAP(A1:A3,LAMBDA(x,x))"),
            ("SUM(MAP(A1:A3,LAMBDA(x,x)))", ""),
            (
                "REDUCE(0,A1:A3,LAMBDA(a,b,a+b))",
                "@REDUCE(0,A1:A3,LAMBDA(a,b,@a+@b))",
            ),
            (
                "BYROW(A1:A3,LAMBDA(r,SUM(r)))",
                "@BYROW(A1:A3,LAMBDA(r,SUM(r)))",
            ),
            (
                "MAKEARRAY(1,1,LAMBDA(r,c,1))",
                "@MAKEARRAY(1,1,LAMBDA(r,c,1))",
            ),
            ("VLOOKUP(A1,A1:B3,2,FALSE)", ""),
            (
                "VLOOKUP(A1:A2,A1:B3,2,FALSE)",
                "VLOOKUP(@A1:A2,A1:B3,2,FALSE)",
            ),
            ("HLOOKUP(A1,A1:B3,2,FALSE)", ""),
            ("LOOKUP(1,A1:A3)", ""),
            ("LINEST(A1:A3)", "@LINEST(A1:A3)"),
            ("TREND(A1:A3)", "@TREND(A1:A3)"),
            ("MODE.MULT(A1:A3)", "@MODE.MULT(A1:A3)"),
            ("MUNIT(1)", "@MUNIT(1)"),
            ("SUM(MUNIT(2))", ""),
            ("SEQUENCE(1)", "@SEQUENCE(1)"),
            (r#"GETPIVOTDATA("a",A1)"#, ""),
            (r#"HYPERLINK("a","b")"#, ""),
            ("TODAY()", ""),
            ("NOW()", ""),
            ("RAND()", ""),
            ("RANDBETWEEN(1,2)", ""),
            ("ISOMITTED(A1)", ""),
            (r#"FIELDVALUE(A1,"x")"#, r#"@FIELDVALUE(A1,"x")"#),
            (r#"STOCKHISTORY("a",1)"#, r#"@STOCKHISTORY("a",1)"#),
            (r#"IMAGE("a")"#, ""),
            ("ARRAYTOTEXT(A1:A3)", ""),
            ("VALUETOTEXT(A1)", ""),
            ("GROUPBY(A1:A3,B1:B3,SUM)", "@GROUPBY(A1:A3,B1:B3,SUM)"),
            ("PERCENTOF(A1:A2,A1:A3)", ""),
            ("TRIMRANGE(A1:A3)", "@TRIMRANGE(A1:A3)"),
            ("(A1:A3)", "(@A1:A3)"),
            ("-A1:A3", "-@A1:A3"),
            (r#"A1:A3&"x""#, r#"@A1:A3&"x""#),
            ("WORKDAY(A1,A2)", ""),
            ("NETWORKDAYS(A1,A2)", ""),
            ("YEARFRAC(A1,A2)", ""),
            ("SUMIFS(A1:A3,B1:B3,A1:A3)", "SUMIFS(A1:A3,B1:B3,@A1:A3)"),
            ("AVERAGEIF(A1:A3,A1)", ""),
            ("COUNTIFS(A1:A3,A1)", ""),
            ("RANK.EQ(A1,A1:A3)", ""),
            ("PERCENTILE(A1:A3,0.5)", ""),
            (
                "PERCENTILE(IF(A1:A3>1,A1:A3),0.5)",
                "PERCENTILE(IF(@A1:A3>1,A1:A3),0.5)",
            ),
            (
                r#"SUBSTITUTE(A1:A3,"a","b")"#,
                r#"SUBSTITUTE(@A1:A3,"a","b")"#,
            ),
            ("IF(A1:A3,1,2)", "IF(@A1:A3,1,2)"),
            ("AND(A1:A3)", ""),
            ("NOT(A1:A3)", "NOT(@A1:A3)"),
            ("TYPE(A1:A3)", "TYPE(@A1:A3)"),
            ("T(A1:A3)", ""),
            ("AREAS(A1:A3)", ""),
            ("ROWS(A1:A3)", ""),
            ("SHEET()", ""),
            ("FORMULATEXT(A1)", ""),
            ("FORMULATEXT(A1:A3)", "@FORMULATEXT(A1:A3)"),
            ("ISFORMULA(A1)", ""),
            ("ISFORMULA(A1:A3)", "@ISFORMULA(A1:A3)"),
            ("ISREF(A1:A3)", ""),
            ("PHONETIC(A1:A3)", ""),
            (
                "INDEX(A1:A5,MATCH(2,A1:A5,0)+1)",
                "@INDEX(A1:A5,MATCH(2,A1:A5,0)+1)",
            ),
            ("INDEX(A1:A5,1+1)", "@INDEX(A1:A5,1+1)"),
            ("INDEX(A1:A5,COUNTA(A1:A5))", "@INDEX(A1:A5,COUNTA(A1:A5))"),
            ("INDEX(A1:A5,SUM(B1:B2))", "@INDEX(A1:A5,SUM(B1:B2))"),
            ("INDEX(A1:A5,ABS(2))", "@INDEX(A1:A5,ABS(2))"),
            ("INDEX(A1:A5,MAX(1,2))", "@INDEX(A1:A5,MAX(1,2))"),
            ("INDEX(A1:A5,IF(A1>1,1,2))", "@INDEX(A1:A5,IF(A1>1,1,2))"),
            (
                "INDEX(A1:A5,XMATCH(2,A1:A5))",
                "@INDEX(A1:A5,XMATCH(2,A1:A5))",
            ),
            (
                "INDEX(A1:A5,MATCH(A1:A2,A1:A5,0))",
                "INDEX(A1:A5,MATCH(@A1:A2,A1:A5,0))",
            ),
            ("INDEX(A1:B5,MATCH(2,A1:A5,0),MATCH(2,A1:B1,0))", ""),
            ("INDEX(A1:B5,MATCH(2,A1:A5,0),2)", ""),
            (
                "INDEX(A1:B5,MATCH(2,A1:A5,0),B1)",
                "@INDEX(A1:B5,MATCH(2,A1:A5,0),B1)",
            ),
            (
                "INDEX(A1:B5,MATCH(2,A1:A5,0),0)",
                "@INDEX(A1:B5,MATCH(2,A1:A5,0),0)",
            ),
            (
                "INDEX(A1:B5,MATCH(2,A1:A5,0),COLUMN())",
                "@INDEX(A1:B5,MATCH(2,A1:A5,0),COLUMN())",
            ),
            ("INDEX(A1:B5,MATCH(2,A1:A5,0))", ""),
            ("INDEX(A1:B5,2)", ""),
            ("INDEX(A1:B5,,2)", "@INDEX(A1:B5,,2)"),
            ("INDEX(A1:B1,,2)", "@INDEX(A1:B1,,2)"),
            ("INDEX(A1:A5,,1)", "@INDEX(A1:A5,,1)"),
            ("INDEX(A1:A5,)", "@INDEX(A1:A5,)"),
            ("INDEX(A1:A5,-1)", "@INDEX(A1:A5,-1)"),
            ("INDEX(A1:A5,TRUE)", "@INDEX(A1:A5,TRUE)"),
            (r#"INDEX(A1:A5,"2")"#, r#"@INDEX(A1:A5,"2")"#),
            ("INDEX(A:A,MATCH(2,A:A,0))", ""),
            (
                "INDEX($A$1:$A$5,ROWS(A$1:A2))",
                "@INDEX($A$1:$A$5,ROWS(A$1:A2))",
            ),
            ("INDEX(A1:A5,INT(2))", "@INDEX(A1:A5,INT(2))"),
            (
                "INDEX(A1:A5,VLOOKUP(1,A1:B5,2,0))",
                "@INDEX(A1:A5,VLOOKUP(1,A1:B5,2,0))",
            ),
            (
                "INDEX(A1:A5,SMALL(B1:B3,1))",
                "@INDEX(A1:A5,SMALL(B1:B3,1))",
            ),
            ("INDEX(A1:A5,(MATCH(2,A1:A5,0)))", ""),
            (
                "INDEX(A1:A5,IFERROR(MATCH(2,A1:A5,0),1))",
                "@INDEX(A1:A5,IFERROR(MATCH(2,A1:A5,0),1))",
            ),
            (
                "INDEX(A1:A5,RANDBETWEEN(1,3))",
                "@INDEX(A1:A5,RANDBETWEEN(1,3))",
            ),
            (
                "INDEX(A1:A5,COLUMNS(A1:B1))",
                "@INDEX(A1:A5,COLUMNS(A1:B1))",
            ),
            ("INDEX(A1:A5,COLUMN(A1))", "@INDEX(A1:A5,COLUMN(A1))"),
            ("INDEX(A1:A5,ROW(A2))", "@INDEX(A1:A5,ROW(A2))"),
            (r#"INDEX(A1:A5,LEN("ab"))"#, r#"@INDEX(A1:A5,LEN("ab"))"#),
            ("INDEX(A1:A5,2,1)", ""),
            ("INDEX(A1:A5,2,B1)", "@INDEX(A1:A5,2,B1)"),
            ("INDEX((A1:A5,B1:B5),2,1,2)", ""),
            ("INDEX((A1:A5,B1:B5),2,1,B1)", ""),
            ("INDEX({1,2,3},2)", "@INDEX({1,2,3},2)"),
            ("INDEX({1,2,3},B1)", "@INDEX({1,2,3},B1)"),
            (
                "INDEX({1,2,3},MATCH(2,A1:A5,0))",
                "@INDEX({1,2,3},MATCH(2,A1:A5,0))",
            ),
            ("INDEX(A1:A5*2,2)", "@INDEX(A1:A5*2,2)"),
            ("INDEX(A1,1)", ""),
            ("INDEX(A1,B1)", ""),
            ("SUM(INDEX(A1:A5,B1):A5)", ""),
            ("ROW()*2", ""),
            ("ROW(A1)*2", ""),
            ("LEN(ROW())", ""),
            ("LEN(ROW(A1))", ""),
            ("SUM(ROW())", ""),
            ("SUM(ROW(A1))", ""),
            (r#"CELL("type",A1)&"x""#, r#"@CELL("type",A1)&"x""#),
            (r#"LEN(CELL("type",A1))"#, r#"LEN(@CELL("type",A1))"#),
            (r#"SUM(CELL("row"))"#, r#"SUM(@CELL("row"))"#),
            ("OFFSET(A1,1,0,B1,1)", "@OFFSET(A1,1,0,B1,1)"),
            ("OFFSET(A1,1,0,2,1)", "@OFFSET(A1,1,0,2,1)"),
            ("OFFSET(A1:A2,1,0)", "@OFFSET(A1:A2,1,0)"),
            ("OFFSET(A1,A1:A2,0)", "OFFSET(A1,@A1:A2,0)"),
            ("OFFSET(A1,MATCH(2,A1:A5,0),0)", ""),
            ("LEN(OFFSET(A1,1,0))", ""),
            (
                r#"IF(A1>1,INDEX(A1:A5,B1),"")"#,
                r#"@IF(A1>1,INDEX(A1:A5,B1),"")"#,
            ),
            (
                r#"IF(ISERROR(INDEX(A1:A5,B1)),"",1)"#,
                r#"IF(ISERROR(@INDEX(A1:A5,B1)),"",1)"#,
            ),
            (
                r#"IFERROR(INDEX(A1:A5,B1),"")"#,
                r#"IFERROR(@INDEX(A1:A5,B1),"")"#,
            ),
            (r#"IFERROR(INDEX(A1:A5,MATCH(2,A1:A5,0)),"")"#, ""),
            (r#"IF(A1>1,A1:A3,"")"#, r#"@IF(A1>1,A1:A3,"")"#),
            (
                r#"CHOOSE(2,A1,INDIRECT("A1"))"#,
                r#"@CHOOSE(2,A1,INDIRECT("A1"))"#,
            ),
            (
                r#"IF(A1>1,INDIRECT("A1"),1)"#,
                r#"@IF(A1>1,INDIRECT("A1"),1)"#,
            ),
            ("SWITCH(1,1,2)*2", "@SWITCH(1,1,2)*2"),
            ("SUM(SWITCH(1,1,2))", ""),
            ("IFS(TRUE,1)", "@IFS(TRUE,1)"),
            (r#"CELL("contents",A1:A3)"#, r#"@CELL("contents",A1:A3)"#),
            (r#"INFO("release")"#, ""),
            ("LET(x,A1:A3,x)", "@LET(x,A1:A3,x)"),
            ("LET(x,A1:A3,x*2)", "LET(x,A1:A3,@x*2)"),
            ("LET(x,A1*2,x)", ""),
            ("LET(x,SUM(A1:A3),x+1)", ""),
            ("LET(f,LAMBDA(a,a*2),f(3))", "@LET(f,LAMBDA(a,@a*2),f(3))"),
            ("SUM(LET(x,SUM(A1:A3),x+1))", ""),
            ("LEN(LET(x,A1,x))", ""),
            ("LEN(LET(x,A1:A3,x))", "LEN(@LET(x,A1:A3,x))"),
            ("LAMBDA(a,b,a+b)(1,2)", "@LAMBDA(a,b,@a+@b)(1,2)"),
            ("Foo(1)", "@Foo(1)"),
            ("LEN(XLOOKUP(1,A1:A3,B1:B3))", ""),
            ("XLOOKUP(A1:A2,A1:A3,B1:B3)", "XLOOKUP(@A1:A2,A1:A3,B1:B3)"),
            ("XLOOKUP(1,A1:A3,A1:B3)", "@XLOOKUP(1,A1:A3,A1:B3)"),
            (r#"TEXTBEFORE(A1:A3," ")"#, r#"TEXTBEFORE(@A1:A3," ")"#),
            (r#"REGEXTEST(A1:A3,"a")"#, r#"REGEXTEST(@A1:A3,"a")"#),
            (r#"REGEXEXTRACT(A1:A3,"a")"#, r#"@REGEXEXTRACT(@A1:A3,"a")"#),
            ("INDEX(A1:A5,B1:B3)", "@INDEX(A1:A5,@B1:B3)"),
            ("INDEX(A1:A5,A1:A2+1)", "@INDEX(A1:A5,@A1:A2+1)"),
            ("SUM(INDEX(A1:A5,B1:B3))", "SUM(INDEX(A1:A5,@B1:B3))"),
            ("SUM(INDEX(A1:A5,A1:A2+1))", "SUM(INDEX(A1:A5,@A1:A2+1))"),
            ("INDEX(A1:A5,ROW(A1:A3))", "@INDEX(A1:A5,@ROW(A1:A3))"),
            ("INDEX(A1:A5,LEN(A1:A3))", "@INDEX(A1:A5,LEN(@A1:A3))"),
            (
                "INDEX(A1:A5*2,MATCH(2,A1:A5,0))",
                "@INDEX(A1:A5*2,MATCH(2,A1:A5,0))",
            ),
            ("INDEX(LEN(A1:A5),2)", "@INDEX(LEN(A1:A5),2)"),
            (
                "INDEX(A1:B5,MATCH(1,(A1:A5=1)*(B1:B5=1),0))",
                "INDEX(A1:B5,MATCH(1,(@A1:A5=1)*(@B1:B5=1),0))",
            ),
            (
                "MATCH(1,(A1:A5=1)*(B1:B5=1),0)",
                "MATCH(1,(@A1:A5=1)*(@B1:B5=1),0)",
            ),
            ("MATCH(1,INDEX((A1:A5=1)*(B1:B5=1),0),0)", ""),
            ("INDEX(A1:A5,MATCH(1,INDEX((A1:A5=1)*(B1:B5=1),0),0))", ""),
            (r#"TEXTAFTER(A1:A3," ")"#, r#"TEXTAFTER(@A1:A3," ")"#),
            ("VALUETOTEXT(A1:A3)", "VALUETOTEXT(@A1:A3)"),
            ("ARRAYTOTEXT(A1:A3*2)", ""),
            ("XMATCH(A1:A2,A1:A3)", "XMATCH(@A1:A2,A1:A3)"),
            ("XMATCH(1,A1:A3*1)", ""),
            (
                "XLOOKUP(A1,A1:A3&B1:B3,B1:B3)",
                "@XLOOKUP(A1,A1:A3&B1:B3,B1:B3)",
            ),
            (
                "XLOOKUP(1,A1:A3,B1:B3,A1:A2)",
                "@XLOOKUP(1,A1:A3,B1:B3,A1:A2)",
            ),
            (r#"XLOOKUP(1,A1:A3,B1:B3,"none")"#, ""),
            ("XLOOKUP(1,A1:C1,A2:C2)", ""),
            ("XLOOKUP(1,A1:A3,A1:C1)", ""),
            ("XLOOKUP(1,A:A,B:B)", ""),
            ("SUM(XLOOKUP(1,A1:A3,A1:B3))", ""),
            (
                "LEN(XLOOKUP(1,A1:A3,A1:B3))",
                "LEN(@XLOOKUP(1,A1:A3,A1:B3))",
            ),
            ("SORT(A1:A3*2)", "@SORT(A1:A3*2)"),
            ("FILTER(A1:A3*2,B1:B3>1)", "@FILTER(A1:A3*2,B1:B3>1)"),
            ("UNIQUE(A1:A3*2)", "@UNIQUE(A1:A3*2)"),
            ("TOCOL(A1:A3*2)", "@TOCOL(A1:A3*2)"),
            ("SEQUENCE(A1:A3)", "@SEQUENCE(@A1:A3)"),
            ("TAKE(A1:A3,B1:B2)", "@TAKE(A1:A3,@B1:B2)"),
            ("TAKE(A1:A3*2,1)", "@TAKE(A1:A3*2,1)"),
            (r#"TEXTSPLIT(A1:A3,",")"#, r#"@TEXTSPLIT(@A1:A3,",")"#),
            ("TEXTSPLIT(A1,B1:B2)", "@TEXTSPLIT(A1,@B1:B2)"),
            ("VSTACK(A1:A3*2,1)", "@VSTACK(A1:A3*2,1)"),
            ("SUM(VSTACK(A1:A3*2,1))", ""),
            ("MAP(A1:A3*2,LAMBDA(x,x+1))", "@MAP(A1:A3*2,LAMBDA(x,@x+1))"),
            (
                "SUM(MAP(A1:A3*2,LAMBDA(x,x+1)))",
                "SUM(MAP(A1:A3*2,LAMBDA(x,@x+1)))",
            ),
            (
                "REDUCE(0,A1:A3*2,LAMBDA(a,b,a+b))",
                "@REDUCE(0,A1:A3*2,LAMBDA(a,b,@a+@b))",
            ),
            (
                "SUM(REDUCE(0,A1:A3,LAMBDA(a,b,a+b)))",
                "SUM(REDUCE(0,A1:A3,LAMBDA(a,b,@a+@b)))",
            ),
            (
                "SCAN(0,A1:A3,LAMBDA(a,b,a+b))",
                "@SCAN(0,A1:A3,LAMBDA(a,b,@a+@b))",
            ),
            (
                "LEN(REDUCE(0,A1:A3,LAMBDA(a,b,a)))",
                "LEN(@REDUCE(0,A1:A3,LAMBDA(a,b,a)))",
            ),
            ("LET(x,A1:A3*2,x)", "LET(x,@A1:A3*2,x)"),
            ("LET(x,A1:A3*2,SUM(x))", "LET(x,@A1:A3*2,SUM(x))"),
            ("LET(x,A1:A3*2,x+1)", "LET(x,@A1:A3*2,x+1)"),
            ("LET(x,ROW(A1:A3),SUM(x))", "LET(x,@ROW(A1:A3),SUM(x))"),
            ("LET(x,ROW(A1:A3),x+1)", "LET(x,@ROW(A1:A3),x+1)"),
            ("LET(x,A1:A3,LEN(x))", "LET(x,A1:A3,LEN(@x))"),
            ("LET(x,A1:A3,y,x*2,SUM(y))", "LET(x,A1:A3,y,@x*2,SUM(y))"),
            ("LET(x,A1:A3,IF(x>1,1,2))", "LET(x,A1:A3,IF(@x>1,1,2))"),
            ("LET(x,A1:A3,MAX(x)-MIN(x))", ""),
            ("LET(x,INDEX(A1:A3,B1),x+1)", "LET(x,INDEX(A1:A3,B1),@x+1)"),
            ("LET(x,INDEX(A1:A3,B1),x)", "@LET(x,INDEX(A1:A3,B1),x)"),
            (r#"LET(x,INDIRECT("A1"),x)"#, r#"@LET(x,INDIRECT("A1"),x)"#),
            ("LET(x,SEQUENCE(3),x)", "@LET(x,SEQUENCE(3),x)"),
            ("LET(x,SEQUENCE(3),x*2)", "LET(x,SEQUENCE(3),@x*2)"),
            ("LET(x,SEQUENCE(3),SUM(x))", ""),
            (
                "LET(x,SEQUENCE(3),SUM(x*2))",
                "LET(x,SEQUENCE(3),SUM(@x*2))",
            ),
            ("LET(x,B1,y,x*2,x+y)", ""),
            ("LET(x,B1,A1:A3)", "@LET(x,B1,A1:A3)"),
            ("LET(x,B1,A1:A3*x)", "LET(x,B1,@A1:A3*x)"),
            ("LET(x,B1,SUM(A1:A3*x))", "LET(x,B1,SUM(@A1:A3*x))"),
            ("LET(x,B1,SEQUENCE(3))", "@LET(x,B1,SEQUENCE(3))"),
            ("LET(x,Foo,x*2)", "LET(x,Foo,@x*2)"),
            ("LET(x,{1,2,3},x*2)", "LET(x,{1,2,3},@x*2)"),
            ("LET(x,{1,2,3},SUM(x*2))", "LET(x,{1,2,3},SUM(@x*2))"),
            ("LET(x,LEN(A1:A3),x)", "LET(x,LEN(@A1:A3),x)"),
            (
                "LET(f,LAMBDA(a,a+1),SUM(f(A1)))",
                "LET(f,LAMBDA(a,@a+1),SUM(f(A1)))",
            ),
            ("LAMBDA(a,SUM(a))(A1:A3)", "@LAMBDA(a,SUM(a))(A1:A3)"),
            ("LAMBDA(a,LEN(a))(A1:A3)", "@LAMBDA(a,LEN(@a))(A1:A3)"),
            ("LAMBDA(a,A1:A3)(1)", "@LAMBDA(a,A1:A3)(1)"),
            ("LAMBDA(a,IF(a>1,a,2))(1)", "@LAMBDA(a,IF(@a>1,a,2))(1)"),
            (
                "MAP(A1:A3,LAMBDA(x,LEN(x)))",
                "@MAP(A1:A3,LAMBDA(x,LEN(@x)))",
            ),
            (
                r#"MAP(A1:A3,LAMBDA(x,IF(x>1,"a","b")))"#,
                r#"@MAP(A1:A3,LAMBDA(x,IF(@x>1,"a","b")))"#,
            ),
            (
                r#"MAP(A1:A3,LAMBDA(x,x&"a"))"#,
                r#"@MAP(A1:A3,LAMBDA(x,@x&"a"))"#,
            ),
            (
                "BYROW(A1:B3,LAMBDA(r,MAX(r)-MIN(r)))",
                "@BYROW(A1:B3,LAMBDA(r,MAX(r)-MIN(r)))",
            ),
            (
                "BYROW(A1:B3,LAMBDA(r,SUM(r*2)))",
                "@BYROW(A1:B3,LAMBDA(r,SUM(@r*2)))",
            ),
            (
                r#"REGEXREPLACE(A1:A3,"a","b")"#,
                r#"REGEXREPLACE(@A1:A3,"a","b")"#,
            ),
            ("REGEXEXTRACT(A1,B1:B2)", "@REGEXEXTRACT(A1,@B1:B2)"),
            (
                r#"LEN(TEXTSPLIT("a b"," "))"#,
                r#"LEN(@TEXTSPLIT("a b"," "))"#,
            ),
            ("LEN(SEQUENCE(3))", "LEN(@SEQUENCE(3))"),
            ("LEN(UNIQUE(A1:A3))", "LEN(@UNIQUE(A1:A3))"),
            ("LEN(FILTER(A1:A3,B1:B3>1))", "LEN(@FILTER(A1:A3,B1:B3>1))"),
            ("ABS(TRANSPOSE(A1:A3))", "ABS(@TRANSPOSE(@A1:A3))"),
            ("SEQUENCE(3)*2", "@SEQUENCE(3)*2"),
            (r#"UNIQUE(A1:A3)&"x""#, r#"@UNIQUE(A1:A3)&"x""#),
            ("IF(SEQUENCE(3)>1,1,2)", "@IF(SEQUENCE(3)>1,1,2)"),
            ("MAX(LEN(SEQUENCE(3)))", ""),
            ("RANDARRAY(2)*A1", "@RANDARRAY(2)*A1"),
            ("TAKE(A1:A3,1)*2", "@TAKE(A1:A3,1)*2"),
            (r#"CHOOSECOLS(A1:B3,1)&"x""#, r#"@CHOOSECOLS(A1:B3,1)&"x""#),
            ("MMULT(A1,B1)*2", "@MMULT(A1,B1)*2"),
            ("FREQUENCY(A1:A3,2)*2", "@FREQUENCY(A1:A3,2)*2"),
            ("LINEST(A1:A3)*2", "@LINEST(A1:A3)*2"),
            ("INDEX(LINEST(A1:A3),1)", "@INDEX(LINEST(A1:A3),1)"),
            ("INDEX(LINEST(A1:A3),1,2)", ""),
            ("SUM(LINEST(A1:A3))", ""),
            ("ROW(A1:A3)*2", "@ROW(A1:A3)*2"),
            ("ROW(A:A)", "@ROW(A:A)"),
            ("ROW(1:1)", "@ROW(1:1)"),
            ("COLUMN(A:A)", "@COLUMN(A:A)"),
            ("COLUMN(1:1)", "@COLUMN(1:1)"),
            ("ROW(Foo)", "@ROW(Foo)"),
            (r#"ROW(INDIRECT("1:3"))"#, r#"@ROW(INDIRECT("1:3"))"#),
            (
                r#"SUM(ROW(INDIRECT("1:3")))"#,
                r#"SUM(@ROW(INDIRECT("1:3")))"#,
            ),
            ("SUMPRODUCT(ROW(A1:A3))", ""),
            ("ROW(OFFSET(A1,1,0))", ""),
            ("ROW(INDEX(A1:A3,2))", ""),
            ("WORKDAY(A1:A3,1)", ""),
            ("NETWORKDAYS(A1:A3,A2)", ""),
            ("GCD(A1:A3)", ""),
            ("FACTDOUBLE(A1:A3)", ""),
            ("BESSELJ(A1:A3,2)", ""),
            ("MULTINOMIAL(A1:A3)", ""),
            ("IMAGE(A1:A3)", "IMAGE(@A1:A3)"),
            ("N(A1:A3*2)", "N(@A1:A3*2)"),
            (r#"T(A1:A3&"x")"#, r#"T(@A1:A3&"x")"#),
            ("TYPE(A1)", ""),
            ("TYPE({1,2})", ""),
            ("ISREF(A1)", ""),
            (
                r#"CELL("address",INDEX(A1:A3,B1))"#,
                r#"@CELL("address",INDEX(A1:A3,B1))"#,
            ),
            ("FORMULATEXT(Foo)", "@FORMULATEXT(Foo)"),
            (r#"HYPERLINK("a",A1:A3)"#, r#"HYPERLINK("a",@A1:A3)"#),
            ("ISFORMULA(Foo)", "@ISFORMULA(Foo)"),
            ("SHEET(A1:A3)", ""),
            ("SHEETS()", ""),
            ("AREAS((A1:A3,B1))", ""),
            ("ISBLANK(A1:A3)", "ISBLANK(@A1:A3)"),
            ("ERROR.TYPE(A1:A3)", "ERROR.TYPE(@A1:A3)"),
            ("SWITCH(A1:A3,1,2)", "@SWITCH(@A1:A3,1,2)"),
            ("IFS(A1:A3>1,2)", "@IFS(@A1:A3>1,2)"),
            ("SUM(IFS(A1:A3>1,2))", "SUM(IFS(@A1:A3>1,2))"),
            ("SUM(IFS(TRUE,A1:A3))", ""),
            (r#"SUM(CELL("row",A1:A3))"#, r#"SUM(@CELL("row",A1:A3))"#),
            (r#"MAX(CELL("row"),1)"#, r#"MAX(@CELL("row"),1)"#),
            ("SUM(FORMULATEXT(A1:A3))", "SUM(@FORMULATEXT(A1:A3))"),
            ("CONCAT(FORMULATEXT(A1:A3))", "CONCAT(@FORMULATEXT(A1:A3))"),
            ("SUM(ISFORMULA(A1:A3)*1)", "SUM(@ISFORMULA(A1:A3)*1)"),
            ("SUMPRODUCT(--ISFORMULA(A1:A3))", ""),
            ("SUMPRODUCT(LEN(A1:A3))", ""),
            (
                "SUMPRODUCT(IF(A1:A3>1,1,0))",
                "SUMPRODUCT(IF(@A1:A3>1,1,0))",
            ),
            ("SUMPRODUCT(MATCH(A1:A3,B1:B3,0))", ""),
            ("SUMPRODUCT(SUMIF(A1:A3,B1:B3,A1:A3))", ""),
            ("SUMPRODUCT(INDEX(A1:A3,B1))", ""),
            ("SUMPRODUCT(IFS(TRUE,A1:A3))", ""),
            (r#"SUMPRODUCT(CELL("row"))"#, ""),
        ] {
            let (expr, spans) =
                parse_spanned(src, &|_| None).unwrap_or_else(|e| panic!("{src:?}: {e}"));
            let got = with_implicit_intersections(src, &expr, &spans, &many);
            if got.as_deref().unwrap_or("") != want {
                wrong.push(format!("{src}: {got:?}, not {want:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
