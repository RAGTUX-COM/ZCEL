//! Pictures in a PDF: a JPEG goes in as it is, a PNG is decoded to plain
//! samples (with its transparency as a soft mask). GIF, BMP, TIFF and WebP
//! are decoded by the `image` crate the window already builds for GPUI
//! (with only those decoders asked for, it adds nothing to the build) and
//! go in as samples the same way; the first frame of an animation.

use std::io::Read;

use zcel_core::{Picture, PictureFormat};

/// A picture as PDF image data.
pub(super) struct Image {
    pub(super) width: u32,
    pub(super) height: u32,
    /// `/DeviceGray`, `/DeviceRGB` or `/DeviceCMYK`.
    pub(super) space: &'static str,
    pub(super) data: Data,
    /// One byte of opacity a pixel, when any pixel is not opaque.
    pub(super) alpha: Option<Vec<u8>>,
}

pub(super) enum Data {
    /// A JPEG file, which PDF takes whole.
    Jpeg(Vec<u8>),
    /// Samples, eight bits each, row by row.
    Raw(Vec<u8>),
}

pub(super) fn image(picture: &Picture) -> Option<Image> {
    match picture.format {
        PictureFormat::Jpeg => jpeg(picture),
        PictureFormat::Png => png(&picture.bytes),
        PictureFormat::Gif | PictureFormat::Bmp | PictureFormat::Tiff | PictureFormat::Webp => {
            decoded(&picture.bytes)
        }
        _ => None,
    }
}

/// A picture of another kind, decoded to eight-bit RGB samples and a soft
/// mask when any pixel lets the page through.
fn decoded(bytes: &[u8]) -> Option<Image> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    let mut alpha = Vec::with_capacity((width * height) as usize);
    for pixel in rgba.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
        alpha.push(pixel.0[3]);
    }
    let opaque = alpha.iter().all(|a| *a == 255);
    Some(Image {
        width,
        height,
        space: "/DeviceRGB",
        data: Data::Raw(rgb),
        alpha: (!opaque).then_some(alpha),
    })
}

fn jpeg(picture: &Picture) -> Option<Image> {
    let (width, height) = picture.pixel_size()?;
    // The frame header says how many components a pixel has.
    let b = &picture.bytes[..];
    let mut at = 2;
    let components = loop {
        if *b.get(at)? != 0xff {
            return None;
        }
        let marker = *b.get(at + 1)?;
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            break *b.get(at + 9)?;
        }
        at += 2 + usize::from(u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]));
    };
    Some(Image {
        width,
        height,
        space: match components {
            1 => "/DeviceGray",
            3 => "/DeviceRGB",
            4 => "/DeviceCMYK",
            _ => return None,
        },
        data: Data::Jpeg(b.to_vec()),
        alpha: None,
    })
}

