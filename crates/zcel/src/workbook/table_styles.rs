//! The workbook's own table styles: New Table Style and Modify Table
//! Style (one dialog: a name, the table's elements with a format for
//! each, a stripe's size, a preview), and the menu of a style in the
//! gallery, with Duplicate, Delete and Set As Default. The dialog's words
//! are Excel's, written from memory: its dialog is not one UI Automation
//! reads.

use gpui::{
    Context, Div, ElementId, FocusHandle, MenuItem, Pixels, Point, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::{StylePatch, TableElement, TableFormat, TableStyleDef, TextBuffer};

use super::dialog_field::error_line;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, dialog, styling, widgets};

actions!(
    zcel,
    [
        NewTableStyle,
        ApplyTableStyle,
        ModifyTableStyle,
        DuplicateTableStyle,
        DeleteTableStyle,
        DefaultTableStyle
    ]
);

const DIALOG_W: f32 = 440.;
const LIST_W: f32 = 210.;
const LIST_H: f32 = 196.;
const DIALOG_CONTEXT: &str = "TableStyleDialog";
/// The preview: a small table with a header, six rows and a total row.
const PREVIEW: (u32, u32) = (8, 5);
const PREVIEW_CELL: (f32, f32) = (26., 13.);

/// The dialog, on a style being made or changed.
struct TableStyleDialog {
    /// The style being changed, by its name; a new one has none.
    old: Option<String>,
    name: TextBuffer,
    style: TableStyleDef,
    /// The element chosen in the list.
    element: TableElement,
    /// "Set as default table style for this document".
    default: bool,
    error: Option<&'static str>,
    /// The style is a PivotTable's: its elements are listed, and it is
    /// new PivotTables it can be the default of.
    pivot: bool,
}

impl TableStyleDialog {
    fn new(style: TableStyleDef, old: Option<String>, default: bool, pivot: bool) -> Self {
        let mut name = TextBuffer::new(&style.name);
        name.select_all();
        Self {
            old,
            name,
            style,
            element: TableElement::WholeTable,
            default,
            error: None,
            pivot,
        }
    }

    /// The style as the dialog has it now.
    fn made(&self) -> TableStyleDef {
        TableStyleDef {
            name: self.name.text().trim().to_owned(),
            ..self.style.clone()
        }
    }
}

/// What the format of an element does, in the dialog's words.
fn describe(format: &TableFormat) -> String {
    let p = &format.patch;
    let mut said: Vec<&str> = Vec::new();
    if p.bold == Some(true) {
        said.push("Bold");
    }
    if p.italic == Some(true) {
        said.push("Italic");
    }
    if p.underline.is_some_and(|u| u != zcel_core::Underline::None) {
        said.push("Underline");
    }
    if p.strikethrough == Some(true) {
        said.push("Strikethrough");
    }
    if p.font_color.flatten().is_some() {
        said.push("Font Color");
    }
    if p.fill.flatten().is_some() {
        said.push("Shaded");
    }
    let lines = [p.left, p.right, p.top, p.bottom];
    let between = format.vertical.is_some() || format.horizontal.is_some();
    if lines.into_iter().any(|l| l.flatten().is_some()) || between {
        said.push("Border");
    }
    said.join("; ")
}

/// `format` with nothing the element does not set: an empty one is no
/// format, and the element leaves the style.
fn settled(format: TableFormat) -> Option<TableFormat> {
    (format != TableFormat::default()).then_some(format)
}

pub(super) struct TableStylesUi {
    dialog: Option<TableStyleDialog>,
    /// The style the gallery's menu was opened on.
    target: Option<String>,
    /// That gallery was the PivotTable styles'.
    pivot: bool,
    /// Format Cells is open over the dialog, on the chosen element.
    formatting: bool,
    /// The dialog's place in its keys while Format Cells is over it.
    held: Option<(ElementId, bool)>,
    pub(super) focus: FocusHandle,
}

impl TableStylesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            target: None,
            pivot: false,
            formatting: false,
            held: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some()
    }

    /// Whether Format Cells is making an element's format, which its OK
    /// then hands to [`Workbook::table_element_format_done`].
    pub(super) fn is_formatting(&self) -> bool {
        self.formatting
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.name)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.name)
    }
}

