//! Charts in the window: Insert > Chart and the toolbar's Chart dropdown,
//! which make a chart of the selection, and the Edit Chart dialog, which
//! changes a chart's kind, title, legend and the ranges its series read.
//! Charts are drawn, moved and resized as drawings (`drawings.rs`).

use gpui::{
    Context, Div, FocusHandle, Menu, MenuItem, MouseButton, MouseDownEvent, SharedString, Window,
    actions, div, prelude::*, px,
};
use zcel_core::chart::{Chart, ChartType, LegendPos, SeriesPart};
use zcel_core::{DrawingId, TextBuffer};

use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, TabNext, TabPrev, Workbook, colors, dialog};

actions!(
    zcel,
    [
        InsertColumnChart,
        InsertBarChart,
        InsertLineChart,
        InsertPieChart,
        InsertScatterChart,
        InsertAreaChart,
        EditChart,
    ]
);

const DIALOG_W: f32 = 460.;
const DIALOG_CONTEXT: &str = "ChartDialog";
const LABEL_W: f32 = 76.;
const SERIES_MAX_H: f32 = 280.;

/// One text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Series(usize, SeriesPart),
}

pub(super) struct ChartDialog {
    id: DrawingId,
    /// The chart as edited so far: kind and legend are set on it as they
    /// are picked; the text fields go in on OK.
    chart: Chart,
    /// The chart as it was, which each kind picked is made from, so that
    /// trying a kind that cannot hold what the chart has takes nothing.
    original: Chart,
    /// Each field and its text; the one being typed in is in `buffer`.
    fields: Vec<(Field, String)>,
    current: usize,
    buffer: TextBuffer,
    error: Option<String>,
}

impl ChartDialog {
    fn new(id: DrawingId, chart: Chart) -> Self {
        let mut fields = vec![(Field::Title, chart.title_input())];
        for (n, series) in chart.all_series().enumerate() {
            let input = |s: &Option<zcel_core::chart::Source>| {
                s.as_ref().map(|s| s.input()).unwrap_or_default()
            };
            fields.push((Field::Series(n, SeriesPart::Name), input(&series.name)));
            fields.push((
                Field::Series(n, SeriesPart::Categories),
                input(&series.categories),
            ));
            fields.push((Field::Series(n, SeriesPart::Values), input(&series.values)));
        }
        let mut buffer = TextBuffer::new(fields[0].1.clone());
        buffer.select_all();
        Self {
            id,
            original: chart.clone(),
            chart,
            fields,
            current: 0,
            buffer,
            error: None,
        }
    }

    /// Moves typing to field `index`, keeping what was typed in the last.
    fn focus_field(&mut self, index: usize) {
        if index == self.current || index >= self.fields.len() {
            return;
        }
        self.fields[self.current].1 = self.buffer.text().to_owned();
        self.current = index;
        self.buffer = TextBuffer::new(self.fields[index].1.clone());
        self.buffer.select_all();
    }

    /// Makes the chart one of `kind`, from the chart as it was with the
    /// legend as picked.
    fn set_type(&mut self, kind: ChartType) {
        let mut chart = self.original.clone();
        chart.legend = self.chart.legend;
        chart.set_type(kind);
        self.chart = chart;
    }

    /// What the kind picked takes away from the chart, if anything.
    fn warning(&self) -> Option<String> {
        self.original.type_warning(self.chart.chart_type()?)
    }

    /// Where the series that was the `n`th when the dialog opened is now:
    /// a new kind puts the series on a secondary axis last.
    fn series_now(&self, n: usize) -> usize {
        let index = self.original.all_series().nth(n).map(|s| s.index);
        self.chart
            .all_series()
            .position(|s| Some(s.index) == index)
            .unwrap_or(n)
    }

