//! Shadows, glows, soft edges and reflections: what an effect makes of
//! marks already drawn into an image. How far each reaches and how it
//! fades were measured on the images Excel puts in its PDFs of
//! `pictures.xlsx`: an edge is spread as a bell curve, a third of the
//! effect's radius wide.

use zcel_core::shape::mark::{Affine, Effect};

use super::{Canvas, Raster, Samples, over, straight};

/// How far a blur's bell curve is wide, as a share of its radius.
const BELL: f64 = 1. / 3.;
/// How far a glow grows before it fades, and how it fades.
const GLOW_GROWS: f64 = 0.44;
const GLOW_BELL: f64 = 0.158;
/// How far a soft edge is drawn in before it is spread.
const SOFT_SHRINKS: f64 = 0.885;

impl Canvas<'_> {
    /// Paints what `effect` makes of `drawn`.
    pub(super) fn effect(&mut self, drawn: Raster, effect: &Effect) {
        let (w, h) = (self.pixels.width() as usize, self.pixels.height() as usize);
        let Some(back) = self.to_image.inverse() else {
            return;
        };
        let [left, top, wide, high] = drawn.rect;
        // From the marks' pixels to the drawn image, 0 to 1 a side.
        let to_drawn = Affine::translate(-left, -top).then(Affine::scale(1. / wide, 1. / high));
        let source = Samples {
            width: drawn.width,
            height: drawn.height,
            rgba: drawn.rgba,
        };
        // What `map` makes of the image, at every pixel here.
        let mapped = |map: Affine| -> Option<Vec<[f32; 4]>> {
            let to = back.then(map.inverse()?).then(to_drawn);
            Some(
                (0..w * h)
                    .map(|i| {
                        let at = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                        source.at(&to, at, 1., false)
                    })
                    .collect(),
            )
        };
        let opacity = |colors: &[[f32; 4]]| colors.iter().map(|c| c[3]).collect::<Vec<f32>>();
        let scale = self.scale;
        let bell = |radius: f64| radius * scale * BELL;
        let painted: Vec<[f32; 4]> = match *effect {
            Effect::Shadow { map, blur, color } => {
                let Some(colors) = mapped(map) else { return };
                let mut plane = opacity(&colors);
                spread(&mut plane, w, bell(blur));
                in_color(&plane, straight(color))
            }
            Effect::Glow { radius, color } => {
                let Some(colors) = mapped(Affine::IDENTITY) else {
                    return;
                };
                let mut plane = grown(&opacity(&colors), w, radius * scale * GLOW_GROWS);
                spread(&mut plane, w, radius * scale * GLOW_BELL);
                in_color(&plane, straight(color))
            }
            Effect::Soft { radius } => {
                let Some(mut colors) = mapped(Affine::IDENTITY) else {
                    return;
                };
                let inside: Vec<f32> = colors.iter().map(|c| 1. - c[3]).collect();
                let shrunk = grown(&inside, w, radius * scale * SOFT_SHRINKS);
                let mut plane: Vec<f32> = shrunk.iter().map(|v| 1. - v).collect();
                spread(&mut plane, w, bell(radius));
                for (color, share) in colors.iter_mut().zip(plane) {
                    color[3] *= share;
                }
                colors
            }
            Effect::Inner { by, blur, color } => {
                let Some(own) = mapped(Affine::IDENTITY) else {
                    return;
                };
                let Some(moved) = mapped(Affine::translate(by.0, by.1)) else {
                    return;
                };
                let mut plane: Vec<f32> = moved.iter().map(|c| 1. - c[3]).collect();
                spread(&mut plane, w, bell(blur));
                for (share, own) in plane.iter_mut().zip(own) {
                    *share *= own[3];
                }
                in_color(&plane, straight(color))
            }
            Effect::Mirror {
                map,
                blur,
                from,
                to,
            } => {
                let (Some(mut colors), Some(unmapped)) = (mapped(map), map.inverse()) else {
                    return;
                };
                let way = (to.0.0 - from.0.0, to.0.1 - from.0.1);
                let long = way.0 * way.0 + way.1 * way.1;
                let to_source = back.then(unmapped);
                for (i, color) in colors.iter_mut().enumerate() {
                    let (x, y) = to_source.apply(((i % w) as f64 + 0.5, (i / w) as f64 + 0.5));
                    let along = (x - from.0.0) * way.0 + (y - from.0.1) * way.1;
                    let share = if long > 0. { along / long } else { 1. };
                    let share = share.clamp(0., 1.) as f32;
                    color[3] *= from.1 + (to.1 - from.1) * share;
                }
                spread_colors(&mut colors, w, bell(blur));
                colors
            }
        };
        let pixels = self.pixels.data_mut();
        for (i, color) in painted.into_iter().enumerate() {
            if color[3] > 0. {
                over(&mut pixels[i * 4..i * 4 + 4], color, 255);
            }
        }
    }
}

