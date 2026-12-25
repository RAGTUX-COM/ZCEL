//! Functions that build or describe references: OFFSET, INDIRECT, INDEX,
//! CHOOSE, ROW, COLUMN, ROWS, COLUMNS, ADDRESS and ISFORMULA.

use super::array::{Area, Array};
use super::{Arg, Eval, Result, Value};
use crate::formula::{Expr, quote_sheet_name};
use crate::{CellError, CellRange, CellRef, MAX_COLS, MAX_ROWS, SheetId, column_name};

/// A range `rows` by `cols` from `(row, col)`, which may be negative to
/// grow up or left; `None` if any of it is off the sheet.
fn area(row: i64, col: i64, rows: i64, cols: i64) -> Option<CellRange> {
    let span = |from: i64, n: i64| {
        if n > 0 {
            (from, from + n - 1)
        } else {
            (from + n + 1, from)
        }
    };
    let (top, bottom) = span(row, rows);
    let (left, right) = span(col, cols);
    let fits = |lo: i64, hi: i64, max: u32| lo >= 0 && hi < i64::from(max);
    if !fits(top, bottom, MAX_ROWS) || !fits(left, right, MAX_COLS) {
        return None;
    }
    Some(CellRange::new(
        CellRef::new(top as u32, left as u32),
        CellRef::new(bottom as u32, right as u32),
    ))
}

/// One end of an A1 reference: `B2`, `$B$2`, a whole column `B` or a whole
/// row `2`, as `(row, col)` with `None` for the part left out.
fn a1_part(s: &str) -> Option<(Option<u32>, Option<u32>)> {
    let s = s.strip_prefix('$').unwrap_or(s);
    let letters = s
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(s.len());
    let (col, rest) = s.split_at(letters);
    let row = match col {
        "" => rest,
        _ => rest.strip_prefix('$').unwrap_or(rest),
    };
    if !row.bytes().all(|b| b.is_ascii_digit()) || (col.is_empty() && row.is_empty()) {
        return None;
    }
    let col = match col {
        "" => None,
        letters if letters.len() <= 3 => {
            let n = letters.bytes().fold(0u32, |n, b| {
                n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1
            });
            Some(n - 1).filter(|c| *c < MAX_COLS)
        }
        _ => return None,
    };
    let row = match row {
        "" => None,
        digits => Some(
            digits
                .parse::<u32>()
                .ok()
                .filter(|r| (1..=MAX_ROWS).contains(r))?
                - 1,
        ),
    };
    if col.is_none() && letters > 0 {
        return None;
    }
    Some((row, col))
}

/// One end of an R1C1 reference relative to `origin`: `R2C3`, `R[-1]C`,
/// `R2` (a row) or `C[1]` (a column).
fn r1c1_part(s: &str, origin: Option<CellRef>) -> Option<(Option<u32>, Option<u32>)> {
    // `R`/`C` followed by nothing (this line), a number, or `[offset]`.
    fn line(s: &str, here: Option<u32>, max: u32) -> Option<(u32, &str)> {
        let resolve = |n: i64| u32::try_from(n).ok().filter(|n| *n < max);
        if let Some(rest) = s.strip_prefix('[') {
            let (offset, rest) = rest.split_once(']')?;
            let offset: i64 = offset.parse().ok()?;
            return Some((resolve(i64::from(here?) + offset)?, rest));
        }
        let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        if digits == 0 {
            return Some((here?, s));
        }
        let n: i64 = s[..digits].parse().ok()?;
        Some((resolve(n - 1)?, &s[digits..]))
    }
    let upper = s.to_ascii_uppercase();
    let (mut row, mut col) = (None, None);
    let mut rest = upper.as_str();
    if let Some(r) = rest.strip_prefix('R') {
        let (n, r) = line(r, origin.map(|o| o.row), MAX_ROWS)?;
        row = Some(n);
        rest = r;
    }
    if let Some(c) = rest.strip_prefix('C') {
        let (n, c) = line(c, origin.map(|o| o.col), MAX_COLS)?;
        col = Some(n);
        rest = c;
    }
    (rest.is_empty() && (row.is_some() || col.is_some())).then_some((row, col))
}

