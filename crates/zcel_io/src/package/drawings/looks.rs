//! The looks a picture can be given: Excel's picture styles and the
//! presets of its Picture Effects menu, each by its name in Excel, from
//! `looks.txt`.

use std::sync::LazyLock;

/// A look by its name in Excel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub name: &'static str,
    /// What it sets of a shape's properties, as the file has it.
    pub(super) xml: &'static str,
}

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
