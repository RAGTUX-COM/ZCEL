//! Cell Styles of the Home tab: the gallery of the book's styles and
//! Excel's built-in ones, each drawn in itself, the menu a right-click
//! opens on one, the Style dialog (New, Modify, Duplicate) and Merge
//! Styles. What a style does to cells is `state/cell_styles.rs`.

mod describe;
#[cfg(test)]
mod tests;

use gpui::{
    AnyElement, App, Context, Div, ElementId, FocusHandle, MenuItem, MouseButton, MouseDownEvent,
    Pixels, Point, PromptLevel, Stateful, Window, actions, div, point, prelude::*, px,
};
use zcel_core::{
    CellStyle, MAX_STYLE_NAME, NamedStyle, NumberFormat, Side, StyleGroup, StyleName, StylePart,
    StyleParts, TextBuffer,
};

use super::dialog_field::{disabled_field, error_line};
use super::text_input::TextTarget;
use super::{
    Cancel, Confirm, ContextMenu, Workbook, border_lines, colors, dialog, styling, widgets,
};
use crate::state::NORMAL;
use crate::state::metrics::PX_PER_POINT;

actions!(
    zcel,
    [
        /// Opens the gallery.
        CellStyles,
        NewCellStyle,
        MergeCellStyles,
        /// What the menu of a style does to it.
        ApplyCellStyle,
        ModifyCellStyle,
        DuplicateCellStyle,
        DeleteCellStyle
    ]
);

/// A style's picture in the gallery, and how many go in a row: Excel's
/// measures.
pub(super) const CELL: (f32, f32) = (100., 22.);
const COLUMNS: usize = 6;
/// The room round a picture in its cell, with the cell's border.
const FRAME: f32 = 2.;
/// What `widgets::gallery` leaves between cells.
const GAP: f32 = 4.;
const ROW_W: f32 = COLUMNS as f32 * (CELL.0 + 2. * FRAME + 2. + GAP) - GAP;
const GALLERY_W: f32 = ROW_W + 26.;
const DIALOG_W: f32 = 440.;
const MERGE_W: f32 = 311.;
const LIST_H: f32 = 174.;
const DIALOG_CONTEXT: &str = "StyleDialog";

/// The Style dialog.
struct StyleDialog {
    /// The style being changed; a new one has none.
    old: Option<NamedStyle>,
    name: TextBuffer,
    parts: StyleParts,
    look: CellStyle,
    format: NumberFormat,
    error: Option<&'static str>,
}

impl StyleDialog {
    fn new(style: NamedStyle, old: Option<NamedStyle>) -> Self {
        let mut name = TextBuffer::new(style.name.name());
        name.select_all();
        Self {
            old,
            name,
            parts: style.parts,
            look: style.look,
            format: style.format,
            error: None,
        }
    }

    /// Whether the name can be typed: a built-in style keeps its own.
    fn can_rename(&self) -> bool {
        self.old.as_ref().is_none_or(|s| s.builtin.is_none())
    }

    /// The style as the dialog has it.
    fn style(&self) -> NamedStyle {
        NamedStyle {
            builtin: self.old.as_ref().and_then(|s| s.builtin),
            parts: self.parts,
            ..NamedStyle::new(self.name.text().trim(), self.look, self.format.clone())
        }
    }

    /// Takes what Format Cells made of the style: a part changed there is
    /// one the style has.
    fn reformat(&mut self, look: CellStyle, format: NumberFormat) {
        for part in StylePart::ALL {
            let same = match part {
                StylePart::Number => format.code() == self.format.code(),
                _ => look.same_part(&self.look, part),
            };
            if !same {
                self.parts = self.parts.with(part, true);
            }
        }
        (self.look, self.format) = (look, format);
    }
}

/// The Merge Styles dialog: the other books open, with their styles.
struct MergeDialog {
    books: Vec<(String, Vec<NamedStyle>)>,
    chosen: Option<usize>,
}

pub(super) struct CellStylesUi {
    gallery: bool,
    /// The gallery has just opened, and the style in use takes the focus.
    opening: bool,
    /// The gallery's cells as drawn last, to know the style whose menu
    /// the keyboard asks for.
    cells: Vec<(ElementId, StyleName)>,
    /// The style the menu open is about.
    target: Option<StyleName>,
    dialog: Option<StyleDialog>,
    /// The control the keyboard was on when Format Cells opened.
    held: Option<(ElementId, bool)>,
    merge: Option<MergeDialog>,
    pub(super) focus: FocusHandle,
}

