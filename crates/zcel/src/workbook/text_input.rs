//! Text input shared by the cell editor and every text field: drawing
//! text with its caret and selection, placing the caret with the mouse,
//! the editing keys, and the platform's input method through GPUI's
//! input handler, which is also how ordinary typing arrives.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, Div, ElementInputHandler, EntityInputHandler, FocusHandle,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, TextStyle, UTF16Selection, Window,
    canvas, div, prelude::*, px, size,
};
use zcel_core::{CellStyle, Direction, TextBuffer, VertAlign};

use super::task_pane::PaneId;
use super::{
    Backspace, Copy, Cut, Delete, DeleteWordBack, Drag, End, Home, JumpLeft, JumpRight,
    JumpSelectLeft, JumpSelectRight, MoveLeft, MoveRight, NewLine, Paste, Redo, SelectAll,
    SelectEnd, SelectHome, SelectLeft, SelectRight, SelectWordLeft, SelectWordRight, Undo,
    WordLeft, WordRight, Workbook, colors, conditional, edit_ranges, filter, find, links, rich,
    styling,
};
use crate::state::GridState;
use crate::workbook::tokens;

/// A piece of text the user can type into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum TextTarget {
    /// The active cell's entry, shown in the cell and the formula bar.
    Cell,
    NameBox,
    /// The search box of the title bar.
    Search,
    /// The box of the ribbon being typed in (Font, Font Size).
    Ribbon,
    /// A sheet tab being renamed.
    Rename,
    Find(find::Field),
    Link(links::Field),
    Note,
    /// The Data Validation dialog's current field.
    Validation,
    /// The Format Cells dialog's current field.
    FormatCells,
    /// The Name Manager's form field.
    Names,
    /// A field of the filter menu.
    Filter(filter::FilterField),
    Conditional(conditional::Field),
    /// The current field of the New Formatting Rule dialog.
    RuleDialog,
    /// "Applies to" of a rule in the Rules Manager.
    RuleRanges,
    /// The Page Setup dialog's current field.
    PageSetup,
    /// The table dialog's field.
    Table,
    /// A protection dialog's password field.
    Protection,
    /// The chart dialog's current field.
    Chart,
    /// The Sparkline Options dialog's current field.
    Sparkline,
    /// The Row Height or Column Width dialog's number.
    Size,
    /// The Go To dialog's Reference.
    GoTo,
    /// The current field of the editing dialog open (`forms.rs`).
    Form,
    /// The Calculation Options dialog's current limit.
    Calc,
    /// The current field of a dialog of the Data tab's tools.
    DataTool,
    /// A field of the Allow Edit Ranges dialog's range form.
    EditRanges(edit_ranges::Field),
    /// The current field of the Grouping or Insert Calculated Field
    /// dialog.
    Pivot,
    /// The file name of the backstage's Save As page, or a property of
    /// its Info page.
    Backstage,
    /// The Options dialog's current field.
    Options,
    /// The Colors dialog's current box.
    MoreColors,
    /// The name in the Style dialog.
    CellStyle,
    TableStyle,
    /// The name in Create New Theme Colors and Create New Theme Fonts.
    ThemeSet,
    /// The character code in the Symbol dialog.
    Symbol,
    /// The reply box of a card of the Comments pane.
    CommentReply,
    /// The text of a drawing for those who cannot see it.
    AltText,
    /// The search box of the PivotTable Fields pane.
    PivotSearch,
    /// The search box of the Navigation pane.
    Navigation,
    /// The text of the shape typed in (`shape_text.rs`).
    Shape,
    /// The name typed in a row of the Selection pane.
    ObjectName,
    /// A number of the Format Shape pane.
    FormatPane,
    /// The section of a header or footer typed in place in Page Layout
    /// view.
    HeaderFooter,
}

impl TextTarget {
    /// Whether the text is a password: shown as bullets, and told to
    /// nobody.
    fn is_secret(self) -> bool {
        match self {
            Self::Protection => true,
            Self::EditRanges(field) => field.secret(),
            _ => false,
        }
    }
}

/// One drawing of a target's text. The cell's entry is drawn twice, in
/// the cell and in the formula bar; the grid itself is where its text
/// input is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Surface {
    Grid,
    Cell,
    FormulaBar,
    Field(TextTarget),
}

impl Surface {
    fn target(self) -> TextTarget {
        match self {
            Self::Grid | Self::Cell | Self::FormulaBar => TextTarget::Cell,
            Self::Field(target) => target,
        }
    }
}

/// Where a surface's text was last drawn and the style it was drawn
/// with, for turning mouse positions into offsets and back.
#[derive(Clone)]
pub(super) struct TextLayout {
    bounds: Bounds<Pixels>,
    style: TextStyle,
    line_height: Pixels,
}

/// The layouts of the surfaces drawn in the last frame.
#[derive(Default)]
pub(super) struct TextLayouts(HashMap<Surface, TextLayout>);

/// Whether Cmd+Left/Right go to the ends of the line (macOS) rather than
/// by a word (Ctrl+Left/Right elsewhere).
const LINE_JUMPS: bool = cfg!(target_os = "macos");

/// Cmd/Ctrl+Left/Right in a text buffer, as the platform has them.
fn jump_in(b: &mut TextBuffer, forward: bool, extend: bool) {
    match (LINE_JUMPS, forward, extend) {
        (true, false, false) => b.move_home(),
        (true, true, false) => b.move_end(),
        (true, false, true) => b.select_home(),
        (true, true, true) => b.select_end(),
        (false, _, _) => b.move_word(forward, extend),
    }
}

