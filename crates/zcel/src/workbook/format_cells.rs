//! The Format Cells dialog (Cmd/Ctrl+1), laid out as Excel's: a tab strip
//! over the pages Number, Alignment, Font, Border, Fill and Protection,
//! each with Excel's controls in Excel's order under its labels and
//! access keys (`docs/design.md` 3.13). What zcel has not is shown
//! disabled. Changes wait here until OK applies the ones that differ
//! from the active cell's style, as one undoable step.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent,
    ScrollHandle, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    Border, BorderStyle, CellRange, CellStyle, CellValue, Color, Diagonal, FillPattern, FontFamily,
    FontSize, HAlign, NumberFormat, ReadingOrder, Rotation, Script, SheetId, StylePatch,
    TextBuffer, Underline, VAlign, VertAlign, canonical_format,
};

mod alignment;
mod border;
mod effects;
mod fill;
mod font;
mod number;

use effects::Effects;
use font::{FAMILIES, FontBoxes};
use number::{CUSTOM, Category, MAX_DECIMALS, MAX_INDENT, NumberChoice};

use super::text_input::{Surface, TextTarget};
use super::{CONTEXT, Cancel, LINE_H, Workbook, colors, controls, dialog, primary, widgets};
use crate::state::{Edges, MergeKind, Zone};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [FormatCells]);

/// Opens Format Cells on `page`, as the dialog launchers of the ribbon's
/// Font and Alignment groups do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FormatCellsOn {
    pub page: Tab,
}

const DIALOG_CONTEXT: &str = "FormatCells";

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
    pub const ALL: [Self; 6] = [
        Self::Number,
        Self::Alignment,
        Self::Font,
        Self::Border,
        Self::Fill,
        Self::Protection,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Alignment => "Alignment",
            Self::Font => "Font",
            Self::Border => "Border",
            Self::Fill => "Fill",
            Self::Protection => "Protection",
        }
    }
}

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    /// The number format code, in the Custom category.
    Code,
    /// The decimal places of a number format.
    Decimals,
    /// The indent of the Alignment page.
    Indent,
    /// The degrees of the Alignment page's orientation.
    Degrees,
    /// The boxes over the Font page's lists: the font, its style, its
    /// size.
    Family,
    Face,
    Size,
}

/// What the dialog's OK does with the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Format the selection.
    Selection,
    /// Hand the attributes set back as a conditional format's style.
    Conditional,
    /// Hand the look made back to the Style dialog, which waits under
    /// this one.
    Style,
    /// Format the characters selected in the text being edited: the Font
    /// tab only, with super- and subscript, as Excel's dialog while a
    /// cell is edited.
    Characters,
    /// Hand the number format's code back to Value Field Settings: the
    /// Number tab only, as its Number Format opens it.
    PivotValue,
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
    /// The codes the book's cells have that Custom does not list in every
    /// book: those that can be deleted, and those OK deletes.
    own_codes: Vec<String>,
    deleted: Vec<String>,
    /// The number format's code: typed in Custom, made of `number`
    /// otherwise.
    code: TextBuffer,
    number: NumberChoice,
    decimals: TextBuffer,
    indent: TextBuffer,
    degrees: TextBuffer,
    font: FontBoxes,
    /// The field with the caret, once Tab or a click has entered one.
    field: Option<Field>,
    /// The line the Border page's buttons draw; `None` takes a line away.
    border_style: Option<BorderStyle>,
    border_color: Option<Color>,
    /// The selection's lines by place, as they were and as set.
    original_edges: Edges,
    edges: Edges,
    /// The Fill page's colours and pattern, which the style's fill is
    /// made of.
    background: Option<Color>,
    pattern_color: Option<Color>,
    /// Fill Effects, over this dialog.
    effects: Option<Effects>,
    /// Whether the selection is one merged cell, as it was and as set.
    original_merged: bool,
    merged: bool,
    error: Option<String>,
    /// Characters raised or lowered, as they were and as set.
    original_script: VertAlign,
    script: VertAlign,
    /// The dialog has just opened, and its tab strip takes the focus.
    opening: bool,
}

