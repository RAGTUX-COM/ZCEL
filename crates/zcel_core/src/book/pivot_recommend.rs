//! Recommended PivotTables: which tables Excel 365 offers for a list, and
//! in what order. Every column is scored as a row field, a column field
//! and a value by what it holds, how many different things, and a few
//! words for its heading; the best of each make the first table, and each
//! use of a column takes a little off its score, which brings the others
//! to the front for the next.
//!
//! The scores and their order began from the published description of the
//! method (US patent 8,793,567 B2, listed as expired) and were put right
//! by 360 lists Excel was asked about (`tests/fixtures/recommended-pivots.txt`), where
//! the tests say how many it answers as Excel did. The first table is
//! nearly always Excel's; the ones after it are Excel's kind of table but
//! often in another order.

use std::collections::{HashMap, HashSet};

use super::pivots::item_text;
use crate::{
    Aggregate, Book, CellRange, CellRef, CellValue, DataField, NumberFormat, PivotError,
    PivotNumFmt, PivotOutput, PivotTable, SheetId,
};

/// Tables offered at most.
const MOST: usize = 10;
/// What a use leaves of a score.
const USED: f64 = 0.9;
/// Uses after which a field waits for the others.
const TURNS: u32 = 3;
/// Columns a table may have across, and the share of its cells that hold
/// something.
const WIDEST: usize = 10;
const FILLED: f64 = 0.8;
/// Rows up to which what is different is counted, not taken as a share.
const SHORT: usize = 100;

/// A PivotTable Excel would recommend for a list, its fields by their
/// column in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecommendedPivot {
    /// As the list names it: "Sum of Amount by Region".
    pub caption: String,
    pub row: usize,
    pub col: Option<usize>,
    pub values: Vec<(usize, Aggregate)>,
}

/// What a column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Whole,
    Decimal,
    Money,
    Percent,
    Fraction,
    Date,
    Time,
}

/// A column of the list, scored.
#[derive(Debug, Clone)]
struct Column {
    name: String,
    kind: Kind,
    /// Each row's thing by number; none where it is blank.
    items: Vec<Option<usize>>,
    /// How many different ones there are.
    different: usize,
    row: i32,
    col: i32,
    /// As a sum, a count and an average; none where it cannot be one.
    values: [Option<i32>; 3],
}

const FUNCTIONS: [Aggregate; 3] = [Aggregate::Sum, Aggregate::Count, Aggregate::Average];

/// The words that say something of a column when they are its whole
/// heading: what they add to it as a row, a column and a value.
fn heading_says(name: &str) -> (i32, i32, i32) {
    match name.trim().to_lowercase().as_str() {
        "region" | "location" | "city" | "state" | "country" | "name" | "manager" => (10, 5, -10),
        "date" | "month" | "day" | "week" | "year" => (-10, 5, -10),
        "revenue" | "profit" | "total" | "subtotal" => (-10, -10, 10),
        _ => (0, 0, 0),
    }
}

/// A column of texts as a row, a column and a count: `different` of them
/// in `rows` rows, `share` of those that are not blank.
fn text_scores(different: usize, share: f64, rows: usize) -> (i32, i32, i32) {
    if rows > SHORT {
        return match different {
            2 => (10, 40, -50),
            n if n <= 5 || share <= 0.03 => (50, 20, -20),
            _ if share <= 0.06 => (30, 10, -10),
            _ if share <= 0.10 => (20, 0, 5),
            _ if share <= 0.20 => (15, -20, 15),
            _ => (-50, -50, 20),
        };
    }
    match different {
        2 => (10, 20, -10),
        0..=5 => (30, 10, -10),
        6..=9 => (20, 0, -10),
        10..=19 => (11, 0, 5),
        20..=50 if different < rows => (15, -20, 15),
        _ => (-50, -50, 20),
    }
}