/// Cmd/Ctrl+arrow on the grid: a jump to the edge of the data, or while
/// editing in place a move in the entry's text as the platform has it.
pub(super) fn jump(s: &mut GridState, dir: Direction, extend: bool) {
    if s.is_editing_in_place() {
        match dir {
            Direction::Left | Direction::Right => {
                let forward = dir == Direction::Right;
                if LINE_JUMPS {
                    s.line_edge(forward, extend);
                } else {
                    s.word_step(forward, extend);
                }
            }
            Direction::Up | Direction::Down => s.edit_text(|b| {
                b.move_to_edge(dir == Direction::Down, extend);
            }),
        }
    } else {
        s.key_jump(dir, extend);
    }
}

impl Workbook {
    /// The target whose text has keyboard focus.
    pub(super) fn focused_text(&self, window: &Window) -> Option<TextTarget> {
        if self.waits_for_sibling() {
            return None;
        }
        [
            TextTarget::Cell,
            TextTarget::NameBox,
            TextTarget::Search,
            TextTarget::Ribbon,
            TextTarget::Rename,
            TextTarget::Find(find::Field::Query),
            TextTarget::Find(find::Field::Replacement),
            TextTarget::Link(links::Field::Address),
            TextTarget::Link(links::Field::Text),
            TextTarget::Note,
            TextTarget::Validation,
            TextTarget::FormatCells,
            TextTarget::Names,
            TextTarget::Filter(filter::FilterField::Search),
            TextTarget::Filter(filter::FilterField::First),
            TextTarget::Filter(filter::FilterField::Second),
            TextTarget::Filter(filter::FilterField::Count),
            TextTarget::Conditional(conditional::Field::First),
            TextTarget::Conditional(conditional::Field::Second),
            TextTarget::RuleDialog,
            TextTarget::RuleRanges,
            TextTarget::PageSetup,
            TextTarget::Table,
            TextTarget::Protection,
            TextTarget::Chart,
            TextTarget::Sparkline,
            TextTarget::Size,
            TextTarget::GoTo,
            TextTarget::Form,
            TextTarget::Calc,
            TextTarget::DataTool,
            TextTarget::EditRanges(edit_ranges::Field::Title),
            TextTarget::EditRanges(edit_ranges::Field::Cells),
            TextTarget::EditRanges(edit_ranges::Field::Password),
            TextTarget::EditRanges(edit_ranges::Field::Confirm),
            TextTarget::Pivot,
            TextTarget::Backstage,
            TextTarget::Options,
            TextTarget::MoreColors,
            TextTarget::CellStyle,
            TextTarget::TableStyle,
            // The panes that share a focus: the one shown has the text.
            match self.task_panes.dock.shown() {
                Some(PaneId::AltText | PaneId::Accessibility) => TextTarget::AltText,
                Some(PaneId::Selection) => TextTarget::ObjectName,
                Some(PaneId::FormatShape) => TextTarget::FormatPane,
                _ => TextTarget::CommentReply,
            },
            TextTarget::ThemeSet,
            TextTarget::Symbol,
            TextTarget::PivotSearch,
            TextTarget::Navigation,
            TextTarget::Shape,
            TextTarget::HeaderFooter,
        ]
        .into_iter()
        .find(|t| self.focus_of(*t).is_focused(window))
    }

    /// The focus handle that gives `target` the keyboard.
    pub(super) fn focus_of(&self, target: TextTarget) -> &FocusHandle {
        match target {
            TextTarget::Cell => &self.focus,
            TextTarget::NameBox => &self.name_box_focus,
            TextTarget::Search => &self.search.focus,
            TextTarget::Ribbon => self.ribbon_text_focus(),
            TextTarget::Rename => &self.rename_focus,
            TextTarget::Find(field) => self.find.focus_handle(field),
            TextTarget::Link(field) => self.links.focus_handle(field),
            TextTarget::Note => &self.notes.focus,
            TextTarget::Validation => &self.validation.dialog_focus,
            TextTarget::FormatCells => &self.format_cells.focus,
            TextTarget::Names => &self.names.focus,
            TextTarget::Filter(_) => &self.filter_focus,
            TextTarget::Conditional(field) => self.conditional.focus_handle(field),
            TextTarget::RuleDialog => &self.conditional.dialog_focus,
            TextTarget::RuleRanges => self.conditional.panel_focus(),
            TextTarget::PageSetup => &self.print_ui.focus,
            TextTarget::Table => &self.tables.focus,
            TextTarget::Protection => &self.protection.focus,
            TextTarget::Chart => &self.charts.focus,
            TextTarget::Sparkline => &self.sparkline_ui.focus,
            TextTarget::Size => &self.size_ui.focus,
            TextTarget::GoTo => &self.go_to_ui.focus,
            TextTarget::Form => &self.forms.focus,
            TextTarget::Calc => &self.calc_ui.focus,
            TextTarget::DataTool => &self.data_ui.focus,
            TextTarget::EditRanges(_) => &self.edit_ranges.focus,
            TextTarget::Pivot => &self.pivots.focus,
            TextTarget::Backstage => &self.backstage.focus,
            TextTarget::Options => &self.options.focus,
            TextTarget::MoreColors => &self.more_colors.focus,
            TextTarget::CellStyle => &self.cell_styles.focus,
            TextTarget::TableStyle => &self.table_styles.focus,
            TextTarget::CommentReply | TextTarget::AltText => &self.task_panes.focus,
            TextTarget::ThemeSet => &self.themes.focus,
            TextTarget::Symbol => &self.symbols.focus,
            TextTarget::PivotSearch => &self.pivots.pane.focus,
            TextTarget::Navigation => &self.task_panes.nav.focus,
            TextTarget::Shape => &self.shape_tools.text_focus,
            TextTarget::ObjectName | TextTarget::FormatPane => &self.task_panes.focus,
            TextTarget::HeaderFooter => &self.page_layout.focus,
        }
    }

