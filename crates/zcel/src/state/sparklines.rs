//! Sparklines in the grid: putting a group beside the selected numbers
//! and taking sparklines off cells, as undoable steps.

use zcel_core::formula::quote_sheet_name;
use zcel_core::{
    Book, CellRange, CellRef, MAX_COLS, MAX_ROWS, Sparkline, SparklineGroup, SparklineKind,
    SparklineRangeError, SparklineSnapshot,
};

use super::{Change, GridState};

/// A kind of point a sparkline group picks out: the check boxes of
/// Excel's Sparkline tab, in its Show group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparklinePoint {
    High,
    Low,
    Negative,
    First,
    Last,
    Markers,
}

impl SparklinePoint {
    /// Whether `group` picks these points out.
    pub fn is_shown(self, group: &SparklineGroup) -> bool {
        match self {
            Self::High => group.high,
            Self::Low => group.low,
            Self::Negative => group.negative,
            Self::First => group.first,
            Self::Last => group.last,
            Self::Markers => group.markers,
        }
    }

    fn set(self, group: &mut SparklineGroup, shown: bool) {
        *match self {
            Self::High => &mut group.high,
            Self::Low => &mut group.low,
            Self::Negative => &mut group.negative,
            Self::First => &mut group.first,
            Self::Last => &mut group.last,
            Self::Markers => &mut group.markers,
        } = shown;
    }
}

/// Sparklines to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct SparklineStep(SparklineSnapshot);

impl SparklineStep {
    /// Puts these sparklines back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        Self(book.restore_sparklines(self.0))
    }
}

