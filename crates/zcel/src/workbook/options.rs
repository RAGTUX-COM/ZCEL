//! Options (File > Options): Excel's dialog of settings, a list of
//! categories at the left and the chosen category's page beside it,
//! holding every setting zcel has, each bound to the setting it always
//! was: the Office Theme and the ribbon's display under General; the
//! workbook's calculation, the formula language and error checking under
//! Formulas;
//! AutoRecover under Save; and how the sheet shown is displayed under
//! Advanced. OK puts them all in force and Cancel none, as in Excel.
//!
//! What the dialog holds and what its fields must read as is plain data
//! ([`OptionsDialog`], [`OptionsDialog::numbers`]), tested without a
//! window. The frame and the controls are the shared ones (`dialog.rs`,
//! `widgets.rs`); `docs/design.md` 3.16 has Excel's measures.

use gpui::{
    Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent, PromptLevel, SharedString,
    Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::formula::FormulaLocale;
use zcel_core::spelling::SpellingOptions;
use zcel_core::{CalcSettings, DateSystem, ErrorCheck, ErrorCheckOptions, RefStyle, TextBuffer};

use super::settings::{self, AutoRecover};
use super::text_input::{Surface, TextTarget};
use super::theme::Choice;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, LINE_H, Workbook, colors, controls, dialog, dictionaries, widgets};
use crate::ribbon::display::Mode;
use crate::state::BookSettings;

actions!(zcel, [OpenOptions]);

/// Excel's dialog is 826 wide; its list of categories 139 and 606 high,
/// each category 27 with its name 13 in.
const DIALOG_W: f32 = 826.;
const LIST_W: f32 = 139.;
const LIST_H: f32 = 606.;
const CATEGORY_H: f32 = 27.;
const CATEGORY_PAD: f32 = 13.;
/// How far a section's controls stand in from its rule, and the room a
/// row of them takes.
const SECTION_INDENT: f32 = 13.;
const ROW_H: f32 = 25.;
/// Width of the labels before a column of fields, and of the fields.
const LABEL_W: f32 = 150.;
const COMBO_W: f32 = 220.;
const SPIN_W: f32 = 70.;
const DIALOG_CONTEXT: &str = "OptionsDialog";

/// A category of the dialog: those of Excel's that zcel has a setting
/// under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Category {
    #[default]
    General,
    Formulas,
    Proofing,
    Save,
    Advanced,
}

impl Category {
    pub(super) const ALL: [Category; 5] = [
        Self::General,
        Self::Formulas,
        Self::Proofing,
        Self::Save,
        Self::Advanced,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Formulas => "Formulas",
            Self::Proofing => "Proofing",
            Self::Save => "Save",
            Self::Advanced => "Advanced",
        }
    }

    /// The sentence at the head of its page.
    fn summary(self) -> &'static str {
        match self {
            Self::General => "General options for working with zcel.",
            Self::Formulas => "Change options related to formula calculation and language.",
            Self::Proofing => "Change how zcel corrects and formats your text.",
            Self::Save => "Customize how workbooks are saved.",
            Self::Advanced => "Advanced options for working with zcel.",
        }
    }
}

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    UserName,
    Iterations,
    Change,
    Minutes,
}

/// The most iterations Excel takes, and the bounds of its AutoRecover
/// interval in minutes.
const MAX_ITERATIONS: u32 = 32_767;
const MINUTES: (u32, u32) = (1, 120);

/// The dialog, open: every setting as it stands in it.
pub(super) struct OptionsDialog {
    pub(super) category: Category,
    /// "User name": who new workbooks, notes and comments are by.
    pub(super) user_name: TextBuffer,
    pub(super) theme: Choice,
    pub(super) ribbon: Mode,
    /// The formula language, `None` to follow the system's.
    pub(super) language: Option<FormulaLocale>,
    pub(super) automatic: bool,
    pub(super) iterative: bool,
    pub(super) iterations: TextBuffer,
    pub(super) change: TextBuffer,
    pub(super) autorecover: bool,
    pub(super) minutes: TextBuffer,
    /// "Use GetPivotData functions for PivotTable references".
    pub(super) pivot_formulas: bool,
    /// The buttons at cells pasted or filled, and at cells inserted.
    pub(super) paste_button: bool,
    pub(super) insert_button: bool,
    pub(super) quick_button: bool,
    /// "R1C1 reference style", "Set precision as displayed" and "Use
    /// 1904 date system".
    pub(super) book: BookSettings,
    pub(super) errors: ErrorCheckOptions,
    /// Reset Ignored Errors was pressed.
    pub(super) reset_ignored: bool,
    pub(super) show_formulas: bool,
    pub(super) page_breaks: bool,
    pub(super) gridlines: bool,
    pub(super) headings: bool,
    pub(super) zeros: bool,
    pub(super) formula_bar: bool,
    /// "Extend data range formats and formulas".
    pub(super) extend: bool,
    /// "When correcting spelling".
    pub(super) spelling: super::spelling::SpellingChoices,
    /// The field with the caret.
    field: Option<Field>,
    error: Option<String>,
    /// Just opened: the keyboard starts on the list of categories.
    opening: bool,
}

/// What the dialog's text fields read as.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Numbers {
    pub iterations: u32,
    pub change: f64,
    pub minutes: u32,
}

