//! Long text that runs on over the empty cells beside its own, and where
//! it is drawn: also that of cells out of sight.
//!
//! Each pane of a sheet, the frozen columns and the scrolling ones, is a
//! window on the whole of it, as in Excel: a text is laid out where the
//! pane has its cell, on screen or not, and drawn as far as the pane
//! reaches. So the end of a text whose column is scrolled away shows in
//! the empty cells in view, and a text cut by the freeze line goes on
//! behind it as if the columns between were there.

use super::{CellLayout, HAlign, Spill, Workbook, across_end, spill_span, styling};
use gpui::Window;
use zcel_core::{CellRef, CellStyle, CellValue, MAX_COLS};

/// How many columns out of sight a text is looked for in. One is as
/// narrow as somebody makes it, but text that runs over so many is rare.
const COLUMNS_AWAY: usize = 256;

/// Text drawn over the cells beside its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct RunOn {
    /// The column of the cell whose text it is.
    pub col: u32,
    /// The left edge of the cells it may cover, from the cell area's.
    pub left: f32,
    pub spill: Spill,
    /// The stretch of the cell area its pane has.
    pub clip: (f32, f32),
}

impl Workbook {
    /// How each cell of `row` in `run`, the columns on screen of a pane,
    /// draws, and the texts that run on there: long text spills across the
    /// empty cells beside it (the way its alignment points), which then
    /// hide their gridlines. A cell spilled over from the left is taken,
    /// so text from its right stops short of it rather than overlapping.
    /// `clip` is the stretch the pane has and whether it scrolls (see
    /// [`Workbook::run_clip`]).
    pub(super) fn row_layout(
        &self,
        row: u32,
        run: &[u32],
        (clip, scrolls): ((f32, f32), bool),
        window: &Window,
    ) -> (Vec<CellLayout>, Vec<RunOn>) {
        let (before, after) = self.reaching_in(row, run, clip, scrolls);
        let shown = before.len()..before.len() + run.len();
        let cols: Vec<u32> = [&before, run, &after].concat();
        let mut layout = vec![CellLayout::default(); cols.len()];
        let mut texts = Vec::new();
        let mut taken = vec![false; cols.len()];
        let editing = self.state.editor().map(|_| self.state.active());
        let widths: Vec<f32> = cols.iter().map(|&col| self.state.col_width(col)).collect();
        for (i, &col) in cols.iter().enumerate() {
            let cell = CellRef::new(row, col);
            let shown = self.shown_value(cell);
            let Some(value) = shown.as_deref() else {
                continue;
            };
            let style = self.sided(cell, self.state.style_at(cell));
            let merged = |at: CellRef| self.state.merge_at(at).is_some();
            if editing == Some(cell) || !runs_on(value, &style) || merged(cell) {
                continue;
            }
            let free = |j: usize| {
                let at = CellRef::new(row, cols[j]);
                !taken[j] && !self.state.is_occupied(at) && editing != Some(at) && !merged(at)
            };
            let last = if style.h_align == HAlign::CenterAcross {
                across_end(i, cols.len(), |j| {
                    free(j)
                        && self.state.style_at(CellRef::new(row, cols[j])).h_align
                            == HAlign::CenterAcross
                })
            } else {
                i
            };
            let home_width: f32 = widths[i..=last].iter().sum();
            let text = self.spilled_text(cell, value, &style, home_width, window);
            let text_width = styling::styled_text_width(window, &text, &style);
            let needed = text_width + crate::state::CELL_CHROME + styling::indent_px(&style);
            let towards = self.runs_towards(&style);
            let (start, end) = spill_span((i, last), &widths, needed, towards, free);
            if start < i || end > i {
                let spill = Spill {
                    from: cols[start],
                    width: widths[start..=end].iter().sum(),
                    text_width,
                    home: (widths[start..i].iter().sum(), home_width),
                };
                layout[i].spill = Some(spill);
                let left = if run.contains(&spill.from) {
                    self.state.col_offset(spill.from)
                } else {
                    self.pane_x(spill.from, scrolls)
                };
                texts.push(RunOn {
                    col,
                    left: self.state.view_x(left, spill.width),
                    spill,
                    clip,
                });
                for covered in &mut layout[start..end] {
                    covered.covered = true;
                }
                for taken in &mut taken[start..=end] {
                    *taken = true;
                }
            }
        }
        (layout.drain(shown).collect(), texts)
    }

