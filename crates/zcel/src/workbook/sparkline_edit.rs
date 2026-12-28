//! The rest of Excel's Sparkline tab: Group and Ungroup, Clear Selected
//! Sparkline Groups, Edit Group Location & Data and Edit Single
//! Sparkline's Data (a dialog of their own), and the style gallery.

use gpui::{Action, Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::{SPARKLINE_STYLES, SparklineColors, SparklineKind, TextBuffer};

use super::dialog_field::{column, error_line, heading, row};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, dialog, widgets};
use crate::state::{BoxStyle, SparklinePoint};

actions!(
    zcel,
    [
        GroupSparklines,
        UngroupSparklines,
        ClearSparklineGroups,
        EditSparklineData,
        EditSingleSparklineData,
        SparklineStyles
    ]
);

/// The Sparkline tab's Line, Column and Win/Loss: the selected
/// sparklines' groups become `kind`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetSparklineKind {
    pub kind: SparklineKind,
}

/// A check box of the Sparkline tab's Show group: the selected
/// sparklines' groups pick `point` out, or stop.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ToggleSparklinePoint {
    pub point: SparklinePoint,
}

/// Excel's widths with the frame: Edit Sparklines 320, Edit Sparkline
/// Data 234.
const DIALOG_W: f32 = 320.;
const SINGLE_W: f32 = 234.;
const GALLERY_W: f32 = 400.;
/// The styles stand six to a row.
const STYLE_COLUMNS: usize = 6;
const DIALOG_CONTEXT: &str = "SparklineDialog";
/// A gallery tile, in pixels.
const TILE: (f32, f32) = (44., 24.);
/// The values each tile draws, picking out its first, last, high and
/// low points.
const PREVIEW: [f32; 5] = [0.5, 0.83, 0.33, 1., 0.67];

const NOTHING_TO_GROUP: &str =
    "Select sparklines of another group too, with the active cell in the group they join";
const NOTHING_TO_UNGROUP: &str = "The selected sparklines are each in a group of their own";
const NO_SPARKLINE: &str = "Select a cell with a sparkline first";

/// The Edit Sparklines dialog: the data and cells of the selected
/// sparkline's group, or (`single`) the data of that sparkline alone.
pub(super) struct EditDialog {
    single: bool,
    /// The data range and the location range; the one being typed in is
    /// in `buffer`.
    fields: [String; 2],
    current: usize,
    buffer: TextBuffer,
    error: Option<String>,
}

impl EditDialog {
    pub(super) fn new(single: bool, data: String, location: String) -> Self {
        let mut buffer = TextBuffer::new(data.clone());
        buffer.select_all();
        Self {
            single,
            fields: [data, location],
            current: 0,
            buffer,
            error: None,
        }
    }

    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        &mut self.buffer
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        &self.buffer
    }

    fn focus_field(&mut self, field: usize) {
        if field == self.current || self.single && field == 1 {
            return;
        }
        self.fields[self.current] = self.buffer.text().to_owned();
        self.current = field;
        self.buffer = TextBuffer::new(self.fields[field].clone());
        self.buffer.select_all();
    }

    fn text(&self, field: usize) -> &str {
        if field == self.current {
            self.buffer.text()
        } else {
            &self.fields[field]
        }
    }
}