impl CellStylesUi {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            gallery: false,
            opening: false,
            cells: Vec::new(),
            target: None,
            dialog: None,
            held: None,
            merge: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.gallery || self.dialog.is_some() || self.merge.is_some()
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let d = self.dialog.as_mut().filter(|d| d.can_rename())?;
        Some(&mut d.name)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let d = self.dialog.as_ref().filter(|d| d.can_rename())?;
        Some(&d.name)
    }
}

/// `name` drawn in a style: what a gallery shows of it, `w` by `h`.
pub(super) fn picture(name: &str, look: &CellStyle, (w, h): (f32, f32)) -> Div {
    let points = look
        .font_size
        .map_or_else(styling::default_points, zcel_core::FontSize::points);
    let text = styling::styled_text(div().text_color(colors::cell_text()), look)
        // At its size on a sheet that is not zoomed.
        .text_size(px(points * PX_PER_POINT))
        // Clear of a line under it.
        .line_height(px(if look.borders.bottom.is_some() {
            h - 3.
        } else {
            h
        }))
        .flex_1()
        .min_w_0()
        .px_1()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(name.to_owned());
    let lines = Side::ALL.into_iter().filter_map(|side| {
        let line = look.borders.get(side)?;
        // A cell's left and top lines are its neighbours'; here they are
        // inside the picture.
        Some(border_lines::side_line(line, side, 1., (w - 1., h - 1.)))
    });
    let lines = div()
        .absolute()
        .top(px(1.))
        .left_0()
        .size_full()
        .children(lines);
    let fill = look.shown_fill().map_or(colors::cell_bg(), styling::color);
    div()
        .relative()
        .flex_none()
        .flex()
        .items_start()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .bg(fill)
        .child(text)
        .child(lines)
}

/// The first of "`base` 1", "`base` 2" and so on from `first` that is the
/// name of no style.
fn free_name(book: &zcel_core::Book, base: &str, first: usize) -> String {
    (first..)
        .map(|n| format!("{base} {n}"))
        .find(|name| book.named_style(name).is_none())
        .unwrap_or_default()
}

fn normal() -> NamedStyle {
    NamedStyle::new(NORMAL, CellStyle::default(), NumberFormat::general())
}

