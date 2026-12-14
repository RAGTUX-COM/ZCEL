//! What the bars around the grid share (the title bar, the formula bar,
//! the sheet tabs and the status bar): icons from the embedded set, the
//! width of a piece of interface text, and the button they are built
//! from, which carries its role, name and state, runs the same thing for
//! the mouse and a screen reader, and shows the keyboard's ring while F6
//! has brought the keyboard to it (see `shell_keys.rs`).

use gpui::{
    App, Context, Div, ElementId, FontWeight, Hsla, MouseButton, MouseDownEvent, Stateful, Svg,
    TextRun, Window, div, prelude::*, px, svg,
};

use super::a11y_shell::{Access, Press, on_press};
use super::tokens::{self, TypeStyle};
use super::{Workbook, colors, dialog};
use crate::icons::{self, Set};

/// The icon `name` of `set`, `size` pixels square in `color`, from the
/// file nearest that size. GPUI paints the file as a mask, so the colour
/// is the theme's.
pub(super) fn icon_of(set: Set, name: &str, size: f32, color: impl Into<Hsla>) -> Svg {
    let file = icons::file(set, name, size.round() as u32, false).unwrap_or_default();
    svg()
        .path(file)
        .size(px(size))
        .flex_none()
        .text_color(color.into())
}

/// An icon of Fluent's set (see [`icon_of`]).
pub(super) fn icon(name: &str, size: f32, color: impl Into<Hsla>) -> Svg {
    icon_of(Set::Fluent, name, size, color)
}

/// Width of `text` in the interface font at a step of the type ramp.
pub(super) fn text_width(window: &Window, cx: &App, text: &str, style: TypeStyle) -> f32 {
    let mut font = gpui::font(tokens::interface_font(cx));
    font.weight = FontWeight(style.weight);
    let run = TextRun {
        len: text.len(),
        font,
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line =
        window
            .text_system()
            .shape_line(text.to_owned().into(), px(style.size), &[run], None);
    f32::from(line.width)
}

/// What a bar's button shows under the pointer and held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// A subtle button: nothing at rest, `bg1_hover`, `bg1_pressed`,
    /// rounded as a control.
    Subtle,
    /// A button of the status bar: `status_hover`, square.
    Status,
}

/// A button of one of the bars: what a screen reader is told, its size
/// in pixels, whether it can be pressed, and whether the keyboard's
/// focus ring is on it.
pub(super) struct BarButton {
    pub access: Access,
    pub size: (f32, f32),
    pub enabled: bool,
    pub ring: bool,
    pub look: Look,
}

impl BarButton {
    /// An enabled subtle button without the ring.
    pub(super) fn new(access: Access, size: (f32, f32)) -> Self {
        Self {
            access,
            size,
            enabled: true,
            ring: false,
            look: Look::Subtle,
        }
    }

    pub(super) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(super) fn ring(mut self, ring: bool) -> Self {
        self.ring = ring;
        self
    }

    pub(super) fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
}

impl Workbook {
    /// Draws `button`: `press` is what a click and a screen reader's
    /// press run. A disabled one takes neither and reads as disabled.
    pub(super) fn chrome_button(
        &self,
        id: impl Into<ElementId>,
        button: BarButton,
        press: Press,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let BarButton {
            access,
            size,
            enabled,
            ring,
            look,
        } = button;
        let el = access
            .disabled(!enabled)
            .current(ring)
            .apply(div().id(id.into()));
        let run = press.clone();
        let el = on_press(
            el,
            cx,
            std::rc::Rc::new(move |this, window, cx| {
                if enabled {
                    run(this, window, cx);
                }
            }),
        )
        .w(px(size.0))
        .h(px(size.1))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        // Over a part of the title bar that drags the window, the button
        // is the button.
        .occlude();
        let el = match look {
            Look::Subtle => tokens::TokenStyle::radius_medium(el),
            Look::Status => el,
        };
        let el = dialog::focus_ring(el, ring);
        if !enabled {
            return el;
        }
        let (hover, pressed) = match look {
            Look::Subtle => (colors::bg1_hover(), colors::bg1_pressed()),
            Look::Status => (colors::status_hover(), colors::status_selected()),
        };
        el.cursor_pointer()
            .hover(move |d| d.bg(hover))
            .active(move |d| d.bg(pressed))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }),
            )
    }
}
