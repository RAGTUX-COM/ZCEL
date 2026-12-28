//! The book's theme, and what a change of it does: every colour a theme
//! colour resolved to becomes that colour of the new theme, in cells,
//! styles, conditional formats, tables, sparklines and sheet tabs, and
//! the theme's fonts go where the old theme's were. What only equals a
//! theme colour or is called as a theme font is the cell's own, and stays.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::cell_styles::{NamedStyle, SheetLooks, looks_of};
use super::sparklines::Sparklines;
use super::table_styles::{TableLooks, TableStyleDef};
use super::{Book, Grid, SheetId};
use crate::shape::ShapeTheme;
use crate::theme::{Retheme, Theme, ThemeColors, ThemeFonts};
use crate::{
    Border, CellRef, CellStyle, Color, ConditionalRule, DefaultFont, Gradient, GradientFill,
    RichText, StylePatch,
};

/// A book's theme and everything a change of theme touched, as it was,
/// for [`Book::swap_theme`].
#[derive(Debug, Clone)]
pub struct ThemeSnapshot {
    theme: Theme,
    table_looks: TableLooks,
    chart_accents: [u32; 6],
    shape_theme: Arc<ShapeTheme>,
    default_font: DefaultFont,
    named_styles: Vec<NamedStyle>,
    sheets: Vec<SheetLooks>,
    rules: Vec<(SheetId, Vec<ConditionalRule>)>,
    sparklines: Vec<(SheetId, Sparklines)>,
    tabs: BTreeMap<SheetId, Option<Color>>,
    /// The cells of rich text a change of theme rewrote, with their runs.
    rich: Vec<(SheetId, CellRef, RichText)>,
}

impl Retheme<'_> {
    fn option(&self, color: &mut Option<Color>) {
        *color = color.map(|c| self.color(c));
    }

    fn border(&self, border: &mut Option<Border>) {
        if let Some(border) = border {
            self.option(&mut border.color);
        }
    }

    fn gradient(&self, fill: GradientFill) -> GradientFill {
        let gradient = fill.gradient();
        let stops = gradient.stops.iter().map(|(at, c)| (*at, self.color(*c)));
        GradientFill::of(&Gradient {
            kind: gradient.kind,
            stops: stops.collect(),
        })
    }

    /// A cell's style in the new theme.
    pub(super) fn style(&self, style: &mut CellStyle) {
        style.font_family = style.font_family.map(|f| self.family(f));
        style.map_colors(&mut |c| self.color(c));
        style.gradient = style.gradient.map(|g| self.gradient(g));
    }

    /// A change of style in the new theme.
    pub(super) fn patch(&self, patch: &mut StylePatch) {
        if let Some(Some(family)) = &mut patch.font_family {
            *family = self.family(*family);
        }
        patch.map_colors(&mut |c| self.color(c));
        if let Some(Some(gradient)) = &mut patch.gradient {
            *gradient = self.gradient(*gradient);
        }
    }

    /// Rich text in the new theme, when a run of it names the theme: its
    /// runs' fonts and colours.
    fn rich(&self, rich: &RichText) -> Option<RichText> {
        let mut moved = rich.clone();
        for font in moved.runs.iter_mut().filter_map(|r| r.font.as_mut()) {
            font.family = font.family.map(|f| self.family(f));
            font.color = font.color.map(|c| self.color(c));
        }
        (moved != *rich).then_some(moved)
    }

    /// A conditional format in the new theme: its format, and the
    /// colours of its scale or its bars.
    fn rule(&self, rule: &mut ConditionalRule) {
        self.patch(&mut rule.format);
        // The file's text names the theme, and is still the rule's format.
        if let Some(kept) = &mut rule.kept {
            self.patch(&mut kept.format);
        }
        rule.rule.map_colors(&mut |c| self.color(c));
    }
}

/// Gives a table style the colours of the new theme. What was read moves
/// with it: the file's text names the theme, and is still the element's
/// format.
pub(super) fn retheme_table_style(style: &mut TableStyleDef, change: &Retheme<'_>) {
    let own = style.elements.iter_mut().map(|(_, _, f)| f);
    let read = style.kept.formats.iter_mut().map(|(_, f, _)| f);
    for format in own.chain(read) {
        change.patch(&mut format.patch);
        change.border(&mut format.vertical);
        change.border(&mut format.horizontal);
    }
}

