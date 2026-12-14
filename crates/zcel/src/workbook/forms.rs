//! The dialogs of everyday editing (Series and the ones that follow it)
//! share one place in the window: one of them is open at a time, they
//! have one focus handle and one text target, and each draws its own
//! panel from its own file.

use gpui::{Context, Div, FocusHandle, Stateful, Window, div, prelude::*};
use zcel_core::TextBuffer;

use super::text_input::TextTarget;
use super::{Workbook, custom_lists, dialog, series_dialog};

/// The dialog that is open.
pub(super) enum Form {
    Series(series_dialog::SeriesDialog),
    CustomLists(custom_lists::CustomListsDialog),
}

pub(super) struct FormsUi {
    pub(super) dialog: Option<Form>,
    pub(super) focus: FocusHandle,
}

impl FormsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    /// The field typing goes to.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.dialog.as_mut()? {
            Form::Series(d) => d.buffer(),
            Form::CustomLists(d) => d.buffer(),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.dialog.as_ref()? {
            Form::Series(d) => d.buffer_ref(),
            Form::CustomLists(d) => d.buffer_ref(),
        }
    }
}

impl Workbook {
    /// Opens `form`, unless another dialog has the window or the entry
    /// in progress cannot be taken.
    pub(super) fn open_form(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        self.forms.dialog = Some(form);
        window.focus(&self.forms.focus, cx);
        cx.notify();
    }

    pub(super) fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forms.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The frame of a form: the shared dialog panel with the forms' focus.
    pub(super) fn form_panel(
        &self,
        title: &'static str,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        dialog::panel(title, width, self.bar_height() + 24., window, cx)
            .key_context("FormDialog")
            .track_focus(&self.forms.focus)
    }

    pub(super) fn render_form(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let panel = match self.forms.dialog.as_ref()? {
            Form::Series(d) => self.series_panel(d, window, cx),
            Form::CustomLists(d) => self.custom_lists_panel(d, window, cx),
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Form, cx)),
        )
    }
}
