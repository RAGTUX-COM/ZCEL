//! Colours as DrawingML writes them: one of the theme's or a colour of
//! its own, put through changes to its lightness, saturation, opacity and
//! so on, worked out when a shape is drawn, so that shapes follow a change
//! of theme.

/// A colour and how opaque it is, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    /// `0xRRGGBB`.
    pub rgb: u32,
    pub alpha: f32,
}

impl Rgba {
    pub const BLACK: Self = Self::solid(0);
    pub const WHITE: Self = Self::solid(0xff_ffff);
    pub const CLEAR: Self = Self { rgb: 0, alpha: 0. };

    pub const fn solid(rgb: u32) -> Self {
        Self { rgb, alpha: 1. }
    }

    /// The colour `share` of the way from this one to `other`.
    pub fn mix(self, other: Self, share: f32) -> Self {
        let share = share.clamp(0., 1.);
        let part = |shift: u32| {
            let (a, b) = (
                (self.rgb >> shift & 0xff) as f32,
                (other.rgb >> shift & 0xff) as f32,
            );
            ((a + (b - a) * share).round() as u32) << shift
        };
        Self {
            rgb: part(16) | part(8) | part(0),
            alpha: self.alpha + (other.alpha - self.alpha) * share,
        }
    }
}

/// What a colour starts from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorBase {
    Rgb(u32),
    /// One of the theme's, as files number them: light 1, dark 1, light
    /// 2, dark 2, six accents, the hyperlink and the followed hyperlink.
    Theme(u8),
    /// The colour a style of the theme is asked for in (`phClr`).
    Asked,
}

/// A change to a colour; the numbers are shares (1 for 100%), degrees for
/// hues.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorChange {
    Tint(f64),
    Shade(f64),
    LumMod(f64),
    LumOff(f64),
    Lum(f64),
    SatMod(f64),
    SatOff(f64),
    Sat(f64),
    HueMod(f64),
    HueOff(f64),
    Hue(f64),
    Alpha(f64),
    AlphaMod(f64),
    AlphaOff(f64),
    Gray,
    Inverse,
    Complement,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeColor {
    pub base: ColorBase,
    /// In the order they are made.
    pub changes: Vec<ColorChange>,
}

impl ShapeColor {
    pub const fn rgb(rgb: u32) -> Self {
        Self {
            base: ColorBase::Rgb(rgb),
            changes: Vec::new(),
        }
    }

    pub const fn theme(index: u8) -> Self {
        Self {
            base: ColorBase::Theme(index),
            changes: Vec::new(),
        }
    }

    /// The colour in a theme of `colors`, `asked` being the one a style
    /// is asked for in.
    pub fn resolve(&self, colors: &[u32], asked: Rgba) -> Rgba {
        let start = match self.base {
            ColorBase::Rgb(rgb) => Rgba::solid(rgb),
            ColorBase::Theme(index) => {
                Rgba::solid(colors.get(usize::from(index)).copied().unwrap_or(0))
            }
            ColorBase::Asked => asked,
        };
        let mut alpha = f64::from(start.alpha);
        let mut c = split(start.rgb);
        for change in &self.changes {
            match *change {
                // Toward white and black in the light itself.
                ColorChange::Tint(t) => c = linear(c, |v| v * t + 1. - t),
                ColorChange::Shade(s) => c = linear(c, |v| v * s),
                ColorChange::Alpha(a) => alpha = a,
                ColorChange::AlphaMod(m) => alpha *= m,
                ColorChange::AlphaOff(o) => alpha += o,
                ColorChange::Gray => {
                    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    c = [y; 3];
                }
                ColorChange::Inverse => c = linear(c, |v| 1. - v),
                _ => {
                    let [mut h, mut s, mut l] = to_hsl(c);
                    match *change {
                        ColorChange::LumMod(m) => l *= m,
                        ColorChange::LumOff(o) => l += o,
                        ColorChange::Lum(v) => l = v,
                        ColorChange::SatMod(m) => s *= m,
                        ColorChange::SatOff(o) => s += o,
                        ColorChange::Sat(v) => s = v,
                        ColorChange::HueMod(m) => h *= m,
                        ColorChange::HueOff(o) => h += o,
                        ColorChange::Hue(v) => h = v,
                        ColorChange::Complement => h += 180.,
                        _ => {}
                    }
                    c = from_hsl([h.rem_euclid(360.), s.clamp(0., 1.), l.clamp(0., 1.)]);
                }
            }
        }
        Rgba {
            rgb: join(c),
            alpha: alpha.clamp(0., 1.) as f32,
        }
    }
}

