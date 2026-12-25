//! A picture's image made anew with what Excel 365 does to one: brighter,
//! sharper, warmer (`zcel_core::shape::adjust`). Excel writes the image
//! that comes out into the file, without loss, so what it makes of any
//! image can be read off: the curves here were fitted to such images, made
//! by `tools/oracle/windows/make-adjustments.ps1`.

use image::RgbaImage;
use zcel_core::Picture;
use zcel_core::shape::adjust::PictureEffect;

/// The most dots an image is made anew with: working on one takes four
/// times the room its dots do.
const MOST_DOTS: u64 = 50_000_000;

/// How bright a dot is shown, by how much brighter: the light up to which
/// it is multiplied, by what, and how far the curve from there to the end
/// bends off a straight line.
#[rustfmt::skip]
const BRIGHT: &[[f64; 4]] = &[
    [-1., 255., 0.0317, 0.],
    [-0.95, 255., 0.0792, 0.],
    [-0.9, 255., 0.1105, 0.],
    [-0.85, 244., 0.1409, -0.7],
    [-0.8, 227.5, 0.172, -0.5],
    [-0.75, 212., 0.2042, -1.3],
    [-0.7, 199.5, 0.2381, -1.5],
    [-0.65, 187.5, 0.2739, -2.],
    [-0.6, 177., 0.3116, -2.4],
    [-0.55, 167., 0.3515, -3.3],
    [-0.5, 158., 0.3939, -3.6],
    [-0.45, 149.5, 0.4388, -4.1],
    [-0.4, 142., 0.4866, -4.1],
    [-0.35, 134.5, 0.5375, -4.2],
    [-0.3, 128., 0.5916, -4.1],
    [-0.25, 122., 0.6493, -3.6],
    [-0.2, 116., 0.7108, -3.3],
    [-0.15, 110.5, 0.7762, -2.6],
    [-0.1, 105.5, 0.8461, -1.9],
    [-0.05, 99., 0.9203, -1.1],
    [0., 95., 1., 0.],
    [0.05, 90.25, 1.0874, 1.],
    [0.1, 85.5, 1.1858, 2.2],
    [0.15, 80.75, 1.298, 3.2],
    [0.2, 76., 1.426, 4.2],
    [0.25, 71.25, 1.5738, 5.1],
    [0.3, 66.5, 1.7447, 6.1],
    [0.35, 61.75, 1.9462, 7.],
    [0.4, 57., 2.1844, 7.6],
    [0.45, 52.25, 2.4738, 8.4],
    [0.5, 47.5, 2.8264, 9.],
    [0.55, 42.75, 3.2648, 9.3],
    [0.6, 38., 3.823, 9.9],
    [0.65, 33.25, 4.5554, 10.2],
    [0.7, 28.5, 5.5592, 9.9],
    [0.75, 23.75, 7., 9.4],
    [0.8, 19., 9.1916, 10.],
    [0.85, 14.25, 13., 8.1],
    [0.9, 9.5, 20.7404, 8.],
    [0.95, 4.75, 45., 4.8],
    [1., 0., 255., 0.],
];

/// The curve of contrast, by how much of it: a cubic one that starts so
/// far along the bottom, with its first handle at so much across and up.
/// The other half is the same turned about the middle.
#[rustfmt::skip]
const CONTRAST: &[[f64; 4]] = &[
    [0., 0., 0.3333, 0.3333],
    [0.05, 0., 0.3889, 0.3471],
    [0.1, 0., 0.4865, 0.4029],
    [0.15, 0., 0.5109, 0.3818],
    [0.2, 0., 0.5209, 0.3473],
    [0.25, 0., 0.5281, 0.3066],
    [0.3, 0., 0.5348, 0.2635],
    [0.35, 0., 0.5441, 0.2176],
    [0.4, 0., 0.5527, 0.166],
    [0.45, 0., 0.5607, 0.1066],
    [0.5, 0., 0.5713, 0.0402],
    [0.55, 0.0486, 0.5506, 0.0129],
    [0.6, 0.0955, 0.516, -0.0508],
    [0.65, 0.1756, 0.4709, -0.0686],
    [0.7, 0.2475, 0.442, -0.0764],
    [0.75, 0.3086, 0.4281, -0.0838],
    [0.8, 0.3594, 0.4273, -0.0887],
    [0.85, 0.4061, 0.4338, -0.0781],
    [0.9, 0.4436, 0.4486, -0.0756],
    [0.95, 0.4709, 0.4709, -0.1801],
    [1., 0.5, 0.5, 0.],
];

