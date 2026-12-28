//! Styling the selection: font, emphasis, colours, alignment and borders,
//! each one undoable step.

use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::text::{TextAlign, TextAnchor};
use zcel_core::{
    Book, Border, Borders, CellRange, CellRef, CellStyle, Color, ConditionalRule, Diagonal,
    FontFamily, FontSize, HAlign, NumberFormat, SheetId, Side, StylePatch,
};

/// The size of text in the default font, in points.
pub const DEFAULT_FONT_POINTS: f32 = 11.;

/// The sizes Increase and Decrease Font Size step through, in points, as
/// the font size list in other spreadsheets.
const FONT_SIZES: [f32; 16] = [
    8., 9., 10., 11., 12., 14., 16., 18., 20., 22., 24., 26., 28., 36., 48., 72.,
];

use zcel_io::shapes::{LetterEdit, ShapeEdit};

use super::{Change, GridState, LetterStyle};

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

/// How many cells of a selection are read for what its borders are.
const EDGES_READ: u32 = 20_000;

/// A place of a selection that has lines of its own: its four edges, and
/// the lines between its rows and between its columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Top,
    Horizontal,
    Bottom,
    Left,
    Vertical,
    Right,
}

impl Zone {
    pub const ALL: [Self; 6] = [
        Self::Top,
        Self::Horizontal,
        Self::Bottom,
        Self::Left,
        Self::Vertical,
        Self::Right,
    ];
}

/// What the lines at one place of a selection are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Line<T = Border> {
    /// Not read yet, or a place the selection has not.
    #[default]
    Unseen,
    /// Every cell has this there, or every cell nothing.
    Same(Option<T>),
    /// The cells differ.
    Mixed,
}

impl<T: Copy + PartialEq> Line<T> {
    fn see(&mut self, line: Option<T>) {
        *self = match *self {
            Self::Unseen => Self::Same(line),
            Self::Same(had) if had == line => return,
            _ => Self::Mixed,
        };
    }

    /// The line every cell has there, if there is one.
    pub fn line(self) -> Option<T> {
        match self {
            Self::Same(line) => line,
            _ => None,
        }
    }
}

/// The lines of a selection, by place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    zones: [Line; 6],
    pub diagonal: Line<Diagonal>,
}

impl Edges {
    /// The lines of one cell that has `borders`.
    pub fn of(borders: &Borders) -> Self {
        let mut edges = Self::default();
        edges.see(Zone::Top, borders.top);
        edges.see(Zone::Bottom, borders.bottom);
        edges.see(Zone::Left, borders.left);
        edges.see(Zone::Right, borders.right);
        edges.see_diagonal(borders.diagonal);
        edges
    }

    /// The lines without those between cells: what one merged cell has.
    pub fn outer(mut self) -> Self {
        self.zones[Zone::Horizontal as usize] = Line::Unseen;
        self.zones[Zone::Vertical as usize] = Line::Unseen;
        self
    }

    pub fn get(&self, zone: Zone) -> Line {
        self.zones[zone as usize]
    }

    pub fn set(&mut self, zone: Zone, line: Option<Border>) {
        self.zones[zone as usize] = Line::Same(line);
    }

    fn see(&mut self, zone: Zone, line: Option<Border>) {
        self.zones[zone as usize].see(line);
    }

    fn see_diagonal(&mut self, line: Option<Diagonal>) {
        self.diagonal.see(line);
    }

    /// The change that makes lines that were `self` be `to`.
    pub fn edits(&self, to: &Self) -> EdgeEdits {
        let change = |zone: Zone| match to.get(zone) {
            Line::Same(line) if to.get(zone) != self.get(zone) => Some(line),
            _ => None,
        };
        EdgeEdits {
            top: change(Zone::Top),
            horizontal: change(Zone::Horizontal),
            bottom: change(Zone::Bottom),
            left: change(Zone::Left),
            vertical: change(Zone::Vertical),
            right: change(Zone::Right),
            diagonal: match to.diagonal {
                Line::Same(line) if to.diagonal != self.diagonal => Some(line),
                _ => None,
            },
        }
    }
}

