//! Home > Fill: Up, Left, Justify and the Series dialog, laid out as Excel's
//! (Series in, Type and Date unit side by side, Trend, then the step
//! and stop values). The grid does the filling
//! (`state/series.rs`).

use gpui::{Context, Div, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::series::{DateUnit, SeriesKind};
use zcel_core::{CellValue, TextBuffer};

use super::dialog_field::{disabled_choice, error_line, framed, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};
use crate::state::SeriesRequest;

actions!(zcel, [FillUp, FillLeft, FillSeries, FillJustify, FlashFill]);

/// Excel's is 282 wide; the shared frame's wider margins need 300 for
/// the same three groups.
const DIALOG_W: f32 = 300.;
/// Four choices high: the groups are framed alike.
const GROUP_H: f32 = 86.;
/// Excel's two value boxes are 61 wide.
const VALUE_W: f32 = 61.;

/// The dialog's Type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Linear,
    Growth,
    Date,
    AutoFill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Step,
    Stop,
}

pub(super) struct SeriesDialog {
    rows: bool,
    kind: Type,
    unit: DateUnit,
    trend: bool,
    step: TextBuffer,
    stop: TextBuffer,
    field: Option<Field>,
    error: Option<String>,
}

impl SeriesDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.field? {
            Field::Step => Some(&mut self.step),
            Field::Stop => Some(&mut self.stop),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.field? {
            Field::Step => Some(&self.step),
            Field::Stop => Some(&self.stop),
        }
    }

    /// Trend is for the linear and growth types only.
    fn trend_allowed(&self) -> bool {
        matches!(self.kind, Type::Linear | Type::Growth)
    }
}

