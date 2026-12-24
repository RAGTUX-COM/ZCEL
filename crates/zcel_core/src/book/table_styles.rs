//! How tables look: Excel's built-in table styles, the styles a file
//! defines itself, and what a table's style does to each of its cells.
//!
//! A table style is a list of elements (the whole table, row and column
//! stripes, the first and last columns, the header and totals rows and
//! their corner cells), each with a differential format. A cell takes the
//! formats of the elements it falls in, later ones in Excel's order of
//! precedence over earlier ones. A format's outer borders go on the edges
//! of the element's region and its `vertical` and `horizontal` borders on
//! the lines inside it.

use std::collections::HashMap;
use std::sync::Arc;

use super::Book;
use super::table_presets::{PIVOT_PRESETS, PRESETS};
use super::tables::Table;
use crate::{Border, BorderStyle, CellRef, CellStyle, Color, SheetId, StylePatch};

/// The parts of a table a style element formats, lowest precedence first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableElement {
    WholeTable,
    FirstColumnStripe,
    SecondColumnStripe,
    FirstRowStripe,
    SecondRowStripe,
    LastColumn,
    FirstColumn,
    HeaderRow,
    TotalRow,
    FirstHeaderCell,
    LastHeaderCell,
    FirstTotalCell,
    LastTotalCell,
    // The parts only a pivot table has (see `pivot_styles.rs` for the
    // order those take precedence in).
    PageFieldLabels,
    PageFieldValues,
    FirstColumnSubheading,
    SecondColumnSubheading,
    ThirdColumnSubheading,
    FirstRowSubheading,
    SecondRowSubheading,
    ThirdRowSubheading,
    FirstSubtotalColumn,
    SecondSubtotalColumn,
    ThirdSubtotalColumn,
    FirstSubtotalRow,
    SecondSubtotalRow,
    ThirdSubtotalRow,
    BlankRow,
}

impl TableElement {
    const NAMES: [(Self, &'static str); 28] = [
        (Self::WholeTable, "wholeTable"),
        (Self::FirstColumnStripe, "firstColumnStripe"),
        (Self::SecondColumnStripe, "secondColumnStripe"),
        (Self::FirstRowStripe, "firstRowStripe"),
        (Self::SecondRowStripe, "secondRowStripe"),
        (Self::LastColumn, "lastColumn"),
        (Self::FirstColumn, "firstColumn"),
        (Self::HeaderRow, "headerRow"),
        (Self::TotalRow, "totalRow"),
        (Self::FirstHeaderCell, "firstHeaderCell"),
        (Self::LastHeaderCell, "lastHeaderCell"),
        (Self::FirstTotalCell, "firstTotalCell"),
        (Self::LastTotalCell, "lastTotalCell"),
        (Self::PageFieldLabels, "pageFieldLabels"),
        (Self::PageFieldValues, "pageFieldValues"),
        (Self::FirstColumnSubheading, "firstColumnSubheading"),
        (Self::SecondColumnSubheading, "secondColumnSubheading"),
        (Self::ThirdColumnSubheading, "thirdColumnSubheading"),
        (Self::FirstRowSubheading, "firstRowSubheading"),
        (Self::SecondRowSubheading, "secondRowSubheading"),
        (Self::ThirdRowSubheading, "thirdRowSubheading"),
        (Self::FirstSubtotalColumn, "firstSubtotalColumn"),
        (Self::SecondSubtotalColumn, "secondSubtotalColumn"),
        (Self::ThirdSubtotalColumn, "thirdSubtotalColumn"),
        (Self::FirstSubtotalRow, "firstSubtotalRow"),
        (Self::SecondSubtotalRow, "secondSubtotalRow"),
        (Self::ThirdSubtotalRow, "thirdSubtotalRow"),
        (Self::BlankRow, "blankRow"),
    ];

    /// The element a file's `tableStyleElement type` names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(_, n)| *n == name)
            .map(|(e, _)| *e)
    }

