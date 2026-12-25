//! What GDI keeps while it draws, and its drawing: the state both kinds of
//! metafile change with their records, and the shapes, text and bitmaps
//! they ask for, painted on a [`Canvas`].
//!
//! Places go from logical units through the world transform and the window
//! and viewport to the units of the device the file was made for, and from
//! there to the page's pixels.

use std::rc::Rc;

use tiny_skia::{FillRule, Path};
use zcel_core::shape::mark::{Affine, Cap, Join, Point, Segment};

use super::canvas::{Box4, Canvas, Clip, Combine, Cover, Ink};
use super::dib::Bitmap;
use super::text::{Letter, Letters};
use crate::pdf::FontBook;
use crate::raster;

/// The most steps a path may have.
const LONGEST: usize = 1 << 20;
/// How many times a file may save its state without restoring it.
const DEEPEST: usize = 4096;
/// The ways of mixing that just put down what is drawn, and that draw
/// nothing.
pub(super) const COPY_PEN: u32 = 13;
const NO_OP: u32 = 11;

/// Red, green, blue and opacity.
pub(super) type Color = [u8; 4];

pub(super) const BLACK: Color = [0, 0, 0, 255];
pub(super) const WHITE: Color = [255; 4];

#[derive(Clone)]
pub(super) enum Brush {
    None,
    Solid(Color),
    /// One of the six hatches, in this colour.
    Hatch(u32, Color),
    /// A bitmap repeated; one of two colours may be drawn in the text and
    /// ground colours instead of its own.
    Tile {
        map: Rc<Bitmap>,
        mono: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dash {
    None,
    /// Lengths of dash and gap as multiples of the width.
    Widths(&'static [u8]),
}

#[derive(Clone)]
pub(super) struct Pen {
    /// `None` draws nothing.
    pub(super) brush: Brush,
    /// In logical units; none for a line one pixel wide at any scale.
    pub(super) width: f64,
    pub(super) dash: Dash,
    /// Lengths of dashes and gaps the file gives, in the width's units.
    pub(super) own_dash: Rc<[f64]>,
    /// One of GDI+'s, whose dashes start before a closed figure does.
    pub(super) early: bool,
    pub(super) cap: Cap,
    pub(super) join: Join,
}

impl Pen {
    pub(super) fn solid(color: Color, width: f64) -> Self {
        Self {
            brush: Brush::Solid(color),
            width,
            dash: Dash::None,
            own_dash: Rc::new([]),
            early: false,
            cap: Cap::Round,
            join: Join::Round,
        }
    }

    /// The dashes of a pen's style number, or `None` for no line.
    pub(super) fn style(style: u32) -> Option<Dash> {
        Some(match style & 0xf {
            1 => Dash::Widths(&[3, 1]),
            2 | 8 => Dash::Widths(&[1, 1]),
            3 => Dash::Widths(&[3, 1, 1, 1]),
            4 => Dash::Widths(&[3, 1, 1, 1, 1, 1]),
            5 => return None,
            _ => Dash::None,
        })
    }

    /// How a pen's style number says its lines end and join.
    pub(super) fn ends(style: u32) -> (Cap, Join) {
        let cap = match style & 0xf00 {
            0x100 => Cap::Square,
            0x200 => Cap::Flat,
            _ => Cap::Round,
        };
        let join = match style & 0xf000 {
            0x1000 => Join::Bevel,
            0x2000 => Join::Miter,
            _ => Join::Round,
        };
        (cap, join)
    }
}

#[derive(Debug, Clone)]
pub(super) struct Font {
    pub(super) family: String,
    /// Under zero the size of the letters, over it that of the line.
    pub(super) height: f64,
    /// The mean width of a letter, or none for the font's own.
    pub(super) width: f64,
    /// A turn against the clock, in degrees.
    pub(super) turn: f64,
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strike: bool,
    pub(super) charset: u8,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: "Arial".to_owned(),
            height: -12.,
            width: 0.,
            turn: 0.,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            charset: 0,
        }
    }
}

/// What SaveDC saves.
#[derive(Clone)]
pub(super) struct State {
    pub(super) pen: Rc<Pen>,
    pub(super) brush: Rc<Brush>,
    pub(super) font: Rc<Font>,
    pub(super) palette: Rc<Vec<u32>>,
    pub(super) text_color: Color,
    pub(super) ground: Color,
    /// Whether gaps of text, hatches and dashes are painted.
    pub(super) opaque: bool,
    /// Fills by winding rather than by turns in and out.
    pub(super) winding: bool,
    pub(super) mix: u32,
    pub(super) align: u32,
    pub(super) clockwise: bool,
    /// Extra space after each character, and what is spread over spaces.
    pub(super) extra: f64,
    pub(super) justify: (f64, f64),
    pub(super) brush_origin: Point,
    pub(super) map_mode: u32,
    pub(super) window: (Point, Point),
    pub(super) viewport: (Point, Point),
    pub(super) world: Affine,
    /// Letters and shapes keep to the world transform (GM_ADVANCED).
    pub(super) advanced: bool,
    pub(super) at: Point,
    clip: Clip,
    /// What SetMetaRgn set aside; shapes show within both.
    meta: Clip,
    shown: Clip,
}

pub(super) struct Player<'a> {
    pub(super) canvas: Canvas,
    /// From the device's units to pixels.
    pub(super) to_canvas: Affine,
    /// The device's units to a millimetre, across and down.
    pub(super) per_mm: Point,
    /// Pixels to a dot of a hatch or a pattern, and to the thinnest line.
    pub(super) dot: f64,
    /// Records only change the state, and draw nothing.
    pub(super) quiet: bool,
    /// The file is of the older kind, whose dashed pens draw whole lines
    /// when they are wider than a pixel.
    pub(super) older: bool,
    pub(super) state: State,
    saved: Vec<State>,
    pub(super) letters: Letters<'a>,
    /// The path being made, in pixels, and the one made.
    open: Option<Vec<Segment>>,
    made: Vec<Segment>,
    /// The current point has moved since the path's last step.
    lifted: bool,
}

/// What a bitmap is put down with.
pub(super) enum Put {
    /// By a ternary raster operation, its number's third byte.
    Rop(u8),
    /// Over what is there, so much of 255 of it, by its own opacity too.
    Blend { alpha: u8, own: bool },
    /// All of it but one colour.
    But([u8; 3]),
}

fn path_of(segments: &[Segment]) -> Option<Path> {
    // Places no picture reaches are brought near, so that they do not lose
    // the rest their precision or their sums.
    let near = |p: Point| {
        let one = |v: f64| if v.is_nan() { 0. } else { v.clamp(-1e6, 1e6) };
        (one(p.0), one(p.1))
    };
    let near: Vec<Segment> = segments
        .iter()
        .map(|s| match *s {
            Segment::Move(p) => Segment::Move(near(p)),
            Segment::Line(p) => Segment::Line(near(p)),
            Segment::Cubic(p, q, r) => Segment::Cubic(near(p), near(q), near(r)),
            Segment::Close => Segment::Close,
        })
        .collect();
    raster::path(&near)
}

