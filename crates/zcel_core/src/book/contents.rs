//! What a sheet holds, as Excel's Navigation pane lists it: its tables,
//! PivotTables, names of cells, charts, pictures and shapes, and the
//! blocks of cells that are none of these. They go by the place of their
//! top-left cell, row by row. What is listed, under which name and in
//! which order was read from Excel (the tests have its lists).

use std::collections::BTreeMap;

use super::{Book, DrawingId, DrawingKind, EMU_PER_PIXEL, SheetId};
use crate::formula::quote_sheet_name;
use crate::{Anchor, CellRange, CellRef, Drawing, MAX_COLS, MAX_ROWS};

/// The kinds of thing a sheet's list has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetItemKind {
    Table,
    PivotTable,
    /// Cells with something in them that are no table's, PivotTable's or
    /// name's.
    Cells,
    /// A name that stands for cells.
    Name,
    Chart,
    Picture,
    /// Any other drawing.
    Shape,
}

/// Where a thing on a sheet is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetItemPlace {
    Cells(CellRange),
    Drawing(DrawingId),
}

/// A thing on a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetItem {
    pub kind: SheetItemKind,
    pub name: String,
    pub place: SheetItemPlace,
    /// A drawing the file keeps out of sight.
    pub hidden: bool,
}

/// The blocks of cells looked for on a sheet, at most. Joining them takes
/// time in their square, and nobody reads a list as long.
const MOST_BLOCKS: usize = 2000;

/// `range` with the cells round it.
fn with_border(range: CellRange) -> CellRange {
    CellRange::new(
        CellRef::new(
            range.start.row.saturating_sub(1),
            range.start.col.saturating_sub(1),
        ),
        CellRef::new(
            (range.end.row + 1).min(MAX_ROWS - 1),
            (range.end.col + 1).min(MAX_COLS - 1),
        ),
    )
}

/// Ranges that touch, corners included, joined to the range round both
/// until none touches another. `rows` come by their first row.
fn join(rows: impl Iterator<Item = CellRange>) -> Vec<CellRange> {
    // The blocks that reach the row before, by their first column: no two
    // have a column in common, or they would touch.
    let mut open: BTreeMap<u32, CellRange> = BTreeMap::new();
    let mut done: Vec<CellRange> = Vec::new();
    for mut block in rows {
        let row = block.start.row;
        loop {
            let reach = with_border(block);
            let near = open
                .range(..=reach.end.col)
                .next_back()
                .filter(|(_, b)| b.end.col >= reach.start.col)
                .map(|(col, _)| *col);
            let Some(other) = near.and_then(|col| open.remove(&col)) else {
                break;
            };
            if other.end.row + 1 < row {
                done.push(other);
            } else {
                block = block.union(&other);
            }
        }
        open.insert(block.start.col, block);
        if done.len() + open.len() > MOST_BLOCKS {
            break;
        }
    }
    done.extend(open.into_values());
    // A block that grew sideways may have come round one that had ended.
    let mut apart: Vec<CellRange> = Vec::with_capacity(done.len());
    for mut block in done {
        while let Some(other) = apart
            .iter()
            .position(|b| b.intersection(&with_border(block)).is_some())
        {
            block = block.union(&apart.swap_remove(other));
        }
        apart.push(block);
    }
    apart
}

impl Book {
    /// The blocks of cells with something in them on `sheet`, merged cells
    /// and spilled results included: the largest of the regions
    /// [`Book::current_region`] gives from their cells (from some cells it
    /// stops at a part, where the corner it would grow by is empty).
    pub fn cell_blocks(&self, sheet: SheetId) -> Vec<CellRange> {
        let Some(used) = self.used_range(sheet) else {
            return Vec::new();
        };
        let mut cells: Vec<CellRange> = Vec::new();
        for (at, _) in self.values_in(sheet, used) {
            match cells.last_mut() {
                Some(run) if run.end.row == at.row && run.end.col + 1 == at.col => {
                    run.end.col = at.col;
                }
                _ => cells.push(CellRange::single(at)),
            }
        }
        cells.extend(self.spill_areas(sheet));
        cells.extend(
            self.merges(sheet)
                .iter()
                .filter(|m| self.is_occupied(sheet, m.start)),
        );
        cells.sort_unstable_by_key(|r| (r.start.row, r.start.col));
        join(cells.into_iter())
    }