    pub fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(e, _)| *e == self)
            .map_or("wholeTable", |(_, n)| n)
    }

    /// The elements a table's style has, in the order Excel's New Table
    /// Style lists them.
    pub const OF_TABLES: [Self; 13] = [
        Self::WholeTable,
        Self::FirstColumnStripe,
        Self::SecondColumnStripe,
        Self::FirstRowStripe,
        Self::SecondRowStripe,
        Self::LastColumn,
        Self::FirstColumn,
        Self::HeaderRow,
        Self::TotalRow,
        Self::FirstHeaderCell,
        Self::LastHeaderCell,
        Self::FirstTotalCell,
        Self::LastTotalCell,
    ];

    /// The elements a PivotTable's style has, in the order Excel's New
    /// PivotTable Style lists them, from memory.
    pub const OF_PIVOTS: [Self; 25] = [
        Self::WholeTable,
        Self::PageFieldLabels,
        Self::PageFieldValues,
        Self::FirstColumnStripe,
        Self::SecondColumnStripe,
        Self::FirstRowStripe,
        Self::SecondRowStripe,
        Self::FirstColumn,
        Self::HeaderRow,
        Self::FirstHeaderCell,
        Self::FirstSubtotalColumn,
        Self::SecondSubtotalColumn,
        Self::ThirdSubtotalColumn,
        Self::FirstSubtotalRow,
        Self::SecondSubtotalRow,
        Self::ThirdSubtotalRow,
        Self::BlankRow,
        Self::FirstColumnSubheading,
        Self::SecondColumnSubheading,
        Self::ThirdColumnSubheading,
        Self::FirstRowSubheading,
        Self::SecondRowSubheading,
        Self::ThirdRowSubheading,
        Self::LastColumn,
        Self::TotalRow,
    ];

    /// The element's name in the New PivotTable Style dialog.
    pub fn pivot_label(self) -> &'static str {
        match self {
            Self::LastColumn => "Grand Total Column",
            Self::TotalRow => "Grand Total Row",
            _ => self.label(),
        }
    }

    /// The element's name in the New Table Style dialog; those only a
    /// PivotTable has are named as its dialog names them, from memory.
    pub fn label(self) -> &'static str {
        match self {
            Self::WholeTable => "Whole Table",
            Self::FirstColumnStripe => "First Column Stripe",
            Self::SecondColumnStripe => "Second Column Stripe",
            Self::FirstRowStripe => "First Row Stripe",
            Self::SecondRowStripe => "Second Row Stripe",
            Self::LastColumn => "Last Column",
            Self::FirstColumn => "First Column",
            Self::HeaderRow => "Header Row",
            Self::TotalRow => "Total Row",
            Self::FirstHeaderCell => "First Header Cell",
            Self::LastHeaderCell => "Last Header Cell",
            Self::FirstTotalCell => "First Total Cell",
            Self::LastTotalCell => "Last Total Cell",
            Self::PageFieldLabels => "Report Filter Labels",
            Self::PageFieldValues => "Report Filter Values",
            Self::FirstColumnSubheading => "Column Subheading 1",
            Self::SecondColumnSubheading => "Column Subheading 2",
            Self::ThirdColumnSubheading => "Column Subheading 3",
            Self::FirstRowSubheading => "Row Subheading 1",
            Self::SecondRowSubheading => "Row Subheading 2",
            Self::ThirdRowSubheading => "Row Subheading 3",
            Self::FirstSubtotalColumn => "Subtotal Column 1",
            Self::SecondSubtotalColumn => "Subtotal Column 2",
            Self::ThirdSubtotalColumn => "Subtotal Column 3",
            Self::FirstSubtotalRow => "Subtotal Row 1",
            Self::SecondSubtotalRow => "Subtotal Row 2",
            Self::ThirdSubtotalRow => "Subtotal Row 3",
            Self::BlankRow => "Blank Row",
        }
    }

    /// Whether the element is a stripe, which has a size.
    pub fn is_stripe(self) -> bool {
        matches!(
            self,
            Self::FirstColumnStripe
                | Self::SecondColumnStripe
                | Self::FirstRowStripe
                | Self::SecondRowStripe
        )
    }

    /// Where Excel writes the element among a style's: the whole table,
    /// the header and total rows, the first and last columns, the
    /// stripes, the corner cells, then what only a PivotTable has.
    pub fn file_order(self) -> usize {
        const ORDER: [TableElement; 28] = [
            TableElement::WholeTable,
            TableElement::HeaderRow,
            TableElement::TotalRow,
            TableElement::FirstColumn,
            TableElement::LastColumn,
            TableElement::FirstRowStripe,
            TableElement::SecondRowStripe,
            TableElement::FirstColumnStripe,
            TableElement::SecondColumnStripe,
            TableElement::FirstHeaderCell,
            TableElement::LastHeaderCell,
            TableElement::FirstTotalCell,
            TableElement::LastTotalCell,
            TableElement::FirstSubtotalColumn,
            TableElement::SecondSubtotalColumn,
            TableElement::ThirdSubtotalColumn,
            TableElement::FirstSubtotalRow,
            TableElement::SecondSubtotalRow,
            TableElement::ThirdSubtotalRow,
            TableElement::BlankRow,
            TableElement::FirstColumnSubheading,
            TableElement::SecondColumnSubheading,
            TableElement::ThirdColumnSubheading,
            TableElement::FirstRowSubheading,
            TableElement::SecondRowSubheading,
            TableElement::ThirdRowSubheading,
            TableElement::PageFieldLabels,
            TableElement::PageFieldValues,
        ];
        ORDER.iter().position(|e| *e == self).unwrap_or(ORDER.len())
    }
}

