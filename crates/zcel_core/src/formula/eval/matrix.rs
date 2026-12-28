//! Matrix functions (MMULT, MDETERM, MINVERSE, MUNIT) and the regression
//! functions built on least squares (CORREL, PEARSON, RSQ, COVARIANCE,
//! SLOPE, INTERCEPT, STEYX, FORECAST, TREND, GROWTH, LINEST, LOGEST).

use super::array::{Area, Array};
use super::{Arg, Eval, Result, Value, goes_on, spend};
use crate::{CellError, CellValue};

/// A dense matrix, row-major.
#[derive(Debug, Clone)]
struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

impl Matrix {
    fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.; rows * cols],
        }
    }

    fn get(&self, r: usize, c: usize) -> f64 {
        self.data[r * self.cols + c]
    }

    fn set(&mut self, r: usize, c: usize, v: f64) {
        self.data[r * self.cols + c] = v;
    }

    fn multiply(&self, other: &Self) -> Option<Self> {
        if self.cols != other.rows {
            return None;
        }
        let mut out = Self::zeros(self.rows, other.cols);
        if out.data.is_empty() {
            return Some(out);
        }
        // Row by row of both, which memory gives much faster than columns.
        for (r, sums) in out.data.chunks_exact_mut(other.cols).enumerate() {
            if !goes_on() {
                return None;
            }
            for k in 0..self.cols {
                let by = self.get(r, k);
                let row = &other.data[k * other.cols..(k + 1) * other.cols];
                for (sum, v) in sums.iter_mut().zip(row) {
                    *sum += by * v;
                }
            }
        }
        Some(out)
    }

    /// Gaussian elimination with partial pivoting on `[self | rhs]`,
    /// returning the solution columns, or `None` for a singular matrix.
    fn solve(&self, rhs: &Self) -> Option<Self> {
        let n = self.rows;
        if n != self.cols || rhs.rows != n {
            return None;
        }
        let mut a = self.clone();
        let mut b = rhs.clone();
        for col in 0..n {
            let pivot =
                (col..n).max_by(|&i, &j| a.get(i, col).abs().total_cmp(&a.get(j, col).abs()))?;
            if a.get(pivot, col).abs() < 1e-300 {
                return None;
            }
            if pivot != col {
                for k in 0..n {
                    let (x, y) = (a.get(col, k), a.get(pivot, k));
                    a.set(col, k, y);
                    a.set(pivot, k, x);
                }
                for k in 0..b.cols {
                    let (x, y) = (b.get(col, k), b.get(pivot, k));
                    b.set(col, k, y);
                    b.set(pivot, k, x);
                }
            }
            let p = a.get(col, col);
            if !goes_on() {
                return None;
            }
            for r in 0..n {
                if r == col {
                    continue;
                }
                let factor = a.get(r, col) / p;
                if factor == 0. {
                    continue;
                }
                for k in 0..n {
                    let v = a.get(r, k) - factor * a.get(col, k);
                    a.set(r, k, v);
                }
                for k in 0..b.cols {
                    let v = b.get(r, k) - factor * b.get(col, k);
                    b.set(r, k, v);
                }
            }
        }
        let mut out = Self::zeros(n, b.cols);
        for r in 0..n {
            for k in 0..b.cols {
                out.set(r, k, b.get(r, k) / a.get(r, r));
            }
        }
        Some(out)
    }

    fn determinant(&self) -> Option<f64> {
        let n = self.rows;
        if n != self.cols {
            return None;
        }
        let mut a = self.clone();
        let mut det = 1.;
        for col in 0..n {
            let pivot =
                (col..n).max_by(|&i, &j| a.get(i, col).abs().total_cmp(&a.get(j, col).abs()))?;
            let p = a.get(pivot, col);
            if p == 0. {
                return Some(0.);
            }
            if pivot != col {
                for k in 0..n {
                    let (x, y) = (a.get(col, k), a.get(pivot, k));
                    a.set(col, k, y);
                    a.set(pivot, k, x);
                }
                det = -det;
            }
            det *= p;
            if !goes_on() {
                return None;
            }
            for r in col + 1..n {
                let factor = a.get(r, col) / p;
                for k in col..n {
                    let v = a.get(r, k) - factor * a.get(col, k);
                    a.set(r, k, v);
                }
            }
        }
        Some(det)
    }

    fn identity(n: usize) -> Self {
        let mut m = Self::zeros(n, n);
        for i in 0..n {
            m.set(i, i, 1.);
        }
        m
    }

    fn into_value(self) -> Result<Value> {
        let array = Array::build(self.rows as u32, self.cols as u32, |r, c| {
            Value::number(self.get(r as usize, c as usize))
        })?;
        Ok(array.into_value())
    }
}