impl Column {
    fn new(name: String, kind: Kind, items: Vec<Option<usize>>) -> Self {
        let rows = items.len();
        let filled = items.iter().flatten().count();
        let different = items.iter().flatten().collect::<HashSet<_>>().len();
        let share = different as f64 / filled.max(1) as f64;
        let (row, col, values) = match kind {
            Kind::Text => {
                let (row, col, count) = text_scores(different, share, rows);
                (row, col, [None, Some(count), None])
            }
            Kind::Whole => {
                let share = match different {
                    _ if rows > SHORT => share,
                    2 => 0.02,
                    n if n <= 6 => 0.05,
                    _ => share.max(0.07),
                };
                let (row, col, sum, count) = if share <= 0.01 {
                    (0, 10, 10, -50)
                } else if share <= 0.03 {
                    (20, 10, 20, -20)
                } else if share <= 0.06 {
                    (10, 0, 20, -10)
                } else if share > 0.99 && rows >= 10 {
                    (-20, -20, 20, 30)
                } else {
                    (-20, -20, 30, -10)
                };
                (row, col, [Some(sum), Some(count), Some(0)])
            }
            Kind::Decimal => (-20, -20, [Some(35), Some(0), Some(0)]),
            Kind::Money => (-20, -20, [Some(40), Some(0), Some(0)]),
            Kind::Percent => (-20, -20, [Some(0), Some(0), Some(35)]),
            Kind::Fraction => (-50, -50, [Some(10), Some(0), Some(0)]),
            Kind::Date => (-10, 20, [Some(-10); 3]),
            Kind::Time => (-10, 0, [Some(-10); 3]),
        };
        let says = heading_says(&name);
        let blank = 1. - filled as f64 / rows.max(1) as f64;
        let gaps = match blank {
            b if b <= 0.1 => 0,
            b if b <= 0.2 => 10,
            b if b <= 0.5 => 20,
            _ => 30,
        };
        let mut column = Self {
            kind,
            items,
            different,
            row: row + says.0 - gaps,
            col: col + says.1 - gaps,
            values: values.map(|v| v.map(|v| v + says.2 - gaps)),
            name,
        };
        // A number of its own on every row, called one, is no amount.
        let numbered = column.name.split_whitespace().any(|w| {
            let w = w.to_lowercase();
            matches!(w.as_str(), "id" | "identifier" | "num" | "number")
        });
        if kind == Kind::Whole && share > 0.99 && rows >= 10 && numbered {
            column.values[0] = Some(-5 - gaps);
        }
        column
    }
}

/// A field, or a value, waiting for its turn: `what` it is, its score as
/// it stands and as it was, and how often it was used.
#[derive(Debug, Clone, Copy)]
struct Turn<T> {
    what: T,
    now: f64,
    first: i32,
    uses: u32,
}

/// A column and the place of its function in [`FUNCTIONS`].
type Value = (usize, usize);

/// Those with a score above 0, the best first.
fn turns<T>(scored: impl Iterator<Item = (T, i32)>) -> Vec<Turn<T>> {
    let mut turns: Vec<Turn<T>> = scored
        .filter(|(_, score)| *score > 0)
        .map(|(what, first)| Turn {
            what,
            now: f64::from(first),
            first,
            uses: 0,
        })
        .collect();
    turns.sort_by_key(|t| -t.first);
    turns
}

/// Takes a use off the score of `what` and puts it back in its place,
/// before those it ties with. Says what else to do to it in `then`.
fn used<T: PartialEq + Copy>(turns: &mut Vec<Turn<T>>, what: T, then: impl FnOnce(&mut Turn<T>)) {
    let Some(at) = turns.iter().position(|t| t.what == what) else {
        return;
    };
    let mut turn = turns.remove(at);
    turn.now *= USED;
    then(&mut turn);
    let at = turns.iter().position(|t| t.now <= turn.now + 1e-9);
    turns.insert(at.unwrap_or(turns.len()), turn);
}

/// The fields of a table, whichever is the row.
type Fields = (Option<usize>, Option<usize>);

/// A table made: its score, whether it is worth showing, its row field,
/// its column field and its values.
type Made = (i32, bool, usize, Option<usize>, Vec<Value>);

fn pair(a: usize, b: Option<usize>) -> Fields {
    (Some(a).min(b), Some(a).max(b))
}

