//! Cells painted straight onto the grid rather than built as elements.
//!
//! Most cells on a screen are plain: a value in one line of text, perhaps
//! a fill, nothing laid over them. An element apiece costs layout and
//! paint time that adds up to missed frames in a large window, so plain
//! cells are painted by one canvas under the rows, and a run of them in
//! a row is a single blank element that keeps the row's shape and takes
//! its clicks. Everything else (the active cell, merged cells, wrapped or
//! shrunk text, data bars and icons, links) is still an element of its
//! own, drawn by `render_cell`.

use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, Context, Div, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, SharedString, Window, canvas, div, fill, point, prelude::*, px, size,
};
use zcel_core::{CellRef, CellStyle, CellValue, HAlign, VAlign};

use super::{
    CELL_PAD, CellLayout, HEADER_H, HEADER_W, Workbook, colors, fit_number, links, styling,
};
use crate::state::ROW_CHROME;

/// A cell the canvas paints, placed relative to the cell area.
pub(super) struct PlainCell {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    background: Option<Hsla>,
    /// The colour of its bottom and right gridlines, when they show.
    border: Option<Hsla>,
    right_border: bool,
    text: Option<PlainText>,
}

struct PlainText {
    text: SharedString,
    style: CellStyle,
    /// A colour for the text other than the window's.
    color: Option<Hsla>,
    align: Side,
}

/// Where a cell's text sits across the cell.
#[derive(Clone, Copy)]
enum Side {
    Left,
    Center,
    Right,
}

/// The columns of a run of plain cells, each with its left and right
/// edge in the window.
pub(super) type Run = Vec<(u32, f32, f32)>;

impl PlainCell {
    /// Where the cell starts and ends across the window.
    pub(super) fn span(&self) -> (f32, f32) {
        let left = HEADER_W + self.left;
        (left, left + self.width)
    }
}

impl Workbook {
    /// How the canvas paints `cell`, or `None` when the cell needs an
    /// element of its own. Must agree with `render_cell` on how a cell it
    /// accepts looks.
    pub(super) fn plain_cell(
        &self,
        cell: CellRef,
        layout: &CellLayout,
        window: &Window,
    ) -> Option<PlainCell> {
        if cell == self.state.active()
            || self.state.merge_at(cell).is_some()
            || self.state.link_target(cell).is_some()
            || self.state.point_range().is_some_and(|r| r.contains(cell))
            || self.shown_rich(cell).is_some()
        {
            return None;
        }
        if self
            .state
            .conditional_look(cell)
            .is_some_and(|look| look.bar.is_some() || look.icon.is_some() || look.hide_value)
        {
            return None;
        }
        let style = links::link_look(self.state.style_at(cell), false);
        if style.shrink {
            return None;
        }
        let width = self.state.col_width(cell.col);
        let text = match self.shown_value(cell) {
            // Drawn by the row over its neighbours.
            _ if layout.spill.is_some() => None,
            None => None,
            Some(value) => {
                let value = &*value;
                if style.wraps() && matches!(value, CellValue::Text(_)) {
                    return None;
                }
                let room = width - 2. * CELL_PAD;
                let system = self.state.book.date_system();
                let format = self.state.format_at(cell);
                let rendered = match value {
                    CellValue::Number(n) => format.map(|f| f.render(*n, system)),
                    _ => None,
                };
                let text = match value {
                    CellValue::Number(n) => fit_number(*n, format, system, &style, room, window),
                    other => self.state.value_text(other),
                };
                // A `*x` fill is laid out by elements.
                if rendered
                    .as_ref()
                    .is_some_and(|r| r.text == text && r.fill.is_some())
                {
                    return None;
                }
                let color = match (style.font_color, style.shown_fill()) {
                    (Some(c), _) => Some(styling::color(c).into()),
                    (None, fill) => rendered
                        .and_then(|r| r.color)
                        .map(|c| styling::color(c).into())
                        .or_else(|| fill.map(|f| styling::contrast_text(f).into())),
                };
                let align = match (style.h_align, value) {
                    (HAlign::Left | HAlign::Justify, _) | (HAlign::General, CellValue::Text(_)) => {
                        Side::Left
                    }
                    (HAlign::Center | HAlign::Distributed, _)
                    | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => Side::Center,
                    (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => Side::Right,
                };
                (!text.is_empty()).then(|| PlainText {
                    text: text.into(),
                    style,
                    color,
                    align,
                })
            }
        };
        let fill: Option<Hsla> = style.shown_fill().map(|c| styling::color(c).into());
        let selection = self.state.selection();
        let selected = selection.contains(cell) && !selection.is_single();
        let gridlines = self.state.show_gridlines();
        Some(PlainCell {
            left: self.state.col_offset(cell.col),
            top: self.state.row_offset(cell.row),
            width,
            height: self.state.row_height(cell.row),
            background: if selected {
                Some(colors::selected(style.shown_fill().map(styling::color)).into())
            } else {
                fill
            },
            // A fill covers the cell's gridlines.
            border: fill.or_else(|| gridlines.then(|| colors::grid_line().into())),
            right_border: !layout.covered,
            text,
        })
    }

    /// The element standing in a row for a run of plain cells: as wide
    /// as they are, passing presses and drags on to the cell under the
    /// pointer.
    pub(super) fn plain_run(&self, row: u32, run: Run, cx: &mut Context<Self>) -> Div {
        let width = match (run.first(), run.last()) {
            (Some(first), Some(last)) => last.2 - first.1,
            _ => 0.,
        };
        let run: Rc<[(u32, f32, f32)]> = run.into();
        let cell_at = move |x: Pixels| {
            let x = f32::from(x);
            let col = run
                .iter()
                .find(|(_, _, right)| x < *right)
                .or(run.last())
                .map_or(0, |(col, _, _)| *col);
            CellRef::new(row, col)
        };
        let (down, menu, moved) = (cell_at.clone(), cell_at.clone(), cell_at);
        div()
            .w(px(width))
            .h(px(self.state.row_height(row)))
            .flex_none()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.cell_mouse_down(down(event.position.x), event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.cell_context_menu(menu(event.position.x), event, window, cx)
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    this.cell_mouse_move(moved(event.position.x), event, window, cx)
                }),
            )
    }
}

