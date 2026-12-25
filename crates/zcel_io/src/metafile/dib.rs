//! Bitmaps as metafiles hold them: a header, colours and rows of dots,
//! plain or run-length packed.

use super::Bytes;
use super::canvas::{Canvas, Held};

/// The most dots of a bitmap that is drawn.
const MOST: u64 = 1 << 25;

/// A bitmap's dots, top row first: red, green, blue and opacity.
pub(super) struct Bitmap {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) rgba: Vec<[u8; 4]>,
    /// One bit a dot: where a pattern of these is drawn, a set bit is the
    /// ground and the other the ink.
    pub(super) two: bool,
    _held: Held,
}

/// What the colours of a table are: colours, or places in the palette.
pub(super) enum Table<'a> {
    Rgb,
    Palette(&'a [u32]),
}

impl Bitmap {
    /// `None` if so many dots are too many, by themselves or for what the
    /// page may still cost, which each counts for `each` times.
    fn bare(width: i32, height: i32, each: u64, canvas: &mut Canvas) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let count = width as u64 * height as u64;
        if count > MOST || !canvas.spend(each * count + 256) {
            return None;
        }
        Some(Self {
            width,
            height,
            _held: canvas.hold(4 * count)?,
            rgba: vec![[0, 0, 0, 255]; count as usize],
            two: false,
        })
    }

    /// A bitmap from its header, with the colours behind it, and its dots.
    pub(super) fn read(
        header: &[u8],
        bits: &[u8],
        table: &Table,
        canvas: &mut Canvas,
    ) -> Option<Self> {
        let h = Bytes(header);
        let size = h.u32(0)? as usize;
        let (width, height, depth, packing, used);
        if size == 12 {
            width = i32::from(h.u16(4)?);
            height = i32::from(h.u16(6)?);
            depth = h.u16(10)?;
            (packing, used) = (0, 0);
        } else if size >= 40 {
            width = h.i32(4)?;
            height = h.i32(8)?;
            depth = h.u16(14)?;
            packing = h.u32(16)?;
            used = h.u32(32)? as usize;
        } else {
            return None;
        }
        // Counted from the foot unless the height says otherwise.
        let (rows, down) = (height.checked_abs()?, height < 0);
        if matches!(packing, 4 | 5) {
            return Self::packed(bits, canvas);
        }
        let mut out = Self::bare(width, rows, 3, canvas)?;
        let (w, h_) = (width as usize, rows as usize);

        let mut colors: Vec<[u8; 4]> = Vec::new();
        let mut at = size;
        if depth <= 8 {
            let all = 1 << depth;
            let count = if used == 0 { all } else { used.min(all) };
            for _ in 0..count {
                let color = match table {
                    Table::Palette(palette) => {
                        let index = usize::from(h.u16(at)?);
                        at += 2;
                        let color = palette.get(index).copied().unwrap_or(0);
                        [color as u8, (color >> 8) as u8, (color >> 16) as u8, 255]
                    }
                    Table::Rgb => {
                        let color = [h.u8(at + 2)?, h.u8(at + 1)?, h.u8(at)?, 255];
                        at += if size == 12 { 3 } else { 4 };
                        color
                    }
                };
                colors.push(color);
            }
        }
        out.two = depth == 1;
        let color = |i: usize| colors.get(i).copied().unwrap_or([0, 0, 0, 255]);

        if matches!(packing, 1 | 2) && matches!(depth, 4 | 8) {
            let places = unpack(bits, w, h_, depth == 4);
            for (i, place) in places.iter().enumerate() {
                let (x, y) = (i % w, i / w);
                let y = if down { y } else { h_ - 1 - y };
                out.rgba[y * w + x] = color(usize::from(*place));
            }
            return Some(out);
        }
        // Which bits of a dot are which colour.
        let masks = match (packing, depth) {
            (3, _) => [h.u32(40)?, h.u32(44)?, h.u32(48)?],
            (_, 16) => [0x7c00, 0x03e0, 0x001f],
            _ => [0xff_0000, 0xff00, 0xff],
        };
        let stride = (w * usize::from(depth)).div_ceil(32) * 4;
        for (row, line) in bits.chunks(stride.max(1)).take(h_).enumerate() {
            let y = if down { row } else { h_ - 1 - row };
            let line = Bytes(line);
            for x in 0..w {
                let dot = match depth {
                    1 => line
                        .u8(x / 8)
                        .map(|b| color(usize::from(b >> (7 - x % 8) & 1))),
                    4 => line
                        .u8(x / 2)
                        .map(|b| color(usize::from(if x % 2 == 0 { b >> 4 } else { b & 15 }))),
                    8 => line.u8(x).map(|b| color(usize::from(b))),
                    16 => line.u16(x * 2).map(|v| masked(u32::from(v), &masks, 255)),
                    24 => line.slice(x * 3, 3).map(|b| [b[2], b[1], b[0], 255]),
                    // The fourth byte is an opacity only where one is
                    // asked for (see `Player::image`).
                    32 => line.u32(x * 4).map(|v| masked(v, &masks, (v >> 24) as u8)),
                    _ => return None,
                };
                let Some(dot) = dot else {
                    break;
                };
                out.rgba[y * w + x] = dot;
            }
        }
        Some(out)
    }

    /// The size a JPEG or a PNG says it has, if a bitmap may have it.
    pub(super) fn packed_size(bits: &[u8]) -> Option<(i32, i32)> {
        let reader = image::ImageReader::new(std::io::Cursor::new(bits));
        let (w, h) = reader.with_guessed_format().ok()?.into_dimensions().ok()?;
        let fits = w <= 8192 && h <= 8192 && u64::from(w) * u64::from(h) <= MOST;
        fits.then_some((w as i32, h as i32))
    }

    /// A JPEG or a PNG in a bitmap's place, or in an EMF+ image.
    pub(super) fn packed(bits: &[u8], canvas: &mut Canvas) -> Option<Self> {
        // Its size first: unpacking it is what costs.
        let (width, height) = Self::packed_size(bits)?;
        let mut out = Self::bare(width, height, 8, canvas)?;
        // Unpacked, it is there twice more until its dots are taken over.
        let _twice = canvas.hold(8 * out.rgba.len() as u64)?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bits))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(width as u32);
        limits.max_image_height = Some(height as u32);
        limits.max_alloc = Some(1 << 28);
        reader.limits(limits);
        let image = reader.decode().ok()?.into_rgba8();
        if image.dimensions() != (width as u32, height as u32) {
            return None;
        }
        for (to, from) in out.rgba.iter_mut().zip(image.pixels()) {
            *to = from.0;
        }
        Some(out)
    }

    /// A black bitmap for an EMF+ image's dots.
    pub(super) fn made(width: i32, height: i32, canvas: &mut Canvas) -> Option<Self> {
        Self::bare(width, height, 2, canvas)
    }

    /// The header with its colours, of a bitmap whose dots follow at once,
    /// and those dots.
    pub(super) fn split(dib: &[u8], palette: bool) -> Option<(&[u8], &[u8])> {
        let h = Bytes(dib);
        let size = h.u32(0)? as usize;
        let (depth, used, packing) = if size == 12 {
            (h.u16(10)?, 0, 0)
        } else {
            (h.u16(14)?, h.u32(32)? as usize, h.u32(16)?)
        };
        let count = match depth {
            0..=8 if used == 0 => 1 << depth,
            0..=8 => used.min(1 << depth),
            _ => used.min(256),
        };
        let each = match (palette, size) {
            (true, _) => 2,
            (_, 12) => 3,
            _ => 4,
        };
        let masks = if packing == 3 && size == 40 { 12 } else { 0 };
        dib.split_at_checked(size.checked_add(masks + count * each)?)
    }

    pub(super) fn at(&self, x: i32, y: i32) -> [u8; 4] {
        self.rgba[(y * self.width + x) as usize]
    }
}