/// What one element of a table style does: font and fill (in `patch`),
/// borders on the edges of its region (the patch's sides) and on the
/// lines between its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TableFormat {
    pub patch: StylePatch,
    pub vertical: Option<Border>,
    pub horizontal: Option<Border>,
}

/// A table style: its name and elements, in the order the file listed
/// them. `size` is how many rows or columns a stripe takes.
#[derive(Debug, Clone, PartialEq)]
pub struct TableStyleDef {
    pub name: String,
    pub elements: Vec<(TableElement, u32, TableFormat)>,
    /// Whether the style is offered for tables (a file's `table`).
    pub for_tables: bool,
    /// Whether the style is offered for PivotTables (a file's `pivot`).
    pub for_pivots: bool,
    /// What the file said of the style that the model does not hold.
    pub kept: TableStyleKept,
}

/// What a file said of a table style beyond what the model holds, kept
/// so that a save gives it back: an element's format may have a pattern
/// or gradient fill, a number format or anything else a differential
/// format can, and stays as the file had it until that element's format
/// is changed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableStyleKept {
    /// The attributes of the style the model has no place for (Excel's
    /// `xr9:uid`): name and value as written, and the namespace the
    /// name's prefix stood for.
    pub attributes: Vec<(String, String, String)>,
    /// For an element, the format the model read from the file and the
    /// file's text of it.
    pub formats: Vec<(TableElement, TableFormat, Arc<str>)>,
}

impl Default for TableStyleDef {
    /// A style with no element, for tables and PivotTables both, as a
    /// file's `tableStyle` that says neither is.
    fn default() -> Self {
        Self {
            name: String::new(),
            elements: Vec::new(),
            for_tables: true,
            for_pivots: true,
            kept: TableStyleKept::default(),
        }
    }
}

impl TableStyleDef {
    /// The file's text of `element`'s format, while the format is the
    /// one read from it: what a save writes in place of the model's.
    pub fn kept_format(&self, element: TableElement) -> Option<&str> {
        let (_, now) = self.element(element)?;
        let kept = self.kept.formats.iter().find(|(e, _, _)| *e == element)?;
        (kept.1 == now).then_some(&*kept.2)
    }

    /// A copy of the style called `name`: its elements as they are, the
    /// file's text of them too, and nothing that marked the style itself
    /// (Excel's identifier of it).
    #[must_use]
    pub fn copy_named(&self, name: String) -> Self {
        let mut copy = Self {
            name,
            ..self.clone()
        };
        copy.kept.attributes.clear();
        copy
    }

    /// The format and stripe size of `element`, if the style has it.
    pub fn element(&self, element: TableElement) -> Option<(u32, TableFormat)> {
        let found = self.elements.iter().find(|(e, _, _)| *e == element);
        found.map(|(_, size, format)| (*size, *format))
    }

    /// Gives `element` the format, or with `None` takes it out of the
    /// style. A stripe keeps its size.
    pub fn set_element(&mut self, element: TableElement, format: Option<TableFormat>) {
        let at = self.elements.iter().position(|(e, _, _)| *e == element);
        match (at, format) {
            (Some(at), Some(format)) => self.elements[at].2 = format,
            (Some(at), None) => {
                self.elements.remove(at);
            }
            (None, Some(format)) => self.elements.push((element, 1, format)),
            (None, None) => {}
        }
    }

    /// The elements in the order Excel writes and lists them.
    pub fn in_order(&self) -> Vec<(TableElement, u32, TableFormat)> {
        let mut elements = self.elements.clone();
        elements.sort_by_key(|(e, _, _)| e.file_order());
        elements
    }
}

