//! Styling the selection: font, emphasis, colours, alignment and borders,
//! each one undoable step.

use zcel_core::{
    Book, Border, CellRange, CellRef, CellStyle, Color, ConditionalRule, FontFamily, FontSize,
    HAlign, NumberFormat, SheetId, Side, StylePatch,
};

/// The size of text in the default font, in points.
pub const DEFAULT_FONT_POINTS: f32 = 11.;

/// The sizes Increase and Decrease Font Size step through, in points, as
/// the font size list in other spreadsheets.
const FONT_SIZES: [f32; 16] = [
    8., 9., 10., 11., 12., 14., 16., 18., 20., 22., 24., 26., 28., 36., 48., 72.,
];

use super::{Change, GridState};

/// A sheet's number format and style layers, merged cells and conditional
/// formats, restored together by undo.
#[derive(Debug, Clone)]
pub(super) struct FormatLayers {
    numbers: Vec<(CellRange, NumberFormat)>,
    styles: Vec<(CellRange, StylePatch)>,
    merges: Vec<CellRange>,
    conditional: Vec<ConditionalRule>,
    /// Editable ranges, which Insert and Delete Cells move.
    protected: Vec<zcel_core::ProtectedRange>,
}

impl FormatLayers {
    /// The merged cells these layers hold.
    pub(super) fn merges(&self) -> &[CellRange] {
        &self.merges
    }

    /// The conditional formats these layers hold.
    pub(super) fn conditional(&self) -> &[ConditionalRule] {
        &self.conditional
    }

    pub(super) fn capture(book: &Book, sheet: SheetId) -> Self {
        Self {
            numbers: book.format_layers(sheet).to_vec(),
            styles: book.style_layers(sheet).to_vec(),
            merges: book.merges(sheet).to_vec(),
            conditional: book.conditional_rules(sheet).to_vec(),
            protected: book.protected_ranges(sheet).to_vec(),
        }
    }

    /// Puts these layers back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut Book, sheet: SheetId) -> Self {
        let current = Self::capture(book, sheet);
        book.set_format_layers(sheet, self.numbers);
        book.set_style_layers(sheet, self.styles);
        book.set_merges(sheet, self.merges);
        book.set_conditional_rules(sheet, self.conditional);
        book.set_protected_ranges(sheet, self.protected);
        current
    }
}

