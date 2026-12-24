//! PivotTable styles in the window: the gallery of Excel's built-in
//! styles, in the ribbon and in a dialog, and the four PivotTable Style
//! Options. The looks are the engine's (`zcel_core/src/book/pivot_styles.rs`).

use gpui::{Context, Div, SharedString, Window, actions, div, prelude::*, px};
use zcel_core::{
    CellRange, CellRef, DataField, PivotField, PivotLine, PivotTable, StylePatch,
    builtin_pivot_styles, pivot_cell_look,
};

use super::{Cancel, Workbook, colors, dialog, styling, widgets};
use crate::state::PivotStyleOption;

actions!(
    zcel,
    [
        PivotStyles,
        TogglePivotRowHeaders,
        TogglePivotColumnHeaders,
        TogglePivotBandedRows,
        TogglePivotBandedColumns,
    ]
);

const GALLERY_W: f32 = 540.;
/// The styles in a row of the gallery, as in Excel's.
const PER_ROW: usize = 7;
/// A style's preview: rows, columns and the size of each cell.
const ROWS: u32 = 7;
const COLS: u32 = 4;
const CELL: (f32, f32) = (14., 5.);

/// The gallery of styles, open for a PivotTable.
pub(super) struct StylesGallery {
    pub(super) index: usize,
    pub(super) name: String,
}

/// The name a style goes by in the gallery: `Medium 2`.
fn short_name(name: &str) -> String {
    for group in ["Light", "Medium", "Dark"] {
        if let Some(n) = name.strip_prefix(&format!("PivotStyle{group}")) {
            return format!("{group} {n}");
        }
    }
    name.to_owned()
}

/// The PivotTable a style is shown on, styled as `shown` is: two groups
/// of two items, with their subtotals and a grand total each way.
fn sample(shown: &PivotTable) -> PivotTable {
    let mut pivot = PivotTable::new("Preview", shown.sheet, CellRef::new(0, 0));
    pivot.range = CellRange::new(CellRef::new(0, 0), CellRef::new(ROWS, COLS - 1));
    pivot.fields = vec![PivotField::default(); 4];
    pivot.rows = vec![0, 1];
    pivot.cols = vec![2];
    pivot.data = vec![DataField {
        field: 3,
        ..DataField::default()
    }];
    let group = [0, 1, 1].map(|level| PivotLine::Item { level });
    pivot.lines = [group, group].concat();
    pivot.lines.push(PivotLine::Grand);
    pivot.columns = vec![
        PivotLine::Item { level: 0 },
        PivotLine::Item { level: 0 },
        PivotLine::Grand,
    ];
    pivot.style = shown.style.clone();
    pivot
}

