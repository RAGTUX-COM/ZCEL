//! Letters drawn as more than plain text: painted with a gradient or a
//! pattern, with a line around them, with effects behind them, or put
//! along the paths of a transform (WordArt). They are drawn by their
//! outlines, which a [`crate::print::Measure`] with fonts gives. Beside the
//! outlines goes the text itself, clear, for what looks for the words of a
//! shape: the caret, a press, a search in the PDF.
//!
//! What Excel does was measured on the PDFs it makes of `wordart.xlsx`
//! (`tools/oracle/windows/make-wordart.ps1`).

use std::sync::Arc;

use super::color::Rgba;
use super::effect::Effects;
use super::mark::{Affine, Mark, Paint, Point, Segment, bounds};
use super::text::Face;
use super::{Fill, LineLook, Look, line, warp};
use crate::print::Font;

/// The most letters of one text drawn by their outlines, and the most
/// stretches of it drawn with effects; the rest is drawn plainly. No text
/// that is looked at has as many, and a file may ask for any number.
const MOST_LETTERS: usize = 20_000;
const MOST_EFFECTS: usize = 200;

/// What is left of what one text may be drawn with.
pub(super) struct Budget {
    letters: usize,
    effects: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            letters: MOST_LETTERS,
            effects: MOST_EFFECTS,
        }
    }
}

/// How the letters of a run differ from plain ones.
#[derive(Debug, Clone, Default)]
pub(super) struct Style {
    /// What they are painted with, when it is not one colour.
    pub fill: Option<Arc<Fill>>,
    pub outline: Option<Arc<LineLook>>,
    pub effects: Effects,
}

impl Style {
    /// Whether the letters have to be drawn by their outlines.
    fn is_shaped(&self) -> bool {
        self.fill.is_some() || self.outline.is_some()
    }
}

impl Face {
    /// Its size in points.
    fn points(&self) -> f64 {
        f64::from(self.font.size) * 0.75
    }

    /// Whether the effects of `next` go on from this one's.
    fn casts_as(&self, next: &Self) -> bool {
        self.style.effects == next.style.effects && self.font.size == next.font.size
    }
}

/// A stretch of a line in one look.
pub(super) struct Strip {
    pub face: usize,
    pub text: String,
    /// From where to where it goes along its line, in the plane its lines
    /// are level in, and where its baseline is.
    pub from: f64,
    pub to: f64,
    pub baseline: f64,
    /// The lines under and through it: top and thickness.
    pub rules: Vec<(f64, f64)>,
}

/// A line of text set: its box and its stretches.
pub(super) struct Set {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub ascent: f64,
    /// Where along the way it is given a line begins, from 0 (at its
    /// start) to 1 (at its end).
    pub lean: f64,
    pub strips: Vec<Strip>,
}

/// The four sides of a box as a path.
fn block([l, t, r, b]: [f64; 4]) -> [Segment; 5] {
    [
        Segment::Move((l, t)),
        Segment::Line((r, t)),
        Segment::Line((r, b)),
        Segment::Line((l, b)),
        Segment::Close,
    ]
}

impl Strip {
    /// The outlines of its rules, one path to a rule.
    fn ruled(&self) -> Vec<Vec<Segment>> {
        let of = |&(top, thick): &(f64, f64)| block([self.from, top, self.to, top + thick]);
        self.rules.iter().map(|r| of(r).to_vec()).collect()
    }

    /// The outlines of its letters; `None` when they have none to give or
    /// are too many.
    fn outline(&self, face: &Face, look: &Look<'_>, budget: &mut Budget) -> Option<Vec<Segment>> {
        if self.text.trim().is_empty() {
            return Some(Vec::new());
        }
        budget.letters = budget.letters.checked_sub(self.text.chars().count())?;
        let path = look.measure.outline(&self.text, &face.font, face.spacing)?;
        Some(Affine::translate(self.from, self.baseline).path(&path))
    }

    fn written(&self, face: &Face, color: Rgba, plane: Affine, clip: Option<[Point; 4]>) -> Mark {
        Mark::Text {
            text: self.text.clone(),
            font: face.font.clone(),
            color,
            spacing: face.spacing,
            place: Affine::translate(self.from, self.baseline).then(plane),
            clip,
        }
    }
}

/// The text of a strip that is there to be found and not to be seen.
fn unseen(color: Rgba) -> Rgba {
    Rgba { alpha: 0., ..color }
}

