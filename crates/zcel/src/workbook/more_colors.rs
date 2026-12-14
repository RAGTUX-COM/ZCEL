//! The Colors dialog, which More Colors opens over a dialog or from the
//! ribbon: Excel's Standard page with its honeycomb of colours, and its
//! Custom page with the spectrum, the luminosity strip, the colour by its
//! red, green and blue or its hue, saturation and luminosity, and the
//! hex. OK hands the colour to whoever opened it
//! ([`Workbook::open_more_colors`]).

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Bounds, Canvas, Context, Div, ElementId, FocusHandle, MouseButton, MouseDownEvent,
    MouseMoveEvent, PathBuilder, Pixels, SharedString, Stateful, Window, canvas, div, point,
    prelude::*, px,
};
use zcel_core::{Color, TextBuffer};

use super::a11y_shell::{Access, Press};
use super::dialog_keys::Kind;
use super::text_input::{Surface, TextTarget};
use super::{Cancel, LINE_H, Workbook, colors, controls, dialog, widgets};
use crate::workbook::tokens;

/// The colours of the Standard page by its rows, as Excel's dialog shows
/// them: the honeycomb, then white with the upper greys and the lower
/// greys with black.
#[rustfmt::skip]
const STANDARD: [u32; 144] = [
    0x003366, 0x336699, 0x3366CC, 0x003399, 0x000099, 0x0000CC, 0x000066,
    0x006666, 0x006699, 0x0099CC, 0x0066CC, 0x0033CC, 0x0000FF, 0x3333FF, 0x333399,
    0x008080, 0x009999, 0x33CCCC, 0x00CCFF, 0x0099FF, 0x0066FF, 0x3366FF, 0x3333CC, 0x666699,
    0x339966, 0x00CC99, 0x00FFCC, 0x00FFFF, 0x33CCFF, 0x3399FF, 0x6699FF, 0x6666FF, 0x6600FF, 0x6600CC,
    0x339933, 0x00CC66, 0x00FF99, 0x66FFCC, 0x66FFFF, 0x66CCFF, 0x99CCFF, 0x9999FF, 0x9966FF, 0x9933FF, 0x9900FF,
    0x006600, 0x00CC00, 0x00FF00, 0x66FF99, 0x99FFCC, 0xCCFFFF, 0xCCECFF, 0xCCCCFF, 0xCC99FF, 0xCC66FF, 0xCC00FF, 0x9900CC,
    0x003300, 0x008000, 0x33CC33, 0x66FF66, 0x99FF99, 0xCCFFCC, 0xFFFFFF, 0xFFCCFF, 0xFF99FF, 0xFF66FF, 0xFF00FF, 0xCC00CC, 0x660066,
    0x336600, 0x009900, 0x66FF33, 0x99FF66, 0xCCFF99, 0xFFFFCC, 0xFFCCCC, 0xFF99CC, 0xFF66CC, 0xFF33CC, 0xCC0099, 0x800080,
    0x333300, 0x669900, 0x99FF33, 0xCCFF66, 0xFFFF99, 0xFFCC99, 0xFF9999, 0xFF6699, 0xFF3399, 0xCC3399, 0x990099,
    0x666633, 0x99CC00, 0xCCFF33, 0xFFFF66, 0xFFCC66, 0xFF9966, 0xFF7C80, 0xFF0066, 0xD60093, 0x993366,
    0x808000, 0xCCCC00, 0xFFFF00, 0xFFCC00, 0xFF9933, 0xFF6600, 0xFF5050, 0xCC0066, 0x660033,
    0x996633, 0xCC9900, 0xFF9900, 0xCC6600, 0xFF3300, 0xFF0000, 0xCC0000, 0x990033,
    0x663300, 0x996600, 0xCC3300, 0x993300, 0x990000, 0x800000, 0xA50021,
    0xFFFFFF, 0xF8F8F8, 0xDDDDDD, 0xB2B2B2, 0x808080, 0x5F5F5F, 0x333333, 0x1C1C1C, 0x080808,
    0xEAEAEA, 0xC0C0C0, 0x969696, 0x777777, 0x4D4D4D, 0x292929, 0x111111, 0x000000,
];
/// How many colours each row has.
const ROWS: [usize; 15] = [7, 8, 9, 10, 11, 12, 13, 12, 11, 10, 9, 8, 7, 9, 8];