/// Font attributes that are switched on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontToggle {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl GridState {
    /// How a cell on the current sheet looks: its own style over its
    /// table's, with what conditional formats lay over it.
    pub fn style_at(&self, at: CellRef) -> CellStyle {
        let mut style = self.book.style_at(self.sheet, at);
        // A table's style shows where the cell sets nothing itself.
        if let Some(look) = self.table_look(at) {
            zcel_core::under_table_look(&mut style, &look);
        }
        // So does a pivot table's.
        if let Some(look) = self.book.pivot_look(self.sheet, at) {
            zcel_core::under_pivot_look(&mut style, &look);
        }
        if let Some(look) = self.conditional_look(at) {
            look.style.apply(&mut style);
        }
        style
    }

    /// A cell's own style, without conditional formats.
    pub(super) fn own_style(&self, at: CellRef) -> CellStyle {
        self.book.style_at(self.sheet, at)
    }

    /// Changes the selection's layers with `f`, as one undoable step.
    fn restyle(&mut self, f: impl FnOnce(&mut Book, SheetId, CellRange)) {
        self.restyle_if(|book, sheet, range| {
            f(book, sheet, range);
            true
        });
    }

    /// Changes the sheet's layers or conditional formats with `f`, given
    /// the selection, as one undoable step if `f` says it changed them.
    /// Returns what `f` said.
    pub(super) fn restyle_if(
        &mut self,
        f: impl FnOnce(&mut Book, SheetId, CellRange) -> bool,
    ) -> bool {
        if !self.commit() {
            return false;
        }
        let previous = FormatLayers::capture(&self.book, self.sheet);
        let range = self.selection();
        if !f(&mut self.book, self.sheet, range) {
            return false;
        }
        self.revision += 1;
        self.push_change(Change {
            formats: Some(super::FormatStep::Layers(previous)),
            ..Change::at(self.view())
        });
        true
    }

    /// Applies `patch` to the selection, as one undoable step that keeps
    /// only what the edit changed, not a copy of every layer.
    pub fn set_style(&mut self, patch: StylePatch) {
        if patch.is_empty() || !self.commit() {
            return;
        }
        let view = self.view();
        let edit = self.book.set_style(self.sheet, self.selection(), patch);
        self.revision += 1;
        self.push_change(Change {
            formats: Some(super::FormatStep::Style(super::StyleStep::Undo(edit))),
            ..Change::at(view)
        });
    }

    /// Switches a font attribute for the whole selection: off when the
    /// active cell has it, otherwise on. While text is edited it switches
    /// it for the selected characters, off when the first has it.
    pub fn toggle_font(&mut self, attr: FontToggle) {
        if let Some(font) = self.entry_font() {
            let on = match attr {
                FontToggle::Bold => !font.bold,
                FontToggle::Italic => !font.italic,
                FontToggle::Underline => font.underline == zcel_core::Underline::None,
                FontToggle::Strikethrough => !font.strikethrough,
            };
            self.restyle_entry(|f| match attr {
                FontToggle::Bold => f.bold = on,
                FontToggle::Italic => f.italic = on,
                FontToggle::Underline => {
                    f.underline = if on {
                        zcel_core::Underline::Single
                    } else {
                        zcel_core::Underline::None
                    };
                }
                FontToggle::Strikethrough => f.strikethrough = on,
            });
            return;
        }
        let style = self.own_style(self.active);
        let mut patch = StylePatch::default();
        match attr {
            FontToggle::Bold => patch.bold = Some(!style.bold),
            FontToggle::Italic => patch.italic = Some(!style.italic),
            FontToggle::Underline => {
                patch.underline = Some(match style.underline {
                    zcel_core::Underline::None => zcel_core::Underline::Single,
                    _ => zcel_core::Underline::None,
                });
            }
            FontToggle::Strikethrough => patch.strikethrough = Some(!style.strikethrough),
        }
        self.set_style(patch);
    }

    /// Aligns the selection, or returns it to General alignment when the
    /// active cell is already aligned that way.
    pub fn align(&mut self, align: HAlign) {
        let current = self.own_style(self.active).h_align;
        let align = if current == align {
            HAlign::General
        } else {
            align
        };
        self.set_style(StylePatch {
            h_align: Some(align),
            ..StylePatch::default()
        });
    }

    /// Wraps the selection's text onto more lines inside its cells, or
    /// stops wrapping it when the active cell wraps.
    pub fn toggle_wrap(&mut self) {
        let wrap = !self.own_style(self.active).wrap;
        self.set_style(StylePatch {
            wrap: Some(wrap),
            ..StylePatch::default()
        });
    }

    /// Sets (or with `None`, resets) the selection's font family, or while
    /// text is edited the selected characters'.
    pub fn set_font_family(&mut self, family: Option<FontFamily>) {
        let default = self.book.default_font().family;
        if self.restyle_entry(|f| f.family = Some(family.unwrap_or(default))) {
            return;
        }
        self.set_style(StylePatch {
            font_family: Some(family),
            ..StylePatch::default()
        });
    }

    /// Sets (or with `None`, resets) the selection's font size, or while
    /// text is edited the selected characters'.
    pub fn set_font_size(&mut self, size: Option<FontSize>) {
        let default = self.book.default_font().size;
        if self.restyle_entry(|f| f.size = Some(size.unwrap_or(default))) {
            return;
        }
        self.set_style(StylePatch {
            font_size: Some(size),
            ..StylePatch::default()
        });
    }

    /// The active cell's font size in points, the default font's when it
    /// has none of its own.
    pub fn active_font_points(&self) -> f32 {
        if let Some(size) = self.entry_font().and_then(|f| f.size) {
            return size.points();
        }
        self.book
            .default_font()
            .points_of(self.own_style(self.active).font_size)
    }

    /// Steps the selection's font size up (`larger`) or down through
    /// [`FONT_SIZES`] from the active cell's size: to the next listed size
    /// past it, or at the end of the list, nothing.
    pub fn change_font_size(&mut self, larger: bool) {
        let current = self.active_font_points();
        let next = if larger {
            FONT_SIZES.iter().find(|s| **s > current)
        } else {
            FONT_SIZES.iter().rev().find(|s| **s < current)
        };
        if let Some(points) = next {
            let default = self.book.default_font().size.points();
            let size = (*points != default).then(|| FontSize::from_points(*points));
            self.set_font_size(size);
        }
    }

    /// Sets (or with `None`, resets) the selection's text colour, or while
    /// text is edited the selected characters'.
    pub fn set_font_color(&mut self, color: Option<Color>) {
        if self.restyle_entry(|f| f.color = color) {
            return;
        }
        self.set_style(StylePatch {
            font_color: Some(color),
            ..StylePatch::default()
        });
    }

    /// Sets (or with `None`, removes) the selection's fill.
    pub fn set_fill(&mut self, color: Option<Color>) {
        self.set_style(StylePatch {
            fill: Some(color),
            ..StylePatch::default()
        });
    }

    /// Puts `border` on every side of every selected cell; `None` removes
    /// the selection's borders.
    pub fn set_all_borders(&mut self, border: Option<Border>) {
        self.set_style(StylePatch::borders(border));
    }

    /// Puts `border` around the outside of the selection.
    pub fn set_outside_borders(&mut self, border: Border) {
        self.restyle(|book, sheet, r| {
            let edges = [
                (
                    Side::Top,
                    CellRange::new(r.start, CellRef::new(r.start.row, r.end.col)),
                ),
                (
                    Side::Bottom,
                    CellRange::new(CellRef::new(r.end.row, r.start.col), r.end),
                ),
                (
                    Side::Left,
                    CellRange::new(r.start, CellRef::new(r.end.row, r.start.col)),
                ),
                (
                    Side::Right,
                    CellRange::new(CellRef::new(r.start.row, r.end.col), r.end),
                ),
            ];
            for (side, edge) in edges {
                let patch = StylePatch::default().with_border(&[side], Some(border));
                book.set_style(sheet, edge, patch);
            }
        });
    }

    /// Removes all formatting from the selection, number formats, merged
    /// cells and conditional formats included, as Clear Formats does in Excel.
    pub fn clear_formatting(&mut self) {
        self.restyle(|book, sheet, range| {
            book.set_style(sheet, range, StylePatch::clear());
            book.set_format(sheet, range, NumberFormat::general());
            book.unmerge(sheet, range);
            book.clear_conditional_rules(sheet, Some(range));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * crate::state::DEFAULT_ROW_H, 500.);
        s
    }

    #[test]
    fn toggles_follow_the_active_cell_and_undo() {
        let mut s = state();
        s.select(at("B2"), false);
        s.toggle_font(FontToggle::Bold);
        assert!(s.style_at(at("B2")).bold);

        // B2 is bold, so toggling A1:B2 from B2 unbolds all of it...
        s.select(at("B2"), false);
        s.select(at("A1"), true);
        s.toggle_font(FontToggle::Bold);
        assert!(!s.style_at(at("B2")).bold);
        assert!(!s.style_at(at("A1")).bold);
        // ...while from A1 (not bold) it bolds all of it.
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        s.toggle_font(FontToggle::Bold);
        assert!(s.style_at(at("A1")).bold && s.style_at(at("B2")).bold);

        s.toggle_font(FontToggle::Italic);
        s.toggle_font(FontToggle::Underline);
        s.toggle_font(FontToggle::Strikethrough);
        let a1 = s.style_at(at("A1"));
        assert!(a1.italic && a1.underline == zcel_core::Underline::Single && a1.strikethrough);

        for _ in 0..3 {
            s.undo();
        }
        let a1 = s.style_at(at("A1"));
        assert!(a1.bold && !a1.italic && a1.underline == zcel_core::Underline::None);
        s.undo();
        s.undo();
        assert!(s.style_at(at("B2")).bold);
        s.undo();
        assert!(s.style_at(at("B2")).is_default());
        assert!(!s.can_undo());
        s.redo();
        assert!(s.style_at(at("B2")).bold);
        assert_eq!(s.active(), at("B2"), "redo restores the selection");
    }

    #[test]
    fn font_sizes_step_from_the_books_default_font() {
        let mut s = state();
        s.book.set_default_font(zcel_core::DefaultFont {
            family: FontFamily::named("Arial"),
            size: FontSize::from_points(10.),
            row_points: 12.75,
        });
        s.select(at("B2"), false);
        assert_eq!(s.active_font_points(), 10., "the default font's size");
        s.change_font_size(true);
        assert_eq!(
            s.style_at(at("B2")).font_size,
            Some(FontSize::from_points(11.)),
            "11 points is a size of its own in a 10-point book"
        );
        s.change_font_size(false);
        assert_eq!(s.style_at(at("B2")).font_size, None, "back to the default");
    }

    #[test]
    fn font_family_and_size_set_and_step() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        let arial = FontFamily::named("Arial");
        s.set_font_family(Some(arial));
        assert_eq!(s.style_at(at("B2")).font_family, Some(arial));
        assert_eq!(s.active_font_points(), DEFAULT_FONT_POINTS);
        s.change_font_size(true);
        assert_eq!(s.active_font_points(), 12.);
        s.change_font_size(true);
        assert_eq!(
            s.style_at(at("B2")).font_size,
            Some(FontSize::from_points(14.))
        );
        s.change_font_size(false);
        s.change_font_size(false);
        assert_eq!(s.style_at(at("B2")).font_size, None, "back to the default");
        s.set_font_size(Some(FontSize::from_points(72.)));
        s.change_font_size(true);
        assert_eq!(s.active_font_points(), 72., "the list ends");
        s.set_font_size(Some(FontSize::from_points(10.5)));
        s.change_font_size(true);
        assert_eq!(
            s.active_font_points(),
            11.,
            "a size off the list steps to the next on it"
        );
        s.undo();
        assert_eq!(s.active_font_points(), 10.5);
        s.set_font_family(None);
        s.set_font_size(None);
        assert_eq!(s.style_at(at("A1")).font_family, None);

        // Rows fit text in larger fonts, and go back when the font does.
        s.set_cell(at("A1"), "1").unwrap();
        s.select(at("A1"), false);
        s.set_font_size(Some(FontSize::from_points(22.)));
        let measure = |_: &str, style: &CellStyle, _: f32| {
            style.font_size.map_or(24., |s| s.points() * 2.) + 4.
        };
        s.fit_wrapped_rows(measure);
        assert_eq!(s.row_height(0), 48.);
        s.undo();
        s.fit_wrapped_rows(measure);
        assert_eq!(s.row_height(0), crate::state::DEFAULT_ROW_H);
    }

    #[test]
    fn styling_commits_a_formula_being_typed_but_not_text() {
        let mut s = state();
        s.type_text("=1+1");
        s.toggle_font(FontToggle::Bold);
        assert_eq!(s.input(at("A1")).as_deref(), Some("=1+1"));
        assert!(s.style_at(at("A1")).bold);
        s.undo();
        assert!(!s.style_at(at("A1")).bold);
        assert_eq!(s.input(at("A1")).as_deref(), Some("=1+1"));
        // Text being typed stays an entry, and Bold is for what is typed
        // next, as in Excel; other formats commit it.
        s.select(at("B1"), false);
        s.type_text("hello");
        s.toggle_font(FontToggle::Bold);
        assert!(s.editor().is_some());
        s.type_text(" you");
        s.align(HAlign::Center);
        assert!(s.editor().is_none());
        let runs = s.book.rich_text(s.sheet(), at("B1")).unwrap();
        assert_eq!(runs.runs[1].text, " you");
        assert!(runs.runs[1].font.as_ref().unwrap().bold);
        assert_eq!(s.style_at(at("B1")).h_align, HAlign::Center);
    }

    #[test]
    fn alignment_colours_borders_and_clearing() {
        let mut s = state();
        s.set_cell(at("A1"), "12.5%").unwrap();
        s.select(at("C3"), true);
        s.align(HAlign::Center);
        assert_eq!(s.style_at(at("B2")).h_align, HAlign::Center);
        s.align(HAlign::Center);
        assert_eq!(s.style_at(at("B2")).h_align, HAlign::General, "toggles");
        s.align(HAlign::Right);

        let red = Color::rgb(0xff0000);
        s.set_font_color(Some(red));
        s.set_fill(Some(Color::rgb(0xffff00)));
        let b2 = s.style_at(at("B2"));
        assert_eq!((b2.font_color, b2.h_align), (Some(red), HAlign::Right));

        s.set_outside_borders(Border::thin());
        let (a1, b2, c3) = (
            s.style_at(at("A1")).borders,
            s.style_at(at("B2")).borders,
            s.style_at(at("C3")).borders,
        );
        assert!(a1.top.is_some() && a1.left.is_some() && a1.bottom.is_none());
        assert!(b2.is_empty());
        assert!(c3.bottom.is_some() && c3.right.is_some() && c3.top.is_none());
        s.set_all_borders(Some(Border::thin()));
        assert!(s.style_at(at("B2")).borders.top.is_some());
        s.set_all_borders(None);
        assert!(s.style_at(at("A1")).borders.is_empty());

        s.toggle_wrap();
        assert!(s.style_at(at("B2")).wrap);
        s.toggle_wrap();
        assert!(!s.style_at(at("C3")).wrap, "off when the active cell wraps");
        s.toggle_wrap();

        s.clear_formatting();
        assert!(s.style_at(at("B2")).is_default());

        assert_eq!(
            s.display(at("A1")).as_deref(),
            Some("0.125"),
            "number formats go too"
        );
        s.undo();
        assert_eq!(s.display(at("A1")).as_deref(), Some("12.50%"));
        assert_eq!(s.style_at(at("B2")).font_color, Some(red));
    }
}
