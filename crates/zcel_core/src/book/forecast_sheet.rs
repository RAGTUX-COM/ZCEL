//! Data > Forecast Sheet: a new sheet with a table of a series and of its
//! forecast by FORECAST.ETS, and a chart of both.
//!
//! The table is the one Excel's `Workbook.CreateForecastSheet` makes: the
//! series laid out with every step of its timeline, repeated dates made
//! one and missing ones filled in as values, then a row for each step to
//! forecast. `forecast_sheet/excel.txt` holds what Excel made of some
//! twenty series.

use std::fmt;

use super::rich::text_input;
use super::{Book, CellInput, SheetId};
use crate::chart::{Chart, ChartForm, SeriesPart};
use crate::formula::Laid;
use crate::{CellError, CellRange, CellRef, CellValue, ColWidth, MAX_ROWS, NumberFormat};

/// What the Forecast Sheet dialog asks.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastSheet {
    /// The dates or numbers, on this sheet, with a heading or without.
    pub timeline: (SheetId, CellRange),
    /// The values, as many cells as the timeline.
    pub values: (SheetId, CellRange),
    /// Where the forecast starts: later points are not used, so that it
    /// can be compared with them. The last one when `None`.
    pub start: Option<f64>,
    /// The last date to forecast.
    pub end: f64,
    /// The confidence level of the bounds, 0 to 1; no bounds when `None`.
    pub confidence: Option<f64>,
    /// The season's length: 1 to find it, 0 for none.
    pub season: usize,
    /// Missing points count as zeros rather than being interpolated.
    pub zeros: bool,
    /// How repeated dates are made one, as FORECAST.ETS numbers it.
    pub aggregation: usize,
    /// A column chart rather than a line chart.
    pub columns: bool,
    /// Adds a table of FORECAST.ETS.STAT.
    pub statistics: bool,
}

/// What the dialog starts from for a series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForecastDefaults {
    pub first: f64,
    pub last: f64,
    pub end: f64,
    /// The season Excel would find, 0 for none, when it is known.
    pub season: Option<usize>,
}

/// Why no forecast sheet can be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForecastError {
    NoSuchSheet,
    /// The timeline and values are not one row or column each, of the
    /// same number of cells.
    Ranges,
    /// A cell of the ranges holds an error or text.
    NotNumbers,
    TooFew,
    /// The timeline has no constant step zcel knows.
    Step,
    TooManyMissing,
    Start,
    End,
    Confidence,
    Season,
    TooLong,
    /// The sheet could not be added.
    Sheet,
}

impl fmt::Display for ForecastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchSheet => "That sheet no longer exists",
            Self::Ranges => {
                "The timeline and the values must each be one row or column, of the same size"
            }
            Self::NotNumbers => "The timeline and the values must be dates or numbers",
            Self::TooFew => "A forecast needs two points or more, at different dates",
            Self::Step => "The timeline must have the same step between its points",
            Self::TooManyMissing => "Too many points of the timeline are missing",
            Self::Start => "The forecast must start within the timeline",
            Self::End => "The forecast must end after its start",
            Self::Confidence => "The confidence interval must be from 0 to below 100%",
            Self::Season => "The seasonality must be a whole number from 0 to 8784",
            Self::TooLong => "The forecast has more rows than a sheet",
            Self::Sheet => "The sheet could not be added",
        })
    }
}

impl std::error::Error for ForecastError {}

/// The statistics in the order FORECAST.ETS.STAT numbers them.
/// How many cells of a forecast sheet are written between two looks at
/// whether to go on.
const WRITTEN_AT_ONCE: usize = 4096;

const STATISTICS: [&str; 7] = ["Alpha", "Beta", "Gamma", "MASE", "SMAPE", "MAE", "RMSE"];

/// A series read off its sheet.
struct Source {
    /// By date, in the 1900 system.
    points: Vec<(f64, f64)>,
    headings: Option<[String; 2]>,
    formats: [Option<NumberFormat>; 2],
}

/// The cells of a range that is one row or column.
fn line(range: CellRange) -> Option<Vec<CellRef>> {
    let (rows, cols) = (range.rows(), range.cols());
    (rows == 1 || cols == 1).then(|| {
        (0..rows.max(cols))
            .map(|i| {
                let (down, across) = if cols == 1 { (i, 0) } else { (0, i) };
                CellRef::new(range.start.row + down, range.start.col + across)
            })
            .collect()
    })
}