/// A box with its left and top first.
fn upright([l, t, r, b]: [f64; 4]) -> [f64; 4] {
    [l.min(r), t.min(b), l.max(r), t.max(b)]
}

/// The map without its shift.
fn linear(map: Affine) -> Affine {
    Affine {
        e: 0.,
        f: 0.,
        ..map
    }
}

fn det(map: &Affine) -> f64 {
    map.a * map.d - map.b * map.c
}

/// The box of a path whose sides run with the page's, if it is one.
fn as_box(path: &[Segment]) -> Option<[f64; 4]> {
    let mut p = Vec::with_capacity(5);
    for (i, s) in path.iter().enumerate() {
        match *s {
            Segment::Move(at) if i == 0 => p.push(at),
            Segment::Line(at) if p.len() < 5 => p.push(at),
            Segment::Close if i + 1 == path.len() => {}
            _ => return None,
        }
    }
    let same = |a: f64, b: f64| (a - b).abs() < 0.01;
    if p.len() == 5 {
        if !same(p[0].0, p[4].0) || !same(p[0].1, p[4].1) {
            return None;
        }
        p.pop();
    }
    let [a, b, c, d] = p[..] else {
        return None;
    };
    let across = same(a.1, b.1) && same(b.0, c.0) && same(c.1, d.1) && same(d.0, a.0);
    let down = same(a.0, b.0) && same(b.1, c.1) && same(c.0, d.0) && same(d.1, a.1);
    (across || down).then(|| [a.0.min(c.0), a.1.min(c.1), a.0.max(c.0), a.1.max(c.1)])
}

/// A box on whole pixels, no thinner than one: what lies side by side in
/// the file leaves no seam.
fn snapped([l, t, r, b]: [f64; 4]) -> Box4 {
    let side = |a: f64, b: f64| {
        let (a, b) = (a.round() as i32, b.round() as i32);
        (a, b.max(a.saturating_add(1)))
    };
    let ((l, r), (t, b)) = (side(l, r), side(t, b));
    [l, t, r, b]
}

/// The bits of a hatch's row: eight dots, the first the high bit.
fn hatch(style: u32, x: i32, y: i32) -> bool {
    match style {
        0 => y == 3,
        1 => x == 3,
        2 => x == y,
        3 => x == 7 - y,
        4 => x == 3 || y == 3,
        _ => x == y || x == 7 - y,
    }
}

/// `pen` drawn on `under` by a binary raster operation's number.
fn mix2(mix: u32, pen: Color, under: [u8; 3]) -> [u8; 3] {
    let code = mix.wrapping_sub(1) & 15;
    std::array::from_fn(|i| {
        let (p, d) = (pen[i], under[i]);
        let term = |on: bool, v: u8| if on { v } else { 0 };
        term(code & 1 != 0, !p & !d)
            | term(code & 2 != 0, !p & d)
            | term(code & 4 != 0, p & !d)
            | term(code & 8 != 0, p & d)
    })
}

/// A ternary raster operation on a pattern, a source and what is there.
fn mix3(rop: u8, p: [u8; 3], s: [u8; 3], d: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| {
        let mut out = 0;
        for term in 0..8u8 {
            if rop >> term & 1 != 0 {
                let part = |bit: u8, v: u8| if term >> bit & 1 != 0 { v } else { !v };
                out |= part(2, p[i]) & part(1, s[i]) & part(0, d[i]);
            }
        }
        out
    })
}

/// Whether a ternary raster operation looks at its source.
pub(super) fn uses_source(rop: u8) -> bool {
    (rop >> 2 ^ rop) & 0x33 != 0
}

/// A bitmap as it is looked up from the page.
struct Sampler<'b> {
    map: &'b Bitmap,
    /// From pixels to the bitmap's dots.
    back: Affine,
    /// The dots that may be looked at.
    within: Box4,
    /// Looks at so many places for each pixel, across and down.
    across: u32,
    down: u32,
}

impl Sampler<'_> {
    /// As it lies: each dot a block where it is enlarged, as Excel draws
    /// it, and the mean of those a pixel covers where it is reduced.
    fn at(&self, x: i32, y: i32) -> Color {
        let [l, t, r, b] = self.within;
        let look = |dx: f64, dy: f64| {
            let (u, v) = self.back.apply((f64::from(x) + dx, f64::from(y) + dy));
            self.map.at(
                (u.floor() as i32).clamp(l, r - 1),
                (v.floor() as i32).clamp(t, b - 1),
            )
        };
        if self.across == 1 && self.down == 1 {
            return look(0.5, 0.5);
        }
        let mut sum = [0u32; 4];
        for j in 0..self.down {
            for i in 0..self.across {
                let part = |i: u32, n: u32| (f64::from(i) + 0.5) / f64::from(n);
                let c = look(part(i, self.across), part(j, self.down));
                let alpha = u32::from(c[3]);
                sum[3] += alpha;
                for k in 0..3 {
                    sum[k] += u32::from(c[k]) * alpha;
                }
            }
        }
        let [red, green, blue, alpha] = sum;
        if alpha == 0 {
            return [0; 4];
        }
        let mean = |v: u32| ((v + alpha / 2) / alpha) as u8;
        [
            mean(red),
            mean(green),
            mean(blue),
            (alpha / (self.across * self.down)) as u8,
        ]
    }
}

impl<'a> Player<'a> {
    pub(super) fn new(canvas: Canvas, to_canvas: Affine, dot: f64, fonts: &'a FontBook) -> Self {
        let clip = canvas.no_clip();
        Self {
            canvas,
            to_canvas,
            per_mm: (96. / 25.4, 96. / 25.4),
            dot,
            quiet: false,
            older: false,
            state: State {
                pen: Rc::new(Pen::solid(BLACK, 0.)),
                brush: Rc::new(Brush::Solid(WHITE)),
                font: Rc::new(Font::default()),
                palette: Rc::new(Vec::new()),
                text_color: BLACK,
                ground: WHITE,
                opaque: true,
                winding: false,
                mix: COPY_PEN,
                align: 0,
                clockwise: false,
                extra: 0.,
                justify: (0., 0.),
                brush_origin: (0., 0.),
                map_mode: 1,
                window: ((0., 0.), (1., 1.)),
                viewport: ((0., 0.), (1., 1.)),
                world: Affine::IDENTITY,
                advanced: false,
                at: (0., 0.),
                clip: clip.clone(),
                meta: clip.clone(),
                shown: clip,
            },
            saved: Vec::new(),
            letters: Letters::new(fonts),
            open: None,
            made: Vec::new(),
            lifted: true,
        }
    }

    // ---- Places ------------------------------------------------------------

