//! The page a metafile is played on: straight pixels, painted through the
//! coverage tiny-skia works out for a path, a clip, and one of the ways
//! GDI mixes what is drawn with what is there.

use std::cell::Cell;
use std::rc::Rc;

use tiny_skia::{FillRule, Mask, Path, PathSegment, Transform};

use crate::raster::{CHORDS, fillable, is_far};

/// Pixels from left, top to right, bottom, the last two outside.
pub(super) type Box4 = [i32; 4];

pub(super) fn meet(a: Box4, b: Box4) -> Box4 {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

fn is_empty(b: Box4) -> bool {
    b[2] <= b[0] || b[3] <= b[1]
}

/// How much of each pixel of a box is painted; all of it without `data`.
pub(super) struct Cover {
    area: Box4,
    pub(super) data: Option<Vec<u8>>,
}

/// Where painting shows: a box, and in it as much as the mask says (one
/// byte for every pixel of the page).
#[derive(Clone)]
pub(super) struct Clip {
    pub(super) area: Box4,
    mask: Option<Rc<Shown>>,
}

struct Shown {
    parts: Vec<u8>,
    _held: Held,
}

/// The bytes a file may still keep in bitmaps and clips at once: it can
/// make many of a few bytes each that take a great many here.
#[derive(Clone)]
pub(super) struct Room(Rc<Cell<u64>>);

/// Bytes taken of a [`Room`], given back when dropped.
pub(super) struct Held(Room, u64);

impl Room {
    fn take(&self, bytes: u64) -> Option<Held> {
        self.0.set(self.0.get().checked_sub(bytes)?);
        Some(Held(self.clone(), bytes))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let room = &self.0.0;
        room.set(room.get() + self.1);
    }
}

/// How a region joins the clip, by the numbers GDI gives the ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Combine {
    And,
    Or,
    Xor,
    Diff,
    Copy,
}

impl Combine {
    pub(super) fn from_gdi(mode: u32) -> Option<Self> {
        Some(match mode {
            1 => Self::And,
            2 => Self::Or,
            3 => Self::Xor,
            4 => Self::Diff,
            5 => Self::Copy,
            _ => return None,
        })
    }
}

