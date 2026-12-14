//! The Format Cells dialog (Cmd/Ctrl+1): number format with a custom code
//! and a preview, alignment, font, borders per side, fill and protection,
//! with a colour palette and a hex field. Changes wait here until OK
//! applies the ones that differ from the active cell's style, as one
//! undoable step.

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    Border, BorderStyle, CellRange, CellStyle, CellValue, Color, FillPattern, FontFamily, FontSize,
    HAlign, NumberFormat, SheetId, Side, StylePatch, TextBuffer, Underline, VAlign, VertAlign,
};

use super::text_input::{Surface, TextTarget};
use super::{CONTEXT, Cancel, Confirm, LINE_H, Workbook, colors, dialog, primary};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [FormatCells]);

/// Opens Format Cells on `page`, as the dialog launchers of the ribbon's
/// Font and Alignment groups do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FormatCellsOn {
    pub page: Tab,
}

const DIALOG_W: f32 = 560.;
const DIALOG_CONTEXT: &str = "FormatCells";
const FIELD_H: f32 = tokens::CONTROL_H;
const SWATCH: f32 = 18.;

/// The families the Font tab offers, besides the default.
const FAMILIES: [&str; 7] = [
    "Arial",
    "Calibri",
    "Courier New",
    "Georgia",
    "Helvetica",
    "Times New Roman",
    "Verdana",
];
const SIZES: [f32; 12] = [8., 9., 10., 11., 12., 14., 16., 18., 20., 24., 28., 36.];
const SIZE_LABELS: [&str; 12] = [
    "8", "9", "10", "11", "12", "14", "16", "18", "20", "24", "28", "36",
];

/// The palette: ten base colours, each in five shades, then ten standard
/// colours, as other spreadsheets lay them out.
pub(super) const BASES: [u32; 10] = [
    0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5,
    0x70AD47,
];
pub(super) const STANDARD: [u32; 10] = [
    0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060,
    0x7030A0,
];

/// A palette base colour in the shade of row `step`: light bases darken,
/// dark ones lighten, in five steps.
pub(super) fn shade(base: u32, step: usize) -> u32 {
    let luminance = {
        let (r, g, b) = ((base >> 16) & 0xff, (base >> 8) & 0xff, base & 0xff);
        (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.
    };
    let toward = if luminance > 0.5 {
        Color::BLACK
    } else {
        Color::rgb(0xFFFFFF)
    };
    let amount = 1. - 0.18 * step as f32;
    Color::rgb(base).blend(toward, amount).to_rgb()
}

/// Number format presets, as the Number tab's categories.
const CATEGORIES: [(&str, &str); 8] = [
    ("General", ""),
    ("Number", "#,##0.00"),
    ("Currency", "$#,##0.00"),
    ("Percent", "0.00%"),
    ("Scientific", "0.00E+00"),
    ("Date", "yyyy-mm-dd"),
    ("Time", "h:mm:ss"),
    ("Text", "@"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Number,
    Alignment,
    Font,
    Border,
    Fill,
    Protection,
}

impl Tab {
    const ALL: [Self; 6] = [
        Self::Number,
        Self::Alignment,
        Self::Font,
        Self::Border,
        Self::Fill,
        Self::Protection,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Alignment => "Alignment",
            Self::Font => "Font",
            Self::Border => "Border",
            Self::Fill => "Fill",
            Self::Protection => "Protection",
        }
    }

    /// The text field the page draws, if it draws one: the format code on
    /// Number, the colour's hex on the pages with a palette.
    fn field(self) -> Option<Field> {
        match self {
            Self::Number => Some(Field::Code),
            Self::Font | Self::Border | Self::Fill => Some(Field::Hex),
            Self::Alignment | Self::Protection => None,
        }
    }
}

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    /// The number format code.
    Code,
    /// A colour as `RRGGBB`, for the tab's colour.
    Hex,
}

/// What the dialog's OK does with the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Format the selection.
    Selection,
    /// Hand the attributes set back as a conditional format's style.
    Conditional,
    /// Format the characters selected in the text being edited: the Font
    /// tab only, with super- and subscript, as Excel's dialog while a
    /// cell is edited.
    Characters,
}

