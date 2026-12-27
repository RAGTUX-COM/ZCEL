//! Signature lines (Insert > Signature Line): the box with an X and a line
//! to sign on, and who is asked to sign there. zcel makes, shows and
//! writes them; it does not sign (ROADMAP.md, 0.4-K).

use std::sync::Arc;

use crate::Picture;
use crate::print::Font;
use crate::shape::color::Rgba;
use crate::shape::mark::{Affine, Mark, Paint, Point, Segment};

/// The provider of Office's own signature lines. A line of another one is
/// set up by that provider's program.
pub const OWN_PROVIDER: &str = "{00000000-0000-0000-0000-000000000000}";

/// What a signer is told unless the setup says something else.
pub const INSTRUCTIONS: &str = "Before signing this document, verify that the content you are \
                                signing is correct.";

/// The alternative text Excel gives a signature line.
pub const DESCRIPTION: &str = "Microsoft Office Signature Line...";

/// How large Excel makes one, in pixels at 100%.
pub const SIZE: (f64, f64) = (256., 128.);

/// What Signature Setup asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureSetup {
    pub signer: String,
    /// The signer's title, under the name.
    pub title: String,
    pub email: String,
    pub instructions: String,
    /// The signer may say why they sign.
    pub comments: bool,
    /// The date is shown in the line once it is signed.
    pub date: bool,
}

impl Default for SignatureSetup {
    fn default() -> Self {
        Self {
            signer: String::new(),
            title: String::new(),
            email: String::new(),
            instructions: INSTRUCTIONS.to_owned(),
            comments: false,
            date: true,
        }
    }
}

/// A signature line on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SignatureLine {
    /// The GUID in braces a signature names its line by.
    pub id: String,
    /// The GUID in braces of the program that signs.
    pub provider: String,
    pub setup: SignatureSetup,
    /// The picture its file has of it, as long as that is of this setup;
    /// without one it is drawn from the setup.
    pub picture: Option<Arc<Picture>>,
    /// Its shape as the file has it, for what else that says.
    pub shape: Option<Arc<str>>,
}

impl SignatureLine {
    /// A new one, of Office's own provider.
    pub fn new(setup: SignatureSetup) -> Self {
        Self {
            id: crate::new_comment_id(),
            provider: OWN_PROVIDER.to_owned(),
            setup,
            picture: None,
            shape: None,
        }
    }

    /// Whether its setup is changed here, and not by another program.
    pub fn is_own(&self) -> bool {
        self.provider.eq_ignore_ascii_case(OWN_PROVIDER)
    }

    /// The same line set up as `setup`.
    pub fn with_setup(&self, setup: SignatureSetup) -> Self {
        if setup == self.setup {
            return self.clone();
        }
        Self {
            setup,
            picture: None,
            ..self.clone()
        }
    }

    /// The line on a copy of its sheet, which is another one to sign.
    pub(crate) fn copied(&self) -> Self {
        Self {
            id: crate::new_comment_id(),
            ..self.clone()
        }
    }
}

/// What an unsigned line is drawn as in a box `size` pixels large at 100%.
/// The places are those of the picture Excel makes of one.
pub fn signature_marks(setup: &SignatureSetup, (width, height): (f64, f64)) -> Vec<Mark> {
    /// The points to a pixel.
    const PT: f64 = 0.75;
    const RIGHT: f64 = 241.;
    let to_box = Affine::scale(width / SIZE.0, height / SIZE.1);
    let rect = |[l, t, r, b]: [f64; 4], color: Rgba| Mark::Fill {
        path: to_box.path(&[
            Segment::Move((l, t)),
            Segment::Line((r, t)),
            Segment::Line((r, b)),
            Segment::Line((l, b)),
            Segment::Close,
        ]),
        paint: Paint::Solid(color),
    };
    let text = |text: &str, family: &str, size: f64, at: Point, bottom: f64| Mark::Text {
        text: text.to_owned(),
        font: Font {
            family: family.to_owned(),
            size: (size * PT) as f32,
            bold: false,
            italic: false,
        },
        color: Rgba::BLACK,
        spacing: 0.,
        place: Affine::translate(at.0, at.1).then(to_box),
        clip: Some(
            [
                (at.0 - 1., 0.),
                (RIGHT, 0.),
                (RIGHT, bottom),
                (at.0 - 1., bottom),
            ]
            .map(|p| to_box.apply(p)),
        ),
    };
    let mut out = vec![
        rect([0., 0., SIZE.0, SIZE.1], Rgba::WHITE),
        rect([0., 70., SIZE.0, 71.], Rgba::BLACK),
        text("X", "Arial", 18.3, (9.1, 66.4), 70.),
    ];
    // One line of text each: a line break is a space there.
    for (said, baseline) in [(&setup.signer, 86.6), (&setup.title, 104.3)] {
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        if !said.is_empty() {
            let bottom = baseline + 4.;
            out.push(text(&said, "Segoe UI", 10.86, (15.4, baseline), bottom));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(marks: &[Mark]) -> Vec<&str> {
        let text = |m| match m {
            &Mark::Text { ref text, .. } => Some(text.as_str()),
            _ => None,
        };
        marks.iter().filter_map(text).collect()
    }

    #[test]
    fn a_line_shows_who_is_to_sign_and_their_title() {
        let mut setup = SignatureSetup::default();
        assert_eq!(said(&signature_marks(&setup, SIZE)), ["X"]);
        "Ada\nExample".clone_into(&mut setup.signer);
        "Head of Tests".clone_into(&mut setup.title);
        "ada@example.com".clone_into(&mut setup.email);
        let marks = signature_marks(&setup, SIZE);
        assert_eq!(said(&marks), ["X", "Ada Example", "Head of Tests"]);
        // Twice as large, everything is twice as far.
        let large = signature_marks(&setup, (SIZE.0 * 2., SIZE.1 * 2.));
        let place = |m: &Mark| match m {
            Mark::Text { place, .. } => place.apply((0., 0.)),
            _ => unreachable!(),
        };
        let (a, b) = (place(&marks[3]), place(&large[3]));
        assert_eq!((a.0 * 2., a.1 * 2.), b);
    }

    #[test]
    fn a_line_set_up_again_is_the_same_one_to_sign() {
        let picture = Arc::new(Picture {
            format: crate::PictureFormat::Emf,
            bytes: Arc::from([1_u8]),
        });
        let mut line = SignatureLine::new(SignatureSetup::default());
        assert!(line.id.starts_with('{') && line.is_own());
        line.picture = Some(picture);
        assert_eq!(line.with_setup(SignatureSetup::default()), line);
        let other = line.with_setup(SignatureSetup {
            comments: true,
            ..SignatureSetup::default()
        });
        assert_eq!(other.id, line.id);
        // The picture was of the setup before.
        assert!(other.picture.is_none());
        assert_ne!(line.copied().id, line.id);
    }
}
