//! A category axis of dates: its categories stand as far apart as their
//! dates are, a day (or a month, or a year) to a place, with room for the
//! ones no category has.

use super::{AxisKind, Chart, ChartData, SeriesData};
use crate::format::{DateSystem, NumberFormat, date_serial, serial_to_datetime};

/// What the places along an axis of dates are apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateUnit {
    Days,
    Months,
    Years,
}

/// Past the last date Excel has.
const LAST: f64 = 2_958_466.;

/// More places than these no axis shows, as those of dates mistyped.
const MOST: i64 = 1 << 20;

/// Where the categories of a chart are along an axis of dates.
pub(super) struct Dates {
    /// The place of each category.
    pub places: Vec<usize>,
    /// How many places there are.
    pub count: usize,
    unit: DateUnit,
    first: i64,
    format: NumberFormat,
    system: DateSystem,
}

impl DateUnit {
    /// The number of the day, the month or the year `serial` is in.
    fn number(self, serial: f64, system: DateSystem) -> Option<i64> {
        if self == Self::Days {
            return Some(serial.floor() as i64);
        }
        let at = serial_to_datetime(serial + system.offset())?;
        Some(match self {
            Self::Years => at.year,
            _ => at.year * 12 + i64::from(at.month) - 1,
        })
    }

    /// The first day of the place `number`.
    fn serial(self, number: i64, system: DateSystem) -> f64 {
        match self {
            Self::Days => number as f64,
            Self::Months => {
                date_serial(number.div_euclid(12), number.rem_euclid(12) + 1, 1) - system.offset()
            }
            Self::Years => date_serial(number, 1, 1) - system.offset(),
        }
    }

    /// The widest that tells every one of `serials` from the next.
    fn of(serials: &[f64]) -> Self {
        let mut days: Vec<i64> = serials.iter().map(|v| v.floor() as i64).collect();
        days.sort_unstable();
        days.dedup();
        match days.windows(2).map(|d| d[1] - d[0]).min() {
            Some(365..) => Self::Years,
            Some(28..) => Self::Months,
            _ => Self::Days,
        }
    }
}

impl Dates {
    /// Of a chart whose category axis is one of dates: told to be, or left
    /// to the data, which are dates.
    pub fn of(chart: &Chart, data: &ChartData) -> Option<Self> {
        let kind = chart.category_axis.kind;
        if kind == AxisKind::Text || chart.data_table.is_some() || chart.view.is_some() {
            return None;
        }
        if chart.plots.first()?.kind.has_x_values() || data.buttons.is_some() {
            return None;
        }
        let series = || data.plots.iter().flatten();
        let named: &SeriesData = series().max_by_key(|s| s.categories.len())?;
        let points = series().map(|s| s.values.len()).max()?;
        if named.xs.is_empty() || named.xs.len() < points {
            return None;
        }
        let serials: Vec<f64> = named.xs.iter().copied().collect::<Option<_>>()?;
        if !serials.iter().all(|v| (0. ..LAST).contains(v)) {
            return None;
        }
        let (format, system) = match &named.dates {
            Some((format, system)) => (format.clone(), *system),
            None if kind == AxisKind::Date => (NumberFormat::new("General"), DateSystem::default()),
            None => return None,
        };
        let unit = chart
            .category_axis
            .base_unit
            .filter(|_| kind == AxisKind::Date)
            .unwrap_or_else(|| DateUnit::of(&serials));
        let numbers: Vec<i64> = serials
            .iter()
            .map(|v| unit.number(*v, system))
            .collect::<Option<_>>()?;
        let (first, last) = (*numbers.iter().min()?, *numbers.iter().max()?);
        if last - first >= MOST {
            return None;
        }
        Some(Self {
            places: numbers.iter().map(|n| (n - first) as usize).collect(),
            count: (last - first + 1) as usize,
            unit,
            first,
            format,
            system,
        })
    }

    /// What the label at a place says.
    pub fn name(&self, place: usize) -> String {
        let serial = self.unit.serial(self.first + place as i64, self.system);
        self.format.format_in(serial, self.system)
    }