fn split(rgb: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from(rgb >> shift & 0xff) / 255.)
}

fn join(c: [f64; 3]) -> u32 {
    c.iter().fold(0, |rgb, v| {
        rgb << 8 | (v.clamp(0., 1.) * 255.).round() as u32
    })
}

/// `c` with `change` made to the light each part stands for.
fn linear(c: [f64; 3], change: impl Fn(f64) -> f64) -> [f64; 3] {
    c.map(|v| {
        let light = if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        let light = change(light).clamp(0., 1.);
        if light <= 0.003_130_8 {
            light * 12.92
        } else {
            1.055 * light.powf(1. / 2.4) - 0.055
        }
    })
}

/// Hue in degrees, saturation and lightness.
fn to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.;
    let d = max - min;
    if d < 1e-9 {
        return [0., 0., l];
    }
    let s = d / (1. - (2. * l - 1.).abs()).max(1e-9);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    [h * 60., s, l]
}

fn from_hsl([h, s, l]: [f64; 3]) -> [f64; 3] {
    let c = (1. - (2. * l - 1.).abs()) * s;
    let x = c * (1. - ((h / 60.).rem_euclid(2.) - 1.).abs());
    let m = l - c / 2.;
    let [r, g, b] = match (h / 60.) as u32 {
        0 => [c, x, 0.],
        1 => [x, c, 0.],
        2 => [0., c, x],
        3 => [0., x, c],
        4 => [x, 0., c],
        _ => [c, 0., x],
    };
    [r + m, g + m, b + m]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Office theme of 2023 on: light 1, dark 1, light 2, dark 2 and
    /// the first two accents.
    const THEME: [u32; 6] = [0xffffff, 0, 0xe8e8e8, 0x0e2841, 0x156082, 0xe97132];

    fn of(index: u8, changes: &[ColorChange]) -> u32 {
        ShapeColor {
            base: ColorBase::Theme(index),
            changes: changes.to_vec(),
        }
        .resolve(&THEME, Rgba::BLACK)
        .rgb
    }

    /// The colours Excel 365 for Windows wrote in the PDF of `shapes.xlsx`
    /// for shapes with these changes to the theme's colours.
    #[test]
    fn changed_theme_colours_are_the_ones_excel_draws() {
        use ColorChange::{LumMod, LumOff, Shade};
        assert_eq!(of(4, &[Shade(0.15)]), 0x042433);
        assert_eq!(of(5, &[LumMod(0.2), LumOff(0.8)]), 0xFBE3D6);
        assert_eq!(of(5, &[LumMod(0.4), LumOff(0.6)]), 0xF6C6AD);
        assert_eq!(of(5, &[LumMod(0.6), LumOff(0.4)]), 0xF2AA84);
        assert_eq!(of(5, &[LumMod(0.75)]), 0xC04F15);
        assert_eq!(of(5, &[LumMod(0.5)]), 0x80350E);
    }

    #[test]
    fn a_style_takes_the_colour_it_is_asked_for_in() {
        let half = ShapeColor {
            base: ColorBase::Asked,
            changes: vec![ColorChange::Alpha(0.5)],
        };
        assert_eq!(
            half.resolve(&THEME, Rgba::solid(0x123456)),
            Rgba {
                rgb: 0x123456,
                alpha: 0.5
            }
        );
        assert_eq!(Rgba::BLACK.mix(Rgba::WHITE, 0.5).rgb, 0x808080);
    }
}