/// Decodes a PNG of eight or sixteen bits a sample, or a palette, not
/// interlaced.
fn png(bytes: &[u8]) -> Option<Image> {
    let mut at = 8;
    let (mut header, mut palette, mut transparent) = (None, Vec::new(), Vec::new());
    let mut packed = Vec::new();
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let kind = &bytes[at + 4..at + 8];
        let body = bytes.get(at + 8..at + 8 + len)?;
        match kind {
            b"IHDR" => header = Some(body.to_vec()),
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => transparent = body.to_vec(),
            b"IDAT" => packed.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    let header = header?;
    let be32 = |i: usize| Some(u32::from_be_bytes(header.get(i..i + 4)?.try_into().ok()?));
    let (width, height) = (be32(0)?, be32(4)?);
    let (depth, color, interlace) = (*header.get(8)?, *header.get(9)?, *header.get(12)?);
    // Nothing a spreadsheet's picture should be: refuse the huge.
    if interlace != 0 || width == 0 || height == 0 || u64::from(width) * u64::from(height) > 1 << 26
    {
        return None;
    }
    let channels: usize = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    if !(depth == 8 || depth == 16 || (color == 3 && matches!(depth, 1 | 2 | 4))) {
        return None;
    }
    let bits = channels * usize::from(depth);
    let stride = (width as usize * bits).div_ceil(8);
    let bpp = bits.div_ceil(8);
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&packed[..])
        .take((stride as u64 + 1) * u64::from(height) + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() < (stride + 1) * height as usize {
        return None;
    }
    // Undo each row's filter.
    let mut rows = vec![0u8; stride * height as usize];
    for y in 0..height as usize {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (before, rest) = rows.split_at_mut(y * stride);
        let out = &mut rest[..stride];
        let above = |x: usize| {
            if y == 0 {
                0
            } else {
                before[(y - 1) * stride + x]
            }
        };
        for x in 0..stride {
            let a = if x >= bpp { out[x - bpp] } else { 0 };
            let b = above(x);
            let c = if x >= bpp { above(x - bpp) } else { 0 };
            let predicted = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return None,
            };
            out[x] = line[x].wrapping_add(predicted);
        }
    }
    // One sample of a pixel's channel, as eight bits.
    let sample = |row: &[u8], x: usize, channel: usize| -> u8 {
        match depth {
            8 => row[x * channels + channel],
            16 => row[(x * channels + channel) * 2],
            _ => {
                let bit = x * usize::from(depth);
                let shift = 8 - usize::from(depth) - bit % 8;
                (row[bit / 8] >> shift) & ((1 << depth) - 1)
            }
        }
    };
    let pixels = width as usize * height as usize;
    let gray = matches!(color, 0 | 4);
    let mut data = Vec::with_capacity(pixels * if gray { 1 } else { 3 });
    let mut alpha = Vec::with_capacity(pixels);
    for row in rows.chunks_exact(stride) {
        for x in 0..width as usize {
            match color {
                0 => {
                    data.push(sample(row, x, 0));
                    alpha.push(255);
                }
                4 => {
                    data.push(sample(row, x, 0));
                    alpha.push(sample(row, x, 1));
                }
                2 => {
                    data.extend([sample(row, x, 0), sample(row, x, 1), sample(row, x, 2)]);
                    alpha.push(255);
                }
                6 => {
                    data.extend([sample(row, x, 0), sample(row, x, 1), sample(row, x, 2)]);
                    alpha.push(sample(row, x, 3));
                }
                _ => {
                    let index = usize::from(sample(row, x, 0));
                    let rgb = palette.get(index * 3..index * 3 + 3).unwrap_or(&[0, 0, 0]);
                    data.extend_from_slice(rgb);
                    alpha.push(transparent.get(index).copied().unwrap_or(255));
                }
            }
        }
    }
    Some(Image {
        width,
        height,
        space: if gray { "/DeviceGray" } else { "/DeviceRGB" },
        data: Data::Raw(data),
        alpha: alpha.iter().any(|a| *a != 255).then_some(alpha),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A PNG from its header fields and filtered rows.
    fn make_png(
        width: u32,
        height: u32,
        depth: u8,
        color: u8,
        rows: &[u8],
        extra: &[(&[u8; 4], &[u8])],
    ) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8; 4], body: &[u8]| {
            out.extend((body.len() as u32).to_be_bytes());
            out.extend(kind);
            out.extend(body);
            out.extend([0; 4]);
        };
        let mut header = Vec::new();
        header.extend(width.to_be_bytes());
        header.extend(height.to_be_bytes());
        header.extend([depth, color, 0, 0, 0]);
        chunk(b"IHDR", &header);
        for (kind, body) in extra {
            chunk(kind, body);
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(rows).unwrap();
        chunk(b"IDAT", &z.finish().unwrap());
        chunk(b"IEND", &[]);
        out
    }

    #[test]
    fn png_rows_are_unfiltered_into_samples() {
        // Two by two RGBA: a plain row, then one that adds the row above.
        let rows = [
            0, 255, 0, 0, 255, 0, 255, 0, 128, //
            2, 0, 0, 10, 0, 0, 0, 5, 0,
        ];
        let image = png(&make_png(2, 2, 8, 6, &rows, &[])).unwrap();
        assert_eq!(
            (image.width, image.height, image.space),
            (2, 2, "/DeviceRGB")
        );
        let Data::Raw(data) = &image.data else {
            panic!("samples");
        };
        assert_eq!(data, &[255, 0, 0, 0, 255, 0, 255, 0, 10, 0, 255, 5]);
        assert_eq!(image.alpha.as_deref(), Some(&[255, 128, 255, 128][..]));

        // A row that adds the pixel to the left, in grey; nothing see-through.
        let image = png(&make_png(3, 1, 8, 0, &[1, 10, 5, 5], &[])).unwrap();
        assert!(matches!(&image.data, Data::Raw(d) if d == &[10, 15, 20]));
        assert_eq!(image.space, "/DeviceGray");
        assert!(image.alpha.is_none());

        // Four colours at two bits each, the second see-through.
        let palette = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let image = png(&make_png(
            4,
            1,
            2,
            3,
            &[0, 0b00_01_10_11],
            &[(b"PLTE", &palette), (b"tRNS", &[255, 0])],
        ))
        .unwrap();
        assert!(
            matches!(&image.data, Data::Raw(d) if d == &[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255])
        );
        assert_eq!(image.alpha.as_deref(), Some(&[255, 0, 255, 255][..]));
        assert!(png(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(
            png(&make_png(2, 2, 8, 6, &[0, 1, 2], &[])).is_none(),
            "cut short"
        );
    }

    #[test]
    fn gif_and_bmp_pictures_decode_to_samples() {
        let mut pixels = image::RgbaImage::new(2, 1);
        pixels.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        pixels.put_pixel(1, 0, image::Rgba([0, 0, 255, 0]));
        for format in [image::ImageFormat::Gif, image::ImageFormat::Bmp] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(pixels.clone())
                .write_to(&mut bytes, format)
                .unwrap();
            let decoded = decoded(bytes.get_ref()).expect("decodes");
            assert_eq!((decoded.width, decoded.height), (2, 1));
            let Data::Raw(samples) = &decoded.data else {
                panic!("samples");
            };
            assert_eq!(&samples[..3], &[255, 0, 0], "{format:?}");
            assert_eq!(decoded.alpha.as_ref().map(|a| a[1]), Some(0), "{format:?}");
        }
    }

    #[test]
    fn a_jpeg_goes_in_whole() {
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0];
        bytes.extend([0xff, 0xc0, 0, 11, 8, 0, 7, 0, 9, 3]);
        let picture = Picture::from_bytes(bytes.clone(), None).unwrap();
        let image = image(&picture).unwrap();
        assert_eq!(
            (image.width, image.height, image.space),
            (9, 7, "/DeviceRGB")
        );
        assert!(matches!(image.data, Data::Jpeg(d) if d == bytes));
    }
}
