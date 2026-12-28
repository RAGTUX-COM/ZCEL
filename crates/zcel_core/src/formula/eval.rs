//! Formula evaluation with spreadsheet coercion rules.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use super::{BinaryOp, Expr, UnaryOp, functions};
use crate::entry::{Place, number_from_text};
use crate::format::{DateSystem, date_serial, serial_to_datetime, weekday};
use crate::value::{format_general, nearly_equal};
use crate::{
    CellError, CellPicture, CellRange, CellRef, CellValue, ExternalSheet, ExternalTarget,
    NumberFormat, SheetId,
};
use array::{Array, zip};

mod aggregate;
mod array;
mod atp;
mod bessel;
mod criteria;
mod database;
mod dates;
mod dbcs;
mod distributions;
mod dynamic;
mod engineering;
mod equal_counts;
mod ets;
mod financial;
mod fold;
mod groupby;
mod index;
mod info;
mod lambda;
mod list_criteria;
mod math;
mod matrix;
mod meter;
mod pivot;
mod ranges;
mod reference;
mod regex;
mod securities;
mod stats;
mod text;
mod thai;
mod xml;
mod xpath;

pub(crate) use criteria::{text_as_number, wildcard_span};
pub(crate) use equal_counts::EqualCounts;
pub(crate) use ets::Laid;
pub use index::LookupCache;
pub(crate) use list_criteria::{ListCriteria, list_headings};
use meter::goes_on;
#[cfg(test)]
pub(crate) use meter::tests::SLICE as METER_SLICE;
pub(crate) use meter::{Room, STACK, Spent, alone, is_out, spend, with_stack, within};
pub use pivot::{
    PivotBody, pivot_data_at, pivot_data_formula, pivot_data_place, pivot_data_place_by_names,
};

/// Read access to cell values during evaluation.
pub trait CellSource: Sync {
    fn value(&self, sheet: SheetId, at: CellRef) -> Option<&CellValue>;

    /// Calls `f` for each non-empty cell in `range` and its position, in
    /// row-major order.
    fn for_each_cell(
        &self,
        sheet: SheetId,
        range: CellRange,
        f: &mut dyn FnMut(CellRef, &CellValue),
    );

    /// Calls `f` for each non-empty cell in `range`, in row-major order.
    fn for_each_in(&self, sheet: SheetId, range: CellRange, f: &mut dyn FnMut(&CellValue)) {
        self.for_each_cell(sheet, range, &mut |_, v| f(v));
    }

    /// What a defined name stands for in a formula on `sheet`, in the cell
    /// `origin` when it is in one (a definition with relative references
    /// reads from cells placed relative to it); `None` when there is no
    /// such name.
    fn name(&self, sheet: SheetId, name: &str, origin: Option<CellRef>) -> Option<Cow<'_, Expr>> {
        let _ = (sheet, name, origin);
        None
    }

    /// The sheet called `name` (ignoring case), for INDIRECT.
    fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        let _ = name;
        None
    }

    /// The same, or the chart sheet of that name, for SHEET.
    fn tab_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheet_by_name(name)
    }

    /// Whether the cell holds a formula, for ISFORMULA.
    fn is_formula(&self, sheet: SheetId, at: CellRef) -> bool {
        let _ = (sheet, at);
        false
    }

    /// The cell's formula with its `=`, for FORMULATEXT; `None` for a cell
    /// without one.
    fn formula_text(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        let _ = (sheet, at);
        None
    }

    /// The 1-based position of a sheet among the tabs, for SHEET.
    fn sheet_index(&self, sheet: SheetId) -> Option<u32> {
        let _ = sheet;
        Some(1)
    }

    /// How many sheets the book has, for SHEETS.
    fn sheet_count(&self) -> u32 {
        1
    }

    /// The code of the number format a cell shows with; `None` is General.
    fn number_format_code(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        let _ = (sheet, at);
        None
    }

    /// The book's PivotTables, for GETPIVOTDATA.
    fn pivot_tables(&self) -> &[crate::PivotTable] {
        &[]
    }

    /// What a PivotTable would show if refreshed now, for GETPIVOTDATA
    /// over a table a file left without what its lines sum.
    fn pivot_worked(&self, index: usize) -> Option<crate::PivotOutput> {
        let _ = index;
        None
    }

    /// How a cell's text is aligned, for CELL("prefix").
    fn h_align(&self, sheet: SheetId, at: CellRef) -> crate::style::HAlign {
        let _ = (sheet, at);
        crate::style::HAlign::General
    }

    /// Whether a cell may be edited on a protected sheet, for CELL("protect").
    fn is_unlocked(&self, sheet: SheetId, at: CellRef) -> bool {
        let _ = (sheet, at);
        false
    }

    /// A column's width in characters when one was set, for CELL("width").
    fn col_width(&self, sheet: SheetId, col: u32) -> Option<f32> {
        let _ = (sheet, col);
        None
    }

    /// The name of a sheet, for CELL("address") on another sheet.
    fn sheet_name(&self, sheet: SheetId) -> Option<String> {
        let _ = sheet;
        None
    }

    /// Whether the book recalculates on every change, for INFO("recalc").
    fn calc_automatic(&self) -> bool {
        true
    }

    /// A sheet of another workbook with the cells cached of it: `None`
    /// when the workbook or sheet is not known (`#REF!`).
    fn external_sheet(&self, book: &str, sheet: &str) -> Option<&ExternalSheet> {
        let _ = (book, sheet);
        None
    }

    /// What a name of another workbook stands for, `None` when it has no
    /// such name.
    fn external_name(&self, book: &str, name: &str) -> Option<ExternalTarget> {
        let _ = (book, name);
        None
    }

    /// The cells a structured reference covers, for a formula on `sheet`
    /// in `origin`.
    fn table_range(
        &self,
        sref: &super::StructuredRef,
        sheet: SheetId,
        origin: Option<CellRef>,
    ) -> std::result::Result<(SheetId, CellRange), CellError> {
        let _ = (sref, sheet, origin);
        Err(CellError::Ref)
    }

    /// Whether a row is hidden, which SUBTOTAL and AGGREGATE skip.
    fn is_row_hidden(&self, sheet: SheetId, row: u32) -> bool {
        let _ = (sheet, row);
        false
    }

    /// The cells the formula in `at` spills into, itself included, while
    /// its array result is shown; for `A1#`.
    fn spill_range(&self, sheet: SheetId, at: CellRef) -> Option<CellRange> {
        let _ = (sheet, at);
        None
    }

    /// Which day the book's date serials count from.
    fn date_system(&self) -> DateSystem {
        DateSystem::From1900
    }

    /// The sheets from `first` to `last` in tab order, both included, for
    /// `Sheet1:Sheet3!A1`. Without an order to go by, just the two.
    fn sheets_between(&self, first: SheetId, last: SheetId) -> Vec<SheetId> {
        if first == last {
            vec![first]
        } else {
            vec![first, last]
        }
    }

    /// Where lookups and criteria may keep indexes over ranges they search
    /// again and again. A source that gives one must invalidate it on
    /// every change to what [`CellSource::for_each_cell`] shows; `None`
    /// searches every range cell by cell.
    fn lookup_cache(&self) -> Option<&LookupCache> {
        None
    }

    /// Who wants to know which cells the formula uses the values of, when
    /// it is run to find that out.
    fn watch(&self) -> Option<&dyn Watch> {
        None
    }
}

/// Follows which cells a formula uses the values of. Every read of a
/// [`CellSource`] that has one is noted by itself; what reads without
/// asking for cells, or asks for more than Excel looks at, says here what
/// it is about to use.
pub trait Watch {
    /// Whether using a value of `range` would be noted.
    fn waits_in(&self, sheet: SheetId, range: CellRange) -> bool;

    /// The values of `range` are used.
    fn uses(&self, sheet: SheetId, range: CellRange);

    /// The values of `cells` are used, whatever they turn out to be.
    fn uses_cells(&self, sheet: SheetId, cells: &[CellRef]);

    /// Calls `f` for each cell of `range` that is not empty, which uses
    /// no value.
    fn filled(&self, sheet: SheetId, range: CellRange, f: &mut dyn FnMut(CellRef));

    /// Stops noting reads, or goes on again.
    fn pause(&self, paused: bool);
}

/// A formula's result together with what evaluating it found out.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    /// The value the formula's cell shows: for an array, its first value.
    pub value: CellValue,
    /// An array result, which spills into the cells below and to the right.
    pub spill: Option<Spilled>,
    /// Whether evaluating made arrays, so the formula needs dynamic-array
    /// semantics (files mark such formulas).
    pub arrays: bool,
    /// Whether the result can change with nothing it refers to changing
    /// (NOW, RAND, OFFSET, INDIRECT), so it is recalculated on every change.
    pub volatile: bool,
    /// Whether zcel could not tell what Excel gives somewhere on the way
    /// (the season FORECAST.ETS finds by itself, at times), where it has
    /// `#N/A`.
    pub declined: bool,
    /// Whether it took more than it may, so that nothing it gives counts
    /// (see `eval/meter.rs`).
    pub unfinished: bool,
    /// References worked out while evaluating, by OFFSET, INDIRECT and
    /// spill references, which the formula's text does not show.
    pub reads: Vec<(SheetId, CellRange)>,
}

/// An array result: `rows` by `cols` values, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct Spilled {
    pub rows: u32,
    pub cols: u32,
    pub values: Vec<CellValue>,
}

/// How many names deep a name may refer to other names; deeper is `#NUM!`.
/// Excel follows a thousand and more.
pub(crate) const MAX_NAME_DEPTH: u16 = 2048;
/// The most areas a reference has. A few unions with only a space between
/// them, or names of unions of names, make any number of them.
const MOST_AREAS: usize = 1 << 20;
/// The most references a formula works out as it runs, each of which the
/// recalculation keeps.
const MOST_READS: usize = 1 << 20;

/// Longest text a cell can hold, as in other spreadsheets.
const MAX_TEXT: usize = 32_767;

/// Largest date serial: 9999-12-31.
const MAX_DATE: f64 = 2_958_465.;

/// A value during evaluation. Unlike [`CellValue`] it can be blank, or an
/// array of values.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(CellError),
    /// The picture in a cell.
    Picture(std::sync::Arc<CellPicture>),
    Array(Rc<Array>),
    /// A function made by LAMBDA, or a built-in one passed by name.
    Lambda(Rc<Lambda>),
}

use lambda::{Lambda, Param};

type Result<T> = std::result::Result<T, CellError>;

impl From<Option<&CellValue>> for Value {
    fn from(v: Option<&CellValue>) -> Self {
        match v {
            None => Self::Blank,
            Some(CellValue::Number(n)) => Self::Number(*n),
            Some(CellValue::Text(s)) => Self::Text(s.clone()),
            Some(CellValue::Bool(b)) => Self::Bool(*b),
            Some(CellValue::Error(e)) => Self::Error(*e),
            Some(CellValue::Picture(p)) => Self::Picture(p.clone()),
        }
    }
}

impl From<Result<Value>> for Value {
    fn from(r: Result<Value>) -> Self {
        r.unwrap_or_else(Value::Error)
    }
}

impl Value {
    fn number(n: f64) -> Self {
        if n.is_finite() {
            Self::Number(n)
        } else {
            Self::Error(CellError::Num)
        }
    }

    fn check(self) -> Result<Self> {
        match self {
            Self::Error(e) => Err(e),
            v => Ok(v),
        }
    }

    // Where one value is needed, an array stands for its first.

    fn to_number(&self) -> Result<f64> {
        match self {
            Self::Blank => Ok(0.),
            Self::Number(n) => Ok(*n),
            Self::Bool(b) => Ok(f64::from(u8::from(*b))),
            // Text reads much as typed input does: `"10%"`, `"$1,000"`, dates.
            Self::Text(s) => {
                number_from_text(s, Place::Operand, DATES.get()).ok_or(CellError::Value)
            }
            Self::Error(e) => Err(*e),
            Self::Array(a) => a.get(0, 0).to_number(),
            Self::Picture(_) | Self::Lambda(_) => Err(CellError::Value),
        }
    }

    fn to_text(&self) -> Result<String> {
        match self {
            Self::Blank => Ok(String::new()),
            Self::Number(n) => Ok(format_general(*n)),
            Self::Text(s) => Ok(s.clone()),
            Self::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_owned()),
            Self::Error(e) => Err(*e),
            Self::Array(a) => a.get(0, 0).to_text(),
            Self::Picture(_) | Self::Lambda(_) => Err(CellError::Value),
        }
    }

    fn to_bool(&self) -> Result<bool> {
        match self {
            Self::Blank => Ok(false),
            Self::Number(n) => Ok(*n != 0.),
            Self::Bool(b) => Ok(*b),
            Self::Text(s) if s.eq_ignore_ascii_case("TRUE") => Ok(true),
            Self::Text(s) if s.eq_ignore_ascii_case("FALSE") => Ok(false),
            Self::Text(_) => Err(CellError::Value),
            Self::Error(e) => Err(*e),
            Self::Array(a) => a.get(0, 0).to_bool(),
            Self::Picture(_) | Self::Lambda(_) => Err(CellError::Value),
        }
    }

    /// The first value of an array, or the value itself.
    fn first(self) -> Self {
        match self {
            Self::Array(a) => a.get(0, 0).clone(),
            v => v,
        }
    }
}

/// Evaluates a formula to the value its cell displays. A blank result shows
/// as `0`, like a reference to an empty cell.
/// Unqualified references read from `sheet`, the formula's own sheet.
pub fn evaluate(expr: &Expr, cells: &dyn CellSource, sheet: SheetId) -> CellValue {
    evaluated(|| Eval::new(cells, sheet, None).run(expr)).value
}

/// Gives a formula that is evaluated by itself room of its own, and one
/// evaluated inside another that one's.
fn evaluated(work: impl Fn() -> Evaluation + Sync) -> Evaluation {
    alone(Room::default(), work).0
}

/// The cells a definition on `sheet` stands for, area by area: those it
/// names, or those a reference it works out covers, as with OFFSET. `None`
/// for one that gives a value or an error.
pub(crate) fn evaluate_areas(
    expr: &Expr,
    cells: &dyn CellSource,
    sheet: SheetId,
) -> Option<Vec<(SheetId, CellRange)>> {
    let work = || {
        let eval = Eval::new(cells, sheet, Some(CellRef::new(0, 0)));
        let found = eval.arg(expr);
        eval.areas(found).ok()
    };
    alone(Room::default(), work).0
}

/// Evaluates the formula in cell `at` of `sheet`: ROW() and COLUMN()
/// without arguments, and relative R1C1 text in INDIRECT, refer to it.
pub fn evaluate_cell(
    expr: &Expr,
    cells: &dyn CellSource,
    sheet: SheetId,
    at: CellRef,
) -> Evaluation {
    evaluated(|| Eval::new(cells, sheet, Some(at)).run(expr))
}

/// Evaluates the copy in cell `at` of `sheet` of a shared formula,
/// `(rows, cols)` from the formula the tree was made from, from that tree:
/// what [`evaluate_cell`] gives for the copy's own tree, without making it.
pub fn evaluate_copy(
    tree: &super::SharedTree,
    (rows, cols): (i64, i64),
    cells: &dyn CellSource,
    sheet: SheetId,
    at: CellRef,
) -> Evaluation {
    evaluated(|| {
        let mut eval = Eval::new(cells, sheet, Some(at));
        if (rows, cols) != (0, 0) {
            eval.moved = Some(tree.moved(rows, cols));
        }
        eval.run(tree.expr())
    })
}