/// What is painted, by the pixel.
pub(super) enum Ink<'a> {
    /// Red, green, blue and opacity.
    Solid([u8; 4]),
    Each(&'a dyn Fn(i32, i32) -> [u8; 4]),
    /// What becomes of the colour that is there. A pixel nothing was
    /// painted on counts as white, and stays bare if it comes out white.
    Mixed(&'a dyn Fn(i32, i32, [u8; 3]) -> [u8; 3]),
}

pub(super) struct Canvas {
    pub(super) width: i32,
    pub(super) height: i32,
    /// Colours multiplied by their opacity.
    pixels: Vec<[u8; 4]>,
    /// Pixels it may still go over: a file can ask for more than anybody
    /// would wait for.
    work: u64,
    room: Room,
}

/// A second or two of it, whatever the page's size: a small one costs less for
/// each thing drawn, and a drawing of many lines has as many on it. The
/// pictures of a full screen that Office programs write take a thirtieth
/// of it.
const WORK: u64 = 500_000_000;

/// The most a file keeps in bitmaps and clips at once: sixteen of the
/// largest clips, and the largest bitmap twice over.
const ROOM: u64 = 1 << 29;

impl Canvas {
    /// A bare page; `None` if it would be empty or too large.
    pub(super) fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return None;
        }
        let count = u64::from(width) * u64::from(height);
        if count > 1 << 26 {
            return None;
        }
        Some(Self {
            width: width as i32,
            height: height as i32,
            pixels: vec![[0; 4]; count as usize],
            work: WORK,
            room: Room(Rc::new(Cell::new(ROOM))),
        })
    }

    pub(super) fn into_pixels(self) -> Vec<[u8; 4]> {
        self.pixels
    }

    pub(super) fn whole(&self) -> Box4 {
        [0, 0, self.width, self.height]
    }

    pub(super) fn no_clip(&self) -> Clip {
        Clip {
            area: self.whole(),
            mask: None,
        }
    }

    /// Whether so many pixels' work may still be done, and counts it.
    pub(super) fn spend(&mut self, pixels: u64) -> bool {
        match self.work.checked_sub(pixels) {
            Some(left) => {
                self.work = left;
                true
            }
            None => {
                self.work = 0;
                false
            }
        }
    }

    /// Room for so many bytes that stay, until what is given back goes.
    /// Without it the picture is given up, as when its work is spent.
    pub(super) fn hold(&mut self, bytes: u64) -> Option<Held> {
        let held = self.room.take(bytes);
        if held.is_none() {
            self.work = 0;
        }
        held
    }

    pub(super) fn is_spent(&self) -> bool {
        self.work == 0
    }

    /// What of the box `within` the path covers.
    pub(super) fn cover(&mut self, path: &Path, rule: FillRule, within: Box4) -> Option<Cover> {
        // Its own length counts wherever it lies.
        if !self.spend(8 * path.len() as u64 + 64) {
            return None;
        }
        let b = path.bounds();
        // A cast stops at the ends of the range.
        let area = meet(
            [
                (b.left().floor() as i32).saturating_sub(1),
                (b.top().floor() as i32).saturating_sub(1),
                (b.right().ceil() as i32).saturating_add(1),
                (b.bottom().ceil() as i32).saturating_add(1),
            ],
            meet(within, self.whole()),
        );
        if is_empty(area) {
            return None;
        }
        let (w, h) = ((area[2] - area[0]) as u32, (area[3] - area[1]) as u32);
        let edges = edge_work(path, area[1] as f32, area[3] as f32);
        if !self.spend(2 * (u64::from(w) * u64::from(h) + edges) + 256) {
            return None;
        }
        let mut mask = Mask::new(w, h)?;
        let to = Transform::from_translate(-area[0] as f32, -area[1] as f32);
        if is_far(path, to) {
            let is_curve =
                |s: &PathSegment| matches!(s, PathSegment::CubicTo(..) | PathSegment::QuadTo(..));
            let curves = path.segments().filter(is_curve).count() as u64;
            let lines = path.len() as u64 + curves * u64::from(CHORDS);
            if !self.spend(100 * lines) {
                return None;
            }
        }
        let (path, to) = fillable(path, to, (w, h))?;
        mask.fill_path(&path, rule, true, to);
        Some(Cover {
            area,
            data: Some(mask.data().to_vec()),
        })
    }

    /// A whole box.
    pub(super) fn cover_box(&mut self, area: Box4, within: Box4) -> Option<Cover> {
        let area = meet(area, meet(within, self.whole()));
        if is_empty(area) {
            return None;
        }
        let size = (area[2] - area[0]) as u64 * (area[3] - area[1]) as u64;
        self.spend(size + 64).then_some(Cover { area, data: None })
    }

    /// Several boxes as one, which a region is.
    pub(super) fn cover_boxes(&mut self, boxes: &[Box4]) -> Option<Cover> {
        if !self.spend(16 * boxes.len() as u64 + 64) {
            return None;
        }
        let boxes: Vec<Box4> = boxes
            .iter()
            .map(|b| meet(*b, self.whole()))
            .filter(|b| !is_empty(*b))
            .collect();
        let area = boxes.iter().copied().reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })?;
        if boxes.len() == 1 {
            return self.cover_box(area, area);
        }
        let w = (area[2] - area[0]) as usize;
        let size = w * (area[3] - area[1]) as usize;
        if !self.spend(size as u64) {
            return None;
        }
        let mut data = vec![0; size];
        for b in boxes {
            if !self.spend((b[2] - b[0]) as u64 * (b[3] - b[1]) as u64 + 16) {
                return None;
            }
            for y in b[1]..b[3] {
                let row = (y - area[1]) as usize * w;
                data[row + (b[0] - area[0]) as usize..row + (b[2] - area[0]) as usize].fill(255);
            }
        }
        Some(Cover {
            area,
            data: Some(data),
        })
    }

    /// The edge of what is covered, `across` pixels wide at its sides and
    /// `down` at its top and foot.
    pub(super) fn frame(&mut self, cover: Cover, across: i32, down: i32) -> Option<Cover> {
        let [l, t, r, b] = cover.area;
        let (w, h) = ((r - l) as usize, (b - t) as usize);
        if !self.spend(4 * (w * h) as u64) {
            return None;
        }
        let data = cover.data.unwrap_or_else(|| vec![255; w * h]);
        // How far the nearest pixel outside is, along each row and column.
        let mut inner = vec![true; w * h];
        let mut run = |start: usize, step: usize, count: usize, least: i32| {
            for back in [false, true] {
                let mut far = 0;
                for i in 0..count {
                    let i = if back { count - 1 - i } else { i };
                    let at = start + i * step;
                    far = if data[at] >= 128 { far + 1 } else { 0 };
                    if far <= least {
                        inner[at] = false;
                    }
                }
            }
        };
        for y in 0..h {
            run(y * w, 1, w, across);
        }
        for x in 0..w {
            run(x, w, h, down);
        }
        let data = data
            .iter()
            .zip(&inner)
            .map(|(c, inner)| if *inner { 0 } else { *c })
            .collect();
        Some(Cover {
            area: cover.area,
            data: Some(data),
        })
    }

    /// The clip with a region (`None` for one with nothing in it) joined.
    pub(super) fn clip_with(&mut self, clip: &Clip, cover: Option<Cover>, how: Combine) -> Clip {
        let nothing = Clip {
            area: [0; 4],
            mask: None,
        };
        let Some(cover) = cover else {
            return match how {
                Combine::And | Combine::Copy => nothing,
                _ => clip.clone(),
            };
        };
        // Boxes stay boxes.
        if cover.data.is_none() {
            match how {
                Combine::Copy => {
                    return Clip {
                        area: cover.area,
                        mask: None,
                    };
                }
                Combine::And => {
                    let area = meet(clip.area, cover.area);
                    return if is_empty(area) {
                        nothing
                    } else {
                        Clip {
                            area,
                            mask: clip.mask.clone(),
                        }
                    };
                }
                _ => {}
            }
        }
        let count = self.pixels.len() as u64;
        if !self.spend(4 * count + 64) {
            return nothing;
        }
        let Some(held) = self.hold(count) else {
            return nothing;
        };
        let mut mask = vec![0; self.pixels.len()];
        let mut area = [i32::MAX, i32::MAX, 0, 0];
        for y in 0..self.height {
            for x in 0..self.width {
                let (a, b) = (
                    u32::from(clip.at(x, y, self.width)),
                    u32::from(cover.at(x, y)),
                );
                let out = match how {
                    Combine::And => a * b / 255,
                    Combine::Or => a.max(b),
                    Combine::Xor => a.abs_diff(b),
                    Combine::Diff => a * (255 - b) / 255,
                    Combine::Copy => b,
                };
                if out > 0 {
                    mask[(y * self.width + x) as usize] = out as u8;
                    area = [
                        area[0].min(x),
                        area[1].min(y),
                        area[2].max(x + 1),
                        area[3].max(y + 1),
                    ];
                }
            }
        }
        if is_empty(area) {
            return nothing;
        }
        Clip {
            area,
            mask: Some(Rc::new(Shown {
                parts: mask,
                _held: held,
            })),
        }
    }

    /// What a clip lets show, as something to paint or join.
    pub(super) fn cover_of(&mut self, clip: &Clip) -> Option<Cover> {
        let area = clip.area;
        if clip.mask.is_none() || is_empty(area) {
            return self.cover_box(area, area);
        }
        let size = (area[2] - area[0]) as u64 * (area[3] - area[1]) as u64;
        if !self.spend(4 * size + 64) {
            return None;
        }
        let width = self.width;
        let data = (area[1]..area[3])
            .flat_map(|y| (area[0]..area[2]).map(move |x| clip.at(x, y, width)))
            .collect();
        Some(Cover {
            area,
            data: Some(data),
        })
    }

    /// Where both clips show.
    pub(super) fn clip_meet(&mut self, a: &Clip, b: &Clip) -> Clip {
        let area = meet(a.area, b.area);
        let mask = match (&a.mask, &b.mask) {
            (Some(a), Some(b)) if !Rc::ptr_eq(a, b) => {
                let count = a.parts.len() as u64;
                let held = self.spend(2 * count + 64).then(|| self.hold(count));
                let Some(Some(held)) = held else {
                    return Clip {
                        area: [0; 4],
                        mask: None,
                    };
                };
                let both = a.parts.iter().zip(&b.parts);
                Some(Rc::new(Shown {
                    parts: both
                        .map(|(a, b)| (u32::from(*a) * u32::from(*b) / 255) as u8)
                        .collect(),
                    _held: held,
                }))
            }
            (a, b) => a.clone().or(b.clone()),
        };
        Clip { area, mask }
    }

    /// The clip moved across and down.
    pub(super) fn clip_moved(&mut self, clip: &Clip, dx: i32, dy: i32) -> Clip {
        let [l, t, r, b] = clip.area;
        let area = meet(
            [
                l.saturating_add(dx),
                t.saturating_add(dy),
                r.saturating_add(dx),
                b.saturating_add(dy),
            ],
            self.whole(),
        );
        let Some(old) = clip.mask.as_ref().filter(|_| !is_empty(area)) else {
            return Clip { area, mask: None };
        };
        let count = old.parts.len() as u64;
        let held = self.spend(2 * count + 64).then(|| self.hold(count));
        let Some(Some(held)) = held else {
            return Clip {
                area: [0; 4],
                mask: None,
            };
        };
        let mut mask = vec![0; old.parts.len()];
        for y in area[1]..area[3] {
            for x in area[0]..area[2] {
                mask[(y * self.width + x) as usize] =
                    old.parts[((y - dy) * self.width + x - dx) as usize];
            }
        }
        Clip {
            area,
            mask: Some(Rc::new(Shown {
                parts: mask,
                _held: held,
            })),
        }
    }

    /// Paints what is covered. `each` is what it costs to work out the
    /// colour of a pixel, against that of putting one down.
    pub(super) fn paint(&mut self, cover: &Cover, clip: &Clip, ink: &Ink, each: u64) {
        let area = meet(cover.area, clip.area);
        if is_empty(area) {
            return;
        }
        let size = (area[2] - area[0]) as u64 * (area[3] - area[1]) as u64;
        if !self.spend(size * (each + 2)) {
            return;
        }
        for y in area[1]..area[3] {
            for x in area[0]..area[2] {
                let mut part = u32::from(cover.at(x, y));
                if let Some(mask) = &clip.mask {
                    part = part * u32::from(mask.parts[(y * self.width + x) as usize]) / 255;
                }
                if part == 0 {
                    continue;
                }
                let pixel = &mut self.pixels[(y * self.width + x) as usize];
                let color = match ink {
                    Ink::Solid(color) => *color,
                    Ink::Each(at) => at(x, y),
                    Ink::Mixed(mix) => {
                        let bare = 255 - pixel[3];
                        let under = [pixel[0] + bare, pixel[1] + bare, pixel[2] + bare];
                        let out = mix(x, y, under);
                        if out == under {
                            continue;
                        }
                        [out[0], out[1], out[2], 255]
                    }
                };
                over(pixel, color, part);
            }
        }
    }
}