    /// From the window to the viewport.
    fn page(&self) -> Affine {
        let s = &self.state;
        let (wo, we) = s.window;
        let (vo, ve) = s.viewport;
        let share = |v: f64, w: f64| if w == 0. { 1. } else { v / w };
        let of_mm = |mm: f64| (self.per_mm.0 * mm, -self.per_mm.1 * mm);
        let (sx, sy) = match s.map_mode {
            2 => of_mm(0.1),
            3 => of_mm(0.01),
            4 => of_mm(0.254),
            5 => of_mm(0.0254),
            6 => of_mm(25.4 / 1440.),
            7 => {
                // As much a unit across as down, by the smaller.
                let (x, y) = (share(ve.0, we.0), share(ve.1, we.1));
                let (mx, my) = (x.abs() / self.per_mm.0, y.abs() / self.per_mm.1);
                let least = mx.min(my);
                (
                    (least * self.per_mm.0).copysign(x),
                    (least * self.per_mm.1).copysign(y),
                )
            }
            8 => (share(ve.0, we.0), share(ve.1, we.1)),
            _ => (1., 1.),
        };
        Affine {
            a: sx,
            b: 0.,
            c: 0.,
            d: sy,
            e: vo.0 - wo.0 * sx,
            f: vo.1 - wo.1 * sy,
        }
    }

    /// From logical units to pixels.
    pub(super) fn map(&self) -> Affine {
        self.state.world.then(self.page()).then(self.to_canvas)
    }

    // ---- State -------------------------------------------------------------

    /// A colour as the file gives it: blue highest, or a place in the
    /// palette.
    pub(super) fn color(&self, v: u32) -> Color {
        let v = if v >> 24 == 1 {
            let place = (v & 0xffff) as usize;
            self.state.palette.get(place).copied().unwrap_or(0)
        } else {
            v
        };
        [v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]
    }

    pub(super) fn save(&mut self) {
        if self.saved.len() < DEEPEST {
            self.saved.push(self.state.clone());
        }
    }

    /// Back to the state so many saves ago (under zero), or to that of a
    /// save by its number.
    pub(super) fn restore(&mut self, which: i32) {
        let count = self.saved.len();
        let keep = if which < 0 {
            count.checked_sub(which.unsigned_abs() as usize)
        } else {
            (which as usize).checked_sub(1)
        };
        if let Some(keep) = keep
            && keep < count
        {
            self.state = self.saved.swap_remove(keep);
            self.saved.truncate(keep);
        }
    }

    pub(super) fn move_to(&mut self, p: Point) {
        self.state.at = p;
        self.lifted = true;
    }

    // ---- Paths -------------------------------------------------------------

    pub(super) fn begin_path(&mut self) {
        self.open = Some(Vec::new());
        self.lifted = true;
    }

    pub(super) fn end_path(&mut self) {
        self.made = self.open.take().unwrap_or_default();
    }

    pub(super) fn abort_path(&mut self) {
        self.open = None;
        self.made.clear();
    }

    pub(super) fn close_figure(&mut self) {
        if let Some(path) = &mut self.open
            && !path.is_empty()
        {
            path.push(Segment::Close);
            self.lifted = true;
        }
    }

    pub(super) fn draw_path(&mut self, fill: bool, stroke: bool) {
        let path = std::mem::take(&mut self.made);
        self.draw(&path, fill, stroke);
    }

    pub(super) fn widen_path(&mut self) {
        let pen = self.state.pen.clone();
        let made = std::mem::take(&mut self.made);
        let outline = self.outline(&made, &pen);
        // Each time makes it longer, by several times.
        self.made = match outline {
            Some(outline) if outline.len() <= LONGEST => raster::segments(&outline),
            _ => made,
        };
    }

    pub(super) fn clip_path(&mut self, how: Combine) {
        let path = std::mem::take(&mut self.made);
        let rule = self.rule();
        let whole = self.canvas.whole();
        let cover = self.cover(&path, rule, whole);
        self.join_clip(cover, how);
    }

    fn rule(&self) -> FillRule {
        if self.state.winding {
            FillRule::Winding
        } else {
            FillRule::EvenOdd
        }
    }

    // ---- Clips -------------------------------------------------------------

    fn join_clip(&mut self, cover: Option<Cover>, how: Combine) {
        self.state.clip = self.canvas.clip_with(&self.state.clip, cover, how);
        self.show_clip();
    }

    fn show_clip(&mut self) {
        let (clip, meta) = (self.state.clip.clone(), self.state.meta.clone());
        self.state.shown = self.canvas.clip_meet(&clip, &meta);
    }

    /// The box beyond which nothing shows now.
    pub(super) fn shown_area(&self) -> Box4 {
        self.state.shown.area
    }

    pub(super) fn own_clip(&self) -> &Clip {
        &self.state.clip
    }

    pub(super) fn set_clip(&mut self, clip: Clip) {
        self.state.clip = clip;
        self.show_clip();
    }

    pub(super) fn clip_none(&mut self) {
        self.state.clip = self.canvas.no_clip();
        self.show_clip();
    }

    pub(super) fn clip_meta(&mut self) {
        self.state.meta = self.state.shown.clone();
        self.state.clip = self.canvas.no_clip();
    }

    /// Joins a box in logical units.
    pub(super) fn clip_rect(&mut self, rect: [f64; 4], how: Combine) {
        let path = self.map().path(&box_path(rect));
        let whole = self.canvas.whole();
        let cover = self.cover(&path, FillRule::Winding, whole);
        self.join_clip(cover, how);
    }

    /// Joins the boxes of a region, in the device's units.
    pub(super) fn clip_region(&mut self, region: &[[f64; 4]], how: Combine) {
        if !self.canvas.spend(16 * region.len() as u64 + 64) {
            return;
        }
        let boxes = boxes_in(region, &self.to_canvas);
        let cover = self.canvas.cover_boxes(&boxes);
        self.join_clip(cover, how);
    }

    pub(super) fn offset_clip(&mut self, by: Point) {
        let (x, y) = linear(self.map()).apply(by);
        let clip = self.state.clip.clone();
        self.state.clip = self
            .canvas
            .clip_moved(&clip, x.round() as i32, y.round() as i32);
        self.show_clip();
    }

    // ---- Shapes ------------------------------------------------------------

    /// What a path in pixels covers of a box.
    pub(super) fn cover(
        &mut self,
        path: &[Segment],
        rule: FillRule,
        within: Box4,
    ) -> Option<Cover> {
        if !self.canvas.spend(8 * path.len() as u64) {
            return None;
        }
        if let Some(rect) = as_box(path) {
            return self.canvas.cover_box(snapped(rect), within);
        }
        self.canvas.cover(&path_of(path)?, rule, within)
    }