/// Gives a sheet's cells, rows, columns and conditional formats the look they
/// have in the new theme.
fn retheme_looks(grid: &mut Grid, change: &Retheme<'_>) {
    let mut styles = grid.styles.as_slice().to_vec();
    for (_, patch) in &mut styles {
        change.patch(patch);
    }
    grid.styles = styles.into();
    for style in grid.cell_styles.values_mut() {
        change.style(style);
    }
    let lines = grid.col_styles.values_mut();
    for style in lines.chain(grid.row_styles.values_mut()) {
        change.style(style);
    }
    let mut rules = grid.conditional.as_slice().to_vec();
    for rule in &mut rules {
        change.rule(rule);
    }
    grid.conditional = rules.into();
}

/// Gives all of a sheet from a book in another theme the look it has in the
/// new one.
pub(super) fn retheme_grid(grid: &mut Grid, change: &Retheme<'_>) {
    retheme_looks(grid, change);
    grid.sparklines = grid.sparklines.rethemed(change);
    let rich: Vec<(CellRef, RichText)> = (grid.cells.iter())
        .filter_map(|(at, cell)| Some((at, change.rich(cell.rich()?)?)))
        .collect();
    for (at, rich) in rich {
        if let Some(cell) = grid.cells.get_mut(&at)
            && let super::Content::Rich(held) = &mut cell.content
        {
            held.text = rich;
        }
    }
}

impl Book {
    /// The theme's lights and darks for a chart ([`crate::chart::Chart::grounds`]).
    pub fn chart_grounds(&self) -> [u32; 4] {
        std::array::from_fn(|i| self.theme.colors.colors[i])
    }

    /// The book's theme.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Sets the theme as a file has it: nothing is restyled, the file's
    /// cells being in its theme already.
    pub fn set_theme(&mut self, theme: Theme) {
        self.table_looks.theme = theme.colors.colors.to_vec();
        self.chart_accents = accents(&theme.colors);
        self.theme = theme;
    }

    /// Changes the theme to `theme`, restyling everything that names the
    /// theme's colours or is in its fonts. Returns the book's looks as
    /// they were, to change them back.
    pub fn apply_theme(&mut self, theme: Theme) -> ThemeSnapshot {
        let was = self.theme_snapshot();
        let from = self.theme.clone();
        let change = Retheme {
            from: &from,
            to: &theme,
        };
        self.table_looks.theme = theme.colors.colors.to_vec();
        for style in &mut self.table_looks.custom {
            retheme_table_style(style, &change);
        }
        self.chart_accents = accents(&theme.colors);
        self.default_font.family = change.family(self.default_font.family);
        for style in &mut self.named_styles {
            change.style(&mut style.look);
        }
        for sheet in self.sheet_ids() {
            let tab = self.tab_color(sheet).map(|c| change.color(c));
            self.set_tab_color(sheet, tab);
            let groups = self.sparklines(sheet).map(|s| s.rethemed(&change));
            let Some(grid) = self.grid_mut(sheet) else {
                continue;
            };
            retheme_looks(grid, &change);
            if let Some(groups) = groups {
                grid.sparklines = groups;
            }
        }
        let mut was = was;
        for sheet in self.sheet_ids() {
            for (at, moved) in self.rethemed_rich(sheet, &change) {
                let old = self.rich_text(sheet, at).cloned();
                was.rich.extend(old.map(|old| (sheet, at, old)));
                self.load_rich(sheet, at, &moved);
            }
        }
        self.theme = theme;
        self.shapes_take_theme();
        self.appearance_changed();
        was
    }

