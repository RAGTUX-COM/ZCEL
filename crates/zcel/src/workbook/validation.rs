//! Data validation in the window: the Data Validation dialog, the alert
//! for an entry that breaks its rule, the input message and list dropdown
//! of the active cell, and circles around invalid data.

use std::ops::Range;

use gpui::{
    App, Context, Div, FocusHandle, FontWeight, KeyBinding, MenuItem, MouseButton, MouseDownEvent,
    PromptLevel, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, actions,
    div, prelude::*, px, uniform_list,
};
use zcel_core::formula::FormulaLocale;
use zcel_core::validation::entry_from_formula;
use zcel_core::{
    CellRange, CellRef, DataValidation, ErrorStyle, MAX_COLS, SheetId, TextBuffer, ValidationKind,
    ValidationOp,
};

use super::dialog;
use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{
    CONTEXT, Cancel, Confirm, LINE_H, MoveDown, MoveUp, TabNext, TabPrev, Workbook, colors,
};
use crate::state::{AlertChoice, GridState};

actions!(
    zcel,
    [
        ValidateData,
        ClearValidation,
        CircleInvalidData,
        ClearValidationCircles,
        ShowListChoices,
    ]
);

const DIALOG_W: f32 = 520.;
const LABEL_W: f32 = 76.;
const FIELD_H: f32 = 24.;
const DIALOG_CONTEXT: &str = "ValidationDialog";
const LIST_CONTEXT: &str = "ValidationList";
const LIST_ITEM_H: f32 = 22.;
const LIST_H: f32 = 220.;
const LIST_MIN_W: f32 = 160.;
/// Side of the dropdown button beside a list cell.
const ARROW_W: f32 = 16.;
const MESSAGE_W: f32 = 220.;

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    First,
    Second,
    InputTitle,
    InputMessage,
    ErrorTitle,
    ErrorMessage,
}

impl Field {
    const fn index(self) -> usize {
        self as usize
    }
}

/// The Data Validation dialog, open on the selection. Changes stay here
/// until OK sets them.
pub(super) struct Dialog {
    sheet: SheetId,
    selection: CellRange,
    kind: ValidationKind,
    op: ValidationOp,
    texts: [TextBuffer; 6],
    field: Field,
    ignore_blank: bool,
    in_cell_dropdown: bool,
    show_input: bool,
    show_error: bool,
    style: ErrorStyle,
    /// Why OK was refused.
    pub(super) error: Option<String>,
}

impl Dialog {
    fn new(
        v: DataValidation,
        sheet: SheetId,
        selection: CellRange,
        system: zcel_core::DateSystem,
        locale: FormulaLocale,
    ) -> Self {
        // Formulas are shown in the formula language, and the items of a
        // typed list split by its list separator.
        let entry = |formula: &str| {
            shown_entry(locale, v.kind, &entry_from_formula(v.kind, formula, system))
        };
        let texts = [
            TextBuffer::new(entry(&v.formula1)),
            TextBuffer::new(entry(&v.formula2)),
            TextBuffer::new(v.input_title),
            TextBuffer::new(v.input_message),
            TextBuffer::new(v.error_title),
            TextBuffer::new(v.error_message),
        ];
        let mut dialog = Self {
            sheet,
            selection,
            kind: v.kind,
            op: v.op,
            texts,
            field: Field::First,
            ignore_blank: v.ignore_blank,
            in_cell_dropdown: v.in_cell_dropdown,
            show_input: v.show_input,
            show_error: v.show_error,
            style: v.error_style,
            error: None,
        };
        dialog.field = dialog.fields()[0];
        dialog
    }

