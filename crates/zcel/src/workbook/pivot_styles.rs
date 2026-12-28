//! PivotTable styles in the window: the gallery of Excel's built-in
//! styles, in the ribbon and in a dialog, and the four PivotTable Style
//! Options. The looks are the engine's (`zcel_core/src/book/pivot_styles.rs`).

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    CellRange, CellRef, DataField, PivotField, PivotLine, PivotStyleInfo, PivotTable, SheetId,
    TableStyleDef, builtin_pivot_styles, pivot_cell_look,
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
fn sample(sheet: SheetId, shown: &PivotStyleInfo) -> PivotTable {
    let mut pivot = PivotTable::new("Preview", sheet, CellRef::new(0, 0));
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
    pivot.style = shown.clone();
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
            .map(|i| self.state.book.pivot_tables()[i].style.clone());
        self.pivot_swatch(&style, &shown.unwrap_or_default())
    }

    /// `style` on a small PivotTable with every option on, for the New
    /// PivotTable Style dialog.
    pub(super) fn pivot_style_preview(&self, style: &TableStyleDef) -> Div {
        let all = PivotStyleInfo {
            name: None,
            row_headers: true,
            col_headers: true,
            row_stripes: true,
            col_stripes: true,
            last_column: true,
        };
        div()
            .flex_none()
            .w(px(COLS as f32 * CELL.0 + 2.))
            .border_1()
            .border_color(colors::stroke1())
            .child(self.pivot_swatch(style, &all))
    }

    fn pivot_swatch(&self, style: &TableStyleDef, shown: &PivotStyleInfo) -> Div {
        let pivot = sample(self.state.sheet(), shown);
        let look = |row, col| pivot_cell_look(&pivot, style, CellRef::new(row, col));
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

    /// Shift+F10 in the gallery: the menu of the style the keyboard is on.
    fn pivot_style_menu_by_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((gpui::ElementId::NamedChild(_, label), _)) = self.dialog_keys.held() else {
            return;
        };
        let names = self.state.book.pivot_style_names();
        if let Some(name) = names.into_iter().find(|n| short_name(n) == label.as_ref()) {
            let middle = window.viewport_size().width / 2.;
            let place = gpui::point(middle, px(self.bar_height() + 60.));
            self.open_table_style_menu(name, true, place, cx);
            self.show_menu_cues();
        }
    }

    pub(super) fn pivot_styles_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let current = self.pivot_style()?.unwrap_or_default().to_lowercase();
        let mut page = div().id("pivot-styles").max_h(px(460.)).overflow_y_scroll();
        let looks = self.state.book.table_looks();
        let own = looks.custom.iter().filter(|s| s.for_pivots);
        let own: Vec<String> = own.map(|s| s.name.clone()).collect();
        let groups = ["Light", "Medium", "Dark"].map(|group| {
            let none = (group == "Light").then(String::new);
            let names = builtin_pivot_styles().filter(|n| n.contains(group));
            (
                group,
                none.into_iter().chain(names.map(str::to_owned)).collect(),
            )
        });
        let own = (!own.is_empty()).then_some(("Custom", own));
        for (group, names) in groups.into_iter().chain(own) {
            let names: Vec<String> = names;
            let pictures: Vec<(String, Div)> = names
                .into_iter()
                .map(|name| {
                    let picture = div()
                        .border_1()
                        .border_color(colors::stroke1())
                        .child(self.pivot_style_swatch(&name));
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
                            short_name(&name)
                        };
                        let chosen = name.to_lowercase() == current;
                        let menu_name = name.clone();
                        widgets::gallery_cell(
                            label,
                            chosen,
                            PER_ROW,
                            picture,
                            cx,
                            move |this, window, cx| {
                                this.close_field_dialogs(window, cx);
                                let name = Some(name.as_str()).filter(|n| !n.is_empty());
                                this.refusable(cx, |s| s.set_pivot_style(name));
                            },
                        )
                        .when(!menu_name.is_empty(), |cell| {
                            cell.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let name = menu_name.clone();
                                    this.open_table_style_menu(name, true, event.position, cx);
                                }),
                            )
                        })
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
            .child(dialog::buttons([
                dialog::button("&New PivotTable Style\u{2026}", cx, Self::new_pivot_style),
                dialog::default_button("Close", cx, Self::close_field_dialogs),
            ]))
            .on_action(cx.listener(|this, _: &super::ContextMenu, window, cx| {
                this.pivot_style_menu_by_keys(window, cx);
            }))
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
    use zcel_core::Book;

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
            book: None,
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

    /// The window on the workbook, a cell of its PivotTable selected.
    fn open(cx: &mut TestAppContext) -> (gpui::Entity<Workbook>, &mut gpui::VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book().0, None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            window.focus(&wb.focus, cx);
            wb.apply(cx, |s| s.select(CellRef::new(1, 5), false));
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn a_style_is_made_put_on_and_made_the_default(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let named = |role: Role, name: &str| {
            let all = seen::last_frame();
            all.into_iter().any(|a| a.role == role && a.label == name)
        };
        wb.update_in(vcx, |wb, window, cx| wb.new_pivot_style(window, cx));
        vcx.run_until_parked();
        assert!(named(Role::Dialog, "New PivotTable Style"));
        assert!(named(Role::ListBoxOption, "Grand Total Row"));
        vcx.simulate_keystrokes("m i n e enter");
        vcx.run_until_parked();
        vcx.dispatch_action(PivotStyles);
        vcx.run_until_parked();
        assert!(named(Role::ListBox, "Custom"));
        // Its menu: Apply, then Set As Default.
        let menu = |wb: &mut Workbook, cx: &mut Context<Workbook>| {
            wb.open_table_style_menu("mine".to_owned(), true, gpui::point(px(9.), px(9.)), cx);
        };
        wb.update(vcx, menu);
        vcx.dispatch_action(crate::workbook::table_styles::ApplyTableStyle);
        wb.update(vcx, menu);
        vcx.dispatch_action(crate::workbook::table_styles::DefaultTableStyle);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            let book = &wb.state.book;
            let made = book.own_table_style("mine").unwrap();
            assert!(made.for_pivots && !made.for_tables);
            assert_eq!(book.pivot_tables()[0].style.name.as_deref(), Some("mine"));
            assert_eq!(book.default_pivot_style(), "mine");
            assert_ne!(book.default_table_style(), "mine");
            // A new PivotTable takes the default.
            wb.apply(cx, |s| s.select(CellRef::new(0, 0), false));
            wb.apply(cx, |s| s.insert_pivot_table().unwrap());
            let tables = wb.state.book.pivot_tables();
            assert_eq!(tables[1].style.name.as_deref(), Some("mine"));
            window.focus(&wb.focus, cx);
        });
    }

    #[gpui::test]
    fn the_styles_are_a_gallery_and_the_options_toggle(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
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
