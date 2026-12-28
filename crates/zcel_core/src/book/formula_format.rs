//! The number format Excel gives a cell when a formula is entered in it.
//!
//! Two rules make it, both read off Excel 365 by typing some ten thousand
//! formulas (`tools/oracle/windows/formula-formats.ps1`; the results are in
//! `tests/oracle/formula-formats/`).
//!
//! The first goes by what is written. A reference has its cell's format, a
//! sum and a difference that of their first operand with one, SUM, ROUND
//! and a few others that of their arguments, and functions such as DATE and
//! PMT one of their own. A product or a quotient has none, nor has a date
//! added to a date.
//!
//! The second goes by what is calculated, and comes before the first where a
//! formula ends in an operator. Its formats come from cells alone, stay with
//! what functions make of the cells, and meet in the operators: money times
//! a number is money, money by money is a number, a date and a time are a
//! date with its time, and a percentage or a plain number shows the decimals
//! its value has.

use super::{Addr, Book};
use crate::entry::EntryLocale;
use crate::formula::{BinaryOp, Expr, UnaryOp};
use crate::{CellError, CellRange, CellRef, CellValue, NumberFormat, SheetId};

const LOCALE: EntryLocale = EntryLocale::EN_US;
const MONEY: &str = LOCALE.currency_formats[1];
const WHOLE_MONEY: &str = LOCALE.currency_formats[0];
/// The locale's short date, which files have as the built-in format 14.
const DATE: &str = LOCALE.short_date;
const DATE_AND_TIME: &str = LOCALE.date_and_time;

/// The format of its own a function gives, whatever its arguments are.
fn format_of_function(name: &str) -> Option<NumberFormat> {
    let code = match name {
        "PMT" | "FV" | "PV" | "IPMT" | "PPMT" | "NPV" | "SLN" | "SYD" | "DB" | "DDB" | "VDB" => {
            MONEY
        }
        "IRR" | "MIRR" | "RATE" => "0%",
        "DATE" | "TODAY" => DATE,
        "NOW" => DATE_AND_TIME,
        "TIME" => "h:mm AM/PM",
        _ => return None,
    };
    Some(NumberFormat::new(code))
}

/// Whether the first rule sees through a function to its arguments.
fn passes_on(name: &str) -> bool {
    matches!(
        name,
        "SUM"
            | "MAX"
            | "MIN"
            | "AVERAGE"
            | "MEDIAN"
            | "ROUND"
            | "ROUNDUP"
            | "ROUNDDOWN"
            | "INT"
            | "TRUNC"
            | "MOD"
    )
}

/// What the formats of the second rule are told apart by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Date,
    DateTime,
    Time,
    Money,
    Percent,
    Scientific,
    Fraction,
    Number,
    Text,
}

impl Kind {
    fn of(format: &NumberFormat) -> Self {
        match format.shows_date_and_time() {
            (true, true) => return Self::DateTime,
            (true, false) => return Self::Date,
            (false, true) => return Self::Time,
            (false, false) => {}
        }
        let code = bare(format.code());
        if code.contains(['$', '\u{20ac}', '\u{a3}', '\u{a5}']) {
            Self::Money
        } else if format.is_percent() {
            Self::Percent
        } else if code.contains("E+") || code.contains("E-") {
            Self::Scientific
        } else if code.contains("?/") {
            Self::Fraction
        } else if format.is_text() {
            Self::Text
        } else {
            Self::Number
        }
    }

    fn is_date(self) -> bool {
        matches!(self, Self::Date | Self::DateTime)
    }

    /// Whether it stands against other kinds in a product.
    fn is_strong(self) -> bool {
        matches!(self, Self::Date | Self::DateTime | Self::Time | Self::Money)
    }
}