/// An argument [`call_function`] gives a function.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Given<'a> {
    Number(f64),
    Truth(bool),
    Text(&'a str),
    /// Columns of numbers side by side, all as long.
    Columns(&'a [Vec<f64>]),
}

/// What the built-in function `name` gives for `args`, row by row: how the
/// tools that write results as values use the functions a formula has.
pub(crate) fn call_function(
    name: &str,
    args: &[Given],
) -> std::result::Result<Vec<Vec<CellValue>>, CellError> {
    /// No argument refers to a cell.
    struct NoCells;
    impl CellSource for NoCells {
        fn value(&self, _: SheetId, _: CellRef) -> Option<&CellValue> {
            None
        }
        fn for_each_cell(&self, _: SheetId, _: CellRange, _: &mut dyn FnMut(CellRef, &CellValue)) {}
    }
    let args: Vec<Arg> = args
        .iter()
        .map(|given| {
            Ok(Arg::Value(match given {
                Given::Number(n) => Value::Number(*n),
                Given::Truth(b) => Value::Bool(*b),
                Given::Text(t) => Value::Text((*t).into()),
                Given::Columns(columns) => {
                    let rows = columns.first().map_or(0, Vec::len);
                    if rows == 0 {
                        return Ok(Arg::Value(Value::Blank));
                    }
                    // Kept an array when it is one number: a function
                    // counts a number in a cell as it does others.
                    Value::Array(Rc::new(Array::build(
                        rows as u32,
                        columns.len() as u32,
                        |r, c| Value::Number(columns[c as usize][r as usize]),
                    )?))
                }
            }))
        })
        .collect::<Result<_>>()?;
    let value = Eval::new(&NoCells, SheetId(0), None).apply(name, &args)?;
    Ok(match value {
        Value::Array(a) => (0..a.rows())
            .map(|r| {
                (0..a.cols())
                    .map(|c| to_cell_value(a.get(r, c).clone()))
                    .collect()
            })
            .collect(),
        value => vec![vec![to_cell_value(value.check()?)]],
    })
}

fn to_cell_value(value: Value) -> CellValue {
    match value {
        Value::Blank => CellValue::Number(0.),
        Value::Number(n) => CellValue::number(n),
        Value::Text(s) => CellValue::Text(s),
        Value::Bool(b) => CellValue::Bool(b),
        Value::Error(e) => CellValue::Error(e),
        Value::Picture(p) => CellValue::Picture(p),
        v @ Value::Array(_) => to_cell_value(v.first()),
        // A function is not a value a cell can show.
        Value::Lambda(_) => CellValue::Error(CellError::Calc),
    }
}

/// A function argument: references stay unevaluated so functions such as
/// SUM can skip text in cells while still rejecting text literals.
#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Value(Value),
    Range(SheetId, CellRange),
    /// A reference to several areas at once, from `(A1:B2,D4)` or
    /// `Sheet1:Sheet3!A1`; only some functions take one.
    Union(Vec<(SheetId, CellRange)>),
}

struct Eval<'a> {
    cells: &'a dyn CellSource,
    /// The formula's own sheet, for unqualified references; switched
    /// while a name qualified with another sheet is evaluated.
    sheet: Cell<SheetId>,
    /// The formula's own cell, when it is in one.
    origin: Option<CellRef>,
    /// How many defined names are being evaluated inside one another.
    depth: Cell<u16>,
    /// What the names met so far stand for here, by the sheet they are
    /// read on and in lower case: a name that uses another twice would
    /// else be worked out twice as often as that one, and so on.
    known: RefCell<HashMap<(SheetId, String), Known>>,
    /// Whether a random number was drawn. A name that draws one is worked
    /// out at every use, as in Excel: with `r` for `RAND()`, `r-r` is
    /// not 0.
    drawn: Cell<bool>,
    /// Whether a name was met while it was being worked out, so that what
    /// was found on the way rests on where the circle was entered.
    looped: Cell<bool>,
    /// The last regular expression used, which a column of texts shares.
    regex: RefCell<Option<regex::Compiled>>,
    volatile: Cell<bool>,
    /// See [`Evaluation::declined`].
    declined: Cell<bool>,
    /// Whether any value so far was an array.
    arrays: Cell<bool>,
    /// References resolved at run time, by OFFSET, INDIRECT and `A1#`.
    reads: RefCell<Vec<(SheetId, CellRange)>>,
    /// Names bound by the LET calls and LAMBDA calls being evaluated,
    /// innermost last.
    locals: RefCell<Vec<Local>>,
    /// How many LAMBDA calls are in progress inside one another.
    lambda_depth: Cell<u32>,
    /// For a copy evaluated from a shared tree, where the tree's
    /// references point in the copy.
    moved: Option<super::shared::Moved<'a>>,
}

/// A defined name met while evaluating.
enum Known {
    /// It is being worked out.
    Working,
    /// What it stands for.
    As(Arg),
}

/// A name bound by LET or by a LAMBDA call.
#[derive(Debug, Clone, PartialEq)]
struct Local {
    name: String,
    arg: Arg,
    /// Whether the LAMBDA parameter was left out by the caller.
    omitted: bool,
}

thread_local! {
    /// The date system of the book whose formula is being evaluated here,
    /// for what reads a value without the evaluation at hand: a date in
    /// text is a serial of the book's.
    static DATES: Cell<DateSystem> = const { Cell::new(DateSystem::From1900) };
}

impl<'a> Eval<'a> {
    fn new(cells: &'a dyn CellSource, sheet: SheetId, origin: Option<CellRef>) -> Self {
        DATES.set(cells.date_system());
        Self {
            cells,
            sheet: Cell::new(sheet),
            origin,
            depth: Cell::new(0),
            known: RefCell::default(),
            drawn: Cell::new(false),
            looped: Cell::new(false),
            regex: RefCell::default(),
            volatile: Cell::new(false),
            declined: Cell::new(false),
            arrays: Cell::new(false),
            reads: RefCell::new(Vec::new()),
            locals: RefCell::new(Vec::new()),
            lambda_depth: Cell::new(0),
            moved: None,
        }
    }

    /// Where the cell `at` of the reference `node` points: for a copy
    /// evaluated from a shared tree, where the copy's reference does.
    fn placed(&self, node: &Expr, at: CellRef) -> Result<CellRef> {
        match &self.moved {
            None => Ok(at),
            Some(moved) => moved.cell(node, at),
        }
    }

    /// [`Eval::placed`] for the range `r` of the reference `node`.
    fn placed_range(&self, node: &Expr, r: CellRange) -> Result<CellRange> {
        match &self.moved {
            None => Ok(r),
            Some(moved) => moved.range(node, r),
        }
    }

    fn run(self, expr: &Expr) -> Evaluation {
        let result = match expr {
            // A result within rounding of zero from a final addition or
            // subtraction is zero, as `0.5-0.4-0.1` is in Excel.
            Expr::Binary(op @ (BinaryOp::Add | BinaryOp::Sub), l, r) => {
                let (l, r) = (self.value(l), self.value(r));
                let v = zip(&[&l, &r], |v| self.binary(*op, &v[0], &v[1]).into());
                match (&v, &l, &r) {
                    (Value::Number(n), Value::Number(a), Value::Number(b))
                        if n.abs() < (a.abs() + b.abs()) * 2f64.powi(-50) =>
                    {
                        Value::Number(0.)
                    }
                    _ => {
                        if matches!(v, Value::Array(_)) {
                            self.arrays.set(true);
                        }
                        v
                    }
                }
            }
            _ => self.value(expr),
        };
        // Whatever was made of it on the way, as with IFERROR.
        let unfinished = is_out();
        let result = match unfinished {
            true => Value::Error(CellError::Num),
            false => result,
        };
        let spill = match &result {
            Value::Array(a) => Some(Spilled {
                rows: a.rows(),
                cols: a.cols(),
                values: array::cell_values(a),
            }),
            _ => None,
        };
        let mut reads = self.reads.into_inner();
        reads.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
        reads.dedup();
        Evaluation {
            value: to_cell_value(result),
            spill,
            arrays: self.arrays.get(),
            volatile: self.volatile.get(),
            declined: self.declined.get(),
            unfinished,
            reads,
        }
    }
}

