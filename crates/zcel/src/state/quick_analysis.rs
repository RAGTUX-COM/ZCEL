//! Quick Analysis on the grid: what [`zcel_core::quick_analysis`] offers for
//! the selection, done with the commands there are, each as one undoable
//! step. What each choice makes was read from Excel
//! (`tools/oracle/windows/quick-analysis.ps1`).

use zcel_core::conditional::DataBar;
use zcel_core::formula::quote_sheet_name;
use zcel_core::quick_analysis::{QuickBlock, QuickFormat, QuickTotal, QuickTotals};
use zcel_core::{
    CellInput, CellRange, CellRef, Color, IconSet, IconStyle, MAX_COLS, NumberFormat, Rule,
    ScalePoint, Sparkline, SparklineGroup, SparklineKind, StylePatch, Table, Threshold,
    ThresholdKind, TimePeriod,
};

use super::GridState;

/// A choice that is made at once. The others open a dialog, which the
/// window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickChoice {
    Format(QuickFormat),
    /// One of the charts recommended for the cells, by its place.
    Chart(usize),
    Total {
        total: QuickTotal,
        right: bool,
    },
    Table,
    PivotTable,
    Sparklines(SparklineKind),
}

const NOTHING: &str = "Select two or more cells with data first";
const NO_ROOM: &str = "There is no room for that at the sheet's edge";
/// The colours of Excel's first data bar, of its scale from red over white
/// to green, and of what a rule picks out.
const BAR: Color = Color::rgb(0x638EC6);
const SCALE: [Color; 3] = [
    Color::rgb(0xF8696B),
    Color::rgb(0xFCFCFF),
    Color::rgb(0x63BE7B),
];

/// Light red fill with dark red text.
fn picked_out() -> StylePatch {
    StylePatch {
        fill: Some(Some(Color::rgb(0xFFC7CE))),
        font_color: Some(Some(Color::rgb(0x9C0006))),
        ..StylePatch::default()
    }
}

/// The rule `format` adds; none for the ones that ask for something first
/// and for the one that takes rules away.
fn rule(format: QuickFormat) -> Option<Rule> {
    Some(match format {
        // Unlike the bars of the Data Bars menu it has one colour and no
        // border.
        QuickFormat::DataBars => Rule::DataBar(DataBar {
            gradient: false,
            border_color: None,
            negative_border_color: None,
            ..DataBar::excel(BAR)
        }),
        QuickFormat::ColorScale => {
            let ends = [
                Threshold::min(),
                Threshold::new(ThresholdKind::Percentile, "50"),
                Threshold::max(),
            ];
            let points = ends.into_iter().zip(SCALE);
            Rule::ColorScale(
                points
                    .map(|(threshold, color)| ScalePoint { threshold, color })
                    .collect(),
            )
        }
        QuickFormat::IconSet => Rule::IconSet(IconSet::new(IconStyle::Arrows3)),
        QuickFormat::TopTenPercent => Rule::Top {
            bottom: false,
            percent: true,
            rank: 10,
        },
        QuickFormat::Duplicates => Rule::Duplicates { unique: false },
        QuickFormat::Unique => Rule::Duplicates { unique: true },
        QuickFormat::LastMonth => Rule::TimePeriod(TimePeriod::LastMonth),
        QuickFormat::LastWeek => Rule::TimePeriod(TimePeriod::LastWeek),
        QuickFormat::Yesterday => Rule::TimePeriod(TimePeriod::Yesterday),
        QuickFormat::GreaterThan
        | QuickFormat::LessThan
        | QuickFormat::EqualTo
        | QuickFormat::TextContains
        | QuickFormat::Clear => return None,
    })
}

/// The cells of `range`, a row or a column.
fn each(range: CellRange) -> impl Iterator<Item = CellRef> {
    let cols = range.start.col..=range.end.col;
    (range.start.row..=range.end.row)
        .flat_map(move |row| cols.clone().map(move |col| CellRef::new(row, col)))
}