impl GridState {
    /// Draws the selected numbers as sparklines of `kind`: one for each
    /// row of the selection, in the column to its right, or, for a
    /// selection one column wide, one below it. One undoable step.
    /// Returns how many were made.
    pub fn insert_sparklines(&mut self, kind: SparklineKind) -> Result<usize, String> {
        if !self.commit() {
            return Ok(0);
        }
        // Excel draws sparklines of one area.
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS.to_owned());
        }
        let range = self.selection();
        let sheet = quote_sheet_name(self.book.sheet_name(self.sheet));
        let reads = |range: CellRange| format!("{sheet}!{range}");
        let sparklines: Vec<Sparkline> = if range.cols() >= 2 {
            if range.end.col + 1 >= MAX_COLS {
                return Err("There is no column right of the selection for sparklines".to_owned());
            }
            (range.start.row..=range.end.row)
                .map(|row| Sparkline {
                    at: CellRef::new(row, range.end.col + 1),
                    formula: reads(CellRange::new(
                        CellRef::new(row, range.start.col),
                        CellRef::new(row, range.end.col),
                    )),
                })
                .collect()
        } else if range.rows() >= 2 {
            if range.end.row + 1 >= MAX_ROWS {
                return Err("There is no row below the selection for a sparkline".to_owned());
            }
            vec![Sparkline {
                at: CellRef::new(range.end.row + 1, range.start.col),
                formula: reads(range),
            }]
        } else {
            return Err("Select the numbers to draw as sparklines first".to_owned());
        };
        let count = sparklines.len();
        let before = self.book.sparkline_snapshot();
        self.book.add_sparkline_group(
            self.sheet,
            SparklineGroup {
                sparklines,
                ..SparklineGroup::new(kind)
            },
        );
        self.record_sparklines(before);
        Ok(count)
    }

    /// Takes the sparklines off the selected cells, as one undoable step.
    /// Says whether there were any.
    pub fn clear_sparklines(&mut self) -> bool {
        if !self.commit() {
            return false;
        }
        let before = self.book.sparkline_snapshot();
        let mut cleared = false;
        for area in self.areas() {
            cleared |= self.book.clear_sparklines(self.sheet, area);
        }
        self.record_sparklines(before);
        cleared
    }

    /// The group whose options the Sparkline Options dialog shows: that
    /// of the active cell's sparkline, else of the first in the
    /// selection.
    pub fn selected_sparkline_group(&self) -> Option<SparklineGroup> {
        let sheet = self.sheet;
        let group = self
            .book
            .sparkline_group_at(sheet, self.active())
            .or_else(|| {
                let sparklines = self.book.sparklines(sheet)?;
                let areas = self.areas();
                let found = areas
                    .into_iter()
                    .find_map(|a| sparklines.in_range(a).next());
                found.map(|(g, _)| g)
            })?;
        Some(group.clone())
    }

    /// Gives the groups of the selected sparklines `looks` (all but its
    /// sparklines), as Excel's Sparkline tab does, as one undoable step.
    /// A date range must be a range of cells as many as each sparkline
    /// reads.
    pub fn set_sparkline_looks(&mut self, looks: &SparklineGroup) -> Result<bool, String> {
        if !self.commit() {
            return Ok(false);
        }
        let sheet = self.sheet;
        if let Some(dates) = &looks.date_axis {
            let reads = |f: &str| self.book.chart_formula_reads_cells(sheet, f);
            if !reads(dates) {
                return Err(format!(
                    "\u{201c}{dates}\u{201d} is not a range of cells for the dates"
                ));
            }
            let count = |f: &str| self.book.chart_formula_cell_count(sheet, f);
            let wanted = count(dates);
            let selection = self.selection();
            let mismatched = self.book.sparklines(sheet).is_some_and(|s| {
                s.in_range(selection)
                    .any(|(g, _)| g.sparklines.iter().any(|s| count(&s.formula) != wanted))
            });
            if mismatched {
                return Err(
                    "The date range must have as many cells as each sparkline reads".to_owned(),
                );
            }
        }
        let before = self.book.sparkline_snapshot();
        let mut set = false;
        for area in self.areas() {
            set |= self.book.set_sparkline_looks(sheet, area, looks);
        }
        self.record_sparklines(before);
        Ok(set)
    }

    /// The Sparkline tab's Line, Column and Win/Loss: the groups of the
    /// selected sparklines become `kind`, the rest of their looks those
    /// of the selected group, as OK in Sparkline Options leaves them.
    /// One undoable step. Says whether there was a sparkline to change.
    pub fn set_sparkline_kind(&mut self, kind: SparklineKind) -> bool {
        let Some(mut looks) = self.selected_sparkline_group() else {
            return false;
        };
        looks.kind = kind;
        self.set_sparkline_looks(&looks) == Ok(true)
    }

    /// A check box of the Sparkline tab's Show group: the groups of the
    /// selected sparklines pick `point` out if the selected group did
    /// not, and stop if it did. One undoable step. Says whether there
    /// was a sparkline to change.
    pub fn toggle_sparkline_point(&mut self, point: SparklinePoint) -> bool {
        let Some(mut looks) = self.selected_sparkline_group() else {
            return false;
        };
        let shown = point.is_shown(&looks);
        point.set(&mut looks, !shown);
        self.set_sparkline_looks(&looks) == Ok(true)
    }

    /// Makes a change to the sparklines of this sheet one undoable step,
    /// returning what `change` said.
    fn sparkline_step(&mut self, change: impl FnOnce(&mut Self) -> bool) -> bool {
        if !self.commit() {
            return false;
        }
        let before = self.book.sparkline_snapshot();
        let changed = change(self);
        self.record_sparklines(before);
        changed
    }

    /// Makes `change` for every area selected; whether any changed.
    fn each_area(&mut self, mut change: impl FnMut(&mut Book, CellRange) -> bool) -> bool {
        let mut changed = false;
        for area in self.areas() {
            changed |= change(&mut self.book, area);
        }
        changed
    }

    /// Sparkline > Group: the selected sparklines join the active cell's
    /// group, taking its settings, as in Excel.
    pub fn group_sparklines(&mut self) -> bool {
        self.sparkline_step(|s| {
            let (sheet, active) = (s.sheet, s.active());
            s.each_area(|book, area| book.group_sparklines(sheet, area, active))
        })
    }

    /// Sparkline > Ungroup: each selected sparkline gets a group of its
    /// own with its group's settings.
    pub fn ungroup_sparklines(&mut self) -> bool {
        self.sparkline_step(|s| {
            let sheet = s.sheet;
            s.each_area(|book, area| book.ungroup_sparklines(sheet, area))
        })
    }

    /// Clear Selected Sparkline Groups: every group with a sparkline in
    /// the selection goes.
    pub fn clear_sparkline_groups(&mut self) -> bool {
        self.sparkline_step(|s| {
            let sheet = s.sheet;
            s.each_area(|book, area| book.clear_sparkline_groups(sheet, area))
        })
    }

    /// Gives the selected sparklines' groups style `style` of Excel's
    /// gallery.
    pub fn set_sparkline_style(&mut self, style: usize) -> bool {
        self.sparkline_step(|s| {
            let sheet = s.sheet;
            s.each_area(|book, area| book.set_sparkline_style(sheet, area, style))
        })
    }

    /// The cell whose sparkline the Edit Data commands work on: the
    /// active cell's, else the first in the selection.
    fn sparkline_cell(&self) -> Option<CellRef> {
        let sheet = self.sheet;
        if self.book.sparkline_group_at(sheet, self.active()).is_some() {
            return Some(self.active());
        }
        let sparklines = self.book.sparklines(sheet)?;
        let areas = self.areas();
        let found = areas
            .into_iter()
            .find_map(|a| sparklines.in_range(a).next());
        found.map(|(_, s)| s.at)
    }

    /// What Edit Data shows first: the data the selected sparkline's
    /// group reads and the cells it is drawn in, each as one range when
    /// it is one (else empty), and for that sparkline alone its data.
    pub fn sparkline_ranges(&self) -> Option<(String, String, String)> {
        let at = self.sparkline_cell()?;
        let group = self.book.sparkline_group_at(self.sheet, at)?;
        let own = group
            .sparklines
            .iter()
            .find(|s| s.at == at)?
            .formula
            .clone();
        let cells: Vec<CellRef> = group.sparklines.iter().map(|s| s.at).collect();
        let location = block(&cells).map(|r| r.to_string()).unwrap_or_default();
        // The data as one range when the ranges, all on one sheet, tile
        // a block in the order of the cells.
        let mut sheet_name = None;
        let mut parts = Vec::new();
        for s in &group.sparklines {
            let (prefix, range) = match s.formula.rsplit_once('!') {
                Some((p, r)) => (Some(p), r),
                None => (None, s.formula.as_str()),
            };
            if parts.is_empty() {
                sheet_name = prefix;
            } else if prefix != sheet_name {
                parts.clear();
                break;
            }
            match zcel_core::print::parse_range(range) {
                Some(r) => parts.push(r),
                None => {
                    parts.clear();
                    break;
                }
            }
        }
        let data = tiled(&parts)
            .map(|r| match sheet_name {
                Some(name) => format!("{name}!{r}"),
                None => r.to_string(),
            })
            .unwrap_or_default();
        let shown = |text: String| self.shown_reference(&text);
        Some((shown(data), shown(location), shown(own)))
    }

    /// Edit Group Location & Data: the selected sparkline's group is drawn
    /// in `location` reading `data`, as one undoable step; the sizes must
    /// match as Excel has them.
    pub fn edit_sparkline_group(&mut self, data: &str, location: &str) -> Result<(), String> {
        let Some(at) = self.sparkline_cell() else {
            return Err("Select a cell with a sparkline first".to_owned());
        };
        let (data, location) = (self.typed_range(data), self.typed_range(location));
        let name = self.book.sheet_name(self.sheet).to_owned();
        let location = zcel_core::print::parse_ranges(&location, |s| s.eq_ignore_ascii_case(&name))
            .and_then(|r| (r.len() == 1).then(|| r[0]))
            .ok_or_else(|| range_error(SparklineRangeError::Location))?;
        let mut outcome = Ok(());
        self.sparkline_step(|s| {
            outcome = s.book.edit_sparkline_group(s.sheet, at, &data, location);
            outcome.is_ok()
        });
        outcome.map_err(range_error)
    }

    /// Edit Single Sparkline's Data: the selected sparkline reads `data`,
    /// one row or column, as one undoable step.
    pub fn edit_sparkline_data(&mut self, data: &str) -> Result<(), String> {
        let Some(at) = self.sparkline_cell() else {
            return Err("Select a cell with a sparkline first".to_owned());
        };
        let data = self.typed_range(data);
        let mut outcome = Ok(());
        self.sparkline_step(|s| {
            outcome = s.book.edit_sparkline_data(s.sheet, at, &data);
            outcome.is_ok()
        });
        outcome.map_err(range_error)
    }

    pub(super) fn record_sparklines(&mut self, before: SparklineSnapshot) {
        self.record_sparklines_since(before, self.undo.len());
    }

    /// Makes a change to sparklines (from `before`) undoable: as part of
    /// the step pushed since the undo stack was `undo_len` long, or as a
    /// step of its own. Does nothing if the sparklines did not change.
    pub(super) fn record_sparklines_since(&mut self, before: SparklineSnapshot, undo_len: usize) {
        if self.book.sparkline_snapshot() == before {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.sparklines = Some(SparklineStep(before));
            return;
        }
        self.revision += 1;
        self.push_change(Change {
            sparklines: Some(SparklineStep(before)),
            ..Change::at(self.view())
        });
    }
}

