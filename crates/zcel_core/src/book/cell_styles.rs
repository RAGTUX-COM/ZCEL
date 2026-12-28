//! Named cell styles: the book's own, Excel's built-in ones, and what
//! giving a cell a style, changing the style and deleting it do.
//!
//! A style has six parts (number format, alignment, font, border, fill
//! and protection) and says which of them it gives a cell. A cell keeps
//! the look it was given as its own, with the style's name
//! ([`CellStyle::named_style`]); a part that looks as the style's does is
//! the style's and follows it when the style changes, and a part that
//! looks otherwise is the cell's and stays. Excel keeps the same per
//! part (`tools/oracle/windows/make-cell-styles.ps1`): italic given to a
//! cell of a bold style makes the cell's whole font its own.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::cell_style_presets::PRESETS;
use super::sparkline_styles::StyleColor;
use super::styles::CellStyles;
use super::{Book, Grid};
use crate::{
    Border, BorderStyle, CellRange, CellRef, CellStyle, FontFamily, FontSize, NumberFormat,
    SheetId, Side, StyleName, StylePatch, ThemeFont,
};

/// The most characters Excel takes in a style's name.
pub const MAX_STYLE_NAME: usize = 255;

/// A part of a cell's format that a style gives a cell or leaves alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StylePart {
    Number,
    Alignment,
    Font,
    Border,
    Fill,
    Protection,
}

impl StylePart {
    /// In the order of Excel's Style dialog.
    pub const ALL: [Self; 6] = [
        Self::Number,
        Self::Alignment,
        Self::Font,
        Self::Border,
        Self::Fill,
        Self::Protection,
    ];
}

/// The parts a style gives its cells, by [`StylePart::ALL`]'s order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StyleParts([bool; 6]);

impl StyleParts {
    pub const NONE: Self = Self([false; 6]);
    pub const ALL: Self = Self([true; 6]);

    pub fn has(self, part: StylePart) -> bool {
        self.0[part as usize]
    }

    /// These parts, with or without `part`.
    pub fn with(mut self, part: StylePart, on: bool) -> Self {
        self.0[part as usize] = on;
        self
    }
}

/// A group of Excel's Cell Styles gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StyleGroup {
    Custom,
    GoodBadNeutral,
    DataModel,
    TitlesHeadings,
    Themed,
    Number,
}

impl StyleGroup {
    pub const ALL: [Self; 6] = [
        Self::Custom,
        Self::GoodBadNeutral,
        Self::DataModel,
        Self::TitlesHeadings,
        Self::Themed,
        Self::Number,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::GoodBadNeutral => "Good, Bad and Neutral",
            Self::DataModel => "Data and Model",
            Self::TitlesHeadings => "Titles and Headings",
            Self::Themed => "Themed Cell Styles",
            Self::Number => "Number Format",
        }
    }
}

/// A built-in style as Excel writes it.
#[derive(Debug)]
pub(super) struct Preset {
    pub name: &'static str,
    /// Its `builtinId` in files, whatever the language of its name.
    pub id: u32,
    pub group: StyleGroup,
    pub font: Option<PresetFont>,
    pub fill: Option<StyleColor>,
    /// Left, right, top and bottom.
    pub borders: Option<[PresetLine; 4]>,
    pub number: Option<&'static str>,
}

type PresetLine = Option<(BorderStyle, Option<StyleColor>)>;

/// A built-in style's font: what is not the book's.
#[derive(Debug)]
pub(super) struct PresetFont {
    pub bold: bool,
    pub italic: bool,
    pub size: Option<f32>,
    pub color: Option<StyleColor>,
    /// In the theme's font for headings.
    pub heading: bool,
}

/// A cell style with a name.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedStyle {
    pub name: StyleName,
    /// Its number among Excel's built-in styles, if it is one.
    pub builtin: Option<u32>,
    pub parts: StyleParts,
    /// How a cell in the style looks; it names no style itself.
    pub look: CellStyle,
    pub format: NumberFormat,
}

impl NamedStyle {
    /// A style of the user's own, with every part, as Excel makes one
    /// from a cell that looks like `look` and shows numbers in `format`.
    pub fn new(name: &str, look: CellStyle, format: NumberFormat) -> Self {
        Self {
            name: StyleName::named(name),
            builtin: None,
            parts: StyleParts::ALL,
            look: CellStyle {
                named_style: None,
                checkbox: false,
                ..look
            },
            format,
        }
    }