impl OptionsDialog {
    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::UserName => &self.user_name,
            Field::Iterations => &self.iterations,
            Field::Change => &self.change,
            Field::Minutes => &self.minutes,
        }
    }

    fn text_mut(&mut self, field: Field) -> &mut TextBuffer {
        match field {
            Field::UserName => &mut self.user_name,
            Field::Iterations => &mut self.iterations,
            Field::Change => &mut self.change,
            Field::Minutes => &mut self.minutes,
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.field.map(|f| self.text_mut(f))
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.field.map(|f| self.text_of(f))
    }

    /// The category a field is on.
    fn category_of(field: Field) -> Category {
        match field {
            Field::UserName => Category::General,
            Field::Iterations | Field::Change => Category::Formulas,
            Field::Minutes => Category::Save,
        }
    }

    /// Shows `category`; a field of the page left is no longer current.
    fn show(&mut self, category: Category) {
        self.category = category;
        self.field = None;
    }

    /// The numbers typed, or which is wrong and on which page: the
    /// iterations a whole number from 1 to 32767, the change a number
    /// not below 0, the minutes a whole number from 1 to 120, as Excel
    /// takes them.
    pub(super) fn numbers(&self) -> Result<Numbers, (Field, String)> {
        let whole = |field: Field, (min, max): (u32, u32), what: &str| {
            self.text_of(field)
                .text()
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .ok_or_else(|| {
                    (
                        field,
                        format!("{what} must be a whole number from {min} to {max}."),
                    )
                })
        };
        let iterations = whole(Field::Iterations, (1, MAX_ITERATIONS), "Maximum Iterations")?;
        let change = self
            .change
            .text()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|c| c.is_finite() && *c >= 0.)
            .ok_or_else(|| {
                (
                    Field::Change,
                    "Maximum Change must be a number that is not negative.".to_owned(),
                )
            })?;
        let minutes = whole(Field::Minutes, MINUTES, "The AutoRecover interval")?;
        Ok(Numbers {
            iterations,
            change,
            minutes,
        })
    }

    /// Steps a spin box's number by one, within its bounds; text that is
    /// no number becomes the least.
    fn step(&mut self, field: Field, up: bool) {
        let (min, max) = match field {
            Field::Iterations => (1, MAX_ITERATIONS),
            Field::Minutes => MINUTES,
            Field::Change | Field::UserName => return,
        };
        let now = self.text_of(field).text().trim().parse::<u32>().ok();
        let next = match now {
            Some(n) if up => n.saturating_add(1),
            Some(n) => n.saturating_sub(1),
            None => min,
        }
        .clamp(min, max);
        let buffer = self.text_mut(field);
        *buffer = TextBuffer::new(next.to_string());
        buffer.select_all();
    }
}

pub(super) struct OptionsUi {
    pub(super) dialog: Option<OptionsDialog>,
    pub(super) focus: FocusHandle,
}

impl OptionsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

/// The settings as commands, for the title bar's search box: what could
/// be picked from a menu before the dialog held it.
pub(super) fn command_items() -> Vec<MenuItem> {
    vec![
        settings::office_theme_menu(),
        settings::formula_language_menu(),
        super::breaks::menu_item(),
    ]
}

/// The formula languages offered: the system's first, then each one
/// zcel knows.
fn languages() -> Vec<(SharedString, Option<FormulaLocale>)> {
    let system = settings::system_formula_locale();
    std::iter::once((
        SharedString::from(format!("Use system setting ({})", system.name())),
        None,
    ))
    .chain(
        FormulaLocale::ALL
            .into_iter()
            .map(|l| (SharedString::from(l.name()), Some(l))),
    )
    .collect()
}