/// The range `cells` fill exactly, when they are one row or column of
/// cells without gaps.
fn block(cells: &[CellRef]) -> Option<CellRange> {
    let first = *cells.first()?;
    let range = cells.iter().fold(CellRange::single(first), |r, &c| {
        r.union(&CellRange::single(c))
    });
    let line = range.rows() == 1 || range.cols() == 1;
    let count = u64::from(range.rows()) * u64::from(range.cols());
    (line && count == cells.len() as u64).then_some(range)
}

/// The block `parts` tile, each a whole row (or each a whole column) of
/// it, in order.
fn tiled(parts: &[CellRange]) -> Option<CellRange> {
    let first = *parts.first()?;
    let whole = parts.iter().fold(first, |r, p| r.union(p));
    let rows = parts.iter().enumerate().all(|(i, p)| {
        p.start.col == whole.start.col
            && p.end.col == whole.end.col
            && p.rows() == 1
            && p.start.row == whole.start.row + i as u32
    });
    let cols = parts.iter().enumerate().all(|(i, p)| {
        p.start.row == whole.start.row
            && p.end.row == whole.end.row
            && p.cols() == 1
            && p.start.col == whole.start.col + i as u32
    });
    let count = parts.len() as u32;
    (rows && whole.rows() == count || cols && whole.cols() == count || count == 1).then_some(whole)
}