    /// The way text in `style` runs on. Text aligned left runs on to its
    /// right, which on a right-to-left sheet is towards the columns before
    /// it.
    fn runs_towards(&self, style: &CellStyle) -> HAlign {
        match style.h_align {
            HAlign::Right if self.state.right_to_left() => HAlign::Left,
            HAlign::General | HAlign::Left | HAlign::Justify | HAlign::Fill
                if self.state.right_to_left() =>
            {
                HAlign::Right
            }
            align => align,
        }
    }

    /// The columns to lay out before and after those of `run` for the
    /// texts out of sight that may reach into them: up to the nearest cell
    /// on each side that holds something, if that is long text running
    /// this way. One further off is stopped by it.
    fn reaching_in(
        &self,
        row: u32,
        run: &[u32],
        clip: (f32, f32),
        scrolls: bool,
    ) -> (Vec<u32>, Vec<u32>) {
        let (Some(&first), Some(&last)) = (run.first(), run.last()) else {
            return Default::default();
        };
        // A page shows nothing of the one beside it.
        if self.state.in_page_layout() {
            return Default::default();
        }
        let visible = |col: &u32| !self.state.is_col_hidden(*col);
        let before = self
            .long_text_beside(row, first, false, clip, scrolls)
            .map(|col| (col..first).filter(visible).collect())
            .unwrap_or_default();
        let mut after: Vec<u32> = self
            .long_text_beside(row, last, true, clip, scrolls)
            .map(|col| (last + 1..=col).filter(visible).collect())
            .unwrap_or_default();
        // Text is centred on all the cells it is centred across.
        let end = after.last().copied().unwrap_or(last);
        let follows = |col: &u32| {
            let at = CellRef::new(row, *col);
            self.state.style_at(at).h_align == HAlign::CenterAcross
        };
        if follows(&end) {
            let next = (end + 1..MAX_COLS).take(COLUMNS_AWAY);
            let more = next
                .take_while(|col| follows(col) && !self.state.is_occupied(CellRef::new(row, *col)));
            after.extend(more.filter(visible));
        }
        (before, after)
    }

    /// The column of the nearest cell that holds something in `row` before
    /// `edge`, the first column on screen, or `after` it, the last one,
    /// when that is text that may be long enough to reach it.
    fn long_text_beside(
        &self,
        row: u32,
        edge: u32,
        after: bool,
        clip: (f32, f32),
        scrolls: bool,
    ) -> Option<u32> {
        let state = &self.state;
        if state.is_occupied(CellRef::new(row, edge)) {
            return None;
        }
        let nearest = |from: &u32| state.next_in_row(CellRef::new(row, *from), after);
        // As on screen, what a hidden column holds stops no text.
        let col = std::iter::successors(nearest(&edge), nearest)
            .take(COLUMNS_AWAY)
            .find(|col| !state.is_col_hidden(*col))?;
        let cell = CellRef::new(row, col);
        if col.abs_diff(edge) as usize > COLUMNS_AWAY {
            return None;
        }
        let value = self.shown_value(cell)?;
        let style = self.sided(cell, state.style_at(cell));
        let ends_short = if after { HAlign::Left } else { HAlign::Right };
        let towards = match self.runs_towards(&style) {
            HAlign::General | HAlign::Justify | HAlign::Fill => HAlign::Left,
            align => align,
        };
        if !runs_on(&value, &style) || towards == ends_short {
            return None;
        }
        // Letters are hardly wider than they are high: a text too short to
        // reach the pane need not be measured.
        let wide = state.col_width(col);
        let x = state.view_x(self.pane_x(col, scrolls), wide);
        let away = (clip.0 - (x + wide)).max(x - clip.1);
        let across = style.h_align == HAlign::CenterAcross;
        let letters = state.value_text(&value).chars().count() as f32;
        let longest = letters * styling::points(&style) * state.zoom() * 2.;
        (across || longest > away).then_some(col)
    }
}

