//! Merged cells in the grid: the Format menu's merge commands, and each
//! merged cell drawn as one cell over the cells it covers.
//!
//! The covered cells are still drawn (and still take clicks, which select
//! the whole merged cell); the merged cell is laid over them in each pane
//! it shows in, clipped to that pane, so it scrolls, freezes, hides rows
//! and follows column widths the way the cells under it do.

use gpui::{Context, Div, MenuItem, Window, actions, div, prelude::*, px};
use zcel_core::{Axis, Border, CellRange, CellRef, CellValue, Side};

use super::document::Notice;
use super::{FillDown, FillRight, Workbook, colors, fit_number, styling};
use crate::state::MergeKind;

actions!(
    zcel,
    [MergeCells, MergeAndCenter, MergeAcross, UnmergeCells]
);

/// The merging part of the Format menu.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Merge & Center", MergeAndCenter),
        MenuItem::action("Merge Across", MergeAcross),
        MenuItem::action("Merge Cells", MergeCells),
        MenuItem::action("Unmerge Cells", UnmergeCells),
    ]
}

/// The cell beside `at` on `side`, if the sheet goes on that way.
pub(super) fn beside(at: CellRef, side: Side) -> Option<CellRef> {
    let (dr, dc) = match side {
        Side::Left => (0, -1),
        Side::Right => (0, 1),
        Side::Top => (-1, 0),
        Side::Bottom => (1, 0),
    };
    let to = at.offset(dr, dc);
    (to != at).then_some(to)
}

pub(super) fn opposite(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
    }
}

/// What a merge says: the values it discarded, or why it could not
/// merge; nothing when it merged without loss.
pub(super) fn merge_notice(result: Result<usize, zcel_core::MergeError>) -> Option<Notice> {
    match result {
        Ok(0) => None,
        Ok(n) => Some(Notice::info(format!(
            "Merged cells keep only the upper-left value: {n} other {} discarded \
             (Undo brings {} back)",
            if n == 1 { "value was" } else { "values were" },
            if n == 1 { "it" } else { "them" },
        ))),
        Err(e) => Some(Notice::error(e.to_string())),
    }
}

/// Where a pane draws: whether its lines scroll, and the part of the cell
/// area it covers, in pixels.
#[derive(Debug, Clone, Copy)]
struct Pane {
    scrolls: bool,
    start: f32,
    end: f32,
}

impl Workbook {
    /// Runs a merge command, saying why it could not merge, or that values
    /// were discarded.
    fn merge(&mut self, kind: MergeKind, cx: &mut Context<Self>) {
        let mut result = Ok(0);
        self.update(cx, |s| result = s.merge_cells(kind));
        self.notice = merge_notice(result);
    }

