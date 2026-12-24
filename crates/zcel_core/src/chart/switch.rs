//! Switch Row/Column: the cells a chart draws, turned on their side, so
//! that what were the categories become the series.

use super::{Chart, ChartForm, Plot, PlotKind, Series, Source};
use crate::formula::quote_sheet_name;
use crate::print::absolute_range;
use crate::{Book, CellRange, CellRef, SheetId};

type Cell = (SheetId, CellRef);

/// As many series as Excel lets a chart have.
const MAX_SERIES: usize = 255;

const NOT_A_BLOCK: &str =
    "The rows and columns can only be switched where every series reads as many cells";

impl Book {
    /// `chart`, on `sheet`, with a series for each point its series have
    /// now, named after the point's category, and a category for each of
    /// its series, as Excel's Switch Row/Column makes it: the new series
    /// have none of the old ones' formatting. Says why where it cannot be.
    pub fn chart_switched(&self, sheet: SheetId, chart: &Chart) -> Result<Chart, &'static str> {
        let xy = chart.plots.iter().any(|p| p.kind.has_x_values());
        if chart.plots.iter().any(|p| {
            matches!(
                p.kind,
                PlotKind::Bubble { .. } | PlotKind::Extended(_) | PlotKind::Other(_)
            )
        }) {
            return Err("The rows and columns of this kind of chart cannot be switched");
        }
        let cells = |s: &Option<Source>| -> Option<Vec<Cell>> {
            let formula = s.as_ref()?.formula.as_deref()?;
            if self.chart_formula_cell_count(sheet, formula) > 4096 {
                return None;
            }
            let mut out = Vec::new();
            for (sheet, r) in self.chart_ranges(sheet, formula)? {
                for row in r.start.row..=r.end.row {
                    for col in r.start.col..=r.end.col {
                        out.push((sheet, CellRef::new(row, col)));
                    }
                }
            }
            Some(out)
        };
        let old: Vec<&Series> = chart.all_series().collect();
        let first = old.first().ok_or("The chart has no series")?;
        if self.chart_formula_cell_count(
            sheet,
            first
                .values
                .as_ref()
                .and_then(|v| v.formula.as_deref())
                .unwrap_or_default(),
        ) > MAX_SERIES as u64
        {
            return Err("A chart can have 255 series at most");
        }
        let lines: Vec<Vec<Cell>> = old
            .iter()
            .map(|s| cells(&s.values))
            .collect::<Option<_>>()
            .ok_or(NOT_A_BLOCK)?;
        let points = lines[0].len();
        if points == 0 || lines.iter().any(|l| l.len() != points) {
            return Err(NOT_A_BLOCK);
        }
        let names: Option<Vec<Cell>> = old
            .iter()
            .map(|s| cells(&s.name).filter(|c| c.len() == 1).map(|c| c[0]))
            .collect();
        let labels = match cells(&first.categories) {
            Some(cells) if cells.len() == points => Some(cells),
            Some(_) => return Err(NOT_A_BLOCK),
            None => None,
        };

        // Each new series: its name, and the cells of its values.
        let mut series: Vec<(Option<Cell>, Vec<Cell>)> = (0..points)
            .map(|p| {
                let name = labels.as_ref().map(|l| l[p]);
                (name, lines.iter().map(|l| l[p]).collect())
            })
            .collect();
        let mut categories = names;
        // A scatter chart's x values are a line of numbers beside the
        // others, not labels: they take their part in the turn.
        if xy && let Some(x) = &labels {
            let text = |(sheet, at): Cell| matches!(self.get(sheet, at), Some(crate::CellValue::Text(t)) if !t.is_empty());
            match &categories {
                Some(names) => {
                    let corner = if x.iter().all(|c| c.1.col == x[0].1.col) && points > 1 {
                        CellRef::new(names[0].1.row, x[0].1.col)
                    } else {
                        CellRef::new(x[0].1.row, names[0].1.col)
                    };
                    for (name, values) in &mut series {
                        values.insert(0, name.take().expect("an x value"));
                    }
                    let mut line = vec![(x[0].0, corner)];
                    line.extend(names);
                    categories = Some(line);
                }
                None if points > 1 => {
                    let named = x[1..].iter().all(|c| text(*c));
                    let mut line: Vec<Cell> = if named { Vec::new() } else { vec![x[0]] };
                    line.extend(series.remove(0).1);
                    if !named {
                        for (name, values) in &mut series {
                            values.insert(0, name.take().expect("an x value"));
                        }
                    }
                    categories = Some(line);
                }
                None => {}
            }
        }
        let form = chart.form();
        if let Some(why) = form.and_then(|f| f.refusal(series.len())) {
            return Err(why);
        }

