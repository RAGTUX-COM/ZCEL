//! A picture's image made smaller, for Compress Pictures.

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat, imageops::FilterType};
use zcel_core::{Picture, PictureFormat};

/// How good a photograph written again is, of 100.
const QUALITY: u8 = 88;

/// `picture` without what `cut` crops off it and of at most the pixels
/// `most` gives for the whole image, with the crop left to be made by the
/// drawing when some was cut off. `None` when that would save nothing, or
/// the image is not one of pixels.
pub fn smaller_picture(
    picture: &Picture,
    cut: Option<[f64; 4]>,
    most: Option<(u32, u32)>,
) -> Option<(Picture, Option<[f64; 4]>)> {
    // A GIF would lose all but its first frame.
    let vector = PictureFormat::Svg;
    if [
        vector,
        PictureFormat::Emf,
        PictureFormat::Wmf,
        PictureFormat::Gif,
    ]
    .contains(&picture.format)
    {
        return None;
    }
    let mut image = image::load_from_memory(&picture.bytes).ok()?;
    let (w, h) = (image.width(), image.height());
    let kept = cut.and_then(|[l, t, r, b]| Some((kept(l, r, w)?, kept(t, b, h)?)));
    let mut crop = None;
    if let Some((across, down)) = kept.filter(|(a, d)| a.len < w || d.len < h) {
        image = image.crop_imm(across.from, down.from, across.len, down.len);
        crop = Some([across.crop.0, down.crop.0, across.crop.1, down.crop.1]);
    }
    let scale = most.map_or(1., |(mw, mh)| {
        (f64::from(mw) / f64::from(w)).max(f64::from(mh) / f64::from(h))
    });
    if scale < 1. {
        let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        image = image.resize_exact(
            side(image.width()),
            side(image.height()),
            FilterType::Triangle,
        );
    }
    if crop.is_none() && scale >= 1. {
        return None;
    }
    let small = written(&image, picture.format)?;
    // What is cut off goes, however large what is left is written.
    (crop.is_some() || small.bytes.len() < picture.bytes.len()).then_some((small, crop))
}

/// The colour of the pixel of `picture` a share `across` it and a share
/// `down` it, as 0xRRGGBB; `None` where there is none to see.
pub fn picture_color(picture: &Picture, across: f64, down: f64) -> Option<u32> {
    let image = image::load_from_memory(&picture.bytes).ok()?.to_rgba8();
    let at = |share: f64, side: u32| {
        let at = share * f64::from(side);
        (0. ..f64::from(side)).contains(&at).then_some(at as u32)
    };
    let (x, y) = (at(across, image.width())?, at(down, image.height())?);
    let [r, g, b, a] = image.get_pixel(x, y).0;
    (a > 0).then(|| u32::from_be_bytes([0, r, g, b]))
}

fn written(image: &DynamicImage, format: PictureFormat) -> Option<Picture> {
    let mut bytes = Vec::new();
    if format == PictureFormat::Jpeg {
        let encoder = JpegEncoder::new_with_quality(&mut bytes, QUALITY);
        image.to_rgb8().write_with_encoder(encoder).ok()?;
    } else {
        let mut to = std::io::Cursor::new(&mut bytes);
        image.write_to(&mut to, ImageFormat::Png).ok()?;
    }
    Picture::from_bytes(bytes, None)
}

/// The pixels kept along one side of an image, and what is still cropped
/// off them.
struct Kept {
    from: u32,
    len: u32,
    crop: (f64, f64),
}

fn kept(near: f64, far: f64, side: u32) -> Option<Kept> {
    let long = f64::from(side);
    let (start, end) = (near * long, (1. - far) * long);
    let from = start.max(0.).floor();
    let to = end.min(long).ceil();
    let len = to - from;
    (len >= 1.).then(|| Kept {
        from: from as u32,
        len: len as u32,
        crop: ((start - from) / len, (to - end) / len),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32) -> Picture {
        let image = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([(x * 7) as u8, (y * 5) as u8, (x * y) as u8, 255])
        });
        written(&image.into(), PictureFormat::Png).unwrap()
    }

    #[test]
    fn what_is_cropped_off_goes_and_the_rest_stays_in_place() {
        let of = picture(100, 80);
        let (small, crop) = smaller_picture(&of, Some([0.25, 0., 0.5, 0.1]), None).unwrap();
        assert_eq!(small.pixel_size(), Some((25, 72)));
        assert!(crop.unwrap().iter().all(|v| v.abs() < 1e-9));
        // Half a pixel stays for the drawing to crop, and room around an
        // image stays around it.
        let (small, crop) = smaller_picture(&of, Some([0.255, -0.5, 0., 0.]), None).unwrap();
        assert_eq!(small.pixel_size(), Some((75, 80)));
        let crop = crop.unwrap();
        assert!(
            (crop[0] - 0.5 / 75.).abs() < 1e-9 && crop[1] == -0.5,
            "{crop:?}"
        );
        assert!(smaller_picture(&of, Some([0.; 4]), None).is_none());
    }

    #[test]
    fn no_more_pixels_are_kept_than_are_wanted() {
        let of = picture(100, 80);
        let (small, crop) = smaller_picture(&of, None, Some((50, 40))).unwrap();
        assert_eq!((small.pixel_size(), crop), (Some((50, 40)), None));
        assert!(smaller_picture(&of, None, Some((200, 160))).is_none());
    }
}
