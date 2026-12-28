//! GROUPBY and PIVOTBY: summaries of data made by a formula. The rows of
//! the data are grouped by the values in one or more columns (and, for
//! PIVOTBY, also by other columns across), and each group's values are
//! handed to a function, built-in (`SUM`) or a LAMBDA, that sums them up.
//!
//! Both are worked out the same way here: GROUPBY is a PIVOTBY without
//! column fields. The groups of each axis form a tree, one level per field
//! column, whose nodes are the output's rows (or columns): the deepest
//! nodes are the groups themselves, the nodes above them subtotals, and
//! the root the grand total.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use super::array::{Area, Array, MAX_CELLS};
use super::dynamic::{directed, keeps};
use super::fold::{cmp_text, fold_hash};
use super::functions::arity;
use super::lambda::Lambda;
use super::{Arg, Eval, Result, Value, is_out, spend};
use crate::{CellError, CellRange, SheetId};

/// What `field_headers` says about the first row of the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Headers {
    /// Missing: headers when the first value is text and the second a
    /// number, never shown (Excel 365, with one field or several on
    /// either axis, and several value columns).
    Auto,
    /// 0: no headers.
    No,
    /// 1: headers, not shown.
    Hide,
    /// 2: no headers, but made up and shown.
    Generate,
    /// 3: headers, shown.
    Show,
}

/// One function that sums up a group, with the label its column shows.
struct Func {
    f: Rc<Lambda>,
    label: String,
    /// Whether it takes the group's values and the values they are a part
    /// of (PERCENTOF, or a LAMBDA of two parameters).
    pairs: bool,
}

/// What a group is sorted by: one of its field columns, or one of the
/// output's value columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Field(usize),
    Measure(usize),
}

/// A group, a subtotal or the grand total.
#[derive(Debug)]
struct Node {
    /// How many field columns the node's rows share values in; 0 for the
    /// root, which holds every row.
    depth: usize,
    parent: usize,
    /// The first data row met in the node, whose field value labels it: a
    /// group shows the first value it met (text is grouped ignoring case).
    /// The root's means nothing.
    first: u32,
    children: Vec<usize>,
}

/// The groups of one axis.
#[derive(Debug)]
struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    /// Groups `rows` by the values of `fields` (columns indexed by data
    /// row), text ignoring case. Also gives, for each of `rows` in turn,
    /// the node it is in at each depth: `fields.len() + 1` nodes a row.
    fn new(fields: &[Vec<Value>], rows: &[u32]) -> (Self, Vec<usize>) {
        let mut nodes = vec![Node {
            depth: 0,
            parent: 0,
            first: 0,
            children: Vec::new(),
        }];
        let mut path = Vec::with_capacity(rows.len() * (fields.len() + 1));
        // The children of a node by the hash of their value; those whose
        // hashes agree are told apart by their values.
        let mut index: HashMap<(usize, u64), Vec<usize>> = HashMap::new();
        for &r in rows {
            let mut node = 0;
            path.push(0);
            for field in fields {
                let value = &field[r as usize];
                let same = index.entry((node, group_hash(value))).or_default();
                let found = same
                    .iter()
                    .copied()
                    .find(|&id| same_group(&field[nodes[id].first as usize], value));
                let id = match found {
                    Some(id) => id,
                    None => {
                        let id = nodes.len();
                        nodes.push(Node {
                            depth: nodes[node].depth + 1,
                            parent: node,
                            first: r,
                            children: Vec::new(),
                        });
                        nodes[node].children.push(id);
                        same.push(id);
                        id
                    }
                };
                path.push(id);
                node = id;
            }
        }
        (Self { nodes }, path)
    }

    /// The values of the field columns each node's rows share, read from
    /// `fields` at the first rows of the node and its parents.
    fn keys(&self, eval: &Eval<'_>, fields: Option<&Area>) -> Vec<Vec<Value>> {
        let mut out: Vec<Vec<Value>> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let keys = match (node.depth, fields) {
                (0, _) | (_, None) => Vec::new(),
                (depth, Some(area)) => {
                    let mut keys = Vec::with_capacity(depth);
                    // Parents come before their children.
                    keys.extend_from_slice(&out[node.parent]);
                    keys.push(eval.area_get(area, node.first, (depth - 1) as u32));
                    keys
                }
            };
            out.push(keys);
        }
        out
    }
}

/// A hash of a field value that values in the same group share: text
/// ignoring case, `-0` as `0`.
fn group_hash(v: &Value) -> u64 {
    let (kind, bits) = match v {
        Value::Blank => (0, 0),
        Value::Number(n) => (1, (n + 0.).to_bits()),
        Value::Text(t) => (2, fold_hash(t)),
        Value::Bool(b) => (3, u64::from(*b)),
        Value::Error(e) => (4, *e as u64),
        Value::Picture(p) => (6, super::dynamic::picture_hash(p)),
        Value::Array(_) | Value::Lambda(_) => (5, 0),
    };
    bits.rotate_left(3) ^ kind
}