    /// The share of the way along the axis, `places` long, a date is at.
    pub fn share(&self, serial: f64, places: f64) -> f64 {
        let place = self.unit.number(serial.clamp(0., LAST - 1.), self.system);
        let place = place.unwrap_or(self.first) - self.first;
        (place as f64 / places).clamp(0., 1.)
    }
}

impl Chart {
    /// What the places of its category axis are apart, when that is one of
    /// dates.
    pub fn date_unit(&self, data: &ChartData) -> Option<DateUnit> {
        Dates::of(self, data).map(|d| d.unit)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ChartForm, Face, Mark, layout};
    use super::*;
    use crate::{Book, CellRange, CellRef};

    /// A chart of the days given, and what is drawn of it.
    fn charted(form: ChartForm, days: &[&str]) -> (Book, Chart) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 1), "Sold").unwrap();
        for (i, day) in days.iter().enumerate() {
            let row = i as u32 + 1;
            book.set_input(sheet, CellRef::new(row, 0), day).unwrap();
            let sold = (10 * row).to_string();
            book.set_input(sheet, CellRef::new(row, 1), &sold).unwrap();
        }
        let end = CellRef::new(days.len() as u32, 1);
        let range = CellRange::new(CellRef::new(0, 0), end);
        let chart = book.chart_from_range(sheet, range, form).unwrap();
        (book, chart)
    }

    fn marks(book: &Book, chart: &Chart) -> Vec<Mark> {
        let data = book.chart_data(book.first_sheet(), chart);
        let measure = |t: &str, s: f32, _: Face| t.len() as f32 * s / 2.;
        layout(chart, &data, (800., 400.), &measure)
    }

    /// The labels with a stroke in them, and where they are.
    fn labels(marks: &[Mark]) -> Vec<(String, f32)> {
        let label = |m: &Mark| match m {
            Mark::Text { text, x, .. } if text.contains('/') => Some((text.clone(), *x)),
            _ => None,
        };
        marks.iter().filter_map(label).collect()
    }

    #[test]
    fn days_are_as_far_apart_as_they_are() {
        let days = ["1/5/2026", "1/8/2026", "1/9/2026"];
        let (book, mut chart) = charted(ChartForm::ClusteredColumn, &days);
        let data = book.chart_data(book.first_sheet(), &chart);
        assert_eq!(chart.date_unit(&data), Some(DateUnit::Days));
        let shown = labels(&marks(&book, &chart));
        let said: Vec<&str> = shown.iter().map(|l| l.0.as_str()).collect();
        let every = ["1/5/2026", "1/6/2026", "1/7/2026", "1/8/2026", "1/9/2026"];
        assert_eq!(said, every);
        chart.category_axis.kind = AxisKind::Text;
        let shown = labels(&marks(&book, &chart));
        let said: Vec<&str> = shown.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(said, days);
    }

    #[test]
    fn months_and_years_have_a_place_each() {
        for (days, unit, count) in [
            (["1/31/2026", "2/28/2026", "5/31/2026"], DateUnit::Months, 5),
            (["6/30/2020", "6/30/2021", "6/30/2024"], DateUnit::Years, 5),
            (["1/31/2026", "2/1/2026", "2/28/2026"], DateUnit::Days, 29),
        ] {
            let (book, chart) = charted(ChartForm::ClusteredColumn, &days);
            let data = book.chart_data(book.first_sheet(), &chart);
            let dates = Dates::of(&chart, &data).unwrap();
            assert_eq!((dates.unit, dates.count), (unit, count));
        }
    }

    #[test]
    fn words_and_dates_out_of_order_and_far_apart_are_drawn() {
        let (book, mut chart) = charted(ChartForm::Line, &["Jan", "Feb"]);
        chart.category_axis.kind = AxisKind::Date;
        assert!(Dates::of(&chart, &book.chart_data(book.first_sheet(), &chart)).is_none());
        for form in [ChartForm::Line, ChartForm::Area, ChartForm::ClusteredBar] {
            let (book, chart) = charted(form, &["12/31/9999", "1/1/1900", "1/2/1900"]);
            assert!(marks(&book, &chart).len() < 2000, "{form:?}");
            let (book, chart) = charted(form, &["1/9/2026", "1/5/2026", "1/8/2026"]);
            assert_eq!(labels(&marks(&book, &chart)).len(), 5, "{form:?}");
        }
    }
}
