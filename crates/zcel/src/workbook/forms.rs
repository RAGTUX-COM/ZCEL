//! The dialogs of everyday editing (Series and the ones that follow it)
//! share one place in the window: one of them is open at a time, they
//! have one focus handle and one text target, and each draws its own
//! panel from its own file. One can open over another dialog, as Custom
//! Lists does over Options and Sort, and gives that the keyboard back.

use std::cell::Cell;

use gpui::{
    Context, Div, FocusHandle, ScrollHandle, SharedString, Stateful, Window, div, point,
    prelude::*, px,
};
use zcel_core::TextBuffer;

use super::text_input::TextTarget;
use super::{
    Confirm, LINE_H, MoveDown, MoveUp, Workbook, apply_names, arrange, autocorrect, chart_design,
    copy_picture, create_names, custom_lists, custom_views, diagrams, dialog, error_checking,
    excel_keys, forecast_sheet, format_control, function_dialogs, header_picture, move_copy,
    pivot_pages, screenshot, series_dialog, signature_line, special_dialog, spelling, toolpak,
    what_if, working, zoom_dialog,
};

/// The dialog that is open.
pub(super) enum Form {
    Series(series_dialog::SeriesDialog),
    CustomLists(custom_lists::CustomListsDialog),
    Diagram(Box<diagrams::DiagramDialog>),
    AutoCorrect(Box<autocorrect::AutoCorrectDialog>),
    Spelling(Box<spelling::SpellingDialog>),
    CustomDictionary(spelling::CustomDictionaryDialog),
    InsertFunction(function_dialogs::InsertFunctionDialog),
    Arguments(Box<function_dialogs::ArgumentsDialog>),
    Special(special_dialog::SpecialDialog),
    CreateNames(create_names::CreateNamesDialog),
    ApplyNames(apply_names::ApplyNamesDialog),
    PivotPages(pivot_pages::PivotPagesDialog),
    CopyPicture(copy_picture::CopyPictureDialog),
    HeaderPicture(Box<header_picture::HeaderPictureDialog>),
    GoalSeek(what_if::GoalSeekDialog),
    GoalStatus(what_if::GoalStatus),
    DataTable(what_if::DataTableDialog),
    Forecast(Box<forecast_sheet::ForecastForm>),
    Tools(toolpak::ToolList),
    Tool(Box<toolpak::ToolForm>),
    Working(working::Working),
    Evaluate(Box<zcel_core::FormulaSteps>),
    Error(error_checking::ErrorDialog),
    MoveChart(chart_design::MoveChartDialog),
    AddTrendline(chart_design::AddTrendlineDialog),
    Zoom(zoom_dialog::ZoomDialog),
    CustomViews(custom_views::CustomViewsDialog),
    AddView(custom_views::AddViewDialog),
    ArrangeWindows(arrange::ArrangeDialog),
    Control(Box<format_control::FormatControlDialog>),
    PickWindow(arrange::PickWindow),
    Cells(excel_keys::CellsDialog),
    PasteName(excel_keys::PasteNameDialog),
    Signature(Box<signature_line::SignatureDialog>),
    ScreenWindows(screenshot::WindowsDialog),
    ScreenClipping(screenshot::ClippingDialog),
    MoveOrCopy(move_copy::MoveOrCopyDialog),
    FillAcross(crate::state::FillAcross),
}

pub(super) struct FormsUi {
    pub(super) dialog: Option<Form>,
    pub(super) focus: FocusHandle,
    /// What had the keyboard before, when the dialog opened over another.
    under: Option<FocusHandle>,
    /// How far the dialog's text box of several lines is scrolled, and
    /// the line its caret was on when it last moved.
    pub(super) scroll: ScrollHandle,
    caret_line: Cell<usize>,
    /// The category Insert Function was left on.
    pub(super) functions_listed: function_dialogs::Listed,
}

