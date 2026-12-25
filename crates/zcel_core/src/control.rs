//! Form controls: the check boxes, option buttons, lists, spin buttons and
//! scroll bars that float over a sheet and put what is chosen in a cell.
//! A control holds what its file says of it; what it shows follows the
//! cell it is linked to (see `book/controls.rs`). It is drawn as marks, as
//! shapes are, in the colours Windows gives such controls.

use crate::print::Font;
use crate::shape::color::Rgba;
use crate::shape::mark::{Affine, Cap, Join, Mark, Paint, Point, Segment};
use crate::shape::{Fill, Scene, Shape};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Button,
    Check,
    /// An option button: of those in one group box, or in none, one is on.
    Option,
    GroupBox,
    Label,
    List,
    /// A combo box.
    Drop,
    Spin,
    Scroll,
}

impl ControlKind {
    /// What Excel calls it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::Check => "Check Box",
            Self::Option => "Option Button",
            Self::GroupBox => "Group Box",
            Self::Label => "Label",
            Self::List => "List Box",
            Self::Drop => "Combo Box",
            Self::Spin => "Spinner",
            Self::Scroll => "Scroll Bar",
        }
    }

    /// Whether its text can be locked by itself, as Excel has it for these.
    pub const fn locks_text(self) -> bool {
        matches!(
            self,
            Self::Button | Self::Check | Self::Option | Self::Label
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Checked {
    #[default]
    Off,
    On,
    Mixed,
}

/// How many items of a list box can be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Picks {
    #[default]
    Single,
    /// Each press puts an item in or takes it out.
    Multi,
    /// As files are chosen: with Ctrl and Shift.
    Extended,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub kind: ControlKind,
    /// The formula of the cell that holds its value.
    pub link: Option<String>,
    /// The formula of the cells a list offers.
    pub range: Option<String>,
    /// What a list with no range offers.
    pub items: Vec<String>,
    pub checked: Checked,
    /// The value of a spin button or scroll bar; the chosen item of a
    /// list, counted from one, or 0.
    pub value: i32,
    /// The items chosen of a list that takes several, from one, in order.
    pub picked: Vec<i32>,
    pub picks: Picks,
    /// How many items are above the first a list shows.
    pub top: i32,
    pub min: i32,
    pub max: i32,
    /// What an arrow changes the value by, and a press beside the box.
    pub step: i32,
    pub page: i32,
    /// How many items a combo box drops down at once.
    pub lines: i32,
    /// Whether a scroll bar lies across.
    pub across: bool,
    /// Excel's "3-D shading".
    pub shaded: bool,
    /// Whether it is printed with the sheet.
    pub prints: bool,
    /// Whether it is kept from being selected, moved and changed while the
    /// sheet is protected. It can be worked either way.
    pub locked: bool,
    /// Whether its text is kept then, for the kinds that
    /// [lock it](ControlKind::locks_text).
    pub text_locked: bool,
    /// Its text, fill and line.
    pub look: Shape,
}

impl Control {
    pub fn new(kind: ControlKind) -> Self {
        Self {
            kind,
            link: None,
            range: None,
            items: Vec::new(),
            checked: Checked::Off,
            value: 0,
            picked: Vec::new(),
            picks: Picks::Single,
            top: 0,
            min: 0,
            max: 100,
            step: 1,
            page: 10,
            lines: 8,
            across: false,
            shaded: false,
            prints: true,
            locked: true,
            text_locked: true,
            look: Shape::default(),
        }
    }

    /// `value` kept between the smallest and the largest.
    pub fn clamped(&self, value: i32) -> i32 {
        value.min(self.max).max(self.min)
    }

    /// Whether `item`, counted from one, is chosen.
    pub fn is_picked(&self, item: i32) -> bool {
        match self.picks {
            Picks::Single => self.value == item,
            _ => self.picked.contains(&item),
        }
    }

    /// The same control with the formulas of its cells put through
    /// `rewrite`, or `None` when none of them changes.
    pub fn with_links(&self, rewrite: &dyn Fn(&str) -> String) -> Option<Self> {
        let new = |f: &Option<String>| f.as_deref().map(rewrite);
        let (link, range) = (new(&self.link), new(&self.range));
        (link != self.link || range != self.range).then(|| Self {
            link,
            range,
            ..self.clone()
        })
    }

    /// Whether the two differ at most in what is chosen in them.
    pub fn same_but_state(&self, other: &Self) -> bool {
        *self
            == Self {
                checked: self.checked,
                value: self.value,
                picked: self.picked.clone(),
                top: self.top,
                ..other.clone()
            }
    }
}

/// The part of a control a press lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlPart {
    /// All of one that does one thing.
    Whole,
    /// The arrows of a spin button or a bar: up or left, down or right.
    Less,
    More,
    /// The bar beside its box.
    PageLess,
    PageMore,
    Thumb,
    /// An item of a list, counted from one.
    Item(i32),
}

