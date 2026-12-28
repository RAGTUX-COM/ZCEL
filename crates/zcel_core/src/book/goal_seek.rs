//! Goal Seek (Data > What-If Analysis > Goal Seek): one cell changed
//! until a formula reaches a value.
//!
//! [`goal_seek`] is the search alone, a function of the formula as a
//! function of the changing cell; [`Book::goal_seek`] runs it on a copy of
//! the book, so the book itself is untouched until the caller stores the
//! value found with [`Book::set_number`].
//!
//! Microsoft documents only that Goal Seek stops after the calculation
//! options' maximum iterations or once the result is within their maximum
//! change of the target. The search below is what Excel 365 does, found
//! by running `Range.GoalSeek` at many limits and reading the cell it
//! left (`tools/oracle/windows/make-goal-seek.ps1`); the tests replay
//! Excel's answers, the ones it gives up on included.
//!
//! - Every evaluation of the formula counts as an iteration, and Excel
//!   allows itself at least 100 whatever the option says.
//! - It first looks for a direction: the changing cell plus a hundredth
//!   of itself (0.01 from zero), then minus that, then both sides twice
//!   as far, both sides half as far, four times, a quarter, and so on,
//!   until the formula comes closer to the target.
//! - From there it follows the secant through the last two points it
//!   kept, never stepping more than twice the last step it kept (ten
//!   times, straight after the first hundredth).
//! - A step that does not come closer (or gives an error) is tried again
//!   at a half, a quarter and an eighth, then at 2, 4, 8 and 16 times,
//!   then at a 16th to a 128th, and so on in fours, shrinking and
//!   growing in turn, until one comes closer.
//! - When the iterations run out the changing cell is left at the last
//!   value tried, which is why a search that fails often leaves a number
//!   of absurd size.

use std::fmt;

use super::{Addr, Book, Cell, CellInput, Content};
use crate::{CellRef, CellValue, NumberFormat, SheetId};

/// The fewest evaluations Excel's Goal Seek allows itself, whatever the
/// maximum iterations option says.
const MIN_ITERATIONS: u32 = 100;

/// What a Goal Seek ended with.
#[derive(Debug, Clone, PartialEq)]
pub struct GoalSought {
    /// Whether the formula came within the maximum change of the target.
    /// When not, Excel says "Goal Seeking with Cell X may not have found
    /// a solution."
    pub found: bool,
    /// The value the changing cell is left with: the solution, or the
    /// last value tried.
    pub value: f64,
    /// What the formula gives for that value ("Current value" in Excel's
    /// status box); `None` when it gives an error or something that is
    /// not a number.
    pub result: Option<f64>,
    /// How many times the formula was computed.
    pub iterations: u32,
}

/// Searches for the `x` at which `f(x)` is within `max_change` of
/// `target`, starting from `start`, as Excel's Goal Seek does. `f` gives
/// `None` where the formula has no numeric value. `max_iterations` and
/// `max_change` are the calculation options' (see [`crate::CalcSettings`]).
///
/// `f(start)` must be a number; Excel refuses to seek otherwise, and this
/// reports no solution at `start`.
pub fn goal_seek(
    f: &mut dyn FnMut(f64) -> Option<f64>,
    start: f64,
    target: f64,
    max_iterations: u32,
    max_change: f64,
) -> GoalSought {
    let mut search = Search {
        f,
        target,
        max_change,
        left: max_iterations.max(MIN_ITERATIONS),
        iterations: 0,
        last: (start, None),
    };
    let Some(first) = search.f_at(start) else {
        return search.outcome(false);
    };
    search.iterations = 0;
    if search.near(first) {
        return search.outcome(true);
    }
    let found = search.run(start, first).is_some();
    search.outcome(found)
}

struct Search<'a> {
    f: &'a mut dyn FnMut(f64) -> Option<f64>,
    target: f64,
    max_change: f64,
    /// Evaluations still allowed.
    left: u32,
    iterations: u32,
    /// The last value tried and what the formula gave for it.
    last: (f64, Option<f64>),
}

