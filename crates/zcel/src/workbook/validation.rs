//! Data validation in the window: the Data Validation dialog, the alert
//! for an entry that breaks its rule, the input message and list dropdown
//! of the active cell, and circles around invalid data.

use std::ops::Range;

use gpui::{
    App, Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent, PromptLevel,
    ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, actions, div,
    prelude::*, px, uniform_list,
};
use zcel_core::validation::entry_from_formula;
use zcel_core::{
    CellRange, CellRef, DataValidation, ErrorStyle, MAX_COLS, SheetId, TextBuffer, ValidationKind,
    ValidationOp,
};

use super::a11y_shell::Access;
use super::dialog;
use super::dialog_field::{LinesScroll, error_line};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{
    CONTEXT, Cancel, Confirm, MoveDown, MoveUp, Workbook, colors, controls, sheet_look, widgets,
};
use crate::state::{AlertChoice, BoxStyle, GridState, Writing};
use crate::workbook::tokens::{self, TokenStyle};
use gpui::Role;
use gpui::accesskit::HasPopup;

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

/// Excel's dialog is 425 wide with its frame; its page 239 high.
const DIALOG_W: f32 = 425.;
const PAGE_H: f32 = 239.;
/// The Allow, Data and Style combo boxes, the fields under them, and the
/// boxes of the two messages, as Excel sizes them.
const COMBO_W: f32 = 148.;
const CRITERIA_W: f32 = 264.;
const STYLE_W: f32 = 159.;
const MESSAGE_H: f32 = 91.;
const DIALOG_CONTEXT: &str = "ValidationDialog";
pub(super) const LIST_CONTEXT: &str = "ValidationList";
pub(super) const LIST_ITEM_H: f32 = 22.;
const LIST_H: f32 = 220.;
const LIST_MIN_W: f32 = 160.;
/// Side of the dropdown button beside a list cell.
const MESSAGE_W: f32 = 220.;

/// A page of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Settings,
    InputMessage,
    ErrorAlert,
}

impl Page {
    const ALL: [Self; 3] = [Self::Settings, Self::InputMessage, Self::ErrorAlert];

    const fn label(self) -> &'static str {
        match self {
            Self::Settings => "Settings",
            Self::InputMessage => "Input Message",
            Self::ErrorAlert => "Error Alert",
        }
    }
}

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

    /// How many characters Excel's box takes, in UTF-16 units and a line
    /// break as one.
    const fn most(self) -> Option<usize> {
        match self {
            Self::First | Self::Second => None,
            Self::InputTitle | Self::ErrorTitle => Some(32),
            Self::InputMessage => Some(255),
            Self::ErrorMessage => Some(225),
        }
    }
}

/// The Data Validation dialog, open on the selection. Changes stay here
/// until OK sets them.
pub(super) struct Dialog {
    sheet: SheetId,
    selection: CellRange,
    tab: Page,
    kind: ValidationKind,
    op: ValidationOp,
    texts: [TextBuffer; 6],
    /// The field typing goes to, while its page shows it.
    field: Field,
    ignore_blank: bool,
    in_cell_dropdown: bool,
    show_input: bool,
    show_error: bool,
    style: ErrorStyle,
    /// The cells that were selected before "Apply these changes to all
    /// other cells with the same settings" was ticked, while it is.
    all_same: Option<Vec<CellRange>>,
    /// The scrolling of the two messages.
    scrolls: [LinesScroll; 2],
    /// Why OK was refused.
    pub(super) error: Option<String>,
}

impl Dialog {
    fn new(
        v: DataValidation,
        sheet: SheetId,
        selection: CellRange,
        system: zcel_core::DateSystem,
        writing: Writing,
    ) -> Self {
        // Formulas are shown in the formula language, and the items of a
        // typed list split by its list separator.
        let entry = |formula: &str| {
            shown_entry(
                writing,
                v.kind,
                &entry_from_formula(v.kind, formula, system),
            )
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
            tab: Page::Settings,
            kind: v.kind,
            op: v.op,
            texts,
            field: Field::First,
            ignore_blank: v.ignore_blank,
            in_cell_dropdown: v.in_cell_dropdown,
            show_input: v.show_input,
            show_error: v.show_error,
            style: v.error_style,
            all_same: None,
            scrolls: Default::default(),
            error: None,
        };
        dialog.field = dialog.fields().first().copied().unwrap_or(Field::First);
        dialog
    }

    /// Turns to the page `tab`; its first field is the current one.
    fn show(&mut self, tab: Page) {
        self.tab = tab;
        if let Some(first) = self.fields().first() {
            self.field = *first;
        }
    }

