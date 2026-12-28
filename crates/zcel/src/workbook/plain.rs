//! Cells painted straight onto the grid rather than built as elements.
//!
//! Most cells on a screen are plain: a value in one line of text, perhaps
//! a fill, nothing laid over them. An element apiece costs layout and
//! paint time that adds up to missed frames in a large window, so plain
//! cells are painted by one canvas under the rows, and a run of them in
//! a row is a single blank element that keeps the row's shape and takes
//! its clicks. Everything else (the cell being edited, merged cells,
//! wrapped or shrunk text, data bars and icons, links) is still an
//! element of its own, drawn by `render_cell`.
//!
//! The canvas paints the ground of every cell, plain or not: its fill,
//! its gridlines and the shading of a selected range. Gridlines are one
//! device pixel on the cell's bottom and right edge, whatever the
//! window's scale, as in Excel (`docs/design.md`, 3.7).

use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, Context, Div, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, SharedString, Window, canvas, div, fill, point, prelude::*, px,
};
use zcel_core::{CellRange, CellRef, CellStyle, CellValue, Gradient, HAlign, VAlign};

use super::{CELL_PAD, CellLayout, Workbook, colors, fit_number, links, styling};
use crate::state::CELL_CHROME;

/// A cell the canvas paints, placed relative to the cell area.
pub(super) struct PlainCell {
    pub left: f32,
    top: f32,
    width: f32,
    height: f32,
    background: Option<Hsla>,
    /// A gradient fill, painted over the background.
    gradient: Option<&'static Gradient>,
    /// The colour of its bottom and right gridlines, when they show.
    border: Option<Hsla>,
    right_border: bool,
    /// The gridline between the cell and the next is at its left: the
    /// sheet runs from right to left.
    far_left: bool,
    /// The shading of a selected range over the cell, and how far it
    /// stops short of the cell's left, top, right and bottom edges.
    pub shade: Option<(Hsla, [f32; 4])>,
    /// An edge of the cell leans with turned text.
    pub lean: Option<super::turned::Lean>,
    text: Option<PlainText>,
}

struct PlainText {
    text: SharedString,
    style: CellStyle,
    /// A colour for the text other than the window's.
    color: Option<Hsla>,
    align: Side,
    /// An accounting underline runs across the cell under text, and
    /// under the digits alone under a number.
    underline_across: bool,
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
    /// Where the cell starts and ends across the window, whose row
    /// headers are `header_w` wide.
    pub(super) fn span(&self, header_w: f32) -> (f32, f32) {
        let left = header_w + self.left;
        (left, left + self.width)
    }
}

/// What decides the shading of selected cells, worked out once for all
/// the cells of a frame.
#[derive(Debug, Clone)]
pub(super) struct Shading {
    pub selection: CellRange,
    /// The other areas selected, when several are.
    pub others: Vec<CellRange>,
    /// The selection is one cell, merged or not.
    pub single: bool,
    pub active: CellRef,
    pub hairline: f32,
    /// The sheet runs from right to left: a range's first column is its
    /// right one.
    pub right_to_left: bool,
}

impl Shading {
    /// See [`shade_insets`].
    pub(super) fn insets(&self, cell: CellRange) -> Option<[f32; 4]> {
        // With several areas selected every cell of each is shaded but
        // the active one, an area of one cell too.
        let single = self.single && self.others.is_empty();
        let areas = std::iter::once(&self.selection).chain(&self.others);
        areas
            .filter_map(|area| shade_insets(*area, single, self.active, cell, self.hairline))
            .next()
            .map(|[start, top, end, bottom]| {
                if self.right_to_left {
                    [end, top, start, bottom]
                } else {
                    [start, top, end, bottom]
                }
            })
    }
}

