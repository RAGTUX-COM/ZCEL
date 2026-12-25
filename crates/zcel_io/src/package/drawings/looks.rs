//! The looks a picture and a text can be given: Excel's picture styles,
//! the presets of its Picture Effects and Text Effects menus and the
//! styles of its WordArt gallery, each by its name in Excel, from
//! `looks.txt`.

use std::sync::LazyLock;

/// A look by its name in Excel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub name: &'static str,
    /// What it sets of a shape's properties, as the file has it.
    pub(super) xml: &'static str,
}

/// A transform by its name in Excel and in DrawingML.
pub type Transform = (&'static str, &'static str);

/// The transforms of the Text Effects menu, by group.
pub const TRANSFORMS: [(&str, &[Transform]); 2] = [
    (
        "Follow Path",
        &[
            ("Arch", "textArchUp"),
            ("Arch: Down", "textArchDown"),
            ("Circle", "textCircle"),
            ("Button", "textButton"),
        ],
    ),
    (
        "Warp",
        &[
            ("Square", "textPlain"),
            ("Stop", "textStop"),
            ("Triangle: Up", "textTriangle"),
            ("Triangle: Down", "textTriangleInverted"),
            ("Chevron: Up", "textChevron"),
            ("Chevron: Down", "textChevronInverted"),
            ("Ring: Inside", "textRingInside"),
            ("Ring: Outside", "textRingOutside"),
            ("Arch: Warped", "textArchUpPour"),
            ("Arch: Warped Down", "textArchDownPour"),
            ("Warped Circle", "textCirclePour"),
            ("Warped Button", "textButtonPour"),
            ("Curve: Up", "textCurveUp"),
            ("Curve: Down", "textCurveDown"),
            ("Warp Up", "textCanUp"),
            ("Warp Down", "textCanDown"),
            ("Wave: Down", "textWave1"),
            ("Wave: Up", "textWave2"),
            ("Double Wave: Down-Up", "textDoubleWave1"),
            ("Double Wave: Up-Down", "textWave4"),
            ("Inflate", "textInflate"),
            ("Deflate", "textDeflate"),
            ("Inflate: Bottom", "textInflateBottom"),
            ("Deflate: Bottom", "textDeflateBottom"),
            ("Inflate: Top", "textInflateTop"),
            ("Deflate: Top", "textDeflateTop"),
            ("Deflate: Top, Inflate: Bottom", "textDeflateInflate"),
            (
                "Inflate: Middle, Deflate: Top and Bottom",
                "textDeflateInflateDeflate",
            ),
            ("Fade: Right", "textFadeRight"),
            ("Fade: Left", "textFadeLeft"),
            ("Fade: Up", "textFadeUp"),
            ("Fade: Down", "textFadeDown"),
            ("Slant: Up", "textSlantUp"),
            ("Slant: Down", "textSlantDown"),
            ("Cascade: Up", "textCascadeUp"),
            ("Cascade: Down", "textCascadeDown"),
        ],
    ),
];

static SECTIONS: LazyLock<Vec<(&'static str, Vec<Look>)>> = LazyLock::new(|| {
    let mut out: Vec<(&str, Vec<Look>)> = Vec::new();
    for line in include_str!("looks.txt").lines() {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push((name, Vec::new()));
        } else if let Some((name, xml)) = line.split_once(" | ")
            && let Some((_, looks)) = out.last_mut()
        {
            looks.push(Look { name, xml });
        }
    }
    out
});

fn section(name: &str) -> &'static [Look] {
    let mut sections = SECTIONS.iter();
    sections
        .find(|(n, _)| *n == name)
        .map_or(&[], |(_, looks)| looks)
}

/// The Picture Styles gallery.
pub fn picture_styles() -> &'static [Look] {
    section("Picture Styles")
}

/// The shadows: outside the shape, inside it and in perspective.
pub fn shadows() -> [(&'static str, &'static [Look]); 3] {
    ["Outer", "Inner", "Perspective"].map(|name| (name, section(name)))
}

pub fn reflections() -> &'static [Look] {
    section("Reflection")
}

pub fn glows() -> &'static [Look] {
    section("Glow")
}

/// As [`shadows`], for letters.
pub fn text_shadows() -> [(&'static str, &'static [Look]); 3] {
    [
        ("Outer", "Text Outer"),
        ("Inner", "Inner"),
        ("Perspective", "Text Perspective"),
    ]
    .map(|(name, of)| (name, section(of)))
}

pub fn text_reflections() -> &'static [Look] {
    section("Text Reflection")
}

/// The WordArt gallery, by Excel's rows of five.
pub fn wordart_styles() -> &'static [Look] {
    section("WordArt")
}

pub fn soft_edges() -> &'static [Look] {
    section("Soft Edges")
}

/// The effects a look sets.
pub fn effects_of(look: &Look) -> zcel_core::shape::effect::Effects {
    super::super::shapes::effects_in(look.xml)
}

/// The look called `name`, of any of the galleries.
pub fn look(name: &str) -> Option<Look> {
    let mut looks = SECTIONS.iter().flat_map(|(_, looks)| looks);
    looks.find(|l| l.name == name).copied()
}
