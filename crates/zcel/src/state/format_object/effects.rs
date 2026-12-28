//! Effects: the shadow, the reflection, the glow and the soft edges of the
//! selected objects by their numbers. What Excel does in three dimensions
//! is shown and not drawn, so it is only kept (`docs/limitations.md`).

use zcel_core::shape::color::{Rgba, ShapeColor};
use zcel_core::shape::effect::Effects;
use zcel_io::shapes::{self, EffectKind, EffectPart, LetterEdit, Look, ShapeEdit};

use super::super::GridState;
use super::paint::with_opaque;
use super::{
    Control, POINT, Row, Section, Unit, Value, What, holds_text, letters, missing, number, row,
    same, slider,
};

/// The presets of a kind of effect, after the one that takes it off; for
/// letters (`text`) Excel has some of their own.
pub(super) fn presets(kind: EffectKind, text: bool) -> Vec<Look> {
    match kind {
        EffectKind::Shadow if text => shapes::text_shadows()
            .into_iter()
            .flat_map(|(_, looks)| looks.iter().copied())
            .collect(),
        EffectKind::Reflection if text => shapes::text_reflections().into(),
        EffectKind::Shadow => shapes::shadows()
            .into_iter()
            .flat_map(|(_, looks)| looks.iter().copied())
            .collect(),
        EffectKind::Reflection => shapes::reflections().into(),
        EffectKind::Glow => shapes::glows().into(),
        EffectKind::SoftEdges => shapes::soft_edges().into(),
    }
}

fn title(kind: EffectKind) -> (&'static str, &'static str) {
    match kind {
        EffectKind::Shadow => ("Shadow", "No Shadow"),
        EffectKind::Reflection => ("Reflection", "No Reflection"),
        EffectKind::Glow => ("Glow", "No Glow"),
        EffectKind::SoftEdges => ("Soft Edges", "No Soft Edges"),
    }
}

const KINDS: [EffectKind; 4] = [
    EffectKind::Shadow,
    EffectKind::Reflection,
    EffectKind::Glow,
    EffectKind::SoftEdges,
];

/// The number of an effect as the pane counts it, 0 without the effect.
pub(super) fn number_of(of: &Effects, kind: EffectKind, part: EffectPart) -> f64 {
    let points = |emu: f64| emu / POINT;
    let clear = |color: &ShapeColor| 100. * (1. - f64::from(color.resolve(&[], Rgba::BLACK).alpha));
    match kind {
        EffectKind::Shadow => {
            let Some(shadow) = of.shadow.as_ref().or(of.inner.as_ref()) else {
                return 0.;
            };
            match part {
                EffectPart::Transparency => clear(&shadow.color),
                EffectPart::Size => shadow.scale.0.abs() * 100.,
                EffectPart::Blur => points(shadow.blur),
                EffectPart::Angle => shadow.way.rem_euclid(360.),
                EffectPart::Distance => points(shadow.distance),
            }
        }
        EffectKind::Reflection => {
            let Some(reflection) = &of.reflection else {
                return 0.;
            };
            match part {
                EffectPart::Transparency => 100. * (1. - reflection.from.0),
                EffectPart::Size => 100. * reflection.to.1,
                EffectPart::Blur => points(reflection.blur),
                EffectPart::Distance => points(reflection.distance),
                EffectPart::Angle => reflection.way,
            }
        }
        EffectKind::Glow => match (&of.glow, part) {
            (Some((_, color)), EffectPart::Transparency) => clear(color),
            (Some((size, _)), EffectPart::Size) => points(*size),
            _ => 0.,
        },
        EffectKind::SoftEdges => of.soft.map_or(0., points),
    }
}

fn is_there(of: &Effects, kind: EffectKind) -> bool {
    match kind {
        EffectKind::Shadow => of.shadow.is_some() || of.inner.is_some(),
        EffectKind::Reflection => of.reflection.is_some(),
        EffectKind::Glow => of.glow.is_some(),
        EffectKind::SoftEdges => of.soft.is_some_and(|size| size > 0.),
    }
}