/// How much brighter each of red, green and blue is, by kelvins.
#[rustfmt::skip]
const TEMPERATURE: &[[f64; 4]] = &[
    [1500., -0.339, 0.247, 0.958],
    [1750., -0.339, 0.185, 0.958],
    [2000., -0.339, 0.143, 0.761],
    [2250., -0.301, 0.112, 0.605],
    [2500., -0.267, 0.089, 0.512],
    [2750., -0.237, 0.072, 0.442],
    [3000., -0.209, 0.058, 0.383],
    [3500., -0.162, 0.038, 0.288],
    [4000., -0.123, 0.025, 0.214],
    [4500., -0.09, 0.016, 0.155],
    [4700., -0.078, 0.013, 0.134],
    [5000., -0.062, 0.01, 0.105],
    [5300., -0.047, 0.008, 0.08],
    [5500., -0.038, 0.005, 0.064],
    [5900., -0.021, 0.004, 0.036],
    [6000., -0.017, 0.003, 0.029],
    [6500., 0., 0., 0.],
    [7000., 0.015, 0., -0.025],
    [7200., 0.02, -0.003, -0.035],
    [7500., 0.028, -0.004, -0.047],
    [8000., 0.04, -0.005, -0.065],
    [8500., 0.05, -0.005, -0.081],
    [8800., 0.055, -0.005, -0.09],
    [9000., 0.059, -0.005, -0.095],
    [9500., 0.066, -0.006, -0.108],
    [10000., 0.073, -0.007, -0.119],
    [10500., 0.079, -0.007, -0.128],
    [11000., 0.085, -0.007, -0.137],
    [11200., 0.087, -0.007, -0.14],
    [11500., 0.09, -0.008, -0.145],
];

/// How far a picture is blurred to be made softer or sharper by all there
/// is, as a share of its longer side.
const SHARP_REACH: f64 = 0.0049;
/// How much of the difference to the blurred image is added, and the
/// difference from which on all of that is.
const SHARP_BY: f64 = 3.;
const SHARP_FROM: f64 = 12.75;

/// What `table` has at `at`, between its rows a mixture of the two.
fn row(table: &[[f64; 4]], at: f64) -> [f64; 3] {
    let after = table.partition_point(|r| r[0] < at).min(table.len() - 1);
    let (low, high) = (table[after.saturating_sub(1)], table[after]);
    let part = match high[0] - low[0] {
        0. => 0.,
        wide => ((at - low[0]) / wide).clamp(0., 1.),
    };
    [1, 2, 3].map(|i| low[i] + (high[i] - low[i]) * part)
}

/// `light`, from 0 to 255, brighter by `by`.
fn brighter(light: f64, by: f64) -> f64 {
    if by == 0. {
        return light;
    }
    let [mut knee, slope, bend] = row(BRIGHT, by);
    let end = if by > 0. {
        knee = 95. * (1. - by);
        (255. * (1. - by), 255.)
    } else {
        (255., 255. * (1. + by))
    };
    if light <= knee && by < 1. {
        return slope * light;
    }
    let along = ((light - knee) / (end.0 - knee).max(1e-9)).min(1.);
    let from = slope * knee;
    (from + (end.1 - from) * along + bend * along * (1. - along)).clamp(0., 255.)
}

/// The points of the contrast curve for `by`, from 0 to 1 on both sides,
/// each further across than the last.
fn contrast_curve(by: f64) -> Vec<(f64, f64)> {
    const STEPS: u32 = 2000;
    let [start, a, b] = row(CONTRAST, by.abs());
    let points = (0..=STEPS).map(|step| {
        let t = f64::from(step) / f64::from(STEPS);
        let u = 1. - t;
        let (first, second) = (3. * u * u * t, 3. * u * t * t);
        let last = t * t * t;
        (
            u * u * u * start + first * a + second * (1. - a) + last * (1. - start),
            first * b + second * (1. - b) + last,
        )
    });
    points.collect()
}