/// What the book needs to draw tables: the theme's colours, which the
/// built-in styles are made of, and the styles the file defines.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableLooks {
    /// Light 1, dark 1, light 2, dark 2, six accents, two hyperlink
    /// colours, as files number them; the Office theme when empty.
    pub theme: Vec<u32>,
    /// The file's own table and PivotTable styles.
    pub custom: Vec<TableStyleDef>,
    /// The style a new table is given, where it is not Excel's
    /// ([`DEFAULT_TABLE_STYLE`]).
    pub default_table: Option<String>,
    /// The style a new PivotTable is given, where it is not Excel's
    /// ([`DEFAULT_PIVOT_STYLE`]).
    pub default_pivot: Option<String>,
}

/// The style Excel gives a new table in a workbook that names no other.
pub const DEFAULT_TABLE_STYLE: &str = "TableStyleMedium2";
/// The style Excel gives a new PivotTable in a workbook that names no
/// other.
pub const DEFAULT_PIVOT_STYLE: &str = "PivotStyleLight16";

/// The Office theme's colours, in the order files number them.
pub const OFFICE_THEME: [u32; 12] = [
    0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5,
    0x70AD47, 0x0563C1, 0x954F72,
];

/// Every style by its name in lower case, resolved against the theme.
pub(super) type ResolvedStyles = HashMap<String, Arc<TableStyleDef>>;

// ---- Built-in styles, as generated ----------------------------------------

/// A theme colour and tint.
pub(super) type Themed = (u8, f64);

pub(super) type Line = BorderStyle;

/// A differential format of a built-in style, in theme colours. Borders
/// are left, right, top, bottom, vertical and horizontal.
pub(super) struct Dxf {
    pub bold: bool,
    pub font: Option<Themed>,
    pub fill: Option<Themed>,
    pub borders: [Option<(Line, Themed)>; 6],
}

pub(super) struct Preset {
    pub name: &'static str,
    pub elements: &'static [(TableElement, u32, Dxf)],
}

/// The names of the built-in table styles, Light 1 to Dark 11.
pub fn builtin_table_styles() -> impl Iterator<Item = &'static str> {
    PRESETS.iter().map(|p| p.name)
}

/// The names of the built-in PivotTable styles.
pub fn builtin_pivot_styles() -> impl Iterator<Item = &'static str> {
    PIVOT_PRESETS.iter().map(|p| p.name)
}

fn resolve_preset(preset: &Preset, theme: &[u32], pivot: bool) -> TableStyleDef {
    let color = |(index, tint): Themed| {
        let rgb = theme
            .get(usize::from(index))
            .copied()
            .unwrap_or(OFFICE_THEME[usize::from(index) % OFFICE_THEME.len()]);
        Color::themed(index, tint, crate::style::tint_rgb(rgb, tint))
    };
    let border = |b: Option<(Line, Themed)>| {
        b.map(|(style, c)| Border {
            style,
            color: Some(color(c)),
        })
    };
    let elements = preset
        .elements
        .iter()
        .map(|(kind, size, dxf)| {
            let mut patch = StylePatch {
                font_color: dxf.font.map(|c| Some(color(c))),
                fill: dxf.fill.map(|c| Some(color(c))),
                ..StylePatch::default()
            };
            if dxf.bold {
                patch.bold = Some(true);
            }
            let [left, right, top, bottom, vertical, horizontal] = dxf.borders;
            patch.left = left.map(|_| border(left));
            patch.right = right.map(|_| border(right));
            patch.top = top.map(|_| border(top));
            patch.bottom = bottom.map(|_| border(bottom));
            let format = TableFormat {
                patch,
                vertical: border(vertical),
                horizontal: border(horizontal),
            };
            (*kind, *size, format)
        })
        .collect();
    TableStyleDef {
        name: preset.name.to_owned(),
        elements,
        for_tables: !pivot,
        for_pivots: pivot,
        kept: TableStyleKept::default(),
    }
}

pub(super) fn resolve_all(looks: &TableLooks) -> ResolvedStyles {
    let theme: &[u32] = if looks.theme.is_empty() {
        &OFFICE_THEME
    } else {
        &looks.theme
    };
    let presets = PRESETS.iter().map(|p| (p, false));
    let mut out: ResolvedStyles = presets
        .chain(PIVOT_PRESETS.iter().map(|p| (p, true)))
        .map(|(p, pivot)| {
            let style = resolve_preset(p, theme, pivot);
            (p.name.to_lowercase(), Arc::new(style))
        })
        .collect();
    // A file's own style of a built-in's name is the one it means.
    for style in &looks.custom {
        out.insert(style.name.to_lowercase(), Arc::new(style.clone()));
    }
    out
}

