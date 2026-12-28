//! PivotCharts: charts of a pivot table, drawn from what the table shows
//! and kept in step with it.
//!
//! Such a chart has a series for each column of the table's body and a
//! point for each of its lines, the totals and the headings of groups left
//! out. How each series is drawn goes by the items it is of and not by its
//! place: the table keeps a format for every series the chart has had
//! (`chartFormats`, [`PivotFormatKind::Chart`]) and the chart the look of
//! each, so that one hidden by a filter comes back as it was. All of it as
//! measured in Excel 365 (`tools/oracle/windows/make-pivot-charts.ps1`).

use std::collections::HashMap;
use std::sync::Arc;

use super::drawings::{Drawing, DrawingId, DrawingKind};
use super::pivot_formats::{
    PivotArea, PivotAreaKind, PivotFormat, PivotFormatKind, PivotReference,
};
use super::pivot_hand::label_in;
use super::pivots::{PIVOT_FOLDED, PivotDim, PivotLine, PivotTable};
use crate::chart::{
    ButtonKind, ButtonSpec, ButtonsShown, Chart, ChartForm, Datum, LegendPos, PivotLink, Series,
    Source,
};
use crate::{Book, CellRange, CellRef, CellValue, SheetId, formula, print::absolute_range};

/// What a pivot table gives its charts to draw.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotPlot {
    /// The items each point sums, level by level.
    pub points: Vec<Vec<String>>,
    /// The labels of the points, a list for each level of the rows and the
    /// outermost first; an outer level's only at the first of its group.
    pub levels: Vec<Vec<String>>,
    pub series: Vec<PivotSeries>,
}

/// A column of a pivot table's body, as a series.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotSeries {
    /// The items it sums, level by level.
    pub key: Vec<String>,
    pub name: String,
    pub values: Vec<Option<f64>>,
    pub format: Option<String>,
    /// What Excel writes that it reads: every line of the table, its
    /// totals too.
    pub name_cells: String,
    pub category_cells: String,
    pub value_cells: String,
}

/// The lines (or columns) of a body that a chart draws: each item but the
/// headings of a group whose items follow.
fn drawn(lines: &[PivotLine], keys: &[Vec<String>]) -> Vec<usize> {
    let item = |i: usize| matches!(lines[i], PivotLine::Item { .. });
    (0..lines.len().min(keys.len()))
        .filter(|&i| item(i))
        .filter(|&i| {
            let next = (i + 1..lines.len().min(keys.len()))
                .find(|&n| !matches!(lines[n], PivotLine::Blank { .. }));
            next.is_none_or(|n| {
                !(item(n) && keys[n].len() > keys[i].len() && keys[n].starts_with(&keys[i]))
            })
        })
        .collect()
}

/// The labels of the items along one axis, level by level, those of the
/// outer levels only where a group of theirs starts.
fn levels_of(
    keys: &[&Vec<String>],
    depth: usize,
    label: &dyn Fn(usize, &str) -> String,
) -> Vec<Vec<String>> {
    (0..depth)
        .map(|level| {
            keys.iter()
                .enumerate()
                .map(|(i, key)| {
                    let Some(item) = key.get(level).filter(|k| *k != PIVOT_FOLDED) else {
                        return String::new();
                    };
                    let same = level + 1 < depth
                        && i > 0
                        && keys[i - 1].get(..=level) == key.get(..=level);
                    if same {
                        String::new()
                    } else {
                        label(level, item)
                    }
                })
                .collect()
        })
        .collect()
}

/// Whether what `area` names is all among the items `key` of `dims`.
fn takes_in(area: &PivotArea, dims: &[PivotDim], key: &[String]) -> bool {
    area.references.iter().all(|r| {
        let at = dims.iter().position(|d| *d == r.dim);
        match at.and_then(|at| key.get(at)) {
            Some(item) => r.items.is_empty() || r.items.contains(item),
            // A single value field is in every series, and on no axis.
            None => r.dim == PivotDim::Values && !dims.contains(&r.dim) && r.items == ["0"],
        }
    })
}

impl PivotTable {
    /// The number of the table's format for the series `key` of the chart
    /// it knows as `chart`: the one naming just its items, or else the one
    /// naming the most of them, and whether it is the first.
    fn chart_format(&self, chart: u32, key: &[String]) -> Option<(u32, bool)> {
        let dims = self.col_dims();
        let whole = key.iter().filter(|k| *k != PIVOT_FOLDED).count()
            + usize::from(!dims.contains(&PivotDim::Values));
        self.formats
            .iter()
            .filter_map(|f| match f.kind {
                PivotFormatKind::Chart {
                    chart: c,
                    format,
                    series: true,
                } if c == chart => {
                    let area = f.areas.first()?;
                    takes_in(area, &dims, key).then_some((area.references.len(), format))
                }
                _ => None,
            })
            .max_by_key(|(count, format)| (*count, std::cmp::Reverse(*format)))
            .map(|(count, format)| (format, count == whole))
    }