/// What it costs to find which pixels a path covers from `top` to `foot`:
/// each of its edges is followed down the rows it crosses, four times a
/// row, and put in its place among the others there.
pub(crate) fn edge_work(path: &Path, top: f32, foot: f32) -> u64 {
    use tiny_skia::PathSegment::{Close, CubicTo, LineTo, MoveTo, QuadTo};
    let rows = |a: f32, b: f32| f64::from((a.max(b).min(foot) - a.min(b).max(top)).max(0.));
    let (mut start, mut now, mut sum) = (0f32, 0f32, 0f64);
    for s in path.segments() {
        match s {
            MoveTo(p) => {
                sum += rows(now, start);
                (start, now) = (p.y, p.y);
            }
            LineTo(p) => {
                sum += rows(now, p.y);
                now = p.y;
            }
            QuadTo(p, q) => {
                sum += rows(now, p.y) + rows(p.y, q.y);
                now = q.y;
            }
            CubicTo(p, q, r) => {
                sum += rows(now, p.y) + rows(p.y, q.y) + rows(q.y, r.y);
                now = r.y;
            }
            Close => {
                sum += rows(now, start);
                now = start;
            }
        }
    }
    sum += rows(now, start);
    let beside = sum / f64::from((foot - top).max(1.));
    (16. * sum + path.len() as f64 * (24. + 4. * beside)) as u64
}

