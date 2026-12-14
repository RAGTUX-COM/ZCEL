//! The dialogs of the Data tab's tools (Outline, Data Tools, Forecast):
//! one at a time is open, and they share one place in the window: one
//! focus handle, one text target for the field being typed in, one
//! entry in the list of dialogs the grid waits for. Each dialog's own
//! file has its state, what it draws and what it does.

use gpui::{Context, Div, FocusHandle, Stateful, Window, div, prelude::*};
use zcel_core::TextBuffer;

use super::text_input::TextTarget;
use super::{Workbook, dialog, outline};

/// The key context of every dialog here.
pub(super) const DIALOG_CONTEXT: &str = "DataToolDialog";

/// The dialog that is open.
pub(super) enum DataDialog {
    Group(outline::GroupDialog),
    OutlineSettings(outline::SettingsDialog),
}

pub(super) struct DataUi {
    pub(super) dialog: Option<DataDialog>,
    pub(super) focus: FocusHandle,
}

impl DataUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    /// The field being typed in, when the open dialog has one.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.dialog.as_mut()? {
            DataDialog::Group(_) | DataDialog::OutlineSettings(_) => None,
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.dialog.as_ref()? {
            DataDialog::Group(_) | DataDialog::OutlineSettings(_) => None,
        }
    }
}

impl Workbook {
    pub(super) fn data_tool_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        Self::on_outline_actions(root, cx)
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
        window.focus(&self.data_ui.focus, cx);
        cx.notify();
    }

    pub(super) fn close_data_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A dialog's panel over the backdrop that keeps the grid waiting,
    /// with the keys text takes.
    pub(super) fn data_dialog_layer(&self, panel: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let panel = panel
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.data_ui.focus);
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
        }
    }
}