/// Whether `rgb` is the theme's dark 1, the default text colour.
fn is_default_text(color: Color) -> bool {
    color.theme() == Some((1, 0.))
}

impl Book {
    /// The theme and the file's own table styles.
    pub fn table_looks(&self) -> &TableLooks {
        &self.table_looks
    }

    pub fn set_table_looks(&mut self, looks: TableLooks) {
        *self.table_looks = looks;
    }

    /// The table style called `name` (ignoring case): the file's own, or a
    /// built-in one in the book's theme colours.
    pub fn table_style(&self, name: &str) -> Option<Arc<TableStyleDef>> {
        self.table_looks
            .derived(resolve_all)
            .get(&name.to_lowercase())
            .cloned()
    }

    /// The names of the styles a table can take: the built-in ones, then
    /// the file's own that are for tables.
    pub fn table_style_names(&self) -> Vec<String> {
        let own = self.table_looks.custom.iter().filter(|s| s.for_tables);
        builtin_table_styles()
            .map(str::to_owned)
            .chain(own.map(|s| s.name.clone()))
            .collect()
    }

    /// The names of the styles a PivotTable can take: the built-in ones,
    /// then the file's own that are for PivotTables.
    pub fn pivot_style_names(&self) -> Vec<String> {
        let own = self.table_looks.custom.iter().filter(|s| s.for_pivots);
        builtin_pivot_styles()
            .map(str::to_owned)
            .chain(own.map(|s| s.name.clone()))
            .collect()
    }

    /// The style a new table is given.
    pub fn default_table_style(&self) -> &str {
        let own = self.table_looks.default_table.as_deref();
        own.unwrap_or(DEFAULT_TABLE_STYLE)
    }

    /// The style a new PivotTable is given.
    pub fn default_pivot_style(&self) -> &str {
        let own = self.table_looks.default_pivot.as_deref();
        own.unwrap_or(DEFAULT_PIVOT_STYLE)
    }

    /// What the style of the table around `at` does to that cell, if it is
    /// in a table with a style. Row stripes count the rows that show, as
    /// Excel's do under a filter.
    pub fn table_look(&self, sheet: SheetId, at: CellRef) -> Option<StylePatch> {
        let table = self.table_at(sheet, at)?;
        let band = table.data_range().map_or(0, |data| {
            let rows = data.start.row..at.row.max(data.start.row);
            at.row.saturating_sub(data.start.row) - self.hidden_rows_in(sheet, rows)
        });
        self.table_look_in(table, at, band)
    }

    /// [`Book::table_look`] for a cell of `table`, given how many rows that
    /// show come before its row in the table's data (for the stripes).
    pub fn table_look_in(&self, table: &Table, at: CellRef, band: u32) -> Option<StylePatch> {
        let info = table.style.as_ref()?;
        let style = self.table_style(&info.name)?;
        Some(table_cell_look(table, &style, at, band))
    }
}

/// A rectangle of the table, as first and last rows and columns.
#[derive(Debug, Clone, Copy)]
pub(super) struct Region {
    pub(super) top: u32,
    pub(super) bottom: u32,
    pub(super) left: u32,
    pub(super) right: u32,
}

