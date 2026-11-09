//! Data validation in the window: the Data Validation dialog, the alert
//! for an entry that breaks its rule, the input message and list dropdown
//! of the active cell, and circles around invalid data.

use std::ops::Range;

use gpui::{
    App, Context, Div, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, MenuItem, MouseButton,
    MouseDownEvent, PromptLevel, ScrollStrategy, SharedString, UniformListScrollHandle, Window,
    actions, div, prelude::*, px, rgb, uniform_list,
};
use zcel_core::validation::entry_from_formula;
use zcel_core::{
    CellRange, CellRef, DataValidation, ErrorStyle, MAX_COLS, SheetId, TextBuffer, ValidationKind,
    ValidationOp,
};

use super::document::Notice;
use super::{
    BAR_H, Backspace, CONTEXT, Cancel, Confirm, Copy, Cut, Delete, End, HEADER_H, HEADER_W, Home,
    JumpLeft, JumpRight, MoveDown, MoveLeft, MoveRight, MoveUp, Paste, SelectAll, TabNext, TabPrev,
    Workbook, colors, with_caret,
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
    error: Option<String>,
}

impl Dialog {
    fn new(
        v: DataValidation,
        sheet: SheetId,
        selection: CellRange,
        system: zcel_core::DateSystem,
    ) -> Self {
        let texts = [
            TextBuffer::new(entry_from_formula(v.kind, &v.formula1, system)),
            TextBuffer::new(entry_from_formula(v.kind, &v.formula2, system)),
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

    fn buffer(&mut self) -> &mut TextBuffer {
        &mut self.texts[self.field.index()]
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
            state.validation_formula(self.kind, self.text(field), self.label(field).1)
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
    dialog: Option<Dialog>,
    dialog_focus: FocusHandle,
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
    .on_action(
        cx.listener(|this, _: &ShowListChoices, window, cx| this.open_validation_list(window, cx)),
    )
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
        ));
        window.focus(&self.validation.dialog_focus);
        cx.notify();
    }

    fn close_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.validation.dialog = None;
        window.focus(&self.focus);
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

    fn validation_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.platform {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        cx.stop_propagation();
        self.edit_validation_dialog(cx, |d| {
            d.buffer().insert(text);
            d.error = None;
        });
    }

