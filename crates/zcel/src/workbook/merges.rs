//! Merged cells in the grid: the Format menu's merge commands, and each
//! merged cell drawn as one cell over the cells it covers.
//!
//! The covered cells are still drawn (and still take clicks, which select
//! the whole merged cell); the merged cell is laid over them in each pane
//! it shows in, clipped to that pane, so it scrolls, freezes, hides rows
//! and follows column widths the way the cells under it do.

use gpui::{Context, Div, MenuItem, Window, actions, div, prelude::*, px};
use zcel_core::{Border, CellRange, CellRef, CellValue, Side};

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
fn beside(at: CellRef, side: Side) -> Option<CellRef> {
    let (dr, dc) = match side {
        Side::Left => (0, -1),
        Side::Right => (0, 1),
        Side::Top => (-1, 0),
        Side::Bottom => (1, 0),
    };
    let to = at.offset(dr, dc);
    (to != at).then_some(to)
}

fn opposite(side: Side) -> Side {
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
            this.refusable(cx, |s| s.try_fill_down());
        }))
        .on_action(cx.listener(|this, _: &FillRight, _, cx| {
            this.refusable(cx, |s| s.try_fill_right());
        }))
    }

    /// Left edge of `col` in a pane, relative to the cell area: the frozen
    /// pane from column A, the scrolling one from the scroll origin.
    fn pane_x(&self, col: u32, scrolls: bool) -> f32 {
        if scrolls {
            self.state.frozen_width() + self.state.col_span(self.state.origin().col, col)
        } else {
            self.state.col_span(0, col)
        }
    }

    /// Top edge of `row` in a pane, relative to the cell area. Hidden rows
    /// take no space.
    fn pane_y(&self, row: u32, scrolls: bool) -> f32 {
        if scrolls {
            self.state.frozen_height() + self.state.row_span(self.state.origin().row, row)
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
                        let (x0, x1) = (
                            self.pane_x(m.start.col, cols.scrolls),
                            self.pane_x(m.end.col + 1, cols.scrolls),
                        );
                        let (y0, y1) = (
                            self.pane_y(m.start.row, rows.scrolls),
                            self.pane_y(m.end.row + 1, rows.scrolls),
                        );
                        let shown = y1 > y0
                            && x1 > cols.start
                            && x0 < cols.end
                            && y1 > rows.start
                            && y0 < rows.end;
                        shown.then(|| {
                            let at = (x0 - cols.start, y0 - rows.start);
                            self.merged_cell(*m, at, (x1 - x0, y1 - y0), window)
                        })
                    })
                    .collect();
                if !cells.is_empty() {
                    panes.push(
                        div()
                            .absolute()
                            .left(px(cols.start))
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

        let cell = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .flex()
            .bg(colors::cell_bg())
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
        let filled = style.shown_fill().is_some() || style.gradient.is_some();
        let gridlines = (!filled && self.state.show_gridlines()).then(|| {
            let line = || div().absolute().bg(colors::grid_line());
            [
                line().top_0().right_0().w(px(hairline)).h_full(),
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

        let lines: Vec<Div> = Side::ALL
            .into_iter()
            .filter_map(|side| {
                let border = self.merged_border(m, side)?;
                let t = border.style.width();
                // As for single cells: the left and top lines sit on the
                // neighbours' gridlines, and thick lines grow inward.
                let (left, top, width, height) = match side {
                    Side::Left => (-1., -1., t, h + 1.),
                    Side::Right => (w - t, -1., t, h + 1.),
                    Side::Top => (-1., -1., w + 1., t),
                    Side::Bottom => (-1., h - t, w + 1., t),
                };
                Some(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(width))
                        .h(px(height))
                        .bg(border
                            .color
                            .map_or(colors::auto_border(), super::styling::color)),
                )
            })
            .collect();
        let shown = self.shown_value(anchor);
        let content = match (self.state.editor(), shown.as_deref()) {
            // The entry is drawn over the cell (see `editor_overlay`).
            (Some(_), _) if is_active => Some(div().size_full().bg(colors::cell_bg())),
            (_, Some(value)) => {
                let room = w - crate::state::CELL_CHROME;
                let system = self.state.book.date_system();
                let text = match value {
                    CellValue::Number(n) if !style.shrink => fit_number(
                        *n,
                        self.state.format_at(anchor),
                        system,
                        &style,
                        room,
                        window,
                    ),
                    CellValue::Number(n) => match self.state.format_at(anchor) {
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
            .children(lines)
    }
}
