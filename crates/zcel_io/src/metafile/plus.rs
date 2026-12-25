//! The newer records an enhanced metafile carries in its comments
//! ([MS-EMFPLUS]), as GDI+ writes them: places as real numbers, colours
//! with opacity, gradients. A file of both kinds says everything twice,
//! and hands over to the older records in places (`GetDC`), text mostly.
//! Where it asks for something of the newer kind zcel does not know, its
//! older records are played instead; a file with nothing but newer ones
//! is drawn without it.

use std::collections::HashMap;
use std::rc::Rc;

use tiny_skia::FillRule;
use zcel_core::shape::mark::{Affine, Cap, Join, Point, Segment};

use super::Bytes;
use super::canvas::{Canvas, Clip, Combine, Cover};
use super::dib::Bitmap;
use super::player::{Brush, Color, Dash, Pen, Player, Put, State, arc_path, box_path};
use super::text::Letter;

/// How deep the parts of a region may lie in one another.
const DEEPEST: u32 = 32;
/// How many states a file may have saved at once.
const SAVED: usize = 4096;
/// The largest object put together from several records.
const LARGEST: usize = 1 << 28;

#[derive(Clone)]
pub(super) struct Gradient {
    /// From the brush's plane to the drawing's.
    place: Affine,
    left: f64,
    width: f64,
    stops: Vec<(f64, Color)>,
    /// What follows the end: 0 the start again, 1 back again, 4 no more.
    wrap: u32,
    /// Colours mix as light does, not as their numbers.
    light: bool,
}

impl Gradient {
    fn at(&self, u: f64) -> Color {
        let u = (u - self.left) / self.width;
        let u = match self.wrap {
            4 => u.clamp(0., 1.),
            0 | 2 => u.rem_euclid(1.),
            _ => {
                let v = u.rem_euclid(2.);
                if v > 1. { 2. - v } else { v }
            }
        };
        let after = self.stops.partition_point(|(at, _)| *at < u);
        let (Some(b), a) = (
            self.stops.get(after).or(self.stops.last()),
            self.stops.get(after.saturating_sub(1)),
        ) else {
            return [0; 4];
        };
        let a = a.unwrap_or(b);
        let share = ((u - a.0) / (b.0 - a.0).max(1e-9)).clamp(0., 1.);
        std::array::from_fn(|i| mixed(a.1[i], b.1[i], share, self.light && i < 3))
    }
}

/// A number between two of a colour's, as light mixes or as they are.
fn mixed(a: u8, b: u8, share: f64, in_light: bool) -> u8 {
    let (a, b) = (f64::from(a) / 255., f64::from(b) / 255.);
    let mix = |a: f64, b: f64| a + (b - a) * share;
    let v = if in_light {
        numbered(mix(light(a), light(b)))
    } else {
        mix(a, b)
    };
    (v * 255.).round() as u8
}

/// How much light a colour's number, 0 to 1, stands for.
fn light(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// And the number for so much.
fn numbered(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}

#[derive(Clone)]
enum Paint {
    Plain(Brush),
    Gradient(Rc<Gradient>),
}

struct Stroke {
    pen: Pen,
    unit: u32,
    paint: Paint,
}

struct Face {
    family: String,
    size: f64,
    unit: u32,
    style: u32,
}

#[derive(Default)]
struct Format {
    flags: u32,
    align: u32,
    line_align: u32,
    /// Space before and after a line, as shares of the letters' size.
    margins: (f64, f64),
}

#[derive(Clone)]
enum Region {
    Rect([f64; 4]),
    Path(Rc<Vec<Segment>>),
    Empty,
    Whole,
    Join(u32, Rc<(Region, Region)>),
}

#[derive(Clone)]
enum Object {
    Paint(Paint),
    Stroke(Rc<Stroke>),
    Path(Rc<Vec<Segment>>),
    Region(Region),
    Image(Rc<Bitmap>),
    Face(Rc<Face>),
    Format(Rc<Format>),
}

pub(super) struct Plus {
    /// The older records draw until the next of the newer.
    pub(super) hands_over: bool,
    objects: HashMap<u8, Object>,
    /// One that comes in several records: its number, kind and so much of
    /// it.
    pending: Option<(u16, Vec<u8>)>,
    /// The state the newer records draw with; the older have their own.
    state: Option<State>,
    saved: HashMap<u32, (State, Affine, Affine)>,
    world: Affine,
    page: Affine,
    dpi: Point,
}

/// The records of a comment: kind, flags and what they say.
fn records(part: &[u8]) -> impl Iterator<Item = (u16, u16, Bytes<'_>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let head = Bytes(part.get(at..)?);
        let (kind, flags) = (head.u16(0)?, head.u16(2)?);
        let (size, data) = (head.u32(4)? as usize, head.u32(8)? as usize);
        if size < 12 {
            return None;
        }
        let data = head.slice(12, data.min(size - 12))?;
        at += size;
        Some((kind, flags, Bytes(data)))
    })
}

