//! The Insert Chart dialog. Its Recommended Charts page shows the charts
//! Excel would offer for the selection, drawn from it, the best first. Its
//! All Charts page has the list of chart types at the left, the type's
//! subtypes in a gallery above, and a preview of the chart the selection
//! would make; its Combo page also lists the series, each with a form and
//! an axis of its own. It offers the types zcel draws; OK inserts the one
//! chosen (`state/drawings.rs`), or over a selected chart, where it is
//! Change Chart Type and has All Charts alone, changes it.

use std::rc::Rc;

use gpui::{
    Action, AnyElement, Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent,
    SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::chart::{
    Chart, ChartChoice, ChartForm, ChartType, Combo, Face, Mark, SeriesForm, set_series_form,
};

use super::dialog_field::{column, row};
use super::document::Notice;
use super::drawings::{chart_canvas, chart_line};
use super::{Cancel, Confirm, Workbook, colors, dialog, widgets};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [InsertChartDialog]);

/// Charts the selection as one of Excel's forms or combinations.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct InsertChart {
    pub choice: ChartChoice,
}

/// Opens the Insert Chart dialog on one of its pages.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct InsertChartOn {
    pub page: Page,
}

/// The menu items that chart the selection as each of `forms`.
pub fn form_items(forms: impl IntoIterator<Item = ChartForm>) -> Vec<MenuItem> {
    forms
        .into_iter()
        .map(|form| {
            MenuItem::action(
                form.name(),
                InsertChart {
                    choice: form.into(),
                },
            )
        })
        .collect()
}

/// The menu items that chart the selection as each of Excel's
/// combinations.
pub fn combo_items() -> Vec<MenuItem> {
    Combo::ALL
        .into_iter()
        .map(|combo| {
            MenuItem::action(
                combo.name(),
                InsertChart {
                    choice: combo.into(),
                },
            )
        })
        .collect()
}

/// Excel's Insert Chart is 634 wide: its list of types 113 wide, a
/// subtype's cell 56 square, and a preview 225 by 138, which zcel draws
/// once, larger, of the subtype chosen; smaller on the Combo page, which
/// has the series under it.
const DIALOG_W: f32 = 634.;
const TYPES_W: f32 = 113.;
const BODY_H: f32 = 388.;
const CELL: f32 = 56.;
const PREVIEW: (f32, f32) = (450., 276.);
const COMBO_PREVIEW: (f32, f32) = (450., 150.);
const SERIES_H: f32 = 116.;
const SERIES_NAME_W: f32 = 130.;
const SERIES_FORM_W: f32 = 200.;
/// A chart in the list of those recommended, 196 wide in Excel.
const OFFER_W: f32 = 180.;
const OFFERS_W: f32 = 204.;
const OFFER_PREVIEW: (f32, f32) = (370., 227.);
const DIALOG_CONTEXT: &str = "InsertChart";
const NONE_RECOMMENDED: &str = "There is no chart to recommend for these cells. Select numbers, \
     with their headings if they have them, or choose a kind under All Charts.";
const NOTHING_TO_CHART: &str = "Select the numbers to chart, with their headings if they have them";
const ONE_SERIES: &str = "A combination needs two series or more";

/// A row of the list of types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Type(ChartType),
    Combo,
}

/// The types in the order of Excel's list, with its names for them.
const PAGES: [(Page, &str); 16] = [
    (Page::Type(ChartType::Column), "Column"),
    (Page::Type(ChartType::Line), "Line"),
    (Page::Type(ChartType::Pie), "Pie"),
    (Page::Type(ChartType::Bar), "Bar"),
    (Page::Type(ChartType::Area), "Area"),
    (Page::Type(ChartType::Scatter), "X Y (Scatter)"),
    (Page::Type(ChartType::Stock), "Stock"),
    (Page::Type(ChartType::Surface), "Surface"),
    (Page::Type(ChartType::Radar), "Radar"),
    (Page::Type(ChartType::Treemap), "Treemap"),
    (Page::Type(ChartType::Sunburst), "Sunburst"),
    (Page::Type(ChartType::Histogram), "Histogram"),
    (Page::Type(ChartType::BoxWhisker), "Box & Whisker"),
    (Page::Type(ChartType::Waterfall), "Waterfall"),
    (Page::Type(ChartType::Funnel), "Funnel"),
    (Page::Combo, "Combo"),
];