/// A reference written in A1 (`a1`) or R1C1 notation without a sheet:
/// a cell, a range between two cells, whole columns or whole rows.
fn parse_area(s: &str, a1: bool, origin: Option<CellRef>) -> Option<CellRange> {
    let part = |p: &str| {
        if a1 {
            a1_part(p.trim())
        } else {
            r1c1_part(p.trim(), origin)
        }
    };
    let (first, second) = match s.split_once(':') {
        Some((a, b)) => (part(a)?, Some(part(b)?)),
        None => (part(s)?, None),
    };
    let corner = |(row, col): (Option<u32>, Option<u32>)| Some(CellRef::new(row?, col?));
    match second {
        // R1C1 text can name a whole row or column on its own.
        None if !a1 => parse_area(&format!("{s}:{s}"), false, origin),
        None => corner(first).map(CellRange::single),
        Some(second) => match (first, second) {
            // Whole columns, `B:D`.
            ((None, Some(a)), (None, Some(b))) => Some(CellRange::new(
                CellRef::new(0, a),
                CellRef::new(MAX_ROWS - 1, b),
            )),
            // Whole rows, `2:5`.
            ((Some(a), None), (Some(b), None)) => Some(CellRange::new(
                CellRef::new(a, 0),
                CellRef::new(b, MAX_COLS - 1),
            )),
            _ => Some(CellRange::new(corner(first)?, corner(second)?)),
        },
    }
}

/// Splits `Sheet!A1` or `'My Sheet'!A1` into the sheet name and the rest.
fn split_sheet(s: &str) -> Option<(Option<String>, &str)> {
    if let Some(quoted) = s.strip_prefix('\'') {
        let mut name = String::new();
        let mut chars = quoted.char_indices();
        while let Some((i, c)) = chars.next() {
            if c != '\'' {
                name.push(c);
                continue;
            }
            if quoted[i + 1..].starts_with('\'') {
                name.push('\'');
                chars.next();
                continue;
            }
            return Some((Some(name), quoted[i + 1..].strip_prefix('!')?));
        }
        return None;
    }
    Some(match s.rsplit_once('!') {
        Some((sheet, rest)) => (Some(sheet.to_owned()), rest),
        None => (None, s),
    })
}

