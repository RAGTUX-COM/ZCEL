//! The dialogs of timelines, with Excel's words: Insert Timelines and the
//! gallery of timeline styles. Report Connections is the slicers'
//! (`slicer_dialogs.rs`). What they do is the grid's
//! (`state/timelines.rs`).

use gpui::{Context, Div, ScrollHandle, SharedString, Window, div, prelude::*, px};
use zcel_core::{DEFAULT_TIMELINE_STYLE, TIMELINE_STYLES};

use super::data_tools::{DataDialog, tick_list};
use super::document::Notice;
use super::slicer_dialogs::slicer_style_label;
use super::{Cancel, Confirm, Workbook, dialog, dialog_field, widgets};

const INSERT_W: f32 = 260.;
const INSERT_LIST_H: f32 = 270.;
/// A style's picture in the gallery, and how many to a row: a row of light
/// ones over a row of dark ones.
const SWATCH: (f32, f32) = (80., 62.);
const STYLE_COLUMNS: usize = 6;

/// Insert Timelines: the fields of dates, those ticked.
#[derive(Debug, Clone)]
pub(super) struct InsertTimelinesForm {
    fields: Vec<SharedString>,
    ticked: Vec<bool>,
    error: Option<String>,
    scroll: ScrollHandle,
}

impl Workbook {
    pub(super) fn open_insert_timelines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        match self.state.timeline_choices() {
            Ok(fields) => {
                let form = InsertTimelinesForm {
                    ticked: vec![false; fields.len()],
                    fields: fields.into_iter().map(Into::into).collect(),
                    error: None,
                    scroll: ScrollHandle::new(),
                };
                self.open_data_dialog(DataDialog::InsertTimelines(form), window, cx);
            }
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn confirm_insert_timelines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::InsertTimelines(form)) = &self.data_ui.dialog else {
            return;
        };
        let all = form.fields.iter().zip(&form.ticked);
        let chosen: Vec<String> = all
            .filter(|(_, ticked)| **ticked)
            .map(|(name, _)| name.to_string())
            .collect();
        let mut result = Ok(());
        self.apply(cx, |s| result = s.insert_timelines(&chosen));
        match result {
            Ok(()) => self.close_data_dialog(window, cx),
            Err(e) => {
                if let Some(DataDialog::InsertTimelines(form)) = &mut self.data_ui.dialog {
                    form.error = Some(e);
                }
            }
        }
    }

    pub(super) fn render_insert_timelines(
        &self,
        form: &InsertTimelinesForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let list = tick_list(
            "Fields",
            INSERT_LIST_H,
            &form.fields,
            &form.ticked,
            &form.scroll,
            cx,
            |this, at, _, cx| {
                if let Some(DataDialog::InsertTimelines(form)) = &mut this.data_ui.dialog {
                    form.ticked[at] = !form.ticked[at];
                }
                cx.notify();
            },
        );
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("Insert Timelines", INSERT_W, top, window, cx)
            .child(list.w_full())
            .children(dialog_field::error_line(form.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_insert_timelines),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_insert_timelines(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    // ---- Styles ---------------------------------------------------------

    pub(super) fn open_timeline_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.selected_timeline().is_some() {
            self.open_data_dialog(DataDialog::TimelineStyles, window, cx);
        }
    }

    /// The style of the selected timeline, by its place among Excel's.
    pub(super) fn timeline_style_at(&self) -> Option<usize> {
        let (_, timeline) = self.state.selected_timeline()?;
        let name = timeline.style.as_deref().unwrap_or(DEFAULT_TIMELINE_STYLE);
        TIMELINE_STYLES.iter().position(|s| *s == name)
    }

    pub(super) fn pick_timeline_style(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.state.selected_timeline() {
            self.apply(cx, |s| {
                s.change_timeline(id, |timeline| {
                    timeline.style = Some(TIMELINE_STYLES[at].to_owned());
                });
            });
        }
    }

    pub(super) fn render_timeline_styles(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let chosen = self.timeline_style_at();
        let gallery = div()
            .id("timeline-styles")
            .mt_2()
            .w(px(STYLE_COLUMNS as f32 * (SWATCH.0 + 14.) + 8.))
            .child(widgets::gallery("Timeline styles", || {
                TIMELINE_STYLES
                    .iter()
                    .enumerate()
                    .map(|(at, name)| {
                        widgets::gallery_cell(
                            slicer_style_label(name),
                            chosen == Some(at),
                            STYLE_COLUMNS,
                            self.timeline_style_swatch(name, SWATCH),
                            cx,
                            move |this, window, cx| {
                                this.pick_timeline_style(at, cx);
                                this.close_data_dialog(window, cx);
                            },
                        )
                        .into_any_element()
                    })
                    .collect()
            }));
        let width = STYLE_COLUMNS as f32 * (SWATCH.0 + 14.) + 40.;
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("Timeline Styles", width, top, window, cx)
            .child(gallery)
            .child(dialog::buttons([dialog::button(
                "Cancel",
                cx,
                Self::close_data_dialog,
            )]))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }
}