/// Whether a table of `row` by `col` is worth showing: not too wide, not
/// too empty, and more than two by two.
fn fills(row: &Column, col: &Column) -> bool {
    let both = row.items.iter().zip(&col.items);
    let cells: HashSet<(usize, usize)> = both.filter_map(|(r, c)| r.zip(*c)).collect();
    let all = row.different * col.different;
    cells.len() as f64 >= FILLED * all as f64 && col.different <= WIDEST && all > 4
}

fn caption(columns: &[Column], row: usize, col: Option<usize>, values: &[Value]) -> String {
    let mut names = values.iter().map(|(column, function)| {
        let what = FUNCTIONS[*function].label();
        format!("{what} of {}", columns[*column].name)
    });
    let names = match values.len() {
        0 | 1 => names.next().unwrap_or_default(),
        2 => names.collect::<Vec<_>>().join(" and "),
        n => {
            let names: Vec<String> = names.collect();
            format!("{}, and {}", names[..n - 1].join(", "), names[n - 1])
        }
    };
    let across = col.map_or_else(String::new, |c| format!(" and {}", columns[c].name));
    format!("{names} by {}{across}", columns[row].name)
}

fn recommend(mut columns: Vec<Column>) -> Vec<RecommendedPivot> {
    // One thing on every row tells nothing apart.
    let useful = |c: &Column| c.different > 1;
    if columns.iter().all(|c| c.kind == Kind::Text) {
        // Texts alone are counted, each by itself.
        let mut order: Vec<usize> = (0..columns.len()).collect();
        order.retain(|i| useful(&columns[*i]));
        order.sort_by_key(|i| -columns[*i].row);
        order.truncate(MOST);
        let counted = order.into_iter().map(|i| RecommendedPivot {
            caption: format!("Count of {}", columns[i].name),
            row: i,
            col: None,
            values: vec![(i, Aggregate::Count)],
        });
        return counted.collect();
    }
    // Only the leftmost column that numbers the rows counts as one.
    let numbering = |c: &Column| c.kind == Kind::Whole && c.values[1] >= Some(20);
    let extra = columns.iter_mut().filter(|c| numbering(c)).skip(1);
    for c in extra {
        c.values = [c.values[0].max(Some(20)), Some(-10), Some(0)];
    }
    let columns = &columns;
    let some = || (0..columns.len()).filter(|i| useful(&columns[*i]));
    let mut rows = turns(some().map(|i| (i, columns[i].row)));
    let mut cols = turns(some().map(|i| (i, columns[i].col)));
    let mut values = turns((0..FUNCTIONS.len()).flat_map(|f| {
        some().filter_map(move |i| columns[i].values[f].map(|score| ((i, f), score)))
    }));

    let mut made: Vec<Made> = Vec::new();
    let mut seen: HashSet<(Fields, Value)> = HashSet::new();
    let mut field_uses: HashMap<usize, u32> = HashMap::new();
    // While on, a value that has had its turns waits for the others.
    let mut waiting = true;
    let mut last_had = false;
    while made.len() < MOST && !rows.is_empty() && !values.is_empty() {
        // The first two have one value each.
        let simple = made.len() < 2;
        let ready = |r: &&Turn<usize>| field_uses.get(&r.what).copied().unwrap_or(0) < TURNS;
        let row = match rows.iter().find(ready) {
            Some(row) => *row,
            None => {
                if made.iter().any(|m| m.3.is_some()) {
                    waiting = false;
                }
                field_uses.clear();
                rows[0]
            }
        };
        // A column field joins only when it does better than the row.
        let col = cols.iter().find(|c| c.what != row.what && c.uses < TURNS);
        let col = col.filter(|c| c.now > row.now + 1e-9).copied();
        let alone = pair(row.what, None);
        if col.is_some_and(|c| row.first > c.first)
            && (values.iter()).all(|v| v.what.0 == row.what || seen.contains(&(alone, v.what)))
        {
            rows.retain(|r| r.what != row.what);
            continue;
        }
        let fields = pair(row.what, col.map(|c| c.what));
        let mut skipped: Vec<Value> = Vec::new();
        let lead = loop {
            let mut lead = None;
            for v in &values {
                if (waiting && v.uses >= 2) || skipped.contains(&v.what) {
                    continue;
                }
                let on_side = v.what.0 == row.what || col.is_some_and(|c| c.what == v.what.0);
                if on_side || seen.contains(&(fields, v.what)) {
                    skipped.push(v.what);
                    continue;
                }
                lead = Some(*v);
                break;
            }
            if lead.is_some() || !waiting {
                break lead;
            }
            waiting = false;
        };
        let Some(lead) = lead else {
            match col {
                Some(c) => cols.retain(|t| t.what != c.what),
                None => rows.retain(|t| t.what != row.what),
            }
            continue;
        };
        let mut shown = vec![lead];
        if !simple && col.is_none() {
            for v in &values {
                let (field, function) = v.what;
                let otherwise = seen
                    .iter()
                    .any(|(fields, w)| *fields == alone && w.0 == field && w.1 != function);
                let taken = shown.iter().any(|s| s.what == v.what)
                    || shown.last().is_some_and(|s| s.what.0 == field)
                    || skipped.iter().any(|s| s.0 == field)
                    || field == row.what;
                if shown.len() < 3 && !otherwise && !taken && !(waiting && v.uses >= 2) {
                    shown.push(*v);
                }
            }
        }
        for v in &mut values {
            if skipped.contains(&v.what) {
                v.uses += 1;
            }
        }
        // The last value that had not had its turns, by itself.
        let others = |v: &Turn<Value>| v.what != lead.what && v.what.0 != row.what;
        let last = waiting
            && !simple
            && shown.len() == 1
            && skipped.is_empty()
            && values.iter().filter(|v| others(v)).all(|v| v.uses >= 2);
        *field_uses.entry(row.what).or_default() += 1;
        used(&mut rows, row.what, |r| r.uses += 1);
        if let Some(c) = col {
            *field_uses.entry(c.what).or_default() += 1;
            used(&mut cols, c.what, |c| c.uses += 1);
        }
        seen.insert((fields, lead.what));
        used(&mut values, lead.what, |v| {
            v.uses = match last {
                true if v.uses == 0 => 1,
                true if !last_had => 0,
                _ => v.uses + if simple || col.is_some() { 1 } else { 2 },
            };
        });
        last_had |= last;
        let best = shown.iter().map(|v| v.first).max().unwrap_or(0);
        let score = row.first + col.map_or(0, |c| c.first) + best;
        let good = col.is_none_or(|c| fills(&columns[row.what], &columns[c.what]));
        let shown = shown.into_iter().map(|v| v.what).collect();
        made.push((score, good, row.what, col.map(|c| c.what), shown));
    }
    made.retain(|m| m.1);
    made.sort_by_key(|m| -m.0);
    let offers = made.into_iter().map(|(_, _, row, col, values)| {
        let caption = caption(columns, row, col, &values);
        let values = values.into_iter().map(|(i, f)| (i, FUNCTIONS[f]));
        RecommendedPivot {
            caption,
            row,
            col,
            values: values.collect(),
        }
    });
    offers.collect()
}