/// Whether two field values put their rows in the same group: equal, text
/// ignoring case, as UNIQUE compares them.
fn same_group(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Blank, Value::Blank) => true,
        (Value::Number(x), Value::Number(y)) => (x + 0.).to_bits() == (y + 0.).to_bits(),
        (Value::Text(x), Value::Text(y)) => cmp_text(x, y).is_eq(),
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Error(x), Value::Error(y)) => x == y,
        (Value::Picture(x), Value::Picture(y)) => x == y,
        (Value::Array(_) | Value::Lambda(_), Value::Array(_) | Value::Lambda(_)) => true,
        _ => false,
    }
}

/// The data rows in each pair of a row node and a column node that share
/// any, in order: every cell of the output, and every set of values a cell
/// may be relative to. Node 0 of a tree, the root, holds every row, so
/// `(id, 0)` is all the rows of row node `id`, and `(0, 0)` all the rows.
#[derive(Debug)]
struct Buckets(HashMap<(usize, usize), Vec<u32>>);

impl Buckets {
    /// One pass over the rows: each lands in a bucket for every pair of
    /// the nodes it is in on either axis (`row_path` and `col_path` as
    /// [`Tree::new`] gives them).
    fn new(rows: &[u32], row_path: &[usize], col_path: &[usize]) -> Self {
        let mut map: HashMap<(usize, usize), Vec<u32>> = HashMap::new();
        if rows.is_empty() {
            return Self(map);
        }
        let (rw, cw) = (row_path.len() / rows.len(), col_path.len() / rows.len());
        for (i, &r) in rows.iter().enumerate() {
            for &rn in &row_path[i * rw..(i + 1) * rw] {
                for &cn in &col_path[i * cw..(i + 1) * cw] {
                    map.entry((rn, cn)).or_default().push(r);
                }
            }
        }
        Self(map)
    }

    fn get(&self, row_node: usize, col_node: usize) -> &[u32] {
        self.0.get(&(row_node, col_node)).map_or(&[], Vec::as_slice)
    }

    /// How many rows all buckets hold.
    fn len(&self) -> usize {
        self.0.values().map(Vec::len).sum()
    }
}

/// How the data rows of a GROUPBY or PIVOTBY fall into groups on both
/// axes: everything about its groups but their values, which are read
/// from the field columns at each group's first row. Shared through the
/// [`GroupCache`] by every call over the same field ranges and rows.
#[derive(Debug)]
pub(super) struct Grouping {
    /// The data rows grouped: those after the headers the filter keeps.
    rows: Vec<u32>,
    row_tree: Tree,
    col_tree: Tree,
    buckets: Buckets,
    /// About how many numbers it holds, to bound the cache.
    size: usize,
}

impl Grouping {
    fn new(row_fields: &[Vec<Value>], col_fields: &[Vec<Value>], rows: Vec<u32>) -> Self {
        let (row_tree, row_path) = Tree::new(row_fields, &rows);
        let (col_tree, col_path) = Tree::new(col_fields, &rows);
        let buckets = Buckets::new(&rows, &row_path, &col_path);
        let size = rows.len() + buckets.len() + row_tree.nodes.len() + col_tree.nodes.len();
        Self {
            rows,
            row_tree,
            col_tree,
            buckets,
            size,
        }
    }
}

/// GROUPBYs and PIVOTBYs of fewer data rows than this group them afresh:
/// keeping their groups would save next to nothing.
const MIN_CACHED_ROWS: usize = 64;

/// Most groupings the cache keeps.
const MAX_GROUPINGS: usize = 32;

/// Most numbers all kept groupings together hold, 4 to 8 bytes each.
const MAX_GROUPING_SIZE: usize = 1 << 22;

/// The field ranges a grouping was made from: the row fields' and the
/// column fields' (`None` for none, as in a GROUPBY).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GroupSource {
    row: Option<(SheetId, CellRange)>,
    col: Option<(SheetId, CellRange)>,
}

impl GroupSource {
    fn overlaps(&self, sheet: SheetId, range: CellRange) -> bool {
        let hit = |s: &Option<(SheetId, CellRange)>| {
            s.is_some_and(|(s, r)| {
                s == sheet
                    && r.start.row <= range.end.row
                    && range.start.row <= r.end.row
                    && r.start.col <= range.end.col
                    && range.start.col <= r.end.col
            })
        };
        hit(&self.row) || hit(&self.col)
    }

