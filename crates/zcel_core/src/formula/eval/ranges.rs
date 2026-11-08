//! Functions that work with the layout of ranges: lookups (VLOOKUP,
//! HLOOKUP, XLOOKUP, INDEX, MATCH), conditional aggregates (SUMIF,
//! COUNTIFS, ...), SUMPRODUCT and COUNTBLANK.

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
        Value::Blank | Value::Error(_) => None,
    }
}

/// How many cells a one-row or one-column range has; `None` for a block.
fn line_len(r: CellRange) -> Option<u32> {
    if r.cols() == 1 {
        Some(r.rows())
    } else if r.rows() == 1 {
        Some(r.cols())
    } else {
        None
    }
}

/// The cell `i` steps into a one-row or one-column range.
fn line_cell(r: CellRange, i: u32) -> CellRef {
    if r.cols() == 1 {
        CellRef::new(r.start.row + i, r.start.col)
    } else {
        CellRef::new(r.start.row, r.start.col + i)
    }
}

impl Eval<'_> {
    /// The sheet and range an argument refers to; other arguments are
    /// `#VALUE!` (or their own error).
    pub(super) fn range_arg(&self, arg: &Arg) -> Result<(SheetId, CellRange)> {
        match arg {
            Arg::Range(sheet, r) => Ok((*sheet, *r)),
            Arg::Value(Value::Error(e)) => Err(*e),
            Arg::Value(_) => Err(CellError::Value),
        }
    }

    fn value_at(&self, sheet: SheetId, at: CellRef) -> Value {
        self.cells.value(sheet, at).into()
    }

    /// Where in a one-row or one-column range `seek` finds `target`, as a
    /// 0-based position.
    fn seek(
        &self,
        sheet: SheetId,
        line: CellRange,
        target: &Value,
        seek: Seek,
        reverse: bool,
    ) -> Option<u32> {
        let want = kind(target)?;
        let pattern = match (seek, target) {
            (Seek::Exact { wildcards: true }, Value::Text(t)) if has_wildcards(t) => {
                Some(t.to_lowercase())
            }
            _ => None,
        };
        let mut best: Option<(u32, Value)> = None;
        self.cells.for_each_cell(sheet, line, &mut |at, v| {
            let v = Value::from(Some(v));
            if kind(&v) != Some(want) {
                return;
            }
            let i = (at.row - line.start.row) + (at.col - line.start.col);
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
                let (sheet, area) = self.range_arg(&args[1])?;
                let nearest = Seek::Nearest {
                    below: true,
                    last_of_ties: true,
                };
                let Some(result) = args.get(2) else {
                    // The array form searches the first row of a wide block,
                    // else the first column, and returns from the last.
                    let wide = area.cols() > area.rows();
                    let line = if wide {
                        CellRange::new(area.start, CellRef::new(area.start.row, area.end.col))
                    } else {
                        CellRange::new(area.start, CellRef::new(area.end.row, area.start.col))
                    };
                    let i = self
                        .seek(sheet, line, &target, nearest, false)
                        .ok_or(CellError::NA)?;
                    let at = if wide {
                        CellRef::new(area.end.row, area.start.col + i)
                    } else {
                        CellRef::new(area.start.row + i, area.end.col)
                    };
                    return Ok(self.value_at(sheet, at));
                };
                line_len(area).ok_or(CellError::NA)?;
                let (ret_sheet, ret) = self.range_arg(result)?;
                line_len(ret).ok_or(CellError::NA)?;
                let i = self
                    .seek(sheet, area, &target, nearest, false)
                    .ok_or(CellError::NA)?;
                // A result line shorter than the lookup line reads on past its end.
                let at = line_cell(ret, i);
                if at.row >= crate::MAX_ROWS || at.col >= crate::MAX_COLS {
                    return Err(CellError::Ref);
                }
                Ok(self.value_at(ret_sheet, at))
            }
            "VLOOKUP" | "HLOOKUP" => {
                let (sheet, table) = self.range_arg(&args[1])?;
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
                    CellRange::new(table.start, CellRef::new(table.end.row, table.start.col))
                } else {
                    CellRange::new(table.start, CellRef::new(table.start.row, table.end.col))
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
                    .seek(sheet, line, &target, seek, false)
                    .ok_or(CellError::NA)?;
                let k = index as u32 - 1;
                let at = if vertical {
                    CellRef::new(table.start.row + i, table.start.col + k)
                } else {
                    CellRef::new(table.start.row + k, table.start.col + i)
                };
                Ok(self.value_at(sheet, at))
            }
            "MATCH" => {
                let (sheet, line) = self.range_arg(&args[1])?;
                if line_len(line).is_none() {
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
                    .seek(sheet, line, &target, seek, false)
                    .ok_or(CellError::NA)?;
                Ok(Value::Number(f64::from(i) + 1.))
            }
            "XLOOKUP" => {
                let (sheet, lookup) = self.range_arg(&args[1])?;
                let (ret_sheet, ret) = self.range_arg(&args[2])?;
                // Only a single row or column can be returned for now.
                let n = line_len(lookup).ok_or(CellError::Value)?;
                if line_len(ret) != Some(n) {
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
                match self.seek(sheet, lookup, &target, seek, reverse) {
                    Some(i) => Ok(self.value_at(ret_sheet, line_cell(ret, i))),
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
            Value::Blank => Criterion::equal_number(0.),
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
        let ranges = args
            .iter()
            .map(|a| self.range_arg(a))
            .collect::<Result<Vec<_>>>()?;
        let (sheet, first) = ranges[0];
        if ranges
            .iter()
            .any(|(_, r)| (r.rows(), r.cols()) != (first.rows(), first.cols()))
        {
            return Err(CellError::Value);
        }
        let (mut sum, mut error) = (0., None);
        self.cells.for_each_cell(sheet, first, &mut |at, _| {
            let (dr, dc) = (at.row - first.start.row, at.col - first.start.col);
            let mut product = 1.;
            for (sheet, r) in &ranges {
                match self
                    .cells
                    .value(*sheet, CellRef::new(r.start.row + dr, r.start.col + dc))
                {
                    Some(CellValue::Number(n)) => product *= n,
                    Some(CellValue::Error(e)) => {
                        error.get_or_insert(*e);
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
