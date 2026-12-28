//! The dialogs that make a pivot table and set it up as a whole or one
//! field at a time, laid out as Excel's: Create PivotTable ("PivotTable
//! from table or range"), Field Settings and PivotTable Options. What
//! Excel has there and zcel does not work out is shown disabled.

use gpui::{Context, Div, SharedString, Stateful, Window, div, prelude::*, px};
use zcel_core::{Aggregate, FieldLayout, PivotLayout, PivotOptions, PivotSubtotals, TextBuffer};

use super::dialog_field::{column, disabled_choice, disabled_field, heading, labelled, row};
use super::pivot_dialogs::{FieldDialogs, PivotPanel};
use super::text_input::TextTarget;
use super::{Workbook, dialog, widgets};
use crate::state::{BoxStyle, PivotChoices};

/// Excel's widths, in its own dialogs at 100%.
const CREATE_W: f32 = 397.;
/// Excel's is 400; the longest label needs more in zcel's font.
const SETTINGS_W: f32 = 460.;
/// Excel's is 438; the names of the six tabs need more in zcel's font.
const OPTIONS_W: f32 = 450.;
const SETTINGS_PAGE_H: f32 = 290.;
const OPTIONS_PAGE_H: f32 = 400.;
const LIST_W: f32 = 253.;
/// Six whole rows.
const LIST_H: f32 = 98.;
/// How far a group's controls are set in from its heading.
const INSET: f32 = 10.;

/// What the data asked for in Create PivotTable is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Makes {
    Table,
    /// Create PivotChart: a table with a chart of it.
    Chart,
    /// Choose Data Source: what Recommended PivotTables offers for it.
    Offers,
}

/// Create PivotTable: what to summarise, and where the table goes.
pub(super) struct CreateDialog {
    /// Table/Range, and Location.
    pub(super) texts: [TextBuffer; 2],
    pub(super) current: usize,
    new_sheet: bool,
    makes: Makes,
    pub(super) error: Option<String>,
}

/// Field Settings: how one field of a table is named and laid out.
pub(super) struct SettingsDialog {
    pub(super) index: usize,
    pub(super) name: String,
    field: usize,
    pub(super) text: TextBuffer,
    pub(super) layout: FieldLayout,
    /// "Display subtotals at the top of each group", kept while there
    /// are none.
    top: bool,
    /// Subtotals by functions of their own are chosen (Custom), if none
    /// is ticked yet.
    pub(super) custom: bool,
    /// On the Layout & Print tab.
    layout_tab: bool,
    pub(super) error: Option<String>,
}

/// PivotTable Options.
pub(super) struct OptionsDialog {
    pub(super) index: usize,
    pub(super) name: String,
    /// The texts of its fields, by the places below, and the one typed
    /// in.
    pub(super) texts: [TextBuffer; 7],
    pub(super) current: usize,
    choices: PivotChoices,
    by_name: bool,
    tab: usize,
    pub(super) error: Option<String>,
}

/// The places of the fields of PivotTable Options among its texts.
const NAME: usize = 0;
const COMPACT_INDENT: usize = 1;
const FILTERS_WRAP: usize = 2;
const ERROR_TEXT: usize = 3;
const EMPTY_TEXT: usize = 4;
const ALT_TITLE: usize = 5;
const ALT_TEXT: usize = 6;

const OPTION_TABS: [&str; 6] = [
    "Layout & Format",
    "Totals & Filters",
    "Display",
    "Printing",
    "Data",
    "Alt Text",
];

/// Controls one under another, set in under their heading.
fn inset() -> Div {
    column().pl(px(INSET)).gap_0p5()
}

/// A text of `text` with all of it selected, as a field just opened has.
fn selected(text: impl Into<String>) -> TextBuffer {
    let mut text = TextBuffer::new(text.into());
    text.select_all();
    text
}

impl OptionsDialog {
    /// The choices with the texts of the fields put in; what is wrong
    /// with a number that cannot be one.
    fn chosen(&self) -> Result<PivotChoices, String> {
        let mut choices = self.choices.clone();
        let more = &mut choices.more;
        let number = |place: usize, most: u32| {
            let typed = self.texts[place].text().trim().parse::<u32>().ok();
            typed
                .filter(|n| *n <= most)
                .ok_or_else(|| format!("Type a whole number from 0 to {most}."))
        };
        more.indent = number(COMPACT_INDENT, PivotOptions::MAX_INDENT.into())? as u8;
        more.filters_wrap = number(FILTERS_WRAP, PivotOptions::MAX_WRAP)?;
        let text = |place: usize| self.texts[place].text().to_owned();
        more.error_text = text(ERROR_TEXT);
        more.empty_text = text(EMPTY_TEXT);
        more.alt_title = text(ALT_TITLE);
        more.alt_text = text(ALT_TEXT);
        Ok(choices)
    }