    fn on(&self, sheet: SheetId) -> bool {
        [self.row, self.col]
            .iter()
            .any(|s| s.is_some_and(|(s, _)| s == sheet))
    }
}

/// Groupings of GROUPBY and PIVOTBY kept between evaluations, so that
/// formulas over the same field columns (several functions over the same
/// groups, or a formula recalculated after its values changed) do not
/// group every row again. A grouping is found by its field ranges and the
/// data rows it groups, so other headers or another filter make another;
/// values, functions, totals and sort orders are applied to it afresh.
///
/// It lives in the [`LookupCache`], whose owner says which cells change:
/// a grouping goes when a cell of its field ranges changes what it shows.
/// Like the lookup indexes it is shared by threads, behind a lock never
/// held while a grouping is made, and holds at most [`MAX_GROUPINGS`] of
/// [`MAX_GROUPING_SIZE`] numbers in all, least recently used dropped first.
///
/// [`LookupCache`]: super::LookupCache
#[derive(Default)]
pub(super) struct GroupCache {
    entries: Mutex<GroupEntries>,
}

#[derive(Default)]
struct GroupEntries {
    list: Vec<GroupEntry>,
    size: usize,
    clock: u64,
}

struct GroupEntry {
    source: GroupSource,
    grouping: Arc<Grouping>,
    used: u64,
}

impl std::fmt::Debug for GroupCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("GroupCache");
        if let Ok(entries) = self.entries.try_lock() {
            out.field("groupings", &entries.list.len())
                .field("size", &entries.size);
        }
        out.finish_non_exhaustive()
    }
}

impl GroupCache {
    fn lock(&self) -> MutexGuard<'_, GroupEntries> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn entries(&mut self) -> &mut GroupEntries {
        self.entries.get_mut().unwrap_or_else(|e| e.into_inner())
    }

    /// Forgets the groupings made from fields overlapping `range`.
    pub(super) fn invalidate_range(&mut self, sheet: SheetId, range: CellRange) {
        let entries = self.entries();
        if !entries.list.is_empty() {
            entries.remove(|e| e.source.overlaps(sheet, range));
        }
    }

    /// Forgets the groupings made from fields on `sheet`.
    pub(super) fn invalidate_sheet(&mut self, sheet: SheetId) {
        self.entries().remove(|e| e.source.on(sheet));
    }

    /// Forgets every grouping.
    pub(super) fn clear(&mut self) {
        *self.entries() = GroupEntries::default();
    }

    /// How many groupings are kept.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.lock().list.len()
    }

    /// The grouping of `rows` by the fields at `source`: the one kept, or
    /// the one `build` makes, which is then kept.
    fn grouping(
        &self,
        source: GroupSource,
        rows: Vec<u32>,
        build: impl FnOnce(Vec<u32>) -> Result<Grouping>,
    ) -> Result<Arc<Grouping>> {
        {
            let mut entries = self.lock();
            entries.clock += 1;
            let now = entries.clock;
            if let Some(entry) = entries
                .list
                .iter_mut()
                .find(|e| e.source == source && e.grouping.rows == rows)
            {
                entry.used = now;
                return Ok(entry.grouping.clone());
            }
        }
        // Building reads cells, which must not find the cache locked.
        // Threads that ask at the same moment each build one, and each
        // is kept until it is the least recently used.
        let grouping = Arc::new(build(rows)?);
        // Made with cells missing (see `LookupCache::index`).
        if is_out() {
            return Err(CellError::Num);
        }
        let size = grouping.size;
        if size <= MAX_GROUPING_SIZE {
            let mut entries = self.lock();
            let used = entries.clock;
            entries.list.push(GroupEntry {
                source,
                grouping: grouping.clone(),
                used,
            });
            entries.size += size;
            entries.evict();
        }
        Ok(grouping)
    }
}

impl GroupEntries {
    /// Drops the least recently used entries until within the limits.
    fn evict(&mut self) {
        while self.list.len() > MAX_GROUPINGS || self.size > MAX_GROUPING_SIZE {
            let Some(oldest) = (0..self.list.len()).min_by_key(|&i| self.list[i].used) else {
                return;
            };
            let gone = self.list.swap_remove(oldest);
            self.size -= gone.grouping.size;
        }
    }

    fn remove(&mut self, gone: impl Fn(&GroupEntry) -> bool) {
        let before = self.list.len();
        self.list.retain(|e| !gone(e));
        if self.list.len() != before {
            self.size = self.list.iter().map(|e| e.grouping.size).sum();
        }
    }
}

/// How one axis is laid out: totals and order.
struct AxisSpec {
    /// Signed total depth: 0 none, 1 grand totals, 2 and up subtotals too;
    /// negative puts them above what they total.
    total: i32,
    sort: Vec<(SortBy, bool)>,
    /// Field relationship 1: every field column sorted on its own, and no
    /// subtotals.
    table: bool,
}