    /// A format for the series `key` of `chart`, numbered `format`, as
    /// Excel writes one: the value field first, then the fields in order.
    fn new_chart_format(&self, chart: u32, format: u32, key: &[String]) -> PivotFormat {
        let dims = self.col_dims();
        let mut references: Vec<PivotReference> = dims
            .iter()
            .zip(key)
            .filter(|(_, item)| *item != PIVOT_FOLDED)
            .map(|(dim, item)| PivotReference {
                dim: *dim,
                items: vec![item.clone()],
                subtotal: false,
            })
            .collect();
        if !dims.contains(&PivotDim::Values) {
            references.push(PivotReference {
                dim: PivotDim::Values,
                items: vec!["0".to_owned()],
                subtotal: false,
            });
        }
        references.sort_by_key(|r| match r.dim {
            PivotDim::Values => 0,
            PivotDim::Field(f) => f + 1,
        });
        PivotFormat {
            kind: PivotFormatKind::Chart {
                chart,
                format,
                series: true,
            },
            areas: vec![PivotArea {
                kind: PivotAreaKind::Data,
                data_only: true,
                references,
                ..PivotArea::default()
            }],
            place: None,
        }
    }

    /// The next number no format of `chart` has.
    fn next_chart_format(&self, chart: u32) -> u32 {
        self.formats
            .iter()
            .filter_map(|f| match f.kind {
                PivotFormatKind::Chart {
                    chart: c, format, ..
                } if c == chart => Some(format.saturating_add(1)),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }
}

impl Book {
    /// What pivot table `index` gives its charts to draw; `None` when
    /// what its lines are is not known.
    pub fn pivot_plot(&self, index: usize) -> Option<PivotPlot> {
        let (lines, columns) = self.pivot_keys(index)?;
        let pivot = &self.pivots[index];
        if pivot.data.is_empty() {
            return Some(PivotPlot::default());
        }
        let start = pivot.range.start;
        let body = CellRef::new(start.row + pivot.header_rows, start.col + pivot.label_cols);
        // What the table shows for each item, as it shows it.
        let mut shown: HashMap<(usize, String), String> = HashMap::new();
        let mut see = |at: CellRef| {
            if let Some(label) = label_in(pivot, &lines, &columns, at)
                && let Some(text) = self.display(pivot.sheet, at)
            {
                shown.entry(label).or_insert(text);
            }
        };
        for i in 0..pivot.lines.len() as u32 {
            (0..pivot.label_cols).for_each(|c| see(CellRef::new(body.row + i, start.col + c)));
        }
        for i in 0..pivot.columns.len() as u32 {
            (0..pivot.header_rows).for_each(|r| see(CellRef::new(start.row + r, body.col + i)));
        }
        let label = |dim: Option<&PivotDim>, item: &str| -> String {
            match dim {
                Some(PivotDim::Values) => {
                    let field = item.parse::<usize>().ok().and_then(|i| pivot.data.get(i));
                    field.map(|d| d.name.clone()).unwrap_or_default()
                }
                Some(PivotDim::Field(f)) => {
                    let known = shown.get(&(*f, item.to_owned())).cloned();
                    known.unwrap_or_else(|| pivot.fields[*f].item_caption(item).to_owned())
                }
                None => item.to_owned(),
            }
        };
        let sheet = formula::quote_sheet_name(self.sheet_name(pivot.sheet));
        let cells = |from: CellRef, to: CellRef| {
            format!("{sheet}!{}", absolute_range(CellRange::new(from, to)))
        };

        let rows = drawn(&pivot.lines, &lines);
        let row_dims = pivot.row_dims();
        let points: Vec<Vec<String>> = rows.iter().map(|&i| lines[i].clone()).collect();
        let levels = if row_dims.is_empty() {
            vec![vec!["Total".to_owned(); points.len()]]
        } else {
            let keys: Vec<&Vec<String>> = points.iter().collect();
            levels_of(&keys, row_dims.len(), &|level, item| {
                label(row_dims.get(level), item)
            })
        };
        let last_row = body.row + (pivot.lines.len() as u32).max(1) - 1;
        let categories = cells(
            CellRef::new(body.row, start.col),
            CellRef::new(last_row, start.col + pivot.label_cols.max(1) - 1),
        );
        let col_dims = pivot.col_dims();
        let series = drawn(&pivot.columns, &columns)
            .into_iter()
            .map(|c| {
                let col = body.col + c as u32;
                let key = columns[c].clone();
                let words: Vec<String> = key
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| *item != PIVOT_FOLDED)
                    .map(|(level, item)| label(col_dims.get(level), item))
                    .collect();
                let mut format = None;
                let values = rows
                    .iter()
                    .map(|&r| {
                        let at = CellRef::new(body.row + r as u32, col);
                        let number = match self.get(pivot.sheet, at)? {
                            CellValue::Number(n) => Some(*n),
                            CellValue::Bool(b) => Some(f64::from(u8::from(*b))),
                            _ => Some(0.),
                        };
                        if format.is_none() {
                            format = self.format_at(pivot.sheet, at).map(|f| f.code().to_owned());
                        }
                        number
                    })
                    .collect();
                PivotSeries {
                    name: match words.is_empty() {
                        true => "Total".to_owned(),
                        false => words.join(" - "),
                    },
                    key,
                    values,
                    format,
                    name_cells: cells(
                        CellRef::new(start.row, col),
                        CellRef::new(body.row.max(start.row + 1) - 1, col),
                    ),
                    category_cells: categories.clone(),
                    value_cells: cells(CellRef::new(body.row, col), CellRef::new(last_row, col)),
                }
            })
            .collect();
        Some(PivotPlot {
            points,
            levels,
            series,
        })
    }

    /// The pivot table a chart is of, by index.
    pub fn pivot_of_chart(&self, chart: &Chart) -> Option<usize> {
        let (sheet, name) = chart.pivot.as_ref()?.table.as_ref()?;
        self.pivots
            .iter()
            .position(|p| p.sheet == *sheet && p.name.eq_ignore_ascii_case(name))
            .filter(|_| self.contains_sheet(*sheet))
    }

    /// Every chart of a pivot table, by the sheet and drawing it is in.
    fn linked_charts(&self) -> Vec<(SheetId, DrawingId, Arc<Chart>)> {
        self.sheets
            .iter()
            .flat_map(|s| self.drawings(s.id).map(move |d| (s.id, d)))
            .filter_map(|(sheet, d)| match &d.kind {
                DrawingKind::Chart(c) if c.pivot.is_some() => Some((sheet, d.id, c.clone())),
                _ => None,
            })
            .collect()
    }

    /// The charts of pivot table `index`.
    pub fn charts_of_pivot(&self, index: usize) -> Vec<(SheetId, DrawingId)> {
        self.linked_charts()
            .into_iter()
            .filter(|(_, _, c)| self.pivot_of_chart(c) == Some(index))
            .map(|(sheet, id, _)| (sheet, id))
            .collect()
    }

    /// The PivotCharts as they are, for a [`super::PivotSnapshot`].
    pub(super) fn pivot_chart_state(&self) -> Vec<(SheetId, DrawingId, DrawingKind)> {
        self.linked_charts()
            .into_iter()
            .map(|(sheet, id, chart)| (sheet, id, DrawingKind::Chart(chart)))
            .collect()
    }

    /// Puts PivotCharts back as [`Self::pivot_chart_state`] had them,
    /// returning those it replaced and the ones there are now.
    pub(super) fn restore_pivot_chart_state(
        &mut self,
        state: Vec<(SheetId, DrawingId, DrawingKind)>,
    ) -> Vec<(SheetId, DrawingId, DrawingKind)> {
        let mut now = self.pivot_chart_state();
        for (sheet, id, _) in &state {
            if !now.iter().any(|(s, i, _)| (s, i) == (sheet, id))
                && let Some(drawing) = self.drawing(*sheet, *id)
            {
                now.push((*sheet, *id, drawing.kind.clone()));
            }
        }
        self.restore_charts(state);
        now
    }

    /// Finds the tables of the PivotCharts a file has, once its pivot
    /// tables and drawings are both read, and which of the tables' formats
    /// each series has. Of a chart an .xls keeps, the values are those of
    /// every line of the table, headings and totals too: it is made to draw
    /// what the table shows.
    pub fn bind_pivot_charts(&mut self) {
        for (sheet, id, chart) in self.linked_charts() {
            let mut chart = Chart::clone(&chart);
            let Some(link) = chart.pivot.as_mut() else {
                continue;
            };
            let after = &link.source[link.source_file().len()..];
            let found = self.pivots.iter().position(|p| {
                let name = format!("{}!{}", self.sheet_name(p.sheet), p.name);
                name.eq_ignore_ascii_case(after)
                    || format!(
                        "{}!{}",
                        formula::quote_sheet_name(self.sheet_name(p.sheet)),
                        p.name
                    )
                    .eq_ignore_ascii_case(after)
            });
            let Some(index) = found else {
                continue;
            };
            let mut stale = None;
            let pivot = &self.pivots[index];
            link.table = Some((pivot.sheet, pivot.name.clone()));
            let count = chart.plots.iter().map(|p| p.series.len()).sum::<usize>();
            if let Some(plot) = self.pivot_plot(index).filter(|p| p.series.len() == count) {
                for series in &plot.series {
                    let known = pivot.chart_format(link.id, &series.key);
                    let own = known.filter(|(n, whole)| *whole || !link.worn.contains(&Some(*n)));
                    link.worn.push(own.map(|(n, _)| n));
                }
                link.keys = plot.series.iter().map(|s| s.key.clone()).collect();
                link.points = plot.points.clone();
                let count = |s: &Series| s.values.as_ref().map_or(0, |v| v.cached.len());
                // Without rows, the first cell is a value and no name.
                let is_nameless = pivot.row_dims().is_empty();
                let is_number = |s: &Series| {
                    let names = s.categories.as_ref().map_or(&[][..], |c| &c.cached);
                    names.iter().any(|d| matches!(d, Some(Datum::Number(_))))
                };
                let mut series = chart.plots.iter().flat_map(|p| &p.series);
                stale = series
                    .any(|s| count(s) != plot.points.len() || is_nameless && is_number(s))
                    .then_some(plot);
            }
            let shown = chart.shown_formats();
            if let Some(link) = chart.pivot.as_mut() {
                link.shown = shown;
            }
            if let Some(plot) = stale {
                let made = chart.follow_pivot(&self.pivots[index], &plot);
                self.pivots[index].formats.extend(made);
            }
            self.set_chart(sheet, id, chart);
        }
    }

    /// Has the charts of pivot table `index` draw what it shows now.
    pub(super) fn sync_pivot_charts(&mut self, index: usize) {
        let charts = self.charts_of_pivot(index);
        if charts.is_empty() {
            return;
        }
        let Some(plot) = self.pivot_plot(index) else {
            return;
        };
        for (sheet, id) in charts {
            let Some(DrawingKind::Chart(chart)) = self.drawing(sheet, id).map(|d| &d.kind) else {
                continue;
            };
            let mut chart = Chart::clone(chart);
            let made = chart.follow_pivot(&self.pivots[index], &plot);
            if !made.is_empty() {
                let pivot = &mut self.pivots[index];
                pivot.formats.extend(made);
                // They name items as the table's own definition lists them.
                (pivot.refreshed, pivot.rearranged) = (true, true);
            }
            self.set_chart(sheet, id, chart);
        }
    }

    /// Has the charts of the table `old` on `sheet` name it as `new`.
    pub(super) fn rename_pivot_in_charts(&mut self, sheet: SheetId, old: &str, new: &str) {
        self.relink_pivot_charts((sheet, old), (sheet, new));
    }

    /// Has the charts of a table, by its sheet and name, follow it to
    /// another sheet or name.
    pub(super) fn relink_pivot_charts(&mut self, from: (SheetId, &str), to: (SheetId, &str)) {
        for (sheet, id, chart) in self.linked_charts() {
            let mut chart = Chart::clone(&chart);
            let link = chart.pivot.as_mut().expect("a linked chart");
            if let Some((on, name)) = &mut link.table
                && *on == from.0
                && name.eq_ignore_ascii_case(from.1)
            {
                (*on, *name) = (to.0, to.1.to_owned());
                self.set_chart(sheet, id, chart);
            }
        }
    }

    /// Makes ordinary charts, their values written in them, of the charts
    /// of the pivot tables `going` says are going, as Excel does. Gives
    /// back the charts as they were.
    pub(super) fn unlink_pivot_charts(
        &mut self,
        going: &dyn Fn(&PivotTable) -> bool,
    ) -> Vec<(SheetId, DrawingId, DrawingKind)> {
        let mut before = Vec::new();
        for (sheet, id, chart) in self.linked_charts() {
            let of = chart.pivot.as_ref().and_then(|l| l.table.as_ref());
            let goes = of.is_some_and(|(on, name)| {
                self.pivots
                    .iter()
                    .any(|p| p.sheet == *on && p.name.eq_ignore_ascii_case(name) && going(p))
            });
            if goes {
                before.push((sheet, id, DrawingKind::Chart(chart.clone())));
                self.set_chart(sheet, id, chart.without_pivot());
            }
        }
        before
    }

    /// Gives a chart about to join the book a number its table has given
    /// no other, with the table's formats for the one it is a copy of.
    pub(super) fn number_pivot_chart(&mut self, drawing: &mut Drawing) {
        let DrawingKind::Chart(chart) = &drawing.kind else {
            return;
        };
        let Some(index) = self.pivot_of_chart(chart) else {
            return;
        };
        let old = chart.pivot.as_ref().map_or(0, |l| l.id);
        let used: Vec<u32> = self
            .linked_charts()
            .iter()
            .filter(|(_, _, c)| self.pivot_of_chart(c) == Some(index))
            .filter_map(|(_, _, c)| Some(c.pivot.as_ref()?.id))
            .collect();
        if !used.contains(&old) {
            return;
        }
        let pivot = &mut self.pivots[index];
        let formats = pivot.formats.iter().filter_map(|f| match f.kind {
            PivotFormatKind::Chart { chart, .. } => Some(chart),
            _ => None,
        });
        let new = crate::free_number(used.iter().copied().chain(formats));
        let copies: Vec<PivotFormat> = pivot
            .formats
            .iter()
            .filter_map(|f| match f.kind {
                PivotFormatKind::Chart {
                    chart,
                    format,
                    series,
                } if chart == old => Some(PivotFormat {
                    kind: PivotFormatKind::Chart {
                        chart: new,
                        format,
                        series,
                    },
                    areas: f.areas.clone(),
                    place: None,
                }),
                _ => None,
            })
            .collect();
        pivot.formats.extend(copies);
        (pivot.refreshed, pivot.rearranged) = (true, true);
        let mut chart = Chart::clone(chart);
        if let Some(link) = &mut chart.pivot {
            link.id = new;
        }
        drawing.kind = DrawingKind::Chart(Arc::new(chart));
    }

    /// Gives the PivotCharts of `sheet`, a copy, numbers of their own.
    pub(super) fn renumber_pivot_charts(&mut self, sheet: SheetId) {
        let copies: Vec<Drawing> = self
            .drawings(sheet)
            .filter(|d| matches!(&d.kind, DrawingKind::Chart(c) if c.pivot.is_some()))
            .cloned()
            .collect();
        for mut copy in copies {
            self.number_pivot_chart(&mut copy);
            self.set_drawing_kind(sheet, copy.id, copy.kind);
        }
    }

    /// A chart of pivot table `index`, of the kind `form`, looking as
    /// Excel makes a new one: every button shown and a legend at the
    /// right. Its formats are given to the table when it is added
    /// ([`Book::add_drawing`]) and it is worked out
    /// ([`Book::settle_pivot_chart`]).
    pub fn pivot_chart(&self, index: usize, form: ChartForm) -> Option<Chart> {
        let pivot = self.pivots.get(index)?;
        let id = self
            .linked_charts()
            .iter()
            .filter(|(_, _, c)| self.pivot_of_chart(c) == Some(index))
            .filter_map(|(_, _, c)| Some(c.pivot.as_ref()?.id.saturating_add(1)))
            .chain(pivot.formats.iter().filter_map(|f| match f.kind {
                PivotFormatKind::Chart { chart, .. } => Some(chart.saturating_add(1)),
                _ => None,
            }))
            .max()
            .unwrap_or(0);
        let mut chart = Chart {
            accents: self.chart_accents(),
            grounds: self.chart_grounds(),
            legend: Some(LegendPos::Right),
            pivot: Some(PivotLink::new(pivot.sheet, pivot.name.clone(), id)),
            // Turned as Excel turns a new chart of the form, if it has depth.
            view: form.view(),
            ..Chart::default()
        };
        chart.value_axis.gridlines = true;
        chart.plots = form.empty_plots();
        let plot = self.pivot_plot(index)?;
        // The formats it asks for are the table's once it is in the book.
        chart.follow_pivot_as(pivot, &plot, Some(form));
        chart.pivot.as_mut()?.worn.clear();
        Some(chart)
    }

    /// Works out a chart just added to the book, and gives its table the
    /// formats of its series.
    pub fn settle_pivot_chart(&mut self, sheet: SheetId, id: DrawingId) {
        let index = match self.drawing(sheet, id).map(|d| &d.kind) {
            Some(DrawingKind::Chart(chart)) => self.pivot_of_chart(chart),
            _ => None,
        };
        if let Some(index) = index {
            self.sync_pivot_charts(index);
        }
    }

    /// The buttons a PivotChart shows for its table's fields; `None` for
    /// another chart.
    pub(crate) fn field_buttons_of(&self, chart: &Chart) -> Option<ButtonsShown> {
        let link = chart.pivot.as_ref()?;
        let pivot = &self.pivots[self.pivot_of_chart(chart)?];
        let mut out = ButtonsShown {
            empty: pivot.has_no_fields() || pivot.data.is_empty(),
            ..ButtonsShown::default()
        };
        let on = link.buttons;
        if !on.shown {
            return Some(out);
        }
        let field = |f: usize| ButtonSpec {
            kind: ButtonKind::Field(f),
            text: pivot
                .fields
                .get(f)
                .map(|f| f.shown_name().to_owned())
                .unwrap_or_default(),
            filtered: pivot.filters_out(f),
        };
        let values = |text: &str| ButtonSpec {
            kind: ButtonKind::Values,
            text: text.to_owned(),
            filtered: false,
        };
        let along = |dims: Vec<PivotDim>| -> Vec<ButtonSpec> {
            dims.into_iter()
                .map(|dim| match dim {
                    PivotDim::Field(f) => field(f),
                    PivotDim::Values => values("Values"),
                })
                .collect()
        };
        if on.filters {
            out.filters = pivot.filters.iter().map(|(f, _)| field(*f)).collect();
        }
        if on.values {
            out.values = pivot.data.iter().map(|d| values(&d.name)).collect();
        }
        let (mut points, mut series) = (along(pivot.row_dims()), along(pivot.col_dims()));
        // A pie has its points in its legend; under it, their button is
        // where another chart has its axis'.
        if chart.has_points_in_legend()
            && !(series.is_empty() && matches!(chart.legend, None | Some(LegendPos::Bottom)))
        {
            std::mem::swap(&mut points, &mut series);
        }
        if on.axis {
            out.axis = points;
        }
        if on.legend && chart.legend.is_some() {
            out.legend = series;
        }
        out.expand = on.expand && pivot.rows.len() > 1;
        Some(out)
    }
}

impl Chart {
    /// The chart without its table: an ordinary one, what it draws now
    /// written in it.
    pub(crate) fn without_pivot(&self) -> Self {
        let mut chart = self.clone();
        let Some(link) = chart.pivot.take() else {
            return chart;
        };
        let several = link.levels.len() > 1;
        for series in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
            for source in [&mut series.name, &mut series.categories, &mut series.values]
                .into_iter()
                .flatten()
            {
                (source.formula, source.slot) = (None, None);
            }
            if let Some(source) = series.categories.as_mut().filter(|_| several) {
                source.cached = joined_levels(&link.levels)
                    .into_iter()
                    .map(|t| Some(Datum::Text(t)))
                    .collect();
            }
        }
        chart
    }

