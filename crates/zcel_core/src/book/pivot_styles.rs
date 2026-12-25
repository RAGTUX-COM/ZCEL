//! How a pivot table looks: what its style does to each of its cells.
//! The styles are the built-in pivot styles and a file's own, kept with
//! the table styles (see `table_styles.rs`); the parts of a pivot table
//! they format are its header rows, its label column, the lines that
//! head a group, subtotals and the grand totals.

use super::Book;
use super::pivots::{PivotLine, PivotStyleInfo, PivotTable};
use super::table_styles::{Region, TableElement as E, TableStyleDef, lay, settle_text};
use crate::{CellRef, HAlign, SheetId, StylePatch};

impl Book {
    /// What the style of the pivot table around `at` does to that cell.
    pub fn pivot_look(&self, sheet: SheetId, at: CellRef) -> Option<StylePatch> {
        // Most sheets have none: nothing to look through.
        if self.pivot_tables().is_empty() {
            return None;
        }
        let pivot = &self.pivot_tables()[self.pivot_at(sheet, at)?];
        // With no style (or one zcel does not have) there is still the
        // indent of the labels.
        let style = pivot
            .style
            .name
            .as_deref()
            .and_then(|name| self.table_style(name))
            .unwrap_or_default();
        Some(pivot_cell_look(pivot, &style, at))
    }

    /// Gives pivot table `index` a style and the options it is shown
    /// with. Its cells stay as they are; `false` where nothing changes.
    pub fn set_pivot_style(&mut self, index: usize, style: PivotStyleInfo) -> bool {
        let Some(pivot) = self.pivots.get_mut(index).filter(|p| p.style != style) else {
            return false;
        };
        pivot.style = style;
        pivot.restyled = true;
        true
    }
}

/// The built-in styles whose header and grand total rows Excel draws
/// without the upright lines the rest of the table has, which the list of
/// styles in ECMA-376 does not say.
const NO_UPRIGHTS: [&str; 7] = [
    "PivotStyleMedium15",
    "PivotStyleMedium16",
    "PivotStyleMedium17",
    "PivotStyleMedium18",
    "PivotStyleMedium19",
    "PivotStyleMedium20",
    "PivotStyleMedium21",
];