/// A value column of the output: a column of `values` and, when the
/// functions run across, one of them.
#[derive(Debug, Clone, Copy)]
struct Measure {
    value: usize,
    func: Option<usize>,
}

/// The value at row `r` of each column of an area, column by column.
fn columns(eval: &Eval<'_>, area: &Area) -> Result<Vec<Vec<Value>>> {
    match area {
        Area::Range(sheet, range) => {
            if u64::from(range.rows()) * u64::from(range.cols()) > MAX_CELLS {
                return Err(CellError::Num);
            }
            let mut out = vec![vec![Value::Blank; range.rows() as usize]; range.cols() as usize];
            eval.cells.for_each_cell(*sheet, *range, &mut |at, v| {
                out[(at.col - range.start.col) as usize][(at.row - range.start.row) as usize] =
                    Value::from(Some(v));
            });
            Ok(out)
        }
        Area::Array(a) => Ok((0..a.cols())
            .map(|c| (0..a.rows()).map(|r| a.get(r, c).clone()).collect())
            .collect()),
    }
}

/// The values of `col` at `rows`, as a function's argument: always an
/// array, even of one value, so a built-in function treats them as Excel
/// does values in a range (SUM skips text rather than failing on it).
fn values_at(col: &[Value], rows: &[u32]) -> Value {
    let values: Vec<Value> = rows.iter().map(|&r| col[r as usize].clone()).collect();
    Value::Array(Rc::new(Array::new(values.len() as u32, 1, values)))
}

/// A header as the output shows it: nothing stays blank rather than
/// turning into 0.
fn shown(v: &Value) -> Value {
    match v {
        Value::Blank => Value::Text(String::new()),
        v => v.clone(),
    }
}

/// A group's field value as its label: Excel shows an empty field cell's
/// group as 0 (it still sorts where blanks do, after text).
fn key_label(v: &Value) -> Value {
    match v {
        Value::Blank => Value::Number(0.),
        v => v.clone(),
    }
}

/// The label of an axis's grand total: "Grand Total" when subtotals are
/// shown too (a total depth of 2 or more either way), else "Total".
fn total_label(spec: &AxisSpec) -> Value {
    Value::Text(
        if spec.total.unsigned_abs() >= 2 {
            "Grand Total"
        } else {
            "Total"
        }
        .into(),
    )
}

fn empty() -> Value {
    Value::Text(String::new())
}