/// Whether `value` runs on over the cells beside it: text does, and
/// Center Across Selection centres whatever the cell holds.
fn runs_on(value: &CellValue, style: &CellStyle) -> bool {
    let across = style.h_align == HAlign::CenterAcross;
    (across || matches!(value, CellValue::Text(_))) && styling::spills(style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use zcel_core::{Axis, Book, CellRange, StylePatch};

    const LONG: &str = "The quick brown fox jumps over the lazy dog and runs on and on for a \
                        long while until it stops here at last";

    fn aligned(align: HAlign) -> StylePatch {
        StylePatch {
            h_align: Some(align),
            ..StylePatch::default()
        }
    }

    /// The texts that run on in `row`, for the frozen columns and the
    /// scrolling ones, as their column and where its cell stands.
    fn texts(wb: &Workbook, row: u32, window: &Window) -> Vec<Vec<(u32, f32)>> {
        let wide = wb.state.viewport_width();
        let runs = wb.column_runs(wide);
        runs.iter()
            .map(|run| {
                let (_, texts) = wb.row_layout(row, run, wb.run_clip(run, wide), window);
                let place = |t: &RunOn| (t.col, t.left + t.spill.home.0);
                texts.iter().map(place).collect()
            })
            .collect()
    }

    fn book() -> Book {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let set = |book: &mut Book, at: &str, text: &str, align: HAlign| {
            let at: CellRef = at.parse().unwrap();
            book.set_input(sheet, at, text).unwrap();
            book.set_style(sheet, CellRange::single(at), aligned(align));
        };
        set(&mut book, "A1", LONG, HAlign::General);
        set(&mut book, "A2", LONG, HAlign::General);
        set(&mut book, "C2", "stop", HAlign::General);
        set(&mut book, "A3", LONG, HAlign::Right);
        set(&mut book, "D4", LONG, HAlign::Center);
        set(&mut book, "A5", "short", HAlign::General);
        book
    }

    #[gpui::test]
    fn text_scrolled_away_runs_on_into_the_empty_cells_in_view(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.scroll_by(0, 3)));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let w = wb.state.col_width(0);
            let of = |row| texts(wb, row, window).concat();
            assert_eq!(of(0), [(0, -3. * w)]);
            assert_eq!(of(1), [], "C2 stops it");
            assert_eq!(of(2), [], "it runs the other way");
            assert_eq!(of(3), [(3, 0.)]);
            assert_eq!(of(4), [], "it is too short");
            // The gridlines under it are hidden.
            let run = &wb.column_runs(wb.state.viewport_width())[1];
            let clip = wb.run_clip(run, wb.state.viewport_width());
            let (cells, _) = wb.row_layout(0, run, clip, window);
            assert_eq!(cells.len(), run.len());
            assert!(cells[0].covered && cells[0].spill.is_none());
        });
        // A hidden column takes no room.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select(CellRef::new(8, 1), false);
                s.hide_lines(Axis::Cols).unwrap();
            });
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            let w = wb.state.col_width(0);
            // The selection has scrolled to C, one column shown from A.
            assert_eq!(wb.state.origin().col, 2);
            assert_eq!(texts(wb, 0, window).concat(), [(0, -w)]);
        });
    }

    #[gpui::test]
    fn each_side_of_the_freeze_line_shows_its_part_of_a_text(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book(), None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select(CellRef::new(0, 2), false);
                s.freeze_panes().unwrap();
            });
        });
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.scroll_by(0, 2)));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, _| {
            assert_eq!((wb.state.frozen().cols, wb.state.origin().col), (2, 4));
            let w = wb.state.col_width(0);
            // A1 starts in the frozen pane, and goes on in the other where
            // it would be had the frozen columns scrolled too.
            assert_eq!(texts(wb, 0, window), [vec![(0, 0.)], vec![(0, -2. * w)]]);
            // D4, centred and scrolled away, reaches both.
            assert_eq!(texts(wb, 3, window), [vec![(3, 3. * w)], vec![(3, w)]]);
        });
    }
}