    /// Gives the chart the series of `plot`, what `pivot` shows, each
    /// drawn as the items it is of were. Returns the formats for new ones,
    /// which the table is to be given.
    fn follow_pivot(&mut self, pivot: &PivotTable, plot: &PivotPlot) -> Vec<PivotFormat> {
        self.follow_pivot_as(pivot, plot, None)
    }

    /// [`Chart::follow_pivot`] for a chart of the form `new` where it has
    /// no series yet: a radar's plot does not say whether its series have
    /// markers.
    fn follow_pivot_as(
        &mut self,
        pivot: &PivotTable,
        plot: &PivotPlot,
        new: Option<ChartForm>,
    ) -> Vec<PivotFormat> {
        let (now, shown) = (self.pivot_formats(), self.shown_formats());
        let Some(mut link) = self.pivot.take() else {
            return Vec::new();
        };
        // The looks there are, by the format of each, and the fills of
        // single points.
        link.formats = now;
        link.shown
            .retain(|(n, _, _)| !shown.iter().any(|(m, _, _)| m == n));
        link.shown.extend(shown);
        for was in &self.plots {
            for series in &was.series {
                let Some(key) = link.keys.get(series.index as usize).cloned() else {
                    continue;
                };
                let count = link.points.len() as u32;
                for (i, color) in &series.point_fills {
                    let own = self.automatic_point_tone(*i, count).rgb(&self.accents);
                    let Some(point) = link.points.get(*i as usize) else {
                        continue;
                    };
                    link.point_fills.retain(|(k, p, _)| (k, p) != (&key, point));
                    if !(was.vary_colors && *color == own) {
                        link.point_fills.push((key.clone(), point.clone(), *color));
                    }
                }
            }
        }
        // The looks of formats the table no longer has stay, unused, as
        // Excel leaves them; their numbers are not given again.
        let looks = link.formats.iter().map(|(n, _, _)| n.saturating_add(1));
        let unused = looks.max().unwrap_or(0);
        let mut formats = Vec::new();
        let mut table = pivot.clone();
        // What a series of a new item looks like, colour apart.
        let mut plain = self
            .plots
            .first()
            .and_then(|p| p.series.first())
            .cloned()
            .unwrap_or_default();
        (plain.fill, plain.line) = (None, None);
        plain.point_fills.clear();
        plain.extras = Default::default();
        plain.detail = Default::default();
        let fresh = self.plots.iter().all(|p| p.series.is_empty());
        if self.plots.is_empty() {
            self.plots = ChartForm::ClusteredColumn.empty_plots();
        }
        if fresh {
            plain = match new {
                Some(form) => form.dressed_series(),
                None => self.dressed_series(),
            };
        }
        for p in &mut self.plots {
            p.series.clear();
        }
        link.worn.clear();
        for (i, series) in plot.series.iter().enumerate() {
            let known = table.chart_format(link.id, &series.key);
            let (at, mut look) = known
                .and_then(|(n, _)| {
                    let mut looks = link.shown.iter().chain(&link.formats);
                    looks.find(|(f, _, _)| *f == n)
                })
                .map(|(_, p, look)| (*p, look.clone()))
                .unwrap_or((0, plain.clone()));
            // The first series a wider format is for takes it as its own, as
            // Excel has it.
            let own = known.filter(|(n, whole)| *whole || !link.worn.contains(&Some(*n)));
            let format = own.map_or_else(
                || {
                    let n = table.next_chart_format(link.id).max(unused);
                    let made = table.new_chart_format(link.id, n, &series.key);
                    table.formats.push(made.clone());
                    formats.push(made);
                    link.formats.push((n, at, look.clone()));
                    n
                },
                |(n, _)| n,
            );
            let old = |source: &Option<Source>| {
                let slot = source.as_ref().and_then(|s| s.slot);
                slot.filter(|_| own.is_some())
            };
            // Written as it was where it names the same cells: Excel quotes
            // fewer sheets' names.
            let bare = |f: &str| f.replace('\'', "");
            let source = |was: &Option<Source>, formula: &str, slot, cached, format| {
                let was = was.as_ref().and_then(|s| s.formula.as_ref());
                let same = was.filter(|w| bare(w) == bare(formula)).cloned();
                Some(Source {
                    formula: Some(same.unwrap_or_else(|| formula.to_owned())),
                    slot,
                    cached,
                    format,
                })
            };
            let text = |t: &String| (!t.is_empty()).then(|| Datum::Text(t.clone()));
            look.index = i as u32;
            look.name = source(
                &look.name,
                &series.name_cells,
                old(&look.name),
                vec![Some(Datum::Text(series.name.clone()))],
                None,
            );
            look.categories = source(
                &look.categories,
                &series.category_cells,
                old(&look.categories),
                plot.levels.last().into_iter().flatten().map(text).collect(),
                None,
            );
            look.values = source(
                &look.values,
                &series.value_cells,
                old(&look.values),
                series.values.iter().map(|v| v.map(Datum::Number)).collect(),
                series.format.clone(),
            );
            look.point_fills = plot
                .points
                .iter()
                .enumerate()
                .filter_map(|(i, point)| {
                    let kept = &link.point_fills;
                    let own = kept.iter().find(|(k, p, _)| (k, p) == (&series.key, point));
                    own.map(|(_, _, color)| (i as u32, *color))
                })
                .collect();
            let at = at.min(self.plots.len() - 1);
            self.plots[at].series.push(look);
            link.worn.push(Some(format));
        }
        link.keys = plot.series.iter().map(|s| s.key.clone()).collect();
        link.points.clone_from(&plot.points);
        link.levels.clone_from(&plot.levels);
        self.pivot = Some(link);
        // As they are now, for what the user changes to be told by.
        let shown = self.shown_formats();
        if let Some(link) = &mut self.pivot {
            link.shown
                .retain(|(n, _, _)| !shown.iter().any(|(m, _, _)| m == n));
            link.shown.extend(shown);
        }
        formats
    }
}

