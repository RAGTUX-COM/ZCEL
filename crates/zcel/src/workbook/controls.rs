//! The controls of dialogs, flyouts and panes, each drawn once from the
//! tokens (`docs/design.md`, sections 2 and 3.11 to 3.13): button
//! (standard and brand), split button, checkbox, radio button, combo
//! box, text field, spin box, slider, tab strip, list, tooltip, and the
//! swatch and gallery cells.
//!
//! This is how a control looks and nothing else. A function here takes
//! the element a control is made on and the states that are known when
//! it is drawn (focused, selected, disabled), and dresses it; the pointer
//! states (hover, pressed) are GPUI's. What a control is to a screen
//! reader, what a press of it runs and where the keyboard goes from it
//! are `dialog.rs`, `widgets.rs` and `dialog_keys.rs`.
//!
//! The set is whole, so a control may wait here for the first surface
//! that uses it.
#![allow(dead_code)]

use gpui::{
    AnyView, BoxShadow, Canvas, Context, Div, HighlightStyle, PathBuilder, Render, Rgba,
    SharedString, Stateful, StyledText, UnderlineStyle, Window, canvas, div, point, prelude::*, px,
};

use super::colors;
use crate::icons;
use crate::workbook::tokens::{self, TokenStyle};

/// The least width of a button in a dialog's button row, and the space
/// between two of them (section 3.13: 78 wide, 10 apart).
pub(super) const BUTTON_W: f32 = 78.;
pub(super) const BUTTON_GAP: f32 = 10.;
/// The height of a dialog's title row (section 3.13).
pub(super) const TITLE_H: f32 = 30.;
/// The height of a tab of a dialog's tab strip (section 3.13).
pub(super) const TAB_H: f32 = 21.;
/// The height of a row of a list: the line of `type_body`. Excel's own
/// rows are 14 high, which clips a focus ring; see `docs/design.md`.
pub(super) const LIST_ROW_H: f32 = tokens::TYPE_BODY.line;
/// The side of a checkbox's box and of a radio button's circle.
pub(super) const MARK: f32 = 14.;
/// The side of a colour swatch and the space between two.
pub(super) const SWATCH: f32 = 18.;
pub(super) const SWATCH_GAP: f32 = 2.;
/// The width of the arrow half of a split button, a combo box's arrow
/// and a spin box's pair of arrows.
pub(super) const ARROW_W: f32 = 16.;
/// The thumb of a slider (section 3.10: 5 by 11).
const SLIDER_THUMB_W: f32 = 5.;
const SLIDER_THUMB_H: f32 = 11.;

/// The marks controls draw themselves, so that they need no font and no
/// icon file: a path in the element's text colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Glyph {
    Check,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    ChevronLeft,
    Close,
}

impl Glyph {
    /// The strokes of the mark in a unit square.
    fn strokes(self) -> &'static [&'static [(f32, f32)]] {
        match self {
            Self::Check => &[&[(0.2, 0.52), (0.42, 0.74), (0.82, 0.28)]],
            Self::ChevronDown => &[&[(0.24, 0.38), (0.5, 0.64), (0.76, 0.38)]],
            Self::ChevronUp => &[&[(0.24, 0.62), (0.5, 0.36), (0.76, 0.62)]],
            Self::ChevronRight => &[&[(0.38, 0.24), (0.64, 0.5), (0.38, 0.76)]],
            Self::ChevronLeft => &[&[(0.62, 0.24), (0.36, 0.5), (0.62, 0.76)]],
            Self::Close => &[&[(0.22, 0.22), (0.78, 0.78)], &[(0.78, 0.22), (0.22, 0.78)]],
        }
    }
}