    /// Steps the number at `place` one up or down, up to `most`.
    fn step(&mut self, place: usize, up: bool, most: u32) {
        let now: u32 = self.texts[place].text().trim().parse().unwrap_or(0);
        let to = if up {
            now.saturating_add(1)
        } else {
            now.saturating_sub(1)
        };
        self.current = place;
        self.texts[place] = selected(to.min(most).to_string());
    }
}

impl Workbook {
    // ---- Create PivotTable -----------------------------------------------

    /// Opens Create PivotTable, or its like for what else `makes` is, on
    /// the data at the active cell. Away from any data Table/Range is empty and the table goes to the active
    /// cell, as Excel proposes.
    pub(super) fn open_create_pivot(
        &mut self,
        makes: Makes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut refused = false;
        if !self.is_modal() {
            self.apply(cx, |s| refused = s.refuse_new_pivot());
        }
        if refused || self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let source = self.state.pivot_source_text();
        let new_sheet = !source.is_empty();
        let place = if new_sheet {
            String::new()
        } else {
            self.state.pivot_place_text()
        };
        self.pivots.fields = FieldDialogs {
            create: Some(CreateDialog {
                texts: [selected(source), selected(place)],
                current: 0,
                new_sheet,
                makes,
                error: None,
            }),
            ..FieldDialogs::default()
        };
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn apply_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.create.as_ref() else {
            return;
        };
        let source = d.texts[0].text().to_owned();
        let place = (!d.new_sheet).then(|| d.texts[1].text().to_owned());
        let makes = d.makes;
        if makes == Makes::Offers {
            if let Err(e) = self.open_recommended(source, window, cx) {
                self.edit_create(cx, |_| ());
                if let Some(d) = &mut self.pivots.fields.create {
                    d.error = Some(e);
                }
            }
            return;
        }
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = if makes == Makes::Chart {
                s.create_pivot_chart(&source, place.as_deref())
            } else {
                s.create_pivot_table(&source, place.as_deref())
            };
        });
        match result {
            Ok(()) => {
                self.close_field_dialogs(window, cx);
                // A new table is arranged straight away: its fields show.
                self.show_field_list(cx);
            }
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.create {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    fn edit_create(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut CreateDialog)) {
        if let Some(d) = &mut self.pivots.fields.create {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    pub(super) fn create_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.create.as_ref()?;
        let source_label = dialog::label("&Table/Range:");
        let source = self.pivot_box(
            "Table/Range",
            &d.texts[0],
            0,
            BoxStyle::CELLS.named(),
            window,
            cx,
        );
        if d.makes == Makes::Offers {
            let line = row()
                .child(labelled(source_label, 77.))
                .child(source.flex_1());
            let frame = PivotPanel {
                title: "Choose Data Source".into(),
                width: CREATE_W,
                error: d.error.clone(),
                ok: Self::apply_create,
            };
            let buttons = dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_create),
                dialog::button("Cancel", cx, Self::close_field_dialogs),
            ]);
            let body = column()
                .gap_2()
                .child(heading("Select a table or range"))
                .child(inset().child(line));
            return Some(self.pivot_panel(frame, body, buttons, window, cx));
        }
        let mut new = dialog::choice("&New Worksheet", d.new_sheet, cx, |this, _, cx| {
            this.edit_create(cx, |d| {
                d.new_sheet = true;
                d.current = 0;
            });
        });
        let mut existing = dialog::choice("&Existing Worksheet", !d.new_sheet, cx, {
            |this, _, cx| {
                this.edit_create(cx, |d| {
                    d.new_sheet = false;
                    d.current = 1;
                });
            }
        });
        dialog::join([&mut new, &mut existing]);
        let (place_label, place) = if d.new_sheet {
            (
                widgets::disabled_label("&Location:"),
                disabled_field("Location", d.texts[1].text().to_owned()),
            )
        } else {
            (
                dialog::label("&Location:"),
                self.pivot_box(
                    "Location",
                    &d.texts[1],
                    1,
                    BoxStyle::CELLS.named(),
                    window,
                    cx,
                ),
            )
        };
        let line = |label: Div, width: f32, field: Stateful<Div>| {
            row().child(labelled(label, width)).child(field.flex_1())
        };
        let body = column()
            .gap_2()
            .child(heading("Select a table or range"))
            .child(inset().child(line(source_label, 77., source)))
            .child(heading(if d.makes == Makes::Chart {
                "Choose where you want the PivotChart to be placed"
            } else {
                "Choose where you want the PivotTable to be placed"
            }))
            .child(
                inset()
                    .child(new)
                    .child(existing)
                    .child(line(place_label, 56., place)),
            )
            .child(heading(
                "Choose whether you want to analyze multiple tables",
            ))
            .child(inset().child(dialog::disabled_checkbox(
                "Add this data to the Data &Model",
                false,
            )));
        let frame = PivotPanel {
            title: if d.makes == Makes::Chart {
                "Create PivotChart"
            } else {
                "PivotTable from table or range"
            }
            .into(),
            width: CREATE_W,
            error: d.error.clone(),
            ok: Self::apply_create,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_create),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }

    // ---- Field Settings --------------------------------------------------

    /// Field Settings for field `field` of pivot table `index`.
    pub(super) fn open_field_settings_for(
        &mut self,
        index: usize,
        field: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(pivot) = self.state.book.pivot_tables().get(index) else {
            return;
        };
        let Some(f) = pivot.fields.get(field) else {
            return;
        };
        self.pivots.fields = FieldDialogs {
            settings: Some(SettingsDialog {
                index,
                name: pivot.name.clone(),
                field,
                text: selected(f.shown_name()),
                layout: f.field_layout(),
                top: f.subtotal_top,
                custom: f.subtotal && f.functions.contains(&true),
                layout_tab: false,
                error: None,
            }),
            ..FieldDialogs::default()
        };
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.settings.as_ref() else {
            return;
        };
        let (index, field, mut layout) = (d.index, d.field, d.layout);
        // Functions left ticked under another choice are not asked for.
        if !d.custom {
            layout.functions = Default::default();
        }
        let name = d.text.text().to_owned();
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = s.set_pivot_field_layout(index, field, Some(&name), layout);
        });
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.settings {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn edit_settings(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut SettingsDialog),
    ) {
        if let Some(d) = &mut self.pivots.fields.settings {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    pub(super) fn settings_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.settings.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let source = pivot.fields.get(d.field)?.name.clone();
        let head = column()
            .gap_1()
            .child(
                row()
                    .child(labelled(div().child("Source Name:"), 78.))
                    .child(SharedString::from(source)),
            )
            .child({
                let label = dialog::label("Custo&m Name:");
                let text = self.pivot_text("Custom Name", &d.text, 0, window, cx);
                row().child(labelled(label, 78.)).child(text.flex_1())
            });
        let tabs = [("Subtotals & Filters", false), ("Layout & Print", true)].map(|(name, tab)| {
            widgets::tab(name, d.layout_tab == tab, cx, move |this, _, cx| {
                this.edit_settings(cx, |d| d.layout_tab = tab);
            })
        });
        let strip = widgets::tabs("Field Settings", tabs);
        let page = if d.layout_tab {
            Self::settings_layout_page(d, pivot.rows.contains(&d.field), cx)
        } else {
            Self::settings_subtotals_page(d, cx)
        };
        let body = column().gap_2().child(head).child(
            column()
                .child(strip)
                .child(widgets::page().h(px(SETTINGS_PAGE_H)).p_2p5().child(page)),
        );
        let frame = PivotPanel {
            title: "Field Settings".into(),
            width: SETTINGS_W,
            error: d.error.clone(),
            ok: Self::apply_settings,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_settings),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }

    fn settings_subtotals_page(d: &SettingsDialog, cx: &mut Context<Self>) -> Div {
        let shown = d.layout.subtotals != PivotSubtotals::Hidden;
        // Automatic, or Custom with the functions ticked under it.
        let show = |custom: bool| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_settings(cx, |d| {
                    d.custom = custom;
                    d.layout.subtotals = if d.top {
                        PivotSubtotals::Top
                    } else {
                        PivotSubtotals::Bottom
                    };
                });
            }
        };
        let mut on = dialog::choice("&Automatic", shown && !d.custom, cx, show(false));
        let mut off = dialog::choice("Non&e", !shown, cx, |this, _, cx| {
            this.edit_settings(cx, |d| {
                d.custom = false;
                d.layout.subtotals = PivotSubtotals::Hidden;
            });
        });
        let mut own = dialog::choice("&Custom", shown && d.custom, cx, show(true));
        dialog::join([&mut on, &mut off, &mut own]);
        let list = if shown && d.custom {
            let functions: Vec<_> = Aggregate::ALL
                .into_iter()
                .enumerate()
                .map(|(i, a)| {
                    let on = d.layout.functions[i];
                    dialog::plain_checkbox(function_name(a), on, cx, move |this, _, cx| {
                        this.edit_settings(cx, |d| d.layout.functions[i] ^= true);
                    })
                })
                .collect();
            column().child("Select one or more functions:").child(
                widgets::list_box("Select one or more functions", LIST_H)
                    .w(px(LIST_W))
                    .px_1()
                    .children(functions),
            )
        } else {
            let functions = Aggregate::ALL.into_iter().map(|a| {
                div()
                    .px_1()
                    .text_color(super::colors::fg_disabled())
                    .child(function_name(a))
            });
            column()
                .child(widgets::disabled_label("Select one or more functions:"))
                .child(
                    widgets::list_box("Select one or more functions", LIST_H)
                        .w(px(LIST_W))
                        .children(functions),
                )
        };
        column()
            .gap_1()
            .child(heading("Subtotals"))
            .child(
                inset()
                    .child(on)
                    .child(off)
                    .child(own)
                    .child(inset().child(list)),
            )
            .child(heading("Filter"))
            .child(inset().child(dialog::checkbox(
                "&Include new items in manual filter",
                d.layout.new_items,
                cx,
                |this, _, cx| this.edit_settings(cx, |d| d.layout.new_items ^= true),
            )))
    }

    /// The Layout & Print tab. Only a field down the side has a form, so
    /// `on_rows` says whether its controls can be used.
    fn settings_layout_page(d: &SettingsDialog, on_rows: bool, cx: &mut Context<Self>) -> Div {
        let layout = d.layout;
        let outline = layout.form != PivotLayout::Tabular;
        let compact = layout.form == PivotLayout::Compact;
        let check = |label: &'static str,
                     on: bool,
                     enabled: bool,
                     cx: &mut Context<Self>,
                     toggle: fn(&mut SettingsDialog)| {
            if enabled {
                dialog::checkbox(label, on, cx, move |this, _, cx| {
                    this.edit_settings(cx, toggle);
                })
            } else {
                dialog::disabled_checkbox(label, on)
            }
        };
        let form = |label: &'static str, on: bool, to: PivotLayout, cx: &mut Context<Self>| {
            if on_rows {
                dialog::choice(label, on, cx, move |this, _, cx| {
                    this.edit_settings(cx, |d| {
                        if !on {
                            d.layout.form = to;
                        }
                    });
                })
            } else {
                disabled_choice(label, on)
            }
        };
        let mut outlined = form(
            "&Show item labels in outline form",
            outline,
            PivotLayout::Outline,
            cx,
        );
        let under = inset()
            .pl(px(2. * INSET))
            .child(check(
                "&Display labels from the next field in the same column (compact form)",
                compact,
                on_rows && outline,
                cx,
                |d| {
                    d.layout.form = match d.layout.form {
                        PivotLayout::Compact => PivotLayout::Outline,
                        _ => PivotLayout::Compact,
                    };
                },
            ))
            .child(check(
                "Display sub&totals at the top of each group",
                d.top,
                on_rows && outline,
                cx,
                |d| {
                    d.top ^= true;
                    if d.layout.subtotals != PivotSubtotals::Hidden {
                        d.layout.subtotals = if d.top {
                            PivotSubtotals::Top
                        } else {
                            PivotSubtotals::Bottom
                        };
                    }
                },
            ));
        let mut tabular = form(
            "Show &item labels in tabular form",
            !outline,
            PivotLayout::Tabular,
            cx,
        );
        if on_rows {
            dialog::join([&mut outlined, &mut tabular]);
        }
        column()
            .gap_1()
            .child(heading("Layout"))
            .child(
                inset()
                    .child(outlined)
                    .child(under)
                    .child(tabular)
                    .child(check(
                        "&Repeat item labels",
                        layout.repeat_labels,
                        on_rows,
                        cx,
                        |d| d.layout.repeat_labels ^= true,
                    ))
                    .child(check(
                        "Insert &blank line after each item label",
                        layout.blank_row,
                        on_rows,
                        cx,
                        |d| d.layout.blank_row ^= true,
                    ))
                    .child(check(
                        "Show items &with no data",
                        layout.show_all,
                        true,
                        cx,
                        |d| d.layout.show_all ^= true,
                    )),
            )
            .child(heading("Print"))
            .child(inset().child(check(
                "Insert &page break after each item",
                layout.page_break,
                on_rows,
                cx,
                |d| d.layout.page_break ^= true,
            )))
    }

    // ---- PivotTable Options ----------------------------------------------

    /// PivotTable Options for the table at the active cell.
    pub(super) fn open_pivot_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(index) = self.state.active_pivot() else {
            self.field_notice("Select a cell in a PivotTable first", cx);
            return;
        };
        let pivot = &self.state.book.pivot_tables()[index];
        self.pivots.fields = FieldDialogs {
            options: Some(OptionsDialog {
                index,
                name: pivot.name.clone(),
                texts: {
                    let o = &pivot.options;
                    [
                        selected(pivot.name.clone()),
                        selected(o.indent.to_string()),
                        selected(o.filters_wrap.to_string()),
                        selected(o.error_text.clone()),
                        selected(o.empty_text.clone()),
                        selected(o.alt_title.clone()),
                        selected(o.alt_text.clone()),
                    ]
                },
                current: NAME,
                choices: PivotChoices::of(pivot),
                by_name: self.pivots.pane.sorted_by_name(),
                tab: 0,
                error: None,
            }),
            ..FieldDialogs::default()
        };
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn apply_pivot_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.options.as_ref() else {
            return;
        };
        let (index, by_name) = (d.index, d.by_name);
        let name = d.texts[NAME].text().to_owned();
        let mut result = Ok(());
        match d.chosen() {
            Ok(choices) => {
                self.apply(cx, |s| result = s.set_pivot_options(index, &name, choices));
            }
            Err(e) => result = Err(e),
        }
        match result {
            Ok(()) => {
                self.pivots.pane.sort_by_name(by_name);
                self.close_field_dialogs(window, cx);
            }
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.options {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    fn edit_pivot_options(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut OptionsDialog)) {
        if let Some(d) = &mut self.pivots.fields.options {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    pub(super) fn options_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.options.as_ref()?;
        let label = dialog::label("PivotTable &Name:");
        let name = self.pivot_text("PivotTable Name", &d.texts[NAME], NAME, window, cx);
        let tabs: Vec<_> = OPTION_TABS
            .iter()
            .enumerate()
            .map(|(i, name)| {
                widgets::tab(*name, d.tab == i, cx, move |this, _, cx| {
                    this.edit_pivot_options(cx, |d| (d.tab, d.current) = (i, NAME));
                })
            })
            .collect();
        let strip = widgets::tabs("PivotTable Options", tabs);
        let page = match d.tab {
            0 => self.options_layout_page(d, window, cx),
            1 => Self::options_totals_page(d, cx),
            2 => Self::options_display_page(d, cx),
            3 => Self::options_printing_page(d, cx),
            4 => Self::options_data_page(d, cx),
            _ => self.options_alt_page(d, window, cx),
        };
        let body = column()
            .gap_2()
            .child(
                row()
                    .child(labelled(label, 100.))
                    .child(name.w(px(227.)).flex_none()),
            )
            .child(
                column()
                    .child(strip)
                    .child(widgets::page().h(px(OPTIONS_PAGE_H)).p_2p5().child(page)),
            );
        let frame = PivotPanel {
            title: "PivotTable Options".into(),
            width: OPTIONS_W,
            error: d.error.clone(),
            ok: Self::apply_pivot_options,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_pivot_options),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }

    /// A check box of PivotTable Options, which `toggle` ticks and unticks.
    #[track_caller]
    fn option(
        label: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        toggle: fn(&mut PivotChoices),
    ) -> Stateful<Div> {
        dialog::checkbox(label, on, cx, move |this, _, cx| {
            this.edit_pivot_options(cx, |d| toggle(&mut d.choices));
        })
    }

    fn options_data_page(d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        const RETAIN: &str = "&Number of items to retain per field:";
        let kept = ["Automatic", "None", "Max"].map(SharedString::from);
        let retain = widgets::combo(
            &RETAIN.replace('&', ""),
            &kept,
            match d.choices.more.retain_items {
                None => Some(0),
                Some(0) => Some(1),
                Some(PivotOptions::MAX_RETAINED) => Some(2),
                Some(_) => None,
            },
            &[],
            90.,
            cx,
            |this, at, _, cx| {
                this.edit_pivot_options(cx, |d| {
                    d.choices.more.retain_items =
                        [None, Some(0), Some(PivotOptions::MAX_RETAINED)][at];
                });
            },
        );
        column()
            .gap_1()
            .child(heading("PivotTable Data"))
            .child(
                inset()
                    .child(Self::option(
                        "&Save source data with file",
                        d.choices.more.save_data,
                        cx,
                        |c| c.more.save_data ^= true,
                    ))
                    .child(Self::option(
                        "&Enable show details",
                        d.choices.more.show_details,
                        cx,
                        |c| c.more.show_details ^= true,
                    ))
                    .child(Self::option(
                        "&Refresh data when opening the file",
                        d.choices.refresh_on_open,
                        cx,
                        |c| c.refresh_on_open ^= true,
                    ))
                    .child(off(
                        "&Automatically refresh when the source data changes",
                        false,
                    )),
            )
            .child(heading("Retain items deleted from the data source"))
            .child(inset().child(row().child(dialog::label(RETAIN)).child(retain)))
            .child(heading("What-If Analysis"))
            .child(inset().child(off("E&nable cell editing in the values area", false)))
    }

    /// A spin box of PivotTable Options for the number at `place`.
    #[track_caller]
    fn pivot_options_spin(
        &self,
        d: &OptionsDialog,
        name: &str,
        place: usize,
        most: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_spin(
            TextTarget::Pivot,
            name,
            d.texts[place].text(),
            d.current == place,
            55.,
            window,
            cx,
            move |this, _, cx| this.edit_pivot_options(cx, |d| d.current = place),
            move |this, up, _, cx| this.edit_pivot_options(cx, |d| d.step(place, up, most)),
        )
    }

    /// The text that goes with a check box of PivotTable Options, typed in
    /// only while that is ticked (`on`).
    #[track_caller]
    fn pivot_options_text(
        &self,
        d: &OptionsDialog,
        on: bool,
        name: &str,
        place: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let text = &d.texts[place];
        let field = if on {
            self.pivot_text(name, text, place, window, cx)
        } else {
            disabled_field(name, text.text().to_owned())
        };
        field.w(px(110.)).flex_none()
    }

    fn options_layout_page(
        &self,
        d: &OptionsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const FILTERS: &str = "&Display fields in report filter area:";
        let more = &d.choices.more;
        let orders = ["Down, Then Over", "Over, Then Down"].map(SharedString::from);
        let order = widgets::combo(
            &FILTERS.replace('&', ""),
            &orders,
            Some(usize::from(more.filters_over)),
            &[],
            126.,
            cx,
            |this, at, _, cx| {
                this.edit_pivot_options(cx, |d| d.choices.more.filters_over = at == 1);
            },
        );
        let most = u32::from(PivotOptions::MAX_INDENT);
        let indent_label = dialog::label("When in &compact form indent row labels:");
        let indent = self.pivot_options_spin(
            d,
            "When in compact form indent row labels",
            COMPACT_INDENT,
            most,
            window,
            cx,
        );
        let (wrap_label, wrap_name) = if more.filters_over {
            (
                "Report &filter fields per row:",
                "Report filter fields per row",
            )
        } else {
            (
                "Report &filter fields per column:",
                "Report filter fields per column",
            )
        };
        let wrap_label = dialog::label(wrap_label);
        let most = PivotOptions::MAX_WRAP;
        let wrap = self.pivot_options_spin(d, wrap_name, FILTERS_WRAP, most, window, cx);
        let errors = Self::option("For &error values show:", more.errors_as_text, cx, |c| {
            c.more.errors_as_text ^= true;
        });
        let error_text = self.pivot_options_text(
            d,
            more.errors_as_text,
            "Text for error values",
            ERROR_TEXT,
            window,
            cx,
        );
        let empty = Self::option("For empty cell&s show:", more.empty_as_text, cx, |c| {
            c.more.empty_as_text ^= true;
        });
        let empty_text = self.pivot_options_text(
            d,
            more.empty_as_text,
            "Text for empty cells",
            EMPTY_TEXT,
            window,
            cx,
        );
        column()
            .gap_1()
            .child(heading("Layout"))
            .child(
                inset()
                    .child(Self::option(
                        "&Merge and center cells with labels",
                        more.merge_labels,
                        cx,
                        |c| c.more.merge_labels ^= true,
                    ))
                    .child(row().child(indent_label).child(indent))
                    .child(row().child(dialog::label(FILTERS)).child(order))
                    .child(row().child(wrap_label).child(wrap)),
            )
            .child(heading("Format"))
            .child(
                inset()
                    .child(row().child(errors).child(error_text))
                    .child(row().child(empty).child(empty_text))
                    .child(Self::option(
                        "&Autofit column widths on update",
                        d.choices.autofit,
                        cx,
                        |c| c.autofit ^= true,
                    ))
                    .child(Self::option(
                        "&Preserve cell formatting on update",
                        more.preserve_formatting,
                        cx,
                        |c| c.more.preserve_formatting ^= true,
                    )),
            )
    }

    fn options_totals_page(d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        column()
            .gap_1()
            .child(heading("Grand Totals"))
            .child(
                inset()
                    .child(Self::option(
                        "&Show grand totals for rows",
                        d.choices.row_totals,
                        cx,
                        |c| c.row_totals ^= true,
                    ))
                    .child(Self::option(
                        "Show &grand totals for columns",
                        d.choices.col_totals,
                        cx,
                        |c| c.col_totals ^= true,
                    )),
            )
            .child(heading("Filters"))
            .child(
                inset()
                    .child(off("Subtotal &filtered page items", false))
                    .child(Self::option(
                        "&Allow multiple filters per field",
                        d.choices.several_filters,
                        cx,
                        |c| c.several_filters ^= true,
                    )),
            )
            .child(heading("Sorting"))
            .child(inset().child(Self::option(
                "Use Custom &Lists when sorting",
                d.choices.more.custom_lists,
                cx,
                |c| c.more.custom_lists ^= true,
            )))
    }

    fn options_display_page(d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        let sort = [
            ("Sort &A to Z", true),
            ("So&rt in data source order", false),
        ]
        .map(|(label, by_name)| {
            dialog::choice(label, d.by_name == by_name, cx, move |this, _, cx| {
                this.edit_pivot_options(cx, |d| d.by_name = by_name);
            })
        });
        column()
            .gap_1()
            .child(heading("Display"))
            .child(
                inset()
                    .child(Self::option(
                        "&Show expand/collapse buttons",
                        d.choices.buttons,
                        cx,
                        |c| c.buttons ^= true,
                    ))
                    .child(off("Show &contextual tooltips", d.choices.more.tooltips))
                    .child(off("Show proper&ties in tooltips", false))
                    .child(Self::option(
                        "&Display field captions and filter drop downs",
                        d.choices.headers,
                        cx,
                        |c| c.headers ^= true,
                    ))
                    .child(Self::option(
                        "C&lassic PivotTable layout (enables dragging of fields in the grid)",
                        d.choices.classic,
                        cx,
                        |c| c.classic ^= true,
                    ))
                    .child(Self::option(
                        "Show the &Values row",
                        d.choices.values_row,
                        cx,
                        |c| c.values_row ^= true,
                    ))
                    .child(off("Show items &with no data on rows", false))
                    .child(off("Show &items with no data on columns", false))
                    .child(off(
                        "Displa&y item labels when no fields are in the values area",
                        true,
                    )),
            )
            .child(heading("Field List"))
            .child(inset().child(dialog::group("Field List", sort).flex_col().items_start()))
    }

    fn options_printing_page(d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        let more = &d.choices.more;
        column().gap_1().child(heading("Print")).child(
            inset()
                .child(Self::option(
                    "&Print expand/collapse buttons when displayed on PivotTable",
                    more.print_buttons,
                    cx,
                    |c| c.more.print_buttons ^= true,
                ))
                .child(Self::option(
                    "&Repeat row labels on each printed page",
                    more.repeat_on_pages,
                    cx,
                    |c| c.more.repeat_on_pages ^= true,
                ))
                .child(Self::option(
                    "&Set print titles",
                    more.print_titles,
                    cx,
                    |c| c.more.print_titles ^= true,
                )),
        )
    }

    fn options_alt_page(&self, d: &OptionsDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let title_label = dialog::label("&Title");
        let title = self.pivot_text("Title", &d.texts[ALT_TITLE], ALT_TITLE, window, cx);
        let text_label = dialog::label("&Description");
        let text = self.dialog_text_box(
            TextTarget::Pivot,
            "Description",
            d.texts[ALT_TEXT].text(),
            d.current == ALT_TEXT,
            200.,
            window,
            cx,
            |this, _, cx| this.edit_pivot_options(cx, |d| d.current = ALT_TEXT),
        );
        column()
            .gap_1()
            .child(title_label)
            .child(title)
            .child(text_label)
            .child(text)
    }
}

/// What Excel calls `function` in a list of functions: "Count" twice
/// would be two rows of one name.
pub(super) const fn function_name(function: Aggregate) -> &'static str {
    match function {
        Aggregate::CountNumbers => "Count Numbers",
        other => other.label(),
    }
}

