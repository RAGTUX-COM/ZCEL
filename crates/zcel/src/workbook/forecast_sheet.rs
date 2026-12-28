//! Data > Forecast Sheet: what to forecast and how. The grid makes the
//! sheet (`state/forecast_sheet.rs`), as Excel's does.

use gpui::{Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::{ForecastSheet, TextBuffer};

use super::dialog_field::{error_line, labelled, row};
use super::document::Notice;
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, widgets};
use crate::state::{BoxStyle, ForecastRanges};

actions!(zcel, [ForecastSheetDialog]);

const TITLE: &str = "Create Forecast Worksheet";
const WIDTH: f32 = 380.;
const LABEL_W: f32 = 180.;
const FIELD_W: f32 = 160.;

const NO_RANGES: &str = "Select the dates or numbers of a timeline and the values beside them, \
                         and try again.";

const UNKNOWN: &str = "zcel cannot tell this series' seasonality as Excel does, and the forecast \
                       would show #N/A here. Set it manually.";

/// The boxes typed into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    End,
    Start,
    Confidence,
    Season,
    Timeline,
    Values,
}

/// The names of `Field`s, with their access keys.
const FIELDS: [(Field, &str); 6] = [
    (Field::End, "Forecast &End:"),
    (Field::Start, "Forecast &Start:"),
    (Field::Confidence, "Confidence level:"),
    (Field::Season, "Seasonality:"),
    (Field::Timeline, "&Timeline Range:"),
    (Field::Values, "&Values Range:"),
];

const CHARTS: [&str; 2] = ["Line chart", "Column chart"];
const MISSING: [&str; 2] = ["Interpolation", "Zeros"];
/// In the order FORECAST.ETS numbers them.
const AGGREGATIONS: [&str; 7] = ["Average", "Count", "CountA", "Max", "Median", "Min", "Sum"];

pub(super) struct ForecastForm {
    texts: [TextBuffer; 6],
    field: Field,
    /// What Start and End were offered as, to offer them again for other
    /// ranges unless they were typed over.
    offered: [String; 2],
    bounds: bool,
    /// The season's length is typed, rather than found.
    own_season: bool,
    columns: bool,
    zeros: bool,
    aggregation: usize,
    statistics: bool,
    /// zcel does not know the season Excel would find in the series.
    unknown: bool,
    error: Option<String>,
}

impl ForecastForm {
    fn new(timeline: String, values: String) -> Self {
        let mut texts: [TextBuffer; 6] = Default::default();
        texts[Field::Confidence as usize] = TextBuffer::new("95%".to_owned());
        texts[Field::Season as usize] = TextBuffer::new("0".to_owned());
        texts[Field::Timeline as usize] = TextBuffer::new(timeline);
        texts[Field::Values as usize] = TextBuffer::new(values);
        Self {
            texts,
            field: Field::End,
            offered: Default::default(),
            bounds: true,
            own_season: false,
            columns: false,
            zeros: false,
            aggregation: 0,
            statistics: false,
            unknown: false,
            error: None,
        }
    }

    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        &mut self.texts[self.field as usize]
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        &self.texts[self.field as usize]
    }

    fn text(&self, field: Field) -> &str {
        self.texts[field as usize].text()
    }

    fn enter(&mut self, field: Field) {
        self.field = field;
        self.buffer().select_all();
    }

    fn refuse(&mut self, field: Field, error: impl Into<String>) {
        self.enter(field);
        self.error = Some(error.into());
    }
}