/// What `curve` gives at `at`.
fn along(curve: &[(f64, f64)], at: f64) -> f64 {
    let after = curve
        .partition_point(|p| p.0 < at)
        .clamp(1, curve.len() - 1);
    let (low, high) = (curve[after - 1], curve[after]);
    let wide = (high.0 - low.0).max(1e-12);
    low.1 + (high.1 - low.1) * ((at - low.0) / wide).clamp(0., 1.)
}

/// What each light becomes with `by` more contrast.
fn contrasted(by: f64) -> Box<dyn Fn(f64) -> f64> {
    if by == 0. {
        return Box::new(|light| light);
    }
    if by >= 1. {
        return Box::new(|light| if light < 128. { 0. } else { 255. });
    }
    if by <= -1. {
        return Box::new(|light| if light < 128. { 127. } else { 128. });
    }
    let mut curve = contrast_curve(by);
    if by < 0. {
        // Less contrast is the curve of more read the other way, from
        // where it leaves the bottom to where it reaches the top.
        let low = curve.iter().rposition(|p| p.1 <= 0.).unwrap_or(0);
        let high = curve.iter().position(|p| p.1 >= 1.);
        curve.truncate(high.unwrap_or(curve.len() - 1) + 1);
        curve.drain(..low);
        curve.iter_mut().for_each(|p| *p = (p.1, p.0));
    }
    Box::new(move |light| along(&curve, light / 255.).clamp(0., 1.) * 255.)
}

type Curve = [u8; 256];

fn curve(of: impl Fn(f64) -> f64) -> Curve {
    std::array::from_fn(|light| of(light as f64).round().clamp(0., 255.) as u8)
}

fn put_through(image: &mut RgbaImage, curves: &[Curve; 3]) {
    for pixel in image.pixels_mut() {
        for (light, curve) in pixel.0.iter_mut().zip(curves) {
            *light = curve[usize::from(*light)];
        }
    }
}

/// A pixel with colours `by` times as strong, in the way of hue,
/// saturation and lightness, the first and the last of them kept.
fn saturated([r, g, b, a]: [u8; 4], by: f64) -> [u8; 4] {
    let all = [r, g, b].map(f64::from);
    let most = all.iter().copied().fold(0., f64::max);
    let least = all.iter().copied().fold(255., f64::min);
    let (light, spread) = ((most + least) / 2., most - least);
    if spread == 0. {
        return [r, g, b, a];
    }
    let scale = if by <= 1. {
        by.max(0.)
    } else {
        let strong = spread / (255. - (2. * light - 255.).abs());
        strong.powf(1. / by - 1.)
    };
    let [r, g, b] = all.map(|v| (light + (v - light) * scale).round().clamp(0., 255.) as u8);
    [r, g, b, a]
}

/// One value to a dot, blurred by a Gaussian with a deviation of `reach`
/// dots; past the sides the last dot goes on.
struct Plane {
    width: usize,
    height: usize,
    dots: Vec<f32>,
}

impl Plane {
    fn of(image: &RgbaImage, value: impl Fn([u8; 4]) -> f32) -> Self {
        Self {
            width: image.width() as usize,
            height: image.height() as usize,
            dots: image.pixels().map(|p| value(p.0)).collect(),
        }
    }

    fn blurred(mut self, reach: f64) -> Self {
        if reach <= 0. || self.dots.is_empty() {
            return self;
        }
        let long = self.width.max(self.height);
        let (mut from, mut to) = (vec![0.; long], vec![0.; long]);
        let kernel = Kernel::new(reach);
        for row in self.dots.chunks_exact_mut(self.width) {
            let (from, to) = (&mut from[..row.len()], &mut to[..row.len()]);
            from.copy_from_slice(row);
            kernel.run(from, to);
            row.copy_from_slice(from);
        }
        // Some columns at a time: a row is what lies together.
        const AT_ONCE: usize = 32;
        let mut columns = vec![0.; self.height * AT_ONCE];
        for left in (0..self.width).step_by(AT_ONCE) {
            let wide = AT_ONCE.min(self.width - left);
            for (y, row) in self.dots.chunks_exact(self.width).enumerate() {
                for (x, dot) in row[left..left + wide].iter().enumerate() {
                    columns[x * self.height + y] = *dot;
                }
            }
            for column in columns.chunks_exact_mut(self.height).take(wide) {
                kernel.run(column, &mut to[..self.height]);
            }
            for (y, row) in self.dots.chunks_exact_mut(self.width).enumerate() {
                for (x, dot) in row[left..left + wide].iter_mut().enumerate() {
                    *dot = columns[x * self.height + y];
                }
            }
        }
        self
    }
}