/// A cell of the honeycomb, across and down, and the space over the greys.
const CELL_W: f32 = 12.;
const CELL_H: f32 = 10.;
const GREYS_GAP: f32 = 12.;
const COMB_W: f32 = 13. * CELL_W;
const COMB_H: f32 = 15. * CELL_H + GREYS_GAP + 4.;

const DIALOG_W: f32 = 298.;
const PAGE_W: f32 = 184.;
const PAGE_H: f32 = 264.;
const SPECTRUM_W: f32 = 140.;
const SPECTRUM_H: f32 = 80.;
const STRIP_W: f32 = 14.;
const LABEL_W: f32 = 80.;
const PART_W: f32 = 49.;
const HEX_W: f32 = 66.;
const MODEL_W: f32 = 84.;
const SWATCH_W: f32 = 59.;

/// What choosing a colour runs.
type Done = Rc<dyn Fn(&mut Workbook, Color, &mut Window, &mut Context<Workbook>)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Standard,
    Custom,
}

/// How the Custom page names a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Model {
    Rgb,
    Hsl,
}

/// A text field of the Custom page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    /// Red, green or blue; or hue, saturation or luminosity.
    Part(usize),
    Hex,
}

/// The dialog, open.
struct ColorsDialog {
    /// The colour there was, shown as Current.
    current: Option<Color>,
    new: u32,
    /// Hue, saturation and luminosity, 0 to 255 as Excel has them: what
    /// `new` is in them, or what it was made of.
    hsl: [u8; 3],
    page: Page,
    model: Model,
    parts: [TextBuffer; 3],
    hex: TextBuffer,
    field: Option<Field>,
    done: Done,
    /// What had the keyboard, and which control of it, to give it back.
    back: Option<FocusHandle>,
    held: Option<(ElementId, bool)>,
}

impl ColorsDialog {
    fn of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Part(i) => &self.parts[i],
            Field::Hex => &self.hex,
        }
    }

    /// What the three boxes hold.
    fn values(&self) -> [u8; 3] {
        match self.model {
            Model::Rgb => bytes(self.new),
            Model::Hsl => self.hsl,
        }
    }

    /// Writes the colour in the boxes, but in the one being typed in.
    fn refill(&mut self, typed: Option<Field>) {
        let values = self.values();
        for (i, value) in values.into_iter().enumerate() {
            if typed != Some(Field::Part(i)) {
                self.parts[i] = TextBuffer::new(value.to_string());
            }
        }
        if typed != Some(Field::Hex) {
            self.hex = TextBuffer::new(format!("#{:06X}", self.new));
        }
    }

    /// The colour is now `rgb`, whatever said so.
    fn set(&mut self, rgb: u32) {
        self.new = rgb;
        self.hsl = to_hsl(rgb);
        self.refill(None);
    }

    /// The colour is now these hue, saturation and luminosity.
    fn set_hsl(&mut self, hsl: [u8; 3]) {
        self.hsl = hsl;
        self.new = from_hsl(hsl);
        self.refill(None);
    }

    fn set_part(&mut self, part: usize, value: u8, typed: Option<Field>) {
        match self.model {
            Model::Rgb => {
                let mut b = bytes(self.new);
                b[part] = value;
                self.new = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
                self.hsl = to_hsl(self.new);
            }
            Model::Hsl => {
                self.hsl[part] = value;
                self.new = from_hsl(self.hsl);
            }
        }
        self.refill(typed);
    }

    /// Takes what is typed in the current box as the colour, once it
    /// reads as a number or as six hex digits.
    fn sync(&mut self) {
        match self.field {
            Some(Field::Part(i)) => {
                if let Ok(n) = self.parts[i].text().trim().parse::<u32>() {
                    let n = n.min(255) as u8;
                    if n != self.values()[i] {
                        self.set_part(i, n, self.field);
                    }
                }
            }
            Some(Field::Hex) => {
                let text = self.hex.text().trim().trim_start_matches('#');
                if text.len() == 6
                    && let Ok(rgb) = u32::from_str_radix(text, 16)
                    && rgb != self.new
                {
                    self.new = rgb;
                    self.hsl = to_hsl(rgb);
                    self.refill(Some(Field::Hex));
                }
            }
            None => {}
        }
    }

    fn step(&mut self, part: usize, up: bool) {
        self.set_part(part, stepped(self.values()[part], up), None);
    }
}