/// The look `style` gives the cell `at` of `pivot`.
pub fn pivot_cell_look(pivot: &PivotTable, style: &TableStyleDef, at: CellRef) -> StylePatch {
    // One with no field in it yet is only framed: the style waits.
    if pivot.rows.is_empty() && pivot.cols.is_empty() && pivot.data.is_empty() {
        return StylePatch::default();
    }
    let r = pivot.range;
    let whole = Region {
        top: r.start.row,
        bottom: r.end.row,
        left: r.start.col,
        right: r.end.col,
    };
    let body_top = r.start.row + pivot.header_rows;
    let body_left = r.start.col + pivot.label_cols;
    let row = |row: u32| Region {
        top: row,
        bottom: row,
        ..whole
    };
    let col = |col: u32| Region {
        left: col,
        right: col,
        ..whole
    };
    // The line of the body the cell is on, and the column of it.
    let line = at
        .row
        .checked_sub(body_top)
        .and_then(|i| pivot.lines.get(i as usize));
    let column = at
        .col
        .checked_sub(body_left)
        .and_then(|i| pivot.columns.get(i as usize));
    let nth = |level: u8, kinds: [E; 3]| kinds.get(usize::from(level)).copied();
    let depth = pivot.row_dims().len() as u8;
    // The parts the cell is in, lowest precedence first.
    let mut parts: Vec<(E, Region)> = vec![(E::WholeTable, whole)];
    if pivot.style.col_stripes && at.col >= body_left && at.row >= body_top {
        let kind = if (at.col - body_left).is_multiple_of(2) {
            E::FirstColumnStripe
        } else {
            E::SecondColumnStripe
        };
        parts.push((
            kind,
            Region {
                top: body_top,
                ..col(at.col)
            },
        ));
    }
    if pivot.style.row_stripes && at.row >= body_top {
        let kind = if (at.row - body_top).is_multiple_of(2) {
            E::FirstRowStripe
        } else {
            E::SecondRowStripe
        };
        parts.push((kind, row(at.row)));
    }
    if pivot.style.row_headers && body_left > r.start.col {
        parts.push((
            E::FirstColumn,
            Region {
                right: body_left - 1,
                ..whole
            },
        ));
    }
    if pivot.style.col_headers && body_top > r.start.row {
        parts.push((
            E::HeaderRow,
            Region {
                bottom: body_top - 1,
                ..whole
            },
        ));
        parts.push((
            E::FirstHeaderCell,
            Region {
                bottom: r.start.row,
                right: r.start.col,
                ..whole
            },
        ));
    }
    // In the tabular form the column of each field heads the lines beside
    // it, those its label is not on too, as a line of its own would.
    if let Some(PivotLine::Item { level } | PivotLine::Subtotal { level, .. }) = line
        && pivot.style.row_headers
    {
        for (k, dim) in (0..*level).zip(pivot.row_dims()) {
            let place = pivot.label_place(usize::from(k));
            if place.is_some_and(|(col, _)| r.start.col + col == at.col)
                && !pivot.dim_is_outline(dim)
                && let Some(kind) = nth(
                    k,
                    [
                        E::FirstRowSubheading,
                        E::SecondRowSubheading,
                        E::ThirdRowSubheading,
                    ],
                )
            {
                // The lines under one item are one part. Those of the next
                // item follow at once where it has no subtotals: a table
                // zcel laid out knows whose each line is.
                let here = (at.row - body_top) as usize;
                let item = |i: usize| pivot.line_keys.get(i)?.get(..=usize::from(k));
                let under = |i: &usize| match pivot.lines[*i] {
                    PivotLine::Item { level }
                    | PivotLine::Subtotal { level, .. }
                    | PivotLine::Blank { level } => level > k && item(*i) == item(here),
                    PivotLine::Grand => false,
                };
                let above = (0..here).rev().take_while(under);
                let below = (here + 1..pivot.lines.len()).take_while(under);
                let first = at.row - above.count() as u32;
                parts.push((
                    kind,
                    Region {
                        top: first,
                        bottom: at.row + below.count() as u32,
                        left: at.col,
                        right: at.col,
                    },
                ));
            }
        }
    }
    // A line's part begins at its label.
    let from_label = |level: u8| {
        let col = pivot.label_place(usize::from(level)).map(|(col, _)| col);
        Region {
            left: r.start.col + col.unwrap_or(0),
            ..row(at.row)
        }
    };
    match line {
        // A line that heads the lines under it, set apart with the option
        // Row Headers alone.
        Some(PivotLine::Item { level }) if level + 1 < depth && pivot.style.row_headers => {
            if let Some(kind) = nth(
                *level,
                [
                    E::FirstRowSubheading,
                    E::SecondRowSubheading,
                    E::ThirdRowSubheading,
                ],
            ) {
                parts.push((kind, from_label(*level)));
            }
        }
        Some(PivotLine::Subtotal { level, .. }) => {
            if let Some(kind) = nth(
                *level,
                [
                    E::FirstSubtotalRow,
                    E::SecondSubtotalRow,
                    E::ThirdSubtotalRow,
                ],
            ) {
                parts.push((kind, from_label(*level)));
            }
        }
        _ => {}
    }
    if let Some(PivotLine::Subtotal { level, .. }) = column
        && let Some(kind) = nth(
            *level,
            [
                E::FirstSubtotalColumn,
                E::SecondSubtotalColumn,
                E::ThirdSubtotalColumn,
            ],
        )
    {
        parts.push((kind, col(at.col)));
    }
    if pivot.style.last_column && matches!(column, Some(PivotLine::Grand)) {
        parts.push((E::LastColumn, col(at.col)));
    }
    if matches!(line, Some(PivotLine::Grand)) {
        parts.push((E::TotalRow, row(at.row)));
    }
    let mut out = StylePatch::default();
    for (kind, region) in parts {
        for (_, _, format) in style.elements.iter().filter(|(k, _, _)| *k == kind) {
            lay(&mut out, format, &region, at);
        }
    }
    let banner =
        (pivot.style.col_headers && at.row < body_top) || matches!(line, Some(PivotLine::Grand));
    if banner && NO_UPRIGHTS.contains(&style.name.as_str()) {
        (out.left, out.right) = (None, None);
    }
    settle_text(&mut out);
    if let Some(merged) = pivot.merged_look(at) {
        (out.h_align, out.v_align, out.wrap) = (merged.h_align, merged.v_align, merged.wrap);
    }
    // A label sits indented by the fields before it in its column: the
    // table's layout says how far, whatever the cell had when the file
    // was written.
    if at.col < body_left && at.row >= body_top {
        out.indent = Some(match line {
            Some(PivotLine::Item { level } | PivotLine::Subtotal { level, .. }) => {
                match pivot.label_place(usize::from(*level)) {
                    Some((col, indent)) if r.start.col + col == at.col => indent,
                    Some(_) => 0,
                    // Fields the table does not know: the compact form.
                    None if matches!(line, Some(PivotLine::Item { .. })) => *level,
                    None => 0,
                }
            }
            _ => 0,
        });
        // Excel sets the labels of the compact form left, numbers and
        // years among them; those of the other forms by what they are.
        let level = match line {
            Some(PivotLine::Item { level } | PivotLine::Subtotal { level, .. }) => {
                usize::from(*level)
            }
            _ => 0,
        };
        if pivot
            .row_dims()
            .get(level)
            .is_some_and(|dim| pivot.dim_is_compact(*dim))
        {
            out.h_align = Some(HAlign::Left);
        }
    }
    out
}