/// A least-squares fit of `y` to columns of x values, as LINEST makes it.
#[derive(Debug, Clone)]
struct Fit {
    /// One for each variable: 0 for one that says nothing the others do
    /// not.
    coefficients: Vec<f64>,
    constant: f64,
    /// The diagonal of the inverse of the normal matrix, for the standard
    /// errors: one for each variable, then the constant's.
    spread: Vec<f64>,
    constant_spread: f64,
    /// The variables that were not left out as combinations of others.
    kept: usize,
}

/// How much of a column must be left once the columns before it are taken
/// out of it, for it not to be a combination of them.
const COLLINEAR: f64 = 1e-10;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Fits `y` to `columns` by orthogonalising them, the column with the most
/// left to say first. Of columns that are combinations of one another
/// that leaves out the ones Excel does. One that never changes is a
/// combination of the constant and goes too: Excel gives it a coefficient
/// of 0 but keeps counting it, and the errors it then reports are not
/// those of the fit it reports.
fn least_squares(columns: &[Vec<f64>], y: &[f64], with_constant: bool) -> Fit {
    let n = y.len();
    let vars = columns.len();
    let mean = |v: &[f64]| match with_constant {
        true => v.iter().sum::<f64>() / n as f64,
        false => 0.,
    };
    let means: Vec<f64> = columns.iter().map(|c| mean(c)).collect();
    let y_mean = mean(y);
    let mut left: Vec<Vec<f64>> = columns
        .iter()
        .zip(&means)
        .map(|(c, m)| c.iter().map(|v| v - m).collect())
        .collect();
    let mut y_left: Vec<f64> = y.iter().map(|v| v - y_mean).collect();
    let first: Vec<f64> = left.iter().map(|c| dot(c, c).sqrt()).collect();
    let largest = |c: &[f64]| c.iter().fold(0f64, |m, v| m.max(v.abs()));
    let flat: Vec<bool> = (0..vars)
        .map(|v| largest(&left[v]) <= 1e-14 * largest(&columns[v]))
        .collect();
    let mut waiting: Vec<usize> = (0..vars).filter(|v| !flat[*v]).collect();
    // The columns taken, in order, each with its unit vector's products
    // with the columns: the rows of the triangular factor.
    let mut taken: Vec<usize> = Vec::new();
    let mut factor = vec![vec![0.; vars]; vars];
    let mut targets = Vec::new();
    while taken.len() < n && goes_on() {
        let mut best: Option<(usize, f64)> = None;
        for (i, &v) in waiting.iter().enumerate() {
            let norm = dot(&left[v], &left[v]).sqrt();
            // Of two with as much left, the first.
            if norm > COLLINEAR * first[v] && best.is_none_or(|(_, b)| norm > b * (1. + 1e-9)) {
                best = Some((i, norm));
            }
        }
        let Some((i, _)) = best else { break };
        let v = waiting.remove(i);
        let row = taken.len();
        // Once more against those taken, for what rounding left of them.
        let mut unit = left[v].clone();
        for &t in &taken {
            let by = dot(&left[t], &unit);
            for (u, q) in unit.iter_mut().zip(&left[t]) {
                *u -= by * q;
            }
        }
        let norm = dot(&unit, &unit).sqrt();
        for u in &mut unit {
            *u /= norm;
        }
        factor[row][v] = norm;
        for &w in &waiting {
            let by = dot(&unit, &left[w]);
            factor[row][w] = by;
            for (l, u) in left[w].iter_mut().zip(&unit) {
                *l -= by * u;
            }
        }
        let by = dot(&unit, &y_left);
        targets.push(by);
        for (l, u) in y_left.iter_mut().zip(&unit) {
            *l -= by * u;
        }
        left[v] = unit;
        taken.push(v);
    }
    // Back through the triangle: for the targets, the coefficients; for
    // the unit vectors, the inverse of the factor.
    let rank = taken.len();
    let solve = |rhs: &[f64]| {
        let mut out = vec![0.; rank];
        for row in (0..rank).rev() {
            let known: f64 = (row + 1..rank)
                .map(|c| factor[row][taken[c]] * out[c])
                .sum();
            out[row] = (rhs[row] - known) / factor[row][taken[row]];
        }
        out
    };
    let mut coefficients = vec![0.; vars];
    for (v, c) in taken.iter().zip(solve(&targets)) {
        coefficients[*v] = c;
    }
    let mut spread = vec![0.; vars];
    let mut constant_spread = 1. / n as f64;
    for i in 0..rank {
        let mut unit = vec![0.; rank];
        unit[i] = 1.;
        let column = solve(&unit);
        for (v, c) in taken.iter().zip(&column) {
            spread[*v] += c * c;
        }
        let across: f64 = taken.iter().zip(&column).map(|(v, c)| means[*v] * c).sum();
        constant_spread += across * across;
    }
    let constant = y_mean - dot(&coefficients, &means);
    Fit {
        coefficients,
        constant,
        spread,
        constant_spread,
        kept: rank,
    }
}