fn stepped(value: u8, up: bool) -> u8 {
    if up {
        value.saturating_add(1)
    } else {
        value.saturating_sub(1)
    }
}

pub(super) struct MoreColorsUi {
    dialog: Option<ColorsDialog>,
    pub(super) focus: FocusHandle,
}

impl MoreColorsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// The text of the box being typed in.
    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let d = self.dialog.as_ref().filter(|d| d.page == Page::Custom)?;
        Some(d.of(d.field?))
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let d = self.dialog.as_mut().filter(|d| d.page == Page::Custom)?;
        Some(match d.field? {
            Field::Part(i) => &mut d.parts[i],
            Field::Hex => &mut d.hex,
        })
    }
}

fn bytes(rgb: u32) -> [u8; 3] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}

/// The hue, saturation and luminosity of a colour as Excel's dialog says
/// them, each 0 to 255; a grey's hue is 170.
fn to_hsl(rgb: u32) -> [u8; 3] {
    let [r, g, b] = bytes(rgb).map(|v| f64::from(v) / 255.);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2., max - min);
    // A half rounds up though its arithmetic fall a hair short of it.
    let byte = |v: f64| (v * 255. + 1e-6).round() as u8;
    if d == 0. {
        return [170, 0, byte(l)];
    }
    let s = d / (1. - (2. * l - 1.).abs());
    let sixths = if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    [byte(sixths / 6.), byte(s.min(1.)), byte(l)]
}

/// The colour of a hue, saturation and luminosity, each 0 to 255.
fn from_hsl(hsl: [u8; 3]) -> u32 {
    let [h, s, l] = hsl.map(|v| f64::from(v) / 255.);
    let chroma = (1. - (2. * l - 1.).abs()) * s;
    let channel = |shift: f64| {
        let at = (h * 6. + shift).rem_euclid(6.);
        let ramp = ((at - 3.).abs() - 1.).clamp(0., 1.);
        ((l + chroma * (ramp - 0.5)) * 255.).round() as u32
    };
    // Red is full at 0, green at a third of the way round, blue at two.
    (channel(0.) << 16) | (channel(4.) << 8) | channel(2.)
}

/// Where the middle of the honeycomb's colour `at` is.
fn place(at: usize) -> (f32, f32) {
    let (mut row, mut col) = (0, at);
    while col >= ROWS[row] {
        col -= ROWS[row];
        row += 1;
    }
    let left = (COMB_W - ROWS[row] as f32 * CELL_W) / 2.;
    let greys = if row >= 13 { GREYS_GAP } else { 0. };
    (
        left + (col as f32 + 0.5) * CELL_W,
        (row as f32 + 0.5) * CELL_H + greys + 2.,
    )
}

/// A hexagon standing on a corner round `at`, `grow` larger than a cell
/// on each side.
fn hexagon(
    mut path: PathBuilder,
    at: gpui::Point<Pixels>,
    grow: f32,
) -> Option<gpui::Path<Pixels>> {
    let (w, h) = (CELL_W / 2. + grow, CELL_H * 2. / 3. + grow);
    let corners = [
        (0., -h),
        (w, -h / 2.),
        (w, h / 2.),
        (0., h),
        (-w, h / 2.),
        (-w, -h / 2.),
    ]
    .map(|(x, y)| at + point(px(x), px(y)));
    path.move_to(corners[0]);
    for c in &corners[1..] {
        path.line_to(*c);
    }
    path.close();
    path.build().ok()
}