/// Paints outlines as a run's letters are: `size` is that of the box a
/// gradient goes over, which `plane` takes to where it shows.
fn painted(
    paths: &[Vec<Segment>],
    face: &Face,
    size: (f64, f64),
    plane: Affine,
    look: &Look<'_>,
    out: &mut Vec<Mark>,
) {
    let style = &face.style;
    let of = |fill: &Fill| super::paint(fill, size, plane, look.colors, look.text, None);
    let paint = match &style.fill {
        Some(fill) => of(fill),
        None => Some(Paint::Solid(face.color)),
    };
    let paint = paint.filter(|p| !p.is_clear());
    let pen = style.outline.as_ref().and_then(|own| {
        let none = LineLook::default();
        super::pen(own, (&none, look.text), size, plane, look.colors, None)
    });
    for path in paths.iter().filter(|p| !p.is_empty()) {
        if let Some(paint) = &paint {
            out.push(Mark::Fill {
                path: path.clone(),
                paint: paint.clone(),
            });
        }
        if let Some(pen) = &pen {
            line::stroke(path, pen, out);
        }
    }
}

/// Draws a line of text that stands as it was set.
pub(super) fn draw(
    line: &Set,
    faces: &[Face],
    (plane, clip): (Affine, Option<[Point; 4]>),
    look: &Look<'_>,
    budget: &mut Budget,
    out: &mut Vec<Mark>,
) {
    // The box of the whole line is what gradients go over and what effects
    // are sized about, also those of a part of it.
    let own = Affine::translate(line.left, line.top).then(plane);
    let size = (line.width, line.height);
    let mut strips = line.strips.iter().peekable();
    while let Some(first) = strips.next() {
        let look_of = &faces[first.face];
        let effects = &look_of.style.effects;
        let mut together = vec![first];
        if !effects.is_none() {
            while let Some(next) = strips.next_if(|s| look_of.casts_as(&faces[s.face])) {
                together.push(next);
            }
        }
        let mut body = Vec::new();
        let mut found = Vec::new();
        for strip in together {
            let face = &faces[strip.face];
            let empty = strip.text.trim().is_empty();
            let shaped = (face.style.is_shaped())
                .then(|| strip.outline(face, look, budget))
                .flatten();
            let ruled = strip.ruled().into_iter().map(|r| plane.path(&r));
            if let Some(path) = shaped {
                let mut paths = vec![plane.path(&path)];
                paths.extend(ruled);
                painted(&paths, face, size, own, look, &mut body);
                if !empty {
                    found.push(strip.written(face, unseen(face.color), plane, clip));
                }
                continue;
            }
            body.extend(ruled.map(|path| Mark::Fill {
                path,
                paint: Paint::Solid(face.color),
            }));
            if !empty {
                body.push(strip.written(face, face.color, plane, clip));
            }
        }
        if effects.is_none() || body.is_empty() || budget.effects == 0 {
            out.append(&mut body);
        } else {
            budget.effects -= 1;
            // The mirror image of a line lies below its baseline.
            (effects.of_letters(look_of.points())).around(
                body,
                size,
                Some(line.ascent),
                own,
                look.colors,
                out,
            );
        }
        out.append(&mut found);
    }
}

