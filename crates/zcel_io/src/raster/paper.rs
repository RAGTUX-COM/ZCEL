//! A printed page as dots, for a printer: the items of a page's layout
//! painted at the printer's own resolution, a band at a time, and each band
//! given as the smallest bitmap that holds what is on it.
//!
//! Nothing is asked of a printer's driver but to put a bitmap on the paper,
//! so letters, clips and transparency come out as in the PDF, in the same
//! faces. Edges are not softened: a laser printer makes a grey dot out of
//! black specks, and a letter whose edge is grey prints ragged where one
//! that is black or white prints sharp. Windows does the same with letters
//! it draws on a printer.
//!
//! A page of A4 at 600 dots to the inch has 35 million of them. Bands keep
//! that out of memory, and since most sheets are a few plain colours, a
//! bitmap of two takes a bit a dot, of sixteen four, of 256 eight.

use tiny_skia::{Pixmap, PixmapPaint, Transform};
use zcel_core::print::{Item, PageLayout, Rect};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::mark::{Affine, Cap, Join, Mark, Paint, Point, Segment, bounds};

use super::decodes::Decodes;
use super::{Canvas, Raster, ScreenDots};
use crate::pdf::{EFFECT_DOTS, FontBook, dots_drawn};

/// The dots to the inch that are enough. A printer that has twice as many,
/// across or down, gets each dot painted as several of its own, but never
/// fewer than these: small letters without soft edges need them.
const ENOUGH: u32 = 600;

/// How much larger than the paper a page may be, for sizes rounded each in
/// its own way, before it is made to fit.
const NEARLY: f64 = 1.02;

/// The lines of a band.
const BAND: u32 = 256;

const WHITE: u32 = 0xff_ffff;

/// What a printer says of the page it is about to print, in its own dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    /// To the inch, across and down.
    pub dots: (u32, u32),
    /// The part of the paper it can print on.
    pub area: (u32, u32),
    /// Where that part starts, from the paper's top left corner.
    pub from: (u32, u32),
    /// The whole paper, as it lies for this page; 0 when it does not say.
    pub paper: (u32, u32),
}

/// `v` to the whole dot nearest to it, a half always up: `f64::round` takes
/// a half away from zero, and so another way in a band that starts below it.
fn nearest(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A part of a page as a bitmap in the form Windows calls a DIB: rows from
/// the foot up, each filled to four bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// Where it goes and how large, in the printer's dots from the start of
    /// the part it can print on.
    pub at: (u32, u32),
    pub covers: (u32, u32),
    pub width: u32,
    pub height: u32,
    /// Bits to a dot: 1, 4 or 8 of a place in `palette`, or 24 of colour,
    /// blue first.
    pub bits: u16,
    /// `0xRRGGBB` each.
    pub palette: Vec<u32>,
    pub rows: Vec<u8>,
}

impl Tile {
    /// The bytes of a row.
    fn stride(width: u32, bits: u16) -> usize {
        (width as usize * usize::from(bits)).div_ceil(32) * 4
    }

    /// The colour of a dot, counted from its top left corner.
    pub fn color(&self, x: u32, y: u32) -> u32 {
        let row = (self.height - 1 - y) as usize * Self::stride(self.width, self.bits);
        let x = x as usize;
        let place = |bits: usize| {
            let byte = self.rows[row + x * bits / 8];
            let shift = 8 - bits - x * bits % 8;
            self.palette[usize::from(byte >> shift) & ((1 << bits) - 1)]
        };
        match self.bits {
            24 => {
                let at = row + x * 3;
                let [b, g, r] = [0, 1, 2].map(|i| u32::from(self.rows[at + i]));
                r << 16 | g << 8 | b
            }
            bits => place(usize::from(bits)),
        }
    }
}

/// What a page is painted from, in points.
enum Thing {
    Box {
        sides: [f64; 4],
        color: u32,
    },
    /// A level or upright line by its middle: at least a dot thick.
    Line {
        from: Point,
        to: Point,
        width: f64,
        color: u32,
    },
    Marks {
        marks: Vec<Mark>,
        /// From the marks' pixels to the page.
        place: Affine,
        /// The points of one of their pixels.
        scale: f64,
        clip: Option<[f64; 4]>,
        /// What they reach, cut to `clip`.
        reach: [f64; 4],
    },
}

