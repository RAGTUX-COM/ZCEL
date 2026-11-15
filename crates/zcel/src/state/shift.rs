//! Insert Cells and Delete Cells (Shift Down, Right, Up and Left), and the
//! cells a table's new header, totals or data row moves down: the cells
//! move by a cut and paste that leaves references alone, and the rest
//! follows them as [`Book::plan_shift_cells`] works it out. Each is one
//! undoable step.
//!
//! [`Book::plan_shift_cells`]: zcel_core::Book::plan_shift_cells

use zcel_core::{Axis, CellRange, Inserted, ShiftCells};

use super::data::DataStep;
use super::drawings::DrawingStep;
use super::links::LinkStep;
use super::notes::NoteStep;
use super::styling::FormatLayers;
use super::validation::ValidationStep;
use super::{Change, FormatStep, GridState};

impl GridState {
    /// Insert Cells or Delete Cells: shifts the cells below (or right of)
    /// the selection down (right) by the selection's height (width) to
    /// make room, or up (left) over it to close the gap, with what follows
    /// them as in Excel: formulas (kept ones too) and names reading them
    /// (those reading deleted cells become `#REF!`), conditional formats,
    /// validation, editable ranges, merged cells, tables, hyperlinks and
    /// the ranges charts read. Whole rows or columns
    /// selected insert or delete lines instead. Refused on a protected
    /// sheet, as Excel refuses it, and where Excel refuses it or asks to
    /// unmerge cells. One undoable step.
    pub fn shift_cells(&mut self, insert: bool, axis: Axis) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let (whole_cols, whole_rows) = self.whole_lines();
        if whole_rows || whole_cols {
            let axis = if whole_cols { Axis::Cols } else { Axis::Rows };
            let result = if insert {
                self.insert_lines(axis)
            } else {
                self.delete_lines(axis)
            };
            return result.map_err(|_| "Those rows or columns can't be changed");
        }
        if self.book.active_protection(self.sheet).is_some() {
            return Err("Cells can't be inserted or deleted on a protected sheet");
        }
        let plan = self
            .book
            .plan_shift_cells(self.sheet, self.selection(), axis, insert, Inserted::Grow)
            .map_err(|e| e.message())?;
        self.apply_shift(plan)
    }

    /// Inserts the cells of `band`, moving the cells below it in its
    /// columns down by its height with what follows them, as a table's new
    /// row does (see [`zcel_core::Book::plan_insert_cells`]).
    pub(super) fn insert_cells_down(&mut self, band: CellRange) -> Result<(), &'static str> {
        let plan = self
            .book
            .plan_insert_cells(self.sheet, band)
            .map_err(|e| e.message())?;
        self.apply_shift(plan)
    }

    /// Carries out `plan`, as one undoable step: the deleted cells go, the
    /// cells past them move, and the formulas, names, rules, editable
    /// ranges, merged cells and tables the plan gives take their places.
    /// Hyperlinks in the moving lanes and the ranges charts read follow
    /// the cells as Excel moves them (see
    /// [`zcel_core::Book::shift_links_in_lanes`] and
    /// [`zcel_core::Book::shift_cells_in_charts`]), not as the cut and
    /// paste that moves the cells would. The selection is kept.
    fn apply_shift(&mut self, plan: ShiftCells) -> Result<(), &'static str> {
        let (edit, lanes) = (plan.edit(), plan.lanes());
        let ShiftCells {
            sheet,
            band,
            insert,
            block,
            inputs,
            names,
            conditional,
            validations,
            protected,
            merges,
            tables,
            ..
        } = plan;
        let undo_len = self.undo_len();
        let kept = (self.anchor, self.extent, self.active, self.tab_origin);
        // Everything the plan replaces, as it was, in the first step: undo
        // puts back the first step's layers, rules and tables.
        let view = self.view();
        let layers = FormatLayers::capture(&self.book, sheet);
        let rules = ValidationStep::capture(self);
        let before = self.tables_undo();
        let (links, drawings) = (LinkStep::capture(self), DrawingStep::capture(self));
        let refusals = self.refusal_count();
        if let Some(merges) = &merges {
            // The merged cells that move are put back once they have; a
            // cut does not take them over the cells in their way.
            let moving: Vec<CellRange> = self
                .book
                .merges(sheet)
                .iter()
                .filter(|m| !merges.contains(m))
                .copied()
                .collect();
            let staying = self
                .book
                .merges(sheet)
                .iter()
                .filter(|m| !moving.contains(m))
                .copied()
                .collect();
            self.book.set_merges(sheet, staying);
        }
        self.push_change(Change {
            formats: Some(FormatStep::Layers(layers)),
            validation: Some(rules),
            data: Some(DataStep::Tables(Box::new(before))),
            ..Change::at(view)
        });
        if !insert {
            // The deleted cells go with their notes and sparklines.
            let edits = self
                .book
                .inputs_in(sheet, band)
                .into_iter()
                .map(|(at, _)| (sheet, at, String::new()))
                .collect();
            self.apply(edits);
            let (notes, sparklines) = (NoteStep::capture(self), self.book.sparkline_snapshot());
            let len = self.undo.len();
            self.book.take_notes(sheet, band);
            self.book.clear_sparklines(sheet, band);
            self.record_notes(notes, len);
            self.record_sparklines_since(sparklines, len);
        }
        // Tables go first, so the header cells moving into them name
        // their columns as they did.
        if let Some(tables) = tables {
            self.book.set_tables(tables);
        }
        let mut moved = Ok(());
        if let Some((block, to)) = block {
            moved = self.move_block(block, to);
        }
        if let Some(rules) = conditional {
            self.book.set_conditional_rules(sheet, rules);
        }
        if let Some(rules) = validations {
            self.book.set_validations(sheet, rules);
        }
        if let Some(ranges) = protected {
            self.book.set_protected_ranges(sheet, ranges);
        }
        if let Some(merges) = merges {
            self.book.set_merges(sheet, merges);
        }
        let view = self.view();
        // Kept formulas are rewritten as kept formulas, with their values.
        let inputs: Vec<_> = inputs
            .into_iter()
            .map(|(sheet, at, input)| (sheet, at, self.book.rewritten_input(sheet, at, input)))
            .collect();
        let inverse = self.book.apply_inputs(&inputs);
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            edits: inverse,
            ..Change::at(view)
        });
        for (name, scope, definition) in names {
            // Moved references always make a valid definition.
            let _ = self.define_name(&name, scope, &definition);
        }
        (self.anchor, self.extent, self.active, self.tab_origin) = kept;
        self.merge_changes_since(undo_len);
        // In the one step now pushed: what the cut and paste did to charts
        // and links is replaced by what the shift does to them.
        self.shift_cells_in_charts(drawings, &edit, lanes, undo_len);
        if moved.is_ok() && self.refusal_count() == refusals {
            self.shift_links_in_lanes(links, undo_len, &edit, lanes);
        }
        moved.map_err(|_| "The cells can't move there")
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, SheetProtection, ShiftError};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    fn excel_oracle(file: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle")
            .join(file)
    }

    fn sorted(ranges: &[CellRange]) -> Vec<CellRange> {
        let mut r = ranges.to_vec();
        r.sort_by_key(|r| (r.start.row, r.start.col, r.end.row, r.end.col));
        r
    }

    /// Every sheet's cells (inputs and what they show), the tables, names,
    /// conditional formats, validation, editable ranges and merged cells,
    /// each in an order of its own so that Excel's order does not count.
    fn summary(book: &Book) -> Vec<String> {
        let mut out = Vec::new();
        for sheet in book.sheet_ids() {
            let name = book.sheet_name(sheet).to_owned();
            if let Some(used) = book.used_range(sheet) {
                for (at, input) in book.inputs_in(sheet, used) {
                    let shown = book.display(sheet, at).unwrap_or_default();
                    out.push(format!("{name}!{at} {input} = {shown}"));
                }
            }
            let mut rules: Vec<String> = book
                .conditional_rules(sheet)
                .iter()
                .map(|r| format!("{name} rule {:?} {:?}", sorted(&r.ranges), r.rule))
                .collect();
            rules.sort();
            out.extend(rules);
            let mut rules: Vec<String> = book
                .validations(sheet)
                .iter()
                .map(|v| {
                    let ranges = sorted(v.ranges());
                    let corner = CellRef::new(
                        ranges.iter().map(|r| r.start.row).min().unwrap(),
                        ranges.iter().map(|r| r.start.col).min().unwrap(),
                    );
                    let rule = v.validation_for(corner);
                    format!("{name} validation {ranges:?} {rule:?}")
                })
                .collect();
            rules.sort();
            out.extend(rules);
            for p in book.protected_ranges(sheet) {
                out.push(format!(
                    "{name} editable {} {:?}",
                    p.name,
                    sorted(&p.ranges)
                ));
            }
            out.push(format!("{name} merged {:?}", sorted(book.merges(sheet))));
        }
        for t in book.tables() {
            let columns: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
            out.push(format!("table {} {:?} {columns:?}", t.name, t.range));
        }
        let mut names: Vec<String> = book
            .names()
            .iter()
            .map(|n| format!("name {} {}", n.name(), n.formula()))
            .collect();
        names.sort();
        out.extend(names);
        out
    }

    /// `file` after selecting `band` and inserting or deleting its cells.
    fn shifted(file: &str, band: CellRange, insert: bool, axis: Axis) -> GridState {
        let book = zcel_io::load(&excel_oracle(file)).unwrap().book;
        let data = book.sheet_by_name("Data").unwrap();
        let mut s = GridState::new(book);
        s.switch_sheet(data);
        s.select(band.start, false);
        s.select(band.end, true);
        s.shift_cells(insert, axis).unwrap();
        s
    }

    /// The edits Excel made: source, the name of Excel's result, the cells
    /// selected, whether they were inserted, and the axis they moved on.
    const EDITS: [(&str, &str, &str, bool, Axis); 7] = [
        ("insert-cells-src.xlsx", "down", "B6:C7", true, Axis::Rows),
        ("insert-cells-src.xlsx", "right", "B6:C7", true, Axis::Cols),
        ("insert-cells-src.xlsx", "up", "B6:C7", false, Axis::Rows),
        ("insert-cells-src.xlsx", "left", "B6:C7", false, Axis::Cols),
        (
            "insert-cells-table-src.xlsx",
            "table-up",
            "B6:B7",
            false,
            Axis::Rows,
        ),
        (
            "insert-cells-table-src.xlsx",
            "table-left",
            "F5:F6",
            false,
            Axis::Cols,
        ),
        (
            "insert-cells-table-src.xlsx",
            "table-right",
            "F4:F7",
            true,
            Axis::Cols,
        ),
    ];

    fn band(text: &str) -> CellRange {
        let (a, b) = text.split_once(':').unwrap();
        range(a, b)
    }

    /// Insert Cells and Delete Cells as Excel 365 for Windows did them
    /// (`Range.Insert` and `Range.Delete`, which its dialogs run;
    /// `tools/oracle/windows/make-insert-cells.ps1`): on a sheet whose
    /// cells B6:C7 are read by formulas on two sheets and by names, lie
    /// under conditional formats, validation and editable ranges, with
    /// merged cells and tables past them; and inside tables, where Excel
    /// widens a deletion to the table and adds columns to it. zcel's edits
    /// leave the same cells, formulas, values, rules, ranges, merged cells,
    /// tables and names as Excel's, rule for rule.
    #[test]
    fn inserting_and_deleting_cells_moves_what_follows_them_as_excel_does() {
        for (source, name, cells, insert, axis) in EDITS {
            let s = shifted(source, band(cells), insert, axis);
            let excel = zcel_io::load(&excel_oracle(&format!("insert-cells-{name}.xlsx")))
                .unwrap()
                .book;
            let (ours, theirs) = (summary(&s.book), summary(&excel));
            let missing: Vec<&String> = theirs.iter().filter(|l| !ours.contains(l)).collect();
            let extra: Vec<&String> = ours.iter().filter(|l| !theirs.contains(l)).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{name}: Excel has {missing:#?}\nzcel has {extra:#?}"
            );
        }
    }

    #[test]
    fn inserting_and_deleting_cells_undoes_and_redoes_as_one_step() {
        for (source, _, cells, insert, axis) in EDITS {
            let book = zcel_io::load(&excel_oracle(source)).unwrap().book;
            let before = summary(&book);
            let mut s = shifted(source, band(cells), insert, axis);
            let after = summary(&s.book);
            assert_ne!(after, before, "{source} {cells}");
            s.undo();
            assert_eq!(summary(&s.book), before, "{source} {cells}");
            s.redo();
            assert_eq!(summary(&s.book), after, "{source} {cells}");
        }
    }

    #[test]
    fn cells_moving_part_of_a_table_or_merged_cell_or_on_a_protected_sheet_are_refused() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        for (cell, input) in [("B2", "a"), ("C2", "b"), ("B3", "1"), ("C3", "2")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.insert_table(range("B2", "C3"), true).unwrap();
        let refused = |s: &mut GridState, a: &str, b: &str, insert: bool, axis: Axis| {
            s.select(at(a), false);
            s.select(at(b), true);
            s.shift_cells(insert, axis).unwrap_err()
        };
        // Moving part of the table, or deleting its header row.
        let table = ShiftError::Table.message();
        assert_eq!(refused(&mut s, "C1", "C1", true, Axis::Rows), table);
        assert_eq!(refused(&mut s, "B2", "C2", false, Axis::Rows), table);
        // A merged cell across the moving cells' edge.
        s.book.merge(sheet, range("E5", "F5")).unwrap();
        let merged = ShiftError::Merged.message();
        assert_eq!(refused(&mut s, "E1", "E1", true, Axis::Rows), merged);
        s.book
            .set_sheet_protection(sheet, Some(SheetProtection::default()));
        assert!(refused(&mut s, "H1", "H1", true, Axis::Rows).contains("protected"));
        assert_eq!(s.input(at("B3")).as_deref(), Some("1"));
    }

    /// Writes zcel's saves of the edits compared with Excel's above into
    /// `ZCEL_ORACLE_DIR/zcel`, for `tools/oracle/windows/open-check.ps1`.
    #[test]
    #[ignore = "writes files under ZCEL_ORACLE_DIR"]
    fn write_insert_cells_files_for_excel() {
        let dir = std::path::PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").unwrap()).join("zcel");
        std::fs::create_dir_all(&dir).unwrap();
        for (source, name, cells, insert, axis) in EDITS {
            let s = shifted(source, band(cells), insert, axis);
            let sheet = s.sheet();
            let out = dir.join(format!("insert-cells-{name}.xlsx"));
            zcel_io::save_as(&s.book, sheet, &out, Some(&excel_oracle(source))).unwrap();
            let new = dir.join(format!("insert-cells-{name}-new.xlsx"));
            zcel_io::save(&s.book, sheet, &new).unwrap();
        }
        println!("wrote {}", dir.display());
    }
}
