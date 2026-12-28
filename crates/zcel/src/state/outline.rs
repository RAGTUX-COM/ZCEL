//! Row and column groups in the grid (Excel's Data > Outline): the
//! commands, each one undoable step over the book's own (`zcel_core`'s
//! `book/outline.rs`), and the size of the outline bar the window draws
//! above the column headers and left of the row headers.

use zcel_core::{Axis, OutlineError, OutlineUndo, SheetId};

use super::{Change, GridState, metrics};

/// What reverses a step that changed a sheet's groups.
#[derive(Debug, Clone)]
pub(super) struct OutlineStep {
    pub undo: OutlineUndo,
    /// The step only hid or showed lines of this axis (Hide and Unhide on
    /// a sheet with groups), which protection may allow where it allows
    /// no change to the groups.
    pub hid: Option<Axis>,
}

/// The outline bar along one axis: a band of `levels` squares side by
/// side, one for each level of group and one more, between two margins.
/// The rows' bar stands left of the row headers and the columns' above
/// the column headers. All in logical pixels, each a whole number of
/// device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlineBar {
    /// How many levels the bar has room for: the deepest group and one
    /// more, as many as there are numbered buttons.
    pub levels: u8,
    /// The side of a button, which is also how far apart levels are.
    pub cell: f32,
    /// The space before the first level and after the last.
    pub margin: f32,
    /// How far into a level's square its bracket runs.
    pub rail: f32,
    /// One device pixel.
    pub hairline: f32,
}

impl OutlineBar {
    /// How much room the bar takes beside the headers.
    pub fn thickness(&self) -> f32 {
        2. * self.margin + f32::from(self.levels) * self.cell
    }

    /// Where the square of `level` (from 1) starts, from the bar's edge.
    pub fn level_start(&self, level: u8) -> f32 {
        self.margin + f32::from(level.saturating_sub(1)) * self.cell
    }

    /// How thick a bracket's line is, and how wide a dot.
    pub fn line(&self) -> f32 {
        metrics::OUTLINE_LINE_D * self.hairline
    }

    /// How long the foot of a bracket is.
    pub fn tick(&self) -> f32 {
        metrics::OUTLINE_TICK_D * self.hairline
    }

    /// The side of the button drawn in a row or column `size` wide: the
    /// bar's own, or less in a line too small for it.
    pub fn button(&self, size: f32) -> f32 {
        self.cell
            .min((size / self.hairline).floor() * self.hairline)
    }
}

/// A rectangle of the outline bar: `along` runs the way its rows or
/// columns do (down, for the rows' bar) from where the caller's lines are
/// measured, `across` from the bar's outer edge towards the headers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarRect {
    pub along: f32,
    pub across: f32,
    pub length: f32,
    pub breadth: f32,
}

/// One thing the outline bar draws beside the lines on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BarShape {
    /// A stretch of a bracket, its foot, or a dot.
    Mark(BarRect),
    /// The button of the group `line` summarises: a plus when the group
    /// is `collapsed`, a minus otherwise.
    Button {
        at: BarRect,
        line: u32,
        collapsed: bool,
    },
}

