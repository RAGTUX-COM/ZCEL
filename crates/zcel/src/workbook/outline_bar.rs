//! The outline bar: the band left of the row headers and above the column
//! headers of a sheet with grouped rows or columns, as Excel draws it
//! (`docs/design.md`, 3.18). At the corner end of each band, a numbered
//! button for each level shows the sheet down to that level; beside the
//! lines, a bracket runs along each group to the button on its summary
//! line, a minus that hides the group or a plus that shows it, and a dot
//! marks each line a level further in.
//!
//! The bands lie outside the grid and its panes, so the grid starts
//! [`Workbook::grid_left`] into the sheet and the column headers that
//! much lower ([`Workbook::grid_top`] counts the top band). What each
//! band draws is worked out in `state/outline.rs`; here it is turned into
//! elements, the buttons with a name and a press for a screen reader.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, MouseButton, MouseDownEvent, Rgba, Stateful, Window, canvas, div,
    prelude::*, px, rgb,
};
use zcel_core::{Axis, PaneId};

use super::a11y_shell::{Access, Press, on_press};
use super::{Workbook, colors, panes, styling, theme};
use crate::state::{BarRect, BarShape, OutlineBar};

/// The digits of the numbered buttons, in pixels: Excel's are about five
/// high whatever the zoom.
const DIGIT_PX: f32 = 7.5;

/// A colour Excel's bar has in its light theme; in the dark theme and a
/// contrast theme, which were not measured, a token instead.
fn measured(excel: u32, instead: fn() -> Rgba) -> Rgba {
    let theme = theme::current();
    if theme.dark || theme.contrast {
        instead()
    } else {
        rgb(excel)
    }
}

fn ground() -> Rgba {
    measured(0xFFFFFF, colors::bg1)
}

fn mark_color() -> Rgba {
    measured(0xABABAB, colors::fg4)
}

/// The lines of one band of panes on screen and where the band lies.
struct Band {
    /// Where the band's cells start along the axis, from the top of the
    /// column headers (or the left of the row headers), and how long
    /// they are.
    start: f32,
    length: f32,
    /// Each line on screen with where it starts, from the band's start,
    /// and its size.
    lines: Vec<(u32, f32, f32)>,
}

impl Workbook {
    /// How wide the rows' outline bar is and how high the columns'; 0
    /// for a bar the sheet does not show. Page Layout view's rulers lie
    /// between the bars and the headers and are counted in.
    pub(super) fn outline_gutter(&self) -> (f32, f32) {
        let hairline = styling::hairline();
        let thickness = |axis| {
            self.state
                .outline_bar(axis, hairline)
                .map_or(0., |bar| bar.thickness())
        };
        let (ruler_w, ruler_h) = self.ruler_gutter();
        (
            thickness(Axis::Rows) + ruler_w,
            thickness(Axis::Cols) + ruler_h,
        )
    }

    /// Where the row headers start, from the left of the sheet: past the
    /// rows' outline bar.
    ///
    /// On a right-to-left sheet the bar is at the right, past the row
    /// headers, and this is how far the grid's origin is moved for the
    /// scroll bar before its cells (see `Workbook::direction_shift`).
    pub(super) fn grid_left(&self) -> f32 {
        if self.state.right_to_left() {
            self.direction_shift()
        } else {
            self.outline_gutter().0
        }
    }

    /// The lines of the pane entered that are on screen along `axis`,
    /// frozen ones first, each with its offset in the pane's cell area
    /// and its size.
    fn lines_on_screen(&self, axis: Axis) -> Vec<(u32, f32, f32)> {
        let s = &self.state;
        let frozen = s.frozen();
        match axis {
            Axis::Rows => {
                let height = s.viewport_height();
                (0..frozen.rows)
                    .filter(|row| !s.is_row_hidden(*row))
                    .take_while(|row| s.row_offset(*row) < height)
                    .chain(s.rows_on_screen(height - s.frozen_height()))
                    .map(|row| (row, s.row_offset(row), s.row_height(row)))
                    .collect()
            }
            Axis::Cols => {
                let width = s.viewport_width();
                (0..frozen.cols)
                    .filter(|col| !s.is_col_hidden(*col))
                    .take_while(|col| s.col_offset(*col) < width)
                    .chain(s.cols_on_screen(width - s.frozen_width()))
                    .map(|col| (col, s.col_offset(col), s.col_width(col)))
                    .collect()
            }
        }
    }