impl FormatDialog {
    fn new(
        (sheet, selection): (SheetId, CellRange),
        style: CellStyle,
        code: &str,
        font: FontBoxes,
    ) -> Self {
        let number = NumberChoice::of(code);
        let (background, pattern_color) = match style.fill_pattern {
            FillPattern::Solid => (style.fill, None),
            _ => (style.fill_background, style.fill),
        };
        let degrees = match style.rotation {
            Rotation::Degrees(d) => d,
            _ => 0,
        };
        Self {
            sheet,
            selection,
            purpose: Purpose::Selection,
            tab: Tab::Number,
            original: style,
            style,
            original_code: code.to_owned(),
            own_codes: Vec::new(),
            deleted: Vec::new(),
            code: TextBuffer::new(code),
            number,
            decimals: TextBuffer::new(number.decimals.to_string()),
            indent: TextBuffer::new(style.indent.to_string()),
            degrees: TextBuffer::new(degrees.to_string()),
            font,
            field: None,
            border_style: Some(BorderStyle::Thin),
            border_color: None,
            original_edges: Edges::default(),
            edges: Edges::default(),
            background,
            pattern_color,
            effects: None,
            original_merged: false,
            merged: false,
            error: None,
            original_script: VertAlign::Baseline,
            script: VertAlign::Baseline,
            opening: true,
        }
        .with_edges(Edges::of(&style.borders))
    }

    /// The dialog on a selection whose lines are `edges`, the line to
    /// draw with being one it has.
    fn with_edges(mut self, edges: Edges) -> Self {
        let line = Zone::ALL.iter().find_map(|z| edges.get(*z).line());
        self.border_style = Some(line.map_or(BorderStyle::Thin, |b| b.style));
        self.original_edges = edges;
        self.edges = edges;
        self
    }

    /// Turns to `tab`. No field has the caret until Tab or a click enters
    /// one, so Enter is OK.
    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.error = None;
        self.field = None;
    }

    /// Whether the page shown draws `field`.
    fn draws(&self, field: Field) -> bool {
        match field {
            Field::Code => self.tab == Tab::Number && self.number.category == Category::Custom,
            Field::Decimals => self.tab == Tab::Number && self.number.category.has_decimals(),
            Field::Indent | Field::Degrees => self.tab == Tab::Alignment,
            Field::Family | Field::Face | Field::Size => self.tab == Tab::Font,
        }
    }

    /// The field that takes what is typed: the current one, while the
    /// page draws it; a field another page draws takes nothing.
    fn typing(&self) -> Option<Field> {
        self.field.filter(|f| self.draws(*f))
    }

    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Code => &self.code,
            Field::Decimals => &self.decimals,
            Field::Indent => &self.indent,
            Field::Degrees => &self.degrees,
            Field::Family => &self.font.family,
            Field::Face => &self.font.face,
            Field::Size => &self.font.size,
        }
    }

    /// The current field's text, while the page draws it.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        Some(match self.typing()? {
            Field::Code => &mut self.code,
            Field::Decimals => &mut self.decimals,
            Field::Indent => &mut self.indent,
            Field::Degrees => &mut self.degrees,
            Field::Family => &mut self.font.family,
            Field::Face => &mut self.font.face,
            Field::Size => &mut self.font.size,
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.typing().map(|f| self.text_of(f))
    }

    /// Makes the format code of the Number page's boxes again, after one
    /// of them changed; in Custom the code stays as it is, to start from.
    fn recode(&mut self) {
        if let Some(code) = self.number.code() {
            self.code = TextBuffer::new(code);
        }
    }

    /// The degrees the text is turned by; none while it is stacked.
    fn turned(&self) -> i16 {
        match self.style.rotation {
            Rotation::Degrees(d) => d,
            _ => 0,
        }
    }

    /// Takes what is typed in the spin boxes as their values, once it
    /// reads as a number: the decimal places, the indent, the degrees.
    fn sync(&mut self) {
        self.sync_font();
        if let Ok(n) = self.decimals.text().trim().parse::<u8>() {
            let n = n.min(MAX_DECIMALS);
            if n != self.number.decimals {
                self.number.decimals = n;
                self.recode();
            }
        }
        if let Ok(n) = self.indent.text().trim().parse::<u8>() {
            self.style.indent = n.min(MAX_INDENT);
        }
        if let Ok(n) = self.degrees.text().trim().parse::<i16>() {
            let n = n.clamp(-90, 90);
            if n != self.turned() {
                self.style.rotation = match n {
                    0 => Rotation::None,
                    n => Rotation::Degrees(n),
                };
            }
        }
    }

    /// Steps the spin box `field` one up or down, within its range.
    fn step(&mut self, field: Field, up: bool) {
        self.sync();
        let by = |n: i16, (low, high): (i16, i16)| {
            (if up { n + 1 } else { n - 1 })
                .clamp(low, high)
                .to_string()
        };
        match field {
            Field::Decimals => {
                let range = (0, i16::from(MAX_DECIMALS));
                self.decimals = TextBuffer::new(by(i16::from(self.number.decimals), range));
            }
            Field::Indent => {
                let range = (0, i16::from(MAX_INDENT));
                self.indent = TextBuffer::new(by(i16::from(self.style.indent), range));
            }
            Field::Degrees => self.degrees = TextBuffer::new(by(self.turned(), (-90, 90))),
            Field::Code | Field::Family | Field::Face | Field::Size => {}
        }
        self.sync();
    }

    /// The style attributes that changed, as a patch, without the lines
    /// of a selection: those are [`Edges::edits`]'s.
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
            script,
            reading_order,
        );
        if from.fill != to.fill
            || from.fill_pattern != to.fill_pattern
            || from.fill_background != to.fill_background
        {
            p.fill = Some(to.fill);
            p.fill_pattern = Some(to.fill_pattern);
            p.fill_background = Some(to.fill_background);
        }
        if from.gradient != to.gradient {
            p.gradient = Some(to.gradient);
        }
        p
    }
}