/// How far the shading of the selected range `selection` stops short of
/// the left, top, right and bottom edges of the cells `cell` (one cell,
/// or the cells merged into one), or `None` when it is not shaded: the
/// active cell keeps its own fill, and so does a selection of one cell.
/// Excel leaves one device pixel (`hairline`) of the cells' own
/// background between the selection's border and the shading; the border
/// lies on the gridlines bounding the selection, which are the last
/// pixel of its last column and row, so the shading stops two pixels
/// short there.
pub(super) fn shade_insets(
    selection: CellRange,
    single: bool,
    active: CellRef,
    cell: CellRange,
    hairline: f32,
) -> Option<[f32; 4]> {
    if single || cell.contains(active) || !selection.contains(cell.start) {
        return None;
    }
    let inset = |edge: bool, by: f32| if edge { by * hairline } else { 0. };
    Some([
        inset(cell.start.col == selection.start.col, 1.),
        inset(cell.start.row == selection.start.row, 1.),
        inset(cell.end.col >= selection.end.col, 2.),
        inset(cell.end.row >= selection.end.row, 2.),
    ])
}

impl Workbook {
    /// What decides which cells the frame being drawn shades as selected.
    pub(super) fn shading(&self) -> Shading {
        let selection = self.state.selection();
        let mut others = self.state.areas();
        others.retain(|a| *a != selection);
        Shading {
            selection,
            others,
            single: self.state.selection_is_cell(),
            active: self.state.active(),
            hairline: styling::hairline(),
            right_to_left: self.state.right_to_left(),
        }
    }

    /// The ground the canvas paints under `cell`, whoever draws its
    /// contents: its fill, its gridlines and the selection's shading.
    pub(super) fn cell_ground(
        &self,
        cell: CellRef,
        layout: &CellLayout,
        shading: &Shading,
    ) -> PlainCell {
        self.ground(cell, &self.state.style_at(cell), layout, shading)
    }

    /// [`Self::cell_ground`] for a cell whose `style` is at hand.
    fn ground(
        &self,
        cell: CellRef,
        style: &CellStyle,
        layout: &CellLayout,
        shading: &Shading,
    ) -> PlainCell {
        let fill: Option<Hsla> = style.shown_fill().map(|c| styling::color(c).into());
        let gradient = style.gradient.map(zcel_core::GradientFill::gradient);
        let pointed = self.state.point_range().is_some_and(|r| r.contains(cell));
        let shade = shading.insets(CellRange::single(cell));
        // In Page Break Preview what does not print is grey, whatever
        // its fill, and has no gridlines.
        let off_page = self.off_page(cell);
        PlainCell {
            left: self.state.col_left(cell.col),
            top: self.state.row_offset(cell.row),
            width: self.state.col_width(cell.col),
            height: self.state.row_height(cell.row),
            background: if pointed {
                Some(colors::point_bg().into())
            } else if off_page {
                Some(super::break_preview::off_page().into())
            } else {
                fill
            },
            gradient: gradient.filter(|_| !pointed && !off_page),
            // A fill covers the cell's gridlines.
            border: (fill.is_none()
                && gradient.is_none()
                && !off_page
                && self.state.show_gridlines())
            .then(|| colors::grid_line().into()),
            right_border: !layout.covered,
            far_left: self.state.right_to_left(),
            shade: shade.map(|insets| (colors::grid_selection_fill().into(), insets)),
            lean: None,
            text: None,
        }
    }