    /// What the style does to a cell's look.
    pub fn patch(&self) -> StylePatch {
        StylePatch {
            named_style: Some(Some(self.name)),
            ..StylePatch::of_parts(&self.look, self.parts)
        }
    }

    pub fn group(&self) -> StyleGroup {
        let preset = PRESETS.iter().find(|p| Some(p.id) == self.builtin);
        preset.map_or(StyleGroup::Custom, |p| p.group)
    }
}

impl StylePatch {
    /// A patch that sets those `parts` of a look to `style`'s.
    pub fn of_parts(style: &CellStyle, parts: StyleParts) -> Self {
        let all = Self::from_style(*style);
        let mut p = Self::default();
        if parts.has(StylePart::Alignment) {
            p = Self {
                h_align: all.h_align,
                v_align: all.v_align,
                reading_order: all.reading_order,
                wrap: all.wrap,
                shrink: all.shrink,
                indent: all.indent,
                rotation: all.rotation,
                ..p
            };
        }
        if parts.has(StylePart::Font) {
            p = Self {
                font_family: all.font_family,
                font_size: all.font_size,
                bold: all.bold,
                italic: all.italic,
                underline: all.underline,
                strikethrough: all.strikethrough,
                font_color: all.font_color,
                script: all.script,
                ..p
            };
        }
        if parts.has(StylePart::Border) {
            p = Self {
                left: all.left,
                right: all.right,
                top: all.top,
                bottom: all.bottom,
                diagonal: all.diagonal,
                ..p
            };
        }
        if parts.has(StylePart::Fill) {
            p = Self {
                fill: all.fill,
                fill_pattern: all.fill_pattern,
                fill_background: all.fill_background,
                gradient: all.gradient,
                ..p
            };
        }
        if parts.has(StylePart::Protection) {
            p = Self {
                unlocked: all.unlocked,
                formula_hidden: all.formula_hidden,
                ..p
            };
        }
        p
    }
}

impl CellStyle {
    /// Whether `part` of this look is as `other`'s. A number format is no
    /// part of a look: it is the same in all.
    pub fn same_part(&self, other: &Self, part: StylePart) -> bool {
        let only = StyleParts::NONE.with(part, true);
        StylePatch::of_parts(self, only) == StylePatch::of_parts(other, only)
    }
}

/// How the cells of one sheet look, kept to give it back.
#[derive(Debug, Clone)]
pub(super) struct SheetLooks {
    pub(super) sheet: SheetId,
    formats: Vec<(CellRange, NumberFormat)>,
    cell_formats: HashMap<CellRef, NumberFormat>,
    styles: Vec<(CellRange, StylePatch)>,
    cell_styles: CellStyles,
    col_styles: BTreeMap<u32, CellStyle>,
    row_styles: BTreeMap<u32, CellStyle>,
    line_formats: super::line_looks::LineFormats,
}