/// Counts the steps of a calculation with matrices, and gives `#NUM!` for
/// one of more than a formula may take.
fn works(steps: usize) -> Result<()> {
    match spend(steps as u64) {
        true => Ok(()),
        false => Err(CellError::Num),
    }
}

impl Eval<'_> {
    /// Every cell of an area as a number; anything else is `#VALUE!`.
    fn matrix_of(&self, arg: &Arg) -> Result<Matrix> {
        let area = self.area(arg)?;
        area.read_whole(true)?;
        let mut m = Matrix::zeros(area.rows() as usize, area.cols() as usize);
        for r in 0..area.rows() {
            for c in 0..area.cols() {
                let v = match self.area_get(&area, r, c) {
                    Value::Number(n) => n,
                    Value::Error(e) => return Err(e),
                    _ => return Err(CellError::Value),
                };
                m.set(r as usize, c as usize, v);
            }
        }
        Ok(m)
    }

    pub(super) fn matrix(&self, name: &str, args: &[Arg]) -> Result<Value> {
        match name {
            "MMULT" => {
                // The error of a cell that is a whole argument comes before
                // the texts and errors of a matrix, unless an empty cell is
                // the argument before it (Excel 365, over COM, 2026-12-27).
                for arg in args {
                    if let Arg::Range(sheet, range) = arg
                        && range.start == range.end
                    {
                        match self.cells.value(*sheet, range.start) {
                            Some(CellValue::Error(e)) => return Err(*e),
                            None => break,
                            Some(_) => {}
                        }
                    }
                }
                let (a, b) = (self.matrix_of(&args[0])?, self.matrix_of(&args[1])?);
                works(a.rows * a.cols * b.cols / 4)?;
                a.multiply(&b).ok_or(CellError::Value)?.into_value()
            }
            "MDETERM" => {
                let m = self.matrix_of(&args[0])?;
                works(m.rows * m.rows * m.cols / 3)?;
                Ok(Value::number(m.determinant().ok_or(CellError::Value)?))
            }
            "MINVERSE" => {
                let m = self.matrix_of(&args[0])?;
                if m.rows != m.cols {
                    return Err(CellError::Value);
                }
                works(m.rows * m.rows * m.rows / 3)?;
                m.solve(&Matrix::identity(m.rows))
                    .ok_or(CellError::Num)?
                    .into_value()
            }
            "MUNIT" => {
                let n = self.arg_scalar(&args[0]).to_number()?.trunc();
                if n < 1. || n > 4096. {
                    return Err(CellError::Value);
                }
                Matrix::identity(n as usize).into_value()
            }
            _ => Err(CellError::Name),
        }
    }

    /// The numbers of an area in order, every cell required to be one.
    fn numbers_of(&self, arg: &Arg) -> Result<Vec<f64>> {
        let area = self.area(arg)?;
        area.read_whole(true)?;
        let mut out = Vec::with_capacity(area.cells() as usize);
        for r in 0..area.rows() {
            for c in 0..area.cols() {
                match self.area_get(&area, r, c) {
                    Value::Number(n) => out.push(n),
                    Value::Error(e) => return Err(e),
                    _ => return Err(CellError::Value),
                }
            }
        }
        Ok(out)
    }

    /// Two equally long lists of paired numbers; cells where either side
    /// is not a number are left out, as Excel's statistics do.
    pub(super) fn pairs(&self, a: &Arg, b: &Arg) -> Result<(Vec<f64>, Vec<f64>)> {
        let (x, y) = (self.area(a)?, self.area(b)?);
        if x.cells() != y.cells() {
            return Err(CellError::NA);
        }
        x.read_whole(true)?;
        let get = |area: &Area, i: u32| {
            let (r, c) = (i / area.cols(), i % area.cols());
            self.area_get(area, r, c)
        };
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for i in 0..x.rows() * x.cols() {
            match (get(&x, i), get(&y, i)) {
                (Value::Error(e), _) | (_, Value::Error(e)) => return Err(e),
                (Value::Number(a), Value::Number(b)) => {
                    xs.push(a);
                    ys.push(b);
                }
                _ => {}
            }
        }
        Ok((xs, ys))
    }

    pub(super) fn regression(&self, name: &str, args: &[Arg]) -> Result<Value> {
        match name {
            "CORREL" | "PEARSON" | "RSQ" | "COVARIANCE.S" | "COVARIANCE.P" | "COVAR" | "SLOPE"
            | "INTERCEPT" | "STEYX" => {
                // The y values come first for SLOPE, INTERCEPT, STEYX and RSQ.
                let (xs, ys) = match name {
                    "RSQ" | "SLOPE" | "INTERCEPT" | "STEYX" => {
                        let (ys, xs) = self.pairs(&args[0], &args[1])?;
                        (xs, ys)
                    }
                    _ => self.pairs(&args[0], &args[1])?,
                };
                let n = xs.len() as f64;
                if xs.is_empty() {
                    return Err(CellError::Div0);
                }
                let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
                let sxy: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
                let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
                let syy: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
                Ok(Value::number(match name {
                    "CORREL" | "PEARSON" | "RSQ" => {
                        if sxx == 0. || syy == 0. {
                            return Err(CellError::Div0);
                        }
                        let r = sxy / (sxx * syy).sqrt();
                        if name == "RSQ" { r * r } else { r }
                    }
                    "COVARIANCE.S" => {
                        if n < 2. {
                            return Err(CellError::Div0);
                        }
                        sxy / (n - 1.)
                    }
                    "COVARIANCE.P" | "COVAR" => sxy / n,
                    _ => {
                        if sxx == 0. {
                            return Err(CellError::Div0);
                        }
                        let slope = sxy / sxx;
                        match name {
                            "SLOPE" => slope,
                            "INTERCEPT" => my - slope * mx,
                            _ => {
                                if n < 3. {
                                    return Err(CellError::Div0);
                                }
                                ((syy - slope * sxy) / (n - 2.)).sqrt()
                            }
                        }
                    }
                }))
            }
            "FORECAST" | "FORECAST.LINEAR" => {
                let x = self.arg_scalar(&args[0]).to_number()?;
                let (ys, xs) = self.pairs(&args[1], &args[2])?;
                let n = xs.len() as f64;
                if xs.is_empty() {
                    return Err(CellError::NA);
                }
                let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
                let sxy: f64 = xs.iter().zip(&ys).map(|(a, b)| (a - mx) * (b - my)).sum();
                let sxx: f64 = xs.iter().map(|a| (a - mx).powi(2)).sum();
                if sxx == 0. {
                    return Err(CellError::Div0);
                }
                let slope = sxy / sxx;
                Ok(Value::number(my + slope * (x - mx)))
            }
            "TREND" | "GROWTH" | "LINEST" | "LOGEST" => self.fit(name, args),
            _ => Err(CellError::Name),
        }
    }

    /// LINEST, LOGEST, TREND and GROWTH: a least-squares fit of the known
    /// y values to one or more x variables, exponential for the latter
    /// two of each pair.
    fn fit(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let exponential = matches!(name, "GROWTH" | "LOGEST");
        let predict = matches!(name, "TREND" | "GROWTH");
        let y_area = self.area(&args[0])?;
        let mut ys = self.numbers_of(&args[0])?;
        let n = ys.len();
        if n == 0 {
            return Err(CellError::Value);
        }
        if exponential {
            if ys.iter().any(|y| *y <= 0.) {
                return Err(CellError::Num);
            }
            for y in &mut ys {
                *y = y.ln();
            }
        }
        // Known x: as many rows (or columns) as y, one column (or row) per
        // variable; left out, 1..n.
        let y_down = y_area.cols() == 1;
        let (xs, vars): (Matrix, usize) = match args.get(1) {
            Some(Arg::Value(Value::Blank)) | None => {
                let mut m = Matrix::zeros(n, 1);
                for i in 0..n {
                    m.set(i, 0, (i + 1) as f64);
                }
                (m, 1)
            }
            Some(arg) => {
                let x_area = self.area(arg)?;
                let x = self.numbers_of(arg)?;
                let (rows, cols) = (x_area.rows() as usize, x_area.cols() as usize);
                // Variables run across when y is a column, down when a row.
                let (points, vars, by_row) = if y_down || (rows == n && cols != n) {
                    (rows, cols, true)
                } else {
                    (cols, rows, false)
                };
                if points != n {
                    return Err(CellError::Ref);
                }
                let mut m = Matrix::zeros(n, vars);
                for i in 0..n {
                    for v in 0..vars {
                        let value = if by_row {
                            x[i * cols + v]
                        } else {
                            x[v * cols + i]
                        };
                        m.set(i, v, value);
                    }
                }
                (m, vars)
            }
        };
        let with_const = match args.get(if predict { 3 } else { 2 }) {
            Some(Arg::Value(Value::Blank)) | None => true,
            Some(a) => self.arg_scalar(a).to_bool()?,
        };
        let stats = !predict
            && match args.get(3) {
                Some(Arg::Value(Value::Blank)) | None => false,
                Some(a) => self.arg_scalar(a).to_bool()?,
            };
        let columns: Vec<Vec<f64>> = (0..vars)
            .map(|v| (0..n).map(|i| xs.get(i, v)).collect())
            .collect();
        works((2 * n * vars * vars + vars * vars * vars) / 3)?;
        let fit = least_squares(&columns, &ys, with_const);
        let coefficient = |v: usize| {
            if v < vars {
                fit.coefficients[v]
            } else {
                fit.constant
            }
        };
        if predict {
            // New x: as given, or the known x again.
            let (new_x, points, new_vars) = match args.get(2) {
                Some(Arg::Value(Value::Blank)) | None => (xs.clone(), n, vars),
                Some(arg) => {
                    let area = self.area(arg)?;
                    let values = self.numbers_of(arg)?;
                    let (rows, cols) = (area.rows() as usize, area.cols() as usize);
                    let (points, new_vars, by_row) = if vars == 1 {
                        (rows * cols, 1, true)
                    } else if cols == vars {
                        (rows, cols, true)
                    } else if rows == vars {
                        (cols, rows, false)
                    } else {
                        return Err(CellError::Ref);
                    };
                    let mut m = Matrix::zeros(points, new_vars);
                    for i in 0..points {
                        for v in 0..new_vars {
                            let value = if by_row {
                                values[i * new_vars + v]
                            } else {
                                values[v * points + i]
                            };
                            m.set(i, v, value);
                        }
                    }
                    (m, points, new_vars)
                }
            };
            if new_vars != vars {
                return Err(CellError::Ref);
            }
            let predicted: Vec<f64> = (0..points)
                .map(|i| {
                    let mut sum = if with_const { coefficient(vars) } else { 0. };
                    for v in 0..vars {
                        sum += coefficient(v) * new_x.get(i, v);
                    }
                    if exponential { sum.exp() } else { sum }
                })
                .collect();
            // Shaped like the new x (or the known y) ran.
            let down = match args.get(2) {
                Some(Arg::Value(Value::Blank)) | None => y_down,
                Some(arg) => self.area(arg)?.cols() as usize == vars || vars > 1,
            };
            let (rows, cols) = if down { (points, 1) } else { (1, points) };
            let array = Array::build(rows as u32, cols as u32, |r, c| {
                Value::number(predicted[(r + c) as usize])
            })?;
            return Ok(array.into_value());
        }
        // LINEST: coefficients from the last variable to the first, then
        // the constant; LOGEST exponentiates them.
        let shown = |v: f64| if exponential { v.exp() } else { v };
        let width = vars + 1;
        let mut rows: Vec<Vec<Value>> = Vec::new();
        let mut first = Vec::with_capacity(width);
        for v in (0..vars).rev() {
            first.push(Value::number(shown(coefficient(v))));
        }
        first.push(Value::number(if with_const {
            shown(coefficient(vars))
        } else if exponential {
            1.
        } else {
            0.
        }));
        rows.push(first);
        if stats {
            let fitted: Vec<f64> = (0..n)
                .map(|i| {
                    let mut sum = if with_const { coefficient(vars) } else { 0. };
                    for v in 0..vars {
                        sum += coefficient(v) * xs.get(i, v);
                    }
                    sum
                })
                .collect();
            let my = ys.iter().sum::<f64>() / n as f64;
            let ss_resid: f64 = ys.iter().zip(&fitted).map(|(y, f)| (y - f).powi(2)).sum();
            let ss_total: f64 = if with_const {
                ys.iter().map(|y| (y - my).powi(2)).sum()
            } else {
                ys.iter().map(|y| y.powi(2)).sum()
            };
            let ss_reg = ss_total - ss_resid;
            let df = n as f64 - (fit.kept + usize::from(with_const)) as f64;
            let r2 = if ss_total == 0. {
                1.
            } else {
                ss_reg / ss_total
            };
            let sey = if df > 0. { (ss_resid / df).sqrt() } else { 0. };
            // With no degrees of freedom left the fit goes through every
            // point, whatever rounding makes of the distance.
            let (ss_resid, ss_reg, r2, df) = if df > 0. {
                (ss_resid, ss_reg, r2, df)
            } else {
                (0., ss_total, 1., 0.)
            };
            let f = if df > 0. && ss_resid != 0. && fit.kept > 0 {
                (ss_reg / fit.kept as f64) / (ss_resid / df)
            } else {
                f64::NAN
            };
            let mut errors: Vec<Value> = (fit.spread.iter().rev())
                .map(|spread| Value::number(spread.sqrt() * sey))
                .collect();
            errors.push(if with_const {
                Value::number(fit.constant_spread.sqrt() * sey)
            } else {
                Value::Error(CellError::NA)
            });
            rows.push(errors);
            let pad = |mut row: Vec<Value>| {
                row.resize(width, Value::Error(CellError::NA));
                row
            };
            rows.push(pad(vec![Value::number(r2), Value::number(sey)]));
            rows.push(pad(vec![Value::number(f), Value::number(df)]));
            rows.push(pad(vec![Value::number(ss_reg), Value::number(ss_resid)]));
        }
        let array = Array::build(rows.len() as u32, width as u32, |r, c| {
            rows[r as usize][c as usize].clone()
        })?;
        Ok(array.into_value())
    }
}
