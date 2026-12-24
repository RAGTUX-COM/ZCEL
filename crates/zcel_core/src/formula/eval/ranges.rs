//! Functions that work with the layout of ranges: lookups (VLOOKUP,
//! HLOOKUP, XLOOKUP, INDEX, MATCH), conditional aggregates (SUMIF,
//! COUNTIFS, ...), SUMPRODUCT and COUNTBLANK.

use std::cmp::Ordering;

use super::array::{Area, Array};
use super::criteria::{Criterion, Glob, glob, glob_match_folded, glob_prefix, has_wildcards};
use super::fold::{FoldedText, cmp_text};
use super::index::{Key, MIN_INDEXED_CELLS, RangeIndex, fewest};
use super::{Arg, Eval, Result, Value, Watch, compare};
use crate::{CellError, CellPicture, CellRange, CellRef, CellValue, SheetId};

/// How a lookup picks its match among the values of a row or column.
#[derive(Debug, Clone, Copy)]
enum Seek {
    /// The first equal value (the last when searching backwards). Text
    /// lookups may use wildcards when `wildcards` is set.
    Exact { wildcards: bool },
    /// An equal value, or else the closest smaller (`below`) or larger one,
    /// scanning every value. Of several equally close values the last
    /// wins if `last_of_ties`.
    Nearest { below: bool, last_of_ties: bool },
}

/// What a binary search over a sorted line looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    Exact,
    /// An equal value, or else the closest smaller one.
    AtMost,
    /// An equal value, or else the closest larger one.
    AtLeast,
}

/// A value a lookup can match. Lookups only match numbers with numbers,
/// text with text and booleans with booleans; blanks and errors match
/// nothing.
#[derive(Debug, Clone, Copy)]
enum Item<'a> {
    Number(f64),
    Text(&'a str),
    Bool(bool),
    /// A picture in a cell, which only the same one finds.
    Picture(&'a CellPicture),
}

impl<'a> Item<'a> {
    /// Where the kind sorts among the others: numbers, text, booleans.
    fn rank(self) -> u8 {
        match self {
            Self::Number(_) => 0,
            Self::Text(_) => 1,
            Self::Bool(_) => 2,
            Self::Picture(_) => 3,
        }
    }

    fn of_cell(v: &'a CellValue) -> Option<Self> {
        match v {
            CellValue::Number(n) => Some(Self::Number(*n)),
            CellValue::Text(t) => Some(Self::Text(t)),
            CellValue::Bool(b) => Some(Self::Bool(*b)),
            CellValue::Picture(p) => Some(Self::Picture(p)),
            CellValue::Error(_) => None,
        }
    }

    fn of_value(v: &'a Value) -> Option<Self> {
        match v {
            Value::Number(n) => Some(Self::Number(*n)),
            Value::Text(t) => Some(Self::Text(t)),
            Value::Bool(b) => Some(Self::Bool(*b)),
            Value::Picture(p) => Some(Self::Picture(p)),
            Value::Blank | Value::Error(_) | Value::Array(_) | Value::Lambda(_) => None,
        }
    }
}

/// The value a lookup looks for, prepared once for comparing with every
/// cell: text folded, a wildcard pattern compiled.
enum Needle {
    Number(f64),
    Text(FoldedText),
    Bool(bool),
    Pattern(Vec<Glob>),
    Picture(std::sync::Arc<CellPicture>),
}

impl Needle {
    fn new(target: &Value, wildcards: bool) -> Option<Self> {
        Some(match target {
            Value::Number(n) => Self::Number(*n),
            Value::Text(t) => {
                let folded = FoldedText::new(t);
                if wildcards && has_wildcards(t) {
                    Self::Pattern(glob(folded.as_str()))
                } else {
                    Self::Text(folded)
                }
            }
            Value::Bool(b) => Self::Bool(*b),
            Value::Picture(p) => Self::Picture(p.clone()),
            Value::Blank | Value::Error(_) | Value::Array(_) | Value::Lambda(_) => return None,
        })
    }

    /// What to find in an index; patterns are searched cell by cell.
    fn key(&self) -> Option<Key<'_>> {
        match self {
            Self::Number(n) => Some(Key::Number(*n)),
            Self::Text(t) => Some(Key::Text(t)),
            Self::Bool(b) => Some(Key::Bool(*b)),
            Self::Pattern(_) | Self::Picture(_) => None,
        }
    }

    /// Whether a value equals this, or matches the pattern. Lookups
    /// match numbers exactly, not to 15 digits as criteria do.
    fn matches(&self, v: Item) -> bool {
        match (self, v) {
            (Self::Number(n), Item::Number(x)) => x == *n,
            (Self::Text(t), Item::Text(x)) => t.eq(x),
            (Self::Bool(b), Item::Bool(x)) => x == *b,
            (Self::Pattern(p), Item::Text(x)) => glob_match_folded(p, x),
            (Self::Picture(p), Item::Picture(x)) => **p == *x,
            _ => false,
        }
    }

    /// How a value orders against this for a nearest match: numbers
    /// exactly and before text, text ignoring case and before booleans;
    /// `None` for a pattern.
    fn cmp(&self, v: Item) -> Option<Ordering> {
        Some(match (self, v) {
            (Self::Number(n), Item::Number(x)) => exact(x, *n),
            (Self::Text(t), Item::Text(x)) => t.cmp_text(x),
            (Self::Bool(b), Item::Bool(x)) => x.cmp(b),
            (Self::Pattern(_) | Self::Picture(_), _) => return None,
            (Self::Number(_), _) => v.rank().cmp(&0),
            (Self::Text(_), _) => v.rank().cmp(&1),
            (Self::Bool(_), _) => v.rank().cmp(&2),
        })
    }
}

