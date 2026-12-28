//! The dialogs of the Data tab's tools (Outline, Data Tools, Forecast):
//! one at a time is open, and they share one place in the window: one
//! focus handle, one text target for the field being typed in, one
//! entry in the list of dialogs the grid waits for. Each dialog's own
//! file has its state, what it draws and what it does.

use gpui::accesskit::Role;
use gpui::{
    Context, Div, FocusHandle, ScrollHandle, SharedString, Stateful, Window, div, prelude::*, px,
};
use zcel_core::{CellRange, CellRef, SheetId, TextBuffer};

use super::a11y_shell::Access;
use super::text_input::TextTarget;
use super::{
    Workbook, advanced_filter, consolidate, controls, dialog, duplicates, outline, scenarios,
    slicer_dialogs, solver, sort_warning, subtotal, text_to_columns, timeline_dialogs,
};

/// The key context of every dialog here.
pub(super) const DIALOG_CONTEXT: &str = "DataToolDialog";

/// The dialog that is open.
pub(super) enum DataDialog {
    Group(outline::GroupDialog),
    OutlineSettings(outline::SettingsDialog),
    Subtotal(subtotal::SubtotalForm),
    Duplicates(duplicates::DuplicatesForm),
    TextToColumns(Box<text_to_columns::Wizard>),
    AdvancedFilter(Box<advanced_filter::AdvancedForm>),
    Consolidate(Box<consolidate::ConsolidateForm>),
    Scenarios(Box<scenarios::ScenarioForm>),
    Solver(Box<solver::SolverForm>),
    InsertSlicers(slicer_dialogs::InsertSlicersForm),
    SlicerConnections(slicer_dialogs::ConnectionsForm),
    FilterConnections(slicer_dialogs::FiltersForm),
    SlicerSettings(Box<slicer_dialogs::SettingsForm>),
    SlicerStyles,
    InsertTimelines(timeline_dialogs::InsertTimelinesForm),
    TimelineStyles,
    ChartStyles,
    SmartArt(super::smartart_design::Which),
    SortWarning(sort_warning::SortWarning),
}

pub(super) struct DataUi {
    pub(super) dialog: Option<DataDialog>,
    pub(super) focus: FocusHandle,
    /// What the Subtotal dialog was last confirmed with.
    pub(super) subtotal: Option<subtotal::SubtotalForm>,
    /// The sheet the open dialog was opened on: cells can be pointed at
    /// on another, and closing comes back to this one.
    home: Option<SheetId>,
    /// The cell a range being pointed at starts from.
    pointed: Option<CellRef>,
}

impl DataUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            subtotal: None,
            home: None,
            pointed: None,
        }
    }

    /// Whether the open dialog asks for cells, so the grid stays in reach.
    fn takes_cells(&self) -> bool {
        match &self.dialog {
            Some(DataDialog::TextToColumns(d)) => d.takes_cells(),
            Some(DataDialog::Scenarios(d)) => d.takes_cells(),
            Some(DataDialog::Solver(d)) => d.takes_cells(),
            Some(DataDialog::AdvancedFilter(_) | DataDialog::Consolidate(_)) => true,
            _ => false,
        }
    }

    /// The field being typed in, when the open dialog has one.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.dialog.as_mut()? {
            DataDialog::Group(_)
            | DataDialog::OutlineSettings(_)
            | DataDialog::Subtotal(_)
            | DataDialog::Duplicates(_)
            | DataDialog::InsertSlicers(_)
            | DataDialog::SlicerConnections(_)
            | DataDialog::FilterConnections(_)
            | DataDialog::SlicerStyles
            | DataDialog::InsertTimelines(_)
            | DataDialog::TimelineStyles
            | DataDialog::ChartStyles
            | DataDialog::SmartArt(_)
            | DataDialog::SortWarning(_) => None,
            DataDialog::TextToColumns(d) => Some(d.buffer_mut()),
            DataDialog::AdvancedFilter(d) => Some(d.buffer_mut()),
            DataDialog::Consolidate(d) => Some(d.buffer_mut()),
            DataDialog::Scenarios(d) => d.buffer_mut(),
            DataDialog::Solver(d) => d.buffer_mut(),
            DataDialog::SlicerSettings(d) => Some(d.buffer_mut()),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.dialog.as_ref()? {
            DataDialog::Group(_)
            | DataDialog::OutlineSettings(_)
            | DataDialog::Subtotal(_)
            | DataDialog::Duplicates(_)
            | DataDialog::InsertSlicers(_)
            | DataDialog::SlicerConnections(_)
            | DataDialog::FilterConnections(_)
            | DataDialog::SlicerStyles
            | DataDialog::InsertTimelines(_)
            | DataDialog::TimelineStyles
            | DataDialog::ChartStyles
            | DataDialog::SmartArt(_)
            | DataDialog::SortWarning(_) => None,
            DataDialog::TextToColumns(d) => Some(d.buffer()),
            DataDialog::AdvancedFilter(d) => Some(d.buffer()),
            DataDialog::Consolidate(d) => Some(d.buffer()),
            DataDialog::Scenarios(d) => d.buffer(),
            DataDialog::Solver(d) => d.buffer(),
            DataDialog::SlicerSettings(d) => Some(d.buffer()),
        }
    }
}