/// The type whose page `form` is on: Excel lists bubble charts with the
/// scatter charts.
fn page_of(form: ChartForm) -> ChartType {
    match form.chart_type() {
        ChartType::Bubble => ChartType::Scatter,
        kind => kind,
    }
}

/// What is chosen in the open dialog.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Choosing {
    pub(super) page: Page,
    /// The form chosen on a type's page.
    pub(super) form: ChartForm,
    /// Excel's combination chosen; `None` for a custom one.
    combo: Option<Combo>,
    /// Each series' form and axis on the Combo page.
    pub(super) series: Vec<SeriesForm>,
    /// The recommended chart chosen, on the page of those; `None` on All
    /// Charts.
    pub(super) offer: Option<usize>,
}

/// A chart recommended for the selection, and what draws it.
#[derive(Clone)]
pub(super) struct Offer {
    pub(super) name: &'static str,
    about: &'static str,
    chart: Chart,
    marks: Rc<[Mark]>,
}

impl Choosing {
    /// Opens on `form`.
    fn new(form: ChartForm) -> Self {
        Self {
            page: Page::Type(page_of(form)),
            form,
            combo: Some(Combo::ColumnLine),
            series: Vec::new(),
            offer: None,
        }
    }

    /// Turns to `page`, on its first form.
    pub(super) fn turn(&mut self, page: Page) {
        self.page = page;
        if let Page::Type(kind) = page
            && page_of(self.form) != kind
        {
            self.form = kind.into();
        }
    }

    /// Gives the series of the Combo page the forms of `combo`.
    fn pick_combo(&mut self, combo: Combo) {
        self.combo = Some(combo);
        let count = self.series.len();
        for (n, s) in self.series.iter_mut().enumerate() {
            (s.form, s.secondary) = combo.form(n, count);
        }
    }

    /// Gives series `n` a form and an axis, which makes the combination a
    /// custom one.
    pub(super) fn pick_series(&mut self, n: usize, form: ChartForm, secondary: bool) {
        set_series_form(&mut self.series, n, form, secondary);
        self.combo = None;
    }

    /// `chart` as chosen.
    fn applied(&self, chart: &Chart) -> Chart {
        let mut chart = chart.clone();
        match self.page {
            Page::Type(_) => chart.set_form(self.form),
            Page::Combo => chart.set_series_forms(&self.series),
        }
        chart
    }

    /// Why `count` series cannot be charted as chosen, if they cannot.
    fn refusal(&self, count: usize) -> Option<&'static str> {
        match self.page {
            Page::Type(_) => self.form.refusal(count),
            Page::Combo => (count < 2).then_some(ONE_SERIES),
        }
    }
}

/// `marks` laid out `size` large and drawn at `scale`, on the sheet's
/// ground.
fn drawing(marks: &Rc<[Mark]>, size: (f32, f32), scale: f32) -> Div {
    div()
        .flex_none()
        .w(px(size.0 * scale))
        .h(px(size.1 * scale))
        .bg(colors::cell_bg())
        .border_1()
        .border_color(colors::stroke1())
        .child(chart_canvas(marks.clone(), scale))
}

pub(super) struct InsertChartUi {
    /// What is chosen, while the dialog is open.
    pub(super) dialog: Option<Choosing>,
    /// The charts recommended for the selection it was opened over.
    pub(super) offers: Vec<Offer>,
    pub(super) focus: FocusHandle,
}

impl InsertChartUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            offers: Vec::new(),
            focus: cx.focus_handle(),
        }
    }
}