/// The filled cells of a range, by position.
enum Filled {
    Indexed(std::sync::Arc<RangeIndex>),
    Scanned(Vec<u32>),
}

impl Filled {
    fn positions(&self) -> &[u32] {
        match self {
            Self::Indexed(index) => index.filled(),
            Self::Scanned(positions) => positions,
        }
    }
}

/// How two numbers order exactly, as lookups compare them.
fn exact(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or_else(|| a.total_cmp(&b))
}

/// The best value a nearest-match lookup has found so far, kept without
/// allocating for each improvement.
#[derive(Default)]
struct Best {
    at: Option<u32>,
    /// The [`Item::rank`] of its kind.
    rank: u8,
    number: f64,
    text: String,
    bool: bool,
}

impl Best {
    fn set(&mut self, at: u32, v: Item) {
        self.at = Some(at);
        self.rank = v.rank();
        match v {
            Item::Number(n) => self.number = n,
            Item::Text(t) => {
                self.text.clear();
                self.text.push_str(t);
            }
            Item::Bool(b) => self.bool = b,
            Item::Picture(_) => {}
        }
    }

    /// How `v` orders against the best value, as [`Needle::cmp`] orders.
    fn cmp(&self, v: Item) -> Ordering {
        if v.rank() != self.rank {
            return v.rank().cmp(&self.rank);
        }
        match v {
            Item::Number(n) => exact(n, self.number),
            Item::Text(t) => cmp_text(t, &self.text),
            Item::Bool(b) => b.cmp(&self.bool),
            Item::Picture(_) => Ordering::Equal,
        }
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
        let wildcards = matches!(seek, Seek::Exact { wildcards: true });
        let needle = Needle::new(target, wildcards)?;
        // A pattern starting with a wildcard could match any text, so it
        // is tried on every cell.
        let indexable = match &needle {
            Needle::Pattern(p) => !glob_prefix(p).is_empty(),
            _ => true,
        };
        if let Area::Range(sheet, range) = line
            && indexable
            && let Some(index) = self.range_index(*sheet, *range)
        {
            let found = match (seek, needle.key(), &needle) {
                (Seek::Exact { .. }, Some(key), _) => Some(index.find(self.cells, key, reverse)),
                (Seek::Exact { .. }, None, Needle::Pattern(p)) => {
                    index.find_pattern(self.cells, p, reverse)
                }
                (
                    Seek::Nearest {
                        below,
                        last_of_ties,
                    },
                    Some(key),
                    _,
                ) => Some(index.nearest(self.cells, key, below, last_of_ties)),
                _ => None,
            };
            if let Some(found) = found {
                return found;
            }
        }
        let mut best = Best::default();
        let mut visit = |i: u32, v: Item| match seek {
            Seek::Exact { .. } => {
                if (reverse || best.at.is_none()) && needle.matches(v) {
                    best.at = Some(i);
                }
            }
            Seek::Nearest {
                below,
                last_of_ties,
            } => {
                let Some(ord) = needle.cmp(v) else {
                    return;
                };
                if (below && ord.is_gt()) || (!below && ord.is_lt()) {
                    return;
                }
                let better = best.at.is_none() || {
                    // Closer means larger when looking below, smaller above.
                    let closer = best.cmp(v);
                    let closer = if below { closer } else { closer.reverse() };
                    closer.is_gt() || (closer.is_eq() && last_of_ties)
                };
                if better {
                    best.set(i, v);
                }
            }
        };
        match line {
            Area::Range(sheet, range) => self.cells.for_each_cell(*sheet, *range, &mut |at, v| {
                if let Some(v) = Item::of_cell(v) {
                    visit(at.row - range.start.row + at.col - range.start.col, v);
                }
            }),
            Area::Array(a) => {
                for (i, v) in a.values().iter().enumerate() {
                    if let Some(v) = Item::of_value(v) {
                        visit(i as u32, v);
                    }
                }
            }
        }
        best.at
    }