/// The dialog, open on the selection.
pub(super) struct FormatDialog {
    sheet: SheetId,
    selection: CellRange,
    purpose: Purpose,
    tab: Tab,
    /// The style as it was when the dialog opened.
    original: CellStyle,
    /// The style being built.
    style: CellStyle,
    original_code: String,
    code: TextBuffer,
    hex: TextBuffer,
    field: Field,
    /// The line drawn by the Border tab's side buttons.
    border_style: BorderStyle,
    border_color: Option<Color>,
    error: Option<String>,
    /// Characters raised or lowered, as they were and as set.
    original_script: VertAlign,
    script: VertAlign,
}

impl FormatDialog {
    fn new(sheet: SheetId, selection: CellRange, style: CellStyle, code: &str) -> Self {
        let border_style = Side::ALL
            .iter()
            .find_map(|s| style.borders.get(*s))
            .map_or(BorderStyle::Thin, |b| b.style);
        Self {
            sheet,
            selection,
            purpose: Purpose::Selection,
            tab: Tab::Number,
            original: style,
            style,
            original_code: code.to_owned(),
            code: TextBuffer::new(code),
            hex: TextBuffer::default(),
            field: Field::Code,
            border_style,
            border_color: None,
            error: None,
            original_script: VertAlign::Baseline,
            script: VertAlign::Baseline,
        }
    }

    /// Turns to `tab`, its palette's hex showing the colour it edits. The
    /// format code is current again, so Enter is OK until Tab or a click
    /// enters the hex.
    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.error = None;
        self.hex = TextBuffer::new(
            self.tab_color()
                .map_or_else(String::new, |c| format!("{:06X}", c.to_rgb())),
        );
        self.field = Field::Code;
    }

    /// Whether the current field is drawn on the page, so takes what is
    /// typed; a field another page draws takes nothing.
    fn typing(&self) -> bool {
        self.tab.field() == Some(self.field)
    }

    /// The current field's text, while the page draws it.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        if !self.typing() {
            return None;
        }
        Some(match self.field {
            Field::Code => &mut self.code,
            Field::Hex => &mut self.hex,
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        if !self.typing() {
            return None;
        }
        Some(match self.field {
            Field::Code => &self.code,
            Field::Hex => &self.hex,
        })
    }

    /// The colour the current tab's palette edits.
    fn tab_color(&self) -> Option<Color> {
        match self.tab {
            Tab::Font => self.style.font_color,
            Tab::Fill => self.style.fill,
            Tab::Border => self.border_color,
            _ => None,
        }
    }

    fn set_tab_color(&mut self, color: Option<Color>) {
        match self.tab {
            Tab::Font => self.style.font_color = color,
            Tab::Fill => {
                self.style.fill = color;
                if color.is_some() && self.style.fill_pattern != FillPattern::Solid {
                    self.style.fill_pattern = FillPattern::Solid;
                    self.style.fill_background = None;
                }
            }
            Tab::Border => {
                self.border_color = color;
                // Sides already drawn take the new colour.
                for side in Side::ALL {
                    if let Some(mut b) = self.style.borders.get(side) {
                        b.color = color;
                        self.style.borders.set(side, Some(b));
                    }
                }
            }
            _ => {}
        }
        self.hex =
            TextBuffer::new(color.map_or_else(String::new, |c| format!("{:06X}", c.to_rgb())));
        self.error = None;
    }

    /// Reads the hex field into the tab's colour.
    fn apply_hex(&mut self) {
        let text = self.hex.text().trim().trim_start_matches('#').to_owned();
        if text.is_empty() {
            self.set_tab_color(None);
            return;
        }
        match Color::from_hex(&text) {
            Some(c) => self.set_tab_color(Some(c)),
            None => {
                self.error = Some(format!(
                    "\u{201c}{text}\u{201d} is not a colour: type six hex digits, as in 1F75FE"
                ))
            }
        }
    }

    /// Toggles the border on `side`: off if it has the current line, else
    /// the current line.
    fn toggle_side(&mut self, side: Side) {
        let line = Border {
            style: self.border_style,
            color: self.border_color,
        };
        let now = self.style.borders.get(side);
        self.style
            .borders
            .set(side, if now == Some(line) { None } else { Some(line) });
    }

    /// The style attributes that changed, as a patch.
    fn patch(&self) -> StylePatch {
        let (from, to) = (&self.original, &self.style);
        let mut p = StylePatch::default();
        macro_rules! diff {
            ($($f:ident),* $(,)?) => {
                $(if from.$f != to.$f { p.$f = Some(to.$f); })*
            };
        }
        diff!(
            font_family,
            font_size,
            bold,
            italic,
            underline,
            strikethrough,
            font_color,
            h_align,
            v_align,
            wrap,
            shrink,
            unlocked,
            formula_hidden,
            indent,
            rotation,
        );
        if from.fill != to.fill
            || from.fill_pattern != to.fill_pattern
            || from.fill_background != to.fill_background
        {
            p.fill = Some(to.fill);
            p.fill_pattern = Some(to.fill_pattern);
            p.fill_background = Some(to.fill_background);
        }
        if from.borders.left != to.borders.left {
            p.left = Some(to.borders.left);
        }
        if from.borders.right != to.borders.right {
            p.right = Some(to.borders.right);
        }
        if from.borders.top != to.borders.top {
            p.top = Some(to.borders.top);
        }
        if from.borders.bottom != to.borders.bottom {
            p.bottom = Some(to.borders.bottom);
        }
        if from.borders.diagonal != to.borders.diagonal {
            p.diagonal = Some(to.borders.diagonal);
        }
        p
    }
}

