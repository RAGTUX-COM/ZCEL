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

use super::array::{Area, Array, MAX_CELLS};
use super::dynamic::{directed, keeps, unique_key};
use super::functions::arity;
use super::lambda::Lambda;
use super::{Arg, Eval, Result, Value};
use crate::CellError;

/// What `field_headers` says about the first row of the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Headers {
    /// Missing: headers when the first value is text and the second a
    /// number, shown when there are several levels of groups.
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
    /// The values of the field columns the node's rows share.
    keys: Vec<Value>,
    children: Vec<usize>,
}

/// The groups of one axis.
struct Tree {
    nodes: Vec<Node>,
    /// For each data row, the node it is in at each depth (empty for rows
    /// left out).
    path: Vec<Vec<usize>>,
}

impl Tree {
    /// Groups `rows` by the values of `fields` (columns indexed by data
    /// row), text ignoring case; a group shows the first values it met.
    fn new(fields: &[Vec<Value>], rows: &[usize], total_rows: usize) -> Self {
        let mut nodes = vec![Node {
            depth: 0,
            parent: 0,
            keys: Vec::new(),
            children: Vec::new(),
        }];
        let mut path = vec![Vec::new(); total_rows];
        let mut index: HashMap<(usize, String), usize> = HashMap::new();
        for &r in rows {
            let mut node = 0;
            let mut p = Vec::with_capacity(fields.len() + 1);
            p.push(0);
            for field in fields {
                let value = &field[r];
                let key = (node, unique_key(std::slice::from_ref(value)));
                let id = match index.get(&key) {
                    Some(&id) => id,
                    None => {
                        let id = nodes.len();
                        let mut keys = nodes[node].keys.clone();
                        keys.push(value.clone());
                        nodes.push(Node {
                            depth: nodes[node].depth + 1,
                            parent: node,
                            keys,
                            children: Vec::new(),
                        });
                        nodes[node].children.push(id);
                        index.insert(key, id);
                        id
                    }
                };
                p.push(id);
                node = id;
            }
            path[r] = p;
        }
        Self { nodes, path }
    }
}

/// The data rows in each pair of a row node and a column node that share
/// any, in order: every cell of the output, and every set of values a cell
/// may be relative to. Node 0 of a tree, the root, holds every row, so
/// `(id, 0)` is all the rows of row node `id`, and `(0, 0)` all the rows.
struct Buckets(HashMap<(usize, usize), Vec<usize>>);

impl Buckets {
    /// One pass over the rows: each lands in a bucket for every pair of
    /// the nodes it is in on either axis.
    fn new(rows: &[usize], row_tree: &Tree, col_tree: &Tree) -> Self {
        let mut map: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for &r in rows {
            for &rn in &row_tree.path[r] {
                for &cn in &col_tree.path[r] {
                    map.entry((rn, cn)).or_default().push(r);
                }
            }
        }
        Self(map)
    }

    fn get(&self, row_node: usize, col_node: usize) -> &[usize] {
        self.0.get(&(row_node, col_node)).map_or(&[], Vec::as_slice)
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
    let array = match area {
        Area::Range(sheet, range) => Rc::new(eval.range_array(*sheet, *range)?),
        Area::Array(a) => a.clone(),
    };
    Ok((0..array.cols())
        .map(|c| (0..array.rows()).map(|r| array.get(r, c).clone()).collect())
        .collect())
}

/// The values of `col` at `rows`, as a function's argument: always an
/// array, even of one value, so a built-in function treats them as Excel
/// does values in a range (SUM skips text rather than failing on it).
fn values_at(col: &[Value], rows: &[usize]) -> Value {
    let values: Vec<Value> = rows.iter().map(|&r| col[r].clone()).collect();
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
        fields: usize,
        spec: &AxisSpec,
        value_of: &dyn Fn(usize, usize) -> Value,
    ) -> Vec<usize> {
        if fields == 0 {
            return vec![0];
        }
        let nodes = &tree.nodes;
        let compare = |a: usize, b: usize| -> Ordering {
            let (na, nb) = (&nodes[a], &nodes[b]);
            for &(by, up) in &spec.sort {
                let o = match by {
                    SortBy::Field(j) if spec.table || j + 1 == na.depth => {
                        directed(&na.keys[j], &nb.keys[j], up)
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
                .map(|j| directed(&na.keys[j], &nb.keys[j], true))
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
        let row_fields = match &row_area {
            Some(a) => columns(self, a)?,
            None => Vec::new(),
        };
        let col_fields = match &col_area {
            Some(a) => columns(self, a)?,
            None => Vec::new(),
        };
        let values = columns(self, &value_area)?;
        let (kr, kc, kv) = (row_fields.len(), col_fields.len(), values.len());

        let detected = headers == Headers::Auto
            && n >= 2
            && matches!(values[0][0], Value::Text(_))
            && matches!(values[0][1], Value::Number(_));
        let has_headers = detected || matches!(headers, Headers::Hide | Headers::Show);
        let show = match headers {
            Headers::Auto => detected && (kr > 1 || kc > 1),
            Headers::Show | Headers::Generate => true,
            Headers::No | Headers::Hide => false,
        };
        let name_of = |cols: &[Vec<Value>], j: usize, made_up: &str| {
            if has_headers {
                shown(&cols[j][0])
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
            rows.push(r);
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

        let row_tree = Tree::new(&row_fields, &rows, n);
        let col_tree = Tree::new(&col_fields, &rows, n);
        let buckets = Buckets::new(&rows, &row_tree, &col_tree);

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
        let row_items = self.group_order(&row_tree, kr, &row_spec, &|id, m| cached(id, 0, m));
        let col_items = self.group_order(&col_tree, kc, &col_spec, &|id, m| cached(0, id, m));

        // Layout: label columns then values; header rows then data. Shown
        // headers of a PIVOTBY take a row of their own for the column
        // fields' names, above their items, starting over the first value
        // column (Excel 365, one column field; with several, each name is
        // put over the next value column, which is unchecked).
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
            for j in 0..col_items.len() * across.len() {
                out.push(if j < kc {
                    name_of(&col_fields, j, "Col Field")
                } else {
                    empty()
                });
            }
        }
        for level in 0..kc {
            corner(&mut out);
            for &c in &col_items {
                let node = &col_tree.nodes[c];
                let label = if node.depth == 0 {
                    if level == 0 {
                        total_label(&col_spec)
                    } else {
                        empty()
                    }
                } else if level < node.depth {
                    key_label(&node.keys[level])
                } else {
                    empty()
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
                out.push(name_of(&row_fields, j, "Row Field"));
            }
            if down {
                out.push(empty());
            }
            for _ in &col_items {
                for m in &across {
                    out.push(name_of(&values, m.value, "Value"));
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
            let row_node = &row_tree.nodes[r];
            // The values of each value column in each cell of this output
            // row, made when first needed and shared by its functions.
            let mut cells: Vec<Vec<Option<Value>>> = vec![vec![None; kv]; col_items.len()];
            for fd in 0..per_item {
                for j in 0..kr {
                    out.push(if row_node.depth == 0 {
                        if j == 0 {
                            total_label(&row_spec)
                        } else {
                            empty()
                        }
                    } else if j < row_node.depth {
                        key_label(&row_node.keys[j])
                    } else {
                        empty()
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