    /// The text of `target`, if it is open. The cell's is `None` outside
    /// an entry.
    pub(super) fn text_of(&self, target: TextTarget) -> Option<&TextBuffer> {
        match target {
            TextTarget::Cell => self.state.editor().map(|e| &e.buffer),
            TextTarget::NameBox => self.name_box.as_ref(),
            TextTarget::Search => Some(&self.search.text),
            TextTarget::Ribbon => self.ribbon_text(),
            TextTarget::Rename => self.renaming.as_ref(),
            TextTarget::Find(field) => Some(self.find.buffer_ref(field)),
            TextTarget::Link(field) => Some(self.links.buffer_ref(field)),
            TextTarget::Note => Some(&self.notes.text),
            TextTarget::Validation => self.validation.dialog.as_ref().and_then(|d| d.buffer_ref()),
            TextTarget::FormatCells => self
                .format_cells
                .dialog
                .as_ref()
                .and_then(|d| d.buffer_ref()),
            TextTarget::Names => self.names.buffer_ref(),
            TextTarget::Filter(field) => self
                .filter_menu
                .as_ref()
                .filter(|m| m.field_is(field))
                .map(|m| m.buffer_ref()),
            TextTarget::Conditional(field) => Some(self.conditional.buffer_ref(field)),
            TextTarget::RuleDialog => self.conditional.dialog_buffer_ref(),
            TextTarget::RuleRanges => self.conditional.panel_buffer_ref(),
            TextTarget::PageSetup => self.print_ui.dialog.as_ref().and_then(|d| d.buffer_ref()),
            TextTarget::Table => self.tables.buffer_ref(),
            TextTarget::Protection => self.protection.buffer_ref(),
            TextTarget::Chart => self.charts.buffer_ref(),
            TextTarget::Sparkline => self.sparkline_ui.buffer_ref(),
            TextTarget::Size => self.size_ui.buffer_ref(),
            TextTarget::GoTo => self.go_to_ui.buffer_ref(),
            TextTarget::Form => self.forms.buffer_ref(),
            TextTarget::Calc => self.calc_ui.buffer_ref(),
            TextTarget::DataTool => self.data_ui.buffer_ref(),
            TextTarget::EditRanges(field) => self.edit_ranges.buffer_ref(field),
            TextTarget::Pivot => self.pivots.fields.buffer_ref(),
            TextTarget::Backstage if self.print_ui.preview.is_some() => {
                self.print_ui.printing.buffer_ref()
            }
            TextTarget::Backstage => self.backstage.buffer_ref(),
            TextTarget::MoreColors => self.more_colors.buffer_ref(),
            TextTarget::CellStyle => self.cell_styles.buffer_ref(),
            TextTarget::TableStyle => self.table_styles.buffer_ref(),
            TextTarget::ThemeSet => self.themes.buffer_ref(),
            TextTarget::Symbol => self.symbols.buffer_ref(),
            TextTarget::Options => self.options.dialog.as_ref().and_then(|d| d.buffer_ref()),
            TextTarget::CommentReply => self.reply_buffer_ref(),
            TextTarget::AltText => self.alt_buffer_ref(),
            TextTarget::PivotSearch => self.pivots.pane.buffer_ref(),
            TextTarget::Navigation => Some(&self.task_panes.nav.search),
            TextTarget::Shape => self.shape_tools.typing.as_ref().map(|t| &t.text),
            TextTarget::ObjectName => self.task_panes.objects.naming.as_ref().map(|(_, n)| n),
            TextTarget::FormatPane => self.task_panes.format.buffer_ref(),
            TextTarget::HeaderFooter => self.page_layout.buffer_ref(),
        }
    }