pub(super) struct FormatCellsUi {
    pub(super) dialog: Option<FormatDialog>,
    pub(super) focus: FocusHandle,
}

impl FormatCellsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(primary("1"), FormatCells, Some(CONTEXT))]
}

pub(super) fn menu_item() -> MenuItem {
    MenuItem::action("Format Cells…", FormatCells)
}

impl Workbook {
    pub(super) fn open_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // While text is edited the dialog formats its characters.
        if let Some(font) = self.state.entry_font() {
            let style = font.over(&self.state.style_at(self.state.active()));
            let mut d = FormatDialog::new(self.state.sheet(), self.state.selection(), style, "");
            d.purpose = Purpose::Characters;
            d.show(Tab::Font);
            d.original_script = font.vert_align;
            d.script = font.vert_align;
            self.format_cells.dialog = Some(d);
            window.focus(&self.format_cells.focus, cx);
            cx.notify();
            return;
        }
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let active = self.state.active();
        let style = self.state.style_at(active);
        let code = self
            .state
            .format_at(active)
            .map_or("", NumberFormat::code)
            .to_owned();
        self.format_cells.dialog = Some(FormatDialog::new(
            self.state.sheet(),
            self.state.selection(),
            style,
            &code,
        ));
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    /// Opens the dialog as [`FormatCells`] does, turned to `page`. While
    /// text is edited the dialog has its Font page alone and stays on it.
    pub(super) fn open_format_cells_on(
        &mut self,
        page: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_format_cells(window, cx);
        if let Some(d) = &mut self.format_cells.dialog
            && d.purpose == Purpose::Selection
        {
            d.show(page);
        }
    }

    /// Opens the dialog to build a conditional format's style, starting
    /// from `initial`; OK hands the attributes set to
    /// [`Workbook::take_conditional_format`].
    pub(super) fn open_format_for_rule(
        &mut self,
        initial: &StylePatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut style = CellStyle::default();
        initial.apply(&mut style);
        let mut d = FormatDialog::new(self.state.sheet(), self.state.selection(), style, "");
        d.original = CellStyle::default();
        d.purpose = Purpose::Conditional;
        d.show(Tab::Font);
        self.format_cells.dialog = Some(d);
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    fn close_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.format_cells.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// OK: applies what changed, style and number format together as
    /// one undo step.
    fn apply_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.format_cells.dialog.take() else {
            return;
        };
        if d.field == Field::Hex {
            d.apply_hex();
            if d.error.is_some() {
                self.format_cells.dialog = Some(d);
                cx.notify();
                return;
            }
        }
        let patch = d.patch();
        if d.purpose == Purpose::Characters {
            let script = (d.script != d.original_script).then_some(d.script);
            self.close_format_cells(window, cx);
            self.update(cx, |s| {
                s.format_entry_characters(&patch, script);
            });
            return;
        }
        if d.purpose == Purpose::Conditional {
            self.close_format_cells(window, cx);
            self.take_conditional_format(patch, window, cx);
            return;
        }
        let code = d.code.text().trim().to_owned();
        let format = if code != d.original_code {
            Some(if code.is_empty() || code.eq_ignore_ascii_case("general") {
                NumberFormat::general()
            } else {
                NumberFormat::new(code)
            })
        } else {
            None
        };
        self.close_format_cells(window, cx);
        self.update(cx, |s| {
            let undo_len = s.undo_len();
            if !patch.is_empty() {
                s.set_style(patch);
            }
            if let Some(format) = format {
                s.set_number_format(format);
            }
            s.merge_changes_since(undo_len);
        });
    }