/// What numbers shown in `format` are taken for; `whole` ones, if they
/// have no fractions.
fn number_kind(format: Option<&NumberFormat>, whole: bool) -> Kind {
    let code = format.map_or("", |f| f.code());
    match format {
        Some(f) if f.is_percent() => Kind::Percent,
        Some(f) if f.is_date() && f.has_calendar_date() => Kind::Date,
        Some(f) if f.is_date() => Kind::Time,
        _ if code.contains("E+") || code.contains("?/") => Kind::Fraction,
        _ if code.starts_with("_(") || code.contains(['$', '€', '£', '¥']) => Kind::Money,
        _ if whole => Kind::Whole,
        _ => Kind::Decimal,
    }
}

impl Book {
    /// The PivotTables Excel would recommend for the list at `source`,
    /// whose first row is its headings; none where it has nothing to add
    /// up or count by.
    pub fn recommended_pivots(&self, sheet: SheetId, source: CellRange) -> Vec<RecommendedPivot> {
        let names = self.pivot_headings(sheet, source).into_iter();
        let columns = names.zip(source.start.col..).map(|(name, col)| {
            let mut numbers: HashMap<String, usize> = HashMap::new();
            let (mut text, mut whole) = (false, true);
            let mut format = None;
            let items = (source.start.row + 1..=source.end.row).map(|row| {
                let at = CellRef::new(row, col);
                let value = self.get(sheet, at);
                match value {
                    None => return None,
                    Some(CellValue::Number(n)) => {
                        whole &= n.fract() == 0.;
                        format = format.or_else(|| self.format_at(sheet, at));
                    }
                    Some(_) => text = true,
                }
                let next = numbers.len();
                Some(
                    *numbers
                        .entry(item_text(value).to_lowercase())
                        .or_insert(next),
                )
            });
            let items: Vec<Option<usize>> = items.collect();
            let kind = if text {
                Kind::Text
            } else {
                number_kind(format, whole)
            };
            Column::new(name, kind, items)
        });
        recommend(columns.collect())
    }

