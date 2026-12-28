//! A category axis of dates: its categories stand as far apart as their
//! dates are, a day (or a month, or a year) to a place, with room for the
//! ones no category has.

use super::look::Lettering;
use super::{AxisKind, Chart, ChartData, Face, SeriesData, Span};
use crate::format::{DateSystem, NumberFormat, date_serial, serial_to_datetime};

/// What the places along an axis of dates are apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateUnit {
    Days,
    Months,
    Years,
}

/// Past the last date Excel has.
const LAST: f64 = 2_958_466.;

/// More places than these no axis shows, as those of dates mistyped.
const MOST: i64 = 1 << 20;

/// How far labels are kept apart: a fifth of what they take more.
const APART: f32 = 1.2;

/// The height of a line of an axis' labels, in sizes of its font, as Excel
/// counts how many there is room for.
const LINE: f32 = 1.219;

/// More labels than these nobody reads, however an axis asks for them.
const LABELS: i64 = 4000;

/// So many days, months or years.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Step(i64, DateUnit);

/// Where the categories of a chart are along an axis of dates.
#[derive(Debug, Clone)]
pub(super) struct Dates {
    /// The place of each category; outside the axis where its bounds leave
    /// the category out.
    pub places: Vec<i64>,
    /// Whether each has a date, and not a blank cell.
    dated: Vec<bool>,
    /// How many places there are.
    pub count: usize,
    unit: DateUnit,
    first: i64,
    /// The day the steps along the axis are counted from.
    start: f64,
    major: Option<Step>,
    minor: Option<Step>,
    format: NumberFormat,
    system: DateSystem,
}

/// What stands along an axis of dates.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Marked {
    /// The places with a label, and what it says.
    pub labels: Vec<(usize, String)>,
    /// The places with a tick mark before them, the end of the axis being
    /// one more than there are.
    pub ticks: Vec<usize>,
    /// Those between with a minor one.
    pub minor: Vec<usize>,
    /// How the labels are turned, in degrees clockwise.
    pub turn: f32,
}

impl DateUnit {
    /// The number of the day, the month or the year `serial` is in.
    fn number(self, serial: f64, system: DateSystem) -> Option<i64> {
        if self == Self::Days {
            return Some(serial.floor() as i64);
        }
        let at = serial_to_datetime(serial.floor() + system.offset())?;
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
        let mut serials = serials.to_vec();
        serials.sort_unstable_by(f64::total_cmp);
        serials.dedup();
        let apart = serials.windows(2).map(|d| d[1] - d[0]);
        match apart.fold(f64::INFINITY, f64::min) {
            least if least == f64::INFINITY => Self::Days,
            365.0.. => Self::Years,
            28.0.. => Self::Months,
            _ => Self::Days,
        }
    }
}

impl Dates {
    /// Of a chart whose category axis is one of dates: told to be, or left
    /// to the data, which are dates.
    pub fn of(chart: &Chart, data: &ChartData) -> Option<Self> {
        let axis = &chart.category_axis;
        let kind = axis.kind;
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
        let serials: Vec<f64> = named.xs.iter().flatten().copied().collect();
        if serials.is_empty() || !serials.iter().all(|v| (0. ..LAST).contains(v)) {
            return None;
        }
        let (format, system) = match &named.dates {
            Some((format, system)) => (format.clone(), *system),
            None if kind == AxisKind::Date => (NumberFormat::new("General"), DateSystem::default()),
            None => return None,
        };
        let format = axis.format.as_deref().map_or(format, NumberFormat::new);
        let unit = axis.base_unit.unwrap_or_else(|| DateUnit::of(&serials));
        // A blank among the dates is at the first of them.
        let least = serials.iter().copied().fold(f64::INFINITY, f64::min);
        let numbers: Vec<i64> = named
            .xs
            .iter()
            .map(|v| unit.number(v.unwrap_or(least), system))
            .collect::<Option<_>>()?;
        let bound = |v: Option<f64>| {
            let v = v.filter(|v| v.is_finite())?.clamp(0., LAST - 1.);
            Some((v.floor(), unit.number(v, system)?))
        };
        // The trendlines that run on past the dates take the axis along.
        let (mut back, mut on) = (0, 0);
        for series in chart.plots.iter().flat_map(|p| &p.series) {
            let shown = series.extras.trendlines as usize;
            for trend in series.detail.trendlines.iter().take(shown) {
                let whole = |v: f64| v.clamp(0., LAST).ceil() as i64;
                back = back.max(whole(trend.backward));
                on = on.max(whole(trend.forward));
            }
        }
        let (start, first) = bound(axis.min).unwrap_or({
            let first = *numbers.iter().min()? - back;
            let start = if back == 0 {
                least.floor()
            } else {
                unit.serial(first, system)
            };
            (start, first)
        });
        let last = bound(axis.max).map_or(*numbers.iter().max()? + on, |b| b.1);
        let last = last.max(first);
        if last - first >= MOST {
            return None;
        }
        let step = |size: Option<f64>, of: Option<DateUnit>| {
            let size = size.filter(|v| *v > 0.)?;
            let of = of.unwrap_or(unit);
            // None is finer than the places are.
            Some(match of < unit {
                true => Step(1, unit),
                false => Step((size as i64).clamp(1, MOST), of),
            })
        };
        Some(Self {
            places: numbers.iter().map(|n| n - first).collect(),
            dated: named.xs.iter().map(Option::is_some).collect(),
            count: (last - first + 1) as usize,
            unit,
            first,
            start,
            major: step(axis.major_unit, axis.major_time),
            minor: step(axis.minor_unit, axis.minor_time),
            format,
            system,
        })
    }