enum Kernel {
    /// The weights from the middle out.
    Weights(Vec<f32>),
    /// Four runs of a mean of so many dots to each side, and of a share of
    /// the next: as good as the weights where there would be many.
    Means(usize, f32),
}

impl Kernel {
    const MEANS_FROM: f64 = 8.;

    fn new(reach: f64) -> Self {
        if reach >= Self::MEANS_FROM {
            // The mean whose spread is a quarter of what is wanted.
            let spread = reach * reach / 4.;
            let side = ((1. + 12. * spread).sqrt() - 1.) / 2.;
            let whole = side.floor();
            let n = 2. * whole + 1.;
            // What of the next dot on each side brings it to that spread.
            let own = whole * (whole + 1.) * n / 3.;
            let next = 2. * (whole + 1.).powi(2);
            let part = (spread * n - own) / (next - 2. * spread);
            return Self::Means(whole as usize, part.clamp(0., 1.) as f32);
        }
        // Each weight is all of the bell over its dot.
        let far = (3.5 * reach).ceil() as usize + 1;
        let bell = |at: f64| (-at * at / (2. * reach * reach)).exp();
        const PARTS: u32 = 32;
        let weight = |dot: usize| -> f64 {
            (0..PARTS)
                .map(|p| bell(dot as f64 - 0.5 + (f64::from(p) + 0.5) / f64::from(PARTS)))
                .sum()
        };
        let weights: Vec<f64> = (0..=far).map(weight).collect();
        let all = weights[0] + 2. * weights[1..].iter().sum::<f64>();
        Self::Weights(weights.iter().map(|w| (w / all) as f32).collect())
    }

    /// Blurs `line`; `spare` is as long.
    fn run(&self, line: &mut [f32], spare: &mut [f32]) {
        let last = line.len() - 1;
        match self {
            Self::Weights(weights) => {
                let far = weights.len() - 1;
                for (at, out) in spare.iter_mut().enumerate() {
                    let mut sum = line[at] * weights[0];
                    if at >= far && at + far <= last {
                        for (n, weight) in weights.iter().enumerate().skip(1) {
                            sum += (line[at - n] + line[at + n]) * weight;
                        }
                    } else {
                        for (n, weight) in weights.iter().enumerate().skip(1) {
                            sum += (line[at.saturating_sub(n)] + line[(at + n).min(last)]) * weight;
                        }
                    }
                    *out = sum;
                }
                line.copy_from_slice(spare);
            }
            Self::Means(side, part) => {
                let share = 1. / f64::from(2. * (*side as f32 + part) + 1.);
                let part = f64::from(*part);
                for _ in 0..4 {
                    let at = |i: isize| f64::from(line[i.clamp(0, last as isize) as usize]);
                    let side = *side as isize;
                    let mut sum: f64 = (-side..=side).map(at).sum();
                    for (i, out) in spare.iter_mut().enumerate() {
                        let i = i as isize;
                        let ends = at(i - side - 1) + at(i + side + 1);
                        *out = ((sum + ends * part) * share) as f32;
                        sum += at(i + side + 1) - at(i - side);
                    }
                    line.copy_from_slice(spare);
                }
            }
        }
    }
}

/// Every colour of `image` blurred.
fn blur(image: &mut RgbaImage, reach: f64) {
    for channel in 0..3 {
        let plane = Plane::of(image, |p| f32::from(p[channel])).blurred(reach);
        for (pixel, light) in image.pixels_mut().zip(plane.dots) {
            pixel.0[channel] = light.round().clamp(0., 255.) as u8;
        }
    }
}