impl GridState {
    /// The cells Quick Analysis is about: the selection, or the block of
    /// data around a cell alone. `None` where Excel has none: with several
    /// areas, merged cells, a drawing selected or a protected sheet.
    fn quick_range(&self) -> Option<CellRange> {
        if self.several_areas()
            || !self.group_others().is_empty()
            || self.editor.is_some()
            || self.selected_drawing().is_some()
            || self.book.active_protection(self.sheet).is_some()
        {
            return None;
        }
        let range = match self.selection_is_cell() {
            true => self.book.current_region(self.sheet, self.active),
            false => self.selection(),
        };
        let merged = self.book.merges_in(self.sheet, range).next().is_some();
        (!merged && QuickBlock::is_offered(&self.book, self.sheet, range)).then_some(range)
    }

    /// The cells at whose corner the button of Quick Analysis is. A cell
    /// alone has none: there the key opens it.
    pub fn quick_button_at(&self) -> Option<CellRange> {
        (!self.selection_is_cell())
            .then(|| self.quick_range())
            .flatten()
    }

    /// What Quick Analysis finds in the selection.
    pub fn quick_block(&self) -> Option<QuickBlock> {
        QuickBlock::of(&self.book, self.sheet, self.quick_range()?)
    }

    /// Selects the block Quick Analysis is about, as Excel does when it is
    /// opened from a cell alone.
    pub fn select_quick_block(&mut self) {
        if let Some(range) = self.quick_range()
            && self.selection_is_cell()
        {
            self.select_block(range);
        }
    }

    fn select_block(&mut self, range: CellRange) {
        self.select_alone(range.start);
        self.select(range.end, true);
    }

    /// Has the selection be what the rules of Quick Analysis go on: the
    /// block without its headings.
    pub fn select_quick_body(&mut self) {
        if let Some(block) = self.quick_block() {
            self.select_block(block.body());
        }
    }

    /// Does `choice` to the selection, as one undoable step.
    pub fn quick_analysis(&mut self, choice: QuickChoice) -> Result<(), String> {
        // Charts and PivotTables are not made again.
        if !matches!(choice, QuickChoice::Chart(_) | QuickChoice::PivotTable)
            && let Some(done) = self.repeated(move |s| s.quick_analysis(choice))
        {
            return done;
        }
        if !self.commit() {
            return Ok(());
        }
        let block = self.quick_block().ok_or(NOTHING)?;
        let mut result = Ok(());
        self.one_step(|s| {
            result = s.do_quick(choice, &block);
            result.is_ok()
        });
        result
    }

    fn do_quick(&mut self, choice: QuickChoice, block: &QuickBlock) -> Result<(), String> {
        self.select_block(block.range);
        match choice {
            QuickChoice::Format(QuickFormat::Clear) => {
                self.clear_conditional_rules(false);
                Ok(())
            }
            QuickChoice::Format(format) => {
                self.select_block(block.body());
                match rule(format) {
                    Some(rule) => {
                        let look = match rule.has_format() {
                            true => picked_out(),
                            false => StylePatch::default(),
                        };
                        self.add_conditional_rule(rule, look, false)
                    }
                    None => Ok(()),
                }
            }
            QuickChoice::Chart(at) => {
                let charts = self.book.recommended_charts(self.sheet, &[block.range]);
                let chart = charts.into_iter().nth(at).ok_or(NOTHING)?;
                self.insert_made_chart(chart.chart).map_err(str::to_owned)
            }
            QuickChoice::Total { total, right } => self.quick_totals(block, total, right),
            QuickChoice::Table => {
                let (range, headers) = self.table_insert_scope();
                self.insert_table(range, headers)?;
                if let Some(made) = self.book.table_at(self.sheet, range.start) {
                    let made = made.range;
                    self.select_block(made);
                }
                Ok(())
            }
            QuickChoice::PivotTable => {
                let source = self.pivot_source_text();
                self.create_pivot_table(&source, None)
            }
            QuickChoice::Sparklines(kind) => self.quick_sparklines(block, kind),
        }
    }