const BLACK: Rgba = Rgba::BLACK;
const WHITE: Rgba = Rgba::WHITE;
const FACE: Rgba = Rgba::solid(0xf0_f0f0);
const SHADOW: Rgba = Rgba::solid(0xa0_a0a0);
const DARK: Rgba = Rgba::solid(0x69_6969);
const THUMB: Rgba = Rgba::solid(0x86_8686);
const CHOSEN: Rgba = Rgba::solid(0x00_78d7);

/// The font of what lists show, in pixels: 8 points.
const LIST_FONT: f64 = 32. / 3.;
/// The height of an item of a list, in pixels.
pub const ITEM_H: f64 = 14.4;
/// The width of a list's bar, and the length of a bar's arrows.
const LIST_BAR: f64 = 20.;
const ARROW: f64 = 17.;
/// The width of a combo box's button.
const DROP_BUTTON: f64 = 24.;
/// The side of a check box's box, how far in it is, and where text starts
/// after it.
const BOX: f64 = 12.5;
const BOX_LEFT: f64 = 3.5;
const AFTER_BOX: f64 = 17.;

/// A bar with arrows at its ends: where its box is along it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bar {
    /// How long each arrow is.
    arrow: f64,
    /// Where the box starts and ends.
    thumb: (f64, f64),
}

impl Bar {
    fn new(length: f64, value: i32, min: i32, max: i32, page: i32) -> Self {
        let arrow = ARROW.min(length / 2.);
        let track = length - 2. * arrow;
        let range = f64::from(max) - f64::from(min);
        let page = f64::from(page.max(1));
        let size = (track * page / (range + page)).max(10.).min(track);
        let share = if range > 0. {
            (f64::from(value) - f64::from(min)) / range
        } else {
            0.
        };
        let start = arrow + (track - size) * share.clamp(0., 1.);
        Self {
            arrow,
            thumb: (start, start + size),
        }
    }

    fn part_at(&self, at: f64, length: f64) -> ControlPart {
        if at < self.arrow {
            ControlPart::Less
        } else if at >= length - self.arrow {
            ControlPart::More
        } else if at < self.thumb.0 {
            ControlPart::PageLess
        } else if at >= self.thumb.1 {
            ControlPart::PageMore
        } else {
            ControlPart::Thumb
        }
    }
}

impl Control {
    /// How many whole items a list `h` pixels tall shows.
    pub fn rows_shown(h: f64) -> i32 {
        (((h - 1.) / ITEM_H).floor() as i32).max(1)
    }

    /// The bar of a scroll bar, or of a list of `items`.
    fn bar(&self, (w, h): (f64, f64), items: usize) -> Bar {
        if self.kind == ControlKind::List {
            let shown = Self::rows_shown(h);
            let last = (items as i32 - shown).max(0);
            Bar::new(h, self.top.min(last), 0, last, shown)
        } else {
            let length = if self.across { w } else { h };
            Bar::new(length, self.value, self.min, self.max, self.page)
        }
    }

