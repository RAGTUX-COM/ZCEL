//! Format Control, the settings of a form control: its Control tab, which
//! differs from kind to kind, Protection and Properties. While it is open the grid
//! can be pressed for the cell link and the input range.

use gpui::{Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::control::{Checked, Control, ControlKind, Picks};
use zcel_core::{Anchor, CellRange, CellRef, DrawingId, Follows, TextBuffer};

use super::dialog_field::{disabled_choice, error_line, heading, labelled, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Drag, Workbook, controls, dialog, widgets};

actions!(zcel, [FormatControl]);

const DIALOG_W: f32 = 340.;
const LABEL_W: f32 = 130.;
const FIELD_W: f32 = 130.;
/// The largest number Excel takes in the dialog.
const MOST: i32 = 30_000;

const NOT_A_NUMBER: &str = "Integer is not valid.";
const OUT_OF_RANGE: &str =
    "Number must be between 0 and 30000. Try again by entering a number in this range.";
const NOT_A_REFERENCE: &str = "Reference is not valid.";
const MIN_ABOVE_MAX: &str = "The minimum value must not be greater than the maximum value.";

/// The boxes of the Control tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Value,
    Min,
    Max,
    Step,
    Page,
    Range,
    Link,
    Lines,
}

impl Field {
    const ALL: [Self; 8] = [
        Self::Value,
        Self::Min,
        Self::Max,
        Self::Step,
        Self::Page,
        Self::Range,
        Self::Link,
        Self::Lines,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Value => "&Current value:",
            Self::Min => "&Minimum value:",
            Self::Max => "Ma&ximum value:",
            Self::Step => "&Incremental change:",
            Self::Page => "&Page change:",
            Self::Range => "Input &range:",
            Self::Link => "Cell &link:",
            Self::Lines => "&Drop down lines:",
        }
    }

    fn of(kind: ControlKind) -> &'static [Self] {
        match kind {
            ControlKind::Check | ControlKind::Option => &[Self::Link],
            ControlKind::List => &[Self::Range, Self::Link],
            ControlKind::Drop => &[Self::Range, Self::Link, Self::Lines],
            ControlKind::Spin => &[Self::Value, Self::Min, Self::Max, Self::Step, Self::Link],
            ControlKind::Scroll => &[
                Self::Value,
                Self::Min,
                Self::Max,
                Self::Step,
                Self::Page,
                Self::Link,
            ],
            _ => &[],
        }
    }

    /// The setting a number goes to.
    fn number(self, control: &mut Control) -> Option<&mut i32> {
        Some(match self {
            Self::Value => &mut control.value,
            Self::Min => &mut control.min,
            Self::Max => &mut control.max,
            Self::Step => &mut control.step,
            Self::Page => &mut control.page,
            Self::Lines => &mut control.lines,
            Self::Range | Self::Link => return None,
        })
    }
}

/// The tabs of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Protection,
    Properties,
    Control,
}

pub(super) struct FormatControlDialog {
    id: DrawingId,
    control: Control,
    anchor: Anchor,
    page: Page,
    texts: [TextBuffer; 8],
    field: Field,
    /// Where cells began to be pointed at.
    pointed: CellRef,
    error: Option<&'static str>,
}

impl FormatControlDialog {
    fn has_control_tab(&self) -> bool {
        !matches!(self.control.kind, ControlKind::Button | ControlKind::Label)
    }

    /// Whether a box of the Control tab has the typing.
    fn typing(&self) -> bool {
        self.page == Page::Control && Field::of(self.control.kind).contains(&self.field)
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.typing().then(|| &mut self.texts[self.field as usize])
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.typing().then(|| &self.texts[self.field as usize])
    }

    fn enter(&mut self, field: Field) {
        self.field = field;
        self.texts[field as usize].select_all();
    }

    pub(super) fn takes_cells(&self) -> bool {
        self.typing() && matches!(self.field, Field::Link | Field::Range)
    }

    /// Puts the cells from where pointing began to `cell` in the current
    /// box; a link is to one.
    pub(super) fn point(&mut self, cell: CellRef, extend: bool) {
        if !self.takes_cells() {
            return;
        }
        if !extend || self.field == Field::Link {
            self.pointed = cell;
        }
        let range = CellRange::new(self.pointed, cell);
        let of = |at: CellRef| format!("${}${}", zcel_core::column_name(at.col), at.row + 1);
        let text = if range.is_single() {
            of(range.start)
        } else {
            format!("{}:{}", of(range.start), of(range.end))
        };
        self.error = None;
        self.texts[self.field as usize] = TextBuffer::new(text);
    }

