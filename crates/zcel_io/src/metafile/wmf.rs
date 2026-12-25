//! The records of a Windows metafile ([MS-WMF]), the older kind: numbers
//! of two bytes, a call's last argument first. Offsets are counted from
//! where a record's arguments start.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::rc::Rc;

use zcel_core::shape::mark::{Affine, Join, Point};

use super::canvas::Combine;
use super::dib::Bitmap;
use super::emf::{Object, corners, from_foot, no_pen, read_bitmap};
use super::player::{Arc, Brush, Font, Line, Pen, Player, Put, Text, uses_source};
use super::{Bytes, narrow};

/// What a file may refer to by a number of two bytes.
const MOST: usize = 1 << 16;

/// The things made, each in the first place that was free.
#[derive(Default)]
struct Objects {
    held: Vec<Option<Object>>,
    free: BinaryHeap<Reverse<usize>>,
}

impl Objects {
    fn add(&mut self, object: Object) {
        if let Some(Reverse(at)) = self.free.pop() {
            self.held[at] = Some(object);
        } else if self.held.len() < MOST {
            self.held.push(Some(object));
        }
    }

    fn get(&self, at: u16) -> Option<&Object> {
        self.held.get(usize::from(at))?.as_ref()
    }

    fn remove(&mut self, at: u16) {
        let at = usize::from(at);
        if self.held.get_mut(at).and_then(Option::take).is_some() {
            self.free.push(Reverse(at));
        }
    }
}

/// The records after the header: each its call and its arguments.
fn records(bytes: &[u8]) -> impl Iterator<Item = (u16, Bytes<'_>)> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let head = Bytes(bytes.get(at..)?);
        let size = (head.u32(0)? as usize).checked_mul(2)?;
        let kind = head.u16(4)?;
        if size < 6 || kind == 0 {
            return None;
        }
        let record = head.slice(6, size - 6)?;
        at += size;
        Some((kind, Bytes(record)))
    })
}

pub(super) fn play(bytes: &[u8], player: &mut Player) -> Option<()> {
    let file = Bytes(bytes);
    // Most start with a header of Aldus's, which gives the picture's box.
    let (placed, body) = if file.u32(0)? == 0x9ac6_cdd7 {
        let ((l, t), (r, b)) = (file.short_point(6)?, file.short_point(10)?);
        let inch = f64::from(file.u16(14)?.max(1));
        let there = l != r && t != b;
        (
            there.then_some(([l, t, r - l, b - t], inch)),
            bytes.get(22..)?,
        )
    } else {
        (None, bytes)
    };
    let head = Bytes(body);
    if !matches!(head.u16(0)?, 1 | 2) || head.u16(2)? != 9 {
        return None;
    }
    let body = body.get(18..)?;
    // Without one the first window the file sets says how large it is.
    let window = |wanted: u16| {
        records(body)
            .find(|(kind, _)| *kind == wanted)
            .and_then(|(_, r)| pair(&r, 0))
    };
    let (rect, inch) = match placed {
        Some(placed) => placed,
        None => {
            let (w, h) = window(0x020c).filter(|(w, h)| *w != 0. && *h != 0.)?;
            let (x, y) = window(0x020b).unwrap_or((0., 0.));
            ([x, y, w, h], 1440.)
        }
    };
    // The device is a screen, on which the picture has its own size.
    let size = |v: f64| (v.abs() / inch * 96.).max(1.);
    let size = (size(rect[2]), size(rect[3]));
    player.to_canvas = Affine::scale(1. / size.0, 1. / size.1).then(player.to_canvas);
    player.older = true;
    player.state.map_mode = 8;
    player.state.window = ((rect[0], rect[1]), (rect[2], rect[3]));
    player.state.viewport = ((0., 0.), size);

    let mut objects = Objects::default();
    for (kind, record) in records(body) {
        if player.canvas.is_spent() {
            break;
        }
        if one(kind, &record, player, &mut objects).is_none() && makes(kind) {
            // It takes its number all the same.
            objects.add(Object::Other);
        }
    }
    Some(())
}

/// Whether a call makes something that gets a number.
fn makes(kind: u16) -> bool {
    matches!(
        kind,
        0x00f7 | 0x0142 | 0x01f9 | 0x02fa | 0x02fb | 0x02fc | 0x06ff
    )
}

fn short(r: &Bytes, at: usize) -> Option<f64> {
    r.i16(at).map(f64::from)
}