impl OutlineBar {
    /// What the bar draws beside the lines given, each with its mark,
    /// where it starts and its size (`docs/design.md`, 3.18): at each
    /// level a line is grouped at, a stretch of that group's bracket,
    /// with a foot where the group ends; at the next level the button of
    /// the group the line summarises, joined to that group's bracket
    /// while it shows, or else a dot.
    pub fn shapes(
        &self,
        lines: &[(zcel_core::OutlineMark, f32, f32)],
        summary_before: bool,
    ) -> Vec<BarShape> {
        let (h, line) = (self.hairline, self.line());
        // Whole device pixels, a half going down.
        let snap = |v: f32| (v / h + 0.01).floor() * h;
        let mut shapes = Vec::new();
        for &(mark, start, size) in lines {
            for depth in 1..=mark.level.min(self.levels) {
                let across = self.level_start(depth) + self.rail;
                let ends = mark.ends & (1 << (depth - 1)) != 0;
                // The foot is a device pixel inside the line's edge.
                let inset = if ends { h.min(size) } else { 0. };
                let along = if summary_before { start } else { start + inset };
                shapes.push(BarShape::Mark(BarRect {
                    along,
                    across,
                    length: size - inset,
                    breadth: line,
                }));
                if ends && size - inset >= line {
                    let along = if summary_before {
                        start + size - inset - line
                    } else {
                        start + inset
                    };
                    shapes.push(BarShape::Mark(BarRect {
                        along,
                        across,
                        length: line,
                        breadth: self.tick(),
                    }));
                }
            }
            let next = mark.level + 1;
            if next > self.levels {
                continue;
            }
            let across = self.level_start(next);
            match mark.button {
                Some(collapsed) => {
                    let side = self.button(size);
                    let at = BarRect {
                        along: start + snap((size - side) / 2.),
                        across: across + snap((self.cell - side) / 2.),
                        length: side,
                        breadth: side,
                    };
                    if !collapsed {
                        // The bracket runs from the group to the button.
                        let (along, length) = if summary_before {
                            (at.along + side, start + size - at.along - side)
                        } else {
                            (start, at.along - start)
                        };
                        if length > 0. {
                            shapes.push(BarShape::Mark(BarRect {
                                along,
                                across: across + self.rail,
                                length,
                                breadth: line,
                            }));
                        }
                    }
                    shapes.push(BarShape::Button {
                        at,
                        line: mark.line,
                        collapsed,
                    });
                }
                None if mark.level > 0 && size >= line => shapes.push(BarShape::Mark(BarRect {
                    along: start + snap((size - line) / 2.),
                    across: across + self.rail,
                    length: line,
                    breadth: line,
                })),
                None => {}
            }
        }
        shapes
    }
}

impl GridState {
    /// The outline bar of the current sheet along `axis`, when the sheet
    /// has groups there and shows its outline symbols. `hairline` is one
    /// device pixel in logical ones.
    pub fn outline_bar(&self, axis: Axis, hairline: f32) -> Option<OutlineBar> {
        if !self.book.show_outline_symbols(self.sheet) {
            return None;
        }
        let depth = self.book.outline_depth(self.sheet, axis);
        if depth == 0 {
            return None;
        }
        let header = (self.header_row_height() / hairline).round();
        let side = metrics::outline_button_d(self.zoom, 1. / hairline, header);
        Some(OutlineBar {
            levels: depth + 1,
            cell: side * hairline,
            margin: metrics::OUTLINE_MARGIN_D * hairline,
            rail: metrics::outline_rail_d(side) * hairline,
            hairline,
        })
    }

    /// Whether the current sheet shows its outline bar when it has groups.
    pub fn show_outline_symbols(&self) -> bool {
        self.book.show_outline_symbols(self.sheet)
    }

    /// Ctrl+8: shows or hides the outline bar. Like gridlines this is how
    /// the sheet is viewed, saved with the file and not an undo step, and
    /// done to every sheet of a group.
    pub fn toggle_outline_symbols(&mut self) {
        if !self.commit() || self.refuse_final() {
            return;
        }
        let show = !self.show_outline_symbols();
        for sheet in self.shown_together() {
            self.book.set_show_outline_symbols(sheet, show);
        }
        self.revision += 1;
    }

    /// Which lines Group and Ungroup mean without asking: rows when whole
    /// rows are selected, columns when whole columns are. For a range of
    /// cells (or the whole sheet) Excel asks.
    pub fn group_axis(&self) -> Option<Axis> {
        match self.whole_lines() {
            (true, false) => Some(Axis::Cols),
            (false, true) => Some(Axis::Rows),
            _ => None,
        }
    }