#[cfg(test)]
impl FormatDialog {
    /// The style the pages show, for a test to change as a page would.
    pub(super) fn style_mut(&mut self) -> &mut CellStyle {
        &mut self.style
    }
}

pub(super) struct FormatCellsUi {
    pub(super) dialog: Option<FormatDialog>,
    pub(super) focus: FocusHandle,
    /// Where the list of Custom's codes stands, and the row it was last
    /// scrolled to.
    codes: ScrollHandle,
    code_row: Cell<Option<usize>>,
}

impl FormatCellsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            codes: ScrollHandle::new(),
            code_row: Cell::new(None),
        }
    }

    #[cfg(test)]
    pub(super) fn set_style_for_tests(&mut self, f: impl FnOnce(&mut CellStyle)) {
        if let Some(d) = &mut self.dialog {
            f(&mut d.style);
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
    /// Lists the fonts for the Font page: the system's, and the ones
    /// the book and `style` are in, by name.
    pub(super) fn list_fonts(&self, style: &CellStyle, cx: &gpui::App) -> Rc<[SharedString]> {
        let mut names: Vec<String> = cx
            .text_system()
            .all_font_names()
            .into_iter()
            .filter(|n| !n.starts_with(['.', '@']))
            .collect();
        if names.is_empty() {
            names.extend(FAMILIES.map(str::to_owned));
        }
        names.sort_by_key(|n| n.to_lowercase());
        // The book's font and the cell's come first, as the theme's
        // fonts do in Excel's list, so the one selected is in sight.
        let first = [
            Some(self.state.book.default_font().family),
            style.font_family,
        ];
        for family in first.into_iter().flatten().rev() {
            names.insert(0, family.name().to_owned());
        }
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.to_lowercase()));
        names.into_iter().map(SharedString::from).collect()
    }

    /// The dialog on the selection, starting from `style` and `code`.
    fn format_dialog(&self, style: CellStyle, code: &str, cx: &gpui::App) -> FormatDialog {
        // The theme's two fonts first, as Excel's list has them: a cell
        // in one follows the theme's fonts.
        let theme = &self.state.book.theme().fonts;
        let themed = [
            font::theme_entry(&theme.major, zcel_core::ThemeFont::Major),
            font::theme_entry(&theme.minor, zcel_core::ThemeFont::Minor),
        ];
        let listed = self.list_fonts(&style, cx);
        let fonts: Vec<SharedString> = themed.into_iter().chain(listed.iter().cloned()).collect();
        let font = FontBoxes::new(fonts.into(), self.state.book.default_font(), &style);
        let place = (self.state.sheet(), self.state.selection());
        FormatDialog::new(place, style, code, font)
    }

    pub(super) fn open_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // While text is edited the dialog formats its characters.
        if let Some(font) = self.state.entry_font() {
            let style = font.over(&self.state.style_at(self.state.active()));
            let mut d = self.format_dialog(style, "", cx);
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
        // The cell's own format, without what a table or a conditional
        // format lays over it.
        let style = self.state.book.style_at(self.state.sheet(), active);
        let code = self
            .state
            .format_at(active)
            .map_or("", NumberFormat::code)
            .to_owned();
        let mut d = self.format_dialog(style, &code, cx);
        d.own_codes = self.state.book.used_format_codes();
        d.own_codes.retain(|c| !CUSTOM.contains(&c.as_str()));
        let selection = self.state.selection();
        let merge = self.state.merge_at(active);
        d.original_merged = merge.is_some();
        d.merged = d.original_merged;
        let edges = self.state.edges();
        // One merged cell has nothing inside.
        let d = d.with_edges(if merge == Some(selection) {
            edges.outer()
        } else {
            edges
        });
        self.format_cells.dialog = Some(d);
        self.format_cells.code_row.set(None);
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
        let mut d = self.format_dialog(style, "", cx);
        d.original = CellStyle::default();
        // The lines too are told from a cell with none, so that OK hands
        // back those the format had with those drawn.
        d.original_edges = Edges::of(&CellStyle::default().borders);
        d.purpose = Purpose::Conditional;
        d.show(Tab::Font);
        self.format_cells.dialog = Some(d);
        self.format_cells.code_row.set(None);
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    /// Opens the dialog on the format of a table style's element. OK
    /// hands [`Workbook::table_element_format_done`] what was changed
    /// and nothing else, so that what the element has and the pages
    /// cannot show (a font that says it is not bold, a fill's pattern in
    /// the file's own words) stays as it is.
    pub(super) fn open_format_for_element(
        &mut self,
        initial: &StylePatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_format_for_rule(initial, window, cx);
        if let Some(d) = &mut self.format_cells.dialog {
            d.original = d.style;
            d.original_edges = d.edges;
        }
    }

    /// Opens the dialog on a cell style that looks like `look`, for the
    /// Style dialog; OK hands the look made to
    /// [`Workbook::format_cell_style_done`].
    pub(super) fn open_format_for_style(
        &mut self,
        look: CellStyle,
        code: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut d = self.format_dialog(look, code, cx);
        d.purpose = Purpose::Style;
        self.format_cells.dialog = Some(d);
        self.format_cells.code_row.set(None);
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    /// Opens the dialog on its Number page alone, at `code`, for a value
    /// field of a PivotTable; OK hands the code chosen to
    /// [`Workbook::take_value_format`].
    pub(super) fn open_format_for_value(
        &mut self,
        code: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut d = self.format_dialog(CellStyle::default(), code, cx);
        d.purpose = Purpose::PivotValue;
        d.show(Tab::Number);
        self.format_cells.dialog = Some(d);
        self.format_cells.code_row.set(None);
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    fn close_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.format_cells.dialog.take().map(|d| d.purpose);
        // Back to the dialog it was opened from, or the grid.
        if closed == Some(Purpose::PivotValue) {
            window.focus(&self.pivots.focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        if closed == Some(Purpose::Style) {
            self.format_cell_style_done(None, window, cx);
        }
        if closed == Some(Purpose::Conditional) {
            if self.table_styles.is_formatting() {
                self.table_element_format_done(None, window, cx);
            } else {
                self.rule_format_done(None, window, cx);
            }
        }
        cx.notify();
    }

    /// OK: applies what changed, style and number format together as
    /// one undo step.
    fn apply_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.format_cells.dialog.take() else {
            return;
        };
        d.sync();
        if let Err(said) = d.take_font() {
            d.tab = Tab::Font;
            d.error = Some(said.to_owned());
            self.format_cells.dialog = Some(d);
            self.dialog_keys.enter_field();
            cx.notify();
            return;
        }
        let mut patch = d.patch();
        let lines = d.original_edges.edits(&d.edges);
        if d.purpose == Purpose::Characters {
            let script = (d.script != d.original_script).then_some(d.script);
            self.close_format_cells(window, cx);
            self.update(cx, |s| {
                s.format_entry_characters(&patch, script);
            });
            return;
        }
        if d.purpose == Purpose::PivotValue {
            let code = d.code.text().to_owned();
            self.format_cells.dialog = Some(d);
            self.close_format_cells(window, cx);
            self.take_value_format(code, cx);
            return;
        }
        if d.purpose == Purpose::Conditional {
            lines.put_in(&mut patch);
            self.close_format_cells(window, cx);
            if self.table_styles.is_formatting() {
                self.table_element_format_done(Some(patch), window, cx);
            } else {
                self.take_conditional_format(patch, window, cx);
            }
            return;
        }
        // The code is taken as it is: a trailing space can be part of it,
        // as in Excel's euro accounting format, which ends `_ `.
        let code = d.code.text().to_owned();
        let format = if code != d.original_code {
            Some(
                if code.trim().is_empty() || code.eq_ignore_ascii_case("general") {
                    NumberFormat::general()
                } else {
                    NumberFormat::new(code)
                },
            )
        } else {
            None
        };
        if d.purpose == Purpose::Style {
            lines.put_in(&mut patch);
            let mut look = d.original;
            patch.apply(&mut look);
            let format = format.unwrap_or_else(|| NumberFormat::new(d.original_code));
            self.format_cell_style_done(Some((look, format)), window, cx);
            return;
        }
        let merge = (d.merged != d.original_merged).then_some(d.merged);
        self.close_format_cells(window, cx);
        let mut merged = Ok(0);
        self.update(cx, |s| {
            let undo_len = s.undo_len();
            match merge {
                // A selection that cannot be merged stays as it is.
                Some(true) => merged = s.merge_cells(MergeKind::Merge),
                Some(false) => s.unmerge_cells(),
                None => {}
            }
            if !patch.is_empty() {
                s.set_style(patch);
            }
            s.set_edges(&lines);
            if let Some(format) = format {
                s.set_number_format(format);
            }
            s.delete_number_formats(&d.deleted);
            s.merge_changes_since(undo_len);
        });
        // What the merge discarded, or why it could not merge, is said as
        // the ribbon's Merge says it.
        if merge == Some(true) {
            self.notice = super::merges::merge_notice(merged);
        }
    }

    fn edit_format_cells(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut FormatDialog)) {
        if let Some(d) = &mut self.format_cells.dialog {
            f(d);
            cx.notify();
        }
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

    /// A combo box of the dialog (see [`widgets::combo`]): `set` runs
    /// with the place of the option chosen.
    #[track_caller]
    fn fc_combo(
        name: &str,
        options: &[&'static str],
        selected: Option<usize>,
        unavailable: &[usize],
        width: f32,
        cx: &mut Context<Self>,
        set: impl Fn(&mut FormatDialog, usize) + 'static,
    ) -> Stateful<Div> {
        let options: Vec<SharedString> = options.iter().map(|o| (*o).into()).collect();
        widgets::combo(
            name,
            &options,
            selected,
            unavailable,
            width,
            cx,
            move |this, i, _, cx| this.edit_format_cells(cx, |d| set(d, i)),
        )
    }

    /// A combo box that shows a colour and drops the palette under
    /// "Automatic" and over "More Colors…": `set` runs with the colour
    /// chosen, here or in the Colors dialog.
    #[track_caller]
    fn fc_color(
        name: &str,
        current: Option<Color>,
        width: f32,
        cx: &mut Context<Self>,
        set: impl Fn(&mut FormatDialog, Option<Color>) + 'static,
    ) -> Stateful<Div> {
        let set = Rc::new(set);
        let palette = palette();
        let swatches: Vec<widgets::Swatch> = palette
            .iter()
            .map(|(name, rgb)| (name.clone(), gpui::rgb(*rgb)))
            .collect();
        let selected = match current {
            None => Some(0),
            Some(c) => palette
                .iter()
                .position(|(_, rgb)| *rgb == c.to_rgb())
                .map(|i| i + 1),
        };
        let other = current.map(|c| {
            let name = SharedString::from(format!("#{:06X}", c.to_rgb()));
            (name, super::styling::color(c))
        });
        widgets::color_combo(
            name,
            "Automatic",
            &swatches,
            selected,
            other,
            10,
            true,
            width,
            cx,
            move |this, i, window, cx| {
                if i > palette.len() {
                    let set = set.clone();
                    let done = move |this: &mut Self, c, _: &mut Window, cx: &mut Context<Self>| {
                        this.edit_format_cells(cx, |d| set(d, Some(c)));
                    };
                    this.open_more_colors(current, done, window, cx);
                    return;
                }
                let color = i.checked_sub(1).map(|i| Color::rgb(palette[i].1));
                this.edit_format_cells(cx, |d| set(d, color));
            },
        )
    }

    /// A list of the dialog named `name`, `height` high, with `rows` and
    /// the `selected` one lit; the rows at the places in `red` are shown
    /// in red, as negative numbers in red are. `pick` runs with the
    /// place of the row chosen.
    fn fc_list(
        name: &'static str,
        height: f32,
        rows: &[SharedString],
        selected: Option<usize>,
        red: &[usize],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut FormatDialog, usize) + 'static,
    ) -> Stateful<Div> {
        let pick = Rc::new(pick);
        let list = widgets::list_box(name, height);
        let rows: Vec<Stateful<Div>> = rows
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let pick = pick.clone();
                let row = widgets::row(
                    i,
                    text.clone(),
                    selected == Some(i),
                    false,
                    cx,
                    move |this, _, cx| this.edit_format_cells(cx, |d| pick(d, i)),
                );
                if red.contains(&i) && selected != Some(i) {
                    row.text_color(colors::danger_fg())
                } else {
                    row
                }
            })
            .collect();
        list.children(rows)
    }

    /// The text of the field `field`, with the caret while it is the
    /// current one; a click enters it.
    fn fc_text(
        &self,
        field: Field,
        d: &FormatDialog,
        active: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let content = if active {
            self.text_view(Surface::Field(TextTarget::FormatCells), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(d.text_of(field).text().to_owned()))
        };
        div().w_full().child(content).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.format_cells.focus, cx);
                let same = this
                    .format_cells
                    .dialog
                    .as_ref()
                    .is_some_and(|d| d.field == Some(field));
                if same {
                    this.text_mouse_down(
                        Surface::Field(TextTarget::FormatCells),
                        event,
                        window,
                        cx,
                    );
                } else {
                    this.edit_format_cells(cx, |d| d.field = Some(field));
                }
            }),
        )
    }

    fn fc_active(&self, field: Field, d: &FormatDialog, window: &Window) -> bool {
        d.field == Some(field) && self.format_cells.focus.is_focused(window)
    }

    /// A text field of the dialog, named `name`.
    fn fc_field(
        &self,
        field: Field,
        name: &str,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.fc_active(field, d, window);
        let el = self.fc_text(field, d, active, window, cx);
        let el = dialog::field(
            el,
            name,
            d.text_of(field).text(),
            false,
            active,
            cx,
            move |this, _, cx| this.edit_format_cells(cx, |d| d.field = Some(field)),
        );
        controls::text_field(el, active, false)
    }

    /// A spin box of the dialog, named `name`: what is typed in it is its
    /// value, and the arrows step it.
    fn fc_spin(
        &self,
        field: Field,
        name: &str,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.fc_active(field, d, window);
        let content = self.fc_text(field, d, active, window, cx);
        widgets::spin(
            name,
            d.text_of(field).text(),
            content,
            active,
            SPIN_W,
            cx,
            move |this, _, cx| this.edit_format_cells(cx, |d| d.field = Some(field)),
            move |this, up, _, cx| this.edit_format_cells(cx, |d| d.step(field, up)),
        )
    }

    fn fc_protection_page(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        stack()
            .gap_1()
            .child(Self::fc_check("&Locked", !d.style.unlocked, cx, |d| {
                d.style.unlocked ^= true
            }))
            .child(Self::fc_check("H&idden", d.style.formula_hidden, cx, |d| {
                d.style.formula_hidden ^= true
            }))
            .child(
                "Locking cells or hiding formulas has no effect until you protect the worksheet \
                 (Sheet menu, Protect Sheet).",
            )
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
        if let Some(d) = &mut self.format_cells.dialog {
            d.sync();
        }
        let d = self.format_cells.dialog.as_ref()?;
        let shown: &[Tab] = match d.purpose {
            Purpose::Selection | Purpose::Style => &Tab::ALL,
            Purpose::Conditional => &[Tab::Font, Tab::Border, Tab::Fill],
            Purpose::Characters => &[Tab::Font],
            Purpose::PivotValue => &[Tab::Number],
        };
        let mut tabs: Vec<Stateful<Div>> = shown
            .iter()
            .copied()
            .map(|tab| {
                widgets::tab(tab.label(), tab == d.tab, cx, move |this, _, cx| {
                    this.edit_format_cells(cx, |d| d.show(tab))
                })
            })
            .collect();
        let on_tab = shown
            .iter()
            .position(|t| *t == d.tab)
            .and_then(|i| tabs[i].interactivity().element_id.clone());
        let strip = widgets::tabs("Format Cells", tabs);
        let body = match d.tab {
            Tab::Number => self.fc_number_page(d, window, cx),
            Tab::Alignment => self.fc_alignment_page(d, window, cx),
            Tab::Font => self.fc_font_page(d, window, cx),
            Tab::Border => self.fc_border_page(d, cx),
            Tab::Fill => self.fc_fill_page(d, cx),
            Tab::Protection => self.fc_protection_page(d, cx),
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_format_cells),
            dialog::button("Cancel", cx, Self::close_format_cells),
        ]);
        let title = match d.purpose {
            Purpose::Selection | Purpose::Characters | Purpose::Style | Purpose::PivotValue => {
                "Format Cells"
            }
            Purpose::Conditional if self.table_styles.is_formatting() => "Format Cells",
            Purpose::Conditional => "Format for the Rule",
        };
        let error = d.error.clone();
        let opening = d.opening;
        let effects = d.effects;
        let panel = dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
            .child(strip)
            .child(widgets::page().h(px(PAGE_H)).p_2p5().child(body))
            .children(error.map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(buttons);
        // Under Fill Effects the dialog waits: the keys are the other's.
        let panel = if effects.is_some() {
            panel
        } else {
            let panel = panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.format_cells.focus)
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_format_cells(window, cx)),
                );
            self.text_keys(panel, TextTarget::FormatCells, cx)
        };
        let over =
            effects.map(|effects| dialog::scope(|| self.render_fill_effects(&effects, window, cx)));
        // The dialog opens with the focus on its tab strip, as Excel's.
        if opening {
            if let Some(d) = &mut self.format_cells.dialog {
                d.opening = false;
            }
            if let Some(id) = on_tab {
                self.dialog_keys.start_on(id);
                // Drawn again, with the focus where it now is.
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
                .child(panel)
                .children(over),
        )
    }
}