impl Book {
    fn forecast_source(
        &self,
        timeline: (SheetId, CellRange),
        values: (SheetId, CellRange),
    ) -> Result<Source, ForecastError> {
        // A whole column stops where the cells do.
        let mut ranges = [timeline, values];
        let mut last = CellRef::new(0, 0);
        for (sheet, _) in ranges {
            if !self.contains_sheet(sheet) {
                return Err(ForecastError::NoSuchSheet);
            }
            if let Some(used) = self.used_range(sheet) {
                last.row = last.row.max(used.end.row);
                last.col = last.col.max(used.end.col);
            }
        }
        let same = timeline.1.rows().max(timeline.1.cols()) == values.1.rows().max(values.1.cols());
        for (_, range) in &mut ranges {
            range.end.row = range.end.row.min(last.row).max(range.start.row);
            range.end.col = range.end.col.min(last.col).max(range.start.col);
        }
        let [Some(dates), Some(numbers)] = ranges.map(|(_, range)| line(range)) else {
            return Err(ForecastError::Ranges);
        };
        if !same {
            return Err(ForecastError::Ranges);
        }
        let mut cells: Vec<[CellRef; 2]> = dates
            .into_iter()
            .zip(numbers)
            .map(|(a, b)| [a, b])
            .collect();
        let sheets = [timeline.0, values.0];
        let is_text = |i: usize, at: CellRef| matches!(self.get(sheets[i], at), Some(CellValue::Text(t)) if !t.is_empty());
        let mut headings = None;
        if let Some(first) = cells.first().copied()
            && (is_text(0, first[0]) || is_text(1, first[1]))
        {
            let shown = |i: usize| self.display(sheets[i], first[i]).unwrap_or_default();
            headings = Some([shown(0), shown(1)]);
            cells.remove(0);
        }
        let mut points = Vec::with_capacity(cells.len());
        let mut formats = [None, None];
        for pair in cells {
            let mut read = [0.; 2];
            let mut empty = false;
            for (i, at) in pair.into_iter().enumerate() {
                match self.get(sheets[i], at) {
                    Some(CellValue::Number(n)) => read[i] = *n,
                    None => empty = true,
                    Some(CellValue::Text(t)) if t.is_empty() => empty = true,
                    Some(_) => return Err(ForecastError::NotNumbers),
                }
            }
            if empty {
                continue;
            }
            if points.is_empty() {
                formats = [0, 1].map(|i| self.format_at(sheets[i], pair[i]).cloned());
            }
            points.push((self.date_system.to_1900(read[0]), read[1]));
        }
        Ok(Source {
            points,
            headings,
            formats,
        })
    }

    /// What the dialog offers for a series: a forecast of a season, or of
    /// a quarter of the points where that is longer.
    pub fn forecast_defaults(
        &self,
        timeline: (SheetId, CellRange),
        values: (SheetId, CellRange),
    ) -> Result<ForecastDefaults, ForecastError> {
        let source = self.forecast_source(timeline, values)?;
        let laid = lay_out(source.points, 1, true)?;
        let season = laid.season();
        let steps = season.unwrap_or(0).max(laid.points.len().div_ceil(4));
        let own = |serial: f64| self.date_system.from_1900(serial);
        Ok(ForecastDefaults {
            first: own(laid.points[0].0),
            last: own(laid.points[laid.points.len() - 1].0),
            end: own(laid.ahead(steps).ok_or(ForecastError::End)?),
            season,
        })
    }

    /// Adds the forecast sheet in front of the values' sheet, and returns
    /// it with the chart to put on it at the second cell, which the
    /// caller places. Taking the sheet out again undoes it all.
    pub fn add_forecast_sheet(
        &mut self,
        ask: &ForecastSheet,
    ) -> Result<(SheetId, Option<Chart>, CellRef), ForecastError> {
        let made = self.add_forecast_sheet_watched(ask, &mut |_| true)?;
        Ok(made.expect("nothing stopped it"))
    }