    /// The cells of `sheet` whose rich text names the theme, with their
    /// runs as `change` makes them.
    fn rethemed_rich(&self, sheet: SheetId, change: &Retheme<'_>) -> Vec<(CellRef, RichText)> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let all = crate::CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(crate::MAX_ROWS - 1, crate::MAX_COLS - 1),
        );
        let cells = grid.cells.range(all);
        cells
            .filter_map(|(at, cell)| Some((at, change.rich(cell.rich()?)?)))
            .collect()
    }

    /// Gives shapes the theme's fonts, and its lines and fills where they
    /// are known; its colours they look up.
    fn shapes_take_theme(&mut self) {
        let shapes = Arc::make_mut(&mut self.shape_theme);
        shapes.major.clone_from(&self.theme.fonts.major);
        shapes.minor.clone_from(&self.theme.fonts.minor);
        if let Some(looks) = &self.theme.effects.looks {
            shapes.take((**looks).clone());
        }
    }

    /// Changes the theme's colours to `colors`, the rest of it staying.
    pub fn apply_theme_colors(&mut self, colors: ThemeColors) -> ThemeSnapshot {
        let theme = Theme {
            colors,
            ..self.theme.clone()
        };
        self.apply_theme(theme)
    }

    /// Changes the theme's fonts to `fonts`, the rest of it staying.
    pub fn apply_theme_fonts(&mut self, fonts: ThemeFonts) -> ThemeSnapshot {
        let theme = Theme {
            fonts,
            ..self.theme.clone()
        };
        self.apply_theme(theme)
    }

    fn theme_snapshot(&self) -> ThemeSnapshot {
        let sheets = self.sheet_ids();
        let grids = sheets.iter().filter_map(|s| Some((*s, self.grid(*s)?)));
        ThemeSnapshot {
            theme: self.theme.clone(),
            table_looks: (*self.table_looks).clone(),
            chart_accents: self.chart_accents,
            shape_theme: self.shape_theme.clone(),
            default_font: self.default_font,
            named_styles: self.named_styles.clone(),
            sheets: grids.clone().map(|(s, grid)| looks_of(s, grid)).collect(),
            rules: grids
                .clone()
                .map(|(s, grid)| (s, grid.conditional.as_slice().to_vec()))
                .collect(),
            sparklines: grids
                .map(|(s, grid)| (s, grid.sparklines.clone()))
                .collect(),
            tabs: sheets.iter().map(|s| (*s, self.tab_color(*s))).collect(),
            rich: Vec::new(),
        }
    }

    /// Gives the book back the theme and looks of `snapshot`; returns
    /// those it has now, to change them back.
    pub fn swap_theme(&mut self, snapshot: ThemeSnapshot) -> ThemeSnapshot {
        let mut now = self.theme_snapshot();
        for (sheet, at, rich) in snapshot.rich {
            let held = self.rich_text(sheet, at).cloned();
            now.rich.extend(held.map(|held| (sheet, at, held)));
            self.load_rich(sheet, at, &rich);
        }
        self.theme = snapshot.theme;
        *self.table_looks = snapshot.table_looks;
        self.chart_accents = snapshot.chart_accents;
        self.shape_theme = snapshot.shape_theme;
        self.default_font = snapshot.default_font;
        self.named_styles = snapshot.named_styles;
        for was in snapshot.sheets {
            if let Some(grid) = self.grid_mut(was.sheet) {
                was.put_styles(grid);
            }
        }
        for (sheet, rules) in snapshot.rules {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.conditional = rules.into();
            }
        }
        for (sheet, sparklines) in snapshot.sparklines {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.sparklines = sparklines;
            }
        }
        for (sheet, tab) in snapshot.tabs {
            self.set_tab_color(sheet, tab);
        }
        self.appearance_changed();
        now
    }
}