impl Workbook {
    pub(super) fn on_pivot_style_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &PivotStyles, window, cx| {
            this.open_pivot_styles(window, cx);
        }))
        .on_action(cx.listener(|this, _: &TogglePivotRowHeaders, _, cx| {
            this.toggle_pivot_style(PivotStyleOption::RowHeaders, cx);
        }))
        .on_action(cx.listener(|this, _: &TogglePivotColumnHeaders, _, cx| {
            this.toggle_pivot_style(PivotStyleOption::ColumnHeaders, cx);
        }))
        .on_action(cx.listener(|this, _: &TogglePivotBandedRows, _, cx| {
            this.toggle_pivot_style(PivotStyleOption::BandedRows, cx);
        }))
        .on_action(cx.listener(|this, _: &TogglePivotBandedColumns, _, cx| {
            this.toggle_pivot_style(PivotStyleOption::BandedColumns, cx);
        }))
    }

    fn toggle_pivot_style(&mut self, option: PivotStyleOption, cx: &mut Context<Self>) {
        self.refusable(cx, |s| s.toggle_pivot_style_option(option));
    }

    fn open_pivot_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(index) = self.state.active_pivot() else {
            self.pivot_notice(Err("Select a cell in a PivotTable first".to_owned()), cx);
            return;
        };
        self.pivots.fields.styles = Some(StylesGallery {
            index,
            name: self.state.book.pivot_tables()[index].name.clone(),
        });
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    /// The style of the active cell's PivotTable, by name; `None` away
    /// from one.
    pub(super) fn pivot_style(&self) -> Option<Option<String>> {
        let index = self.state.active_pivot()?;
        Some(self.state.book.pivot_tables()[index].style.name.clone())
    }

    /// The look the style `name` gives a small PivotTable with the
    /// options of the active cell's, as Excel's gallery draws it.
    pub(super) fn pivot_style_swatch(&self, name: &str) -> Div {
        let style = self.state.book.table_style(name).unwrap_or_default();
        let shown = self
            .state
            .active_pivot()
            .map(|i| sample(&self.state.book.pivot_tables()[i]));
        let look = |row, col| {
            shown.as_ref().map_or_else(StylePatch::default, |pivot| {
                pivot_cell_look(pivot, &style, CellRef::new(row, col))
            })
        };
        div().flex().flex_col().children((0..=ROWS).map(|row| {
            div().flex().children((0..COLS).map(|col| {
                let look = look(row, col);
                let line = look.bottom.flatten().and_then(|b| b.color);
                let text = look.font_color.flatten();
                div()
                    .w(px(CELL.0))
                    .h(px(CELL.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(look
                        .fill
                        .flatten()
                        .map_or(colors::cell_bg(), styling::color))
                    .when_some(line, |d, color| {
                        d.border_b_1().border_color(styling::color(color))
                    })
                    // A dash for what the cell holds, in its colour.
                    .child(
                        div()
                            .w(px(CELL.0 - 6.))
                            .h(px(1.))
                            .bg(text.map_or(colors::cell_text(), styling::color)),
                    )
            }))
        }))
    }

    pub(super) fn pivot_styles_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let current = self.pivot_style()?.unwrap_or_default().to_lowercase();
        let mut page = div().id("pivot-styles").max_h(px(460.)).overflow_y_scroll();
        for group in ["Light", "Medium", "Dark"] {
            let none = (group == "Light").then_some("");
            let names = none
                .into_iter()
                .chain(builtin_pivot_styles().filter(|n| n.contains(group)));
            let pictures: Vec<(&str, Div)> = names
                .map(|name| {
                    let picture = div()
                        .border_1()
                        .border_color(colors::stroke1())
                        .child(self.pivot_style_swatch(name));
                    (name, picture)
                })
                .collect();
            let gallery = widgets::gallery(group, || {
                pictures
                    .into_iter()
                    .map(|(name, picture)| {
                        let label = if name.is_empty() {
                            "None".to_owned()
                        } else {
                            short_name(name)
                        };
                        let chosen = name.to_lowercase() == current;
                        widgets::gallery_cell(
                            label,
                            chosen,
                            PER_ROW,
                            picture,
                            cx,
                            move |this, window, cx| {
                                this.close_field_dialogs(window, cx);
                                let name = Some(name).filter(|n| !n.is_empty());
                                this.refusable(cx, |s| s.set_pivot_style(name));
                            },
                        )
                        .into_any_element()
                    })
                    .collect()
            });
            page = page.child(dialog::section(group)).child(
                div()
                    .id(SharedString::from(format!("pivot-styles: {group}")))
                    .mt_1()
                    .w(px(PER_ROW as f32 * 68. + 8.))
                    .child(gallery),
            );
        }
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("PivotTable Styles", GALLERY_W, top, window, cx)
            .key_context(super::pivot_dialogs::DIALOG_CONTEXT)
            .track_focus(&self.pivots.focus)
            .child(page)
            .child(dialog::buttons([dialog::default_button(
                "Close",
                cx,
                Self::close_field_dialogs,
            )]))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_field_dialogs(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_field_dialogs))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, SheetId};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// A workbook on a PivotTable of a small sheet.
    fn book() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (row, line) in [["Region", "Amount"], ["North", "1"], ["South", "2"]]
            .iter()
            .enumerate()
        {
            for (col, text) in line.iter().enumerate() {
                let at = CellRef::new(row as u32, col as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
        let mut pivot = PivotTable::new("Sales", sheet, CellRef::new(0, 5));
        pivot.source = zcel_core::PivotSource {
            sheet: Some(book.sheet_name(sheet).to_owned()),
            range: Some(CellRange::new(CellRef::new(0, 0), CellRef::new(2, 1))),
            name: None,
        };
        pivot.fields = ["Region", "Amount"]
            .map(|name| PivotField {
                name: name.to_owned(),
                ..PivotField::default()
            })
            .to_vec();
        pivot.rows = vec![0];
        pivot.data = vec![DataField {
            field: 1,
            name: "Sum of Amount".to_owned(),
            ..DataField::default()
        }];
        let mut tables = book.pivot_tables().to_vec();
        tables.push(pivot);
        book.set_pivot_tables(tables);
        book.refresh_pivot(0).unwrap();
        (book, sheet)
    }

    #[gpui::test]
    fn the_styles_are_a_gallery_and_the_options_toggle(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book().0, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.select(CellRef::new(1, 5), false));
        });
        vcx.dispatch_action(PivotStyles);
        vcx.run_until_parked();
        let named = |role: Role, name: &str| {
            seen::last_frame()
                .into_iter()
                .any(|a| a.role == role && a.label == name)
        };
        for group in ["Light", "Medium", "Dark"] {
            assert!(named(Role::ListBox, group), "{group}");
        }
        assert!(named(Role::ListBoxOption, "Dark 28"));
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("right space");
        vcx.run_until_parked();
        let style = wb.read_with(vcx, |wb, _| {
            assert!(!wb.pivot_dialog_open());
            wb.state.book.pivot_tables()[0].style.clone()
        });
        assert_ne!(style.name.as_deref(), Some("PivotStyleLight16"));
        assert!(!style.row_stripes);
        vcx.dispatch_action(TogglePivotBandedRows);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| {
            wb.state.book.pivot_tables()[0].style.row_stripes
        }));
    }
}
