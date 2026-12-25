//! Windows metafiles (.emf and .wmf): the drawings Office programs leave
//! of what was copied out of them, and of the objects they embed. A
//! metafile is a list of calls to GDI, Windows' older way to draw. zcel
//! plays them itself, on every system, into pixels at the size asked for:
//! `emf.rs` and `wmf.rs` read the records ([MS-EMF], [MS-WMF]), `plus.rs`
//! those of the newer kind that EMF files carry in comments
//! ([MS-EMFPLUS]), `player.rs` keeps GDI's state and draws its shapes,
//! and `canvas.rs` holds the pixels. Excel draws a file of both kinds from
//! its newer records, and so does zcel where it knows them all.
//!
//! A file comes from anybody, so every length and place in it is checked
//! against what is there, and bitmaps and paths have a largest size. A page
//! is given up after so much work (`Canvas::spend`), or when bitmaps and
//! clips take so much memory together (`Canvas::hold`), showing what was
//! drawn by then. All that takes longer than reading a record is counted,
//! before it is done and whether or not it shows: a record of a few bytes
//! can draw a path of a million steps again, or one far off the page.

mod canvas;
mod dib;
mod emf;
mod player;
mod plus;
mod text;
mod wmf;

pub(crate) use canvas::edge_work;

use zcel_core::shape::mark::{Affine, Point};

use crate::pdf::FontBook;

/// Plays the metafile in `bytes` on a bare page of so many pixels, where
/// `place` puts the picture's own square, 0 to 1 a side. The pixels are
/// red, green, blue and opacity, multiplied by it. `None` for what is no
/// metafile, or one zcel cannot draw.
pub(crate) fn draw(
    bytes: &[u8],
    place: Affine,
    (width, height): (u32, u32),
    dot: f64,
    fonts: &FontBook,
) -> Option<Vec<[u8; 4]>> {
    let canvas = canvas::Canvas::new(width, height)?;
    let mut player = player::Player::new(canvas, place, dot, fonts);
    let read = if bytes.get(40..44) == Some(b" EMF") {
        emf::play(bytes, &mut player)
    } else {
        wmf::play(bytes, &mut player)
    };
    read?;
    Some(player.canvas.into_pixels())
}

/// Bytes with numbers in them, the low byte first. Places past the end
/// hold nothing.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn slice(&self, at: usize, count: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(count)?)
    }

    /// The bytes a record gives by its own place and count.
    fn part(&self, at: Option<u32>, count: Option<u32>) -> Option<&'a [u8]> {
        self.slice(at? as usize, count? as usize)
    }

    fn array<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        self.slice(at, N)?.try_into().ok()
    }

    fn u8(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    fn u16(&self, at: usize) -> Option<u16> {
        self.array(at).map(u16::from_le_bytes)
    }

    fn i16(&self, at: usize) -> Option<i16> {
        self.array(at).map(i16::from_le_bytes)
    }

    fn u32(&self, at: usize) -> Option<u32> {
        self.array(at).map(u32::from_le_bytes)
    }

    fn i32(&self, at: usize) -> Option<i32> {
        self.array(at).map(i32::from_le_bytes)
    }

    fn long(&self, at: usize) -> Option<f64> {
        self.i32(at).map(f64::from)
    }

    /// A real number, nothing for one that is not finite.
    fn real(&self, at: usize) -> Option<f64> {
        self.array(at)
            .map(f32::from_le_bytes)
            .filter(|v| v.is_finite())
            .map(f64::from)
    }

    /// Two whole numbers of four bytes.
    fn point(&self, at: usize) -> Option<Point> {
        Some((self.long(at)?, self.long(at + 4)?))
    }

    /// Two of two bytes.
    fn short_point(&self, at: usize) -> Option<Point> {
        Some((f64::from(self.i16(at)?), f64::from(self.i16(at + 2)?)))
    }

    fn real_point(&self, at: usize) -> Option<Point> {
        Some((self.real(at)?, self.real(at + 4)?))
    }

    /// Left, top, right and bottom.
    fn rect(&self, at: usize) -> Option<[f64; 4]> {
        let ((l, t), (r, b)) = (self.point(at)?, self.point(at + 8)?);
        Some([l, t, r, b])
    }

    fn matrix(&self, at: usize) -> Option<Affine> {
        Some(Affine {
            a: self.real(at)?,
            b: self.real(at + 4)?,
            c: self.real(at + 8)?,
            d: self.real(at + 12)?,
            e: self.real(at + 16)?,
            f: self.real(at + 20)?,
        })
    }
}

/// Bytes of text in the code page a font's character set names, and
/// whether each is one character.
fn narrow(bytes: &[u8], charset: u8) -> (String, bool) {
    use encoding_rs as e;
    let encoding = match charset {
        // Symbols are their numbers.
        2 => return (bytes.iter().map(|b| char::from(*b)).collect(), true),
        77 => e::MACINTOSH,
        128 => e::SHIFT_JIS,
        129 | 130 => e::EUC_KR,
        134 => e::GBK,
        136 => e::BIG5,
        161 => e::WINDOWS_1253,
        162 => e::WINDOWS_1254,
        163 => e::WINDOWS_1258,
        177 => e::WINDOWS_1255,
        178 => e::WINDOWS_1256,
        186 => e::WINDOWS_1257,
        204 => e::WINDOWS_1251,
        222 => e::WINDOWS_874,
        238 => e::WINDOWS_1250,
        _ => e::WINDOWS_1252,
    };
    let text = encoding.decode_without_bom_handling(bytes).0.into_owned();
    let one = encoding.is_single_byte();
    (text, one)
}

/// Characters of two bytes, and the widths given for them, a pair's added
/// up.
fn wide(units: &[u8], steps: &[f64]) -> (Vec<char>, Vec<f64>) {
    let units = units.as_chunks::<2>().0;
    let mut text = Vec::with_capacity(units.len());
    let mut out = Vec::with_capacity(steps.len());
    let mut at = 0;
    for c in char::decode_utf16(units.iter().map(|u| u16::from_le_bytes(*u))) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        text.push(c);
        if let Some(steps) = steps.get(at..at + c.len_utf16()) {
            out.push(steps.iter().sum());
        }
        at += c.len_utf16();
    }
    (text, out)
}