impl Workbook {
    pub(super) fn cell_styles_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CellStyles, window, cx| {
            this.open_cell_styles(window, cx);
        }))
        .on_action(cx.listener(|this, _: &NewCellStyle, window, cx| {
            this.new_cell_style(window, cx);
        }))
        .on_action(cx.listener(|this, _: &MergeCellStyles, window, cx| {
            this.open_merge_styles(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ApplyCellStyle, window, cx| {
            if let Some(name) = this.cell_styles.target {
                this.pick_cell_style(name, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ModifyCellStyle, window, cx| {
            if let Some(style) = this.target_style() {
                let dialog = StyleDialog::new(style.clone(), Some(style));
                this.open_style_dialog(dialog, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DuplicateCellStyle, window, cx| {
            this.duplicate_cell_style(window, cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteCellStyle, window, cx| {
            if let Some(style) = this.target_style() {
                this.close_cell_styles(window, cx);
                this.update(cx, |s| s.delete_cell_style(&style));
            }
        }))
    }

    /// Whether a style command can start, the gallery closed: it waits
    /// for another dialog, and an entry is taken first.
    fn styles_ready(&mut self, cx: &mut Context<Self>) -> bool {
        self.cell_styles.gallery = false;
        let ready = !self.is_modal() && self.state.commit();
        cx.notify();
        ready
    }

    fn open_cell_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.styles_ready(cx) {
            self.cell_styles.gallery = true;
            self.cell_styles.opening = true;
            window.focus(&self.cell_styles.focus, cx);
        }
    }

    /// Closes the gallery or the dialog that is open.
    fn close_cell_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = &mut self.cell_styles;
        (ui.gallery, ui.dialog, ui.merge) = (false, None, None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The style the menu is about; `None` is Normal.
    fn target_style(&self) -> Option<NamedStyle> {
        self.state.book.named_style(self.cell_styles.target?.name())
    }

    /// Puts the selection in the style called `name`.
    pub(super) fn pick_cell_style(
        &mut self,
        name: StyleName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_cell_styles(window, cx);
        let style = self.state.book.named_style(name.name());
        if style.is_some() || name.name() == NORMAL {
            self.update(cx, |s| s.apply_cell_style(style.as_ref()));
        }
    }

    /// Opens the menu of the style `name` at `position`. Normal is how
    /// every cell of the book starts, and is not changed or deleted here.
    pub(super) fn open_style_menu(
        &mut self,
        name: StyleName,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.cell_styles.target = Some(name);
        let is_normal = name.name() == NORMAL;
        let items = vec![
            MenuItem::action("Apply", ApplyCellStyle),
            MenuItem::action("Modify\u{2026}", ModifyCellStyle).disabled(is_normal),
            MenuItem::action("Duplicate\u{2026}", DuplicateCellStyle),
            MenuItem::action("Delete", DeleteCellStyle).disabled(is_normal),
        ];
        self.open_menu(items, position, cx);
    }

    fn open_style_dialog(
        &mut self,
        dialog: StyleDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.styles_ready(cx) {
            self.cell_styles.dialog = Some(dialog);
            self.dialog_keys.enter_field();
            window.focus(&self.cell_styles.focus, cx);
        }
    }

    /// New Cell Style: from how the active cell looks.
    fn new_cell_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sheet, active) = (self.state.sheet(), self.state.active());
        let look = self.state.book.style_at(sheet, active);
        let format = self.state.format_at(active).cloned();
        let format = format.unwrap_or_else(NumberFormat::general);
        let name = free_name(&self.state.book, "Style", 1);
        let dialog = StyleDialog::new(NamedStyle::new(&name, look, format), None);
        self.open_style_dialog(dialog, window, cx);
    }

    fn duplicate_cell_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.cell_styles.target else {
            return;
        };
        let copy = free_name(&self.state.book, name.name(), 2);
        let style = NamedStyle {
            name: StyleName::named(&copy),
            builtin: None,
            ..self.target_style().unwrap_or_else(normal)
        };
        self.open_style_dialog(StyleDialog::new(style, None), window, cx);
    }

    /// OK of the Style dialog.
    fn confirm_cell_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.cell_styles.dialog else {
            return;
        };
        let new = d.style();
        let name = new.name.name();
        let old = d.old.as_ref().map(|s| s.name.name().to_lowercase());
        let own = old == Some(name.to_lowercase());
        let taken =
            name.eq_ignore_ascii_case(NORMAL) || self.state.book.named_style(name).is_some();
        d.error = if d.name.text().trim().is_empty() {
            Some("Type a name for the style.")
        } else if d.name.text().trim().chars().count() > MAX_STYLE_NAME {
            Some("A style name can have up to 255 characters.")
        } else if taken && !own {
            // Excel's words.
            Some("This style name already exists.")
        } else {
            None
        };
        if d.error.is_some() {
            self.dialog_keys.enter_field();
            cx.notify();
            return;
        }
        let old = d.old.take();
        self.close_cell_styles(window, cx);
        self.update(cx, |s| s.change_cell_style(old.as_ref(), new));
    }

    /// Format of the Style dialog: Format Cells over it, on the style.
    fn format_cell_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &self.cell_styles.dialog {
            let (look, code) = (d.look, d.format.code().to_owned());
            self.cell_styles.held = self.dialog_keys.held();
            self.open_format_for_style(look, &code, window, cx);
        }
    }

    /// Format Cells has closed over the Style dialog: with how the style
    /// is to look, after OK.
    pub(super) fn format_cell_style_done(
        &mut self,
        made: Option<(CellStyle, NumberFormat)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = &mut self.cell_styles.dialog {
            if let Some((look, format)) = made {
                d.reformat(look, format);
            }
            self.dialog_keys.hold(self.cell_styles.held.take());
            window.focus(&self.cell_styles.focus, cx);
            cx.notify();
        }
    }

    fn open_merge_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.styles_ready(cx) {
            return;
        }
        // Another window on this book has its styles already, and a book
        // with several windows is listed once.
        let others = cx.windows().into_iter().filter_map(|w| {
            let wb = w.downcast::<Workbook>()?.read(cx).ok()?;
            let listed = !self.shares_book_with(wb) && wb.leads_siblings() && !wb.is_busy();
            listed.then(|| (wb.display_name(), wb.state.book.named_styles().to_vec()))
        });
        let books: Vec<_> = others.collect();
        self.cell_styles.merge = Some(MergeDialog {
            books,
            chosen: None,
        });
        window.focus(&self.cell_styles.focus, cx);
    }

    /// OK of Merge Styles: asks about the styles both books have and
    /// define differently, as Excel does.
    fn confirm_merge_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.cell_styles.merge else {
            return;
        };
        let Some(chosen) = d.chosen else {
            return;
        };
        let (_, styles) = d.books.swap_remove(chosen);
        self.close_cell_styles(window, cx);
        if self.state.conflicting_styles(&styles) == 0 {
            self.update(cx, |s| s.merge_cell_styles(&styles, false));
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "Merge styles that have the same names?",
            None,
            &["Yes", "No", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let replace = match answer.await {
                Ok(0) => true,
                Ok(1) => false,
                _ => return,
            };
            let _ = this.update(cx, |wb, cx| {
                wb.update(cx, |s| s.merge_cell_styles(&styles, replace));
            });
        })
        .detach();
    }

    /// The gallery or the dialog open, over a backdrop.
    pub(super) fn render_cell_styles(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (panel, backdrop) = if self.cell_styles.gallery {
            let panel = self.render_style_gallery(window, cx);
            // A click outside the gallery closes it, as a list.
            (panel, dialog::backdrop(cx, Self::close_cell_styles))
        } else if self.cell_styles.dialog.is_some() {
            let panel = self.render_style_dialog(window, cx)?;
            (panel, dialog::modal_backdrop(cx))
        } else {
            let panel = self.render_merge_styles(window, cx)?;
            (panel, dialog::modal_backdrop(cx))
        };
        let layer = div().absolute().top_0().left_0().size_full();
        Some(layer.child(backdrop).child(panel))
    }

    /// The styles by group as the gallery lists them, Normal first of
    /// Good, Bad and Neutral as in Excel, and the one the active cell is
    /// in.
    pub(super) fn cell_style_list(&self) -> (Vec<(StyleGroup, NamedStyle)>, StyleName) {
        let all = self.state.book.all_named_styles().into_iter();
        let mut all: Vec<_> = all.map(|s| (s.group(), s)).collect();
        let at = all.iter().position(|(g, _)| *g != StyleGroup::Custom);
        let normal = normal();
        let current = self.state.active_cell_style().unwrap_or(normal.name);
        all.insert(
            at.unwrap_or(all.len()),
            (StyleGroup::GoodBadNeutral, normal),
        );
        (all, current)
    }

    fn render_style_gallery(&mut self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (styles, current) = self.cell_style_list();
        let top = self.bar_height() + 24.;
        let mut panel = dialog::panel("Cell Styles", GALLERY_W, top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.cell_styles.focus);
        let mut cells = Vec::new();
        let mut lit = None;
        for group in StyleGroup::ALL {
            let of_group = styles.iter().filter(|(g, _)| *g == group);
            let of_group: Vec<&NamedStyle> = of_group.map(|(_, s)| s).collect();
            if of_group.is_empty() {
                continue;
            }
            let gallery = widgets::gallery(group.label(), || {
                let made = of_group.into_iter().map(|style| {
                    let (id, cell) = style_cell(style, style.name == current, cx);
                    if style.name == current {
                        lit = Some(id.clone());
                    }
                    cells.push((id, style.name));
                    cell
                });
                made.collect()
            });
            let gallery = gallery.flex_none().w(px(ROW_W));
            panel = panel.child(dialog::section(group.label())).child(gallery);
        }
        self.cell_styles.cells = cells;
        if std::mem::take(&mut self.cell_styles.opening)
            && let Some(id) = lit
        {
            self.dialog_keys.start_on(id);
            // Drawn again, with the focus where it now is.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
        }
        panel
            .child(Self::style_gallery_foot(cx))
            .on_action(cx.listener(|this, _: &ContextMenu, window, cx| {
                this.style_menu_by_keys(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_cell_styles(window, cx);
            }))
    }

    fn style_gallery_foot(cx: &mut Context<Self>) -> Div {
        let new = dialog::button("&New Cell Style\u{2026}", cx, Self::new_cell_style);
        let merge = dialog::button("&Merge Styles\u{2026}", cx, Self::open_merge_styles);
        let close = dialog::default_button("Close", cx, Self::close_cell_styles);
        div()
            .mt_3()
            .flex()
            .flex_none()
            .justify_between()
            .child(div().flex().gap_2().child(new).child(merge))
            .child(close)
    }

    /// Shift+F10 in the gallery: the menu of the style the keyboard is
    /// on.
    fn style_menu_by_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((held, _)) = self.dialog_keys.held() else {
            return;
        };
        let on = self.cell_styles.cells.iter().find(|(id, _)| *id == held);
        if let Some(name) = on.map(|(_, name)| *name) {
            let middle = window.viewport_size().width / 2.;
            let place = point(middle, px(self.bar_height() + 60.));
            self.open_style_menu(name, place, cx);
            self.show_menu_cues();
        }
    }

    fn render_style_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let d = self.cell_styles.dialog.as_ref()?;
        let caption = if d.old.is_some() {
            "Style includes"
        } else {
            "Style Includes (By Example)"
        };
        let format = dialog::button("F&ormat\u{2026}", cx, Self::format_cell_style);
        let panel = dialog::panel("Style", DIALOG_W, self.bar_height() + 40., window, cx)
            .child(self.style_name_row(d, window, cx))
            .child(div().mt_2().flex().justify_end().child(format))
            .child(dialog::section(caption))
            .child(Self::style_parts(d, cx))
            .children(error_line(d.error))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_cell_style),
                dialog::button("Cancel", cx, Self::close_cell_styles),
            ]));
        // Under Format Cells the dialog waits: the keys are the other's.
        if self.format_cells.dialog.is_some() {
            return Some(panel);
        }
        let panel = panel
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.cell_styles.focus)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_cell_style(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_cell_styles(window, cx);
            }));
        Some(self.text_keys(panel, TextTarget::CellStyle, cx))
    }

    fn style_name_row(&self, d: &StyleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        const NAME: &str = "Style name:";
        let label = dialog::label("&Style name:").flex_none();
        let text = d.name.text();
        let field = if d.can_rename() {
            let target = TextTarget::CellStyle;
            self.dialog_field(target, NAME, text, true, false, window, cx, |_, _, _| {})
        } else {
            disabled_field(NAME, text.to_owned())
        };
        div()
            .mt_1()
            .flex()
            .items_center()
            .gap_2()
            .child(label)
            .child(div().flex_1().child(field))
    }

    /// The six parts, each with what the style has in it; one the style
    /// leaves alone says nothing, as in Excel.
    fn style_parts(d: &StyleDialog, cx: &mut Context<Self>) -> Div {
        let rows = StylePart::ALL.map(|part| {
            let on = d.parts.has(part);
            let label = if on {
                let says = describe::part(part, &d.look, &d.format);
                format!("{} {says}", describe::label(part))
            } else {
                describe::label(part).to_owned()
            };
            let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                if let Some(d) = &mut this.cell_styles.dialog {
                    d.parts = d.parts.with(part, !on);
                    cx.notify();
                }
            };
            div().flex().child(dialog::checkbox(label, on, cx, toggle))
        });
        div().mt_1().pl_2().flex().flex_col().gap_2().children(rows)
    }

    fn render_merge_styles(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let d = self.cell_styles.merge.as_ref()?;
        let list = widgets::list_box("Merge styles from", LIST_H).mt_1();
        let rows = d.books.iter().enumerate().map(|(i, (name, _))| {
            let chosen = d.chosen == Some(i);
            widgets::row(i, name.clone(), chosen, false, cx, move |this, _, cx| {
                if let Some(d) = &mut this.cell_styles.merge {
                    d.chosen = Some(i);
                    cx.notify();
                }
            })
        });
        let rows: Vec<_> = rows.collect();
        let ok = match d.chosen {
            Some(_) => dialog::default_button("OK", cx, Self::confirm_merge_styles),
            None => dialog::disabled_button("OK"),
        };
        let cancel = dialog::button("Cancel", cx, Self::close_cell_styles);
        let note = "Choose an open workbook to copy its cell styles into this workbook.";
        let top = self.bar_height() + 40.;
        let panel = dialog::panel("Merge Styles", MERGE_W, top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.cell_styles.focus)
            .child(div().mt_1().child("Merge styles from:"))
            .child(list.children(rows))
            .child(div().mt_1().child(note))
            .child(dialog::buttons([ok, cancel]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_merge_styles(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_cell_styles(window, cx);
            }));
        Some(panel)
    }
}

/// A style's cell in the gallery, and what it is known by: a press gives
/// the style to the selection, a right-click opens its menu.
fn style_cell(
    style: &NamedStyle,
    current: bool,
    cx: &mut Context<Workbook>,
) -> (ElementId, AnyElement) {
    let name = style.name;
    let picture = picture(name.name(), &style.look, CELL);
    let mut cell = widgets::gallery_cell(
        name.name().to_owned(),
        current,
        COLUMNS,
        picture,
        cx,
        move |this, window, cx| this.pick_cell_style(name, window, cx),
    )
    .p(px(FRAME))
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            this.open_style_menu(name, event.position, cx);
        }),
    );
    let id = cell.interactivity().element_id.clone();
    let id = id.unwrap_or_else(|| ElementId::from(name.name().to_owned()));
    (id, cell.into_any_element())
}