/// A change to a selection's lines: each `Some` place gets that line, or
/// loses the one it has; the others stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EdgeEdits {
    pub top: Option<Option<Border>>,
    /// The lines between the selection's rows.
    pub horizontal: Option<Option<Border>>,
    pub bottom: Option<Option<Border>>,
    pub left: Option<Option<Border>>,
    /// The lines between the selection's columns.
    pub vertical: Option<Option<Border>>,
    pub right: Option<Option<Border>>,
    pub diagonal: Option<Option<Diagonal>>,
}

impl EdgeEdits {
    /// `border` around the outside of the selection.
    pub fn outline(border: Option<Border>) -> Self {
        Self {
            top: Some(border),
            bottom: Some(border),
            left: Some(border),
            right: Some(border),
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Puts the change to one cell alone in `patch`: what a conditional
    /// format or a named style is given.
    pub fn put_in(&self, patch: &mut StylePatch) {
        patch.top = self.top;
        patch.bottom = self.bottom;
        patch.left = self.left;
        patch.right = self.right;
        patch.diagonal = self.diagonal;
    }

    fn apply(&self, book: &mut Book, sheet: SheetId, r: CellRange) {
        let (top, bottom) = (r.start.row, r.end.row);
        let (left, right) = (r.start.col, r.end.col);
        let area = |r0: u32, c0: u32, r1: u32, c1: u32| {
            CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1))
        };
        let mut put = |side: Side, at: CellRange, line: Option<Border>| {
            book.set_style(sheet, at, StylePatch::default().with_border(&[side], line));
        };
        // Between the rows and the columns: on both cells of each line.
        if let Some(line) = self.horizontal
            && top < bottom
        {
            put(Side::Bottom, area(top, left, bottom - 1, right), line);
            put(Side::Top, area(top + 1, left, bottom, right), line);
        }
        if let Some(line) = self.vertical
            && left < right
        {
            put(Side::Right, area(top, left, bottom, right - 1), line);
            put(Side::Left, area(top, left + 1, bottom, right), line);
        }
        // At the edges: on the selection's own cells.
        if let Some(line) = self.top {
            put(Side::Top, area(top, left, top, right), line);
        }
        if let Some(line) = self.bottom {
            put(Side::Bottom, area(bottom, left, bottom, right), line);
        }
        if let Some(line) = self.left {
            put(Side::Left, area(top, left, bottom, left), line);
        }
        if let Some(line) = self.right {
            put(Side::Right, area(top, right, bottom, right), line);
        }
        if let Some(diagonal) = self.diagonal {
            book.set_style(
                sheet,
                r,
                StylePatch {
                    diagonal: Some(diagonal),
                    ..StylePatch::default()
                },
            );
        }
        self.clear_across(book, sheet, r);
    }

    /// Takes away the lines the cells across the changed edges had on
    /// the side that faces the selection: the edge has one line, the one
    /// just set.
    fn clear_across(&self, book: &mut Book, sheet: SheetId, r: CellRange) {
        let mut across = Vec::new();
        if self.top.is_some() && r.start.row > 0 {
            let row = r.start.row - 1;
            across.push((Side::Bottom, row..=row, r.start.col..=r.end.col));
        }
        if self.bottom.is_some() && r.end.row + 1 < zcel_core::MAX_ROWS {
            let row = r.end.row + 1;
            across.push((Side::Top, row..=row, r.start.col..=r.end.col));
        }
        if self.left.is_some() && r.start.col > 0 {
            let col = r.start.col - 1;
            across.push((Side::Right, r.start.row..=r.end.row, col..=col));
        }
        if self.right.is_some() && r.end.col + 1 < zcel_core::MAX_COLS {
            let col = r.end.col + 1;
            across.push((Side::Left, r.start.row..=r.end.row, col..=col));
        }
        for (side, rows, cols) in across {
            let has_line = {
                let (rows, cols) = (rows.clone(), cols.clone());
                rows.take(EDGES_READ as usize)
                    .flat_map(|row| cols.clone().map(move |col| CellRef::new(row, col)))
                    .any(|at| book.style_at(sheet, at).borders.get(side).is_some())
            };
            if has_line {
                let at = CellRange::new(
                    CellRef::new(*rows.start(), *cols.start()),
                    CellRef::new(*rows.end(), *cols.end()),
                );
                let patch = StylePatch::default().with_border(&[side], None);
                book.set_style(sheet, at, patch);
            }
        }
    }
}