impl Eval<'_> {
    /// A serial in the book's date system as a 1900 serial, which the date
    /// arithmetic works in. One below zero is no date in either, whatever
    /// day it would be.
    fn to_1900(&self, serial: f64) -> f64 {
        if serial < 0. {
            return serial;
        }
        self.cells.date_system().to_1900(serial)
    }

    /// A 1900 serial as a serial in the book's date system.
    fn to_book_serial(&self, serial: f64) -> f64 {
        self.cells.date_system().from_1900(serial)
    }

    /// What a LET call bound `name` to, if one did.
    fn local(&self, name: &str) -> Option<Arg> {
        let locals = self.locals.borrow();
        let at = locals
            .iter()
            .rposition(|l| l.name.eq_ignore_ascii_case(name));
        let passed = locals.len() - at.unwrap_or(0);
        let found = at.map(|i| &locals[i].arg);
        let text = match found {
            Some(Arg::Value(Value::Text(t))) => t.len(),
            Some(Arg::Union(areas)) => 16 * areas.len(),
            _ => 0,
        };
        spend((passed / 4 + text / 16) as u64);
        found.cloned()
    }

    /// Whether `name` is a LAMBDA parameter the caller left out.
    fn local_omitted(&self, name: &str) -> bool {
        self.locals
            .borrow()
            .iter()
            .rev()
            .find(|l| l.name.eq_ignore_ascii_case(name))
            .is_some_and(|l| l.omitted)
    }

    /// A name that is neither local nor defined: a built-in function
    /// passed by name, `MAP(A1:A3, SQRT)`, or else `#NAME?`.
    fn unbound_name(&self, name: &str) -> Arg {
        match self.named(name) {
            Arg::Value(Value::Error(CellError::Name)) => {}
            found => return found,
        }
        let upper = name.to_ascii_uppercase();
        if functions::is_function(&upper)
            && !matches!(upper.as_str(), "TRUE" | "FALSE")
            && self
                .cells
                .name(self.sheet.get(), name, self.origin)
                .is_none()
        {
            return Arg::Value(Value::Lambda(Rc::new(Lambda::builtin(upper))));
        }
        Arg::Value(Value::Error(CellError::Name))
    }

    /// What the defined name `name` stands for. Unqualified references in
    /// it read from the formula's own sheet. A name that does not exist
    /// gives `#NAME?`, and one that refers to itself `#CIRC!`.
    fn named(&self, name: &str) -> Arg {
        let error = |e| Arg::Value(Value::Error(e));
        let key = (self.sheet.get(), name.to_lowercase());
        match self.known.borrow().get(&key) {
            Some(Known::As(found)) => {
                match found {
                    Arg::Union(areas) => spend(16 * areas.len() as u64),
                    Arg::Value(Value::Text(t)) => spend(t.len() as u64 / 16),
                    _ => true,
                };
                return found.clone();
            }
            Some(Known::Working) => {
                self.looped.set(true);
                return error(CellError::Circular);
            }
            None => {}
        }
        let Some(definition) = self.cells.name(self.sheet.get(), name, self.origin) else {
            return error(CellError::Name);
        };
        let depth = self.depth.get();
        if depth >= MAX_NAME_DEPTH {
            // Met less deep it is something else, so none of the names
            // on the way here may be kept.
            self.looped.set(true);
            return error(CellError::Num);
        }
        spend(256);
        self.depth.set(depth + 1);
        self.known.borrow_mut().insert(key.clone(), Known::Working);
        let (drawn, looped) = (self.drawn.replace(false), self.looped.replace(false));
        // A definition sees no LET or LAMBDA locals of the formula using it.
        let locals = self.locals.replace(Vec::new());
        let out = self.arg(&definition);
        self.locals.replace(locals);
        self.depth.set(depth);
        if self.drawn.get() || self.looped.get() {
            self.known.borrow_mut().remove(&key);
        } else {
            let found = Known::As(out.clone());
            self.known.borrow_mut().insert(key, found);
        }
        self.drawn.set(drawn || self.drawn.get());
        self.looped.set(looped || self.looped.get());
        out
    }

    /// Runs `f` with `sheet` as the formula's own sheet, for a name
    /// qualified with a sheet: `Sheet2!Total` reads from Sheet2.
    fn on_sheet<T>(&self, sheet: SheetId, f: impl FnOnce(&Self) -> T) -> T {
        let own = self.sheet.replace(sheet);
        let out = f(self);
        self.sheet.set(own);
        out
    }

    /// The value of an expression; an array for one that computes several,
    /// such as a multi-cell range.
    fn value(&self, expr: &Expr) -> Value {
        if !meter::part() {
            return Value::Error(CellError::Num);
        }
        let v = match expr {
            Expr::Number(n) => Value::Number(*n),
            Expr::Text(s) => Value::Text(s.clone()),
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Error(e) => Value::Error(*e),
            Expr::Empty => Value::Blank,
            Expr::Ref(at) => match self.placed(expr, *at) {
                Ok(at) => self.cells.value(self.sheet.get(), at).into(),
                Err(e) => Value::Error(e),
            },
            Expr::Range(r) => match self.placed_range(expr, *r) {
                Ok(r) => self.range_value(self.sheet.get(), r),
                Err(e) => Value::Error(e),
            },
            Expr::SheetRef(sheet, r) => match self.placed_range(expr, *r) {
                Ok(r) => self.range_value(*sheet, r),
                Err(e) => Value::Error(e),
            },
            Expr::Spill(sheet, at) => match self
                .placed(expr, *at)
                .and_then(|at| self.spill_ref(*sheet, at))
            {
                Ok((sheet, r)) => self.range_value(sheet, r),
                Err(e) => Value::Error(e),
            },
            Expr::SheetSpan(..) | Expr::Union(_) | Expr::Intersect(..) | Expr::RangeOf(..) => {
                self.deref(self.arg(expr))
            }
            Expr::SheetName(sheet, name) => {
                self.on_sheet(*sheet, |this| this.deref(this.named(name)))
            }
            Expr::Array(rows) => {
                let cols = rows[0].len() as u32;
                let items: Vec<Value> = rows.iter().flatten().map(|e| self.value(e)).collect();
                Array::new(rows.len() as u32, cols, items).into_value()
            }
            Expr::Name(name) => match self.local(name) {
                Some(arg) => self.deref(arg),
                None => self.deref(self.unbound_name(name)),
            },
            Expr::Apply(callee, args) => self.deref(self.apply_expr(callee, args)),
            Expr::Optional(_) => Value::Error(CellError::Value),
            Expr::External(e) => match self.placed_range(expr, e.range) {
                Ok(range) => self.external(&e.book, &e.sheet, range),
                Err(e) => Value::Error(e),
            },
            Expr::ExternalName(n) => match self.cells.external_name(&n.book, &n.name) {
                Some(ExternalTarget::Cells(sheet, range)) => self.external(&n.book, &sheet, range),
                Some(ExternalTarget::Value(v)) => Value::from(Some(&v)),
                None => Value::Error(CellError::Ref),
            },
            Expr::Structured(_) => self.deref(self.arg(expr)),
            Expr::Unary(op, e) => {
                let op = *op;
                zip(&[&self.value(e)], |v| self.unary(op, &v[0]).into())
            }
            Expr::Binary(op, l, r) => {
                let op = *op;
                let (l, r) = (self.value(l), self.value(r));
                zip(&[&l, &r], |v| self.binary(op, &v[0], &v[1]).into())
            }
            Expr::Call(name, args) => self.call(name, args).into(),
        };
        match &v {
            Value::Array(_) => self.arrays.set(true),
            Value::Text(t) => {
                spend(t.len() as u64 / 16);
            }
            _ => {}
        }
        v
    }

    /// The cached values of another workbook's cells: one value, or an
    /// array for a range; `#REF!` when no such book or sheet is known.
    fn external(&self, book: &str, sheet: &str, range: CellRange) -> Value {
        let Some(sheet) = self.cells.external_sheet(book, sheet) else {
            return Value::Error(CellError::Ref);
        };
        if range.is_single() {
            return Value::from(sheet.cells.get(&range.start));
        }
        self.external_array(sheet, range)
            .map_or_else(Value::Error, Array::into_value)
    }

    /// An argument of a function that takes any number of values. Cells of
    /// another workbook are read there as cells are: what one of them
    /// holds is not converted, and the empty ones are not there.
    fn listed(&self, name: &str, expr: &Expr) -> Arg {
        let arg = self.arg(expr);
        if !matches!(expr, Expr::External(_) | Expr::ExternalName(_)) {
            return arg;
        }
        let values: Vec<Value> = match &arg {
            Arg::Value(Value::Array(a)) => a
                .values()
                .iter()
                .filter(|v| !matches!(v, Value::Blank))
                .cloned()
                .collect(),
            Arg::Value(Value::Blank) => Vec::new(),
            Arg::Value(Value::Error(_)) | Arg::Range(..) | Arg::Union(_) => return arg,
            Arg::Value(v) => vec![v.clone()],
        };
        let values = match values.is_empty() {
            true if name == "COUNTA" => return Arg::Value(Value::Blank),
            // An empty value in an array is passed over by the others.
            true => vec![Value::Blank],
            false => values,
        };
        Arg::Value(Value::Array(Rc::new(Array::new(
            1,
            values.len() as u32,
            values,
        ))))
    }

    /// The values of a range: one value for a single cell, else an array.
    fn range_value(&self, sheet: SheetId, r: CellRange) -> Value {
        if r.is_single() {
            return self.cells.value(sheet, r.start).into();
        }
        self.range_array(sheet, r)
            .map_or_else(Value::Error, Array::into_value)
    }

    /// The cells `at#` stands for: the array the formula in `at` spills.
    fn spill_ref(&self, sheet: Option<SheetId>, at: CellRef) -> Result<(SheetId, CellRange)> {
        let sheet = sheet.unwrap_or(self.sheet.get());
        match self.cells.spill_range(sheet, at) {
            Some(range) => {
                self.note_read(sheet, range);
                Ok((sheet, range))
            }
            None => match self.cells.value(sheet, at) {
                Some(CellValue::Error(e)) => Err(*e),
                _ => Err(CellError::Ref),
            },
        }
    }

    /// Notes a reference worked out at run time, which the recalculation
    /// needs to know the formula reads.
    fn note_read(&self, sheet: SheetId, range: CellRange) {
        let mut reads = self.reads.borrow_mut();
        reads.push((sheet, range));
        if reads.len() > 2 * MOST_READS {
            let last = reads.pop();
            reads.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
            reads.dedup();
            // Too many to keep: the formula has had its room.
            if reads.len() > MOST_READS {
                spend(u64::MAX);
                reads.clear();
            }
            reads.extend(last);
        }
    }

    fn unary(&self, op: UnaryOp, v: &Value) -> Result<Value> {
        // A plus before a value changes nothing, not even text: `=+A1`.
        if op == UnaryOp::Plus {
            return v.clone().check();
        }
        let n = v.to_number()?;
        Ok(match op {
            UnaryOp::Neg => Value::number(-n),
            UnaryOp::Plus => unreachable!("answered above"),
            UnaryOp::Percent => Value::number(n / 100.),
        })
    }

    fn binary(&self, op: BinaryOp, l: &Value, r: &Value) -> Result<Value> {
        let (l, r) = (l.clone().check()?, r.clone().check()?);
        let arith = |f: fn(f64, f64) -> Result<f64>| -> Result<Value> {
            Ok(Value::number(f(l.to_number()?, r.to_number()?)?))
        };
        let cmp = |pred: fn(Ordering) -> bool| Ok(Value::Bool(pred(compare(&l, &r))));
        // A picture equals the same one, and comes before and after nothing.
        let ordered = matches!(
            op,
            BinaryOp::Lt | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Ge
        );
        if ordered && (matches!(l, Value::Picture(_)) || matches!(r, Value::Picture(_))) {
            return Err(CellError::Value);
        }
        match op {
            BinaryOp::Add => arith(|a, b| Ok(a + b)),
            BinaryOp::Sub => arith(|a, b| Ok(a - b)),
            BinaryOp::Mul => arith(|a, b| Ok(a * b)),
            BinaryOp::Div => arith(|a, b| {
                if b == 0. {
                    Err(CellError::Div0)
                } else {
                    Ok(a / b)
                }
            }),
            BinaryOp::Pow => arith(power),
            // Excel cuts what is joined with `&` where a cell's text ends,
            // where its functions give an error.
            BinaryOp::Concat => {
                let mut text = l.to_text()? + &r.to_text()?;
                if text.len() > MAX_TEXT
                    && let Some((end, _)) = text.char_indices().nth(MAX_TEXT)
                {
                    text.truncate(end);
                }
                Ok(Value::Text(text))
            }
            BinaryOp::Eq => cmp(Ordering::is_eq),
            BinaryOp::Ne => cmp(Ordering::is_ne),
            BinaryOp::Lt => cmp(Ordering::is_lt),
            BinaryOp::Gt => cmp(Ordering::is_gt),
            BinaryOp::Le => cmp(Ordering::is_le),
            BinaryOp::Ge => cmp(Ordering::is_ge),
        }
    }

    /// Evaluates a function argument, keeping references as references:
    /// written ones, names standing for them, and the references OFFSET,
    /// INDIRECT, INDEX, CHOOSE and IF return.
    fn arg(&self, expr: &Expr) -> Arg {
        if !meter::part() {
            return Arg::Value(Value::Error(CellError::Num));
        }
        match expr {
            Expr::Ref(at) => match self.placed(expr, *at) {
                Ok(at) => Arg::Range(self.sheet.get(), CellRange::single(at)),
                Err(e) => Arg::Value(Value::Error(e)),
            },
            Expr::Range(r) => match self.placed_range(expr, *r) {
                Ok(r) => Arg::Range(self.sheet.get(), r),
                Err(e) => Arg::Value(Value::Error(e)),
            },
            Expr::SheetRef(sheet, r) => match self.placed_range(expr, *r) {
                Ok(r) => Arg::Range(*sheet, r),
                Err(e) => Arg::Value(Value::Error(e)),
            },
            Expr::SheetSpan(first, last, r) => {
                let r = match self.placed_range(expr, *r) {
                    Ok(r) => r,
                    Err(e) => return Arg::Value(Value::Error(e)),
                };
                let sheets = self.cells.sheets_between(*first, *last);
                match sheets[..] {
                    [sheet] => Arg::Range(sheet, r),
                    _ => Arg::Union(sheets.into_iter().map(|s| (s, r)).collect()),
                }
            }
            Expr::Spill(sheet, at) => match self
                .placed(expr, *at)
                .and_then(|at| self.spill_ref(*sheet, at))
            {
                Ok((sheet, r)) => Arg::Range(sheet, r),
                Err(e) => Arg::Value(Value::Error(e)),
            },
            Expr::Name(name) => match self.local(name) {
                Some(arg) => arg,
                None => self.unbound_name(name),
            },
            Expr::SheetName(sheet, name) => self.on_sheet(*sheet, |this| this.named(name)),
            Expr::Apply(callee, args) => self.apply_expr(callee, args),
            Expr::Structured(sref) => {
                match self.cells.table_range(sref, self.sheet.get(), self.origin) {
                    Ok((sheet, range)) => Arg::Range(sheet, range),
                    Err(e) => Arg::Value(Value::Error(e)),
                }
            }
            Expr::Union(parts) => {
                let mut areas = Vec::with_capacity(parts.len());
                for part in parts {
                    match self.arg(part) {
                        Arg::Range(sheet, r) => areas.push((sheet, r)),
                        Arg::Union(more) if areas.len() + more.len() > MOST_AREAS => {
                            return Arg::Value(Value::Error(CellError::Value));
                        }
                        Arg::Union(more) => areas.extend(more),
                        Arg::Value(Value::Error(e)) => return Arg::Value(Value::Error(e)),
                        Arg::Value(_) => return Arg::Value(Value::Error(CellError::Value)),
                    }
                }
                // Areas of several sheets are no reference to Excel.
                if areas.windows(2).any(|w| w[0].0 != w[1].0) {
                    return Arg::Value(Value::Error(CellError::Value));
                }
                Arg::Union(areas)
            }
            Expr::Intersect(l, r) => self.intersect(self.arg(l), self.arg(r)),
            Expr::RangeOf(l, r) => self.range_of(self.arg(l), self.arg(r)),
            Expr::Call(name, args) => match name.as_str() {
                "OFFSET" | "INDIRECT" | "INDEX" | "ANCHORARRAY" | "TRIMRANGE" => self
                    .reference_call(name, args)
                    .unwrap_or_else(|e| Arg::Value(Value::Error(e))),
                "LET" => self
                    .let_call(args)
                    .unwrap_or_else(|e| Arg::Value(Value::Error(e))),
                "IFS" | "SWITCH" => {
                    let choice = if name == "IFS" {
                        self.ifs_choice(args)
                    } else {
                        self.switch_choice(args)
                    };
                    choice.map_or_else(|e| Arg::Value(Value::Error(e)), |e| self.arg(e))
                }
                // An array condition or index chooses value by value, giving
                // an array rather than a reference.
                "IF" => match self.value(&args[0]) {
                    cond @ Value::Array(_) => Arg::Value(self.if_each(&cond, args)),
                    cond => match cond.to_bool() {
                        Ok(true) => self.arg(&args[1]),
                        Ok(false) => args
                            .get(2)
                            .map_or(Arg::Value(Value::Bool(false)), |e| self.arg(e)),
                        Err(e) => Arg::Value(Value::Error(e)),
                    },
                },
                "CHOOSE" => match self.value(&args[0]) {
                    index @ Value::Array(_) => Arg::Value(self.choose_each(&index, args)),
                    index => match self.choice(&index, args) {
                        Ok(e) => self.arg(e),
                        Err(e) => Arg::Value(Value::Error(e)),
                    },
                },
                "SINGLE" => self
                    .single(&args[0])
                    .unwrap_or_else(|e| Arg::Value(Value::Error(e))),
                "XLOOKUP" | "TAKE" | "DROP" | "REDUCE" => {
                    let args: Vec<Arg> = args.iter().map(|a| self.arg(a)).collect();
                    let result = if (0..args.len()).any(|i| lifts(name, i) && is_many(&args[i])) {
                        self.invoke(name, &args).map(Arg::Value)
                    } else {
                        self.returned(name, &args)
                    };
                    result.unwrap_or_else(|e| Arg::Value(Value::Error(e)))
                }
                // A call of a name or parameter holding a LAMBDA, which may
                // return a reference.
                _ if !functions::is_function(name) => self.call_name(name, args),
                _ => Arg::Value(self.value(expr)),
            },
            e => Arg::Value(self.value(e)),
        }
    }

    /// The value of an argument that may be a reference; an array for a
    /// multi-cell range. A reference to several areas has no one value.
    fn deref(&self, arg: Arg) -> Value {
        match arg {
            Arg::Value(v) => v,
            Arg::Range(sheet, r) => self.range_value(sheet, r),
            Arg::Union(_) => Value::Error(CellError::Value),
        }
    }

    /// The areas a reference argument covers; a value is `#VALUE!`.
    fn areas(&self, arg: Arg) -> Result<Vec<(SheetId, CellRange)>> {
        match arg {
            Arg::Range(sheet, r) => Ok(vec![(sheet, r)]),
            Arg::Union(areas) => Ok(areas),
            Arg::Value(Value::Error(e)) => Err(e),
            Arg::Value(_) => Err(CellError::Value),
        }
    }

    /// The cells two references share: `A1:B5 B3:C9` is `B3:B5`, and
    /// `#NULL!` when there are none.
    fn intersect(&self, l: Arg, r: Arg) -> Arg {
        let (l, r) = match (self.areas(l), self.areas(r)) {
            (Ok(l), Ok(r)) => (l, r),
            (Err(e), _) | (_, Err(e)) => return Arg::Value(Value::Error(e)),
        };
        if l.len().saturating_mul(r.len()) > MOST_AREAS {
            return Arg::Value(Value::Error(CellError::Value));
        }
        let mut shared: Vec<(SheetId, CellRange)> = l
            .iter()
            .flat_map(|(sheet, a)| {
                r.iter()
                    .filter(move |(other, _)| other == sheet)
                    .filter_map(move |(_, b)| a.intersection(b).map(|r| (*sheet, r)))
            })
            .collect();
        match shared.len() {
            0 => Arg::Value(Value::Error(CellError::Null)),
            1 => {
                let (sheet, r) = shared.remove(0);
                Arg::Range(sheet, r)
            }
            _ => Arg::Union(shared),
        }
    }

    /// The cells from one reference to another on the same sheet, as in
    /// `A1:INDEX(B1:B9, 3)`: the smallest range that holds every area of
    /// both. It may hold cells neither side does, which the recalculation
    /// needs to know the formula reads.
    fn range_of(&self, l: Arg, r: Arg) -> Arg {
        let (l, r) = match (self.areas(l), self.areas(r)) {
            (Ok(l), Ok(r)) => (l, r),
            (Err(e), _) | (_, Err(e)) => return Arg::Value(Value::Error(e)),
        };
        let mut areas = l.into_iter().chain(r);
        let Some((sheet, first)) = areas.next() else {
            return Arg::Value(Value::Error(CellError::Value));
        };
        let whole = areas.try_fold(first, |whole, (on, area)| {
            (on == sheet).then(|| whole.union(&area))
        });
        match whole {
            Some(whole) => self.resolved(sheet, whole),
            None => Arg::Value(Value::Error(CellError::Value)),
        }
    }

    /// An optional numeric argument, `default` when left out or empty.
    fn opt_number(&self, args: &[Arg], i: usize, default: f64) -> Result<f64> {
        match args.get(i) {
            Some(Arg::Value(Value::Blank)) | None => Ok(default),
            Some(a) => self.arg_scalar(a).to_number(),
        }
    }

    /// A single value from an argument; multi-cell ranges are `#VALUE!`.
    fn arg_scalar(&self, arg: &Arg) -> Value {
        match arg {
            Arg::Value(v) => v.clone(),
            Arg::Range(sheet, r) if r.is_single() => self.cells.value(*sheet, r.start).into(),
            Arg::Range(..) | Arg::Union(_) => Value::Error(CellError::Value),
        }
    }

    /// Feeds every number in `args` to `f`, the way SUM and friends see them:
    /// numbers inside ranges count and other range contents are skipped, while
    /// literal arguments are coerced and fail on text that is not a number.
    /// Arrays count like ranges.
    fn numbers(&self, args: &[Arg], mut f: impl FnMut(f64)) -> Result<()> {
        for arg in args {
            match arg {
                Arg::Value(Value::Array(a)) => {
                    for v in a.values() {
                        match v {
                            Value::Number(n) => f(*n),
                            Value::Error(e) => return Err(*e),
                            _ => {}
                        }
                    }
                }
                Arg::Value(v) => f(v.to_number()?),
                Arg::Range(sheet, r) => self.range_numbers(*sheet, *r, &mut f)?,
                Arg::Union(areas) => {
                    for (sheet, r) in areas {
                        self.range_numbers(*sheet, *r, &mut f)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Feeds the numbers in a range to `f`, stopping at the first error.
    fn range_numbers(&self, sheet: SheetId, r: CellRange, f: &mut impl FnMut(f64)) -> Result<()> {
        let mut error = None;
        self.cells.for_each_in(sheet, r, &mut |v| match v {
            CellValue::Number(n) => f(*n),
            CellValue::Error(e) => {
                error.get_or_insert(*e);
            }
            CellValue::Picture(_) => {
                error.get_or_insert(CellError::Value);
            }
            CellValue::Text(_) | CellValue::Bool(_) => {}
        });
        match error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// The areas of a union as range arguments, so functions that take a
    /// list of ranges can treat a union as several.
    fn split_union(args: &[Arg]) -> Vec<Arg> {
        args.iter()
            .flat_map(|arg| match arg {
                Arg::Union(areas) => areas.iter().map(|(s, r)| Arg::Range(*s, *r)).collect(),
                arg => vec![arg.clone()],
            })
            .collect()
    }

    /// IF with an array condition: each value picks from the branches,
    /// which are both evaluated.
    fn if_each(&self, cond: &Value, args: &[Expr]) -> Value {
        let yes = self.value(&args[1]);
        let no = args.get(2).map_or(Value::Bool(false), |e| self.value(e));
        zip(&[cond, &yes, &no], |v| match v[0].to_bool() {
            Ok(true) => v[1].clone(),
            Ok(false) => v[2].clone(),
            Err(e) => Value::Error(e),
        })
    }

    /// CHOOSE with an array of indexes: each picks from the choices.
    fn choose_each(&self, index: &Value, args: &[Expr]) -> Value {
        let choices: Vec<Value> = args[1..].iter().map(|e| self.value(e)).collect();
        let mut all: Vec<&Value> = vec![index];
        all.extend(&choices);
        zip(&all, |v| match v[0].to_number() {
            Ok(i) if i >= 1. && i < v.len() as f64 => v[i.trunc() as usize].clone(),
            Ok(_) => Value::Error(CellError::Value),
            Err(e) => Value::Error(e),
        })
    }

    /// The value IFS picks: that of the first condition to hold.
    fn ifs_choice<'e>(&self, args: &'e [Expr]) -> Result<&'e Expr> {
        let (pairs, []) = args.as_chunks::<2>() else {
            return Err(CellError::Value);
        };
        for (i, [condition, value]) in pairs.iter().enumerate() {
            if self.value(condition).to_bool()? {
                // Excel works out every condition, which shows only in
                // what a formula waits for.
                if self.cells.watch().is_some() {
                    for [condition, _] in &pairs[i + 1..] {
                        self.value(condition);
                    }
                }
                return Ok(value);
            }
        }
        Err(CellError::NA)
    }

    /// The result SWITCH picks: that of the first value its subject is, or
    /// the one for none.
    fn switch_choice<'e>(&self, args: &'e [Expr]) -> Result<&'e Expr> {
        let subject = self.value(&args[0]).check()?;
        let (cases, default) = args[1..].as_chunks::<2>();
        for [value, result] in cases {
            let value = self.value(value).check()?;
            if compare(&subject, &value).is_eq() {
                return Ok(result);
            }
        }
        default.first().ok_or(CellError::NA)
    }

    /// LET(name1, value1, ..., calculation): each value may use the names
    /// before it, the calculation all of them. A calculation that is a
    /// reference stays one.
    fn let_call(&self, args: &[Expr]) -> Result<Arg> {
        if args.len().is_multiple_of(2) {
            return Err(CellError::Value);
        }
        let depth = self.locals.borrow().len();
        let mut bound = Ok(());
        for pair in args[..args.len() - 1].chunks(2) {
            let Expr::Name(name) = &pair[0] else {
                bound = Err(CellError::Value);
                break;
            };
            let value = self.arg(&pair[1]);
            self.locals.borrow_mut().push(Local {
                name: name.clone(),
                arg: value,
                omitted: false,
            });
        }
        let result = bound.map(|()| self.arg(&args[args.len() - 1]));
        self.locals.borrow_mut().truncate(depth);
        result
    }

    fn call(&self, name: &str, args: &[Expr]) -> Result<Value> {
        // Lazy functions evaluate only the arguments they need.
        match name {
            "IF" => {
                let cond = self.value(&args[0]);
                if let Value::Array(_) = cond {
                    return Ok(self.if_each(&cond, args));
                }
                return Ok(if cond.to_bool()? {
                    self.value(&args[1])
                } else {
                    args.get(2).map_or(Value::Bool(false), |e| self.value(e))
                });
            }
            "IFERROR" | "IFNA" => {
                let caught = |v: &Value| match v {
                    Value::Error(CellError::NA) => true,
                    Value::Error(_) => name == "IFERROR",
                    _ => false,
                };
                let v = self.value(&args[0]);
                if let Value::Array(_) = v {
                    let fallback = self.value(&args[1]);
                    return Ok(zip(&[&v, &fallback], |v| {
                        if caught(&v[0]) { &v[1] } else { &v[0] }.clone()
                    }));
                }
                return Ok(if caught(&v) { self.value(&args[1]) } else { v });
            }
            "IFS" => return Ok(self.value(self.ifs_choice(args)?)),
            "SWITCH" => return Ok(self.value(self.switch_choice(args)?)),
            "CHOOSE" => {
                let index = self.value(&args[0]);
                if let Value::Array(_) = index {
                    return Ok(self.choose_each(&index, args));
                }
                return Ok(self.value(self.choice(&index, args)?));
            }
            "LET" => return Ok(self.deref(self.let_call(args)?)),
            "OFFSET" | "INDIRECT" | "INDEX" | "ANCHORARRAY" | "TRIMRANGE" => {
                return Ok(self.deref(self.reference_call(name, args)?));
            }
            // A function value: its parameters, its body, and the locals in
            // scope where it was written, which the body may use.
            "LAMBDA" => {
                let (params, body) = args.split_at(args.len() - 1);
                let params = params
                    .iter()
                    .map(|p| match p {
                        Expr::Name(n) => Ok(Param {
                            name: n.clone(),
                            optional: false,
                        }),
                        Expr::Optional(n) => Ok(Param {
                            name: n.clone(),
                            optional: true,
                        }),
                        _ => Err(CellError::Value),
                    })
                    .collect::<Result<Vec<Param>>>()?;
                // A copy's LAMBDA keeps the copy's body, not the tree's.
                let body = match &self.moved {
                    Some(moved) => moved.tree(&body[0]),
                    None => body[0].clone(),
                };
                let captured = self.locals.borrow().clone();
                spend(8 * captured.len() as u64);
                let held = captured.iter().map(|l| lambda::nested(&l.arg));
                let nested = 1 + held.max().unwrap_or(0);
                if nested > lambda::MOST_NESTED {
                    return Err(CellError::Num);
                }
                return Ok(Value::Lambda(Rc::new(Lambda {
                    params,
                    body: Some(body),
                    captured,
                    builtin: None,
                    nested,
                })));
            }
            "CELL" => return self.cell_info(args),
            "ISOMITTED" => {
                return Ok(Value::Bool(match &args[0] {
                    Expr::Name(n) => self.local_omitted(n),
                    _ => false,
                }));
            }
            _ if !functions::is_function(name) => {
                return Ok(self.deref(self.call_name(name, args)));
            }
            "ISREF" => {
                return Ok(Value::Bool(matches!(
                    self.arg(&args[0]),
                    Arg::Range(..) | Arg::Union(_)
                )));
            }
            "AREAS" => {
                return Ok(Value::Number(match self.arg(&args[0]) {
                    Arg::Range(..) => 1.,
                    Arg::Union(areas) => areas.len() as f64,
                    Arg::Value(Value::Error(e)) => return Err(e),
                    Arg::Value(_) => return Err(CellError::Value),
                }));
            }
            // Excel's `@`, which files store as SINGLE: the one value of a
            // range in the formula's own row or column, or an array's first.
            "SINGLE" => return Ok(self.deref(self.single(&args[0])?)),
            "ROW" | "COLUMN" if args.is_empty() => {
                let at = self.origin.ok_or(CellError::Value)?;
                let n = if name == "ROW" { at.row } else { at.col };
                return Ok(Value::Number(f64::from(n) + 1.));
            }
            // The sheet of a reference, or named by text; none for its own.
            "SHEET" => {
                let sheet = match args.first() {
                    None => self.sheet.get(),
                    Some(e) => match self.arg(e) {
                        Arg::Range(sheet, _) => sheet,
                        Arg::Union(areas) => areas.first().map(|a| a.0).ok_or(CellError::NA)?,
                        Arg::Value(Value::Error(e)) => return Err(e),
                        Arg::Value(Value::Text(name)) => {
                            self.cells.tab_by_name(&name).ok_or(CellError::NA)?
                        }
                        Arg::Value(_) => return Err(CellError::NA),
                    },
                };
                return Ok(Value::Number(f64::from(
                    self.cells.sheet_index(sheet).ok_or(CellError::NA)?,
                )));
            }
            "SHEETS" => {
                return Ok(Value::Number(f64::from(match args.first() {
                    None => self.cells.sheet_count(),
                    Some(Expr::SheetSpan(a, b, _)) => {
                        self.cells.sheets_between(*a, *b).len() as u32
                    }
                    Some(e) => match self.arg(e) {
                        Arg::Range(..) => 1,
                        Arg::Union(areas) => {
                            let mut sheets: Vec<SheetId> = areas.iter().map(|a| a.0).collect();
                            sheets.sort_unstable();
                            sheets.dedup();
                            sheets.len() as u32
                        }
                        Arg::Value(Value::Error(e)) => return Err(e),
                        Arg::Value(_) => return Err(CellError::NA),
                    },
                })));
            }
            "FORMULATEXT" => {
                let (sheet, r) = match self.arg(&args[0]) {
                    Arg::Range(sheet, r) => (sheet, r),
                    Arg::Union(areas) => areas[0],
                    Arg::Value(Value::Error(e)) => return Err(e),
                    Arg::Value(_) => return Err(CellError::NA),
                };
                let text = self
                    .cells
                    .formula_text(sheet, r.start)
                    .ok_or(CellError::NA)?;
                return Ok(Value::Text(text));
            }
            _ => {}
        }

        let place = matches!(name, "ROW" | "COLUMN" | "ROWS" | "COLUMNS");
        let lists = matches!(
            name,
            "SUM"
                | "SUMSQ"
                | "PRODUCT"
                | "AVERAGE"
                | "MIN"
                | "MAX"
                | "MEDIAN"
                | "COUNT"
                | "COUNTA"
                | "AND"
                | "OR"
                | "XOR"
        );
        let args: Vec<Arg> = args
            .iter()
            .map(|a| {
                if place {
                    self.place_arg(a)
                } else if lists {
                    self.listed(name, a)
                } else {
                    self.arg(a)
                }
            })
            .collect();
        self.invoke(name, &args)
    }

    /// Excel's `@`: the one cell of a range in the formula's own row or
    /// column, or an array's first value.
    fn single(&self, expr: &Expr) -> Result<Arg> {
        Ok(match self.arg(expr) {
            Arg::Value(v) => Arg::Value(v.first()),
            Arg::Union(_) => return Err(CellError::Value),
            Arg::Range(sheet, r) => {
                let at = match self.origin {
                    _ if r.is_single() => r.start,
                    Some(o) if r.cols() == 1 && r.contains_row(o.row) => {
                        CellRef::new(o.row, r.start.col)
                    }
                    Some(o) if r.rows() == 1 && r.contains_col(o.col) => {
                        CellRef::new(r.start.row, o.col)
                    }
                    _ => return Err(CellError::Value),
                };
                Arg::Range(sheet, CellRange::single(at))
            }
        })
    }

    /// The functions that take their arguments worked out and give cells
    /// when they were given cells.
    fn returned(&self, name: &str, args: &[Arg]) -> Result<Arg> {
        match name {
            "XLOOKUP" => self.xlookup(args),
            "REDUCE" => self.reduce(args),
            _ => self.take_or_drop(name, args),
        }
    }

    /// Calls built-in `name` on evaluated arguments. Several values where
    /// the function takes one: it is applied to each.
    fn invoke(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let spread: Vec<usize> = (0..args.len())
            .filter(|&i| lifts(name, i) && is_many(&args[i]))
            .collect();
        if !spread.is_empty() {
            return Ok(self.lift(name, args, &spread));
        }
        self.apply(name, args)
    }

    /// Calls `name` once for each position of the arrays and ranges at
    /// `spread`, with that position's values, making an array of the results.
    fn lift(&self, name: &str, args: &[Arg], spread: &[usize]) -> Value {
        let values: Vec<Value> = spread
            .iter()
            .map(|&i| self.deref(args[i].clone()))
            .collect();
        let refs: Vec<&Value> = values.iter().collect();
        let mut each: Vec<Arg> = args.to_vec();
        zip(&refs, |cell| {
            for (&i, v) in spread.iter().zip(cell) {
                each[i] = Arg::Value(v.clone());
            }
            Value::from(self.apply(name, &each)).first()
        })
    }

    /// Applies a function to evaluated arguments.
    fn apply(&self, name: &str, args: &[Arg]) -> Result<Value> {
        // What is read of cells is counted there, and what lookups read of
        // arrays by them.
        let given: usize = args
            .iter()
            .map(|arg| match arg {
                Arg::Value(Value::Array(a)) if !looks_up(name) => a.values().len(),
                Arg::Value(Value::Text(t)) => t.len() / 4,
                Arg::Union(areas) => areas.len(),
                _ => 0,
            })
            .sum();
        if !spend(32 + 2 * given as u64) {
            return Err(CellError::Num);
        }
        match name {
            "VLOOKUP" | "HLOOKUP" | "XMATCH" | "MATCH" | "LOOKUP" => {
                return self.lookup(name, args);
            }
            "XLOOKUP" | "TAKE" | "DROP" | "REDUCE" => {
                return Ok(self.deref(self.returned(name, args)?));
            }
            "SUMIF" | "SUMIFS" | "COUNTIF" | "COUNTIFS" | "AVERAGEIF" | "AVERAGEIFS" | "MAXIFS"
            | "MINIFS" => {
                return self.conditional(name, args);
            }
            "SUMPRODUCT" => return self.sum_product(args),
            "REGEXTEST" | "REGEXEXTRACT" | "REGEXREPLACE" => return self.regex(name, args),
            "INFO" => return self.info(args),
            "FILTERXML" => return self.filter_xml(args),
            "GETPIVOTDATA" => return self.get_pivot_data(args),
            "MAP" | "SCAN" | "BYROW" | "BYCOL" | "MAKEARRAY" => {
                return self.higher_order(name, args);
            }
            "GROUPBY" | "PIVOTBY" => return self.group_by(name, args),
            "DSUM" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DGET" | "DMAX" | "DMIN" | "DPRODUCT"
            | "DSTDEV" | "DSTDEVP" | "DVAR" | "DVARP" => return self.database(name, args),
            "DEC2BIN" | "DEC2OCT" | "DEC2HEX" | "BIN2DEC" | "BIN2OCT" | "BIN2HEX" | "OCT2DEC"
            | "OCT2BIN" | "OCT2HEX" | "HEX2DEC" | "HEX2BIN" | "HEX2OCT" | "BITAND" | "BITOR"
            | "BITXOR" | "BITLSHIFT" | "BITRSHIFT" | "DELTA" | "GESTEP" | "ERF" | "ERFC"
            | "ERF.PRECISE" | "ERFC.PRECISE" | "CONVERT" | "COMPLEX" | "IMABS" | "IMAGINARY"
            | "IMREAL" | "IMARGUMENT" | "IMCONJUGATE" | "IMSUM" | "IMSUB" | "IMPRODUCT"
            | "IMDIV" | "IMPOWER" | "IMSQRT" | "IMEXP" | "IMLN" | "IMLOG10" | "IMLOG2"
            | "IMSIN" | "IMCOS" | "IMTAN" | "IMSINH" | "IMCOSH" | "IMSEC" | "IMCSC" | "IMCOT"
            | "IMSECH" | "IMCSCH" => {
                return self.engineering(name, args);
            }
            "EFFECT" | "NOMINAL" | "CUMIPMT" | "CUMPRINC" | "MIRR" | "SYD" | "VDB" | "ISPMT"
            | "PDURATION" | "RRI" | "FVSCHEDULE" | "DOLLARDE" | "DOLLARFR" | "PRICE" | "YIELD"
            | "DURATION" | "MDURATION" | "ACCRINT" | "ACCRINTM" | "COUPDAYBS" | "COUPDAYS"
            | "COUPDAYSNC" | "COUPNCD" | "COUPNUM" | "COUPPCD" | "TBILLEQ" | "TBILLPRICE"
            | "TBILLYIELD" | "PRICEDISC" | "YIELDDISC" | "PRICEMAT" | "YIELDMAT" | "DISC"
            | "INTRATE" | "RECEIVED" | "ODDFPRICE" | "ODDFYIELD" | "ODDLPRICE" | "ODDLYIELD" => {
                return self.securities(name, args);
            }
            "NORM.DIST" | "NORMDIST" | "NORM.S.DIST" | "NORMSDIST" | "PHI" | "GAUSS"
            | "NORM.INV" | "NORMINV" | "NORM.S.INV" | "NORMSINV" | "STANDARDIZE" | "T.DIST"
            | "T.DIST.2T" | "T.DIST.RT" | "TDIST" | "T.INV" | "T.INV.2T" | "TINV"
            | "CHISQ.DIST" | "CHISQ.DIST.RT" | "CHIDIST" | "CHISQ.INV" | "CHISQ.INV.RT"
            | "CHIINV" | "CHISQ.TEST" | "CHITEST" | "F.DIST" | "F.DIST.RT" | "FDIST" | "F.INV"
            | "F.INV.RT" | "FINV" | "F.TEST" | "FTEST" | "BINOM.DIST" | "BINOMDIST"
            | "BINOM.DIST.RANGE" | "BINOM.INV" | "CRITBINOM" | "NEGBINOM.DIST" | "NEGBINOMDIST"
            | "POISSON.DIST" | "POISSON" | "EXPON.DIST" | "EXPONDIST" | "GAMMA.DIST"
            | "GAMMADIST" | "GAMMA.INV" | "GAMMAINV" | "GAMMA" | "GAMMALN" | "GAMMALN.PRECISE"
            | "BETA.DIST" | "BETADIST" | "BETA.INV" | "BETAINV" | "LOGNORM.DIST"
            | "LOGNORMDIST" | "LOGNORM.INV" | "LOGINV" | "WEIBULL.DIST" | "WEIBULL"
            | "HYPGEOM.DIST" | "HYPGEOMDIST" | "CONFIDENCE.NORM" | "CONFIDENCE"
            | "CONFIDENCE.T" | "Z.TEST" | "ZTEST" | "T.TEST" | "TTEST" | "PROB" | "FISHER"
            | "FISHERINV" => return self.distribution(name, args),
            "FACTDOUBLE" | "MULTINOMIAL" | "AMORDEGRC" | "AMORLINC" | "BESSELJ" | "BESSELY"
            | "BESSELI" | "BESSELK" => {
                return self.atp(name, args);
            }
            "SUBTOTAL" => return self.subtotal(args),
            "AGGREGATE" => return self.aggregate(args),
            "MMULT" | "MDETERM" | "MINVERSE" | "MUNIT" => return self.matrix(name, args),
            "CORREL" | "PEARSON" | "RSQ" | "COVARIANCE.S" | "COVARIANCE.P" | "COVAR" | "SLOPE"
            | "INTERCEPT" | "STEYX" | "FORECAST" | "FORECAST.LINEAR" | "TREND" | "GROWTH"
            | "LINEST" | "LOGEST" => return self.regression(name, args),
            "FORECAST.ETS"
            | "FORECAST.ETS.CONFINT"
            | "FORECAST.ETS.SEASONALITY"
            | "FORECAST.ETS.STAT" => return self.ets(name, args),
            "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" | "SERIESSUM" => return self.sums(name, args),
            "COUNTBLANK" => return self.count_blank(&args[0]),
            "ROW" | "COLUMN" | "ROWS" | "COLUMNS" | "ADDRESS" | "ISFORMULA" => {
                return self.reference_info(name, args);
            }
            "PMT" | "PPMT" | "IPMT" | "PV" | "FV" | "NPER" | "RATE" | "NPV" | "XNPV" | "IRR"
            | "XIRR" | "SLN" | "DB" | "DDB" => return self.financial(name, args),
            "STDEV" | "STDEV.S" | "STDEV.P" | "STDEVP" | "VAR" | "VAR.S" | "VAR.P" | "VARP"
            | "LARGE" | "SMALL" | "RANK" | "RANK.EQ" | "RANK.AVG" | "MODE" | "MODE.SNGL"
            | "PERCENTILE" | "PERCENTILE.INC" | "PERCENTILE.EXC" | "QUARTILE" | "QUARTILE.INC"
            | "QUARTILE.EXC" | "SUMSQ" | "AVERAGEA" | "MAXA" | "MINA" | "GEOMEAN" | "HARMEAN"
            | "TRIMMEAN" | "AVEDEV" | "DEVSQ" | "KURT" | "SKEW" | "SKEW.P" | "STDEVA"
            | "STDEVPA" | "VARA" | "VARPA" | "PERCENTRANK" | "PERCENTRANK.INC"
            | "PERCENTRANK.EXC" | "FREQUENCY" | "MODE.MULT" => {
                return self.statistics(name, args);
            }
            "CEILING" | "CEILING.MATH" | "CEILING.PRECISE" | "ISO.CEILING" | "ECMA.CEILING"
            | "FLOOR" | "FLOOR.MATH" | "FLOOR.PRECISE" | "MROUND" | "EVEN" | "ODD" | "LOG"
            | "LOG10" | "LN" | "EXP" | "FACT" | "GCD" | "LCM" | "QUOTIENT" | "RAND"
            | "RANDBETWEEN" | "ISEVEN" | "ISODD" | "TYPE" | "ERROR.TYPE" | "N" | "SIN" | "COS"
            | "TAN" | "ASIN" | "ACOS" | "ATAN" | "ATAN2" | "SINH" | "COSH" | "TANH" | "ASINH"
            | "ACOSH" | "ATANH" | "ACOT" | "COT" | "CSC" | "SEC" | "ACOTH" | "COTH" | "CSCH"
            | "SECH" | "DEGREES" | "RADIANS" | "SQRTPI" | "COMBIN" | "COMBINA" | "PERMUT"
            | "PERMUTATIONA" | "ROMAN" | "ARABIC" | "BASE" | "DECIMAL" => {
                return self.math(name, args);
            }
            "ASC" | "DBCS" | "PHONETIC" | "LENB" | "LEFTB" | "RIGHTB" | "MIDB" | "REPLACEB"
            | "FINDB" | "SEARCHB" => {
                return self.double_byte(name, args);
            }
            "BAHTTEXT" | "THAIDAYOFWEEK" | "THAIDIGIT" | "THAIMONTHOFYEAR" | "THAINUMSOUND"
            | "THAINUMSTRING" | "THAISTRINGLENGTH" | "THAIYEAR" | "ISTHAIDIGIT"
            | "ROUNDBAHTDOWN" | "ROUNDBAHTUP" => {
                return self.thai(name, args);
            }
            "CHAR" | "CODE" | "UNICHAR" | "UNICODE" | "CLEAN" | "FIXED" | "DOLLAR" | "USDOLLAR"
            | "ENCODEURL" | "NUMBERVALUE" | "T" | "TEXTBEFORE" | "TEXTAFTER" | "VALUETOTEXT"
            | "ARRAYTOTEXT" => {
                return self.text(name, args);
            }
            "NETWORKDAYS" | "WORKDAY" | "YEARFRAC" | "WEEKNUM" | "ISOWEEKNUM" | "DATEVALUE"
            | "TIMEVALUE" | "DAYS360" | "NETWORKDAYS.INTL" | "WORKDAY.INTL" => {
                return self.dates(name, args);
            }
            "FILTER" | "SORT" | "SORTBY" | "UNIQUE" | "SEQUENCE" | "RANDARRAY" | "TRANSPOSE"
            | "TEXTSPLIT" | "VSTACK" | "HSTACK" | "CHOOSEROWS" | "CHOOSECOLS" | "EXPAND"
            | "TOCOL" | "TOROW" | "WRAPROWS" | "WRAPCOLS" => {
                return self.dynamic(name, args);
            }
            _ => {}
        }
        let one = || self.arg_scalar(&args[0]);
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let text = |i: usize| self.arg_scalar(&args[i]).to_text();
        // An optional argument, `default` when left out.
        let opt_num = |i: usize, default: f64| match args.get(i) {
            Some(Arg::Value(Value::Blank)) | None => Ok(default),
            Some(a) => self.arg_scalar(a).to_number(),
        };
        let date = |i: usize| serial_to_datetime(self.to_1900(num(i)?)).ok_or(CellError::Num);

        Ok(match name {
            "SUM" => {
                let mut sum = 0.;
                self.numbers(args, |n| sum += n)?;
                Value::number(sum)
            }
            "PERCENTOF" => {
                let (mut part, mut whole) = (0., 0.);
                self.numbers(&args[..1], |n| part += n)?;
                self.numbers(&args[1..2], |n| whole += n)?;
                if whole == 0. {
                    return Err(CellError::Div0);
                }
                Value::number(part / whole)
            }
            "AVERAGE" => {
                let (mut sum, mut count) = (0., 0u32);
                self.numbers(args, |n| {
                    sum += n;
                    count += 1;
                })?;
                if count == 0 {
                    return Err(CellError::Div0);
                }
                Value::number(sum / f64::from(count))
            }
            "MIN" | "MAX" => {
                let pick: fn(f64, f64) -> f64 = if name == "MIN" { f64::min } else { f64::max };
                let mut best: Option<f64> = None;
                self.numbers(args, |n| best = Some(best.map_or(n, |b| pick(b, n))))?;
                Value::Number(best.unwrap_or(0.))
            }
            "COUNT" | "COUNTA" => {
                let all = name == "COUNTA";
                let mut count = 0u32;
                for arg in &Self::split_union(args) {
                    match arg {
                        Arg::Value(Value::Blank) => {}
                        // COUNTA counts every value of an array, even the
                        // empty ones a range brings in, as Excel does.
                        Arg::Value(Value::Array(a)) => {
                            for v in a.values() {
                                count += u32::from(all || matches!(v, Value::Number(_)));
                            }
                        }
                        Arg::Value(v) => count += u32::from(all || v.to_number().is_ok()),
                        Arg::Range(sheet, r) => self.cells.for_each_in(*sheet, *r, &mut |v| {
                            count += u32::from(all || matches!(v, CellValue::Number(_)));
                        }),
                        Arg::Union(_) => unreachable!("unions were split"),
                    }
                }
                Value::Number(f64::from(count))
            }
            "AND" | "OR" | "XOR" => {
                let (mut seen, mut any, mut all, mut odd) = (false, false, true, false);
                for arg in &Self::split_union(args) {
                    let mut visit = |b: bool| {
                        seen = true;
                        any |= b;
                        all &= b;
                        odd ^= b;
                    };
                    match arg {
                        Arg::Value(Value::Array(a)) => {
                            for v in a.values() {
                                match v {
                                    Value::Bool(b) => visit(*b),
                                    Value::Number(n) => visit(*n != 0.),
                                    Value::Error(e) => return Err(*e),
                                    Value::Picture(_) => return Err(CellError::Value),
                                    _ => {}
                                }
                            }
                        }
                        Arg::Value(v) => visit(v.to_bool()?),
                        Arg::Range(sheet, r) => {
                            let mut error = None;
                            self.cells.for_each_in(*sheet, *r, &mut |v| match v {
                                CellValue::Bool(b) => visit(*b),
                                CellValue::Number(n) => visit(*n != 0.),
                                CellValue::Error(e) => {
                                    error.get_or_insert(*e);
                                }
                                CellValue::Picture(_) => {
                                    error.get_or_insert(CellError::Value);
                                }
                                CellValue::Text(_) => {}
                            });
                            if let Some(e) = error {
                                return Err(e);
                            }
                        }
                        Arg::Union(_) => unreachable!("unions were split"),
                    }
                }
                if !seen {
                    return Err(CellError::Value);
                }
                Value::Bool(match name {
                    "AND" => all,
                    "OR" => any,
                    _ => odd,
                })
            }
            "NOT" => Value::Bool(!one().to_bool()?),
            "ABS" => Value::number(num(0)?.abs()),
            "INT" => Value::number(num(0)?.floor()),
            "SQRT" => match num(0)? {
                n if n < 0. => return Err(CellError::Num),
                n => Value::number(n.sqrt()),
            },
            "POWER" => Value::number(power(num(0)?, num(1)?)?),
            "MOD" => {
                let (n, d) = (num(0)?, num(1)?);
                if d == 0. {
                    return Err(CellError::Div0);
                }
                // The result takes the sign of the divisor.
                Value::number(n - d * (n / d).floor())
            }
            "ROUND" => {
                let digits = if args.len() > 1 { num(1)?.trunc() } else { 0. };
                Value::number(round_half_away(num(0)?, digits))
            }
            "ROUNDUP" | "ROUNDDOWN" | "TRUNC" => {
                let digits = opt_num(1, 0.)?.trunc();
                Value::number(round_toward(num(0)?, digits, name == "ROUNDUP"))
            }
            "SIGN" => Value::Number(match num(0)? {
                n if n > 0. => 1.,
                n if n < 0. => -1.,
                _ => 0.,
            }),
            "PRODUCT" => {
                let (mut product, mut seen) = (1., false);
                self.numbers(args, |n| {
                    product *= n;
                    seen = true;
                })?;
                Value::number(if seen { product } else { 0. })
            }
            "MEDIAN" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n))?;
                if all.is_empty() {
                    return Err(CellError::Num);
                }
                all.sort_unstable_by(f64::total_cmp);
                let mid = all.len() / 2;
                Value::number(if all.len() % 2 == 0 {
                    (all[mid - 1] + all[mid]) / 2.
                } else {
                    all[mid]
                })
            }
            "DATE" => {
                let part = |i: usize| num(i).map(|n| n.trunc() as i64);
                let year = match part(0)? {
                    // Years 0-1899 count from 1900, as in other spreadsheets.
                    y @ 0..=1899 => y + 1900,
                    y => y,
                };
                match self.to_book_serial(date_serial(year, part(1)?, part(2)?)) {
                    serial if (0. ..=MAX_DATE).contains(&serial) => Value::Number(serial),
                    _ => return Err(CellError::Num),
                }
            }
            "EDATE" | "EOMONTH" => {
                let start = date(0)?;
                let months = num(1)?.trunc();
                if months.abs() > 12. * 10_000. {
                    return Err(CellError::Num);
                }
                let (year, month) = (start.year, i64::from(start.month) + months as i64);
                // Day 0 of the next month is the last day of this one.
                let month_end = date_serial(year, month + 1, 0);
                let serial = if name == "EOMONTH" {
                    month_end
                } else {
                    date_serial(year, month, i64::from(start.day)).min(month_end)
                };
                // Counted from 1904, days of the years before are given as
                // numbers below zero.
                if !(0. ..=MAX_DATE).contains(&serial) {
                    return Err(CellError::Num);
                }
                Value::Number(self.to_book_serial(serial))
            }
            "WEEKDAY" => {
                let serial = self.to_1900(num(0)?);
                if !(0. ..=MAX_DATE + 1.).contains(&serial) {
                    return Err(CellError::Num);
                }
                let day = weekday(serial) as i64; // 0 is Sunday
                let numbering = opt_num(1, 1.)?.trunc() as i64;
                Value::Number(match numbering {
                    1 => day + 1,
                    2 => (day + 6) % 7 + 1,
                    3 => (day + 6) % 7,
                    // 11 starts the week on Monday, 12 on Tuesday, ... 17 on Sunday.
                    11..=17 => (day - (numbering - 10) % 7).rem_euclid(7) + 1,
                    _ => return Err(CellError::Num),
                } as f64)
            }
            "DAYS" => {
                let (end, start) = (self.to_1900(num(0)?.floor()), self.to_1900(num(1)?.floor()));
                let dates = 0. ..=MAX_DATE;
                if !dates.contains(&end) || !dates.contains(&start) {
                    return Err(CellError::Num);
                }
                Value::Number(end - start)
            }
            "DATEDIF" => {
                let (from, to) = (self.to_1900(num(0)?.floor()), self.to_1900(num(1)?.floor()));
                if from > to {
                    return Err(CellError::Num);
                }
                let (a, b) = (date(0)?, date(1)?);
                let months = (b.year - a.year) * 12 + i64::from(b.month)
                    - i64::from(a.month)
                    - i64::from(b.day < a.day);
                Value::Number(match text(2)?.to_ascii_uppercase().as_str() {
                    "Y" => (months / 12) as f64,
                    "M" => months as f64,
                    "D" => to - from,
                    "YM" => (months % 12) as f64,
                    // Days since the start's day of the month last came round.
                    "MD" if b.day >= a.day => f64::from(b.day - a.day),
                    "MD" => to - date_serial(b.year, i64::from(b.month) - 1, i64::from(a.day)),
                    // Days since the start's anniversary last came round.
                    "YD" => {
                        let anniversary = |y| date_serial(y, i64::from(a.month), i64::from(a.day));
                        let this_year = anniversary(b.year);
                        to - if this_year > to {
                            anniversary(b.year - 1)
                        } else {
                            this_year
                        }
                    }
                    _ => return Err(CellError::Num),
                })
            }
            "TIME" => {
                let (h, m, s) = (num(0)?.trunc(), num(1)?.trunc(), num(2)?.trunc());
                let seconds = h * 3600. + m * 60. + s;
                if seconds < 0. || h > 32_767. {
                    return Err(CellError::Num);
                }
                Value::number(seconds.rem_euclid(86_400.) / 86_400.)
            }
            "HOUR" => Value::Number(f64::from(date(0)?.hour)),
            "MINUTE" => Value::Number(f64::from(date(0)?.minute)),
            "SECOND" => Value::Number(f64::from(date(0)?.second)),
            "YEAR" | "MONTH" | "DAY" => {
                let dt = serial_to_datetime(self.to_1900(num(0)?)).ok_or(CellError::Num)?;
                Value::Number(match name {
                    "YEAR" => dt.year as f64,
                    "MONTH" => f64::from(dt.month),
                    _ => f64::from(dt.day),
                })
            }
            "TODAY" | "NOW" => {
                use chrono::{Datelike, Timelike};
                self.volatile.set(true);
                let now = chrono::Local::now().naive_local();
                let date = date_serial(
                    i64::from(now.year()),
                    i64::from(now.month()),
                    i64::from(now.day()),
                );
                let time = f64::from(now.num_seconds_from_midnight()) / 86_400.;
                let date = self.to_book_serial(date);
                Value::Number(if name == "NOW" { date + time } else { date })
            }
            "PI" => Value::Number(std::f64::consts::PI),
            "NA" => return Err(CellError::NA),
            // The link itself is not followed here; the cell shows the
            // friendly name, or the link text without one.
            "HYPERLINK" => match args.get(1) {
                Some(Arg::Value(Value::Blank)) | None => Value::Text(text(0)?),
                Some(_) => self.arg_scalar(&args[1]).check()?,
            },
            "TRUE" => Value::Bool(true),
            "FALSE" => Value::Bool(false),
            "LEFT" | "RIGHT" => {
                let s = text(0)?;
                let n = opt_num(1, 1.)?.trunc();
                if n < 0. {
                    return Err(CellError::Value);
                }
                let len = s.chars().count();
                let n = (n as usize).min(len);
                Value::Text(if name == "LEFT" {
                    s.chars().take(n).collect()
                } else {
                    s.chars().skip(len - n).collect()
                })
            }
            "MID" => {
                let s = text(0)?;
                let (start, n) = (num(1)?.trunc(), num(2)?.trunc());
                if start < 1. || n < 0. {
                    return Err(CellError::Value);
                }
                Value::Text(
                    s.chars()
                        .skip(start as usize - 1)
                        .take(n as usize)
                        .collect(),
                )
            }
            "FIND" | "SEARCH" => {
                let (needle, haystack) = (text(0)?, text(1)?);
                let start = opt_num(2, 1.)?.trunc();
                if start < 1. || start > haystack.chars().count() as f64 + 1. {
                    return Err(CellError::Value);
                }
                let from = start as usize - 1;
                let found = if name == "FIND" {
                    find_chars(&needle, &haystack, from)
                } else {
                    criteria::wildcard_find(&needle.to_lowercase(), &haystack.to_lowercase(), from)
                };
                Value::Number(found.ok_or(CellError::Value)? as f64 + 1.)
            }
            "SUBSTITUTE" => {
                let (s, old, new) = (text(0)?, text(1)?, text(2)?);
                if old.is_empty() {
                    return Ok(Value::Text(s));
                }
                // Made too long, it is an error, and may be too long to make.
                let fits = |s: &str, times: usize| {
                    let chars = |s: &str| s.chars().count();
                    chars(s) + times * chars(&new) <= MAX_TEXT + times * chars(&old)
                };
                match args.get(3) {
                    None if !fits(&s, s.matches(&old).count()) => return Err(CellError::Value),
                    None => Value::Text(s.replace(&old, &new)),
                    Some(_) => {
                        let nth = num(3)?.trunc();
                        if nth < 1. {
                            return Err(CellError::Value);
                        }
                        let mut s = s;
                        if let Some((at, _)) = s.match_indices(&old).nth(nth as usize - 1) {
                            if !fits(&s, 1) {
                                return Err(CellError::Value);
                            }
                            s.replace_range(at..at + old.len(), &new);
                        }
                        Value::Text(s)
                    }
                }
            }
            "REPLACE" => {
                let s = text(0)?;
                let (start, n) = (num(1)?.trunc(), num(2)?.trunc());
                if start < 1. || n < 0. {
                    return Err(CellError::Value);
                }
                let keep = start as usize - 1;
                let head: String = s.chars().take(keep).collect();
                let tail: String = s.chars().skip(keep.saturating_add(n as usize)).collect();
                let text = head + &text(3)? + &tail;
                if text.chars().count() > MAX_TEXT {
                    return Err(CellError::Value);
                }
                Value::Text(text)
            }
            "TEXT" => {
                let format = NumberFormat::new(text(1)?);
                // Measured in Excel 365: text that is no number, and TRUE
                // and FALSE, show inside the format's text section; a
                // number under a format that is a text section alone
                // shows as General, without what the section adds.
                match one().check()? {
                    Value::Bool(b) => Value::Text(format.format_text(&Value::Bool(b).to_text()?)),
                    v => match v.to_number() {
                        Ok(n) if format.is_text() => Value::Text(format_general(n)),
                        Ok(n) => match format.format_in(n, self.cells.date_system()) {
                            // What a cell fills with `#` has no text.
                            shown if shown == "#####" => return Err(CellError::Value),
                            shown => Value::Text(shown),
                        },
                        Err(_) => Value::Text(format.format_text(&v.to_text()?)),
                    },
                }
            }
            "VALUE" => match one().check()? {
                Value::Number(n) => Value::Number(n),
                Value::Blank => Value::Number(0.),
                Value::Text(t) => Value::Number(
                    number_from_text(&t, Place::Function, self.cells.date_system())
                        .ok_or(CellError::Value)?,
                ),
                Value::Bool(_)
                | Value::Error(_)
                | Value::Picture(_)
                | Value::Array(_)
                | Value::Lambda(_) => {
                    return Err(CellError::Value);
                }
            },
            // Excel's answer for a picture on either side.
            "EXACT"
                if args
                    .iter()
                    .any(|a| matches!(self.arg_scalar(a), Value::Picture(_))) =>
            {
                return Err(CellError::Calc);
            }
            "EXACT" => Value::Bool(text(0)? == text(1)?),
            "REPT" => {
                let (s, n) = (text(0)?, num(1)?.trunc());
                if n < 0. || s.chars().count() as f64 * n > MAX_TEXT as f64 {
                    return Err(CellError::Value);
                }
                Value::Text(s.repeat(n as usize))
            }
            "PROPER" => {
                let mut out = String::new();
                let mut in_word = false;
                for c in text(0)?.chars() {
                    if c.is_alphabetic() {
                        if in_word {
                            out.extend(c.to_lowercase());
                        } else {
                            out.extend(c.to_uppercase());
                        }
                        in_word = true;
                    } else {
                        out.push(c);
                        in_word = false;
                    }
                }
                Value::Text(out)
            }
            "TEXTJOIN" => {
                let delimiter = text(0)?;
                let skip_empty = self.arg_scalar(&args[1]).to_bool()?;
                let mut parts = Vec::new();
                let mut length = 0;
                for arg in &Self::split_union(&args[2..]) {
                    match arg {
                        Arg::Value(Value::Array(a)) => {
                            for v in a.values() {
                                let part = v.to_text()?;
                                length += part.len();
                                // Four bytes a character at most.
                                if length > 4 * MAX_TEXT {
                                    return Err(CellError::Calc);
                                }
                                parts.push(part);
                            }
                        }
                        Arg::Value(v) => parts.push(v.to_text()?),
                        Arg::Range(sheet, r) => {
                            let mut error = None;
                            let mut push = |v: Option<&CellValue>| match v {
                                Some(CellValue::Error(e)) => {
                                    error.get_or_insert(*e);
                                }
                                Some(CellValue::Picture(_)) => {
                                    error.get_or_insert(CellError::Value);
                                }
                                Some(v) => parts.push(v.to_string()),
                                None => parts.push(String::new()),
                            };
                            if skip_empty {
                                self.cells.for_each_in(*sheet, *r, &mut |v| push(Some(v)));
                            } else {
                                // Every cell joins in, empty or not, so the
                                // text would be too long long before this.
                                if u64::from(r.rows()) * u64::from(r.cols()) > MAX_TEXT as u64 {
                                    return Err(CellError::Calc);
                                }
                                for at in (r.start.row..=r.end.row).flat_map(|row| {
                                    (r.start.col..=r.end.col).map(move |col| CellRef::new(row, col))
                                }) {
                                    push(self.cells.value(*sheet, at));
                                }
                            }
                            if let Some(e) = error {
                                return Err(e);
                            }
                        }
                        Arg::Union(_) => unreachable!("unions were split"),
                    }
                }
                if skip_empty {
                    parts.retain(|p| !p.is_empty());
                }
                let between = delimiter.len() * parts.len().saturating_sub(1);
                if between > 4 * MAX_TEXT {
                    return Err(CellError::Calc);
                }
                let joined = parts.join(&delimiter);
                if joined.chars().count() > MAX_TEXT {
                    return Err(CellError::Calc);
                }
                Value::Text(joined)
            }
            "LEN" => Value::Number(text(0)?.chars().count() as f64),
            "UPPER" => Value::Text(text(0)?.to_uppercase()),
            "LOWER" => Value::Text(text(0)?.to_lowercase()),
            // Spaces only: tabs and no-break spaces stay, as in Excel.
            "TRIM" => {
                let text = text(0)?;
                let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
                Value::Text(words.join(" "))
            }
            "CONCAT" | "CONCATENATE" => {
                let mut out = String::new();
                for arg in &Self::split_union(args) {
                    match arg {
                        Arg::Value(Value::Array(a)) => {
                            for v in a.values() {
                                out += &v.to_text()?;
                                if out.len() > 4 * MAX_TEXT {
                                    return Err(CellError::Calc);
                                }
                            }
                        }
                        Arg::Value(v) => out += &v.to_text()?,
                        Arg::Range(sheet, r) => {
                            let mut error = None;
                            self.cells.for_each_in(*sheet, *r, &mut |v| match v {
                                CellValue::Error(e) => {
                                    error.get_or_insert(*e);
                                }
                                CellValue::Picture(_) => {
                                    error.get_or_insert(CellError::Value);
                                }
                                v if out.len() <= 4 * MAX_TEXT => out += &v.to_string(),
                                _ => {}
                            });
                            if let Some(e) = error {
                                return Err(e);
                            }
                        }
                        Arg::Union(_) => unreachable!("unions were split"),
                    }
                }
                if out.chars().count() > MAX_TEXT {
                    return Err(CellError::Calc);
                }
                Value::Text(out)
            }
            "ISBLANK" => Value::Bool(matches!(one(), Value::Blank)),
            "ISNUMBER" => Value::Bool(matches!(one(), Value::Number(_))),
            "ISTEXT" => Value::Bool(matches!(one(), Value::Text(_))),
            "ISERROR" => Value::Bool(matches!(one(), Value::Error(_))),
            "ISNA" => Value::Bool(matches!(one(), Value::Error(CellError::NA))),
            "ISERR" => Value::Bool(matches!(one(), Value::Error(e) if e != CellError::NA)),
            "ISLOGICAL" => Value::Bool(matches!(one(), Value::Bool(_))),
            "ISNONTEXT" => Value::Bool(!matches!(one(), Value::Text(_))),
            _ => return Err(CellError::Name),
        })
    }
}