    fn edit_format_cells(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut FormatDialog)) {
        if let Some(d) = &mut self.format_cells.dialog {
            f(d);
            cx.notify();
        }
    }

    #[track_caller]
    fn fc_choice<T: PartialEq + Copy + 'static>(
        label: &'static str,
        value: T,
        current: T,
        cx: &mut Context<Self>,
        set: impl Fn(&mut FormatDialog, T) + 'static,
    ) -> Stateful<Div> {
        dialog::choice(label, value == current, cx, move |this, _, cx| {
            this.edit_format_cells(cx, |d| set(d, value));
        })
    }

    #[track_caller]
    fn fc_check(
        label: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut FormatDialog) + 'static,
    ) -> Stateful<Div> {
        dialog::checkbox(label, checked, cx, move |this, _, cx| {
            this.edit_format_cells(cx, &toggle);
        })
    }

    fn fc_row(label: &'static str) -> Div {
        div()
            .min_h(px(FIELD_H))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(80.))
                    .flex_none()
                    .text_color(colors::fg3())
                    .child(label),
            )
    }

    /// A text field of the dialog.
    fn fc_field(
        &self,
        field: Field,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = d.field == field && self.format_cells.focus.is_focused(window);
        let buffer = match field {
            Field::Code => &d.code,
            Field::Hex => &d.hex,
        };
        let content = if active {
            self.text_view(Surface::Field(TextTarget::FormatCells), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };
        let el = div()
            .flex_1()
            .h(px(FIELD_H - 4.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if active {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.format_cells.focus, cx);
                    let same = this
                        .format_cells
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.field == field);
                    if same {
                        this.text_mouse_down(
                            Surface::Field(TextTarget::FormatCells),
                            event,
                            window,
                            cx,
                        );
                    } else {
                        this.edit_format_cells(cx, |d| d.field = field);
                    }
                }),
            );
        dialog::field(
            el,
            match field {
                Field::Code => "Format code",
                Field::Hex => "Hex",
            },
            buffer.text(),
            false,
            active,
            cx,
            move |this, _, cx| this.edit_format_cells(cx, |d| d.field = field),
        )
    }

    /// The colour palette for the tab's colour, with a "none" button and
    /// the hex field.
    fn fc_palette(
        &self,
        d: &FormatDialog,
        none_label: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let current = d.tab_color();
        let swatch = |rgb: u32, cx: &mut Context<Self>| {
            let chosen = current.is_some_and(|c| c.to_rgb() == rgb);
            div()
                .size(px(SWATCH))
                .radius_medium()
                .bg(gpui::rgb(rgb))
                .border_2()
                .border_color(if chosen {
                    colors::stroke_focus()
                } else {
                    colors::stroke_control()
                })
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.edit_format_cells(cx, |d| d.set_tab_color(Some(Color::rgb(rgb))));
                    }),
                )
        };
        let mut grid = div().flex().flex_col().gap_1();
        for step in 0..5 {
            let mut row = div().flex().gap_1();
            for base in BASES {
                row = row.child(swatch(shade(base, step), cx));
            }
            grid = grid.child(row);
        }
        let mut standard = div().flex().gap_1().mt_1();
        for rgb in STANDARD {
            standard = standard.child(swatch(rgb, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(grid)
            .child(standard)
            .child(
                Self::fc_row("Hex")
                    .child(self.fc_field(Field::Hex, d, window, cx))
                    .child(dialog::button("Apply", cx, |this, _, cx| {
                        this.edit_format_cells(cx, FormatDialog::apply_hex);
                    }))
                    .child(dialog::choice(
                        none_label,
                        current.is_none(),
                        cx,
                        |this, _, cx| {
                            this.edit_format_cells(cx, |d| d.set_tab_color(None));
                        },
                    )),
            )
    }

    fn fc_number_tab(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let code = d.code.text().trim().to_owned();
        let current = CATEGORIES
            .iter()
            .find(|(_, c)| *c == code)
            .map_or("Custom", |(name, _)| *name);
        let categories = CATEGORIES.map(|(name, preset)| {
            dialog::choice(name, name == current, cx, move |this, _, cx| {
                this.edit_format_cells(cx, |d| {
                    d.code = TextBuffer::new(preset);
                    d.field = Field::Code;
                });
            })
        });
        let format = if code.is_empty() {
            NumberFormat::general()
        } else {
            NumberFormat::new(code.clone())
        };
        let system = self.state.book.date_system();
        let sample = match self.state.value(self.state.active()) {
            Some(CellValue::Number(n)) => format.format_in(*n, system),
            Some(CellValue::Text(t)) => t.clone(),
            _ => format.format_in(1234.5, system),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(dialog::group("Category", categories).flex_wrap())
            .child(Self::fc_row("Format code").child(self.fc_field(Field::Code, d, window, cx)))
            .child(
                Self::fc_row("Sample").child(
                    div()
                        .px_2()
                        .py_1()
                        .border_1()
                        .border_color(colors::stroke1())
                        .child(SharedString::from(sample)),
                ),
            )
    }

    fn fc_alignment_tab(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let h = [
            ("General", HAlign::General),
            ("Left", HAlign::Left),
            ("Center", HAlign::Center),
            ("Right", HAlign::Right),
            ("Justify", HAlign::Justify),
            ("Distributed", HAlign::Distributed),
        ]
        .map(|(l, v)| Self::fc_choice(l, v, d.style.h_align, cx, |d, v| d.style.h_align = v));
        let v = [
            ("Top", VAlign::Top),
            ("Center", VAlign::Center),
            ("Bottom", VAlign::Bottom),
        ]
        .map(|(l, v)| Self::fc_choice(l, v, d.style.v_align, cx, |d, v| d.style.v_align = v));
        let indent = format!("{}", d.style.indent);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::fc_row("Horizontal").child(dialog::group("Horizontal", h).flex_wrap()))
            .child(Self::fc_row("Vertical").child(dialog::group("Vertical", v)))
            .child(
                Self::fc_row("Indent")
                    .child(dialog::button("\u{2212}", cx, |this, _, cx| {
                        this.edit_format_cells(cx, |d| {
                            d.style.indent = d.style.indent.saturating_sub(1)
                        });
                    }))
                    .child(SharedString::from(indent))
                    .child(dialog::button("+", cx, |this, _, cx| {
                        this.edit_format_cells(cx, |d| {
                            d.style.indent = (d.style.indent + 1).min(15)
                        });
                    })),
            )
            .child(
                Self::fc_row("").child(
                    div()
                        .flex()
                        .gap_3()
                        .child(Self::fc_check("Wrap text", d.style.wrap, cx, |d| {
                            d.style.wrap ^= true
                        }))
                        .child(Self::fc_check("Shrink to fit", d.style.shrink, cx, |d| {
                            d.style.shrink ^= true
                        })),
                ),
            )
    }

    fn fc_font_tab(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let family_choices: Vec<Stateful<Div>> = std::iter::once(("Default", None))
            .chain(FAMILIES.iter().map(|f| (*f, Some(FontFamily::named(f)))))
            .map(|(label, v)| {
                Self::fc_choice(label, v, d.style.font_family, cx, |d, v| {
                    d.style.font_family = v
                })
            })
            .collect();
        let default_points = self.state.book.default_font().size.points();
        let size_choices: Vec<Stateful<Div>> = SIZES
            .iter()
            .zip(SIZE_LABELS)
            .map(|(s, label)| {
                let v = (*s != default_points).then(|| FontSize::from_points(*s));
                Self::fc_choice(label, v, d.style.font_size, cx, |d, v| {
                    d.style.font_size = v
                })
            })
            .collect();
        // Made in the order they are drawn, which is the order Tab takes
        // them in.
        let style = div()
            .flex()
            .gap_3()
            .child(Self::fc_check("Bold", d.style.bold, cx, |d| {
                d.style.bold ^= true
            }))
            .child(Self::fc_check("Italic", d.style.italic, cx, |d| {
                d.style.italic ^= true
            }))
            .child(Self::fc_check(
                "Strikethrough",
                d.style.strikethrough,
                cx,
                |d| d.style.strikethrough ^= true,
            ));
        let underline = [
            ("None", Underline::None),
            ("Single", Underline::Single),
            ("Double", Underline::Double),
        ]
        .map(|(l, v)| Self::fc_choice(l, v, d.style.underline, cx, |d, v| d.style.underline = v));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::fc_row("Font").child(dialog::group("Font", family_choices).flex_wrap()))
            .child(Self::fc_row("Size").child(dialog::group("Size", size_choices).flex_wrap()))
            .child(Self::fc_row("Style").child(style))
            .child(Self::fc_row("Underline").child(dialog::group("Underline", underline)))
            .child(Self::fc_row("Color").child(self.fc_palette(d, "Automatic", window, cx)))
            .when(d.purpose == Purpose::Characters, |tab| {
                let mut script = |label: &'static str, v: VertAlign| {
                    Self::fc_check(label, d.script == v, cx, move |d| {
                        d.script = if d.script == v {
                            VertAlign::Baseline
                        } else {
                            v
                        };
                    })
                };
                tab.child(
                    Self::fc_row("Effects").child(
                        div()
                            .flex()
                            .gap_3()
                            .child(script("Superscript", VertAlign::Superscript))
                            .child(script("Subscript", VertAlign::Subscript)),
                    ),
                )
            })
    }

    fn fc_border_tab(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let sides = [
            ("Left", Side::Left),
            ("Right", Side::Right),
            ("Top", Side::Top),
            ("Bottom", Side::Bottom),
        ]
        .map(|(label, side)| {
            let on = d.style.borders.get(side).is_some();
            dialog::choice(label, on, cx, move |this, _, cx| {
                this.edit_format_cells(cx, |d| d.toggle_side(side));
            })
        });
        let line = Border {
            style: d.border_style,
            color: d.border_color,
        };
        let presets = div()
            .flex()
            .gap_1()
            .child(dialog::button("None", cx, |this, _, cx| {
                this.edit_format_cells(cx, |d| {
                    for side in Side::ALL {
                        d.style.borders.set(side, None);
                    }
                });
            }))
            .child(dialog::button("Outline", cx, move |this, _, cx| {
                this.edit_format_cells(cx, |d| {
                    for side in Side::ALL {
                        d.style.borders.set(side, Some(line));
                    }
                });
            }));
        let styles: Vec<Stateful<Div>> = [
            ("Thin", BorderStyle::Thin),
            ("Medium", BorderStyle::Medium),
            ("Thick", BorderStyle::Thick),
            ("Double", BorderStyle::Double),
            ("Hair", BorderStyle::Hair),
            ("Dotted", BorderStyle::Dotted),
            ("Dashed", BorderStyle::Dashed),
            ("Dash-dot", BorderStyle::DashDot),
            ("Dash-dot-dot", BorderStyle::DashDotDot),
            ("Medium dashed", BorderStyle::MediumDashed),
        ]
        .into_iter()
        .map(|(l, v)| {
            Self::fc_choice(l, v, d.border_style, cx, |d, v| {
                d.border_style = v;
                // Sides already drawn take the new line.
                for side in Side::ALL {
                    if let Some(mut b) = d.style.borders.get(side) {
                        b.style = v;
                        d.style.borders.set(side, Some(b));
                    }
                }
            })
        })
        .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Self::fc_row("Sides")
                    .child(div().flex().gap_1().children(sides))
                    .child(presets),
            )
            .child(Self::fc_row("Line").child(dialog::group("Line", styles).flex_wrap()))
            .child(Self::fc_row("Color").child(self.fc_palette(d, "Automatic", window, cx)))
    }

    fn fc_fill_tab(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let preview = div()
            .w(px(120.))
            .h(px(FIELD_H))
            .border_1()
            .border_color(colors::stroke1())
            .when_some(d.style.shown_fill(), |el, c| {
                el.bg(super::styling::color(c))
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::fc_row("Background").child(self.fc_palette(d, "No Fill", window, cx)))
            .child(Self::fc_row("Sample").child(preview))
    }

    fn fc_protection_tab(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Self::fc_row("").child(Self::fc_check("Locked", !d.style.unlocked, cx, |d| {
                    d.style.unlocked ^= true
                })),
            )
            .child(Self::fc_row("").child(Self::fc_check(
                "Hidden (formula)",
                d.style.formula_hidden,
                cx,
                |d| d.style.formula_hidden ^= true,
            )))
            .child(div().text_color(colors::fg3()).child(
                "Locking cells and hiding formulas take effect when the sheet is protected.",
            ))
    }

    pub(super) fn render_format_cells(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let still_open = self.format_cells.dialog.as_ref().is_some_and(|d| {
            d.sheet == self.state.sheet() && d.selection == self.state.selection()
        });
        if !still_open {
            self.format_cells.dialog = None;
            return None;
        }
        let d = self.format_cells.dialog.as_ref()?;
        let shown: &[Tab] = match d.purpose {
            Purpose::Selection => &Tab::ALL,
            Purpose::Conditional => &[Tab::Font, Tab::Border, Tab::Fill],
            Purpose::Characters => &[Tab::Font],
        };
        let tabs: Vec<Stateful<Div>> = shown
            .iter()
            .copied()
            .map(|tab| {
                dialog::choice(tab.label(), tab == d.tab, cx, move |this, _, cx| {
                    this.edit_format_cells(cx, |d| d.show(tab))
                })
            })
            .collect();
        let body = match d.tab {
            Tab::Number => self.fc_number_tab(d, window, cx),
            Tab::Alignment => self.fc_alignment_tab(d, cx),
            Tab::Font => self.fc_font_tab(d, window, cx),
            Tab::Border => self.fc_border_tab(d, window, cx),
            Tab::Fill => self.fc_fill_tab(d, window, cx),
            Tab::Protection => self.fc_protection_tab(d, cx),
        };
        let buttons = div()
            .mt_3()
            .flex()
            .justify_end()
            .gap_2()
            .child(dialog::button("Cancel", cx, Self::close_format_cells))
            .child(dialog::button("OK", cx, Self::apply_format_cells));
        let title = match d.purpose {
            Purpose::Selection | Purpose::Characters => "Format Cells",
            Purpose::Conditional => "Format for the Rule",
        };
        let panel = self.text_keys(
            dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.format_cells.focus)
                .child(dialog::title(title))
                .child(dialog::group("Pages", tabs).mt_2())
                .child(div().mt_3().min_h(px(260.)).child(body))
                .children(d.error.clone().map(|e| {
                    div()
                        .mt_1()
                        .text_color(colors::danger_fg())
                        .child(SharedString::from(e))
                }))
                .child(buttons)
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    // Enter in the hex field applies the colour typed.
                    let on_hex = !this.dialog_keys.on_control()
                        && this
                            .format_cells
                            .dialog
                            .as_ref()
                            .is_some_and(|d| d.field == Field::Hex);
                    if on_hex {
                        this.edit_format_cells(cx, FormatDialog::apply_hex);
                    } else {
                        this.apply_format_cells(window, cx);
                    }
                }))
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_format_cells(window, cx)),
                ),
            TextTarget::FormatCells,
            cx,
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_format_cells))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;

    /// A workbook in a headless window with Format Cells open on its
    /// Number page.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(FormatCells);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn find(name: &str) -> Option<Access> {
        seen::last_frame().into_iter().find(|a| a.label == name)
    }

    fn dialog<T>(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        f: impl FnOnce(&FormatDialog) -> T,
    ) -> T {
        vcx.update(|_, cx| f(wb.read(cx).format_cells.dialog.as_ref().unwrap()))
    }

    #[gpui::test]
    fn tab_leaves_the_format_code_for_the_buttons_and_typing_waits_until_it_is_back(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        assert!(find("Format code").unwrap().current);
        // Tab goes on to the buttons under the page, never to the hex of
        // another page; what is typed there goes nowhere.
        vcx.simulate_keystrokes("tab");
        assert!(find("Cancel").unwrap().current);
        assert!(!find("Format code").unwrap().current);
        assert!(find("Hex").is_none());
        vcx.simulate_input("9");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "");
        vcx.simulate_keystrokes("shift-tab");
        assert!(find("Format code").unwrap().current);
        vcx.simulate_input("0.0");
        assert_eq!(
            dialog(&wb, vcx, |d| (
                d.code.text().to_owned(),
                d.hex.text().to_owned()
            )),
            ("0.0".to_owned(), String::new())
        );
        // Shift+Tab from the field: the categories, at the first as the
        // code typed is none of them, and Right moves the choice, which
        // sets the code; then the pages, at the one shown.
        vcx.simulate_keystrokes("shift-tab");
        assert!(find("General").unwrap().current);
        vcx.simulate_keystrokes("right");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "#,##0.00");
        vcx.simulate_keystrokes("shift-tab");
        assert!(find("Number").unwrap().current);
    }

    #[gpui::test]
    fn a_palette_page_takes_no_typing_until_tab_enters_its_hex(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.edit_format_cells(cx, |d| d.show(Tab::Fill))
        });
        vcx.run_until_parked();
        // No field is current, so the dialog keeps the focus and keys typed
        // reach neither the hidden format code nor the hex.
        assert!(!find("Hex").unwrap().current);
        vcx.simulate_input("12");
        assert_eq!(
            dialog(&wb, vcx, |d| (
                d.code.text().to_owned(),
                d.hex.text().to_owned()
            )),
            (String::new(), String::new())
        );
        // Tab goes to the pages, at the one shown, then enters the hex,
        // which takes what is typed.
        vcx.simulate_keystrokes("tab");
        assert!(find("Fill").unwrap().current);
        vcx.simulate_keystrokes("tab");
        assert!(find("Hex").unwrap().current);
        vcx.simulate_input("FF0000");
        assert_eq!(dialog(&wb, vcx, |d| d.hex.text().to_owned()), "FF0000");
        // Enter in the hex applies the colour; on Apply it presses Apply,
        // and neither closes the dialog.
        vcx.simulate_keystrokes("enter");
        assert_eq!(
            dialog(&wb, vcx, |d| d.tab_color().map(|c| c.to_rgb())),
            Some(0xFF0000)
        );
        vcx.simulate_keystrokes("tab");
        assert!(find("Apply").unwrap().current);
        // Back on Number the format code is current again.
        wb.update(vcx, |wb, cx| {
            wb.edit_format_cells(cx, |d| d.show(Tab::Number))
        });
        vcx.run_until_parked();
        assert!(find("Format code").unwrap().current);
        assert_eq!(dialog(&wb, vcx, |d| d.field), Field::Code);
    }

    #[gpui::test]
    fn the_dialog_opens_on_the_page_asked_for(cx: &mut TestAppContext) {
        // `open` leaves it on Number; close that one first.
        let (wb, vcx) = open(cx);
        assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Number);
        for page in Tab::ALL {
            vcx.simulate_keystrokes("escape");
            assert!(vcx.update(|_, cx| wb.read(cx).format_cells.dialog.is_none()));
            vcx.dispatch_action(FormatCellsOn { page });
            vcx.run_until_parked();
            assert_eq!(dialog(&wb, vcx, |d| d.tab), page);
            // The page asked for is the one drawn: only a palette page
            // has the hex field, only Number the format code.
            assert_eq!(
                find("Hex").is_some(),
                matches!(page, Tab::Font | Tab::Border | Tab::Fill),
                "{page:?}"
            );
            assert_eq!(find("Format code").is_some(), page == Tab::Number);
        }
    }

    #[gpui::test]
    fn while_text_is_edited_the_dialog_stays_on_its_font_page(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        vcx.simulate_input("abc");
        vcx.dispatch_action(FormatCellsOn {
            page: Tab::Alignment,
        });
        vcx.run_until_parked();
        assert_eq!(
            dialog(&wb, vcx, |d| (d.tab, d.purpose)),
            (Tab::Font, Purpose::Characters)
        );
    }

    #[gpui::test]
    fn the_arrows_turn_the_pages_from_the_page_strip(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // Shift+Tab twice from the format code: the categories, the pages.
        vcx.simulate_keystrokes("shift-tab shift-tab");
        assert!(find("Number").unwrap().current);
        vcx.simulate_keystrokes("right");
        assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Alignment);
        assert!(find("Alignment").unwrap().current);
        vcx.simulate_keystrokes("left left");
        assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Protection);
        // Tab from the strip goes into the page: its first box.
        vcx.simulate_keystrokes("tab");
        assert!(find("Locked").unwrap().current);
        vcx.simulate_keystrokes("space");
        assert!(dialog(&wb, vcx, |d| d.style.unlocked));
    }
}