    /// Runs a command that merged cells can refuse, saying why they did.
    pub(super) fn refusable<E: std::fmt::Display>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut crate::state::GridState) -> Result<(), E>,
    ) {
        let mut result = Ok(());
        self.update(cx, |s| result = f(s));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        }
    }

    /// The same for a command a long calculation follows on another thread
    /// (`calculating.rs`).
    pub(super) fn refusable_in_a_moment<E: std::fmt::Display>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut crate::state::GridState) -> Result<(), E>,
    ) {
        let mut result = Ok(());
        self.update_in_a_moment(cx, |s| result = f(s));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        }
    }

    /// Handles the merge commands, and the fills merged cells can refuse.
    pub(super) fn on_merge_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &MergeCells, _, cx| {
            this.merge(MergeKind::Merge, cx);
        }))
        .on_action(cx.listener(|this, _: &MergeAndCenter, _, cx| {
            this.merge(MergeKind::Center, cx);
        }))
        .on_action(cx.listener(|this, _: &MergeAcross, _, cx| {
            this.merge(MergeKind::Across, cx);
        }))
        .on_action(cx.listener(|this, _: &UnmergeCells, _, cx| {
            this.update(cx, |s| s.unmerge_cells());
        }))
        .on_action(cx.listener(|this, _: &FillDown, _, cx| {
            // With a drawing selected Ctrl+D duplicates it.
            if !this.duplicate_selected_drawing(cx) {
                this.refusable_in_a_moment(cx, |s| s.try_fill_down());
            }
        }))
        .on_action(cx.listener(|this, _: &FillRight, _, cx| {
            this.refusable_in_a_moment(cx, |s| s.try_fill_right());
        }))
    }

    /// Left edge of `col` in a pane, relative to the cell area: the frozen
    /// pane from column A, the scrolling one from the scroll origin.
    pub(super) fn pane_x(&self, col: u32, scrolls: bool) -> f32 {
        if scrolls {
            // In Page Layout view the first column in view has its
            // page's edge and margin before it.
            self.state.frozen_width()
                + self.state.origin_lead(Axis::Cols)
                + self.state.col_span(self.state.origin().col, col)
        } else {
            self.state.col_span(0, col)
        }
    }

    /// Top edge of `row` in a pane, relative to the cell area. Hidden rows
    /// take no space.
    fn pane_y(&self, row: u32, scrolls: bool) -> f32 {
        if scrolls {
            self.state.frozen_height()
                + self.state.origin_lead(Axis::Rows)
                + self.state.row_span(self.state.origin().row, row)
        } else {
            self.state.row_span(0, row)
        }
    }

    /// The merged cells on screen, each drawn once per pane it shows in,
    /// over a cell area `w` by `h`.
    pub(super) fn merge_layer(&self, (w, h): (f32, f32), window: &Window) -> Option<Div> {
        let merges = self.state.merges_on_screen(w, h);
        if merges.is_empty() {
            return None;
        }
        let frozen = self.state.frozen();
        let fw = self.state.frozen_width().min(w);
        let fh = self.state.frozen_height().min(h);
        let row_panes = [
            Pane {
                scrolls: false,
                start: 0.,
                end: fh,
            },
            Pane {
                scrolls: true,
                start: fh,
                end: h,
            },
        ];
        let col_panes = [
            Pane {
                scrolls: false,
                start: 0.,
                end: fw,
            },
            Pane {
                scrolls: true,
                start: fw,
                end: w,
            },
        ];
        let mut panes = Vec::new();
        for rows in row_panes.into_iter().filter(|p| p.end > p.start) {
            for cols in col_panes.into_iter().filter(|p| p.end > p.start) {
                let cells: Vec<Div> = merges
                    .iter()
                    .filter(|m| {
                        // Only merged cells with lines in this pane.
                        let in_rows = if rows.scrolls {
                            m.end.row >= frozen.rows
                        } else {
                            m.start.row < frozen.rows
                        };
                        let in_cols = if cols.scrolls {
                            m.end.col >= frozen.cols
                        } else {
                            m.start.col < frozen.cols
                        };
                        in_rows && in_cols
                    })
                    .filter_map(|m| {
                        // To the end of its last column and row, not to
                        // the start of the next, which in Page Layout
                        // view can be a page on.
                        let (x0, x1) = (
                            self.pane_x(m.start.col, cols.scrolls),
                            self.pane_x(m.end.col, cols.scrolls)
                                + self.state.shown_col_width(m.end.col),
                        );
                        let (y0, y1) = (
                            self.pane_y(m.start.row, rows.scrolls),
                            self.pane_y(m.end.row, rows.scrolls)
                                + self.state.shown_row_height(m.end.row),
                        );
                        let shown = y1 > y0
                            && x1 > cols.start
                            && x0 < cols.end
                            && y1 > rows.start
                            && y0 < rows.end;
                        shown.then(|| {
                            // Placed the way the sheet runs, and turned
                            // within its pane for a right-to-left one.
                            let x = crate::state::direction::mirrored(
                                self.state.right_to_left(),
                                cols.end - cols.start,
                                x0 - cols.start,
                                x1 - x0,
                            );
                            let at = (x, y0 - rows.start);
                            self.merged_cell(*m, at, (x1 - x0, y1 - y0), window)
                        })
                    })
                    .collect();
                if !cells.is_empty() {
                    panes.push(
                        div()
                            .absolute()
                            .left(px(self.state.view_x(cols.start, cols.end - cols.start)))
                            .top(px(rows.start))
                            .w(px(cols.end - cols.start))
                            .h(px(rows.end - rows.start))
                            .overflow_hidden()
                            .children(cells),
                    );
                }
            }
        }
        Some(
            div()
                .absolute()
                .top(px(self.state.header_height()))
                .left(px(self.state.header_width()))
                .size_full()
                .overflow_hidden()
                .children(panes),
        )
    }

    /// The border on `side` of merged cell `m`: the one on the cells along
    /// that edge, or else on the cell across it.
    fn merged_border(&self, m: CellRange, side: Side) -> Option<Border> {
        let edge = match side {
            Side::Left | Side::Top => m.start,
            Side::Right => CellRef::new(m.start.row, m.end.col),
            Side::Bottom => CellRef::new(m.end.row, m.start.col),
        };
        self.state.style_at(edge).borders.get(side).or_else(|| {
            let other = beside(edge, side)?;
            self.state.style_at(other).borders.get(opposite(side))
        })
    }

    /// One merged cell, `w` by `h` pixels at `(x, y)` in its pane: its
    /// anchor's value and look over the whole block.
    fn merged_cell(
        &self,
        m: CellRange,
        (x, y): (f32, f32),
        (w, h): (f32, f32),
        window: &Window,
    ) -> Div {
        let anchor = m.start;
        let style = self.state.style_at(anchor);
        let is_active = m.contains(self.state.active());
        let hairline = styling::hairline();
        let pointed = self
            .state
            .point_range()
            .is_some_and(|r| r.contains(anchor) || m.contains(r.start));

        let filled = style.shown_fill().is_some() || style.gradient.is_some();
        let cell = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .flex()
            .bg(colors::cell_bg())
            .children(self.background_of(anchor).filter(|_| !filled && !pointed))
            .when_some(style.shown_fill().map(super::styling::color), |d, fill| {
                d.bg(fill)
            })
            .when(pointed, |d| d.bg(colors::point_bg()))
            .when_some(
                style
                    .gradient
                    .filter(|_| !pointed)
                    .map(zcel_core::GradientFill::gradient),
                |d, gradient| {
                    d.child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                styling::paint_gradient(gradient, bounds, window);
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                },
            );
        // Its gridlines, one device pixel on its right and bottom edge
        // as for single cells, which a fill covers.
        let gridlines = (!filled && self.state.show_gridlines()).then(|| {
            let line = || div().absolute().bg(colors::grid_line());
            [
                if self.state.right_to_left() {
                    line().top_0().left_0().w(px(hairline)).h_full()
                } else {
                    line().top_0().right_0().w(px(hairline)).h_full()
                },
                line().left_0().bottom_0().h(px(hairline)).w_full(),
            ]
        });
        // The shading of a selected range, as on single cells.
        let shade = self.shading().insets(m).map(|[left, top, right, bottom]| {
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .right(px(right))
                .bottom(px(bottom))
                .bg(colors::grid_selection_fill())
        });

        let lines: Vec<gpui::AnyElement> = Side::ALL
            .into_iter()
            .filter_map(|side| {
                let border = self.merged_border(m, side)?;
                let side = super::border_lines::seen(side, self.state.right_to_left());
                Some(super::border_lines::side_line(border, side, 0., (w, h)))
            })
            .collect();
        let shown = self.shown_value(anchor);
        // Turned text is painted over the whole block; its sides stay
        // upright, as in Excel.
        let editing = is_active && self.state.editor().is_some();
        let turned = (!editing)
            .then(|| self.turned_text(anchor, &style, (w, h), false, window))
            .flatten()
            .map(|text| {
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let mask = gpui::ContentMask { bounds };
                        window.with_content_mask(Some(mask), |window| {
                            text.paint(bounds.origin, window, cx);
                        });
                    },
                )
                .absolute()
                .size_full()
            });
        let content = match (self.state.editor(), shown.as_deref()) {
            // The entry is drawn over the cell (see `editor_overlay`).
            (Some(_), _) if is_active => Some(div().size_full().bg(colors::cell_bg())),
            (_, Some(_)) if turned.is_some() => None,
            (_, Some(value)) => {
                let room = w - crate::state::CELL_CHROME;
                let system = self.state.book.date_system();
                let format = self.state.shown_format(anchor);
                let rendered = self.rendered(anchor, value, format.as_ref());
                let style = self.inked(anchor, style, rendered.as_ref());
                let text = match value {
                    CellValue::Number(n) if !style.shrink => {
                        fit_number(*n, format.as_ref(), system, &style, room, window)
                    }
                    CellValue::Number(n) => match &format {
                        Some(format) => format.format_in(*n, system),
                        None => zcel_core::format_general(*n),
                    },
                    other => self.state.value_text(other),
                };
                let wraps = style.wraps() && matches!(value, CellValue::Text(_));
                let shrunk = (style.shrink && !wraps)
                    .then(|| super::styling::shrunk_font_size(window, &text, &style, room))
                    .flatten();
                let placed = super::styling::aligned(div().size_full().flex(), &style, value);
                let text = gpui::SharedString::from(text);
                let cell = super::styling::styled_text(placed, &style)
                    .overflow_hidden()
                    .when_some(shrunk, |d, size| d.text_size(px(size)));
                Some(if wraps {
                    cell.child(super::styling::wrapped_block(&style, value).child(text))
                } else {
                    cell.whitespace_nowrap().child(text)
                })
            }

            _ => None,
        };
        cell.children(shade)
            .children(gridlines.into_iter().flatten())
            .children(content)
            .children(turned)
            .children(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use zcel_core::{Book, SheetViewMode};

    /// A merged cell is drawn where its first cell is and as far as its
    /// last one ends: in Page Layout view too, where the first column and
    /// row in view have their page's margin before them.
    #[gpui::test]
    fn a_merged_cell_lies_over_its_cells_in_page_layout_view(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.set_view_mode(SheetViewMode::PageLayout));
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let s = &wb.state;
            assert!(s.origin_lead(Axis::Cols) > 0. && s.origin_lead(Axis::Rows) > 0.);
            for line in [0, 1, 3] {
                assert_eq!(wb.pane_x(line, true), s.col_offset(line));
                assert_eq!(wb.pane_y(line, true), s.row_offset(line));
            }
        });
    }
}