    /// What there is room for of `text`, which is to take the place of
    /// `range` or else of what is selected in the field typed in.
    pub(super) fn fitting<'a>(&self, range: Option<Range<usize>>, text: &'a str) -> &'a str {
        let Some((field, most)) = self.typing().and_then(|f| Some((f, f.most()?))) else {
            return text;
        };
        let buffer = &self.texts[field.index()];
        let units = |s: &str| s.encode_utf16().count();
        let goes = range.or_else(|| buffer.selection());
        let goes = goes.and_then(|r| buffer.text().get(r)).map_or(0, units);
        let mut room = (most + goes).saturating_sub(units(buffer.text()));
        let end = text.char_indices().find(|(_, c)| {
            let fits = c.len_utf16() <= room;
            room = room.saturating_sub(c.len_utf16());
            !fits
        });
        end.map_or(text, |(at, _)| &text[..at])
    }

    /// The field typing goes to: the current one, while it is shown.
    fn typing(&self) -> Option<Field> {
        self.fields().contains(&self.field).then_some(self.field)
    }

    fn text(&self, field: Field) -> &str {
        self.texts[field.index()].text()
    }

    /// Whether the field typing goes to is one of the messages, which
    /// hold several lines.
    fn in_lines(&self) -> bool {
        matches!(
            self.typing(),
            Some(Field::InputMessage | Field::ErrorMessage)
        )
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let field = self.typing()?;
        Some(&mut self.texts[field.index()])
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let field = self.typing()?;
        Some(&self.texts[field.index()])
    }

    /// The fields of the Settings page for the rule's kind and operator.
    fn criteria(&self) -> Vec<Field> {
        let mut out = Vec::with_capacity(2);
        if self.kind.uses_operator()
            || matches!(self.kind, ValidationKind::List | ValidationKind::Custom)
        {
            out.push(Field::First);
        }
        if self.kind.uses_operator() && self.op.is_range() {
            out.push(Field::Second);
        }
        out
    }

    /// The fields of the page shown, in order.
    fn fields(&self) -> Vec<Field> {
        match self.tab {
            Page::Settings => self.criteria(),
            Page::InputMessage => vec![Field::InputTitle, Field::InputMessage],
            Page::ErrorAlert => vec![Field::ErrorTitle, Field::ErrorMessage],
        }
    }

    /// A field's label as Excel writes it, `&` before its access key,
    /// and its name in error messages.
    fn label(&self, field: Field) -> (&'static str, &'static str) {
        use ValidationKind::{Custom, Date, List, TextLength, Time};
        use ValidationOp::{
            Between, Equal, Greater, GreaterOrEqual, Less, LessOrEqual, NotBetween, NotEqual,
        };
        match field {
            Field::First => match (self.kind, self.op) {
                (List, _) => ("&Source:", "source"),
                (Custom, _) => ("&Formula:", "formula"),
                (Date, Equal | NotEqual) => ("Da&te:", "date"),
                (Date, Less | LessOrEqual) => ("E&nd date:", "end date"),
                (Date, _) => ("&Start date:", "start date"),
                (Time, Equal | NotEqual) => ("&Time:", "time"),
                (Time, Less | LessOrEqual) => ("E&nd time:", "end time"),
                (Time, _) => ("&Start time:", "start time"),
                (TextLength, Equal | NotEqual) => ("&Length:", "length"),
                (_, Between | NotBetween | Greater | GreaterOrEqual) => ("&Minimum:", "minimum"),
                (_, Equal | NotEqual) => ("&Value:", "value"),
                (_, Less | LessOrEqual) => ("Ma&ximum:", "maximum"),
            },
            Field::Second => match self.kind {
                Date => ("E&nd date:", "end date"),
                Time => ("E&nd time:", "end time"),
                _ => ("Ma&ximum:", "maximum"),
            },
            Field::InputTitle | Field::ErrorTitle => ("&Title:", "title"),
            Field::InputMessage => ("&Input message:", "message"),
            Field::ErrorMessage => ("&Error message:", "message"),
        }
    }

    fn set_kind(&mut self, kind: ValidationKind) {
        self.kind = kind;
        self.error = None;
        if let Some(first) = self.fields().first()
            && !self.fields().contains(&self.field)
        {
            self.field = *first;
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
        let shown = self.criteria();
        let formula = |field: Field| -> Result<String, String> {
            if !shown.contains(&field) {
                return Ok(String::new());
            }
            // A formula typed in the formula language is kept invariant.
            let text = taken_entry(state.writing(), self.kind, self.text(field).trim());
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
/// in `writing`: a formula as that language writes it, and a typed list's
/// items split by its list separator, `a;b;c`, as Excel shows them there.
fn shown_entry(writing: Writing, kind: ValidationKind, entry: &str) -> String {
    if kind == ValidationKind::List && !entry.starts_with('=') {
        return writing.locale.localize_list(entry).into_owned();
    }
    writing.shown_entry(entry)
}

/// What was typed in a dialog field, `typed` in `writing`, as
/// [`zcel_core::validation::formula_from_entry`] takes it: formulas and lists in the invariant
/// form.
fn taken_entry(writing: Writing, kind: ValidationKind, typed: &str) -> String {
    if kind == ValidationKind::List && !typed.starts_with('=') {
        return writing.locale.delocalize_list(typed).into_owned();
    }
    writing.typed_entry(typed)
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

    /// Whether the field typing goes to holds several lines.
    pub(super) fn lines_active(&self) -> bool {
        self.dialog.as_ref().is_some_and(Dialog::in_lines)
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
        // Alt+Down: a list cell's choices, or a filter heading's menu, or
        // a PivotTable's report filter's or heading's.
        if this.state.has_list_dropdown()
            || !(this.open_filter_menu_at_active(window, cx)
                || this.open_pivot_filter_at_active(window, cx)
                || this.open_heading_menu_at_active(window, cx))
        {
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
            self.state.writing(),
        ));
        window.focus(&self.validation.dialog_focus, cx);
        cx.notify();
    }

    fn close_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.validation.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Cancel: the cells that were selected at first are again.
    fn cancel_validation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_same() {
            self.toggle_all_same(cx);
        }
        self.close_validation(window, cx);
    }

    /// Whether "Apply these changes to all other cells with the same
    /// settings" is ticked.
    fn selected_same(&self) -> bool {
        let dialog = self.validation.dialog.as_ref();
        dialog.is_some_and(|d| d.all_same.is_some())
    }

    /// Ticks that box or clears it. Ticked, it selects those cells, as
    /// Excel does, and OK sets the rule on what is selected.
    fn toggle_all_same(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.validation.dialog else {
            return;
        };
        match dialog.all_same.take() {
            Some(before) => self.state.select_areas(before, self.state.active()),
            None => {
                dialog.all_same = Some(self.state.areas());
                self.state.select_same_validation();
            }
        }
        dialog.selection = self.state.selection();
        cx.notify();
    }

    /// Runs `edit` on the message being typed, or lets the key go on to
    /// the dialog when none is.
    fn in_message(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut TextBuffer)) -> bool {
        let typing = self.validation.lines_active() && !self.dialog_keys.on_control();
        if typing {
            self.edit_text_of(TextTarget::Validation, cx, edit);
        } else {
            cx.propagate();
        }
        typing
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
        let d = self.validation.dialog.as_ref()?;
        let tabs = Page::ALL.map(|page| {
            widgets::tab(page.label(), page == d.tab, cx, move |this, _, cx| {
                this.edit_validation_dialog(cx, |d| d.show(page));
            })
        });
        let strip = widgets::tabs("Data Validation", tabs);
        let body = match d.tab {
            Page::Settings => self.dv_settings_page(d, window, cx),
            Page::InputMessage => self.dv_input_page(d, window, cx),
            Page::ErrorAlert => self.dv_error_page(d, window, cx),
        };
        let error = d.error.clone();

        let sheet = self.state.sheet();
        let selection = self.state.selection();
        let system = self.state.book.date_system();
        let writing = self.state.writing();
        let clear = dialog::button("&Clear All", cx, move |this, _, cx| {
            this.edit_validation_dialog(cx, |d| {
                let tab = d.tab;
                let all_same = d.all_same.take();
                *d = Dialog::new(
                    DataValidation::new(ValidationKind::Any),
                    sheet,
                    selection,
                    system,
                    writing,
                );
                d.all_same = all_same;
                d.show(tab);
            });
        });
        // Clear All stands at the left, apart from OK and Cancel.
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(clear.min_w(px(controls::BUTTON_W)))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_validation),
                dialog::button("Cancel", cx, Self::cancel_validation),
            ]));

        let panel = self.text_keys(
            dialog::panel(
                "Data Validation",
                DIALOG_W,
                self.bar_height() + 24.,
                window,
                cx,
            )
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.validation.dialog_focus)
            .child(strip)
            .child(widgets::page().h(px(PAGE_H)).p_2p5().child(body))
            .children(error_line(error.as_deref()))
            .child(buttons)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.validation.dialog_focus, cx);
                    cx.notify();
                }),
            )
            .on_action(
                // In a message Enter breaks the line, as in Excel.
                cx.listener(|this, _: &Confirm, window, cx| {
                    let dialog = this.validation.dialog.as_ref();
                    let line = dialog.map_or("\n", |d| d.fitting(None, "\n"));
                    if !this.in_message(cx, |b| b.insert(line)) {
                        cx.stop_propagation();
                        this.apply_validation(window, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.in_message(cx, |b| {
                    b.move_line(true, false);
                });
            }))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.in_message(cx, |b| {
                    b.move_line(false, false);
                });
            }))
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.cancel_validation(window, cx)),
            ),
            TextTarget::Validation,
            cx,
        );
        Some(dialog::modal_backdrop(cx).child(panel))
    }

    /// The Settings page: what is allowed, how it is compared, and the
    /// one or two values it is compared with.
    fn dv_settings_page(&self, d: &Dialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let kind = d.kind;
        let kinds = ValidationKind::ALL.map(|k| SharedString::new_static(k.label()));
        // A label is made before its control, which takes its access key.
        let allow_label = dialog::label("&Allow:");
        let allow = widgets::combo(
            "Allow",
            &kinds,
            ValidationKind::ALL.iter().position(|k| *k == kind),
            &[],
            COMBO_W,
            cx,
            |this, at, _, cx| {
                this.edit_validation_dialog(cx, |d| d.set_kind(ValidationKind::ALL[at]));
            },
        );
        let allow = column().child(allow_label).child(allow);
        let data = if kind.uses_operator() {
            let ops = ValidationOp::ALL.map(|op| SharedString::new_static(op.label()));
            let label = dialog::label("&Data:");
            let combo = widgets::combo(
                "Data",
                &ops,
                ValidationOp::ALL.iter().position(|op| *op == d.op),
                &[],
                COMBO_W,
                cx,
                |this, at, _, cx| {
                    this.edit_validation_dialog(cx, |d| d.set_op(ValidationOp::ALL[at]));
                },
            );
            column().child(label).child(combo)
        } else {
            column()
                .child(widgets::disabled_label("&Data:"))
                .child(widgets::disabled_combo(
                    "Data",
                    ValidationOp::Between.label(),
                    COMBO_W,
                ))
        };
        // The boxes stand beside the combo boxes, the first level with
        // Allow.
        let blank = if kind == ValidationKind::Any {
            dialog::disabled_checkbox("Ignore &blank", d.ignore_blank)
        } else {
            Self::dv_checkbox("Ignore &blank", d.ignore_blank, cx, |d| {
                d.ignore_blank ^= true
            })
        };
        let dropdown = (kind == ValidationKind::List).then(|| {
            Self::dv_checkbox("&In-cell dropdown", d.in_cell_dropdown, cx, |d| {
                d.in_cell_dropdown ^= true
            })
        });
        let boxes = column()
            .pt(px(controls::LIST_ROW_H + 2.))
            .gap_1()
            .child(blank)
            .children(dropdown);
        let mut fields = column().gap_1();
        for field in d.criteria() {
            let label = d.label(field).0;
            fields = fields.child(
                column()
                    .child(dialog::label(label))
                    .child(self.dv_field(d, field, window, cx).w(px(CRITERIA_W))),
            );
        }
        // There are none to find for a cell without settings.
        let label = "A&pply these changes to all other cells with the same settings";
        let all_same = match self.state.active_validation() {
            Some(_) => dialog::checkbox(label, d.all_same.is_some(), cx, |this, _, cx| {
                this.toggle_all_same(cx);
            }),
            None => dialog::disabled_checkbox(label, false),
        };
        column()
            .h_full()
            .gap_1()
            .child("Validation criteria")
            .child(
                column()
                    .pl_2p5()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .gap_2p5()
                            .child(column().gap_1().child(allow).child(data))
                            .child(boxes),
                    )
                    .child(fields),
            )
            .child(div().flex_1())
            .child(all_same)
    }

    /// The Input Message page.
    fn dv_input_page(&self, d: &Dialog, window: &Window, cx: &mut Context<Self>) -> Div {
        column()
            .gap_1p5()
            .child(Self::dv_checkbox(
                "&Show input message when cell is selected",
                d.show_input,
                cx,
                |d| d.show_input ^= true,
            ))
            .child("When cell is selected, show this input message:")
            .child(
                column()
                    .pl_2p5()
                    .gap_1()
                    .child(
                        column()
                            .child(dialog::label(d.label(Field::InputTitle).0))
                            .child(self.dv_field(d, Field::InputTitle, window, cx)),
                    )
                    .child(
                        column()
                            .child(dialog::label(d.label(Field::InputMessage).0))
                            .child(self.dv_field(d, Field::InputMessage, window, cx)),
                    ),
            )
    }

    /// The Error Alert page.
    fn dv_error_page(&self, d: &Dialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let styles = ErrorStyle::ALL.map(|s| SharedString::new_static(s.label()));
        let style_label = dialog::label("St&yle:");
        let style = widgets::combo(
            "Style",
            &styles,
            ErrorStyle::ALL.iter().position(|s| *s == d.style),
            &[],
            STYLE_W,
            cx,
            |this, at, _, cx| {
                this.edit_validation_dialog(cx, |d| d.style = ErrorStyle::ALL[at]);
            },
        );
        column()
            .gap_1p5()
            .child(Self::dv_checkbox(
                "&Show error alert after invalid data is entered",
                d.show_error,
                cx,
                |d| d.show_error ^= true,
            ))
            .child("When user enters invalid data, show this error alert:")
            .child(
                div()
                    .pl_2p5()
                    .flex()
                    .gap_2p5()
                    .child(column().child(style_label).child(style))
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(
                                column()
                                    .child(dialog::label(d.label(Field::ErrorTitle).0))
                                    .child(self.dv_field(d, Field::ErrorTitle, window, cx)),
                            )
                            .child(
                                column()
                                    .child(dialog::label(d.label(Field::ErrorMessage).0))
                                    .child(self.dv_field(d, Field::ErrorMessage, window, cx)),
                            ),
                    ),
            )
    }

    /// The text field `field`, named by its label; the two messages are
    /// boxes as high as Excel's.
    fn dv_field(
        &self,
        d: &Dialog,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = d.label(field).0.replace('&', "");
        let text = d.text(field);
        let current = d.typing() == Some(field);
        let enter = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.edit_validation_dialog(cx, |d| d.field = field);
        };
        let target = TextTarget::Validation;
        if matches!(field, Field::InputMessage | Field::ErrorMessage) {
            let scroll = &d.scrolls[usize::from(field == Field::ErrorMessage)];
            let buffer = &d.texts[field.index()];
            self.dialog_lines(
                target, scroll, &name, buffer, current, MESSAGE_H, window, cx, enter,
            )
        } else {
            let style = match (field, d.kind) {
                (Field::First | Field::Second, ValidationKind::List | ValidationKind::Custom) => {
                    Some(BoxStyle::FORMULA)
                }
                // As Excel writes them here, moving with the cells.
                (Field::First | Field::Second, _) => Some(BoxStyle::FORMULA.relative()),
                _ => None,
            };
            self.dialog_ref_field(target, &name, text, current, style, window, cx, enter)
        }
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
        let dismissed = alert.dismissed();
        cx.defer_in(window, move |_, window, cx| {
            let labels: Vec<&str> = buttons.iter().map(|(label, _)| *label).collect();
            let answer = window.prompt(level, &headline, detail.as_deref(), &labels, cx);
            cx.spawn_in(window, async move |this, cx| {
                let choice: AlertChoice = match answer.await {
                    Ok(i) => buttons.get(i).map_or(dismissed, |(_, c)| *c),
                    Err(_) => dismissed,
                };
                let _ = this.update(cx, |wb, cx| {
                    wb.validation.prompting = false;
                    wb.update_at_once(cx, |s| s.resolve_alert(choice));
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
        let items = self.state.list_choices();
        self.show_list(items, window, cx);
    }

    /// Opens `items` under the active cell, to pick its value from.
    pub(super) fn show_list(
        &mut self,
        items: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.state.active();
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
            self.update_at_once(cx, |s| s.pick_choice(item));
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
        let (dx, dy) = self.pane_shift();
        let left = dx + self.grid_left() + self.state.header_width() + self.col_x(at.col);
        let top = dy + self.grid_top() + self.state.header_height() + self.row_y(at.row + 1);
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
                        .when(i == menu.highlighted, |d| d.bg(colors::bg1_hover()))
                        .hover(|d| d.bg(colors::bg1_hover()))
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
        let empty = menu
            .items
            .is_empty()
            .then(|| div().px_2().text_color(colors::fg3()).child("(No values)"));
        let panel =
            super::a11y_shell::Access::new(gpui::accesskit::Role::ListBox, "Allowed Values")
                .apply(div().id("validation-list-box"))
                .debug_selector(|| "validation-list".to_owned())
                .key_context(LIST_CONTEXT)
                .track_focus(&self.validation.list_focus)
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .py_1()
                .flex()
                .flex_col()
                .bg(colors::bg1())
                .border_1()
                .border_color(colors::stroke_accessible())
                .radius_medium()
                .elevation(tokens::SHADOW16)
                .type_body()
                .text_color(colors::fg1())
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
                .child(dialog::backdrop(cx, Self::close_validation_list))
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
        // Folded away to one box, the dialog is not drawn (`range_pick.rs`),
        // and another sheet may be shown.
        let dialog = match self.range_pick.is_folded() {
            true => None,
            false => self.render_validation_dialog(window, cx),
        };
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
                        .radius_circular()
                        .border_2()
                        .border_color(colors::danger_fg()),
                );
            }
        }

        let active = self.state.active();
        if !self.cell_on_screen(active) || self.state.editor().is_some() {
            return out;
        }
        let (x, y) = (self.col_x(active.col), self.row_y(active.row));
        let row_h = self.state.row_height(active.row);
        if self.state.has_list_dropdown() {
            // Just right of the cell, over the outer pixel of the
            // selection's border, its bottom a pixel above the gridline.
            let (left, top, side) = self.dropdown_at(active.col, row_h, true);
            let left = left - self.state.header_width();
            let button = Access::new(Role::Button, "Show list")
                .popup(HasPopup::Listbox)
                .apply(div().id("validation-dropdown"))
                .cursor_pointer()
                .child(sheet_look::dropdown_button(
                    side,
                    sheet_look::Dropdown::Arrow,
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_validation_list(window, cx);
                    }),
                );
            out.push(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(y + top))
                    .occlude()
                    .child(button),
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
                    .bg(colors::bg1())
                    .border_1()
                    .border_color(colors::stroke_accessible())
                    .elevation(tokens::SHADOW8)
                    .text_color(colors::fg1())
                    .type_body()
                    .children(
                        (!title.is_empty())
                            .then(|| div().semibold().child(SharedString::from(title.to_owned()))),
                    )
                    .children(
                        (!message.is_empty())
                            .then(|| div().child(SharedString::from(message.to_owned()))),
                    ),
            );
        }
        out
    }
}