/// `glyph` in a square of `size`, in the text colour around it.
pub(super) fn glyph(glyph: Glyph, size: f32) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let color = window.text_style().color;
            let side = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
            for stroke in glyph.strokes() {
                let mut path = PathBuilder::stroke(px((side / 10.).max(1.)));
                for (i, (x, y)) in stroke.iter().enumerate() {
                    let at = point(
                        bounds.origin.x + px(x * side),
                        bounds.origin.y + px(y * side),
                    );
                    if i == 0 {
                        path.move_to(at);
                    } else {
                        path.line_to(at);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(size))
    .flex_none()
}

/// An icon of the Fluent set by its base name (`text_bold`), 16 pixels
/// square in the text colour around it (`crate::icons` has the files);
/// `filled` asks for the variant a toggle shows while it is on. `None`
/// when the set has none by that name.
pub(super) fn icon(base: &str, filled: bool) -> Option<gpui::Svg> {
    let path = icons::file(icons::Set::Fluent, base, tokens::ICON as u32, filled)?;
    Some(gpui::svg().path(path).size(px(tokens::ICON)).flex_none())
}

/// A label as it is written, with `&` before its access key
/// ("&Horizontal:"), split into the text shown and the byte offset of the
/// key in it. An `&` that no letter or digit follows is itself.
pub(super) fn access_label(written: &str) -> (String, Option<usize>) {
    let mut text = String::with_capacity(written.len());
    let mut key = None;
    let mut chars = written.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' && key.is_none() && chars.peek().is_some_and(|n| n.is_alphanumeric()) {
            key = Some(text.len());
        } else {
            text.push(c);
        }
    }
    (text, key)
}

/// The access key at byte `at` of `text`, lower case.
pub(super) fn access_key(text: &str, at: Option<usize>) -> Option<char> {
    let c = text[at?..].chars().next()?;
    Some(c.to_lowercase().next().unwrap_or(c))
}

/// `text` with the letter at byte `key` underlined: an access key.
pub(super) fn underlined(text: &str, key: Option<usize>) -> StyledText {
    let styled = StyledText::new(SharedString::from(text.to_owned()));
    match key {
        Some(at) => {
            let end = at + text[at..].chars().next().map_or(0, char::len_utf8);
            styled.with_highlights([(
                at..end,
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(tokens::STROKE_THIN),
                        color: None,
                        wavy: false,
                    }),
                    ..Default::default()
                },
            )])
        }
        None => styled,
    }
}

/// The focus indicator of a control the keyboard is on: a ring just
/// inside its edge, so nothing moves and what the control shows stays
/// readable. (A shadow outside the box is painted under the whole of it,
/// and a control with no fill of its own would be covered.)
pub(super) fn focus_ring<E: Styled>(el: E, focused: bool) -> E {
    if !focused {
        return el;
    }
    el.shadow(vec![ring(colors::stroke_focus(), tokens::STROKE_THICK)])
}

/// An inset ring of `width` in `color`.
fn ring(color: Rgba, width: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), color.into())
        .spread_radius(px(width))
        .inset()
}

/// Which of the two buttons a button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    /// `bg1` with a `stroke_control` border.
    Standard,
    /// The default button of a dialog: `brand_bg` with `fg_on_brand`.
    Brand,
    /// A button with no border at rest: a tool of the mini toolbar, a
    /// dialog's close button. `on` is a toggle that is on.
    Subtle { on: bool },
}