pub(super) fn effect_section(kind: EffectKind, all: &[Effects], text: bool) -> Section {
    let looks = presets(kind, text);
    let mut choices = vec![title(kind).1];
    choices.extend(looks.iter().map(|l| l.name));
    // A preset is what it was chosen as until a number of it is changed.
    let chosen = same(all.iter().map(|e| {
        if !is_there(e, kind) {
            return Some(0);
        }
        let at = looks.iter().position(|look| {
            let preset = shapes::effects_of(look);
            match kind {
                EffectKind::Shadow => (&preset.shadow, &preset.inner) == (&e.shadow, &e.inner),
                EffectKind::Reflection => preset.reflection == e.reflection,
                EffectKind::Glow => preset.glow == e.glow,
                EffectKind::SoftEdges => preset.soft == e.soft,
            }
        });
        at.map(|n| n + 1)
    }))
    .flatten();
    let mut rows = vec![row(
        match text {
            true => What::TextEffectPreset(kind),
            false => What::EffectPreset(kind),
        },
        "Presets",
        Control::Combo(choices, chosen),
    )];
    let color = |e: &Effects| match kind {
        EffectKind::Shadow => {
            let shadow = e.shadow.as_ref().or(e.inner.as_ref());
            shadow.map(|s| s.color.clone())
        }
        _ => e.glow.as_ref().map(|(_, color)| color.clone()),
    };
    let named = match kind {
        EffectKind::Shadow => Some("Shadow Color"),
        EffectKind::Glow => Some("Glow Color"),
        _ => None,
    };
    if let Some(name) = named {
        let color = same(all.iter().map(color)).flatten();
        let what = match text {
            true => What::TextEffectColor(kind),
            false => What::EffectColor(kind),
        };
        rows.push(row(what, name, Control::Color(color)));
    }
    let parts: &[Slide] = match kind {
        EffectKind::Shadow => &[
            (
                EffectPart::Transparency,
                "Transparency",
                Unit::Percent,
                (0., 100.),
                1.,
            ),
            (EffectPart::Size, "Size", Unit::Percent, (1., 200.), 1.),
            (EffectPart::Blur, "Blur", Unit::Points, (0., 100.), 1.),
            (EffectPart::Angle, "Angle", Unit::Degrees, (0., 359.), 10.),
            (
                EffectPart::Distance,
                "Distance",
                Unit::Points,
                (0., 200.),
                1.,
            ),
        ],
        EffectKind::Reflection => &[
            (
                EffectPart::Transparency,
                "Transparency",
                Unit::Percent,
                (0., 100.),
                1.,
            ),
            (EffectPart::Size, "Size", Unit::Percent, (0., 100.), 1.),
            (EffectPart::Blur, "Blur", Unit::Points, (0., 100.), 1.),
            (
                EffectPart::Distance,
                "Distance",
                Unit::Points,
                (0., 100.),
                1.,
            ),
        ],
        EffectKind::Glow => &[
            (EffectPart::Size, "Size", Unit::Points, (0., 150.), 1.),
            (
                EffectPart::Transparency,
                "Transparency",
                Unit::Percent,
                (0., 100.),
                1.,
            ),
        ],
        EffectKind::SoftEdges => &[(EffectPart::Size, "Size", Unit::Points, (0., 100.), 1.)],
    };
    for (part, name, unit, ends, step) in parts {
        let tenth = |v: f64| (v * 10.).round() / 10.;
        let now = same(all.iter().map(|e| tenth(number_of(e, kind, *part))));
        // A shadow inside a shape is of the shape's own size.
        let sized = *part != EffectPart::Size || all.iter().all(|e| e.inner.is_none());
        rows.push(
            row(
                match text {
                    true => What::TextEffect(kind, *part),
                    false => What::Effect(kind, *part),
                },
                name,
                slider(now, *unit, *ends, *step),
            )
            .enabled(kind != EffectKind::Shadow || sized),
        );
    }
    Section {
        title: title(kind).0,
        rows,
    }
}