impl Plus {
    /// `None` when the file's older records are to be played: it has no
    /// newer ones, or has both and asks for what zcel does not know.
    pub(super) fn new(parts: &[&[u8]], canvas: &mut Canvas) -> Option<Self> {
        let (0x4001, flags, _) = records(parts.first()?).next()? else {
            return None;
        };
        let plus = Self {
            hands_over: false,
            objects: HashMap::new(),
            pending: None,
            state: None,
            saved: HashMap::new(),
            world: Affine::IDENTITY,
            page: Affine::IDENTITY,
            dpi: (96., 96.),
        };
        let both = flags & 1 != 0;
        if both && !knows(parts, canvas) {
            return None;
        }
        Some(plus)
    }

    pub(super) fn play(&mut self, part: &[u8], player: &mut Player) {
        self.hands_over = false;
        let mut own = self.state.take().unwrap_or_else(|| {
            let mut state = player.state.clone();
            state.map_mode = 1;
            state.window.0 = (0., 0.);
            state.viewport.0 = (0., 0.);
            state.advanced = true;
            state
        });
        std::mem::swap(&mut player.state, &mut own);
        for (kind, flags, r) in records(part) {
            if player.canvas.is_spent() {
                break;
            }
            player.state.world = self.world.then(self.page);
            // One that says too little draws nothing.
            let _ = self.one(kind, flags, &r, player);
        }
        std::mem::swap(&mut player.state, &mut own);
        self.state = Some(own);
    }

    /// The paint a record names, or gives as a colour.
    fn paint_of(&self, flags: u16, brush: u32) -> Option<Paint> {
        if flags & 0x8000 != 0 {
            return Some(Paint::Plain(Brush::Solid(argb(brush))));
        }
        match self.objects.get(&(brush as u8))? {
            Object::Paint(paint) => Some(paint.clone()),
            _ => None,
        }
    }

    fn path(&self, number: u16) -> Option<Rc<Vec<Segment>>> {
        match self.objects.get(&(number as u8))? {
            Object::Path(path) => Some(path.clone()),
            _ => None,
        }
    }

    fn fill(&self, player: &mut Player, path: &[Segment], paint: &Paint, winding: bool) {
        // One object may be drawn by many records.
        if !player.canvas.spend(8 * path.len() as u64 + 64) {
            return;
        }
        let path = player.map().path(path);
        let within = player.shown_area();
        let rule = if winding {
            FillRule::Winding
        } else {
            FillRule::EvenOdd
        };
        if let Some(cover) = player.cover(&path, rule, within) {
            self.put(player, &cover, paint);
        }
    }

    fn put(&self, player: &mut Player, cover: &Cover, paint: &Paint) {
        match paint {
            Paint::Plain(brush) => player.paint(cover, brush, super::player::COPY_PEN),
            Paint::Gradient(gradient) => {
                let Some(back) = gradient.place.then(player.map()).inverse() else {
                    return;
                };
                let at = |x: i32, y: i32| {
                    gradient.at(back.apply((f64::from(x) + 0.5, f64::from(y) + 0.5)).0)
                };
                // Light is worked out by powers.
                player.paint_each(cover, &at, if gradient.light { 60 } else { 12 });
            }
        }
    }

    fn stroke(&self, player: &mut Player, path: &[Segment], pen: u8) {
        let Some(Object::Stroke(stroke)) = self.objects.get(&pen) else {
            return;
        };
        if !player.canvas.spend(8 * path.len() as u64 + 64) {
            return;
        }
        let map = player.map();
        let of_pen = if stroke.unit == 0 {
            map
        } else {
            let (x, y) = self.unit(stroke.unit);
            Affine::scale(x, y).then(player.to_canvas)
        };
        let path = map.path(path);
        let within = player.shown_area();
        let flat = Affine {
            e: 0.,
            f: 0.,
            ..of_pen
        };
        if let Some(line) = player.outline_by(&path, &stroke.pen, flat)
            && let Some(cover) = player.canvas.cover(&line, FillRule::Winding, within)
        {
            self.put(player, &cover, &stroke.paint);
        }
    }

    /// The device's units to one of the page's.
    fn unit(&self, unit: u32) -> Point {
        let per_inch = match unit {
            3 => 72.,
            4 => 1.,
            5 => 300.,
            6 => 25.4,
            _ => return (1., 1.),
        };
        (self.dpi.0 / per_inch, self.dpi.1 / per_inch)
    }

    /// Joins `new` to the clip, which `how` counts as GDI+ does.
    fn clip(&self, player: &mut Player, new: &Clip, how: u16) {
        let old = player.own_clip().clone();
        let clip = join(player, &old, new, u32::from(how));
        player.set_clip(clip);
    }

    fn region(&self, player: &mut Player, region: &Region, depth: u32) -> Clip {
        let bare = player.canvas.no_clip();
        let length = match region {
            Region::Path(path) => path.len() as u64,
            _ => 0,
        };
        if !player.canvas.spend(8 * length + 64) {
            return bare;
        }
        let cover = match region {
            Region::Whole => return bare,
            Region::Empty => None,
            Region::Rect(rect) => {
                let path = player.map().path(&box_path(*rect));
                let whole = player.canvas.whole();
                player.cover(&path, FillRule::Winding, whole)
            }
            Region::Path(path) => {
                let path = player.map().path(path);
                let whole = player.canvas.whole();
                player.cover(&path, FillRule::EvenOdd, whole)
            }
            Region::Join(how, parts) => {
                if depth > DEEPEST {
                    return bare;
                }
                let a = self.region(player, &parts.0, depth + 1);
                let b = self.region(player, &parts.1, depth + 1);
                return join(player, &a, &b, *how);
            }
        };
        player.canvas.clip_with(&bare, cover, Combine::Copy)
    }

