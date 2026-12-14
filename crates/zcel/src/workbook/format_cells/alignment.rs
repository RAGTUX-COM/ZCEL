//! The Alignment page of Format Cells.

use std::cell::Cell;

use gpui::{Bounds, Hsla, MouseMoveEvent, PathBuilder, Pixels, canvas, point};

use super::*;

const ALIGN_W: f32 = 143.;
const DIRECTION_W: f32 = 95.;
const ORIENTATION_W: f32 = 134.;
const STACKED_W: f32 = 25.;
const STACKED_H: f32 = 123.;
const DIAL_W: f32 = 82.;
/// The dial's middle, from its top left corner, and how far its dots are
/// from it.
const DIAL_X: f32 = 12.;
const DIAL_R: f32 = 52.;
/// The dots of the dial are this many degrees apart.
const DIAL_STEP: i16 = 15;
const H_ALIGNS: [(&str, HAlign); 8] = [
    ("General", HAlign::General),
    ("Left (Indent)", HAlign::Left),
    ("Center", HAlign::Center),
    ("Right (Indent)", HAlign::Right),
    ("Fill", HAlign::Fill),
    ("Justify", HAlign::Justify),
    ("Center Across Selection", HAlign::CenterAcross),
    ("Distributed (Indent)", HAlign::Distributed),
];
const V_ALIGNS: [(&str, Option<VAlign>); 5] = [
    ("Top", Some(VAlign::Top)),
    ("Center", Some(VAlign::Center)),
    ("Bottom", Some(VAlign::Bottom)),
    ("Justify", None),
    ("Distributed", None),
];
/// The Alignment page's text directions, as Excel names them.
const DIRECTIONS: [(&str, ReadingOrder); 3] = [
    ("Context", ReadingOrder::Context),
    ("Left-to-Right", ReadingOrder::LeftToRight),
    ("Right-to-Left", ReadingOrder::RightToLeft),
];

impl FormatDialog {
    /// Turns the text by `degrees`, as the dial does.
    fn turn(&mut self, degrees: i16) {
        self.style.rotation = match degrees {
            0 => Rotation::None,
            n => Rotation::Degrees(n),
        };
        self.degrees = TextBuffer::new(degrees.to_string());
        self.field = None;
    }
}

impl Workbook {
    pub(super) fn fc_alignment_page(
        &self,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        // Made in the order Tab takes them in, which is Excel's.
        let alignment = self.fc_text_alignment(d, window, cx);
        let control = Self::fc_text_control(d, cx);
        let label = dialog::label("&Text direction:");
        let at = DIRECTIONS
            .iter()
            .position(|(_, o)| *o == d.style.reading_order);
        let names = DIRECTIONS.map(|(name, _)| name);
        let direction = Self::fc_combo(
            "Text direction",
            &names,
            at,
            &[],
            DIRECTION_W,
            cx,
            |d, i| d.style.reading_order = DIRECTIONS[i].1,
        );
        let orientation = self.fc_orientation(d, window, cx);
        let left = stack()
            .flex_1()
            .gap_1p5()
            .child(heading("Text alignment"))
            .child(alignment.ml_2p5())
            .child(heading("Text control"))
            .child(control.ml_2p5())
            .child(heading("Right-to-left"))
            .child(stack().ml_2p5().child(label).child(direction));
        div().flex().gap_2p5().child(left).child(orientation)
    }

    fn fc_text_alignment(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let at = H_ALIGNS.iter().position(|(_, a)| *a == d.style.h_align);
        let names = H_ALIGNS.map(|(name, _)| name);
        let label = dialog::label("&Horizontal:");
        let horizontal = Self::fc_combo("Horizontal", &names, at, &[], ALIGN_W, cx, |d, i| {
            d.style.h_align = H_ALIGNS[i].1;
        });
        let horizontal = stack().child(label).child(horizontal);
        let label = dialog::label("&Indent:");
        let indent = self.fc_spin(Field::Indent, "Indent", d, window, cx);
        let indent = stack().child(label).child(indent);
        let at = V_ALIGNS
            .iter()
            .position(|(_, a)| *a == Some(d.style.v_align));
        let missing: Vec<usize> = (0..V_ALIGNS.len())
            .filter(|i| V_ALIGNS[*i].1.is_none())
            .collect();
        let names = V_ALIGNS.map(|(name, _)| name);
        let label = dialog::label("&Vertical:");
        let vertical = Self::fc_combo("Vertical", &names, at, &missing, ALIGN_W, cx, |d, i| {
            if let Some(a) = V_ALIGNS[i].1 {
                d.style.v_align = a;
            }
        });
        let vertical = stack().child(label).child(vertical);
        stack()
            .gap_1p5()
            .child(div().flex().gap_2p5().child(horizontal).child(indent))
            .child(vertical)
            .child(dialog::disabled_checkbox("Justify distribut&ed", false))
    }

    fn fc_text_control(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let wrap = Self::fc_check("&Wrap text", d.style.wrap, cx, |d| d.style.wrap ^= true);
        let shrink = Self::fc_check("Shrin&k to fit", d.style.shrink, cx, |d| {
            d.style.shrink ^= true
        });
        let merge = match d.purpose {
            Purpose::Selection => {
                Self::fc_check("&Merge cells", d.merged, cx, |d| d.merged ^= true)
            }
            _ => dialog::disabled_checkbox("&Merge cells", false),
        };
        stack().gap_1().child(wrap).child(shrink).child(merge)
    }