fn masked(v: u32, masks: &[u32; 3], alpha: u8) -> [u8; 4] {
    let part = |mask: u32| {
        if mask == 0 {
            return 0;
        }
        let shift = mask.trailing_zeros();
        let most = u64::from(mask >> shift);
        (u64::from((v & mask) >> shift) * 255 / most) as u8
    };
    [part(masks[0]), part(masks[1]), part(masks[2]), alpha]
}

/// Run-length packed rows, the bottom one first, as places in the table.
fn unpack(bits: &[u8], w: usize, h: usize, four: bool) -> Vec<u8> {
    let mut out = vec![0; w * h];
    let (mut x, mut y, mut at) = (0usize, 0usize, 0usize);
    let mut put = |x: usize, y: usize, v: u8| {
        if x < w && y < h {
            out[y * w + x] = v;
        }
    };
    while let Some(&[count, value]) = bits.get(at..at + 2).and_then(|b| b.first_chunk::<2>()) {
        at += 2;
        if count > 0 {
            for i in 0..usize::from(count) {
                let v = match (four, i % 2) {
                    (false, _) => value,
                    (true, 0) => value >> 4,
                    (true, _) => value & 15,
                };
                put(x + i, y, v);
            }
            x += usize::from(count);
            continue;
        }
        match value {
            0 => (x, y) = (0, y + 1),
            1 => break,
            2 => {
                let Some(step) = bits.get(at..at + 2) else {
                    break;
                };
                (x, y) = (x + usize::from(step[0]), y + usize::from(step[1]));
                at += 2;
            }
            count => {
                let count = usize::from(count);
                let bytes = if four { count.div_ceil(2) } else { count };
                let Some(run) = bits.get(at..at + bytes) else {
                    break;
                };
                for i in 0..count {
                    let v = match (four, i % 2) {
                        (false, _) => run[i],
                        (true, 0) => run[i / 2] >> 4,
                        (true, _) => run[i / 2] & 15,
                    };
                    put(x + i, y, v);
                }
                x += count;
                at += bytes.next_multiple_of(2);
            }
        }
        if y >= h {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Canvas {
        Canvas::new(10, 10).unwrap()
    }

    fn header(w: i32, h: i32, depth: u16, packing: u32, colors: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        for v in [40, w as u32, h as u32, 1 | u32::from(depth) << 16, packing] {
            out.extend(v.to_le_bytes());
        }
        for v in [0, 0, 0, colors.len() as u32, 0] {
            out.extend(v.to_le_bytes());
        }
        for c in colors {
            out.extend(c.to_le_bytes());
        }
        out
    }

    #[test]
    fn rows_run_from_the_foot_and_runs_unpack() {
        let two = header(9, 2, 1, 0, &[0x0000_00ff, 0x00ff_0000]);
        let bits = [0x80, 0x80, 0, 0, 0, 0, 0, 0];
        let map = Bitmap::read(&two, &bits, &Table::Rgb, &mut page()).unwrap();
        assert!(map.two);
        assert_eq!(map.at(0, 1), [255, 0, 0, 255], "the first row is the last");
        assert_eq!(map.at(8, 1), [255, 0, 0, 255]);
        assert_eq!(map.at(0, 0), [0, 0, 255, 255]);

        let runs = header(4, 2, 8, 1, &[0, 0x0a, 0x0b]);
        // Three of 1, a line's end, then two as they are and the end.
        let bits = [3, 1, 0, 0, 0, 3, 2, 1, 2, 0, 0, 1];
        let map = Bitmap::read(&runs, &bits, &Table::Rgb, &mut page()).unwrap();
        let row = |y| (0..4).map(|x| map.at(x, y)[2]).collect::<Vec<_>>();
        assert_eq!(row(1), [10, 10, 10, 0]);
        assert_eq!(row(0), [11, 10, 11, 0]);

        let high = header(1, -1, 16, 0, &[]);
        let map = Bitmap::read(&high, &[0x1f, 0x7c], &Table::Rgb, &mut page()).unwrap();
        assert_eq!(map.at(0, 0), [255, 0, 255, 255]);
    }

    #[test]
    fn a_bitmap_too_large_or_cut_short_is_no_trouble() {
        let huge = header(i32::MAX, i32::MIN, 24, 0, &[]);
        assert!(Bitmap::read(&huge, &[], &Table::Rgb, &mut page()).is_none());
        let huge = header(1 << 20, 1 << 20, 1, 0, &[0, 1]);
        assert!(Bitmap::read(&huge, &[], &Table::Rgb, &mut page()).is_none());
        let short = header(10, 10, 24, 0, &[]);
        assert!(Bitmap::read(&short, &[1, 2, 3, 4], &Table::Rgb, &mut page()).is_some());
        for end in 0..short.len() {
            let _ = Bitmap::read(&short[..end], &[9; 400], &Table::Rgb, &mut page());
            let _ = Bitmap::split(&short[..end], false);
        }
        // Runs that go on past the ends.
        for depth in [4, 8] {
            let runs = header(3, 3, depth, 1, &[0; 16]);
            for seed in 0..200u8 {
                let bits: Vec<u8> = (0..60).map(|i: u8| i.wrapping_mul(seed)).collect();
                let _ = Bitmap::read(&runs, &bits, &Table::Rgb, &mut page());
            }
        }
    }
}
