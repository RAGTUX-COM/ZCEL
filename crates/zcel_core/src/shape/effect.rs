//! What is done to a shape or a picture beyond its fill and line: the
//! shadows, glows, soft edges and reflections of DrawingML's effect list,
//! and the changes a picture's colours are put through before it is
//! drawn. The numbers are Excel's, measured on the PDFs it writes
//! (`tools/oracle/windows/make-pictures.ps1`).

use super::EMU;
use super::color::{Rgba, ShapeColor};
use super::mark::{Affine, Effect, Mark};

/// A change to a picture's colours, as its file has it. They are made in
/// order.
#[derive(Debug, Clone, PartialEq)]
pub enum Tone {
    /// Lighter or darker, and with more or less contrast: shares from -1
    /// to 1, 0 being no change.
    Light {
        bright: f64,
        contrast: f64,
    },
    Gray,
    /// Black below a share of white's light, white from it on.
    TwoLevel(f64),
    /// From the first colour, where it is black, to the second, where it
    /// is white.
    Duotone(ShapeColor, ShapeColor),
    /// One colour shown as another, which may be clear.
    Instead {
        from: ShapeColor,
        to: ShapeColor,
    },
}

/// A [`Tone`] with its colours worked out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tint {
    Light { bright: f64, contrast: f64 },
    Gray,
    TwoLevel(f64),
    Duotone(Rgba, Rgba),
    Instead { from: u32, to: Rgba },
}

impl Tone {
    pub(super) fn tint(&self, colors: &[u32]) -> Tint {
        let resolve = |c: &ShapeColor| c.resolve(colors, Rgba::BLACK);
        match self {
            Self::Light { bright, contrast } => Tint::Light {
                bright: *bright,
                contrast: *contrast,
            },
            Self::Gray => Tint::Gray,
            Self::TwoLevel(share) => Tint::TwoLevel(*share),
            Self::Duotone(dark, light) => Tint::Duotone(resolve(dark), resolve(light)),
            Self::Instead { from, to } => Tint::Instead {
                from: resolve(from).rgb,
                to: resolve(to),
            },
        }
    }
}

/// How light a colour is, from 0 to 255.
fn light([r, g, b, _]: [u8; 4]) -> f64 {
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

impl Tint {
    /// A pixel (red, green, blue and opacity, the colours not multiplied
    /// by it) after the change.
    pub fn apply(&self, pixel: [u8; 4]) -> [u8; 4] {
        let [r, g, b, a] = pixel;
        let whole = |v: f64| v.round().clamp(0., 255.) as u8;
        match *self {
            Self::Light { bright, contrast } => {
                // Contrast turns the slope about the middle; brightness
                // is added, the more the steeper the slope.
                let slope = if contrast > 0. {
                    1. / (1. - contrast).max(1e-3)
                } else {
                    1. + contrast
                };
                let add = bright * 255. * (1. + slope) / 2.;
                let part = |v: u8| whole((f64::from(v) - 127.5) * slope + 127.5 + add);
                [part(r), part(g), part(b), a]
            }
            Self::Gray => {
                let v = whole(light(pixel));
                [v, v, v, a]
            }
            Self::TwoLevel(share) => {
                let v = if light(pixel) >= share * 255. { 255 } else { 0 };
                [v, v, v, a]
            }
            Self::Duotone(dark, bright) => {
                let share = light(pixel) / 255.;
                let part = |shift: u32| {
                    let of = |c: Rgba| f64::from(c.rgb >> shift & 0xff);
                    whole(of(dark) + (of(bright) - of(dark)) * share)
                };
                let alpha = f64::from(dark.alpha + (bright.alpha - dark.alpha) * share as f32);
                [part(16), part(8), part(0), whole(f64::from(a) * alpha)]
            }
            Self::Instead { from, to } => {
                let same = from == u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
                if !same {
                    return pixel;
                }
                let part = |shift: u32| (to.rgb >> shift & 0xff) as u8;
                let alpha = whole(f64::from(a) * f64::from(to.alpha));
                [part(16), part(8), part(0), alpha]
            }
        }
    }
}

/// A shadow cast behind a shape, or into it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    pub color: ShapeColor,
    /// How far its edge is spread, in EMU.
    pub blur: f64,
    /// How far it is moved, in EMU, and which way, in degrees clockwise
    /// from the right.
    pub distance: f64,
    pub way: f64,
    /// Its size across and down, as shares of the shape's.
    pub scale: (f64, f64),
    /// How it is slanted across and down, in degrees.
    pub skew: (f64, f64),
    /// The point of the shape's box that stays where it is as the shadow
    /// is sized and slanted, as shares of the box.
    pub fixed: (f64, f64),
    /// Whether it turns with the shape.
    pub turns: bool,
}