/// Paints `page` for `device` and gives the bitmaps that make it to `each`,
/// from the top down; where the page is white there are none. Stops with
/// what `each` fails with.
pub fn page_tiles<E>(
    page: &PageLayout,
    device: &Device,
    fonts: &FontBook,
    each: &mut dyn FnMut(Tile) -> Result<(), E>,
) -> Result<(), E> {
    // How many of the printer's dots one painted is, across and down.
    let several = |dots: u32| (dots / ENOUGH).max(1);
    let square = (several(device.dots.0), several(device.dots.1));
    let part = |v: (u32, u32)| {
        let of = |v: u32, square: u32| f64::from(v) / f64::from(square);
        (of(v.0, square.0), of(v.1, square.1))
    };
    let area = (device.area.0 / square.0, device.area.1 / square.1);
    if area.0 == 0 {
        return Ok(());
    }
    let (dots, from) = (part(device.dots), part(device.from));
    let fit = fit(page, device);
    let to_dots = Affine::scale(dots.0 / 72. * fit, dots.1 / 72. * fit)
        .then(Affine::translate(-from.0, -from.1));
    let things = things(page, fonts);
    let marks = things.iter().filter_map(|t| match t {
        Thing::Marks { marks, .. } => Some(marks.as_slice()),
        _ => None,
    });
    let mut decodes = Decodes::for_dots(marks.map(super::decodes::largest).max().unwrap_or(0));
    let mut top = 0;
    while top < area.1 {
        let height = BAND.min(area.1 - top);
        let Some(mut band) = Pixmap::new(area.0, height) else {
            return Ok(());
        };
        band.fill(tiny_skia::Color::WHITE);
        let mut painter = Painter {
            band,
            to_band: to_dots.then(Affine::translate(0., -f64::from(top))),
            top,
            fonts,
            decodes: &mut decodes,
        };
        for thing in &things {
            painter.paint(thing);
        }
        if let Some(mut tile) = tile(&painter.band) {
            tile.at.1 += top;
            tile.at = (tile.at.0 * square.0, tile.at.1 * square.1);
            tile.covers = (tile.width * square.0, tile.height * square.1);
            each(tile)?;
        }
        top += height;
    }
    Ok(())
}

/// What a page is made smaller by when the printer's paper is not the one
/// it was laid out for: a driver without that one takes another and says
/// nothing, and what lies beyond its edge would be lost.
fn fit(page: &PageLayout, device: &Device) -> f64 {
    let share = |paper: u32, dots: u32, page: f32| {
        let has = f64::from(paper) / f64::from(dots.max(1)) * 72.;
        let share = has / f64::from(page);
        if paper == 0 || share * NEARLY >= 1. {
            1.
        } else {
            share
        }
    };
    let across = share(device.paper.0, device.dots.0, page.width);
    across.min(share(device.paper.1, device.dots.1, page.height))
}

struct Painter<'a> {
    band: Pixmap,
    to_band: Affine,
    top: u32,
    fonts: &'a FontBook,
    decodes: &'a mut Decodes,
}