    /// Makes one undoable step of a change to the sheet's groups.
    fn outline_step(
        &mut self,
        hid: Option<Axis>,
        edit: impl FnOnce(&mut zcel_core::Book, SheetId) -> Result<OutlineUndo, OutlineError>,
    ) -> Result<(), OutlineError> {
        if !self.commit() {
            return Ok(());
        }
        let view = self.view();
        let undo = edit(&mut self.book, self.sheet)?;
        self.revision += 1;
        self.origin = self.clamp_origin(self.origin);
        self.push_change(Change {
            outline: Some(OutlineStep { undo, hid }),
            ..Change::at(view)
        });
        Ok(())
    }

    /// The selection's rows or columns, as the lines a group command
    /// takes.
    fn selected_span(&self, axis: Axis) -> std::ops::RangeInclusive<u32> {
        let (start, count) = self.selected_lines(axis);
        start..=start + count - 1
    }

    /// Data > Group: puts the selection's rows or columns a level deeper.
    pub fn group_lines(&mut self, axis: Axis) -> Result<(), OutlineError> {
        if let Some(result) = self.repeated(move |s| s.group_lines(axis)) {
            return result;
        }
        // Excel groups one area's lines.
        if self.refuse_group() || self.refuse_several_areas() {
            return Ok(());
        }
        let lines = self.selected_span(axis);
        self.outline_step(None, |book, sheet| book.group_lines(sheet, axis, lines))
    }

    /// Data > Ungroup: takes the selection's rows or columns a level out.
    pub fn ungroup_lines(&mut self, axis: Axis) -> Result<(), OutlineError> {
        if let Some(result) = self.repeated(move |s| s.ungroup_lines(axis)) {
            return result;
        }
        if self.refuse_group() || self.refuse_several_areas() {
            return Ok(());
        }
        let lines = self.selected_span(axis);
        self.outline_step(None, |book, sheet| book.ungroup_lines(sheet, axis, lines))
    }

    /// Data > Hide Detail (`show` false) and Show Detail over the
    /// selection: its rows' groups and its columns', as Excel's commands
    /// take both. Refused when neither axis has anything to hide or show.
    pub fn set_detail_shown(&mut self, show: bool) -> Result<(), OutlineError> {
        if self.refuse_several_areas() {
            return Ok(());
        }
        let (rows, cols) = (
            self.selected_span(Axis::Rows),
            self.selected_span(Axis::Cols),
        );
        self.outline_step(None, |book, sheet| {
            let mut run = |axis, lines| {
                if show {
                    book.show_detail_in(sheet, axis, lines)
                } else {
                    book.hide_detail_in(sheet, axis, lines)
                }
            };
            // The first step that worked holds the sheet as it was.
            match run(Axis::Rows, rows) {
                Ok(undo) => {
                    let _ = run(Axis::Cols, cols);
                    Ok(undo)
                }
                Err(_) => run(Axis::Cols, cols),
            }
        })
    }

    /// A press on the plus or minus button on `line` of the outline bar:
    /// shows or hides the group the line summarises.
    pub fn press_outline_button(&mut self, axis: Axis, line: u32) -> Result<(), OutlineError> {
        self.outline_step(None, |book, sheet| {
            let collapsed = book
                .outline_marks(sheet, axis, &[line])
                .first()
                .and_then(|mark| mark.button)
                .ok_or(OutlineError::NotGrouped)?;
            if collapsed {
                book.show_detail(sheet, axis, line)
            } else {
                book.hide_detail(sheet, axis, line)
            }
        })
    }

    /// A press on numbered button `level` of the outline bar: shows the
    /// lines in fewer than that many groups and hides the rest.
    pub fn show_outline_levels(&mut self, axis: Axis, level: u8) -> Result<(), OutlineError> {
        self.outline_step(None, |book, sheet| {
            book.show_outline_levels(sheet, axis, level)
        })
    }