impl Workbook {
    /// Fill > Justify: the selection's text broken again to its width,
    /// after Excel's question when lines go below the selection.
    fn justify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = self.state.zoom();
        let mut found = Ok(None);
        self.update(cx, |s| {
            found = s.justify(|line, style| {
                super::styling::styled_text_width(window, line, style) / zoom
            });
        });
        let justified = match found {
            Ok(Some(justified)) => justified,
            Ok(None) => return,
            Err(e) => {
                self.notice = Some(super::Notice::error(e.to_owned()));
                cx.notify();
                return;
            }
        };
        if !justified.below {
            self.update(cx, |s| s.write_justified(justified));
            return;
        }
        let answers = ["OK", "Cancel"];
        let question = crate::state::JUSTIFY_BELOW;
        let answer = window.prompt(gpui::PromptLevel::Warning, question, None, &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |wb, cx| {
                    wb.update(cx, |s| s.write_justified(justified));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn on_series_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &FillUp, _, cx| {
            this.refusable(cx, |s| s.try_fill_up());
        }))
        .on_action(cx.listener(|this, _: &FillLeft, _, cx| {
            this.refusable(cx, |s| s.try_fill_left());
        }))
        .on_action(cx.listener(|this, _: &FlashFill, _, cx| {
            this.refusable(cx, |s| s.try_flash_fill());
        }))
        .on_action(cx.listener(|this, _: &FillJustify, window, cx| {
            this.justify(window, cx);
        }))
        .on_action(cx.listener(|this, _: &FillSeries, window, cx| {
            this.open_series(window, cx);
        }))
    }

    fn open_series(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.state.series_opening();
        let (kind, unit) = match opening.kind {
            SeriesKind::Linear => (Type::Linear, DateUnit::Day),
            SeriesKind::Growth => (Type::Growth, DateUnit::Day),
            SeriesKind::Date(unit) => (Type::Date, unit),
        };
        let form = Form::Series(SeriesDialog {
            rows: opening.rows,
            kind,
            unit,
            trend: false,
            step: TextBuffer::new(zcel_core::format_general(opening.step)),
            stop: TextBuffer::default(),
            field: None,
            error: None,
        });
        self.open_form(form, window, cx);
    }

    fn edit_series(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SeriesDialog)) {
        if let Some(Form::Series(d)) = &mut self.forms.dialog {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    /// OK: fills, or says which value is no number and keeps the dialog.
    fn apply_series(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let system = self.state.book.date_system();
        let Some(Form::Series(d)) = &mut self.forms.dialog else {
            return;
        };
        let number = |text: &str| match CellValue::parse_input_in(text.trim(), system) {
            Some((CellValue::Number(n), _)) => Some(n),
            _ => None,
        };
        let step = match d.step.text().trim() {
            "" => Some(1.),
            text => number(text),
        };
        let stop = match d.stop.text().trim() {
            "" => Some(None),
            text => number(text).map(Some),
        };
        let (Some(step), Some(stop)) = (step, stop) else {
            let field = if step.is_none() {
                Field::Step
            } else {
                Field::Stop
            };
            d.field = Some(field);
            d.error = Some("Number is not valid.".to_owned());
            match field {
                Field::Step => d.step.select_all(),
                Field::Stop => d.stop.select_all(),
            }
            cx.notify();
            return;
        };
        let request = SeriesRequest {
            rows: d.rows,
            kind: match d.kind {
                Type::Linear => Some(SeriesKind::Linear),
                Type::Growth => Some(SeriesKind::Growth),
                Type::Date => Some(SeriesKind::Date(d.unit)),
                Type::AutoFill => None,
            },
            step,
            stop,
            trend: d.trend && d.trend_allowed(),
        };
        self.close_form(window, cx);
        self.refusable(cx, |s| s.try_fill_series(request));
    }

    #[track_caller]
    fn series_value(
        &self,
        field: Field,
        d: &SeriesDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, buffer) = match field {
            Field::Step => ("Step value", &d.step),
            Field::Stop => ("Stop value", &d.stop),
        };
        self.dialog_field(
            TextTarget::Form,
            name,
            buffer.text(),
            d.field == Some(field),
            false,
            window,
            cx,
            move |this, _, cx| {
                if let Some(Form::Series(d)) = &mut this.forms.dialog {
                    d.field = Some(field);
                    match field {
                        Field::Step => d.step.select_all(),
                        Field::Stop => d.stop.select_all(),
                    }
                    cx.notify();
                }
            },
        )
        .w(px(VALUE_W))
    }

    pub(super) fn series_panel(
        &self,
        d: &SeriesDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let stack =
            |group: Stateful<Div>| group.flex_col().items_start().gap_0p5().min_h(px(GROUP_H));
        let series_in = stack(dialog::group(
            "Series in",
            [
                dialog::choice("&Rows", d.rows, cx, |this, _, cx| {
                    this.edit_series(cx, |d| d.rows = true);
                }),
                dialog::choice("&Columns", !d.rows, cx, |this, _, cx| {
                    this.edit_series(cx, |d| d.rows = false);
                }),
            ],
        ));
        let kind = |label: &'static str, kind: Type, cx: &mut Context<Self>| {
            dialog::choice(label, d.kind == kind, cx, move |this, _, cx| {
                this.edit_series(cx, |d| d.kind = kind);
            })
        };
        let kinds = stack(dialog::group(
            "Type",
            [
                kind("&Linear", Type::Linear, cx),
                kind("&Growth", Type::Growth, cx),
                kind("&Date", Type::Date, cx),
                kind("Auto&Fill", Type::AutoFill, cx),
            ],
        ));
        // The date units count for the Date type only.
        let dated = d.kind == Type::Date;
        let unit = |label: &'static str, unit: DateUnit, cx: &mut Context<Self>| {
            if dated {
                dialog::choice(label, d.unit == unit, cx, move |this, _, cx| {
                    this.edit_series(cx, |d| d.unit = unit);
                })
            } else {
                disabled_choice(label, d.unit == unit)
            }
        };
        let units = stack(dialog::group(
            "Date unit",
            [
                unit("D&ay", DateUnit::Day, cx),
                unit("&Weekday", DateUnit::Weekday, cx),
                unit("&Month", DateUnit::Month, cx),
                unit("&Year", DateUnit::Year, cx),
            ],
        ));
        let trend = if d.trend_allowed() {
            dialog::checkbox("&Trend", d.trend, cx, |this, _, cx| {
                this.edit_series(cx, |d| d.trend ^= true);
            })
        } else {
            dialog::disabled_checkbox("&Trend", false)
        };
        let step_label = dialog::label("&Step value:");
        let step = self.series_value(Field::Step, d, window, cx);
        let stop_label = dialog::label("St&op value:");
        let stop = self.series_value(Field::Stop, d, window, cx);
        let groups = div()
            .flex()
            .items_start()
            .gap_2()
            .justify_between()
            .child(framed("Series in", series_in))
            .child(framed("Type", kinds))
            .child(framed("Date unit", units));
        let values = row()
            .mt_2()
            .child(step_label)
            .child(step)
            .child(div().flex_1())
            .child(stop_label)
            .child(stop);
        self.form_panel("Series", DIALOG_W, window, cx)
            .child(groups)
            .child(div().mt_2().child(trend))
            .child(values)
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_series),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_series(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::{Role, Toggled};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn justify_breaks_the_text_and_asks_before_writing_below(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let fox = "The quick brown fox jumps over the lazy dog";
        let texts = |wb: &Workbook| -> Vec<String> {
            (0..8)
                .filter_map(|row| wb.state.input(CellRef::new(row, 0)))
                .map(std::borrow::Cow::into_owned)
                .collect()
        };
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_cell(CellRef::new(0, 0), fox).unwrap();
                s.select(CellRef::new(0, 0), false);
                s.select(CellRef::new(7, 0), true);
            });
        });
        vcx.dispatch_action(FillJustify);
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt(), "the lines fit the selection");
        let lines = wb.read_with(vcx, |wb, _| texts(wb));
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.join(" "), fox);
        // One cell selected: the lines go below it, and Excel's question
        // comes first.
        vcx.dispatch_action(crate::workbook::Undo);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select(CellRef::new(0, 0), false));
        });
        vcx.dispatch_action(FillJustify);
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        assert_eq!(wb.read_with(vcx, |wb, _| texts(wb)), [fox]);
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| texts(wb)), [fox]);
        vcx.dispatch_action(FillJustify);
        vcx.run_until_parked();
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| texts(wb)), lines);
        // A number among the cells is refused in Excel's words.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_cell(CellRef::new(1, 0), "5").unwrap();
                s.select(CellRef::new(0, 0), false);
                s.select(CellRef::new(3, 0), true);
            });
        });
        vcx.dispatch_action(FillJustify);
        vcx.run_until_parked();
        let notice = wb.read_with(vcx, |wb, _| wb.notice.as_ref().map(|n| n.text.clone()));
        assert_eq!(
            notice.as_deref(),
            Some("Cannot justify cells containing numbers or formulas.")
        );
    }

    #[gpui::test]
    fn the_series_dialog_opens_as_excels_and_fills_on_ok(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_cell(CellRef::new(0, 0), "1").unwrap();
                s.set_cell(CellRef::new(1, 0), "3").unwrap();
                s.select(CellRef::new(0, 0), false);
                s.select(CellRef::new(4, 0), true);
            });
        });
        vcx.dispatch_action(FillSeries);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "Series");
        // A selection taller than wide fills its columns; the step is
        // the one its first two cells make.
        assert_eq!(
            of(Role::RadioButton, "Columns").toggled,
            Some(Toggled::True)
        );
        assert_eq!(of(Role::RadioButton, "Linear").toggled, Some(Toggled::True));
        assert_eq!(
            of(Role::RadioButton, "AutoFill").shortcut.as_deref(),
            Some("Alt+F")
        );
        assert!(of(Role::RadioButton, "Weekday").disabled);
        assert_eq!(
            of(Role::TextInput, "Step value").value.as_deref(),
            Some("2")
        );
        assert_eq!(
            of(Role::TextInput, "Stop value").shortcut.as_deref(),
            Some("Alt+O")
        );
        assert_eq!(of(Role::CheckBox, "Trend").toggled, Some(Toggled::False));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.forms.dialog.is_none());
            assert_eq!(wb.state.input(CellRef::new(4, 0)).as_deref(), Some("9"));
        });
        // A step that is no number keeps the dialog and says so.
        vcx.dispatch_action(FillSeries);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_series(cx, |d| d.step = TextBuffer::new("x".to_owned()))
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let error = wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
            Some(Form::Series(d)) => d.error.clone(),
            _ => None,
        });
        assert_eq!(error.as_deref(), Some("Number is not valid."));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
    }
}
