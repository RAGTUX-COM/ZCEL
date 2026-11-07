//! Formula evaluation with spreadsheet coercion rules.

use std::cmp::Ordering;

use super::{BinaryOp, Expr, UnaryOp};
use crate::format::{date_serial, serial_to_datetime};
use crate::value::{format_general, parse_number};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

/// Read access to cell values during evaluation.
pub trait CellSource {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue>;

    /// Calls `f` for each non-empty cell in `range`, in row-major order.
    fn for_each_in(&self, sheet: SheetId, range: CellRange, f: &mut dyn FnMut(&CellValue));
}

/// A scalar during evaluation. Unlike [`CellValue`] it can be blank.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(CellError),
}

type Result<T> = std::result::Result<T, CellError>;

impl From<Option<&CellValue>> for Value {
    fn from(v: Option<&CellValue>) -> Self {
        match v {
            None => Self::Blank,
            Some(CellValue::Number(n)) => Self::Number(*n),
            Some(CellValue::Text(s)) => Self::Text(s.clone()),
            Some(CellValue::Bool(b)) => Self::Bool(*b),
            Some(CellValue::Error(e)) => Self::Error(*e),
        }
    }
}

impl From<Result<Value>> for Value {
    fn from(r: Result<Value>) -> Self {
        r.unwrap_or_else(Value::Error)
    }
}

impl Value {
    fn number(n: f64) -> Self {
        if n.is_finite() {
            Self::Number(n)
        } else {
            Self::Error(CellError::Num)
        }
    }

    fn check(self) -> Result<Self> {
        match self {
            Self::Error(e) => Err(e),
            v => Ok(v),
        }
    }

    fn to_number(&self) -> Result<f64> {
        match self {
            Self::Blank => Ok(0.),
            Self::Number(n) => Ok(*n),
            Self::Bool(b) => Ok(f64::from(u8::from(*b))),
            Self::Text(s) => parse_number(s.trim()).ok_or(CellError::Value),
            Self::Error(e) => Err(*e),
        }
    }

    fn to_text(&self) -> Result<String> {
        match self {
            Self::Blank => Ok(String::new()),
            Self::Number(n) => Ok(format_general(*n)),
            Self::Text(s) => Ok(s.clone()),
            Self::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_owned()),
            Self::Error(e) => Err(*e),
        }
    }

    fn to_bool(&self) -> Result<bool> {
        match self {
            Self::Blank => Ok(false),
            Self::Number(n) => Ok(*n != 0.),
            Self::Bool(b) => Ok(*b),
            Self::Text(s) if s.eq_ignore_ascii_case("TRUE") => Ok(true),
            Self::Text(s) if s.eq_ignore_ascii_case("FALSE") => Ok(false),
            Self::Text(_) => Err(CellError::Value),
            Self::Error(e) => Err(*e),
        }
    }
}

/// Evaluates a formula to the value its cell displays. A blank result shows
/// as `0`, like a reference to an empty cell.
/// Unqualified references read from `sheet`, the formula's own sheet.
pub fn evaluate(expr: &Expr, cells: &dyn CellSource, sheet: SheetId) -> CellValue {
    let value = Eval { cells, sheet }.scalar(expr);
    match value {
        Value::Blank => CellValue::Number(0.),
        Value::Number(n) => CellValue::number(n),
        Value::Text(s) => CellValue::Text(s),
        Value::Bool(b) => CellValue::Bool(b),
        Value::Error(e) => CellValue::Error(e),
    }
}

/// A function argument: references stay unevaluated so functions such as
/// SUM can skip text in cells while still rejecting text literals.
enum Arg {
    Value(Value),
    Range(SheetId, CellRange),
}

struct Eval<'a> {
    cells: &'a dyn CellSource,
    /// The formula's own sheet, for unqualified references.
    sheet: SheetId,
}

