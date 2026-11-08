//! Functions that make arrays: FILTER, SORT, SORTBY, UNIQUE, SEQUENCE,
//! RANDARRAY and TRANSPOSE.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::array::{Area, Array};
use super::math::random;
use super::{Arg, Eval, Result, Value, compare};
use crate::CellError;

/// Ascending order for sorting: numbers, text (ignoring case), FALSE,
/// TRUE, errors, and blanks last.
fn sort_order(a: &Value, b: &Value) -> Ordering {
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Number(_) => 0,
            Value::Text(_) => 1,
            Value::Bool(_) => 2,
            Value::Error(_) => 3,
            Value::Blank | Value::Array(_) => 4,
        }
    }
    match (a, b) {
        (Value::Error(_), Value::Error(_)) | (Value::Blank, Value::Blank) => Ordering::Equal,
        _ if rank(a) != rank(b) => rank(a).cmp(&rank(b)),
        _ => compare(a, b),
    }
}

/// A key that equal values (text ignoring case) share, for UNIQUE.
fn unique_key(values: &[Value]) -> String {
    let mut key = String::new();
    for v in values {
        match v {
            Value::Blank => key.push('_'),
            Value::Number(n) => key += &format!("n{}", (n + 0.).to_bits()),
            Value::Text(s) => key += &format!("t{}:{}", s.len(), s.to_lowercase()),
            Value::Bool(b) => key += if *b { "T" } else { "F" },
            Value::Error(e) => key += e.as_str(),
            Value::Array(_) => key.push('?'),
        }
        key.push('\u{1}');
    }
    key
}

/// Whether a FILTER condition keeps its row or column.
fn keeps(v: &Value) -> Result<bool> {
    match v {
        Value::Blank => Ok(false),
        Value::Number(n) => Ok(*n != 0.),
        Value::Bool(b) => Ok(*b),
        Value::Error(e) => Err(*e),
        Value::Text(_) | Value::Array(_) => Err(CellError::Value),
    }
}

/// The values an argument holds, in order: one, or each of an array's.
fn listed(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.values().to_vec(),
        v => vec![v],
    }
}