    /// The first item a list `h` pixels tall shows, less one.
    pub fn first_shown(&self, h: f64, items: usize) -> i32 {
        self.top.min(items as i32 - Self::rows_shown(h)).max(0)
    }

    /// The part of it, `size` pixels large and offering `items`, that is
    /// at a point in it. `None` where a press goes through to the cells.
    pub fn part_at(&self, size: (f64, f64), (x, y): Point, items: usize) -> Option<ControlPart> {
        let (w, h) = size;
        if x < 0. || y < 0. || x > w || y > h {
            return None;
        }
        Some(match self.kind {
            // Its options are pressed through it, and the cells in it.
            ControlKind::GroupBox => return None,
            ControlKind::Spin if y < h / 2. => ControlPart::Less,
            ControlKind::Spin => ControlPart::More,
            ControlKind::Scroll => {
                let (at, length) = if self.across { (x, w) } else { (y, h) };
                self.bar(size, 0).part_at(at, length)
            }
            ControlKind::List if x >= w - LIST_BAR => self.bar(size, items).part_at(y, h),
            ControlKind::List => {
                let item = ((y - 1.) / ITEM_H).floor() as i32 + self.first_shown(h, items) + 1;
                if (1..=items as i32).contains(&item) {
                    ControlPart::Item(item)
                } else {
                    ControlPart::Whole
                }
            }
            _ => ControlPart::Whole,
        })
    }

    /// The value a bar has when its box is pulled `by` pixels along from
    /// where `from` puts it; for a list, the item above the first shown.
    pub fn pulled(&self, size: (f64, f64), from: i32, by: f64, items: usize) -> i32 {
        let bar = self.bar(size, items);
        let (length, min, max) = if self.kind == ControlKind::List {
            let last = (items as i32 - Self::rows_shown(size.1)).max(0);
            (size.1, 0, last)
        } else {
            (
                if self.across { size.0 } else { size.1 },
                self.min,
                self.max,
            )
        };
        let room = length - 2. * bar.arrow - (bar.thumb.1 - bar.thumb.0);
        if room <= 0. {
            return from;
        }
        let range = f64::from(max) - f64::from(min);
        let value = f64::from(from) + by / room * range;
        value.round().clamp(f64::from(min), f64::from(max.max(min))) as i32
    }

    /// The marks that draw it `size` pixels large, a list offering `items`.
    pub fn draw(&self, size: (f64, f64), items: &[String], scene: &Scene<'_>) -> Vec<Mark> {
        let (w, h) = size;
        let mut out = Vec::new();
        let filled = !matches!(self.look.fill, None | Some(Fill::None));
        match self.kind {
            ControlKind::Button => {
                block(&mut out, (0., 0., w, h), FACE);
                raised(&mut out, (0., 0., w, h));
                self.words((w, h), 0., scene, &mut out);
            }
            ControlKind::Label => self.words((w, h), 0., scene, &mut out),
            ControlKind::Check | ControlKind::Option => {
                self.words((w, h), AFTER_BOX, scene, &mut out);
                let middle = (BOX_LEFT + BOX / 2., h / 2.);
                if self.kind == ControlKind::Check {
                    self.check_box(middle, &mut out);
                } else {
                    self.option_ring(middle, &mut out);
                }
            }
            ControlKind::GroupBox => self.frame((w, h), scene, &mut out),
            ControlKind::List => self.list((w, h), items, scene, &mut out),
            ControlKind::Drop => {
                block(&mut out, (0., 0., w, h), WHITE);
                let button = DROP_BUTTON.min(w);
                let shown = usize::try_from(self.value.saturating_sub(1))
                    .ok()
                    .and_then(|i| items.get(i));
                if let Some(text) = shown {
                    let clip = (1., 1., w - button - 1., h - 2.);
                    item(&mut out, text, (0., (h - ITEM_H) / 2.), BLACK, clip, scene);
                }
                outline(&mut out, (0., 0., w, h), THUMB);
                let face = (w - button, 1., button - 1., h - 2.);
                block(&mut out, face, FACE);
                raised(&mut out, face);
                arrow(&mut out, (w - button / 2., h / 2.), (0., 1.), BLACK, 6.5);
            }
            ControlKind::Spin => {
                for (top, way) in [(0., -1.), (h / 2., 1.)] {
                    let half = (0., top, w, h / 2.);
                    block(&mut out, half, FACE);
                    raised(&mut out, half);
                    let size = 6.5_f64.min(w / 2. - 2.).min(h / 2. - 4.).max(1.);
                    arrow(&mut out, (w / 2., top + h / 4.), (0., way), BLACK, size);
                }
            }
            ControlKind::Scroll => {
                block(&mut out, (0., 0., w, h), FACE);
                self.bar((w, h), 0)
                    .draw((0., 0., w, h), self.across, &mut out);
            }
        }
        if filled {
            // Behind everything, as the box of a shape is.
            let plain = Shape {
                text: None,
                link: None,
                ..self.look.clone()
            };
            let mut behind = Vec::new();
            plain.marks((w, h), Affine::IDENTITY, scene, &mut behind);
            behind.append(&mut out);
            out = behind;
        } else {
            let line = Shape {
                text: None,
                link: None,
                fill: None,
                ..self.look.clone()
            };
            line.marks((w, h), Affine::IDENTITY, scene, &mut out);
        }
        out
    }