/// The honeycomb, drawn whole, the `chosen` colour ringed.
fn comb_picture(chosen: Option<usize>) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let middle = |i: usize| {
                let (x, y) = place(i);
                bounds.origin + point(px(x), px(y))
            };
            for (i, rgb) in STANDARD.iter().enumerate() {
                if let Some(path) = hexagon(PathBuilder::fill(), middle(i), 0.) {
                    window.paint_path(path, gpui::rgb(*rgb));
                }
            }
            let Some(i) = chosen else {
                return;
            };
            for (grow, width, color) in [(1., 2., colors::bg1()), (2., 1.5, colors::fg1())] {
                if let Some(path) = hexagon(PathBuilder::stroke(px(width)), middle(i), grow) {
                    window.paint_path(path, color);
                }
            }
        },
    )
}

/// Paints `bounds` from `top` down to `bottom`.
fn shade(window: &mut Window, bounds: Bounds<Pixels>, top: u32, bottom: u32) {
    let background = gpui::linear_gradient(
        180.,
        gpui::linear_color_stop(gpui::rgb(top), 0.),
        gpui::linear_color_stop(gpui::rgb(bottom), 1.),
    );
    window.paint_quad(gpui::fill(bounds, background));
}

/// The spectrum: the hues across, from full saturation at the top to
/// grey at the bottom, with a cross at the colour's.
fn spectrum_picture(hsl: [u8; 3]) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            const COLUMNS: u32 = 70;
            let wide = bounds.size.width / COLUMNS as f32;
            for i in 0..COLUMNS {
                let hue = (i * 255 / (COLUMNS - 1)) as u8;
                let at = bounds.origin + point(wide * i as f32, px(0.));
                let size = gpui::size(wide, bounds.size.height);
                let full = from_hsl([hue, 255, 128]);
                shade(window, Bounds::new(at, size), full, 0x808080);
            }
            let x = bounds.left() + bounds.size.width * (f32::from(hsl[0]) / 255.);
            let y = bounds.bottom() - bounds.size.height * (f32::from(hsl[1]) / 255.);
            for (dx, dy, w, h) in [
                (-6., -1., 4., 2.),
                (2., -1., 4., 2.),
                (-1., -6., 2., 4.),
                (-1., 2., 2., 4.),
            ] {
                let at = point(x + px(dx), y + px(dy));
                let arm = Bounds::new(at, gpui::size(px(w), px(h))).intersect(&bounds);
                let white = gpui::rgb(from_hsl([0, 0, 255]));
                window.paint_quad(gpui::fill(arm, white));
            }
        },
    )
}

/// The luminosity strip: from white through the hue to black, with an
/// arrow at the colour's.
fn strip_picture(hsl: [u8; 3]) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let full = from_hsl([hsl[0], hsl[1], 128]);
            let half = gpui::size(px(STRIP_W - 6.), bounds.size.height / 2.);
            shade(window, Bounds::new(bounds.origin, half), 0xFFFFFF, full);
            let lower = bounds.origin + point(px(0.), half.height);
            shade(window, Bounds::new(lower, half), full, 0x000000);
            let y = bounds.bottom() - bounds.size.height * (f32::from(hsl[2]) / 255.);
            let tip = point(bounds.left() + px(STRIP_W - 5.), y);
            let mut path = PathBuilder::fill();
            path.move_to(tip);
            path.line_to(tip + point(px(5.), px(-4.)));
            path.line_to(tip + point(px(5.), px(4.)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, colors::fg1());
            }
        },
    )
}

/// How far across and down a picture a press of the mouse is, 0 to 1.
fn along(bounds: Bounds<Pixels>, at: gpui::Point<Pixels>) -> (f32, f32) {
    let x = f32::from(at.x - bounds.left()) / f32::from(bounds.size.width).max(1.);
    let y = f32::from(at.y - bounds.top()) / f32::from(bounds.size.height).max(1.);
    (x.clamp(0., 1.), y.clamp(0., 1.))
}