impl Eval<'_> {
    fn scalar(&self, expr: &Expr) -> Value {
        match expr {
            Expr::Number(n) => Value::Number(*n),
            Expr::Text(s) => Value::Text(s.clone()),
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Error(e) => Value::Error(*e),
            Expr::Empty => Value::Blank,
            Expr::Ref(at) => self.cells.value(self.sheet, *at).into(),
            // A multi-cell range where one value is expected.
            Expr::Range(r) if r.is_single() => self.cells.value(self.sheet, r.start).into(),
            Expr::SheetRef(sheet, r) if r.is_single() => self.cells.value(*sheet, r.start).into(),
            Expr::Range(_) | Expr::SheetRef(..) => Value::Error(CellError::Value),
            Expr::Name(_) => Value::Error(CellError::Name),
            Expr::Unary(op, e) => self.unary(*op, e).into(),
            Expr::Binary(op, l, r) => self.binary(*op, l, r).into(),
            Expr::Call(name, args) => self.call(name, args).into(),
        }
    }

    fn unary(&self, op: UnaryOp, e: &Expr) -> Result<Value> {
        let n = self.scalar(e).to_number()?;
        Ok(match op {
            UnaryOp::Neg => Value::number(-n),
            UnaryOp::Plus => Value::number(n),
            UnaryOp::Percent => Value::number(n / 100.),
        })
    }

    fn binary(&self, op: BinaryOp, l: &Expr, r: &Expr) -> Result<Value> {
        let (l, r) = (self.scalar(l).check()?, self.scalar(r).check()?);
        let arith = |f: fn(f64, f64) -> Result<f64>| -> Result<Value> {
            Ok(Value::number(f(l.to_number()?, r.to_number()?)?))
        };
        let cmp = |pred: fn(Ordering) -> bool| Ok(Value::Bool(pred(compare(&l, &r))));
        match op {
            BinaryOp::Add => arith(|a, b| Ok(a + b)),
            BinaryOp::Sub => arith(|a, b| Ok(a - b)),
            BinaryOp::Mul => arith(|a, b| Ok(a * b)),
            BinaryOp::Div => arith(|a, b| {
                if b == 0. {
                    Err(CellError::Div0)
                } else {
                    Ok(a / b)
                }
            }),
            BinaryOp::Pow => arith(power),
            BinaryOp::Concat => Ok(Value::Text(l.to_text()? + &r.to_text()?)),
            BinaryOp::Eq => cmp(Ordering::is_eq),
            BinaryOp::Ne => cmp(Ordering::is_ne),
            BinaryOp::Lt => cmp(Ordering::is_lt),
            BinaryOp::Gt => cmp(Ordering::is_gt),
            BinaryOp::Le => cmp(Ordering::is_le),
            BinaryOp::Ge => cmp(Ordering::is_ge),
        }
    }

    fn arg(&self, expr: &Expr) -> Arg {
        match expr {
            Expr::Ref(at) => Arg::Range(self.sheet, CellRange::single(*at)),
            Expr::Range(r) => Arg::Range(self.sheet, *r),
            Expr::SheetRef(sheet, r) => Arg::Range(*sheet, *r),
            e => Arg::Value(self.scalar(e)),
        }
    }

    /// A single value from an argument; multi-cell ranges are `#VALUE!`.
    fn arg_scalar(&self, arg: &Arg) -> Value {
        match arg {
            Arg::Value(v) => v.clone(),
            Arg::Range(sheet, r) if r.is_single() => self.cells.value(*sheet, r.start).into(),
            Arg::Range(..) => Value::Error(CellError::Value),
        }
    }

    /// Feeds every number in `args` to `f`, the way SUM and friends see them:
    /// numbers inside ranges count and other range contents are skipped, while
    /// literal arguments are coerced and fail on text that is not a number.
    fn numbers(&self, args: &[Arg], mut f: impl FnMut(f64)) -> Result<()> {
        for arg in args {
            match arg {
                Arg::Value(v) => f(v.to_number()?),
                Arg::Range(sheet, r) => {
                    let mut error = None;
                    self.cells.for_each_in(*sheet, *r, &mut |v| match v {
                        CellValue::Number(n) => f(*n),
                        CellValue::Error(e) => {
                            error.get_or_insert(*e);
                        }
                        CellValue::Text(_) | CellValue::Bool(_) => {}
                    });
                    if let Some(e) = error {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }

    fn call(&self, name: &str, args: &[Expr]) -> Result<Value> {
        // Lazy functions evaluate only the arguments they need.
        match name {
            "IF" => {
                let cond = self.scalar(&args[0]).to_bool()?;
                return Ok(match (cond, args.get(2)) {
                    (true, _) => self.scalar(&args[1]),
                    (false, Some(e)) => self.scalar(e),
                    (false, None) => Value::Bool(false),
                });
            }
            "IFERROR" => {
                return Ok(match self.scalar(&args[0]) {
                    Value::Error(_) => self.scalar(&args[1]),
                    v => v,
                });
            }
            _ => {}
        }

        let args: Vec<Arg> = args.iter().map(|a| self.arg(a)).collect();
        let one = || self.arg_scalar(&args[0]);
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let text = |i: usize| self.arg_scalar(&args[i]).to_text();

        Ok(match name {
            "SUM" => {
                let mut sum = 0.;
                self.numbers(&args, |n| sum += n)?;
                Value::number(sum)
            }
            "AVERAGE" => {
                let (mut sum, mut count) = (0., 0u32);
                self.numbers(&args, |n| {
                    sum += n;
                    count += 1;
                })?;
                if count == 0 {
                    return Err(CellError::Div0);
                }
                Value::number(sum / f64::from(count))
            }
            "MIN" | "MAX" => {
                let pick: fn(f64, f64) -> f64 = if name == "MIN" { f64::min } else { f64::max };
                let mut best: Option<f64> = None;
                self.numbers(&args, |n| best = Some(best.map_or(n, |b| pick(b, n))))?;
                Value::Number(best.unwrap_or(0.))
            }
            "COUNT" | "COUNTA" => {
                let all = name == "COUNTA";
                let mut count = 0u32;
                for arg in &args {
                    match arg {
                        Arg::Value(Value::Blank) => {}
                        Arg::Value(v) => count += u32::from(all || v.to_number().is_ok()),
                        Arg::Range(sheet, r) => self.cells.for_each_in(*sheet, *r, &mut |v| {
                            count += u32::from(all || matches!(v, CellValue::Number(_)));
                        }),
                    }
                }
                Value::Number(f64::from(count))
            }
            "AND" | "OR" => {
                let (mut seen, mut any, mut all) = (false, false, true);
                for arg in &args {
                    let mut visit = |b: bool| {
                        seen = true;
                        any |= b;
                        all &= b;
                    };
                    match arg {
                        Arg::Value(v) => visit(v.to_bool()?),
                        Arg::Range(sheet, r) => {
                            let mut error = None;
                            self.cells.for_each_in(*sheet, *r, &mut |v| match v {
                                CellValue::Bool(b) => visit(*b),
                                CellValue::Number(n) => visit(*n != 0.),
                                CellValue::Error(e) => {
                                    error.get_or_insert(*e);
                                }
                                CellValue::Text(_) => {}
                            });
                            if let Some(e) = error {
                                return Err(e);
                            }
                        }
                    }
                }
                if !seen {
                    return Err(CellError::Value);
                }
                Value::Bool(if name == "AND" { all } else { any })
            }
            "NOT" => Value::Bool(!one().to_bool()?),
            "ABS" => Value::number(num(0)?.abs()),
            "INT" => Value::number(num(0)?.floor()),
            "SQRT" => match num(0)? {
                n if n < 0. => return Err(CellError::Num),
                n => Value::number(n.sqrt()),
            },
            "POWER" => Value::number(power(num(0)?, num(1)?)?),
            "MOD" => {
                let (n, d) = (num(0)?, num(1)?);
                if d == 0. {
                    return Err(CellError::Div0);
                }
                // The result takes the sign of the divisor.
                Value::number(n - d * (n / d).floor())
            }
            "ROUND" => {
                let digits = if args.len() > 1 { num(1)?.trunc() } else { 0. };
                Value::number(round_half_away(num(0)?, digits))
            }
            "DATE" => {
                let part = |i: usize| num(i).map(|n| n.trunc() as i64);
                let year = match part(0)? {
                    // Years 0-1899 count from 1900, as in other spreadsheets.
                    y @ 0..=1899 => y + 1900,
                    y => y,
                };
                match date_serial(year, part(1)?, part(2)?) {
                    serial if (0. ..=2_958_465.).contains(&serial) => Value::Number(serial),
                    _ => return Err(CellError::Num),
                }
            }
            "YEAR" | "MONTH" | "DAY" => {
                let dt = serial_to_datetime(num(0)?).ok_or(CellError::Num)?;
                Value::Number(match name {
                    "YEAR" => dt.year as f64,
                    "MONTH" => f64::from(dt.month),
                    _ => f64::from(dt.day),
                })
            }
            "TODAY" | "NOW" => {
                use chrono::{Datelike, Timelike};
                let now = chrono::Local::now().naive_local();
                let date = date_serial(
                    i64::from(now.year()),
                    i64::from(now.month()),
                    i64::from(now.day()),
                );
                let time = f64::from(now.num_seconds_from_midnight()) / 86_400.;
                Value::Number(if name == "NOW" { date + time } else { date })
            }
            "PI" => Value::Number(std::f64::consts::PI),
            "NA" => return Err(CellError::NA),
            "LEN" => Value::Number(text(0)?.chars().count() as f64),
            "UPPER" => Value::Text(text(0)?.to_uppercase()),
            "LOWER" => Value::Text(text(0)?.to_lowercase()),
            "TRIM" => Value::Text(text(0)?.split_whitespace().collect::<Vec<_>>().join(" ")),
            "CONCAT" | "CONCATENATE" => {
                let mut out = String::new();
                for arg in &args {
                    match arg {
                        Arg::Value(v) => out += &v.to_text()?,
                        Arg::Range(sheet, r) => {
                            let mut error = None;
                            self.cells.for_each_in(*sheet, *r, &mut |v| match v {
                                CellValue::Error(e) => {
                                    error.get_or_insert(*e);
                                }
                                v => out += &v.to_string(),
                            });
                            if let Some(e) = error {
                                return Err(e);
                            }
                        }
                    }
                }
                Value::Text(out)
            }
            "ISBLANK" => Value::Bool(matches!(one(), Value::Blank)),
            "ISNUMBER" => Value::Bool(matches!(one(), Value::Number(_))),
            "ISTEXT" => Value::Bool(matches!(one(), Value::Text(_))),
            "ISERROR" => Value::Bool(matches!(one(), Value::Error(_))),
            _ => return Err(CellError::Name),
        })
    }
}

fn power(base: f64, exp: f64) -> Result<f64> {
    if base == 0. && exp == 0. {
        return Err(CellError::Num);
    }
    if base == 0. && exp < 0. {
        return Err(CellError::Div0);
    }
    Ok(base.powf(exp))
}

/// Rounds half away from zero, after trimming to 15 significant digits so
/// that `ROUND(2.675, 2)` gives `2.68` as people expect, not `2.67`.
fn round_half_away(n: f64, digits: f64) -> f64 {
    let scale = 10f64.powf(digits);
    let scaled: f64 = format!("{:.14e}", n * scale).parse().unwrap_or(n * scale);
    scaled.round() / scale
}

/// Orders two values the way spreadsheet comparisons do: numbers before
/// text before booleans, text case-insensitively, and a blank equal to `0`,
/// `""` or `FALSE` depending on the other side.
fn compare(l: &Value, r: &Value) -> Ordering {
    fn blank_like(other: &Value) -> Value {
        match other {
            Value::Text(_) => Value::Text(String::new()),
            Value::Bool(_) => Value::Bool(false),
            _ => Value::Number(0.),
        }
    }
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Number(_) | Value::Blank | Value::Error(_) => 0,
            Value::Text(_) => 1,
            Value::Bool(_) => 2,
        }
    }
    let l = if *l == Value::Blank {
        blank_like(r)
    } else {
        l.clone()
    };
    let r = if *r == Value::Blank {
        blank_like(&l)
    } else {
        r.clone()
    };
    match (&l, &r) {
        (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
        (Value::Text(a), Value::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => rank(&l).cmp(&rank(&r)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::formula::parse;

    #[derive(Default)]
    struct Cells(BTreeMap<(u32, u32), CellValue>);

    impl CellSource for Cells {
        fn value(&self, _: SheetId, at: CellRef) -> Option<&CellValue> {
            self.0.get(&(at.row, at.col))
        }
        fn for_each_in(&self, _: SheetId, range: CellRange, f: &mut dyn FnMut(&CellValue)) {
            self.0
                .iter()
                .filter(|((r, c), _)| range.contains(CellRef::new(*r, *c)))
                .for_each(|(_, v)| f(v));
        }
    }

    fn cells() -> Cells {
        let mut c = Cells::default();
        // A1:A4 = 1, 2, "x", TRUE; B1 = #DIV/0!; C1 = " 3 "
        for (at, v) in [
            ("A1", CellValue::Number(1.)),
            ("A2", CellValue::Number(2.)),
            ("A3", CellValue::Text("x".into())),
            ("A4", CellValue::Bool(true)),
            ("B1", CellValue::Error(CellError::Div0)),
            ("C1", CellValue::Text(" 3 ".into())),
        ] {
            let at: CellRef = at.parse().unwrap();
            c.0.insert((at.row, at.col), v);
        }
        c
    }

    fn eval(src: &str) -> String {
        let expr = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        evaluate(&expr, &cells(), SheetId(0)).to_string()
    }

    #[test]
    fn arithmetic() {
        for (src, want) in [
            ("1+2*3", "7"),
            ("(1+2)*3", "9"),
            ("-2^2", "4"),
            ("2^3^2", "64"),
            ("10/4", "2.5"),
            ("1/0", "#DIV/0!"),
            ("0^0", "#NUM!"),
            ("(-8)^(1/3)", "#NUM!"),
            ("50%", "0.5"),
            ("0.1+0.2", "0.3"),
            ("\"3\"+1", "4"),
            ("C1*2", "6"),
            ("\"x\"+1", "#VALUE!"),
            ("TRUE+1", "2"),
            ("Z9+1", "1"),
            ("Z9", "0"),
            ("A1:A2", "#VALUE!"),
            ("B1+1", "#DIV/0!"),
            ("nope", "#NAME?"),
            ("NOPE(1)", "#NAME?"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn text_and_comparison() {
        for (src, want) in [
            ("\"a\"&1&TRUE", "a1TRUE"),
            ("A1&\"\"", "1"),
            ("\"abc\"=\"ABC\"", "TRUE"),
            ("1<\"a\"", "TRUE"),
            ("\"z\"<TRUE", "TRUE"),
            ("Z9=0", "TRUE"),
            ("Z9=\"\"", "TRUE"),
            ("2>=2", "TRUE"),
            ("1<>1", "FALSE"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn aggregates_skip_text_in_ranges_but_not_literals() {
        for (src, want) in [
            ("SUM(A1:A4)", "3"),
            ("SUM(A3)", "0"),
            ("SUM(A1:A4, 10, \"5\", TRUE)", "19"),
            ("SUM(\"x\")", "#VALUE!"),
            ("SUM(A1:B1)", "#DIV/0!"),
            ("AVERAGE(A1:A4)", "1.5"),
            ("AVERAGE(A3)", "#DIV/0!"),
            ("MIN(A1:A4, -1)", "-1"),
            ("MAX(A1:A4)", "2"),
            ("MAX(A3)", "0"),
            ("COUNT(A1:B1, 5, \"x\")", "2"),
            ("COUNTA(A1:C9)", "6"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn logic_and_lazy_evaluation() {
        for (src, want) in [
            ("IF(A1>0, \"pos\", \"neg\")", "pos"),
            ("IF(0, 1)", "FALSE"),
            ("IF(1, 2, 1/0)", "2"),
            ("IF(\"x\", 1, 2)", "#VALUE!"),
            ("IFERROR(1/0, \"oops\")", "oops"),
            ("IFERROR(5, 0)", "5"),
            ("AND(A1:A4)", "TRUE"),
            ("AND(A1:A4, 0)", "FALSE"),
            ("OR(0, FALSE)", "FALSE"),
            ("AND(A3)", "#VALUE!"),
            ("NOT(A1)", "FALSE"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn math_and_text_functions() {
        for (src, want) in [
            ("ABS(-3)", "3"),
            ("INT(-2.5)", "-3"),
            ("SQRT(16)", "4"),
            ("SQRT(-1)", "#NUM!"),
            ("POWER(2, 10)", "1024"),
            ("MOD(-3, 2)", "1"),
            ("MOD(3, -2)", "-1"),
            ("MOD(1, 0)", "#DIV/0!"),
            ("ROUND(2.675, 2)", "2.68"),
            ("ROUND(-2.5)", "-3"),
            ("ROUND(1234, -2)", "1200"),
            ("LEN(\"héllo\")", "5"),
            ("UPPER(\"abc\")", "ABC"),
            ("TRIM(\"  a   b \")", "a b"),
            ("CONCAT(A1:A4, \"!\")", "12xTRUE!"),
            ("ISBLANK(Z9)", "TRUE"),
            ("ISNUMBER(A1)", "TRUE"),
            ("ISTEXT(A3)", "TRUE"),
            ("ISERROR(B1)", "TRUE"),
            ("NA()", "#N/A"),
            ("DATE(2026, 11, 7)", "46333"),
            ("DATE(126, 11, 7)", "46333"),
            ("DATE(2026, 14, 1)", "46419"),
            ("YEAR(46333)", "2026"),
            ("MONTH(46333)", "11"),
            ("DAY(46333.75)", "7"),
            ("YEAR(-1)", "#NUM!"),
            ("TODAY() > 46000", "TRUE"),
            ("NOW() >= TODAY()", "TRUE"),
            ("ROUND(PI(), 4)", "3.1416"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }
}
