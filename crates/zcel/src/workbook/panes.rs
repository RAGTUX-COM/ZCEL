//! Frozen panes in the view: the View menu (with the sheet's gridlines
//! and Show Formulas toggles), the divider drawn at the split, and
//! outlines of ranges that cross it.

use gpui::{Context, Div, Rgba, Styled, div, prelude::*, px};
use zcel_core::{CellRange, MAX_COLS, MAX_ROWS};

use super::document::Notice;
use super::{
    FreezeFirstColumn, FreezePanes, FreezeTopRow, SELECTION_BORDER, ToggleFormulas,
    ToggleGridlines, UnfreezePanes, Workbook, styling,
};
use crate::state::{FreezeError, GridState};

fn split_color() -> Rgba {
    super::colors::grid_freeze_line()
}

/// How a rectangle around a range of cells is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outline {
    /// A spill range's: a line one device pixel thick on the gridlines
    /// around the range, with a soft shadow outside it.
    Spill,
    /// The `index`th reference of a formula being edited: a border like
    /// the selection's, a device pixel of white inside it, the range
    /// tinted with its colour, and a small square on each corner.
    Reference(usize),
    /// The selection's border: two device pixels, on the gridlines that
    /// bound the range and one device pixel outside them on every side
    /// (`docs/design.md`, 3.7).
    Frame,
    /// One of several areas selected, and the active cell among them: a
    /// line one device pixel thick on the gridlines around it, as Excel
    /// draws them in place of the selection's border.
    Area,
    /// A dashed line where the selection's border would lie: the outline
    /// of what was copied, of a reference being pointed at, and of where
    /// a drag would fill or drop.
    Dashed,
}

/// `el` with a border `width` pixels thick on every side. The selection's
/// border is counted in device pixels, which the fixed border widths of
/// an element are not.
pub(super) fn bordered<E: Styled>(mut el: E, width: f32) -> E {
    let width = Some(gpui::AbsoluteLength::from(px(width)));
    let widths = &mut el.style().border_widths;
    (widths.top, widths.right, widths.bottom, widths.left) = (width, width, width, width);
    el
}

/// Where the border `outline` of cells spanning `x0..x1` and `y0..y1`
/// lies, as its left, top, width and height, the border drawn inside
/// them, and how thick it is, when a device pixel is `hairline` wide.
pub(super) fn outline_box(
    outline: Outline,
    (x0, x1): (f32, f32),
    (y0, y1): (f32, f32),
    hairline: f32,
) -> ([f32; 4], f32) {
    match outline {
        // On the gridline before the range and on its own last one.
        Outline::Spill | Outline::Area => (
            [
                x0 - hairline,
                y0 - hairline,
                x1 - x0 + hairline,
                y1 - y0 + hairline,
            ],
            hairline,
        ),
        // The gridline before the range is the device pixel before its
        // edge and the one after it its own last pixel; the border takes
        // those and one more outside each.
        Outline::Frame | Outline::Dashed | Outline::Reference(_) => {
            let border = SELECTION_BORDER * hairline;
            (
                [
                    x0 - border,
                    y0 - border,
                    x1 - x0 + border + hairline,
                    y1 - y0 + border + hairline,
                ],
                border,
            )
        }
    }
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
        ])
        .chain(super::views::menu_items())
        .chain([MenuItem::separator()])
        .chain(super::break_preview::menu_items())
        .chain([super::page_layout::menu_item()])
        .chain([MenuItem::separator()])
        .chain([
            MenuItem::action("Show Formulas", ToggleFormulas),
            MenuItem::separator(),
            MenuItem::action("Collapse the Ribbon", super::ribbon_view::ToggleRibbon),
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
        // One device pixel in place of the gridline that ends the frozen
        // rows or columns, as Excel draws it.
        let frozen = self.state.frozen();
        let (header_w, header_h) = self.header_size();
        let hairline = styling::hairline();
        let mut lines = Vec::new();
        let x = self.state.frozen_width();
        if frozen.cols > 0 && x < w {
            lines.push(
                div()
                    .absolute()
                    .top_0()
                    .left(px(header_w + self.state.view_x(x - hairline, hairline)))
                    .w(px(hairline))
                    .h(px(header_h + h))
                    .bg(split_color()),
            );
        }
        let y = self.state.frozen_height();
        if frozen.rows > 0 && y < h {
            lines.push(
                div()
                    .absolute()
                    // The headers are past the cells on a right-to-left
                    // sheet.
                    .left(px(if self.state.right_to_left() {
                        header_w
                    } else {
                        0.
                    }))
                    .top(px(header_h + y - hairline))
                    .h(px(hairline))
                    .w(px(header_w + w))
                    .bg(split_color()),
            );
        }
        lines
    }

    /// Rectangles around `range` in a cell area `w` by `h`, drawn as
    /// `outline` says: one per pane it shows in, clipped to that pane,
    /// with no edge along the split. A border lies partly outside its
    /// range, so each pane lets it out by its thickness: over the edge of
    /// the headers, as the selection's border is in Excel, and over the
    /// line of a freeze. An edge the range does not have in a pane is
    /// further out than that (see `pane_part`) and stays clipped.
    pub(super) fn outlines(
        &self,
        range: CellRange,
        (color, outline): (Rgba, Outline),
        (w, h): (f32, f32),
    ) -> Vec<Div> {
        let hairline = styling::hairline();
        let over = SELECTION_BORDER * hairline;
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
                    |col| self.state.col_offset(col),
                    |col| self.state.shown_col_width(col),
                ) else {
                    continue;
                };
                let ([x, y, width, height], border) =
                    outline_box(outline, (x0, x1), (y0, y1), hairline);
                // Worked out the way the sheet runs, and turned for a
                // right-to-left one: the pane's place in the cell area,
                // and the border's in the pane.
                let clip_w = right - left + over + hairline;
                let clip_x = self.state.view_x(left - over, clip_w);
                let x = crate::state::direction::mirrored(
                    self.state.right_to_left(),
                    clip_w,
                    x + over,
                    width,
                ) - over;
                let frame = || {
                    bordered(div(), border)
                        .absolute()
                        .left(px(x + over))
                        .top(px(y + over))
                        .w(px(width))
                        .h(px(height))
                };
                out.push(
                    div()
                        .absolute()
                        .left(px(clip_x))
                        .top(px(top - over))
                        .w(px(clip_w))
                        .h(px(bottom - top + over + hairline))
                        .overflow_hidden()
                        // Dashes show against the sheet's colour, also
                        // where they lie on the selection's border.
                        .when(outline == Outline::Dashed, |d| {
                            d.child(frame().border_color(super::colors::cell_bg()))
                        })
                        .when(outline == Outline::Spill, |d| {
                            d.children(super::sheet_look::spill_shadow([
                                x + over,
                                y + over,
                                width,
                                height,
                            ]))
                        })
                        .when_some(
                            match outline {
                                Outline::Reference(index) => Some(index),
                                _ => None,
                            },
                            |d, index| {
                                d.children(reference_inside(
                                    index,
                                    [x + over, y + over, width, height],
                                    border,
                                    hairline,
                                ))
                            },
                        )
                        .child(
                            frame()
                                .when(outline == Outline::Dashed, |d| d.border_dashed())
                                .border_color(color),
                        )
                        .when(matches!(outline, Outline::Reference(_)), |d| {
                            d.children(reference_corners(
                                color,
                                [x + over, y + over, width, height],
                                border,
                                hairline,
                            ))
                        }),
                );
            }
        }
        out
    }
}