/// Puts `color`, `part` in 255 of it, over a pixel.
fn over(pixel: &mut [u8; 4], color: [u8; 4], part: u32) {
    let alpha = u32::from(color[3]) * part;
    if alpha == 255 * 255 {
        *pixel = color;
        return;
    }
    let rest = 255 * 255 - alpha;
    let mut out = [0; 4];
    for (i, out) in out.iter_mut().enumerate() {
        let part = if i == 3 { 255 } else { u32::from(color[i]) };
        *out = ((part * alpha + u32::from(pixel[i]) * rest + 32512) / (255 * 255)) as u8;
    }
    // Rounding never leaves a colour above its opacity.
    let most = out[3];
    out[..3].iter_mut().for_each(|c| *c = (*c).min(most));
    *pixel = out;
}

impl Cover {
    fn at(&self, x: i32, y: i32) -> u8 {
        let [l, t, r, b] = self.area;
        if x < l || y < t || x >= r || y >= b {
            return 0;
        }
        match &self.data {
            Some(data) => data[((y - t) * (r - l) + x - l) as usize],
            None => 255,
        }
    }
}

impl Clip {
    fn at(&self, x: i32, y: i32, width: i32) -> u8 {
        let [l, t, r, b] = self.area;
        if x < l || y < t || x >= r || y >= b {
            return 0;
        }
        self.mask
            .as_ref()
            .map_or(255, |mask| mask.parts[(y * width + x) as usize])
    }
}