/// A mirror image below a shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Reflection {
    /// In EMU, as the distance is.
    pub blur: f64,
    pub distance: f64,
    pub way: f64,
    /// How opaque it is where it begins and where it ends, and where that
    /// is, as shares of the shape's height.
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub scale: (f64, f64),
    pub skew: (f64, f64),
    pub fixed: (f64, f64),
    pub turns: bool,
}

/// A shape's effect list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Effects {
    pub shadow: Option<Shadow>,
    pub inner: Option<Shadow>,
    /// How far it reaches, in EMU, and its colour.
    pub glow: Option<(f64, ShapeColor)>,
    /// How far in from the edge the shape fades, in EMU.
    pub soft: Option<f64>,
    pub reflection: Option<Reflection>,
}

impl Effects {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// The effects as letters of `size` points show them: measured in what
    /// Excel draws, how far they reach grows as the cube root of the size's
    /// square, and is what the file says at 78 points. A mirror image's
    /// distance grows as the size does, and all of them turn with the text
    /// whatever the file says.
    pub(super) fn of_letters(&self, size: f64) -> Self {
        let share = (size.max(0.) / 78.).cbrt().powi(2);
        let shadow = |s: &Shadow| Shadow {
            blur: s.blur * share,
            distance: s.distance * share,
            turns: true,
            ..s.clone()
        };
        Self {
            shadow: self.shadow.as_ref().map(shadow),
            // One into them reaches in about half as far.
            inner: self.inner.as_ref().map(shadow).map(|s| Shadow {
                blur: s.blur * 0.5,
                distance: s.distance * 0.6,
                ..s
            }),
            glow: (self.glow.as_ref()).map(|(radius, color)| (radius * share, color.clone())),
            soft: None,
            reflection: self.reflection.as_ref().map(|r| Reflection {
                blur: r.blur * share,
                distance: r.distance * size / 15.2,
                turns: true,
                ..r.clone()
            }),
        }
    }

    /// `body`, the marks of a shape whose box of `size` pixels `plane`
    /// takes to where it shows, with the effects around and over it. Those
    /// of letters have their `foot`, so far down the box, where their mirror
    /// image begins.
    pub(super) fn around(
        &self,
        body: Vec<Mark>,
        size: (f64, f64),
        foot: Option<f64>,
        plane: Affine,
        colors: &[u32],
        out: &mut Vec<Mark>,
    ) {
        let resolve = |c: &ShapeColor| c.resolve(colors, Rgba::BLACK);
        let layer = |effect: Effect| Mark::Layer {
            marks: body.clone(),
            effect,
        };
        let mut behind = Vec::new();
        let letters = foot.is_some();
        let foot = foot.unwrap_or(size.1);
        if let Some(r) = &self.reflection {
            let map = cast(
                (r.distance, r.way),
                r.scale,
                r.skew,
                r.fixed,
                r.turns,
                (size.0, foot),
                plane,
            );
            // The mirror image is as opaque as where it is mirrored from,
            // from the foot of the shape up.
            let up = |share: f64| plane.apply((size.0 / 2., foot * (1. - share)));
            behind.push(layer(Effect::Mirror {
                map,
                blur: r.blur / EMU,
                from: (up(r.from.1), r.from.0 as f32),
                to: (up(r.to.1), r.to.0 as f32),
            }));
        }
        if let Some(s) = &self.shadow {
            behind.push(layer(Effect::Shadow {
                map: cast(
                    (s.distance, s.way),
                    s.scale,
                    s.skew,
                    s.fixed,
                    s.turns,
                    size,
                    plane,
                ),
                blur: s.blur / EMU,
                color: resolve(&s.color),
            }));
        }
        if let Some((radius, color)) = &self.glow {
            behind.push(layer(Effect::Glow {
                radius: radius / EMU,
                color: resolve(color),
            }));
            // The shadow of letters is that of their glow too.
            if letters && self.shadow.is_some() {
                let last = behind.len() - 1;
                let glow = behind[last].clone();
                if let Mark::Layer { marks, .. } = &mut behind[last - 1] {
                    marks.insert(0, glow);
                }
            }
        }
        let inner = self.inner.as_ref().map(|s| {
            let (sin, cos) = s.way.to_radians().sin_cos();
            layer(Effect::Inner {
                // It falls in from the side it is said to go to.
                by: (-s.distance / EMU * cos, -s.distance / EMU * sin),
                blur: s.blur / EMU,
                color: resolve(&s.color),
            })
        });
        out.extend(behind);
        match self.soft {
            Some(radius) if radius > 0. => out.push(layer(Effect::Soft {
                radius: radius / EMU,
            })),
            _ => out.extend(body),
        }
        out.extend(inner);
    }
}