impl Workbook {
    /// Opens the Colors dialog on `current`, over what is open; OK runs
    /// `done` with the colour chosen. It gives the keyboard back to what
    /// had it, as Cancel does.
    pub(super) fn open_more_colors(
        &mut self,
        current: Option<Color>,
        done: impl Fn(&mut Workbook, Color, &mut Window, &mut Context<Workbook>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rgb = current.map_or(0, Color::to_rgb);
        let page = if STANDARD.contains(&rgb) {
            Page::Standard
        } else {
            Page::Custom
        };
        let mut d = ColorsDialog {
            current,
            new: rgb,
            hsl: to_hsl(rgb),
            page,
            model: Model::Rgb,
            parts: Default::default(),
            hex: TextBuffer::default(),
            field: None,
            done: Rc::new(done),
            back: window.focused(cx),
            held: self.dialog_keys.held(),
        };
        d.refill(None);
        self.more_colors.dialog = Some(d);
        self.dialog_keys.enter_field();
        window.focus(&self.more_colors.focus, cx);
        cx.notify();
    }

    /// Closes the dialog and gives the keyboard back; the dialog closed.
    fn close_more_colors(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<ColorsDialog> {
        let mut d = self.more_colors.dialog.take()?;
        self.dialog_keys.hold(d.held.take());
        let back = d.back.take().unwrap_or_else(|| self.focus.clone());
        window.focus(&back, cx);
        cx.notify();
        Some(d)
    }

    fn apply_more_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.more_colors.dialog {
            d.sync();
        }
        if let Some(d) = self.close_more_colors(window, cx) {
            (d.done)(self, Color::rgb(d.new), window, cx);
        }
    }

    fn edit_colors(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ColorsDialog)) {
        if let Some(d) = &mut self.more_colors.dialog {
            f(d);
            cx.notify();
        }
    }

    fn colors_standard(&self, d: &ColorsDialog, cx: &mut Context<Self>) -> Div {
        let chosen = STANDARD.iter().position(|c| *c == d.new);
        let label = dialog::label("&Colors:");
        let cells: Vec<Stateful<Div>> = STANDARD
            .iter()
            .enumerate()
            .map(|(i, rgb)| comb_cell(i, *rgb, chosen == Some(i), cx))
            .collect();
        let comb = Access::new(Role::ListBox, "Colors")
            .apply(div().id("honeycomb"))
            .relative()
            .w(px(COMB_W))
            .h(px(COMB_H))
            .child(comb_picture(chosen).absolute().size_full())
            .children(cells);
        stack().gap_1().child(label).child(comb)
    }

    /// The spectrum with the luminosity strip beside it.
    fn colors_pictures(d: &ColorsDialog, cx: &mut Context<Self>) -> Div {
        let byte = |v: f32| (v * 255.).round() as u8;
        let spectrum = slider("Colors", d.hsl[0], cx, |d, up| {
            let [h, s, l] = d.hsl;
            d.set_hsl([stepped(h, up), s, l]);
        })
        .child(
            picture("spectrum", spectrum_picture(d.hsl), cx, move |d, x, y| {
                d.set_hsl([byte(x), byte(1. - y), d.hsl[2]]);
            })
            .w(px(SPECTRUM_W))
            .h(px(SPECTRUM_H)),
        );
        let strip = slider("Luminosity", d.hsl[2], cx, |d, up| {
            let [h, s, l] = d.hsl;
            d.set_hsl([h, s, stepped(l, up)]);
        })
        .child(
            picture("luminosity", strip_picture(d.hsl), cx, move |d, _, y| {
                d.set_hsl([d.hsl[0], d.hsl[1], byte(1. - y)]);
            })
            .w(px(STRIP_W))
            .h(px(SPECTRUM_H)),
        );
        div().flex().gap_1p5().child(spectrum).child(strip)
    }

    fn colors_custom(&self, d: &ColorsDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("&Colors:");
        stack()
            .gap_1()
            .child(label)
            .child(Self::colors_pictures(d, cx))
            .child(Self::colors_model(d, cx))
            .children(self.colors_parts(d, window, cx))
    }