    /// Data > Ungroup > Clear Outline: the selection's rows and columns
    /// leave every group, or with one cell selected the whole sheet's do.
    pub fn clear_outline(&mut self) -> Result<(), OutlineError> {
        // Of several areas each one's lines, those in no group passed over.
        if self.spreads() {
            let mut result = Err(OutlineError::NotGrouped);
            let areas = self.areas();
            self.over_these(areas, |s| {
                let range = s.selection();
                let cleared =
                    s.outline_step(None, |book, sheet| book.clear_outline(sheet, Some(range)));
                if cleared.is_ok() {
                    result = Ok(());
                }
                true
            });
            return result;
        }
        let selection = self.selection();
        let range = (!selection.is_single()).then_some(selection);
        self.outline_step(None, |book, sheet| book.clear_outline(sheet, range))
    }

    /// Data > Group > Auto Outline: groups what the formulas of the
    /// selection summarise, or with one cell selected those of the whole
    /// sheet.
    pub fn auto_outline(&mut self) -> Result<(), OutlineError> {
        if self.refuse_several_areas() {
            return Ok(());
        }
        let selection = self.selection();
        let range = (!selection.is_single()).then_some(selection);
        self.outline_step(None, |book, sheet| book.auto_outline(sheet, range))
    }

    /// Where the current sheet's summary rows and columns are: below
    /// their groups, and to the right of them, unless told otherwise.
    pub fn outline_summary_sides(&self) -> (bool, bool) {
        (
            !self.book.outline_summary_before(self.sheet, Axis::Rows),
            !self.book.outline_summary_before(self.sheet, Axis::Cols),
        )
    }

    /// The Outline group's Settings: summary rows below detail and
    /// summary columns to the right of detail, as one step.
    pub fn set_outline_summary_sides(&mut self, below: bool, right: bool) {
        if (below, right) == self.outline_summary_sides() {
            return;
        }
        let _ = self.outline_step(None, |book, sheet| {
            let undo = book.set_outline_summary_before(sheet, Axis::Rows, !below)?;
            book.set_outline_summary_before(sheet, Axis::Cols, !right)?;
            Ok(undo)
        });
    }