    /// The top-left cell of a drawing.
    pub(super) fn drawing_cell(&self, sheet: SheetId, anchor: &Anchor) -> CellRef {
        if let Some(from) = anchor.from() {
            return CellRef::new(from.row, from.col);
        }
        let Anchor::Absolute { pos: (x, y), .. } = anchor else {
            return CellRef::new(0, 0);
        };
        let pixels = |emu: i64| emu as f32 / EMU_PER_PIXEL as f32;
        let (mut x, mut y) = (pixels(*x), pixels(*y));
        let (mut row, mut col) = (0, 0);
        while row + 1 < MAX_ROWS && y >= self.row_points(sheet, row) * 96. / 72. {
            y -= self.row_points(sheet, row) * 96. / 72.;
            row += 1;
        }
        let width = |col| self.col_px(sheet, col, &crate::print::Geometry::WINDOWS);
        while col + 1 < MAX_COLS && x >= width(col) {
            x -= width(col);
            col += 1;
        }
        CellRef::new(row, col)
    }

    /// A drawing as the list has it: a chart with its title after its
    /// name.
    fn drawing_content(&self, sheet: SheetId, drawing: &Drawing) -> SheetItem {
        let mut name = drawing.name.clone();
        let kind = match &drawing.kind {
            DrawingKind::Chart(chart) => {
                let title = chart.title.as_ref().map(|title| {
                    let (items, _) = self.chart_source(sheet, title, false);
                    let texts: Vec<String> = items.into_iter().map(|(_, t)| t).collect();
                    texts.join(" ").trim().to_owned()
                });
                if let Some(title) = title.filter(|t| !t.is_empty()) {
                    name = format!("{name}: {title}");
                }
                SheetItemKind::Chart
            }
            DrawingKind::Picture(_) | DrawingKind::Signature(_) => SheetItemKind::Picture,
            DrawingKind::Shape(_)
            | DrawingKind::Diagram(_)
            | DrawingKind::Control(_)
            | DrawingKind::Slicer(_)
            | DrawingKind::Embedded(_)
            | DrawingKind::Timeline(_)
            | DrawingKind::Other(_) => SheetItemKind::Shape,
        };
        // The drawing's own properties are the first in its element.
        let hidden = drawing.source.as_ref().is_some_and(|(xml, _)| {
            xml.find("cNvPr ")
                .and_then(|at| xml[at..].split('>').next())
                .is_some_and(|tag| {
                    tag.contains(" hidden=\"1\"") || tag.contains(" hidden=\"true\"")
                })
        });
        SheetItem {
            kind,
            name,
            place: SheetItemPlace::Drawing(drawing.id),
            hidden,
        }
    }

    /// How many cells [`Book::sheet_contents`] reads of `sheet`.
    pub fn contents_size(&self, sheet: SheetId) -> u64 {
        let spilled = self
            .spill_areas(sheet)
            .map(|r| u64::from(r.rows()) * u64::from(r.cols()));
        self.len(sheet) as u64 + spilled.sum::<u64>()
    }