    /// Fills and outlines a path in pixels, or adds it to the open path.
    fn draw(&mut self, path: &[Segment], fill: bool, stroke: bool) {
        if let Some(open) = &mut self.open {
            if open.len() + path.len() <= LONGEST {
                open.extend_from_slice(path);
            }
            self.lifted = true;
            return;
        }
        if self.quiet || self.state.mix == NO_OP {
            return;
        }
        if fill && !matches!(*self.state.brush, Brush::None) {
            let within = self.state.shown.area;
            let rule = self.rule();
            if let Some(cover) = self.cover(path, rule, within) {
                let brush = self.state.brush.clone();
                self.paint(&cover, &brush, self.state.mix);
            }
        }
        if stroke {
            let pen = self.state.pen.clone();
            if matches!(pen.brush, Brush::None) {
                return;
            }
            let within = self.state.shown.area;
            if let Some(line) = self.outline(path, &pen)
                && let Some(cover) = self.canvas.cover(&line, FillRule::Winding, within)
            {
                self.paint(&cover, &pen.brush, self.state.mix);
            }
        }
    }

    /// Paints what is covered with a brush.
    pub(super) fn paint(&mut self, cover: &Cover, brush: &Brush, mix: u32) {
        let clip = self.state.shown.clone();
        if let (Brush::Solid(color), COPY_PEN) = (brush, mix) {
            self.canvas.paint(cover, &clip, &Ink::Solid(*color), 0);
            return;
        }
        let at = self.brush_at(brush);
        if mix == COPY_PEN {
            self.canvas.paint(cover, &clip, &Ink::Each(&at), 6);
        } else {
            let mixed = |x: i32, y: i32, under: [u8; 3]| match at(x, y) {
                [.., 0] => under,
                pen => mix2(mix, pen, under),
            };
            self.canvas.paint(cover, &clip, &Ink::Mixed(&mixed), 12);
        }
    }

    /// Paints what is covered with a colour for each pixel.
    /// `each` is what one costs (`Canvas::paint`).
    pub(super) fn paint_each(&mut self, cover: &Cover, at: &dyn Fn(i32, i32) -> Color, each: u64) {
        let clip = self.state.shown.clone();
        self.canvas.paint(cover, &clip, &Ink::Each(at), each);
    }

    /// The colour of a brush at a pixel, clear where it has none.
    fn brush_at(&self, brush: &Brush) -> impl Fn(i32, i32) -> Color + use<> {
        let s = &self.state;
        let gap = if s.opaque { s.ground } else { [0; 4] };
        let (ink, ground) = (s.text_color, s.ground);
        let origin = self.to_canvas.apply(s.brush_origin);
        let origin = (origin.0.round() as i32, origin.1.round() as i32);
        let dot = self.dot.max(1.);
        let brush = brush.clone();
        move |x, y| {
            let place = |v: i32, from: i32, n: i32| {
                let v = f64::from(v.saturating_sub(from));
                ((v / dot).floor() as i32).rem_euclid(n)
            };
            match &brush {
                Brush::None => [0; 4],
                Brush::Solid(color) => *color,
                Brush::Hatch(style, color) => {
                    if hatch(*style, place(x, origin.0, 8), place(y, origin.1, 8)) {
                        *color
                    } else {
                        gap
                    }
                }
                Brush::Tile { map, mono } => {
                    let c = map.at(
                        place(x, origin.0, map.width),
                        place(y, origin.1, map.height),
                    );
                    match (mono, c[0] >= 128) {
                        (false, _) => c,
                        (true, true) => ground,
                        (true, false) => ink,
                    }
                }
            }
        }
    }

    /// The outline of the line a pen draws along a path in pixels.
    fn outline(&mut self, path: &[Segment], pen: &Pen) -> Option<Path> {
        let map = linear(self.map());
        self.outline_by(path, pen, map)
    }

    /// The same for a pen whose units `map` takes to pixels.
    pub(super) fn outline_by(&mut self, path: &[Segment], pen: &Pen, map: Affine) -> Option<Path> {
        if !self.canvas.spend(200 * path.len() as u64 + 256) {
            return None;
        }
        let scale = det(&map).abs().sqrt();
        let thin = pen.width * scale < self.dot;
        let (map, back, width) = match map.inverse() {
            Some(back) if !thin => (map, back, pen.width),
            _ => (Affine::IDENTITY, Affine::IDENTITY, self.dot),
        };
        let scale = if thin { 1. } else { scale };
        let mut lengths: Vec<f64> = match pen.dash {
            _ if !pen.own_dash.is_empty() => pen.own_dash.to_vec(),
            Dash::None => Vec::new(),
            Dash::Widths(_) if self.older && !thin => Vec::new(),
            Dash::Widths(widths) => widths
                .iter()
                .enumerate()
                // Round and square ends lie within the dash.
                .map(|(i, w)| match (pen.cap != Cap::Flat && !thin, i % 2) {
                    (true, 0) => f64::from(*w) - 1.,
                    (true, _) => f64::from(*w) + 1.,
                    _ => f64::from(*w),
                })
                .map(|w| w * width)
                .collect(),
        };
        if lengths.len() % 2 == 1 {
            lengths.extend_from_within(..);
        }
        // Brought near while in pixels: a pen's own units may be tiny.
        let path = back.path(&raster::segments(&path_of(path)?));
        // Dashes nobody could tell apart are a line.
        let whole: f64 = lengths.iter().sum();
        let each = whole / (lengths.len().max(1) as f64);
        let length = raster::length_of(&path);
        // A curve is followed in steps by its length in pixels.
        let is_curve = |s: &&Segment| matches!(s, Segment::Cubic(..));
        let curves = path.iter().filter(is_curve).count() as f64;
        let mut dashes = 0.;
        let work = 200. * (curves * length * scale).sqrt();
        if each * scale < 0.3 || length / each > 50_000. {
            lengths.clear();
        } else {
            dashes = length / each;
        }
        if !self.canvas.spend((work + 400. * dashes) as u64) {
            return None;
        }
        // While the outline is made, its corners and ends, round ones above
        // all, take many times what the path does.
        let _corners = self
            .canvas
            .hold(512 * (path.len() as u64 + dashes as u64))?;
        // Around a closed figure Excel starts the dashes of GDI+'s pens half
        // a pen's width early.
        let closed = path.last() == Some(&Segment::Close);
        let start = if closed && pen.early { width / 2. } else { 0. };
        let dash = (&lengths[..], start);
        let line = raster::outline_from(&path, width, dash, pen.cap, pen.join, scale)?;
        line.transform(tiny_skia::Transform::from_row(
            map.a as f32,
            map.b as f32,
            map.c as f32,
            map.d as f32,
            0.,
            0.,
        ))
    }

    pub(super) fn line_to(&mut self, p: Point) {
        self.steps(&[p], false);
    }

    /// Lines, or curves of three points each, from the current point on,
    /// which moves along.
    pub(super) fn steps(&mut self, points: &[Point], curves: bool) {
        let Some(&last) = points.last() else {
            return;
        };
        let map = self.map();
        let mut path = Vec::with_capacity(points.len() + 1);
        if self.lifted || self.open.is_none() {
            path.push(Segment::Move(map.apply(self.state.at)));
        }
        push_steps(&mut path, points, curves, &map);
        self.draw(&path, false, true);
        self.state.at = last;
        self.lifted = self.open.is_none();
    }