/// A format's code without the text in it, and with `[$€-2]` as its symbol.
fn bare(code: &str) -> String {
    let code = &crate::format::unquoted_currency(code);
    let mut out = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => while chars.next().is_some_and(|c| c != '"') {},
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                if let Some(symbol) = inside.strip_prefix('$') {
                    let symbol = symbol.split('-').next().unwrap_or_default();
                    if !symbol.is_empty() {
                        out.push('$');
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// The code without the text a format writes beside its numbers, such as
/// the unit of `0.000 "kg"`.
fn without_text(format: &NumberFormat) -> NumberFormat {
    let code = format.code();
    if !code.contains('"') {
        return format.clone();
    }
    let kept: String = code.split('"').step_by(2).collect();
    NumberFormat::new(kept.trim())
}

/// The decimals a format of numbers shows.
fn decimals_of(format: &NumberFormat) -> usize {
    if matches!(
        Kind::of(format),
        Kind::Number | Kind::Percent | Kind::Money | Kind::Scientific
    ) {
        let code = bare(format.code());
        let first = code.split(';').next().unwrap_or_default();
        let digits = first.split_once('.').map_or("", |(_, after)| after);
        let digit = |c: &char| matches!(c, '0' | '#' | '?');
        digits.chars().take_while(digit).count()
    } else {
        0
    }
}

/// `format` with `decimals` decimals. The built-in formats of money stay as
/// they are, but that the one without decimals becomes the one with two.
fn with_decimals(format: &NumberFormat, decimals: usize) -> NumberFormat {
    if format.code().contains("[Red]") {
        let whole = crate::format::unquoted_currency(format.code()) == WHOLE_MONEY;
        return match whole && decimals > 0 {
            true => NumberFormat::new(MONEY),
            false => format.clone(),
        };
    }
    let format = match Kind::of(format) {
        Kind::Number | Kind::Percent => without_text(format),
        _ => format.clone(),
    };
    let more = decimals as i32 - decimals_of(&format) as i32;
    if more == 0 {
        return format;
    }
    let Some(changed) = format.with_decimals(more) else {
        return format;
    };
    // The dash accounting formats show for zero stands before as many
    // places as the numbers have decimals.
    let dash = "\"-\"?";
    if !format.code().contains(dash) {
        return changed;
    }
    let sections = format.code().split(';').zip(changed.code().split(';'));
    let sections: Vec<String> = sections
        .map(|(old, new)| match old.split_once(dash) {
            Some((before, after)) => {
                let after = after.trim_start_matches('?');
                format!("{before}\"-\"{}{after}", "?".repeat(decimals))
            }
            None => new.to_owned(),
        })
        .collect();
    NumberFormat::new(sections.join(";"))
}

/// The decimals of a number's fifteen digits.
fn decimals_of_value(n: f64) -> usize {
    if n == 0. || !n.is_finite() {
        return 0;
    }
    let written = format!("{:.14e}", n.abs());
    let (digits, power) = written.split_once('e').unwrap_or((&written, "0"));
    let digits = digits.trim_end_matches('0');
    let after = digits.split_once('.').map_or(0, |(_, d)| d.len()) as i32;
    let power: i32 = power.parse().unwrap_or(0);
    (after - power).clamp(0, 30) as usize
}

/// Why the first rule has no format for a part of a formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Without {
    /// Nothing in it has one.
    Nothing,
    /// An operator other than `+` and `-` takes it away.
    Operator,
    /// Two dates met.
    Dates,
}

/// What the first rule says of a part of a formula.
#[derive(Debug, Clone)]
struct Written {
    format: Result<NumberFormat, Without>,
    /// Whether an operator that takes formats away is inside, and whether
    /// inside a function that passes on its arguments' formats.
    operator: bool,
    in_function: bool,
    /// Whether there is a date in it, seen or not.
    dated: bool,
}

impl Written {
    fn new(format: Option<NumberFormat>) -> Self {
        Self {
            dated: format.as_ref().is_some_and(|f| Kind::of(f).is_date()),
            format: format.ok_or(Without::Nothing),
            operator: false,
            in_function: false,
        }
    }

    fn operator() -> Self {
        Self {
            format: Err(Without::Operator),
            operator: true,
            in_function: false,
            dated: false,
        }
    }

    /// The sum of two parts, or what a function makes of two arguments.
    fn and(self, other: Self) -> Self {
        let tainted = other.operator || other.in_function;
        let either = Self {
            format: Err(Without::Nothing),
            operator: self.operator || other.operator,
            in_function: self.in_function || other.in_function,
            dated: self.dated || other.dated,
        };
        let format = match (self.format, other.format) {
            (Err(Without::Operator), _) | (_, Err(Without::Operator)) => {
                return Self {
                    operator: true,
                    format: Err(Without::Operator),
                    ..either
                };
            }
            (Err(Without::Dates), _) => Err(Without::Dates),
            (Err(Without::Nothing), theirs) => theirs,
            (Ok(ours), theirs) if Kind::of(&ours).is_date() => {
                if other.dated || theirs == Err(Without::Dates) || other.in_function {
                    Err(Without::Dates)
                } else {
                    Ok(ours)
                }
            }
            (Ok(_), _) if tainted => Err(Without::Nothing),
            (Ok(ours), _) => Ok(ours),
        };
        Self { format, ..either }
    }
}

/// What the second rule carries with a value.
#[derive(Debug, Clone, PartialEq)]
enum Carried {
    /// General, said: what is left of `2*3` or of money by money.
    General,
    Format(NumberFormat),
}

impl Carried {
    fn kind(&self) -> Option<Kind> {
        match self {
            Self::General => None,
            Self::Format(f) => Some(Kind::of(f)),
        }
    }
}

/// The formats of two terms of a sum.
fn sum(l: Option<Carried>, r: Option<Carried>) -> Option<Carried> {
    use Carried::{Format, General};
    let (l, r) = match (l, r) {
        (Some(l), Some(r)) => (l, r),
        (l, r) => return l.or(r),
    };
    let (a, b) = match (l, r) {
        (Format(a), Format(b)) => (a, b),
        (Format(f), General) | (General, Format(f)) if Kind::of(&f) != Kind::Number => {
            return Some(Format(f));
        }
        _ => return Some(General),
    };
    let (ka, kb) = (Kind::of(&a), Kind::of(&b));
    let most = decimals_of(&a).max(decimals_of(&b));
    match (ka, kb) {
        (Kind::Text, _) | (_, Kind::Text) => None,
        (Kind::Money, Kind::Money) => Some(Format(with_decimals(&a, most))),
        (Kind::Time, Kind::Time) => Some(Format(a)),
        _ if ka.is_strong() && kb.is_strong() => {
            let dates = ka.is_date() && kb.is_date();
            let money = ka == Kind::Money || kb == Kind::Money;
            (!dates && !money).then(|| Format(NumberFormat::new(DATE_AND_TIME)))
        }
        _ if ka.is_strong() || kb.is_strong() => {
            let (strong, weak, kind, other) = if ka.is_strong() {
                (a, b, ka, kb)
            } else {
                (b, a, kb, ka)
            };
            match (kind, other) {
                (_, Kind::Percent) => None,
                (Kind::Money, Kind::Number) if decimals_of(&weak) > decimals_of(&strong) => {
                    Some(Format(with_decimals(&strong, most)))
                }
                (Kind::Money, _) | (_, Kind::Number) => Some(Format(strong)),
                _ => None,
            }
        }
        _ => {
            let first = [
                Kind::Percent,
                Kind::Scientific,
                Kind::Number,
                Kind::Fraction,
            ]
            .into_iter()
            .find(|k| *k == ka || *k == kb)?;
            let format = if ka == first { a } else { b };
            Some(Format(match first {
                Kind::Percent | Kind::Number => with_decimals(&format, most),
                _ => format,
            }))
        }
    }
}

/// The formats of two factors, or of a dividend and its divisor.
fn product(op: BinaryOp, l: Option<Carried>, r: Option<Carried>) -> Option<Carried> {
    use Carried::{Format, General};
    let power = op == BinaryOp::Pow;
    if power && l.is_none() && r.is_none() {
        return None;
    }
    let bare_base = l.is_none();
    let (a, b) = match (l, r) {
        (Some(Format(a)), Some(Format(b))) => (a, b),
        (Some(Format(f)), _) => {
            let kept = match Kind::of(&f) {
                Kind::Percent | Kind::Text => false,
                Kind::Number => power,
                Kind::Scientific => !power,
                _ => true,
            };
            return Some(if kept { Format(f) } else { General });
        }
        (_, Some(Format(f))) => {
            let kept = match Kind::of(&f) {
                Kind::Percent | Kind::Text => false,
                Kind::Number => power && bare_base,
                Kind::Scientific => !power,
                Kind::Fraction => !power || bare_base,
                _ => true,
            };
            return Some(if kept { Format(f) } else { General });
        }
        _ => return Some(General),
    };
    let (ka, kb) = (Kind::of(&a), Kind::of(&b));
    let most = decimals_of(&a).max(decimals_of(&b));
    let format = match (ka, kb) {
        _ if ka.is_strong() && kb.is_strong() => return Some(General),
        _ if ka.is_strong() || kb.is_strong() => {
            let (strong, weak) = if ka.is_strong() { (a, b) } else { (b, a) };
            let money = Kind::of(&strong) == Kind::Money && Kind::of(&weak) == Kind::Number;
            if op == BinaryOp::Mul && money && most > decimals_of(&strong) {
                with_decimals(&strong, most)
            } else {
                strong
            }
        }
        (Kind::Percent, Kind::Percent) => with_decimals(&a, most),
        (Kind::Number | Kind::Fraction, _) if power => a,
        _ if power => return Some(General),
        (Kind::Scientific, _) => a,
        (_, Kind::Scientific) => b,
        (Kind::Percent, Kind::Fraction) => a,
        (Kind::Fraction, Kind::Percent) => b,
        (Kind::Fraction, _) => a,
        (_, Kind::Fraction) => b,
        _ => return Some(General),
    };
    Some(Format(format))
}

/// `2%` as it is written: the only number with a format of its own.
fn is_percentage(e: &Expr) -> bool {
    matches!(e, Expr::Unary(UnaryOp::Percent, e) if matches!(**e, Expr::Number(_)))
}

/// What a minus sign is before, through a plus or a percent sign.
fn negated(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Unary(UnaryOp::Neg, inner) => Some(inner),
        Expr::Unary(_, inner) if !matches!(**inner, Expr::Number(_)) => negated(inner),
        _ => None,
    }
}

/// The format a formula gives its cell, and whether it is `weak`: made by
/// the second rule, and so for cells in General alone. Any other format a
/// cell has stays when such a formula is entered.
#[derive(Debug)]
pub(super) struct Entered {
    pub format: NumberFormat,
    pub weak: bool,
}

impl Entered {
    const fn weak(format: NumberFormat) -> Self {
        Self { format, weak: true }
    }
}

/// Whether an error leaves the second rule its say: those a function finds
/// nothing with do, and those no value came out of do not.
const fn carries_on(error: CellError) -> bool {
    matches!(error, CellError::Num | CellError::NA | CellError::Ref)
}

const fn is_arithmetic(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Pow
    )
}