    /// The same, calling `watch` every so often with the share of the work
    /// that is done, 0 to 1. Once that says `false` the work ends with
    /// `None`, and the book is left with part of the sheet: it is for a
    /// copy of a book, which is then let go of.
    pub fn add_forecast_sheet_watched(
        &mut self,
        ask: &ForecastSheet,
        watch: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<(SheetId, Option<Chart>, CellRef)>, ForecastError> {
        if ask.confidence.is_some_and(|c| !(0. ..1.).contains(&c)) {
            return Err(ForecastError::Confidence);
        }
        if ask.season > 8784 {
            return Err(ForecastError::Season);
        }
        let source = self.forecast_source(ask.timeline, ask.values)?;
        let laid = lay_out(source.points, ask.aggregation, !ask.zeros)?;
        let points = &laid.points;
        let last = points.len() - 1;
        // The point the forecast starts from.
        let from = match ask.start {
            None => last,
            Some(start) => {
                let start = self.date_system.to_1900(start);
                if start > points[last].0 {
                    return Err(ForecastError::Start);
                }
                match points.iter().rposition(|p| p.0 <= start) {
                    Some(from) if from > 0 => from,
                    _ => return Err(ForecastError::Start),
                }
            }
        };
        let end = self.date_system.to_1900(ask.end);
        if !end.is_finite() || end <= points[from].0 {
            return Err(ForecastError::End);
        }
        let most = MAX_ROWS as usize - 1;
        let ahead = laid.after(end, most).map_err(|_| ForecastError::End)?;
        let rows = points.len() + ahead.len();
        if rows > most {
            return Err(ForecastError::TooLong);
        }

        let [when, what] = source.headings.unwrap_or_default();
        let of = |name: &str| match what.trim() {
            "" => name.to_owned(),
            what => format!("{name}({what})"),
        };
        let or = |heading: &str, name: &str| match heading.trim() {
            "" => name.to_owned(),
            _ => heading.to_owned(),
        };
        let mut headings = vec![or(&when, "Timeline"), or(&what, "Values"), of("Forecast")];
        match (ask.confidence, ask.columns) {
            (None, _) => {}
            (_, true) => headings.push(of("Confidence Interval")),
            (_, false) => {
                headings.push(of("Lower Confidence Bound"));
                headings.push(of("Upper Confidence Bound"));
            }
        }
        let columns = headings.len() as u32;
        let number = |n: f64| CellInput::Typed(n.to_string());
        let mut cells: Vec<(CellRef, CellInput)> = headings
            .iter()
            .enumerate()
            .map(|(col, h)| {
                let at = CellRef::new(0, col as u32);
                (at, CellInput::Typed(text_input(h)))
            })
            .collect();
        let dates = points.iter().map(|p| p.0).chain(ahead);
        let known = from + 2;
        let series = format!("$B$2:$B${known},$A$2:$A${known}");
        let options = format!("{},{}", ask.season, u8::from(!ask.zeros));
        for (i, date) in dates.enumerate() {
            let row = i as u32 + 1;
            let shown = i + 2;
            let mut put = |col: u32, input: CellInput| cells.push((CellRef::new(row, col), input));
            put(0, number(self.date_system.from_1900(date)));
            if let Some((_, value)) = points.get(i) {
                put(1, number(*value));
                // The lines start from the point they go on from.
                if i == from && !ask.columns {
                    for col in 2..columns {
                        put(col, number(*value));
                    }
                }
            }
            if i <= from {
                continue;
            }
            let typed = CellInput::Typed;
            put(
                2,
                typed(format!("=FORECAST.ETS(A{shown},{series},{options})")),
            );
            if let Some(level) = ask.confidence {
                let interval = format!("FORECAST.ETS.CONFINT(A{shown},{series},{level},{options})");
                if ask.columns {
                    put(3, typed(format!("={interval}")));
                } else {
                    put(3, typed(format!("=C{shown}-{interval}")));
                    put(4, typed(format!("=C{shown}+{interval}")));
                }
            }
        }
        if ask.statistics {
            let mut put = |row: usize, name: &str, value: String| {
                let row = row as u32;
                cells.push((CellRef::new(row, 6), CellInput::Typed(name.to_owned())));
                cells.push((CellRef::new(row, 7), CellInput::Typed(value)));
            };
            put(0, "Statistic", "Value".to_owned());
            for (i, name) in STATISTICS.iter().enumerate() {
                let which = i + 1;
                let formula = format!("=FORECAST.ETS.STAT({series},{which},{options})");
                put(which, name, formula);
            }
        }

        let sheet = self
            .add_sheet(None, None)
            .map_err(|_| ForecastError::Sheet)?;
        if let Some(index) = self.sheet_index(ask.values.0) {
            self.move_sheet(sheet, index);
        }
        let [date_format, value_format] = source.formats;
        let column =
            |col: u32| CellRange::new(CellRef::new(1, col), CellRef::new(rows as u32, col));
        if let Some(format) = date_format {
            self.set_format(sheet, column(0), format);
        }
        for col in 1..columns {
            let format = match &value_format {
                Some(format) => format.clone(),
                None if col > 2 && !ask.columns => NumberFormat::new("0.00"),
                None => continue,
            };
            self.set_format(sheet, column(col), format);
        }
        if ask.statistics {
            let range = CellRange::new(CellRef::new(1, 7), CellRef::new(7, 7));
            self.set_format(sheet, range, NumberFormat::new("#,##0.00"));
        }
        // What is typed goes in before the formulas that read it, and both
        // a part at a time, between which the work can be stopped.
        let is_formula =
            |input: &CellInput| matches!(input, CellInput::Typed(text) if text.starts_with('='));
        let (formulas, typed): (Vec<_>, Vec<_>) = cells
            .into_iter()
            .map(|(at, input)| (sheet, at, input))
            .partition(|(_, _, input)| is_formula(input));
        let all = (typed.len() + formulas.len()).max(1);
        let mut done = 0;
        for part in typed
            .chunks(WRITTEN_AT_ONCE)
            .chain(formulas.chunks(WRITTEN_AT_ONCE))
        {
            if !watch(done as f64 / all as f64) {
                return Ok(None);
            }
            self.apply_inputs(part);
            done += part.len();
        }
        if !watch(1.) {
            return Ok(None);
        }

        let table = CellRange::new(CellRef::new(0, 0), CellRef::new(rows as u32, columns - 1));
        let mut tables = vec![table];
        if ask.statistics {
            tables.push(CellRange::new(CellRef::new(0, 6), CellRef::new(7, 7)));
        }
        for range in tables {
            if let Ok((table, inputs)) = self.plan_table(sheet, range, true) {
                let inputs: Vec<_> = inputs
                    .into_iter()
                    .map(|(at, input)| (sheet, at, CellInput::Typed(input)))
                    .collect();
                self.apply_inputs(&inputs);
                let _ = self.add_table(table);
            }
        }
        // Wide enough for the headings, with room for their buttons.
        for (col, heading) in headings.iter().enumerate() {
            let chars = heading.chars().count() as f32 + 3.;
            self.put_col_width(sheet, col as u32, Some(ColWidth::fitted(chars.max(10.))));
        }

        let chart = self.forecast_chart(sheet, rows as u32, columns, ask.columns);
        let place = CellRef::new(11, if ask.columns { 6 } else { 4 });
        Ok(Some((sheet, chart, place)))
    }

    /// A chart of the values, the forecast and its bounds by the
    /// timeline, over `rows` points under the headings.
    fn forecast_chart(
        &self,
        sheet: SheetId,
        rows: u32,
        columns: u32,
        as_columns: bool,
    ) -> Option<Chart> {
        let (last, form) = match as_columns {
            true => (2, ChartForm::ClusteredColumn),
            false => (columns - 1, ChartForm::Line),
        };
        let charted = CellRange::new(CellRef::new(0, 1), CellRef::new(rows, last));
        let mut chart = self.chart_from_areas(sheet, &[charted], form)?;
        chart.set_title("");
        let name = crate::formula::quote_sheet_name(self.sheet_name(sheet));
        let timeline = format!("={name}!$A$2:$A${}", rows + 1);
        for n in 0..last as usize {
            chart
                .set_series_input(n, SeriesPart::Categories, &timeline)
                .ok()?;
            // The bounds are thin lines of the forecast's colour.
            if n >= 2 {
                chart.set_series_color(n, Some(self.chart_accents()[1]));
                chart.set_series_line_width(n, Some(1.));
            }
        }
        Some(chart)
    }
}

fn lay_out(
    points: Vec<(f64, f64)>,
    aggregation: usize,
    complete: bool,
) -> Result<Laid, ForecastError> {
    if points.iter().all(|p| p.0 == points[0].0) {
        return Err(ForecastError::TooFew);
    }
    Laid::new(points, aggregation, complete).map_err(|e| match e {
        CellError::Num => ForecastError::TooManyMissing,
        _ => ForecastError::Step,
    })
}

#[cfg(test)]
mod tests;