/// The look `style` gives the cell `at` of `table`; `band` counts the data
/// rows that show above it.
pub fn table_cell_look(table: &Table, style: &TableStyleDef, at: CellRef, band: u32) -> StylePatch {
    let info = table.style.as_ref();
    let flag = |f: fn(&super::tables::TableStyleInfo) -> bool| info.is_some_and(f);
    let r = table.range;
    let header = table.header_range();
    let totals = table.totals_range();
    let data = table.data_range();
    let size = |kind: TableElement| {
        style
            .elements
            .iter()
            .find(|(k, _, _)| *k == kind)
            .map_or(1, |(_, s, _)| (*s).max(1))
    };
    let mut out = StylePatch::default();
    let mut elements: Vec<&(TableElement, u32, TableFormat)> = style.elements.iter().collect();
    elements.sort_by_key(|(kind, _, _)| *kind);
    for (kind, _, format) in elements {
        let region = match kind {
            TableElement::WholeTable => Some(Region {
                top: r.start.row,
                bottom: r.end.row,
                left: r.start.col,
                right: r.end.col,
            }),
            TableElement::FirstRowStripe | TableElement::SecondRowStripe => data
                .filter(|d| flag(|i| i.row_stripes) && d.contains(at))
                .and_then(|d| {
                    let (first, second) = (
                        size(TableElement::FirstRowStripe),
                        size(TableElement::SecondRowStripe),
                    );
                    let within = band % (first + second);
                    let (is_first, offset, len) = if within < first {
                        (true, within, first)
                    } else {
                        (false, within - first, second)
                    };
                    let wanted = *kind == TableElement::FirstRowStripe;
                    (is_first == wanted).then(|| {
                        let top = at.row.saturating_sub(offset).max(d.start.row);
                        Region {
                            top,
                            bottom: (top + len - 1).min(d.end.row),
                            left: d.start.col,
                            right: d.end.col,
                        }
                    })
                }),
            TableElement::FirstColumnStripe | TableElement::SecondColumnStripe => data
                .filter(|d| flag(|i| i.column_stripes) && d.contains(at))
                .and_then(|d| {
                    let (first, second) = (
                        size(TableElement::FirstColumnStripe),
                        size(TableElement::SecondColumnStripe),
                    );
                    let index = at.col - d.start.col;
                    let within = index % (first + second);
                    let (is_first, offset, len) = if within < first {
                        (true, within, first)
                    } else {
                        (false, within - first, second)
                    };
                    let wanted = *kind == TableElement::FirstColumnStripe;
                    (is_first == wanted).then(|| {
                        let left = at.col - offset;
                        Region {
                            top: d.start.row,
                            bottom: d.end.row,
                            left,
                            right: (left + len - 1).min(d.end.col),
                        }
                    })
                }),
            TableElement::FirstColumn => flag(|i| i.first_column).then_some(Region {
                top: r.start.row,
                bottom: r.end.row,
                left: r.start.col,
                right: r.start.col,
            }),
            TableElement::LastColumn => flag(|i| i.last_column).then_some(Region {
                top: r.start.row,
                bottom: r.end.row,
                left: r.end.col,
                right: r.end.col,
            }),
            TableElement::HeaderRow => header.map(|h| Region {
                top: h.start.row,
                bottom: h.end.row,
                left: h.start.col,
                right: h.end.col,
            }),
            TableElement::TotalRow => totals.map(|t| Region {
                top: t.start.row,
                bottom: t.end.row,
                left: t.start.col,
                right: t.end.col,
            }),
            TableElement::FirstHeaderCell => header
                .filter(|_| flag(|i| i.first_column))
                .map(|h| corner(h.start.row, h.start.col)),
            TableElement::LastHeaderCell => header
                .filter(|_| flag(|i| i.last_column))
                .map(|h| corner(h.start.row, h.end.col)),
            TableElement::FirstTotalCell => totals
                .filter(|_| flag(|i| i.first_column))
                .map(|t| corner(t.start.row, t.start.col)),
            TableElement::LastTotalCell => totals
                .filter(|_| flag(|i| i.last_column))
                .map(|t| corner(t.start.row, t.end.col)),
            // A pivot table's parts mean nothing in a table.
            _ => None,
        };
        let Some(region) = region else {
            continue;
        };
        lay(&mut out, format, &region, at);
    }
    settle_text(&mut out);
    out
}

/// Puts what `format` gives the cell `at` over `out`, when the cell is in
/// `region`: its font and fill, its outer borders where the cell is on the
/// region's edge and its inner ones elsewhere.
pub(super) fn lay(out: &mut StylePatch, format: &TableFormat, region: &Region, at: CellRef) {
    if !(region.top..=region.bottom).contains(&at.row)
        || !(region.left..=region.right).contains(&at.col)
    {
        return;
    }
    let p = &format.patch;
    let mut patch = StylePatch {
        font_color: p.font_color,
        bold: p.bold,
        italic: p.italic,
        underline: p.underline,
        strikethrough: p.strikethrough,
        fill: p.fill,
        fill_pattern: p.fill_pattern,
        fill_background: p.fill_background,
        ..StylePatch::default()
    };
    let inner = |b: Option<Border>| b.map(Some);
    patch.left = if at.col == region.left {
        p.left
    } else {
        inner(format.vertical)
    };
    patch.right = if at.col == region.right {
        p.right
    } else {
        inner(format.vertical)
    };
    patch.top = if at.row == region.top {
        p.top
    } else {
        inner(format.horizontal)
    };
    patch.bottom = if at.row == region.bottom {
        p.bottom
    } else {
        inner(format.horizontal)
    };
    overlay(out, &patch);
}