    /// Lines (or curves) of their own through `points`.
    pub(super) fn polyline(&mut self, points: &[Point], curves: bool) {
        self.figures(&[points], curves, false);
    }

    /// Figures drawn as one, closed and filled or not.
    pub(super) fn figures(&mut self, figures: &[&[Point]], curves: bool, closed: bool) {
        let map = self.map();
        let mut path = Vec::new();
        for points in figures {
            let Some((first, rest)) = points.split_first() else {
                continue;
            };
            path.push(Segment::Move(map.apply(*first)));
            push_steps(&mut path, rest, curves, &map);
            if closed {
                path.push(Segment::Close);
            }
        }
        self.draw(&path, closed, true);
    }

    /// The steps of PolyDraw: each point says what it is.
    pub(super) fn poly_draw(&mut self, points: &[Point], kinds: &[u8]) {
        let map = self.map();
        let mut path = Vec::new();
        if self.lifted || self.open.is_none() {
            path.push(Segment::Move(map.apply(self.state.at)));
        }
        let mut i = 0;
        while let (Some(&p), Some(&kind)) = (points.get(i), kinds.get(i)) {
            let mut last = (p, kind);
            match kind & 6 {
                6 => path.push(Segment::Move(map.apply(p))),
                2 => path.push(Segment::Line(map.apply(p))),
                4 => {
                    let (Some(&[q, r]), Some(&end)) = (
                        points.get(i + 1..i + 3).and_then(|p| p.first_chunk::<2>()),
                        kinds.get(i + 2),
                    ) else {
                        break;
                    };
                    path.push(Segment::Cubic(map.apply(p), map.apply(q), map.apply(r)));
                    last = (r, end);
                    i += 2;
                }
                _ => {}
            }
            if last.1 & 1 != 0 {
                path.push(Segment::Close);
            }
            self.state.at = last.0;
            i += 1;
        }
        self.draw(&path, false, true);
        self.lifted = self.open.is_none();
    }

    pub(super) fn rectangle(&mut self, rect: [f64; 4]) {
        let path = self.map().path(&box_path(upright(rect)));
        self.draw(&path, true, true);
    }

    pub(super) fn round_rectangle(&mut self, rect: [f64; 4], corner: Point) {
        let [l, t, r, b] = upright(rect);
        let (rx, ry) = (
            (corner.0.abs() / 2.).min((r - l) / 2.),
            (corner.1.abs() / 2.).min((b - t) / 2.),
        );
        // How far along a quarter's side its control points are.
        const K: f64 = 0.447_715;
        let (kx, ky) = (rx * K, ry * K);
        use Segment::{Close, Cubic, Line, Move};
        let path = [
            Move((l + rx, t)),
            Line((r - rx, t)),
            Cubic((r - kx, t), (r, t + ky), (r, t + ry)),
            Line((r, b - ry)),
            Cubic((r, b - ky), (r - kx, b), (r - rx, b)),
            Line((l + rx, b)),
            Cubic((l + kx, b), (l, b - ky), (l, b - ry)),
            Line((l, t + ry)),
            Cubic((l, t + ky), (l + kx, t), (l + rx, t)),
            Close,
        ];
        let path = self.map().path(&path);
        self.draw(&path, true, true);
    }

    pub(super) fn ellipse(&mut self, rect: [f64; 4]) {
        let [l, t, r, b] = upright(rect);
        let mut path = arc_path([l, t, r, b], 0., std::f64::consts::TAU);
        path.push(Segment::Close);
        let path = self.map().path(&path);
        self.draw(&path, true, true);
    }

    /// The part of an ellipse between two rays from its middle: an arc,
    /// closed by its chord or through the middle.
    pub(super) fn arc(&mut self, rect: [f64; 4], from: Point, to: Point, kind: Arc) {
        let [l, t, r, b] = upright(rect);
        let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
        let (rx, ry) = (((r - l) / 2.).max(1e-9), ((b - t) / 2.).max(1e-9));
        let angle = |p: Point| ((p.1 - cy) / ry).atan2((p.0 - cx) / rx);
        let start = angle(from);
        // With y going down, angles grow with the clock.
        let clockwise = self.state.clockwise != (det(&self.map()) < 0.);
        let turn = std::f64::consts::TAU;
        let mut sweep = (angle(to) - start).rem_euclid(turn);
        if !clockwise {
            sweep -= turn;
        }
        if sweep == 0. {
            sweep = turn;
        }
        let mut path = arc_path([l, t, r, b], start, sweep);
        match kind {
            Arc::Open => {}
            Arc::Chord => path.push(Segment::Close),
            Arc::Pie => path.extend([Segment::Line((cx, cy)), Segment::Close]),
            Arc::On => {
                self.arc_on(&path);
                return;
            }
        }
        let path = self.map().path(&path);
        self.draw(&path, kind != Arc::Open, true);
    }

    /// A line from the current point to a circle's part, and along it.
    pub(super) fn angle_arc(&mut self, center: Point, radius: f64, start: f64, sweep: f64) {
        let rect = [
            center.0 - radius,
            center.1 - radius,
            center.0 + radius,
            center.1 + radius,
        ];
        let sweep = sweep.clamp(-3600., 3600.);
        let path = arc_path(rect, -start.to_radians(), -sweep.to_radians());
        self.arc_on(&path);
    }

    fn arc_on(&mut self, path: &[Segment]) {
        let mut points = Vec::new();
        let mut first = self.state.at;
        for s in path {
            match *s {
                Segment::Move(p) => first = p,
                Segment::Cubic(p, q, r) => points.extend([p, q, r]),
                _ => {}
            }
        }
        // One figure: the line there, then the curve.
        let map = self.map();
        let mut all = Vec::new();
        if self.lifted || self.open.is_none() {
            all.push(Segment::Move(map.apply(self.state.at)));
        }
        all.push(Segment::Line(map.apply(first)));
        push_steps(&mut all, &points, true, &map);
        self.draw(&all, false, true);
        self.state.at = points.last().copied().unwrap_or(first);
        self.lifted = self.open.is_none();
    }

    pub(super) fn set_pixel(&mut self, p: Point, color: Color) {
        if self.quiet {
            return;
        }
        // One pixel, whatever the scale, as in Excel.
        let (x, y) = self.map().apply(p);
        let path = box_path([x, y, x + self.dot, y + self.dot]);
        let within = self.state.shown.area;
        if let Some(cover) = self.cover(&path, FillRule::Winding, within) {
            self.paint(&cover, &Brush::Solid(color), self.state.mix);
        }
    }

