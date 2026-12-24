//! The Row Height and Column Width dialogs (Format > Row > Height…,
//! Format > Column > Width…): one number, in points or in characters of
//! the default font, filled in when every selected line has the same
//! size, as in Excel. The grid does the work (`state/sizes.rs`).

use gpui::{Context, Div, FocusHandle, Window, actions, div, prelude::*, px};
use zcel_core::{Axis, TextBuffer};

use super::dialog_field::error_line;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};
use crate::state::format_size;

actions!(
    zcel,
    [RowHeightDialog, ColumnWidthDialog, DefaultWidthDialog]
);

/// Excel's dialog is 200 wide with its frame, its field 73.
const DIALOG_W: f32 = 200.;
const FIELD_W: f32 = 73.;
/// Standard Width's, whose label is longer.
const STANDARD_W: f32 = 250.;
const DIALOG_CONTEXT: &str = "SizeDialog";

pub(super) struct SizeDialog {
    axis: Axis,
    /// The width of the columns nobody sized (Default Width), not the
    /// selected columns'.
    standard: bool,
    text: TextBuffer,
    error: Option<String>,
}

pub(super) struct SizeUi {
    pub(super) dialog: Option<SizeDialog>,
    pub(super) focus: FocusHandle,
}

impl SizeUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.text)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.text)
    }
}

impl Workbook {
    pub(super) fn size_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &RowHeightDialog, window, cx| {
            this.open_size_dialog(Axis::Rows, false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ColumnWidthDialog, window, cx| {
            this.open_size_dialog(Axis::Cols, false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &DefaultWidthDialog, window, cx| {
            this.open_size_dialog(Axis::Cols, true, window, cx);
        }))
    }

    fn open_size_dialog(
        &mut self,
        axis: Axis,
        standard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let size = match axis {
            _ if standard => Some(self.state.default_col_chars()),
            Axis::Rows => self.state.selection_row_points(),
            Axis::Cols => self.state.selection_col_chars(),
        };
        let mut text = TextBuffer::new(size.map(format_size).unwrap_or_default());
        text.select_all();
        self.size_ui.dialog = Some(SizeDialog {
            axis,
            standard,
            text,
            error: None,
        });
        window.focus(&self.size_ui.focus, cx);
        cx.notify();
    }

    fn close_size_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.size_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_size_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.size_ui.dialog.as_ref() else {
            return;
        };
        let (axis, standard, text) = (d.axis, d.standard, d.text.text().to_owned());
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match axis {
                _ if standard => crate::state::parse_size(&text, Axis::Cols)
                    .and_then(|chars| s.set_default_col_chars(chars)),
                Axis::Rows => s.set_row_height_text(&text),
                Axis::Cols => s.set_col_width_text(&text),
            }
        });
        match result {
            Ok(()) => self.close_size_dialog(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.size_ui.dialog {
                    d.error = Some(e.to_string());
                    d.text.select_all();
                }
                cx.notify();
            }
        }
    }

    pub(super) fn render_size_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.size_ui.dialog.as_ref()?;
        let (title, label, name) = match d.axis {
            _ if d.standard => (
                "Standard Width",
                "&Standard column width",
                "Standard column width",
            ),
            Axis::Rows => ("Row Height", "&Row height", "Row height"),
            Axis::Cols => ("Column Width", "&Column width", "Column width"),
        };
        // Excel's: the label at the left, a field 73 wide at the right
        // of the same row, and the two buttons under them.
        let label = dialog::label(label);
        let field = self
            .dialog_field(
                TextTarget::Size,
                name,
                d.text.text(),
                true,
                false,
                window,
                cx,
                |_, _, _| {},
            )
            .w(px(FIELD_W));
        let width = if d.standard { STANDARD_W } else { DIALOG_W };
        let panel = dialog::panel(title, width, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.size_ui.focus)
            .child(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label)
                    .child(field),
            )
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_size_dialog),
                dialog::button("Cancel", cx, Self::close_size_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_size_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_size_dialog(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Size, cx)),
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

    #[gpui::test]
    fn the_field_is_named_and_keyed_as_excels(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(ColumnWidthDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Column Width")
        );
        let field = frame
            .iter()
            .find(|a| a.role == Role::TextInput && a.label == "Column width")
            .unwrap();
        assert_eq!(field.shortcut.as_deref(), Some("Alt+C"));
        assert!(field.current);
        // What is typed takes the selected width's place, and Enter sets it.
        vcx.simulate_input("12");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let (before, after) = wb.update(vcx, |wb, cx| {
            assert!(wb.size_ui.dialog.is_none());
            let after = wb.state.col_width(0);
            wb.apply(cx, |s| {
                s.undo();
            });
            (wb.state.col_width(0), after)
        });
        assert_ne!(before, after);
    }
}
