//! Functions as values: LAMBDA, calls of the LAMBDAs that names and
//! parameters hold, and the functions that apply one over an array (MAP,
//! REDUCE, SCAN, BYROW, BYCOL, MAKEARRAY).

use std::rc::Rc;

use super::array::{Area, Array};
use super::{Arg, Eval, Expr, Local, Result, Value, is_out, spend};
use crate::CellError;

/// Calls inside one another beyond this many are taken for runaway
/// recursion. Excel goes to some 5,000, fewer with more parameters.
const MAX_LAMBDA_DEPTH: u32 = 5000;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Param {
    pub name: String,
    pub optional: bool,
}

/// A function value: one written with LAMBDA, with the locals in scope
/// where it was written, or a built-in function passed by name.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Lambda {
    pub params: Vec<Param>,
    pub body: Option<Expr>,
    pub captured: Vec<Local>,
    pub builtin: Option<String>,
    /// How deep the LAMBDAs it holds in `captured` hold others.
    pub nested: u32,
}

/// How many LAMBDAs may hold one another, each in the locals of the next.
/// They are dropped one inside the other, on the stack.
pub(super) const MOST_NESTED: u32 = 1000;

/// How deep the LAMBDAs in an argument are nested.
pub(super) fn nested(arg: &Arg) -> u32 {
    match arg {
        Arg::Value(Value::Lambda(f)) => f.nested,
        Arg::Value(Value::Array(a)) => a.nested(),
        _ => 0,
    }
}

impl Lambda {
    pub fn builtin(name: String) -> Self {
        Self {
            params: Vec::new(),
            body: None,
            captured: Vec::new(),
            builtin: Some(name),
            nested: 1,
        }
    }
}

