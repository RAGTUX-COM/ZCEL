//! Data > Forecast Sheet over the grid: which ranges it starts from, what
//! it offers for them, and the sheet added as one undoable step.

use std::sync::Arc;

use zcel_core::{
    Anchor, Book, CellRange, CellRef, CellValue, DrawingKind, Follows, ForecastDefaults,
    ForecastSheet, Marker, SheetId, format_general,
};

use super::drawings::{CHART_SIZE, Rect};
use super::{GridState, SheetStep};

/// A forecast's chart is this much larger than others: it has a sheet to
/// itself.
const LARGER: f32 = 1.5;

/// The ranges a forecast is made of.
pub type ForecastRanges = ((SheetId, CellRange), (SheetId, CellRange));

/// A forecast sheet to make, with the book as it was when it was asked
/// for: made on a copy of it, which may be on another thread.
#[derive(Debug)]
pub struct ForecastJob {
    ask: ForecastSheet,
    book: Book,
    revision: u64,
}

/// The sheet made, in the job's copy of the book.
#[derive(Debug)]
pub struct ForecastMade {
    job: ForecastJob,
    sheet: SheetId,
    chart: Option<zcel_core::chart::Chart>,
    place: CellRef,
}

impl ForecastJob {
    /// Adds the sheet and works its formulas out, calling `watch` with the
    /// share of the work that is done; `None` once that says to stop. The
    /// error is the message for the dialog.
    pub fn run(
        mut self,
        watch: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<ForecastMade>, String> {
        let made = (self.book.add_forecast_sheet_watched(&self.ask, watch))
            .map_err(|e| format!("{e}."))?;
        Ok(made.map(|(sheet, chart, place)| ForecastMade {
            job: self,
            sheet,
            chart,
            place,
        }))
    }
}

fn absolute(range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", zcel_core::column_name(at.col), at.row + 1);
    format!("{}:{}", cell(range.start), cell(range.end))
}

impl GridState {
    /// The timeline and values the dialog starts with: the two areas
    /// selected, or the first two columns (or rows) of the selection, or
    /// of the cells round a single one.
    pub fn forecast_ranges(&self) -> Option<(String, String)> {
        if let [timeline, values] = self.areas()[..] {
            return Some((absolute(timeline), absolute(values)));
        }
        if self.several_areas() {
            return None;
        }
        let mut range = self.selection();
        if range.is_single() {
            range = self.book.current_region(self.sheet, range.start);
        }
        let (mut first, mut second) = (range, range);
        // Side by side, unless the series runs across.
        if range.cols() >= 2 && (range.rows() >= range.cols() || range.rows() > 2) {
            first.end.col = range.start.col;
            second.start.col += 1;
            second.end.col = second.start.col;
        } else if range.rows() >= 2 && range.cols() >= 2 {
            first.end.row = range.start.row;
            second.start.row += 1;
            second.end.row = second.start.row;
        } else {
            return None;
        }
        Some((absolute(first), absolute(second)))
    }

    /// The range typed as `text`.
    pub fn forecast_range(&self, text: &str) -> Option<(SheetId, CellRange)> {
        let text = text.trim();
        self.reference_target(text.strip_prefix('=').unwrap_or(text))
            .1
    }

    pub fn forecast_offer(&self, ranges: ForecastRanges) -> Result<ForecastDefaults, String> {
        self.book
            .forecast_defaults(ranges.0, ranges.1)
            .map_err(|e| format!("{e}."))
    }

    /// A date or number of the timeline as its cells show them.
    pub fn forecast_date(&self, timeline: (SheetId, CellRange), n: f64) -> String {
        let (sheet, range) = timeline;
        self.book
            .format_at(sheet, range.end)
            .filter(|f| f.is_date())
            .map_or_else(
                || format_general(n),
                |f| f.format_in(n, self.book.date_system()),
            )
    }

    /// The date or number typed as `text`.
    pub fn typed_number(&self, text: &str) -> Option<f64> {
        match CellValue::parse_input_in(text.trim(), self.book.date_system()) {
            Some((CellValue::Number(n), _)) => Some(n),
            _ => None,
        }
    }

    /// Makes ready what adds the forecast sheet; `None` when the workbook
    /// does not allow it and says so itself.
    pub fn prepare_forecast(&mut self, ask: ForecastSheet) -> Option<ForecastJob> {
        (!self.refuse_structure() && self.commit()).then(|| ForecastJob {
            ask,
            book: self.book.clone(),
            revision: self.revision,
        })
    }