    fn one(&mut self, kind: u16, flags: u16, r: &Bytes, player: &mut Player) -> Option<()> {
        let small = flags & 0x4000 != 0;
        let id = flags as u8;
        match kind {
            0x4001 => {
                let dpi = (f64::from(r.u32(8)?), f64::from(r.u32(12)?));
                if dpi.0 > 0. && dpi.1 > 0. {
                    self.dpi = dpi;
                }
            }
            0x4004 => self.hands_over = true,
            0x4008 => {
                if let Some(Some(whole)) = gather(&mut self.pending, flags, r) {
                    let (object, _) = object(flags >> 8 & 0x7f, &whole, &mut player.canvas, false)?;
                    self.objects.insert(id, object);
                }
            }

            // Shapes.
            0x4009 => {
                let paint = Paint::Plain(Brush::Solid(argb(r.u32(0)?)));
                let cover = {
                    let area = player.shown_area();
                    player.canvas.cover_box(area, area)?
                };
                self.put(player, &cover, &paint);
            }
            0x400a => {
                let paint = self.paint_of(flags, r.u32(0)?)?;
                for rect in rects(r, 8, r.u32(4)?, small) {
                    self.fill(player, &box_path(rect), &paint, true);
                }
            }
            0x400b => {
                for rect in rects(r, 4, r.u32(0)?, small) {
                    self.stroke(player, &box_path(rect), id);
                }
            }
            0x400c => {
                let paint = self.paint_of(flags, r.u32(0)?)?;
                let path = lines(&points(r, 8, r.u32(4)?, flags).0, true);
                self.fill(player, &path, &paint, false);
            }
            0x400d => {
                let path = lines(&points(r, 4, r.u32(0)?, flags).0, flags & 0x2000 != 0);
                self.stroke(player, &path, id);
            }
            0x400e | 0x400f => {
                let filled = kind == 0x400e;
                let rect = rect(r, if filled { 4 } else { 0 }, small)?;
                let mut path = arc_path(rect, 0., std::f64::consts::TAU);
                path.push(Segment::Close);
                if filled {
                    let paint = self.paint_of(flags, r.u32(0)?)?;
                    self.fill(player, &path, &paint, true);
                } else {
                    self.stroke(player, &path, id);
                }
            }
            0x4010..=0x4012 => {
                let at = if kind == 0x4010 { 4 } else { 0 };
                let (start, sweep) = (r.real(at)?, r.real(at + 4)?.clamp(-360., 360.));
                let rect = rect(r, at + 8, small)?;
                let (rx, ry) = ((rect[2] - rect[0]) / 2., (rect[3] - rect[1]) / 2.);
                // Angles are those seen, and not of the circle stretched.
                let seen = |degrees: f64| {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let turns = (degrees / 360.).floor();
                    let angle = (sin / ry.max(1e-9)).atan2(cos / rx.max(1e-9));
                    let turn = std::f64::consts::TAU;
                    angle.rem_euclid(turn) + turns * turn
                };
                let from = seen(start);
                let by = if sweep.abs() >= 360. {
                    std::f64::consts::TAU
                } else {
                    seen(start + sweep) - from
                };
                let mut path = arc_path(rect, from, by);
                if kind != 0x4012 {
                    let middle = ((rect[0] + rect[2]) / 2., (rect[1] + rect[3]) / 2.);
                    path.extend([Segment::Line(middle), Segment::Close]);
                }
                if kind == 0x4010 {
                    let paint = self.paint_of(flags, r.u32(0)?)?;
                    self.fill(player, &path, &paint, true);
                } else {
                    self.stroke(player, &path, id);
                }
            }
            0x4013 => {
                let paint = self.paint_of(flags, r.u32(0)?)?;
                let Object::Region(region) = self.objects.get(&id)?.clone() else {
                    return None;
                };
                let region = self.region(player, &region, 0);
                let cover = player.canvas.cover_of(&region)?;
                self.put(player, &cover, &paint);
            }
            0x4014 => {
                let paint = self.paint_of(flags, r.u32(0)?)?;
                let path = self.path(flags)?;
                self.fill(player, &path, &paint, false);
            }
            0x4015 => {
                let path = self.path(flags)?;
                self.stroke(player, &path, r.u32(0)? as u8);
            }
            0x4016..=0x4018 => {
                // Curves through points, near enough as lines.
                let at = match kind {
                    0x4016 | 0x4018 => 8,
                    _ => 4,
                };
                let at = if kind == 0x4018 { at + 8 } else { at };
                let path = lines(&points(r, at + 4, r.u32(at)?, flags).0, kind != 0x4018);
                if kind == 0x4016 {
                    let paint = self.paint_of(flags, r.u32(0)?)?;
                    self.fill(player, &path, &paint, false);
                } else {
                    self.stroke(player, &path, id);
                }
            }
            0x4019 => {
                let at = points(r, 4, r.u32(0)?, flags).0;
                let (first, rest) = at.split_first()?;
                let mut path = vec![Segment::Move(*first)];
                for &[p, q, r] in rest.as_chunks::<3>().0 {
                    path.push(Segment::Cubic(p, q, r));
                }
                self.stroke(player, &path, id);
            }

            // Images.
            0x401a | 0x401b => {
                let Object::Image(map) = self.objects.get(&id)?.clone() else {
                    return None;
                };
                let [l, t, right, foot] = rect(r, 8, false)?;
                let corners = if kind == 0x401a {
                    let [l, t, right, foot] = rect(r, 24, small)?;
                    [(l, t), (right, t), (l, foot)]
                } else {
                    let at = points(r, 28, r.u32(24)?, flags).0;
                    [*at.first()?, *at.get(1)?, *at.get(2)?]
                };
                player.image(
                    Some((&map, [l, t, right - l, foot - t])),
                    corners,
                    &Put::Blend {
                        alpha: 255,
                        own: true,
                    },
                );
            }

            // Text.
            0x401c => {
                let ink = self.ink(flags, r.u32(0)?)?;
                let format = match self.objects.get(&(r.u32(4)? as u8)) {
                    Some(Object::Format(format)) => format.clone(),
                    _ => Rc::new(Format {
                        margins: (1. / 6., 1. / 6.),
                        ..Format::default()
                    }),
                };
                let count = (r.u32(8)? as usize).checked_mul(2)?;
                let text = super::wide(r.slice(28, count)?, &[]).0;
                let Object::Face(face) = self.objects.get(&id)?.clone() else {
                    return None;
                };
                self.string(player, &text, &face, &format, rect(r, 12, false)?, &ink);
            }
            0x4036 => {
                let ink = self.ink(flags, r.u32(0)?)?;
                let Object::Face(face) = self.objects.get(&id)?.clone() else {
                    return None;
                };
                let options = r.u32(4)?;
                let count = r.u32(12)? as usize;
                let units = r.slice(16, count.checked_mul(2)?)?;
                let places = 16 + units.len().next_multiple_of(4);
                let size = face.size * self.size_of(&face).1;
                let (bold, italic) = (face.style & 1 != 0, face.style & 2 != 0);
                let letters = if options & 1 != 0 {
                    let text = super::wide(units, &[]).0;
                    player.letters.set(&text, &face.family, bold, italic)
                } else {
                    let ids: Vec<u16> = units
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|u| u16::from_le_bytes(*u))
                        .collect();
                    player.letters.numbered(&ids, &face.family, bold, italic)?
                };
                let own = if r.u32(8)? != 0 {
                    r.matrix(places + count * 8).unwrap_or(Affine::IDENTITY)
                } else {
                    Affine::IDENTITY
                };
                let map = own.then(player.map());
                let mut along = 0.;
                for (i, letter) in letters.iter().enumerate() {
                    let at = if options & 4 != 0 {
                        // Only the first place is given.
                        let (x, y) = r.real_point(places)?;
                        (x + along, y)
                    } else {
                        r.real_point(places + i * 8)?
                    };
                    along += letter.advance * size;
                    let place = Affine::scale(size, size)
                        .then(Affine::translate(at.0, at.1))
                        .then(map);
                    player.letter(letter, place, &ink);
                }
            }

            // State.
            0x401d => player.state.brush_origin = r.point(0)?,
            0x4025 | 0x4028 => self.save(r.u32(0)?, player),
            0x4026 | 0x4029 => {
                let which = r.u32(0)?;
                let (state, world, page) = self.saved.remove(&which)?;
                (player.state, self.world, self.page) = (state, world, page);
            }
            0x4027 => {
                let (to, from) = (rect(r, 0, false)?, rect(r, 16, false)?);
                self.save(r.u32(32)?, player);
                let share = |a: f64, b: f64| if b == 0. { 1. } else { a / b };
                let fit = Affine::translate(-from[0], -from[1])
                    .then(Affine::scale(
                        share(to[2] - to[0], from[2] - from[0]),
                        share(to[3] - to[1], from[3] - from[1]),
                    ))
                    .then(Affine::translate(to[0], to[1]));
                self.page = fit.then(self.world).then(self.page);
                self.world = Affine::IDENTITY;
            }
            0x402a => self.world = r.matrix(0)?,
            0x402b => self.world = Affine::IDENTITY,
            0x402c => self.turn(r.matrix(0)?, flags),
            0x402d => {
                let (x, y) = r.real_point(0)?;
                self.turn(Affine::translate(x, y), flags);
            }
            0x402e => {
                let (x, y) = r.real_point(0)?;
                self.turn(Affine::scale(x, y), flags);
            }
            0x402f => self.turn(Affine::rotate(r.real(0)?), flags),
            0x4030 => {
                let (scale, unit) = (r.real(0)?, self.unit(u32::from(flags & 0xff)));
                self.page = Affine::scale(unit.0 * scale, unit.1 * scale);
            }
            0x4031 => player.clip_none(),
            0x4032 => {
                let new = Region::Rect(rect(r, 0, false)?);
                let new = self.region(player, &new, 0);
                self.clip(player, &new, flags >> 8 & 15);
            }
            0x4033 => {
                let new = Region::Path(self.path(flags)?);
                let new = self.region(player, &new, 0);
                self.clip(player, &new, flags >> 8 & 15);
            }
            0x4034 => {
                let Object::Region(new) = self.objects.get(&id)?.clone() else {
                    return None;
                };
                let new = self.region(player, &new, 0);
                self.clip(player, &new, flags >> 8 & 15);
            }
            0x4035 => player.offset_clip(r.real_point(0)?),
            _ => {}
        }
        Some(())
    }

    fn save(&mut self, which: u32, player: &Player) {
        if self.saved.len() < SAVED {
            self.saved
                .insert(which, (player.state.clone(), self.world, self.page));
        }
    }

    /// Puts a transform before the world's, or after it if the flag says.
    fn turn(&mut self, by: Affine, flags: u16) {
        self.world = if flags & 0x2000 != 0 {
            self.world.then(by)
        } else {
            by.then(self.world)
        };
    }

    /// Text is drawn in one colour.
    fn ink(&self, flags: u16, brush: u32) -> Option<Brush> {
        Some(match self.paint_of(flags, brush)? {
            Paint::Plain(brush) => brush,
            Paint::Gradient(gradient) => Brush::Solid(gradient.stops.first()?.1),
        })
    }

    /// The drawing's units to one of a font's size, across and down.
    fn size_of(&self, face: &Face) -> Point {
        match face.unit {
            0 => (1., 1.),
            unit => {
                // The size is on the device, the page's scale apart.
                let (x, y) = self.unit(unit);
                let share = |v: f64, page: f64| if page == 0. { 1. } else { v / page };
                (share(x, self.page.a), share(y, self.page.d))
            }
        }
    }

    /// Sets text in a box, breaking its lines at spaces.
    fn string(
        &self,
        player: &mut Player,
        text: &[char],
        face: &Face,
        format: &Format,
        [l, t, right, foot]: [f64; 4],
        ink: &Brush,
    ) {
        let (bold, italic) = (face.style & 1 != 0, face.style & 2 != 0);
        let size = face.size * self.size_of(face).1;
        let look = player.letters.look(&face.family, bold, italic);
        let room = right - l;
        let (before, after) = (format.margins.0 * size, format.margins.1 * size);
        let wraps = room > 0. && format.flags & 0x1000 == 0;
        let mut rows: Vec<Vec<Letter>> = Vec::new();
        for line in text.split(|c| *c == '\n') {
            let letters = player.letters.set(line, &face.family, bold, italic);
            let mut start = 0;
            let (mut width, mut space) = (before + after, None);
            for i in 0..letters.len() {
                if line[i] == ' ' {
                    space = Some(i);
                }
                width += letters[i].advance * size;
                if wraps && width > room && line[i] != ' ' && i > start {
                    let end = space.filter(|s| *s > start).map_or(i, |s| s + 1);
                    rows.push(letters[start..end].to_vec());
                    start = end;
                    space = None;
                    width = before + after;
                    width += letters[start..=i].iter().map(|l| l.advance).sum::<f64>() * size;
                }
            }
            rows.push(letters[start..].to_vec());
        }
        let high = (look.ascent + look.descent) * size;
        let share = |align: u32| match align {
            1 => 0.5,
            2 => 1.,
            _ => 0.,
        };
        let spare = if foot > t {
            foot - t - high * rows.len() as f64
        } else {
            -high * rows.len() as f64
        };
        let mut y = t + spare * share(format.line_align) + look.ascent * size;
        for row in rows {
            let width: f64 = row.iter().map(|l| l.advance).sum::<f64>() * size;
            let spare = room.max(0.) - before - after - width;
            let mut x = l + before + spare * share(format.align);
            let start = x;
            for letter in &row {
                let place = Affine::scale(size, size)
                    .then(Affine::translate(x, y))
                    .then(player.map());
                player.letter(letter, place, ink);
                x += letter.advance * size;
            }
            for (on, (over, thick)) in [
                (face.style & 4 != 0, look.under),
                (face.style & 8 != 0, look.strike),
            ] {
                if on {
                    let top = y - (over + thick / 2.) * size;
                    let line = box_path([start, top, x, top + thick * size]);
                    self.fill(player, &line, &Paint::Plain(ink.clone()), true);
                }
            }
            y += high;
        }
    }
}