/// Inside a reference's border `x, y, w, h` (the border `border` thick):
/// a device pixel of white, then the range tinted with the reference's
/// colour.
fn reference_inside(index: usize, [x, y, w, h]: [f32; 4], border: f32, hairline: f32) -> [Div; 1] {
    let inset = border;
    [bordered(div(), hairline)
        .absolute()
        .left(px(x + inset))
        .top(px(y + inset))
        .w(px((w - 2. * inset).max(0.)))
        .h(px((h - 2. * inset).max(0.)))
        .border_color(super::colors::cell_bg())
        .bg(super::sheet_look::ref_tint(index))]
}

/// The squares on a reference's corners, five device pixels in its colour
/// ringed by one of white, centred on the middle of its border.
fn reference_corners(color: Rgba, [x, y, w, h]: [f32; 4], border: f32, hairline: f32) -> Vec<Div> {
    let side = 7. * hairline;
    let (left, right) = (x + border / 2., x + w - border / 2.);
    let (top, bottom) = (y + border / 2., y + h - border / 2.);
    [(left, top), (right, top), (left, bottom), (right, bottom)]
        .into_iter()
        .map(|(cx, cy)| {
            bordered(div(), hairline)
                .absolute()
                .left(px(((cx - side / 2.) / hairline).round() * hairline))
                .top(px(((cy - side / 2.) / hairline).round() * hairline))
                .size(px(side))
                .border_color(super::colors::cell_bg())
                .bg(color)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Outline, outline_box, pane_part};

    #[test]
    fn the_selections_border_lies_on_and_outside_the_bounding_gridlines() {
        // B2:C3 of 64 by 20 pixel cells at 175 %, where a device pixel
        // is four sevenths of a pixel.
        let d = 1. / 1.75;
        let ([x, y, w, h], border) = outline_box(Outline::Frame, (64., 192.), (20., 60.), d);
        assert_eq!(border, 2. * d, "two device pixels");
        // Left and top: the gridline before the range and one pixel
        // more. Right and bottom: the range's own last pixel, which is
        // its gridline, and one pixel past it.
        assert_eq!((x, y), (64. - 2. * d, 20. - 2. * d));
        assert!((x + w - (192. + d)).abs() < 1e-4);
        assert!((y + h - (60. + d)).abs() < 1e-4);
        // What was copied is outlined in the same place, dashed.
        assert_eq!(
            outline_box(Outline::Dashed, (64., 192.), (20., 60.), d),
            ([x, y, w, h], border)
        );
        // At 100 % the border is two pixels and the range's contents
        // lose one at the right and bottom.
        let (at_100, border) = outline_box(Outline::Frame, (64., 192.), (20., 60.), 1.);
        assert_eq!((at_100, border), ([62., 18., 131., 43.], 2.));
        assert_eq!(
            outline_box(Outline::Spill, (64., 192.), (20., 60.), 1.).0,
            [63., 19., 129., 41.]
        );
        // A reference lies where the selection's border does.
        assert_eq!(
            outline_box(Outline::Reference(3), (64., 192.), (20., 60.), d),
            outline_box(Outline::Frame, (64., 192.), (20., 60.), d)
        );
    }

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