const DIALOG_W: f32 = 522.;
const PAGE_H: f32 = 420.;
const SPIN_W: f32 = 61.;

pub(super) const BASE_NAMES: [&str; 10] = [
    "White, Background 1",
    "Black, Text 1",
    "Light Gray, Background 2",
    "Blue-Gray, Text 2",
    "Blue, Accent 1",
    "Orange, Accent 2",
    "Gray, Accent 3",
    "Gold, Accent 4",
    "Light Blue, Accent 5",
    "Green, Accent 6",
];
pub(super) const STANDARD_NAMES: [&str; 10] = [
    "Dark Red",
    "Red",
    "Orange",
    "Yellow",
    "Light Green",
    "Green",
    "Light Blue",
    "Blue",
    "Dark Blue",
    "Purple",
];

/// The palette by rows of ten, each colour with its name: the base
/// colours, five rows of their shades, then the standard colours.
pub(super) fn palette() -> Vec<(SharedString, u32)> {
    let mut all = Vec::with_capacity(70);
    for (name, base) in BASE_NAMES.iter().zip(BASES) {
        all.push((SharedString::from(*name), base));
    }
    for step in 1..=5 {
        for (name, base) in BASE_NAMES.iter().zip(BASES) {
            all.push((
                SharedString::from(format!("{name}, Shade {step}")),
                shade(base, step),
            ));
        }
    }
    for (name, rgb) in STANDARD_NAMES.iter().zip(STANDARD) {
        all.push((SharedString::from(*name), rgb));
    }
    all
}

/// Things one under another, a label over its control.
fn stack() -> Div {
    div().flex().flex_col().gap_0p5()
}

/// A label beside its control.
fn row() -> Div {
    div().flex().items_center().gap_2()
}

/// A group of a page: its caption over a frame round `content`.
fn framed(caption: &'static str, content: impl IntoElement) -> Div {
    stack().child(caption).child(
        div()
            .p_1p5()
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .child(content),
    )
}

/// The heading of a part of a page, with a line to the page's edge.
fn heading(text: &'static str) -> Div {
    div().flex().items_center().gap_2().child(text).child(
        div()
            .flex_1()
            .h(px(tokens::STROKE_THIN))
            .bg(colors::stroke1()),
    )
}

#[cfg(test)]
mod tests;