/// Where what a shape casts falls: the map from the shape as it shows.
fn cast(
    (distance, way): (f64, f64),
    scale: (f64, f64),
    skew: (f64, f64),
    fixed: (f64, f64),
    turns: bool,
    (w, h): (f64, f64),
    plane: Affine,
) -> Affine {
    let (sin, cos) = way.to_radians().sin_cos();
    let (dx, dy) = (distance / EMU * cos, distance / EMU * sin);
    let slant = |degrees: f64| degrees.clamp(-89., 89.).to_radians().tan();
    let change = |(x, y): (f64, f64)| {
        Affine::translate(-x, -y)
            .then(Affine {
                a: scale.0,
                b: slant(skew.1),
                c: slant(skew.0),
                d: scale.1,
                e: 0.,
                f: 0.,
            })
            .then(Affine::translate(x + dx, y + dy))
    };
    let still = (w * fixed.0, h * fixed.1);
    match (turns, plane.inverse()) {
        // In the shape's own plane, then back to where it shows.
        (true, Some(back)) => back.then(change(still)).then(plane),
        _ => {
            // About the same corner of the box around it as it shows.
            let corners = [(0., 0.), (w, 0.), (w, h), (0., h)].map(|p| plane.apply(p));
            let ends = |of: fn(&(f64, f64)) -> f64| {
                corners
                    .iter()
                    .map(of)
                    .fold((f64::MAX, f64::MIN), |(l, r), v| (l.min(v), r.max(v)))
            };
            let ((l, r), (t, b)) = (ends(|p| p.0), ends(|p| p.1));
            change((l + (r - l) * fixed.0, t + (b - t) * fixed.1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_change_as_excel_changes_them() {
        // What Excel made of a ramp of greys, a colour at 0, 64, 128 and
        // 192, read from the pictures in its PDF.
        for (bright, contrast, want) in [
            (0.4, 0., [102, 166, 230, 255]),
            (-0.4, 0., [0, 0, 25, 89]),
            (0., 0.6, [0, 0, 128, 255]),
            (0., -0.6, [76, 102, 127, 153]),
            (0.2, 0.4, [0, 89, 196, 255]),
            (0.7, -0.7, [205, 224, 243, 255]),
        ] {
            let tint = Tint::Light { bright, contrast };
            for (v, want) in [0u8, 64, 128, 192].into_iter().zip(want) {
                let [got, _, _, _] = tint.apply([v, v, v, 255]);
                assert!(
                    got.abs_diff(want) <= 1,
                    "{bright} {contrast} {v}: {got}, not {want}"
                );
            }
        }
        assert_eq!(Tint::Gray.apply([255, 0, 0, 255])[0], 54);
        assert_eq!(Tint::Gray.apply([0, 0, 255, 9]), [18, 18, 18, 9]);
        let half = Tint::TwoLevel(0.5);
        assert_eq!(half.apply([0, 255, 0, 255])[0], 255);
        assert_eq!(half.apply([255, 0, 0, 255])[0], 0);
        let clear = Tint::Instead {
            from: 0x010203,
            to: Rgba::CLEAR,
        };
        assert_eq!(clear.apply([1, 2, 3, 255]), [0; 4]);
        assert_eq!(clear.apply([1, 2, 4, 255]), [1, 2, 4, 255]);
    }
}
