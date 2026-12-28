//! Array values: a block of values that a formula computes, such as
//! `{1,2;3,4}`, `A1:A3*2` or `SEQUENCE(5)`, and the areas (ranges or
//! arrays) that functions read row by row and column by column.

use std::rc::Rc;

use super::meter::{self, Held};
use super::{Arg, Eval, Result, Value};
use crate::{CellError, CellRange, CellRef, CellValue, SheetId};

/// Most cells one array may hold, to keep a formula such as
/// `SEQUENCE(1E6, 1E4)` from exhausting memory.
pub(super) const MAX_CELLS: u64 = 1 << 22;

/// A block of values, row by row. Values in it are never arrays.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Array {
    rows: u32,
    cols: u32,
    data: Vec<Value>,
    /// The memory it takes, of what a formula may.
    held: Held,
    /// How deep the LAMBDAs among its values are nested.
    nested: u32,
}

/// What one value of an array takes besides its text.
const VALUE_BYTES: u64 = size_of::<Value>() as u64;

/// Steps for finding one cell by its place.
const CELL: u64 = 16;

/// How many values are made between two looks at how much a formula has
/// left.
const STRETCH: usize = 1 << 12;

impl Array {
    pub fn new(rows: u32, cols: u32, data: Vec<Value>) -> Self {
        debug_assert_eq!(data.len() as u64, u64::from(rows) * u64::from(cols));
        meter::spend(4 * data.len() as u64);
        let (mut text, mut nested) = (0, 0);
        for v in &data {
            match v {
                Value::Text(t) => text += t.len() as u64,
                Value::Lambda(f) => nested = f.nested.max(nested),
                _ => {}
            }
        }
        Self {
            rows,
            cols,
            held: Held::new(data.len() as u64 * VALUE_BYTES + text),
            nested,
            data,
        }
    }

    /// An array of `rows` by `cols` from a function of each position;
    /// `#NUM!` when it would be too big.
    pub fn build(rows: u32, cols: u32, mut f: impl FnMut(u32, u32) -> Value) -> Result<Self> {
        if u64::from(rows) * u64::from(cols) > MAX_CELLS {
            return Err(CellError::Num);
        }
        let count = u64::from(rows) * u64::from(cols);
        if !meter::spend(16 * count) || !meter::holds(count * VALUE_BYTES) {
            return Err(CellError::Num);
        }
        let mut data = Vec::with_capacity(count as usize);
        // Counted anew when it is done; until then the text it has so far
        // is memory too.
        let mut held = Held::new(count * VALUE_BYTES);
        let mut text = 0;
        for r in 0..rows {
            for c in 0..cols {
                let value = f(r, c);
                if let Value::Text(t) = &value {
                    text += t.len() as u64;
                }
                data.push(value);
                if data.len().is_multiple_of(STRETCH) {
                    held.add(std::mem::take(&mut text));
                    if meter::is_out() {
                        return Err(CellError::Num);
                    }
                }
            }
        }
        drop(held);
        Ok(Self::new(rows, cols, data))
    }