impl Workbook {
    pub(super) fn sparkline_edit_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &GroupSparklines, _, cx| {
            this.sparkline_command(cx, |s| s.group_sparklines(), NOTHING_TO_GROUP);
        }))
        .on_action(cx.listener(|this, _: &UngroupSparklines, _, cx| {
            this.sparkline_command(cx, |s| s.ungroup_sparklines(), NOTHING_TO_UNGROUP);
        }))
        .on_action(cx.listener(|this, _: &ClearSparklineGroups, _, cx| {
            this.sparkline_command(cx, |s| s.clear_sparkline_groups(), NO_SPARKLINE);
        }))
        .on_action(cx.listener(|this, set: &SetSparklineKind, _, cx| {
            let kind = set.kind;
            this.sparkline_command(cx, |s| s.set_sparkline_kind(kind), NO_SPARKLINE);
        }))
        .on_action(cx.listener(|this, toggle: &ToggleSparklinePoint, _, cx| {
            let point = toggle.point;
            this.sparkline_command(cx, |s| s.toggle_sparkline_point(point), NO_SPARKLINE);
        }))
        .on_action(cx.listener(|this, _: &EditSparklineData, window, cx| {
            this.open_sparkline_edit(false, window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &EditSingleSparklineData, window, cx| {
                this.open_sparkline_edit(true, window, cx);
            }),
        )
        .on_action(cx.listener(|this, _: &SparklineStyles, window, cx| {
            this.open_sparkline_styles(window, cx);
        }))
    }

    /// Runs a command of the Sparkline tab on the selection, saying
    /// `nothing` when it changed nothing.
    fn sparkline_command(
        &mut self,
        cx: &mut Context<Self>,
        command: impl FnOnce(&mut crate::state::GridState) -> bool,
        nothing: &'static str,
    ) {
        if self.is_modal() {
            return;
        }
        let mut done = false;
        self.update(cx, |s| done = command(s));
        if !done {
            self.notice = Some(Notice::error(nothing));
            cx.notify();
        }
    }

    fn open_sparkline_edit(&mut self, single: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let Some((data, location, own)) = self.state.sparkline_ranges() else {
            self.notice = Some(Notice::error(NO_SPARKLINE));
            cx.notify();
            return;
        };
        let data = if single { own } else { data };
        self.sparkline_ui.edit = Some(EditDialog::new(single, data, location));
        window.focus(&self.sparkline_ui.focus, cx);
        cx.notify();
    }

    fn close_sparkline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sparkline_ui.edit = None;
        self.sparkline_ui.styles = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_sparkline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.sparkline_ui.edit.as_ref() else {
            return;
        };
        let (single, data, location) = (
            d.single,
            d.text(0).trim().to_owned(),
            d.text(1).trim().to_owned(),
        );
        let mut outcome = Ok(());
        self.apply(cx, |s| {
            outcome = if single {
                s.edit_sparkline_data(&data)
            } else {
                s.edit_sparkline_group(&data, &location)
            }
        });
        match outcome {
            Ok(()) => self.close_sparkline_edit(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.sparkline_ui.edit {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    fn sparkline_edit_mut(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut EditDialog)) {
        if let Some(d) = &mut self.sparkline_ui.edit {
            d.error = None;
            f(d);
        }
        cx.notify();
    }

    #[track_caller]
    fn sparkline_edit_field(
        &self,
        field: usize,
        name: &'static str,
        d: &EditDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_ref_field(
            TextTarget::Sparkline,
            name,
            d.text(field),
            d.current == field,
            match field {
                0 => BoxStyle::CELLS.relative(),
                _ => BoxStyle::CELLS,
            },
            window,
            cx,
            move |this, _, cx| this.sparkline_edit_mut(cx, |d| d.focus_field(field)),
        )
    }

    /// Excel's Edit Sparklines (a group's data and cells, each under its
    /// heading) or Edit Sparkline Data (one sparkline's data, under its
    /// label), over a backdrop.
    pub(super) fn render_sparkline_edit(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.sparkline_ui.edit.as_ref()?;
        // Made in the order they are drawn, which is the order Tab takes
        // them in.
        let (title, width, body) = if d.single {
            let label = dialog::label("Select a source &data range for the sparkline");
            let name = "Select a source data range for the sparkline";
            let field = self.sparkline_edit_field(0, name, d, window, cx);
            (
                "Edit Sparkline Data",
                SINGLE_W,
                column().mt_1().gap_1().child(label).child(field),
            )
        } else {
            let data_label = dialog::label("&Data Range");
            let data = self
                .sparkline_edit_field(0, "Data Range", d, window, cx)
                .flex_1();
            let location_label = dialog::label("&Location Range");
            let location = self
                .sparkline_edit_field(1, "Location Range", d, window, cx)
                .flex_1();
            (
                "Edit Sparklines",
                DIALOG_W,
                column()
                    .gap_1()
                    .child(heading("Choose the data that you want"))
                    .child(row().pl_2().child(data_label).child(data))
                    .child(heading("Choose where you want the sparklines to be placed").mt_2())
                    .child(row().pl_2().child(location_label).child(location)),
            )
        };
        let panel = dialog::panel(title, width, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.sparkline_ui.focus)
            .child(body)
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_sparkline_edit),
                dialog::button("Cancel", cx, Self::close_sparkline_edit),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_sparkline_edit(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_sparkline_edit(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Sparkline, cx)),
        )
    }

    fn open_sparkline_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        if self.state.selected_sparkline_group().is_none() {
            self.notice = Some(Notice::error(NO_SPARKLINE));
            cx.notify();
            return;
        }
        self.sparkline_ui.styles = Some(None);
        window.focus(&self.sparkline_ui.focus, cx);
        cx.notify();
    }

    /// The bars the style gallery draws for style `index`, and whether
    /// the selected sparklines have that style: for the ribbon's gallery.
    pub(super) fn sparkline_style_bars(&self, index: usize) -> Option<(Div, bool)> {
        let style = SPARKLINE_STYLES.get(index)?;
        let theme = self.state.book.theme_colors();
        let colors_of = style.apply(SparklineColors::default(), &theme);
        let chosen = self.state.selected_sparkline_group().is_some_and(|g| {
            SparklineColors {
                axis: colors_of.axis,
                ..g.colors
            } == colors_of
        });
        let fills = [
            colors_of.first,
            colors_of.series,
            colors_of.low,
            colors_of.high,
            colors_of.last,
        ];
        let bars = div()
            .w(px(TILE.0))
            .h(px(TILE.1))
            .px(px(3.))
            .py_0p5()
            .flex()
            .items_end()
            .gap_0p5()
            .bg(colors::cell_bg())
            .children(PREVIEW.iter().zip(fills).map(|(v, fill)| {
                div()
                    .flex_1()
                    .h(px((TILE.1 - 4.) * v))
                    .bg(gpui::rgb(fill.to_rgb()))
            }));
        Some((bars, chosen))
    }

    /// Excel's sparkline style gallery: six rows of six, each tile a few
    /// columns in the style's colours in this book's theme. Picking one
    /// gives it to the selected sparklines' groups.
    pub(super) fn render_sparkline_styles(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let hovered = self.sparkline_ui.styles?;
        let theme = self.state.book.theme_colors();
        let current = self.state.selected_sparkline_group().map(|g| g.colors);
        let picture = |i: usize| -> (bool, Div) {
            let colors_of = SPARKLINE_STYLES[i].apply(SparklineColors::default(), &theme);
            let chosen = current.is_some_and(|c| {
                SparklineColors {
                    axis: colors_of.axis,
                    ..c
                } == colors_of
            });
            let fills = [
                colors_of.first,
                colors_of.series,
                colors_of.low,
                colors_of.high,
                colors_of.last,
            ];
            let bars = div()
                .w(px(TILE.0))
                .h(px(TILE.1))
                .px(px(3.))
                .py_0p5()
                .flex()
                .items_end()
                .gap_0p5()
                .bg(colors::cell_bg())
                .children(PREVIEW.iter().zip(fills).map(|(v, fill)| {
                    div()
                        .flex_1()
                        .h(px((TILE.1 - 4.) * v))
                        .bg(gpui::rgb(fill.to_rgb()))
                }));
            (
                chosen,
                div().border_1().border_color(colors::stroke1()).child(bars),
            )
        };
        let pictures: Vec<(bool, Div)> = (0..STYLE_COLUMNS * 6).map(picture).collect();
        // One gallery the arrows go about in, six to a row as Excel's.
        let gallery = div()
            .id("sparkline-styles")
            .mt_2()
            .w(px(STYLE_COLUMNS as f32 * (TILE.0 + 14.) + 8.))
            .child(widgets::gallery("Sparkline styles", || {
                pictures
                    .into_iter()
                    .enumerate()
                    .map(|(i, (chosen, picture))| {
                        widgets::gallery_cell(
                            SPARKLINE_STYLES[i].name,
                            chosen,
                            STYLE_COLUMNS,
                            picture,
                            cx,
                            move |this, window, cx| {
                                this.apply(cx, |s| {
                                    s.set_sparkline_style(i);
                                });
                                this.close_sparkline_edit(window, cx);
                            },
                        )
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.sparkline_ui.styles != Some(Some(i)) {
                                this.sparkline_ui.styles = Some(Some(i));
                                cx.notify();
                            }
                        }))
                        .into_any_element()
                    })
                    .collect()
            }));
        let shown = hovered.map_or("Pick a style for the selected sparklines", |i| {
            SPARKLINE_STYLES[i].name
        });
        let panel = dialog::panel(
            "Sparkline Style",
            GALLERY_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.sparkline_ui.focus)
        .child(gallery)
        .child(
            div()
                .mt_2()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_color(colors::fg3())
                        .child(SharedString::from(shown)),
                )
                .child(dialog::default_button(
                    "Close",
                    cx,
                    Self::close_sparkline_edit,
                )),
        )
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_sparkline_edit(window, cx);
        }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edit_dialog_keeps_each_fields_text_and_a_single_edit_has_no_location() {
        let mut d = EditDialog::new(false, "Sheet1!A1:E2".to_owned(), "F1:F2".to_owned());
        d.buffer = TextBuffer::new("A1:E3".to_owned());
        d.focus_field(1);
        assert_eq!(d.text(0), "A1:E3");
        assert_eq!(d.text(1), "F1:F2");
        d.buffer = TextBuffer::new("F1:F3".to_owned());
        d.focus_field(0);
        assert_eq!(d.text(1), "F1:F3");

        let mut single = EditDialog::new(true, "Sheet1!A2:E2".to_owned(), String::new());
        single.focus_field(1);
        assert_eq!(single.current, 0, "only the data can be typed");
    }

    #[gpui::test]
    fn the_tabs_kind_and_point_actions_change_the_selected_group(cx: &mut gpui::TestAppContext) {
        use zcel_core::{Book, CellRef};
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        wb.update(vcx, |wb, _| {
            wb.state.select(at("B2"), false);
            wb.state.select(at("D3"), true);
            wb.state.insert_sparklines(SparklineKind::Line).unwrap();
            wb.state.select(at("E2"), false);
        });
        let group = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|_, cx| wb.read(cx).state.selected_sparkline_group().unwrap())
        };
        vcx.dispatch_action(SetSparklineKind {
            kind: SparklineKind::Column,
        });
        vcx.dispatch_action(ToggleSparklinePoint {
            point: SparklinePoint::High,
        });
        vcx.run_until_parked();
        let g = group(vcx);
        assert_eq!(
            (g.kind, g.high, g.low),
            (SparklineKind::Column, true, false)
        );
        vcx.dispatch_action(ToggleSparklinePoint {
            point: SparklinePoint::High,
        });
        assert!(!group(vcx).high);
        // Each was a step of its own.
        vcx.dispatch_action(crate::workbook::Undo);
        vcx.dispatch_action(crate::workbook::Undo);
        vcx.dispatch_action(crate::workbook::Undo);
        let g = group(vcx);
        assert_eq!((g.kind, g.high), (SparklineKind::Line, false));

        // Away from a sparkline the commands change nothing and say why.
        wb.update(vcx, |wb, _| wb.state.select(at("A9"), false));
        vcx.dispatch_action(SetSparklineKind {
            kind: SparklineKind::WinLoss,
        });
        assert!(vcx.update(|_, cx| wb.read(cx).notice.is_some()));
    }

    #[gpui::test]
    fn the_sparkline_dialogs_are_on_the_shared_controls_with_excels_words(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::accesskit::Role;
        use zcel_core::{Book, CellRef};

        use crate::workbook::a11y_shell::{Access, seen};
        use crate::workbook::key_bindings;
        use crate::workbook::sparkline_dialog::SparklineOptions;

        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        wb.update(vcx, |wb, _| {
            wb.state.select(at("B2"), false);
            wb.state.select(at("D3"), true);
            wb.state.insert_sparklines(SparklineKind::Line).unwrap();
            wb.state.select(at("E2"), false);
        });
        let of = |role: Role, name: &str| -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        // Edit Sparklines: Excel's two ranges with their keys.
        vcx.dispatch_action(EditSparklineData);
        vcx.run_until_parked();
        let data = of(Role::TextInput, "Data Range");
        assert!(data.current);
        assert_eq!(data.shortcut.as_deref(), Some("Alt+D"));
        assert_eq!(
            of(Role::TextInput, "Location Range").shortcut.as_deref(),
            Some("Alt+L")
        );
        vcx.simulate_keystrokes("escape");
        vcx.dispatch_action(EditSingleSparklineData);
        vcx.run_until_parked();
        assert_eq!(
            of(
                Role::TextInput,
                "Select a source data range for the sparkline"
            )
            .shortcut
            .as_deref(),
            Some("Alt+D")
        );
        vcx.simulate_keystrokes("escape");

        // The styles are one gallery: Space takes the one the arrows
        // reached.
        vcx.dispatch_action(SparklineStyles);
        vcx.run_until_parked();
        of(Role::ListBox, "Sparkline styles");
        let before = wb.read_with(vcx, |wb, _| wb.state.selected_sparkline_group().unwrap());
        vcx.simulate_keystrokes("tab right down space");
        vcx.run_until_parked();
        let after = wb.read_with(vcx, |wb, _| {
            assert!(wb.sparkline_ui.styles.is_none());
            wb.state.selected_sparkline_group().unwrap()
        });
        assert_ne!(before.colors, after.colors);

        // The options: combo boxes for the axis' ends, the colour set
        // and the weight; the custom value's field comes with its choice.
        vcx.dispatch_action(SparklineOptions);
        vcx.run_until_parked();
        let minimum = of(Role::ComboBox, "Minimum");
        assert_eq!(
            minimum.value.as_deref(),
            Some("Automatic for Each Sparkline")
        );
        assert_eq!(minimum.shortcut.as_deref(), Some("Alt+N"));
        assert_eq!(
            of(Role::ComboBox, "Color of").value.as_deref(),
            Some("Sparkline Color")
        );
        of(Role::ComboBox, "Weight");
        of(Role::ListBox, "Colors");
        of(Role::CheckBox, "High Point");
        assert_eq!(
            of(Role::RadioButton, "Gaps").shortcut.as_deref(),
            Some("Alt+G")
        );
        vcx.simulate_keystrokes("alt-n down down");
        vcx.run_until_parked();
        assert_eq!(
            of(Role::ComboBox, "Minimum").value.as_deref(),
            Some("Custom Value")
        );
        of(Role::TextInput, "Minimum value");
        // A column has no markers, weight or line over gaps.
        vcx.simulate_keystrokes("alt-o");
        vcx.run_until_parked();
        assert!(of(Role::CheckBox, "Markers").disabled);
        assert!(of(Role::ComboBox, "Weight").disabled);
        assert!(of(Role::RadioButton, "Connect data points with line").disabled);
    }
}