fn sharpen(image: &mut RgbaImage, by: f64) {
    let long = f64::from(image.width().max(image.height()));
    let reach = long * SHARP_REACH * by.abs();
    if by < 0. {
        return blur(image, reach);
    }
    let light =
        |[r, g, b, _]: [u8; 4]| 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    let plane = Plane::of(image, light).blurred(reach);
    for (pixel, around) in image.pixels_mut().zip(plane.dots) {
        let off = light(pixel.0) - around;
        // Little differences are noise, and are hardly made larger.
        let much = (off.abs() / SHARP_FROM as f32).min(1.);
        let add = (SHARP_BY * by) as f32 * much * off;
        for light in &mut pixel.0[..3] {
            *light = (f32::from(*light) + add).round().clamp(0., 255.) as u8;
        }
    }
}

/// Makes `effect` of `image`. One zcel cannot make as Excel does leaves it
/// as it is.
fn apply(image: &mut RgbaImage, effect: &PictureEffect) {
    match effect {
        _ if effect.is_none() => {}
        PictureEffect::Artistic { name, values } if name == "artisticBlur" => {
            let radius = values.iter().find(|(key, _)| key == "radius");
            let radius = radius.map_or(10, |r| r.1).clamp(0, 100);
            // One of a dot is none.
            if radius > 1 {
                blur(image, radius as f64 / 2.);
            }
        }
        PictureEffect::NoBackground | PictureEffect::Artistic { .. } => {}
        PictureEffect::Sharpen(by) => sharpen(image, by.clamp(-1., 1.)),
        PictureEffect::Temperature(kelvins) => {
            let by = row(TEMPERATURE, *kelvins);
            put_through(image, &by.map(|by| curve(|light| brighter(light, by))));
        }
        PictureEffect::Saturation(by) => {
            for pixel in image.pixels_mut() {
                pixel.0 = saturated(pixel.0, *by);
            }
        }
        PictureEffect::Light { bright, contrast } => {
            let contrast = contrasted(*contrast);
            let one = curve(|light| contrast(brighter(light, bright.clamp(-1., 1.))));
            put_through(image, &[one; 3]);
        }
    }
}

/// The image a picture's effects are made from, as its file has it.
#[derive(Debug, Clone)]
pub(crate) struct Original(pub std::sync::Arc<[u8]>);

impl Original {
    /// Whether it is in JPEG XR, which Excel keeps it in and nothing else
    /// here reads.
    pub fn is_jpeg_xr(&self) -> bool {
        self.0.starts_with(b"II\xbc")
    }

    /// How many dots it says it has, which is read off its head; `None`
    /// for one that cannot be read or has more than are worked on.
    pub fn dots(&self) -> Option<u64> {
        let (width, height) = match self.is_jpeg_xr() {
            true => jpeg_xr_size(&self.0)?,
            false => image::ImageReader::new(std::io::Cursor::new(&self.0))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()?,
        };
        let dots = u64::from(width) * u64::from(height);
        (dots <= MOST_DOTS).then_some(dots)
    }

    pub fn pixels(&self) -> Option<RgbaImage> {
        if !self.is_jpeg_xr() {
            self.dots()?;
            return super::unpacked(&self.0).map(|i| i.into_rgba8());
        }
        from_jpeg_xr(&self.0)
    }

    /// The image as a file others read: itself, unless it is in JPEG XR.
    pub fn picture(&self) -> Option<Picture> {
        match self.is_jpeg_xr() {
            true => written(self.pixels()?),
            false => Picture::from_bytes(self.0.to_vec(), None),
        }
    }
}

/// What an image in JPEG XR may take to read: so many dots, and so many
/// samples, of which the reader keeps four bytes each while it works. A dot
/// has four at most, and some are for what is rounded up to whole blocks.
const JPEG_XR: jpeg_xr::Limits = jpeg_xr::Limits {
    max_pixels: MOST_DOTS,
    max_work: MOST_DOTS * 5,
};

/// The dots of an image in JPEG XR, `None` for one that is damaged or
/// larger than [`JPEG_XR`] lets one be. The reader (`jpeg-xr`, of 2026, in
/// safe Rust) says it refuses such a file and never panics, and its source
/// was read for that; all the same it works on a thread of its own, where
/// a panic costs this image and not the program, and on one image at a
/// time, so that what one may take is all that is taken.
fn from_jpeg_xr(bytes: &[u8]) -> Option<RgbaImage> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    super::guard::guarded("jpeg-xr", None, || read_jpeg_xr(bytes))
}