    /// Hides or shows lines of an axis that has groups, through the
    /// book's own call so that the groups' collapsed marks follow.
    pub(super) fn hide_grouped_lines(
        &mut self,
        axis: Axis,
        lines: std::ops::RangeInclusive<u32>,
        hidden: bool,
        view: super::View,
    ) {
        let Ok(undo) = self.book.hide_lines(self.sheet, axis, lines, hidden) else {
            return;
        };
        self.revision += 1;
        self.push_change(Change {
            outline: Some(OutlineStep {
                undo,
                hid: Some(axis),
            }),
            ..Change::at(view)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::state;
    use zcel_core::CellRef;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Each grouped or hidden row as `row:level`, `h` when hidden.
    fn rows(s: &GridState) -> String {
        let sheet = s.sheet();
        (0..30)
            .filter_map(|row| {
                let level = s.book.outline_level(sheet, Axis::Rows, row);
                let hidden = s.is_row_hidden(row);
                (level > 0 || hidden)
                    .then(|| format!("{}:{level}{}", row + 1, if hidden { "h" } else { "" }))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn group_and_ungroup_are_one_step_each() {
        let mut s = state();
        assert_eq!(s.group_axis(), None, "a range of cells: Excel asks");
        s.select_rows(1, false);
        s.select_rows(3, true);
        assert_eq!(s.group_axis(), Some(Axis::Rows));
        s.group_lines(Axis::Rows).unwrap();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        s.select(at("B3"), false);
        s.group_lines(Axis::Rows).unwrap();
        assert_eq!(rows(&s), "2:1 3:2 4:1");
        s.undo();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        assert_eq!(s.active(), at("B3"));
        s.redo();
        s.ungroup_lines(Axis::Rows).unwrap();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        s.select(at("A10"), false);
        assert_eq!(s.ungroup_lines(Axis::Rows), Err(OutlineError::NotGrouped));
        s.select_columns(1, false);
        assert_eq!(s.group_axis(), Some(Axis::Cols));
        s.group_lines(Axis::Cols).unwrap();
        assert_eq!(s.book.outline_depth(s.sheet(), Axis::Cols), 1);
        s.undo();
        assert_eq!(s.book.outline_depth(s.sheet(), Axis::Cols), 0);
    }

    #[test]
    fn buttons_and_commands_hide_and_show_detail() {
        let mut s = state();
        s.select_rows(1, false);
        s.select_rows(3, true);
        s.group_lines(Axis::Rows).unwrap();
        // The minus on the summary row, then the plus.
        s.press_outline_button(Axis::Rows, 4).unwrap();
        assert_eq!(rows(&s), "2:1h 3:1h 4:1h");
        s.press_outline_button(Axis::Rows, 4).unwrap();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        assert_eq!(
            s.press_outline_button(Axis::Rows, 9),
            Err(OutlineError::NotGrouped)
        );
        // The numbered buttons.
        s.show_outline_levels(Axis::Rows, 1).unwrap();
        assert_eq!(rows(&s), "2:1h 3:1h 4:1h");
        s.show_outline_levels(Axis::Rows, 2).unwrap();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        // The ribbon's commands, from a cell of the group.
        s.select(at("C3"), false);
        s.set_detail_shown(false).unwrap();
        assert_eq!(rows(&s), "2:1h 3:1h 4:1h");
        s.select(at("C5"), false);
        s.set_detail_shown(true).unwrap();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        s.undo();
        assert_eq!(rows(&s), "2:1h 3:1h 4:1h");
        s.undo();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        s.select(at("C9"), false);
        assert_eq!(s.set_detail_shown(false), Err(OutlineError::NotGrouped));
    }

    #[test]
    fn clear_auto_outline_and_the_settings_are_steps_too() {
        let mut s = state();
        for (cell, input) in [("A1", "1"), ("A2", "2"), ("A3", "=SUM(A1:A2)")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at("A1"), false);
        s.auto_outline().unwrap();
        assert_eq!(rows(&s), "1:1 2:1");
        assert_eq!(s.outline_summary_sides(), (true, true));
        s.set_outline_summary_sides(false, true);
        assert_eq!(s.outline_summary_sides(), (false, true));
        s.undo();
        assert_eq!(s.outline_summary_sides(), (true, true));
        s.clear_outline().unwrap();
        assert_eq!(rows(&s), "");
        s.undo();
        assert_eq!(rows(&s), "1:1 2:1");
        s.undo();
        assert_eq!(rows(&s), "");
        s.select(at("D5"), false);
        s.select(at("E6"), true);
        assert_eq!(s.auto_outline(), Err(OutlineError::NoOutline));
    }

    #[test]
    fn hiding_grouped_rows_by_hand_keeps_the_marks_right() {
        let mut s = state();
        let sheet = s.sheet();
        s.select_rows(1, false);
        s.select_rows(3, true);
        s.group_lines(Axis::Rows).unwrap();
        // Hide hides the group whole: its summary row is marked collapsed,
        // as the minus button would mark it.
        s.hide_lines(Axis::Rows).unwrap();
        assert_eq!(rows(&s), "2:1h 3:1h 4:1h");
        assert!(s.book.is_outline_collapsed(sheet, Axis::Rows, 4));
        assert_eq!(s.active().row, 4, "the selection moves on");
        s.undo();
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        assert!(!s.book.is_outline_collapsed(sheet, Axis::Rows, 4));
        s.redo();
        // Unhide over the rows around them opens the group again.
        s.select_rows(0, false);
        s.select_rows(5, true);
        s.unhide_lines(Axis::Rows);
        assert_eq!(rows(&s), "2:1 3:1 4:1");
        assert!(!s.book.is_outline_collapsed(sheet, Axis::Rows, 4));
    }

    #[test]
    fn the_outline_bar_is_as_wide_as_excel_draws_it() {
        let mut s = state();
        let hairline = 1. / 1.75;
        assert_eq!(s.outline_bar(Axis::Rows, hairline), None);
        s.select_rows(1, false);
        s.select_rows(8, true);
        s.group_lines(Axis::Rows).unwrap();
        s.select_rows(2, false);
        s.select_rows(5, true);
        s.group_lines(Axis::Rows).unwrap();
        s.select_rows(3, false);
        s.select_rows(4, true);
        s.group_lines(Axis::Rows).unwrap();
        // Three levels of rows at 175 %: four buttons of 33 device pixels
        // between margins of 2, 136 in all, as measured in Excel.
        let bar = s.outline_bar(Axis::Rows, hairline).unwrap();
        assert_eq!(bar.levels, 4);
        let device = |px: f32| (px / hairline).round();
        assert_eq!(device(bar.cell), 33.);
        assert_eq!(device(bar.thickness()), 136.);
        assert_eq!(device(bar.level_start(2)), 35.);
        assert_eq!(device(bar.rail), 13.);
        assert_eq!(s.outline_bar(Axis::Cols, hairline), None);
        // Ctrl+8 hides the bar and nothing else; it is not undone.
        s.toggle_outline_symbols();
        assert_eq!(s.outline_bar(Axis::Rows, hairline), None);
        s.undo();
        assert!(!s.show_outline_symbols());
        assert_eq!(s.book.outline_depth(s.sheet(), Axis::Rows), 2);
        s.toggle_outline_symbols();
        assert!(s.outline_bar(Axis::Rows, hairline).is_some());
        // Rows 2 to 9 on screen, 35 device pixels each: row 2 starts the
        // outer bracket with a foot, rows 3 to 6 the next, 4 and 5 the
        // third; row 7 holds the button of the second group, row 10 that
        // of the first.
        let rows: Vec<u32> = (0..=9).collect();
        let marks = s.book.outline_marks(s.sheet(), Axis::Rows, &rows);
        let lines: Vec<_> = marks
            .into_iter()
            .map(|m| (m, m.line as f32 * 35. * hairline, 35. * hairline))
            .collect();
        let shapes = bar.shapes(&lines, false);
        let d = |r: &BarRect| {
            let r = [r.along, r.across, r.length, r.breadth].map(device);
            (r[0], r[1], r[2], r[3])
        };
        let of_row = |row: f32| -> Vec<String> {
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    BarShape::Mark(r) if (d(r).0 / 35.).floor() == row => {
                        Some(format!("{:?}", d(r)))
                    }
                    BarShape::Button { at, collapsed, .. } if (d(at).0 / 35.).floor() == row => {
                        Some(format!(
                            "{} {:?}",
                            if *collapsed { '+' } else { '-' },
                            d(at)
                        ))
                    }
                    _ => None,
                })
                .collect()
        };
        // Row 1 is in no group.
        assert!(of_row(0.).is_empty());
        // Row 2: the first bracket starts a pixel in, 13 into its level's
        // square, with a foot six pixels long; a dot at the next level.
        assert_eq!(
            of_row(1.),
            [
                "(36.0, 15.0, 34.0, 2.0)",
                "(36.0, 15.0, 2.0, 6.0)",
                "(51.0, 48.0, 2.0, 2.0)"
            ]
        );
        // Row 7 summarises rows 3 to 6: the outer bracket passes, the
        // second runs down to a minus button in the second square.
        assert_eq!(
            of_row(6.),
            [
                "(210.0, 15.0, 35.0, 2.0)",
                "(210.0, 48.0, 1.0, 2.0)",
                "- (211.0, 35.0, 33.0, 33.0)"
            ]
        );
        // Hidden, the group leaves a plus and no bracket.
        s.press_outline_button(Axis::Rows, 6).unwrap();
        let marks = s.book.outline_marks(s.sheet(), Axis::Rows, &[6]);
        let shapes = bar.shapes(&[(marks[0], 0., 35. * hairline)], false);
        assert_eq!(shapes.len(), 2);
        assert!(matches!(
            shapes[1],
            BarShape::Button {
                collapsed: true,
                line: 6,
                ..
            }
        ));
        s.undo();
        // A button in a row too short for it is as tall as the row.
        assert_eq!(device(bar.button(10.)), 17.);
        assert_eq!(device(bar.button(40.)), 33.);
    }
}
