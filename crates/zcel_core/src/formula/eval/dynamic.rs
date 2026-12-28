//! Functions that make arrays: FILTER, SORT, SORTBY, UNIQUE, SEQUENCE,
//! RANDARRAY and TRANSPOSE.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};

use super::array::{Area, Array};
use super::math::random;
use super::{Arg, Eval, Result, Value, compare, spend};
use crate::{CellError, CellPicture};

/// Ascending order for sorting: numbers, text (ignoring case), pictures,
/// FALSE, TRUE, errors, and blanks last.
fn sort_order(a: &Value, b: &Value) -> Ordering {
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Number(_) => 0,
            Value::Text(_) => 1,
            Value::Picture(_) => 2,
            Value::Bool(_) => 3,
            Value::Error(_) => 4,
            Value::Blank | Value::Array(_) | Value::Lambda(_) => 5,
        }
    }
    match (a, b) {
        (Value::Error(_), Value::Error(_)) | (Value::Blank, Value::Blank) => Ordering::Equal,
        _ if rank(a) != rank(b) => rank(a).cmp(&rank(b)),
        _ => compare(a, b),
    }
}

/// A number equal pictures share, and others in all likelihood do not.
pub(super) fn picture_hash(picture: &CellPicture) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    (&picture.image.bytes, &picture.alt).hash(&mut hasher);
    hasher.finish()
}

/// A key that equal values (text ignoring case) share, for UNIQUE.
pub(super) fn unique_key(values: &[Value]) -> String {
    let mut key = String::new();
    for v in values {
        match v {
            Value::Blank => key.push('_'),
            Value::Number(n) => key += &format!("n{}", (n + 0.).to_bits()),
            Value::Text(s) => key += &format!("t{}:{}", s.len(), s.to_lowercase()),
            Value::Bool(b) => key += if *b { "T" } else { "F" },
            Value::Error(e) => key += e.as_str(),
            Value::Picture(p) => key += &format!("p{:x}", picture_hash(p)),
            Value::Array(_) | Value::Lambda(_) => key.push('?'),
        }
        key.push('\u{1}');
    }
    key
}