/// A point, down before across.
fn pair(r: &Bytes, at: usize) -> Option<Point> {
    Some((short(r, at + 2)?, short(r, at)?))
}

/// A box, its foot first.
fn rect(r: &Bytes, at: usize) -> Option<[f64; 4]> {
    let ((right, foot), (l, t)) = (pair(r, at)?, pair(r, at + 4)?);
    Some([l, t, right, foot])
}

fn points(r: &Bytes, at: usize, count: usize) -> Vec<Point> {
    (0..count)
        .map_while(|i| r.short_point(at + i * 4))
        .collect()
}

/// Puts a bitmap that follows a record's numbers in the box `to` (left,
/// top, width and height).
fn put_bitmap(
    player: &mut Player,
    dib: &[u8],
    from_palette: bool,
    rop: u8,
    src: [f64; 4],
    to: [f64; 4],
    foot: bool,
) -> Option<()> {
    let to = corners(to[0], to[1], to[2], to[3]);
    if !uses_source(rop) {
        player.image(None, to, &Put::Rop(rop));
        return Some(());
    }
    let (header, bits) = Bitmap::split(dib, from_palette)?;
    let map = read_bitmap(header, bits, from_palette, player)?;
    let [x, y, w, h] = src;
    let y = if foot {
        from_foot(&map, header, y, h)
    } else {
        y
    };
    player.image(Some((&map, [x, y, w, h])), to, &Put::Rop(rop));
    Some(())
}