impl Workbook {
    pub(super) fn options_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &OpenOptions, window, cx| {
            this.open_options(window, cx);
        }))
    }

    /// File > Options. From the backstage the view closes first, as
    /// Excel's does once the dialog is answered.
    pub(super) fn open_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backstage_open() {
            self.close_backstage(window, cx);
        }
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        self.close_menu(cx);
        self.ribbon_ran(cx);
        let calc = self.state.calc_settings();
        let recover = settings::autorecover();
        self.options.dialog = Some(OptionsDialog {
            category: Category::General,
            user_name: TextBuffer::new(crate::state::account_name().unwrap_or_default()),
            theme: settings::office_theme(),
            ribbon: self.ribbon_mode(),
            language: settings::formula_choice_in_force(),
            automatic: calc.automatic,
            iterative: calc.iterative,
            iterations: TextBuffer::new(calc.max_iterations.to_string()),
            change: TextBuffer::new(zcel_core::format_general(calc.max_change)),
            autorecover: recover.on,
            minutes: TextBuffer::new(recover.minutes.to_string()),
            pivot_formulas: self.state.pivot_formulas(),
            paste_button: self.helpers.paste,
            insert_button: self.helpers.insert,
            quick_button: self.quick.button,
            book: self.state.book_settings(),
            errors: self.state.error_options(),
            reset_ignored: false,
            show_formulas: self.state.show_formulas(),
            page_breaks: self.page_breaks.shown,
            gridlines: self.state.show_gridlines(),
            headings: self.state.show_headings(),
            zeros: self.state.show_zeros(),
            formula_bar: self.formula_bar.shown,
            extend: self.state.autocorrect().extend,
            spelling: self.spelling.clone(),
            field: None,
            error: None,
            opening: true,
        });
        window.focus(&self.options.focus, cx);
        cx.notify();
    }

    /// The dialog on the category `word` names (a debug start-up check).
    pub(super) fn open_options_on(
        &mut self,
        word: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_options(window, cx);
        if let Some(category) = Category::ALL
            .into_iter()
            .find(|c| c.label().eq_ignore_ascii_case(word.trim()))
        {
            self.edit_options(cx, |d| d.show(category));
        }
    }

    pub(super) fn close_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.options.dialog = None;
        window.focus(&self.focus, cx);
        self.resume_spelling(window, cx);
        cx.notify();
    }

    fn edit_options(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut OptionsDialog)) {
        if let Some(d) = &mut self.options.dialog {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    /// OK. Before precision as displayed takes digits from the workbook's
    /// numbers Excel warns; without a yes the dialog stays as it was.
    fn accept_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rounds = |d: &OptionsDialog| d.book.as_displayed && d.numbers().is_ok();
        if self.state.book_settings().as_displayed
            || !self.options.dialog.as_ref().is_some_and(rounds)
        {
            self.apply_options(window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "Data will permanently lose accuracy.",
            Some(
                "Numbers typed in this workbook are rounded to what their cells show. Undo brings \
                 them back only until the workbook is closed.",
            ),
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, window, cx| wb.apply_options(window, cx));
            }
        })
        .detach();
    }

    /// Every setting that changed is put in force, each through what
    /// set it before the dialog did. A number that does not read stops
    /// it, on the page of its field.
    fn apply_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.options.dialog.as_ref() else {
            return;
        };
        let numbers = match d.numbers() {
            Ok(numbers) => numbers,
            Err((field, error)) => {
                self.edit_options(cx, |d| {
                    d.show(OptionsDialog::category_of(field));
                    d.field = Some(field);
                    d.text_mut(field).select_all();
                });
                if let Some(d) = &mut self.options.dialog {
                    d.error = Some(error);
                }
                self.dialog_keys.enter_field();
                return;
            }
        };
        let Some(d) = self.options.dialog.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        let name = d.user_name.text().trim();
        if name != crate::state::account_name().unwrap_or_default() {
            settings::set_user_name(name);
        }
        if d.theme != settings::office_theme() {
            settings::set_office_theme(d.theme, cx);
        }
        if d.language != settings::formula_choice_in_force() {
            settings::set_formula_language(d.language.map(FormulaLocale::tag), cx);
        }
        if d.ribbon != self.ribbon_mode() {
            self.set_ribbon_mode(d.ribbon, window, cx);
        }
        let recover = AutoRecover {
            on: d.autorecover,
            minutes: numbers.minutes,
        };
        if recover != settings::autorecover() {
            settings::set_autorecover(recover);
        }
        let buttons = (d.paste_button, d.insert_button);
        if buttons != (self.helpers.paste, self.helpers.insert) {
            (self.helpers.paste, self.helpers.insert) = buttons;
            settings::set_helper_buttons(buttons, cx);
        }
        if d.quick_button != self.quick.button {
            self.quick.button = d.quick_button;
            settings::set_quick_analysis_button(d.quick_button, cx);
        }
        if d.pivot_formulas != self.state.pivot_formulas() {
            self.state.set_pivot_formulas(d.pivot_formulas);
            settings::set_pivot_formulas(d.pivot_formulas, cx);
        }
        if d.errors != self.state.error_options() {
            self.state.set_error_options(d.errors);
            settings::set_error_checks(d.errors, cx);
        }
        if d.extend != self.state.autocorrect().extend {
            let mut options = self.state.autocorrect().clone();
            options.extend = d.extend;
            self.put_autocorrect(options, cx);
        }
        if d.spelling != self.spelling {
            self.put_spelling(d.spelling.clone(), cx);
        }
        self.page_breaks.shown = d.page_breaks;
        self.show_formula_bar(d.formula_bar, window, cx);
        let calc = CalcSettings {
            automatic: d.automatic,
            iterative: d.iterative,
            max_iterations: numbers.iterations,
            max_change: numbers.change,
            // What the dialog does not show stays as the book has it
            // ("automatic except for data tables").
            ..self.state.calc_settings()
        };
        self.apply(cx, |s| {
            s.set_calc_settings(calc);
            s.set_book_settings(d.book);
            if d.reset_ignored {
                s.reset_ignored_errors();
            }
            if s.show_formulas() != d.show_formulas {
                s.toggle_show_formulas();
            }
            if s.show_gridlines() != d.gridlines {
                s.toggle_gridlines();
            }
            if s.show_headings() != d.headings {
                s.toggle_headings();
            }
            if s.show_zeros() != d.zeros {
                s.toggle_zeros();
            }
        });
        self.resume_spelling(window, cx);
    }

    /// The text of the field `field`, with the caret while it is the
    /// current one; a click enters it.
    fn options_text(
        &self,
        field: Field,
        d: &OptionsDialog,
        active: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Options), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(d.text_of(field).text().to_owned()))
        };
        div().w_full().child(content).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.options.focus, cx);
                let same = this
                    .options
                    .dialog
                    .as_ref()
                    .is_some_and(|d| d.field == Some(field));
                if same {
                    this.text_mouse_down(Surface::Field(TextTarget::Options), event, window, cx);
                } else {
                    this.edit_options(cx, |d| d.field = Some(field));
                }
            }),
        )
    }

    fn options_active(&self, field: Field, d: &OptionsDialog, window: &Window) -> bool {
        d.field == Some(field) && self.options.focus.is_focused(window)
    }

    /// A spin box of the dialog: what is typed is its value, and the
    /// arrows step it.
    fn options_spin(
        &self,
        field: Field,
        name: &str,
        d: &OptionsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.options_active(field, d, window);
        let content = self.options_text(field, d, active, window, cx);
        widgets::spin(
            name,
            d.text_of(field).text(),
            content,
            active,
            SPIN_W,
            cx,
            move |this, _, cx| this.edit_options(cx, |d| d.field = Some(field)),
            move |this, up, _, cx| this.edit_options(cx, |d| d.step(field, up)),
        )
    }

    /// A row of a section: a label and, in a column beside it, a field.
    fn options_row(label: &str, control: Stateful<Div>) -> Div {
        div()
            .min_h(px(ROW_H))
            .flex()
            .items_center()
            .child(dialog::label(label).w(px(LABEL_W)))
            .child(control)
    }

    /// A row that is one control: a checkbox, a set of radio buttons.
    fn options_line(control: impl IntoElement) -> Div {
        div().min_h(px(ROW_H)).flex().items_center().child(control)
    }

    /// The controls of a section, in from its rule.
    fn options_section(rows: impl IntoIterator<Item = Div>) -> Div {
        div()
            .pl(px(SECTION_INDENT))
            .pt(px(tokens::SPACE_8))
            .pb(px(tokens::SPACE_8))
            .flex()
            .flex_col()
            .children(rows)
    }

    /// A row of a label and a plain text field `width` wide.
    fn options_field(
        &self,
        field: Field,
        (label, name, width): (&str, &'static str, f32),
        d: &OptionsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.options_active(field, d, window);
        let el = self.options_text(field, d, active, window, cx);
        let text = d.text_of(field).text();
        let el = dialog::field(el, name, text, false, active, cx, move |this, _, cx| {
            this.edit_options(cx, |d| d.field = Some(field));
        });
        div()
            .min_h(px(ROW_H))
            .flex()
            .items_center()
            .child(dialog::label(label).w(px(LABEL_W)))
            .child(controls::text_field(el, active, false).w(px(width)))
    }

    fn options_general(&self, d: &OptionsDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let modes = [Mode::Always, Mode::TabsOnly, Mode::FullScreen];
        let ribbon = widgets::combo(
            "Show the ribbon",
            &modes.map(|m| SharedString::from(m.label())),
            modes.iter().position(|m| *m == d.ribbon),
            &[],
            COMBO_W,
            cx,
            move |this, i, _, cx| {
                if let Some(mode) = modes.get(i).copied() {
                    this.edit_options(cx, |d| d.ribbon = mode);
                }
            },
        );
        let themes = [
            ("Use system setting", Choice::System),
            ("White", Choice::Light),
            ("Black", Choice::Dark),
        ];
        // A theme the environment asked for that is no setting (the
        // contrast set) is shown as the system's.
        let theme_at = themes.iter().position(|(_, t)| *t == d.theme).unwrap_or(0);
        let theme = widgets::combo(
            "Office Theme",
            &themes.map(|(name, _)| SharedString::from(name)),
            Some(theme_at),
            &[],
            COMBO_W,
            cx,
            move |this, i, _, cx| {
                if let Some((_, theme)) = themes.get(i).copied() {
                    this.edit_options(cx, |d| d.theme = theme);
                }
            },
        );
        let quick = dialog::checkbox(
            "Show &Quick Analysis options on selection",
            d.quick_button,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.quick_button ^= true),
        );
        div()
            .flex()
            .flex_col()
            .child(dialog::section("User Interface options"))
            .child(Self::options_section([
                Self::options_row("Show the &ribbon:", ribbon),
                div().child(quick),
            ]))
            .child(dialog::section("Personalize your copy of zcel"))
            .child(Self::options_section([
                self.options_field(
                    Field::UserName,
                    ("&User name:", "User name", COMBO_W),
                    d,
                    window,
                    cx,
                ),
                Self::options_row("Office &Theme:", theme),
            ]))
    }

    fn options_formulas(&self, d: &OptionsDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let mode = dialog::group(
            "Workbook Calculation",
            [
                dialog::choice("&Automatic", d.automatic, cx, |this, _, cx| {
                    this.edit_options(cx, |d| d.automatic = true);
                }),
                dialog::choice("&Manual", !d.automatic, cx, |this, _, cx| {
                    this.edit_options(cx, |d| d.automatic = false);
                }),
            ],
        );
        let iterative = dialog::checkbox(
            "Enable &iterative calculation",
            d.iterative,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.iterative ^= true),
        );
        let iterations = self.options_spin(Field::Iterations, "Maximum Iterations", d, window, cx);
        let iterations = Self::options_row("Ma&ximum Iterations:", iterations);
        let change = ("Maximum &Change:", "Maximum Change", SPIN_W);
        let change = self.options_field(Field::Change, change, d, window, cx);
        let names = languages();
        let labels: Vec<SharedString> = names.iter().map(|(n, _)| n.clone()).collect();
        let at = names.iter().position(|(_, l)| *l == d.language);
        let language = widgets::combo(
            "Formula language",
            &labels,
            at,
            &[],
            COMBO_W,
            cx,
            move |this, i, _, cx| {
                if let Some((_, language)) = names.get(i).cloned() {
                    this.edit_options(cx, |d| d.language = language);
                }
            },
        );
        let pivot_formulas = dialog::checkbox(
            "Use GetPivotData functions for &PivotTable references",
            d.pivot_formulas,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.pivot_formulas ^= true),
        );
        let r1c1 = d.book.style == RefStyle::R1C1;
        let r1c1 = dialog::checkbox("&R1C1 reference style", r1c1, cx, move |this, _, cx| {
            this.edit_options(cx, |d| {
                d.book.style = if r1c1 { RefStyle::A1 } else { RefStyle::R1C1 };
            });
        });
        div()
            .flex()
            .flex_col()
            .child(dialog::section("Calculation options"))
            .child(Self::options_section([
                Self::options_row("Workbook Calculation", mode),
                Self::options_line(iterative),
                iterations.pl(px(tokens::SPACE_16)),
                change.pl(px(tokens::SPACE_16)),
            ]))
            .child(dialog::section("Working with formulas"))
            .child(Self::options_section([
                Self::options_line(r1c1),
                Self::options_row("Formula &language:", language),
                Self::options_line(
                    div()
                        .text_color(colors::fg3())
                        .child("The language function names and separators are typed and shown in. Files keep formulas in one form whatever it is."),
                ),
                Self::options_line(pivot_formulas),
            ]))
            .child(dialog::section("Error Checking"))
            .child(self.options_error_checking(d, cx))
            .child(dialog::section("Error checking rules"))
            .child(Self::options_error_rules(d, cx))
    }

    fn options_error_checking(&self, d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        let background = dialog::checkbox(
            "Enable &background error checking",
            d.errors.background,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.errors.background ^= true),
        );
        let any = !self
            .state
            .book
            .ignored_errors(self.state.sheet())
            .is_empty();
        let reset = if any && !d.reset_ignored {
            dialog::button("Reset I&gnored Errors", cx, |this, _, cx| {
                this.edit_options(cx, |d| d.reset_ignored = true);
            })
        } else {
            dialog::disabled_button("Reset I&gnored Errors")
        };
        Self::options_section([Self::options_line(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_between()
                .child(background)
                .child(reset),
        )])
    }

    /// A checkbox for each rule zcel has. Excel's "Data entered in a
    /// table is invalid" is left out: the engine marks nothing by it.
    fn options_error_rules(d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        let rules = ErrorCheck::ALL
            .into_iter()
            .filter(|check| *check != ErrorCheck::TableValidation)
            .map(|check| {
                let on = d.errors.checks(check);
                Self::options_line(dialog::checkbox(
                    check.label(),
                    on,
                    cx,
                    move |this, _, cx| {
                        this.edit_options(cx, |d| d.errors.set(check, !on));
                    },
                ))
            })
            .collect::<Vec<_>>();
        Self::options_section(rules)
    }

    fn options_proofing(d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        let mut check = |label: &'static str, flag: fn(&mut SpellingOptions) -> &mut bool| {
            let on = *flag(&mut d.spelling.options.clone());
            Self::options_line(dialog::checkbox(label, on, cx, move |this, _, cx| {
                this.edit_options(cx, |d| *flag(&mut d.spelling.options) ^= true);
            }))
        };
        let checks = [
            check("Ignore words in &UPPERCASE", |o| &mut o.ignore_uppercase),
            check("Ignore words that contain num&bers", |o| {
                &mut o.ignore_numbers
            }),
            check("Ignore Internet and &file addresses", |o| {
                &mut o.ignore_addresses
            }),
            check("Flag &repeated words", |o| &mut o.flag_repeated),
            check("Suggest from ma&in dictionary only", |o| &mut o.main_only),
        ];
        let custom = dialog::button("&Custom Dictionary...", cx, Self::open_custom_dictionary);
        let languages = dictionaries::languages();
        let names: Vec<SharedString> = languages.iter().map(|l| l.name.clone()).collect();
        let language = Self::options_row(
            "Dic&tionary language:",
            widgets::combo(
                "Dictionary language",
                &names,
                Some(dictionaries::place_of(&d.spelling.language)),
                &[],
                COMBO_W,
                cx,
                move |this, i, _, cx| {
                    this.edit_options(cx, |d| d.spelling.language.clone_from(&languages[i].code));
                },
            ),
        );
        let button = dialog::button("&AutoCorrect Options...", cx, Self::open_autocorrect);
        div()
            .flex()
            .flex_col()
            .child(dialog::section("AutoCorrect options"))
            .child(Self::options_section([Self::options_line(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_8))
                    .child("Change how zcel corrects and formats text as you type:")
                    .child(button),
            )]))
            .child(dialog::section("When correcting spelling"))
            .child(
                Self::options_section(checks)
                    .child(Self::options_line(custom))
                    .child(language),
            )
    }

    fn options_save(&self, d: &OptionsDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let on = dialog::checkbox(
            "Save &AutoRecover information every",
            d.autorecover,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.autorecover ^= true),
        );
        let minutes = self.options_spin(Field::Minutes, "Minutes", d, window, cx);
        let place = super::recent::config_dir()
            .map(|d| d.join("recovery").display().to_string())
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .child(dialog::section("Save workbooks"))
            .child(Self::options_section([
                div()
                    .min_h(px(ROW_H))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_8))
                    .child(on)
                    .child(minutes)
                    .child("minutes"),
                Self::options_line(div().text_color(colors::fg3()).child(
                    "Unsaved changes are kept in a recovery copy, opened again after a crash.",
                )),
                div()
                    .min_h(px(ROW_H))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(px(LABEL_W))
                            .flex_none()
                            .child("AutoRecover file location:"),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(colors::fg2())
                            .child(SharedString::from(place)),
                    ),
            ]))
    }

    /// The head of a section that is about one sheet or workbook only,
    /// which it names.
    fn options_scope(label: &'static str, name: String) -> Div {
        div()
            .mt_2()
            .pb_1()
            .border_b_1()
            .border_color(colors::stroke1())
            .flex()
            .gap(px(tokens::SPACE_6))
            .child(div().semibold().child(label))
            .child(SharedString::from(name))
    }

    fn options_advanced(&self, d: &OptionsDialog, cx: &mut Context<Self>) -> Div {
        let sheet = self.state.book.sheet_name(self.state.sheet()).to_owned();
        let book = self.display_name();
        let formulas = dialog::checkbox(
            "Show fo&rmulas in cells instead of their calculated results",
            d.show_formulas,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.show_formulas ^= true),
        );
        let breaks = dialog::checkbox("Show page brea&ks", d.page_breaks, cx, |this, _, cx| {
            this.edit_options(cx, |d| d.page_breaks ^= true)
        });
        let gridlines = dialog::checkbox("Show gri&dlines", d.gridlines, cx, |this, _, cx| {
            this.edit_options(cx, |d| d.gridlines ^= true)
        });
        let formula_bar =
            dialog::checkbox("Show &formula bar", d.formula_bar, cx, |this, _, cx| {
                this.edit_options(cx, |d| d.formula_bar ^= true)
            });
        let headings = dialog::checkbox(
            "Show row and column &headers",
            d.headings,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.headings ^= true),
        );
        let zeros = dialog::checkbox(
            "Show a &zero in cells that have zero value",
            d.zeros,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.zeros ^= true),
        );
        let extend = dialog::checkbox(
            "Extend data range formats and formu&las",
            d.extend,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.extend ^= true),
        );
        let paste_button = dialog::checkbox(
            "&Show Paste Options button when content is pasted",
            d.paste_button,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.paste_button ^= true),
        );
        let insert_button = dialog::checkbox(
            "Show &Insert Options buttons",
            d.insert_button,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.insert_button ^= true),
        );
        let displayed = dialog::checkbox(
            "Set &precision as displayed",
            d.book.as_displayed,
            cx,
            |this, _, cx| this.edit_options(cx, |d| d.book.as_displayed ^= true),
        );
        let from_1904 = d.book.dates == DateSystem::From1904;
        let dates = dialog::checkbox(
            "Use 1904 date s&ystem",
            from_1904,
            cx,
            move |this, _, cx| {
                this.edit_options(cx, |d| {
                    d.book.dates = if from_1904 {
                        DateSystem::From1900
                    } else {
                        DateSystem::From1904
                    };
                });
            },
        );
        let lists = dialog::button("Edit Cust&om Lists...", cx, Self::open_custom_lists);
        div()
            .flex()
            .flex_col()
            .child(dialog::section("Editing options"))
            .child(Self::options_section([Self::options_line(extend)]))
            .child(dialog::section("Cut, copy, and paste"))
            .child(Self::options_section([
                Self::options_line(paste_button),
                Self::options_line(insert_button),
            ]))
            .child(dialog::section("Display"))
            .child(Self::options_section([Self::options_line(formula_bar)]))
            .child(Self::options_scope(
                "Display options for this worksheet:",
                sheet,
            ))
            .child(Self::options_section([
                Self::options_line(headings),
                Self::options_line(formulas),
                Self::options_line(breaks),
                Self::options_line(zeros),
                Self::options_line(gridlines),
            ]))
            .child(Self::options_scope("When calculating this workbook:", book))
            .child(Self::options_section([
                Self::options_line(displayed),
                Self::options_line(dates),
            ]))
            .child(dialog::section("General"))
            .child(Self::options_section([Self::options_line(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_8))
                    .child("Create lists for use in sorts and fill sequences:")
                    .child(lists),
            )]))
    }

    pub(super) fn render_options(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.options.dialog.as_ref()?;
        let high = f32::from(window.viewport_size().height);
        // Excel's dialog is 678 high; a smaller window gets a shorter
        // list and page.
        let list_h = LIST_H.min((high - 150.).max(200.));
        let top = ((high - list_h - 72.) / 2.).max(tokens::SPACE_8);
        let on_list = !self.dialog_keys.on_control() || d.opening;
        let list = widgets::list_box("Categories", list_h)
            .w(px(LIST_W))
            .flex_none()
            .bg(colors::bg4());
        let mut rows: Vec<Stateful<Div>> = Category::ALL
            .into_iter()
            .enumerate()
            .map(|(i, category)| {
                let selected = category == d.category;
                widgets::row(
                    i,
                    category.label(),
                    selected,
                    selected && d.field.is_none() && on_list,
                    cx,
                    move |this, _, cx| this.edit_options(cx, |d| d.show(category)),
                )
                .h(px(CATEGORY_H))
                .pl(px(CATEGORY_PAD))
                .when(selected, |row| row.bg(colors::bg2()))
            })
            .collect();
        let on_category = Category::ALL
            .iter()
            .position(|c| *c == d.category)
            .and_then(|i| rows.get_mut(i))
            .and_then(|row| row.interactivity().element_id.clone());
        let list = list.children(rows);
        let body = match d.category {
            Category::General => self.options_general(d, window, cx),
            Category::Formulas => self.options_formulas(d, window, cx),
            Category::Proofing => Self::options_proofing(d, cx),
            Category::Save => self.options_save(d, window, cx),
            Category::Advanced => self.options_advanced(d, cx),
        };
        let page = div()
            .id("options-page")
            .flex_1()
            .min_w_0()
            .h(px(list_h))
            .pl(px(tokens::SPACE_12))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .min_h(px(ROW_H))
                    .flex()
                    .items_center()
                    .child(d.category.summary()),
            )
            .child(body);
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::accept_options),
            dialog::button("Cancel", cx, Self::close_options),
        ]);
        let error = d.error.clone();
        let opening = d.opening;
        let panel = self.text_keys(
            dialog::panel("Options", DIALOG_W, top, window, cx)
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.options.focus)
                .child(div().mt_1().flex().child(list).child(page))
                .children(error.map(|e| {
                    div()
                        .mt_1()
                        .text_color(colors::danger_fg())
                        .child(SharedString::from(e))
                }))
                .child(buttons)
                .on_action(
                    cx.listener(|this, _: &Confirm, window, cx| this.accept_options(window, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_options(window, cx)),
                ),
            TextTarget::Options,
            cx,
        );
        // The dialog opens with the keyboard on its categories.
        if opening {
            if let Some(d) = &mut self.options.dialog {
                d.opening = false;
            }
            if let Some(id) = on_category {
                self.dialog_keys.start_on(id);
                let this = cx.entity();
                cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
            }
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

#[cfg(test)]
mod tests {
    use zcel_core::CellRef;

    use super::*;

    fn dialog() -> OptionsDialog {
        OptionsDialog {
            category: Category::General,
            user_name: TextBuffer::new("Jo"),
            theme: Choice::System,
            ribbon: Mode::Always,
            language: None,
            automatic: true,
            iterative: false,
            iterations: TextBuffer::new("100"),
            change: TextBuffer::new("0.001"),
            autorecover: true,
            minutes: TextBuffer::new("10"),
            pivot_formulas: true,
            paste_button: true,
            insert_button: true,
            quick_button: true,
            book: crate::state::GridState::new(zcel_core::Book::new()).book_settings(),
            errors: ErrorCheckOptions::default(),
            reset_ignored: false,
            show_formulas: false,
            page_breaks: false,
            gridlines: true,
            headings: true,
            zeros: true,
            formula_bar: true,
            extend: true,
            spelling: Default::default(),
            field: None,
            error: None,
            opening: false,
        }
    }

    #[test]
    fn the_fields_read_as_excel_takes_them() {
        let mut d = dialog();
        assert_eq!(
            d.numbers(),
            Ok(Numbers {
                iterations: 100,
                change: 0.001,
                minutes: 10
            })
        );
        d.iterations = TextBuffer::new("0");
        assert_eq!(d.numbers().unwrap_err().0, Field::Iterations);
        d.iterations = TextBuffer::new(" 32767 ");
        d.change = TextBuffer::new("-1");
        assert_eq!(d.numbers().unwrap_err().0, Field::Change);
        d.change = TextBuffer::new("0");
        d.minutes = TextBuffer::new("121");
        assert_eq!(d.numbers().unwrap_err().0, Field::Minutes);
        d.minutes = TextBuffer::new("ten");
        assert_eq!(d.numbers().unwrap_err().0, Field::Minutes);
        d.minutes = TextBuffer::new("120");
        assert_eq!(d.numbers().unwrap().minutes, 120);
    }

    #[test]
    fn a_wrong_number_is_on_the_page_of_its_field() {
        assert_eq!(
            OptionsDialog::category_of(Field::Iterations),
            Category::Formulas
        );
        assert_eq!(
            OptionsDialog::category_of(Field::Change),
            Category::Formulas
        );
        assert_eq!(OptionsDialog::category_of(Field::Minutes), Category::Save);
    }

    /// The user name set in Options is who new notes and workbooks are
    /// by; an empty one is the system's account again.
    #[gpui::test]
    fn the_user_name_signs_what_is_made(cx: &mut gpui::TestAppContext) {
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        let account = crate::state::account_name();
        let set = |vcx: &mut gpui::VisualTestContext, name: &str| {
            vcx.update(|window, cx| {
                wb.update(cx, |wb, cx| {
                    wb.open_options(window, cx);
                    let d = wb.options.dialog.as_mut().expect("the dialog is open");
                    d.user_name = TextBuffer::new(name);
                    wb.apply_options(window, cx);
                });
            });
        };
        set(vcx, " Jo Doe ");
        assert_eq!(crate::state::account_name().as_deref(), Some("Jo Doe"));
        assert_eq!(crate::state::comment_author(), "Jo Doe");
        set(vcx, "");
        assert_eq!(crate::state::account_name(), account);
    }

    #[test]
    fn the_spin_boxes_step_within_their_bounds() {
        let mut d = dialog();
        d.step(Field::Minutes, true);
        assert_eq!(d.minutes.text(), "11");
        d.minutes = TextBuffer::new("120");
        d.step(Field::Minutes, true);
        assert_eq!(d.minutes.text(), "120");
        d.minutes = TextBuffer::new("1");
        d.step(Field::Minutes, false);
        assert_eq!(d.minutes.text(), "1");
        d.iterations = TextBuffer::new("x");
        d.step(Field::Iterations, true);
        assert_eq!(d.iterations.text(), "1");
        // Maximum Change is a plain field.
        d.step(Field::Change, true);
        assert_eq!(d.change.text(), "0.001");
    }

    #[test]
    fn showing_a_category_leaves_the_field_of_the_page_left() {
        let mut d = dialog();
        d.field = Some(Field::Minutes);
        d.show(Category::Advanced);
        assert_eq!(d.category, Category::Advanced);
        assert!(d.buffer_ref().is_none());
    }

    #[test]
    fn the_categories_are_excels_in_excels_order() {
        let labels: Vec<_> = Category::ALL.iter().map(|c| c.label()).collect();
        assert_eq!(
            labels,
            ["General", "Formulas", "Proofing", "Save", "Advanced"]
        );
    }

    #[test]
    fn the_system_language_is_offered_first() {
        let names = languages();
        assert_eq!(names[0].1, None);
        assert!(names[0].0.starts_with("Use system setting ("));
        assert_eq!(names.len(), FormulaLocale::ALL.len() + 1);
    }

    fn open(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::Entity<Workbook>, &mut gpui::VisualTestContext) {
        cx.update(|cx| cx.bind_keys(super::super::key_bindings()));
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            window.focus(&wb.focus, cx);
        });
        (wb, vcx)
    }

    fn on_page(wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext, page: &str) {
        wb.update_in(vcx, |wb, window, cx| wb.open_options_on(page, window, cx));
        vcx.run_until_parked();
    }

    /// Set precision as displayed warns first; Cancel leaves the dialog,
    /// OK rounds, and Undo takes it back.
    #[gpui::test]
    fn the_buttons_at_the_cells_can_be_left_off(cx: &mut gpui::TestAppContext) {
        let (wb, vcx) = open(cx);
        let on = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| (wb.helpers.paste, wb.helpers.insert))
        };
        assert_eq!(on(vcx), (true, true));
        on_page(&wb, vcx, "Advanced");
        vcx.simulate_keystrokes("alt-s enter");
        vcx.run_until_parked();
        assert_eq!(on(vcx), (false, true));
        on_page(&wb, vcx, "Advanced");
        vcx.simulate_keystrokes("alt-s alt-i enter");
        vcx.run_until_parked();
        assert_eq!(on(vcx), (true, false));
    }

    #[gpui::test]
    fn precision_as_displayed_warns_before_it_rounds(cx: &mut gpui::TestAppContext) {
        let (wb, vcx) = open(cx);
        let first = CellRef::new(0, 0);
        wb.update(vcx, |wb, _| {
            wb.state.set_cell(first, "1.26").unwrap();
            wb.state
                .set_number_format(zcel_core::NumberFormat::new("0.0"));
        });
        let held = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.input(first).unwrap().into_owned())
        };
        on_page(&wb, vcx, "Advanced");
        vcx.simulate_keystrokes("alt-p enter");
        vcx.run_until_parked();
        let (question, _) = vcx.pending_prompt().expect("it warns");
        assert_eq!(question, "Data will permanently lose accuracy.");
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.options.dialog.is_some()));
        assert_eq!(held(vcx), "1.26");

        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| {
            wb.options.dialog.is_none() && wb.state.book_settings().as_displayed
        }));
        assert_eq!(held(vcx), "1.3");
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(held(vcx), "1.26");
        assert!(!wb.read_with(vcx, |wb, _| wb.state.book_settings().as_displayed));
    }

    /// The date system and the reference style are set by their boxes,
    /// without a question, and typing then goes in R1C1.
    #[gpui::test]
    fn the_1904_dates_and_r1c1_are_set_by_their_boxes(cx: &mut gpui::TestAppContext) {
        let (wb, vcx) = open(cx);
        on_page(&wb, vcx, "Advanced");
        vcx.simulate_keystrokes("alt-y enter");
        vcx.run_until_parked();
        on_page(&wb, vcx, "Formulas");
        vcx.simulate_keystrokes("alt-r enter");
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt());
        let settings = wb.read_with(vcx, |wb, _| wb.state.book_settings());
        assert_eq!(settings.dates, DateSystem::From1904);
        assert_eq!(settings.style, RefStyle::R1C1);

        // A formula typed, its cell pointed at with an arrow.
        vcx.simulate_input("7");
        vcx.simulate_keystrokes("enter");
        vcx.simulate_input("=");
        vcx.simulate_keystrokes("up");
        vcx.simulate_input("+R1C1");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.formula_text(), "=R[-1]C+R1C1")
        });
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            let input = wb.state.input(CellRef::new(1, 0)).unwrap().into_owned();
            assert_eq!(input, "=A1+$A$1");
            assert_eq!(wb.state.name_box_text(), "R3C1");
        });
        // And by its box again, back to A1.
        on_page(&wb, vcx, "Formulas");
        vcx.simulate_keystrokes("alt-r enter");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.name_box_text()), "A3");
    }
}
