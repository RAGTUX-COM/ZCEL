//! The records of an enhanced metafile ([MS-EMF]). Offsets are counted
//! from a record's start, as the specification's are.

use std::collections::HashMap;
use std::rc::Rc;

use zcel_core::shape::mark::{Affine, Join, Point};

use super::canvas::Combine;
use super::dib::{Bitmap, Table};
use super::player::{
    Arc, BLACK, Brush, Font, Line, Pen, Player, Put, State, Text, WHITE, uses_source,
};
use super::{Bytes, narrow, plus, wide};

/// Something a file makes to draw with, by its number.
#[derive(Clone)]
pub(super) enum Object {
    Pen(Rc<Pen>),
    Brush(Rc<Brush>),
    Font(Rc<Font>),
    Palette(Rc<Vec<u32>>),
    /// Boxes, in the device's units.
    Region(Rc<Vec<[f64; 4]>>),
    /// One zcel has no use for.
    Other,
}

impl State {
    pub(super) fn select(&mut self, object: &Object) {
        match object {
            Object::Pen(pen) => self.pen = pen.clone(),
            Object::Brush(brush) => self.brush = brush.clone(),
            Object::Font(font) => self.font = font.clone(),
            Object::Palette(palette) => self.palette = palette.clone(),
            Object::Region(_) | Object::Other => {}
        }
    }
}

/// The records of a file: each its kind and its bytes. A record that runs
/// past the end, or is too short to be one, ends them.
fn records(bytes: &[u8]) -> impl Iterator<Item = (u32, Bytes<'_>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let head = Bytes(bytes.get(at..)?);
        let (kind, size) = (head.u32(0)?, head.u32(4)? as usize);
        if size < 8 {
            return None;
        }
        let record = head.slice(0, size)?;
        at += size;
        Some((kind, Bytes(record)))
    })
}

const COMMENT: u32 = 70;

/// The newer records in a comment, if it holds them.
fn plus_part<'a>(record: &Bytes<'a>) -> Option<&'a [u8]> {
    let data = record.part(Some(12), record.u32(8))?;
    data.strip_prefix(b"EMF+")
}

pub(super) fn play(bytes: &[u8], player: &mut Player) -> Option<()> {
    let (1, head) = records(bytes).next()? else {
        return None;
    };
    let device = head.point(72).filter(|d| d.0 > 0. && d.1 > 0.)?;
    let exact = (head.0.len() >= 108)
        .then(|| head.point(100))
        .flatten()
        .filter(|m| m.0 > 0. && m.1 > 0.)
        .map(|m| (m.0 / 1000., m.1 / 1000.));
    let mm = match exact {
        Some(mm) => mm,
        None => head.point(80).filter(|m| m.0 > 0. && m.1 > 0.)?,
    };
    player.per_mm = (device.0 / mm.0, device.1 / mm.1);
    // The frame, in hundredths of a millimetre, is what fills the picture.
    let frame = head.rect(24)?;
    let side = |from: f64, to: f64, per_mm: f64| (from / 100. * per_mm, to / 100. * per_mm);
    let (l, r) = side(frame[0], frame[2], player.per_mm.0);
    let (t, b) = side(frame[1], frame[3], player.per_mm.1);
    let [l, t, r, b] = if r > l && b > t {
        [l, t, r, b]
    } else {
        let [l, t, r, b] = head.rect(8)?;
        [l, t, r + 1., b + 1.]
    };
    if r <= l || b <= t {
        return None;
    }
    player.to_canvas = Affine::translate(-l, -t)
        .then(Affine::scale(1. / (r - l), 1. / (b - t)))
        .then(player.to_canvas);

    let newer: Vec<&[u8]> = records(bytes)
        .filter(|(kind, _)| *kind == COMMENT)
        .filter_map(|(_, record)| plus_part(&record))
        .collect();
    let mut newer = plus::Plus::new(&newer, &mut player.canvas);
    let mut objects: HashMap<u32, Object> = HashMap::new();
    for (kind, record) in records(bytes) {
        if kind == 14 || player.canvas.is_spent() {
            break;
        }
        if let Some(plus) = &mut newer {
            if kind == COMMENT {
                if let Some(part) = plus_part(&record) {
                    player.quiet = false;
                    plus.play(part, player);
                }
                continue;
            }
            // The older records draw where the newer ones hand over, and
            // elsewhere only change what those may count on.
            player.quiet = !plus.hands_over;
        }
        // A record that says too little draws nothing.
        let _ = one(kind, &record, player, &mut objects);
    }
    Some(())
}