/// The levels of categories as one label each: "East Apples".
fn joined_levels(levels: &[Vec<String>]) -> Vec<String> {
    let count = levels.first().map_or(0, Vec::len);
    let mut now = vec![String::new(); levels.len()];
    (0..count)
        .map(|i| {
            for (level, word) in levels.iter().zip(&mut now) {
                // Levels read from a crafted file can be of any length.
                let said = level.get(i).map_or("", String::as_str);
                if !said.is_empty() || std::ptr::eq(level, &levels[levels.len() - 1]) {
                    said.clone_into(word);
                }
            }
            let words: Vec<&str> = now
                .iter()
                .map(String::as_str)
                .filter(|w| !w.is_empty())
                .collect();
            words.join(" ")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ButtonPlace, ButtonSet, ChartType, FieldButtons};
    use crate::{Aggregate, Anchor, DataField, PivotField, PivotSource};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A table of regions by quarter, filtered by product, and a column
    /// chart of it.
    fn charted() -> (Book, SheetId, DrawingId) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        for (r, row) in [
            "Region Product Quarter Amount",
            "North Apples Q1 120",
            "North Pears Q2 80",
            "South Apples Q1 95",
            "South Figs Q3 40",
            "East Pears Q2 60",
        ]
        .iter()
        .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                let at = CellRef::new(r as u32, c as u32);
                book.set_input(data, at, text).unwrap();
            }
        }
        let named = |name: &str| PivotField {
            name: name.to_owned(),
            ..PivotField::default()
        };
        let index = book.add_pivot_table(PivotTable {
            source: PivotSource {
                book: None,
                sheet: Some("Data".to_owned()),
                range: Some(CellRange::new(at("A1"), at("D6"))),
                name: None,
            },
            fields: ["Region", "Product", "Quarter", "Amount"].map(named).into(),
            rows: vec![0],
            cols: vec![2],
            filters: vec![(1, None)],
            data: vec![DataField {
                field: 3,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
                ..DataField::default()
            }],
            ..PivotTable::new("Sales", sheet, at("A5"))
        });
        book.refresh_pivot(index).unwrap();
        let chart = book.pivot_chart(index, ChartType::Column.into()).unwrap();
        let anchor = Anchor::Absolute {
            pos: (0, 0),
            size: (480 * 9525, 288 * 9525),
        };
        let id = book
            .add_drawing(sheet, anchor, DrawingKind::Chart(Arc::new(chart)), None)
            .unwrap();
        book.settle_pivot_chart(sheet, id);
        (book, sheet, id)
    }

    fn chart(book: &Book, sheet: SheetId, id: DrawingId) -> Chart {
        match &book.drawing(sheet, id).unwrap().kind {
            DrawingKind::Chart(chart) => (**chart).clone(),
            _ => panic!("a chart"),
        }
    }

    /// The chart's series as `name: values`.
    fn drawn_series(book: &Book, sheet: SheetId, id: DrawingId) -> Vec<String> {
        let chart = chart(book, sheet, id);
        let data = book.chart_data(sheet, &chart);
        data.plots
            .iter()
            .flatten()
            .map(|s| format!("{}: {:?}", s.name, s.values))
            .collect()
    }

    fn turn(book: &mut Book, change: impl FnOnce(&mut PivotTable)) {
        book.arrange_pivot(0, change);
        book.refresh_pivot(0).unwrap();
    }

    #[test]
    fn levels_of_uneven_length_are_joined() {
        let words = |of: &[&str]| of.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let levels = [words(&["East", "", "West"]), words(&["Tea"])];
        assert_eq!(joined_levels(&levels), ["East Tea", "East", "West"]);
    }

    /// A chart of a table is of the form asked for: one in three
    /// dimensions has its depth, and each has the markers of its form,
    /// once it is in the book too.
    #[test]
    fn a_new_chart_is_of_the_form_asked_for() {
        let (mut book, sheet, _) = charted();
        for form in ChartForm::ALL {
            let Some(new) = book.pivot_chart(0, form) else {
                continue;
            };
            if !new.plots.iter().all(|p| Chart::pivot_takes(&p.kind)) {
                continue;
            }
            assert_eq!(new.view.is_some(), form.is_solid(), "{form:?}");
            let anchor = Anchor::Absolute {
                pos: (0, 0),
                size: (480 * 9525, 288 * 9525),
            };
            let kind = DrawingKind::Chart(Arc::new(new));
            let id = book.add_drawing(sheet, anchor, kind, None).unwrap();
            book.settle_pivot_chart(sheet, id);
            assert_eq!(chart(&book, sheet, id).form(), Some(form));
        }
    }

    /// The numbers a file gives a chart and its formats may be the
    /// largest there are.
    #[test]
    fn the_largest_numbers_of_a_file_are_counted_on_from() {
        let (mut book, sheet, id) = charted();
        let mut odd = chart(&book, sheet, id);
        let link = odd.pivot.as_mut().unwrap();
        link.id = u32::MAX;
        link.formats.push((u32::MAX, 0, Default::default()));
        assert!(book.set_chart(sheet, id, odd));
        book.settle_pivot_chart(sheet, id);
        assert!(book.pivot_chart(0, ChartForm::Line).is_some());
        turn(&mut book, |p| p.fields[2].hidden = vec!["Q1".to_owned()]);
        assert_eq!(drawn_series(&book, sheet, id).len(), 2);
    }

    #[test]
    fn a_chart_draws_the_table_without_its_totals_and_follows_it() {
        let (mut book, sheet, id) = charted();
        let start = [
            "Q1: [None, Some(120.0), Some(95.0)]",
            "Q2: [Some(60.0), Some(80.0), None]",
            "Q3: [None, None, Some(40.0)]",
        ];
        assert_eq!(drawn_series(&book, sheet, id), start);
        let before = book.pivot_snapshot();
        turn(&mut book, |p| p.fields[2].hidden = vec!["Q1".to_owned()]);
        assert_eq!(
            drawn_series(&book, sheet, id),
            [
                "Q2: [Some(60.0), Some(80.0), None]",
                "Q3: [None, None, Some(40.0)]"
            ]
        );
        // The chart goes back with its table.
        book.restore_pivots(before);
        assert_eq!(drawn_series(&book, sheet, id), start);
        turn(&mut book, |p| p.cols.clear());
        assert_eq!(
            drawn_series(&book, sheet, id),
            ["Total: [Some(60.0), Some(200.0), Some(135.0)]"]
        );
    }

    #[test]
    fn a_colour_goes_with_the_item_it_was_given_to() {
        let (mut book, sheet, id) = charted();
        let mut painted = chart(&book, sheet, id);
        let red = 0xFF0000;
        painted.plots[0].series[1].fill = Some(red);
        book.set_chart(sheet, id, painted);
        let red_at = |book: &Book| {
            let chart = chart(book, sheet, id);
            chart.all_series().position(|s| s.fill == Some(red))
        };
        turn(&mut book, |p| p.fields[2].hidden = vec!["Q1".to_owned()]);
        assert_eq!(red_at(&book), Some(0));
        turn(&mut book, |p| p.fields[2].hidden = vec!["Q2".to_owned()]);
        assert_eq!(red_at(&book), None);
        turn(&mut book, |p| p.fields[2].hidden.clear());
        assert_eq!(red_at(&book), Some(1));
    }

    #[test]
    fn the_buttons_name_the_fields_where_the_chart_has_them() {
        let (mut book, sheet, id) = charted();
        turn(&mut book, |p| p.fields[0].hidden = vec!["East".to_owned()]);
        let buttons = |book: &Book| {
            let chart = chart(book, sheet, id);
            let data = book.chart_data(sheet, &chart);
            let wide =
                |text: &str, size: f32, _: crate::chart::Face| text.len() as f32 * size * 0.5;
            crate::chart::field_buttons(&chart, &data, (480., 288.), &wide)
        };
        let shown = buttons(&book);
        let told: Vec<_> = shown
            .iter()
            .map(|b| (b.place, b.spec.text.as_str(), b.spec.filtered))
            .collect();
        for one in [
            (ButtonPlace::Filters, "Product", false),
            (ButtonPlace::Values, "Sum of Amount", false),
            (ButtonPlace::Axis, "Region", true),
            (ButtonPlace::Legend, "Quarter", false),
        ] {
            assert!(told.contains(&one), "{one:?} in {told:?}");
        }
        assert_eq!(told.len(), 4);
        for (i, b) in shown.iter().enumerate() {
            let (x, y, w, h) = b.rect;
            assert!(
                x >= 0. && y >= 0. && x + w <= 480. && y + h <= 288.,
                "{b:?}"
            );
            for other in &shown[i + 1..] {
                let (ox, oy, ow, oh) = other.rect;
                let apart = x + w <= ox || ox + ow <= x || y + h <= oy || oy + oh <= y;
                assert!(apart, "{b:?} over {other:?}");
            }
        }
        let mut hidden = chart(&book, sheet, id);
        hidden
            .pivot
            .as_mut()
            .unwrap()
            .buttons
            .toggle(ButtonSet::All);
        book.set_chart(sheet, id, hidden);
        assert!(buttons(&book).is_empty());
    }

    #[test]
    fn a_button_set_picked_while_all_are_hidden_is_shown_alone() {
        let mut on = FieldButtons::default();
        on.toggle(ButtonSet::Values);
        assert!(!on.values && on.axis);
        on.toggle(ButtonSet::All);
        assert!(on.is_ticked(ButtonSet::All) && !on.is_ticked(ButtonSet::Axis));
        on.toggle(ButtonSet::Axis);
        let ticked = ButtonSet::ALL.into_iter().filter(|s| on.is_ticked(*s));
        assert_eq!(ticked.collect::<Vec<_>>(), [ButtonSet::Axis]);
    }

    #[test]
    fn a_table_taken_away_leaves_an_ordinary_chart() {
        let (mut book, sheet, id) = charted();
        let start = drawn_series(&book, sheet, id);
        book.remove_pivot_table(0);
        assert!(chart(&book, sheet, id).pivot.is_none());
        assert_eq!(drawn_series(&book, sheet, id), start);
    }
}