fn one(kind: u16, r: &Bytes, player: &mut Player, objects: &mut Objects) -> Option<()> {
    match kind {
        // How it draws. The mapping is the picture's own whatever the file
        // sets, but for its window.
        0x0102 => player.state.opaque = r.u16(0)? != 1,
        0x0104 => player.state.mix = u32::from(r.u16(0)?),
        0x0106 => player.state.winding = r.u16(0)? == 2,
        0x0108 => player.state.extra = short(r, 0)?,
        0x012e => player.state.align = u32::from(r.u16(0)?),
        0x0201 => player.state.ground = player.color(r.u32(0)?),
        0x0209 => player.state.text_color = player.color(r.u32(0)?),
        0x020a => player.state.justify = (short(r, 2)?, short(r, 0)?),
        0x020b => player.state.window.0 = pair(r, 0)?,
        0x020c => {
            player.state.window.1 = pair(r, 0).filter(|(w, h)| *w != 0. && *h != 0.)?;
        }
        0x020f => {
            let ((x, y), by) = (player.state.window.0, pair(r, 0)?);
            player.state.window.0 = (x + by.0, y + by.1);
        }
        0x0410 => {
            let share = |under: usize, over: usize| {
                Some(short(r, over)? / short(r, under).filter(|v| *v != 0.)?)
            };
            let (y, x) = (share(0, 2)?, share(4, 6)?);
            let ext = &mut player.state.window.1;
            *ext = (ext.0 * x, ext.1 * y);
        }
        0x001e => player.save(),
        0x0127 => player.restore(i32::from(r.i16(0)?)),

        // What it draws with.
        0x012d | 0x0234 => {
            let object = objects.get(r.u16(0)?)?.clone();
            if let Object::Region(region) = &object {
                clip_to(player, region);
            } else {
                player.state.select(&object);
            }
        }
        0x01f0 => objects.remove(r.u16(0)?),
        0x02fa => {
            let color = player.color(r.u32(6)?);
            let pen = match Pen::style(u32::from(r.u16(0)?)) {
                Some(dash) => Pen {
                    dash,
                    join: Join::Miter,
                    ..Pen::solid(color, short(r, 2)?.abs())
                },
                None => no_pen(),
            };
            objects.add(Object::Pen(Rc::new(pen)));
        }
        0x02fc => {
            let color = player.color(r.u32(2)?);
            let brush = match r.u16(0)? {
                0 => Brush::Solid(color),
                2 => Brush::Hatch(u32::from(r.u16(6)?), color),
                _ => Brush::None,
            };
            objects.add(Object::Brush(Rc::new(brush)));
        }
        0x02fb => {
            let charset = r.u8(13)?;
            let name = r.0.get(18..r.0.len().min(50))?;
            let name = name.split(|b| *b == 0).next()?;
            if !player.canvas.spend(20_000) {
                return None;
            }
            let family = narrow(name, charset).0;
            let family = family.trim_start_matches('@');
            let font = Font {
                family: player.letters.family(family, r.u8(17)?),
                height: short(r, 0)?,
                width: short(r, 2)?,
                turn: short(r, 4)? / 10.,
                bold: r.i16(8)? >= 600,
                italic: r.u8(10)? != 0,
                underline: r.u8(11)? != 0,
                strike: r.u8(12)? != 0,
                charset,
            };
            objects.add(Object::Font(Rc::new(font)));
        }
        0x0142 => {
            let from_palette = r.u16(2)? == 1;
            let (header, bits) = Bitmap::split(r.0.get(4..)?, from_palette)?;
            let map = read_bitmap(header, bits, from_palette, player)?;
            objects.add(Object::Brush(Rc::new(Brush::Tile {
                map: Rc::new(map),
                mono: false,
            })));
        }
        0x00f7 => {
            let count = usize::from(r.u16(2)?);
            let colors = r.0.get(4..)?.as_chunks::<4>().0.iter().take(count);
            let colors = colors.map(|c| u32::from_le_bytes(*c) & 0xff_ffff).collect();
            objects.add(Object::Palette(Rc::new(colors)));
        }
        0x06ff => objects.add(Object::Region(Rc::new(region(r)?))),
        0x01f9 => objects.add(Object::Other),

        // Clips and regions.
        0x012c => match objects.get(r.u16(0)?).cloned() {
            Some(Object::Region(region)) => clip_to(player, &region),
            _ => player.clip_none(),
        },
        0x0220 => player.offset_clip(pair(r, 0)?),
        0x0415 => player.clip_rect(rect(r, 0)?, Combine::Diff),
        0x0416 => player.clip_rect(rect(r, 0)?, Combine::And),
        0x0228 | 0x0429 => {
            let Object::Region(region) = objects.get(r.u16(0)?)?.clone() else {
                return None;
            };
            let Object::Brush(brush) = objects.get(r.u16(2)?)?.clone() else {
                return None;
            };
            let frame = if kind == 0x0429 {
                Some(pair(r, 4)?)
            } else {
                None
            };
            player.region(&region, &brush, frame, false);
        }
        0x012a | 0x012b => {
            let Object::Region(region) = objects.get(r.u16(0)?)?.clone() else {
                return None;
            };
            let brush = player.state.brush.clone();
            player.region(&region, &brush, None, kind == 0x012a);
        }

        // Shapes.
        0x0213 => player.line_to(pair(r, 0)?),
        0x0214 => player.move_to(pair(r, 0)?),
        0x0324 => {
            let at = points(r, 2, usize::from(r.u16(0)?));
            player.figures(&[&at], false, true);
        }
        0x0325 => player.polyline(&points(r, 2, usize::from(r.u16(0)?)), false),
        0x0538 => {
            let count = usize::from(r.u16(0)?);
            let mut at = 2 + count * 2;
            let mut figures = Vec::new();
            for i in 0..count {
                let n = usize::from(r.u16(2 + i * 2)?);
                let one = points(r, at, n);
                at += one.len() * 4;
                figures.push(one);
            }
            let figures: Vec<&[Point]> = figures.iter().map(Vec::as_slice).collect();
            player.figures(&figures, false, true);
        }
        0x0418 => player.ellipse(rect(r, 0)?),
        0x041b => player.rectangle(rect(r, 0)?),
        0x061c => player.round_rectangle(rect(r, 4)?, pair(r, 0)?),
        0x041f => {
            let color = player.color(r.u32(0)?);
            player.set_pixel(pair(r, 4)?, color);
        }
        0x0817 | 0x081a | 0x0830 => {
            let arc = match kind {
                0x0817 => Arc::Open,
                0x081a => Arc::Pie,
                _ => Arc::Chord,
            };
            player.arc(rect(r, 8)?, pair(r, 4)?, pair(r, 0)?, arc);
        }

        // Bitmaps.
        0x061d => {
            let rop = r.u8(2)?;
            let ((w, h), (x, y)) = (pair(r, 4)?, pair(r, 8)?);
            if !uses_source(rop) {
                player.image(None, corners(x, y, w, h), &Put::Rop(rop));
            }
        }
        0x0940 => {
            let rop = r.u8(2)?;
            let (sx, sy) = pair(r, 4)?;
            if uses_source(rop) {
                let ((w, h), (x, y)) = (pair(r, 8)?, pair(r, 12)?);
                let dib = r.0.get(16..)?;
                put_bitmap(player, dib, false, rop, [sx, sy, w, h], [x, y, w, h], false)?;
            } else {
                // One without a bitmap has a number more.
                let ((w, h), (x, y)) = (pair(r, 10)?, pair(r, 14)?);
                player.image(None, corners(x, y, w, h), &Put::Rop(rop));
            }
        }
        0x0b41 => {
            let rop = r.u8(2)?;
            let ((sw, sh), (sx, sy)) = (pair(r, 4)?, pair(r, 8)?);
            let bare = if uses_source(rop) { 0 } else { 2 };
            let ((w, h), (x, y)) = (pair(r, 12 + bare)?, pair(r, 16 + bare)?);
            let dib = r.0.get(20..).unwrap_or_default();
            put_bitmap(
                player,
                dib,
                false,
                rop,
                [sx, sy, sw, sh],
                [x, y, w, h],
                false,
            )?;
        }
        0x0f43 => {
            let (rop, from_palette) = (r.u8(2)?, r.u16(4)? == 1);
            let ((sw, sh), (sx, sy)) = (pair(r, 6)?, pair(r, 10)?);
            let ((w, h), (x, y)) = (pair(r, 14)?, pair(r, 18)?);
            let dib = r.0.get(22..).unwrap_or_default();
            let (src, to) = ([sx, sy, sw, sh], [x, y, w, h]);
            put_bitmap(player, dib, from_palette, rop, src, to, true)?;
        }
        0x0d33 => {
            let from_palette = r.u16(0)? == 1;
            let (sx, sy) = pair(r, 6)?;
            let ((w, h), (x, y)) = (pair(r, 10)?, pair(r, 14)?);
            let dib = r.0.get(18..)?;
            let (src, to) = ([sx, sy, w, h], [x, y, w, h]);
            put_bitmap(player, dib, from_palette, 0xcc, src, to, true)?;
        }

        // Text.
        0x0521 => {
            let count = usize::from(r.u16(0)?);
            let at = pair(r, 2 + count.next_multiple_of(2))?;
            set(player, r.slice(2, count)?, at, None, 0, None);
        }
        0x0a32 => {
            let at = pair(r, 0)?;
            let count = usize::from(r.u16(4)?);
            let options = r.u16(6)?;
            let (rect, start) = if options & 6 != 0 {
                let ((l, t), (right, foot)) = (r.short_point(8)?, r.short_point(12)?);
                (Some([l, t, right, foot]), 16)
            } else {
                (None, 8)
            };
            let steps = r.0.get(start + count.next_multiple_of(2)..);
            set(player, r.slice(start, count)?, at, rect, options, steps);
        }
        _ => {}
    }
    Some(())
}