/// What trying a value came to.
enum Tried {
    /// Within the maximum change of the target.
    Found,
    /// The iterations ran out.
    Spent,
    /// The formula's value there, if it has one.
    Value(Option<f64>),
}

impl Search<'_> {
    fn f_at(&mut self, x: f64) -> Option<f64> {
        let y = (self.f)(x).filter(|y| y.is_finite());
        self.last = (x, y);
        self.iterations += 1;
        y
    }

    fn near(&self, y: f64) -> bool {
        (y - self.target).abs() <= self.max_change
    }

    fn outcome(&self, found: bool) -> GoalSought {
        GoalSought {
            found,
            value: self.last.0,
            result: self.last.1,
            iterations: self.iterations,
        }
    }

    fn attempt(&mut self, x: f64) -> Tried {
        if self.left == 0 {
            return Tried::Spent;
        }
        self.left -= 1;
        match self.f_at(x) {
            Some(y) if self.near(y) => Tried::Found,
            y => Tried::Value(y),
        }
    }

    /// How far `y` is from the target; an error is as far as can be.
    fn miss(&self, y: Option<f64>) -> f64 {
        y.map_or(f64::INFINITY, |y| (y - self.target).abs())
    }

    /// `Some` when the target was reached, `None` when the iterations ran
    /// out first.
    fn run(&mut self, start: f64, first: f64) -> Option<()> {
        // Looking for a direction.
        let unit = if start == 0. { 0.01 } else { 0.01 * start };
        let start_miss = self.miss(Some(first));
        let mut offsets = Offsets::default();
        let (mut before, mut here, mut step, mut reach) = loop {
            let (offset, probe) = offsets.next();
            let x = start + offset * unit;
            match self.attempt(x) {
                Tried::Found => return Some(()),
                Tried::Spent => return None,
                Tried::Value(y) => {
                    let crossed = y.is_some_and(|y| {
                        (y - self.target).signum() != (first - self.target).signum()
                            && self.miss(Some(y)) <= start_miss
                    });
                    if self.miss(y) < start_miss || crossed {
                        let y = y.expect("an error is never closer");
                        break (
                            (start, first),
                            (x, y),
                            x - start,
                            if probe { 10. } else { 2. },
                        );
                    }
                }
            }
        };
        // Following the secant, a step at a time.
        loop {
            let limit = reach * step.abs();
            let secant = (self.target - here.1) * (here.0 - before.0) / (here.1 - before.1);
            let first_try = if secant.is_finite() && secant.abs() <= limit {
                secant
            } else if secant.is_finite() && secant != 0. {
                limit.copysign(secant)
            } else {
                limit.copysign(step)
            };
            let here_miss = self.miss(Some(here.1));
            let mut tries = Tries::new(first_try);
            loop {
                let by = tries.next();
                let x = here.0 + by;
                match self.attempt(x) {
                    Tried::Found => return Some(()),
                    Tried::Spent => return None,
                    Tried::Value(y) => {
                        if self.miss(y) < here_miss {
                            before = here;
                            here = (x, y.expect("an error is never closer"));
                            step = by;
                            reach = 2.;
                            break;
                        }
                    }
                }
            }
        }
    }
}

/// The offsets tried around the start, in hundredths of it: 1, -1, then
/// for each power of two both sides that far and both sides that near,
/// the side tried first changing every time.
#[derive(Default)]
struct Offsets {
    n: u32,
}

impl Offsets {
    /// The next offset, and whether it is one of the first two.
    fn next(&mut self) -> (f64, bool) {
        let n = self.n;
        self.n += 1;
        if n < 2 {
            return (if n == 0 { 1. } else { -1. }, true);
        }
        let k = (n - 2) / 4 + 1;
        let place = (n - 2) % 4;
        let far = 2f64.powi(k as i32);
        let near = far.recip();
        // Odd powers go +far, -far, -near, +near; even ones the reverse.
        let sign = if k % 2 == 1 { 1. } else { -1. };
        let offset = match place {
            0 => sign * far,
            1 => -sign * far,
            2 => -sign * near,
            _ => sign * near,
        };
        (offset, false)
    }
}