/// A button: 24 high, radius 4, its text centred.
pub(super) fn button(
    el: Stateful<Div>,
    look: Button,
    focused: bool,
    disabled: bool,
) -> Stateful<Div> {
    let el = el
        .h(px(tokens::CONTROL_H))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .radius_medium()
        .border_1()
        .whitespace_nowrap();
    let el = match look {
        Button::Subtle { .. } => el.min_w(px(tokens::CONTROL_H)).px_1(),
        _ => el.px_3(),
    };
    if disabled {
        let el = el.text_color(colors::fg_disabled());
        return match look {
            Button::Subtle { .. } => el.border_color(gpui::transparent_black()),
            _ => el.bg(colors::bg_disabled()).border_color(colors::stroke1()),
        };
    }
    let el = el.cursor_pointer();
    match look {
        Button::Standard => focus_ring(
            el.bg(colors::bg1())
                .border_color(colors::stroke_control())
                .hover(|d| d.bg(colors::bg1_hover()))
                .active(|d| d.bg(colors::bg1_pressed())),
            focused,
        ),
        Button::Brand => {
            let el = el
                .bg(colors::brand_bg())
                .border_color(colors::brand_bg())
                .text_color(colors::fg_on_brand())
                .hover(|d| {
                    d.bg(colors::brand_bg_hover())
                        .border_color(colors::brand_bg_hover())
                })
                .active(|d| {
                    d.bg(colors::brand_bg_pressed())
                        .border_color(colors::brand_bg_pressed())
                });
            if focused {
                // The ring, and a line of the text's colour inside it so
                // that it shows on the brand colour.
                el.border_color(colors::stroke_focus()).shadow(vec![
                    ring(colors::stroke_focus(), tokens::STROKE_THIN),
                    ring(colors::fg_on_brand(), tokens::STROKE_THICK),
                ])
            } else {
                el
            }
        }
        Button::Subtle { on } => focus_ring(
            el.border_color(gpui::transparent_black())
                .hover(|d| d.bg(colors::bg1_hover()))
                .active(|d| d.bg(colors::bg1_pressed()))
                .when(on, |d| {
                    d.bg(colors::bg1_selected())
                        .border_color(colors::stroke_accessible())
                }),
            focused,
        ),
    }
}

/// A split button: `main`, which runs the command, and `arrow`, which
/// opens its menu, as two halves of one outline. The halves are made by
/// the caller, each with its own press; this joins them.
pub(super) fn split_button(main: Stateful<Div>, arrow: Stateful<Div>, disabled: bool) -> Div {
    split_button_sized(main, arrow, disabled, ARROW_W - 4.)
}

/// [`split_button`] with an arrow half `arrow_w` wide: the ribbon's is
/// wider than a dialog's (`docs/design.md`, section 3.3).
pub(super) fn split_button_sized(
    main: Stateful<Div>,
    arrow: Stateful<Div>,
    disabled: bool,
    arrow_w: f32,
) -> Div {
    let half = move |el: Stateful<Div>| {
        let el = el
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .when(disabled, |d| d.text_color(colors::fg_disabled()));
        if disabled {
            el
        } else {
            el.cursor_pointer()
                .hover(|d| d.bg(colors::bg1_hover()))
                .active(|d| d.bg(colors::bg1_pressed()))
        }
    };
    div()
        .h(px(tokens::CONTROL_H))
        .flex()
        .flex_none()
        .items_center()
        .radius_medium()
        .overflow_hidden()
        .child(half(main).px_1().min_w(px(tokens::CONTROL_H - 2.)))
        .child(
            half(arrow)
                .flex_none()
                .w(px(arrow_w))
                .text_color(if disabled {
                    colors::fg_disabled()
                } else {
                    colors::fg2()
                })
                .child(glyph(Glyph::ChevronDown, 8.)),
        )
}

/// The box of a checkbox, ticked when `checked`.
pub(super) fn check_mark(checked: bool, disabled: bool) -> Div {
    check_mark_sized(checked, disabled, MARK)
}

/// [`check_mark`] with a box `side` wide: the ribbon's is a pixel
/// smaller than a dialog's.
pub(super) fn check_mark_sized(checked: bool, disabled: bool, side: f32) -> Div {
    let line = if disabled {
        colors::fg_disabled()
    } else if checked {
        colors::brand_bg()
    } else {
        colors::stroke_accessible()
    };
    div()
        .size(px(side))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .radius_small()
        .border_1()
        .border_color(line)
        .when(!checked, |d| d.bg(colors::bg1()))
        .when(checked, |d| {
            d.bg(line)
                .text_color(colors::fg_on_brand())
                .child(glyph(Glyph::Check, side - 2.))
        })
}

/// The box of a checkbox that stands for several, some of them ticked.
pub(super) fn part_mark() -> Div {
    check_mark(false, false).child(
        div()
            .size(px(MARK - 6.))
            .radius_small()
            .bg(colors::brand_bg()),
    )
}

