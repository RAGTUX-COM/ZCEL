//! Tables in the window: the Table menu and the cell menu's Table items,
//! the Create Table, Resize Table and Rename Table dialogs, the gallery
//! of table styles, and the dropdown on a totals row cell that picks its
//! function. Tables draw through the cells' styles (`GridState::style_at`)
//! and their filter buttons are the filter's (`filter.rs`).

use gpui::{
    Action, Context, CursorStyle, Div, FocusHandle, KeyBinding, Menu, MenuItem, MouseButton,
    MouseDownEvent, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    CellRange, CellRef, TOTALS_FUNCTIONS, Table, TableColumn, TableStyleInfo, TextBuffer,
    TotalsCell, builtin_table_styles,
};

use super::dialog_field::{self, column, error_line};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{CONTEXT, Cancel, Confirm, Workbook, colors, dialog, styling, widgets};
use crate::state::{GridState, TableOption};
use crate::workbook::tokens::TokenStyle;

actions!(
    zcel,
    [
        InsertTable,
        ConvertToRange,
        ToggleHeaderRow,
        ToggleTotalRow,
        ToggleBandedRows,
        ToggleBandedColumns,
        ToggleFirstColumn,
        ToggleLastColumn,
        ToggleFilterButtons,
        TableStyles,
        ResizeTable,
        RenameTable,
    ]
);

/// Gives the active totals cell a function: an index into
/// [`TOTALS_FUNCTIONS`], or `None` to clear it.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetTotalsFunction {
    pub index: Option<usize>,
}

/// Excel's widths with the frame: Create Table 246, Resize Table 276.
const CREATE_W: f32 = 246.;
const RESIZE_W: f32 = 276.;
const GALLERY_W: f32 = 540.;
const DIALOG_CONTEXT: &str = "TableDialog";
const ARROW_W: f32 = 16.;
/// The side of a table's resize handle.
const TABLE_HANDLE: f32 = 6.;
/// A style's preview: columns, rows and the size of each cell.
const SWATCH_COLS: u32 = 4;
const SWATCH_ROWS: u32 = 5;
const SWATCH_CELL: (f32, f32) = (14., 7.);
const SWATCHES_PER_ROW: usize = 7;

/// What the table dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialogKind {
    Create,
    Resize,
    Rename,
}

pub(super) struct TableDialog {
    kind: DialogKind,
    text: TextBuffer,
    /// Create only: the first row holds the headers.
    headers: bool,
    error: Option<String>,
}

pub(super) struct TablesUi {
    dialog: Option<TableDialog>,
    /// The style gallery is open, and the style the pointer is over.
    gallery: Option<Option<String>>,
    pub(super) focus: FocusHandle,
}

impl TablesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            gallery: None,
            focus: cx.focus_handle(),
        }
    }

    /// Whether a dialog or the gallery is open over the grid.
    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some() || self.gallery.is_some()
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.text)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.text)
    }
}

/// The Table menu of the menu bar.
pub(super) fn menu() -> Menu {
    Menu {
        disabled: false,
        name: "Table".into(),
        items: vec![
            MenuItem::action("Insert Table…", InsertTable),
            MenuItem::separator(),
            MenuItem::action("Header Row", ToggleHeaderRow),
            MenuItem::action("Total Row", ToggleTotalRow),
            MenuItem::action("Banded Rows", ToggleBandedRows),
            MenuItem::action("Banded Columns", ToggleBandedColumns),
            MenuItem::action("First Column", ToggleFirstColumn),
            MenuItem::action("Last Column", ToggleLastColumn),
            MenuItem::action("Filter Button", ToggleFilterButtons),
            MenuItem::separator(),
            MenuItem::action("Table Style…", TableStyles),
            MenuItem::action("Resize Table…", ResizeTable),
            MenuItem::action("Rename Table…", RenameTable),
            MenuItem::action("Convert to Range", ConvertToRange),
        ],
    }
}

