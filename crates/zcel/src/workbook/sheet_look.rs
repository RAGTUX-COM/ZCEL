//! What Excel draws on the sheet itself, over the cells: the dropdown
//! button of a filter heading and of a validation list, the marks of
//! notes and threaded comments, a spill range's border and the colours
//! of the references of a formula being edited. The sheet is white in
//! Excel's Black theme as in its White one, and so are these: their
//! colours are Excel's (measured at 175 % on Windows 11, `docs/design.md`
//! 3.7) in both, and the window's own colours in a contrast theme.

use gpui::{Div, Rgba, Window, canvas, div, prelude::*, px, rgb};

use super::{chrome, colors, panes, styling, theme};

/// A dropdown button's side at 100 %: 29 device pixels at 175 %.
pub(super) const DROPDOWN: f32 = 29. / 1.75;
/// The side of the button beside a pivot table's label at 100 %, how far
/// it is from its cell's left edge and how much further for each indent:
/// 17, 8 and 26 device pixels at 175 %.
const DRILL: f32 = 17. / 1.75;
const DRILL_LEFT: f32 = 8. / 1.75;
/// How far an indent moves it, and the room one button takes.
const DRILL_INDENT: f32 = 9.;
const DRILL_ROOM: f32 = 15.;
/// A note's mark: a right triangle with legs this long at 100 % (ten
/// device pixels at 175 %).
const NOTE_MARK: f32 = 10. / 1.75;
/// A threaded comment's mark: a flag this wide and half as tall (14 by 7
/// device pixels at 175 %), with a tail as tall under its right half.
const THREAD_MARK: f32 = 14. / 1.75;
/// How far the soft shadow round a spill range reaches.
const SPILL_SHADOW: f32 = 7.;

/// The references of a formula being edited, in turn. Their ranges are
/// tinted with the colour at a tenth.
const REF_COLORS: [u32; 7] = [
    0x326AC7, 0xC0353E, 0x8157B7, 0x007C20, 0xB03E84, 0xB64900, 0x267392,
];
const REF_TINT: f32 = 0.1;

/// A colour Excel draws on its sheet, the same in its White and Black
/// themes: like a document's colours, not the interface's, so not a
/// theme token.
fn sheet_rgb(colour: u32) -> Rgba {
    rgb(colour)
}

/// Excel's colour `excel` on the sheet, or in a contrast theme `instead`.
fn on_sheet(excel: u32, instead: fn() -> Rgba) -> Rgba {
    if theme::current().contrast {
        instead()
    } else {
        sheet_rgb(excel)
    }
}

/// The arrows between a formula and what it reads: blue, red where an
/// error comes that way, and black from or to another sheet. Picked by
/// zcel, not measured.
pub(super) fn trace_color(error: bool) -> Rgba {
    if error {
        on_sheet(0xFF0000, colors::danger_fg)
    } else {
        on_sheet(0x0000FF, colors::brand_fg)
    }
}

pub(super) fn trace_elsewhere() -> Rgba {
    on_sheet(0x000000, colors::fg1)
}

/// What the picture of another sheet is filled with.
pub(super) fn trace_sheet_fill() -> Rgba {
    on_sheet(0xFFFFFF, colors::bg1)
}

/// The colour of the `index`th reference of a formula: its border on the
/// sheet and its text in the entry.
pub(super) fn ref_color(index: usize) -> Rgba {
    on_sheet(REF_COLORS[index % REF_COLORS.len()], colors::brand_fg)
}

/// The tint laid over the `index`th reference's range; none in a
/// contrast theme, where it would dim the text.
pub(super) fn ref_tint(index: usize) -> Rgba {
    let color = ref_color(index);
    let alpha = if theme::current().contrast {
        0.
    } else {
        REF_TINT
    };
    Rgba { a: alpha, ..color }
}

/// The line round a spill range.
pub(super) fn spill_line() -> Rgba {
    on_sheet(0x3067C1, colors::spill)
}

/// Strips of soft grey outside the four sides of a box `x, y, w, h`,
/// fading out, as Excel shades round a spill range; none in a contrast
/// theme.
pub(super) fn spill_shadow([x, y, w, h]: [f32; 4]) -> Vec<Div> {
    if theme::current().contrast {
        return Vec::new();
    }
    let grey = sheet_rgb(0xE8E8E8);
    let clear = Rgba { a: 0., ..grey };
    let strip = |angle: f32| {
        div().absolute().bg(gpui::linear_gradient(
            angle,
            gpui::linear_color_stop(grey, 0.),
            gpui::linear_color_stop(clear, 1.),
        ))
    };
    let s = SPILL_SHADOW;
    vec![
        strip(0.).left(px(x)).top(px(y - s)).w(px(w)).h(px(s)),
        strip(180.).left(px(x)).top(px(y + h)).w(px(w)).h(px(s)),
        strip(270.).left(px(x - s)).top(px(y)).w(px(s)).h(px(h)),
        strip(90.).left(px(x + w)).top(px(y)).w(px(s)).h(px(h)),
    ]
}

