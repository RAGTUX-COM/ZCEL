//! Insert Cells and Delete Cells (Shift Down, Right, Up and Left), and the
//! cells a table's new header, totals or data row moves down: the cells
//! move by a cut and paste that leaves references alone, and the rest
//! follows them as [`Book::plan_shift_cells`] works it out. Each is one
//! undoable step.
//!
//! [`Book::plan_shift_cells`]: zcel_core::Book::plan_shift_cells

use zcel_core::{
    Axis, Borders, CellRange, CellRef, CellStyle, Inserted, NumberFormat, ShiftCells, StylePatch,
};

use super::data::DataStep;
use super::drawings::DrawingStep;
use super::links::LinkStep;
use super::notes::NoteStep;
use super::styling::FormatLayers;
use super::validation::ValidationStep;
use super::{Change, FormatStep, GridState};

const PROTECTED: &str = "Cells can't be inserted or deleted on a protected sheet";
const REFUSED: &str = "The cells can't move there";

impl GridState {
    /// Insert or Delete with whole rows or columns selected: they go in or
    /// out. Repeated where cells are selected it is those cells that do,
    /// and the ones beside them move the way the lines did, as Excel's
    /// Repeat has it (`tools/oracle/windows/repeat.ps1`).
    pub fn edit_whole_lines(&mut self, insert: bool) -> Result<(), String> {
        let axis = match self.whole_lines() {
            (true, false) => Axis::Cols,
            _ => Axis::Rows,
        };
        self.edit_lines_or_cells(insert, axis)
    }

    fn edit_lines_or_cells(&mut self, insert: bool, axis: Axis) -> Result<(), String> {
        if let Some(result) = self.repeated(move |s| s.edit_lines_or_cells(insert, axis)) {
            return result;
        }
        if self.refuse_mixed_lines() {
            return Ok(());
        }
        let axis = match self.whole_lines() {
            (false, false) => {
                return self.shift_cells(insert, axis).map_err(|e| e.to_owned());
            }
            (true, false) => Axis::Cols,
            _ => Axis::Rows,
        };
        let result = if insert {
            self.insert_lines(axis)
        } else {
            self.delete_lines(axis)
        };
        result.map_err(|e| e.to_string())
    }