/// [`from_jpeg_xr`] on this thread.
fn read_jpeg_xr(bytes: &[u8]) -> Option<RgbaImage> {
    #[cfg(test)]
    assert!(bytes != hostile::PANICS, "a panic made for the test");
    let image = jpeg_xr::decode_rgba8(bytes, &JPEG_XR).ok()?;
    let mut data = image.data;
    if image.premultiplied {
        for pixel in data.as_chunks_mut::<4>().0 {
            *pixel = super::unmultiplied(*pixel);
        }
    }
    RgbaImage::from_raw(image.width, image.height, data)
}

/// How wide and high an image in JPEG XR says it is, by its head alone.
fn jpeg_xr_size(bytes: &[u8]) -> Option<(u32, u32)> {
    super::guard::guarded("jpeg-xr", None, || {
        let said = jpeg_xr::probe_with(bytes, &JPEG_XR).ok()?;
        Some((said.width, said.height))
    })
}

fn written(image: RgbaImage) -> Option<Picture> {
    let raster = super::Raster {
        width: image.width(),
        height: image.height(),
        rect: [0.; 4],
        rgba: image.into_raw(),
    };
    Picture::from_bytes(raster.png()?, None)
}

/// `original` with `effects` made in turn, as a PNG. Where the background
/// was taken out, what stays is what `now`, the image shown so far, has.
pub(crate) fn adjusted(
    original: &Original,
    effects: &[PictureEffect],
    now: &Picture,
) -> Option<Picture> {
    let mut image = original.pixels()?;
    for effect in effects {
        apply(&mut image, effect);
    }
    if effects.contains(&PictureEffect::NoBackground) {
        let mask = super::unpacked(&now.bytes)?.into_rgba8();
        if mask.dimensions() == image.dimensions() {
            for (pixel, kept) in image.pixels_mut().zip(mask.pixels()) {
                pixel.0[3] = kept.0[3];
            }
        }
    }
    written(image)
}

/// `original` with `effects` made in turn, for a small picture of what
/// they do; `now` is the image shown so far, as large.
pub fn with_effects(
    original: &Picture,
    effects: &[PictureEffect],
    now: &Picture,
) -> Option<Picture> {
    adjusted(&Original(original.bytes.clone()), effects, now)
}

#[cfg(test)]
mod hostile;

#[cfg(test)]
mod tests {
    use super::*;

    /// Lights read off images Excel made, dots 1 of a light off at most.
    #[test]
    fn brightness_and_contrast_are_excels() {
        let light = |bright, contrast, at: f64| contrasted(contrast)(brighter(at, bright)).round();
        assert_eq!(light(0., 0., 77.), 77.);
        for (bright, contrast, at, is) in [
            (-0.4, 0., 40., 19.),
            (-0.4, 0., 128., 62.),
            (-0.4, 0., 210., 119.),
            (-0.2, 0., 40., 28.),
            (-0.2, 0., 128., 93.),
            (-0.2, 0., 210., 164.),
            (0.2, 0., 40., 57.),
            (0.2, 0., 128., 169.),
            (0.2, 0., 210., 255.),
            (0.4, 0., 40., 87.),
            (0.4, 0., 128., 222.),
            (0.4, 0., 210., 255.),
            (0., -0.8, 40., 109.),
            (0., -0.8, 128., 128.),
            (0., -0.8, 210., 145.),
            (0., -0.4, 40., 69.),
            (0., -0.4, 128., 128.),
            (0., -0.4, 210., 181.),
            (0., -0.2, 40., 52.),
            (0., -0.2, 128., 128.),
            (0., -0.2, 210., 197.),
            (0., 0.2, 40., 30.),
            (0., 0.2, 128., 128.),
            (0., 0.2, 210., 221.),
            (0., 0.4, 40., 18.),
            (0., 0.4, 128., 128.),
            (0., 0.4, 210., 234.),
            (0., 0.8, 40., 0.),
            (0., 0.8, 128., 130.),
            (0., 0.8, 210., 255.),
            (-0.4, -0.4, 40., 42.),
            (-0.4, -0.4, 128., 88.),
            (-0.4, -0.4, 210., 123.),
            (-0.4, 0.4, 40., 8.),
            (-0.4, 0.4, 128., 34.),
            (-0.4, 0.4, 210., 112.),
            (-0.2, -0.2, 40., 38.),
            (-0.2, -0.2, 128., 101.),
            (-0.2, -0.2, 210., 155.),
            (-0.2, 0.2, 40., 20.),
            (-0.2, 0.2, 128., 83.),
            (-0.2, 0.2, 210., 175.),
            (0.2, -0.2, 40., 70.),
            (0.2, -0.2, 128., 159.),
            (0.2, -0.2, 210., 255.),
            (0.2, 0.2, 40., 44.),
            (0.2, 0.2, 128., 181.),
            (0.2, 0.2, 210., 255.),
            (0.4, -0.4, 40., 104.),
            (0.4, -0.4, 128., 194.),
            (0.4, -0.4, 210., 255.),
            (0.4, 0.4, 40., 61.),
            (0.4, 0.4, 128., 241.),
            (0.4, 0.4, 210., 255.),
            (0.9, 0., 40., 255.),
            (0.9, 0., 128., 255.),
            (0.9, 0., 210., 255.),
            (-0.9, 0., 40., 4.),
            (-0.9, 0., 128., 14.),
            (-0.9, 0., 210., 23.),
        ] {
            let got = light(bright, contrast, at);
            assert!(
                (got - is).abs() <= 3.,
                "{bright} {contrast} {at}: {got}, not {is}"
            );
        }
    }