/// Whether zcel knows all that a file's newer records ask for. Images are
/// only looked at, not unpacked.
fn knows(parts: &[&[u8]], canvas: &mut Canvas) -> bool {
    let mut pending = None;
    parts
        .iter()
        .flat_map(|p| records(p))
        .all(|(kind, flags, r)| match kind {
            0x4008 => match gather(&mut pending, flags, &r) {
                Some(whole) => match whole.as_deref() {
                    Some(whole) => {
                        object(flags >> 8 & 0x7f, whole, canvas, true).is_some_and(|(_, sure)| sure)
                    }
                    None => true,
                },
                None => false,
            },
            // Curves through points, effects, and the terminal server's.
            0x4003 | 0x4016..=0x4018 | 0x4037..=0x403a => false,
            // Text is where the older records put it.
            0x401c => false,
            _ => (0x4001..=0x403a).contains(&kind),
        })
}

fn join(player: &mut Player, a: &Clip, b: &Clip, how: u32) -> Clip {
    // The last way is the fourth the other way round.
    let (a, b, how) = match how {
        0 => return b.clone(),
        1 => (a, b, Combine::And),
        2 => (a, b, Combine::Or),
        3 => (a, b, Combine::Xor),
        4 => (a, b, Combine::Diff),
        _ => (b, a, Combine::Diff),
    };
    let cover = player.canvas.cover_of(b);
    player.canvas.clip_with(a, cover, how)
}