impl Workbook {
    pub(super) fn data_tool_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::on_outline_actions(root, cx);
        let root = Self::on_subtotal_actions(root, cx);
        let root = Self::on_duplicates_actions(root, cx);
        let root = Self::on_slicer_actions(root, cx);
        let root = Self::on_timeline_actions(root, cx);
        let root = Self::on_advanced_filter_actions(root, cx);
        let root = Self::on_consolidate_actions(root, cx);
        let root = Self::on_scenario_actions(root, cx);
        let root = Self::on_solver_actions(root, cx);
        Self::on_text_to_columns_actions(root, cx)
    }

    /// Opens `dialog`, unless another dialog is open or the entry being
    /// typed cannot be taken.
    pub(super) fn open_data_dialog(
        &mut self,
        dialog: DataDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        self.data_ui.dialog = Some(dialog);
        self.data_ui.home = Some(self.state.sheet());
        self.data_ui.pointed = None;
        window.focus(&self.data_ui.focus, cx);
        cx.notify();
    }

    pub(super) fn close_data_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        self.data_ui.dialog = None;
        // The ring left on one of its controls is no pane's to follow.
        self.dialog_keys.enter_field();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Shows the sheet the dialog was opened on again, before its work is
    /// done there.
    pub(super) fn data_dialog_home(&mut self, cx: &mut Context<Self>) {
        if let Some(home) = self.data_ui.home
            && home != self.state.sheet()
            && self.state.book.contains_sheet(home)
        {
            self.apply(cx, |s| s.switch_sheet(home));
        }
    }

    /// Whether a press on the grid or a sheet's tab goes to the dialog.
    pub(super) fn data_takes_cells(&self) -> bool {
        self.data_ui.takes_cells()
    }

    /// A press on `cell`, or a drag to it with `extend`, while a dialog
    /// here asks for cells: the reference goes into its current box.
    pub(super) fn point_data_dialog(
        &mut self,
        cell: CellRef,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = self.data_ui.pointed.filter(|_| extend).unwrap_or(cell);
        self.data_ui.pointed = Some(anchor);
        let away = self.data_ui.home != Some(self.state.sheet());
        let text = self.absolute_reference(CellRange::new(anchor, cell), away);
        if let Some(b) = self.data_ui.buffer() {
            *b = TextBuffer::new(text);
        }
        self.dialog_keys.enter_field();
        window.focus(&self.data_ui.focus, cx);
        cx.notify();
    }

    /// `range` of the sheet shown with `$` signs, and with the sheet's
    /// name when `named`.
    pub(super) fn absolute_reference(&self, range: CellRange, named: bool) -> String {
        let cell = |at: CellRef| format!("${}${}", zcel_core::column_name(at.col), at.row + 1);
        let cells = if range.is_single() {
            cell(range.start)
        } else {
            format!("{}:{}", cell(range.start), cell(range.end))
        };
        if named {
            let sheet = self.state.book.sheet_name(self.state.sheet());
            format!("{}!{cells}", zcel_core::formula::quote_sheet_name(sheet))
        } else {
            cells
        }
    }

    /// A press on the tab of `sheet` while a dialog here asks for cells:
    /// the sheet shows, for cells to be pointed at on it.
    pub(super) fn point_data_sheet(
        &mut self,
        sheet: SheetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.data_ui.pointed = None;
        self.apply(cx, |s| s.switch_sheet(sheet));
        window.focus(&self.data_ui.focus, cx);
        cx.notify();
    }

    /// A dialog's panel over the backdrop that keeps the grid waiting,
    /// with the keys text takes. One that asks for cells has no backdrop.
    pub(super) fn data_dialog_layer(&self, panel: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let panel = panel
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.data_ui.focus);
        if self.data_takes_cells() {
            return div().child(self.text_keys(panel, TextTarget::DataTool, cx));
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::modal_backdrop(cx))
            .child(self.text_keys(panel, TextTarget::DataTool, cx))
    }

    pub(super) fn render_data_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        match self.data_ui.dialog.as_ref()? {
            DataDialog::Group(d) => Some(self.render_group_dialog(*d, window, cx)),
            DataDialog::OutlineSettings(d) => Some(self.render_outline_settings(*d, window, cx)),
            DataDialog::Subtotal(d) => Some(self.render_subtotal(d, window, cx)),
            DataDialog::Duplicates(d) => Some(self.render_duplicates(d, window, cx)),
            DataDialog::InsertSlicers(d) => Some(self.render_insert_slicers(d, window, cx)),
            DataDialog::SlicerConnections(d) => Some(self.render_connections(d, window, cx)),
            DataDialog::FilterConnections(d) => Some(self.render_filter_connections(d, window, cx)),
            DataDialog::SlicerSettings(d) => Some(self.render_slicer_settings(d, window, cx)),
            DataDialog::SlicerStyles => Some(self.render_slicer_styles(window, cx)),
            DataDialog::InsertTimelines(d) => Some(self.render_insert_timelines(d, window, cx)),
            DataDialog::TimelineStyles => Some(self.render_timeline_styles(window, cx)),
            DataDialog::ChartStyles => Some(self.render_chart_styles(window, cx)),
            DataDialog::SmartArt(which) => Some(self.render_smartart_gallery(*which, window, cx)),
            DataDialog::SortWarning(d) => Some(self.render_sort_warning(*d, window, cx)),
            DataDialog::Consolidate(d) => Some(self.render_consolidate(d, window, cx)),
            DataDialog::Scenarios(d) => Some(self.render_scenarios(d, window, cx)),
            DataDialog::Solver(d) => Some(self.render_solver(d, window, cx)),
            DataDialog::AdvancedFilter(d) => Some(self.render_advanced_filter(d, window, cx)),
            DataDialog::TextToColumns(d) => Some(self.render_text_to_columns(d, window, cx)),
        }
    }
}

/// A list named `label`, `height` high, of `names` with a checkbox each:
/// a list's columns. `toggle` runs with the place of the one pressed.
#[track_caller]
pub(super) fn tick_list(
    label: &'static str,
    height: f32,
    names: &[SharedString],
    ticked: &[bool],
    scroll: &ScrollHandle,
    cx: &mut Context<Workbook>,
    toggle: impl Fn(&mut Workbook, usize, &mut Window, &mut Context<Workbook>) + Clone + 'static,
) -> Stateful<Div> {
    let rows = dialog::scrolled(scroll, || {
        names
            .iter()
            .zip(ticked)
            .enumerate()
            .map(|(i, (name, ticked))| {
                let toggle = toggle.clone();
                // A heading's own `&` is no access key.
                dialog::plain_checkbox(name.clone(), *ticked, cx, move |this, window, cx| {
                    toggle(this, i, window, cx);
                })
            })
            .collect::<Vec<_>>()
    });
    let list = Access::new(Role::Group, label).apply(div().id(label));
    controls::list_box(list)
        .h(px(height))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .children(rows)
}