    /// Whether category `i` is on the axis.
    pub fn shows(&self, i: usize) -> bool {
        let place = self.places.get(i);
        place.is_some_and(|p| (0..self.count as i64).contains(p))
    }

    /// The categories by their dates, those of one date as the cells are;
    /// without the rows that say nothing of a date or in `span`.
    pub fn order(&self, span: &[Span]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..span.len().min(self.places.len()))
            .filter(|&i| self.dated[i] || span[i].is_some())
            .collect();
        order.sort_by_key(|&i| self.places[i]);
        order
    }

    /// The day category `i` is taken for, by which a trendline is fitted.
    pub fn day(&self, i: usize) -> Option<f64> {
        let place = self.places.get(i)?;
        Some(self.unit.serial(self.first + place, self.system))
    }

    /// The day so many places from `day`.
    pub fn after(&self, day: f64, places: f64) -> f64 {
        let number = self.unit.number(day.clamp(0., LAST - 1.), self.system);
        let on = places.clamp(-LAST, LAST).round() as i64;
        self.unit
            .serial(number.unwrap_or(self.first) + on, self.system)
    }

    /// The place of a day, or between which two it is.
    pub fn place(&self, day: f64) -> f64 {
        let Some(number) = self.unit.number(day, self.system) else {
            return day - self.unit.serial(self.first, self.system);
        };
        let from = self.unit.serial(number, self.system);
        let to = self.unit.serial(number + 1, self.system);
        (number - self.first) as f64 + (day - from) / (to - from).max(1.)
    }

    /// What the label at a place says.
    fn name(&self, place: i64) -> String {
        let serial = self.unit.serial(self.first + place, self.system);
        self.format.format_in(serial, self.system)
    }

    /// The share of the way along the axis, `places` long, a date is at.
    pub fn share(&self, serial: f64, places: f64) -> f64 {
        let place = self.unit.number(serial.clamp(0., LAST - 1.), self.system);
        let place = place.unwrap_or(self.first) - self.first;
        (place as f64 / places).clamp(0., 1.)
    }

    /// The place `n` steps along: months and years go from a day to the
    /// same one, or to the last of a month without it.
    fn along(&self, Step(size, of): Step, n: i64) -> i64 {
        let months = match of {
            DateUnit::Days => return n * size,
            DateUnit::Months => n * size,
            DateUnit::Years => n * size * 12,
        };
        match self.unit {
            DateUnit::Months => months,
            DateUnit::Years => months / 12,
            DateUnit::Days => {
                let Some(at) = serial_to_datetime(self.start + self.system.offset()) else {
                    return n * size;
                };
                let month = i64::from(at.month) + months;
                let first = date_serial(at.year, month, 1);
                let days = date_serial(at.year, month + 1, 1) - first;
                let day = first + (f64::from(at.day.max(1)) - 1.).min(days - 1.);
                (day - self.system.offset() - self.start) as i64
            }
        }
    }

    /// The places every `step` along, up to and with the end of the axis.
    fn every(&self, step: Step) -> Vec<usize> {
        // Too many for anyone to read are thinned.
        let mut by = 1;
        while self.along(step, LABELS * by) < self.count as i64 {
            by *= 2;
        }
        (0..)
            .map(|n| self.along(step, n * by))
            .take_while(|p| *p <= self.count as i64)
            .map(|p| p as usize)
            .collect()
    }

    /// What stands along the axis, `length` pixels long, with labels in
    /// `text`, `beside` the plot or under it: as many as Excel finds room
    /// for. It takes days, months or years to a label by how many of the
    /// labels the axis would hold set level, then the fewest of them a
    /// label can stand for, days by the week from the third on.
    pub fn marked(
        &self,
        length: f32,
        text: &Lettering,
        beside: bool,
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) -> Marked {
        let line = text.size * LINE;
        let sample = date_serial(2001, 12, 31) - self.system.offset();
        let sample = self.format.format_in(sample, self.system);
        let sample = text.width(&sample, measure).max(1.);
        let level = text.width(&self.name(0), measure).max(1.) * APART;
        let fit = |pitch: f32| f64::from((length / pitch).floor().max(1.));
        let count = self.count as f64;
        // The room a label takes along the axis for its height.
        let slant = text.turn.map(|turn| {
            let (sin, cos) = turn.to_radians().sin_cos();
            let (sin, cos) = (sin.abs(), cos.abs());
            (if beside { cos } else { sin }, sample * cos + line * sin)
        });
        let (pitch, shown) = match slant {
            Some((high, wide)) => {
                let pitch = level.min(line * APART / high.max(1e-3));
                (pitch, if beside { line } else { wide })
            }
            None if beside => (line * APART, line),
            None => (level.min(line * APART), sample),
        };
        let each = count / fit(shown);
        let scale = match (self.unit, each) {
            (DateUnit::Years, _) => DateUnit::Years,
            _ if each > 180. => DateUnit::Years,
            (DateUnit::Days, 15.0..) => DateUnit::Months,
            (unit, _) => unit,
        };
        // How many of a unit the axis is long.
        let long = |unit: DateUnit| match (self.unit, unit) {
            (DateUnit::Days, DateUnit::Months) => count / 30.4375,
            (DateUnit::Days, DateUnit::Years) => count / 365.25,
            (DateUnit::Months, DateUnit::Years) => count / 12.,
            _ => count,
        };
        let major = self.major.unwrap_or_else(|| {
            let size = (long(scale) / fit(pitch)).ceil().max(1.) as i64;
            Step(
                match scale {
                    DateUnit::Days if size > 2 => (size + 6) / 7 * 7,
                    _ => size,
                },
                scale,
            )
        });
        let many = long(major.1) / major.0 as f64;
        let turn = match text.turn {
            Some(turn) => turn,
            None if beside || many <= fit(level) => 0.,
            None if many <= fit(line * APART * std::f32::consts::SQRT_2) => -45.,
            None => -90.,
        };
        let minor = self.minor.unwrap_or(match major.1 {
            DateUnit::Years if self.unit != DateUnit::Years && each < 187. => {
                Step(1, DateUnit::Months)
            }
            unit => Step(1, unit),
        });
        let ticks = self.every(major);
        let mut minor = self.every(minor);
        minor.retain(|p| ticks.binary_search(p).is_err());
        let named = ticks.iter().filter(|p| **p < self.count);
        Marked {
            labels: named.map(|p| (*p, self.name(*p as i64))).collect(),
            ticks,
            minor,
            turn,
        }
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
    use super::super::{ChartForm, Mark, layout};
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

    /// The lines of the series, by how far along the plot they go.
    fn lines(marks: &[Mark]) -> Vec<Vec<(f32, f32)>> {
        let line = |m: &Mark| match m {
            Mark::Line { points, .. } if points.windows(2).any(|p| p[0].1 != p[1].1) => {
                Some(points.clone())
            }
            _ => None,
        };
        let long = |l: &Vec<(f32, f32)>| l[l.len() - 1].0 - l[0].0 > 20.;
        marks.iter().filter_map(line).filter(long).collect()
    }

    #[test]
    fn bounds_cut_a_line_and_an_area() {
        let days = ["1/5/2026", "1/9/2026", "1/13/2026"];
        for form in [ChartForm::Line, ChartForm::Area] {
            let (book, mut chart) = charted(form, &days);
            let from = date_serial(2026, 1, 7);
            chart.category_axis.min = Some(from);
            chart.category_axis.max = Some(from + 4.);
            let marks = marks(&book, &chart);
            let said: Vec<String> = labels(&marks).into_iter().map(|l| l.0).collect();
            assert_eq!(said.len(), 5, "{form:?}");
            assert_eq!(said[0], "1/7/2026");
            let places = labels(&marks);
            let (first, last) = (places[0].1, places[4].1);
            let band = (last - first) / 4.;
            let beyond = band / 2. + 0.1;
            for m in &marks {
                let points = match m {
                    Mark::Line { points, .. } | Mark::Polygon { points, .. } => points,
                    _ => continue,
                };
                for (x, _) in points.iter().filter(|p| p.0.is_finite()) {
                    assert!(*x > first - beyond && *x < last + beyond, "{form:?}: {x}");
                }
            }
        }
    }

    #[test]
    fn a_line_out_of_order_breaks_where_the_missing_day_is() {
        let days = ["1/9/2026", "1/5/2026", "1/7/2026", "1/6/2026", "1/8/2026"];
        let (mut book, chart) = charted(ChartForm::Line, &days);
        let sheet = book.first_sheet();
        // Of the 7th, the middle one.
        book.set_input(sheet, CellRef::new(3, 1), "").unwrap();
        assert_eq!(lines(&marks(&book, &chart)).len(), 2);
        // Rows with nothing in them, as those still to come, break none.
        let (mut book, chart) = charted(ChartForm::Line, &days);
        for col in [0, 1] {
            book.set_input(sheet, CellRef::new(5, col), "").unwrap();
        }
        assert_eq!(lines(&marks(&book, &chart)).len(), 1);
    }

    #[test]
    fn a_trendline_is_of_the_days() {
        use super::super::{TrendKind, Trendline};
        let days = ["1/19/2026", "1/5/2026", "1/8/2026", "1/6/2026"];
        let (book, mut chart) = charted(ChartForm::Line, &days);
        let series = &mut chart.plots[0].series[0];
        series.extras.trendlines = 1;
        series.detail.trendlines = vec![Trendline {
            kind: TrendKind::Linear,
            forward: 3.,
            backward: 0.,
            intercept: None,
            equation: false,
            r_squared: false,
            name: None,
            format: None,
            color: None,
            width: None,
            dashed: false,
        }];
        let data = book.chart_data(book.first_sheet(), &chart);
        let dates = Dates::of(&chart, &data).unwrap();
        assert_eq!(dates.count, 18);
        let fits = super::super::decor::trend_fits(&chart, &data, false, Some(&dates));
        let day = date_serial(2026, 1, 5);
        assert_eq!((fits[0].from, fits[0].to), (day, day + 17.));
        // SLOPE(B2:B5, A2:A5) of those cells.
        assert!((fits[0].fit.coefficients[1] + 1.44).abs() < 0.001);
    }

    #[test]
    fn whatever_an_axis_says_it_is_drawn() {
        let far = [f64::NAN, f64::INFINITY, f64::MIN, 1e-300, 0.4, 46_030.];
        let units = [DateUnit::Days, DateUnit::Months, DateUnit::Years];
        let days = ["1/5/2026", "2/8/2026", "1/9/2031"];
        for form in [ChartForm::Area, ChartForm::ClusteredBar] {
            for a in far {
                for b in far {
                    for unit in units {
                        let (book, mut chart) = charted(form, &days);
                        let axis = &mut chart.category_axis;
                        (axis.min, axis.max) = (Some(a), Some(b));
                        (axis.major_unit, axis.minor_unit) = (Some(b), Some(a));
                        (axis.major_time, axis.minor_time) = (Some(unit), Some(unit));
                        axis.minor_gridlines = true;
                        axis.gridlines = true;
                        assert!(marks(&book, &chart).len() < 20_000);
                        let axis = &mut chart.category_axis;
                        axis.base_unit = Some(unit);
                        (axis.min, axis.max) = (None, None);
                        assert!(marks(&book, &chart).len() < 20_000);
                    }
                }
            }
        }
    }
}