/// Things one under another: a label over its control.
fn column() -> Div {
    div().flex().flex_col().gap_0p5()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::Book;
    use zcel_core::formula::FormulaLocale;

    #[test]
    fn custom_formulas_are_shown_and_typed_in_the_formula_language() {
        let mut state = GridState::new(Book::new());
        state.set_formula_locale(FormulaLocale::DeDe);
        let mut v = DataValidation::new(ValidationKind::Custom);
        v.formula1 = "AND(ISNUMBER(A1),A1>0.5)".into();
        let system = state.book.date_system();
        let writing = state.writing();
        let mut dialog = Dialog::new(v, state.sheet(), state.selection(), system, writing);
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
            Dialog::new(v, state.sheet(), state.selection(), system, state.writing())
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

    mod dialog_tests {
        use gpui::accesskit::Role;
        use gpui::{Entity, TestAppContext, VisualTestContext};
        use zcel_core::Book;

        use super::super::*;
        use crate::workbook::a11y_shell::{Access, seen};
        use crate::workbook::key_bindings;

        fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
            cx.update(|cx| cx.bind_keys(key_bindings()));
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            vcx.dispatch_action(ValidateData);
            vcx.run_until_parked();
            (wb, vcx)
        }

        /// The list opens under its cell whatever is above the grid: the
        /// ribbon, a tall formula bar, the panes of a split.
        #[gpui::test]
        fn the_list_opens_under_its_cell(cx: &mut TestAppContext) {
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
            // Not on its way into place.
            vcx.update(|_, cx| cx.set_reduce_motion(true));
            let check = |vcx: &mut VisualTestContext| {
                vcx.run_until_parked();
                let list = vcx.debug_bounds("validation-list").expect("the list");
                let below = wb.read_with(vcx, |wb, _| {
                    let at = wb.state.active();
                    let (dx, dy) = wb.pane_shift();
                    let (header_w, header_h) = wb.header_size();
                    let x = dx + wb.grid_left() + header_w + wb.col_x(at.col);
                    let y = dy + wb.formula_bar_top() + wb.bar_height() + header_h;
                    (x, y + wb.row_y(at.row) + wb.state.row_height(at.row))
                });
                assert_eq!((f32::from(list.left()), f32::from(list.top())), below);
            };
            wb.update_in(vcx, |wb, window, cx| {
                wb.state.select("C4".parse().unwrap(), false);
                wb.state
                    .set_validation(DataValidation::list(&["a", "b"]))
                    .unwrap();
                wb.open_validation_list(window, cx);
            });
            check(vcx);
            vcx.dispatch_action(crate::workbook::formula_bar::ExpandFormulaBar);
            check(vcx);
        }

        fn of(role: Role, name: &str) -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        }

        fn has(role: Role, name: &str) -> bool {
            seen::last_frame()
                .into_iter()
                .any(|a| a.role == role && a.label == name)
        }

        fn current() -> String {
            seen::last_frame()
                .into_iter()
                .find(|a| a.current)
                .map(|a| a.label.to_string())
                .unwrap_or_default()
        }

        fn keys(vcx: &mut VisualTestContext, keys: &str) {
            vcx.simulate_keystrokes(keys);
            vcx.run_until_parked();
        }

        #[gpui::test]
        fn the_settings_page_is_excels_and_follows_what_is_allowed(cx: &mut TestAppContext) {
            let (_wb, vcx) = open(cx);
            // Three pages on a tab strip, Settings shown.
            of(Role::TabList, "Data Validation");
            assert_eq!(of(Role::Tab, "Settings").selected, Some(true));
            assert_eq!(of(Role::Tab, "Input Message").selected, Some(false));
            assert_eq!(of(Role::Tab, "Error Alert").selected, Some(false));
            // Any value: Data, Ignore blank and Apply are there, greyed.
            let allow = of(Role::ComboBox, "Allow");
            assert_eq!(allow.value.as_deref(), Some("Any value"));
            assert_eq!(allow.shortcut.as_deref(), Some("Alt+A"));
            assert!(of(Role::ComboBox, "Data").disabled);
            assert!(of(Role::CheckBox, "Ignore blank").disabled);
            let apply = "Apply these changes to all other cells with the same settings";
            assert!(of(Role::CheckBox, apply).disabled);
            assert!(!has(Role::TextInput, "Minimum"));
            // Alt+A goes to Allow; Down steps it to Whole number, and the
            // operator and its two fields come.
            keys(vcx, "alt-a down");
            assert_eq!(
                of(Role::ComboBox, "Allow").value.as_deref(),
                Some("Whole number")
            );
            let data = of(Role::ComboBox, "Data");
            assert!(!data.disabled);
            assert_eq!(data.value.as_deref(), Some("between"));
            assert_eq!(data.shortcut.as_deref(), Some("Alt+D"));
            assert_eq!(
                of(Role::TextInput, "Minimum").shortcut.as_deref(),
                Some("Alt+M")
            );
            assert_eq!(
                of(Role::TextInput, "Maximum").shortcut.as_deref(),
                Some("Alt+X")
            );
            assert!(!of(Role::CheckBox, "Ignore blank").disabled);
            // "equal to" needs one value.
            keys(vcx, "alt-d down down");
            assert_eq!(
                of(Role::ComboBox, "Data").value.as_deref(),
                Some("equal to")
            );
            assert!(has(Role::TextInput, "Value") && !has(Role::TextInput, "Maximum"));
            // List: a source, and the dropdown box.
            keys(vcx, "alt-a down down");
            assert_eq!(of(Role::ComboBox, "Allow").value.as_deref(), Some("List"));
            assert!(of(Role::ComboBox, "Data").disabled);
            assert!(has(Role::TextInput, "Source"));
            assert!(has(Role::CheckBox, "In-cell dropdown"));
            // Date and Time name their fields as Excel does; the operator
            // stays as it was chosen.
            keys(vcx, "down");
            assert!(has(Role::TextInput, "Date") && !has(Role::TextInput, "End date"));
            keys(vcx, "alt-d up up");
            assert!(has(Role::TextInput, "Start date") && has(Role::TextInput, "End date"));
            keys(vcx, "alt-a down");
            assert!(has(Role::TextInput, "Start time") && has(Role::TextInput, "End time"));
        }

        #[gpui::test]
        fn a_rule_typed_across_the_pages_is_set_by_ok(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx);
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| d.set_kind(ValidationKind::WholeNumber));
            });
            vcx.run_until_parked();
            // The first field has the caret; Tab goes on to the second.
            assert_eq!(current(), "Minimum");
            vcx.simulate_input("1");
            keys(vcx, "tab");
            assert_eq!(current(), "Maximum");
            vcx.simulate_input("9");
            // The Input Message page: its box and two fields.
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| d.show(Page::InputMessage));
            });
            vcx.run_until_parked();
            assert!(has(
                Role::CheckBox,
                "Show input message when cell is selected"
            ));
            assert!(!has(Role::TextInput, "Minimum"));
            assert_eq!(current(), "Title");
            vcx.simulate_input("Digits");
            keys(vcx, "alt-i");
            assert_eq!(current(), "Input message");
            vcx.simulate_input("One to nine");
            // The Error Alert page: the style is a combo box.
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| d.show(Page::ErrorAlert));
            });
            vcx.run_until_parked();
            assert!(has(
                Role::CheckBox,
                "Show error alert after invalid data is entered"
            ));
            let style = of(Role::ComboBox, "Style");
            assert_eq!(style.value.as_deref(), Some("Stop"));
            assert_eq!(style.shortcut.as_deref(), Some("Alt+Y"));
            keys(vcx, "alt-y down");
            assert_eq!(
                of(Role::ComboBox, "Style").value.as_deref(),
                Some("Warning")
            );
            keys(vcx, "alt-e");
            vcx.simulate_input("No");
            wb.update_in(vcx, |wb, window, cx| wb.apply_validation(window, cx));
            vcx.run_until_parked();
            let v = wb.read_with(vcx, |wb, _| wb.state.active_validation().unwrap());
            assert_eq!(v.kind, ValidationKind::WholeNumber);
            assert_eq!((v.formula1.as_str(), v.formula2.as_str()), ("1", "9"));
            assert_eq!(v.input_title, "Digits");
            assert_eq!(v.input_message, "One to nine");
            assert_eq!(v.error_style, ErrorStyle::Warning);
            assert_eq!(v.error_message, "No");
        }

        #[gpui::test]
        fn enter_breaks_the_line_of_a_message(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx);
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| d.show(Page::InputMessage));
            });
            vcx.run_until_parked();
            keys(vcx, "alt-i");
            vcx.simulate_input("one");
            keys(vcx, "enter");
            vcx.simulate_input("three");
            keys(vcx, "enter");
            assert!(wb.read_with(vcx, |wb, _| wb.validation.dialog.is_some()));
            // Up and Down go from line to line.
            keys(vcx, "up up end enter");
            vcx.simulate_input("two");
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| d.show(Page::ErrorAlert));
            });
            vcx.run_until_parked();
            keys(vcx, "alt-e");
            vcx.simulate_input("a");
            keys(vcx, "enter");
            vcx.simulate_input("b");
            // In a title Enter is OK, as it is in any one line.
            keys(vcx, "alt-t enter");
            wb.read_with(vcx, |wb, _| {
                assert!(wb.validation.dialog.is_none());
                let v = wb.state.active_validation().unwrap();
                assert_eq!(v.input_message, "one\ntwo\nthree\n");
                assert_eq!(v.error_message, "a\nb");
            });
        }

        #[gpui::test]
        fn all_cells_with_the_same_settings_are_changed(cx: &mut TestAppContext) {
            let same = "Apply these changes to all other cells with the same settings";
            let (wb, vcx) = open(cx);
            assert!(of(Role::CheckBox, same).disabled, "the cell has none");
            keys(vcx, "escape");
            let cell = |a1: &str| a1.parse::<CellRef>().unwrap();
            wb.update(vcx, |wb, cx| {
                wb.update(cx, |s| {
                    for (a1, most) in [("A1", "5"), ("A3", "5"), ("C5", "5"), ("A4", "6")] {
                        s.select(cell(a1), false);
                        let mut v = DataValidation::new(ValidationKind::WholeNumber);
                        (v.formula1, v.formula2) = ("1".into(), most.into());
                        s.set_validation(v).unwrap();
                    }
                    s.select(cell("A1"), false);
                });
            });
            let selected = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    let areas = wb.state.areas().into_iter();
                    let mut areas: Vec<String> = areas.map(|a| a.to_string()).collect();
                    areas.sort();
                    areas.join(" ")
                })
            };
            let most = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext, a1: &str| {
                wb.read_with(vcx, |wb, _| {
                    let sheet = wb.state.sheet();
                    let rule = wb.state.book.validation_at(sheet, cell(a1)).unwrap();
                    rule.validation().formula2.clone()
                })
            };
            // Ticked, the cells are selected; Cancel leaves them.
            vcx.dispatch_action(ValidateData);
            vcx.run_until_parked();
            keys(vcx, "alt-p");
            assert_eq!(selected(&wb, vcx), "A1 A3 C5");
            keys(vcx, "escape");
            assert_eq!(selected(&wb, vcx), "A1");
            // OK changes them all, in one step.
            vcx.dispatch_action(ValidateData);
            vcx.run_until_parked();
            keys(vcx, "alt-p alt-x ctrl-a");
            vcx.simulate_input("9");
            keys(vcx, "enter");
            assert_eq!(selected(&wb, vcx), "A1 A3 C5");
            for (a1, is) in [("A1", "9"), ("A3", "9"), ("C5", "9"), ("A4", "6")] {
                assert_eq!(most(&wb, vcx, a1), is, "{a1}");
            }
            wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
            for a1 in ["A1", "A3", "C5"] {
                assert_eq!(most(&wb, vcx, a1), "5", "{a1}");
            }
        }

        #[gpui::test]
        fn typing_goes_nowhere_while_the_page_has_no_field(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx);
            // Any value has no field on the Settings page: what is typed
            // is not kept in one that is not shown.
            vcx.simulate_input("stray");
            let texts = wb.read_with(vcx, |wb, _| {
                let d = wb.validation.dialog.as_ref().unwrap();
                d.texts
                    .iter()
                    .map(|t| t.text().to_owned())
                    .collect::<Vec<_>>()
            });
            assert!(texts.iter().all(String::is_empty), "{texts:?}");
            // Clear All keeps the page and empties the rule.
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| {
                    d.set_kind(ValidationKind::List);
                    d.show(Page::ErrorAlert);
                });
            });
            keys(vcx, "alt-c");
            let (kind, tab) = wb.read_with(vcx, |wb, _| {
                let d = wb.validation.dialog.as_ref().unwrap();
                (d.kind, d.tab)
            });
            assert_eq!((kind, tab), (ValidationKind::Any, Page::ErrorAlert));
        }

        /// As many characters as Excel's boxes took, a line break being
        /// one.
        #[gpui::test]
        fn the_messages_take_no_more_than_excels(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx);
            let lengths = |vcx: &mut VisualTestContext| {
                wb.read_with(vcx, |wb, _| {
                    let d = wb.validation.dialog.as_ref().unwrap();
                    let length = |f: Field| d.text(f).encode_utf16().count();
                    [
                        Field::InputTitle,
                        Field::InputMessage,
                        Field::ErrorTitle,
                        Field::ErrorMessage,
                    ]
                    .map(length)
                })
            };
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| {
                    d.show(Page::InputMessage);
                    d.field = Field::InputTitle;
                });
            });
            vcx.run_until_parked();
            for _ in 0..40 {
                vcx.simulate_input("t");
            }
            keys(vcx, "tab x enter enter");
            // At once, as a paste comes in.
            vcx.simulate_input(&"\u{e9}".repeat(300));
            assert_eq!(lengths(vcx), [32, 255, 0, 0]);
            // In the middle nothing after it goes.
            keys(vcx, "ctrl-home y");
            wb.read_with(vcx, |wb, _| {
                let d = wb.validation.dialog.as_ref().unwrap();
                assert!(d.text(Field::InputMessage).starts_with("x\n\n\u{e9}"));
            });
            wb.update(vcx, |wb, cx| {
                wb.edit_validation_dialog(cx, |d| {
                    d.show(Page::ErrorAlert);
                    d.field = Field::ErrorMessage;
                });
            });
            vcx.run_until_parked();
            vcx.simulate_input(&"e".repeat(300));
            assert_eq!(lengths(vcx), [32, 255, 0, 225]);
        }
    }
}