impl Eval<'_> {
    /// Calls the function the expression `callee` computes.
    pub(super) fn apply_expr(&self, callee: &Expr, args: &[Expr]) -> Arg {
        match self.value(callee) {
            Value::Lambda(f) => {
                let args: Vec<Option<Arg>> = args.iter().map(|a| self.optional_arg(a)).collect();
                self.call_lambda(&f, &args)
            }
            Value::Error(e) => Arg::Value(Value::Error(e)),
            _ => Arg::Value(Value::Error(CellError::Value)),
        }
    }

    /// Calls the function a name or a LET or LAMBDA parameter holds.
    pub(super) fn call_name(&self, name: &str, args: &[Expr]) -> Arg {
        let callee = match self.local(name) {
            Some(arg) => self.deref(arg),
            None => self.deref(self.named(name)),
        };
        match callee {
            Value::Lambda(f) => {
                let args: Vec<Option<Arg>> = args.iter().map(|a| self.optional_arg(a)).collect();
                self.call_lambda(&f, &args)
            }
            Value::Error(e) => Arg::Value(Value::Error(e)),
            _ => Arg::Value(Value::Error(CellError::Value)),
        }
    }

    /// An argument, or `None` for one left out as in `f(5,)`.
    fn optional_arg(&self, expr: &Expr) -> Option<Arg> {
        match expr {
            Expr::Empty => None,
            e => Some(self.arg(e)),
        }
    }

    /// Calls `f` with `args`; a parameter left out is omitted (blank, and
    /// true to ISOMITTED). The result may be a reference.
    pub(super) fn call_lambda(&self, f: &Lambda, args: &[Option<Arg>]) -> Arg {
        if let Some(name) = &f.builtin {
            let args: Vec<Arg> = args
                .iter()
                .map(|a| a.clone().unwrap_or(Arg::Value(Value::Blank)))
                .collect();
            return Arg::Value(self.invoke(name, &args).into());
        }
        let Some(body) = &f.body else {
            return Arg::Value(Value::Error(CellError::Value));
        };
        let required = f.params.iter().filter(|p| !p.optional).count();
        if args.len() > f.params.len() || args.len() < required {
            return Arg::Value(Value::Error(CellError::Value));
        }
        let depth = self.lambda_depth.get();
        if depth >= MAX_LAMBDA_DEPTH {
            // A name worked out here is something else less deep.
            self.looped.set(true);
            return Arg::Value(Value::Error(CellError::Num));
        }
        // The locals it adds are copies, those of texts letter by letter.
        let text = |arg: &Arg| match arg {
            Arg::Value(Value::Text(t)) => t.len() / 16,
            _ => 0,
        };
        let copied = f.captured.iter().map(|l| 1 + text(&l.arg)).sum::<usize>()
            + args.iter().flatten().map(|a| 1 + text(a)).sum::<usize>();
        if !spend(64 + 16 * copied as u64) {
            return Arg::Value(Value::Error(CellError::Num));
        }
        self.lambda_depth.set(depth + 1);
        let base = self.locals.borrow().len();
        {
            let mut locals = self.locals.borrow_mut();
            locals.extend(f.captured.iter().cloned());
            for (i, p) in f.params.iter().enumerate() {
                let (arg, omitted) = match args.get(i) {
                    Some(Some(a)) => (a.clone(), false),
                    _ => (Arg::Value(Value::Blank), true),
                };
                locals.push(Local {
                    name: p.name.clone(),
                    arg,
                    omitted,
                });
            }
        }
        let result = self.arg(body);
        self.locals.borrow_mut().truncate(base);
        self.lambda_depth.set(depth);
        result
    }

    /// The function value of an argument.
    pub(super) fn lambda_of(&self, arg: &Arg) -> Result<Rc<Lambda>> {
        match self.deref(arg.clone()) {
            Value::Lambda(f) => Ok(f),
            Value::Error(e) => Err(e),
            _ => Err(CellError::Value),
        }
    }

    /// One value from a call's result, as MAP and the others need for
    /// each position: an array of several, or a function, fails the whole
    /// call with `#CALC!`, while an error value is one value like any other.
    pub(super) fn one_result(&self, result: Arg) -> Result<Value> {
        match self.deref(result) {
            Value::Array(a) if a.rows() == 1 && a.cols() == 1 => Ok(a.get(0, 0).clone()),
            Value::Array(_) | Value::Lambda(_) => Err(CellError::Calc),
            v => Ok(v),
        }
    }

    /// The cell at `(r, c)` of an area as a call argument: the cell itself
    /// for a range, so the function sees a reference.
    fn area_cell(&self, area: &Area, r: u32, c: u32) -> Arg {
        match area {
            Area::Range(sheet, range) => Arg::Range(
                *sheet,
                crate::CellRange::single(crate::CellRef::new(
                    range.start.row + r,
                    range.start.col + c,
                )),
            ),
            Area::Array(a) => Arg::Value(a.get(r, c).clone()),
        }
    }

    /// A part of an area as a call argument: a range for a range, else the
    /// values as an array.
    pub(super) fn area_arg(&self, area: &Area) -> Arg {
        match area {
            Area::Range(sheet, range) => Arg::Range(*sheet, *range),
            Area::Array(a) if a.values().len() == 1 => Arg::Value(a.get(0, 0).clone()),
            Area::Array(a) => Arg::Value(Value::Array(a.clone())),
        }
    }

    /// An array of `f`'s values, position by position; the first failure
    /// fails the whole.
    fn build(
        &self,
        rows: u32,
        cols: u32,
        mut f: impl FnMut(u32, u32) -> Result<Value>,
    ) -> Result<Value> {
        let mut failed = None;
        let array = Array::build(rows, cols, |r, c| match f(r, c) {
            Ok(v) => v,
            Err(e) => {
                failed.get_or_insert(e);
                Value::Blank
            }
        })?;
        match failed {
            Some(e) => Err(e),
            None => Ok(array.into_value()),
        }
    }

    /// REDUCE, which gives cells when its LAMBDA does.
    pub(super) fn reduce(&self, args: &[Arg]) -> Result<Arg> {
        let f = self.lambda_of(&args[args.len() - 1])?;
        let area = self.area(&args[1])?;
        let mut acc = args[0].clone();
        for r in 0..area.rows() {
            for c in 0..area.cols() {
                if is_out() {
                    return Err(CellError::Num);
                }
                acc = self.call_lambda(&f, &[Some(acc), Some(self.area_cell(&area, r, c))]);
            }
        }
        Ok(acc)
    }

    pub(super) fn higher_order(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let f = self.lambda_of(&args[args.len() - 1])?;
        let call = |call_args: &[Arg]| -> Arg {
            let opts: Vec<Option<Arg>> = call_args.iter().cloned().map(Some).collect();
            self.call_lambda(&f, &opts)
        };
        Ok(match name {
            "MAP" => {
                let areas = args[..args.len() - 1]
                    .iter()
                    .map(|a| self.area(a))
                    .collect::<Result<Vec<Area>>>()?;
                let (rows, cols) = areas
                    .iter()
                    .fold((1, 1), |(r, c), a| (r.max(a.rows()), c.max(a.cols())));
                let mut cell = Vec::with_capacity(areas.len());
                self.build(rows, cols, |r, c| {
                    cell.clear();
                    for area in &areas {
                        // Single rows and columns stretch, as in arithmetic.
                        let ar = if area.rows() == 1 { 0 } else { r };
                        let ac = if area.cols() == 1 { 0 } else { c };
                        if ar >= area.rows() || ac >= area.cols() {
                            return Ok(Value::Error(CellError::NA));
                        }
                        cell.push(self.area_cell(area, ar, ac));
                    }
                    self.one_result(call(&cell))
                })?
            }
            "SCAN" => {
                let area = self.area(&args[1])?;
                let mut acc = args[0].clone();
                let (rows, cols) = (area.rows(), area.cols());
                if area.cells() > super::array::MAX_CELLS {
                    return Err(CellError::Num);
                }
                area.read_whole(true)?;
                let mut steps = Vec::with_capacity(area.cells() as usize);
                for r in 0..rows {
                    for c in 0..cols {
                        acc = call(&[acc, self.area_cell(&area, r, c)]);
                        steps.push(self.one_result(acc.clone())?);
                    }
                }
                Array::new(rows, cols, steps).into_value()
            }
            "BYROW" | "BYCOL" => {
                let area = self.area(&args[0])?;
                let (rows, cols) = (area.rows(), area.cols());
                if name == "BYROW" {
                    self.build(rows, 1, |r, _| {
                        self.one_result(call(&[self.area_arg(&area.part(r, 0, 1, cols))]))
                    })?
                } else {
                    self.build(1, cols, |_, c| {
                        self.one_result(call(&[self.area_arg(&area.part(0, c, rows, 1))]))
                    })?
                }
            }
            "MAKEARRAY" => {
                let (rows, cols) = (
                    self.arg_scalar(&args[0]).to_number()?,
                    self.arg_scalar(&args[1]).to_number()?,
                );
                if rows.fract() != 0. || cols.fract() != 0. || rows < 1. || cols < 1. {
                    return Err(CellError::Value);
                }
                if rows * cols > super::array::MAX_CELLS as f64 {
                    return Err(CellError::Num);
                }
                self.build(rows as u32, cols as u32, |r, c| {
                    self.one_result(call(&[
                        Arg::Value(Value::Number(f64::from(r) + 1.)),
                        Arg::Value(Value::Number(f64::from(c) + 1.)),
                    ]))
                })?
            }
            _ => return Err(CellError::Name),
        })
    }
}