/// The steps tried from a point when the first does not come closer:
/// the step itself, its half, quarter and eighth, then 2, 4, 8 and 16
/// times it, then a 16th to a 128th, then 32 to 256 times, and so on.
struct Tries {
    first: f64,
    n: u32,
}

impl Tries {
    fn new(first: f64) -> Self {
        Self { first, n: 0 }
    }

    fn next(&mut self) -> f64 {
        let n = self.n;
        self.n += 1;
        let (group, place) = (n / 4, n % 4);
        // Groups shrink and grow in turn; each carries on where the last
        // of its kind stopped.
        let round = (group / 2 * 4 + place) as i32;
        let factor = if group % 2 == 0 {
            2f64.powi(-round)
        } else {
            2f64.powi(round + 1)
        };
        self.first * factor
    }
}

/// Why Goal Seek cannot start, as Excel's dialog refuses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalSeekError {
    /// The set cell does not hold a formula ("Cell must contain a
    /// formula").
    SetCellNotFormula,
    /// The set cell's formula does not give a number.
    SetCellNotNumber,
    /// The changing cell holds a formula, text or a logical value ("Cell
    /// must contain a value").
    ChangingCellNotValue,
    NoSuchSheet,
}

impl fmt::Display for GoalSeekError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SetCellNotFormula => "Cell must contain a formula",
            Self::SetCellNotNumber => "Cell must contain a formula which results in a number",
            Self::ChangingCellNotValue => "Cell must contain a value",
            Self::NoSuchSheet => "That sheet no longer exists",
        })
    }
}

impl std::error::Error for GoalSeekError {}

impl Book {
    /// Runs Goal Seek: looks for the number that, put in the cell
    /// `changing`, makes the formula in `set` give `target`, with the
    /// book's maximum iterations and maximum change (see
    /// [`Book::calc_settings`]). The book is not changed: store
    /// [`GoalSought::value`] with [`Book::set_number`] to leave the
    /// changing cell as Excel does, found or not (its status box then
    /// offers Cancel, which is an undo).
    ///
    /// Refused, as Excel refuses it, unless `set` holds a formula whose
    /// value is a number and `changing` holds a number or nothing.
    pub fn goal_seek(
        &self,
        set: (SheetId, CellRef),
        target: f64,
        changing: (SheetId, CellRef),
    ) -> Result<GoalSought, GoalSeekError> {
        let (set, changing) = (
            Addr {
                sheet: set.0,
                at: set.1,
            },
            Addr {
                sheet: changing.0,
                at: changing.1,
            },
        );
        if !self.contains_sheet(set.sheet) || !self.contains_sheet(changing.sheet) {
            return Err(GoalSeekError::NoSuchSheet);
        }
        let formula = self
            .cell(set)
            .filter(|c| c.formula().is_some())
            .ok_or(GoalSeekError::SetCellNotFormula)?;
        if !matches!(formula.value(), CellValue::Number(_)) {
            return Err(GoalSeekError::SetCellNotNumber);
        }
        let start = match self.cell(changing).map(|c| &c.content) {
            None => 0.,
            Some(Content::Value(CellValue::Number(n))) => *n,
            Some(_) => return Err(GoalSeekError::ChangingCellNotValue),
        };
        let mut scratch = self.clone();
        // What a calculation stopped before did not come to may be on the
        // way from one cell to the other.
        scratch.take_up_calculation();
        scratch.go_on_calculating();
        scratch.settings.automatic = true;
        scratch.settings.tables_on_request = false;
        let mut f = |x: f64| {
            scratch.store_number(changing, x, None);
            scratch.recalculate(&[changing]);
            match scratch.get(set.sheet, set.at) {
                Some(CellValue::Number(n)) => Some(*n),
                _ => None,
            }
        };
        Ok(goal_seek(
            &mut f,
            start,
            target,
            self.settings.max_iterations,
            self.settings.max_change,
        ))
    }