/// A colour as GDI+ writes one: opacity highest.
fn argb(v: u32) -> Color {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8]
}

/// Adds a record's part of an object to the parts before it: all of it
/// once it is there, and `None` where the parts are too much.
#[allow(clippy::option_option)]
fn gather(pending: &mut Option<(u16, Vec<u8>)>, flags: u16, r: &Bytes) -> Option<Option<Vec<u8>>> {
    let which = flags & 0x7fff;
    if flags & 0x8000 == 0 {
        // The last part comes as one without the mark.
        return Some(Some(match pending.take() {
            Some((of, mut so_far)) if of == which => {
                so_far.extend_from_slice(r.0);
                so_far
            }
            _ => r.0.to_vec(),
        }));
    }
    let total = r.u32(0)? as usize;
    let part = r.0.get(4..)?;
    let (of, so_far) = pending.get_or_insert_with(|| (which, Vec::new()));
    if *of != which {
        (*of, *so_far) = (which, Vec::new());
    }
    if so_far.len() + part.len() > LARGEST {
        *pending = None;
        return None;
    }
    so_far.extend_from_slice(part);
    if so_far.len() >= total {
        return Some(pending.take().map(|(_, whole)| whole));
    }
    Some(None)
}

/// An object from its data, and whether zcel knows all it says. An image
/// is one dot when only `asked` for that.
fn object(kind: u16, data: &[u8], canvas: &mut Canvas, asked: bool) -> Option<(Object, bool)> {
    let r = Bytes(data);
    Some(match kind {
        1 => {
            let (paint, sure) = brush(data, canvas, asked)?;
            (Object::Paint(paint), sure)
        }
        2 => {
            let (stroke, sure) = pen(&r, canvas, asked)?;
            (Object::Stroke(Rc::new(stroke)), sure)
        }
        3 => (Object::Path(Rc::new(path(data)?)), true),
        4 => {
            let mut at = 8;
            let region = region(&r, &mut at, 0)?;
            (Object::Region(region), true)
        }
        5 => (Object::Image(Rc::new(image(&r, canvas, asked)?)), true),
        6 => {
            let name = r.slice(24, (r.u32(20)? as usize).checked_mul(2)?)?;
            let face = Face {
                size: r.real(4)?,
                unit: r.u32(8)?,
                style: r.u32(12)?,
                family: super::wide(name, &[]).0.into_iter().collect(),
            };
            (Object::Face(Rc::new(face)), true)
        }
        7 => {
            let format = Format {
                flags: r.u32(4)?,
                align: r.u32(12)?,
                line_align: r.u32(16)?,
                margins: (r.real(36)?, r.real(40)?),
            };
            (Object::Format(Rc::new(format)), true)
        }
        // How an image's colours are changed: only its edges, mostly.
        8 => (Object::Format(Rc::default()), true),
        _ => return None,
    })
}