    /// The index over a range of cells, when the range is big enough to
    /// be worth one and has been searched before (see [`LookupCache`]).
    ///
    /// [`LookupCache`]: super::LookupCache
    pub(super) fn range_index(
        &self,
        sheet: SheetId,
        range: CellRange,
    ) -> Option<std::sync::Arc<RangeIndex>> {
        let cache = self.cells.lookup_cache()?;
        if u64::from(range.rows()) * u64::from(range.cols()) < MIN_INDEXED_CELLS {
            return None;
        }
        if let Some(watch) = self.cells.watch() {
            watch.uses(sheet, range);
        }
        cache.index(sheet, range, || RangeIndex::build(self.cells, sheet, range))
    }

    /// Where a binary search over `line`, taken to be sorted ascending (or
    /// descending), lands for `target`: the 0-based position, or `None`
    /// for `#N/A`. This is the search Excel runs for approximate lookups
    /// and XLOOKUP's binary modes, halving the line each step, so it
    /// gives Excel's answers on unsorted data too.
    ///
    /// With `skip_blanks`, as the approximate lookups of old (LOOKUP,
    /// VLOOKUP, HLOOKUP and MATCH) search, the empty cells of a range are
    /// passed over, so a whole column searches the cells filled in it;
    /// ascending, an equal value met on the way ends the search at the
    /// last of the equal values after it, and else equal values send it
    /// right. XLOOKUP and XMATCH searching up stop at the first of the
    /// equal values instead (see below). Descending, equal values keep
    /// the search left (the first matches).
    fn binary_seek(
        &self,
        line: &Area,
        target: &Value,
        ascending: bool,
        want: Want,
        skip_blanks: bool,
    ) -> Option<u32> {
        let filled = match line {
            Area::Range(sheet, range) if skip_blanks => Some(self.filled(*sheet, *range)),
            _ => None,
        };
        let filled = filled.as_ref().map(Filled::positions);
        let n = match filled {
            Some(f) => f.len() as u32,
            None => line.line_len()?,
        };
        if n == 0 {
            return None;
        }
        let place = |i: u32| filled.map_or(i, |f| f[i as usize]);
        // Numbers sort first, then text and booleans, as Excel orders
        // mixed data. XLOOKUP's and XMATCH's binary searches take an empty
        // cell for the largest value of all (and a match for the next
        // larger); the searches of old meet empty cells only in arrays,
        // and take them for the smallest.
        let blank_rank = if skip_blanks { 0 } else { 5 };
        let rank = |v: &Value| match v {
            Value::Blank => blank_rank,
            Value::Number(_) => 1,
            Value::Text(_) => 2,
            Value::Bool(_) => 3,
            Value::Error(_) | Value::Picture(_) | Value::Array(_) | Value::Lambda(_) => 4,
        };
        let cmp = |v: &Value| -> Ordering {
            let (rv, rt) = (rank(v), rank(target));
            if rv != rt {
                rv.cmp(&rt)
            } else if let (Value::Number(x), Value::Number(n)) = (v, target) {
                // Lookups compare numbers exactly.
                exact(*x, *n)
            } else {
                compare(v, target)
            }
        };
        let get = |i: u32| {
            let (r, c) = line.line_pos(place(i));
            self.area_get(line, r, c)
        };
        if ascending && !skip_blanks {
            // XLOOKUP's and XMATCH's search up: an equal value ends it at
            // the first of the equal values before it; else the values
            // either side of where the target would go, whatever their
            // kind.
            let (mut lo, mut hi) = (0i64, i64::from(n) - 1);
            while lo <= hi {
                let mid = lo + (hi - lo) / 2;
                match cmp(&get(mid as u32)) {
                    Ordering::Equal => {
                        let mut at = mid as u32;
                        while at > 0 && cmp(&get(at - 1)) == Ordering::Equal {
                            at -= 1;
                        }
                        return Some(place(at));
                    }
                    Ordering::Less => lo = mid + 1,
                    Ordering::Greater => hi = mid - 1,
                }
            }
            let found = match want {
                Want::Exact => None,
                Want::AtMost => u32::try_from(hi).ok(),
                Want::AtLeast => u32::try_from(lo).ok().filter(|l| *l < n),
            };
            return found.map(place);
        }
        let (mut lo, mut hi) = (0u32, n - 1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let ord = cmp(&get(mid));
            if ascending && ord == Ordering::Equal {
                // An equal value ends the search, at the last of the
                // equal values from it on.
                let mut at = mid;
                while at + 1 < n && cmp(&get(at + 1)) == Ordering::Equal {
                    at += 1;
                }
                return Some(place(at));
            }
            let go_right = if ascending {
                ord != Ordering::Greater
            } else {
                ord == Ordering::Greater
            };
            if go_right {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let same_kind = |i: u32| rank(&get(i)) == rank(target);
        // XMATCH's next larger value may be an empty cell.
        let above = |i: u32| same_kind(i) || (!skip_blanks && get(i) == Value::Blank);
        let at = cmp(&get(lo));
        let previous = lo.checked_sub(1);
        let found = if ascending {
            // `lo` is the first value above the target, or the last value.
            match want {
                Want::Exact => match at {
                    Ordering::Equal => Some(lo),
                    _ => previous.filter(|p| cmp(&get(*p)).is_eq()),
                },
                Want::AtMost => match at {
                    Ordering::Greater => previous.filter(|p| same_kind(*p)),
                    _ => Some(lo).filter(|l| same_kind(*l)),
                },
                Want::AtLeast => match previous.filter(|p| cmp(&get(*p)).is_eq()) {
                    Some(p) => Some(p),
                    None => (at != Ordering::Less && same_kind(lo)).then_some(lo),
                },
            }
        } else {
            // `lo` is the first value at or below the target, or the last.
            match want {
                Want::Exact => (at == Ordering::Equal).then_some(lo),
                Want::AtMost => (at != Ordering::Greater && same_kind(lo)).then_some(lo),
                Want::AtLeast => match at {
                    Ordering::Less => previous.filter(|p| above(*p)),
                    _ => above(lo).then_some(lo),
                },
            }
        };
        found.map(place)
    }

    /// The positions of the filled cells of a range one cell wide or
    /// high, in order: from its lookup index when it has one, else found
    /// by going through them.
    fn filled(&self, sheet: SheetId, range: CellRange) -> Filled {
        if let Some(index) = self.range_index(sheet, range) {
            return Filled::Indexed(index);
        }
        let mut out = Vec::new();
        self.cells.for_each_cell(sheet, range, &mut |at, _| {
            out.push(at.row - range.start.row + at.col - range.start.col);
        });
        Filled::Scanned(out)
    }

    /// VLOOKUP, HLOOKUP, XLOOKUP, MATCH and LOOKUP.
    pub(super) fn lookup(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let target = self.arg_scalar(&args[0]).check()?;
        match name {
            "LOOKUP" => {
                let area = self.area(&args[1])?;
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
                        .binary_seek(&line, &target, true, Want::AtMost, true)
                        .ok_or(CellError::NA)?;
                    let (r, c) = if wide { (rows - 1, i) } else { (i, cols - 1) };
                    return Ok(self.area_get(&area, r, c));
                };
                area.line_len().ok_or(CellError::NA)?;
                let ret = self.area(result)?;
                ret.line_len().ok_or(CellError::NA)?;
                let i = self
                    .binary_seek(&area, &target, true, Want::AtMost, true)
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
                let found = if approximate {
                    self.binary_seek(&line, &target, true, Want::AtMost, true)
                } else {
                    self.seek(&line, &target, Seek::Exact { wildcards: true }, false)
                };
                let i = found.ok_or(CellError::NA)?;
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
                let found = if kind == 0. {
                    self.seek(&line, &target, Seek::Exact { wildcards: true }, false)
                } else if kind > 0. {
                    self.binary_seek(&line, &target, true, Want::AtMost, true)
                } else {
                    self.binary_seek(&line, &target, false, Want::AtLeast, true)
                };
                let i = found.ok_or(CellError::NA)?;
                Ok(Value::Number(f64::from(i) + 1.))
            }
            "XMATCH" => {
                let lookup = self.area(&args[1])?;
                lookup.line_len().ok_or(CellError::Value)?;
                let matching = self.opt_number(args, 2, 0.)?.trunc() as i64;
                let search = self.opt_number(args, 3, 1.)?.trunc() as i64;
                let i = self
                    .xlookup_index(&target, &lookup, matching, search)?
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
                let search = self.opt_number(args, 5, 1.)?.trunc() as i64;
                let matching = self.opt_number(args, 4, 0.)?.trunc() as i64;
                let found = self.xlookup_index(&target, &lookup, matching, search)?;
                match found {
                    Some(i) if down => Ok(self.part_value(&ret, i, 0, 1, ret.cols())),
                    Some(i) => Ok(self.part_value(&ret, 0, i, ret.rows(), 1)),
                    // `if_not_found` may be an array, which spills.
                    None => match args.get(3) {
                        Some(Arg::Value(Value::Blank)) | None => Err(CellError::NA),
                        Some(a) => Ok(self.deref(a.clone())),
                    },
                }
            }
            _ => Err(CellError::Name),
        }
    }

    /// Where XLOOKUP and XMATCH find `target` in a line, for a match mode
    /// (0 exact, -1 exact or next smaller, 1 exact or next larger, 2
    /// wildcards) and a search mode (1 first to last, -1 last to first, 2
    /// binary ascending, -2 binary descending).
    fn xlookup_index(
        &self,
        target: &Value,
        lookup: &Area,
        matching: i64,
        search: i64,
    ) -> Result<Option<u32>> {
        Ok(match search {
            // Binary searches take the data as sorted, up or down.
            2 | -2 => {
                let want = match matching {
                    0 => Want::Exact,
                    -1 => Want::AtMost,
                    1 => Want::AtLeast,
                    _ => return Err(CellError::Value),
                };
                self.binary_seek(lookup, target, search > 0, want, false)
            }
            1 | -1 => {
                let reverse = search < 0;
                let seek = match matching {
                    0 => Seek::Exact { wildcards: false },
                    2 => Seek::Exact { wildcards: true },
                    m @ (-1 | 1) => Seek::Nearest {
                        below: m < 0,
                        last_of_ties: reverse,
                    },
                    _ => return Err(CellError::Value),
                };
                self.seek(lookup, target, seek, reverse)
            }
            _ => return Err(CellError::Value),
        })
    }

    fn criterion(&self, arg: &Arg) -> Result<Criterion> {
        Ok(match self.arg_scalar(arg) {
            Value::Number(n) => Criterion::equal_number(n),
            // An empty criteria cell means 0, as in other spreadsheets.
            Value::Blank | Value::Array(_) => Criterion::equal_number(0.),
            Value::Bool(b) => Criterion::equal_bool(b),
            Value::Text(t) => Criterion::parse(&t),
            Value::Picture(p) => Criterion::equal_picture(p),
            Value::Error(e) => return Err(e),
            Value::Lambda(_) => return Err(CellError::Value),
        })
    }

    /// SUMIF, SUMIFS, COUNTIF, COUNTIFS, AVERAGEIF and AVERAGEIFS.
    pub(super) fn conditional(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let Some(watch) = self.cells.watch() else {
            return self.conditional_over(name, args, None);
        };
        // Its reads are more than Excel's, and are told beforehand.
        let result = self.conditional_over(name, args, Some(watch));
        watch.pause(false);
        result
    }

    /// Tells `watch` what a conditional aggregate uses in Excel when it
    /// waits for cells its criteria look at: of the cells filled in the
    /// range that is summed (or, counting, in any), each criterion's of
    /// those that pass the ones before it, and then the summed cells that
    /// pass them all.
    fn watch_conditional(
        &self,
        watch: &dyn Watch,
        criteria: &[(SheetId, CellRange, Criterion)],
        values: Option<(SheetId, CellRange)>,
    ) {
        let (rows, cols) = (criteria[0].1.rows(), criteria[0].1.cols());
        let mut left: Vec<(u32, u32)> = Vec::new();
        let mut fill = |sheet: SheetId, r: CellRange| {
            watch.filled(sheet, r, &mut |at| {
                let (dr, dc) = (at.row - r.start.row, at.col - r.start.col);
                if dr < rows && dc < cols {
                    left.push((dr, dc));
                }
            });
        };
        match values {
            Some((sheet, r)) => fill(sheet, r),
            None => criteria.iter().for_each(|(sheet, r, _)| fill(*sheet, *r)),
        }
        left.sort_unstable();
        left.dedup();
        let cells = |r: &CellRange, left: &[(u32, u32)]| -> Vec<CellRef> {
            left.iter()
                .map(|(dr, dc)| CellRef::new(r.start.row + dr, r.start.col + dc))
                .collect()
        };
        for (sheet, r, c) in criteria {
            watch.uses_cells(*sheet, &cells(r, &left));
            left.retain(|(dr, dc)| {
                let at = CellRef::new(r.start.row + dr, r.start.col + dc);
                c.matches(self.cells.value(*sheet, at))
            });
        }
        if let Some((sheet, r)) = values {
            watch.uses_cells(sheet, &cells(&r, &left));
        }
        watch.pause(true);
    }

    fn conditional_over(
        &self,
        name: &str,
        args: &[Arg],
        watch: Option<&dyn Watch>,
    ) -> Result<Value> {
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
        // With no criterion waiting, only the summed cells are told, below.
        if let Some(watch) = watch
            && criteria.iter().any(|(s, r, _)| watch.waits_in(*s, *r))
        {
            let values = match values {
                None => None,
                Some(arg) => {
                    let (sheet, r) = self.range_arg(arg)?;
                    let end = r.start.offset(i64::from(rows) - 1, i64::from(cols) - 1);
                    Some((sheet, CellRange::new(r.start, end)))
                }
            };
            self.watch_conditional(watch, &criteria, values);
        }
        // Whether every criterion but the one at `skip` holds at a position.
        let holds_but = |skip: Option<usize>, dr: u32, dc: u32| {
            criteria.iter().enumerate().all(|(i, (sheet, r, c))| {
                Some(i) == skip || {
                    let at = CellRef::new(r.start.row + dr, r.start.col + dc);
                    c.matches(self.cells.value(*sheet, at))
                }
            })
        };
        let holds = |dr: u32, dc: u32| holds_but(None, dr, dc);
        // Criteria over ranges with an index find the cells they pass
        // there; the one passing fewest picks out the positions visited,
        // in order. Alone, it only counts them.
        let counting = values.is_none() && criteria.len() == 1;
        let indexes: Vec<_> = criteria
            .iter()
            .enumerate()
            .filter(|(_, (_, _, c))| c.indexable(counting))
            .filter_map(|(i, (sheet, r, _))| Some((i, self.range_index(*sheet, *r)?)))
            .collect();
        let selections = indexes
            .iter()
            .filter_map(|(i, index)| Some((*i, index.select(self.cells, &criteria[*i].2)?)))
            .collect();
        let selected = fewest(selections, self.cells);
        if counting {
            if let Some((_, selection)) = &selected {
                return Ok(Value::Number(selection.count(self.cells) as f64));
            }
            // A `<>` criterion passes all but the cells it fails.
            if let (Some(unequal), Some((_, index))) = (criteria[0].2.unequal(), indexes.first())
                && let Some(failing) = index.count_failing(self.cells, unequal)
            {
                let area = u64::from(rows) * u64::from(cols);
                return Ok(Value::Number((area - failing as u64) as f64));
            }
        }
        let picked = selected.map(|(i, s)| (i, s.positions(self.cells)));
        let split = |p: u32| (p / cols, p % cols);

        let Some(values) = values else {
            // Count the positions where every criterion holds, visiting only
            // the filled cells of a range whose criterion skips blanks.
            let mut count = 0u64;
            if let Some((i, positions)) = &picked {
                for &p in positions {
                    let (dr, dc) = split(p);
                    count += u64::from(holds_but(Some(*i), dr, dc));
                }
                return Ok(Value::Number(count as f64));
            }
            match criteria.iter().find(|(_, _, c)| !c.matches(None)) {
                Some((sheet, r, _)) => self.cells.for_each_cell(*sheet, *r, &mut |at, _| {
                    count += u64::from(holds(at.row - r.start.row, at.col - r.start.col));
                }),
                None => {
                    // Every criterion holds for a blank, so every position
                    // left blank in all the ranges counts; test the others.
                    let mut filled: Vec<u64> = Vec::new();
                    for (sheet, r, _) in &criteria {
                        self.cells.for_each_cell(*sheet, *r, &mut |at, _| {
                            let (dr, dc) = (at.row - r.start.row, at.col - r.start.col);
                            filled.push(u64::from(dr) * u64::from(cols) + u64::from(dc));
                        });
                    }
                    filled.sort_unstable();
                    filled.dedup();
                    count = u64::from(rows) * u64::from(cols) - filled.len() as u64;
                    for p in filled {
                        let (dr, dc) = (p / u64::from(cols), p % u64::from(cols));
                        count += u64::from(holds(dr as u32, dc as u32));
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
        if let Some(watch) = watch
            && watch.waits_in(sheet, r)
        {
            let mut used: Vec<CellRef> = Vec::new();
            match &picked {
                Some((i, positions)) => used.extend(positions.iter().filter_map(|&p| {
                    let (dr, dc) = split(p);
                    let at = CellRef::new(r.start.row + dr, r.start.col + dc);
                    (r.contains(at) && holds_but(Some(*i), dr, dc)).then_some(at)
                })),
                None => watch.filled(sheet, r, &mut |at| {
                    if holds(at.row - r.start.row, at.col - r.start.col) {
                        used.push(at);
                    }
                }),
            }
            watch.uses_cells(sheet, &used);
            watch.pause(true);
        }
        let (mut sum, mut count, mut error) = (0., 0u32, None);
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut add = |v: &CellValue| match v {
            CellValue::Number(n) => {
                sum += n;
                count += 1;
                min = min.min(*n);
                max = max.max(*n);
            }
            CellValue::Error(e) => {
                error.get_or_insert(*e);
            }
            CellValue::Picture(_) => {
                error.get_or_insert(CellError::Value);
            }
            CellValue::Text(_) | CellValue::Bool(_) => {}
        };
        match &picked {
            // The same cells in the same order as going through the filled
            // cells of the range, so sums round the same.
            Some((i, positions)) => {
                for &p in positions {
                    let (dr, dc) = split(p);
                    if dr > r.end.row - r.start.row || dc > r.end.col - r.start.col {
                        continue;
                    }
                    let at = CellRef::new(r.start.row + dr, r.start.col + dc);
                    if let Some(v) = self.cells.value(sheet, at)
                        && holds_but(Some(*i), dr, dc)
                    {
                        add(v);
                    }
                }
            }
            None => self.cells.for_each_cell(sheet, r, &mut |at, v| {
                if holds(at.row - r.start.row, at.col - r.start.col) {
                    add(v);
                }
            }),
        }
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