fn stock(number: u32) -> Option<Object> {
    let brush = |v: u8| Object::Brush(Rc::new(Brush::Solid([v, v, v, 255])));
    let font = |family: &str, height: f64| {
        Object::Font(Rc::new(Font {
            family: family.to_owned(),
            height,
            ..Font::default()
        }))
    };
    Some(match number {
        0 | 18 => brush(255),
        1 => brush(0xc0),
        2 => brush(0x80),
        3 => brush(0x40),
        4 => brush(0),
        5 => Object::Brush(Rc::new(Brush::None)),
        6 => Object::Pen(Rc::new(Pen::solid(WHITE, 0.))),
        7 | 19 => Object::Pen(Rc::new(Pen::solid(BLACK, 0.))),
        8 => Object::Pen(Rc::new(no_pen())),
        10 | 11 | 16 => font("Courier New", -12.),
        12..=14 => font("Arial", -13.),
        17 => font("Microsoft Sans Serif", -11.),
        _ => return None,
    })
}

pub(super) fn no_pen() -> Pen {
    Pen {
        brush: Brush::None,
        ..Pen::solid(BLACK, 0.)
    }
}

/// Points from a place in a record on, of four or two bytes a number; as
/// many as are there.
fn points(r: &Bytes, at: usize, count: u32, short: bool) -> Vec<Point> {
    let each = if short { 4 } else { 8 };
    let there = r.0.len().saturating_sub(at) / each;
    (0..(count as usize).min(there))
        .filter_map(|i| {
            if short {
                r.short_point(at + i * each)
            } else {
                r.point(at + i * each)
            }
        })
        .collect()
}

/// The boxes of a region's data.
fn region(data: &[u8]) -> Vec<[f64; 4]> {
    let r = Bytes(data);
    let count = r.u32(8).unwrap_or(0) as usize;
    let there = data.len().saturating_sub(32) / 16;
    (0..count.min(there))
        .filter_map(|i| r.rect(32 + i * 16))
        .collect()
}

/// A bitmap of a record, by the places of its header and its dots there.
fn bitmap(r: &Bytes, at: usize, usage: usize, player: &mut Player) -> Option<Bitmap> {
    let header = r.part(r.u32(at), r.u32(at + 4)).filter(|h| !h.is_empty())?;
    let bits = r.part(r.u32(at + 8), r.u32(at + 12)).unwrap_or_default();
    read_bitmap(header, bits, r.u32(usage)? == 1, player)
}

pub(super) fn read_bitmap(
    header: &[u8],
    bits: &[u8],
    from_palette: bool,
    player: &mut Player,
) -> Option<Bitmap> {
    let palette = player.state.palette.clone();
    let table = if from_palette {
        Table::Palette(&palette)
    } else {
        Table::Rgb
    };
    Bitmap::read(header, bits, &table, &mut player.canvas)
}

/// The corners of a box: top left, top right, bottom left.
pub(super) fn corners(x: f64, y: f64, w: f64, h: f64) -> [Point; 3] {
    [(x, y), (x + w, y), (x, y + h)]
}

/// Which rows a place counted from the foot of a bitmap means.
pub(super) fn from_foot(map: &Bitmap, header: &[u8], y: f64, h: f64) -> f64 {
    let down = Bytes(header).u32(0) != Some(12) && Bytes(header).i32(8).is_some_and(|v| v < 0);
    if down {
        y
    } else {
        f64::from(map.height) - y - h
    }
}