/// Where the formula stands, for what it refers to.
struct Reader<'a> {
    book: &'a Book,
    sheet: SheetId,
    at: CellRef,
}

impl Reader<'_> {
    /// The format of the first cell of what `e` refers to, if it refers to
    /// cells in a row and column.
    fn referred(&self, e: &Expr) -> Option<NumberFormat> {
        let (sheet, at) = match e {
            Expr::Ref(at) | Expr::Spill(None, at) => (self.sheet, *at),
            Expr::Range(r) => (self.sheet, r.start),
            Expr::SheetRef(sheet, r) => (*sheet, r.start),
            Expr::Spill(Some(sheet), at) => (*sheet, *at),
            _ => return None,
        };
        self.book.format_at(sheet, at).cloned()
    }

    /// The format of the first cell of a table's column, or of what is left
    /// of ranges put together, which count only as a whole formula and as
    /// all that SUM adds.
    fn put_together(&self, e: &Expr) -> Option<NumberFormat> {
        let (sheet, range) = match e {
            Expr::Structured(s) => {
                let cells = self.book.resolve_structured(s, self.sheet, Some(self.at));
                cells.ok().filter(|(_, r)| r.cols() == 1)?
            }
            e => (self.sheet, self.cells(e)?),
        };
        self.book.format_at(sheet, range.start).cloned()
    }

    /// The cells of the sheet `e` is, as far as they are written in it.
    fn cells(&self, e: &Expr) -> Option<CellRange> {
        match e {
            Expr::Ref(at) => Some(CellRange::single(*at)),
            Expr::Range(r) => Some(*r),
            Expr::Intersect(a, b) => self.cells(a)?.intersection(&self.cells(b)?),
            Expr::RangeOf(a, b) => match (self.cells(a), self.cells(b)) {
                (Some(a), Some(b)) => {
                    let first =
                        |a: CellRef, b: CellRef| CellRef::new(a.row.min(b.row), a.col.min(b.col));
                    Some(CellRange::single(first(a.start, b.start)))
                }
                (a, b) => a.or(b),
            },
            _ => None,
        }
    }

    /// The first rule.
    fn written(&self, e: &Expr) -> Written {
        match e {
            Expr::Binary(BinaryOp::Add | BinaryOp::Sub, l, r) => {
                self.written(l).and(self.written(r))
            }
            Expr::Unary(UnaryOp::Neg | UnaryOp::Plus, e) => self.written(e),
            Expr::Binary(..)
            | Expr::Unary(UnaryOp::Percent, _)
            | Expr::Union(_)
            | Expr::Intersect(..)
            | Expr::RangeOf(..) => Written::operator(),
            Expr::Call(name, args) if passes_on(name) => {
                let mut args = args.iter().map(|a| self.written(a));
                let Some(first) = args.next() else {
                    return Written::new(None);
                };
                let all = args.fold(first, Written::and);
                if all.format == Err(Without::Operator) {
                    return Written {
                        in_function: true,
                        ..Written::new(None)
                    };
                }
                all
            }
            Expr::Call(name, args) => {
                let tainted = |a: &Expr| {
                    let a = self.written(a);
                    a.operator || a.in_function
                };
                Written {
                    operator: args.iter().any(tainted),
                    ..Written::new(format_of_function(name))
                }
            }
            e => Written::new(self.referred(e)),
        }
    }

    /// The second rule.
    fn carried(&self, e: &Expr) -> Option<Carried> {
        match e {
            Expr::Binary(op, l, r) if is_arithmetic(*op) => {
                let sums = matches!(op, BinaryOp::Add | BinaryOp::Sub);
                // A minus sign before the second operand has it decide, and
                // one before the first leaves the first out.
                if let Some(r) = negated(r) {
                    let r = (!is_percentage(r)).then(|| self.carried(r)).flatten();
                    let strong = r
                        .as_ref()
                        .and_then(Carried::kind)
                        .is_some_and(Kind::is_strong);
                    let l = self.carried(l).and_then(|l| l.kind());
                    return r.filter(|_| l != Some(Kind::Percent) || !strong);
                }
                let l = negated(l).is_none().then(|| self.carried(l)).flatten();
                let r = self.carried(r);
                if sums { sum(l, r) } else { product(*op, l, r) }
            }
            Expr::Unary(UnaryOp::Neg, e) if is_percentage(e) => None,
            Expr::Unary(UnaryOp::Percent, e) => match **e {
                Expr::Number(n) if n.fract() == 0. => {
                    Some(Carried::Format(NumberFormat::new("0.00%")))
                }
                Expr::Number(_) => None,
                _ => self.carried(e),
            },
            Expr::Unary(_, e) => self.carried(e),
            Expr::Call(_, args) => self.carried_by_call(args),
            e => self.referred(e).map(Carried::Format),
        }
    }

    /// A function's result has the format of its first argument, unless the
    /// second has one of another kind.
    fn carried_by_call(&self, args: &[Expr]) -> Option<Carried> {
        let mut args = args.iter().map(|a| self.carried(a));
        let Some(first) = args.next()? else {
            return args
                .any(|a| a == Some(Carried::General))
                .then_some(Carried::General);
        };
        match args.next().flatten() {
            Some(second)
                if first != Carried::General
                    && second != Carried::General
                    && second.kind() != first.kind() =>
            {
                None
            }
            _ => Some(first),
        }
    }

    /// The most decimals written in `e` or shown by what it refers to, which
    /// a format of the first rule must have to stand. `outer`: not in a
    /// function's arguments, where single cells do not count.
    fn decimals_in(&self, e: &Expr, outer: bool) -> usize {
        match e {
            Expr::Number(n) => decimals_of_value(*n),
            Expr::Unary(_, e) => self.decimals_in(e, outer),
            Expr::Binary(_, l, r) => self.decimals_in(l, outer).max(self.decimals_in(r, outer)),
            Expr::Call(_, args) => {
                let inside = args.iter().map(|a| self.decimals_in(a, false)).max();
                let own = match self.carried(e) {
                    Some(Carried::Format(f)) if outer && Kind::of(&f) != Kind::Money => {
                        decimals_of(&f)
                    }
                    _ => 0,
                };
                inside.unwrap_or(0).max(own)
            }
            e => {
                let range = matches!(e, Expr::Range(_) | Expr::SheetRef(..));
                match self.referred(e) {
                    // A unit cannot stay: the format never stands.
                    Some(f) if outer && without_text(&f) != f && Kind::of(&f) == Kind::Number => {
                        usize::MAX
                    }
                    Some(f) if outer && Kind::of(&f) == Kind::Money => 0,
                    Some(f) if outer || range => decimals_of(&f),
                    _ => 0,
                }
            }
        }
    }

    fn entered(&self, expr: &Expr, value: &CellValue) -> Option<Entered> {
        let written = self.written(expr).format.ok();
        let strong = |format| Entered {
            format,
            weak: false,
        };
        let mut last = expr;
        if written.is_none() {
            if let Expr::Unary(UnaryOp::Percent, inner) = last
                && matches!(**inner, Expr::Binary(..))
            {
                last = inner;
            }
            while let Expr::Call(name, args) = last
                && name.as_str() == "SUM"
                && let [only] = &**args
            {
                last = only;
            }
        }
        let Expr::Binary(op, l, r) = last else {
            return written.or_else(|| self.put_together(last)).map(strong);
        };
        if *op == BinaryOp::Concat {
            // Text, which shows the same in any format.
            return match (self.carried(l), self.carried(r)) {
                (Some(Carried::Format(l)), Some(Carried::Format(r))) if l == r => {
                    Some(Entered::weak(l))
                }
                _ => None,
            };
        }
        if !is_arithmetic(*op) || matches!(value, CellValue::Error(e) if !carries_on(*e)) {
            return written.map(strong);
        }
        let Some(Carried::Format(carried)) = self.carried(last) else {
            return written.map(strong);
        };
        let kind = Kind::of(&carried);
        if !matches!(kind, Kind::Number | Kind::Percent) {
            // Both rules may say the same, but money that is given more
            // decimals than it shows is the second's.
            let weak = written.is_none_or(|w| {
                w != carried
                    || (kind == Kind::Money && self.decimals_in(expr, true) > decimals_of(&w))
            });
            let format = match kind {
                Kind::Money if weak && carried.code().contains("[Red]") => {
                    let decimals = self.decimals_in(expr, true);
                    with_decimals(&carried, decimals.max(decimals_of(&carried)))
                }
                _ => carried,
            };
            return Some(Entered { format, weak });
        }
        if let Some(written) = &written
            && Kind::of(written) == kind
            && decimals_of(written) >= self.decimals_in(expr, true)
        {
            return Some(strong(written.clone()));
        }
        let decimals = match value {
            CellValue::Number(n) => decimals_of_value(*n),
            _ => 0,
        };
        let decimals = if decimals == 0 {
            decimals_of(&carried)
        } else {
            decimals
        };
        Some(Entered::weak(with_decimals(&carried, decimals)))
    }
}