    /// Stores a number in a cell exactly, where typing it would keep
    /// fifteen digits: what Goal Seek leaves in its changing cell. The
    /// cell shows it in the format it had, also one its input implied
    /// (`5%`). Recalculates, and returns what the cell held, for
    /// [`Book::apply_inputs`] to put back.
    pub fn set_number(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        value: f64,
    ) -> Vec<(SheetId, CellRef, CellInput)> {
        if !self.contains_sheet(sheet) {
            return Vec::new();
        }
        let addr = Addr { sheet, at };
        let old = self
            .cell(addr)
            .map_or_else(|| CellInput::Typed(String::new()), Cell::to_input);
        let format = self.cell(addr).and_then(|c| c.implicit.clone());
        self.store_number(addr, value, format);
        self.recalculate_written(&[addr]);
        vec![(sheet, at, old)]
    }

    /// Replaces a cell with a number and the format its input implies,
    /// without recalculating.
    pub(super) fn store_number(&mut self, addr: Addr, value: f64, format: Option<NumberFormat>) {
        let value = CellValue::number(value);
        let text = value.to_string();
        self.write(addr, &text, Some((Content::Value(value), format)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_is_searched_on_both_sides_further_and_nearer() {
        let mut offsets = Offsets::default();
        let seen: Vec<f64> = (0..10).map(|_| offsets.next().0).collect();
        assert_eq!(seen, [1., -1., 2., -2., -0.5, 0.5, -4., 4., 0.25, -0.25]);
    }

    #[test]
    fn a_step_is_retried_smaller_then_larger_in_fours() {
        let mut tries = Tries::new(8.);
        let seen: Vec<f64> = (0..14).map(|_| tries.next()).collect();
        assert_eq!(
            seen,
            [
                8., 4., 2., 1., 16., 32., 64., 128., 0.5, 0.25, 0.125, 0.0625, 256., 512.
            ]
        );
    }

    #[test]
    fn a_linear_formula_is_solved_once_the_steps_reach_it() {
        let mut f = |x: f64| Some(2. * x + 3.);
        let sought = goal_seek(&mut f, 0., 11., 100, 0.001);
        assert!(sought.found);
        assert_eq!(sought.value, 4.);
        assert_eq!(sought.result, Some(11.));
        // 0.01, 0.11, 0.31, 0.71, 1.51 and 3.11, each step twice the last,
        // and then the secant's own step is in reach.
        assert_eq!(sought.iterations, 7);
    }

    #[test]
    fn the_book_is_left_alone_and_refusals_are_excels() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |c: &str| c.parse::<CellRef>().unwrap();
        book.set_input(s, at("A1"), "1").unwrap();
        book.set_input(s, at("B1"), "=A1^2").unwrap();
        book.set_input(s, at("C1"), "=A1&\"x\"").unwrap();
        book.set_input(s, at("D1"), "text").unwrap();
        let sought = book.goal_seek((s, at("B1")), 2., (s, at("A1"))).unwrap();
        assert!(sought.found);
        assert_eq!(book.get(s, at("A1")), Some(&CellValue::Number(1.)));
        let undo = book.set_number(s, at("A1"), sought.value);
        assert_eq!(
            book.get(s, at("A1")),
            Some(&CellValue::Number(sought.value))
        );
        assert_eq!(
            book.get(s, at("B1")),
            Some(&CellValue::Number(sought.result.unwrap()))
        );
        book.apply_inputs(&undo);
        assert_eq!(book.get(s, at("B1")), Some(&CellValue::Number(1.)));
        let refused = |set: &str, changing: &str| {
            book.goal_seek((s, at(set)), 2., (s, at(changing)))
                .unwrap_err()
        };
        assert_eq!(refused("A1", "A1"), GoalSeekError::SetCellNotFormula);
        assert_eq!(refused("Z9", "A1"), GoalSeekError::SetCellNotFormula);
        assert_eq!(refused("C1", "A1"), GoalSeekError::SetCellNotNumber);
        assert_eq!(refused("B1", "B1"), GoalSeekError::ChangingCellNotValue);
        assert_eq!(refused("B1", "D1"), GoalSeekError::ChangingCellNotValue);
        // An empty changing cell starts from zero.
        book.set_input(s, at("B2"), "=A2*2+3").unwrap();
        let sought = book.goal_seek((s, at("B2")), 11., (s, at("A2"))).unwrap();
        assert_eq!((sought.found, sought.value), (true, 4.));
    }
}