/// The cell menu's table items: in a table its options, ticked where on,
/// and what can be done to it; elsewhere Insert Table.
pub(super) fn context_items(state: &GridState) -> Vec<MenuItem> {
    if state.active_table().is_none() {
        return vec![
            MenuItem::separator(),
            MenuItem::action("Insert Table…", InsertTable),
        ];
    }
    let toggle = |label: &str, option: TableOption, action: Box<dyn Action>| {
        let on = state.table_option(option) == Some(true);
        let name = if on {
            format!("\u{2713} {label}")
        } else {
            format!("    {label}")
        };
        MenuItem::Action {
            checked: false,
            disabled: false,
            name: name.into(),
            action,
            os_action: None,
        }
    };
    vec![
        MenuItem::separator(),
        MenuItem::submenu(Menu {
            disabled: false,
            name: "Table".into(),
            items: vec![
                toggle(
                    "Header Row",
                    TableOption::HeaderRow,
                    Box::new(ToggleHeaderRow),
                ),
                toggle("Total Row", TableOption::TotalRow, Box::new(ToggleTotalRow)),
                toggle(
                    "Banded Rows",
                    TableOption::BandedRows,
                    Box::new(ToggleBandedRows),
                ),
                toggle(
                    "Banded Columns",
                    TableOption::BandedColumns,
                    Box::new(ToggleBandedColumns),
                ),
                toggle(
                    "First Column",
                    TableOption::FirstColumn,
                    Box::new(ToggleFirstColumn),
                ),
                toggle(
                    "Last Column",
                    TableOption::LastColumn,
                    Box::new(ToggleLastColumn),
                ),
                toggle(
                    "Filter Button",
                    TableOption::FilterButtons,
                    Box::new(ToggleFilterButtons),
                ),
                MenuItem::separator(),
                MenuItem::action("Table Style…", TableStyles),
                MenuItem::action("Resize Table…", ResizeTable),
                MenuItem::action("Rename Table…", RenameTable),
                MenuItem::action("Convert to Range", ConvertToRange),
            ],
        }),
    ]
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        super::primary("t"),
        InsertTable,
        Some(CONTEXT),
    )]
}

/// `A1:C4`, `$A$1:$C$4` or `Sheet1!A1:C4` (the sheet is ignored) as a
/// range.
fn parse_range(text: &str) -> Option<CellRange> {
    let text = text.trim().trim_start_matches('=');
    let text = text
        .rsplit_once('!')
        .map_or(text, |(_, r)| r)
        .replace('$', "");
    let (a, b) = text.split_once(':').unwrap_or((&text, &text));
    Some(CellRange::new(
        a.trim().parse().ok()?,
        b.trim().parse().ok()?,
    ))
}

/// The look a style gives a small table, cell by cell, for the gallery.
fn preview(state: &GridState, name: &str) -> Vec<Vec<(Option<zcel_core::Color>, bool)>> {
    let Some(style) = state.book.table_style(name) else {
        return Vec::new();
    };
    preview_of(state, &style, (SWATCH_ROWS, SWATCH_COLS), false)
}

/// The look `style` gives a table of `size` rows and columns, cell by
/// cell: its fill and whether a line is under or over it. With `whole`
/// the table has a total row, both special columns and both kinds of
/// stripe, so that every element of the style shows.
pub(super) fn preview_of(
    state: &GridState,
    style: &zcel_core::TableStyleDef,
    (rows, cols): (u32, u32),
    whole: bool,
) -> Vec<Vec<(Option<zcel_core::Color>, bool)>> {
    let name = &style.name;
    let columns = (0..cols)
        .map(|i| TableColumn {
            name: format!("C{i}"),
            ..TableColumn::default()
        })
        .collect();
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(rows - 1, cols - 1));
    let mut table = Table::new(state.sheet(), "Preview", range, columns);
    if whole {
        table.totals_rows = 1;
    }
    table.style = Some(TableStyleInfo {
        name: name.to_owned(),
        first_column: whole,
        last_column: whole,
        row_stripes: true,
        column_stripes: whole,
    });
    (0..rows)
        .map(|row| {
            (0..cols)
                .map(|col| {
                    let look = zcel_core::table_cell_look(
                        &table,
                        style,
                        CellRef::new(row, col),
                        row.saturating_sub(1),
                    );
                    let line = look.bottom.flatten().is_some() || look.top.flatten().is_some();
                    (look.fill.flatten(), line)
                })
                .collect()
        })
        .collect()
}