    pub fn nested(&self) -> u32 {
        self.nested
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn get(&self, r: u32, c: u32) -> &Value {
        &self.data[(r * self.cols + c) as usize]
    }

    pub fn values(&self) -> &[Value] {
        &self.data
    }

    /// The value at `(r, c)` when this array is stretched to a bigger
    /// shape: a single row or column repeats, and positions beyond the
    /// array are `#N/A`, as in Excel.
    pub fn stretched(&self, r: u32, c: u32) -> Value {
        let r = if self.rows == 1 { 0 } else { r };
        let c = if self.cols == 1 { 0 } else { c };
        if r < self.rows && c < self.cols {
            self.get(r, c).clone()
        } else {
            Value::Error(CellError::NA)
        }
    }

    pub fn into_value(self) -> Value {
        if self.rows == 1 && self.cols == 1 {
            self.data.into_iter().next().unwrap_or(Value::Blank)
        } else {
            Value::Array(Rc::new(self))
        }
    }
}

/// The rows and columns of a value, `(1, 1)` for one that is not an array.
pub(super) fn shape(v: &Value) -> (u32, u32) {
    match v {
        Value::Array(a) => (a.rows, a.cols),
        _ => (1, 1),
    }
}

/// `v` at `(r, c)` of a broadcast: a single value applies everywhere.
pub(super) fn stretched(v: &Value, r: u32, c: u32) -> Value {
    match v {
        Value::Array(a) => a.stretched(r, c),
        v => v.clone(),
    }
}

/// Combines values position by position, broadcasting single values and
/// single rows or columns across the others; a plain value when none is
/// an array.
pub(super) fn zip(values: &[&Value], mut f: impl FnMut(&[Value]) -> Value) -> Value {
    if !values.iter().any(|v| matches!(v, Value::Array(_))) {
        let plain: Vec<Value> = values.iter().map(|v| (*v).clone()).collect();
        return f(&plain);
    }
    // Each position has a copy of a single text.
    let copied: u64 = values
        .iter()
        .map(|v| match v {
            Value::Text(t) => 32 + t.len() as u64 / 16,
            _ => 4,
        })
        .sum();
    let (rows, cols) = values
        .iter()
        .map(|v| shape(v))
        .fold((1, 1), |(r, c), (vr, vc)| (r.max(vr), c.max(vc)));
    meter::spend(copied * u64::from(rows) * u64::from(cols));
    let mut cell = Vec::with_capacity(values.len());
    Array::build(rows, cols, |r, c| {
        cell.clear();
        cell.extend(values.iter().map(|v| stretched(v, r, c)));
        f(&cell)
    })
    .map_or_else(Value::Error, Array::into_value)
}

/// Where a function reads a block of values from: cells of a range, or an
/// array computed in the formula.
#[derive(Debug, Clone)]
pub(super) enum Area {
    Range(SheetId, CellRange),
    Array(Rc<Array>),
}

impl Area {
    pub fn cells(&self) -> u64 {
        u64::from(self.rows()) * u64::from(self.cols())
    }

    /// `#NUM!` when the cells of the area are more than a formula may
    /// read, for a function that looks at the empty ones too, or `keeps`
    /// them all in memory.
    pub fn read_whole(&self, keeps: bool) -> Result<()> {
        let room = meter::affords(self.cells().saturating_mul(CELL))
            && (!keeps || meter::holds(self.cells().saturating_mul(VALUE_BYTES)));
        if room { Ok(()) } else { Err(CellError::Num) }
    }

    pub fn rows(&self) -> u32 {
        match self {
            Self::Range(_, r) => r.rows(),
            Self::Array(a) => a.rows,
        }
    }

    pub fn cols(&self) -> u32 {
        match self {
            Self::Range(_, r) => r.cols(),
            Self::Array(a) => a.cols,
        }
    }

    /// The part `rows` by `cols` from `(r, c)`, which must lie inside.
    pub fn part(&self, r: u32, c: u32, rows: u32, cols: u32) -> Self {
        match self {
            Self::Range(sheet, range) => {
                let start = CellRef::new(range.start.row + r, range.start.col + c);
                let end = CellRef::new(start.row + rows - 1, start.col + cols - 1);
                Self::Range(*sheet, CellRange::new(start, end))
            }
            Self::Array(a) => {
                let row = |i| (c..c + cols).map(move |j| a.get(i, j).clone());
                let data = (r..r + rows).flat_map(row).collect();
                Self::Array(Rc::new(Array::new(rows, cols, data)))
            }
        }
    }

    /// How many cells a single row or column has; `None` for a block.
    pub fn line_len(&self) -> Option<u32> {
        if self.cols() == 1 {
            Some(self.rows())
        } else if self.rows() == 1 {
            Some(self.cols())
        } else {
            None
        }
    }