    /// The control as the boxes have it, or the box that is wrong and why.
    fn read(
        &self,
        formula: impl Fn(&str) -> Option<String>,
    ) -> Result<Control, (Field, &'static str)> {
        let mut control = self.control.clone();
        for field in Field::of(control.kind) {
            let text = self.texts[*field as usize].text().trim();
            if let Some(number) = field.number(&mut control) {
                let typed: i64 = text.parse().map_err(|_| (*field, NOT_A_NUMBER))?;
                *number = i32::try_from(typed)
                    .ok()
                    .filter(|n| (0..=MOST).contains(n))
                    .ok_or((*field, OUT_OF_RANGE))?;
                continue;
            }
            let formula = if text.is_empty() {
                None
            } else {
                Some(formula(text).ok_or((*field, NOT_A_REFERENCE))?)
            };
            if *field == Field::Link {
                control.link = formula;
            } else {
                control.range = formula;
            }
        }
        // Excel's dialog does not take them either, though a file or a
        // macro may have them so.
        if matches!(control.kind, ControlKind::Spin | ControlKind::Scroll)
            && control.min > control.max
        {
            return Err((Field::Min, MIN_ABOVE_MAX));
        }
        Ok(control)
    }
}

impl Workbook {
    pub(super) fn on_format_control_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &FormatControl, window, cx| {
            this.open_format_control(window, cx);
        }))
    }

    /// Format Control for the control selected.
    pub(super) fn open_format_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drawing) = self.state.selected_drawing() else {
            return;
        };
        let (id, anchor) = (drawing.id, drawing.anchor);
        let Some(mut control) = self.state.control(id) else {
            return;
        };
        if control.kind == ControlKind::Option {
            // The group's link is on one of them.
            control.link = self.state.book.control_link(self.state.sheet(), id);
        }
        if !self.state.may_change_drawings() {
            self.apply(cx, |_| {});
            return;
        }
        let texts = Field::ALL.map(|field| {
            TextBuffer::new(match field.number(&mut control) {
                Some(number) => number.to_string(),
                None if field == Field::Link => control.link.clone().unwrap_or_default(),
                None => control.range.clone().unwrap_or_default(),
            })
        });
        let first = Field::of(control.kind).first().copied();
        let mut form = FormatControlDialog {
            id,
            control,
            anchor,
            page: Page::Control,
            texts,
            field: Field::Link,
            pointed: CellRef::new(0, 0),
            error: None,
        };
        if !form.has_control_tab() {
            form.page = Page::Properties;
        }
        if let Some(first) = first {
            form.enter(first);
        }
        self.open_form(Form::Control(Box::new(form)), window, cx);
    }

    fn with_format_control(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut FormatControlDialog),
    ) {
        if let Some(Form::Control(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    /// A press on `cell`, or a drag to it, while the dialog is open.
    pub(super) fn point_format_control(&mut self, cell: CellRef, cx: &mut Context<Self>) {
        let extend = self.drag == Drag::Cells;
        self.with_format_control(cx, |d| d.point(cell, extend));
    }

    fn apply_format_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Control(d)) = &mut self.forms.dialog else {
            return;
        };
        match d.read(|text| self.state.control_formula(text)) {
            Ok(control) => {
                let (id, anchor) = (d.id, d.anchor);
                self.close_form(window, cx);
                self.apply(cx, |s| {
                    s.format_control(id, control, anchor);
                });
            }
            Err((field, why)) => {
                d.page = Page::Control;
                d.enter(field);
                d.error = Some(why);
                self.dialog_keys.enter_field();
                cx.notify();
            }
        }
    }

    pub(super) fn format_control_panel(
        &self,
        d: &FormatControlDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut tabs = Vec::new();
        for (name, page) in [
            ("Protection", Page::Protection),
            ("Properties", Page::Properties),
            ("Control", Page::Control),
        ] {
            if page != Page::Control || d.has_control_tab() {
                tabs.push(widgets::tab(
                    name,
                    d.page == page,
                    cx,
                    move |this, _, cx| {
                        this.with_format_control(cx, |d| d.page = page);
                    },
                ));
            }
        }
        let page = match d.page {
            Page::Protection => Self::control_protection(d, cx),
            Page::Properties => Self::control_properties(d, cx),
            Page::Control => self.control_settings(d, window, cx),
        };
        self.form_panel("Format Control", DIALOG_W, window, cx)
            .child(widgets::tabs("Format Control", tabs))
            .child(widgets::page().child(page))
            .children(error_line(d.error))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_format_control),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_format_control(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    /// The Control tab.
    fn control_settings(
        &self,
        d: &FormatControlDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut page = div().flex().flex_col().gap_1();
        if matches!(d.control.kind, ControlKind::Check | ControlKind::Option) {
            let mixed =
                (d.control.kind == ControlKind::Check).then_some(("Mi&xed", Checked::Mixed));
            let choices = [("&Unchecked", Checked::Off), ("&Checked", Checked::On)]
                .into_iter()
                .chain(mixed)
                .map(|(label, checked)| {
                    let chosen = d.control.checked == checked;
                    dialog::choice(label, chosen, cx, move |this, _, cx| {
                        this.with_format_control(cx, |d| d.control.checked = checked);
                    })
                });
            let choices: Vec<_> = choices.collect();
            page = page
                .child(heading("Value"))
                .child(dialog::group("Value", choices).flex_col().items_start());
        }
        for &field in Field::of(d.control.kind) {
            let label = field.label();
            let text = d.texts[field as usize].text();
            let name = dialog::label(label);
            let (spoken, _) = controls::access_label(label);
            let el = self
                .dialog_field(
                    TextTarget::Form,
                    &spoken,
                    text,
                    d.field == field,
                    false,
                    window,
                    cx,
                    move |this, _, cx| this.with_format_control(cx, |d| d.enter(field)),
                )
                .w(px(FIELD_W));
            page = page.child(row().child(labelled(name, LABEL_W)).child(el));
        }
        if d.control.kind == ControlKind::List {
            let choices = [
                ("&Single", Picks::Single),
                ("Mul&ti", Picks::Multi),
                ("&Extend", Picks::Extended),
            ]
            .map(|(label, picks)| {
                dialog::choice(label, d.control.picks == picks, cx, move |this, _, cx| {
                    this.with_format_control(cx, |d| d.control.picks = picks);
                })
            });
            page = page.child(heading("Selection type")).child(
                dialog::group("Selection type", choices)
                    .flex_col()
                    .items_start(),
            );
        }
        page.child(dialog::checkbox(
            "&3-D shading",
            d.control.shaded,
            cx,
            |this, _, cx| this.with_format_control(cx, |d| d.control.shaded ^= true),
        ))
    }

    /// The Protection tab.
    fn control_protection(d: &FormatControlDialog, cx: &mut Context<Self>) -> Div {
        let locked = dialog::checkbox("&Locked", d.control.locked, cx, |this, _, cx| {
            this.with_format_control(cx, |d| d.control.locked ^= true);
        });
        let text = d.control.kind.locks_text().then(|| {
            dialog::checkbox("Lock &text", d.control.text_locked, cx, |this, _, cx| {
                this.with_format_control(cx, |d| d.control.text_locked ^= true);
            })
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(locked)
            .children(text)
            .child(div().max_w(px(DIALOG_W)).child(
                "Locking has no effect until the sheet is protected without \
                 \u{201c}Edit objects\u{201d} allowed. A locked control can still be used.",
            ))
    }

    /// The Properties tab.
    fn control_properties(d: &FormatControlDialog, cx: &mut Context<Self>) -> Div {
        let follows = match d.anchor {
            Anchor::TwoCell { follows, .. } => Some(follows),
            _ => None,
        };
        let choices: Vec<_> = [
            ("Move and &size with cells", Follows::MoveAndSize),
            ("&Move but don\u{2019}t size with cells", Follows::Move),
            ("&Don\u{2019}t move or size with cells", Follows::Stay),
        ]
        .into_iter()
        .map(|(label, choice): (&'static str, _)| {
            if follows.is_none() {
                return disabled_choice(label, choice == Follows::Stay);
            }
            dialog::choice(label, follows == Some(choice), cx, move |this, _, cx| {
                this.with_format_control(cx, |d| {
                    if let Anchor::TwoCell { follows, size, .. } = &mut d.anchor {
                        (*follows, *size) = (choice, None);
                    }
                });
            })
        })
        .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(heading("Object positioning"))
            .child(
                dialog::group(SharedString::from("Object positioning"), choices)
                    .flex_col()
                    .items_start(),
            )
            .child(dialog::checkbox(
                "&Print object",
                d.control.prints,
                cx,
                |this, _, cx| this.with_format_control(cx, |d| d.control.prints ^= true),
            ))
    }
}