impl Eval<'_> {
    /// The argument CHOOSE picks.
    pub(super) fn choice<'e>(&self, index: &Value, args: &'e [Expr]) -> Result<&'e Expr> {
        let i = index.to_number()?.trunc();
        if i < 1. || i >= args.len() as f64 {
            return Err(CellError::Value);
        }
        Ok(&args[i as usize])
    }

    /// Notes a reference worked out at run time, which the recalculation
    /// needs to know the formula reads.
    pub(super) fn resolved(&self, sheet: SheetId, range: CellRange) -> Arg {
        self.reads.borrow_mut().push((sheet, range));
        Arg::Range(sheet, range)
    }

    /// An argument asked only for its place or size: a reference worked
    /// out at run time from numbers or text is then not read, wherever it
    /// lands, though what it was worked out from is.
    pub(super) fn place_arg(&self, expr: &Expr) -> Arg {
        let before = self.reads.borrow().len();
        let arg = self.arg(expr);
        let worked_out = match expr {
            Expr::Call(name, _) => matches!(name.as_str(), "OFFSET" | "INDIRECT"),
            Expr::RangeOf(..) => true,
            _ => false,
        };
        if let (true, Arg::Range(sheet, range)) = (worked_out, &arg) {
            let mut reads = self.reads.borrow_mut();
            if reads.len() > before && reads.last() == Some(&(*sheet, *range)) {
                reads.pop();
            }
        }
        arg
    }

    /// OFFSET, INDIRECT and INDEX, which return references.
    pub(super) fn reference_call(&self, name: &str, args: &[Expr]) -> Result<Arg> {
        match name {
            "OFFSET" => {
                self.volatile.set(true);
                let base = self.arg(&args[0]);
                let (sheet, base) = self.range_arg(&base)?;
                let rest: Vec<Arg> = args[1..].iter().map(|a| self.arg(a)).collect();
                let num = |i: usize| self.arg_scalar(&rest[i]).to_number().map(f64::trunc);
                let (rows, cols) = (num(0)?, num(1)?);
                let height = self.opt_number(&rest, 2, f64::from(base.rows()))?.trunc();
                let width = self.opt_number(&rest, 3, f64::from(base.cols()))?.trunc();
                if height == 0. || width == 0. {
                    return Err(CellError::Ref);
                }
                let far = 4. * f64::from(MAX_ROWS);
                if [rows, cols, height, width].iter().any(|n| n.abs() > far) {
                    return Err(CellError::Ref);
                }
                let range = area(
                    i64::from(base.start.row) + rows as i64,
                    i64::from(base.start.col) + cols as i64,
                    height as i64,
                    width as i64,
                )
                .ok_or(CellError::Ref)?;
                Ok(self.resolved(sheet, range))
            }
            "INDIRECT" => {
                self.volatile.set(true);
                let text = self.value(&args[0]).to_text()?;
                let a1 = match args.get(1) {
                    None | Some(Expr::Empty) => true,
                    Some(e) => self.value(e).to_bool()?,
                };
                let text = text.trim();
                let (sheet, rest) = split_sheet(text).ok_or(CellError::Ref)?;
                let sheet = match sheet {
                    Some(name) => self.cells.sheet_by_name(&name).ok_or(CellError::Ref)?,
                    None => self.sheet.get(),
                };
                if let Some(range) = parse_area(rest, a1, self.origin) {
                    return Ok(self.resolved(sheet, range));
                }
                // A defined name that stands for a reference.
                if text == rest && !rest.is_empty() {
                    let arg = self.named(rest, |e| self.arg(e), |e| Arg::Value(Value::Error(e)));
                    if let Arg::Range(sheet, range) = arg {
                        return Ok(self.resolved(sheet, range));
                    }
                }
                Err(CellError::Ref)
            }
            "INDEX" => {
                let args: Vec<Arg> = args.iter().map(|a| self.arg(a)).collect();
                // Of a reference to several areas, `area_num` picks one.
                let area_num = self.opt_number(&args, 3, 1.)?.trunc();
                let chosen = match &args[0] {
                    Arg::Union(areas) => {
                        if area_num < 1. || area_num > areas.len() as f64 {
                            return Err(CellError::Ref);
                        }
                        let (sheet, r) = areas[area_num as usize - 1];
                        Arg::Range(sheet, r)
                    }
                    _ if area_num != 1. => return Err(CellError::Ref),
                    arg => arg.clone(),
                };
                let area = self.area(&chosen)?;
                let (rows, cols) = (area.rows(), area.cols());
                let num = |i: usize| self.opt_number(&args, i, 0.).map(f64::trunc);
                // With one index, a single row is indexed by column.
                let (row, col) = match args.get(2) {
                    Some(_) => (num(1)?, num(2)?),
                    None if rows == 1 => (1., num(1)?),
                    None => (num(1)?, 0.),
                };
                if row < 0. || col < 0. {
                    return Err(CellError::Value);
                }
                if row > f64::from(rows) || col > f64::from(cols) {
                    return Err(CellError::Ref);
                }
                // 0 stands for the whole row or column.
                let (top, height) = match row as u32 {
                    0 => (0, rows),
                    n => (n - 1, 1),
                };
                let (left, width) = match col as u32 {
                    0 => (0, cols),
                    n => (n - 1, 1),
                };
                Ok(match area.part(top, left, height, width) {
                    Area::Range(sheet, r) => Arg::Range(sheet, r),
                    Area::Array(a) => Arg::Value(Array::clone(&a).into_value()),
                })
            }
            // TRIMRANGE(range, [row_trim], [col_trim]): the range without its
            // blank leading (1), trailing (2) or both (3, the default) rows
            // and columns.
            "TRIMRANGE" => {
                let args: Vec<Arg> = args.iter().map(|a| self.arg(a)).collect();
                let (sheet, range) = self.range_arg(&args[0])?;
                let mode = |i: usize| -> Result<(bool, bool)> {
                    Ok(match self.opt_number(&args, i, 3.)?.trunc() as i64 {
                        0 => (false, false),
                        1 => (true, false),
                        2 => (false, true),
                        3 => (true, true),
                        _ => return Err(CellError::Value),
                    })
                };
                let (rows_lead, rows_trail) = mode(1)?;
                let (cols_lead, cols_trail) = mode(2)?;
                let (mut top, mut bottom) = (u32::MAX, 0u32);
                let (mut left, mut right) = (u32::MAX, 0u32);
                self.cells.for_each_cell(sheet, range, &mut |at, _| {
                    top = top.min(at.row);
                    bottom = bottom.max(at.row);
                    left = left.min(at.col);
                    right = right.max(at.col);
                });
                if top == u32::MAX {
                    return Err(CellError::Ref);
                }
                let start = CellRef::new(
                    if rows_lead { top } else { range.start.row },
                    if cols_lead { left } else { range.start.col },
                );
                let end = CellRef::new(
                    if rows_trail { bottom } else { range.end.row },
                    if cols_trail { right } else { range.end.col },
                );
                Ok(self.resolved(sheet, CellRange::new(start, end)))
            }
            "ANCHORARRAY" => {
                let (sheet, at) = match &args[0] {
                    Expr::Ref(at) => (None, self.placed(&args[0], *at)?),
                    Expr::SheetRef(sheet, r) if r.is_single() => {
                        (Some(*sheet), self.placed_range(&args[0], *r)?.start)
                    }
                    // `A1:B2#`: no one cell spills it.
                    Expr::Range(_) | Expr::SheetRef(..) => return Err(CellError::Ref),
                    _ => return Err(CellError::Value),
                };
                let (sheet, range) = self.spill_ref(sheet, at)?;
                Ok(Arg::Range(sheet, range))
            }
            _ => Err(CellError::Name),
        }
    }

    /// ROW, COLUMN, ROWS, COLUMNS, ADDRESS and ISFORMULA.
    pub(super) fn reference_info(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        Ok(match name {
            // The rows of a range down a column, its columns along a row.
            "ROW" => {
                let (_, r) = self.range_arg(&args[0])?;
                let first = f64::from(r.start.row) + 1.;
                Array::build(r.rows(), 1, |i, _| Value::Number(first + f64::from(i)))?.into_value()
            }
            "COLUMN" => {
                let (_, r) = self.range_arg(&args[0])?;
                let first = f64::from(r.start.col) + 1.;
                Array::build(1, r.cols(), |_, i| Value::Number(first + f64::from(i)))?.into_value()
            }
            "ROWS" | "COLUMNS" => {
                // Several areas have no one size.
                if matches!(&args[0], Arg::Union(_)) {
                    return Err(CellError::Ref);
                }
                let area = self.area(&args[0])?;
                let n = if name == "ROWS" {
                    area.rows()
                } else {
                    area.cols()
                };
                Value::Number(f64::from(n))
            }
            "ADDRESS" => {
                let (row, col) = (num(0)?.trunc(), num(1)?.trunc());
                if !(1. ..=f64::from(MAX_ROWS)).contains(&row)
                    || !(1. ..=f64::from(MAX_COLS)).contains(&col)
                {
                    return Err(CellError::Value);
                }
                let (row, col) = (row as u32, col as u32);
                let kind = self.opt_number(args, 2, 1.)?.trunc();
                let (row_abs, col_abs) = match kind as i64 {
                    1 => (true, true),
                    2 => (true, false),
                    3 => (false, true),
                    4 => (false, false),
                    _ => return Err(CellError::Value),
                };
                let a1 = match args.get(3) {
                    Some(Arg::Value(Value::Blank)) | None => true,
                    Some(a) => self.arg_scalar(a).to_bool()?,
                };
                let address = if a1 {
                    let dollar = |abs: bool| if abs { "$" } else { "" };
                    format!(
                        "{}{}{}{row}",
                        dollar(col_abs),
                        column_name(col - 1),
                        dollar(row_abs)
                    )
                } else {
                    let part = |abs: bool, n: u32| {
                        if abs { n.to_string() } else { format!("[{n}]") }
                    };
                    format!("R{}C{}", part(row_abs, row), part(col_abs, col))
                };
                match args.get(4) {
                    Some(Arg::Value(Value::Blank)) | None => Value::Text(address),
                    Some(a) => {
                        let sheet = self.arg_scalar(a).to_text()?;
                        let sheet = if sheet.is_empty() {
                            sheet
                        } else {
                            quote_sheet_name(&sheet)
                        };
                        Value::Text(format!("{sheet}!{address}"))
                    }
                }
            }
            "ISFORMULA" => {
                let (sheet, r) = self.range_arg(&args[0])?;
                Value::Bool(self.cells.is_formula(sheet, r.start))
            }
            _ => return Err(CellError::Name),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> CellRange {
        let (x, y) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(x.parse().unwrap(), y.parse().unwrap())
    }

    #[test]
    fn reference_text_in_both_notations() {
        let origin = Some(CellRef::new(4, 2)); // C5
        for (text, a1, want) in [
            ("B2", true, Some(a("B2"))),
            ("$b$2:c$3", true, Some(a("B2:C3"))),
            ("B:C", true, Some(a("B1:C1048576"))),
            ("2:3", true, Some(a("A2:XFD3"))),
            ("B", true, None),
            ("XFE1", true, None),
            ("A0", true, None),
            ("R2C3", false, Some(a("C2"))),
            ("rc", false, Some(a("C5"))),
            ("R[-1]C[1]", false, Some(a("D4"))),
            ("R1C1:R2C2", false, Some(a("A1:B2"))),
            ("C2", false, Some(a("B1:B1048576"))),
            ("R[-9]C", false, None),
            ("A1", false, None),
        ] {
            assert_eq!(parse_area(text, a1, origin), want, "{text}");
        }
        assert_eq!(
            split_sheet("'It''s'!A1"),
            Some((Some("It's".to_owned()), "A1"))
        );
        assert_eq!(
            split_sheet("Data!A1"),
            Some((Some("Data".to_owned()), "A1"))
        );
    }
}