/// Whether `name` searches one of its arguments, and may be done with it
/// long before it has read it all.
fn looks_up(name: &str) -> bool {
    matches!(
        name,
        "VLOOKUP" | "HLOOKUP" | "XMATCH" | "MATCH" | "LOOKUP" | "XLOOKUP"
    )
}

/// Whether argument `i` of `name` takes a single value, so that an array
/// or a range there makes the function give an array of results, one for
/// each of its values, as `LEN(A1:A3)` or `VLOOKUP({"a";"b"}, T, 2)`.
pub(super) fn lifts(name: &str, i: usize) -> bool {
    match name {
        "ABS" | "INT" | "SQRT" | "SIGN" | "NOT" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "PROPER"
        | "VALUE" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND" | "ROUND" | "TRUNC"
        | "LEFT" | "RIGHT" | "MID" | "WEEKDAY" | "MOD" | "POWER" | "ROUNDUP" | "ROUNDDOWN"
        | "EXACT" | "REPT" | "TEXT" | "EDATE" | "EOMONTH" | "DAYS" | "DATE" | "TIME"
        | "DATEDIF" | "FIND" | "SEARCH" | "SUBSTITUTE" | "REPLACE" | "CONCATENATE" | "ISBLANK"
        | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISERR" | "ISLOGICAL" | "EVEN" | "ODD"
        | "LOG" | "LOG10" | "LN" | "EXP" | "FACT" | "QUOTIENT" | "MROUND" | "CEILING"
        | "CEILING.MATH" | "CEILING.PRECISE" | "FLOOR" | "FLOOR.MATH" | "FLOOR.PRECISE"
        | "RANDBETWEEN" | "CHAR" | "CODE" | "UNICHAR" | "UNICODE" | "CLEAN" | "FIXED"
        | "DOLLAR" | "NUMBERVALUE" | "T" | "N" | "ISEVEN" | "ISODD" | "ERROR.TYPE"
        | "HYPERLINK" | "ISOWEEKNUM" | "WEEKNUM" | "DATEVALUE" | "TIMEVALUE" | "YEARFRAC"
        | "PMT" | "PV" | "FV" | "NPER" | "IPMT" | "PPMT" | "RATE" | "SLN" | "DB" | "DDB"
        | "ADDRESS" | "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN" | "ATAN2" | "SINH"
        | "COSH" | "TANH" | "ASINH" | "ACOSH" | "ATANH" | "ACOT" | "COT" | "CSC" | "SEC"
        | "ACOTH" | "COTH" | "CSCH" | "SECH" | "DEGREES" | "RADIANS" | "SQRTPI" | "ISNONTEXT"
        | "DAYS360" | "COMBIN" | "COMBINA" | "PERMUT" | "PERMUTATIONA" | "ROMAN" | "ARABIC"
        | "BASE" | "DECIMAL" | "DEC2BIN" | "DEC2OCT" | "DEC2HEX" | "BIN2DEC" | "BIN2OCT"
        | "BIN2HEX" | "OCT2DEC" | "OCT2BIN" | "OCT2HEX" | "HEX2DEC" | "HEX2BIN" | "HEX2OCT"
        | "BITAND" | "BITOR" | "BITXOR" | "BITLSHIFT" | "BITRSHIFT" | "DELTA" | "GESTEP"
        | "ERF" | "ERFC" | "ERF.PRECISE" | "ERFC.PRECISE" | "CONVERT" | "COMPLEX" | "IMABS"
        | "IMAGINARY" | "IMREAL" | "IMARGUMENT" | "IMCONJUGATE" | "IMSUB" | "IMDIV" | "IMPOWER"
        | "IMSQRT" | "IMEXP" | "IMLN" | "IMLOG10" | "IMLOG2" | "IMSIN" | "IMCOS" | "IMTAN"
        | "IMSINH" | "IMCOSH" | "IMSEC" | "IMCSC" | "IMCOT" | "IMSECH" | "IMCSCH" | "EFFECT"
        | "NOMINAL" | "CUMIPMT" | "CUMPRINC" | "SYD" | "VDB" | "ISPMT" | "PDURATION" | "RRI"
        | "DOLLARDE" | "DOLLARFR" | "PRICE" | "YIELD" | "DURATION" | "MDURATION" | "ACCRINT"
        | "ACCRINTM" | "COUPDAYBS" | "COUPDAYS" | "COUPDAYSNC" | "COUPNCD" | "COUPNUM"
        | "COUPPCD" | "TBILLEQ" | "TBILLPRICE" | "TBILLYIELD" | "PRICEDISC" | "YIELDDISC"
        | "PRICEMAT" | "YIELDMAT" | "DISC" | "INTRATE" | "RECEIVED" | "ODDFPRICE" | "ODDFYIELD"
        | "ODDLPRICE" | "ODDLYIELD" => true,
        "ISO.CEILING" | "ECMA.CEILING" | "ENCODEURL" | "USDOLLAR" | "FILTERXML" => true,
        "GETPIVOTDATA" => i != 1,
        "BAHTTEXT" | "THAIDAYOFWEEK" | "THAIDIGIT" | "THAIMONTHOFYEAR" | "THAINUMSOUND"
        | "THAINUMSTRING" | "THAISTRINGLENGTH" | "THAIYEAR" | "ISTHAIDIGIT" | "ROUNDBAHTDOWN"
        | "ROUNDBAHTUP" => true,
        "ASC" | "DBCS" | "LENB" | "LEFTB" | "RIGHTB" | "MIDB" | "REPLACEB" | "FINDB"
        | "SEARCHB" => true,
        "FORECAST.ETS" | "FORECAST.ETS.CONFINT" => !matches!(i, 1 | 2),
        "FORECAST.ETS.SEASONALITY" | "FORECAST.ETS.STAT" => i > 1,
        "FORECAST" | "FORECAST.LINEAR" | "REGEXTEST" | "REGEXREPLACE" => i == 0,
        "NORM.DIST" | "NORMDIST" | "NORM.S.DIST" | "NORMSDIST" | "PHI" | "GAUSS" | "NORM.INV"
        | "NORMINV" | "NORM.S.INV" | "NORMSINV" | "STANDARDIZE" | "T.DIST" | "T.DIST.2T"
        | "T.DIST.RT" | "TDIST" | "T.INV" | "T.INV.2T" | "TINV" | "CHISQ.DIST"
        | "CHISQ.DIST.RT" | "CHIDIST" | "CHISQ.INV" | "CHISQ.INV.RT" | "CHIINV" | "F.DIST"
        | "F.DIST.RT" | "FDIST" | "F.INV" | "F.INV.RT" | "FINV" | "BINOM.DIST" | "BINOMDIST"
        | "BINOM.DIST.RANGE" | "BINOM.INV" | "CRITBINOM" | "NEGBINOM.DIST" | "NEGBINOMDIST"
        | "POISSON.DIST" | "POISSON" | "EXPON.DIST" | "EXPONDIST" | "GAMMA.DIST" | "GAMMADIST"
        | "GAMMA.INV" | "GAMMAINV" | "GAMMA" | "GAMMALN" | "GAMMALN.PRECISE" | "BETA.DIST"
        | "BETADIST" | "BETA.INV" | "BETAINV" | "LOGNORM.DIST" | "LOGNORMDIST" | "LOGNORM.INV"
        | "LOGINV" | "WEIBULL.DIST" | "WEIBULL" | "HYPGEOM.DIST" | "HYPGEOMDIST"
        | "CONFIDENCE.NORM" | "CONFIDENCE" | "CONFIDENCE.T" | "FISHER" | "FISHERINV" => true,
        "TEXTBEFORE" | "TEXTAFTER" | "VALUETOTEXT" => i == 0,
        "XMATCH" => i == 0,
        "VLOOKUP" | "HLOOKUP" | "MATCH" | "XLOOKUP" | "LOOKUP" | "RANK" | "RANK.EQ"
        | "RANK.AVG" => i == 0,
        "COUNTIF" | "SUMIF" | "AVERAGEIF" | "LARGE" | "SMALL" | "PERCENTILE" | "PERCENTILE.INC"
        | "PERCENTILE.EXC" | "QUARTILE" | "QUARTILE.INC" | "QUARTILE.EXC" => i == 1,
        "COUNTIFS" => i % 2 == 1,
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => i >= 2 && i.is_multiple_of(2),
        _ => false,
    }
}