/// Draws lines along the paths of `warp` in a box of `size`. `None` when
/// the letters cannot be drawn by their outlines.
pub(super) fn draw_warped(
    lines: &[Set],
    faces: &[Face],
    warp: &warp::Warp,
    size: (f64, f64),
    plane: Affine,
    look: &Look<'_>,
) -> Option<Vec<Mark>> {
    let mut budget = Budget::default();
    let ways = warp.ways(size)?;
    // Each strip's outlines where the transform takes them.
    let mut drawn: Vec<(&Strip, Vec<Vec<Segment>>)> = Vec::new();
    let groups = lines.chunks(lines.len().div_ceil(ways.len()).max(1));
    match ways {
        warp::Ways::Between(pairs) => {
            let mut flat = Vec::new();
            for (n, group) in groups.enumerate() {
                for strip in group.iter().flat_map(|l| &l.strips) {
                    let mut paths = strip.ruled();
                    paths.insert(0, strip.outline(&faces[strip.face], look, &mut budget)?);
                    flat.push((n, strip, paths));
                }
            }
            // The widest ink fills its paths from end to end, and all of a
            // group's what is between the two from top to foot.
            let ink = |of: usize| {
                let paths = flat.iter().filter(|(n, ..)| *n == of);
                let marks = paths
                    .flat_map(|(_, _, paths)| paths)
                    .map(|path| Mark::Fill {
                        path: path.clone(),
                        paint: Paint::Solid(Rgba::BLACK),
                    });
                bounds(&marks.collect::<Vec<_>>())
            };
            let mut boxes: Vec<[f64; 4]> = (0..pairs.len())
                .map(|n| ink(n).unwrap_or_default())
                .collect();
            let widest = boxes.iter().map(|b| b[2] - b[0]).fold(0., f64::max);
            boxes.iter_mut().for_each(|b| b[2] = b[0] + widest);
            for (n, strip, paths) in flat {
                let bent = paths.iter().map(|p| pairs[n].bend(p, boxes[n]));
                drawn.push((strip, bent.collect()));
            }
        }
        warp::Ways::Along(tracks) => {
            // Each line takes a path of its own, so too many letters are
            // told before any is made, and a line without any has none.
            let letters = lines.iter().flat_map(|l| &l.strips);
            let letters: usize = letters.map(|s| s.text.chars().count()).sum();
            budget.letters = budget.letters.checked_sub(letters)?;
            let mut on = Vec::new();
            for (group, track) in groups.zip(&tracks) {
                let lines = group.iter().enumerate();
                for (n, line) in lines.filter(|(_, l)| !l.strips.is_empty()) {
                    // The lines before or after the one on the path are
                    // each on a path of their own.
                    on.push((line, track.line(n, group.len(), line.height)?));
                }
            }
            // Text longer than its path is made smaller to end where that
            // does.
            let room = |(line, track): &(&Set, warp::Track)| track.length() / line.width.max(1.);
            let share = on.iter().map(room).fold(1., f64::min);
            for (line, track) in &on {
                let tallest = line.strips.iter().map(|s| faces[s.face].reach);
                let sink = warp::SINK * tallest.fold(0., f64::max);
                let base = line.top + line.ascent;
                let start = (track.length() - line.width * share) * line.lean;
                let way = Way {
                    track,
                    share,
                    start: start - line.left * share,
                };
                for strip in &line.strips {
                    let face = &faces[strip.face];
                    let mut paths = Vec::new();
                    paths.push(way.letters(strip, face, base - strip.baseline - sink, look)?);
                    for (top, thick) in &strip.rules {
                        let up = (base - top - sink) * share;
                        let ends = [strip.from, strip.to].map(|x| x * share + way.start);
                        paths.push(track.band(ends.into(), (up, up - thick * share)));
                    }
                    drawn.push((strip, paths));
                }
            }
        }
    }
    let whole: Vec<Mark> = drawn
        .iter()
        .flat_map(|(_, paths)| paths)
        .map(|path| Mark::Fill {
            path: path.clone(),
            paint: Paint::Solid(Rgba::BLACK),
        })
        .collect();
    let Some([l, t, r, b]) = bounds(&whole) else {
        return Some(Vec::new());
    };
    if ![l, t, r, b].iter().all(|v| v.is_finite()) {
        return None;
    }
    let (own, size) = (Affine::translate(l, t).then(plane), (r - l, b - t));
    let mut out = Vec::new();
    let mut found = Vec::new();
    let mut drawn = drawn.into_iter().peekable();
    while let Some(first) = drawn.next() {
        let look_of = &faces[first.0.face];
        let effects = &look_of.style.effects;
        let mut together = vec![first];
        while let Some(next) = drawn.next_if(|(s, _)| look_of.casts_as(&faces[s.face])) {
            together.push(next);
        }
        let mut body = Vec::new();
        for (strip, paths) in together {
            let face = &faces[strip.face];
            let paths: Vec<_> = paths.iter().map(|p| plane.path(p)).collect();
            painted(&paths, face, size, own, look, &mut body);
            if !strip.text.trim().is_empty() {
                found.push(strip.written(face, unseen(face.color), plane, None));
            }
        }
        if effects.is_none() || body.is_empty() || budget.effects == 0 {
            out.append(&mut body);
        } else {
            budget.effects -= 1;
            let effects = effects.of_letters(look_of.points());
            effects.around(body, size, Some(size.1), own, look.colors, &mut out);
        }
    }
    out.append(&mut found);
    Some(out)
}

/// How a line lies along a track: so much smaller, and from where on.
struct Way<'a> {
    track: &'a warp::Track,
    share: f64,
    start: f64,
}

impl Way<'_> {
    /// The letters of a strip, each as it is, turned as the track runs at
    /// the letter's middle and `up` above it.
    fn letters(
        &self,
        strip: &Strip,
        face: &Face,
        up: f64,
        look: &Look<'_>,
    ) -> Option<Vec<Segment>> {
        let small = Affine::scale(self.share, self.share);
        let mut out = Vec::new();
        let mut at = strip.from * self.share + self.start;
        for c in strip.text.chars() {
            let letter = c.to_string();
            let wide = advance(&letter, &face.font, face.spacing, look) * self.share;
            let path = look.measure.outline(&letter, &face.font, 0.)?;
            let place = (self.track).stand(at + wide / 2., up * self.share, wide / 2.);
            out.extend(small.then(place).path(&path));
            at += wide;
        }
        Some(out)
    }
}

fn advance(text: &str, font: &Font, spacing: f64, look: &Look<'_>) -> f64 {
    f64::from(look.measure.width(text, font)) + spacing
}

/// How the letters of a run differ from plain ones.
pub(super) fn style(run: &super::text::RunLook) -> Style {
    let fill = match run.fill.as_deref() {
        // One colour is what plain letters have, and what a group is
        // painted with letters do not take.
        None | Some(Fill::Solid(_) | Fill::Group) => None,
        Some(_) => run.fill.clone(),
    };
    // A line that says nothing of its paint is none.
    let outline = run.outline.clone();
    Style {
        fill,
        outline: outline.filter(|l| !matches!(l.fill, None | Some(Fill::None))),
        effects: run.effects.clone(),
    }
}
