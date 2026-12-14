//! Frozen panes in the view: the View menu (with the sheet's gridlines
//! and Show Formulas toggles), the divider drawn at the split, and
//! outlines of ranges that cross it.

use gpui::{Context, Div, Rgba, div, prelude::*, px};
use zcel_core::{CellRange, MAX_COLS, MAX_ROWS};

use super::document::Notice;
use super::{
    FreezeFirstColumn, FreezePanes, FreezeTopRow, HEADER_H, HEADER_W, ToggleFormulas,
    ToggleGridlines, UnfreezePanes, Workbook,
};
use crate::state::{FreezeError, GridState};

/// Thickness of the line between frozen and scrolling cells.
const SPLIT_W: f32 = 2.;

fn split_color() -> Rgba {
    super::colors::grid_freeze_line()
}

/// The View menu.
pub(super) fn view_menu() -> gpui::Menu {
    use gpui::MenuItem;
    gpui::Menu {
        disabled: false,
        name: "View".into(),
        items: vec![
            MenuItem::action("Freeze Panes", FreezePanes),
            MenuItem::action("Freeze Top Row", FreezeTopRow),
            MenuItem::action("Freeze First Column", FreezeFirstColumn),
            MenuItem::action("Unfreeze Panes", UnfreezePanes),
            MenuItem::separator(),
        ]
        .into_iter()
        .chain(super::split::menu_items())
        .chain([super::breaks::menu_item()])
        .chain([
            MenuItem::separator(),
            MenuItem::action("Gridlines", ToggleGridlines),
            MenuItem::action("Show Formulas", ToggleFormulas),
            MenuItem::separator(),
            MenuItem::action("Toolbar", super::toolbar::ToggleToolbar),
        ])
        .chain(super::status::menu_items())
        .collect(),
    }
}

/// The part of lines `lo..=hi` that a pane showing lines `first..end`
/// draws, as edges relative to the pane, which spans `start..stop` pixels
/// of the cell area. Edges where the range runs on into the other pane, or
/// off screen, are pulled just outside the pane so they are not drawn.
fn pane_part(
    (lo, hi): (u32, u32),
    (first, end): (u32, u32),
    (start, stop): (f32, f32),
    edge: impl Fn(u32) -> f32,
    size: impl Fn(u32) -> f32,
) -> Option<(f32, f32)> {
    let (a, b) = (lo.max(first), hi.min(end.checked_sub(1)?));
    let len = stop - start;
    if a > b || len <= 0. {
        return None;
    }
    let p0 = if a > lo { -4. } else { edge(a) - start };
    let p1 = if b < hi {
        len + 4.
    } else {
        edge(b) + size(b) - start
    };
    if p1 < 0. || p0 > len {
        return None;
    }
    Some((p0.max(-4.), p1.min(len + 4.)))
}