/// Plays one record; nothing comes of one that is too short.
#[allow(clippy::too_many_lines)]
fn one(
    kind: u32,
    r: &Bytes,
    player: &mut Player,
    objects: &mut HashMap<u32, Object>,
) -> Option<()> {
    let make = |object: Object, objects: &mut HashMap<u32, Object>| {
        r.u32(8).map(|number| objects.insert(number, object));
    };
    match kind {
        // Lines, curves and shapes through points.
        2 | 4 | 85 | 87 => {
            let at = points(r, 28, r.u32(24)?, kind > 80);
            player.polyline(&at, matches!(kind, 2 | 85));
        }
        3 | 86 => {
            let at = points(r, 28, r.u32(24)?, kind > 80);
            player.figures(&[&at], false, true);
        }
        5 | 6 | 88 | 89 => {
            let at = points(r, 28, r.u32(24)?, kind > 80);
            player.steps(&at, matches!(kind, 5 | 88));
        }
        7 | 8 | 90 | 91 => {
            let count = r.u32(24)? as usize;
            let counts = r.slice(32, count.checked_mul(4)?)?;
            let all = points(r, 32 + counts.len(), r.u32(28)?, kind > 80);
            let mut rest = &all[..];
            let mut figures = Vec::new();
            for n in counts.as_chunks::<4>().0 {
                let n = (u32::from_le_bytes(*n) as usize).min(rest.len());
                let (one, more) = rest.split_at(n);
                figures.push(one);
                rest = more;
            }
            player.figures(&figures, false, matches!(kind, 8 | 91));
        }
        56 | 92 => {
            let count = r.u32(24)?;
            let at = points(r, 28, count, kind > 80);
            let kinds = r.0.get(28 + at.len() * if kind > 80 { 4 } else { 8 }..)?;
            player.poly_draw(&at, kinds);
        }

        // The window, the viewport and the world.
        9 => player.state.window.1 = r.point(8)?,
        10 => player.state.window.0 = r.point(8)?,
        11 => player.state.viewport.1 = r.point(8)?,
        12 => player.state.viewport.0 = r.point(8)?,
        31 | 32 => {
            let share = |at: usize| Some(r.long(at)? / r.long(at + 4).filter(|v| *v != 0.)?);
            let (x, y) = (share(8)?, share(16)?);
            let ext = if kind == 31 {
                &mut player.state.viewport.1
            } else {
                &mut player.state.window.1
            };
            *ext = (ext.0 * x, ext.1 * y);
        }
        17 => player.state.map_mode = r.u32(8)?,
        35 => {
            player.state.world = r.matrix(8)?;
            player.state.advanced = true;
        }
        36 => {
            let world = player.state.world;
            player.state.world = match r.u32(32)? {
                1 => Affine::IDENTITY,
                2 => r.matrix(8)?.then(world),
                3 => world.then(r.matrix(8)?),
                4 => r.matrix(8)?,
                _ => world,
            };
            player.state.advanced = true;
        }

        // How it draws.
        13 => player.state.brush_origin = r.point(8)?,
        18 => player.state.opaque = r.u32(8)? != 1,
        19 => player.state.winding = r.u32(8)? == 2,
        20 => player.state.mix = r.u32(8)?,
        22 => player.state.align = r.u32(8)?,
        24 => player.state.text_color = player.color(r.u32(8)?),
        25 => player.state.ground = player.color(r.u32(8)?),
        27 => player.move_to(r.point(8)?),
        33 => player.save(),
        34 => player.restore(r.i32(8)?),
        57 => player.state.clockwise = r.u32(8)? == 2,
        120 => player.state.justify = (r.long(8)?, r.long(12)?),

        // What it draws with.
        37 | 48 => {
            let number = r.u32(8)?;
            let object = if number >> 31 == 1 {
                stock(number & 0x7fff_ffff)
            } else {
                objects.get(&number).cloned()
            };
            player.state.select(&object?);
        }
        38 => {
            let style = r.u32(12)?;
            let pen = match Pen::style(style) {
                Some(dash) => Pen {
                    dash,
                    // One within the frame has sharp corners.
                    join: if style & 15 == 6 {
                        Join::Miter
                    } else {
                        Join::Round
                    },
                    ..Pen::solid(player.color(r.u32(24)?), r.long(16)?.abs())
                },
                None => no_pen(),
            };
            make(Object::Pen(Rc::new(pen)), objects);
        }
        39 => {
            let color = player.color(r.u32(16)?);
            let brush = match r.u32(12)? {
                0 => Brush::Solid(color),
                2 => Brush::Hatch(r.u32(20)?, color),
                _ => Brush::None,
            };
            make(Object::Brush(Rc::new(brush)), objects);
        }
        40 => {
            objects.remove(&r.u32(8)?);
        }
        49 => {
            let count = usize::from(r.u16(14)?);
            let colors = r.0.get(16..)?.as_chunks::<4>().0;
            let colors = colors
                .iter()
                .take(count)
                .map(|c| u32::from_le_bytes(*c) & 0xff_ffff)
                .collect();
            make(Object::Palette(Rc::new(colors)), objects);
        }
        82 => {
            let name = r.0.get(40..r.0.len().min(104))?;
            let family: String = wide(name, &[])
                .0
                .into_iter()
                .take_while(|c| *c != '\0')
                .collect();
            // Fonts are looked for among all there are.
            if !player.canvas.spend(20_000) {
                return None;
            }
            let font = Font {
                // One written on its side starts with this.
                family: player
                    .letters
                    .family(family.trim_start_matches('@'), r.u8(39)?),
                height: r.long(12)?,
                width: r.long(16)?,
                turn: r.long(20)? / 10.,
                bold: r.i32(28)? >= 600,
                italic: r.u8(32)? != 0,
                underline: r.u8(33)? != 0,
                strike: r.u8(34)? != 0,
                charset: r.u8(35)?,
            };
            make(Object::Font(Rc::new(font)), objects);
        }
        93 | 94 => {
            let map = bitmap(r, 16, 12, player)?;
            let brush = Brush::Tile {
                map: Rc::new(map),
                mono: kind == 93,
            };
            make(Object::Brush(Rc::new(brush)), objects);
        }
        95 => {
            let style = r.u32(28)?;
            let color = player.color(r.u32(40)?);
            let width = if style & 0x10000 != 0 {
                r.long(32)?.abs()
            } else {
                0.
            };
            let pen = match (Pen::style(style), r.u32(36)?) {
                (None, _) | (_, 1) => no_pen(),
                (Some(dash), brush) => {
                    let (cap, join) = Pen::ends(style);
                    let own: Vec<f64> = if style & 0xf == 7 {
                        let count = (r.u32(48)? as usize).min(16);
                        (0..count)
                            .filter_map(|i| r.u32(52 + i * 4))
                            .map(f64::from)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    Pen {
                        brush: match brush {
                            2 => Brush::Hatch(r.u32(44)?, color),
                            3 | 5 | 6 => match bitmap(r, 12, 40, player) {
                                Some(map) => Brush::Tile {
                                    map: Rc::new(map),
                                    mono: false,
                                },
                                None => Brush::Solid(color),
                            },
                            _ => Brush::Solid(color),
                        },
                        width,
                        dash,
                        own_dash: own.into(),
                        early: false,
                        cap,
                        join,
                    }
                }
            };
            make(Object::Pen(Rc::new(pen)), objects);
        }

        // Shapes.
        15 => {
            let color = player.color(r.u32(16)?);
            player.set_pixel(r.point(8)?, color);
        }
        41 => player.angle_arc(r.point(8)?, f64::from(r.u32(16)?), r.real(20)?, r.real(24)?),
        42 => player.ellipse(r.rect(8)?),
        43 => player.rectangle(r.rect(8)?),
        44 => player.round_rectangle(r.rect(8)?, r.point(24)?),
        45..=47 | 55 => {
            let arc = match kind {
                45 => Arc::Open,
                46 => Arc::Chord,
                47 => Arc::Pie,
                _ => Arc::On,
            };
            player.arc(r.rect(8)?, r.point(24)?, r.point(32)?, arc);
        }
        54 => player.line_to(r.point(8)?),
        118 => {
            let (count, shapes, mode) = (r.u32(24)?, r.u32(28)?, r.u32(32)?);
            let corner = |i: u32| -> Option<(Point, [u8; 4])> {
                if i >= count {
                    return None;
                }
                let at = 36 + i as usize * 16;
                let part = |i: usize| r.u8(at + 9 + i * 2);
                Some((r.point(at)?, [part(0)?, part(1)?, part(2)?, 255]))
            };
            let list = 36 + (count as usize).checked_mul(16)?;
            let size = if mode == 2 { 3 } else { 2 };
            for i in 0..shapes as usize {
                let at = |k: usize| corner(r.u32(list + (i * size + k) * 4)?);
                if mode == 2 {
                    player.gradient(&[at(0)?, at(1)?, at(2)?], None);
                } else {
                    player.gradient(&[at(0)?, at(1)?], Some(mode == 1));
                }
            }
        }

        // Paths.
        59 => player.begin_path(),
        60 => player.end_path(),
        61 => player.close_figure(),
        62 => player.draw_path(true, false),
        63 => player.draw_path(true, true),
        64 => player.draw_path(false, true),
        66 => player.widen_path(),
        67 => player.clip_path(Combine::from_gdi(r.u32(8)?)?),
        68 => player.abort_path(),

        // Clips and regions.
        26 => player.offset_clip(r.point(8)?),
        28 => player.clip_meta(),
        29 => player.clip_rect(r.rect(8)?, Combine::Diff),
        30 => player.clip_rect(r.rect(8)?, Combine::And),
        75 => {
            let how = Combine::from_gdi(r.u32(12)?)?;
            match r.part(Some(16), r.u32(8)) {
                Some(data) if data.len() >= 32 => player.clip_region(&region(data), how),
                _ => player.clip_none(),
            }
        }
        71 | 72 => {
            let brush = match objects.get(&r.u32(28)?) {
                Some(Object::Brush(brush)) => brush.clone(),
                _ => match stock(r.u32(28)? & 0x7fff_ffff)? {
                    Object::Brush(brush) => brush,
                    _ => return None,
                },
            };
            let (data, frame) = if kind == 71 {
                (r.0.get(32..)?, None)
            } else {
                (r.0.get(40..)?, Some(r.point(32)?))
            };
            player.region(&region(data), &brush, frame, false);
        }
        73 | 74 => {
            let brush = player.state.brush.clone();
            player.region(&region(r.0.get(28..)?), &brush, None, kind == 73);
        }

        // Bitmaps.
        76 | 77 | 78 | 114 | 116 => {
            let ([x, y], [w, h]) = ([r.long(24)?, r.long(28)?], [r.long(32)?, r.long(36)?]);
            let how = r.u32(40)?;
            let put = match kind {
                114 => Put::Blend {
                    alpha: (how >> 16) as u8,
                    own: how >> 24 & 1 != 0,
                },
                116 => {
                    let [r, g, b, _] = player.color(how);
                    Put::But([r, g, b])
                }
                _ => Put::Rop((how >> 16) as u8),
            };
            let to = corners(x, y, w, h);
            if let Put::Rop(rop) = put
                && !uses_source(rop)
            {
                player.image(None, to, &put);
                return Some(());
            }
            let mut map = bitmap(r, 84, 80, player)?;
            if matches!(put, Put::Blend { own: true, .. }) {
                // Its colours are multiplied by their opacity.
                for [r, g, b, a] in &mut map.rgba {
                    for v in [r, g, b] {
                        *v = (u32::from(*v) * 255 / u32::from((*a).max(1))).min(255) as u8;
                    }
                }
            }
            // The source's own transform gives its places in dots.
            let of = r.matrix(52).unwrap_or(Affine::IDENTITY);
            let (sx, sy) = of.apply((r.long(44)?, r.long(48)?));
            let (sw, sh) = match kind {
                76 | 78 => (w, h),
                _ => (r.long(100)?, r.long(104)?),
            };
            if kind == 78 {
                mask(r, 100, &mut map, (sx, sy), player);
                player.image(
                    Some((&map, [sx, sy, sw * of.a, sh * of.d])),
                    to,
                    &Put::Blend {
                        alpha: 255,
                        own: true,
                    },
                );
                return Some(());
            }
            player.image(Some((&map, [sx, sy, sw * of.a, sh * of.d])), to, &put);
        }
        79 => {
            let to = [r.point(24)?, r.point(32)?, r.point(40)?];
            let mut map = bitmap(r, 96, 92, player)?;
            let of = r.matrix(64).unwrap_or(Affine::IDENTITY);
            let (sx, sy) = of.apply((r.long(48)?, r.long(52)?));
            let (sw, sh) = (r.long(56)? * of.a, r.long(60)? * of.d);
            let masked = mask(r, 112, &mut map, (sx, sy), player);
            let put = if masked {
                Put::Blend {
                    alpha: 255,
                    own: true,
                }
            } else {
                Put::Rop(0xcc)
            };
            player.image(Some((&map, [sx, sy, sw, sh])), to, &put);
        }
        80 | 81 => {
            let ([x, y], [sx, sy]) = ([r.long(24)?, r.long(28)?], [r.long(32)?, r.long(36)?]);
            let (sw, sh) = (r.long(40)?, r.long(44)?);
            let (put, w, h) = if kind == 81 {
                let put = Put::Rop((r.u32(68)? >> 16) as u8);
                (put, r.long(72)?, r.long(76)?)
            } else {
                (Put::Rop(0xcc), sw, sh)
            };
            let to = corners(x, y, w, h);
            if let Put::Rop(rop) = put
                && !uses_source(rop)
            {
                player.image(None, to, &put);
                return Some(());
            }
            let map = bitmap(r, 48, 64, player)?;
            let header = r.part(r.u32(48), r.u32(52))?;
            let top = from_foot(&map, header, sy, sh);
            player.image(Some((&map, [sx, top, sw, sh])), to, &put);
        }

        // Text.
        83 | 84 => {
            let count = r.u32(44)? as usize;
            let options = r.u32(52)?;
            let start = r.u32(48)? as usize;
            let charset = player.state.font.charset;
            // Each letter's step, and with this option its rise.
            let pairs = options & 0x2000 != 0;
            let each = if pairs { 8 } else { 4 };
            let table = r
                .u32(72)
                .filter(|at| *at > 0)
                .and_then(|at| r.slice(at as usize, count.checked_mul(each)?));
            let step = |i: usize, k: usize| Bytes(table?).long(i * each + k * 4);
            let steps: Vec<f64> = (0..count).map_while(|i| step(i, 0)).collect();
            let rises: Vec<f64> = if pairs {
                (0..count).map_while(|i| step(i, 1)).collect()
            } else {
                Vec::new()
            };
            let (text, steps) = if kind == 83 {
                let (text, one) = narrow(r.slice(start, count)?, charset);
                let steps = if one { steps } else { Vec::new() };
                (Text::Chars(text.chars().collect()), steps)
            } else {
                let units = r.slice(start, count.checked_mul(2)?)?;
                if options & 0x10 != 0 {
                    let ids = units.as_chunks::<2>().0;
                    let ids = ids.iter().map(|u| u16::from_le_bytes(*u)).collect();
                    (Text::Ids(ids), steps)
                } else {
                    let (text, steps) = wide(units, &steps);
                    (Text::Chars(text), steps)
                }
            };
            let line = Line {
                at: r.point(36)?,
                text,
                steps,
                rises,
                rect: (options & 6 != 0).then(|| r.rect(56)).flatten(),
                fill_rect: options & 2 != 0,
                cut: options & 4 != 0,
            };
            set(player, &line, r.u32(24)?);
        }
        108 => {
            let count = r.u32(16)? as usize;
            let options = r.u32(20)?;
            let has_rect = options & 0x100 == 0;
            let start = if has_rect { 52 } else { 36 };
            let text: Vec<char> = if options & 0x200 != 0 {
                r.slice(start, count)?
                    .iter()
                    .map(|b| char::from(*b))
                    .collect()
            } else {
                wide(r.slice(start, count.checked_mul(2)?)?, &[]).0
            };
            let line = Line {
                at: r.point(8)?,
                text: Text::Chars(text),
                steps: Vec::new(),
                rises: Vec::new(),
                rect: (has_rect && options & 6 != 0).then(|| r.rect(36)).flatten(),
                fill_rect: options & 2 != 0,
                cut: options & 4 != 0,
            };
            set(player, &line, r.u32(24)?);
        }
        _ => {}
    }
    Some(())
}

/// Sets a line in the graphics mode its record gives.
fn set(player: &mut Player, line: &Line, mode: u32) {
    let before = std::mem::replace(&mut player.state.advanced, mode == 2);
    player.text(line);
    player.state.advanced = before;
}

/// Clears the dots of a bitmap that a record's mask leaves out, if it has
/// one. `at` is where the mask's place is, before its bitmap.
fn mask(r: &Bytes, at: usize, map: &mut Bitmap, (sx, sy): Point, player: &mut Player) -> bool {
    map.rgba.iter_mut().for_each(|c| c[3] = 255);
    let (Some((mx, my)), Some(mask)) = (r.point(at), bitmap(r, at + 12, at + 8, player)) else {
        return false;
    };
    let (dx, dy) = ((mx - sx) as i32, (my - sy) as i32);
    for y in 0..map.height {
        for x in 0..map.width {
            let (u, v) = (x.saturating_add(dx), y.saturating_add(dy));
            let seen = (0..mask.width).contains(&u)
                && (0..mask.height).contains(&v)
                && mask.at(u, v)[0] >= 128;
            if !seen {
                map.rgba[(y * map.width + x) as usize][3] = 0;
            }
        }
    }
    true
}