fn in_color(plane: &[f32], color: [f32; 4]) -> Vec<[f32; 4]> {
    plane
        .iter()
        .map(|share| [color[0], color[1], color[2], color[3] * share])
        .collect()
}

/// Spreads a plane `w` wide as a bell curve `bell` pixels wide would; past
/// its sides it goes on as it is there.
fn spread(plane: &mut [f32], w: usize, bell: f64) {
    // A width that is no number spreads nothing.
    if bell.is_nan() || bell < 0.2 || w == 0 {
        return;
    }
    // A file may ask for any width, and the averages below take as long as
    // it is wide: one much wider than the plane leaves it all but even.
    let bell = bell.min(2. * w.max(plane.len() / w) as f64);
    // Three plain averages after one another are a bell curve near enough,
    // and take as long however wide it is; a narrow one is worked out.
    let passes: Vec<Vec<f32>> = if bell < 2. {
        let reach = (bell * 3.).ceil() as i64;
        let mut kernel: Vec<f32> = (-reach..=reach)
            .map(|d| (-(d * d) as f64 / (2. * bell * bell)).exp() as f32)
            .collect();
        let sum: f32 = kernel.iter().sum();
        kernel.iter_mut().for_each(|k| *k /= sum);
        vec![kernel]
    } else {
        Vec::new()
    };
    let boxes: [usize; 3] = {
        let ideal = (4. * bell * bell + 1.).sqrt();
        let less = {
            let whole = ideal.floor() as usize;
            whole - usize::from(whole.is_multiple_of(2))
        };
        let l = less as f64;
        let short = (12. * bell * bell - 3. * l * l - 12. * l - 9.) / (-4. * l - 4.);
        let short = short.round() as usize;
        [0, 1, 2].map(|i| if i < short { less } else { less + 2 })
    };
    let h = plane.len() / w;
    let mut line: Vec<f32> = Vec::new();
    let mut pass = |start: usize, step: usize, n: usize| {
        line.clear();
        line.extend((0..n).map(|i| plane[start + i * step]));
        // Nothing to do along a line of one value.
        if line.windows(2).all(|p| p[0] == p[1]) {
            return;
        }
        let last = n - 1;
        if let Some(kernel) = passes.first() {
            let reach = kernel.len() / 2;
            for i in 0..n {
                let weighed = kernel.iter().enumerate();
                plane[start + i * step] = weighed
                    .map(|(k, weight)| line[(i + k).saturating_sub(reach).min(last)] * weight)
                    .sum();
            }
            return;
        }
        for wide in boxes {
            let reach = wide / 2;
            let at = |i: usize| line[i.saturating_sub(reach).min(last)];
            let mut sum: f64 = (0..wide).map(|k| f64::from(at(k))).sum();
            let averages: Vec<f32> = (0..n)
                .map(|i| {
                    let average = (sum / wide as f64) as f32;
                    sum += f64::from(at(i + wide)) - f64::from(at(i));
                    average.clamp(0., 1.)
                })
                .collect();
            line = averages;
        }
        for (i, value) in line.iter().enumerate() {
            plane[start + i * step] = *value;
        }
    };
    for y in 0..h {
        pass(y * w, 1, w);
    }
    for x in 0..w {
        pass(x, w, h);
    }
}

fn spread_colors(colors: &mut [[f32; 4]], w: usize, bell: f64) {
    if bell < 0.2 {
        return;
    }
    let mut alpha: Vec<f32> = colors.iter().map(|c| c[3]).collect();
    let mut parts: [Vec<f32>; 3] =
        [0, 1, 2].map(|part| colors.iter().map(|c| c[part] * c[3]).collect());
    spread(&mut alpha, w, bell);
    for (part, plane) in parts.iter_mut().enumerate() {
        spread(plane, w, bell);
        for (i, color) in colors.iter_mut().enumerate() {
            color[part] = if alpha[i] > 0. {
                plane[i] / alpha[i]
            } else {
                0.
            };
        }
    }
    for (color, alpha) in colors.iter_mut().zip(alpha) {
        color[3] = alpha;
    }
}