/// A check box of Excel's that zcel has nothing behind.
#[track_caller]
fn off(label: &'static str, checked: bool) -> Stateful<Div> {
    dialog::disabled_checkbox(label, checked)
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;

    #[gpui::test]
    fn pivottable_options_sets_what_its_tabs_show(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(super::super::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let cells = [["Region", "Amount"], ["North", "10"], ["South", "20"]];
                for (r, row) in cells.iter().enumerate() {
                    for (c, text) in row.iter().enumerate() {
                        wb.state.select(CellRef::new(r as u32, c as u32), false);
                        wb.state.type_text(text);
                        wb.state.commit();
                    }
                }
                wb.state.insert_pivot_table().unwrap();
                wb.open_pivot_options(window, cx);
            });
        });
        vcx.run_until_parked();
        let drawn = |role: Role, name: &str| {
            let frame = seen::last_frame();
            let found = frame
                .into_iter()
                .find(|a| a.role == role && a.label == name);
            found.unwrap_or_else(|| panic!("no {name}"))
        };
        assert!(!drawn(Role::CheckBox, "Merge and center cells with labels").disabled);
        assert!(drawn(Role::TextInput, "Text for error values").disabled);
        drawn(Role::SpinButton, "Report filter fields per column");
        let edit = |vcx: &mut gpui::VisualTestContext, f: fn(&mut OptionsDialog)| {
            wb.update(vcx, |wb, cx| wb.edit_pivot_options(cx, f));
            vcx.run_until_parked();
        };
        edit(vcx, |d| {
            d.choices.more.errors_as_text = true;
            d.choices.more.filters_over = true;
            d.current = EMPTY_TEXT;
        });
        assert!(!drawn(Role::TextInput, "Text for error values").disabled);
        drawn(Role::SpinButton, "Report filter fields per row");
        // Typed into the field entered.
        vcx.simulate_input("none");
        edit(vcx, |d| d.step(COMPACT_INDENT, true, 127));
        edit(vcx, |d| d.tab = 3);
        assert!(!drawn(Role::CheckBox, "Set print titles").disabled);
        edit(vcx, |d| d.tab = 4);
        assert!(!drawn(Role::CheckBox, "Enable show details").disabled);
        edit(vcx, |d| (d.tab, d.current) = (5, ALT_TITLE));
        vcx.simulate_input("Sales");

        // A number that is none keeps the dialog open.
        edit(vcx, |d| d.texts[FILTERS_WRAP] = selected("x"));
        let apply = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                wb.update(cx, |wb, cx| wb.apply_pivot_options(window, cx));
            });
        };
        apply(vcx);
        wb.read_with(vcx, |wb, _| {
            let d = wb.pivots.fields.options.as_ref().unwrap();
            assert!(d.error.as_ref().unwrap().contains("whole number"));
        });
        edit(vcx, |d| d.texts[FILTERS_WRAP] = selected("2"));
        apply(vcx);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.pivots.fields.options.is_none());
            let options = &wb.state.book.pivot_tables()[0].options;
            assert_eq!(
                *options,
                PivotOptions {
                    indent: 2,
                    filters_over: true,
                    filters_wrap: 2,
                    errors_as_text: true,
                    empty_text: "none".to_owned(),
                    alt_title: "Sales".to_owned(),
                    ..PivotOptions::default()
                }
            );
        });
    }
}
