//! The pictures of headers and footers: each section of a sheet's odd,
//! first and even headers and footers can hold one, which shows where the
//! section's text has `&G`. What they are and how they show was measured
//! in Excel 365 with `PageSetup`'s pictures and pages exported to PDF.

use std::sync::Arc;

use super::{HeaderFooter, POINTS_PER_INCH};
use crate::Picture;
use crate::shape::effect::Tint;
use crate::shape::mark::{Affine, Mark, Paint, Segment};

/// Pixels at 100% to a point: what marks are measured in.
const PX: f64 = 96. / 72.;

/// Which pages a header is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum HeaderPages {
    /// All pages but those with one of their own.
    #[default]
    Odd,
    First,
    Even,
}

/// A section of a header or footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct HeaderSlot {
    pub pages: HeaderPages,
    pub footer: bool,
    /// Left, centre or right: 0, 1 or 2.
    pub section: usize,
}

impl HeaderSlot {
    /// The name files give the section's picture: `LH`, `CFFIRST`, `RHEVEN`.
    pub fn id(self) -> String {
        let side = ["L", "C", "R"][self.section.min(2)];
        let part = if self.footer { "F" } else { "H" };
        let pages = match self.pages {
            HeaderPages::Odd => "",
            HeaderPages::First => "FIRST",
            HeaderPages::Even => "EVEN",
        };
        format!("{side}{part}{pages}")
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let section = ["L", "C", "R"].iter().position(|s| id.starts_with(s))?;
        let footer = match id.get(1..2)? {
            "H" => false,
            "F" => true,
            _ => return None,
        };
        let pages = match &id[2..] {
            "" => HeaderPages::Odd,
            "FIRST" => HeaderPages::First,
            "EVEN" => HeaderPages::Even,
            _ => return None,
        };
        Some(Self {
            pages,
            footer,
            section,
        })
    }
}

/// How the colours of a header's picture show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeaderPictureColor {
    #[default]
    Automatic,
    Grayscale,
    BlackAndWhite,
}

/// The picture of a section of a header or footer.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderPicture {
    pub picture: Arc<Picture>,
    /// What it is called: its file's name without the ending.
    pub name: String,
    /// The size it shows at, cropped, in points.
    pub width: f32,
    pub height: f32,
    /// What is cut off at the left, the top, the right and the bottom, as
    /// shares of the image; less than nothing adds room.
    pub crop: [f64; 4],
    pub color: HeaderPictureColor,
    /// From 0 to 1, a half being the image's own.
    pub brightness: f64,
    pub contrast: f64,
    /// Whether its height and width change together.
    pub keeps_shape: bool,
}

impl HeaderPicture {
    /// The brightness and contrast Excel's Washout sets.
    pub const WASHOUT: (f64, f64) = (0.85, 0.15);

    /// `picture` as it is put in a header: at the size its dots per inch
    /// give it.
    pub fn new(picture: Arc<Picture>, name: String) -> Self {
        let mut made = Self {
            picture,
            name,
            width: 0.,
            height: 0.,
            crop: [0.; 4],
            color: HeaderPictureColor::Automatic,
            brightness: 0.5,
            contrast: 0.5,
            keeps_shape: true,
        };
        (made.width, made.height) = made.natural_size();
        made
    }

    /// The size of the whole image at its own dots per inch, in points.
    pub fn natural_size(&self) -> (f32, f32) {
        let (w, h) = self
            .picture
            .pixel_size()
            .map_or((96., 96.), |(w, h)| (w as f32, h as f32));
        let (across, down) = dots_per_inch(&self.picture.bytes).unwrap_or((96., 96.));
        (w / across * POINTS_PER_INCH, h / down * POINTS_PER_INCH)
    }

    /// The size the whole image has with this one's scale, in points.
    pub fn whole_size(&self) -> (f32, f32) {
        let [l, t, r, b] = self.crop;
        let of = |shown: f32, cut: f64| shown / (1. - cut).max(0.01) as f32;
        (of(self.width, l + r), of(self.height, t + b))
    }

    /// What is done to the image's colours; printed in black and white
    /// they are greys.
    fn tints(&self, black_and_white: bool) -> Vec<Tint> {
        let mut out = Vec::new();
        if self.brightness != 0.5 || self.contrast != 0.5 {
            out.push(Tint::Light {
                bright: 2. * self.brightness - 1.,
                contrast: 2. * self.contrast - 1.,
            });
        }
        match self.color {
            HeaderPictureColor::BlackAndWhite => out.push(Tint::TwoLevel(0.5)),
            HeaderPictureColor::Automatic if !black_and_white => {}
            _ => out.push(Tint::Gray),
        }
        out
    }

    /// What it is drawn with, in pixels at 100% from its corner.
    pub fn marks(&self, black_and_white: bool) -> Arc<[Mark]> {
        let (w, h) = (f64::from(self.width) * PX, f64::from(self.height) * PX);
        let [l, t, r, b] = self.crop;
        let to_image = Affine::scale((1. - l - r) / w.max(1e-6), (1. - t - b) / h.max(1e-6))
            .then(Affine::translate(l, t));
        let path = vec![
            Segment::Move((0., 0.)),
            Segment::Line((w, 0.)),
            Segment::Line((w, h)),
            Segment::Line((0., h)),
            Segment::Close,
        ];
        [Mark::Fill {
            path,
            paint: Paint::Picture {
                picture: self.picture.clone(),
                to_image,
                tiled: false,
                alpha: 1.,
                tints: self.tints(black_and_white).into(),
            },
        }]
        .into()
    }
}