    /// Paints a region given in logical units; `frame` draws only its
    /// edge, so wide and high.
    pub(super) fn region(
        &mut self,
        region: &[[f64; 4]],
        brush: &Brush,
        frame: Option<Point>,
        invert: bool,
    ) {
        if self.quiet {
            return;
        }
        if !self.canvas.spend(16 * region.len() as u64 + 64) {
            return;
        }
        let map = self.map();
        let boxes = boxes_in(region, &map);
        let Some(mut cover) = self.canvas.cover_boxes(&boxes) else {
            return;
        };
        if let Some((w, h)) = frame {
            let side = |v: f64, k: f64| ((v * k).abs().round() as i32).max(1);
            let (w, h) = (side(w, map.a.hypot(map.b)), side(h, map.c.hypot(map.d)));
            match self.canvas.frame(cover, w, h) {
                Some(edge) => cover = edge,
                None => return,
            }
        }
        // Inverting is what the sixth way does with a white pen.
        if invert {
            self.paint(&cover, &Brush::Solid(WHITE), 7);
        } else {
            self.paint(&cover, brush, self.state.mix);
        }
    }

    /// Fills boxes with colours that run across or down them, or
    /// triangles with ones that run between their corners.
    pub(super) fn gradient(&mut self, corners: &[(Point, Color)], down: Option<bool>) {
        if self.quiet {
            return;
        }
        let map = self.map();
        let at: Vec<Point> = corners.iter().map(|(p, _)| map.apply(*p)).collect();
        let within = self.state.shown.area;
        let clip = self.state.shown.clone();
        let blend = |shares: &[f64]| -> Color {
            let mut out = [0.; 4];
            for ((_, c), share) in corners.iter().zip(shares) {
                for (o, c) in out.iter_mut().zip(c) {
                    *o += f64::from(*c) * share;
                }
            }
            out.map(|v| v.round() as u8)
        };
        match (down, &at[..], corners) {
            (Some(down), [_, _], [(p, _), (q, _)]) => {
                let path = map.path(&box_path([
                    p.0.min(q.0),
                    p.1.min(q.1),
                    p.0.max(q.0),
                    p.1.max(q.1),
                ]));
                let (Some(cover), Some(back)) =
                    (self.cover(&path, FillRule::Winding, within), map.inverse())
                else {
                    return;
                };
                let ink = |x: i32, y: i32| {
                    let at = back.apply((f64::from(x) + 0.5, f64::from(y) + 0.5));
                    let share = if down {
                        (at.1 - p.1) / (q.1 - p.1)
                    } else {
                        (at.0 - p.0) / (q.0 - p.0)
                    };
                    let share = if share.is_nan() {
                        0.
                    } else {
                        share.clamp(0., 1.)
                    };
                    blend(&[1. - share, share])
                };
                self.canvas.paint(&cover, &clip, &Ink::Each(&ink), 20);
            }
            (None, &[a, b, c], _) => {
                let path = [
                    Segment::Move(a),
                    Segment::Line(b),
                    Segment::Line(c),
                    Segment::Close,
                ];
                let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
                let Some(path) = path_of(&path).filter(|_| area.abs() > 1e-6) else {
                    return;
                };
                let Some(mut cover) = self.canvas.cover(&path, FillRule::Winding, within) else {
                    return;
                };
                // Whole pixels, so that no seam shows between two.
                for share in cover.data.iter_mut().flatten() {
                    *share = if *share >= 127 { 255 } else { 0 };
                }
                let ink = |x: i32, y: i32| {
                    let p = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let side =
                        |a: Point, b: Point| (b.0 - a.0) * (p.1 - a.1) - (p.0 - a.0) * (b.1 - a.1);
                    let part = |v: f64| (v / area).clamp(0., 1.);
                    let (u, v) = (part(side(b, c)), part(side(c, a)));
                    blend(&[u, v, (1. - u - v).max(0.)])
                };
                self.canvas.paint(&cover, &clip, &Ink::Each(&ink), 20);
            }
            _ => {}
        }
    }

    // ---- Bitmaps -----------------------------------------------------------

    /// Puts part of a bitmap (left, top, width and height, which may be
    /// under zero to turn it over) on the parallelogram whose top left,
    /// top right and bottom left corners are given in logical units.
    /// Without a bitmap only the brush and what is there are mixed.
    pub(super) fn image(
        &mut self,
        map: Option<(&Bitmap, [f64; 4])>,
        corners: [Point; 3],
        put: &Put,
    ) {
        if self.quiet {
            return;
        }
        let [p, q, r] = corners.map(|c| self.map().apply(c));
        let path = [
            Segment::Move(p),
            Segment::Line(q),
            Segment::Line((q.0 + r.0 - p.0, q.1 + r.1 - p.1)),
            Segment::Line(r),
            Segment::Close,
        ];
        let within = self.state.shown.area;
        let Some(cover) = self.cover(&path, FillRule::Winding, within) else {
            return;
        };
        let sampler = match map {
            Some((map, src)) => match sampler(map, src, [p, q, r]) {
                Some(sampler) => Some(sampler),
                None => return,
            },
            None => None,
        };
        let each = sampler
            .as_ref()
            .map_or(0, |s| 4 + 6 * u64::from(s.across * s.down));
        let look = |x: i32, y: i32| sampler.as_ref().map_or(BLACK, |s| s.at(x, y));
        let clip = self.state.shown.clone();
        match *put {
            Put::Rop(0xaa) => {}
            Put::Rop(0xf0) => {
                let brush = self.state.brush.clone();
                self.paint(&cover, &brush, COPY_PEN);
            }
            Put::Rop(0xcc) => {
                let ink = |x: i32, y: i32| {
                    let [r, g, b, _] = look(x, y);
                    [r, g, b, 255]
                };
                self.canvas.paint(&cover, &clip, &Ink::Each(&ink), each);
            }
            // Black and white, whatever is there.
            Put::Rop(rop @ (0 | 0xff)) => {
                self.canvas
                    .paint(&cover, &clip, &Ink::Solid([rop, rop, rop, 255]), 0);
            }
            Put::Rop(rop) => {
                let brush = self.brush_at(&self.state.brush);
                let ink = |x: i32, y: i32, under: [u8; 3]| {
                    let [pr, pg, pb, _] = brush(x, y);
                    let [r, g, b, _] = look(x, y);
                    mix3(rop, [pr, pg, pb], [r, g, b], under)
                };
                self.canvas
                    .paint(&cover, &clip, &Ink::Mixed(&ink), each + 30);
            }
            Put::Blend { alpha, own } => {
                let ink = |x: i32, y: i32| {
                    let [r, g, b, a] = look(x, y);
                    let a = if own { a } else { 255 };
                    [r, g, b, (u32::from(a) * u32::from(alpha) / 255) as u8]
                };
                self.canvas.paint(&cover, &clip, &Ink::Each(&ink), each);
            }
            Put::But(key) => {
                let ink = |x: i32, y: i32| {
                    let [r, g, b, _] = look(x, y);
                    [r, g, b, if [r, g, b] == key { 0 } else { 255 }]
                };
                self.canvas.paint(&cover, &clip, &Ink::Each(&ink), each);
            }
        }
    }

    // ---- Text --------------------------------------------------------------