/// Where a dropdown button goes beside a cell whose right edge (its
/// gridline's far side) is at `right`, in a row `row_h` tall: its left
/// edge and its top from the row's, and its side, as big as the row
/// leaves room for. A filter's button lies inside the cell against its
/// right gridline; a validation list's (`outside`) just past it. Both end
/// a device pixel above the bottom gridline.
pub(super) fn dropdown_place(right: f32, row_h: f32, zoom: f32, outside: bool) -> (f32, f32, f32) {
    let d = styling::hairline();
    let snap = |v: f32| (v / d).round() * d;
    let side = snap((DROPDOWN * zoom).min(row_h - 2. * d)).max(3. * d);
    let left = if outside { right } else { right - d - side };
    (snap(left), snap(row_h - 2. * d - side), side)
}

/// Where the button beside a pivot table's label goes: the label's cell
/// starts at `cell_left` in a row `row_h` tall, and the label, indented
/// `indent` times, makes `room` pixels for buttons. Its left edge, its top from the row's, and its side.
pub(super) fn drill_place(
    cell_left: f32,
    (indent, room): (u8, u8),
    row_h: f32,
    zoom: f32,
) -> (f32, f32, f32) {
    let d = styling::hairline();
    let snap = |v: f32| (v / d).round() * d;
    let side = snap((DRILL * zoom).min(row_h - 2. * d)).max(3. * d);
    let left = cell_left
        + (DRILL_LEFT + DRILL_INDENT * f32::from(indent) + (f32::from(room) - DRILL_ROOM).max(0.))
            * zoom;
    (snap(left), snap((row_h - side) / 2.), side)
}

/// The button that collapses (a minus) or expands (a plus) a pivot
/// table's item, `side` pixels square, as Excel draws it: a one-pixel
/// blue-grey border, a grey fill turning darker to the bottom right, and
/// a sign a device pixel thick.
pub(super) fn drill_button(side: f32, expanded: bool) -> Div {
    let hairline = styling::hairline();
    let fill = if theme::current().contrast {
        colors::bg1().into()
    } else {
        gpui::linear_gradient(
            135.,
            gpui::linear_color_stop(sheet_rgb(0xEBEDED), 0.),
            gpui::linear_color_stop(sheet_rgb(0xD8D8D8), 1.),
        )
    };
    let glyph = on_sheet(0x3D4E7C, colors::fg1);
    let inside = side - 2. * hairline;
    let snap = |v: f32| (v / hairline).round() * hairline;
    let (long, middle) = (snap(side * 9. / 17.), snap((inside - hairline) / 2.));
    let start = snap((inside - long) / 2.);
    let bar = |x: f32, y: f32, w: f32, h: f32| {
        let bar = div().absolute().left(px(x)).top(px(y));
        bar.w(px(w)).h(px(h)).bg(glyph)
    };
    panes::bordered(div(), hairline)
        .relative()
        .size(px(side))
        .border_color(on_sheet(0x9AAAC4, colors::fg1))
        .bg(fill)
        .child(bar(start, middle, long, hairline))
        .children((!expanded).then(|| bar(middle, start, hairline, long)))
}

/// What a dropdown button on the sheet shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dropdown {
    /// A plain arrow: a filter heading not filtered, a validation list.
    Arrow,
    /// A funnel and a small arrow: a filtered heading.
    Filtered,
}

/// A dropdown button `side` pixels square, as Excel draws it on the
/// sheet: a one-pixel grey border, a white fill turning faintly blue
/// down, and a grey arrow (or a funnel) in the middle.
pub(super) fn dropdown_button(side: f32, look: Dropdown) -> Div {
    let hairline = styling::hairline();
    let contrast = theme::current().contrast;
    let fill = if contrast {
        colors::bg1().into()
    } else {
        gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(sheet_rgb(0xFEFEFF), 0.),
            gpui::linear_color_stop(sheet_rgb(0xEFF2F6), 1.),
        )
    };
    let glyph = on_sheet(0x636466, colors::fg1);
    panes::bordered(div(), hairline)
        .size(px(side))
        .border_color(on_sheet(0xA6ACB3, colors::fg1))
        .bg(fill)
        .child(
            canvas(
                |_, _, _| (),
                move |b, _, window, _| paint_glyph(b, look, glyph, window),
            )
            .size_full(),
        )
}

