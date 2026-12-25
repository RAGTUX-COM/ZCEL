//! View > Page Break Preview: the sheet drawn as the pages it prints on.
//! What does not print is grey, each page has its number behind its
//! cells, the print area has a solid blue line round it, a page break
//! someone put in is a solid line and one the paper makes a dashed one,
//! and every line is dragged to where it should be.
//!
//! The colours, the lines and the size of the numbers were measured in
//! Excel 365 for Windows at 175% (captures of its window): `#0000D0`
//! lines, three device pixels solid and two dashed nine on and three
//! off; `#A0A0A0` outside the pages, whatever fill a cell there has, and
//! no gridlines; the number in Arial, `#969696`, over the cells' fills
//! and under their text, as wide as about a third of the page or, on a
//! low page, as tall as about a quarter of it, in the middle.
//!
//! The pages come from `zcel_core::print` and are worked out once per
//! revision of the document and sheet shown, never per frame; where the
//! lines lie is the state's (`state/break_preview.rs`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, CursorStyle, Div, Hsla, MouseButton,
    MouseDownEvent, Pixels, Rgba, SharedString, Window, actions, canvas, div, fill, point,
    prelude::*, px, size,
};
use zcel_core::print::BreakPreview;
use zcel_core::{Axis, CellRef, SheetId, SheetViewMode};

use super::{Drag, Workbook, styling, theme};
use crate::state::{BreakGrip, BreakSegment, GridState, PageLabel};

actions!(zcel, [ViewNormal, ViewPageBreakPreview]);

/// The lines of the pages.
const LINE: u32 = 0x0000_D0FF;
/// What does not print.
const OFF_PAGE: u32 = 0xA0A0_A0FF;
/// The pages' numbers.
const NUMBER: u32 = 0x9696_96FF;
/// How thick a solid line and a dashed one are, in pixels at 100%; the
/// first is rounded down to the screen's pixels and the second to the
/// nearest, as Excel's are at 175%.
const SOLID: f32 = 2.;
const DASHED: f32 = 1.;
/// A dash and the gap after it, along the line.
const DASH: f32 = 5.;
const GAP: f32 = 1.75;
/// How near a line the pointer takes hold of it.
const GRAB: f32 = 3.;
/// The share of a page's width its number takes, and of its height.
const NUMBER_ACROSS: f32 = 0.35;
const NUMBER_DOWN: f32 = 0.27;
/// The font of the numbers, as in Excel.
const NUMBER_FONT: &str = "Arial";

/// A contrast theme draws the sheet in the window's colours, and the
/// preview's with them.
fn contrast() -> Option<theme::Theme> {
    let theme = theme::current();
    (theme.cell_bg != theme::Theme::LIGHT.cell_bg).then_some(theme)
}

fn line_color() -> Rgba {
    gpui::rgba(contrast().map_or(LINE, |t| t.cell_text))
}

/// The ground of a cell that does not print.
pub(super) fn off_page() -> Rgba {
    gpui::rgba(contrast().map_or(OFF_PAGE, |t| t.bg_disabled))
}

fn number_color() -> Rgba {
    gpui::rgba(contrast().map_or(NUMBER, |t| t.fg_disabled))
}

/// The pages of the sheet shown while it is in Page Break Preview, with
/// the revision and sheet they were worked out for.
#[derive(Default)]
pub(super) struct Preview {
    cache: Option<((u64, SheetId), Rc<BreakPreview>)>,
    /// The pages of the frame being drawn; none in another view.
    shown: Option<Rc<BreakPreview>>,
}

/// The View menu's items for the views.
pub(super) fn menu_items() -> [gpui::MenuItem; 2] {
    [
        gpui::MenuItem::action("Normal", ViewNormal),
        gpui::MenuItem::action("Page Break Preview", ViewPageBreakPreview),
    ]
}

/// What the cell menu has more in Page Break Preview, as Excel's has.
pub(super) fn context_items(state: &GridState) -> Vec<gpui::MenuItem> {
    use super::print::{
        ClearPrintArea, InsertPageBreak, OpenPageSetup, ResetPageBreaks, SetPrintArea,
    };
    use gpui::MenuItem;
    if !state.in_break_preview() {
        return Vec::new();
    }
    vec![
        MenuItem::separator(),
        MenuItem::action("Insert Page Break", InsertPageBreak),
        MenuItem::action("Reset All Page Breaks", ResetPageBreaks).disabled(state.is_grouped()),
        MenuItem::separator(),
        MenuItem::action("Set Print Area", SetPrintArea),
        MenuItem::action("Reset Print Area", ClearPrintArea),
        MenuItem::separator(),
        MenuItem::action("Page Setup…", OpenPageSetup),
    ]
}