    /// Its text, in what is right of `left`.
    fn words(&self, (w, h): (f64, f64), left: f64, scene: &Scene<'_>, out: &mut Vec<Mark>) {
        let text = Shape {
            text: self.look.text.clone(),
            ..Shape::default()
        };
        let place = Affine::translate(left, 0.);
        text.marks(((w - left).max(1.), h), place, scene, out);
    }

    fn check_box(&self, (x, y): Point, out: &mut Vec<Mark>) {
        let rect = (x - BOX / 2., y - BOX / 2., BOX, BOX);
        let mixed = self.checked == Checked::Mixed;
        block(out, rect, if mixed { SHADOW } else { WHITE });
        if self.shaded {
            sunken(out, rect);
        } else {
            outline(out, rect, BLACK);
        }
        if self.checked != Checked::Off {
            let ink = if mixed { DARK } else { BLACK };
            let tick = [(-3.2, -0.3), (-1., 2.), (3.4, -2.6)].map(|(a, b)| (x + a, y + b));
            out.push(Mark::Stroke {
                path: vec![
                    Segment::Move(tick[0]),
                    Segment::Line(tick[1]),
                    Segment::Line(tick[2]),
                ],
                paint: Paint::Solid(ink),
                width: 1.8,
                dash: Vec::new(),
                cap: Cap::Flat,
                join: Join::Miter,
            });
        }
    }

    fn option_ring(&self, (x, y): Point, out: &mut Vec<Mark>) {
        let radius = BOX / 2. - 0.25;
        out.push(Mark::Fill {
            path: circle((x, y), radius),
            paint: Paint::Solid(WHITE),
        });
        let ink = if self.shaded { DARK } else { BLACK };
        out.push(stroke(circle((x, y), radius - 0.25), ink, 1.));
        if self.checked == Checked::On {
            out.push(Mark::Fill {
                path: circle((x, y), 3.4),
                paint: Paint::Solid(BLACK),
            });
        }
    }

