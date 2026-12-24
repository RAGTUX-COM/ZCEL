//! GETPIVOTDATA: the value a PivotTable shows for a value field and
//! pairs of field and item, and the formula Excel writes for a cell of a
//! PivotTable picked while a formula is typed.
//!
//! Excel answers only with what the table shows: a subtotal or grand
//! total that is turned off, an item no record has and a field the table
//! does not use are all `#REF!`. So the answer is looked up among the
//! table's laid-out lines and columns, not worked out from the source.

use super::{Arg, Eval, Result, Value};
use crate::entry::{EntryLocale, Kind, Place, read_number};
use crate::{
    CellError, CellRange, CellRef, PIVOT_ANY, PIVOT_FOLDED, PivotDim, PivotLine, PivotTable,
};

/// A table's body as laid out: what each line and column is and sums.
pub struct PivotBody<'a> {
    pub lines: &'a [PivotLine],
    pub columns: &'a [PivotLine],
    pub line_keys: &'a [Vec<String>],
    pub column_keys: &'a [Vec<String>],
}

/// Whether an item's text is the one asked for, whatever the case. A
/// number asked for is its General text, so 10 finds the item "10" and
/// "10.0" does not; a date typed with slashes finds the day's serial.
fn same_item(item: &str, asked: &str) -> bool {
    if item.to_lowercase() == asked.to_lowercase() {
        return true;
    }
    asked.contains('/')
        && matches!(
            (item.parse::<f64>(), read_number(asked, Place::Operand, &EntryLocale::EN_US)),
            (Ok(n), Some(r)) if r.kind != Kind::Amount && n == r.number
        )
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The value field `name` names: by what the table calls it ("Sum of
/// Amount") or by its source column ("Amount").
fn data_field(pivot: &PivotTable, name: &str) -> Option<usize> {
    pivot
        .data
        .iter()
        .position(|d| same_name(&d.name, name))
        .or_else(|| {
            pivot.data.iter().position(|d| {
                pivot
                    .fields
                    .get(d.field)
                    .is_some_and(|f| same_name(&f.name, name))
            })
        })
}

/// The line (or column) among `keys` that sums the items `wanted` gives
/// for the levels `dims`, `None` for a level left open. Open levels
/// inside the last one asked for are allowed where only one line fits
/// (an item found under a single outer item). Where the value fields
/// are a level and no field is asked for, the grand totals are one for
/// each value field, in their order.
///
/// Items with subtotals by several functions have no one value: none.
fn line_of(
    dims: &[PivotDim],
    wanted: &[Option<String>],
    kinds: &[PivotLine],
    keys: &[Vec<String>],
) -> Option<usize> {
    let found = the_line_of(dims, wanted, kinds, keys)?;
    (!has_several_functions(kinds, keys, found)).then_some(found)
}

/// Whether line `at` is one of the subtotals an item has by several
/// functions.
fn has_several_functions(kinds: &[PivotLine], keys: &[Vec<String>], at: usize) -> bool {
    let mut functions = kinds.iter().zip(keys).filter_map(|(kind, key)| match kind {
        PivotLine::Subtotal { function, .. } if *key == keys[at] => *function,
        _ => None,
    });
    let first = functions.next();
    functions.any(|f| Some(f) != first)
}

fn the_line_of(
    dims: &[PivotDim],
    wanted: &[Option<String>],
    kinds: &[PivotLine],
    keys: &[Vec<String>],
) -> Option<usize> {
    let values_at = dims.iter().position(|d| *d == PivotDim::Values);
    let count = kinds.len().min(keys.len());
    // A subtotal of the outer fields for one value field: its line sums
    // just the items asked for, the fields between left out.
    let fields: Vec<bool> = wanted
        .iter()
        .enumerate()
        .filter(|(level, _)| Some(*level) != values_at)
        .map(|(_, w)| w.is_some())
        .collect();
    let asked: Vec<&str> = wanted.iter().filter_map(|w| w.as_deref()).collect();
    if !fields.windows(2).any(|w| !w[0] && w[1]) {
        let exact = (0..count).rev().find(|&i| {
            !matches!(kinds[i], PivotLine::Blank { .. })
                && keys[i].len() == asked.len()
                && asked.iter().zip(&keys[i]).all(|(w, k)| same_item(k, w))
        });
        if exact.is_some() {
            return exact;
        }
    }
    let depth = wanted
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |i| i + 1);
    let pattern = &wanted[..depth];
    let fits: Vec<usize> = (0..count)
        .filter(|&i| {
            !matches!(kinds[i], PivotLine::Blank { .. })
                && keys[i].len() == depth
                && !keys[i].iter().any(|k| k == PIVOT_ANY)
                && pattern
                    .iter()
                    .zip(&keys[i])
                    .all(|(w, k)| w.as_deref().is_none_or(|w| same_item(k, w)))
        })
        .collect();
    // An item's own line and the line of its subtotal sum the same; the
    // subtotal, the later one, is where the value is.
    let one = fits
        .last()
        .filter(|&&last| fits.iter().all(|&i| keys[i] == keys[last]));
    if let Some(&one) = one {
        return Some(one);
    }
    // Totals where the value fields are a level inside the fields they
    // total: a line for each value field, in their order, each summing
    // the items asked for.
    let values_at = values_at?;
    if fields.windows(2).any(|w| !w[0] && w[1]) {
        return None;
    }
    let nth: usize = wanted[values_at].as_ref()?.parse().ok()?;
    let items: Vec<&str> = wanted
        .iter()
        .enumerate()
        .filter(|(level, _)| *level != values_at)
        .filter_map(|(_, w)| w.as_deref())
        .collect();
    (0..count)
        .filter(|&i| {
            matches!(kinds[i], PivotLine::Grand | PivotLine::Subtotal { .. })
                && keys[i].len() == items.len()
                && items.iter().zip(&keys[i]).all(|(w, k)| same_item(k, w))
        })
        .nth(nth)
}

/// The place in the body of the value of value field `data` for the
/// items `asked` of fields, each by its index.
fn place(
    pivot: &PivotTable,
    body: &PivotBody,
    data: usize,
    asked: &[(usize, String)],
) -> Option<(usize, usize)> {
    let (rows, cols) = (pivot.row_dims(), pivot.col_dims());
    let on_axis = |f: usize| {
        [&rows, &cols]
            .iter()
            .any(|d| d.contains(&PivotDim::Field(f)))
    };
    for (field, item) in asked {
        if on_axis(*field) {
            continue;
        }
        // A filter passes when the table is filtered to that very item.
        let filtered = pivot
            .filters
            .iter()
            .any(|(f, one)| f == field && one.as_deref().is_some_and(|one| same_item(one, item)));
        if !filtered {
            return None;
        }
    }
    let wanted = |dims: &[PivotDim]| -> Vec<Option<String>> {
        dims.iter()
            .map(|dim| match dim {
                PivotDim::Values => Some(data.to_string()),
                PivotDim::Field(f) => asked
                    .iter()
                    .find(|(asked, _)| asked == f)
                    .map(|(_, item)| item.clone()),
            })
            .collect()
    };
    let line = line_of(&rows, &wanted(&rows), body.lines, body.line_keys)?;
    let column = line_of(&cols, &wanted(&cols), body.columns, body.column_keys)?;
    Some((line, column))
}

/// The place in a table's body, line and column, of the value of
/// `data_field` for the `pairs` of field and item; `None` where the
/// table does not show it.
pub fn pivot_data_place(
    pivot: &PivotTable,
    body: &PivotBody,
    data_field_name: &str,
    pairs: &[(String, String)],
) -> Option<(usize, usize)> {
    let data = data_field(pivot, data_field_name)?;
    let mut asked: Vec<(usize, String)> = Vec::new();
    for (field, item) in pairs {
        let found = pivot
            .fields
            .iter()
            .position(|f| same_name(&f.name, field) || same_name(f.shown_name(), field));
        let Some(found) = found else {
            // The value fields as a field, whose items are their names.
            if same_name(field, "Values") && same_name(&pivot.data[data].name, item) {
                continue;
            }
            return None;
        };
        match asked.iter().find(|(f, _)| *f == found) {
            Some((_, other)) if !same_item(other, item) => return None,
            Some(_) => {}
            None => asked.push((found, item.clone())),
        }
    }
    place(pivot, body, data, &asked)
}

/// The older form, `GETPIVOTDATA(table, "East Apple")`: names of items
/// and of a value field with spaces between. A name the table does not
/// have is `#N/A`; names it has for a value it does not show, `#REF!`.
pub fn pivot_data_place_by_names(
    pivot: &PivotTable,
    body: &PivotBody,
    names: &str,
) -> std::result::Result<(usize, usize), CellError> {
    enum Named {
        Data(usize),
        Item(usize, String),
    }
    let used = |f: usize| {
        pivot.rows.contains(&f) || pivot.cols.contains(&f) || pivot.filters.iter().any(|p| p.0 == f)
    };
    let named = |name: &str| -> Option<Named> {
        if let Some(data) = data_field(pivot, name) {
            return Some(Named::Data(data));
        }
        pivot.fields.iter().enumerate().find_map(|(f, field)| {
            (used(f) && field.items.iter().any(|item| same_name(item, name)))
                .then(|| Named::Item(f, name.to_owned()))
        })
    };
    // Names may have spaces of their own: the longest name first.
    fn split(words: &[&str], named: &dyn Fn(&str) -> Option<Named>) -> Option<Vec<Named>> {
        if words.is_empty() {
            return Some(Vec::new());
        }
        (1..=words.len()).rev().find_map(|n| {
            let first = named(&words[..n].join(" "))?;
            let mut rest = split(&words[n..], named)?;
            rest.insert(0, first);
            Some(rest)
        })
    }
    let words: Vec<&str> = names.split(' ').filter(|w| !w.is_empty()).collect();
    // The search doubles with each word it has to back out of.
    if words.len() > 32 {
        return Err(CellError::NA);
    }
    let found = split(&words, &named).ok_or(CellError::NA)?;
    let mut data = None;
    let mut asked: Vec<(usize, String)> = Vec::new();
    for name in found {
        match name {
            Named::Data(d) if data.is_some_and(|other| other != d) => return Err(CellError::Ref),
            Named::Data(d) => data = Some(d),
            Named::Item(f, _) if asked.iter().any(|(other, _)| *other == f) => {
                return Err(CellError::Ref);
            }
            Named::Item(f, item) => asked.push((f, item)),
        }
    }
    let data = match data {
        Some(data) => data,
        None if pivot.data.len() == 1 => 0,
        None => return Err(CellError::Ref),
    };
    place(pivot, body, data, &asked).ok_or(CellError::Ref)
}

/// A text constant as a formula writes it.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// The value field, by its place among the table's, whose values the
/// cell at `line` and `column` of a table's body shows.
pub fn pivot_data_at(
    pivot: &PivotTable,
    body: &PivotBody,
    line: usize,
    column: usize,
) -> Option<usize> {
    let (rows, cols) = (pivot.row_dims(), pivot.col_dims());
    let (line_key, column_key) = (body.line_keys.get(line)?, body.column_keys.get(column)?);
    let named = [(&rows, line_key), (&cols, column_key)]
        .into_iter()
        .flat_map(|(dims, key)| dims.iter().zip(key))
        .filter(|(dim, _)| **dim == PivotDim::Values)
        .find_map(|(_, item)| item.parse::<usize>().ok());
    // A total where the value fields are a level inside what it totals:
    // the nth of the lines that sum the same.
    let nth_total = |kinds: &[PivotLine], keys: &[Vec<String>], dims: &[PivotDim], at: usize| {
        let total = matches!(
            kinds.get(at)?,
            PivotLine::Grand | PivotLine::Subtotal { .. }
        );
        (dims.contains(&PivotDim::Values) && total).then(|| {
            (0..at)
                .filter(|&i| kinds[i] == kinds[at] && keys[i] == keys[at])
                .count()
        })
    };
    let data = named
        .or_else(|| nth_total(body.lines, body.line_keys, &rows, line))
        .or_else(|| nth_total(body.columns, body.column_keys, &cols, column))
        .unwrap_or(0);
    (data < pivot.data.len()).then_some(data)
}

/// The formula, without its `=`, that Excel writes when the value at
/// `line` and `column` of a table's body is picked while a formula is
/// typed: `GETPIVOTDATA("Amount",$A$3,"Region","East")`, the table named
/// by its first cell, the items down the side and then those across the
/// top, outermost first. `sheet` is the table's sheet as a reference
/// writes it ("Sheet1", "'My Sheet'") when the formula is on another.
/// `None` for a line or column that is not a value's (a blank line).
pub fn pivot_data_formula(
    pivot: &PivotTable,
    body: &PivotBody,
    line: usize,
    column: usize,
    sheet: Option<&str>,
) -> Option<String> {
    let (rows, cols) = (pivot.row_dims(), pivot.col_dims());
    let (line_key, column_key) = (body.line_keys.get(line)?, body.column_keys.get(column)?);
    if matches!(body.lines.get(line)?, PivotLine::Blank { .. })
        || matches!(body.columns.get(column)?, PivotLine::Blank { .. })
    {
        return None;
    }
    // A subtotal by one of several functions, or of the innermost items
    // over all of those around them, pairs do not name.
    for (kinds, keys, at) in [
        (body.lines, body.line_keys, line),
        (body.columns, body.column_keys, column),
    ] {
        if keys[at].iter().any(|k| k == PIVOT_ANY) || has_several_functions(kinds, keys, at) {
            return None;
        }
    }
    let mut pairs = String::new();
    for (dims, key) in [(&rows, line_key), (&cols, column_key)] {
        for (dim, item) in dims.iter().zip(key) {
            // A field inside a collapsed item is not one of the pairs.
            if let PivotDim::Field(f) = dim
                && item != PIVOT_FOLDED
            {
                let field = pivot.fields.get(*f)?;
                // A number is written bare, as Excel writes it.
                let item = match item.parse::<f64>() {
                    Ok(n) if crate::format_general(n) == *item => item.clone(),
                    _ => quoted(item),
                };
                pairs.push_str(&format!(",{},{item}", quoted(&field.name)));
            }
        }
    }
    let data = pivot_data_at(pivot, body, line, column)?;
    let field = pivot.data.get(data)?;
    // The source column's name where that names this value field, else
    // what the table calls it.
    let name = pivot
        .fields
        .get(field.field)
        .map(|f| f.name.as_str())
        .filter(|name| data_field(pivot, name) == Some(data))
        .unwrap_or(&field.name);
    let start = pivot.range.start;
    let anchor = format!("${}${}", crate::column_name(start.col), start.row + 1);
    let sheet = sheet.map(|s| format!("{s}!")).unwrap_or_default();
    Some(format!(
        "GETPIVOTDATA({},{sheet}{anchor}{pairs})",
        quoted(name)
    ))
}

impl Eval<'_> {
    pub(super) fn get_pivot_data(&self, args: &[Arg]) -> Result<Value> {
        // The answer changes when the table is refreshed, which no
        // reference of the formula says.
        self.volatile.set(true);
        // The older form: the table, then names in one text.
        let legacy = args.len() == 2 && matches!(args[0], Arg::Range(..));
        let (table, name) = if legacy { (0, 1) } else { (1, 0) };
        // The field's name must be text worked out or given outright:
        // Excel does not take it from a cell.
        let name = match &args[name] {
            Arg::Value(v) => v.clone().check()?,
            _ => return Err(CellError::Ref),
        };
        let name = match name {
            Value::Text(name) => name,
            v @ Value::Number(_) if legacy => v.to_text()?,
            _ => return Err(CellError::Ref),
        };
        let Some(Arg::Range(sheet, range)) = args.get(table) else {
            return Err(CellError::Ref);
        };
        let pivots = self.cells.pivot_tables();
        let index = pivots
            .iter()
            .position(|p| {
                // The lines its filters take above it are the table's too.
                let filters = p
                    .range
                    .start
                    .row
                    .checked_sub(p.page_rows + 1)
                    .filter(|_| p.page_rows > 0)
                    .map(|top| {
                        CellRange::new(
                            CellRef::new(top, p.range.start.col),
                            CellRef::new(top + p.page_rows - 1, p.range.start.col + 1),
                        )
                    });
                p.sheet == *sheet
                    && (p.range.contains(range.start)
                        || filters.is_some_and(|f| f.contains(range.start)))
            })
            .ok_or(CellError::Ref)?;
        let pivot = &pivots[index];
        let mut pairs = Vec::new();
        for pair in args[2.min(args.len())..].chunks(2) {
            let [field, item] = pair else {
                return Err(CellError::Ref);
            };
            let text = |arg: &Arg| match self.arg_scalar(arg) {
                Value::Text(s) if !s.is_empty() => Ok(s),
                v @ Value::Number(_) => v.to_text().map_err(|_| CellError::Ref),
                _ => Err(CellError::Ref),
            };
            pairs.push((text(field)?, text(item)?));
        }
        let at = |line: usize, column: usize, header_rows: u32, label_cols: u32| {
            CellRef::new(
                pivot.range.start.row + header_rows + line as u32,
                pivot.range.start.col + label_cols + column as u32,
            )
        };
        let find = |body: &PivotBody| {
            if legacy {
                pivot_data_place_by_names(pivot, body, &name)
            } else {
                pivot_data_place(pivot, body, &name, &pairs).ok_or(CellError::Ref)
            }
        };
        let laid_out = pivot.line_keys.len() == pivot.lines.len()
            && pivot.column_keys.len() == pivot.columns.len()
            && !pivot.lines.is_empty();
        let value = if laid_out {
            let (line, column) = find(&PivotBody {
                lines: &pivot.lines,
                columns: &pivot.columns,
                line_keys: &pivot.line_keys,
                column_keys: &pivot.column_keys,
            })?;
            let cell = at(line, column, pivot.header_rows, pivot.label_cols);
            self.cells.value(*sheet, cell).into()
        } else {
            // A table as a file left it says what kind each line is but
            // not what it sums: work it out as a refresh would.
            let worked = self.cells.pivot_worked(index).ok_or(CellError::Ref)?;
            let (line, column) = find(&PivotBody {
                lines: &worked.lines,
                columns: &worked.columns,
                line_keys: &worked.line_keys,
                column_keys: &worked.column_keys,
            })?;
            let cell = at(line, column, worked.header_rows, worked.label_cols);
            match worked.cells.iter().find(|(c, _)| *c == cell) {
                Some((_, v)) => Some(v).into(),
                None => Value::Blank,
            }
        };
        match value {
            Value::Blank => Err(CellError::Ref),
            v => Ok(v),
        }
    }
}