    /// The bands of lines along `axis`: one, or with the view split
    /// across the axis one for each side of the bar.
    fn outline_bands(&mut self, axis: Axis) -> Vec<Band> {
        let (header_w, header_h) = self.header_size();
        let header = match axis {
            Axis::Rows => header_h,
            Axis::Cols => header_w,
        };
        let Some(split) = self.state.split() else {
            let length = match axis {
                Axis::Rows => self.state.viewport_height(),
                Axis::Cols => self.state.viewport_width(),
            };
            return vec![Band {
                start: header,
                length,
                lines: self.lines_on_screen(axis),
            }];
        };
        let entered = self.state.entered_pane();
        let two = match axis {
            Axis::Rows => split.y > 0,
            Axis::Cols => split.x > 0,
        };
        let sides: &[bool] = if two { &[false, true] } else { &[true] };
        let bands = sides
            .iter()
            .map(|&far| {
                let pane = match axis {
                    Axis::Rows => PaneId::of(true, far),
                    Axis::Cols => PaneId::of(far, true),
                };
                self.state.enter_pane(pane);
                let b = self.state.pane_bounds(self.state.entered_pane());
                let (start, length) = match axis {
                    Axis::Rows => (b.top, b.height),
                    Axis::Cols => (b.left, b.width),
                };
                Band {
                    start: header + start,
                    length,
                    lines: self.lines_on_screen(axis),
                }
            })
            .collect();
        self.state.enter_pane(entered);
        bands
    }