    fn text(&self, field: Field) -> &str {
        self.texts[field.index()].text()
    }

    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        &mut self.texts[self.field.index()]
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        &self.texts[self.field.index()]
    }

    /// The fields shown for the rule's kind and operator, in order.
    fn fields(&self) -> Vec<Field> {
        let mut out = Vec::with_capacity(6);
        if self.kind.uses_operator()
            || matches!(self.kind, ValidationKind::List | ValidationKind::Custom)
        {
            out.push(Field::First);
        }
        if self.kind.uses_operator() && self.op.is_range() {
            out.push(Field::Second);
        }
        out.extend([
            Field::InputTitle,
            Field::InputMessage,
            Field::ErrorTitle,
            Field::ErrorMessage,
        ]);
        out
    }

    /// A field's label, and its name in error messages.
    fn label(&self, field: Field) -> (&'static str, &'static str) {
        match field {
            Field::First => match (self.kind, self.op) {
                (ValidationKind::List, _) => ("Source", "source"),
                (ValidationKind::Custom, _) => ("Formula", "formula"),
                (_, ValidationOp::Between | ValidationOp::NotBetween) => ("Minimum", "minimum"),
                (_, ValidationOp::Equal | ValidationOp::NotEqual) => ("Value", "value"),
                (_, ValidationOp::Greater | ValidationOp::GreaterOrEqual) => ("Minimum", "minimum"),
                (_, ValidationOp::Less | ValidationOp::LessOrEqual) => ("Maximum", "maximum"),
            },
            Field::Second => ("Maximum", "maximum"),
            Field::InputTitle | Field::ErrorTitle => ("Title", "title"),
            Field::InputMessage | Field::ErrorMessage => ("Message", "message"),
        }
    }

    /// Moves to the next (or previous) field, wrapping around.
    fn step_field(&mut self, forward: bool) {
        let fields = self.fields();
        let here = fields.iter().position(|f| *f == self.field).unwrap_or(0);
        let n = fields.len();
        self.field = fields[if forward {
            (here + 1) % n
        } else {
            (here + n - 1) % n
        }];
    }

    fn set_kind(&mut self, kind: ValidationKind) {
        self.kind = kind;
        self.error = None;
        if !self.fields().contains(&self.field) {
            self.field = self.fields()[0];
        }
    }

    fn set_op(&mut self, op: ValidationOp) {
        self.op = op;
        self.error = None;
        if !self.fields().contains(&self.field) {
            self.field = Field::First;
        }
    }

    /// The rule the dialog describes, or why it is not one.
    fn validation(&self, state: &GridState) -> Result<DataValidation, String> {
        let shown = self.fields();
        let formula = |field: Field| -> Result<String, String> {
            if !shown.contains(&field) {
                return Ok(String::new());
            }
            // A formula typed in the formula language is kept invariant.
            let text = taken_entry(state.formula_locale(), self.kind, self.text(field).trim());
            state.validation_formula(self.kind, &text, self.label(field).1)
        };
        Ok(DataValidation {
            kind: self.kind,
            op: if self.kind.uses_operator() {
                self.op
            } else {
                ValidationOp::Between
            },
            formula1: formula(Field::First)?,
            formula2: formula(Field::Second)?,
            ignore_blank: self.ignore_blank,
            in_cell_dropdown: self.in_cell_dropdown,
            show_input: self.show_input,
            input_title: self.text(Field::InputTitle).to_owned(),
            input_message: self.text(Field::InputMessage).to_owned(),
            show_error: self.show_error,
            error_style: self.style,
            error_title: self.text(Field::ErrorTitle).to_owned(),
            error_message: self.text(Field::ErrorMessage).to_owned(),
        })
    }
}

/// What a dialog field shows for `entry` (from [`entry_from_formula`])
/// in `locale`: a formula as that language writes it, and a typed list's
/// items split by its list separator, `a;b;c`, as Excel shows them there.
fn shown_entry(locale: FormulaLocale, kind: ValidationKind, entry: &str) -> String {
    if kind == ValidationKind::List && !entry.starts_with('=') {
        return locale.localize_list(entry).into_owned();
    }
    locale.localize_input(entry).into_owned()
}

/// What was typed in a dialog field, `typed` in `locale`, as
/// [`zcel_core::validation::formula_from_entry`] takes it: formulas and lists in the invariant
/// form.
fn taken_entry(locale: FormulaLocale, kind: ValidationKind, typed: &str) -> String {
    if kind == ValidationKind::List && !typed.starts_with('=') {
        return locale.delocalize_list(typed).into_owned();
    }
    locale.delocalize_input(typed).into_owned()
}

/// The open dropdown of a list cell.
pub(super) struct ListMenu {
    sheet: SheetId,
    at: CellRef,
    items: Vec<String>,
    highlighted: usize,
    scroll: UniformListScrollHandle,
}

/// The window's validation popups.
pub(super) struct ValidationUi {
    pub(super) dialog: Option<Dialog>,
    pub(super) dialog_focus: FocusHandle,
    list: Option<ListMenu>,
    list_focus: FocusHandle,
    /// An alert is on screen.
    prompting: bool,
}