    fn colors_model(d: &ColorsDialog, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("Color mo&del:");
        let combo = widgets::combo(
            "Color model",
            &["RGB".into(), "HSL".into()],
            Some(usize::from(d.model == Model::Hsl)),
            &[],
            MODEL_W,
            cx,
            |this, i, _, cx| {
                this.edit_colors(cx, |d| {
                    d.model = if i == 0 { Model::Rgb } else { Model::Hsl };
                    d.field = None;
                    d.refill(None);
                })
            },
        );
        line(label, combo)
    }

    /// The boxes of the colour's parts and of its hex, under their labels.
    fn colors_parts(&self, d: &ColorsDialog, window: &Window, cx: &mut Context<Self>) -> Vec<Div> {
        let names = match d.model {
            Model::Rgb => ["&Red:", "&Green:", "&Blue:"],
            Model::Hsl => ["H&ue:", "&Sat:", "&Lum:"],
        };
        let mut rows = Vec::new();
        for (i, name) in names.into_iter().enumerate() {
            let label = dialog::label(name);
            let field = Field::Part(i);
            let (text, active) = self.colors_text(d, field, window, cx);
            let spin = widgets::spin(
                &name.replace('&', ""),
                d.of(field).text(),
                text,
                active,
                PART_W,
                cx,
                move |this, _, cx| this.edit_colors(cx, |d| d.field = Some(field)),
                move |this, up, _, cx| this.edit_colors(cx, |d| d.step(i, up)),
            );
            rows.push(line(label, spin));
        }
        let label = dialog::label("&Hex:");
        let (text, active) = self.colors_text(d, Field::Hex, window, cx);
        let hex = dialog::field(
            text,
            "Hex",
            d.hex.text(),
            false,
            active,
            cx,
            |this, _, cx| this.edit_colors(cx, |d| d.field = Some(Field::Hex)),
        );
        let hex = controls::text_field(hex, active, false).w(px(HEX_W));
        rows.push(line(label, hex));
        rows
    }

    /// The text of a box, with the caret while it is the current one, and
    /// whether it is. A press enters it.
    fn colors_text(
        &self,
        d: &ColorsDialog,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Div, bool) {
        let active = d.field == Some(field) && self.more_colors.focus.is_focused(window);
        let content = if active {
            self.text_view(Surface::Field(TextTarget::MoreColors), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(d.of(field).text().to_owned()))
        };
        let text = div().w_full().child(content).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.more_colors.focus, cx);
                if active {
                    let surface = Surface::Field(TextTarget::MoreColors);
                    this.text_mouse_down(surface, event, window, cx);
                } else {
                    this.edit_colors(cx, |d| d.field = Some(field));
                }
            }),
        );
        (text, active)
    }

    /// The tabs and the page under them.
    fn colors_pages(&self, d: &ColorsDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let tabs = [("Standard", Page::Standard), ("Custom", Page::Custom)].map(|(name, page)| {
            widgets::tab(name, d.page == page, cx, move |this, _, cx| {
                this.edit_colors(cx, |d| {
                    d.sync();
                    d.page = page;
                    d.field = None;
                    d.refill(None);
                });
            })
        });
        let strip = widgets::tabs("Colors pages", tabs);
        let body = match d.page {
            Page::Standard => self.colors_standard(d, cx),
            Page::Custom => self.colors_custom(d, window, cx),
        };
        div()
            .w(px(PAGE_W))
            .flex_none()
            .child(strip)
            .child(widgets::page().h(px(PAGE_H)).p_2().child(body))
    }

    /// The buttons, and the new colour over the current one.
    fn colors_side(d: &ColorsDialog, cx: &mut Context<Self>) -> Div {
        let buttons = stack().gap_1p5().children(
            [
                dialog::default_button("OK", cx, Self::apply_more_colors),
                dialog::button("Cancel", cx, |this, window, cx| {
                    this.close_more_colors(window, cx);
                }),
            ]
            .map(|b| b.w(px(controls::BUTTON_W))),
        );
        let half = |rgb: u32| div().flex_1().bg(gpui::rgb(rgb));
        let current = d.current.map_or(d.new, Color::to_rgb);
        let swatch = stack()
            .items_center()
            .child("New")
            .child(
                div()
                    .size(px(SWATCH_W))
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(colors::stroke_control())
                    .child(half(d.new))
                    .child(half(current)),
            )
            .child("Current");
        stack().justify_between().child(buttons).child(swatch)
    }

    pub(super) fn render_more_colors(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        self.more_colors.dialog.as_mut()?.sync();
        let d = self.more_colors.dialog.as_ref()?;
        let body = div()
            .mt_1()
            .flex()
            .gap_2p5()
            .child(self.colors_pages(d, window, cx))
            .child(Self::colors_side(d, cx));
        let panel = dialog::panel("Colors", DIALOG_W, self.bar_height() + 64., window, cx)
            .key_context("Colors")
            .track_focus(&self.more_colors.focus)
            .child(body)
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_more_colors(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::MoreColors, cx)),
        )
    }
}

