//! Functions that work with the layout of ranges: lookups (VLOOKUP,
//! HLOOKUP, XLOOKUP, INDEX, MATCH), conditional aggregates (SUMIF,
//! COUNTIFS, ...), SUMPRODUCT and COUNTBLANK.

use super::array::{Area, Array};
use super::criteria::{Criterion, has_wildcards, wildcard_match};
use super::{Arg, Eval, Result, Value, compare};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

/// How a lookup picks its match among the values of a row or column.
#[derive(Debug, Clone, Copy)]
enum Seek {
    /// The first equal value (the last when searching backwards). Text
    /// lookups may use wildcards when `wildcards` is set.
    Exact { wildcards: bool },
    /// An equal value, or else the closest smaller (`below`) or larger one.
    /// Of several equally close values the last wins if `last_of_ties`.
    Nearest { below: bool, last_of_ties: bool },
}

/// Lookups only match numbers with numbers, text with text and booleans
/// with booleans; blanks and errors match nothing.
fn kind(v: &Value) -> Option<u8> {
    match v {
        Value::Number(_) => Some(0),
        Value::Text(_) => Some(1),
        Value::Bool(_) => Some(2),
        Value::Blank | Value::Error(_) | Value::Array(_) => None,
    }
}

impl Eval<'_> {
    /// The sheet and range an argument refers to; other arguments are
    /// `#VALUE!` (or their own error).
    pub(super) fn range_arg(&self, arg: &Arg) -> Result<(SheetId, CellRange)> {
        match arg {
            Arg::Range(sheet, r) => Ok((*sheet, *r)),
            Arg::Value(Value::Error(e)) => Err(*e),
            Arg::Value(_) | Arg::Union(_) => Err(CellError::Value),
        }
    }

    /// The value of a part of an area: one value for a single cell.
    fn part_value(&self, area: &Area, r: u32, c: u32, rows: u32, cols: u32) -> Value {
        match area.part(r, c, rows, cols) {
            Area::Range(sheet, range) => self.range_value(sheet, range),
            Area::Array(a) => Array::clone(&a).into_value(),
        }
    }

    /// Where in a one-row or one-column area `seek` finds `target`, as a
    /// 0-based position.
    fn seek(&self, line: &Area, target: &Value, seek: Seek, reverse: bool) -> Option<u32> {
        let want = kind(target)?;
        let pattern = match (seek, target) {
            (Seek::Exact { wildcards: true }, Value::Text(t)) if has_wildcards(t) => {
                Some(t.to_lowercase())
            }
            _ => None,
        };
        let mut best: Option<(u32, Value)> = None;
        self.area_for_each(line, &mut |r, c, v| {
            if kind(&v) != Some(want) {
                return;
            }
            let i = r + c;
            match seek {
                Seek::Exact { .. } => {
                    let hit = match (&pattern, &v) {
                        (Some(p), Value::Text(t)) => wildcard_match(p, &t.to_lowercase()),
                        _ => compare(&v, target).is_eq(),
                    };
                    if hit && (reverse || best.is_none()) {
                        best = Some((i, v));
                    }
                }
                Seek::Nearest {
                    below,
                    last_of_ties,
                } => {
                    let ord = compare(&v, target);
                    if (below && ord.is_gt()) || (!below && ord.is_lt()) {
                        return;
                    }
                    let better = best.as_ref().is_none_or(|(_, b)| {
                        // Closer means larger when looking below, smaller above.
                        let closer = compare(&v, b);
                        let closer = if below { closer } else { closer.reverse() };
                        closer.is_gt() || (closer.is_eq() && last_of_ties)
                    });
                    if better {
                        best = Some((i, v));
                    }
                }
            }
        });
        best.map(|(i, _)| i)
    }

    /// VLOOKUP, HLOOKUP, XLOOKUP, MATCH and LOOKUP.
    pub(super) fn lookup(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let target = self.arg_scalar(&args[0]).check()?;
        match name {
            "LOOKUP" => {
                let area = self.area(&args[1])?;
                let nearest = Seek::Nearest {
                    below: true,
                    last_of_ties: true,
                };
                let (rows, cols) = (area.rows(), area.cols());
                let Some(result) = args.get(2) else {
                    // The array form searches the first row of a wide block,
                    // else the first column, and returns from the last.
                    let wide = cols > rows;
                    let line = if wide {
                        area.part(0, 0, 1, cols)
                    } else {
                        area.part(0, 0, rows, 1)
                    };
                    let i = self
                        .seek(&line, &target, nearest, false)
                        .ok_or(CellError::NA)?;
                    let (r, c) = if wide { (rows - 1, i) } else { (i, cols - 1) };
                    return Ok(self.area_get(&area, r, c));
                };
                area.line_len().ok_or(CellError::NA)?;
                let ret = self.area(result)?;
                ret.line_len().ok_or(CellError::NA)?;
                let i = self
                    .seek(&area, &target, nearest, false)
                    .ok_or(CellError::NA)?;
                let (r, c) = ret.line_pos(i);
                match ret {
                    // A result range shorter than the lookup line reads on
                    // past its end.
                    Area::Range(sheet, range) => {
                        let at = CellRef::new(range.start.row + r, range.start.col + c);
                        if at.row >= crate::MAX_ROWS || at.col >= crate::MAX_COLS {
                            return Err(CellError::Ref);
                        }
                        Ok(self.cells.value(sheet, at).into())
                    }
                    Area::Array(a) if r < a.rows() && c < a.cols() => Ok(a.get(r, c).clone()),
                    Area::Array(_) => Err(CellError::NA),
                }
            }
            "VLOOKUP" | "HLOOKUP" => {
                let table = self.area(&args[1])?;
                let index = num(2)?.trunc();
                let approximate = match args.get(3) {
                    Some(a) => self.arg_scalar(a).to_bool()?,
                    None => true,
                };
                let vertical = name == "VLOOKUP";
                let across = if vertical { table.cols() } else { table.rows() };
                if index < 1. {
                    return Err(CellError::Value);
                }
                if index > f64::from(across) {
                    return Err(CellError::Ref);
                }
                let line = if vertical {
                    table.part(0, 0, table.rows(), 1)
                } else {
                    table.part(0, 0, 1, table.cols())
                };
                let seek = if approximate {
                    Seek::Nearest {
                        below: true,
                        last_of_ties: true,
                    }
                } else {
                    Seek::Exact { wildcards: true }
                };
                let i = self
                    .seek(&line, &target, seek, false)
                    .ok_or(CellError::NA)?;
                let k = index as u32 - 1;
                let (r, c) = if vertical { (i, k) } else { (k, i) };
                Ok(self.area_get(&table, r, c))
            }
            "MATCH" => {
                let line = self.area(&args[1])?;
                if line.line_len().is_none() {
                    return Err(CellError::NA);
                }
                let kind = match args.get(2) {
                    Some(a) => self.arg_scalar(a).to_number()?,
                    None => 1.,
                };
                let seek = if kind == 0. {
                    Seek::Exact { wildcards: true }
                } else {
                    Seek::Nearest {
                        below: kind > 0.,
                        last_of_ties: true,
                    }
                };
                let i = self
                    .seek(&line, &target, seek, false)
                    .ok_or(CellError::NA)?;
                Ok(Value::Number(f64::from(i) + 1.))
            }
            "XLOOKUP" => {
                let lookup = self.area(&args[1])?;
                let ret = self.area(&args[2])?;
                let n = lookup.line_len().ok_or(CellError::Value)?;
                // A column lookup returns a row of the result, a row
                // lookup a column, which spill when wider than one cell.
                let down = lookup.cols() == 1 && ret.rows() == n;
                if !down && !(lookup.rows() == 1 && ret.cols() == n) {
                    return Err(CellError::Value);
                }
                let mode = |i: usize, default: f64| match args.get(i) {
                    Some(Arg::Value(Value::Blank)) | None => Ok(default),
                    Some(a) => self.arg_scalar(a).to_number(),
                };
                // Binary search modes (2, -2) search the same way, just slower.
                let reverse = match mode(5, 1.)?.trunc() as i64 {
                    1 | 2 => false,
                    -1 | -2 => true,
                    _ => return Err(CellError::Value),
                };
                let seek = match mode(4, 0.)?.trunc() as i64 {
                    0 => Seek::Exact { wildcards: false },
                    2 => Seek::Exact { wildcards: true },
                    m @ (-1 | 1) => Seek::Nearest {
                        below: m < 0,
                        last_of_ties: reverse,
                    },
                    _ => return Err(CellError::Value),
                };
                match self.seek(&lookup, &target, seek, reverse) {
                    Some(i) if down => Ok(self.part_value(&ret, i, 0, 1, ret.cols())),
                    Some(i) => Ok(self.part_value(&ret, 0, i, ret.rows(), 1)),
                    None => match args.get(3) {
                        Some(Arg::Value(Value::Blank)) | None => Err(CellError::NA),
                        Some(a) => Ok(self.arg_scalar(a)),
                    },
                }
            }
            _ => Err(CellError::Name),
        }
    }

    fn criterion(&self, arg: &Arg) -> Result<Criterion> {
        Ok(match self.arg_scalar(arg) {
            Value::Number(n) => Criterion::equal_number(n),
            // An empty criteria cell means 0, as in other spreadsheets.
            Value::Blank | Value::Array(_) => Criterion::equal_number(0.),
            Value::Bool(b) => Criterion::equal_bool(b),
            Value::Text(t) => Criterion::parse(&t),
            Value::Error(e) => return Err(e),
        })
    }

    /// SUMIF, SUMIFS, COUNTIF, COUNTIFS, AVERAGEIF and AVERAGEIFS.
    pub(super) fn conditional(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let ifs = name.ends_with('S');
        // (range, criterion) pairs, and the range whose numbers are used.
        let (pairs, values): (&[Arg], Option<&Arg>) = match name {
            "COUNTIF" | "COUNTIFS" => (args, None),
            "SUMIF" | "AVERAGEIF" => (&args[..2], Some(args.get(2).unwrap_or(&args[0]))),
            _ => (&args[1..], Some(&args[0])),
        };
        let (pairs, []) = pairs.as_chunks::<2>() else {
            return Err(CellError::Value);
        };
        let mut criteria = Vec::with_capacity(pairs.len());
        for [range, criterion] in pairs {
            let (sheet, range) = self.range_arg(range)?;
            criteria.push((sheet, range, self.criterion(criterion)?));
        }
        let shape = |r: &CellRange| (r.rows(), r.cols());
        let (rows, cols) = shape(&criteria[0].1);
        if criteria.iter().any(|(_, r, _)| shape(r) != (rows, cols)) {
            return Err(CellError::Value);
        }
        let holds = |dr: u32, dc: u32| {
            criteria.iter().all(|(sheet, r, c)| {
                let at = CellRef::new(r.start.row + dr, r.start.col + dc);
                c.matches(self.cells.value(*sheet, at))
            })
        };

        let Some(values) = values else {
            // Count the positions where every criterion holds, visiting only
            // the filled cells of a range whose criterion skips blanks.
            let mut count = 0u64;
            match criteria.iter().find(|(_, _, c)| !c.matches(None)) {
                Some((sheet, r, _)) => self.cells.for_each_cell(*sheet, *r, &mut |at, _| {
                    count += u64::from(holds(at.row - r.start.row, at.col - r.start.col));
                }),
                None => {
                    for dr in 0..rows {
                        for dc in 0..cols {
                            count += u64::from(holds(dr, dc));
                        }
                    }
                }
            }
            return Ok(Value::Number(count as f64));
        };

        let (sheet, r) = self.range_arg(values)?;
        // SUMIF sizes its sum range like the criteria range; SUMIFS insists.
        if ifs && shape(&r) != (rows, cols) {
            return Err(CellError::Value);
        }
        let r = CellRange::new(
            r.start,
            r.start.offset(i64::from(rows) - 1, i64::from(cols) - 1),
        );
        let (mut sum, mut count, mut error) = (0., 0u32, None);
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        self.cells.for_each_cell(sheet, r, &mut |at, v| {
            if !holds(at.row - r.start.row, at.col - r.start.col) {
                return;
            }
            match v {
                CellValue::Number(n) => {
                    sum += n;
                    count += 1;
                    min = min.min(*n);
                    max = max.max(*n);
                }
                CellValue::Error(e) => {
                    error.get_or_insert(*e);
                }
                CellValue::Text(_) | CellValue::Bool(_) => {}
            }
        });
        if let Some(e) = error {
            return Err(e);
        }
        // With nothing matching, MAXIFS and MINIFS give 0.
        match name {
            "MAXIFS" => return Ok(Value::Number(if count == 0 { 0. } else { max })),
            "MINIFS" => return Ok(Value::Number(if count == 0 { 0. } else { min })),
            _ => {}
        }
        if name.starts_with("AVERAGE") {
            if count == 0 {
                return Err(CellError::Div0);
            }
            return Ok(Value::number(sum / f64::from(count)));
        }
        Ok(Value::number(sum))
    }

    /// SUMPRODUCT: multiplies same-shaped ranges cell by cell and adds the
    /// products, counting anything but numbers as 0.
    pub(super) fn sum_product(&self, args: &[Arg]) -> Result<Value> {
        let areas = args
            .iter()
            .map(|a| self.area(a))
            .collect::<Result<Vec<_>>>()?;
        let first = &areas[0];
        if areas
            .iter()
            .any(|a| (a.rows(), a.cols()) != (first.rows(), first.cols()))
        {
            return Err(CellError::Value);
        }
        // Only positions filled in the first area can add anything.
        let (mut sum, mut error) = (0., None);
        self.area_for_each(first, &mut |r, c, _| {
            let mut product = 1.;
            for area in &areas {
                match self.area_get(area, r, c) {
                    Value::Number(n) => product *= n,
                    Value::Error(e) => {
                        error.get_or_insert(e);
                        return;
                    }
                    _ => product = 0.,
                }
            }
            sum += product;
        });
        match error {
            Some(e) => Err(e),
            None => Ok(Value::number(sum)),
        }
    }

    /// COUNTBLANK: empty cells, and cells holding empty text.
    pub(super) fn count_blank(&self, arg: &Arg) -> Result<Value> {
        let (sheet, r) = self.range_arg(arg)?;
        let mut filled = 0u64;
        self.cells.for_each_cell(sheet, r, &mut |_, v| {
            filled += u64::from(!matches!(v, CellValue::Text(t) if t.is_empty()));
        });
        let area = u64::from(r.rows()) * u64::from(r.cols());
        Ok(Value::Number((area - filled) as f64))
    }
}