    /// Lays `pivot`, new and of the list at `source`, out as `offer` says,
    /// its values in the number format of their column as Excel shows them.
    pub fn arrange_as_recommended(
        &self,
        pivot: &mut PivotTable,
        offer: &RecommendedPivot,
        sheet: SheetId,
        source: CellRange,
    ) {
        pivot.rows = vec![offer.row];
        pivot.cols = offer.col.into_iter().collect();
        let values = offer.values.iter().map(|&(field, function)| {
            let name = pivot.fields.get(field).map_or("", |f| f.name.as_str());
            let col = source.start.col + field as u32;
            let mut cells = (source.start.row + 1..=source.end.row).map(|r| CellRef::new(r, col));
            let first = cells.find(|at| self.get(sheet, *at).is_some());
            let format = first.and_then(|at| self.format_at(sheet, at));
            let format = format.filter(|f| !f.is_general() && function != Aggregate::Count);
            DataField {
                field,
                name: format!("{} of {name}", function.label()),
                function,
                num_fmt: format.map(|f| PivotNumFmt {
                    id: 164,
                    code: Some(f.code().to_owned()),
                }),
                ..DataField::default()
            }
        });
        pivot.data = values.collect();
    }

    /// What `pivot` would show, were it in the workbook.
    pub fn preview_pivot(&mut self, pivot: PivotTable) -> Result<PivotOutput, PivotError> {
        self.pivots.push(pivot);
        let output = self.pivot_output(self.pivots.len() - 1);
        self.pivots.pop();
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PivotField, PivotSource};

    /// A list Excel was asked about, and what it offered.
    struct Asked {
        name: String,
        /// Kept out while the rule was made.
        held_out: bool,
        offered: Vec<String>,
        columns: Vec<Column>,
    }

    /// The cells of a column, by number, as the file writes them.
    fn cells(text: &str) -> Vec<Option<usize>> {
        const DIGITS: &str = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        if let Some(rows) = text.strip_prefix("* ") {
            return (0..rows.parse().unwrap()).map(Some).collect();
        }
        let (width, digits) = match text.strip_prefix("2:") {
            Some(rest) => (2, rest),
            None => (1, text),
        };
        let digits: Vec<Option<usize>> = digits.chars().map(|c| DIGITS.find(c)).collect();
        let one = |d: &[Option<usize>]| d.iter().try_fold(0, |n, d| d.map(|d| n * 62 + d));
        digits.chunks(width).map(one).collect()
    }