/// A book's named styles and the looks of the sheets a change of them
/// touched, for [`Book::swap_named_styles`].
#[derive(Debug, Clone)]
pub struct StylesSnapshot {
    styles: Vec<NamedStyle>,
    deleted: BTreeSet<u32>,
    sheets: Vec<SheetLooks>,
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Book {
    /// The styles the book has: those its file came with, the user's own,
    /// and the built-in ones that were used. Normal is not among them.
    pub fn named_styles(&self) -> &[NamedStyle] {
        &self.named_styles
    }

    /// Sets the book's styles, as a file has them.
    pub fn set_named_styles(&mut self, styles: Vec<NamedStyle>) {
        self.named_styles = styles;
    }

    /// The style called `name` (in any case, as Excel compares names):
    /// the book's, or else a built-in one it has not deleted.
    pub fn named_style(&self, name: &str) -> Option<NamedStyle> {
        let of_book = self.named_styles.iter();
        let mut of_book = of_book.filter(|s| same_name(s.name.name(), name));
        of_book.next().cloned().or_else(|| {
            let mut all = self.all_named_styles().into_iter();
            all.find(|s| same_name(s.name.name(), name))
        })
    }

    /// Every style a cell can be given but Normal, in the gallery's
    /// order: the user's own by name, then the built-in ones.
    pub fn all_named_styles(&self) -> Vec<NamedStyle> {
        let mut own: Vec<NamedStyle> = self.named_styles.clone();
        own.retain(|s| s.group() == StyleGroup::Custom);
        own.sort_by_key(|s| s.name.name().to_lowercase());
        let builtin = PRESETS.iter().filter_map(|preset| {
            let of_book = |s: &&NamedStyle| s.builtin == Some(preset.id);
            match self.named_styles.iter().find(of_book) {
                Some(style) => Some(style.clone()),
                None if self.deleted_styles.contains(&preset.id) => None,
                None => Some(self.preset_style(preset)),
            }
        });
        own.into_iter().chain(builtin).collect()
    }

    /// The built-in style `id` as Excel defines it, in the book's theme.
    pub fn builtin_style(&self, id: u32) -> Option<NamedStyle> {
        let preset = PRESETS.iter().find(|p| p.id == id)?;
        Some(self.preset_style(preset))
    }

    fn preset_style(&self, preset: &Preset) -> NamedStyle {
        let theme = self.theme_colors();
        let color = |c: StyleColor| c.resolve(&theme);
        let mut look = CellStyle::default();
        if let Some(font) = &preset.font {
            look.bold = font.bold;
            look.italic = font.italic;
            look.font_size = font.size.map(FontSize::from_points);
            look.font_color = font.color.map(color);
            if font.heading {
                let heading = &self.theme().fonts.major;
                look.font_family = Some(FontFamily::themed(ThemeFont::Major, heading));
            }
        }
        look.fill = preset.fill.map(color);
        let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom];
        for (side, line) in sides.into_iter().zip(preset.borders.iter().flatten()) {
            let border = line.map(|(style, c)| Border {
                style,
                color: c.map(color),
            });
            look.borders.set(side, border);
        }
        let parts = StyleParts::NONE
            .with(StylePart::Number, preset.number.is_some())
            .with(StylePart::Font, preset.font.is_some())
            .with(StylePart::Border, preset.borders.is_some())
            .with(StylePart::Fill, preset.fill.is_some());
        NamedStyle {
            name: StyleName::named(preset.name),
            builtin: Some(preset.id),
            parts,
            look,
            format: preset
                .number
                .map_or_else(NumberFormat::general, NumberFormat::new),
        }
    }

    /// Adds `style` to the book unless it has one of that name, as giving
    /// a cell a built-in style and pasting from another book do.
    pub fn add_named_style(&mut self, style: &NamedStyle) {
        let same = |s: &NamedStyle| same_name(s.name.name(), style.name.name());
        if !self.named_styles.iter().any(same) {
            if let Some(id) = style.builtin {
                self.deleted_styles.remove(&id);
            }
            self.named_styles.push(style.clone());
        }
    }

    /// Puts `new` in the place of the style `old`, and gives it to the
    /// cells in that style: each part that is the style's own. Without an
    /// `old` one it is added. Returns what there was, to undo it.
    pub fn change_named_style(
        &mut self,
        old: Option<&NamedStyle>,
        new: NamedStyle,
    ) -> StylesSnapshot {
        let mut was = self.styles_snapshot();
        if let Some(old) = old {
            was.sheets = self.restyle(old, Some(&new));
            self.named_styles.retain(|s| s.name != old.name);
        }
        self.named_styles.push(new);
        self.appearance_changed();
        was
    }

    /// Deletes `style`: what its cells have of it goes, and they are in
    /// Normal. Returns what there was, to undo it.
    pub fn delete_named_style(&mut self, style: &NamedStyle) -> StylesSnapshot {
        let mut was = self.styles_snapshot();
        was.sheets = self.restyle(style, None);
        self.named_styles.retain(|s| s.name != style.name);
        self.deleted_styles.extend(style.builtin);
        self.appearance_changed();
        was
    }

    /// The book's styles as they are, without the looks of any sheet.
    pub fn styles_snapshot(&self) -> StylesSnapshot {
        StylesSnapshot {
            styles: self.named_styles.clone(),
            deleted: self.deleted_styles.clone(),
            sheets: Vec::new(),
        }
    }