/// The name a style goes by in the gallery: `Medium 2`.
fn short_name(name: &str) -> String {
    for group in ["Light", "Medium", "Dark"] {
        if let Some(n) = name.strip_prefix(&format!("TableStyle{group}")) {
            return format!("{group} {n}");
        }
    }
    name.to_owned()
}

impl Workbook {
    pub(super) fn report_table(
        &mut self,
        result: Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
        cx.notify();
    }

    /// Runs a table command on the grid, reporting a refusal.
    pub(super) fn table_command(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState) -> Result<(), &'static str>,
    ) {
        let mut result = Ok(());
        self.update(cx, |s| result = f(s));
        self.report_table(result, cx);
    }

    pub(super) fn table_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! options {
            ($root:expr, { $($action:ty => $option:expr),* $(,)? }) => {
                $root$(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.table_command(cx, |s| s.toggle_table_option($option));
                })))*
            };
        }
        let root = options!(root, {
            ToggleHeaderRow => TableOption::HeaderRow,
            ToggleTotalRow => TableOption::TotalRow,
            ToggleBandedRows => TableOption::BandedRows,
            ToggleBandedColumns => TableOption::BandedColumns,
            ToggleFirstColumn => TableOption::FirstColumn,
            ToggleLastColumn => TableOption::LastColumn,
            ToggleFilterButtons => TableOption::FilterButtons,
        });
        root.on_action(cx.listener(|this, _: &InsertTable, window, cx| {
            this.open_table_dialog(DialogKind::Create, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ResizeTable, window, cx| {
            this.open_table_dialog(DialogKind::Resize, window, cx);
        }))
        .on_action(cx.listener(|this, _: &RenameTable, window, cx| {
            this.open_table_dialog(DialogKind::Rename, window, cx);
        }))
        .on_action(cx.listener(|this, _: &TableStyles, window, cx| {
            this.open_table_gallery(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ConvertToRange, _, cx| {
            this.table_command(cx, GridState::convert_table_to_range);
        }))
        .on_action(cx.listener(|this, action: &SetTotalsFunction, _, cx| {
            let function = action
                .index
                .and_then(|i| TOTALS_FUNCTIONS.get(i))
                .map(|(f, ..)| *f);
            this.table_command(cx, |s| s.set_totals_function(function));
        }))
    }

    fn open_table_dialog(&mut self, kind: DialogKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let (text, headers) = match kind {
            DialogKind::Create => {
                if self.state.active_table().is_some() {
                    self.report_table(Err("A table can't overlap another table"), cx);
                    return;
                }
                let (range, headers) = self.state.table_insert_scope();
                (range.to_string(), headers)
            }
            DialogKind::Resize | DialogKind::Rename => {
                let Some(t) = self.state.active_table() else {
                    self.report_table(Err("Select a cell in a table"), cx);
                    return;
                };
                let text = if kind == DialogKind::Resize {
                    t.range.to_string()
                } else {
                    t.name.clone()
                };
                (text, true)
            }
        };
        let mut text = TextBuffer::new(text);
        text.select_all();
        self.tables.dialog = Some(TableDialog {
            kind,
            text,
            headers,
            error: None,
        });
        window.focus(&self.tables.focus, cx);
        cx.notify();
    }

    pub(super) fn close_table_popups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tables.dialog = None;
        self.tables.gallery = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_table_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.tables.dialog.as_ref() else {
            return;
        };
        let (kind, text, headers) = (d.kind, d.text.text().to_owned(), d.headers);
        let range = parse_range(&text);
        let mut result = Ok(());
        match (kind, range) {
            (DialogKind::Rename, _) => self.apply(cx, |s| result = s.rename_table(&text)),
            (_, None) => result = Err("Type a range of cells, like A1:D10"),
            (DialogKind::Create, Some(r)) => {
                self.apply(cx, |s| result = s.insert_table(r, headers));
            }
            (DialogKind::Resize, Some(r)) => self.apply(cx, |s| result = s.resize_table(r)),
        }
        match result {
            Ok(()) => self.close_table_popups(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.tables.dialog {
                    d.error = Some(e.to_owned());
                }
                cx.notify();
            }
        }
    }

    fn open_table_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        if self.state.active_table().is_none() {
            self.report_table(Err("Select a cell in a table"), cx);
            return;
        }
        self.tables.gallery = Some(None);
        window.focus(&self.tables.focus, cx);
        cx.notify();
    }

    /// The dropdown beside the active cell of a totals row, which offers
    /// the functions the row can take.
    /// The resize handles of the sheet's tables on screen: a corner mark
    /// in each table's bottom-right cell, under the fill handle, dragged
    /// to resize the table, as in Excel.
    pub(super) fn table_handles(&self, size: (f32, f32), cx: &mut Context<Self>) -> Vec<Div> {
        if self.state.editor().is_some() {
            return Vec::new();
        }
        self.state
            .table_corners()
            .into_iter()
            .filter_map(|(table, corner)| self.table_handle(table, corner, size, cx))
            .collect()
    }

    fn table_handle(
        &self,
        table: u32,
        corner: CellRef,
        (w, h): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.cell_on_screen(corner) {
            return None;
        }
        // The corner past the table's last column, which is its left
        // one on a right-to-left sheet.
        let rtl = self.state.right_to_left();
        let x = self.state.col_far_edge(corner.col);
        let y = self.row_y(corner.row) + self.state.shown_row_height(corner.row);
        if x > w || x < 0. || y > h {
            return None;
        }
        let handle = div()
            .absolute()
            .top(px(y - TABLE_HANDLE - 1.))
            .size(px(TABLE_HANDLE))
            .border_b_2();
        let handle = if rtl {
            handle
                .left(px(x + 1.))
                .border_l_2()
                .cursor(CursorStyle::ResizeUpRightDownLeft)
        } else {
            handle
                .left(px(x - TABLE_HANDLE - 1.))
                .border_r_2()
                .cursor(CursorStyle::ResizeUpLeftDownRight)
        };
        Some(handle.border_color(colors::grid_selection()).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus, cx);
                if let Some(target) = this.state.table_resize_target(table, corner) {
                    this.drag = super::Drag::TableResize { table, target };
                    cx.notify();
                }
            }),
        ))
    }

    pub(super) fn totals_button(&self, (w, h): (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let active = self.state.active();
        if self.state.editor().is_some() || !self.cell_on_screen(active) {
            return None;
        }
        let (_, _, current) = self.state.active_totals_cell()?;
        let (x, y) = (self.col_x(active.col), self.row_y(active.row));
        let right = x + self.state.col_width(active.col);
        let row_h = self.state.row_height(active.row);
        if right > w || y > h {
            return None;
        }
        // Past the cell the way the sheet runs.
        let left = if self.state.right_to_left() {
            x - ARROW_W - 1.
        } else {
            right + 1.
        };
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(y + (row_h - ARROW_W) / 2.))
                .size(px(ARROW_W))
                .flex()
                .items_center()
                .justify_center()
                .radius_medium()
                .border_1()
                .border_color(colors::stroke_control())
                .bg(colors::bg4())
                .type_body()
                .text_color(colors::fg3())
                .cursor_pointer()
                .child("\u{25be}")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let chosen = |f: Option<zcel_core::TotalsFunction>| match (&current, f) {
                            (TotalsCell::Function(c), Some(f)) => *c == f,
                            (TotalsCell::Empty, None) => true,
                            _ => false,
                        };
                        let label = |text: &str, on: bool| {
                            if on {
                                format!("\u{2713} {text}")
                            } else {
                                format!("    {text}")
                            }
                        };
                        let mut items = vec![MenuItem::action(
                            label("None", chosen(None)),
                            SetTotalsFunction { index: None },
                        )];
                        for (i, (f, name, ..)) in TOTALS_FUNCTIONS.iter().enumerate() {
                            items.push(MenuItem::action(
                                label(name, chosen(Some(*f))),
                                SetTotalsFunction { index: Some(i) },
                            ));
                        }
                        this.open_menu(items, event.position, cx);
                    }),
                ),
        )
    }

    /// The open table dialog or style gallery, over a backdrop.
    pub(super) fn render_table_popups(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let panel = if self.tables.dialog.is_some() {
            self.render_table_dialog(window, cx)?
        } else if self.tables.gallery.is_some() {
            self.render_table_gallery(window, cx)?
        } else {
            return None;
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                // A click outside the dialog does nothing; outside the
                // gallery it closes the gallery.
                .child(match self.tables.dialog {
                    Some(_) => dialog::modal_backdrop(cx),
                    None => dialog::backdrop(cx, Self::close_table_popups),
                })
                .child(panel),
        )
    }

    fn render_table_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let d = self.tables.dialog.as_ref()?;
        // Excel's titles, labels and widths. It renames a table in a
        // field of the ribbon, Table Name; zcel asks in a dialog.
        let (title, width, label, name) = match d.kind {
            DialogKind::Create => (
                "Create Table",
                CREATE_W,
                "&Where is the data for your table?",
                "Where is the data for your table?",
            ),
            DialogKind::Resize => (
                "Resize Table",
                RESIZE_W,
                "&Select the new data range for your table",
                "Select the new data range for your table",
            ),
            DialogKind::Rename => ("Rename Table", CREATE_W, "Table &Name:", "Table Name"),
        };
        let mut body =
            column()
                .mt_1()
                .gap_1()
                .child(dialog::label(label))
                .child(self.dialog_field(
                    TextTarget::Table,
                    name,
                    d.text.text(),
                    true,
                    false,
                    window,
                    cx,
                    // The dialog's one field.
                    |_, _, _| {},
                ));
        if d.kind == DialogKind::Create {
            // zcel names the table itself; Rename Table changes it.
            body = body
                .child(widgets::disabled_label("What is the &name of your table?"))
                .child(dialog_field::disabled_field(
                    "What is the name of your table?",
                    "",
                ))
                .child(div().flex().child(dialog::checkbox(
                    "&My table has headers",
                    d.headers,
                    cx,
                    |this, _, cx| {
                        if let Some(d) = &mut this.tables.dialog {
                            d.headers ^= true;
                        }
                        cx.notify();
                    },
                )));
        }
        if d.kind == DialogKind::Resize {
            body = body.child(
                "Note: The headers must remain in the same row, and the resulting table range \
                 must overlap the original table range.",
            );
        }
        let panel = dialog::panel(title, width, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.tables.focus)
            .child(body)
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_table_dialog),
                dialog::button("Cancel", cx, Self::close_table_popups),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_table_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_table_popups(window, cx);
            }));
        Some(self.text_keys(panel, TextTarget::Table, cx))
    }

    /// The names of the built-in table styles, in the gallery's order,
    /// and the style of the active cell's table, for the ribbon's
    /// gallery.
    pub(super) fn table_style_names(&self) -> (Vec<String>, Option<String>) {
        let current = self
            .state
            .active_table()
            .and_then(|t| t.style.as_ref())
            .map(|s| s.name.clone());
        (builtin_table_styles().map(str::to_owned).collect(), current)
    }

    /// The look the style `name` gives a small table, as the gallery
    /// draws it: for the ribbon's gallery.
    pub(super) fn table_style_swatch(&self, name: &str) -> Div {
        div()
            .flex()
            .flex_col()
            .children(preview(&self.state, name).into_iter().map(|row| {
                div().flex().children(row.into_iter().map(|(fill, line)| {
                    div()
                        .w(px(SWATCH_CELL.0))
                        .h(px(SWATCH_CELL.1))
                        .bg(fill.map_or(colors::cell_bg(), styling::color))
                        .when(line, |d| d.border_b_1().border_color(colors::fg3()))
                }))
            }))
    }

    fn render_table_gallery(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let hovered = self.tables.gallery.clone()?;
        let current = self
            .state
            .active_table()
            .and_then(|t| t.style.as_ref())
            .map(|s| s.name.to_lowercase())
            .unwrap_or_default();
        let builtin: Vec<String> = builtin_table_styles().map(str::to_owned).collect();
        let custom: Vec<String> = self
            .state
            .book
            .table_looks()
            .custom
            .iter()
            // One for PivotTables alone is in their gallery.
            .filter(|s| s.for_tables)
            .map(|s| s.name.clone())
            .collect();
        let mut groups: Vec<(&'static str, Vec<String>)> = vec![
            ("Light", vec![String::new()]),
            ("Medium", Vec::new()),
            ("Dark", Vec::new()),
        ];
        for name in builtin {
            let group = if name.contains("Light") {
                0
            } else if name.contains("Medium") {
                1
            } else {
                2
            };
            groups[group].1.push(name);
        }
        if !custom.is_empty() {
            groups.push(("Custom", custom));
        }
        // A style's cell: its picture, named as Excel names the style.
        let picture = |name: &str| -> Div {
            let cells = preview(&self.state, name);
            let grid = div()
                .flex()
                .flex_col()
                .children(cells.into_iter().map(|row| {
                    div().flex().children(row.into_iter().map(|(fill, line)| {
                        div()
                            .w(px(SWATCH_CELL.0))
                            .h(px(SWATCH_CELL.1))
                            .bg(fill.map_or(colors::cell_bg(), styling::color))
                            .when(line, |d| d.border_b_1().border_color(colors::fg3()))
                    }))
                }));
            let empty = name.is_empty();
            div()
                .border_1()
                .border_color(colors::stroke1())
                .when(empty, |d| {
                    d.w(px(SWATCH_CELL.0 * SWATCH_COLS as f32))
                        .h(px(SWATCH_CELL.1 * SWATCH_ROWS as f32))
                        .bg(colors::cell_bg())
                })
                .when(!empty, |d| d.child(grid))
        };
        let mut panel = dialog::panel(
            "Table Style",
            GALLERY_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.tables.focus);
        for (group, names) in groups {
            panel = panel.child(dialog::section(group));
            let pictures: Vec<(String, Div)> = names
                .into_iter()
                .map(|n| (n.clone(), picture(&n)))
                .collect();
            let gallery = div()
                .id(SharedString::from(format!("table-styles: {group}")))
                .mt_1()
                // Seven to a row, as Excel's gallery and as the arrows count.
                .w(px(SWATCHES_PER_ROW as f32 * 64. + 8.))
                .child(widgets::gallery(group, || {
                    pictures
                        .into_iter()
                        .map(|(name, picture)| {
                            let label = if name.is_empty() {
                                "None".to_owned()
                            } else {
                                short_name(&name)
                            };
                            let chosen = name.to_lowercase() == current;
                            let hover_name = name.clone();
                            let menu_name = name.clone();
                            widgets::gallery_cell(
                                label,
                                chosen,
                                SWATCHES_PER_ROW,
                                picture,
                                cx,
                                move |this, window, cx| {
                                    let mut result = Ok(());
                                    this.apply(cx, |s| result = s.set_table_style(&name));
                                    this.close_table_popups(window, cx);
                                    this.report_table(result, cx);
                                },
                            )
                            .when(!menu_name.is_empty(), |cell| {
                                cell.on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let name = menu_name.clone();
                                        this.open_table_style_menu(name, false, event.position, cx);
                                    }),
                                )
                            })
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if this.tables.gallery.as_ref() != Some(&Some(hover_name.clone())) {
                                    this.tables.gallery = Some(Some(hover_name.clone()));
                                    cx.notify();
                                }
                            }))
                            .into_any_element()
                        })
                        .collect()
                }));
            panel = panel.child(gallery);
        }
        let shown = match hovered.as_deref() {
            Some("") => "None".to_owned(),
            Some(name) => short_name(name),
            None => self
                .state
                .active_table()
                .and_then(|t| t.style.as_ref())
                .map(|s| short_name(&s.name))
                .unwrap_or_else(|| "None".to_owned()),
        };
        Some(
            panel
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
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(dialog::button(
                                    "&New Table Style\u{2026}",
                                    cx,
                                    Self::new_table_style,
                                ))
                                .child(dialog::default_button(
                                    "Close",
                                    cx,
                                    Self::close_table_popups,
                                )),
                        ),
                )
                .on_action(cx.listener(|this, _: &super::ContextMenu, window, cx| {
                    this.table_style_menu_by_keys(window, cx);
                }))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_table_popups(window, cx);
                })),
        )
    }

    /// Shift+F10 in the gallery: the menu of the style the keyboard is
    /// on, which its cell is named after.
    fn table_style_menu_by_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((gpui::ElementId::NamedChild(_, label), _)) = self.dialog_keys.held() else {
            return;
        };
        let names = self.state.book.table_style_names();
        if let Some(name) = names.into_iter().find(|n| short_name(n) == label.as_ref()) {
            let middle = window.viewport_size().width / 2.;
            let place = gpui::point(middle, px(self.bar_height() + 60.));
            self.open_table_style_menu(name, false, place, cx);
            self.show_menu_cues();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_read_as_typed() {
        let r = |a: &str, b: &str| CellRange::new(a.parse().unwrap(), b.parse().unwrap());
        assert_eq!(parse_range("A1:C4"), Some(r("A1", "C4")));
        assert_eq!(parse_range(" =$A$1:$C$4 "), Some(r("A1", "C4")));
        assert_eq!(parse_range("Sheet1!B2"), Some(r("B2", "B2")));
        assert_eq!(parse_range("nope"), None);
        assert_eq!(short_name("TableStyleMedium2"), "Medium 2");
    }

    mod dialog_tests {
        use gpui::accesskit::{Role, Toggled};
        use gpui::{TestAppContext, VisualTestContext};
        use zcel_core::Book;

        use super::super::*;
        use crate::workbook::a11y_shell::{Access, seen};
        use crate::workbook::key_bindings;

        fn of(role: Role, name: &str) -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        }

        fn keys(vcx: &mut VisualTestContext, keys: &str) {
            vcx.simulate_keystrokes(keys);
            vcx.run_until_parked();
        }

        /// Typed in a window: the formula beside a table fills its new
        /// column, one changed there changes the column, and Ctrl+Z takes
        /// back the fill, the column and the entry, one at a time.
        #[gpui::test]
        fn a_typed_formula_fills_its_column_and_ctrl_z_goes_back(cx: &mut TestAppContext) {
            cx.update(|cx| cx.bind_keys(key_bindings()));
            let mut book = Book::new();
            let s = book.first_sheet();
            for (at, input) in [("A1", "Count"), ("A2", "3"), ("A3", "5"), ("A4", "1")] {
                book.set_input(s, at.parse().unwrap(), input).unwrap();
            }
            let all = CellRange::new("A1".parse().unwrap(), "A4".parse().unwrap());
            let (table, _) = book.plan_table(s, all, true).unwrap();
            book.add_table(table).unwrap();
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            vcx.run_until_parked();
            let column = |vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    ["B1", "B2", "B3", "B4"].map(|at| {
                        let input = wb.state.input(at.parse().unwrap());
                        input.unwrap_or_default().into_owned()
                    })
                })
            };
            keys(vcx, "right down down");
            vcx.simulate_input("=A3*2");
            keys(vcx, "enter");
            assert_eq!(column(vcx), ["Column1", "=A2*2", "=A3*2", "=A4*2"]);
            vcx.simulate_input("=A4*3");
            keys(vcx, "enter");
            assert_eq!(column(vcx), ["Column1", "=A2*3", "=A3*3", "=A4*3"]);
            for expected in [
                ["Column1", "=A2*2", "=A3*2", "=A4*3"],
                ["Column1", "=A2*2", "=A3*2", "=A4*2"],
                ["Column1", "", "=A3*2", ""],
                ["", "", "=A3*2", ""],
                ["", "", "", ""],
            ] {
                keys(vcx, "ctrl-z");
                assert_eq!(column(vcx), expected);
            }
            // The table's name alone, in another cell.
            keys(vcx, "right right");
            vcx.simulate_input("=ROWS(Table1)");
            keys(vcx, "enter");
            wb.read_with(vcx, |wb, _| {
                assert_eq!(
                    wb.state.display("D3".parse().unwrap()).as_deref(),
                    Some("3")
                );
            });
        }

        #[gpui::test]
        fn the_table_dialogs_are_excels_and_the_styles_a_gallery(cx: &mut TestAppContext) {
            cx.update(|cx| cx.bind_keys(key_bindings()));
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            wb.update(vcx, |wb, cx| {
                wb.apply(cx, |s| {
                    s.type_text("Name");
                    s.commit();
                });
            });
            vcx.dispatch_action(InsertTable);
            vcx.run_until_parked();
            let field = of(Role::TextInput, "Where is the data for your table?");
            assert_eq!(field.shortcut.as_deref(), Some("Alt+W"));
            assert!(field.current);
            assert!(of(Role::TextInput, "What is the name of your table?").disabled);
            let headers = of(Role::CheckBox, "My table has headers");
            assert_eq!(headers.shortcut.as_deref(), Some("Alt+M"));
            // Excel's key ticks or unticks the box; Enter makes the table.
            keys(vcx, "alt-m");
            assert_ne!(
                of(Role::CheckBox, "My table has headers").toggled,
                headers.toggled
            );
            assert!(matches!(
                headers.toggled,
                Some(Toggled::True | Toggled::False)
            ));
            keys(vcx, "alt-w enter");
            assert!(wb.read_with(vcx, |wb, _| wb.state.active_table().is_some()));

            vcx.dispatch_action(ResizeTable);
            vcx.run_until_parked();
            assert_eq!(
                of(Role::TextInput, "Select the new data range for your table")
                    .shortcut
                    .as_deref(),
                Some("Alt+S")
            );
            keys(vcx, "escape");

            // The styles are galleries the arrows go about in; Space
            // chooses the one the keyboard is on.
            vcx.dispatch_action(TableStyles);
            vcx.run_until_parked();
            for group in ["Light", "Medium", "Dark"] {
                of(Role::ListBox, group);
            }
            of(Role::ListBoxOption, "None");
            keys(vcx, "tab right space");
            let style = wb.read_with(vcx, |wb, _| {
                assert!(wb.tables.gallery.is_none());
                wb.state.active_table().and_then(|t| t.style.clone())
            });
            assert!(style.is_some_and(|s| s.name.contains("Light")));
        }
    }
}