impl FormsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            under: None,
            scroll: ScrollHandle::new(),
            caret_line: Cell::new(0),
            functions_listed: function_dialogs::Listed::default(),
        }
    }

    /// The field typing goes to.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.dialog.as_mut()? {
            Form::Series(d) => d.buffer(),
            Form::HeaderPicture(d) => d.buffer(),
            Form::MoveChart(d) => d.buffer(),
            Form::CustomLists(d) => d.buffer(),
            Form::Diagram(d) => d.buffer(),
            Form::AutoCorrect(d) => d.buffer(),
            Form::Spelling(d) => d.buffer(),
            Form::CustomDictionary(d) => d.buffer(),
            Form::InsertFunction(d) => d.buffer(),
            Form::Arguments(d) => d.buffer(),
            Form::Zoom(d) => d.buffer(),
            Form::AddView(d) => Some(&mut d.name),
            Form::GoalSeek(d) => Some(d.buffer()),
            Form::DataTable(d) => Some(d.buffer()),
            Form::Control(d) => d.buffer(),
            Form::Forecast(d) => Some(d.buffer()),
            Form::Tool(d) => Some(d.buffer()),
            Form::Signature(d) => d.buffer(),
            Form::Special(_)
            | Form::Tools(_)
            | Form::Working(_)
            | Form::CreateNames(_)
            | Form::ApplyNames(_)
            | Form::PivotPages(_)
            | Form::CopyPicture(_)
            | Form::GoalStatus(_)
            | Form::Evaluate(_)
            | Form::Error(_)
            | Form::AddTrendline(_)
            | Form::CustomViews(_)
            | Form::ArrangeWindows(_)
            | Form::PickWindow(_)
            | Form::Cells(_)
            | Form::PasteName(_)
            | Form::ScreenWindows(_)
            | Form::ScreenClipping(_)
            | Form::MoveOrCopy(_)
            | Form::FillAcross(_) => None,
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.dialog.as_ref()? {
            Form::Series(d) => d.buffer_ref(),
            Form::HeaderPicture(d) => d.buffer_ref(),
            Form::MoveChart(d) => d.buffer_ref(),
            Form::CustomLists(d) => d.buffer_ref(),
            Form::Diagram(d) => d.buffer_ref(),
            Form::AutoCorrect(d) => d.buffer_ref(),
            Form::Spelling(d) => d.buffer_ref(),
            Form::CustomDictionary(d) => d.buffer_ref(),
            Form::InsertFunction(d) => d.buffer_ref(),
            Form::Arguments(d) => d.buffer_ref(),
            Form::Zoom(d) => d.buffer_ref(),
            Form::AddView(d) => Some(&d.name),
            Form::GoalSeek(d) => Some(d.buffer_ref()),
            Form::DataTable(d) => Some(d.buffer_ref()),
            Form::Control(d) => d.buffer_ref(),
            Form::Forecast(d) => Some(d.buffer_ref()),
            Form::Tool(d) => Some(d.buffer_ref()),
            Form::Signature(d) => d.buffer_ref(),
            Form::Special(_)
            | Form::Tools(_)
            | Form::Working(_)
            | Form::CreateNames(_)
            | Form::ApplyNames(_)
            | Form::PivotPages(_)
            | Form::CopyPicture(_)
            | Form::GoalStatus(_)
            | Form::Evaluate(_)
            | Form::Error(_)
            | Form::AddTrendline(_)
            | Form::CustomViews(_)
            | Form::ArrangeWindows(_)
            | Form::PickWindow(_)
            | Form::Cells(_)
            | Form::PasteName(_)
            | Form::ScreenWindows(_)
            | Form::ScreenClipping(_)
            | Form::MoveOrCopy(_)
            | Form::FillAcross(_) => None,
        }
    }

    /// Whether the field typing goes to holds several lines.
    pub(super) fn lines_active(&self) -> bool {
        match &self.dialog {
            Some(Form::CustomLists(d)) => d.in_lines(),
            Some(Form::Signature(d)) => d.in_lines(),
            Some(Form::Diagram(d)) => d.in_lines(),
            _ => false,
        }
    }

    /// What Enter puts in that field.
    fn line_break(&self) -> String {
        match &self.dialog {
            Some(Form::Diagram(d)) => d.line_break(),
            _ => "\n".to_owned(),
        }
    }

    /// Scrolls the text box of several lines, `shown` of which fit, to
    /// `line`, when the caret has come to it since the last frame.
    pub(super) fn show_line(&self, line: usize, shown: usize) {
        if self.caret_line.replace(line) == line {
            return;
        }
        let top = (-f32::from(self.scroll.offset().y) / LINE_H).ceil() as usize;
        let first = top.clamp((line + 1).saturating_sub(shown), line);
        if first != top {
            self.scroll
                .set_offset(point(px(0.), px(-(first as f32) * LINE_H)));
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
        self.show_form(form, None, window, cx);
    }

    /// Opens `form` over the dialog that has the keyboard, which has it
    /// back when the form closes.
    pub(super) fn open_form_over(
        &mut self,
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let under = window.focused(cx);
        self.show_form(form, under, window, cx);
    }

    pub(super) fn show_form(
        &mut self,
        form: Form,
        under: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forms.under = under;
        self.replace_form(form, window, cx);
    }

    /// Shows `form` in the place of the one that is open, or was.
    pub(super) fn replace_form(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        self.forms.dialog = Some(form);
        self.dialog_keys.enter_field();
        window.focus(&self.forms.focus, cx);
        cx.notify();
    }

    pub(super) fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forms.dialog = None;
        self.dialog_keys.enter_field();
        let under = self.forms.under.take();
        window.focus(under.as_ref().unwrap_or(&self.focus), cx);
        cx.notify();
    }

    /// The frame of a form: the shared dialog panel with the forms' focus.
    /// In a text box of several lines Enter breaks the line and Up and
    /// Down go from line to line, before the form's own keys.
    pub(super) fn form_panel(
        &self,
        title: impl Into<SharedString>,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        fn in_lines(
            this: &mut Workbook,
            cx: &mut Context<Workbook>,
            f: impl FnOnce(&mut TextBuffer),
        ) {
            if this.forms.lines_active() && !this.dialog_keys.on_control() {
                this.edit_text_of(TextTarget::Form, cx, f);
            } else {
                cx.propagate();
            }
        }
        dialog::panel(title, width, self.bar_height() + 24., window, cx)
            .key_context("FormDialog")
            .track_focus(&self.forms.focus)
            .on_action(cx.listener(|this, _: &Confirm, _, cx| {
                let line = this.forms.line_break();
                in_lines(this, cx, |b| b.insert(&line));
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                in_lines(this, cx, |b| {
                    b.move_line(true, false);
                });
            }))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                in_lines(this, cx, |b| {
                    b.move_line(false, false);
                });
            }))
    }

    pub(super) fn render_form(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let open = self.forms.dialog.as_ref()?;
        let shown = match open {
            Form::Working(working) => working.in_front().unwrap_or(open),
            _ => open,
        };
        let panel = match shown {
            Form::Series(d) => self.series_panel(d, window, cx),
            Form::CustomLists(d) => self.custom_lists_panel(d, window, cx),
            Form::Diagram(d) => self.diagram_panel(d, window, cx),
            Form::AutoCorrect(d) => self.autocorrect_panel(d, window, cx),
            Form::Spelling(d) => self.spelling_panel(d, window, cx),
            Form::CustomDictionary(d) => self.custom_dictionary_panel(d, window, cx),
            Form::InsertFunction(d) => self.insert_function_panel(d, window, cx),
            Form::Arguments(d) => self.arguments_panel(d, window, cx),
            Form::Special(d) => self.special_panel(d, window, cx),
            Form::CreateNames(d) => self.create_names_panel(d, window, cx),
            Form::ApplyNames(d) => self.apply_names_panel(d, window, cx),
            Form::PivotPages(d) => self.pivot_pages_panel(d, window, cx),
            Form::CopyPicture(d) => self.copy_picture_panel(*d, window, cx),
            Form::HeaderPicture(d) => self.header_picture_panel(d, window, cx),
            Form::GoalSeek(d) => self.goal_seek_panel(d, window, cx),
            Form::GoalStatus(d) => self.goal_status_panel(d, window, cx),
            Form::DataTable(d) => self.data_table_panel(d, window, cx),
            Form::Forecast(d) => self.forecast_panel(d, window, cx),
            Form::Tools(d) => self.tool_list_panel(d, window, cx),
            Form::Tool(d) => self.tool_panel(d, window, cx),
            Form::Working(d) => self.working_panel(d, window, cx),
            Form::Evaluate(steps) => self.evaluate_panel(steps, window, cx),
            Form::Error(d) => self.error_panel(d, window, cx),
            Form::MoveChart(d) => self.move_chart_panel(d, window, cx),
            Form::AddTrendline(d) => self.add_trendline_panel(d, window, cx),
            Form::Zoom(d) => self.zoom_panel(d, window, cx),
            Form::CustomViews(d) => self.custom_views_panel(d, window, cx),
            Form::AddView(d) => self.add_view_panel(d, window, cx),
            Form::Control(d) => self.format_control_panel(d, window, cx),
            Form::ArrangeWindows(d) => self.arrange_panel(d, window, cx),
            Form::PickWindow(d) => self.pick_window_panel(d, window, cx),
            Form::Cells(d) => self.cells_panel(*d, window, cx),
            Form::PasteName(d) => self.paste_name_panel(d, window, cx),
            Form::Signature(d) => self.signature_panel(d, window, cx),
            Form::ScreenWindows(d) => self.screen_windows_panel(d, window, cx),
            Form::ScreenClipping(d) => self.screen_clipping_panel(d, window, cx),
            Form::MoveOrCopy(d) => self.move_or_copy_panel(d, window, cx),
            Form::FillAcross(what) => self.fill_across_panel(*what, window, cx),
        };
        let panel = self.text_keys(panel, TextTarget::Form, cx);
        // Function Arguments and the What-If dialogs leave the grid in
        // reach, for the cells pointed at; the rest of the window waits
        // (`press_waits`).
        if self.arguments_open() || self.what_if_takes_cells() || self.tool_takes_cells() {
            return Some(div().child(panel));
        }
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