    /// What `sheet` holds, in the order Excel's Navigation pane has it.
    pub fn sheet_contents(&self, sheet: SheetId) -> Vec<SheetItem> {
        let cells = |kind, name: &str, range: CellRange| {
            let content = SheetItem {
                kind,
                name: name.to_owned(),
                place: SheetItemPlace::Cells(range),
                hidden: false,
            };
            (range.start, content)
        };
        let mut found: Vec<(CellRef, SheetItem)> = Vec::new();
        for table in self.tables_on(sheet) {
            found.push(cells(SheetItemKind::Table, &table.name, table.range));
        }
        for pivot in self.pivot_tables().iter().filter(|p| p.sheet == sheet) {
            found.push(cells(SheetItemKind::PivotTable, &pivot.name, pivot.range));
        }
        for name in self.names().iter().filter(|n| !n.hidden()) {
            // A name of the book is seen from any sheet that has none of
            // its own by that name; a sheet's from its own.
            let from = name.scope().unwrap_or(sheet);
            if name.scope().is_none() && self.name_formula(name.name(), Some(sheet)).is_some() {
                continue;
            }
            if let Some((on, range)) = self.name_target(from, name.name())
                && on == sheet
            {
                found.push(cells(SheetItemKind::Name, name.name(), range));
            }
        }
        // Excel keeps these two as names, which must stand for one range
        // to be listed.
        let page = self.page_setup(sheet);
        if let [area] = page.print_area[..] {
            found.push(cells(SheetItemKind::Name, "Print_Area", area));
        }
        let titles = match (page.title_rows, page.title_cols) {
            (Some((a, b)), None) => Some((CellRef::new(a, 0), CellRef::new(b, MAX_COLS - 1))),
            (None, Some((a, b))) => Some((CellRef::new(0, a), CellRef::new(MAX_ROWS - 1, b))),
            _ => None,
        };
        if let Some((start, end)) = titles {
            let range = CellRange::new(start, end);
            found.push(cells(SheetItemKind::Name, "Print_Titles", range));
        }
        let sheet_name = quote_sheet_name(self.sheet_name(sheet));
        for block in self.cell_blocks(sheet) {
            // One inside a table or a name's cells is that thing's.
            let taken = found.iter().any(|(_, c)| match c.place {
                SheetItemPlace::Cells(r) => r.intersection(&block) == Some(block),
                SheetItemPlace::Drawing(_) => false,
            });
            if !taken {
                let name = format!("{sheet_name}!{block}");
                found.push(cells(SheetItemKind::Cells, &name, block));
            }
        }
        for drawing in self.drawings(sheet) {
            let at = self.drawing_cell(sheet, &drawing.anchor);
            found.push((at, self.drawing_content(sheet, drawing)));
        }
        // Of cells that start at one place the most come first, but a
        // table before all.
        let order = |kind| match kind {
            SheetItemKind::Table | SheetItemKind::PivotTable => 0,
            SheetItemKind::Cells | SheetItemKind::Name => 1,
            SheetItemKind::Chart | SheetItemKind::Picture | SheetItemKind::Shape => 2,
        };
        let size = |place| match place {
            SheetItemPlace::Cells(r) => u64::from(r.rows()) * u64::from(r.cols()),
            SheetItemPlace::Drawing(_) => 0,
        };
        found.sort_by_cached_key(|(at, c)| {
            let size = std::cmp::Reverse(size(c.place));
            (at.row, at.col, order(c.kind), size, c.name.to_lowercase())
        });
        found.into_iter().map(|(_, content)| content).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{LoadedDrawing, Marker};
    use crate::{PivotTable, Table};

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn fill(book: &mut Book, ranges: &[&str]) {
        for r in ranges {
            let r = range(r);
            for row in r.start.row..=r.end.row {
                for col in r.start.col..=r.end.col {
                    book.set_input(S, CellRef::new(row, col), "1").unwrap();
                }
            }
        }
    }

    fn names(book: &Book) -> Vec<String> {
        book.sheet_contents(S).into_iter().map(|c| c.name).collect()
    }

    /// The sheet Excel's list was read from, cells and names.
    #[test]
    fn blocks_and_names_are_listed_as_excel_lists_them() {
        let mut book = Book::new();
        book.rename_sheet(S, "R s").unwrap();
        fill(
            &mut book,
            &["B3", "C4", "F2:F3", "H2:I3", "K2", "K4", "M2:M3", "N2:O4"],
        );
        fill(
            &mut book,
            &["A30:A33", "B33:D33", "C31", "A40:C42", "G40:G41", "H40"],
        );
        book.set_input(S, at("S2"), "=\"\"").unwrap();
        book.merge(S, range("H40:I40")).unwrap();
        book.set_tables(vec![Table::new(S, "Table1", range("N2:O4"), Vec::new())]);
        for (name, cells) in [
            ("Exact", "$F$2:$F$3"),
            ("Part", "$H$2"),
            ("Coln", "$U:$U"),
            ("Zed", "$A$25"),
            ("Abe", "$A$25"),
            ("Inner", "$A$40:$B$42"),
        ] {
            book.define_name(name, None, &format!("='R s'!{cells}"))
                .unwrap();
        }
        // Not listed: several areas, a constant, a hidden name.
        let areas = "='R s'!$A$20:$A$21,'R s'!$C$20";
        book.define_opaque_name("Multi", None, areas).unwrap();
        book.define_name("Konst", None, "=5").unwrap();
        book.define_name("Hid", None, "='R s'!$C$5").unwrap();
        book.set_name_details("Hid", None, true, None);
        assert_eq!(
            names(&book),
            [
                "Coln",
                "Exact",
                "'R s'!H2:I3",
                "Part",
                "'R s'!K2",
                "'R s'!M2:O4",
                "Table1",
                "'R s'!S2",
                "'R s'!B3:C4",
                "'R s'!K4",
                "Abe",
                "Zed",
                "'R s'!A30:D33",
                "'R s'!A40:C42",
                "Inner",
                "'R s'!G40:I41",
            ]
        );
    }

    #[test]
    fn drawings_are_listed_among_the_cells_as_excel_lists_them() {
        let mut book = Book::new();
        book.rename_sheet(S, "Data").unwrap();
        fill(&mut book, &["A1:B3", "J2:K3", "A20:B23", "J20"]);
        book.set_tables(vec![Table::new(S, "Table1", range("A1:B3"), Vec::new())]);
        let mut pivot = PivotTable::new("PT1", S, at("A20"));
        pivot.range = range("A20:B23");
        book.set_pivot_tables(vec![pivot]);
        book.define_name("MyName", None, "=Data!$C$3").unwrap();
        book.define_name("Loc", Some(S), "=Data!$D$4").unwrap();
        let mut page = book.page_setup(S).clone();
        page.print_area = vec![range("A1:C5")];
        book.set_page_setup(S, page);
        let shape = |name: &str, cell: &str, attributes: &str| {
            let corner = Marker {
                col: at(cell).col,
                row: at(cell).row,
                ..Marker::default()
            };
            LoadedDrawing {
                name: name.to_owned(),
                description: None,
                anchor: Anchor::OneCell {
                    from: corner,
                    size: (100, 100),
                },
                kind: DrawingKind::Other("sp".into()),
                hidden: false,
                xml: format!("<a><xdr:cNvPr id=\"2\" name=\"x\"{attributes}/></a>").into(),
            }
        };
        let hidden = " hidden=\"1\"";
        book.load_drawings(
            S,
            vec![
                shape("Rectangle 3", "K5", ""),
                shape("TextBox 4", "K10", ""),
                shape("Group 9", "K21", ""),
                shape("Rectangle 10", "N5", hidden),
            ],
        );
        assert_eq!(
            names(&book),
            [
                "Table1",
                "Print_Area",
                "Data!J2:K3",
                "MyName",
                "Loc",
                "Rectangle 3",
                "Rectangle 10",
                "TextBox 4",
                "PT1",
                "Data!J20",
                "Group 9",
            ]
        );
        let out_of_sight: Vec<String> = book
            .sheet_contents(S)
            .into_iter()
            .filter(|c| c.hidden)
            .map(|c| c.name)
            .collect();
        assert_eq!(out_of_sight, ["Rectangle 10"]);
    }

    /// Another sheet of Excel's: blocks that touch only at an empty corner,
    /// and cells inside the print titles.
    #[test]
    fn blocks_inside_a_name_are_left_out() {
        let mut book = Book::new();
        book.rename_sheet(S, "Blocks").unwrap();
        fill(
            &mut book,
            &[
                "A1", "C2", "B3", "B10", "C11", "A12", "G1", "F3", "H4", "J1",
            ],
        );
        fill(
            &mut book,
            &["L1:L4", "J5", "M20:O20", "M21", "O21", "M22:O22"],
        );
        book.set_input(S, at("A30"), "=SEQUENCE(3,2)").unwrap();
        let mut page = book.page_setup(S).clone();
        page.title_rows = Some((0, 0));
        book.set_page_setup(S, page.clone());
        let listed = [
            "Print_Titles",
            "Blocks!A1:C3",
            "Blocks!L1:L4",
            "Blocks!F3",
            "Blocks!H4",
            "Blocks!J5",
            "Blocks!A10:C12",
            "Blocks!M20:O22",
            "Blocks!A30:B32",
        ];
        assert_eq!(names(&book), listed);
        // Titles of both kinds are two ranges, and those are not listed.
        page.title_cols = Some((0, 1));
        book.set_page_setup(S, page);
        assert!(!names(&book).contains(&"Print_Titles".to_owned()));
    }

    /// Every block is the largest current region of the cells in it,
    /// whatever the cells are.
    #[test]
    fn a_block_is_the_largest_current_region_of_its_cells() {
        let mut seed = 7_u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % n
        };
        for cells in [6, 14, 25, 40] {
            for _ in 0..40 {
                let mut book = Book::new();
                for _ in 0..cells {
                    let cell = CellRef::new(next(14), next(14));
                    book.set_input(S, cell, "1").unwrap();
                }
                let blocks = book.cell_blocks(S);
                let used = book.used_range(S).unwrap();
                let regions: Vec<CellRange> = book
                    .values_in(S, used)
                    .map(|(cell, _)| book.current_region(S, cell))
                    .collect();
                let inside = |a: &CellRange, b: &CellRange| a.intersection(b) == Some(*a);
                for region in &regions {
                    assert_eq!(blocks.iter().filter(|b| inside(region, b)).count(), 1);
                }
                for (i, block) in blocks.iter().enumerate() {
                    let near = with_border(*block);
                    let mut others = blocks.iter().enumerate().filter(|(j, _)| *j != i);
                    assert!(others.all(|(_, b)| b.intersection(&near).is_none()));
                }
            }
        }
    }
}