/// What is wrong with the ranges typed for sparklines, in words.
fn range_error(error: SparklineRangeError) -> String {
    match error {
        SparklineRangeError::NoSparkline => "Select a cell with a sparkline first",
        SparklineRangeError::Location => {
            "The location must be one row or one column of cells on this sheet"
        }
        SparklineRangeError::Data => "The data range is not a range of cells",
        SparklineRangeError::NotOneLine => {
            "A sparkline\u{2019}s data must be one row or one column of cells"
        }
        SparklineRangeError::Mismatch => {
            "The data range must have as many rows or columns as the location has cells"
        }
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn cells(state: &GridState) -> Vec<(String, String)> {
        state
            .book
            .sparklines(state.sheet())
            .unwrap()
            .groups()
            .iter()
            .flat_map(|g| &g.sparklines)
            .map(|s| (s.at.to_string(), s.formula.clone()))
            .collect()
    }

    #[test]
    fn sparklines_go_beside_rows_or_below_a_column_and_are_undone() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        assert!(state.insert_sparklines(SparklineKind::Line).is_err());
        state.select(at("D3"), true);
        assert_eq!(state.insert_sparklines(SparklineKind::Column), Ok(2));
        assert_eq!(
            cells(&state),
            [
                ("E2".to_owned(), "Sheet1!B2:D2".to_owned()),
                ("E3".to_owned(), "Sheet1!B3:D3".to_owned())
            ]
        );
        state.select(at("B2"), false);
        state.select(at("B6"), true);
        assert_eq!(state.insert_sparklines(SparklineKind::Line), Ok(1));
        assert_eq!(
            cells(&state)[2],
            ("B7".to_owned(), "Sheet1!B2:B6".to_owned())
        );
        state.undo();
        assert_eq!(cells(&state).len(), 2);
        state.select(at("E2"), false);
        assert!(state.clear_sparklines());
        assert!(!state.clear_sparklines());
        assert_eq!(cells(&state).len(), 1);
        state.undo();
        state.undo();
        assert!(cells(&state).is_empty());
        state.redo();
        assert_eq!(cells(&state).len(), 2);
        // A sheet name that needs quotes gets them.
        state.book.rename_sheet(state.sheet(), "Q1 data").unwrap();
        state.select(at("A9"), false);
        state.select(at("C9"), true);
        state.insert_sparklines(SparklineKind::WinLoss).unwrap();
        assert_eq!(cells(&state).last().unwrap().1, "'Q1 data'!A9:C9");
    }

    #[test]
    fn options_go_to_the_selected_groups_and_a_date_range_must_fit() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        state.select(at("D3"), true);
        state.insert_sparklines(SparklineKind::Line).unwrap();
        state.select(at("A1"), false);
        assert_eq!(state.selected_sparkline_group(), None);
        // The active cell's group, or the first in the selection.
        state.select(at("E3"), true);
        let mut looks = state.selected_sparkline_group().unwrap();
        assert_eq!(looks.sparklines.len(), 2);

        looks.kind = SparklineKind::Column;
        looks.markers = true;
        looks.date_axis = Some("Sheet1!B1:D1".to_owned());
        assert_eq!(state.set_sparkline_looks(&looks), Ok(true));
        let group = state.selected_sparkline_group().unwrap();
        assert_eq!(group.kind, SparklineKind::Column);
        assert!(group.markers);
        assert_eq!(group.date_axis.as_deref(), Some("Sheet1!B1:D1"));
        assert_eq!(group.sparklines.len(), 2, "the sparklines stay");

        // Dates must be cells, as many as each sparkline reads.
        looks.date_axis = Some("Sheet1!B1:E1".to_owned());
        assert!(state.set_sparkline_looks(&looks).is_err());
        looks.date_axis = Some("SUM(1)".to_owned());
        assert!(state.set_sparkline_looks(&looks).is_err());

        state.undo();
        let group = state.selected_sparkline_group().unwrap();
        assert_eq!(group.kind, SparklineKind::Line);
        assert_eq!(group.date_axis, None);
    }

    #[test]
    fn group_ungroup_and_clear_groups_are_undoable_steps_on_the_selection() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        state.select(at("D3"), true);
        state.insert_sparklines(SparklineKind::Line).unwrap();
        state.select(at("B5"), false);
        state.select(at("D5"), true);
        state.insert_sparklines(SparklineKind::Column).unwrap();
        let groups =
            |state: &GridState| state.book.sparklines(state.sheet()).unwrap().groups().len();
        assert_eq!(groups(&state), 2);

        // Grouped from E5: one group, the columns' kind.
        state.select(at("E5"), false);
        state.select(at("E2"), true);
        assert!(state.group_sparklines());
        assert_eq!(groups(&state), 1);
        assert_eq!(
            state.selected_sparkline_group().unwrap().kind,
            SparklineKind::Column
        );
        assert!(!state.group_sparklines(), "nothing left to group");
        state.select(at("E3"), false);
        assert!(state.ungroup_sparklines());
        assert_eq!(groups(&state), 2);
        state.undo();
        assert_eq!(groups(&state), 1);
        state.undo();
        assert_eq!(groups(&state), 2);

        state.select(at("E2"), false);
        assert!(state.set_sparkline_style(13));
        assert_eq!(
            state
                .selected_sparkline_group()
                .unwrap()
                .colors
                .series
                .theme(),
            Some((5, 0.))
        );
        assert!(state.clear_sparkline_groups());
        assert_eq!(groups(&state), 1);
        state.undo();
        assert_eq!(groups(&state), 2);
    }

    #[test]
    fn edit_data_shows_the_groups_ranges_and_refuses_sizes_that_do_not_match() {
        let mut state = GridState::new(Book::new());
        state.select(at("B2"), false);
        state.select(at("D3"), true);
        state.insert_sparklines(SparklineKind::Line).unwrap();
        state.select(at("E3"), false);
        assert_eq!(
            state.sparkline_ranges(),
            Some((
                "Sheet1!B2:D3".to_owned(),
                "E2:E3".to_owned(),
                "Sheet1!B3:D3".to_owned()
            ))
        );
        assert!(state.edit_sparkline_group("B2:D4", "E2:E3").is_err());
        assert!(state.edit_sparkline_group("B2:D3", "E2:F3").is_err());
        assert!(state.edit_sparkline_group("B2:D3", "Other!E2:E3").is_err());
        assert_eq!(state.edit_sparkline_group("B2:D4", "$G$2:$G$4"), Ok(()));
        assert_eq!(
            cells(&state),
            [
                ("G2".to_owned(), "Sheet1!B2:D2".to_owned()),
                ("G3".to_owned(), "Sheet1!B3:D3".to_owned()),
                ("G4".to_owned(), "Sheet1!B4:D4".to_owned()),
            ]
        );
        state.select(at("G4"), false);
        assert!(state.edit_sparkline_data("B4:C5").is_err());
        assert_eq!(state.edit_sparkline_data("B9:H9"), Ok(()));
        assert_eq!(cells(&state)[2].1, "Sheet1!B9:H9");
        state.undo();
        state.undo();
        assert_eq!(cells(&state)[0].0, "E2");
        state.select(at("A1"), false);
        assert!(state.edit_sparkline_data("B9:H9").is_err());
    }

    #[test]
    fn the_tabs_kind_and_point_commands_change_the_selected_groups_and_are_undone() {
        let mut state = GridState::new(Book::new());
        state.select(at("A1"), false);
        assert!(!state.set_sparkline_kind(SparklineKind::Column));
        assert!(!state.toggle_sparkline_point(SparklinePoint::High));
        state.select(at("B2"), false);
        state.select(at("D3"), true);
        state.insert_sparklines(SparklineKind::Line).unwrap();
        state.select(at("E2"), false);

        assert!(state.set_sparkline_kind(SparklineKind::WinLoss));
        let group = state.selected_sparkline_group().unwrap();
        assert_eq!(group.kind, SparklineKind::WinLoss);
        assert_eq!(group.sparklines.len(), 2, "the sparklines stay");
        state.undo();
        assert_eq!(
            state.selected_sparkline_group().unwrap().kind,
            SparklineKind::Line
        );
        state.redo();
        assert_eq!(
            state.selected_sparkline_group().unwrap().kind,
            SparklineKind::WinLoss
        );

        let points = [
            SparklinePoint::High,
            SparklinePoint::Low,
            SparklinePoint::Negative,
            SparklinePoint::First,
            SparklinePoint::Last,
            SparklinePoint::Markers,
        ];
        for point in points {
            let shown = |s: &GridState| point.is_shown(&s.selected_sparkline_group().unwrap());
            assert!(!shown(&state), "{point:?} starts off");
            assert!(state.toggle_sparkline_point(point));
            assert!(shown(&state), "{point:?} turns on");
            // Only that point changed.
            let group = state.selected_sparkline_group().unwrap();
            let on = points.iter().filter(|p| p.is_shown(&group)).count();
            assert_eq!(on, 1, "{point:?} alone is on");
            assert!(state.toggle_sparkline_point(point));
            assert!(!shown(&state), "{point:?} turns off");
            state.undo();
            assert!(shown(&state), "undo puts {point:?} back on");
            state.undo();
            assert!(!shown(&state), "and a second takes it off");
        }
        assert_eq!(
            state.selected_sparkline_group().unwrap().kind,
            SparklineKind::WinLoss,
            "the kind is left alone"
        );
    }
}