    /// The position `i` steps into a single row or column.
    pub fn line_pos(&self, i: u32) -> (u32, u32) {
        if self.cols() == 1 { (i, 0) } else { (0, i) }
    }
}

impl Eval<'_> {
    /// The block of values an argument holds: a range, an array, or a
    /// single value as a one-cell array. Errors pass through.
    pub(super) fn area(&self, arg: &Arg) -> Result<Area> {
        Ok(match arg {
            Arg::Range(sheet, r) => Area::Range(*sheet, *r),
            Arg::Value(Value::Array(a)) => Area::Array(a.clone()),
            Arg::Value(Value::Error(e)) => return Err(*e),
            Arg::Value(v) => Area::Array(Rc::new(Array::new(1, 1, vec![v.clone()]))),
            Arg::Union(_) => return Err(CellError::Value),
        })
    }

    /// The value at `(r, c)` of an area.
    pub(super) fn area_get(&self, area: &Area, r: u32, c: u32) -> Value {
        match area {
            Area::Range(sheet, range) => {
                meter::spend(CELL);
                let at = CellRef::new(range.start.row + r, range.start.col + c);
                self.cells.value(*sheet, at).into()
            }
            Area::Array(a) => {
                meter::spend(4);
                a.get(r, c).clone()
            }
        }
    }

    /// Calls `f` with the position and value of every filled cell of an
    /// area, row by row; blank cells of ranges are skipped.
    pub(super) fn area_for_each(&self, area: &Area, f: &mut dyn FnMut(u32, u32, Value)) {
        match area {
            Area::Range(sheet, range) => self.cells.for_each_cell(*sheet, *range, &mut |at, v| {
                f(
                    at.row - range.start.row,
                    at.col - range.start.col,
                    Value::from(Some(v)),
                );
            }),
            Area::Array(a) => {
                for r in 0..a.rows {
                    for c in 0..a.cols {
                        let v = a.get(r, c);
                        if *v != Value::Blank {
                            f(r, c, v.clone());
                        }
                    }
                }
            }
        }
    }

    /// The values of a range as an array, blanks included.
    pub(super) fn range_array(&self, sheet: SheetId, range: CellRange) -> Result<Array> {
        if u64::from(range.rows()) * u64::from(range.cols()) > MAX_CELLS {
            return Err(CellError::Num);
        }
        let count = u64::from(range.rows()) * u64::from(range.cols());
        if !meter::spend(count) || !meter::holds(count * VALUE_BYTES) {
            return Err(CellError::Num);
        }
        let mut data = vec![Value::Blank; count as usize];
        let cols = range.cols();
        self.cells.for_each_cell(sheet, range, &mut |at, v| {
            let i = (at.row - range.start.row) * cols + (at.col - range.start.col);
            data[i as usize] = Value::from(Some(v));
        });
        Ok(Array::new(range.rows(), cols, data))
    }

    /// The cached values of cells of another workbook's `sheet`.
    pub(super) fn external_array(
        &self,
        sheet: &crate::ExternalSheet,
        range: CellRange,
    ) -> Result<Array> {
        let count = u64::from(range.rows()) * u64::from(range.cols());
        if count > MAX_CELLS || !meter::spend(CELL * count) || !meter::holds(count * VALUE_BYTES) {
            return Err(CellError::Num);
        }
        let (rows, cols) = (range.rows(), range.cols());
        let mut data = vec![Value::Blank; (rows * cols) as usize];
        let mut put = |at: CellRef, v: &CellValue| {
            let i = (at.row - range.start.row) * cols + (at.col - range.start.col);
            data[i as usize] = Value::from(Some(v));
        };
        // Whichever there is less of: the cells asked for or those known.
        if data_len(rows, cols) <= sheet.cells.len() {
            for row in range.start.row..=range.end.row {
                for col in range.start.col..=range.end.col {
                    let at = CellRef::new(row, col);
                    if let Some(v) = sheet.cells.get(&at) {
                        put(at, v);
                    }
                }
            }
        } else {
            for (at, v) in sheet.cells.iter().filter(|(at, _)| range.contains(**at)) {
                put(*at, v);
            }
        }
        Ok(Array::new(rows, cols, data))
    }
}

fn data_len(rows: u32, cols: u32) -> usize {
    rows as usize * cols as usize
}

/// A computed array as cells show it: blanks as 0.
pub(super) fn cell_values(a: &Array) -> Vec<CellValue> {
    a.values()
        .iter()
        .cloned()
        .map(super::to_cell_value)
        .collect()
}