/// The six accents of `colors`, which charts colour their series with.
fn accents(colors: &ThemeColors) -> [u32; 6] {
    let mut accents = [0; 6];
    accents.copy_from_slice(&colors.colors[4..10]);
    accents
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{Fill, LineLook};
    use crate::theme::{COLOR_SETS, EffectLooks, FONT_SETS, THEMES};
    use crate::{CellRange, CellRef, FontFamily, Rule, ScalePoint, ThemeFont, Threshold};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn one(s: &str) -> CellRange {
        CellRange::single(at(s))
    }

    fn facet() -> Theme {
        THEMES.iter().find(|t| t.label == "Facet").unwrap().into()
    }

    #[test]
    fn shapes_take_the_new_themes_fonts() {
        let (mut book, _) = themed();
        let before = book.shape_theme().clone();
        let was = book.apply_theme(facet());
        let fonts = facet().fonts;
        assert_eq!(book.shape_theme().major, fonts.major);
        assert_eq!(book.shape_theme().minor, fonts.minor);
        book.swap_theme(was);
        assert_eq!(*book.shape_theme(), before);
        assert_ne!(before.minor, fonts.minor);
    }

    #[test]
    fn shapes_take_the_new_themes_effects() {
        let mut book = Book::new();
        let before = book.shape_theme().clone();
        let thick = LineLook {
            width: Some(99_999.),
            ..LineLook::default()
        };
        let mut theme = facet();
        theme.effects.looks = Some(Arc::new(EffectLooks {
            lines: vec![thick.clone()],
            fills: vec![Fill::None],
            backgrounds: Vec::new(),
        }));
        let was = book.apply_theme(theme);
        assert_eq!(book.shape_theme().lines, [thick]);
        assert_eq!(book.shape_theme().fills, [Fill::None]);
        book.swap_theme(was);
        assert_eq!(*book.shape_theme(), before);
    }

    /// A book with cells, a rule and a tab in theme colours and fonts.
    fn themed() -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let accent = Color::themed(4, 0., 0x4472C4);
        let fill = StylePatch {
            fill: Some(Some(accent)),
            font_color: Some(Some(Color::rgb(0xFF0000))),
            font_family: Some(Some(FontFamily::themed(ThemeFont::Major, "Calibri Light"))),
            ..StylePatch::default()
        };
        book.set_style(sheet, one("A1"), fill);
        // The heading font by its name, and a colour that an accent is.
        let by_hand = StylePatch {
            fill: Some(Some(Color::rgb(0x4472C4))),
            font_family: Some(Some(FontFamily::named("Calibri Light"))),
            ..StylePatch::default()
        };
        book.set_style(sheet, one("A3"), by_hand);
        let own = StylePatch {
            font_family: Some(Some(FontFamily::named("Georgia"))),
            left: Some(Some(Border {
                color: Some(Color::themed(
                    5,
                    -0.25,
                    crate::style::tint_rgb(0xED7D31, -0.25),
                )),
                ..Border::thin()
            })),
            ..StylePatch::default()
        };
        book.set_style(sheet, one("A2"), own);
        let scale = Rule::ColorScale(vec![
            ScalePoint {
                threshold: Threshold::min(),
                color: Color::themed(9, 0., 0x70AD47),
            },
            ScalePoint {
                threshold: Threshold::max(),
                color: Color::rgb(0x123456),
            },
        ]);
        book.add_conditional_rule(
            sheet,
            ConditionalRule::new(vec![one("B1")], scale, StylePatch::default()),
        )
        .unwrap();
        book.set_tab_color(sheet, Some(Color::themed(6, 0., 0xA5A5A5)));
        (book, sheet)
    }

    #[test]
    fn a_new_book_is_in_the_office_2013_theme() {
        let book = Book::new();
        assert_eq!(*book.theme(), Theme::office_2013());
        assert_eq!(book.theme_colors(), crate::OFFICE_THEME);
        assert_eq!(book.chart_accents(), crate::chart::OFFICE_ACCENTS);
    }

    #[test]
    fn a_theme_restyles_what_names_it_and_leaves_the_rest() {
        let (mut book, sheet) = themed();
        let before = book.clone();
        let was = book.apply_theme(facet());
        assert_eq!(*book.theme(), facet());
        let a1 = book.style_at(sheet, at("A1"));
        assert_eq!(a1.fill, Some(Color::themed(4, 0., 0x90C226)));
        assert_eq!(a1.font_color, Some(Color::rgb(0xFF0000)));
        // The heading font of the one theme is the other's.
        assert_eq!(a1.font_family.unwrap().name(), "Trebuchet MS");
        assert_eq!(a1.font_family.unwrap().theme(), Some(ThemeFont::Major));
        let a2 = book.style_at(sheet, at("A2"));
        assert_eq!(a2.font_family.unwrap().name(), "Georgia");
        // What only looked like the theme's is the cell's own, and stays.
        let a3 = book.style_at(sheet, at("A3"));
        assert_eq!(a3, before.style_at(sheet, at("A3")));
        assert_eq!(a3.fill, Some(Color::rgb(0x4472C4)));
        assert_eq!(a3.font_family.unwrap().name(), "Calibri Light");
        let left = a2.borders.left.unwrap().color.unwrap();
        assert_eq!(left.to_rgb(), crate::style::tint_rgb(0x54A021, -0.25));
        assert_eq!(left.theme(), Some((5, -0.25)));
        // The Normal style is in the body font.
        assert_eq!(book.default_font().family.name(), "Trebuchet MS");
        let Rule::ColorScale(points) = &book.conditional_rules(sheet)[0].rule else {
            panic!("a scale")
        };
        assert_eq!(points[0].color.to_rgb(), 0x918655);
        assert_eq!(points[1].color, Color::rgb(0x123456));
        assert_eq!(book.tab_color(sheet).unwrap().to_rgb(), 0xE6B91E);
        assert_eq!(book.theme_colors()[4], 0x90C226);
        assert_eq!(book.chart_accents()[0], 0x90C226);
        // Tables and cell styles are in the theme's colours.
        let accent1 = book.named_style("Accent1").unwrap();
        assert_eq!(accent1.look.fill.unwrap().to_rgb(), 0x90C226);

        // Undone, and done again.
        let again = book.swap_theme(was);
        assert_eq!(*book.theme(), Theme::office_2013());
        for cell in ["A1", "A2"] {
            assert_eq!(
                book.style_at(sheet, at(cell)),
                before.style_at(sheet, at(cell))
            );
        }
        assert_eq!(
            book.conditional_rules(sheet),
            before.conditional_rules(sheet)
        );
        assert_eq!(book.tab_color(sheet), before.tab_color(sheet));
        assert_eq!(book.default_font(), before.default_font());
        assert_eq!(book.theme_colors(), before.theme_colors());
        book.swap_theme(again);
        assert_eq!(*book.theme(), facet());
        assert_eq!(
            book.style_at(sheet, at("A1")).fill.unwrap().to_rgb(),
            0x90C226
        );
    }

    #[test]
    fn colours_and_fonts_change_apart() {
        let (mut book, sheet) = themed();
        let blue = COLOR_SETS.iter().find(|s| s.label == "Blue").unwrap();
        book.apply_theme_colors(blue.into());
        assert_eq!(book.theme().colors.name, "Blue");
        assert_eq!(book.theme().fonts, Theme::office_2013().fonts);
        assert_eq!(book.theme().name, "Office 2013 - 2022 Theme");
        let a1 = book.style_at(sheet, at("A1"));
        assert_eq!(a1.fill.unwrap().to_rgb(), 0x0F6FC6);
        assert_eq!(a1.font_family.unwrap().name(), "Calibri Light");
        let arial = FONT_SETS.iter().find(|s| s.label == "Arial").unwrap();
        book.apply_theme_fonts(arial.into());
        assert_eq!(book.theme().colors.name, "Blue");
        let a1 = book.style_at(sheet, at("A1"));
        assert_eq!(a1.font_family.unwrap().name(), "Arial");
        assert_eq!(a1.fill.unwrap().to_rgb(), 0x0F6FC6);
        assert_eq!(book.default_font().family.name(), "Arial");
    }

    #[test]
    fn a_theme_moves_the_runs_of_rich_text_that_name_it() {
        use crate::{RichText, RunFont, TextRun};
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let run = |text: &str, family, color| TextRun {
            text: text.to_owned(),
            font: Some(RunFont {
                family: Some(family),
                color,
                ..RunFont::default()
            }),
        };
        let rich = RichText {
            runs: vec![
                run(
                    "body ",
                    FontFamily::themed(ThemeFont::Minor, "Calibri"),
                    Some(Color::themed(4, 0., 0x4472C4)),
                ),
                run(
                    "head ",
                    FontFamily::themed(ThemeFont::Major, "Calibri Light"),
                    None,
                ),
                run(
                    "own",
                    FontFamily::named("Calibri"),
                    Some(Color::rgb(0x4472C4)),
                ),
            ],
            phonetic: String::new(),
        };
        book.load_rich(sheet, at("A1"), &rich);
        // Runs that name nothing of the theme are not rewritten.
        let plain = RichText {
            runs: vec![
                run("a", FontFamily::named("Georgia"), None),
                run("b", FontFamily::named("Arial"), None),
            ],
            phonetic: String::new(),
        };
        book.load_rich(sheet, at("A2"), &plain);

        let was = book.apply_theme(facet());
        assert_eq!(was.rich.len(), 1);
        let moved = book.rich_text(sheet, at("A1")).unwrap();
        let fonts: Vec<_> = moved.runs.iter().map(|r| r.font.clone().unwrap()).collect();
        let family = |i: usize| fonts[i].family.unwrap();
        assert_eq!(
            (family(0).name(), family(0).theme()),
            ("Trebuchet MS", Some(ThemeFont::Minor))
        );
        assert_eq!(fonts[0].color, Some(Color::themed(4, 0., 0x90C226)));
        assert_eq!(
            (family(1).name(), family(1).theme()),
            ("Trebuchet MS", Some(ThemeFont::Major))
        );
        assert_eq!(fonts[2], rich.runs[2].font.clone().unwrap());
        assert_eq!(moved.text(), "body head own");
        assert_eq!(book.rich_text(sheet, at("A2")), Some(&plain));

        let again = book.swap_theme(was);
        assert_eq!(book.rich_text(sheet, at("A1")), Some(&rich));
        book.swap_theme(again);
        let family = book.rich_text(sheet, at("A1")).unwrap().runs[0]
            .font
            .as_ref()
            .and_then(|f| f.family);
        assert_eq!(family.unwrap().name(), "Trebuchet MS");
    }
}