impl ValidationUi {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            dialog: None,
            dialog_focus: cx.focus_handle(),
            list: None,
            list_focus: cx.focus_handle(),
            prompting: false,
        }
    }

    /// Whether a popup is open that the grid must not act behind.
    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some()
    }
}

/// Handles the validation commands on the workbook's root element.
pub(super) fn on_actions(root: Div, cx: &mut Context<Workbook>) -> Div {
    root.on_action(
        cx.listener(|this, _: &ValidateData, window, cx| this.open_validation(window, cx)),
    )
    .on_action(cx.listener(|this, _: &ClearValidation, _, cx| {
        this.update(cx, GridState::clear_validation);
    }))
    .on_action(cx.listener(|this, _: &CircleInvalidData, _, cx| {
        this.update(cx, |s| s.show_circles(true));
    }))
    .on_action(cx.listener(|this, _: &ClearValidationCircles, _, cx| {
        this.update(cx, |s| s.show_circles(false));
    }))
    .on_action(cx.listener(|this, _: &ShowListChoices, window, cx| {
        // Alt+Down: a list cell's choices, or a filter heading's menu.
        if this.state.has_list_dropdown() || !this.open_filter_menu_at_active(window, cx) {
            this.open_validation_list(window, cx);
        }
    }))
}

/// Alt+Down opens a list cell's dropdown, as in other spreadsheets.
pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("alt-down", ShowListChoices, Some(CONTEXT))]
}

/// The validation part of the Data menu.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Data Validation…", ValidateData),
        MenuItem::action("Clear Validation", ClearValidation),
        MenuItem::action("Circle Invalid Data", CircleInvalidData),
        MenuItem::action("Clear Validation Circles", ClearValidationCircles),
    ]
}

impl Workbook {
    // ---- The dialog ----------------------------------------------------------