/// The circle of a radio button, with its dot when `chosen`.
pub(super) fn radio_mark(chosen: bool, disabled: bool) -> Div {
    let line = if disabled {
        colors::fg_disabled()
    } else if chosen {
        colors::brand_bg()
    } else {
        colors::stroke_accessible()
    };
    div()
        .size(px(MARK))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .radius_circular()
        .border_1()
        .border_color(line)
        .bg(colors::bg1())
        .when(chosen, |d| {
            d.child(div().size(px(MARK - 6.)).radius_circular().bg(line))
        })
}

/// A checkbox or a radio button: its `mark`, then its label, in a row
/// the focus ring goes round.
pub(super) fn marked(
    el: Stateful<Div>,
    mark: Div,
    label: impl IntoElement,
    focused: bool,
    disabled: bool,
) -> Stateful<Div> {
    focus_ring(el, focused)
        .min_h(px(LIST_ROW_H + 2.))
        .px_0p5()
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .radius_medium()
        .whitespace_nowrap()
        .when(disabled, |d| d.text_color(colors::fg_disabled()))
        .when(!disabled, |d| d.cursor_pointer())
        .child(mark)
        .child(div().child(label))
}

/// The box of a text field, a combo box or a spin box: `bg1`, a
/// `stroke_control` border, radius 4; with the caret (`active`) the
/// border is `stroke_focus`, as section 8.1 has a text field.
pub(super) fn field_box<E: Styled>(el: E, active: bool, disabled: bool) -> E {
    let el = el
        .radius_medium()
        .border_1()
        .border_color(if disabled {
            colors::stroke1()
        } else if active {
            colors::stroke_focus()
        } else {
            colors::stroke_control()
        })
        .bg(if disabled {
            colors::bg_disabled()
        } else {
            colors::bg1()
        });
    if disabled {
        el.text_color(colors::fg_disabled())
    } else {
        el
    }
}

/// A text field: [`field_box`] at a control's height, its text clipped.
pub(super) fn text_field(el: Stateful<Div>, active: bool, disabled: bool) -> Stateful<Div> {
    field_box(el, active, disabled)
        .h(px(tokens::CONTROL_H))
        .px_1p5()
        .flex()
        .items_center()
        .overflow_hidden()
        .when(!disabled, |d| d.cursor_text())
}

/// A combo box showing `value`, with its arrow: the closed part of a
/// dropdown. `open` is whether its list is showing.
pub(super) fn combo_box(
    el: Stateful<Div>,
    value: impl IntoElement,
    focused: bool,
    open: bool,
    disabled: bool,
) -> Stateful<Div> {
    combo_box_sized(el, value, focused, open, disabled, ARROW_W)
}

/// [`combo_box`] with an arrow part `arrow_w` wide: the ribbon's is
/// narrower than a dialog's.
pub(super) fn combo_box_sized(
    el: Stateful<Div>,
    value: impl IntoElement,
    focused: bool,
    open: bool,
    disabled: bool,
    arrow_w: f32,
) -> Stateful<Div> {
    let el = focus_ring(field_box(el, open, disabled), focused)
        .h(px(tokens::CONTROL_H))
        .pl_1p5()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex_1()
                .whitespace_nowrap()
                .overflow_hidden()
                .child(value),
        )
        .child(
            div()
                .w(px(arrow_w))
                .h_full()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .text_color(if disabled {
                    colors::fg_disabled()
                } else {
                    colors::fg2()
                })
                .child(glyph(Glyph::ChevronDown, 8.)),
        );
    if disabled {
        el
    } else {
        el.cursor_pointer()
            .hover(|d| d.border_color(colors::stroke_control_hover()))
    }
}

/// The list a combo box drops: a flyout of [`list_row`]s under it.
pub(super) fn dropdown_list(el: Stateful<Div>) -> Stateful<Div> {
    el.py_0p5()
        .flex()
        .flex_col()
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke_accessible())
        .radius_medium()
        .elevation(tokens::SHADOW16)
        .type_body()
        .text_color(colors::fg1())
}