/// `style` (a cell's own) with what its pivot table's `look` gives it
/// where the cell sets nothing itself.
pub fn under_pivot_look(style: &mut crate::CellStyle, look: &StylePatch) {
    super::table_styles::under_table_look(style, look);
    if let Some(indent) = look.indent {
        style.indent = indent;
    }
    if let Some(align) = look.h_align
        && style.h_align == HAlign::General
    {
        style.h_align = align;
    }
    if let Some(align) = look.v_align
        && style.v_align == crate::VAlign::Bottom
    {
        style.v_align = align;
    }
    if look.wrap == Some(true) {
        style.wrap = true;
    }
}

#[cfg(test)]
mod tests {
    use super::super::pivots::PivotField;
    use super::*;
    use crate::{CellRange, Color};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The pivot table of `pivot.xlsx`: A3:D17, two header rows, regions
    /// heading three products each, a grand total row and column.
    fn pivot(book: &Book) -> PivotTable {
        let mut pivot = PivotTable::new("Sales", book.first_sheet(), at("A3"));
        pivot.range = CellRange::new(at("A3"), at("D17"));
        pivot.header_rows = 2;
        pivot.rows = vec![0, 1];
        pivot.cols = vec![2];
        let group = [
            PivotLine::Item { level: 0 },
            PivotLine::Item { level: 1 },
            PivotLine::Item { level: 1 },
            PivotLine::Item { level: 1 },
        ];
        pivot.lines = [group, group, group].concat();
        pivot.lines.push(PivotLine::Grand);
        pivot.columns = vec![
            PivotLine::Item { level: 0 },
            PivotLine::Item { level: 0 },
            PivotLine::Grand,
        ];
        pivot
    }