/// Whether an argument holds more than one value.
fn is_many(arg: &Arg) -> bool {
    match arg {
        Arg::Range(_, r) => !r.is_single(),
        Arg::Value(Value::Array(_)) => true,
        Arg::Value(_) | Arg::Union(_) => false,
    }
}

fn power(base: f64, exp: f64) -> Result<f64> {
    if base == 0. && exp == 0. {
        return Err(CellError::Num);
    }
    if base == 0. && exp < 0. {
        return Err(CellError::Div0);
    }
    Ok(base.powf(exp))
}

/// `n` shifted by `10^digits`, trimmed to 15 significant digits so that
/// `ROUND(2.675, 2)` gives `2.68` as people expect, not `2.67`.
fn scaled(n: f64, digits: f64) -> (f64, f64) {
    let scale = 10f64.powf(digits);
    let scaled = format!("{:.14e}", n * scale).parse().unwrap_or(n * scale);
    (scaled, scale)
}

/// Rounds half away from zero.
fn round_half_away(n: f64, digits: f64) -> f64 {
    let (n, scale) = scaled(n, digits);
    n.round() / scale
}

/// Rounds away from zero (`away`) or toward it.
fn round_toward(n: f64, digits: f64, away: bool) -> f64 {
    let (n, scale) = scaled(n, digits);
    let magnitude = if away {
        n.abs().ceil()
    } else {
        n.abs().floor()
    };
    // Adding 0 turns -0 into 0.
    magnitude * n.signum() / scale + 0.
}