        let read = |cells: &[Cell]| Source::reading(self.cells_formula(cells));
        let made: Vec<Series> = series
            .iter()
            .enumerate()
            .map(|(i, (name, values))| Series {
                index: i as u32,
                name: name.map(|c| read(&[c])),
                categories: categories.as_deref().map(read),
                values: Some(read(values)),
                ..Series::default()
            })
            .collect();
        let mut out = chart.clone();
        // The error bars' and labels' cells go with the series they were of.
        out.other_formulas.clear();
        let kept = &chart.plots;
        match form {
            Some(form) => {
                out.plots = form.plots(made);
                if out.plots.len() == kept.len() {
                    for (plot, was) in out.plots.iter_mut().zip(kept) {
                        plot.kind = was.kind.clone();
                        plot.lines = was.lines.clone();
                        plot.vary_colors = was.vary_colors;
                    }
                }
            }
            // A combination draws each series as the one in its place was,
            // and those past the last as its last plot does.
            None => {
                let last = kept.len() - 1;
                let mut places: Vec<(u32, usize)> = kept
                    .iter()
                    .enumerate()
                    .flat_map(|(p, plot)| plot.series.iter().map(move |s| (s.index, p)))
                    .collect();
                places.sort_unstable();
                let mut plots: Vec<Plot> = kept
                    .iter()
                    .map(|p| Plot {
                        series: Vec::new(),
                        ..p.clone()
                    })
                    .collect();
                for (n, mut s) in made.into_iter().enumerate() {
                    let p = places.get(n).map_or(last, |(_, p)| *p);
                    if let Some(form) = ChartForm::of(&kept[p]) {
                        form.dress(&mut s);
                    }
                    plots[p].series.push(s);
                }
                plots.retain(|p| !p.series.is_empty());
                // A chart has its primary axes first.
                if plots.iter().all(|p| p.secondary) {
                    plots.iter_mut().for_each(|p| p.secondary = false);
                }
                out.plots = plots;
            }
        }
        if chart.has_automatic_title() {
            out.title_itself();
        }
        Ok(out)
    }

    /// The formula a chart reads `cells` with: a range for each run of
    /// them beside each other, several in parentheses.
    fn cells_formula(&self, cells: &[Cell]) -> String {
        let mut runs: Vec<(SheetId, CellRange)> = Vec::new();
        for &(sheet, at) in cells {
            if let Some((s, r)) = runs.last_mut()
                && *s == sheet
            {
                let down =
                    at.col == r.end.col && r.start.col == r.end.col && at.row == r.end.row + 1;
                let along =
                    at.row == r.end.row && r.start.row == r.end.row && at.col == r.end.col + 1;
                if down || along {
                    r.end = at;
                    continue;
                }
            }
            runs.push((sheet, CellRange::single(at)));
        }
        let texts: Vec<String> = runs
            .iter()
            .map(|(s, r)| {
                format!(
                    "{}!{}",
                    quote_sheet_name(self.sheet_name(*s)),
                    absolute_range(*r)
                )
            })
            .collect();
        match texts.as_slice() {
            [one] => one.clone(),
            many => format!("({})", many.join(",")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartForm, ChartType, LegendPos};

    /// `rows` from A1 as `form`, `without` taken out, with its series'
    /// formulas before and after each of two switches.
    fn switched(rows: &[&str], form: ChartForm, without: Option<usize>) -> [String; 3] {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut end = CellRef::new(0, 0);
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                end = CellRef::new(r as u32, c as u32);
                book.set_input(sheet, end, text).unwrap();
            }
        }
        let range = CellRange::new(CellRef::new(0, 0), end);
        let mut chart = book.chart_from_range(sheet, range, form).unwrap();
        if let Some(n) = without {
            assert!(chart.remove_series(n));
        }
        let shown = |c: &Chart| -> String {
            let part = |s: &Option<Source>| {
                let f = s.as_ref().and_then(|s| s.formula.clone());
                f.unwrap_or_default()
                    .replace("Sheet1!", "")
                    .replace('$', "")
            };
            let one = |s: &Series| {
                format!(
                    "{};{};{}",
                    part(&s.name),
                    part(&s.categories),
                    part(&s.values)
                )
            };
            c.all_series().map(one).collect::<Vec<_>>().join(" | ")
        };
        let turned = book.chart_switched(sheet, &chart).unwrap();
        assert_eq!(turned.form(), Some(form));
        let back = book.chart_switched(sheet, &turned).unwrap();
        [shown(&chart), shown(&turned), shown(&back)]
    }

    /// What Excel 365's `Chart.PlotBy` makes of the same cells.
    #[test]
    fn rows_and_columns_change_places_as_in_excel() {
        let column = ChartForm::ClusteredColumn;
        let [_, turned, back] = switched(&["M N S W", "Jan 1 2 3", "Feb 4 5 6"], column, None);
        // Three columns over two rows start as rows.
        assert_eq!(turned, "B1;A2:A3;B2:B3 | C1;A2:A3;C2:C3 | D1;A2:A3;D2:D3");
        assert_eq!(back, "A2;B1:D1;B2:D2 | A3;B1:D1;B3:D3");
        let [_, turned, _] = switched(&["1 2 3", "4 5 6"], column, None);
        assert_eq!(turned, ";;A1:A2 | ;;B1:B2 | ;;C1:C2");
        let [_, turned, _] = switched(&["N 1 2", "S 4 5", "W 6 7"], column, None);
        assert_eq!(turned, "A1;;B1:C1 | A2;;B2:C2 | A3;;B3:C3");
        let [_, turned, back] = switched(&["M N", "a 1", "b 2", "c 3"], column, None);
        assert_eq!(turned, "A2;B1;B2 | A3;B1;B3 | A4;B1;B4");
        assert_eq!(back, "B1;A2:A4;B2:B4");
        // Lines that do not touch.
        let rows = [
            "M N S W",
            "Jan 1 2 3",
            "Feb 4 5 6",
            "Mar 7 8 9",
            "Apr 1 2 3",
        ];
        let [was, turned, back] = switched(&rows, column, Some(1));
        assert!(turned.starts_with("A2;(B1,D1);(B2,D2) | A3;(B1,D1);(B3,D3)"));
        assert_eq!(back, was);
    }

    #[test]
    fn a_scatter_charts_x_values_turn_with_the_rest() {
        let rows = ["X Y Z", "1 2 3", "4 5 6", "7 8 9", "8 9 1"];
        let [was, turned, back] = switched(&rows, ChartForm::Scatter, None);
        assert_eq!(was, "B1;A2:A5;B2:B5 | C1;A2:A5;C2:C5");
        assert_eq!(
            turned,
            ";A1:C1;A2:C2 | ;A1:C1;A3:C3 | ;A1:C1;A4:C4 | ;A1:C1;A5:C5"
        );
        assert_eq!(back, was);
    }

    /// Excel's `PlotBy` over a line on the secondary axes beside columns:
    /// the series take the kinds of those in their places.
    #[test]
    fn a_combination_keeps_its_kinds() {
        use crate::chart::SeriesForm;
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rows = ["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 6"];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                let at = CellRef::new(r as u32, c as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        let mut chart = book
            .chart_from_range(sheet, range, ChartType::Column)
            .unwrap();
        chart.set_series_forms(&[
            SeriesForm {
                index: 0,
                form: ChartForm::ClusteredColumn,
                secondary: false,
            },
            SeriesForm {
                index: 1,
                form: ChartForm::LineMarkers,
                secondary: true,
            },
        ]);
        let kinds = |c: &Chart| -> Vec<(bool, bool, usize)> {
            c.plots
                .iter()
                .map(|p| {
                    let line = matches!(p.kind, PlotKind::Line { .. });
                    (line, p.secondary, p.series.len())
                })
                .collect()
        };
        assert_eq!(kinds(&chart), [(false, false, 1), (true, true, 1)]);
        let turned = book.chart_switched(sheet, &chart).unwrap();
        assert_eq!(kinds(&turned), [(false, false, 1), (true, true, 2)]);
        let marks: Vec<_> = turned.all_series().map(|s| s.markers).collect();
        assert_eq!(marks, [None, Some(true), Some(true)]);
    }

    #[test]
    fn what_cannot_be_switched_says_so_and_the_rest_stays() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, row) in ["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 6"]
            .iter()
            .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                let at = CellRef::new(r as u32, c as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        let mut chart = book
            .chart_from_range(sheet, range, ChartType::Column)
            .unwrap();
        chart.legend = Some(LegendPos::Left);
        chart.set_title("Sales");
        chart.set_series_color(0, Some(0xFF0000));
        let turned = book.chart_switched(sheet, &chart).unwrap();
        assert_eq!(turned.legend, Some(LegendPos::Left));
        assert_eq!(turned.title_input(), "Sales");
        assert!(!turned.series_has_color(0));
        // Series of other lengths make no block.
        chart
            .set_series_input(0, crate::chart::SeriesPart::Values, "=Sheet1!$B$2:$B$3")
            .unwrap();
        assert!(book.chart_switched(sheet, &chart).is_err());
        let one = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 1));
        let bubbles = book
            .chart_from_range(sheet, one, ChartType::Bubble)
            .unwrap();
        assert!(book.chart_switched(sheet, &bubbles).is_err());
        // More points than a chart has series.
        for r in 0..300 {
            book.set_input(sheet, CellRef::new(r, 5), "1").unwrap();
        }
        let long = CellRange::new(CellRef::new(0, 5), CellRef::new(299, 5));
        let long = book.chart_from_range(sheet, long, ChartType::Line).unwrap();
        assert!(
            book.chart_switched(sheet, &long)
                .unwrap_err()
                .contains("255")
        );
    }
}
