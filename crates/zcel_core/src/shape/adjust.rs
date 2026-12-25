//! What Excel 365 makes of a picture's image before the picture is drawn:
//! Corrections, the saturation and the tone of Color, Artistic Effects and
//! Remove Background (`a14:imgEffect`). The file holds the image as it was
//! and the image as it came out, and shows the second, so nothing here is
//! done while drawing: `zcel_io::shapes::adjusting` makes the image anew
//! when one of these changes. What is done as a picture is drawn, such as
//! recolouring it, is a [`Tone`](super::effect::Tone).

/// One change to a picture's image. They are made in the order the file
/// lists them, each on what the one before left.
#[derive(Debug, Clone, PartialEq)]
pub enum PictureEffect {
    /// The background is clear. The file has what is kept only as the
    /// opacity of the image that came out.
    NoBackground,
    /// One of Artistic Effects, by DrawingML's name (`artisticBlur`; none
    /// when empty), with what the file says of it as it says it.
    Artistic {
        name: String,
        values: Vec<(String, i64)>,
    },
    /// Sharper, up to 1, or softer, down to -1.
    Sharpen(f64),
    /// The colour temperature in kelvins, from 1500 to 11500.
    Temperature(f64),
    /// How strong the colours are: 1 as they were, 0 grey, up to 4.
    Saturation(f64),
    /// Brightness and contrast, from -1 to 1.
    Light { bright: f64, contrast: f64 },
}

impl PictureEffect {
    /// The colour temperature that changes nothing.
    pub const DAYLIGHT: f64 = 6500.;

    /// Artistic Effects > Blur as its gallery gives it.
    pub fn blur() -> Self {
        Self::Artistic {
            name: "artisticBlur".to_owned(),
            values: Vec::new(),
        }
    }

    /// Whether zcel makes an image with it as Excel does. One it cannot is
    /// kept in the file, and left out of an image made anew.
    pub fn is_drawn(&self) -> bool {
        match self {
            Self::Artistic { name, .. } => name.is_empty() || name == "artisticBlur",
            _ => true,
        }
    }

    /// The place among the effects Excel's menus give a picture, which has
    /// one of each at most: also what tells two of a kind.
    pub const fn rank(&self) -> usize {
        match self {
            Self::NoBackground => 0,
            Self::Artistic { .. } => 1,
            Self::Sharpen(_) => 2,
            Self::Temperature(_) => 3,
            Self::Saturation(_) => 4,
            Self::Light { .. } => 5,
        }
    }

    /// Whether it leaves an image as it is.
    pub fn is_none(&self) -> bool {
        match self {
            Self::NoBackground => false,
            Self::Artistic { name, .. } => name.is_empty(),
            Self::Sharpen(by) => *by == 0.,
            Self::Temperature(kelvins) => *kelvins == Self::DAYLIGHT,
            Self::Saturation(by) => *by == 1.,
            Self::Light { bright, contrast } => *bright == 0. && *contrast == 0.,
        }
    }
}

/// `now` with `changes` made, each in the place of those of its kind:
/// one that leaves an image as it is takes them away, and one of a kind
/// there is none of goes where Excel's menus put it.
pub fn changed(now: &[PictureEffect], changes: &[PictureEffect]) -> Vec<PictureEffect> {
    let mut out = now.to_vec();
    for change in changes {
        let rank = change.rank();
        let at = out.iter().position(|e| e.rank() == rank);
        out.retain(|e| e.rank() != rank);
        if change.is_none() {
            continue;
        }
        let at = at.unwrap_or_else(|| {
            let after = out.iter().position(|e| e.rank() > rank);
            after.unwrap_or(out.len())
        });
        out.insert(at, change.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::PictureEffect::{Light, NoBackground, Saturation, Sharpen, Temperature};
    use super::*;

    #[test]
    fn a_change_takes_the_place_of_its_kind() {
        let light = |bright| Light {
            bright,
            contrast: 0.,
        };
        let one = changed(&[], &[light(0.2), Sharpen(0.5)]);
        assert_eq!(one, [Sharpen(0.5), light(0.2)]);
        let two = changed(&one, &[Sharpen(-0.5), Temperature(4700.)]);
        assert_eq!(two, [Sharpen(-0.5), Temperature(4700.), light(0.2)]);
        // An order of the file's own stays.
        let own = [light(0.2), NoBackground, light(0.1), Saturation(2.)];
        assert_eq!(
            changed(&own, &[light(0.4)]),
            [light(0.4), NoBackground, Saturation(2.)]
        );
        let none = [light(0.), Sharpen(0.), Temperature(6500.)];
        assert_eq!(changed(&two, &none), []);
    }
}