fn brush(data: &[u8], canvas: &mut Canvas, asked: bool) -> Option<(Paint, bool)> {
    let r = Bytes(data);
    let solid = |v: u32| Paint::Plain(Brush::Solid(argb(v)));
    Some(match r.u32(4)? {
        0 => (solid(r.u32(8)?), true),
        1 => {
            // The mean of the two colours, which from afar it is.
            let (ink, ground) = (argb(r.u32(12)?), argb(r.u32(16)?));
            let mean = |i: usize| ((u16::from(ink[i]) + u16::from(ground[i])) / 2) as u8;
            let color = [mean(0), mean(1), mean(2), mean(3)];
            (Paint::Plain(Brush::Solid(color)), false)
        }
        2 => {
            let at = if r.u32(8)? & 2 != 0 { 40 } else { 16 };
            let map = image(&Bytes(data.get(at..)?), canvas, asked)?;
            let brush = Brush::Tile {
                map: Rc::new(map),
                mono: false,
            };
            (Paint::Plain(brush), false)
        }
        3 => (solid(r.u32(16)?), false),
        4 => {
            let (flags, wrap) = (r.u32(8)?, r.u32(12)?);
            let in_light = flags & 0x80 != 0;
            let (left, width) = (r.real(16)?, r.real(24)?);
            let (start, end) = (argb(r.u32(32)?), argb(r.u32(36)?));
            let mut at = 48;
            let mut place = Affine::IDENTITY;
            if flags & 2 != 0 {
                place = r.matrix(at)?;
                at += 24;
            }
            let mut stops = vec![(0., start), (1., end)];
            if flags & (4 | 8 | 16) != 0 {
                let count = r.u32(at)? as usize;
                r.slice(at + 4, count.checked_mul(8)?)?;
                let place_of = |i: usize| r.real(at + 4 + i * 4);
                let value = at + 4 + count * 4;
                stops = (0..count)
                    .map(|i| {
                        let color = if flags & 4 != 0 {
                            argb(r.u32(value + i * 4)?)
                        } else {
                            let share = r.real(value + i * 4)?.clamp(0., 1.);
                            std::array::from_fn(|k| {
                                mixed(start[k], end[k], share, in_light && k < 3)
                            })
                        };
                        Some((place_of(i)?, color))
                    })
                    .collect::<Option<_>>()?;
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            if width == 0. || stops.is_empty() {
                return None;
            }
            let gradient = Gradient {
                place,
                left,
                width,
                stops,
                wrap,
                light: in_light,
            };
            (Paint::Gradient(Rc::new(gradient)), flags & 24 != 24)
        }
        _ => return None,
    })
}

fn pen(r: &Bytes, canvas: &mut Canvas, asked: bool) -> Option<(Stroke, bool)> {
    let (flags, unit) = (r.u32(8)?, r.u32(12)?);
    let width = r.real(16)?.abs();
    let mut at = 20;
    let mut take = |on: u32, size: usize| -> Option<usize> {
        (flags & on != 0).then(|| {
            let here = at;
            at += size;
            here
        })
    };
    let mut sure = true;
    let transform = take(1, 24);
    let start = take(2, 4).and_then(|p| r.u32(p)).unwrap_or(0);
    let end = take(4, 4).and_then(|p| r.u32(p)).unwrap_or(0);
    let join = take(8, 4).and_then(|p| r.u32(p)).unwrap_or(0);
    take(0x10, 4);
    let style = take(0x20, 4).and_then(|p| r.u32(p)).unwrap_or(0);
    let dash_cap = take(0x40, 4).and_then(|p| r.u32(p)).unwrap_or(0);
    take(0x80, 4);
    let mut own_dash = Vec::new();
    if let Some(p) = take(0x100, 4) {
        let count = r.u32(p)? as usize;
        r.slice(p + 4, count.checked_mul(4)?)?;
        own_dash = (0..count.min(64))
            .filter_map(|i| r.real(p + 4 + i * 4))
            .map(|v| v.abs() * width)
            .collect();
        at += count * 4;
    }
    if flags & 0x200 != 0 {
        sure = r.u32(at)? == 0;
        at += 4;
    }
    if flags & 0x400 != 0 {
        sure = false;
        at = at.checked_add(4 + (r.u32(at)? as usize).checked_mul(4)?)?;
    }
    for on in [0x800, 0x1000] {
        if flags & on != 0 {
            sure = false;
            at = at.checked_add(4 + r.u32(at)? as usize)?;
        }
    }
    let (paint, known) = brush(r.0.get(at..)?, canvas, asked)?;
    // Dashes of its own may come without a style.
    let dashed = style != 0 || !own_dash.is_empty();
    let cap = match if dashed { dash_cap } else { start } {
        1 => Cap::Square,
        2 => Cap::Round,
        _ => Cap::Flat,
    };
    sure &= transform.is_none() && known && start <= 2 && end <= 2;
    let pen = Pen {
        brush: Brush::None,
        width,
        dash: match style {
            1 => Dash::Widths(&[3, 1]),
            2 => Dash::Widths(&[1, 1]),
            3 => Dash::Widths(&[3, 1, 1, 1]),
            4 => Dash::Widths(&[3, 1, 1, 1, 1, 1]),
            _ => Dash::None,
        },
        own_dash: own_dash.into(),
        early: true,
        cap,
        join: match join {
            1 => Join::Bevel,
            2 => Join::Round,
            _ => Join::Miter,
        },
    };
    Some((Stroke { pen, unit, paint }, sure))
}

fn path(data: &[u8]) -> Option<Vec<Segment>> {
    let r = Bytes(data);
    let (count, flags) = (r.u32(4)?, r.u32(8)?);
    let (points, mut at) = points(&r, 12, count, flags as u16);
    let mut kinds = Vec::with_capacity(points.len());
    while kinds.len() < points.len() {
        if flags & 0x1000 != 0 {
            // So many of one kind.
            let (run, kind) = (r.u8(at)?, r.u8(at + 1)?);
            let count = usize::from(run & 0x3f).max(1);
            kinds.extend(std::iter::repeat_n(kind, count));
            at += 2;
        } else {
            kinds.push(r.u8(at)?);
            at += 1;
        }
    }
    let mut out = Vec::with_capacity(points.len());
    let mut i = 0;
    while i < points.len() {
        let mut last = i;
        match kinds[i] & 7 {
            3 if i + 2 < points.len() => {
                last = i + 2;
                out.push(Segment::Cubic(points[i], points[i + 1], points[last]));
            }
            1 => out.push(Segment::Line(points[i])),
            _ => out.push(Segment::Move(points[i])),
        }
        if kinds[last] & 0x80 != 0 {
            out.push(Segment::Close);
        }
        i = last + 1;
    }
    if !matches!(out.first(), None | Some(Segment::Move(_))) {
        return None;
    }
    Some(out)
}

/// A region's tree, each part before the two it is made of.
fn region(r: &Bytes, at: &mut usize, depth: u32) -> Option<Region> {
    let kind = r.u32(*at)?;
    *at += 4;
    Some(match kind {
        1..=5 if depth < DEEPEST => {
            let a = region(r, at, depth + 1)?;
            let b = region(r, at, depth + 1)?;
            Region::Join(kind, Rc::new((a, b)))
        }
        0x1000_0000 => {
            let rect = rect(r, *at, false)?;
            *at += 16;
            Region::Rect(rect)
        }
        0x1000_0001 => {
            let size = r.u32(*at)? as usize;
            let data = r.slice(*at + 4, size)?;
            *at += 4 + size;
            Region::Path(Rc::new(path(data)?))
        }
        0x1000_0002 => Region::Empty,
        0x1000_0003 => Region::Whole,
        _ => return None,
    })
}

fn image(r: &Bytes, canvas: &mut Canvas, asked: bool) -> Option<Bitmap> {
    if r.u32(4)? != 1 {
        return None;
    }
    let (width, height) = (r.i32(8)?, r.i32(12)?);
    let stride = r.i32(16)?.unsigned_abs() as usize;
    let (format, packed) = (r.u32(20)?, r.u32(24)?);
    let bits = r.0.get(28..)?;
    if asked {
        if packed == 1 {
            Bitmap::packed_size(bits)?;
        } else if !matches!(format, 0x21808 | 0x22009 | 0x26200a | 0xe200b) {
            return None;
        }
        return Bitmap::made(1, 1, canvas);
    }
    if packed == 1 {
        return Bitmap::packed(bits, canvas);
    }
    let mut out = Bitmap::made(width, height, canvas)?;
    let rows = out.rgba.chunks_mut(width as usize);
    for (row, line) in rows.zip(bits.chunks(stride.max(1))) {
        let line = Bytes(line);
        for (x, dot) in row.iter_mut().enumerate() {
            let read = match format {
                // Blue, green and red; and opacity, or nothing.
                0x21808 => line.slice(x * 3, 3).map(|b| [b[2], b[1], b[0], 255]),
                0x22009 => line.array(x * 4).map(|[b, g, r, _]| [r, g, b, 255]),
                0x26200a => line.array(x * 4).map(|[b, g, r, a]| [r, g, b, a]),
                0xe200b => line.array(x * 4).map(|[b, g, r, a]| {
                    let part = |v: u8| (u32::from(v) * 255 / u32::from(a.max(1))).min(255) as u8;
                    [part(r), part(g), part(b), a]
                }),
                _ => return None,
            };
            let Some(read) = read else {
                break;
            };
            *dot = read;
        }
    }
    Some(out)
}

/// A box given by its corner and its size.
fn rect(r: &Bytes, at: usize, small: bool) -> Option<[f64; 4]> {
    let ((l, t), (w, h)) = if small {
        (r.short_point(at)?, r.short_point(at + 4)?)
    } else {
        (r.real_point(at)?, r.real_point(at + 8)?)
    };
    Some([l, t, l + w, t + h])
}

fn rects(r: &Bytes, at: usize, count: u32, small: bool) -> Vec<[f64; 4]> {
    let each = if small { 8 } else { 16 };
    (0..count as usize)
        .map_while(|i| rect(r, at + i * each, small))
        .collect()
}

/// Points as the flags say they are written, and where they end.
fn points(r: &Bytes, at: usize, count: u32, flags: u16) -> (Vec<Point>, usize) {
    let mut out = Vec::new();
    let mut at = at;
    let mut now = (0., 0.);
    for _ in 0..count {
        let point = if flags & 0x800 != 0 {
            // Each by how far it is from the one before.
            let mut step = || {
                let first = r.u8(at)?;
                if first & 0x80 == 0 {
                    at += 1;
                    Some(f64::from((first << 1).cast_signed() >> 1))
                } else {
                    let v = u16::from_be_bytes([first, r.u8(at + 1)?]);
                    at += 2;
                    Some(f64::from((v << 1).cast_signed() >> 1))
                }
            };
            step().zip(step()).map(|(x, y)| {
                now = (now.0 + x, now.1 + y);
                now
            })
        } else if flags & 0x4000 != 0 {
            at += 4;
            r.short_point(at - 4)
        } else {
            at += 8;
            r.real_point(at - 8)
        };
        let Some(point) = point else {
            break;
        };
        out.push(point);
    }
    (out, at)
}

fn lines(points: &[Point], closed: bool) -> Vec<Segment> {
    let mut out: Vec<Segment> = points.iter().map(|p| Segment::Line(*p)).collect();
    if let Some(first) = points.first() {
        out[0] = Segment::Move(*first);
        if closed {
            out.push(Segment::Close);
        }
    }
    out
}