/// The most steps Excel indents a cell by.
const MAX_INDENT: u8 = 250;
/// The most blocks of cells indented alike that Increase and Decrease
/// Indent step one by one.
const INDENT_PIECES: usize = 4096;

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
            style.lead = self.pivot_button_room(at);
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

    /// Changes the sheet's layers with `f`, whatever is selected, as one
    /// undoable step.
    fn restyle_all(&mut self, f: impl FnOnce(&mut Book, SheetId)) {
        if !self.commit() {
            return;
        }
        let previous = FormatLayers::capture(&self.book, self.sheet);
        f(&mut self.book, self.sheet);
        self.revision += 1;
        self.push_change(Change {
            formats: Some(super::FormatStep::Layers(previous)),
            ..Change::at(self.view())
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
        if self.repeated(move |s| s.set_style(patch)).is_some() {
            return;
        }
        if patch.is_empty() || !self.commit() {
            return;
        }
        // Every sheet of a group and every area selected takes it, as
        // in Excel.
        if self.over_group(|s| s.set_style(patch)) {
            return;
        }
        let view = self.view();
        let areas = self.areas_to_format();
        let edit = self.book.set_style_on(self.sheet, &areas, patch);
        self.revision += 1;
        self.push_change(Change {
            formats: Some(super::FormatStep::Style(super::StyleStep::Undo(edit))),
            ..Change::at(view)
        });
    }

    /// Takes number formats out of the book by their codes, as one
    /// undoable step: the cells that had them, on every sheet, are General.
    pub fn delete_number_formats(&mut self, codes: &[String]) {
        if codes.is_empty() || !self.commit() {
            return;
        }
        let view = self.view();
        let were = self.book.delete_formats(codes);
        if were.is_empty() {
            return;
        }
        self.revision += 1;
        self.push_change(Change {
            formats: Some(super::FormatStep::Numbers(were)),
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
        let letters = match attr {
            FontToggle::Bold => Some(LetterStyle::Bold),
            FontToggle::Italic => Some(LetterStyle::Italic),
            FontToggle::Underline => Some(LetterStyle::Underline),
            FontToggle::Strikethrough => None,
        };
        if letters.is_some_and(|l| self.style_letters(l)) {
            return;
        }
        let style = self.own_style(self.active);
        let mut patch = StylePatch::default();
        match attr {
            FontToggle::Bold => patch.bold = Some(!style.bold),
            FontToggle::Italic => patch.italic = Some(!style.italic),
            FontToggle::Underline => {
                // Over a double underline the button gives a single one,
                // as Excel's does.
                patch.underline = Some(match style.underline {
                    zcel_core::Underline::None | zcel_core::Underline::Double => {
                        zcel_core::Underline::Single
                    }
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
        let across = match align {
            HAlign::Center => TextAlign::Center,
            HAlign::Right => TextAlign::Right,
            _ => TextAlign::Left,
        };
        if self.restyle_shapes(ShapeEdit::Align(across)) {
            return;
        }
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

    /// Top, Middle or Bottom Align: puts the selection's contents there.
    /// Pressed while the active cell is so aligned, Top and Middle put
    /// them back at the bottom, as Excel's buttons do.
    pub fn align_vertical(&mut self, align: zcel_core::VAlign) {
        let down = match align {
            zcel_core::VAlign::Top => TextAnchor::Top,
            zcel_core::VAlign::Center => TextAnchor::Middle,
            _ => TextAnchor::Bottom,
        };
        if self.restyle_shapes(ShapeEdit::Anchor(down)) {
            return;
        }
        let align = if self.own_style(self.active).v_align == align {
            zcel_core::VAlign::Bottom
        } else {
            align
        };
        self.set_style(StylePatch {
            v_align: Some(align),
            ..StylePatch::default()
        });
    }

    /// An item of Home > Orientation: turns the selection's text so, or
    /// level again when the active cell's is already turned so.
    pub fn toggle_rotation(&mut self, rotation: zcel_core::Rotation) {
        let rotation = if self.own_style(self.active).rotation == rotation {
            zcel_core::Rotation::None
        } else {
            rotation
        };
        self.set_style(StylePatch {
            rotation: Some(rotation),
            ..StylePatch::default()
        });
    }

    /// The Borders button's own half before a border is chosen from its
    /// list: a thin line under the selection, each area's by itself.
    pub fn set_bottom_border(&mut self, border: Border) {
        self.set_edges(&EdgeEdits {
            bottom: Some(Some(border)),
            ..EdgeEdits::default()
        });
    }

    /// Increase Indent (`by` 1) and Decrease Indent (-1), as Excel's
    /// buttons did: every cell selected a step more or fewer than it
    /// has, between none and 250, and nothing at all when a cell among
    /// them is at the end already. For more, the contents are put at the
    /// left, unless every cell is aligned right or every cell is
    /// distributed: those are indented from where they are.
    pub fn change_indent(&mut self, by: i8) {
        if self.repeated(move |s| s.change_indent(by)).is_some() {
            return;
        }
        if !self.commit() || self.over_group(|s| s.change_indent(by)) {
            return;
        }
        let key = |s: &CellStyle| (s.h_align, s.indent);
        let mut pieces = Vec::new();
        for area in self.areas() {
            match self.book.style_pieces(self.sheet, area, INDENT_PIECES, key) {
                Some(found) => pieces.extend(found),
                None => return self.change_indent_as_active(by),
            }
        }
        let end = if by > 0 { MAX_INDENT } else { 0 };
        if pieces.iter().any(|(_, (_, indent))| *indent == end) {
            return;
        }
        let all = |align| pieces.iter().all(|(_, (a, _))| *a == align);
        let stays = all(HAlign::Left) || all(HAlign::Right) || all(HAlign::Distributed);
        let h_align = (by > 0 && !stays).then_some(HAlign::Left);
        self.restyle_all(|book, sheet| {
            for (range, (_, indent)) in &pieces {
                let indent = if by > 0 { indent + 1 } else { indent - 1 };
                let patch = StylePatch {
                    indent: Some(indent),
                    h_align,
                    ..StylePatch::default()
                };
                book.set_style(sheet, *range, patch);
            }
        });
    }

    /// [`GridState::change_indent`] for a selection whose cells differ in
    /// too many places to step each: all take the active cell's indent
    /// and a step.
    fn change_indent_as_active(&mut self, by: i8) {
        let style = self.own_style(self.active);
        let indent = if by > 0 {
            style.indent.saturating_add(1).min(MAX_INDENT)
        } else {
            style.indent.saturating_sub(1)
        };
        let stays = matches!(
            style.h_align,
            HAlign::Left | HAlign::Right | HAlign::Distributed
        );
        self.set_style(StylePatch {
            indent: Some(indent),
            h_align: (by > 0 && !stays).then_some(HAlign::Left),
            ..StylePatch::default()
        });
    }

    /// Double Underline: on, or off when the active cell has it. Over a
    /// single underline it takes its place, as in Excel.
    pub fn toggle_double_underline(&mut self) {
        use zcel_core::Underline;
        if let Some(font) = self.entry_font() {
            let on = font.underline != Underline::Double;
            self.restyle_entry(|f| {
                f.underline = if on {
                    Underline::Double
                } else {
                    Underline::None
                };
            });
            return;
        }
        let underline = match self.own_style(self.active).underline {
            Underline::Double => Underline::None,
            _ => Underline::Double,
        };
        self.set_style(StylePatch {
            underline: Some(underline),
            ..StylePatch::default()
        });
    }

    /// Format > Lock Cell: locks the selection, or unlocks it when the
    /// active cell is locked.
    pub fn toggle_locked(&mut self) {
        let unlocked = self.own_style(self.active).unlocked;
        self.set_style(StylePatch {
            unlocked: Some(!unlocked),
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
        let name = family.unwrap_or(default).name().to_owned();
        if self.restyle_shapes(ShapeEdit::Letters(LetterEdit::Family(name))) {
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
        let points = f64::from(size.unwrap_or(default).points());
        if self.restyle_shapes(ShapeEdit::Letters(LetterEdit::Size(points))) {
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
        if let Some(look) = self.shape_look() {
            return look.size as f32;
        }
        if let Some(text) = self.chart_part_text() {
            return text.size * 72. / 96.;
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
        let shown = color.map(|c| ShapeColor::rgb(c.to_rgb()));
        if self.restyle_shapes(ShapeEdit::Letters(LetterEdit::Color(shown))) {
            return;
        }
        self.set_style(StylePatch {
            font_color: Some(color),
            ..StylePatch::default()
        });
    }

    /// Sets (or with `None`, removes) the selection's fill.
    pub fn set_fill(&mut self, color: Option<Color>) {
        let shown = color.map(|c| ShapeColor::rgb(c.to_rgb()));
        if self.restyle_shapes(ShapeEdit::Fill(shown)) {
            return;
        }
        self.set_style(StylePatch {
            fill: Some(color),
            ..StylePatch::default()
        });
    }

    /// Puts `border` on every side of every selected cell; `None` removes
    /// the selection's borders.
    pub fn set_all_borders(&mut self, border: Option<Border>) {
        let diagonal = border.is_none().then_some(None);
        self.set_edges(&EdgeEdits {
            diagonal,
            top: Some(border),
            bottom: Some(border),
            left: Some(border),
            right: Some(border),
            horizontal: Some(border),
            vertical: Some(border),
        });
    }

    /// Puts `border` around the outside of the selection.
    pub fn set_outside_borders(&mut self, border: Border) {
        self.set_edges(&EdgeEdits::outline(Some(border)));
    }

    /// Changes lines of the selection, as one undoable step. As in
    /// Excel, a line between two selected cells is written on both, and
    /// a line at the selection's edge takes the place of the one the
    /// cell across it had there.
    pub fn set_edges(&mut self, edits: &EdgeEdits) {
        if edits.is_empty() {
            return;
        }
        let edits = *edits;
        if self.repeated(move |s| s.set_edges(&edits)).is_some() {
            return;
        }
        // Each area selected is outlined and ruled by itself, as in Excel.
        if self.over_group(|s| s.set_edges(&edits)) {
            return;
        }
        let areas = self.areas_to_format();
        self.restyle(|book, sheet, _| {
            for area in areas {
                edits.apply(book, sheet, area);
            }
        });
    }

    /// The selection's lines, as the Border page of Format Cells shows
    /// them: each place's line when every cell has the same there, or
    /// none for a mixture. Of a large selection the first
    /// [`EDGES_READ`] cells are read.
    pub fn edges(&self) -> Edges {
        let r = self.selection();
        let columns = r.end.col - r.start.col + 1;
        let cols = r.start.col..=r.start.col + columns.min(256) - 1;
        let rows_read = (EDGES_READ / columns.min(256)).max(1);
        let rows = r.start.row..=r.end.row.min(r.start.row.saturating_add(rows_read - 1));
        // A line between two cells may be written on either.
        let side = |row: Option<u32>, col: Option<u32>, side: Side| {
            let at = CellRef::new(row?, col?);
            self.own_style(at).borders.get(side)
        };
        let mut seen = Edges::default();
        for row in rows {
            for col in cols.clone() {
                let b = self.own_style(CellRef::new(row, col)).borders;
                let over = || side(row.checked_sub(1), Some(col), Side::Bottom);
                let before = || side(Some(row), col.checked_sub(1), Side::Right);
                let first_row = row == r.start.row;
                let zone = if first_row {
                    Zone::Top
                } else {
                    Zone::Horizontal
                };
                seen.see(zone, b.top.or_else(over));
                let first_col = col == r.start.col;
                let zone = if first_col {
                    Zone::Left
                } else {
                    Zone::Vertical
                };
                seen.see(zone, b.left.or_else(before));
                if row == r.end.row {
                    let under = || side(Some(row + 1), Some(col), Side::Top);
                    seen.see(Zone::Bottom, b.bottom.or_else(under));
                }
                if col == r.end.col {
                    let after = || side(Some(row), Some(col + 1), Side::Left);
                    seen.see(Zone::Right, b.right.or_else(after));
                }
                seen.see_diagonal(b.diagonal);
            }
        }
        seen
    }

    /// Removes all formatting from the selection, number formats, merged
    /// cells and conditional formats included, as Clear Formats does in Excel.
    pub fn clear_formatting(&mut self) {
        if self.repeated(Self::clear_formatting).is_some() {
            return;
        }
        if self.over_group(Self::clear_formatting) {
            return;
        }
        let areas = self.areas_to_format();
        self.restyle(|book, sheet, _| {
            book.set_style_on(sheet, &areas, StylePatch::clear());
            book.set_format_on(sheet, &areas, NumberFormat::general());
            for area in areas {
                book.unmerge(sheet, area);
                book.clear_conditional_rules(sheet, Some(area));
            }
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
    fn a_command_of_several_format_changes_undoes_and_redoes_whole() {
        let mut s = state();
        let looks = |s: &GridState| {
            let code = s.format_at(at("A1")).map(|f| f.code().to_owned());
            let style = s.style_at(at("A1"));
            (style.bold, code, style.borders.left.is_some())
        };
        s.select(at("B2"), true);
        s.set_number_format(NumberFormat::new("0 \"kg\""));
        let before = looks(&s);
        let undo_len = s.undo_len();
        s.set_style(StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        });
        s.set_edges(&EdgeEdits::outline(Some(Border::thin())));
        s.set_number_format(NumberFormat::new("0.00"));
        s.delete_number_formats(&["0.00".to_owned()]);
        s.merge_changes_since(undo_len);
        let after = looks(&s);
        assert_eq!(after, (true, None, true));
        for _ in 0..2 {
            s.undo();
            assert_eq!(looks(&s), before);
            s.redo();
            assert_eq!(looks(&s), after);
        }
    }

    /// What Excel writes for `Borders(xlInsideVertical)`, for an edge
    /// between two cells and for one taken away, read from its files.
    #[test]
    fn lines_go_on_the_cells_excel_writes_them_on() {
        let mut s = state();
        let thin = Some(Border::thin());
        let has = |s: &GridState, cell: &str| {
            let b = s.book.style_at(s.sheet, at(cell)).borders;
            [b.left, b.right, b.top, b.bottom].map(|l| l.is_some())
        };
        s.select(at("B2"), false);
        s.select(at("C3"), true);
        s.set_edges(&EdgeEdits {
            left: Some(thin),
            vertical: Some(thin),
            ..EdgeEdits::default()
        });
        assert_eq!(has(&s, "B2"), [true, true, false, false]);
        assert_eq!(has(&s, "C3"), [true, false, false, false]);
        assert_eq!(has(&s, "A2"), [false; 4]);
        let e = s.edges();
        assert_eq!(e.get(Zone::Vertical), Line::Same(thin));
        assert_eq!(e.get(Zone::Horizontal), Line::Same(None));
        // Taken from one side, the line between two cells goes from the
        // other cell too; a new line takes the old one's place.
        s.select(at("C2"), false);
        assert_eq!(s.edges().get(Zone::Left), Line::Same(thin));
        s.set_edges(&EdgeEdits {
            left: Some(None),
            ..EdgeEdits::default()
        });
        assert_eq!(has(&s, "B2"), [true, false, false, false]);
        assert_eq!(has(&s, "B3"), [true, true, false, false]);
        s.select(at("C3"), true);
        assert_eq!(s.edges().get(Zone::Left), Line::Mixed);
        s.undo();
        assert_eq!(has(&s, "B2"), [true, true, false, false]);
        // A line only one of its cells has is the line for both.
        s.select(at("A2"), false);
        assert_eq!(s.edges().get(Zone::Right), Line::Same(thin));
        // The difference of two looks is what is written.
        let was = s.edges();
        let mut to = was;
        assert!(was.edits(&to).is_empty());
        to.set(Zone::Right, None);
        assert_eq!(was.edits(&to).right, Some(None));
        assert_eq!(was.edits(&to).left, None);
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

    #[test]
    fn the_alignment_and_indent_buttons_do_what_excels_do() {
        use zcel_core::{Underline, VAlign};
        // Each as `ExecuteMso` of Excel's button left the cell.
        let mut s = GridState::new(Book::new());
        let a1 = CellRef::new(0, 0);
        s.align_vertical(VAlign::Top);
        assert_eq!(s.style_at(a1).v_align, VAlign::Top);
        s.align_vertical(VAlign::Top);
        assert_eq!(
            s.style_at(a1).v_align,
            VAlign::Bottom,
            "pressed again it lets go"
        );
        s.align_vertical(VAlign::Center);
        assert_eq!(s.style_at(a1).v_align, VAlign::Center);
        s.align_vertical(VAlign::Center);
        assert_eq!(s.style_at(a1).v_align, VAlign::Bottom);
        s.align_vertical(VAlign::Bottom);
        assert_eq!(s.style_at(a1).v_align, VAlign::Bottom);

        let look = |s: &GridState| {
            (
                s.style_at(s.active()).h_align,
                s.style_at(s.active()).indent,
            )
        };
        s.change_indent(-1);
        assert_eq!(look(&s), (HAlign::General, 0), "nothing to take away");
        s.change_indent(1);
        s.change_indent(1);
        assert_eq!(look(&s), (HAlign::Left, 2));
        s.change_indent(-1);
        s.change_indent(-1);
        s.change_indent(-1);
        assert_eq!(look(&s), (HAlign::Left, 0), "the alignment stays");
        // What the contents are moved to, by how they were aligned.
        let cases = [
            (HAlign::Center, HAlign::Left),
            (HAlign::Right, HAlign::Right),
            (HAlign::Fill, HAlign::Left),
            (HAlign::Justify, HAlign::Left),
            (HAlign::Distributed, HAlign::Distributed),
            (HAlign::CenterAcross, HAlign::Left),
        ];
        for (row, (from, to)) in cases.into_iter().enumerate() {
            s.select(CellRef::new(row as u32, 2), false);
            s.set_style(StylePatch {
                h_align: Some(from),
                ..StylePatch::default()
            });
            s.change_indent(1);
            assert_eq!(look(&s), (to, 1), "{from:?}");
        }
        s.select(CellRef::new(9, 2), false);
        s.set_style(StylePatch {
            indent: Some(250),
            ..StylePatch::default()
        });
        s.change_indent(1);
        assert_eq!(look(&s).1, 250, "Excel's most");

        // Double Underline goes on, off, and over a single one; the
        // plain button then makes it single.
        let line = |s: &GridState| s.style_at(s.active()).underline;
        s.select(CellRef::new(0, 4), false);
        s.toggle_double_underline();
        assert_eq!(line(&s), Underline::Double);
        s.toggle_double_underline();
        assert_eq!(line(&s), Underline::None);
        s.toggle_font(FontToggle::Underline);
        s.toggle_double_underline();
        assert_eq!(line(&s), Underline::Double);
        s.toggle_font(FontToggle::Underline);
        assert_eq!(line(&s), Underline::Single);
        s.toggle_font(FontToggle::Underline);
        assert_eq!(line(&s), Underline::None);

        // Lock Cell unlocks a locked cell and locks it again.
        assert!(!s.style_at(s.active()).unlocked);
        s.toggle_locked();
        assert!(s.style_at(s.active()).unlocked);
        s.toggle_locked();
        assert!(!s.style_at(s.active()).unlocked);
    }
    /// Each cell's alignment and indent, as `Left/2`.
    fn indents(s: &GridState, cells: &[&str]) -> String {
        let one = |cell: &&str| {
            let style = s.style_at(at(cell));
            format!("{:?}/{}", style.h_align, style.indent)
        };
        cells.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    fn lay(s: &mut GridState, cell: &str, h_align: HAlign, indent: u8) {
        s.select(at(cell), false);
        s.set_style(StylePatch {
            h_align: Some(h_align),
            indent: Some(indent),
            ..StylePatch::default()
        });
    }

    #[test]
    fn indent_steps_each_cell_from_its_own_as_excel_does() {
        // Each case as `ExecuteMso("IndentIncreaseExcel")` and
        // `IndentDecreaseExcel` left Excel's cells.
        let mut s = GridState::new(Book::new());
        // Two cells at the right: each a step more, still at the right;
        // fewer until one has none, and then nothing.
        lay(&mut s, "E2", HAlign::Right, 4);
        lay(&mut s, "E3", HAlign::Right, 0);
        s.select(at("E2"), false);
        s.select(at("E3"), true);
        s.change_indent(1);
        assert_eq!(indents(&s, &["E2", "E3"]), "Right/5 Right/1");
        s.change_indent(-1);
        assert_eq!(indents(&s, &["E2", "E3"]), "Right/4 Right/0");
        s.change_indent(-1);
        assert_eq!(indents(&s, &["E2", "E3"]), "Right/4 Right/0");

        // Cells aligned differently all go to the left.
        let cells = ["G1", "G2", "G3", "G4"];
        lay(&mut s, "G1", HAlign::Left, 2);
        lay(&mut s, "G2", HAlign::Center, 0);
        lay(&mut s, "G3", HAlign::Right, 1);
        s.select(at("G1"), false);
        s.select(at("G4"), true);
        s.change_indent(-1);
        assert_eq!(
            indents(&s, &cells),
            "Left/2 Center/0 Right/1 General/0",
            "a cell has none to give"
        );
        s.change_indent(1);
        assert_eq!(indents(&s, &cells), "Left/3 Left/1 Left/2 Left/1");
        s.undo();
        assert_eq!(
            indents(&s, &cells),
            "Left/2 Center/0 Right/1 General/0",
            "one step"
        );

        // A cell at Excel's most holds the others back.
        lay(&mut s, "I1", HAlign::Left, 250);
        lay(&mut s, "I2", HAlign::Left, 249);
        s.select(at("I1"), false);
        s.select(at("I3"), true);
        s.change_indent(1);
        assert_eq!(
            indents(&s, &["I1", "I2", "I3"]),
            "Left/250 Left/249 General/0"
        );

        // Several areas, and distributed cells, which stay distributed.
        lay(&mut s, "M1", HAlign::Left, 1);
        lay(&mut s, "O1", HAlign::Left, 3);
        s.select(at("M1"), false);
        s.add_area(at("O1"));
        s.change_indent(1);
        assert_eq!(indents(&s, &["M1", "O1"]), "Left/2 Left/4");
        lay(&mut s, "Q1", HAlign::Distributed, 0);
        lay(&mut s, "Q2", HAlign::Distributed, 2);
        s.select(at("Q1"), false);
        s.select(at("Q2"), true);
        s.change_indent(1);
        assert_eq!(indents(&s, &["Q1", "Q2"]), "Distributed/1 Distributed/3");
    }

    #[test]
    fn orientation_turns_the_text_and_lets_go_when_chosen_again() {
        use zcel_core::Rotation;
        // As Excel's five items did through `ExecuteMso`.
        let mut s = GridState::new(Book::new());
        let turn = |s: &GridState| s.style_at(s.active()).rotation;
        for rotation in [
            Rotation::Degrees(45),
            Rotation::Degrees(-45),
            Rotation::Stacked,
            Rotation::Degrees(90),
            Rotation::Degrees(-90),
        ] {
            s.toggle_rotation(rotation);
            assert_eq!(turn(&s), rotation);
            s.toggle_rotation(rotation);
            assert_eq!(turn(&s), Rotation::None, "{rotation:?} again");
        }
        s.toggle_rotation(Rotation::Degrees(90));
        s.toggle_rotation(Rotation::Degrees(-45));
        assert_eq!(
            turn(&s),
            Rotation::Degrees(-45),
            "one takes another's place"
        );
        // The active cell decides for all the cells selected.
        s.select(at("A2"), true);
        s.toggle_rotation(Rotation::Degrees(-45));
        assert_eq!(s.style_at(at("A2")).rotation, Rotation::None);
        assert_eq!(s.style_at(at("A1")).rotation, Rotation::None);
    }

    #[test]
    fn the_borders_button_rules_under_the_selection() {
        let mut s = GridState::new(Book::new());
        s.select(at("C3"), false);
        s.select(at("D4"), true);
        s.set_bottom_border(Border::thin());
        let bottom = |s: &GridState, cell: &str| s.style_at(at(cell)).borders.bottom;
        assert_eq!(bottom(&s, "C3"), None);
        assert_eq!(bottom(&s, "C4"), Some(Border::thin()));
        assert_eq!(bottom(&s, "D4"), Some(Border::thin()));
        s.set_bottom_border(Border::thin());
        assert_eq!(bottom(&s, "C4"), Some(Border::thin()), "again it stays");
        s.undo();
        s.undo();
        assert_eq!(bottom(&s, "C4"), None);
    }
}