    fn validation_field_edit<A: gpui::Action>(
        f: fn(&mut TextBuffer),
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, _, cx| this.edit_validation_dialog(cx, |d| f(d.buffer())))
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
                body = body.child(self.dv_field_row(dialog, field, focused, cx));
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
            .child(self.dv_field_row(dialog, Field::InputTitle, focused, cx))
            .child(self.dv_field_row(dialog, Field::InputMessage, focused, cx))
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
            .child(self.dv_field_row(dialog, Field::ErrorTitle, focused, cx))
            .child(self.dv_field_row(dialog, Field::ErrorMessage, focused, cx))
            .children(dialog.error.clone().map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::error())
                    .child(SharedString::from(e))
            }));

        let sheet = self.state.sheet();
        let selection = self.state.selection();
        let system = self.state.book.date_system();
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

        let viewport = window.viewport_size();
        let left = ((f32::from(viewport.width) - DIALOG_W) / 2.).max(0.);
        let panel =
            div()
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.validation.dialog_focus)
                .absolute()
                .left(px(left))
                .top(px(BAR_H + 24.))
                .w(px(DIALOG_W))
                .p_3()
                .flex()
                .flex_col()
                .bg(gpui::white())
                .border_1()
                .border_color(colors::header_border())
                .rounded_md()
                .shadow_lg()
                .occlude()
                .text_xs()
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
                        window.focus(&this.validation.dialog_focus);
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    this.validation_key_down(event, cx)
                }))
                .on_action(Self::validation_field_edit::<Backspace>(
                    TextBuffer::backspace,
                    cx,
                ))
                .on_action(Self::validation_field_edit::<Delete>(
                    TextBuffer::delete,
                    cx,
                ))
                .on_action(Self::validation_field_edit::<MoveLeft>(
                    TextBuffer::move_left,
                    cx,
                ))
                .on_action(Self::validation_field_edit::<MoveRight>(
                    TextBuffer::move_right,
                    cx,
                ))
                .on_action(Self::validation_field_edit::<Home>(
                    TextBuffer::move_home,
                    cx,
                ))
                .on_action(Self::validation_field_edit::<JumpLeft>(
                    TextBuffer::move_home,
                    cx,
                ))
                .on_action(Self::validation_field_edit::<End>(TextBuffer::move_end, cx))
                .on_action(Self::validation_field_edit::<JumpRight>(
                    TextBuffer::move_end,
                    cx,
                ))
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
                )
                .on_action(cx.listener(|this, _: &Paste, _, cx| {
                    let text = cx.read_from_clipboard().and_then(|item| item.text());
                    if let Some(line) = text.as_deref().and_then(|t| t.lines().next()) {
                        this.edit_validation_dialog(cx, |d| d.buffer().insert(line));
                    }
                }))
                // Keep these from reaching the grid while typing here.
                .on_action(cx.listener(|_, _: &Copy, _, _| {}))
                .on_action(cx.listener(|_, _: &Cut, _, _| {}))
                .on_action(cx.listener(|_, _: &SelectAll, _, _| {}));
        Some(Self::dv_backdrop(cx, |_, _, _| {}).child(panel))
    }

    /// A full-window layer that swallows clicks, running `on_click`.
    fn dv_backdrop(
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    on_click(this, window, cx);
                }),
            )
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
        cx: &mut Context<Self>,
    ) -> Div {
        let active = focused && dialog.field == field;
        let buffer = &dialog.texts[field.index()];
        let content = if active {
            with_caret(buffer.split_at_cursor())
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
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.validation.dialog_focus);
                    this.edit_validation_dialog(cx, |d| d.field = field);
                }),
            );
        Self::dv_row(dialog.label(field).0).child(input)
    }

    /// One of a set of options, highlighted when chosen.
    fn dv_choice(
        label: &'static str,
        chosen: bool,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Dialog) + 'static,
    ) -> Div {
        div()
            .px_2()
            .py(px(2.))
            .rounded_sm()
            .border_1()
            .border_color(if chosen {
                colors::accent()
            } else {
                colors::header_border()
            })
            .when(chosen, |d| {
                d.bg(colors::header_active_bg())
                    .text_color(colors::accent())
            })
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.edit_validation_dialog(cx, &pick);
                }),
            )
    }

    fn dv_checkbox(
        label: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut Dialog) + 'static,
    ) -> Div {
        let tick = div()
            .size(px(12.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .border_1()
            .border_color(if checked {
                colors::accent()
            } else {
                colors::muted()
            })
            .when(checked, |d| {
                d.bg(colors::accent())
                    .text_color(gpui::white())
                    .child("\u{2713}")
            });
        div()
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .child(tick)
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.edit_validation_dialog(cx, &toggle);
                }),
            )
    }

    fn dv_button(
        label: &'static str,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .px_3()
            .py(px(2.))
            .rounded_sm()
            .border_1()
            .border_color(colors::header_border())
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }),
            )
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
        window.focus(&self.validation.list_focus);
        cx.notify();
    }

    fn close_validation_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.validation.list = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn pick_validation_item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.validation.list.take() else {
            return;
        };
        window.focus(&self.focus);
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
        let left = HEADER_W + self.col_x(at.col);
        let top = BAR_H
            + self.find.height()
            + self.conditional.height()
            + HEADER_H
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
                        div()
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
        .track_scroll(menu.scroll.clone())
        .h(px(LIST_H.min(LIST_ITEM_H * menu.items.len().max(1) as f32)));
        let empty = menu.items.is_empty().then(|| {
            div()
                .px_2()
                .text_color(colors::muted())
                .child("(No values)")
        });
        let panel = div()
            .key_context(LIST_CONTEXT)
            .track_focus(&self.validation.list_focus)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .py_1()
            .flex()
            .flex_col()
            .bg(gpui::white())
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
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.close_validation_list(window, cx)),
            )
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
    fn dv_on_screen(&self, cell: CellRef) -> bool {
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
                if !self.dv_on_screen(cell) {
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
        if !self.dv_on_screen(active) || self.state.editor().is_some() {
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
                    .bg(rgb(0xfffbe6))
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