/// Text in the theme's own text colour is left automatic where a style
/// puts no fill under it, so it stays readable on a dark grid.
pub(super) fn settle_text(out: &mut StylePatch) {
    if out.fill.flatten().is_none() && out.font_color.flatten().is_some_and(is_default_text) {
        out.font_color = None;
    }
}

fn corner(row: u32, col: u32) -> Region {
    Region {
        top: row,
        bottom: row,
        left: col,
        right: col,
    }
}

/// `newer`'s attributes over `out`'s; a border `newer` sets to nothing
/// does not take one away.
fn overlay(out: &mut StylePatch, newer: &StylePatch) {
    fn take<T: Copy>(to: &mut Option<T>, from: Option<T>) {
        if from.is_some() {
            *to = from;
        }
    }
    take(&mut out.font_color, newer.font_color);
    take(&mut out.bold, newer.bold);
    take(&mut out.italic, newer.italic);
    take(&mut out.underline, newer.underline);
    take(&mut out.strikethrough, newer.strikethrough);
    if newer.fill.is_some() {
        out.fill = newer.fill;
        out.fill_pattern = newer.fill_pattern;
        out.fill_background = newer.fill_background;
    }
    for (to, from) in [
        (&mut out.left, newer.left),
        (&mut out.right, newer.right),
        (&mut out.top, newer.top),
        (&mut out.bottom, newer.bottom),
    ] {
        if let Some(Some(b)) = from {
            *to = Some(Some(b));
        }
    }
}