    /// A group box: a line around, broken for its text.
    fn frame(&self, (w, h): (f64, f64), scene: &Scene<'_>, out: &mut Vec<Mark>) {
        const TEXT_LEFT: f64 = 9.5;
        let from = out.len();
        // Its text starts a little above the line, which runs behind it.
        let text = Shape {
            text: self.look.text.clone(),
            ..Shape::default()
        };
        let place = Affine::translate(TEXT_LEFT, -6.);
        text.marks(((w - TEXT_LEFT).max(1.), h + 6.), place, scene, out);
        let mut gap = (f64::INFINITY, 0_f64);
        for mark in &out[from..] {
            if let Mark::Text {
                text, font, place, ..
            } = mark
            {
                let left = place.apply((0., 0.)).0;
                let wide = f64::from(scene.measure.width(text, font));
                gap = (gap.0.min(left - 5.), gap.1.max(left + wide + 5.));
            }
        }
        let mut around = |by: f64, color: Rgba| {
            let (l, t, r, b) = (0.5 + by, 0.5 + by, w - 0.5 + by, h - 0.5 + by);
            let path = if gap.1 > gap.0 {
                vec![
                    Segment::Move((gap.0.max(l), t)),
                    Segment::Line((l, t)),
                    Segment::Line((l, b)),
                    Segment::Line((r, b)),
                    Segment::Line((r, t)),
                    Segment::Line((gap.1.min(r), t)),
                ]
            } else {
                rect_path((l, t, r - l, b - t))
            };
            out.push(stroke(path, color, 1.));
        };
        if self.shaded {
            around(1., WHITE);
            around(0., SHADOW);
        } else {
            around(0., BLACK);
        }
    }

    fn list(&self, (w, h): (f64, f64), items: &[String], scene: &Scene<'_>, out: &mut Vec<Mark>) {
        block(out, (0., 0., w, h), WHITE);
        let right = (w - LIST_BAR).max(0.);
        let first = self.first_shown(h, items.len());
        for row in 0..Self::rows_shown(h) {
            let Some(text) = items.get((first + row) as usize) else {
                break;
            };
            let top = 1. + f64::from(row) * ITEM_H;
            let picked = self.is_picked(first + row + 1);
            if picked {
                block(out, (1., top, right - 1., ITEM_H), CHOSEN);
            }
            let ink = if picked { WHITE } else { BLACK };
            item(
                out,
                text,
                (0., top),
                ink,
                (1., top, right - 2., ITEM_H),
                scene,
            );
        }
        block(out, (right, 0., w - right, h), FACE);
        if items.len() as i32 > Self::rows_shown(h) {
            self.bar((w, h), items.len())
                .draw((right, 0., w - right, h), false, out);
        }
        if self.shaded {
            sunken(out, (0., 0., w, h));
        } else {
            outline(out, (0., 0., w, h), BLACK);
        }
    }
}

impl Bar {
    fn draw(&self, (x, y, w, h): (f64, f64, f64, f64), across: bool, out: &mut Vec<Mark>) {
        let along = if across { w } else { h };
        let thick = if across { h } else { w };
        let place = |a: f64, b: f64| {
            if across {
                (x + a, y + b)
            } else {
                (x + b, y + a)
            }
        };
        for (at, way) in [(self.arrow / 2., -1.), (along - self.arrow / 2., 1.)] {
            let toward = if across { (way, 0.) } else { (0., way) };
            arrow(out, place(at, thick / 2.), toward, DARK, 3.5);
        }
        // The slim box Windows 11 draws.
        let (from, to) = self.thumb;
        let half = 2.5_f64.min(thick / 2.);
        let (a, b) = (place(from, thick / 2. - half), place(to, thick / 2. + half));
        let r = half.min((to - from) / 2.);
        out.push(Mark::Fill {
            path: rounded((a.0, a.1, b.0 - a.0, b.1 - a.1), r),
            paint: Paint::Solid(THUMB),
        });
    }
}

fn rect_path((x, y, w, h): (f64, f64, f64, f64)) -> Vec<Segment> {
    vec![
        Segment::Move((x, y)),
        Segment::Line((x + w, y)),
        Segment::Line((x + w, y + h)),
        Segment::Line((x, y + h)),
        Segment::Close,
    ]
}

/// How far the handles of a curve near a quarter circle are, for a radius
/// of one.
const ROUND: f64 = 0.552_284_75;