    /// A sparkline for every row of the block, in the column right of it.
    fn quick_sparklines(&mut self, block: &QuickBlock, kind: SparklineKind) -> Result<(), String> {
        if block.only_texts() {
            return Err("There are no numbers to draw as sparklines".to_owned());
        }
        let body = block.body();
        let col = body.end.col + 1;
        if col >= MAX_COLS {
            return Err(NO_ROOM.to_owned());
        }
        let sheet = quote_sheet_name(self.book.sheet_name(self.sheet));
        let sparklines = (body.start.row..=body.end.row)
            .map(|row| {
                let cells = CellRange::new(
                    CellRef::new(row, body.start.col),
                    CellRef::new(row, body.end.col),
                );
                Sparkline {
                    at: CellRef::new(row, col),
                    formula: format!("{sheet}!{cells}"),
                }
            })
            .collect();
        let before = self.book.sparkline_snapshot();
        let group = SparklineGroup {
            sparklines,
            ..SparklineGroup::new(kind)
        };
        self.book.add_sparkline_group(self.sheet, group);
        self.record_sparklines(before);
        self.select_block(CellRange::new(
            CellRef::new(body.start.row, col),
            CellRef::new(body.end.row, col),
        ));
        Ok(())
    }

    /// Writes `total` under the block, or with `right` beside it, where it
    /// takes the place of what is there. A table gets its totals row, or
    /// one column more.
    fn quick_totals(
        &mut self,
        block: &QuickBlock,
        total: QuickTotal,
        right: bool,
    ) -> Result<(), String> {
        let (active, range) = (self.active, block.range);
        let table = self
            .book
            .table_at(self.sheet, range.start)
            .filter(|t| {
                let rows = t.header_range().into_iter().chain(t.data_range());
                let own = rows.reduce(|all, r| all.union(&r));
                own.is_some_and(|own| own.contains(range.end))
            })
            .cloned();
        let plan = block
            .plan_totals(total, right, table.as_ref())
            .ok_or(NO_ROOM)?;
        match &table {
            Some(table) if !right => self.quick_totals_row(table, &plan, total)?,
            Some(table) => {
                if plan.range.start.col > table.range.end.col {
                    let mut wider = table.range;
                    wider.end.col += 1;
                    self.resize_table_to(&table.name, wider)?;
                }
                self.put_totals(&plan, total);
            }
            None => self.put_totals(&plan, total),
        }
        self.select_block(range);
        self.active = active;
        Ok(())
    }

