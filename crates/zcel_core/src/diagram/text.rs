//! The text of a diagram's shapes: how large it may be, and how it lies.

use std::collections::HashMap;

use super::definition::{Quantity as Q, Reach, Relation, Way};
use super::place::{Form, LaidParagraph, LaidText, LayoutError, MM, Placer};
use super::route::Route;
use super::walk::At;
use crate::shape::geometry::Geometry;
use crate::shape::text::{Bullet, Paragraph, Spacing, TextAlign, TextBody};

/// Text of a second level is this share of the first's.
const SECOND: f64 = 0.78;
/// Margins no constraint gives, as shares of the size of the text: at the
/// sides, and above and below.
const SIDE_MARGIN: f64 = 0.56;
const END_MARGIN: f64 = 0.28;
/// Points to the millimetre.
const POINTS: f64 = 72. / 25.4;
/// EMU to the point.
const POINT: f64 = 12_700.;
/// The widest margin a text may be given, in points: more than any shape
/// is wide.
const WIDEST_MARGIN: f64 = 100_000.;
/// What a letter costs to measure, next to a constraint to be put on a
/// shape.
const LETTER: usize = 6;

/// The text of a shape at the size that fits it.
pub(super) struct Fitted {
    size: f64,
    second: f64,
    margins: [f64; 4],
}

/// A line of text of a shape: whose, which of its paragraphs, how deep.
type Line = (usize, usize, usize);

/// How far a line with a bullet is set in for text of a size, in EMU.
fn indent(size: f64) -> i64 {
    57_150
        * match size {
            s if s < 16.5 => 2,
            s if s < 19.5 => 3,
            s if s < 26.5 => 4,
            _ => 5,
        }
}