    /// Gives the book back the styles and looks of `snapshot`; returns
    /// those it has now, to change them back.
    pub fn swap_named_styles(&mut self, snapshot: StylesSnapshot) -> StylesSnapshot {
        let mut now = self.styles_snapshot();
        self.named_styles = snapshot.styles;
        self.deleted_styles = snapshot.deleted;
        for was in snapshot.sheets {
            if let Some(grid) = self.grid_mut(was.sheet) {
                now.sheets.push(looks_of(was.sheet, grid));
                grid.formats = was.formats.clone().into();
                grid.cell_formats = was.cell_formats.clone();
                grid.line_formats = was.line_formats.clone();
                was.put_styles(grid);
            }
        }
        self.appearance_changed();
        now
    }

    /// Gives every cell in the style `old` what `new` changes of it (or
    /// what Normal has, when the style is deleted). Returns the sheets
    /// that had such cells, as they were.
    fn restyle(&mut self, old: &NamedStyle, new: Option<&NamedStyle>) -> Vec<SheetLooks> {
        let change = Restyle::of(old, new);
        let mut changed = Vec::new();
        for sheet in self.sheet_ids() {
            if let Some(grid) = self.grid_mut(sheet)
                && change.has_cells(grid)
            {
                changed.push(looks_of(sheet, grid));
                change.run(grid);
            }
        }
        changed
    }
}

/// Calls the named styles of a sheet's cells, rows and columns what `f` says.
pub(super) fn map_style_names(grid: &mut Grid, f: &mut dyn FnMut(StyleName) -> StyleName) {
    let mut layers = grid.styles.as_slice().to_vec();
    let mut changed = false;
    for (_, patch) in &mut layers {
        if let Some(Some(name)) = &mut patch.named_style {
            let new = f(*name);
            changed |= new != *name;
            *name = new;
        }
    }
    if changed {
        grid.styles = layers.into();
    }
    let lines = grid.col_styles.values_mut();
    let lines = lines.chain(grid.row_styles.values_mut());
    for style in lines.chain(grid.cell_styles.values_mut()) {
        style.named_style = style.named_style.map(&mut *f);
    }
}

impl SheetLooks {
    /// Gives `grid` its styles back (not its number formats).
    pub(super) fn put_styles(self, grid: &mut Grid) {
        grid.styles = self.styles.into();
        grid.cell_styles = self.cell_styles;
        grid.col_styles = self.col_styles;
        grid.row_styles = self.row_styles;
    }
}

pub(super) fn looks_of(sheet: SheetId, grid: &Grid) -> SheetLooks {
    SheetLooks {
        sheet,
        formats: grid.formats.as_slice().to_vec(),
        cell_formats: grid.cell_formats.clone(),
        styles: grid.styles.as_slice().to_vec(),
        cell_styles: grid.cell_styles.clone(),
        col_styles: grid.col_styles.clone(),
        row_styles: grid.row_styles.clone(),
        line_formats: grid.line_formats.clone(),
    }
}

/// What a range of cells is given: a look and a number format.
type Given = (StylePatch, Option<NumberFormat>);

/// A change of the look cells get from a style.
struct Restyle<'a> {
    old: &'a NamedStyle,
    look: CellStyle,
    format: NumberFormat,
    name: Option<StyleName>,
    /// The parts the change is of.
    parts: StyleParts,
}

impl<'a> Restyle<'a> {
    fn of(old: &'a NamedStyle, new: Option<&NamedStyle>) -> Self {
        Self {
            old,
            look: new.map_or_else(CellStyle::default, |n| n.look),
            format: new.map_or_else(NumberFormat::general, |n| n.format.clone()),
            name: new.map(|n| n.name),
            parts: new.map_or(old.parts, |n| n.parts),
        }
    }

    /// Whether any cell of the sheet may be in the style.
    fn has_cells(&self, grid: &Grid) -> bool {
        let name = Some(self.old.name);
        let lines = grid.col_styles.values().chain(grid.row_styles.values());
        let mut styles = lines.chain(grid.cell_styles.values());
        styles.any(|s| s.named_style == name)
            || grid.styles.iter().any(|(_, p)| p.named_style == Some(name))
    }