/// The character position at or after `from` where `needle` starts in
/// `haystack`, comparing exactly.
fn find_chars(needle: &str, haystack: &str, from: usize) -> Option<usize> {
    let (needle, haystack): (Vec<char>, Vec<char>) =
        (needle.chars().collect(), haystack.chars().collect());
    (from..=haystack.len().checked_sub(needle.len())?)
        .find(|&i| haystack[i..i + needle.len()] == needle[..])
}

/// Orders two numbers as a spreadsheet does, equal when they agree to 15
/// significant digits. Numbers are never NaN here (those become `#NUM!`).
pub(super) fn compare_numbers(a: f64, b: f64) -> Ordering {
    if nearly_equal(a, b) {
        Ordering::Equal
    } else {
        a.partial_cmp(&b).unwrap_or_else(|| a.total_cmp(&b))
    }
}

/// Orders two values the way spreadsheet comparisons do: numbers before
/// text before booleans, text case-insensitively, and a blank equal to `0`,
/// `""` or `FALSE` depending on the other side.
fn compare(l: &Value, r: &Value) -> Ordering {
    /// A value as compared: a blank takes the empty value of the other
    /// side's kind, and other kinds only order by `rank`.
    enum Side<'a> {
        Number(f64),
        Text(&'a str),
        Bool(bool),
        Other { rank: u8 },
    }
    fn first(v: &Value) -> &Value {
        match v {
            Value::Array(a) => a.get(0, 0),
            v => v,
        }
    }
    fn side<'a>(v: &'a Value, other: &Value) -> Side<'a> {
        match v {
            Value::Blank => match other {
                Value::Text(_) => Side::Text(""),
                Value::Bool(_) => Side::Bool(false),
                _ => Side::Number(0.),
            },
            Value::Number(n) => Side::Number(*n),
            Value::Text(t) => Side::Text(t),
            Value::Bool(b) => Side::Bool(*b),
            Value::Error(_) | Value::Array(_) => Side::Other { rank: 0 },
            Value::Lambda(_) => Side::Other { rank: 3 },
            Value::Picture(_) => Side::Other { rank: 4 },
        }
    }
    fn rank(s: &Side) -> u8 {
        match s {
            Side::Number(_) => 0,
            Side::Text(_) => 1,
            Side::Bool(_) => 2,
            Side::Other { rank } => *rank,
        }
    }
    let (l, r) = (first(l), first(r));
    if let (Value::Picture(a), Value::Picture(b)) = (l, r) {
        // Two pictures with one name are still two.
        return match a == b {
            true => Ordering::Equal,
            false => fold::cmp_text(a.label(), b.label()).then(Ordering::Less),
        };
    }
    let (l, r) = (side(l, r), side(r, l));
    match (&l, &r) {
        (Side::Number(a), Side::Number(b)) => compare_numbers(*a, *b),
        (Side::Text(a), Side::Text(b)) => fold::cmp_text(a, b),
        (Side::Bool(a), Side::Bool(b)) => a.cmp(b),
        _ => rank(&l).cmp(&rank(&r)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::formula::parse;

    #[derive(Default)]
    struct Cells(BTreeMap<(u32, u32), CellValue>);

    impl CellSource for Cells {
        fn value(&self, _: SheetId, at: CellRef) -> Option<&CellValue> {
            self.0.get(&(at.row, at.col))
        }
        fn for_each_cell(
            &self,
            _: SheetId,
            range: CellRange,
            f: &mut dyn FnMut(CellRef, &CellValue),
        ) {
            self.0
                .iter()
                .map(|((r, c), v)| (CellRef::new(*r, *c), v))
                .filter(|(at, _)| range.contains(*at))
                .for_each(|(at, v)| f(at, v));
        }
    }

    fn cells() -> Cells {
        let mut c = Cells::default();
        // A1:A4 = 1, 2, "x", TRUE; B1 = #DIV/0!; C1 = " 3 "
        // E1:G5 is a table of names, sorted numbers and colours; G4 is empty.
        let text = |s: &str| CellValue::Text(s.into());
        let table = [
            ("apple", 3., Some("red")),
            ("banana", 5., Some("yellow")),
            ("cherry", 7., Some("red")),
            ("date", 9., None),
            ("Apple pie", 11., Some("brown")),
        ];
        for (row, (name, n, colour)) in (0u32..).zip(table) {
            c.0.insert((row, 4), text(name));
            c.0.insert((row, 5), CellValue::Number(n));
            if let Some(colour) = colour {
                c.0.insert((row, 6), text(colour));
            }
        }
        for (at, v) in [
            ("A1", CellValue::Number(1.)),
            ("A2", CellValue::Number(2.)),
            ("A3", CellValue::Text("x".into())),
            ("A4", CellValue::Bool(true)),
            ("B1", CellValue::Error(CellError::Div0)),
            ("C1", CellValue::Text(" 3 ".into())),
        ] {
            let at: CellRef = at.parse().unwrap();
            c.0.insert((at.row, at.col), v);
        }
        // Columns H to N hold cash flows, their dates, a list with ties and
        // holidays, from the examples in Excel's documentation.
        let date = |y, m, d| CellValue::Number(date_serial(y, m, d));
        let columns: [(u32, Vec<CellValue>); 7] = [
            (
                7,
                [-40000., 8000., 9200., 10000., 12000., 14500.]
                    .map(CellValue::Number)
                    .to_vec(),
            ),
            (
                8,
                [-70000., 12000., 15000., 18000., 21000., 26000.]
                    .map(CellValue::Number)
                    .to_vec(),
            ),
            (
                9,
                [-10000., 2750., 4250., 3250., 2750.]
                    .map(CellValue::Number)
                    .to_vec(),
            ),
            (
                10,
                vec![
                    date(2008, 1, 1),
                    date(2008, 3, 1),
                    date(2008, 10, 30),
                    date(2009, 2, 15),
                    date(2009, 4, 1),
                ],
            ),
            (11, [1., 2., 2., 3., 2.].map(CellValue::Number).to_vec()),
            (
                12,
                vec![date(2012, 11, 22), date(2012, 12, 4), date(2013, 1, 21)],
            ),
            (
                13,
                vec![date(2008, 11, 26), date(2008, 12, 4), date(2009, 1, 21)],
            ),
        ];
        for (col, values) in columns {
            for (row, v) in (0u32..).zip(values) {
                c.0.insert((row, col), v);
            }
        }
        c
    }

    /// A result as text, arrays written as array constants: `{1,2;3,4}`.
    fn show(result: Evaluation) -> String {
        let Some(spill) = result.spill else {
            return result.value.to_string();
        };
        let rows: Vec<String> = spill
            .values
            .chunks(spill.cols as usize)
            .map(|row| {
                let row: Vec<String> = row.iter().map(ToString::to_string).collect();
                row.join(",")
            })
            .collect();
        format!("{{{}}}", rows.join(";"))
    }

    fn eval(src: &str) -> String {
        let expr = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        show(Eval::new(&cells(), SheetId(0), None).run(&expr))
    }

    /// Evaluates `src` as the formula of cell `at`.
    fn eval_at(src: &str, at: &str) -> String {
        let expr = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        let at: CellRef = at.parse().unwrap();
        show(evaluate_cell(&expr, &cells(), SheetId(0), at))
    }

    /// Checks each `(formula, result)` pair, results as cells show them.
    fn check(cases: &[(&str, &str)]) {
        for (src, want) in cases {
            assert_eq!(eval(src), *want, "{src:?}");
        }
    }

    mod arrays;
    mod bonds;
    mod excel;
    mod groupby;
    mod lookups;
    mod oracle;

    #[test]
    fn arithmetic() {
        for (src, want) in [
            ("1+2*3", "7"),
            ("(1+2)*3", "9"),
            ("-2^2", "4"),
            ("2^3^2", "64"),
            ("10/4", "2.5"),
            ("1/0", "#DIV/0!"),
            ("0^0", "#NUM!"),
            ("(-8)^(1/3)", "#NUM!"),
            ("50%", "0.5"),
            ("0.1+0.2", "0.3"),
            ("\"3\"+1", "4"),
            ("C1*2", "6"),
            ("\"x\"+1", "#VALUE!"),
            ("TRUE+1", "2"),
            ("Z9+1", "1"),
            ("Z9", "0"),
            ("A1:A2", "{1;2}"),
            ("B1+1", "#DIV/0!"),
            ("nope", "#NAME?"),
            ("NOPE(1)", "#NAME?"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn unions_intersections_and_whole_lines() {
        for (src, want) in [
            ("SUM(A:A)", "3"),
            ("COUNT(4:4)", "6"),
            ("COUNT(F:F)", "5"),
            ("SUM((A1:A2,F1:F2))", "11"),
            ("COUNTA((E1:E5,G1:G5))", "9"),
            ("AND((A4,A1))", "TRUE"),
            ("(A1:A2,F1:F2)", "#VALUE!"),
            ("SUM(A:A 2:2)", "2"),
            ("A1:B5 B3:C9", "{0;0;0}"),
            ("A1:A2 F1:F2", "#NULL!"),
            ("SUM(A1:A2 1:1)", "1"),
            ("SUM((A1:A2,F1:F2) 1:1)", "4"),
            ("SUM(F1:INDEX(F1:F5,3))", "15"),
            ("SUM(INDEX(F1:F5,2):INDEX(F1:F5,4))", "21"),
            ("SUM(A1:IF(TRUE,1,2))", "#VALUE!"),
            ("AREAS((A1,B1:C3,D4))", "3"),
            ("AREAS(A1:B2)", "1"),
            ("INDEX((E1:E5,F1:F5),2,1,2)", "5"),
            ("INDEX((E1:E5,F1:F5),2,1,3)", "#REF!"),
            ("INDEX(F1:F5,2,1,2)", "#REF!"),
            ("ROWS((F1:F5,A1))", "#REF!"),
            ("ISREF((A1,B1))", "TRUE"),
            ("@E1:E5", "#VALUE!"),
            ("SUMIF((A1:A2,F1:F2), \">0\")", "#VALUE!"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
        assert_eq!(eval_at("@F1:F5", "H3"), "7");
        assert_eq!(eval_at("@E1:G1", "F9"), "3");
        assert_eq!(eval_at("@E1:G1", "B1"), "#VALUE!");
        assert_eq!(eval_at("SUM(A:A 3:3)", "C9"), "0");
    }

    #[test]
    fn text_and_comparison() {
        for (src, want) in [
            ("\"a\"&1&TRUE", "a1TRUE"),
            ("A1&\"\"", "1"),
            ("\"abc\"=\"ABC\"", "TRUE"),
            ("1<\"a\"", "TRUE"),
            ("\"z\"<TRUE", "TRUE"),
            ("Z9=0", "TRUE"),
            ("Z9=\"\"", "TRUE"),
            ("2>=2", "TRUE"),
            ("1<>1", "FALSE"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn aggregates_skip_text_in_ranges_but_not_literals() {
        for (src, want) in [
            ("SUM(A1:A4)", "3"),
            ("SUM(A3)", "0"),
            ("SUM(A1:A4, 10, \"5\", TRUE)", "19"),
            ("SUM(\"x\")", "#VALUE!"),
            ("SUM(A1:B1)", "#DIV/0!"),
            ("AVERAGE(A1:A4)", "1.5"),
            ("AVERAGE(A3)", "#DIV/0!"),
            ("MIN(A1:A4, -1)", "-1"),
            ("MAX(A1:A4)", "2"),
            ("MAX(A3)", "0"),
            ("COUNT(A1:B1, 5, \"x\")", "2"),
            ("COUNTA(A1:C9)", "6"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn logic_and_lazy_evaluation() {
        for (src, want) in [
            ("IF(A1>0, \"pos\", \"neg\")", "pos"),
            ("IF(0, 1)", "FALSE"),
            ("IF(1, 2, 1/0)", "2"),
            ("IF(\"x\", 1, 2)", "#VALUE!"),
            ("IFERROR(1/0, \"oops\")", "oops"),
            ("IFERROR(5, 0)", "5"),
            ("AND(A1:A4)", "TRUE"),
            ("AND(A1:A4, 0)", "FALSE"),
            ("OR(0, FALSE)", "FALSE"),
            ("AND(A3)", "#VALUE!"),
            ("NOT(A1)", "FALSE"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn math_and_text_functions() {
        for (src, want) in [
            ("ABS(-3)", "3"),
            ("INT(-2.5)", "-3"),
            ("SQRT(16)", "4"),
            ("SQRT(-1)", "#NUM!"),
            ("POWER(2, 10)", "1024"),
            ("MOD(-3, 2)", "1"),
            ("MOD(3, -2)", "-1"),
            ("MOD(1, 0)", "#DIV/0!"),
            ("ROUND(2.675, 2)", "2.68"),
            ("ROUND(-2.5)", "-3"),
            ("ROUND(1234, -2)", "1200"),
            ("LEN(\"héllo\")", "5"),
            ("UPPER(\"abc\")", "ABC"),
            ("TRIM(\"  a   b \")", "a b"),
            // Only spaces, not tabs or non-breaking ones, as in Excel.
            ("LEN(TRIM(\"\t a \u{a0}\"))", "5"),
            ("CONCAT(A1:A4, \"!\")", "12xTRUE!"),
            ("ISBLANK(Z9)", "TRUE"),
            ("ISNUMBER(A1)", "TRUE"),
            ("ISTEXT(A3)", "TRUE"),
            ("ISERROR(B1)", "TRUE"),
            ("NA()", "#N/A"),
            ("DATE(2026, 11, 7)", "46333"),
            ("DATE(126, 11, 7)", "46333"),
            ("DATE(2026, 14, 1)", "46419"),
            ("YEAR(46333)", "2026"),
            ("MONTH(46333)", "11"),
            ("DAY(46333.75)", "7"),
            ("YEAR(-1)", "#NUM!"),
            ("TODAY() > 46000", "TRUE"),
            ("NOW() >= TODAY()", "TRUE"),
            ("ROUND(PI(), 4)", "3.1416"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }
    #[test]
    fn lookups() {
        for (src, want) in [
            ("VLOOKUP(\"banana\", E1:G5, 2, FALSE)", "5"),
            ("VLOOKUP(\"CHERRY\", E1:G5, 3, FALSE)", "red"),
            ("VLOOKUP(\"b*\", E1:G5, 2, FALSE)", "5"),
            ("VLOOKUP(\"kiwi\", E1:G5, 2, FALSE)", "#N/A"),
            ("VLOOKUP(\"date\", E1:G5, 3, FALSE)", "0"),
            ("VLOOKUP(\"apple\", E1:G5, 4, FALSE)", "#REF!"),
            ("VLOOKUP(\"apple\", E1:G5, 0, FALSE)", "#VALUE!"),
            ("VLOOKUP(8, F1:G5, 2)", "red"),
            ("VLOOKUP(100, F1:G5, 2, TRUE)", "brown"),
            ("VLOOKUP(2, F1:G5, 2)", "#N/A"),
            ("VLOOKUP(1/0, F1:G5, 2)", "#DIV/0!"),
            ("HLOOKUP(\"apple\", E1:G2, 2, FALSE)", "banana"),
            ("HLOOKUP(3, F1:G3, 3, FALSE)", "7"),
            ("INDEX(F1:F5, 3)", "7"),
            ("INDEX(E1:G5, 2, 3)", "yellow"),
            ("INDEX(E1:G1, 2)", "3"),
            ("INDEX(E1:G5, 6, 1)", "#REF!"),
            ("INDEX(E1:G5, 2)", "{banana,5,yellow}"),
            ("INDEX(E1:G5, 0, 2)", "{3;5;7;9;11}"),
            ("INDEX(F1:F5, 2, 0)", "5"),
            ("MATCH(\"cherry\", E1:E5, 0)", "3"),
            ("MATCH(\"app*\", E1:E5, 0)", "1"),
            ("MATCH(8, F1:F5)", "3"),
            ("MATCH(9, F1:F5, 1)", "4"),
            // Descending order is what -1 expects; ascending data misleads
            // the halving search, as it does in Excel.
            ("MATCH(8, F1:F5, -1)", "#N/A"),
            ("MATCH(8, {11;9;7;5;3}, -1)", "2"),
            ("MATCH(9, {11;9;9;5;3}, -1)", "2"),
            ("MATCH(2, {1;2;2;5}, 1)", "3"),
            ("MATCH(12, {11;9;7;5;3}, -1)", "#N/A"),
            ("MATCH(1, {11;9;7;5;3}, -1)", "5"),
            ("MATCH(1, F1:F5)", "#N/A"),
            ("MATCH(1, E1:G5, 0)", "#N/A"),
            ("MATCH(Z9, F1:F5, 0)", "#N/A"),
            ("XLOOKUP(\"date\", E1:E5, F1:F5)", "9"),
            ("XLOOKUP(\"kiwi\", E1:E5, F1:F5)", "#N/A"),
            ("XLOOKUP(\"kiwi\", E1:E5, F1:F5, \"none\")", "none"),
            ("XLOOKUP(8, F1:F5, E1:E5, , -1)", "cherry"),
            ("XLOOKUP(8, F1:F5, E1:E5, , 1)", "date"),
            ("XLOOKUP(\"red\", G1:G5, E1:E5, , 0, -1)", "cherry"),
            ("XLOOKUP(\"red\", G1:G5, E1:E5)", "apple"),
            ("XLOOKUP(\"a*\", E1:E5, F1:F5)", "#N/A"),
            ("XLOOKUP(\"a*\", E1:E5, F1:F5, , 2)", "3"),
            ("XLOOKUP(\"apple\", E1:G1, E2:G2)", "banana"),
            ("XLOOKUP(1, E1:E5, F1:F4)", "#VALUE!"),
            ("XLOOKUP(1, E1:E5, F1:F5, , 3)", "#VALUE!"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn conditional_aggregates() {
        for (src, want) in [
            ("SUMIF(G1:G5, \"red\", F1:F5)", "10"),
            ("SUMIF(G1:G5, \"red\", F1)", "10"),
            ("SUMIF(F1:F5, \">5\")", "27"),
            ("SUMIF(F1:F5, \"<=5\")", "8"),
            ("SUMIF(E1:E5, \"*e*\", F1:F5)", "30"),
            ("SUMIF(G1:G5, \"\", F1:F5)", "9"),
            ("SUMIF(G1:G5, \"<>red\", F1:F5)", "25"),
            ("SUMIF(F1:F5, 7)", "7"),
            ("SUMIF(F1:F5, 1/0)", "#DIV/0!"),
            ("COUNTIF(G1:G5, \"red\")", "2"),
            ("COUNTIF(G1:G5, \"\")", "1"),
            ("COUNTIF(G1:G9, \"=\")", "5"),
            ("COUNTIF(G1:G5, \"<>\")", "4"),
            ("COUNTIF(F1:F5, \">=7\")", "3"),
            ("COUNTIF(E1:E5, \"apple*\")", "2"),
            ("COUNTIF(A1:A4, TRUE)", "1"),
            ("COUNTIF(A1:A4, Z9)", "0"),
            ("COUNTIFS(G1:G5, \"red\", F1:F5, \">4\")", "1"),
            ("COUNTIFS(G1:G5, \"red\", F1:F5)", "#VALUE!"),
            ("COUNTIFS(G1:G5, \"red\", F1:F4, \">4\")", "#VALUE!"),
            ("SUMIFS(F1:F5, G1:G5, \"red\", E1:E5, \"c*\")", "7"),
            ("SUMIFS(F1:F5, G1:G4, \"red\")", "#VALUE!"),
            ("AVERAGEIF(G1:G5, \"red\", F1:F5)", "5"),
            ("AVERAGEIF(G1:G5, \"blue\", F1:F5)", "#DIV/0!"),
            ("AVERAGEIFS(F1:F5, F1:F5, \">4\")", "8"),
            ("SUMPRODUCT(F1:F3, F1:F3)", "83"),
            ("SUMPRODUCT(F1:G3)", "15"),
            ("SUMPRODUCT(F1:F2, F1:F3)", "#VALUE!"),
            ("COUNTBLANK(G1:G5)", "1"),
            ("COUNTBLANK(E1:G6)", "4"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn more_text_functions() {
        for (src, want) in [
            ("LEFT(\"hello\", 2)", "he"),
            ("LEFT(\"héllo\")", "h"),
            ("RIGHT(\"hello\", 3)", "llo"),
            ("RIGHT(\"hi\", 5)", "hi"),
            ("LEFT(\"x\", -1)", "#VALUE!"),
            ("MID(\"hello\", 2, 3)", "ell"),
            ("MID(\"hello\", 9, 2)", ""),
            ("MID(\"hello\", 0, 2)", "#VALUE!"),
            ("FIND(\"l\", \"hello\")", "3"),
            ("FIND(\"l\", \"hello\", 4)", "4"),
            ("FIND(\"L\", \"hello\")", "#VALUE!"),
            ("FIND(\"\", \"hello\", 2)", "2"),
            ("SEARCH(\"L\", \"hello\")", "3"),
            ("SEARCH(\"h?l\", \"ahello\")", "2"),
            ("SEARCH(\"o*\", \"box\")", "2"),
            ("SEARCH(\"x\", \"box\", 9)", "#VALUE!"),
            ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\")", "a+b+c"),
            ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 2)", "a-b+c"),
            ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 3)", "a-b-c"),
            ("REPLACE(\"abcdef\", 2, 3, \"X\")", "aXef"),
            ("TEXT(1234.5, \"#,##0.00\")", "1,234.50"),
            ("TEXT(46333, \"yyyy-mm-dd\")", "2026-11-07"),
            ("TEXT(\"abc\", \"0\")", "abc"),
            ("TEXT(TRUE, \"0\")", "TRUE"),
            // A text value shows inside the format's text section, as
            // Excel 365 gives it; so do TRUE and FALSE.
            ("TEXT(\"abc\", \"\"\"ID \"\"@\")", "ID abc"),
            ("TEXT(\"abc\", \"0;-0;0;\"\"t: \"\"@\")", "t: abc"),
            ("TEXT(\"abc\", \"0;-0;0;\"\"none\"\"\")", "none"),
            ("TEXT(\"abc\", \"0;-0;0;\")", ""),
            ("TEXT(\"abc\", \"@@\")", "abcabc"),
            ("TEXT(\"\", \"\"\"x\"\"@\"\"y\"\"\")", "xy"),
            ("TEXT(TRUE, \"\"\"ID \"\"@\")", "ID TRUE"),
            ("TEXT(TRUE, \"0;-0;0;\"\"none\"\"\")", "none"),
            ("TEXT(\"abc\", \"0;-0;\")", "abc"),
            // Text that is a number is formatted as the number, and a
            // number under a text section alone shows as General.
            ("TEXT(\"12\", \"0.00\")", "12.00"),
            ("TEXT(\"12\", \"0;-0;0;\"\"t: \"\"@\")", "12"),
            ("TEXT(\"12\", \"\"\"ID \"\"@\")", "12"),
            ("TEXT(12, \"@@\")", "12"),
            ("TEXT(-1.5, \"\"\"x\"\"@\"\"y\"\"\")", "-1.5"),
            ("TEXT(1E+20, \"_(@_)\")", "1E+20"),
            ("VALUE(\"12%\")", "0.12"),
            ("VALUE(\"$1,200\")", "1200"),
            ("VALUE(\"x\")", "#VALUE!"),
            ("EXACT(\"a\", \"A\")", "FALSE"),
            ("EXACT(1, \"1\")", "TRUE"),
            ("REPT(\"ab\", 3)", "ababab"),
            ("REPT(\"ab\", 20000)", "#VALUE!"),
            ("PROPER(\"hello wORLD\")", "Hello World"),
            ("TEXTJOIN(\", \", TRUE, E1:E3)", "apple, banana, cherry"),
            ("TEXTJOIN(\"-\", FALSE, G3:G5)", "red--brown"),
            ("TEXTJOIN(\"-\", TRUE, G3:G5, \"\", 1)", "red-brown-1"),
            ("TEXTJOIN(\"-\", TRUE, A1:B1)", "#DIV/0!"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn more_math_and_logic() {
        for (src, want) in [
            ("ROUNDUP(3.2, 0)", "4"),
            ("ROUNDUP(-3.2, 0)", "-4"),
            ("ROUNDUP(1.21, 1)", "1.3"),
            ("ROUNDDOWN(3.99, 1)", "3.9"),
            ("ROUNDDOWN(-0.4, 0)", "0"),
            ("ROUNDUP(1234, -2)", "1300"),
            ("TRUNC(-3.7)", "-3"),
            ("TRUNC(3.14159, 2)", "3.14"),
            ("SIGN(-2)", "-1"),
            ("SIGN(0)", "0"),
            ("PRODUCT(F1:F3)", "105"),
            ("PRODUCT(A3)", "0"),
            ("MEDIAN(F1:F4)", "6"),
            ("MEDIAN(F1:F5, A1)", "6"),
            ("MEDIAN(A3)", "#NUM!"),
            ("IFS(A1>5, \"big\", A1>0, \"small\")", "small"),
            ("IFS(FALSE, 1)", "#N/A"),
            ("IFS(TRUE, 1, 1/0, 2)", "1"),
            ("IFS(TRUE, 1, FALSE)", "#VALUE!"),
            ("SWITCH(2, 1, \"one\", 2, \"two\")", "two"),
            ("SWITCH(3, 1, \"one\", \"other\")", "other"),
            ("SWITCH(3, 1, \"one\")", "#N/A"),
            ("SWITCH(\"1\", 1, \"number\", \"text\")", "text"),
            ("SWITCH(1, 1, \"one\", 1/0)", "one"),
            ("IFNA(NA(), \"x\")", "x"),
            ("IFNA(1/0, \"x\")", "#DIV/0!"),
            ("TRUE()", "TRUE"),
            ("NOT(FALSE())", "TRUE"),
            ("ISNA(NA())", "TRUE"),
            ("ISERR(NA())", "FALSE"),
            ("ISERR(B1)", "TRUE"),
            ("ISLOGICAL(A4)", "TRUE"),
            ("ISLOGICAL(A1)", "FALSE"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }

    #[test]
    fn more_date_functions() {
        for (src, want) in [
            ("EDATE(DATE(2026, 1, 31), 1) = DATE(2026, 2, 28)", "TRUE"),
            ("EDATE(DATE(2024, 3, 31), -1) = DATE(2024, 2, 29)", "TRUE"),
            ("EDATE(DATE(2026, 11, 7.5), 14) = DATE(2028, 1, 7)", "TRUE"),
            ("EOMONTH(DATE(2026, 11, 7), 0) = DATE(2026, 11, 30)", "TRUE"),
            (
                "EOMONTH(DATE(2026, 11, 7), -11) = DATE(2025, 12, 31)",
                "TRUE",
            ),
            ("EOMONTH(-1, 0)", "#NUM!"),
            ("EDATE(1, 1e9)", "#NUM!"),
            ("WEEKDAY(DATE(2026, 11, 7))", "7"),
            ("WEEKDAY(DATE(2026, 11, 7), 2)", "6"),
            ("WEEKDAY(DATE(2026, 11, 9), 3)", "0"),
            ("WEEKDAY(DATE(2026, 11, 9), 11)", "1"),
            ("WEEKDAY(DATE(2026, 11, 8), 17)", "1"),
            ("WEEKDAY(1, 4)", "#NUM!"),
            ("DAYS(DATE(2026, 12, 25), DATE(2026, 11, 7))", "48"),
            ("TIME(12, 30, 0) * 24", "12.5"),
            ("TIME(25, 0, 0) * 24", "1"),
            ("TIME(0, -1, 0)", "#NUM!"),
            ("HOUR(0.75)", "18"),
            ("MINUTE(TIME(1, 2, 3))", "2"),
            ("SECOND(TIME(1, 2, 3))", "3"),
            ("DATEDIF(DATE(2020, 5, 15), DATE(2026, 11, 7), \"Y\")", "6"),
            ("DATEDIF(DATE(2020, 5, 15), DATE(2026, 11, 7), \"m\")", "77"),
            ("DATEDIF(DATE(2020, 5, 15), DATE(2026, 11, 7), \"YM\")", "5"),
            (
                "DATEDIF(DATE(2020, 5, 15), DATE(2026, 11, 7), \"MD\")",
                "23",
            ),
            (
                "DATEDIF(DATE(2020, 5, 15), DATE(2026, 11, 7), \"YD\")",
                "176",
            ),
            (
                "DATEDIF(DATE(2020, 5, 15), DATE(2026, 11, 7), \"D\") = DATE(2026, 11, 7) - DATE(2020, 5, 15)",
                "TRUE",
            ),
            (
                "DATEDIF(DATE(2026, 1, 1), DATE(2025, 1, 1), \"Y\")",
                "#NUM!",
            ),
            ("DATEDIF(1, 2, \"W\")", "#NUM!"),
        ] {
            assert_eq!(eval(src), want, "{src:?}");
        }
    }
}
