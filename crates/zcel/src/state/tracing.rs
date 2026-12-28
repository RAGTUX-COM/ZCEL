//! Trace Precedents, Trace Dependents and Trace Error: which arrows the
//! grid shows. The engine says what each formula reads
//! (`zcel_core/src/book/trace.rs`); a press adds the next level, as in
//! Excel. The arrows are nothing of the book's: they are not undone or
//! saved, and all go when a formula, a name, the lines or the sheets of
//! the book change, since they may then be wrong.

use std::collections::BTreeSet;

use zcel_core::formula::quote_sheet_name;
use zcel_core::{CellInput, CellRange, CellRef, CellValue, SheetId, column_name};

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
            // Excel draws no arrow from a cell an array spills into to a
            // formula that reads the whole array (`F1#`), only from the
            // array's first cell.
            let array = self
                .book
                .spill_range(self.sheet, cell)
                .filter(|area| area.start != cell);
            for (sheet, area) in self.book.direct_dependents(self.sheet, cell) {
                if let Some(array) = array
                    && !self
                        .book
                        .direct_precedents(sheet, area.start)
                        .iter()
                        .any(|(on, read)| {
                            *on == self.sheet && read.contains(cell) && *read != array
                        })
                {
                    continue;
                }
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

    /// The cells on other sheets that `arrow` stands for, as Go To lists
    /// them when it is followed: what the formula at its head reads
    /// there, or the formulas there that read the cell at its tail.
    /// Empty for an arrow between cells of this sheet.
    pub fn arrow_elsewhere(&self, arrow: &TraceArrow) -> Vec<String> {
        let found = match (arrow.from, arrow.to) {
            (TraceEnd::Elsewhere, TraceEnd::Cells(to)) => {
                self.book.direct_precedents(self.sheet, to.start)
            }
            (TraceEnd::Cells(from), TraceEnd::Elsewhere) => {
                let mut readers = self.book.direct_dependents(self.sheet, from.start);
                // A formula that spills is gone to at its own cell.
                for (_, area) in &mut readers {
                    *area = CellRange::single(area.start);
                }
                readers
            }
            _ => Vec::new(),
        };
        let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
        found
            .into_iter()
            .filter(|(sheet, _)| *sheet != self.sheet)
            .map(|(sheet, range)| {
                let name = quote_sheet_name(self.book.sheet_name(sheet));
                if range.is_single() {
                    format!("{name}!{}", cell(range.start))
                } else {
                    format!("{name}!{}:{}", cell(range.start), cell(range.end))
                }
            })
            .collect()
    }

    /// Follows `arrow`, as a double-click on it does: selects the cells
    /// at its other end from `from`, the cell that was active, and those
    /// at its tail when `from` is at neither end. An arrow from or to
    /// another sheet selects nothing and gives the list to go to.
    pub fn follow_arrow(&mut self, arrow: &TraceArrow, from: CellRef) -> Vec<String> {
        match (arrow.from, arrow.to) {
            (TraceEnd::Cells(tail), TraceEnd::Cells(head)) => {
                if self.commit() {
                    self.select_range(if tail.contains(from) { head } else { tail });
                }
                Vec::new()
            }
            _ => self.arrow_elsewhere(arrow),
        }
    }

    /// Takes every arrow away when `change`, just made or reversed, may
    /// have made one wrong.
    pub(super) fn settle_arrows(&mut self, change: &Change) {
        if self.traces.traced.is_empty() && self.traces.errors.is_empty() {
            return;
        }
        let formula = |(sheet, at, was): &(SheetId, CellRef, CellInput)| {
            let mut was = was;
            while let CellInput::Quoted { input, .. } = was {
                was = input;
            }
            self.book.is_formula(*sheet, *at)
                || match was {
                    CellInput::Typed(text) => text.starts_with('='),
                    CellInput::Number { .. } | CellInput::Rich(_) | CellInput::Picture(_) => false,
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

    /// The sheets Excel 365 was asked about over COM (`ShowPrecedents`,
    /// `ShowDependents`, then `NavigateArrow` for every arrow and link).
    fn excels_sheets() -> GridState {
        let mut s = state();
        s.rename_sheet("Data").unwrap();
        let data = s.sheet();
        s.add_sheet();
        s.rename_sheet("Other").unwrap();
        let other = s.sheet();
        for (cell, input) in [("A1", "10"), ("A2", "20"), ("A3", "30")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.switch_sheet(data);
        s.define_name("Rate", None, "Data!$D$1").unwrap();
        for (cell, input) in [
            ("A1", "1"),
            ("A2", "2"),
            ("A3", "3"),
            ("A4", "4"),
            ("A5", "5"),
            ("D1", "0.5"),
            ("B1", "=A1*2"),
            ("B2", "=SUM(A1:A5)"),
            ("B3", "=B1+B2"),
            ("B4", "=A1+Other!A1+Other!B2"),
            ("B5", "=Rate*A2"),
            ("B6", "=SUM(A1:A3 A2:A5)"),
            ("B7", "=OFFSET(A1,1,0)"),
            ("B8", "=INDIRECT(\"A3\")"),
            ("B9", "=SUM(Other!A1:A3)"),
            ("B10", "=A1+A1"),
            ("C1", "=B3*2"),
            ("C3", "=C1+B1"),
            ("E1", "=SEQUENCE(3)"),
            ("F1", "=SUM(E1#)"),
            ("G1", "=E2+1"),
            ("H1", "=A1+$A$2+A$3"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.switch_sheet(other);
        s.set_cell(at("B2"), "=Data!A1*3").unwrap();
        s.set_cell(at("C1"), "=Data!B3+A1").unwrap();
        s
    }

    /// The far ends of the arrows one press draws at `cell` of the sheet
    /// called `sheet`, those on other sheets as Go To lists them.
    fn joined(s: &mut GridState, sheet: &str, cell: &str, direction: TraceDirection) -> String {
        let id = s.book.sheet_by_name(sheet).unwrap();
        s.switch_sheet(id);
        s.remove_arrows();
        s.select(at(cell), false);
        if s.trace(direction).is_err() {
            return String::new();
        }
        let mut ends = Vec::new();
        for arrow in s.trace_arrows() {
            let far = match direction {
                Precedents => arrow.from,
                Dependents => arrow.to,
            };
            match far {
                TraceEnd::Cells(r) if r.is_single() => ends.push(r.start.to_string()),
                TraceEnd::Cells(r) => ends.push(r.to_string()),
                TraceEnd::Elsewhere => ends.extend(
                    s.arrow_elsewhere(&arrow)
                        .into_iter()
                        .map(|text| text.replace('$', "")),
                ),
            }
        }
        ends.sort();
        ends.join(" ")
    }

    #[test]
    fn the_arrows_join_the_cells_excels_join() {
        let mut s = excels_sheets();
        // What Excel's arrows join, sorted.
        for (sheet, cell, excel) in [
            ("Data", "B1", "A1"),
            ("Data", "B2", "A1:A5"),
            ("Data", "B3", "B1 B2"),
            ("Data", "B4", "A1 Other!A1 Other!B2"),
            ("Data", "B5", "A2 D1"),
            ("Data", "B6", "A2:A3"),
            ("Data", "B7", "A1"),
            ("Data", "B8", ""),
            ("Data", "B9", "Other!A1:A3"),
            ("Data", "B10", "A1"),
            ("Data", "C1", "B3"),
            ("Data", "C3", "B1 C1"),
            ("Data", "E1", ""),
            ("Data", "F1", "E1:E3"),
            ("Data", "G1", "E2"),
            ("Data", "H1", "A1 A2 A3"),
            ("Other", "B2", "Data!A1"),
            ("Other", "C1", "A1 Data!B3"),
        ] {
            assert_eq!(joined(&mut s, sheet, cell, Precedents), excel, "{cell}");
        }
        for (sheet, cell, excel) in [
            ("Data", "A1", "B1 B10 B2 B4 B7 H1 Other!B2"),
            ("Data", "A2", "B2 B5 B6 H1"),
            ("Data", "A3", "B2 B6 H1"),
            ("Data", "B1", "B3 C3"),
            ("Data", "B3", "C1 Other!C1"),
            ("Data", "D1", "B5"),
            ("Data", "E1", "F1"),
            ("Data", "E2", "G1"),
            ("Data", "C3", ""),
            ("Other", "A1", "C1 Data!B4 Data!B9"),
            ("Other", "B2", "Data!B4"),
        ] {
            assert_eq!(joined(&mut s, sheet, cell, Dependents), excel, "{cell}");
        }
    }

    #[test]
    fn following_an_arrow_goes_to_its_other_end_or_lists_other_sheets() {
        let mut s = excels_sheets();
        let data = s.book.sheet_by_name("Data").unwrap();
        s.switch_sheet(data);
        s.select(at("B2"), false);
        s.trace(Precedents).unwrap();
        let arrow = s.trace_arrows()[0];
        // From the formula to the cells it reads, and back.
        assert!(s.follow_arrow(&arrow, at("B2")).is_empty());
        assert_eq!(s.selection().to_string(), "A1:A5");
        assert!(s.follow_arrow(&arrow, at("A3")).is_empty());
        assert_eq!(s.selection().to_string(), "B2");
        // From a cell at neither end, to the tail.
        assert!(s.follow_arrow(&arrow, at("K9")).is_empty());
        assert_eq!(s.selection().to_string(), "A1:A5");
        s.remove_arrows();
        s.select(at("B4"), false);
        s.trace(Precedents).unwrap();
        let elsewhere = s
            .trace_arrows()
            .into_iter()
            .find(|a| a.from == TraceEnd::Elsewhere)
            .unwrap();
        let list = s.follow_arrow(&elsewhere, at("B4"));
        assert_eq!(list, ["Other!$A$1", "Other!$B$2"]);
        assert_eq!(s.selection().to_string(), "B4");
        // Go To takes what it lists.
        s.go_to_reference(&list[1]).unwrap();
        assert_eq!(s.book.sheet_name(s.sheet()), "Other");
        assert_eq!(s.selection().to_string(), "B2");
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