impl Workbook {
    pub(super) fn on_forecast_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ForecastSheetDialog, window, cx| {
            let Some((timeline, values)) = this.state.forecast_ranges() else {
                this.notice = Some(Notice::error(NO_RANGES.to_owned()));
                cx.notify();
                return;
            };
            let mut d = ForecastForm::new(
                this.state.shown_reference(&timeline),
                this.state.shown_reference(&values),
            );
            if let Err((_, e)) = this.offer_forecast(&mut d) {
                this.notice = Some(Notice::error(e));
                cx.notify();
                return;
            }
            d.enter(Field::End);
            this.open_form(Form::Forecast(Box::new(d)), window, cx);
        }))
    }

    /// Reads the ranges of `d`, and fills Start and End for them where
    /// they still say what was offered.
    fn offer_forecast(&self, d: &mut ForecastForm) -> Result<ForecastRanges, (Field, String)> {
        let mut read = [None, None];
        for (range, field) in read.iter_mut().zip([Field::Timeline, Field::Values]) {
            *range = self.state.forecast_range(d.text(field));
            if range.is_none() {
                return Err((field, "Reference isn't valid.".to_owned()));
            }
        }
        let [Some(timeline), Some(values)] = read else {
            unreachable!("both were read");
        };
        let ranges = (timeline, values);
        let offer = self
            .state
            .forecast_offer(ranges)
            .map_err(|e| (Field::Timeline, e))?;
        let dates = [offer.last, offer.end].map(|n| self.state.forecast_date(timeline, n));
        for (i, field) in [Field::Start, Field::End].into_iter().enumerate() {
            if d.text(field) == d.offered[i] {
                d.texts[field as usize] = TextBuffer::new(dates[i].clone());
            }
        }
        d.offered = dates;
        d.unknown = offer.season.is_none();
        if !d.own_season
            && let Some(season) = offer.season
        {
            d.texts[Field::Season as usize] = TextBuffer::new(season.to_string());
        }
        Ok(ranges)
    }

    fn edit_forecast(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ForecastForm)) {
        if let Some(Form::Forecast(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    /// What the dialog asks for, or the box that cannot be read and why.
    fn forecast_asked(&self, d: &mut ForecastForm) -> Result<ForecastSheet, (Field, String)> {
        let (timeline, values) = self.offer_forecast(d)?;
        let number = |field: Field, why: &str| {
            self.state
                .typed_number(d.text(field))
                .ok_or_else(|| (field, why.to_owned()))
        };
        const DATE: &str = "Enter a date or number of the timeline.";
        let start = number(Field::Start, DATE)?;
        // The last date itself may show fewer digits than it has.
        let start = (d.text(Field::Start) != d.offered[0]).then_some(start);
        let end = number(Field::End, DATE)?;
        let confidence = if d.bounds {
            let typed = d.text(Field::Confidence);
            let level = number(Field::Confidence, "Enter a percentage below 100%.")?;
            // 95 is as good as 95%.
            let level = if typed.contains('%') {
                level
            } else {
                level / 100.
            };
            Some((level * 1e12).round() / 1e12)
        } else {
            None
        };
        let season = if d.own_season {
            let why = "Enter a whole number, 0 for no season.";
            let n = number(Field::Season, why)?;
            if n.fract() != 0. || n < 0. {
                return Err((Field::Season, why.to_owned()));
            }
            n as usize
        } else {
            1
        };
        Ok(ForecastSheet {
            timeline,
            values,
            start,
            end,
            confidence,
            season,
            zeros: d.zeros,
            aggregation: d.aggregation + 1,
            columns: d.columns,
            statistics: d.statistics,
        })
    }

    fn apply_forecast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Not again while the sheet is made.
        if !matches!(self.forms.dialog, Some(Form::Forecast(_))) {
            return;
        }
        let Some(Form::Forecast(mut d)) = self.forms.dialog.take() else {
            return;
        };
        match self.forecast_asked(&mut d) {
            Ok(ask) => self.start_forecast(d, ask, window, cx),
            Err((field, e)) => {
                d.refuse(field, e);
                self.replace_form(Form::Forecast(d), window, cx);
            }
        }
    }

    /// Makes the sheet on another thread, and shows it.
    fn start_forecast(
        &mut self,
        d: Box<ForecastForm>,
        ask: ForecastSheet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut job = None;
        self.apply(cx, |s| job = s.prepare_forecast(ask));
        let Some(job) = job else {
            self.close_form(window, cx);
            return;
        };
        self.work(
            TITLE,
            Form::Forecast(d),
            move |watch| job.run(watch),
            |this, made, asked, window, cx| {
                let Form::Forecast(mut d) = asked else {
                    return;
                };
                match made {
                    // Stopped as it ended.
                    Ok(None) => this.replace_form(Form::Forecast(d), window, cx),
                    Ok(Some(made)) => {
                        let mut again = None;
                        this.apply(cx, |s| again = s.finish_forecast(made));
                        match again {
                            None => this.close_form(window, cx),
                            Some(ask) => this.start_forecast(d, ask, window, cx),
                        }
                    }
                    Err(e) => {
                        d.refuse(Field::End, e);
                        this.replace_form(Form::Forecast(d), window, cx);
                    }
                }
            },
            window,
            cx,
        );
    }

    fn forecast_field(
        &self,
        d: &ForecastForm,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = FIELDS[field as usize].1.replace('&', "");
        self.dialog_ref_field(
            TextTarget::Form,
            name.trim_end_matches(':'),
            d.text(field),
            d.field == field,
            matches!(field, Field::Timeline | Field::Values).then_some(BoxStyle::CELLS),
            window,
            cx,
            move |this, _, cx| {
                this.edit_forecast(cx, |d| {
                    // Typing a season is choosing to set it.
                    d.own_season |= field == Field::Season;
                    d.bounds |= field == Field::Confidence;
                    d.enter(field);
                });
            },
        )
        .w(px(FIELD_W))
    }

    /// A box with its label in front.
    fn forecast_row(
        &self,
        d: &ForecastForm,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = labelled(dialog::label(FIELDS[field as usize].1), LABEL_W);
        row()
            .child(label)
            .child(self.forecast_field(d, field, window, cx))
    }

    pub(super) fn forecast_panel(
        &self,
        d: &ForecastForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let list = |label: &'static str,
                    of: &[&'static str],
                    at: usize,
                    cx: &mut Context<Self>,
                    pick: fn(&mut ForecastForm, usize)| {
            let names: Vec<SharedString> = of.iter().map(|n| SharedString::new_static(n)).collect();
            let label_el = labelled(dialog::label(label), LABEL_W);
            let name = label.replace('&', "");
            row().child(label_el).child(widgets::combo(
                &name,
                &names,
                Some(at),
                &[],
                FIELD_W,
                cx,
                move |this, at, _, cx| this.edit_forecast(cx, |d| pick(d, at)),
            ))
        };
        let chart = list("C&hart:", &CHARTS, usize::from(d.columns), cx, |d, at| {
            d.columns = at == 1;
        });
        let missing = list(
            "&Fill Missing Points Using:",
            &MISSING,
            usize::from(d.zeros),
            cx,
            |d, at| d.zeros = at == 1,
        );
        let aggregate = list(
            "&Aggregate Duplicates Using:",
            &AGGREGATIONS,
            d.aggregation,
            cx,
            |d, at| d.aggregation = at,
        );
        let bounds = dialog::checkbox("&Confidence Interval", d.bounds, cx, |this, _, cx| {
            this.edit_forecast(cx, |d| d.bounds = !d.bounds);
        });
        let bounds = row()
            .child(div().w(px(LABEL_W)).child(bounds))
            .child(self.forecast_field(d, Field::Confidence, window, cx));
        let choice = |label: &'static str, own: bool, cx: &mut Context<Self>| {
            div().child(dialog::choice(
                label,
                d.own_season == own,
                cx,
                move |this, _, cx| {
                    this.edit_forecast(cx, |d| {
                        d.own_season = own;
                        if own {
                            d.enter(Field::Season);
                        }
                    });
                },
            ))
        };
        let found = choice("&Detect Seasonality Automatically", false, cx);
        let own = row()
            .child(choice("Set Seasonality &Manually:", true, cx).w(px(LABEL_W)))
            .child(self.forecast_field(d, Field::Season, window, cx));
        let statistics = dialog::checkbox(
            "&Include forecast statistics",
            d.statistics,
            cx,
            |this, _, cx| this.edit_forecast(cx, |d| d.statistics = !d.statistics),
        );
        self.form_panel(TITLE, WIDTH, window, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(chart)
                    .child(self.forecast_row(d, Field::End, window, cx))
                    .child(self.forecast_row(d, Field::Start, window, cx))
                    .child(bounds)
                    .child(found)
                    .child(own)
                    .child(statistics)
                    .child(self.forecast_row(d, Field::Timeline, window, cx))
                    .child(self.forecast_row(d, Field::Values, window, cx))
                    .child(missing)
                    .child(aggregate),
            )
            .children(error_line(
                d.error
                    .as_deref()
                    .or_else(|| (d.unknown && !d.own_season).then_some(UNKNOWN)),
            ))
            .child(dialog::buttons([
                dialog::default_button("Create", cx, Self::apply_forecast),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_forecast(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for i in 0..28u32 {
            let value = [5, 7, 9, 20, 9, 7, 6][i as usize % 7] * 10 + i;
            book.set_number(sheet, CellRef::new(i, 0), f64::from(i + 1));
            book.set_number(sheet, CellRef::new(i, 1), f64::from(value));
        }
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(ForecastSheetDialog);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    fn input(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, at: &str) -> String {
        wb.read_with(vcx, |wb, _| {
            wb.state
                .input(at.parse().unwrap())
                .unwrap_or_default()
                .into_owned()
        })
    }

    #[gpui::test]
    fn the_dialog_offers_a_forecast_and_makes_its_sheet(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let nodes = seen::last_frame();
        let has = |role: Role, label: &str| {
            assert!(
                nodes.iter().any(|n| n.role == role && n.label == label),
                "{label}"
            );
        };
        has(Role::Dialog, "Create Forecast Worksheet");
        has(Role::CheckBox, "Confidence Interval");
        has(Role::RadioButton, "Set Seasonality Manually:");
        wb.read_with(vcx, |wb, _| {
            let Some(Form::Forecast(d)) = &wb.forms.dialog else {
                panic!("closed");
            };
            assert_eq!(d.text(Field::Timeline), "$A$1:$A$28");
            assert_eq!((d.text(Field::Start), d.text(Field::End)), ("28", "35"));
            assert_eq!(d.text(Field::Season), "7");
        });
        // The end is the box typing goes to.
        press(vcx, "3 1 alt-m 7 enter");
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
        let formula = "=FORECAST.ETS(A32,$B$2:$B$29,$A$2:$A$29,7,1)";
        assert_eq!(input(&wb, vcx, "C32"), formula);
        assert_eq!(input(&wb, vcx, "C33"), "");
        let lower = "=C32-FORECAST.ETS.CONFINT(A32,$B$2:$B$29,$A$2:$A$29,0.95,7,1)";
        assert_eq!(input(&wb, vcx, "D32"), lower);
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(input(&wb, vcx, "C32"), "");
        assert_eq!(input(&wb, vcx, "A28"), "28");
    }

    #[gpui::test]
    fn a_box_that_cannot_be_read_is_shown(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        press(vcx, "2 0 enter");
        let refused = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
                Some(Form::Forecast(d)) => (d.field, d.error.clone().unwrap_or_default()),
                _ => panic!("closed"),
            })
        };
        let end = "The forecast must end after its start.";
        assert_eq!(refused(vcx), (Field::End, end.to_owned()));
        press(vcx, "x enter");
        let what = "Enter a date or number of the timeline.";
        assert_eq!(refused(vcx), (Field::End, what.to_owned()));
        press(vcx, "3 0 enter");
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
    }
}