impl Workbook {
    /// Runs a freeze command, showing why it could not freeze.
    fn freeze(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState) -> Result<(), FreezeError>,
    ) {
        let mut result = Ok(());
        self.update(cx, |s| result = f(s));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        }
    }

    /// Handles the View menu's commands.
    pub(super) fn on_freeze_actions(root: Div, cx: &mut Context<Self>) -> Div {
        let root = root
            .on_action(cx.listener(|this, _: &ToggleGridlines, _, cx| {
                this.update(cx, GridState::toggle_gridlines);
            }))
            .on_action(cx.listener(|this, _: &ToggleFormulas, _, cx| {
                this.update(cx, GridState::toggle_show_formulas);
            }));
        root.on_action(cx.listener(|this, _: &FreezePanes, _, cx| {
            this.freeze(cx, GridState::freeze_panes);
        }))
        .on_action(cx.listener(|this, _: &FreezeTopRow, _, cx| {
            this.freeze(cx, GridState::freeze_top_row);
        }))
        .on_action(cx.listener(|this, _: &FreezeFirstColumn, _, cx| {
            this.freeze(cx, GridState::freeze_first_column);
        }))
        .on_action(cx.listener(|this, _: &UnfreezePanes, _, cx| {
            this.update(cx, GridState::unfreeze_panes);
        }))
    }

    /// Lines between the frozen rows and columns and the rest, across the
    /// headers too, for a grid whose cell area is `w` by `h`.
    pub(super) fn split_lines(&self, (w, h): (f32, f32)) -> Vec<Div> {
        let frozen = self.state.frozen();
        let mut lines = Vec::new();
        let x = self.state.frozen_width();
        if frozen.cols > 0 && x < w {
            lines.push(
                div()
                    .absolute()
                    .top_0()
                    .left(px(HEADER_W + x - SPLIT_W / 2.))
                    .w(px(SPLIT_W))
                    .h(px(HEADER_H + h))
                    .bg(split_color()),
            );
        }
        let y = self.state.frozen_height();
        if frozen.rows > 0 && y < h {
            lines.push(
                div()
                    .absolute()
                    .left_0()
                    .top(px(HEADER_H + y - SPLIT_W / 2.))
                    .h(px(SPLIT_W))
                    .w(px(HEADER_W + w))
                    .bg(split_color()),
            );
        }
        lines
    }

    /// Rectangles around `range` in a cell area `w` by `h`, dashed or thin:
    /// one per pane it shows in, clipped to that pane, with no edge along
    /// the split.
    pub(super) fn outlines(
        &self,
        range: CellRange,
        (color, dashed): (Rgba, bool),
        (w, h): (f32, f32),
    ) -> Vec<Div> {
        let frozen = self.state.frozen();
        let (fw, fh) = (
            self.state.frozen_width().min(w),
            self.state.frozen_height().min(h),
        );
        let col_panes = [
            ((0, frozen.cols), (0., fw)),
            ((frozen.cols, MAX_COLS), (fw, w)),
        ];
        let row_panes = [
            ((0, frozen.rows), (0., fh)),
            ((frozen.rows, MAX_ROWS), (fh, h)),
        ];
        let mut out = Vec::new();
        for (rows, (top, bottom)) in row_panes {
            let Some((y0, y1)) = pane_part(
                (range.start.row, range.end.row),
                rows,
                (top, bottom),
                |row| self.row_y(row),
                |row| self.state.shown_row_height(row),
            ) else {
                continue;
            };
            for (cols, (left, right)) in col_panes {
                let Some((x0, x1)) = pane_part(
                    (range.start.col, range.end.col),
                    cols,
                    (left, right),
                    |col| self.col_x(col),
                    |col| self.state.shown_col_width(col),
                ) else {
                    continue;
                };
                out.push(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(right - left))
                        .h(px(bottom - top))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left(px(x0 - 1.))
                                .top(px(y0 - 1.))
                                .w(px(x1 - x0 + 1.))
                                .h(px(y1 - y0 + 1.))
                                .when(dashed, |d| d.border_2().border_dashed())
                                .when(!dashed, |d| d.border_1())
                                .border_color(color),
                        ),
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::pane_part;

    #[test]
    fn outlines_split_into_panes_without_edges_at_the_split() {
        // Three frozen rows of 24px, then rows from 6 (row 3..6 scrolled off).
        let y = |row: u32| if row < 3 { row } else { row - 3 } as f32 * 24.;
        let size = |_| 24.;
        let frozen = ((0, 3), (0., 72.));
        let scrolling = ((3, 100), (72., 240.));
        let part = |range, (lines, span)| pane_part(range, lines, span, y, size);
        assert_eq!(part((1, 7), frozen), Some((24., 76.)), "open at the bottom");
        assert_eq!(part((1, 7), scrolling), Some((-4., 48.)), "open at the top");
        assert_eq!(part((1, 2), scrolling), None);
        assert_eq!(part((3, 4), scrolling), None, "scrolled off");
        assert_eq!(
            part((8, 200), scrolling),
            Some((48., 172.)),
            "runs off screen"
        );
        assert_eq!(
            pane_part((1, 2), (0, 0), (0., 0.), y, size),
            None,
            "no pane"
        );
    }
}