/// `style` (a cell's own) with what a table's `look` gives it where the
/// cell sets nothing itself: a cell's own fill, colours and borders win
/// over its table's, as in Excel.
pub fn under_table_look(style: &mut CellStyle, look: &StylePatch) {
    if style.fill.is_none()
        && let Some(fill) = look.fill
    {
        style.fill = fill;
        style.fill_pattern = look.fill_pattern.unwrap_or_default();
        style.fill_background = look.fill_background.flatten();
    }
    if style.font_color.is_none()
        && let Some(color) = look.font_color
    {
        style.font_color = color;
    }
    style.bold |= look.bold.unwrap_or(false);
    style.italic |= look.italic.unwrap_or(false);
    for side in crate::Side::ALL {
        let from = match side {
            crate::Side::Left => look.left,
            crate::Side::Right => look.right,
            crate::Side::Top => look.top,
            crate::Side::Bottom => look.bottom,
        };
        if style.borders.get(side).is_none()
            && let Some(Some(border)) = from
        {
            style.borders.set(side, Some(border));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CellRange, Table, TableColumn, TableStyleInfo};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Whether two colours are within a step or two of each other in each
    /// channel: theme tints come out a little differently by method.
    fn near(color: Option<Color>, rgb: u32) -> bool {
        color.is_some_and(|c| {
            let c = c.to_rgb();
            [16, 8, 0]
                .iter()
                .all(|s| ((c >> s) & 0xff).abs_diff((rgb >> s) & 0xff) <= 3)
        })
    }

    /// A table over B2:D7 with headers, four data rows and totals.
    fn book(style: &str) -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, v) in [("B2", "A"), ("C2", "B"), ("D2", "C")] {
            book.set_input(s, at(cell), v).unwrap();
        }
        let mut table = Table::new(
            s,
            "T",
            CellRange::new(at("B2"), at("D7")),
            ["A", "B", "C"]
                .into_iter()
                .map(|n| TableColumn {
                    name: n.into(),
                    ..TableColumn::default()
                })
                .collect(),
        );
        table.totals_rows = 1;
        table.style = Some(TableStyleInfo {
            name: style.into(),
            first_column: false,
            last_column: false,
            row_stripes: true,
            column_stripes: false,
        });
        book.add_table(table).unwrap();
        (book, s)
    }

    #[test]
    fn every_builtin_style_resolves() {
        let book = Book::new();
        let names: Vec<&str> = builtin_table_styles().collect();
        assert_eq!(names.len(), 60);
        assert_eq!(names[0], "TableStyleLight1");
        assert_eq!(names[59], "TableStyleDark11");
        for name in names {
            assert!(book.table_style(name).is_some(), "{name}");
        }
        assert!(book.table_style("tablestylemedium2").is_some(), "any case");
        assert!(book.table_style("Nope").is_none());
    }

    /// Medium 2, the style Excel gives a new table, in the Office theme.
    #[test]
    fn medium_2_draws_a_filled_header_banded_rows_and_a_double_totals_line() {
        let (book, s) = book("TableStyleMedium2");
        let look = |cell: &str| book.table_look(s, at(cell)).unwrap();
        let header = look("C2");
        assert_eq!(header.fill.flatten().map(Color::to_rgb), Some(0x4472C4));
        assert_eq!(
            header.font_color.flatten().map(Color::to_rgb),
            Some(0xFFFFFF)
        );
        assert_eq!(header.bold, Some(true));
        // Odd data rows are tinted, even ones are not.
        let first = look("C3");
        assert!(near(first.fill.flatten(), 0xD9E1F2));
        assert_eq!(look("C4").fill, None);
        assert!(near(look("C5").fill.flatten(), 0xD9E1F2));
        // Lines between the rows, none between the columns.
        assert!(near(first.bottom.flatten().and_then(|b| b.color), 0x8EA9DB));
        assert_eq!(first.left, None, "inside the table");
        assert!(look("B3").left.flatten().is_some(), "the table's edge");
        // The totals row has a double line above it and bold text.
        let totals = look("C7");
        assert_eq!(
            totals.top.flatten().map(|b| b.style),
            Some(BorderStyle::Double)
        );
        assert_eq!(totals.bold, Some(true));
        // Outside the table, nothing.
        assert_eq!(book.table_look(s, at("E3")), None);
    }

    #[test]
    fn stripes_count_the_rows_that_show() {
        let (mut book, s) = book("TableStyleMedium2");
        book.set_row_hidden(s, 2, true); // row 3, the first data row
        let fill = |cell: &str| book.table_look(s, at(cell)).and_then(|l| l.fill.flatten());
        assert!(near(fill("C4"), 0xD9E1F2), "now the first that shows");
        assert_eq!(fill("C5"), None);
    }

    #[test]
    fn options_turn_elements_on_and_off() {
        let (mut book, s) = book("TableStyleMedium9");
        let mut table = book.table_named("T").unwrap().clone();
        let info = table.style.as_mut().unwrap();
        info.row_stripes = false;
        info.first_column = true;
        book.replace_table("T", table).unwrap();
        let look = |cell: &str| book.table_look(s, at(cell)).unwrap();
        assert_eq!(look("C3").fill, look("C4").fill, "no stripes");
        assert_eq!(look("B4").bold, Some(true), "first column");
        assert_eq!(look("C4").bold, None);
    }

    #[test]
    fn a_cell_keeps_its_own_fill_and_borders_over_the_table() {
        let mut style = CellStyle {
            fill: Some(Color::rgb(0xFF0000)),
            ..CellStyle::default()
        };
        let look = StylePatch {
            fill: Some(Some(Color::rgb(0x00FF00))),
            bold: Some(true),
            bottom: Some(Some(Border::thin())),
            ..StylePatch::default()
        };
        under_table_look(&mut style, &look);
        assert_eq!(style.fill, Some(Color::rgb(0xFF0000)));
        assert!(style.bold);
        assert_eq!(style.borders.bottom, Some(Border::thin()));
    }

    #[test]
    fn a_files_own_style_is_used_by_name() {
        let (mut book, s) = book("Mine");
        assert_eq!(book.table_look(s, at("C3")), None, "unknown style");
        book.set_table_looks(TableLooks {
            custom: vec![TableStyleDef {
                name: "Mine".into(),
                elements: vec![(
                    TableElement::HeaderRow,
                    1,
                    TableFormat {
                        patch: StylePatch {
                            fill: Some(Some(Color::rgb(0x123456))),
                            ..StylePatch::default()
                        },
                        ..TableFormat::default()
                    },
                )],
                ..TableStyleDef::default()
            }],
            ..TableLooks::default()
        });
        let header = book.table_look(s, at("C2")).unwrap();
        assert_eq!(header.fill, Some(Some(Color::rgb(0x123456))));
        assert_eq!(book.table_look(s, at("C3")), Some(StylePatch::default()));
    }
}