    /// The lines Insert or Delete Sheet Rows (or Columns) takes when it is
    /// repeated: with whole lines selected those, whichever way they run.
    /// `None` once refused, with cells selected beside them.
    pub(super) fn axis_again(&mut self, axis: Axis) -> Option<Axis> {
        if !self.repeating() {
            return Some(axis);
        }
        if self.refuse_mixed_lines() {
            return None;
        }
        Some(match self.whole_lines() {
            (true, false) => Axis::Cols,
            (false, true) => Axis::Rows,
            _ => axis,
        })
    }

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
        if let Some(result) = self.repeated(move |s| s.shift_cells(insert, axis)) {
            return result;
        }
        // Moving the cells takes several steps, which put back one by one
        // would not all go.
        if !self.commit() || self.refuse_final() {
            return Ok(());
        }
        // Every sheet of a group, as in Excel.
        let mut result = Ok(());
        let each = |s: &mut Self| {
            result = s.shift_cells(insert, axis);
            result.is_ok()
        };
        if self.over_group_while(each) {
            return result;
        }
        // Several areas: each one's cells, the last first so that every
        // area is where it was when its turn comes. Areas that share
        // cells are refused, as in Excel, and so are whole lines selected
        // along with cells.
        if self.spreads() {
            let mut areas = self.areas();
            let whole = |a: &CellRange| a.is_whole_rows() || a.is_whole_columns();
            if areas.iter().any(whole) {
                if !areas.iter().all(CellRange::is_whole_rows)
                    && !areas.iter().all(CellRange::is_whole_columns)
                {
                    return Err(super::MULTIPLE_SELECTIONS);
                }
            } else {
                if super::areas::overlapping(&areas) {
                    return Err(super::OVERLAPPING_SELECTIONS);
                }
                areas.sort_by_key(|a| {
                    std::cmp::Reverse(match axis {
                        Axis::Rows => (a.start.row, a.start.col),
                        Axis::Cols => (a.start.col, a.start.row),
                    })
                });
                let mut result = Ok(());
                self.over_these(areas, |s| {
                    result = s.shift_cells(insert, axis);
                    result.is_ok()
                });
                return result;
            }
        }
        let (whole_cols, whole_rows) = self.whole_lines();
        if !whole_rows && !whole_cols && self.shown_areas().is_some() {
            return Err(super::past_filter::FILTERED_CELLS);
        }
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
            return Err(PROTECTED);
        }
        let band = self.selection();
        let plan = self
            .book
            .plan_shift_cells(self.sheet, band, axis, insert, Inserted::Grow)
            .map_err(|e| e.message())?;
        let undo_len = self.undo_len();
        self.apply_shift(plan)?;
        if insert {
            self.format_inserted(band, axis);
        }
        if insert && axis == Axis::Rows {
            self.fill_new_rows(band, undo_len);
        }
        Ok(())
    }

    /// Gives the cells Insert Cells made the format of the cell above
    /// them (Shift Down) or to their left (Shift Right), without its
    /// borders, as Excel does; in the first row or column they are
    /// plain. Part of the step that inserted them, whose undo puts the
    /// sheet's formats back.
    fn format_inserted(&mut self, band: CellRange, axis: Axis) {
        let sheet = self.sheet;
        let (first, last) = match axis {
            Axis::Rows => (band.start.col, band.end.col),
            Axis::Cols => (band.start.row, band.end.row),
        };
        for lane in first..=last {
            let (from, cells) = match axis {
                Axis::Rows => {
                    let cell = |row| CellRef::new(row, lane);
                    (
                        band.start.row.checked_sub(1).map(cell),
                        CellRange::new(cell(band.start.row), cell(band.end.row)),
                    )
                }
                Axis::Cols => {
                    let cell = |col| CellRef::new(lane, col);
                    (
                        band.start.col.checked_sub(1).map(cell),
                        CellRange::new(cell(band.start.col), cell(band.end.col)),
                    )
                }
            };
            let style = from.map(|from| CellStyle {
                borders: Borders::default(),
                ..self.book.style_at(sheet, from)
            });
            let patch = StylePatch::from_style(style.unwrap_or_default());
            self.book.set_style(sheet, cells, patch);
            let format = from.and_then(|from| self.book.format_at(sheet, from).cloned());
            self.book
                .set_format(sheet, cells, format.unwrap_or_else(NumberFormat::general));
        }
        self.revision += 1;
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
    /// Hyperlinks in the moving lanes, the cells watched there and the
    /// ranges charts read follow the cells as Excel moves them (see
    /// [`zcel_core::Book::shift_links_in_lanes`] and
    /// [`zcel_core::Book::shift_cells_in_charts`]), not as the cut and
    /// paste that moves the cells would. The selection is kept.
    fn apply_shift(&mut self, plan: ShiftCells) -> Result<(), &'static str> {
        if let Some(reason) = self.final_reason() {
            return Err(reason);
        }
        if self.book.active_protection(plan.sheet).is_some() {
            return Err(PROTECTED);
        }
        // Any part of it refused, all of it is put back.
        let mut result = Ok(());
        let done = self.one_step(|s| {
            result = s.carry_out_shift(plan);
            result.is_ok()
        });
        result.and_then(|()| done.then_some(()).ok_or(REFUSED))
    }

    /// [`GridState::apply_shift`], stopping where it is refused.
    fn carry_out_shift(&mut self, plan: ShiftCells) -> Result<(), &'static str> {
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
        self.book
            .check_data_table_shift(sheet, (!insert).then_some(band), block)
            .map_err(|e| e.message())?;
        let undo_len = self.undo_len();
        let kept = (self.anchor, self.extent, self.active, self.tab_origin);
        // Everything the plan replaces, as it was, in the first step: undo
        // puts back the first step's layers, rules and tables.
        let view = self.view();
        let layers = FormatLayers::capture(&self.book, sheet);
        let rules = ValidationStep::capture(self);
        let before = self.tables_undo();
        let (links, drawings) = (LinkStep::capture(self), DrawingStep::capture(self));
        let watches = self.watches_as_they_are();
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
        let data_tables = (!self.book.data_tables(sheet).is_empty())
            .then(|| super::data_tables::DataTablesStep::capture(&self.book, sheet));
        self.push_change(Change {
            formats: Some(FormatStep::Layers(layers)),
            validation: Some(rules),
            data: Some(DataStep::Tables(Box::new(before))),
            data_tables,
            ..Change::at(view)
        });
        if !insert {
            // A data table reading a deleted cell is left without it.
            self.book.delete_data_table_inputs(sheet, band);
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
        let inverse = self.book.restore_inputs(&inputs);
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
            for (on, had) in watches.iter().filter(|(on, _)| *on == sheet) {
                self.book.set_watches(*on, had.clone());
            }
            self.book.shift_watches_in_lanes(sheet, &edit, lanes);
            self.record_watches_since(watches, undo_len);
        }
        moved.map_err(|_| REFUSED)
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

    /// Refused, a shift leaves everything as it was: a table's column,
    /// the rules under it and what charts read, which are not cells.
    #[test]
    fn a_final_or_protected_book_keeps_its_tables_and_rules() {
        use crate::state::TableOption;
        type Command = fn(&mut GridState) -> Result<(), &'static str>;
        let commands: [(&str, Command); 5] = [
            ("delete cells", |s| s.shift_cells(false, Axis::Cols)),
            ("insert cells", |s| s.shift_cells(true, Axis::Cols)),
            ("totals row", |s| {
                s.toggle_table_option(TableOption::TotalRow)
            }),
            ("new row", |s| {
                let name = s.active_table().unwrap().name.clone();
                s.add_table_row(&name)
            }),
            ("plain cells", |s| {
                s.select(at("H20"), false);
                s.shift_cells(true, Axis::Rows)
            }),
        ];
        for (name, command) in commands {
            for protected in [false, true] {
                let book = zcel_io::load(&excel_oracle("insert-cells-table-src.xlsx"));
                let mut s = GridState::new(book.unwrap().book);
                let table = s.book.tables()[0].clone();
                s.switch_sheet(table.sheet);
                s.select(table.range.start, false);
                if protected {
                    s.protect_sheet(SheetProtection::default(), "");
                } else {
                    s.set_final(true);
                }
                let (before, steps) = (summary(&s.book), s.undo_len());
                let result = command(&mut s);
                let refused = result.is_err() || s.take_refusal().is_some();
                assert!(refused, "{name}, protected: {protected}");
                assert_eq!(summary(&s.book), before, "{name}, protected: {protected}");
                assert_eq!(s.undo_len(), steps, "{name}, protected: {protected}");
            }
        }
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

    /// The sheet `tools/oracle/windows/insert-formats.ps1` sets up.
    fn formatted() -> GridState {
        use zcel_core::{Border, Color, HAlign, NumberFormat, StylePatch};
        let mut s = GridState::new(Book::new());
        for row in 0..6 {
            for col in 0..5 {
                let value = (row + 1) * 10 + col + 1;
                s.set_cell(CellRef::new(row, col), &value.to_string())
                    .unwrap();
            }
        }
        let sheet = s.sheet();
        let cell = |at: &str| CellRange::single(at.parse().unwrap());
        let fill = |hex: &str| StylePatch {
            fill: Some(Color::from_hex(hex)),
            ..StylePatch::default()
        };
        let mut set = |at: &str, patch: StylePatch| {
            s.book.set_style(sheet, cell(at), patch);
        };
        set(
            "B2",
            StylePatch {
                bold: Some(true),
                bottom: Some(Some(Border::thin())),
                right: Some(Some(Border::thin())),
                ..fill("FFFF00")
            },
        );
        set(
            "C2",
            StylePatch {
                italic: Some(true),
                h_align: Some(HAlign::Center),
                ..fill("00FF00")
            },
        );
        set("A3", fill("FF0000"));
        set(
            "A4",
            StylePatch {
                unlocked: Some(true),
                ..fill("0000FF")
            },
        );
        set("B3", fill("FF00FF"));
        set("C4", fill("00FFFF"));
        set("D3", fill("800000"));
        s.book
            .set_format(sheet, cell("B2"), NumberFormat::new("0.00"));
        s.book
            .set_format(sheet, cell("A3"), NumberFormat::new("0%"));
        s
    }

    /// A cell's format as `insert-formats.txt` writes it.
    fn format_of(s: &GridState, at: CellRef) -> String {
        use zcel_core::{Color, HAlign, Side};
        let style = s.book.style_at(s.sheet(), at);
        let mut parts = Vec::new();
        if style.bold {
            parts.push("bold".to_owned());
        }
        if style.italic {
            parts.push("italic".to_owned());
        }
        if let Some(fill) = style.fill {
            let known = [
                "FFFF00", "00FF00", "FF0000", "0000FF", "FF00FF", "00FFFF", "800000",
            ];
            let same = known
                .into_iter()
                .find(|hex| Color::from_hex(hex) == Some(fill));
            let hex = same.unwrap_or("another");
            parts.push(format!("fill {hex}"));
        }
        if let Some(format) = s.format_at(at) {
            parts.push(format.code().to_owned());
        }
        if style.h_align == HAlign::Center {
            parts.push("center".to_owned());
        }
        if style.unlocked {
            parts.push("unlocked".to_owned());
        }
        // A side has a line when the cell or the one across it has.
        let line = |cell: Option<CellRef>, side: Side| {
            cell.is_some_and(|c| s.book.style_at(s.sheet(), c).borders.get(side).is_some())
        };
        let sides: Vec<&str> = [
            (
                "left",
                line(Some(at), Side::Left)
                    || line(
                        at.col.checked_sub(1).map(|c| CellRef::new(at.row, c)),
                        Side::Right,
                    ),
            ),
            (
                "bottom",
                line(Some(at), Side::Bottom)
                    || line(Some(CellRef::new(at.row + 1, at.col)), Side::Top),
            ),
            (
                "right",
                line(Some(at), Side::Right)
                    || line(Some(CellRef::new(at.row, at.col + 1)), Side::Left),
            ),
        ]
        .into_iter()
        .filter_map(|(name, has)| has.then_some(name))
        .collect();
        if !sides.is_empty() {
            parts.push(format!("borders {}", sides.join("+")));
        }
        if parts.is_empty() {
            parts.push("plain".to_owned());
        }
        format!("{at}={}", parts.join(","))
    }

    /// `Range.Insert` in Excel, case by case
    /// (`tools/oracle/windows/insert-formats.ps1`): the cells made take
    /// the format of the cell above or to the left, without its borders.
    #[test]
    fn inserted_cells_take_the_format_excel_gives_them() {
        let text = include_str!("../../../zcel_core/tests/oracle/insert-formats.txt");
        let mut cases = 0;
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            cases += 1;
            let (case, expected) = line.split_once(" => ").unwrap();
            let (way, cells) = case.split_once(' ').unwrap();
            let (first, last) = cells.split_once(':').unwrap_or((cells, cells));
            let mut s = formatted();
            let before: Vec<String> = ["B2", "B3", "C4", "A4"]
                .iter()
                .map(|c| format_of(&s, at(c)))
                .collect();
            s.select(at(first), false);
            s.select(at(last), true);
            let axis = if way == "down" {
                Axis::Rows
            } else {
                Axis::Cols
            };
            s.shift_cells(true, axis).unwrap();
            let band = range(first, last);
            let got: Vec<String> = (band.start.row..=band.end.row)
                .flat_map(|row| (band.start.col..=band.end.col).map(move |col| (row, col)))
                .map(|(row, col)| format_of(&s, CellRef::new(row, col)))
                .collect();
            assert_eq!(got.join(" "), expected, "{case}");
            // One step: undo puts every format back where it was.
            s.undo();
            let after: Vec<String> = ["B2", "B3", "C4", "A4"]
                .iter()
                .map(|c| format_of(&s, at(c)))
                .collect();
            assert_eq!(after, before, "{case}, undone");
            assert_eq!(s.input(at("B3")).as_deref(), Some("32"), "{case}, undone");
        }
        assert_eq!(cases, 12);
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

    /// A book with a sheet called Data shown, as Excel names the sheet in
    /// `Data!#REF!`.
    fn data_sheet() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.rename_sheet(sheet, "Data").unwrap();
        GridState::new(book)
    }

    fn pick(s: &mut GridState, a: &str, b: &str) {
        s.select(at(a), false);
        s.select(at(b), true);
    }

    /// The links of the sheet shown, as `range->host`, sorted.
    fn links(s: &GridState) -> Vec<String> {
        let mut out: Vec<String> = s
            .book
            .hyperlinks(s.sheet())
            .iter()
            .map(|(r, l)| {
                let host = l.target.address();
                let host = host.trim_start_matches("https://").trim_end_matches('/');
                format!("{}:{}->{host}", r.start, r.end)
            })
            .collect();
        out.sort();
        out
    }

    /// Insert and Delete Cells, down, up, right and left, move the links
    /// wholly in the moving lanes as whole lines would (growing over cells
    /// inserted inside them and shrinking by cells deleted from them,
    /// those all deleted going) and leave the links reaching out of the
    /// lanes, as Excel does; each undoes with the cells in one step.
    #[test]
    fn inserting_and_deleting_cells_moves_shrinks_and_grows_links_in_their_lanes() {
        let mut s = data_sheet();
        for (a, b, host) in [
            ("B3", "B4", "b"),
            ("B8", "B8", "gone"),
            ("A6", "B6", "across"),
            ("D2", "E2", "row"),
        ] {
            pick(&mut s, a, b);
            s.set_hyperlink(&format!("https://{host}/"), None).unwrap();
        }
        let was = links(&s);
        let cases: [(&str, &str, bool, Axis, &[&str]); 4] = [
            // Shift Down inside B3:B4 grows it; A6:B6 reaches out, stays.
            (
                "B4",
                "B4",
                true,
                Axis::Rows,
                &["A6:B6->across", "B3:B5->b", "B9:B9->gone", "D2:E2->row"],
            ),
            // Shift Up takes B8's link and shrinks B3:B4.
            (
                "B4",
                "B8",
                false,
                Axis::Rows,
                &["A6:B6->across", "B3:B3->b", "D2:E2->row"],
            ),
            // Shift Right moves D2:E2 along its row.
            (
                "C2",
                "C2",
                true,
                Axis::Cols,
                &["A6:B6->across", "B3:B4->b", "B8:B8->gone", "E2:F2->row"],
            ),
            // Shift Left over part of it shrinks it.
            (
                "D2",
                "D2",
                false,
                Axis::Cols,
                &["A6:B6->across", "B3:B4->b", "B8:B8->gone", "D2:D2->row"],
            ),
        ];
        for (a, b, insert, axis, want) in cases {
            pick(&mut s, a, b);
            s.shift_cells(insert, axis).unwrap();
            assert_eq!(links(&s), want, "{a}:{b} {insert} {axis:?}");
            s.undo();
            assert_eq!(links(&s), was, "{a}:{b} {insert} {axis:?} undone");
        }
    }

    /// The ranges a chart reads move with Insert and Delete Cells as
    /// formulas do: they move, grow and shrink, and one whose cells are
    /// all deleted becomes `Data!#REF!`, keeping its sheet as Excel does.
    /// Each undoes in the step that moved the cells.
    #[test]
    fn chart_ranges_follow_inserted_and_deleted_cells_and_undo_with_them() {
        use zcel_core::DrawingKind;
        use zcel_core::chart::ChartType;
        let mut s = data_sheet();
        for (cell, text) in [
            ("A1", "Month"),
            ("B1", "North"),
            ("A2", "Jan"),
            ("B2", "1"),
            ("A3", "Feb"),
            ("B3", "2"),
            ("A4", "Mar"),
            ("B4", "3"),
        ] {
            s.set_cell(at(cell), text).unwrap();
        }
        pick(&mut s, "A1", "B4");
        s.insert_chart(ChartType::Column).unwrap();
        let id = s.selected_chart().unwrap().0;
        let series = |s: &GridState| match &s.book.drawing(s.sheet(), id).unwrap().kind {
            DrawingKind::Chart(c) => {
                let series = &c.plots[0].series[0];
                let categories = series.categories.as_ref().and_then(|r| r.formula.clone());
                let values = series.values.as_ref().and_then(|r| r.formula.clone());
                (categories.unwrap_or_default(), values.unwrap_or_default())
            }
            _ => unreachable!(),
        };
        let was = series(&s);
        assert_eq!(
            was,
            ("Data!$A$2:$A$4".to_owned(), "Data!$B$2:$B$4".to_owned())
        );
        let cases = [
            // Shift Right in the rows read moves both ranges along.
            (
                "A1",
                "A4",
                true,
                Axis::Cols,
                "Data!$B$2:$B$4",
                "Data!$C$2:$C$4",
            ),
            // Shift Down inside them grows both.
            (
                "A3",
                "B3",
                true,
                Axis::Rows,
                "Data!$A$2:$A$5",
                "Data!$B$2:$B$5",
            ),
            // Shift Up of a value shrinks the values only.
            (
                "B3",
                "B3",
                false,
                Axis::Rows,
                "Data!$A$2:$A$4",
                "Data!$B$2:$B$3",
            ),
            // Shift Left over all of the values: they are lost, keeping
            // their sheet, and the categories stay.
            (
                "B1",
                "B4",
                false,
                Axis::Cols,
                "Data!$A$2:$A$4",
                "Data!#REF!",
            ),
        ];
        for (a, b, insert, axis, categories, values) in cases {
            pick(&mut s, a, b);
            s.shift_cells(insert, axis).unwrap();
            assert_eq!(
                series(&s),
                (categories.to_owned(), values.to_owned()),
                "{a}:{b} {insert} {axis:?}"
            );
            s.undo();
            assert_eq!(series(&s), was, "{a}:{b} {insert} {axis:?} undone");
            assert_eq!(s.input(at("B3")).as_deref(), Some("2"));
        }
    }

    /// Formulas zcel keeps unparsed (a range chain, a range with a sheet on
    /// both ends) are rewritten by Insert and Delete Cells as Excel
    /// rewrites them, stay kept with their values, move with their cells,
    /// and undo in the same step.
    #[test]
    fn inserting_and_deleting_cells_rewrites_kept_formulas_and_undoes() {
        use zcel_core::{CellInput, CellValue, KeptFormula, SheetId};
        let mut s = data_sheet();
        let data = s.sheet();
        let other = s.book.add_sheet(Some("Other"), None).unwrap();
        let keep = |s: &mut GridState, sheet: SheetId, cell: &str, formula: &str| {
            let kept = KeptFormula {
                formula: formula.to_owned(),
                value: CellValue::Number(5.),
                array: None,
                dynamic: false,
            };
            s.book
                .apply_inputs(&[(sheet, at(cell), CellInput::Kept(kept))]);
        };
        keep(&mut s, data, "A5", "SUM(B1:C1:D1)");
        keep(&mut s, data, "B4", "SUM(B2:B3:C2)");
        keep(&mut s, other, "A1", "SUM(Data!B1:Data!C1)");
        let kept = |s: &GridState, sheet: SheetId, cell: &str| {
            s.book
                .kept_formula(sheet, at(cell))
                .map(|k| (k.formula.clone(), k.value.clone()))
        };
        let k = |text: &str| Some((text.to_owned(), CellValue::Number(5.)));

        // Shift Right in row 1 moves the chain along.
        pick(&mut s, "A1", "A1");
        s.shift_cells(true, Axis::Cols).unwrap();
        assert_eq!(kept(&s, data, "A5"), k("SUM(C1:D1:E1)"));
        assert_eq!(kept(&s, other, "A1"), k("SUM(Data!C1:Data!D1)"));
        s.undo();
        assert_eq!(kept(&s, data, "A5"), k("SUM(B1:C1:D1)"));
        assert_eq!(kept(&s, other, "A1"), k("SUM(Data!B1:Data!C1)"));

        // Shift Left over B1: its reference is lost, keeping its sheet.
        pick(&mut s, "B1", "B1");
        s.shift_cells(false, Axis::Cols).unwrap();
        assert_eq!(kept(&s, other, "A1"), k("SUM(Data!#REF!:Data!B1)"));
        s.undo();
        assert_eq!(kept(&s, other, "A1"), k("SUM(Data!B1:Data!C1)"));

        // Shift Up in column B moves the kept formula in B4 itself, and
        // the references it has in the column.
        pick(&mut s, "B1", "B1");
        s.shift_cells(false, Axis::Rows).unwrap();
        assert_eq!(kept(&s, data, "B4"), None);
        assert_eq!(kept(&s, data, "B3"), k("SUM(B1:B2:C2)"));
        s.undo();
        assert_eq!(kept(&s, data, "B3"), None);
        assert_eq!(kept(&s, data, "B4"), k("SUM(B2:B3:C2)"));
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