    /// Data > Data Validation: opens the dialog on the selection, showing
    /// the active cell's rule.
    fn open_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let v = self
            .state
            .active_validation()
            .unwrap_or_else(|| DataValidation::new(ValidationKind::Any));
        self.validation.list = None;
        self.validation.dialog = Some(Dialog::new(
            v,
            self.state.sheet(),
            self.state.selection(),
            self.state.book.date_system(),
            self.state.formula_locale(),
        ));
        window.focus(&self.validation.dialog_focus, cx);
        cx.notify();
    }

    fn close_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.validation.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn edit_validation_dialog(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Dialog)) {
        if let Some(dialog) = &mut self.validation.dialog {
            f(dialog);
            cx.notify();
        }
    }

    /// OK: sets the dialog's rule on the selection, or shows why it cannot.
    fn apply_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.validation.dialog else {
            return;
        };
        let v = match dialog.validation(&self.state) {
            Ok(v) => v,
            Err(e) => {
                dialog.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.close_validation(window, cx);
        let mut result = Ok(());
        self.update(cx, |s| result = s.set_validation(v));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
    }

    /// The dialog, over a backdrop that keeps clicks off the grid.
    fn render_validation_dialog(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let still_open = self.validation.dialog.as_ref().is_some_and(|d| {
            d.sheet == self.state.sheet() && d.selection == self.state.selection()
        });
        if !still_open {
            self.validation.dialog = None;
            return None;
        }
        let dialog = self.validation.dialog.as_ref()?;
        let focused = self.validation.dialog_focus.is_focused(window);
        let kind = dialog.kind;

        let section = |title: &'static str| {
            div()
                .mt_2()
                .pb_1()
                .border_b_1()
                .border_color(colors::header_border())
                .font_weight(FontWeight::BOLD)
                .child(title)
        };
        let kinds = ValidationKind::ALL
            .map(|k| Self::dv_choice(k.label(), k == kind, cx, move |d| d.set_kind(k)));
        let mut body = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(section("Settings"))
            .child(Self::dv_row("Allow").child(div().flex().flex_wrap().gap_1().children(kinds)));
        if kind.uses_operator() {
            let ops = ValidationOp::ALL
                .map(|op| Self::dv_choice(op.label(), op == dialog.op, cx, move |d| d.set_op(op)));
            body = body
                .child(Self::dv_row("Data").child(div().flex().flex_wrap().gap_1().children(ops)));
        }
        for field in [Field::First, Field::Second] {
            if dialog.fields().contains(&field) {
                body = body.child(self.dv_field_row(dialog, field, focused, window, cx));
            }
        }
        let mut checks = div().flex().gap_3().child(Self::dv_checkbox(
            "Ignore blank",
            dialog.ignore_blank,
            cx,
            |d| d.ignore_blank ^= true,
        ));
        if kind == ValidationKind::List {
            checks = checks.child(Self::dv_checkbox(
                "In-cell dropdown",
                dialog.in_cell_dropdown,
                cx,
                |d| d.in_cell_dropdown ^= true,
            ));
        }
        body = body
            .child(Self::dv_row("").child(checks))
            .child(section("Input message"))
            .child(Self::dv_row("").child(Self::dv_checkbox(
                "Show input message when the cell is selected",
                dialog.show_input,
                cx,
                |d| d.show_input ^= true,
            )))
            .child(self.dv_field_row(dialog, Field::InputTitle, focused, window, cx))
            .child(self.dv_field_row(dialog, Field::InputMessage, focused, window, cx))
            .child(section("Error alert"))
            .child(Self::dv_row("").child(Self::dv_checkbox(
                "Show an alert after invalid data is entered",
                dialog.show_error,
                cx,
                |d| d.show_error ^= true,
            )));
        let styles = ErrorStyle::ALL
            .map(|s| Self::dv_choice(s.label(), s == dialog.style, cx, move |d| d.style = s));
        body = body
            .child(Self::dv_row("Style").child(div().flex().gap_1().children(styles)))
            .child(self.dv_field_row(dialog, Field::ErrorTitle, focused, window, cx))
            .child(self.dv_field_row(dialog, Field::ErrorMessage, focused, window, cx))
            .children(dialog.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::error())
                    .child(SharedString::from(e))
            }));

        let sheet = self.state.sheet();
        let selection = self.state.selection();
        let system = self.state.book.date_system();
        let locale = self.state.formula_locale();
        let buttons = div()
            .mt_3()
            .flex()
            .justify_between()
            .child(Self::dv_button("Clear All", cx, move |this, _, cx| {
                this.edit_validation_dialog(cx, |d| {
                    *d = Dialog::new(
                        DataValidation::new(ValidationKind::Any),
                        sheet,
                        selection,
                        system,
                        locale,
                    );
                });
            }))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Self::dv_button("Cancel", cx, Self::close_validation))
                    .child(Self::dv_button("OK", cx, Self::apply_validation)),
            );

        let panel = self.text_keys(
            dialog::panel("Data Validation", DIALOG_W, self.bar_height() + 24., window)
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.validation.dialog_focus)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .child("Data Validation"),
                )
                .child(body)
                .child(buttons)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.validation.dialog_focus, cx);
                        cx.notify();
                    }),
                )
                .on_action(cx.listener(|this, _: &TabNext, _, cx| {
                    this.edit_validation_dialog(cx, |d| d.step_field(true))
                }))
                .on_action(cx.listener(|this, _: &TabPrev, _, cx| {
                    this.edit_validation_dialog(cx, |d| d.step_field(false))
                }))
                .on_action(
                    cx.listener(|this, _: &Confirm, window, cx| this.apply_validation(window, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_validation(window, cx)),
                ),
            TextTarget::Validation,
            cx,
        );
        Some(Self::dv_backdrop(cx, |_, _, _| {}).child(panel))
    }

    fn dv_backdrop(
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        dialog::backdrop(cx, on_click)
    }

    fn dv_row(label: &'static str) -> Div {
        div().min_h(px(FIELD_H)).flex().items_center().child(
            div()
                .w(px(LABEL_W))
                .flex_none()
                .text_color(colors::muted())
                .child(label),
        )
    }

    fn dv_field_row(
        &self,
        dialog: &Dialog,
        field: Field,
        focused: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = focused && dialog.field == field;
        let buffer = &dialog.texts[field.index()];
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Validation), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };
        let input = div()
            .flex_1()
            .h(px(FIELD_H - 4.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .border_1()
            .border_color(if active {
                colors::accent()
            } else {
                colors::header_border()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.validation.dialog_focus, cx);
                    let same = this
                        .validation
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.field == field);
                    if same {
                        this.text_mouse_down(
                            Surface::Field(TextTarget::Validation),
                            event,
                            window,
                            cx,
                        );
                    } else {
                        this.edit_validation_dialog(cx, |d| d.field = field);
                    }
                }),
            );
        let label = dialog.label(field).0;
        // The input and error messages' rows share their labels.
        let name = match field {
            Field::InputTitle => "Input title",
            Field::InputMessage => "Input message",
            Field::ErrorTitle => "Error title",
            Field::ErrorMessage => "Error message",
            _ => label,
        };
        let input = dialog::field(input, name, buffer.text(), false, active);
        Self::dv_row(label).child(input)
    }

    /// One of a set of options, highlighted when chosen.
    #[track_caller]
    fn dv_choice(
        label: &'static str,
        chosen: bool,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Dialog) + 'static,
    ) -> Stateful<Div> {
        dialog::choice(label, chosen, cx, move |this, _, cx| {
            this.edit_validation_dialog(cx, &pick);
        })
    }

    #[track_caller]
    fn dv_checkbox(
        label: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut Dialog) + 'static,
    ) -> Stateful<Div> {
        dialog::checkbox(label, checked, cx, move |this, _, cx| {
            this.edit_validation_dialog(cx, &toggle);
        })
    }

    #[track_caller]
    fn dv_button(
        label: &'static str,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        dialog::button(label, cx, press)
    }

    // ---- The alert -----------------------------------------------------------

    /// Shows the alert for an entry that broke its rule, once, and acts on
    /// the button pressed.
    fn prompt_validation_alert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(alert) = self.state.validation_alert() else {
            return;
        };
        if self.validation.prompting {
            return;
        }
        self.validation.prompting = true;
        let level = match alert.style {
            ErrorStyle::Stop => PromptLevel::Critical,
            ErrorStyle::Warning => PromptLevel::Warning,
            ErrorStyle::Information => PromptLevel::Info,
        };
        let (headline, detail) = alert.text();
        let buttons = alert.buttons();
        cx.defer_in(window, move |_, window, cx| {
            let labels: Vec<&str> = buttons.iter().map(|(label, _)| *label).collect();
            let answer = window.prompt(level, &headline, detail.as_deref(), &labels, cx);
            cx.spawn_in(window, async move |this, cx| {
                let choice = match answer.await {
                    Ok(i) => buttons.get(i).map_or(AlertChoice::Cancel, |(_, c)| *c),
                    Err(_) => AlertChoice::Cancel,
                };
                let _ = this.update(cx, |wb, cx| {
                    wb.validation.prompting = false;
                    wb.update(cx, |s| s.resolve_alert(choice));
                });
            })
            .detach();
        });
    }

    // ---- The list dropdown ---------------------------------------------------

    /// Opens the active cell's list of values (its dropdown button, or
    /// Alt+Down).
    fn open_validation_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.validation.list.is_some() {
            self.close_validation_list(window, cx);
            return;
        }
        if !self.state.has_list_dropdown() || !self.state.commit() {
            cx.notify();
            return;
        }
        let at = self.state.active();
        let items = self.state.list_choices();
        let current = self.state.display(at).unwrap_or_default();
        let highlighted = items.iter().position(|i| *i == current).unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(highlighted, ScrollStrategy::Center);
        self.validation.list = Some(ListMenu {
            sheet: self.state.sheet(),
            at,
            items,
            highlighted,
            scroll,
        });
        window.focus(&self.validation.list_focus, cx);
        cx.notify();
    }

    fn close_validation_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.validation.list = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn pick_validation_item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.validation.list.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        if let Some(item) = menu.items.get(i) {
            self.update(cx, |s| s.pick_choice(item));
        }
    }

    fn move_validation_highlight(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.validation.list {
            let last = menu.items.len().saturating_sub(1) as isize;
            menu.highlighted = (menu.highlighted as isize + delta).clamp(0, last) as usize;
            menu.scroll
                .scroll_to_item(menu.highlighted, ScrollStrategy::Top);
            cx.notify();
        }
    }

    fn render_validation_list(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let still_open = self.validation.list.as_ref().is_some_and(|m| {
            m.sheet == self.state.sheet()
                && m.at == self.state.active()
                && self.state.editor().is_none()
        });
        if !still_open {
            self.validation.list = None;
            return None;
        }
        let menu = self.validation.list.as_ref()?;
        let at = menu.at;
        let left = self.state.header_width() + self.col_x(at.col);
        let top = self.bar_height()
            + self.find.height()
            + self.conditional.height()
            + self.state.header_height()
            + self.row_y(at.row + 1);
        let width = self.state.col_width(at.col).max(LIST_MIN_W);
        let list = uniform_list(
            "validation-list",
            menu.items.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                let Some(menu) = &this.validation.list else {
                    return Vec::new();
                };
                range
                    .map(|i| {
                        // An option of the list; the highlighted one has
                        // the focus while the list has the keyboard.
                        super::a11y_shell::Access::new(
                            gpui::accesskit::Role::ListBoxOption,
                            menu.items[i].clone(),
                        )
                        .selected(i == menu.highlighted)
                        .current(i == menu.highlighted)
                        .apply(div().id(i))
                        .h(px(LIST_ITEM_H))
                        .px_2()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .cursor_pointer()
                        .when(i == menu.highlighted, |d| d.bg(colors::header_active_bg()))
                        .hover(|d| d.bg(colors::header_active_bg()))
                        .child(SharedString::from(menu.items[i].clone()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.pick_validation_item(i, window, cx);
                            }),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&menu.scroll)
        .h(px(LIST_H.min(LIST_ITEM_H * menu.items.len().max(1) as f32)));
        let empty = menu.items.is_empty().then(|| {
            div()
                .px_2()
                .text_color(colors::muted())
                .child("(No values)")
        });
        let panel =
            super::a11y_shell::Access::new(gpui::accesskit::Role::ListBox, "Allowed Values")
                .apply(div().id("validation-list-box"))
                .key_context(LIST_CONTEXT)
                .track_focus(&self.validation.list_focus)
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .py_1()
                .flex()
                .flex_col()
                .bg(colors::surface())
                .border_1()
                .border_color(colors::header_border())
                .rounded_md()
                .shadow_lg()
                .occlude()
                .children(empty)
                .child(list)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                )
                .on_action(
                    cx.listener(|this, _: &MoveUp, _, cx| this.move_validation_highlight(-1, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &MoveDown, _, cx| this.move_validation_highlight(1, cx)),
                )
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    let i = this.validation.list.as_ref().map_or(0, |m| m.highlighted);
                    this.pick_validation_item(i, window, cx);
                }))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_validation_list(window, cx)
                }))
                .on_action(cx.listener(|this, _: &ShowListChoices, window, cx| {
                    this.close_validation_list(window, cx)
                }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(Self::dv_backdrop(cx, Self::close_validation_list))
                .child(panel),
        )
    }

    /// The dialog and the list dropdown, drawn over the whole window; also
    /// raises a pending alert.
    pub(super) fn render_validation_popups(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        self.prompt_validation_alert(window, cx);
        let list = self.render_validation_list(cx);
        let dialog = self.render_validation_dialog(window, cx);
        list.into_iter().chain(dialog).collect()
    }

    // ---- Marks on the grid ---------------------------------------------------

    /// Whether `cell` is drawn where it is, not scrolled under frozen rows
    /// or columns or hidden.
    pub(super) fn cell_on_screen(&self, cell: CellRef) -> bool {
        let (origin, frozen) = (self.state.origin(), self.state.frozen());
        let under = (cell.row >= frozen.rows && cell.row < origin.row)
            || (cell.col >= frozen.cols && cell.col < origin.col);
        !under && !self.state.is_row_hidden(cell.row) && !self.state.is_col_hidden(cell.col)
    }

    /// Circles around invalid data, the active cell's dropdown button and
    /// its input message, positioned in the cell area.
    pub(super) fn validation_marks(&self, (w, h): (f32, f32), cx: &mut Context<Self>) -> Vec<Div> {
        let mut out = Vec::new();
        if self.state.circles_shown() {
            let origin = self.state.origin();
            let last_row = self
                .state
                .rows_on_screen(h)
                .last()
                .copied()
                .unwrap_or(origin.row);
            let shown = CellRange::new(
                CellRef::new(0, 0),
                CellRef::new(
                    last_row,
                    (origin.col + self.state.visible_cols() + 1).min(MAX_COLS - 1),
                ),
            );
            for cell in self.state.circled_cells(shown) {
                if !self.cell_on_screen(cell) {
                    continue;
                }
                let (x, y) = (self.col_x(cell.col), self.row_y(cell.row));
                if x > w || y > h {
                    continue;
                }
                out.push(
                    div()
                        .absolute()
                        .left(px(x - 3.))
                        .top(px(y - 2.))
                        .w(px(self.state.col_width(cell.col) + 6.))
                        .h(px(self.state.row_height(cell.row) + 4.))
                        .rounded_full()
                        .border_2()
                        .border_color(colors::error()),
                );
            }
        }

        let active = self.state.active();
        if !self.cell_on_screen(active) || self.state.editor().is_some() {
            return out;
        }
        let (x, y) = (self.col_x(active.col), self.row_y(active.row));
        let right = x + self.state.col_width(active.col);
        let row_h = self.state.row_height(active.row);
        if self.state.has_list_dropdown() {
            out.push(
                div()
                    .absolute()
                    .left(px(right + 1.))
                    .top(px(y + (row_h - ARROW_W) / 2.))
                    .size(px(ARROW_W))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .border_1()
                    .border_color(colors::header_border())
                    .bg(colors::header_bg())
                    .text_xs()
                    .text_color(colors::muted())
                    .cursor_pointer()
                    .child("\u{25be}")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_validation_list(window, cx);
                        }),
                    ),
            );
        }
        if self.validation.list.is_none()
            && let Some((title, message)) = self.state.input_message()
        {
            out.push(
                div()
                    .absolute()
                    .left(px(x + 8.))
                    .top(px(y + row_h + 4.))
                    .max_w(px(MESSAGE_W))
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .bg(colors::tooltip_bg())
                    .border_1()
                    .border_color(colors::header_border())
                    .shadow_md()
                    .text_xs()
                    .children((!title.is_empty()).then(|| {
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(SharedString::from(title.to_owned()))
                    }))
                    .children(
                        (!message.is_empty())
                            .then(|| div().child(SharedString::from(message.to_owned()))),
                    ),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;

    #[test]
    fn custom_formulas_are_shown_and_typed_in_the_formula_language() {
        let mut state = GridState::new(Book::new());
        state.set_formula_locale(FormulaLocale::DeDe);
        let mut v = DataValidation::new(ValidationKind::Custom);
        v.formula1 = "AND(ISNUMBER(A1),A1>0.5)".into();
        let system = state.book.date_system();
        let locale = state.formula_locale();
        let mut dialog = Dialog::new(v, state.sheet(), state.selection(), system, locale);
        assert_eq!(dialog.text(Field::First), "=UND(ISTZAHL(A1);A1>0,5)");
        dialog.texts[Field::First.index()] = TextBuffer::new("=ODER(A1>1,5;A1<0)".to_owned());
        let v = dialog.validation(&state).unwrap();
        assert_eq!(v.formula1, "OR(A1>1.5,A1<0)");
    }

    #[test]
    fn list_items_are_split_by_the_formula_languages_list_separator() {
        let mut state = GridState::new(Book::new());
        state.set_formula_locale(FormulaLocale::SvSe);
        let open = |state: &GridState, v: DataValidation| {
            let system = state.book.date_system();
            Dialog::new(
                v,
                state.sheet(),
                state.selection(),
                system,
                state.formula_locale(),
            )
        };
        let mut dialog = open(&state, DataValidation::list(&["Ja", "Nej", "Kanske"]));
        assert_eq!(dialog.text(Field::First), "Ja;Nej;Kanske");
        dialog.texts[Field::First.index()] = TextBuffer::new("Röd; Grön;Blå".to_owned());
        let v = dialog.validation(&state).unwrap();
        assert_eq!(v.formula1, "\"Röd, Grön,Blå\"");
        // A source given as a formula is translated as one.
        dialog.texts[Field::First.index()] = TextBuffer::new("=FÖRSKJUTNING(A1;0;0;3)".to_owned());
        let v = dialog.validation(&state).unwrap();
        assert_eq!(v.formula1, "OFFSET(A1,0,0,3)");
        assert_eq!(
            open(&state, v).text(Field::First),
            "=FÖRSKJUTNING(A1;0;0;3)"
        );
        // In English the list keeps its commas.
        state.set_formula_locale(FormulaLocale::EnUs);
        let dialog = open(&state, DataValidation::list(&["a", "b"]));
        assert_eq!(dialog.text(Field::First), "a,b");
    }
}