    /// Takes the book a forecast sheet was added to, places its chart and
    /// shows it, as one undoable step. Gives back what was asked when the
    /// workbook was changed meanwhile, in another of its windows: the
    /// sheet has to be made again.
    pub fn finish_forecast(&mut self, made: ForecastMade) -> Option<ForecastSheet> {
        let ForecastMade {
            job,
            sheet,
            chart,
            place,
        } = made;
        if job.revision != self.revision {
            return Some(job.ask);
        }
        let view = self.view();
        let mut book = job.book;
        book.look_as(&self.book);
        self.book = book;
        self.switch_sheet(sheet);
        if let Some(chart) = chart {
            let chart = zcel_io::chart_in_its_style(&chart, &self.book, sheet);
            let zoom = self.zoom();
            let rect = Rect {
                x: self.col_span(0, place.col),
                y: self.row_span(0, place.row),
                w: CHART_SIZE.0 * LARGER * zoom,
                h: CHART_SIZE.1 * LARGER * zoom,
            };
            let like = Anchor::TwoCell {
                from: Marker::default(),
                to: Marker::default(),
                follows: Follows::MoveAndSize,
                size: None,
            };
            let anchor = self.anchor_at(&like, rect);
            let kind = DrawingKind::Chart(Arc::new(chart));
            self.book.add_drawing(sheet, anchor, kind, None);
        }
        self.record_sheet(SheetStep::Added(sheet), view);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn series() -> GridState {
        let mut s = state();
        s.set_cell(at("A1"), "Day").unwrap();
        s.set_cell(at("B1"), "Count").unwrap();
        for i in 0..28u32 {
            let value = [5, 7, 9, 20, 9, 7, 6][i as usize % 7] * 10 + i;
            s.set_cell(CellRef::new(i + 1, 0), &format!("2026-01-{:02}", i + 1))
                .unwrap();
            s.set_cell(CellRef::new(i + 1, 1), &value.to_string())
                .unwrap();
        }
        s
    }

    #[test]
    fn the_ranges_come_from_the_selection() {
        let mut s = series();
        s.select(at("B5"), false);
        let whole = Some(("$A$1:$A$29".to_owned(), "$B$1:$B$29".to_owned()));
        assert_eq!(s.forecast_ranges(), whole);
        s.select(at("A2"), false);
        s.select(at("B9"), true);
        let part = Some(("$A$2:$A$9".to_owned(), "$B$2:$B$9".to_owned()));
        assert_eq!(s.forecast_ranges(), part);
        s.select(at("H9"), false);
        assert_eq!(s.forecast_ranges(), None);
    }

    #[test]
    fn the_sheet_and_its_chart_are_one_step() {
        let mut s = series();
        let source = s.sheet();
        let read = |s: &GridState, text: &str| s.forecast_range(text).unwrap();
        let ranges = (read(&s, "$A$1:$A$29"), read(&s, "B1:B29"));
        let offer = s.forecast_offer(ranges).unwrap();
        assert_eq!(offer.season, Some(7));
        assert_eq!(s.forecast_date(ranges.0, offer.end), "2/4/2026");
        let ask = ForecastSheet {
            timeline: ranges.0,
            values: ranges.1,
            start: None,
            end: offer.end,
            confidence: Some(0.95),
            season: 1,
            zeros: false,
            aggregation: 1,
            columns: false,
            statistics: true,
        };
        // A change in another window meanwhile, and it is made again.
        let stopped = s.prepare_forecast(ask.clone()).unwrap().run(&mut |_| false);
        assert!(stopped.unwrap().is_none());
        let run = |s: &mut GridState, ask| {
            let job = s.prepare_forecast(ask).unwrap();
            job.run(&mut |_| true).unwrap().expect("nothing stopped it")
        };
        let late = run(&mut s, ask);
        s.select(at("D1"), false);
        s.type_text("beside");
        assert!(s.commit());
        let ask = s.finish_forecast(late).unwrap();
        assert_eq!(s.book.sheet_ids(), [source]);
        let made = run(&mut s, ask);
        assert_eq!(s.finish_forecast(made), None);
        let made = s.sheet();
        assert_ne!(made, source);
        assert_eq!(s.book.sheet_ids(), [made, source]);
        assert_eq!(s.display(at("C1")).as_deref(), Some("Forecast(Count)"));
        assert_eq!(s.display(at("A36")).as_deref(), Some("2/4/2026"));
        assert_eq!(s.book.drawings(made).count(), 1);
        s.undo();
        assert_eq!(s.book.sheet_ids(), [source]);
        s.redo();
        assert_eq!(s.book.sheet_ids(), [made, source]);
        assert_eq!(s.book.drawings(made).count(), 1);
        assert_eq!(s.book.tables_on(made).count(), 2);
    }
}