impl Workbook {
    pub(super) fn insert_chart_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertChartDialog, window, cx| {
            // Change Chart Type runs it too, which is why the group's
            // own refusals let it by.
            if this.state.is_grouped() && this.state.selected_chart().is_none() {
                this.notice = Some(Notice::error(super::sheet_group::NOT_IN_GROUP));
                cx.notify();
                return;
            }
            this.open_insert_chart(None, window, cx);
        }))
        .on_action(cx.listener(|this, action: &InsertChartOn, window, cx| {
            this.open_insert_chart(Some(action.page), window, cx);
        }))
        .on_action(cx.listener(|this, action: &InsertChart, _, cx| {
            this.insert_chart(action.choice, cx);
        }))
    }

    /// Opens the dialog, on `page` when one is asked for.
    pub(super) fn open_insert_chart(
        &mut self,
        page: Option<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        // With a chart selected it is Change Chart Type, as Excel's
        // Chart Design opens it: on the chart's own form, or on Combo for
        // a combination, its series as they are.
        let mut choosing = Choosing::new(ChartForm::ClusteredColumn);
        if let Some((_, chart)) = self.state.selected_chart() {
            let form = chart.form().or(chart.chart_type().map(ChartForm::from));
            choosing = Choosing::new(form.unwrap_or(ChartForm::ClusteredColumn));
            if chart.is_combo() {
                choosing.page = Page::Combo;
                choosing.combo = None;
                choosing.series = chart.series_forms();
            }
        }
        if choosing.series.is_empty()
            && let Some(chart) = self.chart_to_change()
        {
            let mut indexes: Vec<u32> = chart.all_series().map(|s| s.index).collect();
            indexes.sort_unstable();
            choosing.series = indexes
                .into_iter()
                .map(|index| SeriesForm {
                    index,
                    form: ChartForm::ClusteredColumn,
                    secondary: false,
                })
                .collect();
            choosing.pick_combo(Combo::ColumnLine);
        }
        // Asked for a type it opens on that; else on what to recommend,
        // but over a chart, which has its type already.
        self.insert_chart_ui.offers = Vec::new();
        if let Some(page) = page {
            choosing.turn(page);
        } else if self.state.selected_chart().is_none() && self.state.active_pivot().is_none() {
            self.insert_chart_ui.offers = self.chart_offers(window);
            choosing.offer = Some(0);
        }
        self.insert_chart_ui.dialog = Some(choosing);
        window.focus(&self.insert_chart_ui.focus, cx);
        cx.notify();
    }

    /// The charts recommended for the selection, each drawn once.
    fn chart_offers(&self, window: &Window) -> Vec<Offer> {
        let (book, sheet) = (&self.state.book, self.state.sheet());
        book.recommended_charts(sheet, &self.state.chart_areas())
            .into_iter()
            .map(|r| {
                let chart = zcel_io::chart_in_its_style(&r.chart, book, sheet);
                Offer {
                    name: r.name,
                    about: r.about,
                    marks: self.chart_marks(&chart, OFFER_PREVIEW, window),
                    chart: r.chart,
                }
            })
            .collect()
    }

    /// `chart` laid out `size` large and drawn at `scale`.
    pub(super) fn small_chart(
        &self,
        chart: &Chart,
        size: (f32, f32),
        scale: f32,
        window: &Window,
    ) -> Div {
        let styled = zcel_io::chart_in_its_style(chart, &self.state.book, self.state.sheet());
        drawing(&self.chart_marks(&styled, size, window), size, scale)
    }

    fn chart_marks(&self, chart: &Chart, size: (f32, f32), window: &Window) -> Rc<[Mark]> {
        let data = self.state.book.chart_data(self.state.sheet(), chart);
        let measure = |text: &str, size: f32, face: Face| {
            f32::from(chart_line(window, text, size, face, 0).width)
        };
        zcel_core::chart::layout(chart, &data, size, &measure).into()
    }

    /// The chart the dialog gives a type: the one selected, or columns of
    /// the selection. `None` when the selection cannot be charted.
    fn chart_to_change(&self) -> Option<Chart> {
        if let Some((_, chart)) = self.state.selected_chart() {
            return Some((*chart).clone());
        }
        if let Some(index) = self.state.active_pivot() {
            let columns = self.state.pivot_chart_of(index, ChartForm::ClusteredColumn);
            return columns.ok();
        }
        self.state.book.chart_from_areas(
            self.state.sheet(),
            &self.state.chart_areas(),
            ChartType::Column,
        )
    }

    /// Excel's name for the dialog: Change Chart Type over a chart.
    fn insert_chart_title(&self) -> &'static str {
        if self.state.selected_chart().is_some() {
            "Change Chart Type"
        } else {
            "Insert Chart"
        }
    }

    fn close_insert_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_chart_ui.dialog = None;
        self.insert_chart_ui.offers = Vec::new();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// OK: makes the chart of the selection, in one step, and closes; a
    /// selection that cannot be charted is said in the status bar.
    fn confirm_insert_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choosing) = self.insert_chart_ui.dialog.clone() else {
            return;
        };
        let offers = std::mem::take(&mut self.insert_chart_ui.offers);
        self.close_insert_chart(window, cx);
        let mut result = Ok(());
        if let Some(n) = choosing.offer {
            match offers.into_iter().nth(n) {
                Some(offer) => self.apply(cx, |s| result = s.insert_made_chart(offer.chart)),
                None => result = Err(NOTHING_TO_CHART),
            }
        } else if choosing.page == Page::Combo && choosing.series.len() < 2 {
            result = Err(ONE_SERIES);
        } else if let Some((_, chart)) = self.state.selected_chart()
            && let Some(why) = choosing.refusal(chart.all_series().count())
        {
            result = Err(why);
        } else if let Some((id, chart)) = self.state.selected_chart() {
            let (book, sheet) = (&self.state.book, self.state.sheet());
            let chart = zcel_io::chart_in_its_style(&choosing.applied(&chart), book, sheet);
            self.apply(cx, |s| {
                if let Some(why) = s.chart_kind_refusal(&chart) {
                    result = Err(why);
                } else if !s.edit_chart(id, chart) {
                    result = Err("The chart could not be changed");
                }
            });
        } else {
            self.apply(cx, |s| {
                result = match choosing.page {
                    Page::Type(_) => s.insert_chart(choosing.form),
                    Page::Combo => s.insert_combo_chart(&choosing.series),
                }
            });
        }
        if let Err(why) = result {
            self.notice = Some(Notice::error(why));
            cx.notify();
        }
    }

    /// The marks of the chart chosen, `size` large; `None` when the
    /// selection cannot be charted.
    fn chart_preview(
        &self,
        choosing: &Choosing,
        size: (f32, f32),
        window: &Window,
    ) -> Option<Rc<[Mark]>> {
        let (book, sheet) = (&self.state.book, self.state.sheet());
        let chart = match choosing.page {
            Page::Type(_)
                if self.state.selected_chart().is_none()
                    && let Some(index) = self.state.active_pivot() =>
            {
                self.state.pivot_chart_of(index, choosing.form).ok()?
            }
            Page::Type(_) if self.state.selected_chart().is_none() => {
                book.chart_from_areas(sheet, &self.state.chart_areas(), choosing.form)?
            }
            _ => {
                let chart = self.chart_to_change()?;
                if choosing.refusal(chart.all_series().count()).is_some() {
                    return None;
                }
                let mut chart = choosing.applied(&chart);
                if self.state.selected_chart().is_none() {
                    chart.style = chart.first_style();
                }
                chart
            }
        };
        let chart = zcel_io::chart_in_its_style(&chart, book, sheet);
        Some(self.chart_marks(&chart, size, window))
    }

    /// A cell of the subtypes' gallery: `choosing` drawn small.
    #[allow(clippy::too_many_arguments)]
    fn chart_subtype(
        &self,
        name: &'static str,
        chosen: bool,
        columns: usize,
        choosing: &Choosing,
        window: &Window,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Choosing) + 'static,
    ) -> AnyElement {
        let scale = (CELL - 8.) / PREVIEW.0;
        let cell: AnyElement = match self.chart_preview(choosing, PREVIEW, window) {
            Some(marks) => div()
                .w(px(PREVIEW.0 * scale))
                .h(px(PREVIEW.1 * scale))
                .child(chart_canvas(marks, scale))
                .into_any_element(),
            None => div().child(name).into_any_element(),
        };
        widgets::gallery_cell(
            name,
            chosen,
            columns,
            div()
                .size(px(CELL))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(cell),
            cx,
            move |this, _, cx| {
                if let Some(d) = &mut this.insert_chart_ui.dialog {
                    pick(d);
                }
                cx.notify();
            },
        )
        .into_any_element()
    }

    /// The Combo page's list of series: each one's name, form and axis.
    fn combo_series(&self, choosing: &Choosing, cx: &mut Context<Self>) -> AnyElement {
        let Some(chart) = self.chart_to_change() else {
            return div().into_any_element();
        };
        let data = self.state.book.chart_data(self.state.sheet(), &chart);
        let names: Vec<(u32, String)> = chart
            .all_series()
            .map(|s| s.index)
            .zip(data.plots.iter().flatten().map(|d| d.name.clone()))
            .collect();
        let forms: Vec<SharedString> = ChartForm::COMBINED
            .iter()
            .map(|f| f.name().into())
            .collect();
        let heading = row()
            .gap_2()
            .text_color(colors::fg3())
            .child(div().w(px(SERIES_NAME_W)).child("Series Name"))
            .child(div().w(px(SERIES_FORM_W)).child("Chart Type"))
            .child("Secondary Axis");
        let mut rows = Vec::new();
        for (n, s) in choosing.series.iter().enumerate() {
            let name = names
                .iter()
                .find(|(i, _)| *i == s.index)
                .map_or_else(String::new, |(_, name)| name.clone());
            let (form, secondary) = (s.form, s.secondary);
            let at = ChartForm::COMBINED.iter().position(|f| *f == form);
            let series = move |this: &mut Self, form, secondary, cx: &mut Context<Self>| {
                if let Some(d) = &mut this.insert_chart_ui.dialog {
                    d.pick_series(n, form, secondary);
                }
                cx.notify();
            };
            // An id of its own: the rows' controls are made alike.
            rows.push(
                row()
                    .id(("combo-series", n))
                    .gap_2()
                    .child(
                        div()
                            .w(px(SERIES_NAME_W))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(SharedString::from(name.clone())),
                    )
                    .child(widgets::combo(
                        &format!("Chart type of {name}"),
                        &forms,
                        at,
                        &[],
                        SERIES_FORM_W,
                        cx,
                        move |this, at, _, cx| {
                            series(this, ChartForm::COMBINED[at], secondary, cx);
                        },
                    ))
                    .child(dialog::plain_checkbox(
                        format!("{name} on secondary axis"),
                        secondary,
                        cx,
                        move |this, _, cx| series(this, form, !secondary, cx),
                    )),
            );
        }
        column()
            .gap_1()
            .child(heading)
            .child(
                column()
                    .id("combo-series-list")
                    .h(px(SERIES_H))
                    .overflow_y_scroll()
                    .gap_1()
                    .children(rows),
            )
            .into_any_element()
    }

    pub(super) fn render_insert_chart(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let choosing = self.insert_chart_ui.dialog.as_ref()?;
        let title = self.insert_chart_title();
        let recommends = choosing.offer.is_some();
        let mut tabs = Vec::new();
        if self.state.selected_chart().is_none() {
            tabs.push(widgets::tab(
                "Recommended Charts",
                recommends,
                cx,
                |this, window, cx| {
                    if this.insert_chart_ui.offers.is_empty() {
                        this.insert_chart_ui.offers = this.chart_offers(window);
                    }
                    if let Some(d) = &mut this.insert_chart_ui.dialog {
                        d.offer = d.offer.or(Some(0));
                    }
                    cx.notify();
                },
            ));
        }
        tabs.push(widgets::tab(
            "All Charts",
            !recommends,
            cx,
            |this, _, cx| {
                if let Some(d) = &mut this.insert_chart_ui.dialog {
                    d.offer = None;
                }
                cx.notify();
            },
        ));
        let strip = widgets::tabs(title, tabs);
        let body = match choosing.offer {
            Some(chosen) => self.recommended_page(chosen, cx),
            None => self.all_charts_page(choosing, window, cx),
        };
        // What a chart loses by the change, as it has it.
        let warning = match (choosing.page, self.state.selected_chart()) {
            (Page::Type(_), Some((_, chart))) => chart.type_warning(choosing.form),
            _ => None,
        };
        let panel = dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.insert_chart_ui.focus)
            .child(strip)
            .child(widgets::page().p_2p5().child(body))
            .children(warning.map(|w| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(w))
            }))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_insert_chart),
                dialog::button("Cancel", cx, Self::close_insert_chart),
            ]))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.insert_chart_ui.focus, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_insert_chart(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_insert_chart(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_insert_chart))
                .child(panel),
        )
    }
    /// The recommended charts, each drawn small in a list, the one chosen
    /// large beside it with what it is good for.
    fn recommended_page(&self, chosen: usize, cx: &mut Context<Self>) -> Div {
        let offers = &self.insert_chart_ui.offers;
        let Some(offer) = offers.get(chosen) else {
            return div()
                .h(px(BODY_H))
                .text_color(colors::fg3())
                .child(NONE_RECOMMENDED);
        };
        let scale = OFFER_W / OFFER_PREVIEW.0;
        let list = widgets::gallery("Recommended Charts", || {
            let cells = offers.iter().enumerate().map(|(n, offer)| {
                let small = column().p_1().gap_1().child(offer.name).child(drawing(
                    &offer.marks,
                    OFFER_PREVIEW,
                    scale,
                ));
                // An id of its own: two may have one name.
                let cell = widgets::gallery_cell(offer.name, n == chosen, 1, small, cx, {
                    move |this, _, cx| {
                        if let Some(d) = &mut this.insert_chart_ui.dialog {
                            d.offer = Some(n);
                        }
                        cx.notify();
                    }
                });
                div().id(("offer", n)).child(cell).into_any_element()
            });
            cells.collect()
        });
        let list = div()
            .id("offers")
            .flex_none()
            .w(px(OFFERS_W))
            .h(px(BODY_H))
            .overflow_y_scroll()
            .child(list);
        let right = column()
            .gap_2()
            .child(div().type_body_strong().child(offer.name))
            .child(drawing(&offer.marks, OFFER_PREVIEW, 1.))
            .child(div().w(px(OFFER_PREVIEW.0)).child(offer.about));
        row().gap_3().items_start().child(list).child(right)
    }

    /// The types in a list, the subtypes of the one chosen, and a preview.
    fn all_charts_page(&self, choosing: &Choosing, window: &Window, cx: &mut Context<Self>) -> Div {
        let rows = PAGES.into_iter().enumerate().map(|(i, (page, name))| {
            let chosen = page == choosing.page;
            widgets::row(i, name, chosen, chosen, cx, move |this, _, cx| {
                if let Some(d) = &mut this.insert_chart_ui.dialog {
                    d.turn(page);
                }
                cx.notify();
            })
        });
        let types = widgets::list_box("Chart Types", BODY_H)
            .w(px(TYPES_W))
            .flex_none()
            .children(rows);
        // The subtypes of the type, each a small drawing of it.
        let mut cells: Vec<AnyElement> = Vec::new();
        let subtype = match choosing.page {
            Page::Type(kind) => {
                let forms: Vec<ChartForm> = ChartForm::ALL
                    .into_iter()
                    .filter(|form| page_of(*form) == kind)
                    .collect();
                for form in forms.iter().copied() {
                    let shown = Choosing {
                        form,
                        ..choosing.clone()
                    };
                    cells.push(self.chart_subtype(
                        form.name(),
                        form == choosing.form,
                        forms.len(),
                        &shown,
                        window,
                        cx,
                        move |d| d.form = form,
                    ));
                }
                choosing.form.name()
            }
            Page::Combo => {
                for combo in Combo::ALL {
                    let mut shown = choosing.clone();
                    shown.pick_combo(combo);
                    cells.push(self.chart_subtype(
                        combo.name(),
                        choosing.combo == Some(combo),
                        Combo::ALL.len() + 1,
                        &shown,
                        window,
                        cx,
                        move |d| d.pick_combo(combo),
                    ));
                }
                cells.push(self.chart_subtype(
                    "Custom Combination",
                    choosing.combo.is_none(),
                    Combo::ALL.len() + 1,
                    choosing,
                    window,
                    cx,
                    |d| d.combo = None,
                ));
                choosing.combo.map_or("Custom Combination", Combo::name)
            }
        };
        let subtypes = widgets::gallery("Subtypes", || cells);
        let size = match choosing.page {
            Page::Combo => COMBO_PREVIEW,
            Page::Type(_) => PREVIEW,
        };
        let preview: AnyElement = match self.chart_preview(choosing, size, window) {
            Some(marks) => drawing(&marks, size, 1.).into_any_element(),
            None => div()
                .w(px(PREVIEW.0))
                .text_color(colors::fg3())
                .child(
                    self.chart_to_change()
                        .and_then(|chart| choosing.refusal(chart.all_series().count()))
                        .unwrap_or(NOTHING_TO_CHART),
                )
                .into_any_element(),
        };
        let mut right = column()
            .gap_2()
            .child(subtypes)
            .child(div().type_body_strong().child(subtype))
            .child(preview);
        if choosing.page == Page::Combo {
            right = right.child(self.combo_series(choosing, cx));
        }
        row().gap_3().items_start().child(types).child(right)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn insert_chart_lists_excels_types_and_ok_inserts_the_one_chosen(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            for (r, (name, n)) in [("Item", "Qty"), ("pear", "3"), ("fig", "1")]
                .iter()
                .enumerate()
            {
                wb.state.set_cell(CellRef::new(r as u32, 0), name).unwrap();
                wb.state.set_cell(CellRef::new(r as u32, 1), n).unwrap();
            }
            wb.state.select(CellRef::new(0, 0), false);
        });
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let has = |role: Role, name: &str| frame.iter().any(|a| a.role == role && a.label == name);
        assert!(has(Role::Dialog, "Insert Chart"));
        // It opens on what Excel recommends for the cells.
        assert!(has(Role::Tab, "All Charts"));
        assert!(has(Role::Tab, "Recommended Charts"));
        assert!(has(Role::ListBox, "Recommended Charts"));
        assert!(has(Role::ListBoxOption, "Clustered Column"));
        assert!(has(Role::ListBoxOption, "Pie"));
        let all = |wb: &mut Workbook, cx: &mut Context<Workbook>| {
            wb.insert_chart_ui.dialog.as_mut().unwrap().offer = None;
            cx.notify();
        };
        wb.update(vcx, all);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let has = |role: Role, name: &str| frame.iter().any(|a| a.role == role && a.label == name);
        assert!(has(Role::ListBox, "Chart Types"));
        let types: Vec<&str> = frame
            .iter()
            .skip_while(|a| !(a.role == Role::ListBox && a.label == "Chart Types"))
            .filter(|a| a.role == Role::ListBoxOption)
            .map(|a| a.label.as_str())
            .take(16)
            .collect();
        assert_eq!(
            types,
            [
                "Column",
                "Line",
                "Pie",
                "Bar",
                "Area",
                "X Y (Scatter)",
                "Stock",
                "Surface",
                "Radar",
                "Treemap",
                "Sunburst",
                "Histogram",
                "Box & Whisker",
                "Waterfall",
                "Funnel",
                "Combo"
            ]
        );
        // It opens on Column, with Excel's subtypes of it.
        assert!(has(Role::ListBox, "Subtypes"));
        for form in ChartForm::of_type(ChartType::Column) {
            assert!(has(Role::ListBoxOption, form.name()));
        }
        // Choosing Pie shows its subtype, and OK inserts a pie chart.
        wb.update(vcx, |wb, cx| {
            let d = wb.insert_chart_ui.dialog.as_mut().unwrap();
            d.turn(Page::Type(ChartType::Pie));
            cx.notify();
        });
        vcx.run_until_parked();
        // The type's row and its subtype's cell.
        let pies = seen::last_frame()
            .iter()
            .filter(|a| a.label == "Pie")
            .count();
        assert_eq!(pies, 2);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let (open, kind) = wb.read_with(vcx, |wb, _| {
            (
                wb.insert_chart_ui.dialog.is_some(),
                wb.state.selected_chart().and_then(|(_, c)| c.chart_type()),
            )
        });
        assert!(!open);
        assert_eq!(kind, Some(ChartType::Pie));
        // One step: undo takes the chart away.
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert!(wb.read_with(vcx, |wb, _| wb.state.selected_chart().is_none()));
        // Escape inserts nothing.
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        let none = wb.read_with(vcx, |wb, _| {
            wb.insert_chart_ui.dialog.is_none() && wb.state.selected_chart().is_none()
        });
        assert!(none);
    }

    /// The second recommended chart, chosen with the keyboard, goes into
    /// the sheet as it was shown, in one step.
    #[gpui::test]
    fn a_recommended_chart_is_inserted_as_it_was_shown(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            let rows = ["Day,Qty", "2026-01-01,3", "2026-01-02,1", "2026-01-03,2"];
            for (r, row) in rows.iter().enumerate() {
                for (c, text) in row.split(',').enumerate() {
                    let at = CellRef::new(r as u32, c as u32);
                    wb.state.set_cell(at, text).unwrap();
                }
            }
            wb.state.select(CellRef::new(0, 0), false);
        });
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        let names = wb.read_with(vcx, |wb, _| {
            let offers = wb.insert_chart_ui.offers.iter();
            offers.map(|o| o.name).collect::<Vec<_>>()
        });
        assert_eq!(names[..3], ["Line", "Clustered Column", "Scatter"]);
        wb.update(vcx, |wb, _| {
            wb.insert_chart_ui.dialog.as_mut().unwrap().offer = Some(1);
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let form = |wb: &Workbook| wb.state.selected_chart().and_then(|(_, c)| c.form());
        let made = wb.read_with(vcx, |wb, _| form(wb));
        assert_eq!(made, Some(ChartForm::ClusteredColumn));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.drawings().count()), 0);
        // With nothing to chart it says so, and OK does no harm.
        wb.update(vcx, |wb, _| wb.state.select(CellRef::new(40, 9), false));
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.drawings().count()), 0);
    }

    /// Chart Design's Change Chart Type opens this dialog, as Excel's
    /// does: on the selected chart's type, named Change Chart Type, and OK
    /// changes that chart, as one step, rather than adding one.
    #[gpui::test]
    fn over_a_chart_it_changes_the_charts_type(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            for (r, (name, n)) in [("Item", "Qty"), ("pear", "3"), ("fig", "1")]
                .iter()
                .enumerate()
            {
                wb.state.set_cell(CellRef::new(r as u32, 0), name).unwrap();
                wb.state.set_cell(CellRef::new(r as u32, 1), n).unwrap();
            }
            wb.state.select(CellRef::new(0, 0), false);
            wb.state.insert_chart(ChartType::Line).unwrap();
        });
        let charts = |wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.drawings().count())
        };
        assert_eq!(charts(&wb, vcx), 1);
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Change Chart Type")
        );
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb
                .insert_chart_ui
                .dialog
                .as_ref()
                .map(|d| d.form)),
            Some(ChartForm::Line)
        );
        wb.update(vcx, |wb, _| {
            let d = wb.insert_chart_ui.dialog.as_mut().unwrap();
            d.turn(Page::Type(ChartType::Pie));
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(charts(&wb, vcx), 1, "no chart added");
        let kind = wb.read_with(vcx, |wb, _| {
            wb.state.selected_chart().and_then(|(_, c)| c.chart_type())
        });
        assert_eq!(kind, Some(ChartType::Pie));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        let kind = wb.read_with(vcx, |wb, _| {
            wb.state.drawings().find_map(|d| match &d.kind {
                zcel_core::DrawingKind::Chart(c) => c.chart_type(),
                _ => None,
            })
        });
        assert_eq!(kind, Some(ChartType::Line), "one step");
    }

    /// The Combo page: Excel's combinations, a form and an axis for each
    /// series, and the chart it makes, in one step.
    #[gpui::test]
    fn the_combo_page_gives_each_series_a_form_and_an_axis(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            for (r, row) in [
                ["Item", "Qty", "Rate"],
                ["pear", "3", "8"],
                ["fig", "1", "9"],
                ["plum", "2", "7"],
            ]
            .iter()
            .enumerate()
            {
                for (c, text) in row.iter().enumerate() {
                    let at = CellRef::new(r as u32, c as u32);
                    wb.state.set_cell(at, text).unwrap();
                }
            }
            wb.state.select(CellRef::new(0, 0), false);
        });
        vcx.dispatch_action(InsertChartOn { page: Page::Combo });
        wb.update(vcx, |_, cx| {
            cx.notify();
        });
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        for combo in Combo::ALL {
            of(Role::ListBoxOption, combo.name());
        }
        let rate = of(Role::ComboBox, "Chart type of Rate");
        assert_eq!(rate.value.as_deref(), Some("Line"));
        of(Role::CheckBox, "Rate on secondary axis");
        // Qty stacked areas, Rate on the secondary axis.
        wb.update(vcx, |wb, _| {
            let d = wb.insert_chart_ui.dialog.as_mut().unwrap();
            d.pick_series(1, ChartForm::LineMarkers, true);
            d.pick_series(0, ChartForm::StackedArea, false);
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let forms = |wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let (_, chart) = wb.state.selected_chart().unwrap();
                chart
                    .series_forms()
                    .iter()
                    .map(|s| (s.form, s.secondary))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            forms(&wb, vcx),
            [
                (ChartForm::StackedArea, false),
                (ChartForm::LineMarkers, true)
            ]
        );
        // Over the chart the page opens on its series as they are.
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        wb.update(vcx, |wb, _| {
            let d = wb.insert_chart_ui.dialog.as_mut().unwrap();
            assert_eq!((d.page, d.combo), (Page::Combo, None));
            d.pick_combo(Combo::ColumnLine);
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(
            forms(&wb, vcx),
            [
                (ChartForm::ClusteredColumn, false),
                (ChartForm::Line, false)
            ]
        );
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.undo());
            wb.apply(cx, |s| s.undo());
        });
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.drawings().count()), 0);
    }
}