    /// The chart with every field put in, or what is wrong with one.
    fn result(
        &mut self,
        book: &zcel_core::Book,
        sheet: zcel_core::SheetId,
    ) -> Result<Chart, String> {
        self.fields[self.current].1 = self.buffer.text().to_owned();
        let mut chart = self.chart.clone();
        for (field, text) in &self.fields {
            match *field {
                Field::Title => chart.set_title(text),
                Field::Series(field_n, part) => {
                    let n = self.series_now(field_n);
                    // Keep a field as it was unless it was changed, so
                    // text that cannot be typed back (a cache) is kept.
                    let was = self.chart.all_series().nth(n).and_then(|s| match part {
                        SeriesPart::Name => s.name.as_ref(),
                        SeriesPart::Categories => s.categories.as_ref(),
                        SeriesPart::Values => s.values.as_ref(),
                    });
                    if was.map(|s| s.input()).unwrap_or_default() == *text {
                        continue;
                    }
                    chart
                        .set_series_input(n, part, text)
                        .map_err(|e| e.to_string())?;
                    let reads = |s: Option<&zcel_core::chart::Source>| {
                        s.and_then(|s| s.formula.as_deref())
                            .is_none_or(|f| book.chart_formula_reads_cells(sheet, f))
                    };
                    let series = chart.all_series().nth(n);
                    let source = series.and_then(|s| match part {
                        SeriesPart::Name => s.name.as_ref(),
                        SeriesPart::Categories => s.categories.as_ref(),
                        SeriesPart::Values => s.values.as_ref(),
                    });
                    if !reads(source) {
                        return Err(format!(
                            "Series {}: \u{201c}{text}\u{201d} is not a range of cells",
                            field_n + 1
                        ));
                    }
                }
            }
        }
        // The title was not typed into: keep it as it was (a title read
        // from a cell keeps its cache, an automatic one stays so).
        if self.fields[0].1 == self.chart.title_input() {
            chart.title = self.chart.title.clone();
            chart.auto_title_deleted = self.chart.auto_title_deleted;
        }
        Ok(chart)
    }
}

pub(super) struct ChartsUi {
    dialog: Option<ChartDialog>,
    pub(super) focus: FocusHandle,
}

impl ChartsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some()
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.buffer)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.buffer)
    }
}

/// The chart kinds, as menu items that make one of the selection.
pub(super) fn insert_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Column", InsertColumnChart),
        MenuItem::action("Bar", InsertBarChart),
        MenuItem::action("Line", InsertLineChart),
        MenuItem::action("Pie", InsertPieChart),
        MenuItem::action("Scatter", InsertScatterChart),
        MenuItem::action("Area", InsertAreaChart),
    ]
}

/// The Edit menu's chart items.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::submenu(Menu {
            name: "Chart".into(),
            items: insert_items(),
        }),
        MenuItem::action("Edit Chart…", EditChart),
    ]
}