impl Eval<'_> {
    /// The rows (or with `by_col`, the columns) of an area, in order.
    fn lines(&self, area: &Area, by_col: bool) -> Vec<Vec<Value>> {
        let (n, len) = if by_col {
            (area.cols(), area.rows())
        } else {
            (area.rows(), area.cols())
        };
        (0..n)
            .map(|i| {
                (0..len)
                    .map(|j| {
                        let (r, c) = if by_col { (j, i) } else { (i, j) };
                        self.area_get(area, r, c)
                    })
                    .collect()
            })
            .collect()
    }

    /// Puts rows (or columns) back together into an array.
    fn from_lines(lines: &[&Vec<Value>], by_col: bool) -> Result<Value> {
        let n = lines.len() as u32;
        let len = lines.first().map_or(0, |l| l.len()) as u32;
        let (rows, cols) = if by_col { (len, n) } else { (n, len) };
        let array = Array::build(rows, cols, |r, c| {
            let (i, j) = if by_col { (c, r) } else { (r, c) };
            lines[i as usize][j as usize].clone()
        })?;
        Ok(array.into_value())
    }

    fn flag(&self, args: &[Arg], i: usize) -> Result<bool> {
        match args.get(i) {
            Some(Arg::Value(Value::Blank)) | None => Ok(false),
            Some(a) => self.arg_scalar(a).to_bool(),
        }
    }

    /// The values of a sort order argument: 1 ascending, -1 descending.
    fn orders(&self, arg: Option<&Arg>) -> Result<Vec<bool>> {
        let values = match arg {
            Some(Arg::Value(Value::Blank)) | None => vec![Value::Number(1.)],
            Some(a) => listed(self.deref(a.clone())),
        };
        values
            .iter()
            .map(|v| match v.to_number()? {
                1. => Ok(true),
                -1. => Ok(false),
                _ => Err(CellError::Value),
            })
            .collect()
    }

    pub(super) fn dynamic(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let opt = |i: usize, default: f64| self.opt_number(args, i, default);
        match name {
            "SEQUENCE" => {
                let (rows, cols) = (opt(0, 1.)?.trunc(), opt(1, 1.)?.trunc());
                let (start, step) = (opt(2, 1.)?, opt(3, 1.)?);
                if rows < 1. || cols < 1. {
                    return Err(CellError::Calc);
                }
                if rows * cols > super::array::MAX_CELLS as f64 {
                    return Err(CellError::Num);
                }
                let (rows, cols) = (rows as u32, cols as u32);
                let array = Array::build(rows, cols, |r, c| {
                    Value::number(start + step * f64::from(r * cols + c))
                })?;
                Ok(array.into_value())
            }
            "RANDARRAY" => {
                self.volatile.set(true);
                let (rows, cols) = (opt(0, 1.)?.trunc(), opt(1, 1.)?.trunc());
                let (low, high) = (opt(2, 0.)?, opt(3, 1.)?);
                let whole = self.flag(args, 4)?;
                if rows < 1. || cols < 1. {
                    return Err(CellError::Calc);
                }
                if low > high || (whole && low.ceil() > high.floor()) {
                    return Err(CellError::Value);
                }
                if rows * cols > super::array::MAX_CELLS as f64 {
                    return Err(CellError::Num);
                }
                let array = Array::build(rows as u32, cols as u32, |_, _| {
                    Value::Number(if whole {
                        let (low, high) = (low.ceil(), high.floor());
                        (low + (random() * (high - low + 1.)).floor()).min(high)
                    } else {
                        low + random() * (high - low)
                    })
                })?;
                Ok(array.into_value())
            }
            "TRANSPOSE" => {
                let area = self.area(&args[0])?;
                let array =
                    Array::build(area.cols(), area.rows(), |r, c| self.area_get(&area, c, r))?;
                Ok(array.into_value())
            }
            "FILTER" => {
                let area = self.area(&args[0])?;
                let include = self.area(&args[1])?;
                let by_col = if include.cols() == 1 && include.rows() == area.rows() {
                    false
                } else if include.rows() == 1 && include.cols() == area.cols() {
                    true
                } else {
                    return Err(CellError::Value);
                };
                let lines = self.lines(&area, by_col);
                let mut kept = Vec::new();
                for (i, line) in (0u32..).zip(&lines) {
                    let (r, c) = if by_col { (0, i) } else { (i, 0) };
                    if keeps(&self.area_get(&include, r, c))? {
                        kept.push(line);
                    }
                }
                if kept.is_empty() {
                    return match args.get(2) {
                        Some(Arg::Value(Value::Blank)) | None => Err(CellError::Calc),
                        Some(a) => Ok(self.deref(a.clone())),
                    };
                }
                Self::from_lines(&kept, by_col)
            }
            "SORT" => {
                let area = self.area(&args[0])?;
                let by_col = self.flag(args, 3)?;
                let width = if by_col { area.rows() } else { area.cols() };
                let keys: Vec<usize> = match args.get(1) {
                    Some(Arg::Value(Value::Blank)) | None => vec![0],
                    Some(a) => listed(self.deref(a.clone()))
                        .iter()
                        .map(|v| {
                            let k = v.to_number()?.trunc();
                            if k < 1. || k > f64::from(width) {
                                return Err(CellError::Value);
                            }
                            Ok(k as usize - 1)
                        })
                        .collect::<Result<_>>()?,
                };
                let orders = self.orders(args.get(2))?;
                let ascending = |i: usize| *orders.get(i).unwrap_or(&orders[0]);
                let lines = self.lines(&area, by_col);
                let mut sorted: Vec<&Vec<Value>> = lines.iter().collect();
                sorted.sort_by(|a, b| {
                    keys.iter()
                        .enumerate()
                        .map(|(i, &k)| directed(&a[k], &b[k], ascending(i)))
                        .find(|o| o.is_ne())
                        .unwrap_or(Ordering::Equal)
                });
                Self::from_lines(&sorted, by_col)
            }
            "SORTBY" => {
                let area = self.area(&args[0])?;
                let mut by_col = None;
                let mut keys = Vec::new();
                for pair in args[1..].chunks(2) {
                    let by = self.area(&pair[0])?;
                    let this_by_col = if by.cols() == 1 && by.rows() == area.rows() {
                        false
                    } else if by.rows() == 1 && by.cols() == area.cols() {
                        true
                    } else {
                        return Err(CellError::Value);
                    };
                    if *by_col.get_or_insert(this_by_col) != this_by_col {
                        return Err(CellError::Value);
                    }
                    let order = self.orders(pair.get(1))?;
                    if order.len() != 1 {
                        return Err(CellError::Value);
                    }
                    let n = by.line_len().unwrap_or(1);
                    let values: Vec<Value> = (0..n)
                        .map(|i| {
                            let (r, c) = by.line_pos(i);
                            self.area_get(&by, r, c)
                        })
                        .collect();
                    keys.push((values, order[0]));
                }
                let by_col = by_col.unwrap_or(false);
                let lines = self.lines(&area, by_col);
                let mut order: Vec<usize> = (0..lines.len()).collect();
                order.sort_by(|&a, &b| {
                    keys.iter()
                        .map(|(values, up)| directed(&values[a], &values[b], *up))
                        .find(|o| o.is_ne())
                        .unwrap_or(Ordering::Equal)
                });
                let sorted: Vec<&Vec<Value>> = order.iter().map(|&i| &lines[i]).collect();
                Self::from_lines(&sorted, by_col)
            }
            "UNIQUE" => {
                let area = self.area(&args[0])?;
                let by_col = self.flag(args, 1)?;
                let exactly_once = self.flag(args, 2)?;
                let lines = self.lines(&area, by_col);
                let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
                for (i, line) in lines.iter().enumerate() {
                    counts.entry(unique_key(line)).or_insert((i, 0)).1 += 1;
                }
                let mut firsts: Vec<(usize, usize)> = counts.into_values().collect();
                firsts.sort_unstable();
                let kept: Vec<&Vec<Value>> = firsts
                    .into_iter()
                    .filter(|(_, n)| !exactly_once || *n == 1)
                    .map(|(i, _)| &lines[i])
                    .collect();
                if kept.is_empty() {
                    return Err(CellError::Calc);
                }
                Self::from_lines(&kept, by_col)
            }
            _ => Err(CellError::Name),
        }
    }
}

/// `sort_order`, reversed for descending order, with blanks last either way.
fn directed(a: &Value, b: &Value, ascending: bool) -> Ordering {
    match (a, b) {
        (Value::Blank, Value::Blank) => Ordering::Equal,
        (Value::Blank, _) => Ordering::Greater,
        (_, Value::Blank) => Ordering::Less,
        _ if ascending => sort_order(a, b),
        _ => sort_order(b, a),
    }
}