    /// Edits the text of `target` with `f`, if it is open. The cell's
    /// entry goes through the grid, so a reference being pointed at is
    /// dropped as any typing drops it.
    pub(super) fn edit_text_of(
        &mut self,
        target: TextTarget,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut TextBuffer),
    ) {
        match target {
            TextTarget::Cell => self.update_at_once(cx, |s| s.edit_text(f)),
            TextTarget::NameBox => {
                if let Some(b) = &mut self.name_box {
                    f(b);
                }
            }
            TextTarget::Rename => {
                if let Some(b) = &mut self.renaming {
                    f(b);
                }
            }
            TextTarget::Ribbon => self.edit_ribbon_text(f),
            TextTarget::Search => {
                // What is typed changes the results: back to the first.
                f(&mut self.search.text);
                self.search.selected = 0;
            }
            TextTarget::Find(field) => f(self.find.buffer(field)),
            TextTarget::Link(field) => f(self.links.buffer(field)),
            TextTarget::Note => f(&mut self.notes.text),
            TextTarget::Validation => {
                if let Some(b) = self.validation.dialog.as_mut().and_then(|d| d.buffer()) {
                    f(b);
                }
            }
            TextTarget::CellStyle => {
                if let Some(b) = self.cell_styles.buffer() {
                    f(b);
                }
            }
            TextTarget::TableStyle => {
                if let Some(b) = self.table_styles.buffer() {
                    f(b);
                }
            }
            TextTarget::ThemeSet => {
                if let Some(b) = self.themes.buffer() {
                    f(b);
                }
            }
            TextTarget::Symbol => {
                if let Some(b) = self.symbols.buffer() {
                    f(b);
                }
                self.symbol_code_typed();
            }
            TextTarget::MoreColors => {
                if let Some(b) = self.more_colors.buffer() {
                    f(b);
                }
            }
            TextTarget::FormatCells => {
                if let Some(b) = self.format_cells.dialog.as_mut().and_then(|d| d.buffer()) {
                    f(b);
                }
            }
            TextTarget::Names => {
                if let Some(b) = self.names.buffer() {
                    f(b);
                }
            }
            TextTarget::Filter(field) => {
                if let Some(m) = self.filter_menu.as_mut().filter(|m| m.field_is(field)) {
                    f(m.buffer());
                }
            }
            TextTarget::Conditional(field) => f(self.conditional.buffer(field)),
            TextTarget::RuleRanges => {
                if let Some(b) = self.conditional.panel_buffer() {
                    f(b);
                }
            }
            TextTarget::RuleDialog => {
                if let Some(b) = self.conditional.dialog_buffer() {
                    f(b);
                }
            }
            TextTarget::PageSetup => {
                if let Some(b) = self.print_ui.dialog.as_mut().and_then(|d| d.buffer()) {
                    f(b);
                }
            }
            TextTarget::Table => {
                if let Some(b) = self.tables.buffer() {
                    f(b);
                }
            }
            TextTarget::Protection => {
                if let Some(b) = self.protection.buffer() {
                    f(b);
                }
            }
            TextTarget::Chart => {
                if let Some(b) = self.charts.buffer() {
                    f(b);
                }
            }
            TextTarget::Sparkline => {
                if let Some(b) = self.sparkline_ui.buffer() {
                    f(b);
                }
            }
            TextTarget::Size => {
                if let Some(b) = self.size_ui.buffer() {
                    f(b);
                }
            }
            TextTarget::GoTo => {
                if let Some(b) = self.go_to_ui.buffer() {
                    f(b);
                }
            }
            TextTarget::Form => {
                if let Some(b) = self.forms.buffer() {
                    f(b);
                }
                self.arguments_edited(cx);
            }
            TextTarget::Calc => {
                if let Some(b) = self.calc_ui.buffer() {
                    f(b);
                }
            }
            TextTarget::DataTool => {
                if let Some(b) = self.data_ui.buffer() {
                    f(b);
                }
            }
            TextTarget::EditRanges(field) => {
                if let Some(b) = self.edit_ranges.buffer(field) {
                    f(b);
                }
            }
            TextTarget::Pivot => {
                if let Some(b) = self.pivots.fields.buffer() {
                    f(b);
                }
            }
            TextTarget::Backstage if self.print_ui.preview.is_some() => {
                if let Some(b) = self.print_ui.printing.buffer() {
                    f(b);
                }
            }
            TextTarget::Backstage => {
                if let Some(b) = self.backstage.buffer() {
                    f(b);
                }
                self.backstage.save.error = None;
            }
            TextTarget::Options => {
                if let Some(b) = self.options.dialog.as_mut().and_then(|d| d.buffer()) {
                    f(b);
                }
            }
            TextTarget::AltText => {
                if let Some(b) = self.alt_buffer() {
                    f(b);
                }
            }
            TextTarget::CommentReply => {
                if let Some(b) = self.reply_buffer() {
                    f(b);
                }
            }
            TextTarget::Navigation => f(&mut self.task_panes.nav.search),
            TextTarget::Shape => self.edit_shape_text(cx, f),
            TextTarget::ObjectName => {
                if let Some((_, b)) = &mut self.task_panes.objects.naming {
                    f(b);
                }
            }
            TextTarget::FormatPane => {
                if let Some(b) = self.task_panes.format.buffer() {
                    f(b);
                }
            }
            TextTarget::HeaderFooter => {
                if let Some(b) = self.page_layout.buffer() {
                    f(b);
                }
            }
            TextTarget::PivotSearch => {
                if let Some(b) = self.pivots.pane.buffer() {
                    f(b);
                }
            }
        }
        cx.notify();
    }

    /// Types `text` into `target`, in place of `range` (bytes) when given,
    /// else of the selection. Typing into the grid starts an entry. What
    /// is typed into a cell goes to [`GridState::type_text`], which
    /// corrects and completes it.
    fn type_into(
        &mut self,
        target: TextTarget,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target == TextTarget::Cell && self.state.editor().is_none() {
            // Typed with a shape selected, it is the shape's.
            if let Some(id) = self.state.selected_drawing().map(|d| d.id)
                && self.state.takes_text(id)
            {
                self.type_in_shape(id, Some(text), window, cx);
                return;
            }
            if text == " " && self.state.checkbox(self.state.active()).is_some() {
                self.update(cx, |s| {
                    s.toggle_checkboxes();
                });
                return;
            }
            let text = text.to_owned();
            self.edit_active(move |s| s.type_text(&text), window, cx);
            return;
        }
        if target == TextTarget::Validation
            && let Some(d) = &mut self.validation.dialog
        {
            d.error = None;
        }
        if target == TextTarget::Cell && range.is_none() {
            self.update_at_once(cx, |s| s.type_text(text));
            cx.notify();
            return;
        }
        // The marks an equation is typed in with mean one, wherever a text
        // on the clipboard has them from.
        let text = match target {
            TextTarget::Shape => Cow::Owned(zcel_core::math::edit::cleaned(text)),
            _ => Cow::Borrowed(self.fitting(target, range.clone(), text)),
        };
        self.edit_text_of(target, cx, |b| match range {
            Some(range) => b.replace(range, &text),
            None => b.insert(&text),
        });
    }

    /// The text drawn on `surface`: its target's entry, or for the cell
    /// outside an entry the active cell's input as the formula bar shows
    /// it.
    fn surface_text(&self, surface: Surface) -> Option<String> {
        match self.text_of(surface.target()) {
            Some(b) => Some(b.text().to_owned()),
            None if surface.target() == TextTarget::Cell => {
                Some(self.state.formula_text().into_owned())
            }
            None => None,
        }
    }

    /// The runs the text on `surface` is drawn in, each with the style
    /// over the cell's it is drawn in: the cell's entry in runs, as the
    /// cell shows it while it is edited. The formula bar, as Excel's,
    /// shows the text plain.
    fn drawn_runs(&self, surface: Surface) -> Vec<(Range<usize>, CellStyle, VertAlign)> {
        let Some(b) = self
            .text_of(TextTarget::Cell)
            .filter(|b| surface == Surface::Cell && b.is_rich())
        else {
            return Vec::new();
        };
        let style = self.state.style_at(self.state.active());
        b.spans()
            .into_iter()
            .map(|(range, font)| {
                let script = font.map_or(VertAlign::Baseline, |f| f.vert_align);
                (range, rich::run_style(font, &style), script)
            })
            .collect()
    }

    /// Where each character boundary of `line`, which starts at byte
    /// `line_start` of the text on `surface`, is across it: the offset in
    /// the line and its x. Text in runs is measured run by run.
    fn line_xs(
        &self,
        surface: Surface,
        layout: &TextLayout,
        window: &Window,
        line_start: usize,
        line: &str,
    ) -> Vec<(usize, Pixels)> {
        let ends = line.char_indices().map(|(i, _)| i).chain([line.len()]);
        let runs = self.drawn_runs(surface);
        if runs.is_empty() {
            let shaped = shape(window, layout, line);
            return ends.map(|i| (i, shaped.x_for_index(i))).collect();
        }
        let text = self.surface_text(surface).unwrap_or_default();
        ends.map(|i| {
            let upto = line_start + i;
            let x: f32 = runs
                .iter()
                .filter(|(r, _, _)| r.start < upto && r.end > line_start)
                .map(|(r, style, script)| {
                    let (a, b) = (r.start.max(line_start), r.end.min(upto));
                    styling::styled_text_width(
                        window,
                        &text[a..b],
                        &rich::drawn_style(style, *script),
                    )
                })
                .sum();
            (i, px(x))
        })
        .collect()
    }

    /// The byte offset in the text drawn on `surface` nearest to `point`
    /// on screen.
    pub(super) fn text_offset_at(
        &self,
        surface: Surface,
        point: Point<Pixels>,
        window: &Window,
    ) -> Option<usize> {
        let layout = self.text_layouts.0.get(&surface)?;
        let text = self.surface_text(surface)?;
        let lines: Vec<&str> = text.split('\n').collect();
        let line_ix = (f32::from(point.y - layout.bounds.origin.y) / f32::from(layout.line_height))
            .floor()
            .clamp(0., (lines.len() - 1) as f32) as usize;
        let line_start: usize = lines[..line_ix].iter().map(|l| l.len() + 1).sum();
        let line = lines[line_ix];
        let x = point.x - layout.bounds.origin.x;
        let nearest = self
            .line_xs(surface, layout, window, line_start, line)
            .into_iter()
            .min_by(|a, b| f32::from((a.1 - x).abs()).total_cmp(&f32::from((b.1 - x).abs())))
            .map_or(0, |(i, _)| i);
        Some(line_start + nearest.min(line.len()))
    }

    /// Where byte `offset` of the text drawn on `surface` is on screen:
    /// the top-left of a caret there.
    fn text_position_of(
        &self,
        surface: Surface,
        offset: usize,
        window: &Window,
    ) -> Option<(Point<Pixels>, Pixels)> {
        let layout = self.text_layouts.0.get(&surface)?;
        let text = self.surface_text(surface)?;
        let offset = offset.min(text.len());
        let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
        let line_ix = text[..line_start].matches('\n').count();
        let line_end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
        let x = self
            .line_xs(
                surface,
                layout,
                window,
                line_start,
                &text[line_start..line_end],
            )
            .into_iter()
            .find(|(i, _)| *i == offset - line_start)
            .map_or(px(0.), |(_, x)| x);
        let y = layout.line_height * line_ix as f32;
        Some((layout.bounds.origin + gpui::point(x, y), layout.line_height))
    }

    /// A mouse press on the text of `surface`: puts the caret where it
    /// landed, or with Shift extends the selection to there; a double
    /// click selects the word, a triple click everything. Dragging on
    /// extends the selection.
    pub(super) fn text_mouse_down(
        &mut self,
        surface: Surface,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = surface.target();
        let Some(pos) = self
            .text_offset_at(surface, event.position, window)
            .or_else(|| self.text_of(target).map(|b| b.text().len()))
        else {
            return;
        };
        let extend = event.modifiers.shift;
        match event.click_count {
            1 => match target {
                TextTarget::Cell => self.update_at_once(cx, |s| s.place_caret(pos, extend)),
                _ => self.edit_text_of(target, cx, |b| b.move_to(pos, extend)),
            },
            2 => match target {
                TextTarget::Cell => self.update_at_once(cx, |s| s.select_word_at(pos)),
                _ => self.edit_text_of(target, cx, |b| b.select_word_at(pos)),
            },
            _ => match target {
                TextTarget::Cell => {
                    self.update_at_once(cx, |s| s.edit_text(TextBuffer::select_all))
                }
                _ => self.edit_text_of(target, cx, TextBuffer::select_all),
            },
        }
        if event.click_count == 1 {
            self.drag = Drag::Text(surface);
        }
        cx.notify();
    }

    /// The pointer dragging over the text of `surface` with the button
    /// down: extends the selection to under it.
    pub(super) fn text_drag_to(
        &mut self,
        surface: Surface,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pos) = self.text_offset_at(surface, position, window) else {
            return;
        };
        let target = surface.target();
        let unchanged = self.text_of(target).is_some_and(|b| b.cursor() == pos);
        if unchanged {
            return;
        }
        match target {
            TextTarget::Cell => self.update_at_once(cx, |s| s.place_caret(pos, true)),
            _ => self.edit_text_of(target, cx, |b| b.move_to(pos, true)),
        }
    }

    /// The text of `surface` drawn with its selection highlighted, its
    /// caret when the target has focus, and the text an input method is
    /// composing underlined; a line per line. Outside an entry the cell's
    /// surfaces show the active cell's input without a caret. Where the
    /// text lands is remembered for the mouse.
    pub(super) fn text_view(
        &self,
        surface: Surface,
        line_h: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let target = surface.target();
        // A dialog whose focus is on a button or a box shows no caret.
        let focused = self.focus_of(target).is_focused(window)
            && !(matches!(surface, Surface::Field(_)) && self.dialog_keys.on_control());
        let (text, cursor, selection) = match self.text_of(target) {
            Some(b) => (b.text().to_owned(), Some(b.cursor()), b.selection()),
            None => (self.surface_text(surface).unwrap_or_default(), None, None),
        };
        let cursor = cursor.filter(|_| focused);
        let colored = match surface {
            Surface::Cell | Surface::FormulaBar | Surface::Grid => self.reference_colors(),
            Surface::Field(_) => Vec::new(),
        };
        let runs = self.drawn_runs(surface);
        // An entry in the cell is on the sheet, which keeps its own
        // colours in both themes.
        let on_sheet = surface == Surface::Cell;
        let marked = self.marked.clone().filter(|m| {
            focused
                && m.end <= text.len()
                && text.is_char_boundary(m.start)
                && text.is_char_boundary(m.end)
        });

        let mut lines = div().flex().flex_col().items_start();
        let mut start = 0;
        for line in text.split('\n') {
            let end = start + line.len();
            let mut cuts: Vec<usize> = vec![start, end];
            for r in selection.iter().chain(marked.iter()) {
                cuts.extend([r.start, r.end]);
            }
            for (r, _) in &colored {
                cuts.extend([r.start, r.end]);
            }
            for (r, _, _) in &runs {
                cuts.extend([r.start, r.end]);
            }
            cuts.extend(cursor);
            cuts.retain(|c| (start..=end).contains(c));
            cuts.sort_unstable();
            cuts.dedup();
            // Runs share a baseline, as the cell draws them.
            let mut row = div()
                .flex()
                .when(runs.is_empty(), |d| d.items_center())
                .when(!runs.is_empty(), |d| d.items_baseline())
                .h(px(line_h))
                .whitespace_nowrap();
            for pair in cuts.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if cursor == Some(a) {
                    row = row.child(caret(line_h, on_sheet));
                }
                let selected = selection
                    .as_ref()
                    .is_some_and(|s| s.start <= a && b <= s.end);
                let composing = marked.as_ref().is_some_and(|m| m.start <= a && b <= m.end);
                let color = colored
                    .iter()
                    .find(|(r, _)| r.start <= a && b <= r.end)
                    .map(|(_, c)| *c);
                let run = runs.iter().find(|(r, _, _)| r.start <= a && b <= r.end);
                let span = match run {
                    Some((_, style, script)) => rich::run_text(div(), style, *script),
                    None => div(),
                };
                let span = span
                    .when(selected, |d| {
                        d.bg(if on_sheet {
                            colors::cell_text_selection()
                        } else {
                            colors::text_selection()
                        })
                    })
                    .when(composing, |d| d.text_decoration_1())
                    .when_some(color, |d, c| d.text_color(c))
                    .child(SharedString::from(if target.is_secret() {
                        // Passwords show as bullets.
                        "\u{2022}".repeat(text[a..b].chars().count())
                    } else {
                        text[a..b].to_owned()
                    }));
                row = row.child(span);
            }
            if cursor == Some(end) {
                row = row.child(caret(line_h, on_sheet));
            }
            lines = lines.child(row);
            start = end + 1;
        }
        lines
            .when(!runs.is_empty(), |d| d.line_height(px(line_h)))
            .relative()
            .child(self.text_layer(surface, cx))
    }

    /// An invisible layer over a surface's text that remembers where it
    /// was drawn and the font it was drawn with. On the grid, and on a
    /// field with focus, it also takes the window's text input.
    pub(super) fn text_layer(&self, surface: Surface, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let takes_input = match surface {
            Surface::Grid | Surface::Field(_) => Some(self.focus_of(surface.target()).clone()),
            Surface::Cell | Surface::FormulaBar => None,
        };
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let layout = TextLayout {
                    bounds,
                    style: window.text_style(),
                    line_height: window.line_height(),
                };
                if let Some(focus) = takes_input
                    && focus.is_focused(window)
                {
                    window.handle_input(
                        &focus,
                        ElementInputHandler::new(bounds, entity.clone()),
                        cx,
                    );
                }
                entity.update(cx, |wb, _| {
                    wb.text_layouts.0.insert(surface, layout);
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The editing keys and mouse of a text field that holds `target`:
    /// moving and selecting, deleting, the clipboard, and clicks that
    /// focus the field and place the caret. The field's own keys (Enter,
    /// Escape, Tab) stay with it.
    pub(super) fn text_field<E: InteractiveElement>(
        &self,
        el: E,
        target: TextTarget,
        cx: &mut Context<Self>,
    ) -> E {
        let focus = self.focus_of(target).clone();
        self.text_keys(el, target, cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&focus, cx);
                this.text_mouse_down(Surface::Field(target), event, window, cx);
            }),
        )
    }

    /// The editing keys of a text field that holds `target`. They wait
    /// while a dialog's focus is on a control that is not a text field.
    pub(super) fn text_keys<E: InteractiveElement>(
        &self,
        el: E,
        target: TextTarget,
        cx: &mut Context<Self>,
    ) -> E {
        macro_rules! edits {
            ($el:expr, { $($action:ty => $f:expr),* $(,)? }) => {
                $el$(.on_action(cx.listener(move |this, _: &$action, _, cx| {
                    let f: fn(&mut TextBuffer) = $f;
                    if !this.dialog_keys.on_control() {
                        this.edit_text_of(target, cx, f);
                    }
                })))*
            };
        }
        let el = edits!(el, {
            Backspace => TextBuffer::backspace,
            Delete => TextBuffer::delete,
            DeleteWordBack => TextBuffer::delete_word_back,
            MoveLeft => TextBuffer::move_left,
            MoveRight => TextBuffer::move_right,
            SelectLeft => TextBuffer::select_left,
            SelectRight => TextBuffer::select_right,
            Home => TextBuffer::move_home,
            End => TextBuffer::move_end,
            SelectHome => TextBuffer::select_home,
            SelectEnd => TextBuffer::select_end,
            JumpLeft => |b| jump_in(b, false, false),
            JumpRight => |b| jump_in(b, true, false),
            JumpSelectLeft => |b| jump_in(b, false, true),
            JumpSelectRight => |b| jump_in(b, true, true),
            WordLeft => |b| b.move_word(false, false),
            WordRight => |b| b.move_word(true, false),
            SelectWordLeft => |b| b.move_word(false, true),
            SelectWordRight => |b| b.move_word(true, true),
            SelectAll => TextBuffer::select_all,
        });
        el.on_action(cx.listener(move |this, _: &Copy, _, cx| {
            if !this.dialog_keys.on_control() {
                this.copy_field_text(target, false, cx);
            }
        }))
        .on_action(cx.listener(move |this, _: &Cut, _, cx| {
            if !this.dialog_keys.on_control() {
                this.copy_field_text(target, true, cx);
            }
        }))
        .on_action(cx.listener(move |this, _: &Paste, _, cx| {
            if this.dialog_keys.on_control() {
                return;
            }
            let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                return;
            };
            let text = this.lines_for(target, &text);
            let text = this.fitting(target, None, &text).to_owned();
            this.edit_text_of(target, cx, |b| b.paste(&text));
        }))
        // A line break has no place in a field but a note's; keep it from
        // the grid.
        .on_action(cx.listener(move |this, _: &NewLine, _, cx| {
            let lines = match target {
                TextTarget::Note | TextTarget::HeaderFooter => true,
                TextTarget::Form => this.forms.lines_active(),
                TextTarget::Validation => this.validation.lines_active(),
                _ => false,
            };
            if lines {
                let line = this.fitting(target, None, "\n");
                this.edit_text_of(target, cx, |b| b.insert(line));
            }
        }))
        // Undo and Redo in a field are of its text, never of the sheet
        // behind it.
        .on_action(cx.listener(move |this, _: &Undo, _, cx| this.undo_in_field(target, true, cx)))
        .on_action(cx.listener(move |this, _: &Redo, _, cx| this.undo_in_field(target, false, cx)))
    }

    /// Undo, or Redo without `back`, in the text of the field `target`. A
    /// password is not brought back, and a shape's text has steps of its
    /// own.
    fn undo_in_field(&mut self, target: TextTarget, back: bool, cx: &mut Context<Self>) {
        if self.dialog_keys.on_control() || target.is_secret() || target == TextTarget::Shape {
            return;
        }
        let can = self
            .text_of(target)
            .is_some_and(|b| if back { b.can_undo() } else { b.can_redo() });
        if can {
            self.marked = None;
            self.edit_text_of(target, cx, |b| {
                if back {
                    b.undo()
                } else {
                    b.redo()
                };
            });
        }
    }

    /// What `target` has room for of `text`, which goes where `range` or
    /// else what is selected is: the messages of Data Validation take so
    /// many characters.
    fn fitting<'a>(
        &self,
        target: TextTarget,
        range: Option<Range<usize>>,
        text: &'a str,
    ) -> &'a str {
        match (target, &self.validation.dialog) {
            (TextTarget::Validation, Some(d)) => d.fitting(range, text),
            _ => text,
        }
    }

    /// What `target` takes of `text` from elsewhere: a field holds one
    /// line, the first; a note keeps its line breaks.
    fn lines_for(&self, target: TextTarget, text: &str) -> String {
        let several = match target {
            TextTarget::Note | TextTarget::Shape | TextTarget::HeaderFooter => true,
            TextTarget::Form => self.forms.lines_active(),
            TextTarget::Validation => self.validation.lines_active(),
            _ => false,
        };
        if several {
            let text = text.trim_end_matches(['\r', '\n']).replace("\r\n", "\n");
            match target {
                TextTarget::Shape => zcel_core::math::edit::cleaned(&text),
                _ => text,
            }
        } else {
            text.lines().next().unwrap_or_default().to_owned()
        }
    }

    /// Puts `text` in `target` in place of all it holds, as typing over
    /// it does.
    pub(super) fn replace_text(
        &mut self,
        target: TextTarget,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.lines_for(target, text);
        self.edit_text_of(target, cx, TextBuffer::select_all);
        self.type_into(target, None, &text, window, cx);
    }

    /// Copies the selected text of `target` to the clipboard, and with
    /// `cut` takes it out.
    fn copy_field_text(&mut self, target: TextTarget, cut: bool, cx: &mut Context<Self>) {
        // A password is typed and pasted, never copied out.
        if target.is_secret() {
            return;
        }
        let Some(text) = self
            .text_of(target)
            .map(|b| match (target, b.selection()) {
                // An equation of a shape's text goes out in linear form,
                // without the marks it is typed in with.
                (TextTarget::Shape, Some(range)) => zcel_core::math::edit::plain(b.text(), range),
                _ => b.selected_text().to_owned(),
            })
            .filter(|t| !t.is_empty())
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if cut {
            self.edit_text_of(target, cx, |b| b.insert(""));
        }
    }

    /// The bounds of the active cell on screen, for an input method's
    /// candidate window when the entry has not been drawn.
    fn active_cell_bounds(&self) -> Option<Bounds<Pixels>> {
        let grid = &self.text_layouts.0.get(&Surface::Grid)?.bounds;
        let active = self.state.active();
        let origin =
            grid.origin + gpui::point(px(self.col_x(active.col)), px(self.row_y(active.row)));
        Some(Bounds::new(
            origin,
            size(
                px(self.state.col_width(active.col)),
                px(self.state.row_height(active.row)),
            ),
        ))
    }
}

