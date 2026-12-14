//! Trace Precedents, Trace Dependents and Trace Error: which arrows the
//! grid shows. The engine says what each formula reads
//! (`zcel_core/src/book/trace.rs`); a press adds the next level, as in
//! Excel. The arrows are nothing of the book's: they are not undone or
//! saved, and all go when a formula, a name, the lines or the sheets of
//! the book change, since they may then be wrong.

use std::collections::BTreeSet;

use zcel_core::{CellInput, CellRange, CellRef, CellValue, SheetId};

use super::{Change, GridState};

/// The most arrows one press adds: more are a blot, and slow to draw.
const MAX_ARROWS: usize = 2_000;

/// Where an arrow starts or ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceEnd {
    /// Cells of the sheet: several have a box round them, and the arrow
    /// is at the first.
    Cells(CellRange),
    /// Another sheet, shown by a picture of one beside the other end.
    Elsewhere,
}

/// An arrow from what is read to the formula that reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceArrow {
    pub from: TraceEnd,
    pub to: TraceEnd,
    /// Drawn red: an error comes this way.
    pub error: bool,
}

impl TraceArrow {
    fn new(from: TraceEnd, to: TraceEnd) -> Self {
        Self {
            from,
            to,
            error: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceDirection {
    Precedents,
    Dependents,
}

/// What was traced from one cell, a level for each press.
#[derive(Debug, Clone)]
struct Traced {
    sheet: SheetId,
    at: CellRef,
    direction: TraceDirection,
    levels: Vec<Vec<TraceArrow>>,
    /// The cells the next level starts from, for each level shown.
    fronts: Vec<Vec<CellRef>>,
    seen: BTreeSet<CellRef>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Traces {
    traced: Vec<Traced>,
    /// What Trace Error drew, by sheet.
    errors: Vec<(SheetId, Vec<TraceArrow>)>,
}

/// Why nothing was traced, in Excel's words as zcel's authors know them.
const NO_PRECEDENTS: &str = "The Trace Precedents command requires that the active cell contain \
                             a formula which includes a valid reference.";
const NO_DEPENDENTS: &str =
    "The Trace Dependents command found no formulas that refer to the active cell.";
const NO_ERROR: &str = "The active cell must contain an error value for this command to work.";

impl GridState {
    /// Shows the next level of what the active cell reads, or of what
    /// reads it. An error says that there is nothing to show at all;
    /// that there is no further level is no error.
    pub fn trace(&mut self, direction: TraceDirection) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let nothing = match direction {
            TraceDirection::Precedents => NO_PRECEDENTS,
            TraceDirection::Dependents => NO_DEPENDENTS,
        };
        let (sheet, at) = (self.sheet, self.active);
        let found = self
            .traces
            .traced
            .iter()
            .position(|t| (t.sheet, t.at, t.direction) == (sheet, at, direction));
        let mut traced = match found {
            Some(i) => self.traces.traced.remove(i),
            None => Traced {
                sheet,
                at,
                direction,
                levels: Vec::new(),
                fronts: vec![vec![at]],
                seen: BTreeSet::from([at]),
            },
        };
        let front = traced.fronts.last().cloned().unwrap_or_default();
        let (arrows, next) = match direction {
            TraceDirection::Precedents => self.read_by(&front, &mut traced.seen),
            TraceDirection::Dependents => self.readers_of(&front, &mut traced.seen),
        };
        if !arrows.is_empty() {
            traced.levels.push(arrows);
            traced.fronts.push(next);
        }
        if traced.levels.is_empty() {
            return Err(nothing);
        }
        self.traces.traced.push(traced);
        Ok(())
    }

    /// The arrows to the formulas in `cells` from what each reads, and
    /// the formulas among that, not `seen` before.
    fn read_by(
        &self,
        cells: &[CellRef],
        seen: &mut BTreeSet<CellRef>,
    ) -> (Vec<TraceArrow>, Vec<CellRef>) {
        let (mut arrows, mut next) = (Vec::new(), Vec::new());
        for &cell in cells {
            // A protected sheet keeps what a hidden formula reads to
            // itself.
            if self.formula_hidden(cell) {
                continue;
            }
            let to = TraceEnd::Cells(CellRange::single(cell));
            for (sheet, range) in self.book.direct_precedents(self.sheet, cell) {
                let from = if sheet == self.sheet {
                    for formula in self.book.formulas_shown_in(sheet, range) {
                        if seen.insert(formula) {
                            next.push(formula);
                        }
                    }
                    TraceEnd::Cells(range)
                } else {
                    TraceEnd::Elsewhere
                };
                let arrow = TraceArrow::new(from, to);
                // The sheets elsewhere share one picture.
                if arrows.last() != Some(&arrow) {
                    arrows.push(arrow);
                }
                if arrows.len() >= MAX_ARROWS {
                    return (arrows, next);
                }
            }
        }
        (arrows, next)
    }

    /// The arrows from `cells` to the formulas that read each, and those
    /// formulas' cells, not `seen` before.
    fn readers_of(
        &self,
        cells: &[CellRef],
        seen: &mut BTreeSet<CellRef>,
    ) -> (Vec<TraceArrow>, Vec<CellRef>) {
        let (mut arrows, mut next) = (Vec::new(), Vec::new());
        for &cell in cells {
            let from = TraceEnd::Cells(CellRange::single(cell));
            for (sheet, area) in self.book.direct_dependents(self.sheet, cell) {
                let to = if sheet == self.sheet {
                    if seen.insert(area.start) {
                        next.push(area.start);
                    }
                    TraceEnd::Cells(CellRange::single(area.start))
                } else {
                    TraceEnd::Elsewhere
                };
                let arrow = TraceArrow::new(from, to);
                if arrows.last() != Some(&arrow) {
                    arrows.push(arrow);
                }
                if arrows.len() >= MAX_ARROWS {
                    return (arrows, next);
                }
            }
        }
        (arrows, next)
    }

    /// Trace Error: red arrows back from the active cell along the cells
    /// the error comes through, and from the formula it starts in, blue
    /// ones to what that reads.
    pub fn trace_error(&mut self) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let is_error =
            |at: CellRef| matches!(self.book.get(self.sheet, at), Some(CellValue::Error(_)));
        if !is_error(self.active) {
            return Err(NO_ERROR);
        }
        let mut arrows = Vec::new();
        let mut seen = BTreeSet::from([self.active]);
        let mut cell = self.active;
        while arrows.len() < MAX_ARROWS {
            let (read, _) = self.read_by(&[cell], &mut BTreeSet::new());
            let source = read.iter().find_map(|arrow| match arrow.from {
                TraceEnd::Cells(range) => self
                    .book
                    .error_cells_in(self.sheet, range)
                    .into_iter()
                    .find(|at| !seen.contains(at)),
                TraceEnd::Elsewhere => None,
            });
            let Some(source) = source else {
                arrows.extend(read);
                break;
            };
            arrows.push(TraceArrow {
                error: true,
                ..TraceArrow::new(
                    TraceEnd::Cells(CellRange::single(source)),
                    TraceEnd::Cells(CellRange::single(cell)),
                )
            });
            seen.insert(source);
            cell = source;
        }
        if arrows.is_empty() {
            return Err(NO_PRECEDENTS);
        }
        self.traces.errors.push((self.sheet, arrows));
        Ok(())
    }

    /// Remove Arrows: all of them, on this sheet.
    pub fn remove_arrows(&mut self) {
        let sheet = self.sheet;
        self.traces.traced.retain(|t| t.sheet != sheet);
        self.traces.errors.retain(|(s, _)| *s != sheet);
    }

    /// Takes away the last level shown of what the active cell reads, or
    /// of what reads it.
    pub fn remove_trace_level(&mut self, direction: TraceDirection) {
        let here = (self.sheet, self.active, direction);
        self.traces.traced.retain_mut(|t| {
            if (t.sheet, t.at, t.direction) != here {
                return true;
            }
            t.levels.pop();
            if let Some(front) = t.fronts.pop() {
                for cell in front {
                    t.seen.remove(&cell);
                }
            }
            !t.levels.is_empty()
        });
    }

    /// The arrows of the sheet shown.
    pub fn trace_arrows(&self) -> Vec<TraceArrow> {
        let traced = self
            .traces
            .traced
            .iter()
            .filter(|t| t.sheet == self.sheet)
            .flat_map(|t| t.levels.iter().flatten().copied());
        let errors = self
            .traces
            .errors
            .iter()
            .filter(|(sheet, _)| *sheet == self.sheet)
            .flat_map(|(_, arrows)| arrows.iter().copied());
        traced.chain(errors).collect()
    }

    /// Takes every arrow away when `change`, just made or reversed, may
    /// have made one wrong.
    pub(super) fn settle_arrows(&mut self, change: &Change) {
        if self.traces.traced.is_empty() && self.traces.errors.is_empty() {
            return;
        }
        let formula = |(sheet, at, was): &(SheetId, CellRef, CellInput)| {
            self.book.is_formula(*sheet, *at)
                || match was {
                    CellInput::Typed(text) => text.starts_with('='),
                    CellInput::Number { .. } | CellInput::Rich(_) => false,
                    _ => true,
                }
        };
        if change.lines.is_some()
            || change.sheet.is_some()
            || change.batch.is_some()
            || change.table_made.is_some()
            || change.data.is_some()
            || !change.names.is_empty()
            || change.edits.iter().any(formula)
        {
            self.traces = Traces::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use TraceDirection::{Dependents, Precedents};
    use zcel_core::Axis;

    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn with(cells: &[(&str, &str)], active: &str) -> GridState {
        let mut s = state();
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at(active), false);
        s
    }

    /// The arrows as `F1:F2>G1`, `!` after a red one, `*` for another
    /// sheet.
    fn arrows(s: &GridState) -> Vec<String> {
        let end = |end: TraceEnd| match end {
            TraceEnd::Cells(r) if r.is_single() => r.start.to_string(),
            TraceEnd::Cells(r) => r.to_string(),
            TraceEnd::Elsewhere => "*".to_owned(),
        };
        let mut all: Vec<String> = s
            .trace_arrows()
            .iter()
            .map(|a| {
                format!(
                    "{}>{}{}",
                    end(a.from),
                    end(a.to),
                    if a.error { "!" } else { "" }
                )
            })
            .collect();
        all.sort();
        all
    }

    const CHAIN: [(&str, &str); 5] = [
        ("F1", "1"),
        ("F2", "2"),
        ("G1", "=SUM(F1:F2)"),
        ("H1", "=G1*2"),
        ("I1", "=H1+F1"),
    ];

    #[test]
    fn each_press_shows_one_level_more_and_removing_takes_one_back() {
        let mut s = with(&CHAIN, "I1");
        s.trace(Precedents).unwrap();
        assert_eq!(arrows(&s), ["F1>I1", "H1>I1"]);
        s.trace(Precedents).unwrap();
        assert_eq!(arrows(&s), ["F1>I1", "G1>H1", "H1>I1"]);
        s.trace(Precedents).unwrap();
        let all = ["F1:F2>G1", "F1>I1", "G1>H1", "H1>I1"];
        assert_eq!(arrows(&s), all);
        // No level is left, which is not refused.
        s.trace(Precedents).unwrap();
        assert_eq!(arrows(&s), all);
        s.remove_trace_level(Precedents);
        s.remove_trace_level(Precedents);
        assert_eq!(arrows(&s), ["F1>I1", "H1>I1"]);
        s.trace(Precedents).unwrap();
        assert_eq!(arrows(&s), ["F1>I1", "G1>H1", "H1>I1"]);
        s.remove_arrows();
        assert!(arrows(&s).is_empty());
    }

    #[test]
    fn dependents_are_followed_the_other_way() {
        let mut s = with(&CHAIN, "F1");
        assert_eq!(s.trace(Precedents), Err(NO_PRECEDENTS));
        s.trace(Dependents).unwrap();
        assert_eq!(arrows(&s), ["F1>G1", "F1>I1"]);
        s.trace(Dependents).unwrap();
        assert_eq!(arrows(&s), ["F1>G1", "F1>I1", "G1>H1"]);
        s.select(at("I1"), false);
        assert_eq!(s.trace(Dependents), Err(NO_DEPENDENTS));
    }

    #[test]
    fn another_sheet_is_one_arrow_from_elsewhere() {
        let mut s = with(&[("F1", "1")], "F1");
        let first = s.sheet();
        s.add_sheet();
        let name = s.book.sheet_name(first).to_owned();
        s.set_cell(at("B1"), &format!("='{name}'!F1+'{name}'!F2"))
            .unwrap();
        s.select(at("B1"), false);
        s.trace(Precedents).unwrap();
        assert_eq!(arrows(&s), ["*>B1"]);
        // They belong to their sheet.
        s.switch_sheet(first);
        assert!(arrows(&s).is_empty());
        s.select(at("F1"), false);
        s.trace(Dependents).unwrap();
        assert_eq!(arrows(&s), ["F1>*"]);
    }

    #[test]
    fn an_error_is_followed_to_where_it_starts() {
        let cells = [
            ("F1", "0"),
            ("G1", "=1/F1"),
            ("H1", "=G1+1"),
            ("I1", "=H1*2"),
        ];
        let mut s = with(&cells, "I1");
        s.trace_error().unwrap();
        assert_eq!(arrows(&s), ["F1>G1", "G1>H1!", "H1>I1!"]);
        s.select(at("F1"), false);
        assert_eq!(s.trace_error(), Err(NO_ERROR));
    }

    #[test]
    fn arrows_stay_for_a_value_and_go_for_a_formula_or_a_line() {
        // Typed, as only that is a step to undo.
        let typed = |s: &mut GridState, cell: &str, text: &str| {
            s.select(at(cell), false);
            s.type_text(text);
            assert!(s.commit());
        };
        let shown = || {
            let mut s = with(&CHAIN, "G1");
            s.trace(Precedents).unwrap();
            assert_eq!(arrows(&s), ["F1:F2>G1"]);
            s
        };
        let mut s = shown();
        typed(&mut s, "F1", "5");
        assert_eq!(arrows(&s), ["F1:F2>G1"]);
        typed(&mut s, "G1", "7");
        assert!(arrows(&s).is_empty());
        let mut s = shown();
        typed(&mut s, "K1", "=1");
        assert!(arrows(&s).is_empty());
        s.select(at("G1"), false);
        s.trace(Precedents).unwrap();
        s.undo();
        assert!(arrows(&s).is_empty());
        let mut s = shown();
        s.insert_lines(Axis::Rows).unwrap();
        assert!(arrows(&s).is_empty());
    }
}