impl Painter<'_> {
    /// The sides of a box of the page in the band's dots, not cut to it.
    fn sides(&self, [l, t, r, b]: [f64; 4]) -> [f64; 4] {
        let ((l, t), (r, b)) = (self.to_band.apply((l, t)), self.to_band.apply((r, b)));
        [l, t, r, b]
    }

    /// The part of whole dots in the band, as left, top, right and bottom.
    fn within(&self, [l, t, r, b]: [f64; 4]) -> Option<[u32; 4]> {
        let side = |v: f64, most: u32| v.clamp(0., f64::from(most)) as u32;
        let (w, h) = (self.band.width(), self.band.height());
        let part = [side(l, w), side(t, h), side(r, w), side(b, h)];
        (part[0] < part[2] && part[1] < part[3]).then_some(part)
    }

    fn fill(&mut self, sides: [f64; 4], color: u32) {
        let Some([l, t, r, b]) = self.within(sides) else {
            return;
        };
        let [_, red, green, blue] = color.to_be_bytes();
        let width = self.band.width() as usize;
        let rows = self.band.data_mut().as_chunks_mut::<4>().0;
        for row in rows
            .chunks_exact_mut(width)
            .take(b as usize)
            .skip(t as usize)
        {
            row[l as usize..r as usize].fill([red, green, blue, 255]);
        }
    }

    fn paint(&mut self, thing: &Thing) {
        match thing {
            Thing::Box { sides, color } => {
                let [l, t, r, b] = self.sides(*sides).map(nearest);
                // Nothing that has a size is lost between two dots.
                self.fill([l, t, r.max(l + 1.), b.max(t + 1.)], *color);
            }
            Thing::Line {
                from,
                to,
                width,
                color,
            } => {
                let [l, t, r, b] = self.sides([from.0, from.1, to.0, to.1]);
                let thick = |to_dots: f64| (width * to_dots).round().max(1.);
                let level = (from.1 - to.1).abs() < (from.0 - to.0).abs();
                let sides = if level {
                    let thick = thick(self.to_band.d);
                    let top = nearest(t - thick / 2.);
                    [nearest(l), top, nearest(r), top + thick]
                } else {
                    let thick = thick(self.to_band.a);
                    let left = nearest(l - thick / 2.);
                    [left, nearest(t), left + thick, nearest(b)]
                };
                self.fill(sides, *color);
            }
            Thing::Marks {
                marks,
                place,
                scale,
                clip,
                reach,
            } => {
                let [l, t, r, b] = self.sides(*reach);
                // Of a clip the whole dots nearest to it; of what is not
                // cut, a dot more on each side for the thinnest lines.
                let more = if clip.is_some() { 0. } else { 1. };
                let part = [l - more, t - more, r + more, b + more].map(nearest);
                if let Some(part) = self.within(part) {
                    self.marks(marks, place.then(self.to_band), *scale, part);
                }
            }
        }
    }

    /// Draws marks on a copy of the part of the band they show in, and puts
    /// it back.
    fn marks(&mut self, marks: &[Mark], to_band: Affine, scale: f64, [l, t, r, b]: [u32; 4]) {
        let whole = Transform::identity();
        let (left, top) = (l as i32, t as i32);
        let Some(mut pixels) = Pixmap::new(r - l, b - t) else {
            return;
        };
        let paint = PixmapPaint::default();
        pixels.draw_pixmap(-left, -top, self.band.as_ref(), &paint, whole, None);
        let dots = self.to_band.a.max(self.to_band.d);
        let mut canvas = Canvas {
            pixels,
            to_image: to_band.then(Affine::translate(-f64::from(l), -f64::from(t))),
            scale: scale * dots,
            smooth: false,
            dots: ScreenDots {
                // A pixel of the screen is three quarters of a point.
                size: (0.75 * dots).round().max(1.),
                from: (f64::from(l), f64::from(t) + f64::from(self.top)),
            },
            decodes: &mut *self.decodes,
            fonts: self.fonts,
        };
        for mark in marks {
            canvas.draw(mark);
        }
        let drawn = canvas.pixels;
        self.band
            .draw_pixmap(left, top, drawn.as_ref(), &paint, whole, None);
    }
}

fn rect_sides(rect: &Rect) -> [f64; 4] {
    [rect.x, rect.y, rect.right(), rect.bottom()].map(f64::from)
}

fn exact((x, y): (f32, f32)) -> Point {
    (f64::from(x), f64::from(y))
}

/// Marks as a thing to paint; `None` when nothing of them shows.
fn marks_of(marks: Vec<Mark>, place: Affine, scale: f64, clip: Option<[f64; 4]>) -> Option<Thing> {
    let [l, t, r, b] = bounds(&marks)?;
    let ((l, t), (r, b)) = (place.apply((l, t)), place.apply((r, b)));
    let mut reach = [l, t, r, b];
    let mut cut = None;
    if let Some(clip) = clip {
        let shown = [
            l.max(clip[0]),
            t.max(clip[1]),
            r.min(clip[2]),
            b.min(clip[3]),
        ];
        // What lies within its clip is not cut.
        if shown != reach {
            (reach, cut) = (shown, Some(clip));
        }
    }
    (reach[0] <= reach[2] && reach[1] <= reach[3]).then_some(Thing::Marks {
        marks,
        place,
        scale,
        clip: cut,
        reach,
    })
}

fn solid(color: u32) -> Paint {
    Paint::Solid(Rgba::solid(color))
}

fn path(points: &[(f32, f32)], closed: bool) -> Vec<Segment> {
    let step = |(i, p): (usize, &(f32, f32))| match i {
        0 => Segment::Move(exact(*p)),
        _ => Segment::Line(exact(*p)),
    };
    let steps = points.iter().enumerate().map(step);
    steps.chain(closed.then_some(Segment::Close)).collect()
}