    /// The orientation: stacked letters, or text turned by the dial or
    /// by the degrees.
    fn fc_orientation(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("&Degrees");
        let degrees = self.fc_spin(Field::Degrees, "Degrees", d, window, cx);
        let stacked = d.style.rotation == Rotation::Stacked;
        let letters = stack()
            .items_center()
            .gap_0()
            .children(["T", "e", "x", "t"]);
        let vertical = widgets::toggle("Vertical Text", stacked, letters, cx, |this, _, cx| {
            this.edit_format_cells(cx, |d| {
                d.style.rotation = match d.style.rotation {
                    Rotation::Stacked => Rotation::None,
                    _ => Rotation::Stacked,
                };
                d.degrees = TextBuffer::new("0");
            });
        })
        .w(px(STACKED_W))
        .h(px(STACKED_H));
        let ways = div().flex().gap_1().child(vertical).child(dial(d, cx));
        let content = stack()
            .gap_2()
            .child(ways)
            .child(row().child(degrees).child(label));
        framed("Orientation", content)
            .w(px(ORIENTATION_W))
            .flex_none()
    }
}

/// The dial: a half circle of dots, the word and a line to the degrees
/// the text is turned by. It is the mouse's alone, as Excel's; the keys
/// have the box of degrees under it.
fn dial(d: &FormatDialog, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let turned = d.turned();
    let pointer = (d.style.rotation != Rotation::Stacked).then_some(turned);
    let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let (measured, dragged) = (place.clone(), place.clone());
    let picture = canvas(
        move |at, _, _| measured.set(at),
        move |bounds, (), window, _| paint_dial(window, bounds, pointer),
    );
    // Each letter stands on the line, upright: no font here draws turned.
    let letters = ["T", "e", "x", "t"].into_iter().enumerate();
    let letters = letters.filter_map(|(i, letter)| {
        let (x, y) = on_dial(pointer?, 7. + 7. * i as f32);
        let el = div().absolute().w(px(8.)).left(px(x - 4.));
        let half = tokens::TYPE_BODY.line / 2.;
        Some(el.top(px(y - half)).text_center().child(letter))
    });
    let set = |this: &mut Workbook, bounds, at, cx: &mut Context<Workbook>| {
        this.edit_format_cells(cx, |d| d.turn(dial_degrees(bounds, at)));
    };
    div()
        .id("orientation dial")
        .relative()
        .w(px(DIAL_W))
        .h(px(STACKED_H))
        .flex_none()
        .border_1()
        .border_color(colors::stroke1())
        .child(picture.absolute().size_full())
        .children(letters)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                set(this, place.get(), event.position, cx);
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                set(this, dragged.get(), event.position, cx);
            }
        }))
}

/// Where the point `far` from the dial's middle at `degrees` is.
fn on_dial(degrees: i16, far: f32) -> (f32, f32) {
    let angle = f32::from(degrees).to_radians();
    (
        DIAL_X + far * angle.cos(),
        STACKED_H / 2. - 1. - far * angle.sin(),
    )
}

/// The degrees a press at `at` turns the text by: those of the nearest
/// dot.
fn dial_degrees(bounds: Bounds<Pixels>, at: gpui::Point<Pixels>) -> i16 {
    let (x, y) = on_dial(0, 0.);
    let across = f32::from(at.x - bounds.left()) - x;
    let up = y - f32::from(at.y - bounds.top());
    let degrees = up.atan2(across.max(0.)).to_degrees();
    (degrees / f32::from(DIAL_STEP)).round() as i16 * DIAL_STEP
}

fn paint_dial(window: &mut Window, bounds: Bounds<Pixels>, pointer: Option<i16>) {
    let at = |degrees: i16, far: f32| {
        let (x, y) = on_dial(degrees, far);
        bounds.origin + point(px(x), px(y))
    };
    let mut diamond = |degrees: i16, half: f32, color: Hsla| {
        let middle = at(degrees, DIAL_R);
        let mut path = PathBuilder::fill();
        path.move_to(middle - point(px(half), px(0.)));
        for (x, y) in [(0., -half), (half, 0.), (0., half)] {
            path.line_to(middle + point(px(x), px(y)));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    let dot: Hsla = colors::fg1().into();
    for degrees in (-90..=90).step_by(DIAL_STEP as usize) {
        let half = if degrees % 45 == 0 { 3.5 } else { 1.5 };
        diamond(degrees, half, dot);
    }
    let Some(degrees) = pointer else {
        return;
    };
    diamond(degrees, 4., colors::danger_fg().into());
    let mut path = PathBuilder::stroke(px(1.));
    path.move_to(at(degrees, 35.));
    path.line_to(at(degrees, DIAL_R - 5.));
    if let Ok(path) = path.build() {
        window.paint_path(path, dot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_on_the_dial_turns_the_text_to_the_nearest_dot() {
        let bounds = Bounds::new(
            point(px(100.), px(200.)),
            gpui::size(px(DIAL_W), px(STACKED_H)),
        );
        let press = |degrees: i16, far: f32| {
            let (x, y) = on_dial(degrees, far);
            dial_degrees(bounds, bounds.origin + point(px(x), px(y)))
        };
        for degrees in [-90, -45, -15, 0, 30, 75, 90] {
            assert_eq!(press(degrees, DIAL_R), degrees);
            assert_eq!(press(degrees + 5, 30.).abs(), degrees.abs());
        }
        // Left of the middle is straight up or down.
        assert_eq!(dial_degrees(bounds, bounds.origin), 90);
    }
}