fn rounded((x, y, w, h): (f64, f64, f64, f64), r: f64) -> Vec<Segment> {
    let k = r * (1. - ROUND);
    let (right, bottom) = (x + w, y + h);
    vec![
        Segment::Move((x + r, y)),
        Segment::Line((right - r, y)),
        Segment::Cubic((right - k, y), (right, y + k), (right, y + r)),
        Segment::Line((right, bottom - r)),
        Segment::Cubic(
            (right, bottom - k),
            (right - k, bottom),
            (right - r, bottom),
        ),
        Segment::Line((x + r, bottom)),
        Segment::Cubic((x + k, bottom), (x, bottom - k), (x, bottom - r)),
        Segment::Line((x, y + r)),
        Segment::Cubic((x, y + k), (x + k, y), (x + r, y)),
        Segment::Close,
    ]
}

fn circle((x, y): Point, r: f64) -> Vec<Segment> {
    rounded((x - r, y - r, 2. * r, 2. * r), r)
}

fn stroke(path: Vec<Segment>, color: Rgba, width: f64) -> Mark {
    Mark::Stroke {
        path,
        paint: Paint::Solid(color),
        width,
        dash: Vec::new(),
        cap: Cap::Flat,
        join: Join::Miter,
    }
}

fn block(out: &mut Vec<Mark>, rect: (f64, f64, f64, f64), color: Rgba) {
    out.push(Mark::Fill {
        path: rect_path(rect),
        paint: Paint::Solid(color),
    });
}

/// A line a pixel wide just inside `rect`.
fn outline(out: &mut Vec<Mark>, (x, y, w, h): (f64, f64, f64, f64), color: Rgba) {
    out.push(stroke(
        rect_path((x + 0.5, y + 0.5, w - 1., h - 1.)),
        color,
        1.,
    ));
}

/// The edges of `rect`: the top and left ones, and the others.
fn edges(out: &mut Vec<Mark>, (x, y, w, h): (f64, f64, f64, f64), lit: Rgba, dark: Rgba) {
    let (l, t, r, b) = (x + 0.5, y + 0.5, x + w - 0.5, y + h - 0.5);
    for (corner, color) in [((l, t), lit), ((r, b), dark)] {
        let path = vec![
            Segment::Move((l, b)),
            Segment::Line(corner),
            Segment::Line((r, t)),
        ];
        out.push(stroke(path, color, 1.));
    }
}

fn raised(out: &mut Vec<Mark>, rect: (f64, f64, f64, f64)) {
    edges(out, rect, WHITE, DARK);
}

fn sunken(out: &mut Vec<Mark>, rect: (f64, f64, f64, f64)) {
    edges(out, rect, DARK, FACE);
}

/// A solid arrowhead about `middle`, twice as wide as it is long.
fn arrow(out: &mut Vec<Mark>, (x, y): Point, (dx, dy): Point, color: Rgba, half: f64) {
    let long = half / 2.;
    out.push(Mark::Fill {
        path: vec![
            Segment::Move((x + dx * long, y + dy * long)),
            Segment::Line((x - dx * long + dy * half, y - dy * long + dx * half)),
            Segment::Line((x - dx * long - dy * half, y - dy * long - dx * half)),
            Segment::Close,
        ],
        paint: Paint::Solid(color),
    });
}

/// The text of a list's item, whose top-left corner is given.
fn item(
    out: &mut Vec<Mark>,
    text: &str,
    (x, y): Point,
    color: Rgba,
    (cx, cy, cw, ch): (f64, f64, f64, f64),
    scene: &Scene<'_>,
) {
    let font = Font {
        family: "Segoe UI".to_owned(),
        size: LIST_FONT as f32,
        bold: false,
        italic: false,
    };
    let height = f64::from(scene.measure.line_height(&font));
    let ascent = f64::from(scene.measure.line_ascent(&font));
    out.push(Mark::Text {
        text: text.to_owned(),
        font,
        color,
        spacing: 0.,
        place: Affine::translate(x + 3., y + (ITEM_H - height) / 2. + ascent),
        clip: Some([(cx, cy), (cx + cw, cy), (cx + cw, cy + ch), (cx, cy + ch)]),
    });
}
