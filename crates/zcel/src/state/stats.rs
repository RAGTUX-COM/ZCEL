//! What the status bar says about the selection: how many cells it holds
//! and what its numbers add up to, worked out once per selection and
//! state of the sheet rather than on every frame.

use zcel_core::{CellRange, CellValue, SheetId};

use super::GridState;

/// Selections up to this many cells are summed as soon as they are
/// asked about; larger ones are worth waiting for the selection to
/// settle, since a drag changes it on every mouse move.
pub const STATS_AT_ONCE_CELLS: u64 = 20_000;

/// Counts and sums over the selected cells that hold something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionStats {
    /// Cells holding anything.
    pub count: usize,
    /// Cells holding a number.
    pub numbers: usize,
    /// Whether a cell holds an error, which its sum would be too.
    pub errors: bool,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
}

/// The statistics last worked out, and what they are of.
#[derive(Debug, Default)]
pub(super) struct StatsCache {
    key: Option<(u64, SheetId, Vec<CellRange>)>,
    stats: Option<SelectionStats>,
}

impl GridState {
    fn stats_key(&self) -> (u64, SheetId, Vec<CellRange>) {
        (self.revision, self.sheet, self.areas())
    }

    /// Whether the selection is small enough to sum without waiting.
    pub fn stats_are_cheap(&self) -> bool {
        let cells = |a: CellRange| u64::from(a.rows()) * u64::from(a.cols());
        self.areas().into_iter().map(cells).sum::<u64>() <= STATS_AT_ONCE_CELLS
    }

    /// The statistics of the selection if they have been worked out for
    /// it as it is now.
    pub fn known_selection_stats(&self) -> Option<SelectionStats> {
        let cache = self.stats.borrow();
        (cache.key == Some(self.stats_key()))
            .then_some(cache.stats)
            .flatten()
    }

    /// The statistics of the selection, worked out now unless they are
    /// known: a pass over the selected cells that hold something.
    pub fn selection_stats(&self) -> SelectionStats {
        if let Some(stats) = self.known_selection_stats() {
            return stats;
        }
        let mut stats = SelectionStats {
            count: 0,
            numbers: 0,
            errors: false,
            sum: 0.,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        };
        // Every area selected counts; a cell in two of them counts twice,
        // as it does for Excel.
        for area in self.areas() {
            for (_, value) in self.values_in(area) {
                stats.count += 1;
                stats.errors |= matches!(value, CellValue::Error(_));
                if let CellValue::Number(n) = value {
                    stats.numbers += 1;
                    stats.sum += n;
                    stats.min = stats.min.min(*n);
                    stats.max = stats.max.max(*n);
                }
            }
        }
        *self.stats.borrow_mut() = StatsCache {
            key: Some(self.stats_key()),
            stats: Some(stats),
        };
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn stats_follow_the_selection_and_the_cells() {
        let mut s = GridState::new(Book::new());
        s.set_cell(at("A1"), "1").unwrap();
        s.set_cell(at("A2"), "5").unwrap();
        s.set_cell(at("A3"), "text").unwrap();
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        assert!(s.known_selection_stats().is_none());
        let stats = s.selection_stats();
        assert_eq!(
            (stats.count, stats.numbers, stats.sum, stats.min, stats.max),
            (3, 2, 6., 1., 5.)
        );
        assert_eq!(s.known_selection_stats(), Some(stats));

        s.select(at("A2"), true);
        assert!(s.known_selection_stats().is_none(), "another selection");
        assert_eq!(s.selection_stats().sum, 6.);

        s.type_text("9");
        s.commit();
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        assert!(s.known_selection_stats().is_none(), "the cells changed");
        assert_eq!(s.selection_stats().sum, 14.);
    }

    #[test]
    fn whole_columns_wait_and_small_selections_do_not() {
        let mut s = GridState::new(Book::new());
        s.select(at("A1"), false);
        s.select(at("D100"), true);
        assert!(s.stats_are_cheap());
        s.select_columns(2, false);
        assert!(!s.stats_are_cheap());
    }
}