fn line(path: Vec<Segment>, color: u32, width: f32, dash: Vec<f64>, join: Join) -> Mark {
    Mark::Stroke {
        path,
        paint: solid(color),
        width: f64::from(width),
        dash,
        cap: match join {
            Join::Round => Cap::Round,
            _ => Cap::Flat,
        },
        join,
    }
}

/// The items of a page as what is painted, in their order.
fn things(page: &PageLayout, fonts: &FontBook) -> Vec<Thing> {
    let mut out = Vec::new();
    // Charts and sparklines are many shapes with one clip, painted as one.
    let mut group: (Option<Rect>, Vec<Mark>) = (None, Vec::new());
    let flush = |group: &mut (Option<Rect>, Vec<Mark>), out: &mut Vec<Thing>| {
        if let (Some(clip), marks) = std::mem::take(group) {
            out.extend(marks_of(
                marks,
                Affine::IDENTITY,
                1.,
                Some(rect_sides(&clip)),
            ));
        }
    };
    for item in &page.items {
        if let Item::Shape {
            points,
            closed,
            fill,
            stroke,
            clip,
        } = item
        {
            if group.0 != Some(*clip) {
                flush(&mut group, &mut out);
                group.0 = Some(*clip);
            }
            let path = path(points, *closed);
            if let Some(fill) = fill.filter(|_| *closed) {
                group.1.push(Mark::Fill {
                    path: path.clone(),
                    paint: solid(fill),
                });
            }
            if let Some((color, width)) = stroke {
                let stroke = line(path, *color, *width, Vec::new(), Join::Round);
                group.1.push(stroke);
            }
            continue;
        }
        flush(&mut group, &mut out);
        match item {
            Item::Shape { .. } => {}
            Item::Fill { rect, color } => {
                if rect.w > 0. && rect.h > 0. {
                    out.push(Thing::Box {
                        sides: rect_sides(rect),
                        color: *color,
                    });
                }
            }
            Item::Line {
                from,
                to,
                width,
                color,
                dash,
            } => {
                let dash = dash.pattern(*width);
                let (a, b) = (exact(*from), exact(*to));
                let straight = (a.0 - b.0).abs() < 0.01 || (a.1 - b.1).abs() < 0.01;
                if !straight {
                    let dash = dash.iter().map(|d| f64::from(*d)).collect();
                    let mark = line(
                        path(&[*from, *to], false),
                        *color,
                        *width,
                        dash,
                        Join::Miter,
                    );
                    out.extend(marks_of(vec![mark], Affine::IDENTITY, 1., None));
                    continue;
                }
                let (a, b) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
                let long = (b.0 - a.0).max(b.1 - a.1);
                let along = |v: f64| {
                    let share = if long > 0. { v / long } else { 0. };
                    (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share)
                };
                for (from, to) in dashes(long, dash) {
                    out.push(Thing::Line {
                        from: along(from),
                        to: along(to),
                        width: f64::from(*width),
                        color: *color,
                    });
                }
            }
            Item::Text {
                x,
                baseline,
                text,
                font,
                color,
                clip,
            } => {
                let mark = words(text, font, *color, (*x, *baseline), 0.);
                let clip = clip.as_ref().map(rect_sides);
                out.extend(marks_of(vec![mark], Affine::IDENTITY, 1., clip));
            }
            Item::Turned {
                x,
                baseline,
                text,
                font,
                color,
                clip,
                degrees,
                ..
            } => {
                let mark = words(text, font, *color, (*x, *baseline), *degrees);
                let clip = Some(rect_sides(clip));
                out.extend(marks_of(vec![mark], Affine::IDENTITY, 1., clip));
            }
            Item::Image {
                rect,
                picture,
                clip,
            } => {
                if rect.w <= 0. || rect.h <= 0. {
                    continue;
                }
                let sides = rect_sides(rect);
                let mark = crate::range_picture::image(picture.clone(), sides, sides);
                let mark = plain(&mark, 1., fonts);
                let clip = Some(rect_sides(clip));
                out.extend(marks_of(vec![mark], Affine::IDENTITY, 1., clip));
            }
            Item::Drawn {
                marks,
                origin,
                scale,
                clip,
            } => {
                let scale = f64::from(*scale);
                let origin = exact(*origin);
                let place = Affine::scale(scale, scale).then(Affine::translate(origin.0, origin.1));
                let marks = marks.iter().map(|m| plain(m, scale, fonts)).collect();
                out.extend(marks_of(marks, place, scale, Some(rect_sides(clip))));
            }
        }
    }
    flush(&mut group, &mut out);
    out
}