    /// Sets a line of text at a point, or at the current one if the
    /// alignment says so. `steps` are the widths the file gives each
    /// letter.
    pub(super) fn text(&mut self, line: &Line) {
        if self.quiet && self.open.is_none() && self.state.align & 1 == 0 {
            return;
        }
        let count = match &line.text {
            Text::Chars(text) => text.len(),
            Text::Ids(ids) => ids.len(),
        };
        // The fonts are asked for it first.
        if !self.canvas.spend(200 * count as u64 + 4000) {
            return;
        }
        let font = self.state.font.clone();
        let look = self.letters.look(&font.family, font.bold, font.italic);
        let letters = match &line.text {
            Text::Chars(text) => {
                let text: Vec<char> = if font.charset == 2 {
                    text.iter().map(|c| symbol(*c)).collect()
                } else {
                    text.clone()
                };
                self.letters
                    .set(&text, &font.family, font.bold, font.italic)
            }
            Text::Ids(ids) => self
                .letters
                .numbered(ids, &font.family, font.bold, font.italic)
                .unwrap_or_default(),
        };
        let s = &self.state;
        // The letters' size, in logical units down.
        let size = match font.height {
            h if h < 0. => -h,
            h if h > 0. => h / (look.ascent + look.descent).max(0.1),
            _ => 12. / self.page().d.abs().max(1e-9),
        };
        let page = self.page();
        let mut wide = if font.width == 0. {
            1.
        } else {
            font.width.abs() / (look.mean * size).max(1e-9)
        };
        if font.width == 0. && !s.advanced && page.a != 0. {
            // The device's own fonts are as wide as they are high, however
            // the window is stretched.
            wide *= (page.d / page.a).abs();
        }
        let steps: Vec<f64> = letters
            .iter()
            .enumerate()
            .map(|(i, letter)| match line.steps.get(i) {
                Some(step) => *step,
                None => {
                    let gap = if matches!(&line.text, Text::Chars(t) if t.get(i) == Some(&' ')) {
                        s.justify.0 / s.justify.1.max(1.)
                    } else {
                        0.
                    };
                    letter.advance * size * wide + s.extra + gap
                }
            })
            .collect();
        let whole: f64 = steps.iter().sum();
        let at = if s.align & 1 != 0 { s.at } else { line.at };
        let back = match s.align & 6 {
            2 => -whole,
            6 => -whole / 2.,
            _ => 0.,
        };
        // GDI places slanted lines by how far the font reaches, which
        // was measured; Excel plays the newer kind of file otherwise.
        let (ascent, descent) = if self.older && font.turn % 90. != 0. {
            look.reach
        } else {
            (look.ascent, look.descent)
        };
        let (ascent, descent) = (ascent * size, descent * size);
        let down = match s.align & 24 {
            0 => ascent,
            8 => -descent,
            _ => 0.,
        };
        // Upright whichever way the window counts.
        let upright = Affine::scale(page.a.signum(), page.d.signum());
        let turn = Affine::translate(back, down)
            .then(Affine::rotate(-font.turn))
            .then(upright);
        let map = linear(self.map());
        let origin = self.map().apply(at);
        let place = turn.then(map).then(Affine::translate(origin.0, origin.1));

        // The ground: the box the file gives, and the line's own.
        let shown = self.state.shown.clone();
        if let Some(rect) = line.rect.filter(|_| !self.quiet) {
            let path = self.map().path(&box_path(rect));
            if line.fill_rect
                && let Some(cover) = self.cover(&path, FillRule::Winding, shown.area)
            {
                let ground = Brush::Solid(self.state.ground);
                self.paint(&cover, &ground, COPY_PEN);
            }
            if line.cut {
                let whole = self.canvas.whole();
                let cover = self.cover(&path, FillRule::Winding, whole);
                self.state.shown = self.canvas.clip_with(&shown, cover, Combine::And);
            }
        }
        if self.state.opaque && !self.quiet && self.open.is_none() && !letters.is_empty() {
            let path = place.path(&box_path([0., -ascent, whole, descent]));
            let within = self.state.shown.area;
            if let Some(cover) = self.cover(&path, FillRule::Winding, within) {
                let ground = Brush::Solid(self.state.ground);
                self.paint(&cover, &ground, COPY_PEN);
            }
        }

        let ink = Brush::Solid(self.state.text_color);
        let mut x = 0.;
        for (i, (letter, step)) in letters.iter().zip(&steps).enumerate() {
            let up = line.rises.get(i).copied().unwrap_or(0.);
            self.letter(
                letter,
                Affine::scale(size * wide, size)
                    .then(Affine::translate(x, -up))
                    .then(place),
                &ink,
            );
            x += step;
            if self.canvas.is_spent() {
                break;
            }
        }
        for (on, (over, thick)) in [(font.underline, look.under), (font.strike, look.strike)] {
            if on && !letters.is_empty() {
                let (top, thick) = (-over * size, thick * size);
                let path = place.path(&box_path([0., top - thick / 2., whole, top + thick / 2.]));
                self.fill_or_add(&path, &ink);
            }
        }
        self.state.shown = shown;
        if self.state.align & 1 != 0 {
            let on = match self.state.align & 6 {
                0 => whole,
                2 => -whole,
                _ => 0.,
            };
            let (dx, dy) = Affine::rotate(-font.turn).then(upright).apply((on, 0.));
            self.state.at = (at.0 + dx, at.1 + dy);
        }
    }

    /// Draws a letter, its size one, where `place` puts it.
    pub(super) fn letter(&mut self, letter: &Letter, place: Affine, ink: &Brush) {
        let Some(outline) = self.letters.outline(letter) else {
            return;
        };
        if !self.canvas.spend(8 * outline.len() as u64 + 64) {
            return;
        }
        let lean = Affine {
            c: if letter.italic { -0.2 } else { 0. },
            ..Affine::IDENTITY
        };
        let path = lean.then(place).path(&outline);
        self.fill_or_add(&path, ink);
    }

    fn fill_or_add(&mut self, path: &[Segment], ink: &Brush) {
        if let Some(open) = &mut self.open {
            if open.len() + path.len() <= LONGEST {
                open.extend_from_slice(path);
            }
            return;
        }
        if self.quiet {
            return;
        }
        let within = self.state.shown.area;
        if let Some(cover) = self.cover(path, FillRule::Winding, within) {
            self.paint(&cover, ink, COPY_PEN);
        }
    }
}

/// A line of text as a record gives it.
pub(super) struct Line {
    pub(super) at: Point,
    pub(super) text: Text,
    pub(super) steps: Vec<f64>,
    /// How far over the line each letter stands.
    pub(super) rises: Vec<f64>,
    pub(super) rect: Option<[f64; 4]>,
    pub(super) fill_rect: bool,
    pub(super) cut: bool,
}

pub(super) enum Text {
    Chars(Vec<char>),
    /// The letters' numbers in the font.
    Ids(Vec<u16>),
}