impl Workbook {
    pub(super) fn table_styles_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &NewTableStyle, window, cx| {
            this.new_table_style(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ApplyTableStyle, window, cx| {
            if let Some(name) = this.table_styles.target.clone() {
                this.close_style_galleries(window, cx);
                if this.table_styles.pivot {
                    this.refusable(cx, |s| s.set_pivot_style(Some(&name)));
                    return;
                }
                let mut result = Ok(());
                this.apply(cx, |s| result = s.set_table_style(&name));
                this.report_table(result, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ModifyTableStyle, window, cx| {
            let name = this.table_styles.target.clone().unwrap_or_default();
            if let Some(style) = this.state.book.own_table_style(&name).cloned() {
                let pivot = this.table_styles.pivot;
                let default = this.default_style(pivot) == style.name;
                let old = Some(style.name.clone());
                let dialog = TableStyleDialog::new(style, old, default, pivot);
                this.open_table_style_dialog(dialog, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DuplicateTableStyle, window, cx| {
            let name = this.table_styles.target.clone().unwrap_or_default();
            if let Some(style) = this.state.book.table_style(&name) {
                let copy = style.copy_named(this.state.book.table_style_copy_name(&style.name));
                let dialog = TableStyleDialog::new(copy, None, false, this.table_styles.pivot);
                this.open_table_style_dialog(dialog, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DeleteTableStyle, window, cx| {
            if let Some(name) = this.table_styles.target.clone() {
                this.close_style_galleries(window, cx);
                this.update(cx, |s| {
                    let _ = s.delete_table_style(&name);
                });
            }
        }))
        .on_action(cx.listener(|this, _: &DefaultTableStyle, window, cx| {
            if let Some(name) = this.table_styles.target.clone() {
                this.close_style_galleries(window, cx);
                let pivot = this.table_styles.pivot;
                this.update(cx, |s| s.set_default_table_style(&name, pivot));
            }
        }))
    }

    /// The style new tables, or with `pivot` new PivotTables, are given.
    fn default_style(&self, pivot: bool) -> &str {
        let book = &self.state.book;
        if pivot {
            book.default_pivot_style()
        } else {
            book.default_table_style()
        }
    }

    fn close_style_galleries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_field_dialogs(window, cx);
        self.close_table_popups(window, cx);
    }

    /// The menu of the style called `name` in the gallery (the PivotTable
    /// styles' with `pivot`), as Excel's:
    /// a built-in style can be copied and made the default, not changed
    /// or deleted.
    pub(super) fn open_table_style_menu(
        &mut self,
        name: String,
        pivot: bool,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let own = self.state.book.own_table_style(&name).is_some();
        let is_default = self.default_style(pivot).eq_ignore_ascii_case(&name);
        self.table_styles.target = Some(name);
        self.table_styles.pivot = pivot;
        let items = vec![
            MenuItem::action("Apply", ApplyTableStyle),
            MenuItem::action("Modify\u{2026}", ModifyTableStyle).disabled(!own),
            MenuItem::action("Duplicate\u{2026}", DuplicateTableStyle),
            MenuItem::action("Delete", DeleteTableStyle).disabled(!own),
            MenuItem::action("Set As Default", DefaultTableStyle).checked(is_default),
        ];
        self.open_menu(items, position, cx);
    }

    fn open_table_style_dialog(
        &mut self,
        dialog: TableStyleDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Over the gallery it was asked for from, which closes.
        self.close_style_galleries(window, cx);
        if self.is_modal() || !self.state.commit() {
            return;
        }
        self.table_styles.dialog = Some(dialog);
        self.dialog_keys.enter_field();
        window.focus(&self.table_styles.focus, cx);
        cx.notify();
    }

    pub(super) fn new_table_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let style = TableStyleDef {
            name: self.state.book.new_table_style_name(false),
            for_pivots: false,
            ..TableStyleDef::default()
        };
        let dialog = TableStyleDialog::new(style, None, false, false);
        self.open_table_style_dialog(dialog, window, cx);
    }

    pub(super) fn new_pivot_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let style = TableStyleDef {
            name: self.state.book.new_table_style_name(true),
            for_tables: false,
            ..TableStyleDef::default()
        };
        let dialog = TableStyleDialog::new(style, None, false, true);
        self.open_table_style_dialog(dialog, window, cx);
    }

    fn close_table_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.table_styles.dialog = None;
        self.table_styles.formatting = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_table_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.table_styles.dialog else {
            return;
        };
        let (old, style, default, pivot) = (d.old.clone(), d.made(), d.default, d.pivot);
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = s.save_table_style(old.as_deref(), style, default, pivot);
        });
        match result {
            Ok(()) => self.close_table_style(window, cx),
            Err(error) => {
                if let Some(d) = &mut self.table_styles.dialog {
                    d.error = Some(error.message());
                }
                self.dialog_keys.enter_field();
                cx.notify();
            }
        }
    }

    /// Format: Format Cells on the chosen element's font, border and
    /// fill.
    fn format_table_element(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.table_styles.dialog else {
            return;
        };
        let format = d.style.element(d.element).map(|(_, f)| f);
        let patch = format.map_or_else(StylePatch::default, |f| f.patch);
        self.table_styles.held = self.dialog_keys.held();
        self.table_styles.formatting = true;
        self.open_format_for_element(&patch, window, cx);
    }

    /// Format Cells has closed over the dialog: with `made`, what was
    /// changed there, the chosen element's format changes so. OK with
    /// nothing changed leaves the format the very one it was, and a save
    /// goes on writing what the file said of it. The lines between its
    /// cells, which Format Cells does not make here, stay as they were.
    pub(super) fn table_element_format_done(
        &mut self,
        made: Option<StylePatch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.table_styles.formatting = false;
        let Some(d) = &mut self.table_styles.dialog else {
            return;
        };
        if let Some(changes) = made.filter(|changes| !changes.is_empty()) {
            let was = d.style.element(d.element).map(|(_, f)| f);
            let was = was.unwrap_or_default();
            let format = TableFormat {
                patch: was.patch.changed_by(&changes),
                ..was
            };
            d.style.set_element(d.element, settled(format));
        }
        self.dialog_keys.hold(self.table_styles.held.take());
        window.focus(&self.table_styles.focus, cx);
        cx.notify();
    }

    fn clear_table_element(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.table_styles.dialog {
            d.style.set_element(d.element, None);
            cx.notify();
        }
    }

    /// The open dialog, over a backdrop.
    pub(super) fn render_table_style_popup(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let panel = self.render_table_style_dialog(window, cx)?;
        let backdrop = dialog::modal_backdrop(cx);
        let layer = div().absolute().top_0().left_0().size_full();
        Some(layer.child(backdrop).child(panel))
    }

    fn render_table_style_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let d = self.table_styles.dialog.as_ref()?;
        let title = match (d.old.is_some(), d.pivot) {
            (true, false) => "Modify Table Style",
            (false, false) => "New Table Style",
            (true, true) => "Modify PivotTable Style",
            (false, true) => "New PivotTable Style",
        };
        const NAME: &str = "Name:";
        let target = TextTarget::TableStyle;
        let text = d.name.text();
        // The label first: its access key is the field's.
        let label = dialog::label("&Name:").flex_none();
        let field = self.dialog_field(target, NAME, text, true, false, window, cx, |_, _, _| {});
        let name = div()
            .mt_1()
            .flex()
            .items_center()
            .gap_2()
            .child(label)
            .child(div().flex_1().child(field));

        let element_label = dialog::label("&Table Element:");
        let list = widgets::list_box("Table Element", LIST_H).w(px(LIST_W));
        let elements: &[TableElement] = if d.pivot {
            &TableElement::OF_PIVOTS
        } else {
            &TableElement::OF_TABLES
        };
        let pivot = d.pivot;
        let rows = elements.iter().copied().enumerate().map(|(i, e)| {
            let chosen = d.element == e;
            let set = d.style.element(e).is_some();
            let row = widgets::row(
                i,
                if pivot { e.pivot_label() } else { e.label() },
                chosen,
                false,
                cx,
                move |this, _, cx| {
                    if let Some(d) = &mut this.table_styles.dialog {
                        d.element = e;
                        cx.notify();
                    }
                },
            );
            // An element with a format is in bold, as in Excel's list.
            row.when(set, |row| row.font_weight(gpui::FontWeight::BOLD))
        });
        let rows: Vec<_> = rows.collect();
        let element = d.style.element(d.element);
        let clear = match element {
            Some(_) => dialog::button("&Clear", cx, Self::clear_table_element),
            None => dialog::disabled_button("Clear"),
        };
        let format = dialog::button("&Format", cx, Self::format_table_element);
        let left = div()
            .flex()
            .flex_col()
            .child(element_label)
            .child(list.mt_1().children(rows))
            .child(div().mt_2().flex().gap_2().child(format).child(clear));

        let mut right = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().child("Preview"))
            .child(if d.pivot {
                self.pivot_style_preview(&d.style)
            } else {
                self.table_style_preview(&d.style)
            });
        if d.element.is_stripe() {
            let sizes: Vec<SharedString> = (1..=9).map(|n| n.to_string().into()).collect();
            let size = element.map_or(1, |(size, _)| size);
            let at = usize::try_from(size).ok().and_then(|s| s.checked_sub(1));
            let chosen = d.element;
            let stripe_label = dialog::label("Stripe Si&ze");
            let combo = widgets::combo(
                "Stripe Size",
                &sizes,
                at,
                &[],
                64.,
                cx,
                move |this, i, _, cx| {
                    if let Some(d) = &mut this.table_styles.dialog {
                        // A stripe with a size is in the style, formatted
                        // or not yet.
                        let format = d.style.element(chosen).map(|(_, f)| f);
                        d.style
                            .set_element(chosen, Some(format.unwrap_or_default()));
                        for e in &mut d.style.elements {
                            if e.0 == chosen {
                                e.1 = i as u32 + 1;
                            }
                        }
                        cx.notify();
                    }
                },
            );
            right = right.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(stripe_label)
                    .child(combo),
            );
        }
        let said = element.map(|(_, f)| describe(&f)).unwrap_or_default();
        let described = div()
            .mt_2()
            .flex()
            .flex_col()
            .child(div().child("Element Formatting:"))
            .child(
                div()
                    .min_h(px(18.))
                    .text_color(colors::fg3())
                    .child(SharedString::from(said)),
            );
        let on = d.default;
        let default = dialog::checkbox(
            if d.pivot {
                "&Set as default PivotTable style for this document"
            } else {
                "&Set as default table style for this document"
            },
            on,
            cx,
            move |this, _, cx| {
                if let Some(d) = &mut this.table_styles.dialog {
                    d.default = !on;
                    cx.notify();
                }
            },
        );
        let top = self.bar_height() + 40.;
        let panel = dialog::panel(title, DIALOG_W, top, window, cx)
            .child(name)
            .child(div().mt_2().flex().gap_4().child(left).child(right))
            .child(described)
            .child(div().mt_2().flex().child(default))
            .children(error_line(d.error))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_table_style),
                dialog::button("Cancel", cx, Self::close_table_style),
            ]));
        // Under Format Cells the dialog waits: the keys are the other's.
        if self.format_cells.dialog.is_some() {
            return Some(panel);
        }
        let panel = panel
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.table_styles.focus)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_table_style(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_table_style(window, cx);
            }));
        Some(self.text_keys(panel, TextTarget::TableStyle, cx))
    }

    /// A small table drawn in `style`, every option of a table on.
    fn table_style_preview(&self, style: &TableStyleDef) -> Div {
        let cells = super::tables::preview_of(&self.state, style, PREVIEW, true);
        let rows = cells.into_iter().map(|row| {
            div().flex().children(row.into_iter().map(|(fill, line)| {
                div()
                    .w(px(PREVIEW_CELL.0))
                    .h(px(PREVIEW_CELL.1))
                    .bg(fill.map_or(colors::cell_bg(), styling::color))
                    .when(line, |d| d.border_b_1().border_color(colors::fg3()))
            }))
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .border_1()
            .border_color(colors::stroke1())
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use zcel_core::{Book, Color, DEFAULT_TABLE_STYLE};

    use super::*;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (gpui::Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            window.focus(&wb.focus, cx);
            wb.new_table_style(window, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn fill(rgb: u32) -> StylePatch {
        StylePatch {
            fill: Some(Some(Color::rgb(rgb))),
            ..StylePatch::default()
        }
    }

    #[gpui::test]
    fn a_style_is_made_with_its_elements_and_set_as_the_default(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            let d = wb.table_styles.dialog.as_ref().unwrap();
            assert_eq!(d.name.text(), "Table Style 1");
            assert_eq!(d.element, TableElement::WholeTable);
            // Format on the whole table, then on a stripe two rows wide.
            wb.format_table_element(window, cx);
            assert!(wb.table_styles.is_formatting());
            // Format Cells' OK takes its dialog away and hands this over.
            wb.format_cells.dialog = None;
            wb.table_element_format_done(Some(fill(0x112233)), window, cx);
            let d = wb.table_styles.dialog.as_mut().unwrap();
            d.element = TableElement::FirstRowStripe;
            d.style.set_element(d.element, Some(TableFormat::default()));
            d.style.elements[1].1 = 2;
            d.default = true;
            wb.confirm_table_style(window, cx);
            assert!(wb.table_styles.dialog.is_none());
            let book = &wb.state.book;
            let made = book.own_table_style("Table Style 1").unwrap();
            assert!(made.for_tables && !made.for_pivots);
            assert_eq!(
                made.element(TableElement::WholeTable).unwrap().1.patch,
                fill(0x112233)
            );
            assert_eq!(made.element(TableElement::FirstRowStripe).unwrap().0, 2);
            assert_eq!(book.default_table_style(), "Table Style 1");
            // One step back and the workbook has none.
            wb.update(cx, |s| s.undo());
            assert!(wb.state.book.table_looks().custom.is_empty());
            assert_eq!(wb.state.book.default_table_style(), DEFAULT_TABLE_STYLE);
        });
    }

    /// An element as a file gives it: a fill whose pattern and second
    /// colour the file's own text holds, a font that says it is not
    /// bold, a line on an edge and one between the rows.
    fn from_a_file() -> TableFormat {
        TableFormat {
            patch: StylePatch {
                bold: Some(false),
                italic: Some(true),
                top: Some(Some(zcel_core::Border::thin())),
                ..fill(0x445566)
            },
            horizontal: Some(zcel_core::Border::thin()),
            vertical: None,
        }
    }

    #[gpui::test]
    fn format_cells_closed_with_ok_and_nothing_changed_leaves_the_element(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // What the file said of the fill, which the model holds as a
        // colour: a pattern of two colours, or a gradient.
        let text = r#"<dxf><fill><patternFill patternType="darkGrid"/></fill></dxf>"#;
        for format in [from_a_file(), TableFormat::default()] {
            wb.update_in(vcx, |wb, window, cx| {
                let d = wb.table_styles.dialog.as_mut().unwrap();
                d.style.elements.clear();
                d.style.set_element(d.element, Some(format));
                d.style.kept.formats = vec![(d.element, format, text.into())];
                wb.format_table_element(window, cx);
            });
            vcx.run_until_parked();
            vcx.simulate_keystrokes("enter");
            vcx.run_until_parked();
            wb.update_in(vcx, |wb, _, _| {
                assert!(!wb.table_styles.is_formatting());
                assert!(wb.format_cells.dialog.is_none());
                let d = wb.table_styles.dialog.as_ref().unwrap();
                // The format is the very one it was, so a save still
                // writes the file's text of it (`kept_format`).
                assert_eq!(d.style.element(d.element).map(|(_, f)| f), Some(format));
                assert_eq!(d.style.kept_format(d.element), Some(text));
            });
        }
    }

    #[gpui::test]
    fn a_change_in_format_cells_keeps_what_was_not_changed(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            let d = wb.table_styles.dialog.as_mut().unwrap();
            d.style.set_element(d.element, Some(from_a_file()));
            wb.format_table_element(window, cx);
            wb.format_cells
                .dialog
                .as_mut()
                .unwrap()
                .style_mut()
                .strikethrough = true;
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            let d = wb.table_styles.dialog.as_ref().unwrap();
            let (_, made) = d.style.element(d.element).unwrap();
            let was = from_a_file();
            assert_eq!(made.patch.strikethrough, Some(true));
            assert_eq!(made.patch.italic, Some(true));
            assert_eq!(made.patch.fill, was.patch.fill);
            assert_eq!(made.patch.top, was.patch.top);
            assert_eq!(made.horizontal, was.horizontal);
        });
    }

    #[gpui::test]
    fn a_name_taken_keeps_the_dialog_open_and_says_why(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.confirm_table_style(window, cx);
            wb.new_table_style(window, cx);
            let d = wb.table_styles.dialog.as_mut().unwrap();
            assert_eq!(d.name.text(), "Table Style 2");
            d.name = TextBuffer::new("table style 1");
            wb.confirm_table_style(window, cx);
            let d = wb.table_styles.dialog.as_ref().unwrap();
            assert!(d.error.is_some_and(|e| e.contains("already exists")));
            // Cancelled format and Clear leave the element as it was.
            wb.format_table_element(window, cx);
            wb.format_cells.dialog = None;
            wb.table_element_format_done(None, window, cx);
            wb.clear_table_element(window, cx);
            assert!(
                wb.table_styles
                    .dialog
                    .as_ref()
                    .unwrap()
                    .style
                    .elements
                    .is_empty()
            );
            wb.close_table_style(window, cx);
            assert_eq!(wb.state.book.table_looks().custom.len(), 1);
        });
    }

    #[gpui::test]
    fn the_menu_modifies_copies_deletes_and_sets_the_default(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.confirm_table_style(window, cx);
            wb.table_styles.target = Some("Table Style 1".to_owned());
            window.dispatch_action(Box::new(DefaultTableStyle), cx);
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            assert_eq!(wb.state.book.default_table_style(), "Table Style 1");
            // A copy of a built-in style opens under a new name.
            wb.table_styles.target = Some("TableStyleMedium2".to_owned());
            window.dispatch_action(Box::new(DuplicateTableStyle), cx);
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            let d = wb.table_styles.dialog.as_ref().unwrap();
            assert_eq!(d.name.text(), "TableStyleMedium2 2");
            assert_eq!(d.old, None);
            assert_eq!(d.style.elements.len(), 7);
            wb.confirm_table_style(window, cx);
            assert!(
                wb.state
                    .book
                    .own_table_style("TableStyleMedium2 2")
                    .is_some()
            );
            // Modify renames it; Delete takes it and the default away.
            wb.table_styles.target = Some("Table Style 1".to_owned());
            window.dispatch_action(Box::new(ModifyTableStyle), cx);
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            let d = wb.table_styles.dialog.as_mut().unwrap();
            assert!(d.default, "it is the default");
            d.name = TextBuffer::new("Mine");
            wb.confirm_table_style(window, cx);
            assert_eq!(wb.state.book.default_table_style(), "Mine");
            wb.table_styles.target = Some("Mine".to_owned());
            window.dispatch_action(Box::new(DeleteTableStyle), cx);
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            assert!(wb.state.book.own_table_style("Mine").is_none());
            assert_eq!(wb.state.book.default_table_style(), DEFAULT_TABLE_STYLE);
        });
    }

    #[gpui::test]
    fn the_dialog_is_named_for_a_screen_reader_and_typed_into(cx: &mut TestAppContext) {
        use crate::workbook::a11y_shell::seen;
        use gpui::accesskit::Role;
        let (wb, vcx) = open(cx);
        let of = |role: Role, name: &str| {
            let all = seen::last_frame();
            let found = all.into_iter().find(|a| a.role == role && a.label == name);
            found.unwrap_or_else(|| panic!("no {name}"))
        };
        let name = of(Role::TextInput, "Name");
        assert!(name.current);
        assert_eq!(name.shortcut.as_deref(), Some("Alt+N"));
        assert_eq!(of(Role::ListBox, "Table Element").role, Role::ListBox);
        assert_eq!(of(Role::ListBoxOption, "Whole Table").selected, Some(true));
        assert_eq!(of(Role::ListBoxOption, "Header Row").selected, Some(false));
        assert_eq!(
            of(Role::Button, "Format").shortcut.as_deref(),
            Some("Alt+F")
        );
        assert!(of(Role::Button, "Clear").disabled);
        let default = of(
            Role::CheckBox,
            "Set as default table style for this document",
        );
        assert_eq!(default.shortcut.as_deref(), Some("Alt+S"));
        // The name is selected: typing replaces it, Enter makes the style.
        vcx.simulate_keystrokes("m i n e enter");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            assert!(wb.table_styles.dialog.is_none());
            assert!(wb.state.book.own_table_style("mine").is_some());
        });
    }

    #[test]
    fn an_elements_format_is_described_and_an_empty_one_is_none() {
        let format = TableFormat {
            patch: StylePatch {
                bold: Some(true),
                ..fill(1)
            },
            horizontal: Some(zcel_core::Border::thin()),
            ..TableFormat::default()
        };
        assert_eq!(describe(&format), "Bold; Shaded; Border");
        assert_eq!(settled(TableFormat::default()), None);
        assert_eq!(settled(format), Some(format));
    }
}