/// Where the dashes of a line `long` start and end.
fn dashes(long: f64, pattern: &[f32]) -> Vec<(f64, f64)> {
    if pattern.is_empty() {
        return vec![(0., long)];
    }
    let mut out = Vec::new();
    let mut at = 0.;
    for (i, length) in pattern.iter().cycle().enumerate() {
        if at >= long {
            break;
        }
        let end = at + f64::from(length.max(0.05));
        if i % 2 == 0 {
            out.push((at, end.min(long)));
        }
        at = end;
    }
    out
}

fn words(
    text: &str,
    font: &zcel_core::print::Font,
    color: u32,
    at: (f32, f32),
    degrees: f32,
) -> Mark {
    let (x, y) = exact(at);
    Mark::Text {
        text: text.to_owned(),
        font: font.clone(),
        color: Rgba::solid(color),
        spacing: 0.,
        place: Affine::rotate(f64::from(-degrees)).then(Affine::translate(x, y)),
        clip: None,
    }
}

/// `mark` with what cannot be painted a band at a time as an image made
/// before, as in the PDF: a blur takes from the dots around it, and a
/// metafile is played whole.
fn plain(mark: &Mark, scale: f64, fonts: &FontBook) -> Mark {
    let image = |mark: &Mark, dots: f64| {
        super::draw(std::slice::from_ref(mark), dots, None, fonts).and_then(Raster::mark)
    };
    let made = match mark {
        Mark::Layer { .. } => image(mark, (scale * EFFECT_DOTS).max(1.)),
        Mark::Fill {
            path,
            paint: paint @ Paint::Picture { picture, .. },
        } if picture.format.is_metafile() => {
            image(mark, dots_drawn(paint, scale)).map(|made| match made {
                Mark::Fill { paint, .. } => Mark::Fill {
                    path: path.clone(),
                    paint,
                },
                other => other,
            })
        }
        _ => None,
    };
    made.unwrap_or_else(|| mark.clone())
}