#[cfg(test)]
impl Canvas {
    /// Leaves so much work to do, for a test to see it spent.
    pub(super) fn leave(&mut self, work: u64) {
        self.work = work;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_file_keeps_is_limited_all_together() {
        let mut canvas = Canvas::new(10, 10).unwrap();
        let half = canvas.hold(ROOM / 2).unwrap();
        let other = canvas.hold(ROOM / 2).unwrap();
        drop(other);
        let other = canvas.hold(ROOM / 2);
        assert!(other.is_some(), "what is let go of can be had again");
        assert!(!canvas.is_spent());
        assert!(canvas.hold(1).is_none());
        assert!(canvas.is_spent(), "the picture is given up");
        drop(half);
    }

    #[test]
    fn clips_kept_by_saved_states_are_counted() {
        let mut canvas = Canvas::new(4096, 4096).unwrap();
        let mut kept = Vec::new();
        for i in 0..100 {
            let boxes = [[i, 0, i + 9, 9], [i, 20, i + 9, 29]];
            let cover = canvas.cover_boxes(&boxes);
            let bare = canvas.no_clip();
            // Only the room is looked at here.
            canvas.leave(WORK);
            kept.push(canvas.clip_with(&bare, cover, Combine::And));
            if canvas.is_spent() {
                break;
            }
        }
        assert_eq!(kept.len() as u64, ROOM / (4096 * 4096) + 1);
    }
}