fn clip_to(player: &mut Player, region: &[[f64; 4]]) {
    player.clip_none();
    // Its boxes are the device's, which here are the window's.
    let map = player.map();
    let device = std::mem::replace(&mut player.to_canvas, map);
    player.clip_region(region, Combine::And);
    player.to_canvas = device;
}

fn set(
    player: &mut Player,
    text: &[u8],
    at: Point,
    rect: Option<[f64; 4]>,
    options: u16,
    steps: Option<&[u8]>,
) {
    let (chars, one) = narrow(text, player.state.font.charset);
    let steps = steps
        .filter(|s| one && s.len() >= text.len() * 2)
        .map(|s| {
            let s = Bytes(s);
            (0..text.len()).map_while(|i| short(&s, i * 2)).collect()
        })
        .unwrap_or_default();
    player.text(&Line {
        at,
        text: Text::Chars(chars.chars().collect()),
        steps,
        rises: Vec::new(),
        rect,
        fill_rect: options & 2 != 0,
        cut: options & 4 != 0,
    });
}

/// A region's boxes: rows of them, each with its own ends.
fn region(r: &Bytes) -> Option<Vec<[f64; 4]>> {
    let rows = r.u16(10)?;
    let mut at = 22;
    let mut out = Vec::new();
    for _ in 0..rows {
        let count = usize::from(r.u16(at)?);
        let (t, b) = r.short_point(at + 2)?;
        for i in 0..count / 2 {
            let (l, right) = r.short_point(at + 6 + i * 4)?;
            out.push([l, t, right, b]);
        }
        at += 8 + count * 2;
    }
    Some(out)
}