    /// What a cell that looks like `style`, in the old style, is given.
    fn patch(&self, style: &CellStyle) -> StylePatch {
        let mut parts = self.parts;
        for part in StylePart::ALL {
            let follows = parts.has(part) && style.same_part(&self.old.look, part);
            parts = parts.with(part, follows);
        }
        StylePatch {
            named_style: Some(self.name),
            ..StylePatch::of_parts(&self.look, parts)
        }
    }

    /// The number format such a cell that shows numbers in `format` is
    /// given, if its format is the style's.
    fn number(&self, format: Option<&NumberFormat>) -> Option<NumberFormat> {
        let general = NumberFormat::general();
        let has = format.unwrap_or(&general).code();
        let follows = self.parts.has(StylePart::Number) && has == self.old.format.code();
        follows.then(|| self.format.clone())
    }

    /// `style` with the layers over the cell `at`.
    fn layered(grid: &Grid, at: CellRef, mut style: CellStyle) -> CellStyle {
        for &i in grid.styles.hits(at).iter() {
            grid.styles[i as usize].1.apply(&mut style);
        }
        style
    }

    /// The ranges in the style by a layer, and what each is given.
    fn ranges(&self, grid: &Grid) -> Vec<(CellRange, Given)> {
        let name = Some(self.old.name);
        let layers = grid.styles.iter();
        let mut out = Vec::new();
        for (area, _) in layers.filter(|(_, p)| p.named_style == Some(name)) {
            for piece in pieces(grid, *area) {
                // The layers are the same all over a piece, and the style
                // is one of them: what lies under it does not matter for
                // the parts the style gives.
                let style = Self::layered(grid, piece.start, self.old.look);
                if style.named_style == name {
                    let format = grid.formats.last_at(piece.start).map(|(_, f)| f);
                    out.push((piece, (self.patch(&style), self.number(format))));
                }
            }
        }
        out
    }

    /// The cells in the style by the file, under layers or not, and what
    /// each is given.
    fn cells(&self, grid: &Grid) -> Vec<(CellRef, Given)> {
        let name = Some(self.old.name);
        let own = grid.cell_styles.iter();
        own.filter(|(_, own)| own.named_style == name)
            .filter_map(|(at, own)| {
                let style = Self::layered(grid, *at, *own);
                (style.named_style == name).then(|| {
                    let layer = grid.formats.last_at(*at).map(|(_, f)| f);
                    let format = layer
                        .or_else(|| grid.cell_formats.get(at))
                        .or_else(|| grid.line_formats.at(*at));
                    (*at, (self.patch(&style), self.number(format)))
                })
            })
            .collect()
    }

    fn run(&self, grid: &mut Grid) {
        // All worked out from the looks as they are, then given.
        let mut ranges = self.ranges(grid);
        let cells = self.cells(grid);
        let formats = &mut grid.line_formats;
        let cols = grid.col_styles.iter_mut().zip(std::iter::repeat(true));
        let rows = grid.row_styles.iter_mut().zip(std::iter::repeat(false));
        for ((line, style), is_col) in cols.chain(rows) {
            if style.named_style == Some(self.old.name) {
                self.patch(style).apply(style);
                let formats = if is_col {
                    &mut formats.cols
                } else {
                    &mut formats.rows
                };
                if let Some(format) = self.number(formats.get(line)) {
                    formats.insert(*line, format);
                }
            }
        }
        for (at, (patch, format)) in cells {
            let single = CellRange::single(at);
            if grid.styles.hits(at).is_empty() {
                if let Some(style) = grid.cell_styles.get_mut(&at) {
                    patch.apply(style);
                }
            } else {
                ranges.push((single, (patch, None)));
            }
            let Some(format) = format else {
                continue;
            };
            if grid.formats.last_at(at).is_some() {
                grid.formats.push((single, format));
            } else {
                grid.cell_formats.insert(at, format);
            }
        }
        for (range, (patch, format)) in ranges {
            grid.styles.push((range, patch));
            grid.formats.extend(format.map(|format| (range, format)));
        }
    }
}