/// A colour of the honeycomb to the keyboard, the mouse and a screen
/// reader; `comb_picture` draws it.
fn comb_cell(at: usize, rgb: u32, chosen: bool, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let press: Press = Rc::new(move |this, _, cx| this.edit_colors(cx, |d| d.set(rgb)));
    let id = ElementId::from(("comb", at));
    let kind = Kind::Comb {
        chosen,
        rows: &ROWS,
    };
    let (focused, key) = dialog::stop(&id, kind, false, press.clone());
    let (x, y) = place(at);
    let el = Access::new(Role::ListBoxOption, format!("#{rgb:06X}"))
        .selected(chosen)
        .current(focused)
        .apply(div().id(id));
    dialog::pressed(el, &key, cx, press)
        .absolute()
        .left(px(x - CELL_W / 2.))
        .top(px(y - CELL_H / 2.))
        .w(px(CELL_W))
        .h(px(CELL_H))
        .cursor_pointer()
}

/// A picture whose place under the pointer is a value: a press or a drag
/// on it runs `set` with how far across and down it is.
fn picture(
    id: &'static str,
    picture: Canvas<()>,
    cx: &mut Context<Workbook>,
    set: impl Fn(&mut ColorsDialog, f32, f32) + 'static,
) -> Stateful<Div> {
    let set = Rc::new(set);
    let drag = set.clone();
    let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let (measured, dragged) = (place.clone(), place.clone());
    let measure = canvas(move |at, _, _| measured.set(at), |_, (), _, _| {});
    div()
        .id(id)
        .relative()
        .child(picture.absolute().size_full())
        .child(measure.absolute().size_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let (x, y) = along(place.get(), event.position);
                this.edit_colors(cx, |d| {
                    d.field = None;
                    set(d, x, y);
                });
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                let (x, y) = along(dragged.get(), event.position);
                this.edit_colors(cx, |d| drag(d, x, y));
            }
        }))
}

/// A frame the arrows step a value in: a slider to the keyboard and to a
/// screen reader.
fn slider(
    name: &'static str,
    value: u8,
    cx: &mut Context<Workbook>,
    step: impl Fn(&mut ColorsDialog, bool) + 'static,
) -> Stateful<Div> {
    let id = ElementId::from(name);
    let adjust: dialog::Adjust = Rc::new(move |this, up, _, cx| {
        this.edit_colors(cx, |d| step(d, up));
    });
    let extra = dialog::Extra {
        access: None,
        adjust: Some(adjust),
    };
    let (focused, key) = dialog::stop_with(&id, Kind::Slider, false, Rc::new(|_, _, _| {}), extra);
    let el = Access::new(Role::Slider, name)
        .value(value.to_string())
        .current(focused)
        .apply(div().id(id));
    dialog::focus_ring(dialog::focusable(el, &key, cx), focused)
}

fn stack() -> Div {
    div().flex().flex_col().gap_0p5()
}