    /// How the canvas paints `cell`, or `None` when the cell needs an
    /// element of its own for its contents. Must agree with `render_cell`
    /// on how a cell it accepts looks.
    pub(super) fn plain_cell(
        &self,
        cell: CellRef,
        layout: &CellLayout,
        shading: &Shading,
        window: &Window,
    ) -> Option<PlainCell> {
        let editing = self.state.editor().is_some() && cell == self.state.active();
        if editing
            || self.state.merge_at(cell).is_some()
            || self.state.link_target(cell).is_some()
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
        let style = self.sided(cell, links::link_look(self.state.style_at(cell), false));
        if style.shrink {
            return None;
        }
        let width = self.state.col_width(cell.col);
        let text = match self.shown_value(cell) {
            // Drawn by the row over its neighbours.
            _ if layout.spill.is_some() => None,
            // Drawn with the row's turned text (see `turned.rs`).
            _ if style.turn() != zcel_core::Rotation::None => None,
            None => None,
            Some(value) => {
                let value = &*value;
                if style.wraps() && matches!(value, CellValue::Text(_)) {
                    return None;
                }
                let room = width - CELL_CHROME;
                let system = self.state.book.date_system();
                let format = self.state.shown_format(cell);
                let format = format.as_ref();
                let rendered = self.rendered(cell, value, format);
                let text = match value {
                    CellValue::Number(n) => fit_number(*n, format, system, &style, room, window),
                    other => self.state.value_text(other),
                };
                // Fill alignment repeats what the cell shows across it.
                let text = if style.h_align == HAlign::Fill {
                    let text_width = styling::styled_text_width(window, &text, &style);
                    text.repeat(styling::fill_repeats(text_width, width))
                } else {
                    text
                };
                // A `*x` fill is laid out by elements.
                if rendered
                    .as_ref()
                    .is_some_and(|r| r.text == text && r.fill.is_some())
                {
                    return None;
                }
                let section = rendered.and_then(|r| r.color);
                let ink = self.state.text_color(cell, style.font_color, section);
                let color = match (ink, styling::ground_color(&style)) {
                    (Some(c), _) => Some(styling::color(c).into()),
                    (None, fill) => fill.map(|f| styling::automatic_text(f).into()),
                };
                let align = match (style.h_align, value) {
                    (HAlign::Left | HAlign::Justify | HAlign::Fill, _)
                    | (HAlign::General, CellValue::Text(_) | CellValue::Picture(_)) => Side::Left,
                    (HAlign::Center | HAlign::Distributed | HAlign::CenterAcross, _)
                    | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => Side::Center,
                    (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => Side::Right,
                };
                (!text.is_empty()).then(|| PlainText {
                    text: text.into(),
                    style,
                    color,
                    align,
                    underline_across: matches!(value, CellValue::Text(_)),
                })
            }
        };
        Some(PlainCell {
            text,
            ..self.ground(cell, &style, layout, shading)
        })
    }

    /// The element standing in a row for a run of plain cells: as wide
    /// as they are, passing presses and drags on to the cell under the
    /// pointer.
    pub(super) fn plain_run(&self, row: u32, run: Run, cx: &mut Context<Self>) -> Div {
        // From left to right, whichever way the sheet's columns run.
        let mut run = run;
        run.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (left, width) = match (run.first(), run.last()) {
            (Some(first), Some(last)) => (first.1, last.2 - first.1),
            _ => (0., 0.),
        };
        let run: Rc<[(u32, f32, f32)]> = run.into();
        // The run's edges are counted from the grid's left edge; a pane
        // right of a split bar has its grid that far into the window.
        let shift = self.state.pane_left(self.state.entered_pane()) + self.grid_left();
        let cell_at = move |x: Pixels| {
            let x = f32::from(x) - shift;
            let col = run
                .iter()
                .find(|(_, _, right)| x < *right)
                .or(run.last())
                .map_or(0, |(col, _, _)| *col);
            CellRef::new(row, col)
        };
        let (down, menu, moved) = (cell_at.clone(), cell_at.clone(), cell_at);
        div()
            .absolute()
            .top_0()
            .left(px(left))
            .w(px(width))
            .h(px(self.state.row_height(row)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.cell_mouse_down(down(event.position.x), event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.cell_right_mouse_down(menu(event.position.x), event, window, cx)
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    this.cell_mouse_move(moved(event.position.x), event, window, cx)
                }),
            )
    }
}

/// The canvas that paints `cells`, lying under the grid's rows, whose
/// cell area starts `header` (the row headers' width and the column
/// headers' height) from its corner.
///
/// `between` paints what lies over the cells' grounds and under their
/// text: the page numbers of Page Break Preview. `turned` is the turned
/// text of the cells, which runs on over its neighbours.
pub(super) fn plain_layer(
    cells: Vec<PlainCell>,
    turned: Vec<super::turned::TurnedOnGrid>,
    header: (f32, f32),
    between: impl Fn(gpui::Point<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let origin = point(
                bounds.origin.x + px(header.0),
                bounds.origin.y + px(header.1),
            );
            // Behind the headers nothing is drawn, as when a last
            // partial row or column runs off the cell area.
            let area = Bounds::new(origin, bounds.size);
            window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                // A cell's text is clipped to the cell, so the grounds
                // can all go first.
                for cell in &cells {
                    paint_ground(cell, origin, window);
                }
                // A leaning cell's fill lies under the shading of the
                // cells it leans over.
                for cell in &cells {
                    paint_shade(cell, origin, window);
                }
                between(origin, window, cx);
                for cell in &cells {
                    paint_text(cell, origin, window, cx);
                }
                super::turned::paint_cells(&turned, origin, window, cx);
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where the canvas paints `cell`. Layout puts elements on whole device
/// pixels, and so do these edges, so that the lines one device pixel
/// thick are sharp.
fn cell_bounds(cell: &PlainCell, origin: gpui::Point<Pixels>, window: &Window) -> Bounds<Pixels> {
    let scale = window.scale_factor();
    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
    let at = point(
        snap(origin.x + px(cell.left)),
        snap(origin.y + px(cell.top)),
    );
    let end = point(
        snap(origin.x + px(cell.left + cell.width)),
        snap(origin.y + px(cell.top + cell.height)),
    );
    Bounds::from_corners(at, end)
}

fn paint_ground(cell: &PlainCell, origin: gpui::Point<Pixels>, window: &mut Window) {
    let hairline = px(1. / window.scale_factor());
    let bounds = cell_bounds(cell, origin, window);
    let (at, end) = (bounds.origin, bounds.bottom_right());
    if let Some(lean) = cell.lean {
        paint_leaning_ground(cell, lean, bounds, origin, window);
        return;
    }
    if let Some(background) = cell.background {
        window.paint_quad(fill(bounds, background));
    }
    if let Some(gradient) = cell.gradient {
        styling::paint_gradient(gradient, bounds, window);
    }
    if let Some(border) = cell.border {
        let bottom = Bounds::from_corners(point(at.x, end.y - hairline), end);
        window.paint_quad(fill(bottom, border));
        if cell.right_border {
            let line = if cell.far_left {
                Bounds::from_corners(at, point(at.x + hairline, end.y))
            } else {
                Bounds::from_corners(point(end.x - hairline, at.y), end)
            };
            window.paint_quad(fill(line, border));
        }
    }
}

/// The ground of a cell with a leaning edge: its fill follows it, a gradient
/// as its middle colour, and only the gridline under it shows, and the one
/// after it where nothing hides it.
fn paint_leaning_ground(
    cell: &PlainCell,
    lean: super::turned::Lean,
    bounds: Bounds<Pixels>,
    origin: gpui::Point<Pixels>,
    window: &mut Window,
) {
    let (at, end) = (bounds.origin, bounds.bottom_right());
    let clip = Bounds::from_corners(
        point(origin.x + px(lean.clip.0), at.y),
        point(origin.x + px(lean.clip.1), end.y),
    );
    let ground = match cell.gradient {
        Some(gradient) => Some(styling::color(gradient.color_at(0.5)).into()),
        None => cell.background,
    };
    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
        if let Some(ground) = ground {
            let corners = [
                point(at.x + px(lean.fill.0), at.y),
                point(end.x + px(lean.fill.1), at.y),
                end,
                point(at.x, end.y),
            ];
            super::turned::paint_corners(&corners, ground, window);
        } else if let Some(border) = cell.border {
            let hairline = px(1. / window.scale_factor());
            let line = point(at.x, end.y - hairline);
            window.paint_quad(fill(Bounds::from_corners(line, end), border));
            if cell.right_border {
                let (left, right) = if cell.far_left {
                    (at.x, at.x + hairline)
                } else {
                    (end.x - hairline, end.x)
                };
                let line = Bounds::from_corners(point(left, at.y), point(right, end.y));
                window.paint_quad(fill(line, border));
            }
        }
    });
}

fn paint_shade(cell: &PlainCell, origin: gpui::Point<Pixels>, window: &mut Window) {
    if let Some((shade, [left, top, right, bottom])) = cell.shade {
        let bounds = cell_bounds(cell, origin, window);
        let (at, end) = (bounds.origin, bounds.bottom_right());
        let shaded = Bounds::from_corners(
            point(at.x + px(left), at.y + px(top)),
            point(end.x - px(right), end.y - px(bottom)),
        );
        if shaded.size.width > px(0.) && shaded.size.height > px(0.) {
            window.paint_quad(fill(shaded, shade));
        }
    }
}

fn paint_text(cell: &PlainCell, origin: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    let Some(text) = &cell.text else {
        return;
    };
    let scale = window.scale_factor();
    let bounds = cell_bounds(cell, origin, window);
    let at = bounds.origin;
    let style = &text.style;
    let (font_size, line_height) = (px(styling::font_px(style)), px(styling::line_px(style)));
    let mut text_style = styling::paint_text_style(window, style);
    if let Some(color) = text.color {
        text_style.color = color;
    }
    let run = text_style.to_run(text.text.len());
    let line = window
        .text_system()
        .shape_line(text.text.clone(), font_size, &[run], None);
    // The gridline takes a pixel off the room the text is placed in.
    let room_w = cell.width - 1.;
    let text_w = f32::from(line.width);
    let indent = styling::indent_px(style);
    let x = match text.align {
        Side::Left => CELL_PAD + indent,
        Side::Center => (room_w - text_w) / 2.,
        Side::Right => room_w - CELL_PAD - indent - text_w,
    };
    // A line is as tall as Excel's row of its font, the gridline's pixel
    // included, so text at the bottom sits on the cell's bottom edge.
    let line_h = f32::from(line_height);
    let y = match style.v_align {
        VAlign::Top => 0.,
        VAlign::Center => (cell.height - line_h) / 2.,
        VAlign::Bottom => cell.height - line_h,
    };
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
        if style.underline.is_accounting() || style.underline.is_double() {
            // A plain double underline is as wide as its text. An
            // accounting one runs across the cell under text, a pixel
            // past the digits under a number; no lower than the cell's last pixel above its
            // gridline.
            let (from, to) = if !style.underline.is_accounting() {
                (x, x + text_w)
            } else if text.underline_across {
                (CELL_PAD, room_w - CELL_PAD + 1.)
            } else {
                (x - 1., x + text_w + 1.)
            };
            let baseline = y + (line_h + f32::from(line.ascent) - f32::from(line.descent)) / 2.;
            let size = f32::from(font_size);
            let lines = if style.underline.is_accounting() {
                styling::accounting_lines(style.underline.is_double(), size, scale)
            } else {
                styling::double_lines(size, scale)
            };
            let lowest = lines.last().map_or(0., |(top, thick)| top + thick);
            let top = snap(baseline).min(cell.height - 1. - lowest);
            for (line_top, thick) in lines {
                let corner = point(at.x + px(snap(from)), at.y + px(top + line_top));
                let size = gpui::size(px(snap(to) - snap(from)), px(thick));
                window.paint_quad(fill(Bounds::new(corner, size), text_style.color));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    #[test]
    fn a_selected_range_is_shaded_but_for_its_active_cell() {
        let selection = range("B2:D5");
        let active = CellRef::new(1, 1);
        let shade = |cell: &str| shade_insets(selection, false, active, range(cell), 0.5);
        assert_eq!(shade("B2"), None, "the active cell keeps its own fill");
        assert_eq!(shade("A2"), None);
        assert_eq!(shade("E6"), None);
        // One device pixel is left inside the border at the left and
        // top, two at the right and bottom, where the border lies on the
        // range's own last pixel.
        assert_eq!(shade("C3"), Some([0., 0., 0., 0.]));
        assert_eq!(shade("B3"), Some([0.5, 0., 0., 0.]));
        assert_eq!(shade("C2"), Some([0., 0.5, 0., 0.]));
        assert_eq!(shade("D5"), Some([0., 0., 1., 1.]));
        assert_eq!(shade("B5"), Some([0.5, 0., 0., 1.]));
        // Cells merged into one are shaded as one.
        assert_eq!(shade("C4:D5"), Some([0., 0., 1., 1.]));
        assert_eq!(shade("B2:C3"), None, "the active cell is in them");
        // One selected cell is the active one: no shading at all.
        assert_eq!(
            shade_insets(range("B2"), true, active, range("B2"), 0.5),
            None
        );
    }
}