    /// The runs of means are as wide as the bell they stand for.
    #[test]
    fn a_blur_is_as_wide_as_it_says() {
        for reach in [0.3, 2., 7.9, 8., 11., 40.] {
            let mut line = vec![0.; 601];
            line[300] = 1.;
            Kernel::new(reach).run(&mut line, &mut vec![0.; 601]);
            let all: f32 = line.iter().sum();
            assert!((all - 1.).abs() < 1e-3, "{reach}: {all}");
            let spread: f64 = line
                .iter()
                .enumerate()
                .map(|(at, v)| (at as f64 - 300.).powi(2) * f64::from(*v))
                .sum();
            // A dot has a width of its own, a twelfth.
            let off = spread - reach * reach;
            let slack = reach * reach * 0.01;
            assert!((-slack..0.1 + slack).contains(&off), "{reach}: {off}");
        }
    }

    #[test]
    fn an_image_of_one_dot_or_none_is_made_anew() {
        for (width, height) in [(1, 1), (1, 40), (40, 1), (0, 0)] {
            let mut image = RgbaImage::from_pixel(width, height, image::Rgba([90, 120, 30, 200]));
            for effect in [
                PictureEffect::Sharpen(-1.),
                PictureEffect::Sharpen(1.),
                PictureEffect::Temperature(4000.),
                PictureEffect::Saturation(3.),
            ] {
                apply(&mut image, &effect);
            }
            assert!(image.pixels().all(|p| p.0[3] == 200));
        }
    }

    /// What Excel took out of a picture stays out of it: the opacity of
    /// the image shown is its mask, and the lights are the original's.
    #[test]
    fn a_background_taken_out_stays_out() {
        let was = RgbaImage::from_fn(20, 10, |x, y| {
            image::Rgba([x as u8 * 10, y as u8 * 20, 90, 255])
        });
        let mut now = was.clone();
        for (x, _, pixel) in now.enumerate_pixels_mut() {
            pixel.0[3] = if x < 8 { 0 } else { 255 };
        }
        let (was, now) = (written(was).unwrap(), written(now).unwrap());
        let effects = [PictureEffect::NoBackground, PictureEffect::Saturation(0.)];
        let made = with_effects(&was, &effects, &now).unwrap();
        let made = image::load_from_memory(&made.bytes).unwrap().into_rgba8();
        for (x, _, pixel) in made.enumerate_pixels() {
            let [r, g, b, a] = pixel.0;
            assert!(r == g && g == b);
            assert_eq!(a, if x < 8 { 0 } else { 255 });
        }
    }

    #[test]
    fn no_more_dots_are_worked_on_than_there_is_room_for() {
        // A PNG that says it is 60000 by 60000.
        let mut png = Vec::from(*b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR");
        png.extend(60_000u32.to_be_bytes().repeat(2));
        png.extend([8, 6, 0, 0, 0]);
        assert!(Original(png.into()).pixels().is_none());
        assert!(
            Original(b"II\xbc\x01\x08\0\0\0"[..].into())
                .pixels()
                .is_none()
        );
    }
}