/// A number of an effect as the pane has it: its name, its unit, its ends
/// and its step.
type Slide = (EffectPart, &'static str, Unit, (f64, f64), f64);

/// What Excel has of the third dimension, for all to see that it is there.
fn solid_sections() -> [Section; 2] {
    let points = || number(Some(0.), Unit::Points, (0., 1584.), 0.5);
    let degrees = || number(Some(0.), Unit::Degrees, (0., 359.9), 10.);
    let words = |name| row(What::Words, name, Control::Heading);
    let mut format: Vec<Row> = Vec::new();
    for (name, rows) in [
        ("Top bevel", ["Width", "Height"]),
        ("Bottom bevel", ["Width", "Height"]),
    ] {
        format.push(words(name));
        format.extend(missing(&rows.map(|r| (r, points()))));
    }
    format.extend(missing(&[
        ("Depth", points()),
        ("Contour", points()),
        ("Material", Control::Combo(Vec::new(), None)),
        ("Lighting", Control::Combo(Vec::new(), None)),
    ]));
    let rotation = missing(&[
        ("Presets", Control::Combo(Vec::new(), None)),
        ("X Rotation", degrees()),
        ("Y Rotation", degrees()),
        ("Z Rotation", degrees()),
        ("Perspective", degrees()),
    ]);
    [("3-D Format", format), ("3-D Rotation", rotation)]
        .map(|(title, rows)| Section { title, rows })
}

impl GridState {
    pub(super) fn effect_sections(&self) -> Vec<Section> {
        let shapes = self.format_shapes();
        let all: Vec<Effects> = shapes.iter().map(|s| s.effects.clone()).collect();
        let mut out: Vec<Section> = KINDS.map(|kind| effect_section(kind, &all, false)).into();
        out.extend(solid_sections());
        out
    }

    /// The effects of the letters of each shape selected that has any.
    fn letter_effects(&self) -> Vec<Effects> {
        let shapes = self.format_shapes();
        let texts = shapes.iter().filter(|s| holds_text(s));
        texts.map(|s| letters(s).effects).collect()
    }

    /// Text Effects. Letters have no soft edges, as in Excel.
    pub(super) fn text_effect_sections(&self) -> Vec<Section> {
        let all = self.letter_effects();
        let mut out: Vec<Section> = KINDS.map(|kind| effect_section(kind, &all, true)).into();
        let none = all.is_empty();
        let off = |s: &&mut Section| none || s.title == "Soft Edges";
        for section in out.iter_mut().filter(off) {
            for row in &mut section.rows {
                row.enabled = false;
            }
        }
        out.extend(solid_sections());
        out
    }

    pub(super) fn set_effect(&mut self, what: What, value: Value) -> bool {
        // The same is done to a shape's own and to its letters'.
        let (of, text) = match what {
            What::TextEffectPreset(kind) => (What::EffectPreset(kind), true),
            What::TextEffectColor(kind) => (What::EffectColor(kind), true),
            What::TextEffect(kind, part) => (What::Effect(kind, part), true),
            other => (other, false),
        };
        let edit = match (of, value) {
            (What::EffectPreset(kind), Value::Choice(0)) => match text {
                true => ShapeEdit::Letters(LetterEdit::NoEffect(kind)),
                false => ShapeEdit::NoEffect(kind),
            },
            (What::EffectPreset(kind), Value::Choice(n)) => {
                let Some(look) = presets(kind, text).get(n - 1).copied() else {
                    return false;
                };
                match text {
                    true => ShapeEdit::Letters(LetterEdit::Look(look)),
                    false => ShapeEdit::Look(look),
                }
            }
            (What::EffectColor(kind), Value::Color(color)) => {
                // As much shows through it as did; one made new is as
                // clear as Excel makes it.
                let first = match text {
                    true => self.letter_effects().into_iter().next(),
                    false => self.format_shapes().first().map(|s| s.effects.clone()),
                };
                let now = first
                    .filter(|e| is_there(e, kind))
                    .map(|e| number_of(&e, kind, EffectPart::Transparency));
                let seen = now.map_or(1., |clear| 1. - clear / 100.);
                let color = with_opaque(&color, seen);
                match text {
                    true => ShapeEdit::Letters(LetterEdit::EffectColor(kind, color)),
                    false => ShapeEdit::EffectColor(kind, color),
                }
            }
            (What::Effect(kind, part), Value::Number(v)) => {
                let share = match (kind, part) {
                    (_, EffectPart::Transparency)
                    | (EffectKind::Shadow | EffectKind::Reflection, EffectPart::Size) => v / 100.,
                    _ => v,
                };
                match text {
                    true => ShapeEdit::Letters(LetterEdit::Effect(kind, part, share)),
                    false => ShapeEdit::Effect(kind, part, share),
                }
            }
            _ => return false,
        };
        self.edit_shapes(&[edit])
    }
}