impl HeaderFooter {
    /// Which of its headers page `number` shows (1 for the first page
    /// printed, whatever sheet it is of and whatever number it shows).
    pub fn pages_of(&self, number: usize) -> HeaderPages {
        if self.different_first && number == 1 {
            HeaderPages::First
        } else if self.different_odd_even && number.is_multiple_of(2) {
            HeaderPages::Even
        } else {
            HeaderPages::Odd
        }
    }

    /// The picture of a section, where it has one.
    pub fn picture(&self, slot: HeaderSlot) -> Option<&HeaderPicture> {
        self.pictures.get(&slot)
    }
}

/// The dots per inch an image's file says it has, across and down: of a
/// PNG (`pHYs`) or a JPEG (`JFIF`).
fn dots_per_inch(bytes: &[u8]) -> Option<(f32, f32)> {
    let word = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let half = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let sound = |(x, y): (f32, f32)| (x >= 1. && y >= 1.).then_some((x, y));
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut at = 8;
        loop {
            let long = word(at)? as usize;
            match bytes.get(at + 4..at + 8)? {
                b"pHYs" => {
                    // To the metre.
                    let per_inch = |v: u32| (v as f32 * 0.0254).round();
                    let metre = *bytes.get(at + 16)? == 1;
                    return sound((per_inch(word(at + 8)?), per_inch(word(at + 12)?)))
                        .filter(|_| metre);
                }
                b"IDAT" | b"IEND" => return None,
                _ => at = at.checked_add(long)?.checked_add(12)?,
            }
        }
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff, 0xe0]) && bytes.get(6..11)? == b"JFIF\0" {
        let (x, y) = (f32::from(half(14)?), f32::from(half(16)?));
        return match bytes.get(13)? {
            1 => sound((x, y)),
            2 => sound((x * 2.54, y * 2.54)),
            _ => None,
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_named_as_files_name_it() {
        for section in 0..3 {
            for footer in [false, true] {
                for pages in [HeaderPages::Odd, HeaderPages::First, HeaderPages::Even] {
                    let slot = HeaderSlot {
                        pages,
                        footer,
                        section,
                    };
                    assert_eq!(HeaderSlot::from_id(&slot.id()), Some(slot));
                }
            }
        }
        assert_eq!(HeaderSlot::from_id("RHEVEN").unwrap().id(), "RHEVEN");
        for other in ["", "L", "XH", "LHx", "_x0000_s1025", "\u{e9}H"] {
            assert_eq!(HeaderSlot::from_id(other), None, "{other}");
        }
    }

    /// A PNG of `size` that says it has `per_metre` dots; only its header
    /// is read.
    fn png(size: (u32, u32), per_metre: Option<u32>) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |name: &[u8], body: &[u8]| {
            out.extend((body.len() as u32).to_be_bytes());
            out.extend(name);
            out.extend(body);
            out.extend([0; 4]);
        };
        let mut head = [size.0.to_be_bytes(), size.1.to_be_bytes()].concat();
        head.extend([8, 2, 0, 0, 0]);
        chunk(b"IHDR", &head);
        if let Some(per) = per_metre {
            let mut body = [per.to_be_bytes(), per.to_be_bytes()].concat();
            body.push(1);
            chunk(b"pHYs", &body);
        }
        chunk(b"IDAT", &[]);
        out
    }

    /// Excel's: 192 by 96 pixels are 144 by 72 points at 96 dots per inch
    /// and 96 by 48 at 144.
    #[test]
    fn a_picture_is_put_in_at_its_own_size() {
        for (per_metre, size) in [
            (None, (144., 72.)),
            (Some(3780), (144., 72.)),
            (Some(5669), (96., 48.)),
        ] {
            let bytes = png((192, 96), per_metre);
            let picture = Picture::from_bytes(bytes, Some("png")).unwrap();
            let made = HeaderPicture::new(Arc::new(picture), "logo".to_owned());
            assert_eq!((made.width, made.height), size, "{per_metre:?}");
        }
    }

    /// The colours of a blue and a red as Excel's PDF has them.
    #[test]
    fn its_colours_change_as_excels_do() {
        let picture = Picture::from_bytes(png((1, 1), None), Some("png")).unwrap();
        let plain = HeaderPicture::new(Arc::new(picture), String::new());
        let shown = |p: &HeaderPicture, black_and_white, pixel: [u8; 3]| {
            let [r, g, b] = pixel;
            let tints = p.tints(black_and_white);
            let [r, g, b, _] = tints.iter().fold([r, g, b, 255], |c, t| t.apply(c));
            [r, g, b]
        };
        let (blue, red) = ([30, 90, 200], [200, 60, 30]);
        assert_eq!(shown(&plain, false, blue), blue);
        assert_eq!(shown(&plain, true, blue), [85; 3]);
        let with = |color, (brightness, contrast)| HeaderPicture {
            color,
            brightness,
            contrast,
            ..plain.clone()
        };
        let own = (0.5, 0.5);
        let gray = with(HeaderPictureColor::Grayscale, own);
        assert_eq!(shown(&gray, false, red), [88; 3]);
        let black = with(HeaderPictureColor::BlackAndWhite, own);
        assert_eq!(shown(&black, false, red), [0; 3]);
        let near = |p: &HeaderPicture, pixel, excel: [u8; 3]| {
            let ours = shown(p, false, pixel);
            let apart = ours.iter().zip(excel).map(|(a, b)| a.abs_diff(b)).max();
            assert!(apart <= Some(2), "{ours:?} for {excel:?}");
        };
        let washed = with(HeaderPictureColor::Automatic, HeaderPicture::WASHOUT);
        near(&washed, blue, [214, 232, 255]);
        near(&washed, red, [255, 223, 214]);
        let lighter = with(HeaderPictureColor::Automatic, (0.7, 0.3));
        near(&lighter, blue, [151, 187, 253]);
        near(&lighter, red, [253, 169, 151]);
    }
}