/// The canvas that paints `cells`, lying under the grid's rows.
pub(super) fn plain_layer(cells: Vec<PlainCell>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let origin = point(
                bounds.origin.x + px(HEADER_W),
                bounds.origin.y + px(HEADER_H),
            );
            // Behind the headers nothing is drawn, as when a last
            // partial row or column runs off the cell area.
            let area = Bounds::new(origin, bounds.size);
            window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                for cell in &cells {
                    paint_cell(cell, origin, window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn paint_cell(cell: &PlainCell, origin: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    let at = point(origin.x + px(cell.left), origin.y + px(cell.top));
    let bounds = Bounds::new(at, size(px(cell.width), px(cell.height)));
    if let Some(background) = cell.background {
        window.paint_quad(fill(bounds, background));
    }
    if let Some(border) = cell.border {
        let bottom = Bounds::new(
            point(at.x, at.y + px(cell.height - 1.)),
            size(px(cell.width), px(1.)),
        );
        window.paint_quad(fill(bottom, border));
        if cell.right_border {
            let right = Bounds::new(
                point(at.x + px(cell.width - 1.), at.y),
                size(px(1.), px(cell.height)),
            );
            window.paint_quad(fill(right, border));
        }
    }
    let Some(text) = &cell.text else {
        return;
    };
    let style = &text.style;
    // Text in the grid's own size takes the size and line height the
    // window gives an element's text, so both ways of drawing a cell
    // put its text in the same place.
    let (font_size, line_height) = if styling::own_size(style) {
        (px(styling::font_px(style)), px(styling::line_px(style)))
    } else {
        // Not `Window::line_height`, which rounds; text elements do not.
        let inherited = window.text_style();
        let font_size = inherited.font_size.to_pixels(window.rem_size());
        let line_height = inherited
            .line_height
            .to_pixels(font_size.into(), window.rem_size());
        (font_size, line_height)
    };
    let mut text_style = styling::paint_text_style(window, style);
    if let Some(color) = text.color {
        text_style.color = color;
    }
    let run = text_style.to_run(text.text.len());
    let line = window
        .text_system()
        .shape_line(text.text.clone(), font_size, &[run], None);
    // The gridlines take a pixel off the room the text is placed in, as
    // an element's borders do.
    let room_w = cell.width - if cell.right_border { 1. } else { 0. };
    let room_h = cell.height - 1.;
    // A text element is a whole number of pixels wide.
    let text_w = f32::from(line.width).ceil();
    let indent = styling::indent_px(style);
    let x = match text.align {
        Side::Left => CELL_PAD + indent,
        Side::Center => (room_w - text_w) / 2.,
        Side::Right => room_w - CELL_PAD - indent - text_w,
    };
    let line_h = f32::from(line_height);
    let y = match style.v_align {
        VAlign::Top => ROW_CHROME / 2.,
        VAlign::Center => (room_h - line_h) / 2.,
        VAlign::Bottom => room_h - ROW_CHROME / 2. - line_h,
    };
    // Layout puts elements on whole device pixels.
    let scale = window.scale_factor();
    let snap = |v: f32| (v * scale).round() / scale;
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let _ = line.paint(
            point(at.x + px(snap(x)), at.y + px(snap(y))),
            line_height,
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    });
}
