//! The dialogs of slicers, with Excel's words: Insert Slicers, Slicer
//! Settings, Report Connections and the gallery of slicer styles. What
//! they do is the grid's (`state/slicers.rs`).

use gpui::{Context, Div, ScrollHandle, SharedString, Window, div, prelude::*, px};
use zcel_core::{DEFAULT_SLICER_STYLE, DrawingId, SLICER_STYLES, SlicerSource, TextBuffer};

use super::data_tools::{DataDialog, tick_list};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, dialog_field, widgets};
use crate::state::{FilterConnection, SlicerConnection, SlicerSettings};

const INSERT_W: f32 = 260.;
const INSERT_LIST_H: f32 = 270.;
const CONNECT_W: f32 = 420.;
const CONNECT_LIST_H: f32 = 180.;
const SETTINGS_W: f32 = 480.;
/// A style's picture in the gallery, and how many to a row: Excel's
/// eight.
const SWATCH: (f32, f32) = (62., 66.);
const STYLE_COLUMNS: usize = 8;

/// Insert Slicers: the fields, those ticked.
#[derive(Debug, Clone)]
pub(super) struct InsertSlicersForm {
    fields: Vec<SharedString>,
    ticked: Vec<bool>,
    error: Option<String>,
    scroll: ScrollHandle,
}

/// Report Connections of a slicer or a timeline.
#[derive(Debug, Clone)]
pub(super) struct ConnectionsForm {
    id: DrawingId,
    caption: String,
    offered: Vec<SlicerConnection>,
    ticked: Vec<bool>,
    error: Option<String>,
    scroll: ScrollHandle,
}

/// Filter Connections of a PivotTable, by its place among the book's.
#[derive(Debug, Clone)]
pub(super) struct FiltersForm {
    index: usize,
    pivot: String,
    offered: Vec<FilterConnection>,
    ticked: Vec<bool>,
    error: Option<String>,
    scroll: ScrollHandle,
}

/// Slicer Settings: which slicer, what it is of, and its fields.
#[derive(Debug, Clone)]
pub(super) struct SettingsForm {
    id: DrawingId,
    source: String,
    formula_name: String,
    settings: SlicerSettings,
    name: TextBuffer,
    caption: TextBuffer,
    /// Whether the caption is the field typed in, not the name.
    in_caption: bool,
    error: Option<String>,
}

impl SettingsForm {
    pub(super) fn buffer(&self) -> &TextBuffer {
        match self.in_caption {
            true => &self.caption,
            false => &self.name,
        }
    }

    pub(super) fn buffer_mut(&mut self) -> &mut TextBuffer {
        self.error = None;
        match self.in_caption {
            true => &mut self.caption,
            false => &mut self.name,
        }
    }
}