impl Eval<'_> {
    /// An optional whole-number argument, `None` when left out.
    fn opt_int(&self, args: &[Arg], i: usize) -> Result<Option<i64>> {
        match args.get(i) {
            Some(Arg::Value(Value::Blank)) | None => Ok(None),
            Some(a) => Ok(Some(self.arg_scalar(a).to_number()?.trunc() as i64)),
        }
    }

    /// The functions a `function` argument holds, whether they run down
    /// (a column of them) rather than across, and whether they came with
    /// labels (a second row, or column, of text).
    fn group_functions(&self, arg: &Arg) -> Result<(Vec<Func>, bool, bool)> {
        let func = |f: &Rc<Lambda>, label: Option<String>| {
            let (default, pairs) = match &f.builtin {
                Some(name) => (name.clone(), arity(name).is_some_and(|(min, _)| min >= 2)),
                None => ("LAMBDA".to_owned(), f.params.len() >= 2),
            };
            Func {
                f: f.clone(),
                label: label.unwrap_or(default),
                pairs,
            }
        };
        let lambda = |v: &Value| match v {
            Value::Lambda(f) => Some(f.clone()),
            _ => None,
        };
        let label = |v: &Value| -> Result<String> {
            match v {
                Value::Lambda(_) => Err(CellError::Value),
                Value::Error(e) => Err(*e),
                v => v.to_text(),
            }
        };
        match self.deref(arg.clone()) {
            Value::Lambda(f) => Ok((vec![func(&f, None)], false, false)),
            Value::Array(a) => {
                let (rows, cols) = (a.rows(), a.cols());
                if a.values().iter().all(|v| lambda(v).is_some()) {
                    let down = if rows == 1 {
                        false
                    } else if cols == 1 {
                        true
                    } else {
                        return Err(CellError::Value);
                    };
                    let funcs = a
                        .values()
                        .iter()
                        .filter_map(|v| lambda(v).map(|f| func(&f, None)))
                        .collect();
                    return Ok((funcs, down, false));
                }
                // Functions with their labels: two rows, or two columns.
                let mut funcs = Vec::new();
                if rows == 2 && (0..cols).all(|c| lambda(a.get(0, c)).is_some()) {
                    for c in 0..cols {
                        let f = lambda(a.get(0, c)).expect("checked");
                        funcs.push(func(&f, Some(label(a.get(1, c))?)));
                    }
                    return Ok((funcs, false, true));
                }
                if cols == 2 && (0..rows).all(|r| lambda(a.get(r, 0)).is_some()) {
                    for r in 0..rows {
                        let f = lambda(a.get(r, 0)).expect("checked");
                        funcs.push(func(&f, Some(label(a.get(r, 1))?)));
                    }
                    return Ok((funcs, true, true));
                }
                Err(CellError::Value)
            }
            Value::Error(e) => Err(e),
            _ => Err(CellError::Value),
        }
    }

    /// What `func` makes of a group's values, with those `total` gives as
    /// its second argument when it takes one.
    ///
    /// Excel quirk: when a group's values include an empty cell and the
    /// function's result for it is text (CONCAT, ARRAYTOTEXT, a LAMBDA
    /// around TEXTJOIN), the whole GROUPBY or PIVOTBY is #VALUE!; `failed`
    /// is set for that. Excel 365 showed it for those three functions,
    /// and the same functions over the same groups without the empty cell
    /// work. Why is not known: this is the narrowest rule that fits what
    /// was checked. Numeric functions over values with empty cells were
    /// not checked and are left alone.
    fn summarise(
        &self,
        func: &Func,
        values: Value,
        total: impl FnOnce() -> Value,
        failed: &Cell<bool>,
    ) -> Value {
        let has_blank = match &values {
            Value::Array(a) => a.values().iter().any(|v| matches!(v, Value::Blank)),
            v => matches!(v, Value::Blank),
        };
        let mut args = vec![Some(Arg::Value(values))];
        if func.pairs {
            args.push(Some(Arg::Value(total())));
        }
        let result = self
            .one_result(self.call_lambda(&func.f, &args))
            .unwrap_or_else(Value::Error);
        if has_blank && matches!(result, Value::Text(_)) {
            failed.set(true);
        }
        result
    }

    /// The sort order argument: field columns first, then value columns;
    /// negative descending. Only field columns may be listed several.
    fn group_sort(
        &self,
        arg: Option<&Arg>,
        fields: usize,
        measures: usize,
    ) -> Result<Vec<(SortBy, bool)>> {
        let values = match arg {
            Some(Arg::Value(Value::Blank)) | None => return Ok(Vec::new()),
            Some(a) => match self.deref(a.clone()) {
                Value::Array(a) => a.values().to_vec(),
                v => vec![v],
            },
        };
        let mut out = Vec::with_capacity(values.len());
        for v in &values {
            let n = v.to_number()?.trunc();
            let at = n.abs() as usize;
            if n == 0. || at > fields + measures {
                return Err(CellError::Value);
            }
            let by = if at <= fields {
                SortBy::Field(at - 1)
            } else {
                SortBy::Measure(at - fields - 1)
            };
            out.push((by, n > 0.));
        }
        if out.len() > 1 && out.iter().any(|(b, _)| matches!(b, SortBy::Measure(_))) {
            return Err(CellError::Value);
        }
        Ok(out)
    }

    /// A total depth argument checked against the number of field
    /// columns: missing gives grand totals only.
    fn group_total(&self, args: &[Arg], i: usize, fields: usize, table: bool) -> Result<i32> {
        let Some(n) = self.opt_int(args, i)? else {
            return Ok(1);
        };
        let depth = n.unsigned_abs() as usize;
        if fields > 0 && (depth > fields || (table && depth > 1)) {
            return Err(CellError::Value);
        }
        Ok(n.clamp(-(fields.max(1) as i64), fields.max(1) as i64) as i32)
    }

    /// The nodes of a tree in output order, totals included as `spec` asks;
    /// `value_of` gives a node's value for a measure, to sort by.
    fn group_order(
        &self,
        tree: &Tree,
        keys: &[Vec<Value>],
        fields: usize,
        spec: &AxisSpec,
        value_of: &dyn Fn(usize, usize) -> Value,
    ) -> Vec<usize> {
        if fields == 0 {
            return vec![0];
        }
        let nodes = &tree.nodes;
        let compare = |a: usize, b: usize| -> Ordering {
            let (na, ka, kb) = (&nodes[a], &keys[a], &keys[b]);
            for &(by, up) in &spec.sort {
                let o = match by {
                    SortBy::Field(j) if spec.table || j + 1 == na.depth => {
                        directed(&ka[j], &kb[j], up)
                    }
                    SortBy::Field(_) => continue,
                    SortBy::Measure(m) => directed(&value_of(a, m), &value_of(b, m), up),
                };
                if o.is_ne() {
                    return o;
                }
            }
            let fallback = if spec.table { 0 } else { na.depth - 1 };
            (fallback..na.depth)
                .map(|j| directed(&ka[j], &kb[j], true))
                .find(|o| o.is_ne())
                .unwrap_or(Ordering::Equal)
        };
        let top = spec.total < 0;
        let depth = spec.total.unsigned_abs() as usize;
        let mut out = Vec::new();
        if top && depth >= 1 {
            out.push(0);
        }
        if spec.table {
            let mut leaves: Vec<usize> = (0..nodes.len())
                .filter(|&i| nodes[i].depth == fields)
                .collect();
            leaves.sort_by(|&a, &b| compare(a, b));
            out.extend(leaves);
        } else {
            let mut sorted: Vec<Vec<usize>> = Vec::with_capacity(nodes.len());
            for node in nodes {
                let mut children = node.children.clone();
                children.sort_by(|&a, &b| compare(a, b));
                sorted.push(children);
            }
            fn walk(
                sorted: &[Vec<usize>],
                nodes: &[Node],
                id: usize,
                fields: usize,
                depth: usize,
                top: bool,
                out: &mut Vec<usize>,
            ) {
                for &child in &sorted[id] {
                    if nodes[child].depth == fields {
                        out.push(child);
                        continue;
                    }
                    let subtotal = nodes[child].depth < depth;
                    if subtotal && top {
                        out.push(child);
                    }
                    walk(sorted, nodes, child, fields, depth, top, out);
                    if subtotal && !top {
                        out.push(child);
                    }
                }
            }
            walk(&sorted, nodes, 0, fields, depth, top, &mut out);
        }
        if !top && depth >= 1 {
            out.push(0);
        }
        out
    }

    /// The grouping of data `rows` by the field columns of `row_area` and
    /// `col_area`: kept in the [`GroupCache`] when both are ranges (or
    /// missing) and there are enough rows to be worth it, else made afresh.
    fn grouping(
        &self,
        row_area: Option<&Area>,
        col_area: Option<&Area>,
        rows: Vec<u32>,
    ) -> Result<Arc<Grouping>> {
        let build = |rows: Vec<u32>| -> Result<Grouping> {
            let fields = |a: Option<&Area>| a.map_or(Ok(Vec::new()), |a| columns(self, a));
            Ok(Grouping::new(&fields(row_area)?, &fields(col_area)?, rows))
        };
        let source = |a: Option<&Area>| match a {
            None => Some(None),
            Some(Area::Range(sheet, range)) => Some(Some((*sheet, *range))),
            Some(Area::Array(_)) => None,
        };
        let cache = self
            .cells
            .lookup_cache()
            .filter(|_| rows.len() >= MIN_CACHED_ROWS);
        match (cache, source(row_area), source(col_area)) {
            (Some(cache), Some(row), Some(col)) => {
                if let Some(watch) = self.cells.watch() {
                    for (sheet, range) in [row, col].into_iter().flatten() {
                        watch.uses(sheet, range);
                    }
                }
                cache
                    .groups()
                    .grouping(GroupSource { row, col }, rows, build)
            }
            _ => build(rows).map(Arc::new),
        }
    }

    /// GROUPBY and PIVOTBY.
    pub(super) fn group_by(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let pivot = name == "PIVOTBY";
        let at = |g: usize, p: usize| if pivot { args.get(p) } else { args.get(g) };
        let field_area = |arg: Option<&Arg>| -> Result<Option<Area>> {
            match arg {
                Some(Arg::Value(Value::Blank)) | None => Ok(None),
                Some(a) => self.area(a).map(Some),
            }
        };
        let row_area = field_area(args.first())?;
        if row_area.is_none() && !pivot {
            return Err(CellError::Value);
        }
        let col_area = if pivot {
            field_area(args.get(1))?
        } else {
            None
        };
        let value_area = self.area(at(1, 2).expect("arity"))?;
        let (funcs, down, labelled) = self.group_functions(at(2, 3).expect("arity"))?;
        let headers = match self.opt_int(args, if pivot { 4 } else { 3 })? {
            None => Headers::Auto,
            Some(0) => Headers::No,
            Some(1) => Headers::Hide,
            Some(2) => Headers::Generate,
            Some(3) => Headers::Show,
            Some(_) => return Err(CellError::Value),
        };
        let table = if pivot {
            false
        } else {
            match self.opt_int(args, 7)? {
                None | Some(0) => false,
                Some(1) => true,
                Some(_) => return Err(CellError::Value),
            }
        };
        let relative_to = if pivot {
            match self.opt_int(args, 10)? {
                None => 0,
                Some(n @ 0..=4) => n,
                Some(_) => return Err(CellError::Value),
            }
        } else {
            0
        };

        let n = value_area.rows() as usize;
        for area in [&row_area, &col_area].into_iter().flatten() {
            if area.rows() as usize != n {
                return Err(CellError::Value);
            }
        }
        let fields_of = |a: &Option<Area>| a.as_ref().map_or(0, |a| a.cols() as usize);
        let values = columns(self, &value_area)?;
        let (kr, kc, kv) = (fields_of(&row_area), fields_of(&col_area), values.len());

        let detected = headers == Headers::Auto
            && n >= 2
            && matches!(values[0][0], Value::Text(_))
            && matches!(values[0][1], Value::Number(_));
        let has_headers = detected || matches!(headers, Headers::Hide | Headers::Show);
        let show = matches!(headers, Headers::Show | Headers::Generate);
        let name_of = |area: &Area, j: usize, made_up: &str| {
            if has_headers {
                shown(&self.area_get(area, 0, j as u32))
            } else {
                Value::Text(format!("{made_up} {}", j + 1))
            }
        };

        let first = usize::from(has_headers);
        let filter = match at(6, 9) {
            Some(Arg::Value(Value::Blank)) | None => None,
            Some(a) => {
                let area = self.area(a)?;
                if area.line_len() != Some(n as u32) {
                    return Err(CellError::Value);
                }
                Some(area)
            }
        };
        let mut rows = Vec::with_capacity(n);
        for r in first..n {
            if let Some(area) = &filter {
                let (fr, fc) = area.line_pos(r as u32);
                if !keeps(&self.area_get(area, fr, fc))? {
                    continue;
                }
            }
            rows.push(r as u32);
        }
        if rows.is_empty() {
            return Err(CellError::Calc);
        }

        // The value columns across the output, and the functions down it.
        let across: Vec<Measure> = if down {
            (0..kv).map(|value| Measure { value, func: None }).collect()
        } else {
            (0..kv)
                .flat_map(|value| {
                    (0..funcs.len()).map(move |f| Measure {
                        value,
                        func: Some(f),
                    })
                })
                .collect()
        };

        let row_spec = AxisSpec {
            total: self.group_total(args, if pivot { 5 } else { 4 }, kr, table)?,
            sort: self.group_sort(at(5, 6), kr, across.len())?,
            table,
        };
        let col_spec = AxisSpec {
            total: if pivot {
                self.group_total(args, 7, kc, false)?
            } else {
                0
            },
            sort: if pivot {
                self.group_sort(args.get(8), kc, across.len())?
            } else {
                Vec::new()
            },
            table: false,
        };

        // Every row is in a group for each depth of its fields on both sides.
        let placed = (rows.len() * (kr + 1) * (kc + 1)) as u64;
        if !spend(32 * placed) || !super::meter::holds(8 * placed) {
            return Err(CellError::Num);
        }
        let grouping = self.grouping(row_area.as_ref(), col_area.as_ref(), rows)?;
        let (row_tree, col_tree) = (&grouping.row_tree, &grouping.col_tree);
        let buckets = &grouping.buckets;
        let row_keys = row_tree.keys(self, row_area.as_ref());
        let col_keys = col_tree.keys(self, col_area.as_ref());

        // The values of a value column in a bucket, kept for those used
        // again and again: what cells are relative to, and sort values.
        let failed = Cell::new(false);
        let shared: RefCell<HashMap<(usize, usize, usize), Value>> = RefCell::default();
        let shared_values = |row_node: usize, col_node: usize, value: usize| -> Value {
            let key = (row_node, col_node, value);
            if let Some(v) = shared.borrow().get(&key) {
                return v.clone();
            }
            let v = values_at(&values[value], buckets.get(row_node, col_node));
            shared.borrow_mut().insert(key, v.clone());
            v
        };

        // Values to sort by: a node's measure over the whole other axis.
        let sort_value = |row_node: usize, col_node: usize, m: usize| -> Value {
            let measure = across[m];
            let func = &funcs[measure.func.unwrap_or(0)];
            let v = measure.value;
            self.summarise(
                func,
                shared_values(row_node, col_node, v),
                || shared_values(0, 0, v),
                &failed,
            )
        };
        let sort_cache: RefCell<HashMap<(usize, usize, usize), Value>> = RefCell::default();
        let cached = |row_node: usize, col_node: usize, m: usize| {
            if let Some(v) = sort_cache.borrow().get(&(row_node, col_node, m)) {
                return v.clone();
            }
            let v = sort_value(row_node, col_node, m);
            sort_cache
                .borrow_mut()
                .insert((row_node, col_node, m), v.clone());
            v
        };
        let row_items = self.group_order(row_tree, &row_keys, kr, &row_spec, &|id, m| {
            cached(id, 0, m)
        });
        let col_items = self.group_order(col_tree, &col_keys, kc, &col_spec, &|id, m| {
            cached(0, id, m)
        });

        // Layout: label columns then values; header rows then data. Shown
        // headers of a PIVOTBY take a row of their own for the column
        // fields' names, above their items: one cell over the first value
        // column of the first group (past totals put first), the names
        // joined by ", " when there are several (Excel 365).
        let names_row = show && kc > 0;
        let fn_row = !down && (funcs.len() > 1 || labelled);
        let label_cols = kr + usize::from(down);
        let header_rows = usize::from(names_row) + kc + usize::from(fn_row) + usize::from(show);
        let per_item = if down { funcs.len() } else { 1 };
        let width = label_cols + col_items.len() * across.len();
        let height = header_rows + row_items.len() * per_item;
        if (width as u64) * (height as u64) > MAX_CELLS || width == 0 {
            return Err(CellError::Num);
        }
        let mut out: Vec<Value> = Vec::with_capacity(width * height);

        let corner = |out: &mut Vec<Value>| {
            for _ in 0..label_cols {
                out.push(empty());
            }
        };
        if names_row {
            corner(&mut out);
            let area = col_area.as_ref().expect("column fields");
            let names = if kc == 1 {
                name_of(area, 0, "Column Field")
            } else {
                let names: Vec<String> = (0..kc)
                    .map(|j| {
                        name_of(area, j, "Column Field")
                            .to_text()
                            .unwrap_or_default()
                    })
                    .collect();
                Value::Text(names.join(", "))
            };
            let first_group = col_items
                .iter()
                .position(|&c| col_tree.nodes[c].depth == kc)
                .unwrap_or(0);
            for j in 0..col_items.len() * across.len() {
                out.push(if j == first_group * across.len() {
                    names.clone()
                } else {
                    empty()
                });
            }
        }
        for level in 0..kc {
            corner(&mut out);
            for &c in &col_items {
                // A node's keys are as many as its depth; the root has none.
                let label = match col_keys[c].get(level) {
                    Some(key) => key_label(key),
                    None if c == 0 && level == 0 => total_label(&col_spec),
                    None => empty(),
                };
                for _ in &across {
                    out.push(label.clone());
                }
            }
        }
        if fn_row {
            corner(&mut out);
            for _ in &col_items {
                for m in &across {
                    out.push(Value::Text(funcs[m.func.unwrap_or(0)].label.clone()));
                }
            }
        }
        if show {
            for j in 0..kr {
                out.push(name_of(
                    row_area.as_ref().expect("row fields"),
                    j,
                    "Row Field",
                ));
            }
            if down {
                out.push(empty());
            }
            for _ in &col_items {
                for m in &across {
                    out.push(name_of(&value_area, m.value, "Value"));
                }
            }
        }

        // Excel quirk: a PIVOTBY of several value columns leaves the cells
        // of its grand total columns empty (their headers stay), on every
        // row, the total row too. Several functions over one value column
        // fill them.
        let blank_total = kc > 0 && kv > 1;

        // The bucket of the values a cell's are relative to.
        let total_of = |r: usize, c: usize| match relative_to {
            0 => (0, c),
            1 => (r, 0),
            2 => (0, 0),
            3 => (r, col_tree.nodes[c].parent),
            _ => (row_tree.nodes[r].parent, c),
        };
        for &r in &row_items {
            // The values of each value column in each cell of this output
            // row, made when first needed and shared by its functions.
            let mut cells: Vec<Vec<Option<Value>>> = vec![vec![None; kv]; col_items.len()];
            for fd in 0..per_item {
                for j in 0..kr {
                    out.push(match row_keys[r].get(j) {
                        Some(key) => key_label(key),
                        None if r == 0 && j == 0 => total_label(&row_spec),
                        None => empty(),
                    });
                }
                if down {
                    out.push(Value::Text(funcs[fd].label.clone()));
                }
                for (&c, cell) in col_items.iter().zip(&mut cells) {
                    let members = buckets.get(r, c);
                    for m in &across {
                        if members.is_empty() || (blank_total && c == 0) {
                            out.push(empty());
                            continue;
                        }
                        let func = &funcs[m.func.unwrap_or(fd)];
                        let set = cell[m.value]
                            .get_or_insert_with(|| values_at(&values[m.value], members))
                            .clone();
                        let (tr, tc) = total_of(r, c);
                        out.push(self.summarise(
                            func,
                            set,
                            || shared_values(tr, tc, m.value),
                            &failed,
                        ));
                    }
                }
            }
        }
        if failed.get() {
            return Err(CellError::Value);
        }
        Ok(Array::new(height as u32, width as u32, out).into_value())
    }
}