/// `line` shaped in the font `layout` was drawn with.
fn shape(window: &Window, layout: &TextLayout, line: &str) -> gpui::ShapedLine {
    let font_size = layout.style.font_size.to_pixels(window.rem_size());
    window.text_system().shape_line(
        SharedString::from(line.to_owned()),
        font_size,
        &[layout.style.to_run(line.len())],
        None,
    )
}

/// The caret: a thin bar as tall as a line of text.
fn caret(line_h: f32, on_sheet: bool) -> Div {
    div()
        .flex_none()
        .w(px(tokens::STROKE_THIN))
        .h(px(line_h - 4.))
        .bg(if on_sheet {
            colors::cell_text()
        } else {
            colors::fg1()
        })
}

impl EntityInputHandler for Workbook {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let target = self.focused_text(window)?;
        let b = self.text_of(target)?;
        let start = b.byte_of_utf16(range_utf16.start);
        let end = b.byte_of_utf16(range_utf16.end).max(start);
        let adjusted = b.utf16_of_byte(start)..b.utf16_of_byte(end);
        *adjusted_range = Some(adjusted.clone());
        // The system is told a password's length and not its text.
        if target.is_secret() {
            return Some("\u{2022}".repeat(adjusted.len()));
        }
        Some(b.text()[start..end].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let b = self.text_of(self.focused_text(window)?)?;
        let (anchor, cursor) = (b.anchor(), b.cursor());
        Some(UTF16Selection {
            range: b.utf16_of_byte(anchor.min(cursor))..b.utf16_of_byte(anchor.max(cursor)),
            reversed: cursor < anchor,
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let b = self.text_of(self.focused_text(window)?)?;
        let m = self.marked.clone()?;
        // Undo may have taken away what was composed.
        b.text().get(m.clone())?;
        Some(b.utf16_of_byte(m.start)..b.utf16_of_byte(m.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.focused_text(window) else {
            return;
        };
        // In a dialog with the focus on a button, a box or a choice,
        // Space presses it and nothing is typed.
        if target != TextTarget::Cell && self.dialog_keys.on_control() {
            if text == " " {
                self.dialog_space(window, cx);
            } else if target == TextTarget::Form {
                self.function_list_typed(text, window, cx);
            }
            return;
        }
        let marked = self.marked.take();
        let mut range = match (&range_utf16, self.text_of(target)) {
            (Some(r), Some(b)) => Some(b.byte_of_utf16(r.start)..b.byte_of_utf16(r.end)),
            (None, Some(b)) => marked.filter(|m| b.text().get(m.clone()).is_some()),
            (_, None) => None,
        };
        // What an input method was composing in a cell is typed once it is
        // done: then it is corrected and completed as any typing is.
        if target == TextTarget::Cell
            && range_utf16.is_none()
            && !text.is_empty()
            && let Some(composed) = range.take()
        {
            self.edit_text_of(target, cx, |b| b.select_composed(composed));
        }
        self.type_into(target, range, text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.focused_text(window) else {
            return;
        };
        if target != TextTarget::Cell && self.dialog_keys.on_control() {
            return;
        }
        let marked = self.marked.take();
        let range = match (range_utf16, self.text_of(target)) {
            (Some(r), Some(b)) => Some(b.byte_of_utf16(r.start)..b.byte_of_utf16(r.end)),
            (None, Some(b)) => marked
                .filter(|m| b.text().get(m.clone()).is_some())
                .or_else(|| b.selection().or(Some(b.cursor()..b.cursor()))),
            (_, None) => None,
        };
        let mut start = range.as_ref().map_or(0, |r| r.start);
        self.state.set_composing(true);
        self.type_into(target, range, new_text, window, cx);
        self.state.set_composing(false);
        let mut target = target;
        if target == TextTarget::Cell && self.typing_shape().is_some() {
            // The first of what is composed went into the shape selected.
            target = TextTarget::Shape;
            let end = self.text_of(target).map_or(0, |b| b.cursor());
            start = end.saturating_sub(new_text.len());
        }
        let Some(text) = self.text_of(target) else {
            // The entry waits on a prompt; the composition lands when it
            // is answered.
            return;
        };
        if target == TextTarget::Shape
            && text.text().get(start..start + new_text.len()) != Some(new_text)
        {
            // An equation took it in otherwise than it was typed.
            cx.notify();
            return;
        }
        self.marked = Some(start..start + new_text.len());
        if let Some(sel) = new_selected_range_utf16 {
            let (a, b) = (
                utf16_len_bytes(new_text, sel.start),
                utf16_len_bytes(new_text, sel.end),
            );
            self.edit_text_of(target, cx, |buf| {
                buf.select_composed(start + a..start + b);
            });
        }
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let target = self.focused_text(window)?;
        let surface = match target {
            TextTarget::Cell => Surface::Cell,
            t => Surface::Field(t),
        };
        let start = self
            .text_of(target)
            .map(|b| b.byte_of_utf16(range_utf16.start));
        if let Some(start) = start
            && let Some((origin, height)) = self.text_position_of(surface, start, window)
        {
            return Some(Bounds::new(origin, size(px(1.), height)));
        }
        match target {
            TextTarget::Cell => self.active_cell_bounds().or(Some(element_bounds)),
            _ => Some(element_bounds),
        }
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let target = self.focused_text(window)?;
        let surface = match target {
            TextTarget::Cell => Surface::Cell,
            t => Surface::Field(t),
        };
        let offset = self.text_offset_at(surface, point, window)?;
        Some(self.text_of(target)?.utf16_of_byte(offset))
    }
}

/// The byte length of the first `units` UTF-16 units of `s`.
fn utf16_len_bytes(s: &str, units: usize) -> usize {
    let mut count = 0;
    for (i, c) in s.char_indices() {
        if count >= units {
            return i;
        }
        count += c.len_utf16();
    }
    s.len()
}