/// The pair of arrows at the right of a spin box; `up` and `down` are
/// made by the caller with their presses.
pub(super) fn spin_arrows(up: Stateful<Div>, down: Stateful<Div>, disabled: bool) -> Div {
    let half = move |el: Stateful<Div>, glyph_of: Glyph| {
        let el = el
            .w_full()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(glyph(glyph_of, 7.));
        if disabled {
            el
        } else {
            el.cursor_pointer()
                .hover(|d| d.bg(colors::bg1_hover()))
                .active(|d| d.bg(colors::bg1_pressed()))
        }
    };
    div()
        .w(px(ARROW_W))
        .h_full()
        .flex()
        .flex_col()
        .flex_none()
        .border_l_1()
        .border_color(colors::stroke1())
        .text_color(if disabled {
            colors::fg_disabled()
        } else {
            colors::fg2()
        })
        .child(half(up, Glyph::ChevronUp))
        .child(half(down, Glyph::ChevronDown))
}

/// A slider `width` long with its thumb at `at` of the way (0 to 1): a
/// track one pixel thick and a thumb 5 by 11, both `slider`.
pub(super) fn slider(el: Stateful<Div>, at: f32, width: f32, focused: bool) -> Stateful<Div> {
    let travel = width - SLIDER_THUMB_W;
    focus_ring(el, focused)
        .relative()
        .w(px(width))
        .h(px(tokens::CONTROL_H))
        .flex_none()
        .radius_medium()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left_0()
                .top(px((tokens::CONTROL_H - tokens::STROKE_THIN) / 2.))
                .w_full()
                .h(px(tokens::STROKE_THIN))
                .bg(colors::slider()),
        )
        .child(
            div()
                .absolute()
                .left(px(travel * at.clamp(0., 1.)))
                .top(px((tokens::CONTROL_H - SLIDER_THUMB_H) / 2.))
                .w(px(SLIDER_THUMB_W))
                .h(px(SLIDER_THUMB_H))
                .bg(colors::slider()),
        )
}

/// A tab of a tab strip. The selected one joins the page under it: it
/// has the page's background and no line below.
pub(super) fn tab(el: Stateful<Div>, selected: bool, focused: bool) -> Stateful<Div> {
    focus_ring(el, focused)
        .h(px(TAB_H))
        .px_2()
        .flex()
        .flex_none()
        .items_center()
        .whitespace_nowrap()
        .cursor_pointer()
        .border_1()
        .border_color(gpui::transparent_black())
        .when(selected, |d| {
            d.bg(colors::bg2())
                .border_color(colors::stroke1())
                .border_b_0()
        })
        .when(!selected, |d| d.hover(|d| d.bg(colors::bg1_hover())))
}

/// The strip the tabs stand in, over the page.
pub(super) fn tab_strip(el: Stateful<Div>) -> Stateful<Div> {
    el.flex().items_end().pl_0p5()
}

/// The page under a tab strip: `bg2` with a `stroke1` border.
pub(super) fn tab_page(el: Div) -> Div {
    // The strip's selected tab covers the page's top line under it.
    el.mt(px(-tokens::STROKE_THIN))
        .bg(colors::bg2())
        .border_1()
        .border_color(colors::stroke1())
}

/// The box of a list: `bg1` with a `stroke_control` border, its rows
/// one under another.
pub(super) fn list_box(el: Stateful<Div>) -> Stateful<Div> {
    el.flex()
        .flex_col()
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke_control())
        .radius_medium()
}

/// A row of a list or of a combo box's dropdown: the selected one is
/// `bg1_selected`, the one under the pointer `bg1_hover`.
pub(super) fn list_row(el: Stateful<Div>, selected: bool, focused: bool) -> Stateful<Div> {
    focus_ring(el, focused)
        .h(px(LIST_ROW_H))
        .px_1()
        .flex()
        .flex_none()
        .items_center()
        .whitespace_nowrap()
        .when(selected, |d| d.bg(colors::bg1_selected()))
        .when(!selected, |d| d.hover(|d| d.bg(colors::bg1_hover())))
}

/// What a row of a list says, ended by an ellipsis where the list is too
/// narrow for it. An element of its own: text put into the row itself is
/// as wide as it needs, and is cut at the list's edge.
pub(super) fn row_text(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .debug_selector(|| "row-text".to_owned())
        .child(text.into())
}