    /// In the tabular form a group's name heads its lines from the column
    /// beside them, and its subtotal begins at its own label. As Excel
    /// showed them.
    #[test]
    fn the_tabular_form_sets_the_outer_labels_apart() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut table = pivot(&book);
        for name in ["Region", "Product", "Quarter"] {
            table.fields.push(PivotField {
                name: name.to_owned(),
                compact: false,
                outline: false,
                ..PivotField::default()
            });
        }
        table.label_cols = 2;
        let line = PivotLine::Item { level: 1 };
        let total = PivotLine::Subtotal {
            level: 0,
            function: None,
        };
        // Two regions of two products with subtotals, then two without.
        table.lines = vec![line, line, total, line, line, line, line];
        let keys = ["N", "N", "N", "S", "S", "W", "W"];
        table.line_keys = keys.map(|k| vec![k.to_owned(), "p".to_owned()]).to_vec();
        table.style.name = Some("PivotStyleLight16".to_owned());
        table.style.row_headers = true;
        table.range = CellRange::new(at("A3"), at("D11"));
        book.add_pivot_table(table);
        let look = |cell: &str| book.pivot_look(sheet, at(cell)).unwrap();
        let bold = |cell: &str| look(cell).bold == Some(true);
        assert!(bold("A5") && bold("A6") && !bold("B5") && !bold("C6"));
        // A rule between one group's label and the next, none between the
        // lines of its own.
        let ruled = |above: &str, below: &str| {
            look(above).bottom.flatten().is_some() || look(below).top.flatten().is_some()
        };
        assert!(!ruled("A5", "A6") && !ruled("A8", "A9") && !ruled("A10", "A11"));
        assert!(ruled("A6", "A7") && ruled("A9", "A10"));
    }

    #[test]
    fn the_default_style_looks_as_excel_shows_it() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.add_pivot_table(pivot(&book));
        let look = |cell: &str| book.pivot_look(sheet, at(cell)).unwrap();
        let fill = |cell: &str| look(cell).fill.flatten().map(Color::to_rgb);
        let bold = |cell: &str| look(cell).bold == Some(true);
        // What Excel displays for the fixture: the header rows and the
        // grand total row filled and bold, the lines that head a group
        // bold on white, the rest plain.
        // Accent 1 at four fifths of the way to white: 220,230,241 in the
        // fixture's theme, this in the Office theme a new book has.
        for cell in ["A3", "B3", "A4", "B4", "D4", "A17", "B17", "D17"] {
            assert!(bold(cell), "{cell}");
            assert_eq!(fill(cell), Some(0xDAE3F3), "{cell}");
        }
        for cell in ["A5", "B5", "D5", "A9"] {
            assert!(bold(cell) && fill(cell).is_none(), "{cell}");
        }
        for cell in ["A6", "B6", "D6", "C12"] {
            assert!(!bold(cell) && fill(cell).is_none(), "{cell}");
        }
        assert!(book.pivot_look(sheet, at("E5")).is_none());
        // The header's line is under its last row, the total's above it.
        assert!(look("B4").bottom.flatten().is_some());
        assert!(look("B3").bottom.flatten().is_none());
        assert!(look("B17").top.flatten().is_some());
    }

    #[test]
    fn stripes_and_other_styles_apply_where_the_table_says() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut p = pivot(&book);
        p.style.name = Some("PivotStyleMedium9".to_owned());
        p.style.row_stripes = true;
        book.add_pivot_table(p);
        let look = |cell: &str| book.pivot_look(sheet, at(cell)).unwrap();
        // A dark header with light text, as Medium 9 has.
        let header = look("B4");
        assert!(header.fill.flatten().is_some());
        assert!(header.font_color.flatten().is_some());
        // Light 16 shades every other line of the body.
        book.arrange_pivot(0, |p| p.style.name = Some("PivotStyleLight16".to_owned()));
        let look = |cell: &str| book.pivot_look(sheet, at(cell)).unwrap();
        assert!(look("B6").fill.flatten().is_none());
        assert!(look("B7").fill.flatten().is_some(), "stripes alternate");
        // No style, or a name nothing answers to: nothing but the indents.
        let mut book = Book::new();
        let mut p = pivot(&book);
        p.style.name = None;
        p.fields = vec![crate::PivotField::default(); 3];
        book.add_pivot_table(p);
        let plain = StylePatch::default();
        assert_eq!(book.pivot_look(book.first_sheet(), at("B4")), Some(plain));
        book.arrange_pivot(0, |p| p.style.name = Some("NoSuchStyle".to_owned()));
        assert_eq!(book.pivot_look(book.first_sheet(), at("B4")), Some(plain));
        // A label's indent is the table's to say, over the cell's own.
        let mut own = crate::CellStyle {
            indent: 3,
            ..crate::CellStyle::default()
        };
        let look = book.pivot_look(book.first_sheet(), at("A5")).unwrap();
        under_pivot_look(&mut own, &look);
        assert_eq!(own.indent, 0);
        assert_eq!(
            book.pivot_look(book.first_sheet(), at("A6"))
                .unwrap()
                .indent,
            Some(1)
        );
        // In the compact form a label is set left, a year too; in the
        // others, and over an alignment of the cell's own, it is not.
        assert_eq!(own.h_align, HAlign::Left);
        let mut centred = crate::CellStyle {
            h_align: HAlign::Center,
            ..crate::CellStyle::default()
        };
        under_pivot_look(&mut centred, &look);
        assert_eq!(centred.h_align, HAlign::Center);
        book.arrange_pivot(0, |p| p.set_layout(crate::PivotLayout::Tabular));
        let tabular = book.pivot_look(book.first_sheet(), at("A5")).unwrap();
        assert_eq!(tabular.h_align, None);
    }
}