/// What of `band` is not white, as a bitmap of as few bits as it takes.
fn tile(band: &Pixmap) -> Option<Tile> {
    let width = band.width() as usize;
    let pixels = band.data().as_chunks::<4>().0;
    let color = |p: &[u8; 4]| u32::from_be_bytes([0, p[0], p[1], p[2]]);
    let (mut left, mut right, mut top, mut bottom) = (width, 0, usize::MAX, 0);
    for (y, row) in pixels.chunks_exact(width).enumerate() {
        let is_ink = |p: &[u8; 4]| color(p) != WHITE;
        if let Some(first) = row.iter().position(is_ink) {
            let last = row.iter().rposition(is_ink).unwrap_or(first);
            left = left.min(first);
            right = right.max(last + 1);
            top = top.min(y);
            bottom = y + 1;
        }
    }
    if left >= right {
        return None;
    }
    let rows = || {
        let rows = pixels.chunks_exact(width).take(bottom).skip(top);
        rows.rev().map(|row| &row[left..right])
    };
    let mut palette = vec![WHITE];
    let mut last = WHITE;
    'all: for row in rows() {
        for pixel in row {
            let color = color(pixel);
            if color != last {
                last = color;
                if !palette.contains(&color) {
                    palette.push(color);
                    if palette.len() > 256 {
                        break 'all;
                    }
                }
            }
        }
    }
    let bits: u16 = match palette.len() {
        0..=2 => 1,
        3..=16 => 4,
        17..=256 => 8,
        _ => 24,
    };
    if bits == 24 {
        palette.clear();
    }
    let (w, h) = ((right - left) as u32, (bottom - top) as u32);
    let stride = Tile::stride(w, bits);
    let mut out = vec![0; stride * h as usize];
    let (mut last, mut place) = (WHITE, 0_u8);
    for (row, to) in rows().zip(out.chunks_exact_mut(stride)) {
        for (x, pixel) in row.iter().enumerate() {
            if bits == 24 {
                to[x * 3..x * 3 + 3].copy_from_slice(&[pixel[2], pixel[1], pixel[0]]);
                continue;
            }
            let color = color(pixel);
            if color != last {
                last = color;
                place = palette.iter().position(|c| *c == color).unwrap_or(0) as u8;
            }
            let bits = usize::from(bits);
            to[x * bits / 8] |= place << (8 - bits - x * bits % 8);
        }
    }
    Some(Tile {
        at: (left as u32, top as u32),
        covers: (w, h),
        width: w,
        height: h,
        bits,
        palette,
        rows: out,
    })
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::sync::Arc;

    use zcel_core::print::{Dash, Font};
    use zcel_core::shape::mark::Effect;

    use super::*;

    /// A page two inches by three, of these items.
    fn page(items: Vec<Item>) -> PageLayout {
        PageLayout {
            width: 144.,
            height: 216.,
            scale: 1.,
            items,
            regions: Vec::new(),
        }
    }

    fn device(dots: u32) -> Device {
        Device {
            dots: (dots, dots),
            area: (dots * 2, dots * 3),
            from: (0, 0),
            paper: (dots * 2, dots * 3),
        }
    }

    fn tiles(page: &PageLayout, device: &Device) -> Vec<Tile> {
        let mut out = Vec::new();
        let done: Result<(), Infallible> =
            page_tiles(page, device, FontBook::system(), &mut |tile| {
                out.push(tile);
                Ok(())
            });
        done.unwrap();
        out
    }

    /// The colour the printer puts at a place of its area.
    fn dot(tiles: &[Tile], x: u32, y: u32) -> u32 {
        let of = |t: &&Tile| {
            let (right, bottom) = (t.at.0 + t.covers.0, t.at.1 + t.covers.1);
            (t.at.0..right).contains(&x) && (t.at.1..bottom).contains(&y)
        };
        tiles.iter().rfind(of).map_or(WHITE, |t| {
            let part = |v: u32, from: u32, of: u32, covers: u32| (v - from) * of / covers;
            t.color(
                part(x, t.at.0, t.width, t.covers.0),
                part(y, t.at.1, t.height, t.covers.1),
            )
        })
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    fn filled(rect: Rect, color: u32) -> Item {
        Item::Fill { rect, color }
    }

    #[test]
    fn a_white_page_sends_nothing_and_a_plain_one_a_bit_a_dot() {
        assert!(tiles(&page(Vec::new()), &device(300)).is_empty());
        let black = page(vec![filled(rect(36., 36., 36., 18.), 0)]);
        let made = tiles(&black, &device(300));
        assert!(made.iter().all(|t| t.bits == 1));
        // Half an inch from the corner, half an inch wide, no dot more.
        assert_eq!(made[0].at, (150, 150));
        assert_eq!(made[0].width, 150);
        let lines: u32 = made.iter().map(|t| t.height).sum();
        assert_eq!(lines, 75);
        assert_eq!(dot(&made, 150, 224), 0);
        assert_eq!(dot(&made, 150, 225), WHITE);
    }

    #[test]
    fn more_colours_take_more_bits() {
        for (colors, bits) in [(1, 1), (2, 4), (15, 4), (16, 8), (255, 8), (256, 24)] {
            let stripe = |i: u32| filled(rect(i as f32 * 0.24, 0., 0.24, 24.), 0x10_2030 + i);
            let page = page((0..colors).map(stripe).collect());
            let made = tiles(&page, &device(300));
            assert_eq!(made[0].bits, bits, "{colors} colours");
            assert_eq!(dot(&made, 0, 99), 0x10_2030);
            assert_eq!(dot(&made, colors - 1, 0), 0x10_2030 + colors - 1);
        }
    }

    /// The margin a printer cannot reach is not painted, and what lies in
    /// the rest stays where it is on the paper.
    #[test]
    fn the_page_is_moved_by_what_the_printer_cannot_reach() {
        let page = page(vec![filled(rect(0., 0., 72., 72.), 0xff_0000)]);
        let device = Device {
            dots: (300, 300),
            area: (500, 800),
            from: (50, 40),
            paper: (600, 900),
        };
        let made = tiles(&page, &device);
        assert_eq!(made[0].at, (0, 0));
        assert_eq!(dot(&made, 249, 259), 0xff_0000);
        assert_eq!(dot(&made, 250, 0), WHITE);
        assert_eq!(dot(&made, 0, 260), WHITE);
    }

    #[test]
    fn a_finer_printer_gets_each_dot_as_a_square() {
        let page = page(vec![filled(rect(18., 18., 36., 36.), 0)]);
        let made = tiles(&page, &device(1200));
        assert_eq!(made[0].at, (300, 300));
        assert_eq!((made[0].width, made[0].covers.0), (300, 600));
        assert_eq!(dot(&made, 899, 899), 0);
        assert_eq!(dot(&made, 900, 899), WHITE);
        // One with other dots down than across, as a fax has.
        let fax = Device {
            dots: (204, 98),
            area: (408, 294),
            from: (0, 0),
            paper: (0, 0),
        };
        let made = tiles(&page, &fax);
        assert_eq!(dot(&made, 51, 25), 0);
        assert_eq!(dot(&made, 152, 72), 0);
        assert_eq!(dot(&made, 153, 74), WHITE);
    }

    /// No printer gets fewer than 600 dots to the inch that has them: not
    /// one with 720, nor one with 1200 across and 600 down.
    #[test]
    fn a_page_is_not_painted_coarser_than_is_enough() {
        let page = page(vec![filled(rect(18., 18., 36., 36.), 0)]);
        let made = tiles(&page, &device(720));
        assert_eq!((made[0].width, made[0].covers.0), (360, 360));
        let wide = Device {
            dots: (1200, 600),
            area: (2400, 1800),
            from: (0, 0),
            paper: (2400, 1800),
        };
        let made = tiles(&page, &wide);
        assert_eq!((made[0].width, made[0].covers.0), (300, 600));
        assert!(made.iter().all(|t| t.covers.1 == t.height));
        assert_eq!(dot(&made, 899, 449), 0);
        assert_eq!(dot(&made, 900, 449), WHITE);
        assert_eq!(dot(&made, 899, 450), WHITE);
    }

    /// A driver that has not the paper asked for takes its own.
    #[test]
    fn a_page_larger_than_the_paper_is_made_to_fit() {
        let page = page(vec![filled(rect(0., 0., 144., 216.), 0)]);
        let mut small = Device {
            dots: (300, 300),
            area: (500, 850),
            from: (20, 20),
            paper: (540, 900),
        };
        let made = tiles(&page, &small);
        // Nine tenths, both ways: the foot is left white.
        assert_eq!(dot(&made, 499, 789), 0);
        assert_eq!(dot(&made, 499, 790), WHITE);
        // A hair's difference is the rounding of sizes.
        small.paper = (595, 895);
        assert_eq!(dot(&tiles(&page, &small), 0, 849), 0);
    }

    /// A line whose middle is where a band ends is as thick as any other.
    #[test]
    fn a_line_between_two_bands_is_not_lost() {
        for (width, thick) in [(0.1, 1), (0.72, 3)] {
            let line = Item::Line {
                from: (0., 192.),
                to: (72., 192.),
                width,
                color: 0,
                dash: Dash::Solid,
            };
            // Its middle is 256 dots down what the printer reaches.
            let device = Device {
                dots: (300, 300),
                area: (500, 400),
                from: (0, 544),
                paper: (600, 1000),
            };
            let made = tiles(&page(vec![line]), &device);
            let black = (200..300).filter(|y| dot(&made, 9, *y) == 0);
            assert_eq!(black.count(), thick, "{width}");
        }
    }

    #[test]
    fn thin_lines_are_a_dot_and_dashes_are_kept() {
        let line = |y: f32, dash: Dash| Item::Line {
            from: (0., y),
            to: (72., y),
            width: 0.01,
            color: 0,
            dash,
        };
        let page = page(vec![line(10., Dash::Solid), line(20., Dash::Dashed)]);
        let made = tiles(&page, &device(72));
        let row = |y: u32| (0..9).map(|x| dot(&made, x, y) == 0).collect::<Vec<_>>();
        assert!(row(10).iter().all(|d| *d));
        assert!(row(9).iter().chain(&row(11)).all(|d| !d));
        assert_eq!(row(20).iter().filter(|d| **d).count(), 6, "three in 4.5");
    }

    #[test]
    fn letters_are_black_or_nothing_and_cut_at_their_cell() {
        let text = Item::Text {
            x: 10.,
            baseline: 40.,
            text: "MMMMMMMM".into(),
            font: Font {
                family: "Arial".into(),
                size: 20.,
                bold: false,
                italic: false,
            },
            color: 0,
            clip: Some(rect(10., 20., 30., 30.)),
        };
        let made = tiles(&page(vec![text]), &device(600));
        assert!(!made.is_empty());
        assert!(made.iter().all(|t| t.bits == 1), "no greys");
        let right = made.iter().map(|t| t.at.0 + t.covers.0).max().unwrap();
        assert!(right <= 40 * 600 / 72 + 1, "{right}");
    }

    /// What is half clear is mixed with what lies under it, and a shape's
    /// blur has no seam where a band ends.
    #[test]
    fn transparency_is_mixed_and_a_blur_has_no_seams() {
        let square = |color: Rgba| Mark::Fill {
            path: path(&[(0., 0.), (96., 0.), (96., 144.), (0., 144.)], true),
            paint: Paint::Solid(color),
        };
        let drawn = |mark: Mark| Item::Drawn {
            marks: vec![mark].into(),
            origin: (36., 36.),
            scale: 0.75,
            clip: rect(0., 0., 144., 216.),
        };
        let half = square(Rgba {
            rgb: 0xff_0000,
            alpha: 0.5,
        });
        let over = page(vec![
            filled(rect(0., 0., 144., 90.), 0x00_00ff),
            drawn(half),
        ]);
        let made = tiles(&over, &device(300));
        let near = |color: u32, to: [i32; 3]| {
            let parts = [16, 8, 0].map(|s| (color >> s & 0xff) as i32);
            parts.iter().zip(to).all(|(a, b)| (a - b).abs() <= 2)
        };
        assert!(near(dot(&made, 200, 200), [128, 0, 127]));
        assert!(near(dot(&made, 200, 500), [255, 127, 127]));
        assert_eq!(dot(&made, 100, 200), 0x00_00ff);

        let soft = Mark::Layer {
            marks: vec![square(Rgba::BLACK)],
            effect: Effect::Soft { radius: 20. },
        };
        let made = tiles(&page(vec![drawn(soft)]), &device(300));
        // Down the soft left edge, past where the first two bands end.
        let column: Vec<u32> = (240..530).map(|y| dot(&made, 170, y) & 0xff).collect();
        let (least, most) = (column.iter().min().unwrap(), column.iter().max().unwrap());
        assert!(*most < 250 && most - least <= 4, "{least} to {most}");
    }

    #[test]
    fn a_pattern_goes_on_over_the_ends_of_bands() {
        let mark = Mark::Fill {
            path: path(&[(0., 0.), (150., 0.), (150., 250.), (0., 250.)], true),
            paint: Paint::Pattern {
                rows: [0xff, 0, 0, 0, 0xff, 0, 0, 0],
                ink: Rgba::BLACK,
                ground: Rgba::WHITE,
            },
        };
        let item = Item::Drawn {
            marks: vec![mark].into(),
            origin: (0., 0.),
            scale: 0.75,
            clip: rect(0., 0., 144., 216.),
        };
        let made = tiles(&page(vec![item]), &device(480));
        // A pixel of the screen is five dots: a line of five in twenty.
        for y in 0..1000 {
            let ink = dot(&made, 50, y) == 0;
            assert_eq!(ink, y % 20 < 5, "line {y}");
        }
    }

    #[test]
    fn a_picture_shows_in_its_colours() {
        let mut png = std::io::Cursor::new(Vec::new());
        let image = image::RgbImage::from_fn(8, 8, |x, _| {
            image::Rgb(if x < 4 { [200, 10, 10] } else { [10, 10, 200] })
        });
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let picture = zcel_core::Picture::from_bytes(png.into_inner(), Some("png")).unwrap();
        let item = Item::Image {
            rect: rect(0., 0., 72., 72.),
            picture: Arc::new(picture),
            clip: rect(0., 0., 72., 36.),
        };
        let made = tiles(&page(vec![item]), &device(300));
        assert_eq!(dot(&made, 20, 20), 0xc8_0a0a);
        assert_eq!(dot(&made, 280, 140), 0x0a_0ac8);
        assert_eq!(dot(&made, 20, 151), WHITE, "cut off");
    }

    #[test]
    fn what_fails_ends_the_page() {
        let page = page(vec![filled(rect(0., 0., 144., 216.), 0)]);
        let mut seen = 0;
        let done = page_tiles(&page, &device(300), FontBook::system(), &mut |_| {
            seen += 1;
            if seen == 2 { Err("no paper") } else { Ok(()) }
        });
        assert_eq!((done, seen), (Err("no paper"), 2));
    }
}