impl Workbook {
    pub(super) fn chart_actions(root: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! inserts {
            ($root:expr, { $($action:ty => $kind:expr),* $(,)? }) => {
                $root$(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.insert_chart($kind, cx);
                })))*
            };
        }
        let root = inserts!(root, {
            InsertColumnChart => ChartType::Column,
            InsertBarChart => ChartType::Bar,
            InsertLineChart => ChartType::Line,
            InsertPieChart => ChartType::Pie,
            InsertScatterChart => ChartType::Scatter,
            InsertAreaChart => ChartType::Area,
        });
        root.on_action(cx.listener(|this, _: &EditChart, window, cx| {
            this.open_chart_dialog(window, cx);
        }))
    }

    /// Makes a chart of the selection, saying why not if it cannot.
    fn insert_chart(&mut self, kind: ChartType, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let mut result = Ok(());
        self.update(cx, |s| result = s.insert_chart(kind));
        if let Err(why) = result {
            self.notice = Some(Notice::error(why));
            cx.notify();
        }
    }

    /// Opens the Edit Chart dialog on the selected chart.
    pub(super) fn open_chart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let Some((id, chart)) = self.state.selected_chart() else {
            self.notice = Some(Notice::error("Select a chart first"));
            cx.notify();
            return;
        };
        self.charts.dialog = Some(ChartDialog::new(id, (*chart).clone()));
        window.focus(&self.charts.focus);
        cx.notify();
    }

    fn close_chart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.charts.dialog = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn confirm_chart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.state.sheet();
        let Some(d) = self.charts.dialog.as_mut() else {
            return;
        };
        match d.result(&self.state.book, sheet) {
            Ok(chart) => {
                let id = d.id;
                self.apply(cx, |s| {
                    s.edit_chart(id, chart);
                });
                self.close_chart_dialog(window, cx);
            }
            Err(e) => {
                d.error = Some(e);
                cx.notify();
            }
        }
    }

    fn chart_dialog_mut(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ChartDialog)) {
        if let Some(d) = &mut self.charts.dialog {
            f(d);
            d.error = None;
        }
        cx.notify();
    }

    /// A text field of the dialog: the one being typed in shows its caret.
    fn chart_field(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(d) = self.charts.dialog.as_ref() else {
            return div();
        };
        let active = d.current == index && self.charts.focus.is_focused(window);
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Chart), LINE_H, window, cx)
        } else {
            let text = if d.current == index {
                d.buffer.text().to_owned()
            } else {
                d.fields[index].1.clone()
            };
            div().whitespace_nowrap().child(SharedString::from(text))
        };
        div()
            .flex_1()
            .h(px(LINE_H + 2.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::surface())
            .border_1()
            .border_color(if active {
                colors::accent()
            } else {
                colors::header_border()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.charts.focus);
                    let moved = this
                        .charts
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.current != index);
                    this.chart_dialog_mut(cx, |d| d.focus_field(index));
                    if !moved {
                        this.text_mouse_down(Surface::Field(TextTarget::Chart), event, window, cx);
                    }
                }),
            )
    }

    fn labelled(label: impl Into<SharedString>, field: Div) -> Div {
        div()
            .mt_1()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(LABEL_W)).flex_none().child(label.into()))
            .child(field)
    }

    /// The Edit Chart dialog, over a backdrop.
    pub(super) fn render_chart_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.charts.dialog.as_ref()?;
        let kind = d.chart.chart_type();
        let kinds = div()
            .mt_1()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(ChartType::ALL.map(|k| {
                dialog::choice(k.name(), kind == Some(k), cx, move |this, _, cx| {
                    this.chart_dialog_mut(cx, |d| d.set_type(k));
                })
            }));
        let legends: [(&str, Option<LegendPos>); 5] = [
            ("None", None),
            ("Right", Some(LegendPos::Right)),
            ("Bottom", Some(LegendPos::Bottom)),
            ("Top", Some(LegendPos::Top)),
            ("Left", Some(LegendPos::Left)),
        ];
        let legend = div()
            .mt_1()
            .flex()
            .gap_1()
            .children(legends.map(|(label, pos)| {
                dialog::choice(label, d.chart.legend == pos, cx, move |this, _, cx| {
                    this.chart_dialog_mut(cx, |d| d.chart.legend = pos);
                })
            }));
        let scatter = kind == Some(ChartType::Scatter);
        // Many series scroll rather than run off the window.
        let mut series = div()
            .id("chart-series")
            .max_h(px(SERIES_MAX_H))
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for (index, (field, _)) in d.fields.iter().enumerate() {
            let Field::Series(n, part) = *field else {
                continue;
            };
            if part == SeriesPart::Name {
                series = series.child(
                    div()
                        .mt_2()
                        .text_color(colors::muted())
                        .child(SharedString::from(format!("Series {}", n + 1))),
                );
            }
            let label = match part {
                SeriesPart::Name => "Name",
                SeriesPart::Categories if scatter => "X values",
                SeriesPart::Categories => "Categories",
                SeriesPart::Values if scatter => "Y values",
                SeriesPart::Values => "Values",
            };
            series = series.child(Self::labelled(label, self.chart_field(index, window, cx)));
        }
        let buttons = div().mt_3().flex().justify_end().gap_2().children([
            dialog::button("Cancel", cx, Self::close_chart_dialog),
            dialog::button("OK", cx, Self::confirm_chart_dialog),
        ]);
        let panel = dialog::panel(DIALOG_W, self.bar_height() + 24., window)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.charts.focus)
            .child(dialog::title("Edit Chart"))
            .child(dialog::section("Type"))
            .child(kinds)
            .children(d.warning().map(|w| {
                div()
                    .mt_1()
                    .text_color(colors::error())
                    .child(SharedString::from(w))
            }))
            .child(dialog::section("Title"))
            .child(Self::labelled("Title", self.chart_field(0, window, cx)))
            .child(
                div()
                    .mt_1()
                    .text_color(colors::muted())
                    .child("Leave empty for none, or type = and a cell to read it from."),
            )
            .child(dialog::section("Legend"))
            .child(legend)
            .child(dialog::section("Series"))
            .child(series)
            .children(d.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::error())
                    .child(SharedString::from(e))
            }))
            .child(buttons)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_chart_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_chart_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabNext, _, cx| {
                this.chart_dialog_mut(cx, |d| {
                    d.focus_field((d.current + 1) % d.fields.len());
                });
            }))
            .on_action(cx.listener(|this, _: &TabPrev, _, cx| {
                this.chart_dialog_mut(cx, |d| {
                    let n = d.fields.len();
                    d.focus_field((d.current + n - 1) % n);
                });
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_chart_dialog))
                .child(self.text_keys(panel, TextTarget::Chart, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRange, CellRef};

    fn book() -> Book {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, text) in [
            ("A1", "M"),
            ("B1", "Sales"),
            ("A2", "Jan"),
            ("B2", "4"),
            ("A3", "Feb"),
            ("B3", "6"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), text).unwrap();
        }
        book
    }

    fn chart(book: &Book) -> Chart {
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 1));
        book.chart_from_range(book.first_sheet(), range, ChartType::Column)
            .unwrap()
    }

    #[test]
    fn the_dialog_puts_its_fields_into_the_chart() {
        let book = book();
        let sheet = book.first_sheet();
        let chart = chart(&book);
        let mut d = ChartDialog::new(DrawingId(1), chart.clone());
        assert_eq!(
            d.fields.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(),
            ["", "=Sheet1!$B$1", "=Sheet1!$A$2:$A$3", "=Sheet1!$B$2:$B$3"]
        );
        // Untouched, nothing changes.
        assert_eq!(d.result(&book, sheet).unwrap(), chart);

        d.buffer = TextBuffer::new("Monthly".to_owned());
        d.focus_field(3);
        d.buffer = TextBuffer::new("=Sheet1!$B$2:$B$2".to_owned());
        d.set_type(ChartType::Bar);
        let edited = d.result(&book, sheet).unwrap();
        assert_eq!(edited.title_input(), "Monthly");
        assert_eq!(edited.chart_type(), Some(ChartType::Bar));
        assert_eq!(
            edited.plots[0].series[0]
                .values
                .as_ref()
                .unwrap()
                .formula
                .as_deref(),
            Some("Sheet1!$B$2:$B$2")
        );

        d.buffer = TextBuffer::new("=SUM(1)".to_owned());
        assert!(d.result(&book, sheet).is_err(), "not a range");
        d.buffer = TextBuffer::new(String::new());
        assert!(d.result(&book, sheet).is_err(), "values are needed");
    }

    #[test]
    fn a_kind_that_loses_something_warns_and_trying_it_loses_nothing() {
        let book = book();
        let sheet = book.first_sheet();
        let mut chart = chart(&book);
        chart.plots[0].series[0].extras.trendlines = 1;
        let mut d = ChartDialog::new(DrawingId(1), chart.clone());
        assert_eq!(d.warning(), None);
        d.set_type(ChartType::Pie);
        assert!(d.warning().unwrap().contains("trendlines"));
        assert_eq!(d.chart.plots[0].series[0].extras.trendlines, 0);
        // Picked back, the chart is as it was, the legend as picked.
        d.chart.legend = None;
        d.set_type(ChartType::Column);
        assert_eq!(d.warning(), None);
        let back = d.result(&book, sheet).unwrap();
        assert_eq!(back.plots[0].series[0].extras.trendlines, 1);
        assert_eq!(back.legend, None);
    }
}