/// A label and its control, the controls under one another.
fn line(label: Div, control: impl IntoElement) -> Div {
    div()
        .h(px(tokens::CONTROL_H))
        .flex()
        .items_center()
        .child(label.w(px(LABEL_W)))
        .child(control)
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// The values Excel's dialog shows on its HSL model for each colour.
    #[test]
    fn hue_saturation_and_luminosity_are_excels() {
        for (rgb, hsl) in [
            (0x996633, [21, 128, 102]),
            (0xFF7C80, [254, 255, 190]),
            (0x1F75FE, [154, 253, 143]),
            (0x0A3200, [77, 255, 25]),
            (0xF0E68C, [38, 196, 190]),
            (0x808080, [170, 0, 128]),
        ] {
            assert_eq!(to_hsl(rgb), hsl, "{rgb:06X}");
            // And back, to within what 256 steps of each can say.
            let back = bytes(from_hsl(hsl));
            for (a, b) in back.into_iter().zip(bytes(rgb)) {
                assert!(a.abs_diff(b) <= 3, "{rgb:06X} came back {back:?}");
            }
        }
        assert_eq!(from_hsl([0, 255, 128]) >> 16, 255);
    }

    #[test]
    fn the_honeycomb_has_a_place_for_every_colour() {
        assert_eq!(ROWS.iter().sum::<usize>(), STANDARD.len());
        assert_eq!(place(0).1, place(6).1);
        assert!(place(7).0 < place(0).0);
        let (x, y) = place(STANDARD.len() - 1);
        assert!(x < COMB_W && y < COMB_H);
    }

    fn open(
        cx: &mut TestAppContext,
        current: Option<u32>,
    ) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            window.focus(&wb.focus, cx);
            wb.open_more_colors(
                current.map(Color::rgb),
                |wb, color, _, cx| wb.update(cx, |s| s.set_fill(Some(color))),
                window,
                cx,
            );
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn new(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> u32 {
        wb.read_with(vcx, |wb, _| wb.more_colors.dialog.as_ref().unwrap().new)
    }

    fn fill(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<u32> {
        wb.read_with(vcx, |wb, _| {
            let at = wb.state.active();
            wb.state.style_at(at).fill.map(Color::to_rgb)
        })
    }

    #[gpui::test]
    fn the_arrows_cross_the_honeycomb_and_ok_gives_the_colour(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, Some(0xFF0000));
        // A colour of the honeycomb opens its page, as in Excel.
        let standard = seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::Tab && a.label == "Standard");
        assert_eq!(standard.unwrap().selected, Some(true));
        vcx.simulate_keystrokes("alt-c right");
        assert_eq!(new(&wb, vcx), 0xCC0000);
        vcx.simulate_keystrokes("up");
        assert_eq!(new(&wb, vcx), 0xCC0066);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(fill(&wb, vcx), Some(0xCC0066));
        assert!(!wb.read_with(vcx, |wb, _| wb.more_colors.is_open()));
        // The grid has the keyboard again.
        vcx.simulate_keystrokes("down");
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.active().row), 1);
    }

    #[gpui::test]
    fn a_colour_is_typed_by_its_parts_or_its_hex(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, Some(0x1F75FE));
        let value = |name: &str| {
            seen::last_frame()
                .into_iter()
                .find(|a| a.label == name && a.value.is_some())
                .and_then(|a| a.value)
                .map(|v| v.to_string())
        };
        assert_eq!(value("Red").as_deref(), Some("31"));
        assert_eq!(value("Hex").as_deref(), Some("#1F75FE"));
        vcx.simulate_keystrokes("alt-g");
        vcx.simulate_input("16");
        vcx.run_until_parked();
        assert_eq!(new(&wb, vcx), 0x1F10FE);
        vcx.simulate_keystrokes("down");
        assert_eq!(new(&wb, vcx), 0x1F0FFE);
        vcx.simulate_keystrokes("alt-h");
        vcx.simulate_input("F0E68C");
        vcx.run_until_parked();
        assert_eq!(new(&wb, vcx), 0xF0E68C);
        assert_eq!(value("Blue").as_deref(), Some("140"));
        // The other model names the same colour.
        vcx.simulate_keystrokes("alt-d down");
        assert_eq!(value("Hue").as_deref(), Some("38"));
        vcx.simulate_keystrokes("alt-l");
        vcx.simulate_input("255");
        vcx.run_until_parked();
        assert_eq!(new(&wb, vcx), 0xFFFFFF);
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.more_colors.is_open()));
        assert_eq!(fill(&wb, vcx), None);
    }
}