/// Whether a FILTER condition keeps its row or column.
pub(super) fn keeps(v: &Value) -> Result<bool> {
    match v {
        Value::Blank => Ok(false),
        Value::Number(n) => Ok(*n != 0.),
        Value::Bool(b) => Ok(*b),
        Value::Error(e) => Err(*e),
        Value::Text(_) | Value::Picture(_) | Value::Array(_) | Value::Lambda(_) => {
            Err(CellError::Value)
        }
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
    fn lines(&self, area: &Area, by_col: bool) -> Result<Vec<Vec<Value>>> {
        area.read_whole(true)?;
        let n = if by_col { area.cols() } else { area.rows() };
        Ok((0..n).map(|i| self.line(area, by_col, i)).collect())
    }

    /// Row (or with `by_col`, column) `i` of an area.
    fn line(&self, area: &Area, by_col: bool, i: u32) -> Vec<Value> {
        let len = if by_col { area.rows() } else { area.cols() };
        (0..len)
            .map(|j| {
                let (r, c) = if by_col { (j, i) } else { (i, j) };
                self.area_get(area, r, c)
            })
            .collect()
    }

    /// What sorting `n` lines takes, which `#NUM!` stops when it is more
    /// than a formula may.
    fn sorts(n: usize) -> Result<()> {
        match spend(n as u64 * 16 * u64::from(n.max(2).ilog2())) {
            true => Ok(()),
            false => Err(CellError::Num),
        }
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

    /// TAKE and DROP, which give the cells kept of a reference.
    pub(super) fn take_or_drop(&self, name: &str, args: &[Arg]) -> Result<Arg> {
        let area = self.area(&args[0])?;
        let (rows, cols) = (area.rows(), area.cols());
        let count = |i: usize, total: u32| -> Result<Option<i64>> {
            Ok(match args.get(i) {
                Some(Arg::Value(Value::Blank)) | None => None,
                Some(a) => Some(self.arg_scalar(a).to_number()?.trunc() as i64),
            }
            .map(|n| n.clamp(-i64::from(total), i64::from(total))))
        };
        let (take_rows, take_cols) = (count(1, rows)?, count(2, cols)?);
        // The rows (or columns) kept, as a range of indexes.
        let span = |n: Option<i64>, total: u32| -> (u32, u32) {
            let total_i = i64::from(total);
            match (name, n) {
                (_, None) => (0, total),
                ("TAKE", Some(n)) if n >= 0 => (0, n as u32),
                ("TAKE", Some(n)) => ((total_i + n) as u32, total),
                (_, Some(n)) if n >= 0 => (n as u32, total),
                (_, Some(n)) => (0, (total_i + n) as u32),
            }
        };
        let (r0, r1) = span(take_rows, rows);
        let (c0, c1) = span(take_cols, cols);
        if r1 <= r0 || c1 <= c0 {
            return Err(CellError::Calc);
        }
        Ok(self.area_arg(&area.part(r0, c0, r1 - r0, c1 - c0)))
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
                self.drawn.set(true);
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
                // It uses all of the area, also when it comes to read none.
                if let (Area::Range(sheet, range), Some(watch)) = (&area, self.cells.watch()) {
                    watch.uses(*sheet, *range);
                }
                let mut kept = Vec::new();
                for i in 0..if by_col { area.cols() } else { area.rows() } {
                    let (r, c) = if by_col { (0, i) } else { (i, 0) };
                    if keeps(&self.area_get(&include, r, c))? {
                        kept.push(i);
                    }
                }
                if kept.is_empty() {
                    return match args.get(2) {
                        Some(Arg::Value(Value::Blank)) | None => Err(CellError::Calc),
                        Some(a) => Ok(self.deref(a.clone())),
                    };
                }
                // Only the lines kept count, of however large an area.
                let array = match by_col {
                    true => Array::build(area.rows(), kept.len() as u32, |r, c| {
                        self.area_get(&area, r, kept[c as usize])
                    })?,
                    false => Array::build(kept.len() as u32, area.cols(), |r, c| {
                        self.area_get(&area, kept[r as usize], c)
                    })?,
                };
                Ok(array.into_value())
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
                let lines = self.lines(&area, by_col)?;
                Self::sorts(lines.len())?;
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
                let lines = self.lines(&area, by_col)?;
                Self::sorts(lines.len())?;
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
            "TEXTSPLIT" => {
                let text = self.arg_scalar(&args[0]).to_text()?;
                let delimiters = |i: usize| -> Result<Vec<String>> {
                    match args.get(i) {
                        Some(Arg::Value(Value::Blank)) | None => Ok(Vec::new()),
                        Some(Arg::Value(Value::Array(a))) => {
                            a.values().iter().map(Value::to_text).collect()
                        }
                        Some(a) => Ok(vec![self.arg_scalar(a).to_text()?]),
                    }
                };
                let (cols, rows) = (delimiters(1)?, delimiters(2)?);
                let ignore_empty = self.flag(args, 3)?;
                let ignore_case = self.opt_number(args, 4, 0.)? != 0.;
                let pad = match args.get(5) {
                    Some(Arg::Value(Value::Blank)) | None => Value::Error(CellError::NA),
                    Some(a) => self.arg_scalar(a),
                };
                if text.is_empty()
                    || (cols.is_empty() && rows.is_empty())
                    || cols.iter().chain(&rows).any(String::is_empty)
                {
                    return Err(CellError::Value);
                }
                if !spend(text.len() as u64 * 8 * (cols.len() + rows.len()) as u64) {
                    return Err(CellError::Num);
                }
                let lines = split_text(&text, &rows, ignore_case);
                let mut grid: Vec<Vec<Value>> = lines
                    .iter()
                    .map(|line| {
                        split_text(line, &cols, ignore_case)
                            .into_iter()
                            .filter(|part| !(ignore_empty && part.is_empty()))
                            .map(Value::Text)
                            .collect()
                    })
                    .filter(|row: &Vec<Value>| !(ignore_empty && row.is_empty()))
                    .collect();
                if grid.is_empty() {
                    return Err(CellError::Calc);
                }
                let width = grid.iter().map(Vec::len).max().unwrap_or(0) as u32;
                if u64::from(width) * grid.len() as u64 > super::array::MAX_CELLS {
                    return Err(CellError::Num);
                }
                for row in &mut grid {
                    row.resize(width as usize, pad.clone());
                }
                let array = Array::build(grid.len() as u32, width, |r, c| {
                    grid[r as usize][c as usize].clone()
                })?;
                Ok(array.into_value())
            }
            "VSTACK" | "HSTACK" => {
                let areas = args
                    .iter()
                    .map(|a| self.area(a))
                    .collect::<Result<Vec<_>>>()?;
                let vertical = name == "VSTACK";
                let (rows, cols) = if vertical {
                    (
                        areas.iter().map(Area::rows).sum::<u32>(),
                        areas.iter().map(Area::cols).max().unwrap_or(0),
                    )
                } else {
                    (
                        areas.iter().map(Area::rows).max().unwrap_or(0),
                        areas.iter().map(Area::cols).sum::<u32>(),
                    )
                };
                let array = Array::build(rows, cols, |r, c| {
                    let mut offset = 0;
                    for area in &areas {
                        let (size, along) = if vertical {
                            (area.rows(), r)
                        } else {
                            (area.cols(), c)
                        };
                        if along < offset + size {
                            let (ar, ac) = if vertical {
                                (r - offset, c)
                            } else {
                                (r, c - offset)
                            };
                            return if ar < area.rows() && ac < area.cols() {
                                self.area_get(area, ar, ac)
                            } else {
                                Value::Error(CellError::NA)
                            };
                        }
                        offset += size;
                    }
                    Value::Error(CellError::NA)
                })?;
                Ok(array.into_value())
            }
            "CHOOSEROWS" | "CHOOSECOLS" => {
                let area = self.area(&args[0])?;
                let by_rows = name == "CHOOSEROWS";
                let total = if by_rows { area.rows() } else { area.cols() };
                let mut picks: Vec<u32> = Vec::new();
                for arg in &args[1..] {
                    for v in listed(self.deref(arg.clone())) {
                        let n = v.to_number()?.trunc() as i64;
                        let i = if n < 0 { i64::from(total) + n } else { n - 1 };
                        if n == 0 || i < 0 || i >= i64::from(total) {
                            return Err(CellError::Value);
                        }
                        picks.push(i as u32);
                    }
                }
                let (rows, cols) = if by_rows {
                    (picks.len() as u32, area.cols())
                } else {
                    (area.rows(), picks.len() as u32)
                };
                let array = Array::build(rows, cols, |r, c| {
                    if by_rows {
                        self.area_get(&area, picks[r as usize], c)
                    } else {
                        self.area_get(&area, r, picks[c as usize])
                    }
                })?;
                Ok(array.into_value())
            }
            "EXPAND" => {
                let area = self.area(&args[0])?;
                let rows = self.opt_number(args, 1, f64::from(area.rows()))?.trunc();
                let cols = self.opt_number(args, 2, f64::from(area.cols()))?.trunc();
                if rows < f64::from(area.rows()) || cols < f64::from(area.cols()) {
                    return Err(CellError::Value);
                }
                if rows * cols > super::array::MAX_CELLS as f64 {
                    return Err(CellError::Num);
                }
                let pad = match args.get(3) {
                    Some(Arg::Value(Value::Blank)) | None => Value::Error(CellError::NA),
                    Some(a) => self.arg_scalar(a),
                };
                let array = Array::build(rows as u32, cols as u32, |r, c| {
                    if r < area.rows() && c < area.cols() {
                        self.area_get(&area, r, c)
                    } else {
                        pad.clone()
                    }
                })?;
                Ok(array.into_value())
            }
            "TOCOL" | "TOROW" => {
                let area = self.area(&args[0])?;
                let ignore = self.opt_number(args, 1, 0.)?.trunc() as i64;
                if !(0..=3).contains(&ignore) {
                    return Err(CellError::Value);
                }
                let by_col = self.flag(args, 2)?;
                area.read_whole(true)?;
                let mut values = Vec::new();
                let (outer, inner) = if by_col {
                    (area.cols(), area.rows())
                } else {
                    (area.rows(), area.cols())
                };
                for i in 0..outer {
                    for j in 0..inner {
                        let (r, c) = if by_col { (j, i) } else { (i, j) };
                        let v = self.area_get(&area, r, c);
                        let skip = match v {
                            Value::Blank => ignore == 1 || ignore == 3,
                            Value::Error(_) => ignore == 2 || ignore == 3,
                            _ => false,
                        };
                        if !skip {
                            values.push(v);
                        }
                    }
                }
                if values.is_empty() {
                    return Err(CellError::Calc);
                }
                let n = values.len() as u32;
                let array = if name == "TOCOL" {
                    Array::build(n, 1, |r, _| values[r as usize].clone())?
                } else {
                    Array::build(1, n, |_, c| values[c as usize].clone())?
                };
                Ok(array.into_value())
            }
            "WRAPROWS" | "WRAPCOLS" => {
                let area = self.area(&args[0])?;
                let n = area.line_len().ok_or(CellError::Value)?;
                let wrap = self.arg_scalar(&args[1]).to_number()?.trunc();
                if wrap < 1. {
                    return Err(CellError::Num);
                }
                let wrap = wrap as u32;
                let pad = match args.get(2) {
                    Some(Arg::Value(Value::Blank)) | None => Value::Error(CellError::NA),
                    Some(a) => self.arg_scalar(a),
                };
                let lines = n.div_ceil(wrap);
                let (rows, cols) = if name == "WRAPROWS" {
                    (lines, wrap)
                } else {
                    (wrap, lines)
                };
                let array = Array::build(rows, cols, |r, c| {
                    let i = if name == "WRAPROWS" {
                        r * wrap + c
                    } else {
                        c * wrap + r
                    };
                    if i < n {
                        let (lr, lc) = area.line_pos(i);
                        self.area_get(&area, lr, lc)
                    } else {
                        pad.clone()
                    }
                })?;
                Ok(array.into_value())
            }
            "UNIQUE" => {
                let area = self.area(&args[0])?;
                let by_col = self.flag(args, 1)?;
                let exactly_once = self.flag(args, 2)?;
                let lines = self.lines(&area, by_col)?;
                spend(64 * area.cells());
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

/// `text` split at every occurrence of any of `delimiters`, in order;
/// with none, the whole text. Empty pieces between adjacent delimiters
/// are kept.
fn split_text(text: &str, delimiters: &[String], ignore_case: bool) -> Vec<String> {
    if delimiters.is_empty() {
        return vec![text.to_owned()];
    }
    let haystack: Vec<char> = if ignore_case {
        text.to_lowercase().chars().collect()
    } else {
        text.chars().collect()
    };
    let needles: Vec<Vec<char>> = delimiters
        .iter()
        .map(|d| {
            if ignore_case {
                d.to_lowercase().chars().collect()
            } else {
                d.chars().collect()
            }
        })
        .collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < haystack.len() {
        match needles.iter().find(|n| haystack[i..].starts_with(n)) {
            Some(n) => {
                out.push(chars[start..i].iter().collect());
                i += n.len();
                start = i;
            }
            None => i += 1,
        }
    }
    out.push(chars[start..].iter().collect());
    out
}

/// `sort_order`, reversed for descending order, with blanks last either way.
pub(super) fn directed(a: &Value, b: &Value, ascending: bool) -> Ordering {
    match (a, b) {
        (Value::Blank, Value::Blank) => Ordering::Equal,
        (Value::Blank, _) => Ordering::Greater,
        (_, Value::Blank) => Ordering::Less,
        _ if ascending => sort_order(a, b),
        _ => sort_order(b, a),
    }
}