impl Workbook {
    pub(super) fn on_view_mode_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ViewNormal, _, cx| {
            this.update(cx, |s| s.set_view_mode(SheetViewMode::Normal));
        }))
        .on_action(cx.listener(|this, _: &ViewPageBreakPreview, _, cx| {
            this.update(cx, |s| s.set_view_mode(SheetViewMode::PageBreakPreview));
        }))
    }

    /// Works out the pages for the frame about to be drawn, when the
    /// sheet shown is in Page Break Preview and the document or the sheet
    /// changed since they last were.
    pub(super) fn refresh_break_preview(&mut self) {
        if !self.state.in_break_preview() {
            self.break_preview.shown = None;
            return;
        }
        let key = (self.state.revision(), self.state.sheet());
        let pages = match &self.break_preview.cache {
            Some((k, pages)) if *k == key => pages.clone(),
            _ => Rc::new(self.state.break_preview()),
        };
        self.break_preview.cache = Some((key, pages.clone()));
        self.break_preview.shown = Some(pages);
    }

    /// Whether `cell` is drawn as one that does not print.
    pub(super) fn off_page(&self, cell: CellRef) -> bool {
        self.break_preview
            .shown
            .as_ref()
            .is_some_and(|pages| !pages.prints(cell))
    }

    /// The numbers of the pages with cells among `rows` and `cols`, for
    /// the canvas that paints the cells.
    pub(super) fn page_numbers(&self, rows: &[u32], cols: &[u32]) -> Vec<PageLabel> {
        match &self.break_preview.shown {
            Some(pages) => self.state.page_labels(pages, rows, cols),
            None => Vec::new(),
        }
    }

    /// The preview's lines over the cell area `w` by `h`: a canvas that
    /// paints them, a strip along each that takes hold of it, and the
    /// line a drag would leave.
    pub(super) fn break_preview_layer(
        &self,
        (w, h): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(pages) = &self.break_preview.shown else {
            return Vec::new();
        };
        let segments = self.state.break_segments(pages);
        let mut out: Vec<AnyElement> = Vec::new();
        let guide = match self.drag {
            Drag::PageBreak { grip, to } => self
                .state
                .break_guide(grip.axis(), to)
                .map(|at| (grip.axis(), at)),
            _ => None,
        };
        let painted = segments.clone();
        out.push(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        for segment in &painted {
                            paint_segment(segment, bounds.origin, window);
                        }
                        if let Some((axis, at)) = guide {
                            paint_guide(axis, at, bounds, window);
                        }
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .w(px(w))
            .h(px(h))
            .into_any_element(),
        );
        // Nothing is dragged while a cell is edited or a sheet protected
        // against it would refuse the result anyway.
        if self.state.editor().is_some() {
            return out;
        }
        for segment in segments {
            let across = segment.grip.axis() == Axis::Rows;
            let strip = div().absolute();
            let strip = if across {
                strip
                    .left(px(segment.from))
                    .top(px(segment.at - GRAB))
                    .w(px(segment.to - segment.from))
                    .h(px(2. * GRAB))
                    .cursor(CursorStyle::ResizeUpDown)
            } else {
                strip
                    .top(px(segment.from))
                    .left(px(segment.at - GRAB))
                    .h(px(segment.to - segment.from))
                    .w(px(2. * GRAB))
                    .cursor(CursorStyle::ResizeLeftRight)
            };
            let grip = segment.grip;
            out.push(
                strip
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus, cx);
                            let to = match grip {
                                BreakGrip::Break { at, .. } => at,
                                BreakGrip::Edge { .. } => u32::MAX,
                            };
                            this.drag = Drag::PageBreak { grip, to };
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// Follows the pointer, over `cell` at `position` in the window,
    /// with the line being dragged.
    pub(super) fn drag_break_to(
        &mut self,
        grip: BreakGrip,
        cell: CellRef,
        position: gpui::Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        let pointer = (
            f32::from(position.x) - dx - self.grid_left() - header_w,
            f32::from(position.y) - dy - self.grid_top() - header_h,
        );
        // At the edge of the cells the sheet scrolls on under the line.
        let origin = self.state.origin();
        let to = self.state.drag_break(grip, cell, pointer);
        if self.drag != (Drag::PageBreak { grip, to }) || self.state.origin() != origin {
            self.drag = Drag::PageBreak { grip, to };
            cx.notify();
        }
    }

    /// Lets the dragged line go before line `to`; a press that moved
    /// nowhere changes nothing.
    pub(super) fn drop_break(&mut self, grip: BreakGrip, to: u32, cx: &mut Context<Self>) {
        if to == u32::MAX {
            cx.notify();
            return;
        }
        self.update(cx, |s: &mut GridState| s.drop_break(grip, to));
    }
}

/// A length in pixels as whole pixels of the screen, at least one.
fn device(length: f32, scale: f32, round: fn(f32) -> f32) -> Pixels {
    px(round(length * scale).max(1.) / scale)
}

fn paint_segment(segment: &BreakSegment, origin: gpui::Point<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let snap = |v: f32| px((v * scale).round() / scale);
    let color: Hsla = line_color().into();
    let across = segment.grip.axis() == Axis::Rows;
    let thick = if segment.solid {
        device(SOLID, scale, f32::floor)
    } else {
        device(DASHED, scale, f32::round)
    };
    // The line lies over the gridline that ends the cells before it.
    let at = snap(segment.at) - px(((f32::from(thick) * scale + 1.) / 2.).floor() / scale);
    let quad = |from: Pixels, to: Pixels| {
        let (corner, extent) = if across {
            (point(from, at), size(to - from, thick))
        } else {
            (point(at, from), size(thick, to - from))
        };
        fill(Bounds::new(origin + corner, extent), color)
    };
    let (from, to) = (snap(segment.from), snap(segment.to));
    if segment.solid {
        window.paint_quad(quad(from, to));
        return;
    }
    let (dash, gap) = (
        device(DASH, scale, f32::round),
        device(GAP, scale, f32::round),
    );
    let mut start = from;
    while start < to {
        window.paint_quad(quad(start, (start + dash).min(to)));
        start += dash + gap;
    }
}

/// The line a drag would leave at `at` along `axis`, across the cell
/// area: grey, as thick as a solid one.
fn paint_guide(axis: Axis, at: f32, bounds: Bounds<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let thick = device(SOLID, scale, f32::floor);
    let at = px((at * scale).round() / scale) - thick / 2.;
    let (corner, extent) = match axis {
        Axis::Rows => (point(px(0.), at), size(bounds.size.width, thick)),
        Axis::Cols => (point(at, px(0.)), size(thick, bounds.size.height)),
    };
    let color: Hsla = number_color().into();
    window.paint_quad(fill(Bounds::new(bounds.origin + corner, extent), color));
}

/// The size of the font a page's number is drawn in, for a page `page`
/// pixels wide and high whose number is `advance` wide for each pixel of
/// the font's size.
fn number_size(page: (f32, f32), advance: f32) -> f32 {
    let across = NUMBER_ACROSS * page.0 / advance.max(0.1);
    across.min(NUMBER_DOWN * page.1)
}

/// Paints the pages' numbers over the cell area that starts at `origin`.
pub(super) fn paint_numbers(
    labels: &[PageLabel],
    origin: gpui::Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if labels.is_empty() {
        return;
    }
    let mut style = window.text_style();
    style.font_family = NUMBER_FONT.into();
    style.font_weight = gpui::FontWeight::NORMAL;
    style.font_style = gpui::FontStyle::Normal;
    style.color = number_color().into();
    for label in labels {
        let text = SharedString::from(format!("Page {}", label.number));
        let run = style.to_run(text.len());
        let shape = |size: f32, window: &Window| {
            window.text_system().shape_line(
                text.clone(),
                px(size),
                std::slice::from_ref(&run),
                None,
            )
        };
        // Measured at a size, the text is as wide at any other in
        // proportion.
        let advance = f32::from(shape(100., window).width) / 100.;
        let font = number_size(label.size, advance);
        if font < 1. {
            continue;
        }
        let line = shape(font, window);
        let line_height = px(styling::snap(font * 1.2));
        // The capitals and the tail of the `g` together are in the
        // middle, as Excel has them: the baseline a quarter of the size
        // below it.
        let baseline = label.center.1 + 0.253 * font;
        let top = baseline
            - (f32::from(line_height) + f32::from(line.ascent) - f32::from(line.descent)) / 2.;
        let left = label.center.0 - f32::from(line.width) / 2.;
        let at = origin + point(px(styling::snap(left)), px(styling::snap(top)));
        let _ = line.paint(at, line_height, gpui::TextAlign::Left, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for r in 0..120 {
            for c in 0..20 {
                book.set_input(sheet, CellRef::new(r, c), "1").unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn pressed(name: &str) -> bool {
        let button = seen::last_frame()
            .into_iter()
            .find(|a| a.label == name && a.role == gpui::Role::Button)
            .unwrap_or_else(|| panic!("no button named {name:?}"));
        button.toggled == Some(gpui::Toggled::True)
    }

    /// A place in the window `dx` and `dy` pixels into the cell area.
    fn in_cells(wb: &Workbook, dx: f32, dy: f32) -> gpui::Point<Pixels> {
        let (header_w, header_h) = wb.header_size();
        point(
            px(wb.grid_left() + header_w + dx),
            px(wb.grid_top() + header_h + dy),
        )
    }

    #[gpui::test]
    fn the_view_is_entered_and_left_and_a_break_is_dragged(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        assert!(pressed("Normal") && !pressed("Page Break Preview"));
        vcx.dispatch_action(ViewPageBreakPreview);
        vcx.run_until_parked();
        assert!(!pressed("Normal") && pressed("Page Break Preview"));
        let (zoom, breaks) = wb.read_with(vcx, |wb, _| {
            let pages = wb.break_preview.shown.clone().expect("the pages are shown");
            assert!(wb.off_page(CellRef::new(0, 20)) && !wb.off_page(CellRef::new(0, 19)));
            (wb.state.zoom(), pages.breaks.clone())
        });
        assert_eq!(zoom, 0.6, "as Excel first shows it");
        // The first automatic break down the columns, taken hold of in
        // the first row and let go in the middle of column C's left half.
        let col = breaks.iter().find(|b| b.axis == Axis::Cols).unwrap().at;
        let (from, to) = wb.read_with(vcx, |wb, _| {
            let s = &wb.state;
            let y = s.default_row_height() / 2.;
            (
                in_cells(wb, s.col_offset(col), y),
                in_cells(wb, s.col_offset(2) + 2., y),
            )
        });
        vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        let dragging = wb.read_with(vcx, |wb, _| wb.drag);
        let grip = BreakGrip::Break {
            axis: Axis::Cols,
            area: 0,
            at: col,
        };
        assert_eq!(dragging, Drag::PageBreak { grip, to: 2 });
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.page_setup().col_breaks, [2].into());
            assert_eq!(wb.state.active(), CellRef::new(0, 0), "no cell was clicked");
            let pages = wb.break_preview.shown.clone().unwrap();
            let first = pages.breaks.iter().find(|b| b.axis == Axis::Cols).unwrap();
            assert_eq!((first.at, first.manual), (2, true));
        });
        vcx.dispatch_action(ViewNormal);
        vcx.run_until_parked();
        assert!(pressed("Normal"));
        wb.read_with(vcx, |wb, _| {
            assert!(wb.break_preview.shown.is_none());
            assert_eq!(wb.state.zoom(), 1.);
        });
    }

    /// The sizes measured in Excel 365 at 175%: the page in device
    /// pixels, the number's ink there, and Arial's advance and ink for
    /// "Page 1" (3.17 and 2.91 of its size) or two digits (3.73, 3.6).
    #[test]
    fn a_number_is_a_third_of_its_page_wide_or_a_quarter_high() {
        let cases = [
            // Page, the ink's width, advance, ink per size.
            ((1079., 986.), 343., 3.17, 2.91),
            ((117., 541.), 39., 3.17, 2.91),
            ((237., 269.), 77., 3.17, 2.91),
            ((477., 541.), 156., 3.73, 3.6),
            ((357., 133.), 114., 3.73, 3.6),
        ];
        for (page, ink, advance, ink_per) in cases {
            let wide = number_size(page, advance) * ink_per;
            assert!(
                (wide - ink).abs() <= ink * 0.08,
                "{page:?}: {wide} for {ink}"
            );
        }
        // Low pages: the ink, capitals and tail, is 0.93 of the size high.
        for (page, high) in [((477., 65.), 17.), ((237., 65.), 17.), ((477., 133.), 32.)] {
            let ink = number_size(page, 3.73) * 0.93;
            assert!((ink - high).abs() <= 2., "{page:?}: {ink} for {high}");
        }
    }
}