/// Fonts of symbols keep their letters past the end of the others.
fn symbol(c: char) -> char {
    match c as u32 {
        v @ 0x20..=0xff => char::from_u32(0xf000 + v).unwrap_or(c),
        _ => c,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arc {
    Open,
    Chord,
    Pie,
    /// Joined to the current point, which moves to its end.
    On,
}

fn sampler<'b>(
    map: &'b Bitmap,
    [x, y, w, h]: [f64; 4],
    [p, q, r]: [Point; 3],
) -> Option<Sampler<'b>> {
    let limit = |from: f64, by: f64, most: i32| {
        let (a, b) = (from.min(from + by), from.max(from + by));
        let a = (a.floor() as i32).clamp(0, most);
        (a, (b.ceil() as i32).clamp(0, most))
    };
    let (l, right) = limit(x, w, map.width);
    let (t, foot) = limit(y, h, map.height);
    if right <= l || foot <= t {
        return None;
    }
    // From shares of the parallelogram to pixels, and back to dots.
    let place = Affine {
        a: q.0 - p.0,
        b: q.1 - p.1,
        c: r.0 - p.0,
        d: r.1 - p.1,
        e: p.0,
        f: p.1,
    };
    let back = place
        .inverse()?
        .then(Affine::scale(w, h))
        .then(Affine::translate(x, y));
    let count = |v: f64| {
        // A little reduced is still taken by the dot.
        if v < 1.3 { 1 } else { v.ceil().min(8.) as u32 }
    };
    Some(Sampler {
        map,
        within: [l, t, right, foot],
        across: count(back.a.hypot(back.b)),
        down: count(back.c.hypot(back.d)),
        back,
    })
}

pub(super) fn box_path([l, t, r, b]: [f64; 4]) -> [Segment; 5] {
    [
        Segment::Move((l, t)),
        Segment::Line((r, t)),
        Segment::Line((r, b)),
        Segment::Line((l, b)),
        Segment::Close,
    ]
}

fn boxes_in(region: &[[f64; 4]], map: &Affine) -> Vec<Box4> {
    region
        .iter()
        .map(|&[l, t, r, b]| {
            let (p, q) = (map.apply((l, t)), map.apply((r, b)));
            snapped([p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)])
        })
        .collect()
}

fn push_steps(path: &mut Vec<Segment>, points: &[Point], curves: bool, map: &Affine) {
    if curves {
        for &[p, q, r] in points.as_chunks::<3>().0 {
            path.push(Segment::Cubic(map.apply(p), map.apply(q), map.apply(r)));
        }
    } else {
        path.extend(points.iter().map(|p| Segment::Line(map.apply(*p))));
    }
}

/// A part of the ellipse in a box, from an angle on, with the clock where
/// `sweep` is over zero.
pub(super) fn arc_path([l, t, r, b]: [f64; 4], start: f64, sweep: f64) -> Vec<Segment> {
    let (cx, cy, rx, ry) = ((l + r) / 2., (t + b) / 2., (r - l) / 2., (b - t) / 2.);
    let pieces = (sweep.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
        .ceil()
        .clamp(1., 64.) as u32;
    let each = sweep / f64::from(pieces);
    let k = 4. / 3. * (each / 4.).tan();
    let at = |a: f64, dx: f64, dy: f64| (cx + rx * (a.cos() + dx), cy + ry * (a.sin() + dy));
    let mut out = vec![Segment::Move(at(start, 0., 0.))];
    for i in 0..pieces {
        let a = start + each * f64::from(i);
        let e = a + each;
        out.push(Segment::Cubic(
            at(a, -k * a.sin(), k * a.cos()),
            at(e, k * e.sin(), -k * e.cos()),
            at(e, 0., 0.),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with a little work left, and how many times `draw` can be
    /// done on it.
    fn times(size: u32, draw: &dyn Fn(&mut Player)) -> usize {
        let canvas = Canvas::new(size, size).unwrap();
        let mut player = Player::new(canvas, Affine::IDENTITY, 1., FontBook::system());
        player.canvas.leave(20_000_000);
        (0..100_000)
            .take_while(|_| {
                draw(&mut player);
                !player.canvas.is_spent()
            })
            .count()
    }

    #[test]
    fn what_costs_much_is_counted_where_nothing_shows() {
        let far = 1e9;
        let curve = times(50, &|p| p.ellipse([-far, -far, far, far]));
        assert!(curve < 200, "{curve}");
        // Off the page.
        let points: Vec<Point> = (0..50_000).map(|i| (far, f64::from(i))).collect();
        let long = times(50, &|p| p.polyline(&points, false));
        assert!(long < 10, "{long}");
        let boxes = vec![[far, far, far + 1., far + 1.]; 10_000];
        let region = times(50, &|p| {
            p.region(&boxes, &Brush::Solid(BLACK), None, false);
        });
        assert!(region < 200, "{region}");
        // Lines that cross all the others, again and again.
        let cross: Vec<Point> = (0..5_000)
            .map(|i| (f64::from(i * 7919 % 500), f64::from(i % 2 * 500)))
            .collect();
        let crossed = times(500, &|p| p.figures(&[&cross], false, true));
        assert!(crossed < 10, "{crossed}");
        // And what is ordinary is drawn many times over.
        let line = times(500, &|p| p.polyline(&[(10., 10.), (60., 40.)], false));
        assert!(line > 1_000, "{line}");
    }

    #[test]
    fn an_outline_too_long_to_hold_is_not_made() {
        let canvas = Canvas::new(50, 50).unwrap();
        let mut player = Player::new(canvas, Affine::IDENTITY, 1., FontBook::system());
        let points: Vec<Point> = (0..1_100_000).map(|i| (f64::from(i % 50), 9.)).collect();
        player.polyline(&points[..1_000], false);
        assert!(!player.canvas.is_spent());
        player.polyline(&points, false);
        assert!(player.canvas.is_spent());
    }

    #[test]
    fn a_path_widened_over_and_over_does_not_grow_without_end() {
        let canvas = Canvas::new(50, 50).unwrap();
        let mut player = Player::new(canvas, Affine::IDENTITY, 1., FontBook::system());
        player.begin_path();
        player.polyline(&[(5., 5.), (30., 40.), (9., 12.)], false);
        player.end_path();
        for _ in 0..200 {
            player.widen_path();
        }
        assert!(player.made.len() <= 2 * LONGEST, "{}", player.made.len());
        assert!(player.canvas.is_spent());
    }

    #[test]
    fn raster_operations_are_gdis() {
        let (p, s, d) = ([0xf0; 3], [0xcc; 3], [0xaa; 3]);
        // The number of an operation is what it makes of these three.
        for rop in 0..=255 {
            assert_eq!(mix3(rop, p, s, d), [rop; 3]);
        }
        let pen = [0b1100, 0b1100, 0b1100, 255];
        for mix in 1..=16u32 {
            assert_eq!(mix2(mix, pen, [0b1010; 3])[0] & 15, mix as u8 - 1);
        }
        assert!(uses_source(0xcc) && uses_source(0x88));
        assert!(!uses_source(0xf0) && !uses_source(0x5a) && !uses_source(0x55));
    }
}