/// `area` cut where layers begin and end, so that the same layers lie
/// over the whole of each piece.
fn pieces(grid: &Grid, area: CellRange) -> Vec<CellRange> {
    let mut rows = BTreeSet::from([area.start.row, area.end.row + 1]);
    let mut cols = BTreeSet::from([area.start.col, area.end.col + 1]);
    let styles = grid.styles.hits_in(area);
    let formats = grid.formats.hits_in(area);
    let styles = styles.iter().map(|i| grid.styles[*i as usize].0);
    let formats = formats.iter().map(|i| grid.formats[*i as usize].0);
    for range in styles.chain(formats) {
        let inside = |v: &u32, from: u32, to: u32| *v > from && *v <= to;
        let cuts = [range.start.row, range.end.row + 1];
        rows.extend(
            cuts.iter()
                .filter(|v| inside(v, area.start.row, area.end.row)),
        );
        let cuts = [range.start.col, range.end.col + 1];
        cols.extend(
            cuts.iter()
                .filter(|v| inside(v, area.start.col, area.end.col)),
        );
    }
    let spans = |cuts: &BTreeSet<u32>| -> Vec<(u32, u32)> {
        let ends = cuts.iter().skip(1).map(|end| end - 1);
        cuts.iter().copied().zip(ends).collect()
    };
    let cols = spans(&cols);
    let mut out = Vec::new();
    for (top, bottom) in spans(&rows) {
        for &(left, right) in &cols {
            let start = CellRef::new(top, left);
            out.push(CellRange::new(start, CellRef::new(bottom, right)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, HAlign};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn give(book: &mut Book, cells: &str, style: &NamedStyle) {
        let sheet = book.first_sheet();
        book.add_named_style(style);
        book.set_style(sheet, range(cells), style.patch());
        if style.parts.has(StylePart::Number) {
            book.set_format(sheet, range(cells), style.format.clone());
        }
    }

    fn code(book: &Book, cell: &str) -> Option<String> {
        let format = book.format_at(book.first_sheet(), at(cell));
        format.map(|f| f.code().to_owned())
    }

    fn filled(rgb: u32) -> StylePatch {
        StylePatch {
            fill: Some(Some(Color::rgb(rgb))),
            ..StylePatch::default()
        }
    }

    fn italic() -> StylePatch {
        StylePatch {
            italic: Some(true),
            ..StylePatch::default()
        }
    }

    fn mine() -> NamedStyle {
        let look = CellStyle {
            bold: true,
            fill: Some(Color::rgb(0xFFCC00)),
            ..CellStyle::default()
        };
        NamedStyle::new("Mine", look, NumberFormat::new("0.000"))
    }

    #[test]
    fn the_gallery_has_excels_styles_in_its_groups() {
        let mut book = Book::new();
        let all = book.all_named_styles();
        let of = |g: StyleGroup| all.iter().filter(|s| s.group() == g).count();
        assert_eq!(StyleGroup::ALL.map(of), [0, 3, 8, 6, 24, 5]);
        book.add_named_style(&mine());
        assert_eq!(book.all_named_styles()[0].name.name(), "Mine");
        // Good as Excel has it: a font and a fill, and nothing else.
        let good = book.named_style("good").unwrap();
        assert_eq!(good.look.font_color, Some(Color::rgb(0x006100)));
        assert_eq!(good.look.fill, Some(Color::rgb(0xC6EFCE)));
        let parts = StylePart::ALL.map(|p| good.parts.has(p));
        assert_eq!(parts, [false, false, true, false, true, false]);
    }

    /// Excel: Good over a cell formatted by hand changes its font and fill
    /// and keeps its alignment, borders, number format and protection.
    #[test]
    fn a_style_resets_the_parts_it_has_and_keeps_the_others() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let by_hand = StylePatch {
            italic: Some(true),
            font_size: Some(Some(FontSize::from_points(16.))),
            fill: Some(Some(Color::rgb(0xFFFF00))),
            h_align: Some(HAlign::Center),
            unlocked: Some(true),
            bottom: Some(Some(Border::thin())),
            ..StylePatch::default()
        };
        book.set_style(sheet, range("A1:A3"), by_hand);
        book.set_format(sheet, range("A1:A3"), NumberFormat::new("0.00"));
        let good = book.named_style("Good").unwrap();
        give(&mut book, "A1", &good);
        let style = book.style_at(sheet, at("A1"));
        assert_eq!((style.italic, style.font_size), (false, None));
        assert_eq!(style.fill, Some(Color::rgb(0xC6EFCE)));
        assert_eq!((style.h_align, style.unlocked), (HAlign::Center, true));
        assert!(style.borders.bottom.is_some());
        assert_eq!(code(&book, "A1").as_deref(), Some("0.00"));
        let percent = book.named_style("Percent").unwrap();
        give(&mut book, "A2", &percent);
        let style = book.style_at(sheet, at("A2"));
        assert!(style.italic && style.fill == Some(Color::rgb(0xFFFF00)));
        assert_eq!(code(&book, "A2").as_deref(), Some("0%"));
        // One with every part leaves nothing of the cell's own.
        give(&mut book, "A3", &mine());
        let whole = CellStyle {
            named_style: Some(StyleName::named("Mine")),
            ..mine().look
        };
        assert_eq!(book.style_at(sheet, at("A3")), whole);
    }

    /// Excel: B1 follows the whole change, B2 has an italic font of its
    /// own and follows but for the font, B3 a fill of its own.
    #[test]
    fn cells_follow_a_changed_style_part_by_part() {
        for from_file in [false, true] {
            let mut book = Book::new();
            let sheet = book.first_sheet();
            let cells = ["B1", "B2", "B3"].map(at);
            if from_file {
                book.add_named_style(&mine());
                for cell in cells {
                    let mut style = CellStyle::default();
                    mine().patch().apply(&mut style);
                    book.set_cell_style(sheet, cell, Some(style));
                    book.set_cell_format(sheet, cell, Some(mine().format));
                }
            } else {
                give(&mut book, "B1:B3", &mine());
            }
            book.set_style(sheet, range("B2"), italic());
            book.set_style(sheet, range("B3"), filled(0xFF00FF));
            let looks = |b: &Book| cells.map(|c| b.style_at(sheet, c));
            let before = looks(&book);
            let mut new = mine();
            new.look.font_size = Some(FontSize::from_points(14.));
            new.look.fill = Some(Color::rgb(0x00FF00));
            new.look.h_align = HAlign::Right;
            new.format = NumberFormat::new("0.0");
            let was = book.change_named_style(Some(&mine()), new.clone());
            let after = looks(&book);
            let [b1, b2, b3] = after;
            assert_eq!(b1.font_size, new.look.font_size);
            assert!(b2.bold && b2.italic && b2.font_size.is_none());
            assert_eq!((b1.fill, b2.fill), (new.look.fill, new.look.fill));
            assert_eq!(b3.fill, Some(Color::rgb(0xFF00FF)));
            assert!(after.iter().all(|s| s.h_align == HAlign::Right));
            assert_eq!(code(&book, "B2").as_deref(), Some("0.0"));
            assert_eq!(book.named_styles(), std::slice::from_ref(&new));
            let now = book.swap_named_styles(was);
            assert_eq!(looks(&book), before);
            assert_eq!(code(&book, "B2").as_deref(), Some("0.000"));
            assert_eq!(book.named_styles(), [mine()]);
            book.swap_named_styles(now);
            assert_eq!(looks(&book), after);
        }
    }

    /// Excel: what the cells have of a deleted style goes, and their own
    /// fill or font stays; the cells are in Normal.
    #[test]
    fn deleting_a_style_leaves_cells_what_is_their_own() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        give(&mut book, "C1:C3", &mine());
        book.set_style(sheet, range("C2"), filled(0xFFFF00));
        book.set_style(sheet, range("C3"), italic());
        book.delete_named_style(&mine());
        assert_eq!(book.style_at(sheet, at("C1")), CellStyle::default());
        let c2 = CellStyle {
            fill: Some(Color::rgb(0xFFFF00)),
            ..CellStyle::default()
        };
        assert_eq!(book.style_at(sheet, at("C2")), c2);
        let c3 = book.style_at(sheet, at("C3"));
        assert!(c3.bold && c3.italic && c3.fill.is_none() && c3.named_style.is_none());
        assert_eq!(code(&book, "C1"), None);
        // A built-in one goes from the gallery, and comes back on undo.
        let bad = book.named_style("Bad").unwrap();
        let was = book.delete_named_style(&bad);
        assert!(book.named_style("Bad").is_none());
        book.swap_named_styles(was);
        assert!(book.named_style("Bad").is_some());
    }
}