/// The arrow (eleven device pixels wide and five tall at 175 %, whole
/// device pixels, centred) or the funnel of a dropdown button whose
/// inside is `b`.
fn paint_glyph(b: gpui::Bounds<gpui::Pixels>, look: Dropdown, color: Rgba, window: &mut Window) {
    let s = window.scale_factor();
    let side = f32::from(b.size.width.min(b.size.height));
    let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let dev = |v: f32| (v * s).round() / s;
    let triangle = |window: &mut Window, (cx, cy): (f32, f32), wide: f32| {
        // An odd number of device pixels wide, half as tall less a half.
        let w = ((wide * s / 2.).floor() * 2. + 1.).max(3.);
        let h = (w - 1.) / 2.;
        let (left, top) = (
            dev(cx) - (w / 2.).floor() / s,
            dev(cy) - (h / 2.).floor() / s,
        );
        let mut path = gpui::PathBuilder::fill();
        path.move_to(gpui::point(px(left), px(top)));
        path.line_to(gpui::point(px(left + w / s), px(top)));
        path.line_to(gpui::point(px(left + w / s / 2.), px(top + h / s)));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    match look {
        Dropdown::Arrow => {
            triangle(window, (x0 + side / 2., y0 + side / 2.), side * 0.37);
        }
        Dropdown::Filtered => {
            // A funnel on the left and a small arrow at the bottom right.
            let at =
                |fx: f32, fy: f32| gpui::point(px(dev(x0 + fx * side)), px(dev(y0 + fy * side)));
            let mut path = gpui::PathBuilder::fill();
            path.move_to(at(0.14, 0.24));
            path.line_to(at(0.64, 0.24));
            path.line_to(at(0.45, 0.48));
            path.line_to(at(0.45, 0.78));
            path.line_to(at(0.33, 0.70));
            path.line_to(at(0.33, 0.48));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
            triangle(window, (x0 + side * 0.78, y0 + side * 0.66), side * 0.26);
        }
    }
}

/// The button at cells just pasted, filled or inserted, `side` wide: what
/// was done and a small arrow, framed as the button of an error is.
pub(super) fn helper_button(name: &str, side: f32) -> Div {
    let color = on_sheet(0x424242, colors::fg1);
    panes::bordered(div(), styling::hairline())
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .border_color(on_sheet(0xA6ACB3, colors::fg1))
        .bg(on_sheet(0xFFFFFF, colors::bg1))
        .child(chrome::icon(name, side * 0.6, color))
        .child(chrome::icon("chevron_down", side * 0.35, color))
}

/// The button of Quick Analysis, `side` wide, in the same frame.
pub(super) fn quick_button(side: f32) -> Div {
    let color = on_sheet(0x424242, colors::fg1);
    panes::bordered(div(), styling::hairline())
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .border_color(on_sheet(0xA6ACB3, colors::fg1))
        .bg(on_sheet(0xFFFFFF, colors::bg1))
        .child(chrome::icon("table_lightning", side * 0.8, color))
}

/// The button beside a cell error checking marks, `side` wide: an
/// exclamation mark in a circle, in the frame of a dropdown button. Its
/// look is zcel's, not Excel's.
pub(super) fn error_button(side: f32) -> Div {
    panes::bordered(div(), styling::hairline())
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .border_color(on_sheet(0xA6ACB3, colors::fg1))
        .bg(on_sheet(0xFFFFFF, colors::bg1))
        .child(chrome::icon(
            "error_circle",
            side * 0.8,
            on_sheet(0xB64900, colors::fg1),
        ))
}

/// The green triangle in the top-left corner, at `(left, top)`, of a
/// cell error checking marks: as large as a note's. Its green is picked
/// by zcel, not measured. On a right-to-left sheet (`flip`) it is in the
/// top-right corner, as Excel has it, and `left` is the cell's right edge.
pub(super) fn error_mark((left, top): (f32, f32), zoom: f32, flip: bool) -> Div {
    let color = on_sheet(0x1E7B34, colors::fg1);
    let side = NOTE_MARK * zoom;
    let corner = canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let s = window.scale_factor();
            let dev = |v: f32| (v * s).round() / s;
            let (x, y) = (dev(f32::from(b.origin.x)), dev(f32::from(b.origin.y)));
            let w = dev(f32::from(b.size.width));
            let at = |x: f32, y: f32| gpui::point(px(x), px(y));
            let mut path = gpui::PathBuilder::fill();
            if flip {
                path.move_to(at(x + w, y));
                path.line_to(at(x, y));
                path.line_to(at(x + w, y + w));
            } else {
                path.move_to(at(x, y));
                path.line_to(at(x + w, y));
                path.line_to(at(x, y + w));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    );
    div()
        .absolute()
        .left(px(if flip { left - side } else { left }))
        .top(px(top))
        .size(px(side))
        .child(corner.size_full())
}

/// The mark in the top-right corner of a cell with a note (a red
/// triangle) or a threaded comment (a purple flag; grey once resolved),
/// whose right edge is at `right` and top at `top`, inside the gridlines,
/// at `zoom`. On a right-to-left sheet (`flip`) it is in the top-left
/// corner, as Excel has it, mirrored, and `right` is the cell's left edge.
pub(super) fn note_mark(
    threaded: bool,
    done: bool,
    (right, top): (f32, f32),
    zoom: f32,
    flip: bool,
) -> Div {
    let color = match (threaded, done) {
        (false, _) => on_sheet(0xFF0000, colors::fg1),
        (true, false) => on_sheet(0xBD67C9, colors::fg1),
        (true, true) => on_sheet(0xA6A6A6, colors::fg3),
    };
    let side = if threaded { THREAD_MARK } else { NOTE_MARK } * zoom;
    div()
        .absolute()
        .left(px(if flip { right } else { right - side }))
        .top(px(top))
        .size(px(side))
        .child(
            canvas(
                |_, _, _| (),
                move |b, _, window, _| {
                    let s = window.scale_factor();
                    let dev = |v: f32| (v * s).round() / s;
                    let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
                    let (x1, w) = (
                        dev(x0 + f32::from(b.size.width)),
                        dev(f32::from(b.size.width)),
                    );
                    let (x0, y0) = (dev(x0), dev(y0));
                    // A point `inward` from the cell's edge and `down`.
                    let at = |inward: f32, down: f32| {
                        let x = if flip { x0 + inward } else { x1 - inward };
                        gpui::point(px(x), px(y0 + down))
                    };
                    let mut path = gpui::PathBuilder::fill();
                    if threaded {
                        // A flag half as tall as wide, and under its
                        // outer half a tail as tall, pointing down at the
                        // edge.
                        let half = dev(w / 2.);
                        path.move_to(at(w, 0.));
                        path.line_to(at(0., 0.));
                        path.line_to(at(0., w));
                        path.line_to(at(half, half));
                        path.line_to(at(w, half));
                    } else {
                        path.move_to(at(w, 0.));
                        path.line_to(at(0., 0.));
                        path.line_to(at(0., w));
                    }
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                },
            )
            .size_full(),
        )
}

/// A note's box: yellow with black text in both themes, as Excel keeps
/// it on its white sheet, with a thin dark border. A threaded comment's
/// card is the window's, light or dark with the theme, as Excel's is.
/// Its background, text and border.
pub(super) fn note_box_colors(threaded: bool) -> (Rgba, Rgba, Rgba) {
    if threaded {
        (colors::bg1(), colors::fg1(), colors::stroke1())
    } else {
        (
            colors::note_bg(),
            colors::cell_text(),
            on_sheet(0x000000, colors::fg1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_take_excels_seven_colours_in_turn() {
        // The tints Excel fills their ranges with on white: each colour
        // at a tenth, to the unit.
        let tints = [
            0xEBF0F9, 0xF9EBEC, 0xF2EEF8, 0xE6F2E9, 0xF7ECF3, 0xF8EDE6, 0xE9F1F4,
        ];
        for (color, tint) in REF_COLORS.into_iter().zip(tints) {
            for shift in [16, 8, 0] {
                let c = f32::from(((color >> shift) & 0xFF) as u8);
                let t = f32::from(((tint >> shift) & 0xFF) as u8);
                let mixed = 255. - (255. - c) * REF_TINT;
                assert!((mixed - t).abs() <= 1.5, "{color:06X} {tint:06X}");
            }
        }
        // The eighth reference is the first's colour again.
        assert_eq!(ref_color(7), ref_color(0));
        assert_eq!(ref_color(1), sheet_rgb(0xC0353E));
    }

    #[test]
    fn a_filter_button_sits_against_the_right_gridline_a_pixel_up() {
        // In a test the device pixel is the pixel (no window scales it).
        let d = styling::hairline();
        // A 20-pixel row at 100 %: a 17-pixel button whose right side
        // meets the gridline (the cell's last pixel) and whose bottom is a
        // pixel above the bottom gridline.
        let (left, top, side) = dropdown_place(100., 20., 1., false);
        assert_eq!(side, (DROPDOWN / d).round() * d);
        assert_eq!(left + side, 100. - d);
        assert_eq!(top + side, 20. - 2. * d);
        // A list's button starts past the gridline.
        assert_eq!(dropdown_place(100., 20., 1., true).0, 100.);
        // A short row or a small zoom shrinks it.
        assert_eq!(dropdown_place(100., 12., 1., false).2, 12. - 2. * d);
        assert!(dropdown_place(100., 20., 0.5, false).2 < side);
    }

    #[test]
    fn marks_are_their_device_pixels_at_175_percent() {
        assert_eq!((NOTE_MARK * 1.75).round(), 10.);
        assert_eq!((THREAD_MARK * 1.75).round(), 14.);
        assert_eq!((DROPDOWN * 1.75).round(), 29.);
    }
}