    /// The outline bar along `axis`, `thickness` across: the numbered
    /// buttons beside the corner header and the marks beside the lines.
    fn outline_band(&mut self, axis: Axis, bar: OutlineBar, cx: &mut Context<Self>) -> Div {
        let sheet = self.state.sheet();
        let before = self.state.book.outline_summary_before(sheet, axis);
        let (header_w, header_h) = self.header_size();
        let header = match axis {
            Axis::Rows => header_h,
            Axis::Cols => header_w,
        };
        // A rectangle of the band as an element, the band's rows running
        // down and its columns across, in what is `extent` long. On a
        // right-to-left sheet both bands are mirrored, as Excel's are:
        // the columns' with the columns, and the rows' levels counted
        // from the right.
        let rtl = self.state.right_to_left();
        let thickness = bar.thickness();
        let mirrored = crate::state::direction::mirrored;
        let place = move |el: Div, r: BarRect, extent: f32| match axis {
            Axis::Rows => el
                .absolute()
                .top(px(r.along))
                .left(px(mirrored(rtl, thickness, r.across, r.breadth)))
                .h(px(r.length))
                .w(px(r.breadth)),
            Axis::Cols => el
                .absolute()
                .left(px(mirrored(rtl, extent, r.along, r.length)))
                .top(px(r.across))
                .w(px(r.length))
                .h(px(r.breadth)),
        };
        // The band of the columns is as long as the grid under it.
        let whole = header_w + self.state.full_width() + super::SCROLL_BAR;
        let band = div().relative().flex_none().bg(ground()).overflow_hidden();
        let band = match axis {
            Axis::Rows => band.w(px(bar.thickness())).h_full(),
            Axis::Cols => band.h(px(bar.thickness())).flex_1(),
        };
        // The numbered buttons, in the middle of the corner header's side.
        let side = bar.button(header);
        let levels = (1..=bar.levels).map(|level| {
            let at = BarRect {
                along: styling::snap((header - side) / 2.),
                across: bar.level_start(level) + styling::snap((bar.cell - side) / 2.),
                length: side,
                breadth: side,
            };
            let name = match axis {
                Axis::Rows => format!("Row outline level {level}"),
                Axis::Cols => format!("Column outline level {level}"),
            };
            let press: Press = std::rc::Rc::new(move |this: &mut Workbook, _: &mut Window, cx| {
                this.refusable(cx, |s| s.show_outline_levels(axis, level));
            });
            let id = (
                match axis {
                    Axis::Rows => "outline-level-rows",
                    Axis::Cols => "outline-level-cols",
                },
                usize::from(level),
            );
            let digit = div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(DIGIT_PX))
                .line_height(px(DIGIT_PX))
                .text_color(measured(0x646464, colors::fg2))
                .child(level.to_string());
            let button = outline_button(id, name, press, digit, cx);
            place(div(), at, whole).child(button)
        });
        let levels: Vec<Div> = levels.collect();
        let split_at = self.state.split().and_then(|split| {
            let at = match axis {
                Axis::Rows => split.y,
                Axis::Cols => split.x,
            };
            (at > 0).then_some(header + at as f32)
        });
        let mut clips = Vec::new();
        for (index, part) in self.outline_bands(axis).into_iter().enumerate() {
            let lines: Vec<u32> = part.lines.iter().map(|(line, _, _)| *line).collect();
            let marks = self.state.book.outline_marks(sheet, axis, &lines);
            let lines: Vec<_> = marks
                .into_iter()
                .zip(&part.lines)
                .map(|(mark, &(_, start, size))| (mark, start, size))
                .collect();
            let shapes = bar.shapes(&lines, before);
            let shapes = shapes.into_iter().map(|shape| match shape {
                BarShape::Mark(r) => place(div(), r, part.length)
                    .bg(mark_color())
                    .into_any_element(),
                BarShape::Button {
                    at,
                    line,
                    collapsed,
                } => {
                    let what = if collapsed { "Show" } else { "Hide" };
                    let name = match axis {
                        Axis::Rows => format!("{what} detail, row {}", line + 1),
                        Axis::Cols => {
                            format!("{what} detail, column {}", zcel_core::column_name(line))
                        }
                    };
                    let press: Press =
                        std::rc::Rc::new(move |this: &mut Workbook, _: &mut Window, cx| {
                            this.refusable(cx, |s| s.press_outline_button(axis, line));
                        });
                    let id = (
                        match (axis, index) {
                            (Axis::Rows, 0) => "outline-rows",
                            (Axis::Rows, _) => "outline-rows-2",
                            (Axis::Cols, 0) => "outline-cols",
                            (Axis::Cols, _) => "outline-cols-2",
                        },
                        line as usize,
                    );
                    let sign = canvas(
                        |_, _, _| (),
                        move |b, _, window, _| paint_sign(b, collapsed, window),
                    )
                    .size_full();
                    let button = outline_button(id, name, press, sign, cx);
                    place(div(), at, part.length)
                        .child(button)
                        .into_any_element()
                }
            });
            let clip = BarRect {
                along: part.start,
                across: 0.,
                length: part.length,
                breadth: bar.thickness(),
            };
            let shapes: Vec<AnyElement> = shapes.collect();
            clips.push(place(div(), clip, whole).overflow_hidden().children(shapes));
        }
        band.children(levels)
            .children(clips)
            .children(self.frozen_line_over(axis, header, bar, whole))
            .children(split_at.map(|at| Self::split_bar(axis == Axis::Cols, at, cx)))
    }

    /// The line under the frozen rows, or right of the frozen columns,
    /// across their outline bar, as Excel runs it.
    fn frozen_line_over(
        &self,
        axis: Axis,
        header: f32,
        bar: OutlineBar,
        whole: f32,
    ) -> Option<Div> {
        let s = &self.state;
        let (count, end, view) = match axis {
            Axis::Rows => (s.frozen().rows, s.frozen_height(), s.viewport_height()),
            Axis::Cols => (s.frozen().cols, s.frozen_width(), s.viewport_width()),
        };
        if count == 0 || end >= view {
            return None;
        }
        let at = header + end - bar.hairline;
        let at = px(match axis {
            Axis::Rows => at,
            Axis::Cols => {
                crate::state::direction::mirrored(s.right_to_left(), whole, at, bar.hairline)
            }
        });
        let (thin, across) = (px(bar.hairline), px(bar.thickness()));
        let line = div().absolute().bg(colors::grid_freeze_line());
        Some(match axis {
            Axis::Rows => line.left_0().top(at).w(across).h(thin),
            Axis::Cols => line.top_0().left(at).h(across).w(thin),
        })
    }

    /// `grid`, the sheet's grid or its panes, with the outline bars the
    /// sheet shows above it and to its left.
    pub(super) fn with_outline_bars(
        &mut self,
        grid: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hairline = styling::hairline();
        let rows = self.state.outline_bar(Axis::Rows, hairline);
        let cols = self.state.outline_bar(Axis::Cols, hairline);
        if rows.is_none() && cols.is_none() {
            return grid;
        }
        let left = rows.map_or(0., |bar| bar.thickness());
        // The rows' bar is past the row headers, which are at the right
        // on a right-to-left sheet.
        let rtl = self.state.right_to_left();
        let top = cols.map(|bar| {
            let corner = div().flex_none().w(px(left)).h_full().bg(ground());
            let band = self.outline_band(Axis::Cols, bar, cx);
            let row = div().flex().flex_none().h(px(bar.thickness()));
            if rtl {
                row.child(band).child(corner)
            } else {
                row.child(corner).child(band)
            }
        });
        let rows = rows.map(|bar| self.outline_band(Axis::Rows, bar, cx));
        let (before, after) = if rtl { (None, rows) } else { (rows, None) };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(top)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .children(before)
                    .child(div().flex_1().min_w_0().flex().flex_col().child(grid))
                    .children(after),
            )
            .into_any_element()
    }
}