    fn asked() -> Vec<Asked> {
        let mut lists: Vec<Asked> = Vec::new();
        let lines = include_str!("../../tests/fixtures/recommended-pivots.txt").lines();
        for line in lines.filter(|l| !l.starts_with('#')) {
            if let Some(list) = line.strip_prefix("= ") {
                let (name, set) = list.rsplit_once(' ').unwrap();
                lists.push(Asked {
                    name: name.to_owned(),
                    held_out: set == "7",
                    offered: Vec::new(),
                    columns: Vec::new(),
                });
                continue;
            }
            let list = lists.last_mut().unwrap();
            if let Some(caption) = line.strip_prefix("> ") {
                list.offered.push(caption.to_owned());
                continue;
            }
            let parts: Vec<&str> = line.split(" | ").collect();
            let format = Some(parts[2]).filter(|f| !f.is_empty());
            let format = format.map(NumberFormat::new);
            let kind = match parts[1] {
                "text" => Kind::Text,
                of => number_kind(format.as_ref(), of == "whole"),
            };
            let items = cells(parts[3]);
            list.columns
                .push(Column::new(parts[0].to_owned(), kind, items));
        }
        lists
    }

    /// The first table is Excel's for these many lists of those the rule
    /// was made from and of those kept out, and the whole list of tables
    /// for these many: a change to the rule may only raise them.
    #[test]
    fn the_first_table_is_excels() {
        let (mut first, mut whole, mut count) = ([0; 2], [0; 2], [0; 2]);
        let mut others = Vec::new();
        for list in asked() {
            let ours = recommend(list.columns);
            let ours: Vec<&str> = ours.iter().map(|r| r.caption.as_str()).collect();
            let set = usize::from(list.held_out);
            count[set] += 1;
            whole[set] += usize::from(ours == list.offered);
            if ours.first().copied() == list.offered.first().map(String::as_str) {
                first[set] += 1;
            } else {
                others.push((list.name, ours.first().map(|s| (*s).to_owned())));
            }
        }
        assert_eq!(count, [333, 27]);
        assert_eq!(first, [321, 27], "{others:?}");
        assert_eq!(whole, [204, 9]);
    }

    fn sales() -> (Book, SheetId, CellRange) {
        let mut book = Book::new();
        let sheet = book.sheet_ids()[0];
        for (r, row) in ["Region Kind Total", "North A 1", "South B 2", "North A 4"]
            .iter()
            .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                let at = CellRef::new(r as u32, c as u32);
                let _ = book.set_input(sheet, at, text);
            }
        }
        let list = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        let money = CellRange::new(CellRef::new(1, 2), CellRef::new(3, 2));
        book.set_format(sheet, money, NumberFormat::new("$#,##0.00"));
        (book, sheet, list)
    }

    #[test]
    fn a_list_in_a_book_is_read_and_its_first_table_worked_out() {
        let (mut book, sheet, list) = sales();
        let offers = book.recommended_pivots(sheet, list);
        assert_eq!(offers[0].caption, "Sum of Total by Region");
        let mut pivot = PivotTable::new("P", sheet, CellRef::new(2, 10));
        pivot.source = PivotSource {
            range: Some(list),
            ..PivotSource::default()
        };
        let names = book.pivot_headings(sheet, list).into_iter();
        pivot.fields = names
            .map(|name| PivotField {
                name,
                ..PivotField::default()
            })
            .collect();
        book.arrange_as_recommended(&mut pivot, &offers[0], sheet, list);
        let format = pivot.data[0].num_fmt.as_ref().unwrap();
        assert_eq!(format.code.as_deref(), Some("$#,##0.00"));
        let shown = book.preview_pivot(pivot).unwrap();
        let value = |row, col| {
            let at = CellRef::new(row, col);
            let cell = shown.cells.iter().find(|(c, _)| *c == at);
            cell.map(|(_, v)| item_text(Some(v))).unwrap_or_default()
        };
        assert_eq!(value(3, 10), "North");
        assert_eq!(value(3, 11), "5");
        assert!(book.pivot_tables().is_empty(), "only looked at");
    }

    #[test]
    fn a_list_with_nothing_to_tell_apart_gets_none() {
        let (mut book, sheet, _) = sales();
        for row in 1..4 {
            let _ = book.set_input(sheet, CellRef::new(row, 0), "North");
        }
        let one = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 0));
        assert!(book.recommended_pivots(sheet, one).is_empty());
    }
}