impl Placer<'_> {
    fn is_text(&self, n: usize) -> bool {
        self.way(n) == Way::Text && !self.lines(n).is_empty()
    }

    fn lines(&self, n: usize) -> Vec<Line> {
        let own = self.walk.depth(self.at(n));
        let mut out = Vec::new();
        for &at in self.walk.made[n].shows.iter().flatten() {
            let level = match at {
                At::Node(_) => self.walk.depth(at).saturating_sub(own),
                _ => 0,
            };
            if let Some(point) = self.walk.point(at) {
                let paragraphs = self.walk.model.points[point].text.paragraphs.len();
                out.extend((0..paragraphs.max(1)).map(|p| (point, p, level)));
            }
        }
        out
    }

    /// The size of the deeper lines when that of the first is `size`.
    fn second(&self, n: usize, size: f64) -> f64 {
        match self.values[n].get(Q::SecondSize) {
            Some(_) => size,
            None => (size * SECOND).round().max(1.),
        }
    }

    fn margins(&self, n: usize, size: f64) -> [f64; 4] {
        let sides = [
            (Q::LeftMargin, SIDE_MARGIN),
            (Q::TopMargin, END_MARGIN),
            (Q::RightMargin, SIDE_MARGIN),
            (Q::BottomMargin, END_MARGIN),
        ];
        let own = &self.walk.made[n].constraints;
        sides.map(|(side, usual)| {
            let of_size = own.iter().rev().find_map(|c| {
                let from = c.from.as_ref().filter(|(what, _)| what.is_size_of_text())?;
                let applies = c.what == side && c.of.reach == Reach::Itself;
                applies.then(|| match from.0 {
                    Q::SecondSize => c.factor * self.second(n, size),
                    _ => c.factor * size,
                })
            });
            let margin = of_size.or_else(|| self.values[n].get(side));
            margin.unwrap_or(usual * size).clamp(0., WIDEST_MARGIN)
        })
    }

    /// The rectangle for text in a shape `w` by `h`, in the same unit.
    fn room(&self, n: usize, (w, h): (f64, f64)) -> [f64; 4] {
        let whole = [0., 0., w, h];
        let Some(shape) = self.shape(n) else {
            return whole;
        };
        let Some(geometry) = shape.geometry() else {
            return whole;
        };
        // A shape on its side, for text that is not, is as it is seen.
        let sideways = (45. ..135.).contains(&shape.turn.rem_euclid(180.));
        let (w, h) = if sideways { (h, w) } else { (w, h) };
        text_place(&geometry, (w, h))
    }

    /// The text as it is set at `size`, for its height.
    fn body(&self, n: usize, size: f64, lines: &[Line]) -> TextBody {
        let second = self.second(n, size);
        let own_sizes = self.custom(n).own_sizes;
        let model = self.walk.model;
        let bulleted = self.first_bullet(n);
        let paragraphs = lines.iter().map(|&(point, at, level)| {
            let source = model.points[point].text.paragraphs.get(at);
            let mut out = source.cloned().unwrap_or_else(Paragraph::default);
            let size = if level == 0 { size } else { second };
            if !own_sizes {
                out.end.size = size;
                out.runs.iter_mut().for_each(|r| r.look.size = size);
            }
            let has_bullet = level + 1 >= bulleted;
            out.left = if has_bullet {
                indent(size) * level.max(1) as i64
            } else {
                0
            };
            out.first = if has_bullet { -indent(size) } else { 0 };
            out.bullet = has_bullet.then(|| Bullet::Char("\u{2022}".to_owned()));
            out.align = TextAlign::Left;
            out.before = Spacing::Points(0.);
            (out.line, out.after) = {
                let (line, after) = self.spacing(n, level);
                (Spacing::Share(line), Spacing::Share(after))
            };
            out
        });
        TextBody {
            paragraphs: paragraphs.collect(),
            insets: self.margins(n, size).map(|m| (m * POINT) as i64),
            ..TextBody::default()
        }
    }

    fn spacing(&self, n: usize, level: usize) -> (f64, f64) {
        let of = |name: &str, usual: f64| self.number(n, name).unwrap_or(usual) / 100.;
        match level {
            0 => (of("lnSpPar", 90.), of("lnSpAfParP", 35.)),
            _ => (of("lnSpCh", 90.), of("lnSpAfChP", 15.)),
        }
    }

    /// The first level with bullets, 1 being that of the shape's own point.
    fn first_bullet(&self, n: usize) -> usize {
        self.number(n, "stBulletLvl")
            .map_or(2, |v| v.max(0.) as usize)
    }

    /// Whether the text of a shape fits it at `size` when that is `w` by
    /// `h` millimetres, no word broken.
    pub(super) fn fits(
        &mut self,
        n: usize,
        size: f64,
        (w, h): (f64, f64),
    ) -> Result<bool, LayoutError> {
        let lines = self.lines(n);
        if lines.is_empty() {
            return Ok(true);
        }
        // Before any of it is copied.
        let letters = lines.iter().map(|&(point, at, _)| {
            let paragraph = self.walk.model.points[point].text.paragraphs.get(at);
            let runs = paragraph.map_or(&[][..], |p| &p.runs);
            1 + runs.iter().map(|r| 1 + r.text.len()).sum::<usize>()
        });
        let letters: usize = letters.sum();
        self.spend(letters * LETTER)?;
        let [l, t, r, b] = self.room(n, (w, h));
        let (wide, high) = ((r - l) * POINTS, (b - t) * POINTS);
        let body = self.body(n, size, &lines);
        let (widest, needs) = body.room(wide, self.kind.measure, self.kind.theme);
        // To a hundredth of a point, which is less than any font is
        // measured to.
        Ok(widest <= wide + 0.01 && needs <= high + 0.01)
    }

    /// The size each text gets: the largest at which it fits, and at which
    /// those said to be alike do.
    pub(super) fn fit_all(&mut self) -> Result<Vec<Option<Fitted>>, LayoutError> {
        let count = self.walk.made.len();
        let mut sizes: Vec<Option<f64>> = Vec::with_capacity(count);
        for n in 0..count {
            let size = match self.is_text(n) {
                true => Some(self.largest(n)?),
                false => None,
            };
            sizes.push(size);
        }
        self.agree(&mut sizes)?;
        Ok((0..count)
            .map(|n| {
                let size = sizes[n]?;
                Some(Fitted {
                    size,
                    second: self.second(n, size),
                    margins: self.margins(n, size),
                })
            })
            .collect())
    }

    /// The largest size at which the text of a shape fits it.
    fn largest(&mut self, n: usize) -> Result<f64, LayoutError> {
        let least = self.least(n);
        let most = self.value_of_size(n).max(least);
        let [_, _, w, h] = self.rects[n];
        let (mut least, mut most) = (least.ceil(), most.floor());
        if self.fits(n, most, (w, h))? {
            return Ok(most);
        }
        while most - least > 1. {
            let middle = ((least + most) / 2.).floor();
            match self.fits(n, middle, (w, h))? {
                true => least = middle,
                false => most = middle,
            }
        }
        Ok(least)
    }

    fn value_of_size(&self, n: usize) -> f64 {
        let values = &self.values[n];
        let size = values
            .get(Q::FirstSize)
            .or_else(|| values.get(Q::SecondSize));
        size.unwrap_or(65.).clamp(1., 400.)
    }

    fn least(&self, n: usize) -> f64 {
        let own = self.walk.made[n].rules.iter();
        let sizes = own
            .filter(|r| r.what.is_size_of_text())
            .filter_map(|r| r.value);
        sizes.fold(5., f64::min).max(1.)
    }

    /// Gives shapes whose text is said to be of one size the least of
    /// theirs, and holds others to a share of another's.
    fn agree(&mut self, sizes: &mut [Option<f64>]) -> Result<(), LayoutError> {
        let count = self.walk.made.len();
        let mut group: Vec<usize> = (0..count).collect();
        fn head(group: &mut [usize], mut n: usize) -> usize {
            while group[n] != n {
                group[n] = group[group[n]];
                n = group[n];
            }
            n
        }
        let mut limits = Vec::new();
        for n in 0..count {
            for at in 0..self.walk.made[n].constraints.len() {
                let c = self.walk.made[n].constraints[at];
                if !c.what.is_size_of_text() || c.relation == Relation::None {
                    continue;
                }
                let about = self.targets(n, &c.of)?;
                let source = match &c.from {
                    Some((what, of)) => {
                        let found = self.targets(n, of)?;
                        let found = found.into_iter().find(|k| sizes[*k].is_some());
                        found.filter(|_| what.is_size_of_text())
                    }
                    None => None,
                };
                match c.relation {
                    Relation::Equal => {
                        let alike: Vec<usize> = about.into_iter().chain(source).collect();
                        for pair in alike.windows(2) {
                            let (a, b) = (head(&mut group, pair[0]), head(&mut group, pair[1]));
                            group[a.max(b)] = a.min(b);
                        }
                    }
                    Relation::AtMost => {
                        limits.extend(source.map(|source| (about, source, c.factor)));
                    }
                    _ => {}
                }
            }
        }
        let mut settle = |sizes: &mut [Option<f64>]| {
            let mut least: HashMap<usize, f64> = HashMap::new();
            for (n, size) in sizes.iter().enumerate() {
                if let Some(size) = size {
                    let least = least.entry(head(&mut group, n)).or_insert(*size);
                    *least = least.min(*size);
                }
            }
            for (n, size) in sizes.iter_mut().enumerate() {
                if size.is_some() {
                    *size = least.get(&head(&mut group, n)).copied();
                }
            }
        };
        settle(sizes);
        for (about, source, factor) in limits {
            let Some(most) = sizes[source].map(|s| (s * factor).round().max(1.)) else {
                continue;
            };
            for n in about {
                sizes[n] = sizes[n].map(|s| s.min(most));
            }
        }
        settle(sizes);
        Ok(())
    }

    /// The text of `n` as it lies in a shape at `place`, turned by `turn`.
    pub(super) fn text_of(
        &self,
        n: usize,
        place: [f64; 4],
        turn: f64,
        route: Option<&Route>,
        fitted: &Fitted,
    ) -> LaidText {
        let lines = self.lines(n);
        let param = |name: &str| self.param(n, name);
        let has_children = lines.iter().any(|(.., level)| *level > 0);
        let bulleted = self.first_bullet(n);
        let align = |level: usize| {
            let said = match has_children || level > 0 {
                true => param("shpTxLTRAlignCh").unwrap_or("l"),
                false => param("parTxLTRAlign").unwrap_or("ctr"),
            };
            match said {
                "l" => "l",
                "r" => "r",
                _ => "ctr",
            }
        };
        let paragraphs = lines.iter().map(|&(point, paragraph, level)| {
            let size = if level == 0 {
                fitted.size
            } else {
                fitted.second
            };
            let (line, after) = self.spacing(n, level);
            LaidParagraph {
                point,
                paragraph,
                level,
                align: align(level),
                bullet: level + 1 >= bulleted,
                indent: indent(size),
                size,
                line,
                after,
            }
        });
        let (anchor, centered) = match has_children {
            true => (
                param("txAnchorVertCh").unwrap_or("t"),
                param("txAnchorHorzCh"),
            ),
            false => (
                param("txAnchorVert").unwrap_or("mid"),
                param("txAnchorHorz"),
            ),
        };
        // Where text goes in the shape, before that is turned.
        let [x, y, w, h] = place;
        let own;
        let geometry = match route.map(|r| &r.form) {
            Some(Form::Shape(geometry)) => Some(geometry),
            Some(_) => None,
            None => {
                own = self.shape(n).and_then(|s| s.geometry());
                own.as_ref()
            }
        };
        let [l, t, r, b] = geometry.map_or([0., 0., w, h], |g| text_place(g, (w, h)));
        let extra = match param("autoTxRot").unwrap_or("upr") {
            "grav" if turn.rem_euclid(360.) > 90. && turn.rem_euclid(360.) < 270. => 180.,
            "upr" => -turn,
            _ => 0.,
        };
        // Its middle goes round with the shape; how it lies is its own.
        let (dx, dy) = (f64::midpoint(l, r) - w / 2., f64::midpoint(t, b) - h / 2.);
        let (sin, cos) = turn.to_radians().sin_cos();
        let middle = (
            x + w / 2. + dx * cos - dy * sin,
            y + h / 2. + dx * sin + dy * cos,
        );
        let quarter = (45. ..135.).contains(&extra.rem_euclid(180.));
        let (wide, high) = match quarter {
            true => (b - t, r - l),
            false => (r - l, b - t),
        };
        LaidText {
            paragraphs: paragraphs.collect(),
            place: [middle.0 - wide / 2., middle.1 - high / 2., wide, high],
            turn: extra,
            margins: fitted.margins,
            anchor: match anchor {
                "t" => "t",
                "b" => "b",
                _ => "ctr",
            },
            centered: centered == Some("ctr"),
        }
    }

    /// The shape a connector's own text lies in, in millimetres.
    pub(super) fn put_on_routes(&mut self, routes: &HashMap<usize, Route>) {
        for n in 0..self.walk.made.len() {
            let Some(route) = self.walk.made[n].parent.and_then(|p| routes.get(&p)) else {
                continue;
            };
            let is_arrow = self.shape(n).and_then(|s| s.form.as_deref()) == Some("conn");
            let [x, y, w, h] = route.place;
            self.rects[n] = match (&route.form, is_arrow) {
                (Form::Shape(geometry), true) => {
                    let [l, t, r, b] = text_place(geometry, (w * MM, h * MM)).map(|v| v / MM);
                    [x + l, y + t, r - l, b - t]
                }
                _ => {
                    // In the middle of a line.
                    let [_, _, wide, high] = self.rects[n];
                    let (wide, high) = (wide.min(w.max(1.)), high.min(w.max(1.)));
                    [x + (w - wide) / 2., y + (h - high) / 2., wide, high]
                }
            };
        }
    }
}

fn text_place(geometry: &Geometry, (w, h): (f64, f64)) -> [f64; 4] {
    // Worked out in EMU's own size, where a preset rounds nothing away.
    let [l, t, r, b] = geometry.outline(w, h).text;
    match r > l && b > t {
        true => [l, t, r, b],
        false => [0., 0., w, h],
    }
}