    /// Enters the totals in cells, bold and all in the format of the first,
    /// whatever format was there.
    fn put_totals(&mut self, plan: &QuickTotals, total: QuickTotal) {
        let sheet = self.sheet;
        let whole = plan
            .label
            .map_or(plan.range, |at| plan.range.union(&CellRange::single(at)));
        let formatted = |s: &Self, cells: CellRange| {
            each(cells).any(|at| !s.format_at(at).is_none_or(NumberFormat::is_plain_general))
        };
        if formatted(self, whole) {
            self.select_block(whole);
            self.set_number_format(NumberFormat::general());
        }
        let label = plan.label.map(|at| (at, total.label().to_owned()));
        let edits = plan.formulas.iter().cloned().chain(label);
        let edits = edits.map(|(at, text)| (sheet, at, CellInput::Typed(text)));
        self.apply_entry(edits.collect(), None);
        let format = match total {
            QuickTotal::Percent => Some(NumberFormat::new("0.00%")),
            _ => self.format_at(plan.range.start).cloned(),
        };
        let format = format.unwrap_or_else(NumberFormat::general);
        if formatted(self, plan.range) || !format.is_plain_general() {
            self.select_block(plan.range);
            self.set_number_format(format);
        }
        self.select_block(whole);
        self.set_style(StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        });
    }

    /// Gives `table` a totals row of the totals, or puts them in the one it
    /// has. Its style says how they look.
    fn quick_totals_row(
        &mut self,
        table: &Table,
        plan: &QuickTotals,
        total: QuickTotal,
    ) -> Result<(), String> {
        let sheet = self.sheet;
        let label = plan.label.map(|at| (at, total.label().to_owned()));
        if table.totals_rows > 0 {
            let edits = plan.formulas.iter().cloned().chain(label);
            let edits = edits.map(|(at, text)| (sheet, at, CellInput::Typed(text)));
            self.apply_entry(edits.collect(), None);
        } else {
            let name = table.name.as_str();
            let room = self.book.plan_totals_room(name).map_err(|e| e.message())?;
            if let Some(band) = room {
                self.insert_cells_down(band)?;
            }
            let first = table.range.start.col;
            self.change_tables(false, |book, sheet| {
                let mut t = table.clone();
                // What the row would remember is replaced by these.
                for c in &mut t.columns {
                    (c.totals_formula, c.totals_function, c.totals_label) = (None, None, None);
                }
                for (at, formula) in &plan.formulas {
                    let c = &mut t.columns[(at.col - first) as usize];
                    c.totals_function = Some("custom".to_owned());
                    c.totals_formula = formula.strip_prefix('=').map(str::to_owned);
                }
                if let Some((at, text)) = label {
                    t.columns[(at.col - first) as usize].totals_label = Some(text);
                }
                book.replace_table(name, t)?;
                let (t, inputs) = book.plan_totals_row(name, true)?;
                book.replace_table(name, t)?;
                Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
            })?;
        }
        if total == QuickTotal::Percent {
            self.select_block(plan.range);
            self.set_number_format(NumberFormat::new("0.00%"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellValue, SheetProtection};

    use super::*;

    const GRID: &str = "A1=Name B1=Jan C1=Feb A2=a B2=3 C2=8 A3=b B3=1 C3=4 A4=c B4=7 C4=2";

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap();
        CellRange::new(at(a), at(b))
    }

    fn state(cells: &str, selection: &str) -> GridState {
        let mut s = GridState::new(Book::new());
        for cell in cells.split_whitespace() {
            let (cell, input) = cell.split_once('=').unwrap();
            s.set_cell(at(cell), input).unwrap();
        }
        select(&mut s, selection);
        s
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    fn input(s: &GridState, cell: &str) -> String {
        s.input(at(cell)).unwrap_or_default().into_owned()
    }

    fn total(total: QuickTotal, right: bool) -> QuickChoice {
        QuickChoice::Total { total, right }
    }

    #[test]
    fn a_total_is_one_step_and_looks_as_excels() {
        let mut s = state(GRID, "A1:C4");
        s.book
            .set_format(s.sheet(), range("B2:B4"), NumberFormat::new("$0.00"));
        // Old formats and contents of the cells go.
        s.set_cell(at("C5"), "12%").unwrap();
        select(&mut s, "A1:C4");
        let steps = s.undo_len();
        s.quick_analysis(total(QuickTotal::Sum, false)).unwrap();
        assert_eq!(s.undo_len(), steps + 1);
        assert_eq!(input(&s, "A5"), "Sum");
        assert_eq!(input(&s, "C5"), "=SUM(C2:C4)");
        assert_eq!(s.value(at("C5")), Some(&CellValue::Number(14.)));
        assert_eq!(s.format_at(at("C5")).unwrap().code(), "$0.00");
        assert!(["A5", "B5", "C5"].iter().all(|c| s.style_at(at(c)).bold));
        assert_eq!(s.selection().to_string(), "A1:C4");
        s.undo();
        assert_eq!(input(&s, "B5"), "");
        assert_eq!(s.display(at("C5")).as_deref(), Some("12%"));
        // Bold by the table's style alone.
        assert!(!s.book.style_at(s.sheet, at("B5")).bold);
        s.redo();
        assert_eq!(s.format_at(at("C5")).unwrap().code(), "$0.00");

        s.quick_analysis(total(QuickTotal::Percent, true)).unwrap();
        assert_eq!(input(&s, "D1"), "% Total");
        assert_eq!(s.display(at("D2")).as_deref(), Some("44.00%"));
        s.quick_analysis(total(QuickTotal::Count, false)).unwrap();
        assert_eq!(s.display(at("B5")).as_deref(), Some("3"));
    }

    #[test]
    fn a_total_is_repeated_on_another_block() {
        let mut s = state(&format!("{GRID} F1=5 F2=6"), "A1:C4");
        s.quick_analysis(total(QuickTotal::Average, false)).unwrap();
        select(&mut s, "F1:F2");
        s.repeat_on_grid();
        assert_eq!(input(&s, "F3"), "=AVERAGE(F1:F2)");
    }

    #[test]
    fn a_table_gets_its_totals_row_or_a_column() {
        let mut s = state(&format!("{GRID} A5=under"), "A1:C4");
        s.quick_analysis(QuickChoice::Table).unwrap();
        let steps = s.undo_len();
        s.quick_analysis(total(QuickTotal::Percent, false)).unwrap();
        assert_eq!(s.undo_len(), steps + 1);
        let t = &s.book.tables()[0];
        assert_eq!((t.totals_rows, t.range.to_string()), (1, "A1:C5".into()));
        assert_eq!(input(&s, "A5"), "% Total");
        assert_eq!(input(&s, "A6"), "under");
        assert_eq!(
            input(&s, "B5"),
            "=SUBTOTAL(109,[Jan])/SUBTOTAL(109,Table1[[Jan]:[Feb]])"
        );
        assert_eq!(s.display(at("B5")).as_deref(), Some("44.00%"));
        assert!(!s.book.style_at(s.sheet, at("B5")).bold);
        // Another takes its place.
        s.quick_analysis(total(QuickTotal::Sum, false)).unwrap();
        assert_eq!(input(&s, "B5"), "=SUBTOTAL(109,[Jan])");
        s.undo();
        s.undo();
        assert_eq!(s.book.tables()[0].range.to_string(), "A1:C4");

        s.quick_analysis(total(QuickTotal::Sum, true)).unwrap();
        let t = &s.book.tables()[0];
        assert_eq!(t.range.to_string(), "A1:D4");
        assert_eq!(t.columns[3].name, "Sum");
        assert_eq!(input(&s, "D3"), "=SUM(Table1[@[Jan]:[Feb]])");
        assert_eq!(s.value(at("D3")), Some(&CellValue::Number(5.)));
        s.undo();
        assert_eq!(s.book.tables()[0].range.to_string(), "A1:C4");
        assert_eq!(input(&s, "D3"), "");
    }

    #[test]
    fn rules_go_on_the_cells_without_the_headings() {
        let mut s = state(GRID, "A1:C4");
        s.quick_analysis(QuickChoice::Format(QuickFormat::DataBars))
            .unwrap();
        assert_eq!(s.selection().to_string(), "B2:C4");
        let rules = s.book.conditional_rules(s.sheet());
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].ranges, [range("B2:C4")]);
        assert!(matches!(&rules[0].rule, Rule::DataBar(b) if !b.gradient));
        s.undo();
        assert!(s.book.conditional_rules(s.sheet()).is_empty());
        assert_eq!(s.selection().to_string(), "A1:C4");
        s.redo();
        select(&mut s, "A1:C3");
        s.quick_analysis(QuickChoice::Format(QuickFormat::Clear))
            .unwrap();
        let rules = s.book.conditional_rules(s.sheet());
        assert_eq!(rules[0].ranges, [range("B4:C4")]);
        assert_eq!(s.selection().to_string(), "A1:C3");
    }

    #[test]
    fn every_rule_offered_is_added_or_asks_for_something() {
        let asks = [
            QuickFormat::GreaterThan,
            QuickFormat::LessThan,
            QuickFormat::EqualTo,
            QuickFormat::TextContains,
        ];
        for cells in ["A1=1 A2=2", "A1=a A2=b", "A1=2026-01-05 A2=2026-01-06"] {
            let s = state(cells, "A1:A2");
            for format in s.quick_block().unwrap().formats() {
                let asks = asks.contains(&format) || format == QuickFormat::Clear;
                assert_eq!(rule(format).is_none(), asks, "{format:?}");
            }
        }
    }

    #[test]
    fn sparklines_tables_and_pivots_are_made_of_the_block() {
        let mut s = state(GRID, "A1:C4");
        s.quick_analysis(QuickChoice::Sparklines(SparklineKind::Column))
            .unwrap();
        assert_eq!(s.selection().to_string(), "D2:D4");
        let group = s.book.sparkline_group_at(s.sheet(), at("D3")).unwrap();
        assert_eq!(group.sparklines[1].formula, "Sheet1!B3:C3");
        s.undo();

        // Numbers alone get headings.
        let mut s = state("A1=3 B1=1 A2=8 B2=2", "A1:B2");
        s.quick_analysis(QuickChoice::Table).unwrap();
        assert_eq!(input(&s, "A1"), "Column1");
        assert_eq!(s.selection().to_string(), "A1:B3");
        s.undo();
        assert_eq!(input(&s, "A1"), "3");

        let mut s = state(GRID, "A1:C4");
        let steps = s.undo_len();
        s.quick_analysis(QuickChoice::PivotTable).unwrap();
        assert_eq!(s.undo_len(), steps + 1);
        assert_eq!(s.book.sheet_ids().len(), 2);
        s.undo();
        assert_eq!(s.book.sheet_ids().len(), 1);
        s.quick_analysis(QuickChoice::Chart(0)).unwrap();
        assert!(s.selected_drawing().is_some());
        s.undo();
        assert!(s.selected_drawing().is_none());
    }

    #[test]
    fn it_is_offered_where_excel_offers_it() {
        let mut s = state(GRID, "A1:C4");
        assert_eq!(s.quick_button_at().unwrap().to_string(), "A1:C4");
        // A cell alone opens it on the block around it, without a button.
        select(&mut s, "B2");
        assert!(s.quick_button_at().is_none());
        assert_eq!(s.quick_block().unwrap().range.to_string(), "A1:C4");
        s.select_quick_block();
        assert_eq!(s.selection().to_string(), "A1:C4");
        for nothing in ["E9", "E1:F9", "C4:D9"] {
            select(&mut s, nothing);
            assert!(s.quick_block().is_none(), "{nothing}");
            assert!(s.quick_analysis(QuickChoice::Table).is_err());
        }
        select(&mut s, "B2:C2");
        s.merge_cells(crate::state::MergeKind::Merge).unwrap();
        select(&mut s, "A1:C4");
        assert!(s.quick_button_at().is_none());
        s.undo();
        select(&mut s, "A1:C4");
        s.protect_sheet(SheetProtection::default(), "");
        assert!(s.quick_button_at().is_none());
    }

    #[test]
    fn a_preview_changes_nothing_and_goes_without_a_trace() {
        let mut s = state(GRID, "A1:C4");
        let (stamp, revision) = (s.doc_stamp(), s.revision());
        for choice in [
            total(QuickTotal::Sum, false),
            QuickChoice::Format(QuickFormat::ColorScale),
            QuickChoice::Table,
            QuickChoice::Chart(0),
        ] {
            let shown = s.preview_of(|s| s.quick_analysis(choice)).unwrap();
            s.show_preview(shown);
            assert!(s.is_previewing());
            assert_ne!(s.revision(), revision);
            assert_eq!(s.kept_revision(), revision);
            assert_eq!(s.selection().to_string(), "A1:C4");
            if choice == total(QuickTotal::Sum, false) {
                assert_eq!(s.display(at("B5")).as_deref(), Some("11"));
            }
            s.end_preview();
            assert!(!s.is_previewing());
            assert_eq!(s.doc_stamp(), stamp);
            assert_eq!(input(&s, "B5"), "");
            assert!(s.book.tables().is_empty());
            assert!(s.book.drawings(s.sheet()).next().is_none());
        }
    }

    #[test]
    fn another_windows_change_ends_a_preview() {
        let mut s = state(GRID, "A1:C4");
        let mut other = s.new_view();
        let shown = s.preview_of(|s| s.quick_analysis(total(QuickTotal::Sum, false)));
        s.show_preview(shown.unwrap());
        other.set_cell(at("B2"), "9").unwrap();
        s.adopt(other.document());
        assert!(!s.is_previewing());
        assert_eq!(
            (input(&s, "B2"), input(&s, "B5")),
            ("9".into(), String::new())
        );
    }
}