/// A button of the outline bar, filling the square it is put in: a grey
/// face showing `sign`, inside a line of the bar's ground and a darker
/// one, a device pixel each. A press does not take the keyboard from the
/// grid.
fn outline_button(
    id: impl Into<gpui::ElementId>,
    name: String,
    press: Press,
    sign: impl IntoElement,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let hairline = styling::hairline();
    let el = Access::new(Role::Button, name).apply(div().id(id));
    let click = press.clone();
    on_press(el, cx, press)
        .size_full()
        .cursor_pointer()
        .bg(measured(0x828790, colors::stroke_control))
        .p(px(hairline))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                click(this, window, cx);
            }),
        )
        .child(
            panes::bordered(div(), hairline)
                .size_full()
                .border_color(ground())
                .bg(measured(0xE4E4E4, colors::bg1_hover))
                .hover(|d| d.bg(measured(0xD4D4D4, colors::bg1_pressed)))
                .child(sign),
        )
}

/// The minus of a button whose inside is `b`, eight device pixels long
/// and two thick whatever the zoom, or the plus that crosses it.
fn paint_sign(b: gpui::Bounds<gpui::Pixels>, plus: bool, window: &mut Window) {
    let s = window.scale_factor();
    let color = measured(0x646464, colors::fg2);
    let (x0, y0) = (f32::from(b.origin.x) * s, f32::from(b.origin.y) * s);
    let (w, h) = (f32::from(b.size.width) * s, f32::from(b.size.height) * s);
    let long = 8f32.min(w - 4.).max(2.);
    let (cx, cy) = ((x0 + w / 2.).round(), (y0 + h / 2.).round());
    let mut bar = |left: f32, top: f32, wide: f32, high: f32| {
        window.paint_quad(gpui::fill(
            gpui::Bounds::new(
                gpui::point(px(left / s), px(top / s)),
                gpui::size(px(wide / s), px(high / s)),
            ),
            color,
        ));
    };
    bar(cx - long / 2., cy - 1., long, 2.);
    if plus {
        bar(cx - 1., cy - long / 2., 2., long);
    }
}