impl Workbook {
    pub(super) fn open_insert_slicers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        match self.state.slicer_choices() {
            Ok(fields) => {
                let form = InsertSlicersForm {
                    ticked: vec![false; fields.len()],
                    fields: fields.into_iter().map(Into::into).collect(),
                    error: None,
                    scroll: ScrollHandle::new(),
                };
                self.open_data_dialog(DataDialog::InsertSlicers(form), window, cx);
            }
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn confirm_insert_slicers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::InsertSlicers(form)) = &self.data_ui.dialog else {
            return;
        };
        let chosen: Vec<String> = form
            .fields
            .iter()
            .zip(&form.ticked)
            .filter(|(_, ticked)| **ticked)
            .map(|(name, _)| name.to_string())
            .collect();
        let mut result = Ok(());
        self.apply(cx, |s| result = s.insert_slicers(&chosen));
        match result {
            Ok(()) => self.close_data_dialog(window, cx),
            Err(e) => {
                if let Some(DataDialog::InsertSlicers(form)) = &mut self.data_ui.dialog {
                    form.error = Some(e);
                }
            }
        }
    }

    pub(super) fn render_insert_slicers(
        &self,
        form: &InsertSlicersForm,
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
                if let Some(DataDialog::InsertSlicers(form)) = &mut this.data_ui.dialog {
                    form.ticked[at] = !form.ticked[at];
                }
                cx.notify();
            },
        );
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("Insert Slicers", INSERT_W, top, window, cx)
            .child(list.w_full())
            .children(dialog_field::error_line(form.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_insert_slicers),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_insert_slicers(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    // ---- Report Connections ---------------------------------------------

    pub(super) fn open_report_connections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let of_pivot = |c: &zcel_core::SlicerCache| c.source == SlicerSource::Pivot;
        let (id, caption) = if let Some((id, timeline)) = self.state.selected_timeline() {
            (id, timeline.caption.clone())
        } else if let Some((id, slicer)) = self.state.selected_slicer()
            && self.state.slicer_cache_of(id).is_some_and(of_pivot)
        {
            (id, slicer.caption.clone())
        } else {
            return;
        };
        let offered = self.state.slicer_connections(id);
        let form = ConnectionsForm {
            id,
            caption,
            ticked: offered.iter().map(|c| c.connected).collect(),
            offered,
            error: None,
            scroll: ScrollHandle::new(),
        };
        self.open_data_dialog(DataDialog::SlicerConnections(form), window, cx);
    }

    fn confirm_connections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::SlicerConnections(form)) = &self.data_ui.dialog else {
            return;
        };
        let id = form.id;
        let to: Vec<usize> = form
            .offered
            .iter()
            .zip(&form.ticked)
            .filter(|(_, ticked)| **ticked)
            .map(|(c, _)| c.index)
            .collect();
        let mut result = Ok(());
        self.apply(cx, |s| result = s.connect_slicer(id, &to));
        match result {
            Ok(()) => self.close_data_dialog(window, cx),
            Err(e) => {
                if let Some(DataDialog::SlicerConnections(form)) = &mut self.data_ui.dialog {
                    form.error = Some(e);
                }
            }
        }
    }

    pub(super) fn render_connections(
        &self,
        form: &ConnectionsForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // Excel's table of names and sheets, a row each.
        let names: Vec<SharedString> = form
            .offered
            .iter()
            .map(|c| format!("{} ({})", c.name, c.sheet).into())
            .collect();
        let list = tick_list(
            "PivotTables",
            CONNECT_LIST_H,
            &names,
            &form.ticked,
            &form.scroll,
            cx,
            |this, at, _, cx| {
                if let Some(DataDialog::SlicerConnections(form)) = &mut this.data_ui.dialog {
                    form.ticked[at] = !form.ticked[at];
                }
                cx.notify();
            },
        );
        let title = format!("Report Connections ({})", form.caption);
        let top = self.bar_height() + 24.;
        let panel = dialog::panel(title, CONNECT_W, top, window, cx)
            .child(
                div()
                    .mt_1()
                    .child("Select PivotTable and PivotChart reports to connect to this filter"),
            )
            .child(list.w_full().mt_2())
            .children(dialog_field::error_line(form.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_connections),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_connections(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    // ---- Filter Connections ---------------------------------------------

    pub(super) fn open_filter_connections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offered = self.state.filter_connections();
        let Some(index) = self.state.pivot_in_hand().filter(|_| !offered.is_empty()) else {
            return;
        };
        let form = FiltersForm {
            index,
            pivot: self.state.book.pivot_tables()[index].name.clone(),
            ticked: offered.iter().map(|c| c.connected).collect(),
            offered,
            error: None,
            scroll: ScrollHandle::new(),
        };
        self.open_data_dialog(DataDialog::FilterConnections(form), window, cx);
    }

    fn confirm_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::FilterConnections(form)) = &self.data_ui.dialog else {
            return;
        };
        let index = form.index;
        let to: Vec<String> = form
            .offered
            .iter()
            .zip(&form.ticked)
            .filter(|(_, ticked)| **ticked)
            .map(|(c, _)| c.cache.clone())
            .collect();
        let mut result = Ok(());
        self.apply(cx, |s| result = s.connect_filters(index, &to));
        match result {
            Ok(()) => self.close_data_dialog(window, cx),
            Err(e) => {
                if let Some(DataDialog::FilterConnections(form)) = &mut self.data_ui.dialog {
                    form.error = Some(e);
                }
            }
        }
    }

    pub(super) fn render_filter_connections(
        &self,
        form: &FiltersForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // Excel's table of captions, names and sheets, a row each.
        let names: Vec<SharedString> = form
            .offered
            .iter()
            .map(|c| match c.caption == c.name {
                true => format!("{} ({})", c.caption, c.sheet).into(),
                false => format!("{}, {} ({})", c.caption, c.name, c.sheet).into(),
            })
            .collect();
        let list = tick_list(
            "Filters",
            CONNECT_LIST_H,
            &names,
            &form.ticked,
            &form.scroll,
            cx,
            |this, at, _, cx| {
                if let Some(DataDialog::FilterConnections(form)) = &mut this.data_ui.dialog {
                    // Slicers of one cache are connected together.
                    let (on, cache) = (!form.ticked[at], form.offered[at].cache.clone());
                    for (ticked, c) in form.ticked.iter_mut().zip(&form.offered) {
                        if c.cache == cache {
                            *ticked = on;
                        }
                    }
                }
                cx.notify();
            },
        );
        let title = format!("Filter Connections ({})", form.pivot);
        let top = self.bar_height() + 24.;
        let panel = dialog::panel(title, CONNECT_W, top, window, cx)
            .child(
                div()
                    .mt_1()
                    .child("Select filters to connect to this PivotTable report"),
            )
            .child(list.w_full().mt_2())
            .children(dialog_field::error_line(form.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_filters),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_filters(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    // ---- Slicer Settings ------------------------------------------------

    pub(super) fn open_slicer_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, _)) = self.state.selected_slicer() else {
            return;
        };
        let (Some(settings), Some(cache)) = (
            self.state.slicer_settings(id),
            self.state.slicer_cache_of(id),
        ) else {
            return;
        };
        let mut form = SettingsForm {
            id,
            source: cache.field.clone(),
            formula_name: cache.name.clone(),
            name: TextBuffer::new(settings.name.clone()),
            caption: TextBuffer::new(settings.caption.clone()),
            settings,
            in_caption: false,
            error: None,
        };
        form.name.select_all();
        self.open_data_dialog(DataDialog::SlicerSettings(Box::new(form)), window, cx);
    }

    fn change_slicer_form(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut SettingsForm),
    ) {
        if let Some(DataDialog::SlicerSettings(form)) = &mut self.data_ui.dialog {
            form.error = None;
            change(form);
        }
        cx.notify();
    }

    fn confirm_slicer_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::SlicerSettings(form)) = &self.data_ui.dialog else {
            return;
        };
        let id = form.id;
        let settings = SlicerSettings {
            name: form.name.text().to_owned(),
            caption: form.caption.text().to_owned(),
            ..form.settings.clone()
        };
        let mut result = Ok(());
        self.apply(cx, |s| result = s.set_slicer_settings(id, &settings));
        match result {
            Ok(()) => self.close_data_dialog(window, cx),
            Err(e) => self.change_slicer_form(cx, |f| f.error = Some(e)),
        }
    }

    pub(super) fn render_slicer_settings(
        &self,
        form: &SettingsForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const LABEL_W: f32 = 80.;
        let set = &form.settings;
        let text = |caption: bool, label: &'static str, cx: &mut Context<Self>| {
            let value = match caption {
                true => form.caption.text(),
                false => form.name.text(),
            };
            let label_el = dialog_field::labelled(dialog::label(label), LABEL_W);
            let name = label.replace('&', "");
            let field = self.dialog_field(
                TextTarget::DataTool,
                &name,
                value,
                form.in_caption == caption,
                false,
                window,
                cx,
                move |this, _, cx| this.change_slicer_form(cx, |f| f.in_caption = caption),
            );
            dialog_field::row().child(label_el).child(field.flex_1())
        };
        type Set = fn(&mut SlicerSettings);
        let check = |label: &'static str, on: bool, set: Set, cx: &mut Context<Self>| {
            dialog::checkbox(label, on, cx, move |this, _, cx| {
                this.change_slicer_form(cx, |f| set(&mut f.settings));
            })
        };
        let order = |label: &'static str, down: bool, cx: &mut Context<Self>| {
            dialog::choice(label, set.descending == down, cx, move |this, _, cx| {
                this.change_slicer_form(cx, |f| f.settings.descending = down);
            })
        };
        let [mut up, mut down] = [
            order("&Ascending (A to Z)", false, cx),
            order("Descendin&g (Z to A)", true, cx),
        ];
        dialog::join([&mut up, &mut down]);
        let sorting = dialog_field::column().child(up).child(down).child(check(
            "&Use Custom Lists when sorting",
            set.custom_lists,
            |s| s.custom_lists = !s.custom_lists,
            cx,
        ));
        let filtering = dialog_field::column()
            .child(check(
                "&Hide items with no data",
                set.hide_no_data,
                |s| s.hide_no_data = !s.hide_no_data,
                cx,
            ))
            .child(match set.hide_no_data {
                true => dialog::disabled_checkbox(
                    "&Visually indicate items with no data",
                    set.mark_no_data,
                ),
                false => check(
                    "&Visually indicate items with no data",
                    set.mark_no_data,
                    |s| s.mark_no_data = !s.mark_no_data,
                    cx,
                ),
            })
            .child(match set.hide_no_data || !set.mark_no_data {
                true => {
                    dialog::disabled_checkbox("Show items with no data &last", set.no_data_last)
                }
                false => check(
                    "Show items with no data &last",
                    set.no_data_last,
                    |s| s.no_data_last = !s.no_data_last,
                    cx,
                ),
            })
            .children(set.show_missing.map(|on| {
                check(
                    "Show items deleted from the data s&ource",
                    on,
                    |s| s.show_missing = s.show_missing.map(|on| !on),
                    cx,
                )
            }));
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("Slicer Settings", SETTINGS_W, top, window, cx)
            .child(div().mt_1().child(format!("Source Name: {}", form.source)))
            .child(div().child(format!("Name to use in formulas: {}", form.formula_name)))
            .child(text(false, "&Name:", cx).mt_2())
            .child(dialog::section("Header"))
            .child(check(
                "&Display header",
                set.show_header,
                |s| s.show_header = !s.show_header,
                cx,
            ))
            .child(text(true, "&Caption:", cx).mt_1())
            .child(dialog::section("Item Sorting and Filtering"))
            .child(div().flex().gap_4().child(sorting).child(filtering))
            .children(dialog_field::error_line(form.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_slicer_settings),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_slicer_settings(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    // ---- Styles ---------------------------------------------------------

    pub(super) fn open_slicer_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.selected_slicer().is_some() {
            self.open_data_dialog(DataDialog::SlicerStyles, window, cx);
        }
    }

    /// The style of the selected slicer, by its place among Excel's.
    pub(super) fn slicer_style_at(&self) -> Option<usize> {
        let (_, slicer) = self.state.selected_slicer()?;
        let name = slicer.style.as_deref().unwrap_or(DEFAULT_SLICER_STYLE);
        SLICER_STYLES.iter().position(|s| *s == name)
    }

    pub(super) fn pick_slicer_style(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.state.selected_slicer() {
            self.apply(cx, |s| {
                s.change_slicer(id, |slicer| {
                    slicer.style = Some(SLICER_STYLES[at].to_owned());
                });
            });
        }
    }

    pub(super) fn render_slicer_styles(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let chosen = self.slicer_style_at();
        let gallery = div()
            .id("slicer-styles")
            .mt_2()
            .w(px(STYLE_COLUMNS as f32 * (SWATCH.0 + 14.) + 8.))
            .child(widgets::gallery("Slicer styles", || {
                SLICER_STYLES
                    .iter()
                    .enumerate()
                    .map(|(at, name)| {
                        widgets::gallery_cell(
                            slicer_style_label(name),
                            chosen == Some(at),
                            STYLE_COLUMNS,
                            self.slicer_style_swatch(name, SWATCH),
                            cx,
                            move |this, window, cx| {
                                this.pick_slicer_style(at, cx);
                                this.close_data_dialog(window, cx);
                            },
                        )
                        .into_any_element()
                    })
                    .collect()
            }));
        let width = STYLE_COLUMNS as f32 * (SWATCH.0 + 14.) + 40.;
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("Slicer Styles", width, top, window, cx)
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

/// `SlicerStyleLight1` as the gallery names it: `Slicer Style Light 1`.
pub(super) fn slicer_style_label(name: &str) -> String {
    let mut label = String::new();
    for (i, c) in name.char_indices() {
        if i > 0 && (c.is_ascii_uppercase() || c.is_ascii_digit()) {
            label.push(' ');
        }
        label.push(c);
    }
    label
}