/// A plane with what is set in it grown by `by` pixels all around.
fn grown(plane: &[f32], w: usize, by: f64) -> Vec<f32> {
    if by <= 0. || w == 0 {
        return plane.to_vec();
    }
    // The square of how far each pixel is from the nearest that is set,
    // along columns first and then along rows.
    const FAR: f64 = 1e12;
    let h = plane.len() / w;
    let mut far: Vec<f64> = plane
        .iter()
        .map(|v| if *v >= 0.5 { 0. } else { FAR })
        .collect();
    let mut line = Vec::new();
    for x in 0..w {
        line.clear();
        line.extend((0..h).map(|y| far[y * w + x]));
        for (y, v) in nearest(&line).into_iter().enumerate() {
            far[y * w + x] = v;
        }
    }
    for y in 0..h {
        let row = nearest(&far[y * w..(y + 1) * w]);
        far[y * w..(y + 1) * w].copy_from_slice(&row);
    }
    // A pixel's middle is half a pixel in from the edge of what is set.
    far.iter()
        .map(|square| (by + 1. - square.sqrt()).clamp(0., 1.) as f32)
        .collect()
}

/// For every place along a line the least of `from[q] + (p - q)^2`: the
/// lower envelope of parabolas (Felzenszwalb and Huttenlocher).
fn nearest(from: &[f64]) -> Vec<f64> {
    let n = from.len();
    let mut roots = vec![0usize; n];
    let mut starts = vec![0f64; n + 1];
    let mut last = 0;
    starts[0] = f64::NEG_INFINITY;
    starts[1] = f64::INFINITY;
    let meet = |p: usize, q: usize| {
        let square = |v: usize| (v * v) as f64;
        ((from[q] + square(q)) - (from[p] + square(p))) / (2. * (q as f64 - p as f64))
    };
    for q in 1..n {
        let mut at = meet(roots[last], q);
        while at <= starts[last] {
            last -= 1;
            at = meet(roots[last], q);
        }
        last += 1;
        roots[last] = q;
        starts[last] = at;
        starts[last + 1] = f64::INFINITY;
    }
    let mut now = 0;
    (0..n)
        .map(|p| {
            while starts[now + 1] < p as f64 {
                now += 1;
            }
            let d = p as f64 - roots[now] as f64;
            d * d + from[roots[now]]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blur as wide as a file likes to say, or no number at all, takes
    /// no longer than one as wide as the picture.
    #[test]
    fn a_blur_of_any_width_ends() {
        let started = std::time::Instant::now();
        for bell in [1e11, 1e30, f64::INFINITY, f64::NAN, -1.] {
            let mut plane: Vec<f32> = (0..64 * 64).map(|i| (i % 2) as f32).collect();
            spread(&mut plane, 64, bell);
            assert!(plane.iter().all(|v| (0. ..=1.).contains(v)), "{bell}");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn an_edge_is_spread_as_excel_spreads_it() {
        // A shadow 50,000 EMU blurred at 200 dots an inch, from the image
        // in Excel's PDF: 153 where it is whole.
        let excel = [
            0, 1, 2, 5, 11, 23, 41, 64, 89, 112, 130, 142, 148, 151, 152, 153,
        ];
        let edge = 7.5;
        for bell in [1.9, 2.1, 9.] {
            let mut plane: Vec<f32> = (0..200).map(|x| if x < 100 { 0. } else { 1. }).collect();
            spread(&mut plane, 200, bell);
            // The bell curve's own integral, at the middles of the pixels.
            let mut sum = 0.;
            let whole: f64 = (2. * std::f64::consts::PI).sqrt() * bell;
            for (x, got) in plane.iter().enumerate().take(150) {
                let d = x as f64 - 100.;
                let got = f64::from(*got);
                assert!((got - sum / whole).abs() < 0.12, "{bell} {x}: {got}");
                sum += (-(d + 0.5) * (d + 0.5) / (2. * bell * bell)).exp();
            }
        }
        // As wide as Excel's.
        let mut plane: Vec<f32> = (0..16)
            .map(|x| if (x as f64) < edge { 0. } else { 1. })
            .collect();
        spread(&mut plane, 16, 1.94);
        for (x, want) in excel.iter().enumerate().take(13).skip(3) {
            let got = plane[x] * 153.;
            assert!((got - *want as f32).abs() < 16., "{x}: {got}, not {want}");
        }
    }

    #[test]
    fn what_is_set_grows_all_around() {
        let mut plane = vec![0.; 21 * 21];
        plane[10 * 21 + 10] = 1.;
        let grown = grown(&plane, 21, 5.);
        assert_eq!(grown[10 * 21 + 14], 1.);
        assert_eq!(grown[10 * 21 + 17], 0.);
        let part = 1. - (32f32.sqrt() - 5.);
        assert!((grown[14 * 21 + 14] - part).abs() < 1e-5);
    }
}