impl Book {
    /// The format Excel gives a cell when the formula in it is entered,
    /// calculated as it is now; `None` for General, and for a cell without
    /// a formula. Only entering a formula asks for it: a file, a paste,
    /// a calculation and undo leave cells the formats they have.
    pub(super) fn entered_format(&self, sheet: SheetId, at: CellRef) -> Option<Entered> {
        let cell = self.cell(Addr { sheet, at })?;
        let formula = cell.formula()?;
        let reader = Reader {
            book: self,
            sheet,
            at,
        };
        let entered = reader.entered(&formula.expr(), cell.value())?;
        (!entered.format.is_plain_general()).then_some(entered)
    }

    /// Whether entering the formula in a cell again, as it is, would give
    /// the cell another format than it has.
    pub fn would_give_format(&self, sheet: SheetId, at: CellRef) -> bool {
        let Some(given) = self.entered_format(sheet, at) else {
            return false;
        };
        self.format_at(sheet, at).is_none_or(|now| {
            now.is_plain_general() || (!given.weak && !now.outlasts(Some(&given.format)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Table, TableColumn};

    fn file(path: &str) -> String {
        let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    /// The workbook the formulas were typed in.
    fn workbook() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let lines = file("../../tools/oracle/windows/formula-format-cases/book.txt");
        for line in lines.lines().filter(|l| l.contains('\t')) {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields[..] {
                ["name", name, formula] => {
                    book.define_name(name, None, &formula[1..]).unwrap();
                }
                ["table", name, _] => {
                    let columns = ["Who", "Amount", "Day"].map(|name| TableColumn {
                        name: name.into(),
                        ..TableColumn::default()
                    });
                    let range = crate::CellRange::new(at("K1"), at("M3"));
                    let table = Table::new(sheet, name, range, columns.to_vec());
                    book.add_table(table).unwrap();
                }
                [cell, format, input] => {
                    let (on, cell) = cell.split_once('!').unwrap();
                    let on = if on == "Other" { other } else { sheet };
                    book.set_input(on, at(cell), input).unwrap();
                    // Excel has a name of its own for the euro's format.
                    let format = format.replace("-x-euro2", "-2");
                    let range = crate::CellRange::single(at(cell));
                    book.set_format(on, range, NumberFormat::new(&format));
                }
                _ => panic!("{line}"),
            }
        }
        (book, sheet)
    }

    /// A value as the corpus has it.
    fn value(text: &str) -> CellValue {
        match text.parse() {
            Ok(n) => CellValue::Number(n),
            Err(_) if text == "#NUM!" => CellValue::Error(CellError::Num),
            Err(_) if text == "#N/A" => CellValue::Error(CellError::NA),
            Err(_) if text == "#REF!" => CellValue::Error(CellError::Ref),
            Err(_) if text.starts_with('#') => CellValue::Error(CellError::Value),
            Err(_) => CellValue::Text(text.into()),
        }
    }

    /// The formulas of a file of the corpus that get another format here
    /// than in Excel, of how many.
    fn misses(name: &str) -> (Vec<String>, usize) {
        let (book, sheet) = workbook();
        let reader = Reader {
            book: &book,
            sheet,
            at: at("H20"),
        };
        let (mut wrong, mut count) = (Vec::new(), 0);
        for line in file(&format!("tests/oracle/formula-formats/{name}.txt")).lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let [_, entry, wanted, shown] = fields[..] else {
                panic!("{line}");
            };
            count += 1;
            let parsed = crate::formula::parse_with(&entry[1..], &|n| book.worksheet_by_name(n));
            let Ok(expr) = parsed else {
                wrong.push(format!("{entry}: not read"));
                continue;
            };
            let got = reader.entered(&expr, &value(shown));
            let got = got.as_ref().map_or("General", |g| g.format.code());
            if got != wanted {
                wrong.push(format!("{entry}: {got}, not {wanted}"));
            }
        }
        (wrong, count)
    }

    /// Files have the dollar sign in quotes, and it is money still.
    #[test]
    fn a_files_way_of_writing_money_is_money() {
        let filed = r###""$"#,##0.00_);[Red]\("$"#,##0.00\)"###;
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "12.5").unwrap();
        book.set_format(sheet, CellRange::single(at("A1")), NumberFormat::new(filed));
        for (formula, wanted) in [
            ("=A1*2", Some(filed)),
            ("=A1*A1", None),
            ("=A1/3", Some(filed)),
        ] {
            book.set_input(sheet, at("B1"), formula).unwrap();
            let got = book.format_at(sheet, at("B1")).map(NumberFormat::code);
            assert_eq!(got, wanted, "{formula}");
        }
        // It gives way to a date, as the format typing gives does.
        let date = NumberFormat::new(DATE);
        assert!(!NumberFormat::new(filed).outlasts(Some(&date)));
        assert!(NumberFormat::new("0.00").outlasts(Some(&date)));
    }

    #[test]
    fn formulas_give_the_formats_excel_gives() {
        let mut report = String::new();
        // How many are known to differ: see docs/limitations.md.
        for (name, known) in [
            ("operators", 0),
            ("details", 2),
            ("passing", 3),
            ("nested", 19),
            ("functions", 1),
        ] {
            let (wrong, count) = misses(name);
            if wrong.len() != known {
                let some = wrong.iter().take(90).map(String::as_str);
                let some: Vec<&str> = some.collect();
                report += &format!("{name}: {} of {count}\n{}\n", wrong.len(), some.join("\n"));
            }
        }
        assert!(report.is_empty(), "{report}");
    }
}