/// A colour swatch: a square of `color` (a document's colour, or the
/// cross-hatch of no colour when `None`), ringed when it is the `chosen`
/// colour or has the keyboard.
pub(super) fn swatch(
    el: Stateful<Div>,
    color: Option<Rgba>,
    chosen: bool,
    focused: bool,
) -> Stateful<Div> {
    let el = el
        .size(px(SWATCH))
        .flex_none()
        .border_1()
        .border_color(colors::stroke1())
        .cursor_pointer()
        .hover(|d| d.border_color(colors::stroke_accessible()));
    let el = match color {
        Some(color) => el.bg(color),
        None => el.bg(colors::bg1()),
    };
    if focused {
        el.border_color(colors::stroke_focus()).shadow(vec![
            ring(colors::stroke_focus(), tokens::STROKE_THIN),
            ring(colors::bg1(), tokens::STROKE_THICK),
        ])
    } else if chosen {
        el.border_color(colors::stroke_accessible()).shadow(vec![
            ring(colors::stroke_accessible(), tokens::STROKE_THIN),
            ring(colors::bg1(), tokens::STROKE_THICK),
        ])
    } else {
        el
    }
}

/// A cell of a gallery (a style preview): outlined when it is the
/// `selected` one or has the keyboard.
pub(super) fn gallery_cell(el: Stateful<Div>, selected: bool, focused: bool) -> Stateful<Div> {
    focus_ring(el, focused)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .radius_medium()
        .border_1()
        .border_color(if selected {
            colors::stroke_accessible().into()
        } else {
            gpui::transparent_black()
        })
        .when(selected, |d| d.bg(colors::bg1_selected()))
        .cursor_pointer()
        .hover(|d| d.bg(colors::bg1_hover()))
}

/// A tooltip: `bg1` with a `stroke1` border, radius 4 and `shadow8`.
struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt_1()
            .px_2()
            .py_1()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .elevation(tokens::SHADOW8)
            .font_family(tokens::interface_font(cx))
            .type_body()
            .text_color(colors::fg1())
            .child(self.0.clone())
    }
}

/// `el` with a tooltip saying `text` when the pointer rests on it.
pub(super) fn tooltip<E: StatefulInteractiveElement>(el: E, text: impl Into<SharedString>) -> E {
    let text: SharedString = text.into();
    el.tooltip(move |_, cx| AnyView::from(cx.new(|_| Tooltip(text.clone()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ampersand_marks_the_access_key_of_a_label() {
        assert_eq!(
            access_label("&Horizontal:"),
            ("Horizontal:".into(), Some(0))
        );
        assert_eq!(access_label("Wrap &text"), ("Wrap text".into(), Some(5)));
        assert_eq!(access_label("OK"), ("OK".into(), None));
        // An ampersand that marks nothing is itself, and only the first
        // marks a key.
        assert_eq!(
            access_label("Merge & Center"),
            ("Merge & Center".into(), None)
        );
        assert_eq!(access_label("&A&B"), ("A&B".into(), Some(0)));
        let (text, key) = access_label("Stri&kethrough");
        assert_eq!(access_key(&text, key), Some('k'));
        assert_eq!(access_key("OK", None), None);
        let (text, key) = access_label("&\u{c9}t\u{e9}");
        assert_eq!(access_key(&text, key), Some('\u{e9}'));
    }

    #[test]
    fn every_glyph_is_drawn_inside_its_square() {
        for glyph in [
            Glyph::Check,
            Glyph::ChevronDown,
            Glyph::ChevronUp,
            Glyph::ChevronRight,
            Glyph::ChevronLeft,
            Glyph::Close,
        ] {
            let strokes = glyph.strokes();
            assert!(!strokes.is_empty());
            for stroke in strokes {
                assert!(stroke.len() >= 2, "{glyph:?} has a line to draw");
                for (x, y) in *stroke {
                    assert!((0. ..=1.).contains(x) && (0. ..=1.).contains(y));
                }
            }
        }
    }
}
