//! The engine: gives every shape a layout makes its size and place.
//!
//! Lengths are in millimetres and sizes of text in points, as constraints
//! have them, until [`Layout`] is made in EMU. How far Excel shrinks what
//! does not fit, and by which steps text that does not fit makes a shape
//! grow, was measured on the drawings it saves; the standard leaves both
//! open.

use std::collections::HashMap;

use super::definition::{
    Constraint, Definition, Quantity as Q, Reach, Relation, ShapeRule, Target, Way, geometry,
};
use super::text::Fitted;
use super::walk::{At, Walk};
use super::{Custom, Model, PointKind, route};
use crate::print::Measure;
use crate::shape::ShapeTheme;
use crate::shape::geometry::Geometry;

/// EMU to the millimetre.
pub(super) const MM: f64 = 36_000.;
/// The most nodes a diagram may have to be laid out. Excel's own dialogs
/// are unusable long before.
pub const MOST_POINTS: usize = 1_000;
/// How many constraints may be put on how many shapes in one layout.
const MOST_WORK: usize = 60_000_000;
/// Steps a shape grows by, of its height, until its text fits.
const GROWTH: f64 = 1. / 16.;
const MOST_GROWTH: f64 = 64.;
/// The size text has when nothing says.
const USUAL_SIZE: f64 = 65.;
const LEAST_SIZE: f64 = 5.;

/// Why a diagram was not laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutError {
    /// It has no point of its own to begin with.
    Empty,
    /// More of it than any diagram has, or a definition that does not end.
    TooLarge,
}

/// What a diagram looks like: each shape and each frame the definition
/// made, those in a frame after it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub shapes: Vec<LaidShape>,
    /// The shapes that are drawn, back to front.
    pub drawn: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaidShape {
    pub name: String,
    /// The point of the data it is made for, by its place in
    /// [`Model::points`].
    pub point: Option<usize>,
    pub parent: Option<usize>,
    /// Its place among those in its parent.
    pub order: usize,
    /// The look it takes from the diagram's colours and style, and which
    /// of how many with that look it is; `None` for a frame.
    pub style: Option<String>,
    pub index: usize,
    pub count: usize,
    /// Left, top, width and height in EMU, before it is turned.
    pub place: [f64; 4],
    /// In degrees clockwise.
    pub turn: f64,
    pub flips: (bool, bool),
    pub form: Form,
    pub text: Option<LaidText>,
    /// The points whose text it shows.
    pub shows: Vec<usize>,
    pub custom: Custom,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// A frame, not drawn.
    None,
    Shape(Geometry),
    /// A line through points in EMU from the corner of its place, with
    /// heads at its start and its end.
    Line {
        points: Vec<(f64, f64)>,
        heads: (bool, bool),
        /// Whether it is an arc: the middle and the half of its width, and
        /// the angles it starts at and goes through, in degrees.
        arc: Option<[f64; 5]>,
    },
}

/// The text of a shape.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidText {
    pub paragraphs: Vec<LaidParagraph>,
    pub place: [f64; 4],
    /// In degrees clockwise, besides the shape's.
    pub turn: f64,
    /// Margins in points: left, top, right and bottom.
    pub margins: [f64; 4],
    /// `t`, `ctr` or `b`.
    pub anchor: &'static str,
    pub centered: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaidParagraph {
    /// The point whose text it is, and which of its paragraphs.
    pub point: usize,
    pub paragraph: usize,
    pub level: usize,
    /// `l`, `ctr` or `r`.
    pub align: &'static str,
    pub bullet: bool,
    /// How far a bulleted line is set in, in EMU.
    pub indent: i64,
    /// In points.
    pub size: f64,
    /// Shares of a line, of its own height and of what comes after it.
    pub line: f64,
    pub after: f64,
}

/// What sizes text.
#[derive(Clone, Copy)]
pub struct Type<'a> {
    pub measure: &'a dyn Measure,
    pub theme: &'a ShapeTheme,
}

/// Lays `model` out as `definition` says in a box of `size` EMU.
pub fn lay_out(
    model: &Model,
    definition: &Definition,
    size: (f64, f64),
    measure: &dyn Measure,
    theme: &ShapeTheme,
) -> Result<Layout, LayoutError> {
    let walk = Walk::run(model, definition)?;
    let count = walk.made.len();
    let sane = |v: f64| if v.is_finite() { v.clamp(1., 1e12) } else { 1. };
    let mut placer = Placer {
        size: (sane(size.0) / MM, sane(size.1) / MM),
        values: vec![Values::default(); count],
        pyramids: HashMap::new(),
        turned: HashMap::new(),
        unmade: HashMap::new(),
        rects: vec![[0.; 4]; count],
        growth: vec![1.; count],
        cap: f64::INFINITY,
        overflows: false,
        work: 0,
        kind: Type { measure, theme },
        walk,
    };
    placer.solve()?;
    placer.finish()
}

/// What a number was worked out from, which says whether it shrinks when
/// a row or a column has to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Basis {
    Itself,
    Width,
    Height,
    /// The size of a text: it stays unless the text is made smaller.
    Text,
}

/// The numbers constraints give a shape; not a number where none does.
#[derive(Clone)]
pub(super) struct Values {
    all: [(f64, Basis); Q::COUNT],
    /// Whether its height is that its text made it grow to.
    grown: bool,
    /// Those the shape gave itself, which what it is in may change and not
    /// the other way round; a bit each.
    own: u64,
}

const _: () = assert!(Q::COUNT <= 64);

impl Default for Values {
    fn default() -> Self {
        Self {
            all: [(f64::NAN, Basis::Itself); Q::COUNT],
            grown: false,
            own: 0,
        }
    }
}

impl Values {
    pub fn get(&self, what: Q) -> Option<f64> {
        let (value, _) = self.all[what as usize];
        (!value.is_nan()).then_some(value)
    }

    fn is_own(&self, what: Q) -> bool {
        self.own >> what as usize & 1 == 1
    }

    pub fn basis(&self, what: Q) -> Basis {
        self.all[what as usize].1
    }

    pub fn set(&mut self, what: Q, value: f64, basis: Basis) {
        self.all[what as usize] = (value, basis);
        self.grown &= what != Q::Height;
        self.own &= !(1 << what as usize);
    }

    /// Makes its lengths smaller: all, or those that go by one side and by
    /// none.
    fn scale(&mut self, by: f64, side: Option<Basis>) {
        for (n, (value, basis)) in self.all.iter_mut().enumerate() {
            let applies = side.is_none_or(|s| s == *basis || *basis == Basis::Itself);
            if applies && Q::ALL[n].is_length() {
                *value *= by;
            }
        }
    }
}

pub(super) struct Placer<'a> {
    pub walk: Walk<'a>,
    pub values: Vec<Values>,
    /// How the levels of pyramids and what stands beside them slope: the
    /// adjustments of the shapes and how they are turned.
    pyramids: HashMap<usize, (Vec<(u32, f64)>, f64)>,
    /// How far shapes are turned that look the way a cycle goes.
    turned: HashMap<usize, f64>,
    /// Left, top, width and height of each shape, in millimetres.
    pub rects: Vec<[f64; 4]>,
    /// Numbers of shapes a definition names and has not made, which others
    /// may still go by.
    unmade: HashMap<(usize, &'a str, usize), (f64, Basis)>,
    /// How much higher its text made each shape.
    pub growth: Vec<f64>,
    /// The most any text may be, where shapes take their size from it.
    cap: f64,
    /// Whether what stands in a line did not fit its frame.
    overflows: bool,
    size: (f64, f64),
    work: usize,
    pub kind: Type<'a>,
}

type Done = Result<(), LayoutError>;

/// A share of what there is room for, as Excel comes to it: by halving,
/// nine times after the first that fits.
fn share(most: f64) -> f64 {
    if most.is_nan() || most >= 1. {
        return 1.;
    }
    let most = most.max(1e-9);
    let step = most.log2().floor().exp2() / 512.;
    // What fits but for the last digit of a sum fits.
    (most * (1. + 1e-9) / step).floor() * step
}

/// Shapes placed together: how far they reach, and each rectangle, for
/// others to be put close to them.
#[derive(Default)]
struct Block {
    /// Shapes with all that is in them.
    shapes: Vec<usize>,
    solid: Vec<[f64; 4]>,
    /// The box of the node they are under.
    head: [f64; 4],
}

fn bounds(rects: &[[f64; 4]]) -> [f64; 4] {
    let mut out = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for [x, y, w, h] in rects {
        out[0] = out[0].min(*x);
        out[1] = out[1].min(*y);
        out[2] = out[2].max(x + w);
        out[3] = out[3].max(y + h);
    }
    match out[0] <= out[2] {
        true => out,
        false => [0.; 4],
    }
}

impl<'a> Placer<'a> {
    pub fn spend(&mut self, by: usize) -> Done {
        self.work += by;
        match self.work > MOST_WORK {
            true => Err(LayoutError::TooLarge),
            false => Ok(()),
        }
    }

    pub fn way(&self, n: usize) -> Way {
        self.walk.made[n]
            .algorithm
            .map_or(Way::Composite, |a| a.way)
    }

    pub fn param(&self, n: usize, name: &str) -> Option<&'a str> {
        self.walk.made[n].algorithm.and_then(|a| a.param(name))
    }

    pub fn number(&self, n: usize, name: &str) -> Option<f64> {
        self.walk.made[n].algorithm.and_then(|a| a.number(name))
    }

    pub fn shape(&self, n: usize) -> Option<&'a ShapeRule> {
        self.walk.made[n].shape
    }

    pub fn children(&self, n: usize) -> Vec<usize> {
        self.walk.made[n].children.clone()
    }

    /// The shapes a constraint of `n` is about.
    pub fn targets(&mut self, n: usize, of: &Target) -> Result<Vec<usize>, LayoutError> {
        let fits = |walk: &Walk<'_>, k: usize| {
            let made = &walk.made[k];
            (of.name.is_empty() || of.name == made.node.name) && walk.is_of(made.at, of.sort)
        };
        let mut out = Vec::new();
        let mut seen = 1;
        match of.reach {
            Reach::Itself => out.push(n),
            Reach::Children => {
                let children = &self.walk.made[n].children;
                seen += children.len();
                out.extend(children.iter().copied().filter(|k| fits(&self.walk, *k)));
            }
            Reach::Descendants => {
                // Those made for what is in a shape come right after it.
                let mut k = n + 1;
                let deep = |k: usize| self.walk.made.get(k).and_then(|m| m.parent);
                while deep(k).is_some_and(|parent| parent >= n) {
                    if fits(&self.walk, k) {
                        out.push(k);
                    }
                    k += 1;
                }
                seen += k - n;
            }
        }
        self.spend(seen)?;
        Ok(out)
    }

    /// A number of a shape, worked out from others when nothing gives it.
    /// `inside` is for the shape as those in it see it.
    fn value(&self, n: usize, what: Q, inside: bool) -> Option<f64> {
        let values = &self.values[n];
        let size = |what: Q| {
            let mut at = n;
            loop {
                if let Some(value) = self.values[at].get(what) {
                    return Some(value);
                }
                at = self.walk.made[at].parent?;
            }
        };
        if inside {
            match what {
                Q::Left | Q::Top => return Some(0.),
                Q::Right => return size(Q::Width),
                Q::Bottom => return size(Q::Height),
                Q::CenterX => return Some(size(Q::Width)? / 2.),
                Q::CenterY => return Some(size(Q::Height)? / 2.),
                _ => {}
            }
        }
        let side = |near: Q, far: Q, middle: Q, extent: Q| {
            let long = size(extent);
            values.get(near).or_else(|| {
                let from_far = values.get(far).zip(long).map(|(f, l)| f - l);
                from_far.or_else(|| values.get(middle).zip(long).map(|(m, l)| m - l / 2.))
            })
        };
        let across = || side(Q::Left, Q::Right, Q::CenterX, Q::Width).unwrap_or(0.);
        let down = || side(Q::Top, Q::Bottom, Q::CenterY, Q::Height).unwrap_or(0.);
        values.get(what).or_else(|| match what {
            Q::Width | Q::Height => size(what),
            Q::Left => Some(across()),
            Q::Top => Some(down()),
            Q::Right => Some(across() + size(Q::Width)?),
            Q::Bottom => Some(down() + size(Q::Height)?),
            Q::CenterX => Some(across() + size(Q::Width)? / 2.),
            Q::CenterY => Some(down() + size(Q::Height)? / 2.),
            Q::FirstSize => Some(USUAL_SIZE.min(self.cap)),
            _ => None,
        })
    }

    /// Gives shapes said to be alike, and not how, what the first that has
    /// a number has.
    fn level(&mut self, n: usize, constraint: &Constraint) -> Done {
        let what = constraint.what;
        if what.is_size_of_text() {
            return Ok(());
        }
        let mut all = self.targets(n, &constraint.of)?;
        all.retain(|k| self.shape(*k).is_some_and(|s| s.form.is_some()));
        let first = all.iter().find(|k| self.values[**k].get(what).is_some());
        if let Some(&first) = first {
            let value = self.values[first].get(what).unwrap_or(0.);
            let basis = self.values[first].basis(what);
            for k in all.into_iter().filter(|k| *k != first) {
                if self.values[k].get(what).is_none() {
                    self.values[k].set(what, value, basis);
                }
            }
        }
        Ok(())
    }

    /// Makes a shape narrower whose height is said to equal its width and
    /// was made less.
    fn keep_shape(&mut self, n: usize, k: usize) {
        let name = &self.walk.made[k].node.name;
        let share = self.walk.made[n].constraints.iter().find_map(|c| {
            let (what, from) = c.from.as_ref()?;
            let alike = c.what == Q::Height && *what == Q::Width && c.relation == Relation::Equal;
            let same = c.of == *from && c.of.reach == Reach::Children && c.of.name == *name;
            (alike && same && c.factor > 0.).then_some(c.factor)
        });
        if let Some((share, high)) = share.zip(self.values[k].get(Q::Height)) {
            let basis = self.values[k].basis(Q::Height);
            self.values[k].set(Q::Width, high / share, basis);
        }
    }

    /// What [`Self::value`] goes by.
    fn basis(&self, n: usize, what: Q, inside: bool) -> Basis {
        let mut at = Some(n);
        while let Some(k) = at.filter(|_| !inside) {
            if self.values[k].get(what).is_some() {
                return self.values[k].basis(what);
            }
            at = self.walk.made[k].parent;
        }
        match what {
            Q::Width | Q::Left | Q::Right | Q::CenterX => Basis::Width,
            Q::Height | Q::Top | Q::Bottom | Q::CenterY => Basis::Height,
            Q::FirstSize | Q::SecondSize => Basis::Text,
            _ => self.values[n].basis(what),
        }
    }

    /// Puts the constraints of `n` on the shapes they are about; `own` for
    /// those on itself alone.
    fn constrain(&mut self, n: usize, own: bool) -> Done {
        self.constrain_by(n, own, false)
    }

    fn constrain_by(&mut self, n: usize, own: bool, bounds: bool) -> Done {
        for at in 0..self.walk.made[n].constraints.len() {
            let constraint = self.walk.made[n].constraints[at];
            let is_bound = matches!(constraint.relation, Relation::AtLeast | Relation::AtMost);
            if bounds && !is_bound {
                continue;
            }
            if own && constraint.of.reach != Reach::Itself {
                continue;
            }
            let mut basis = Basis::Itself;
            let value = match &constraint.from {
                Some((what, of)) => {
                    let sources = self.targets(n, of)?;
                    let inside = of.reach == Reach::Itself && !own;
                    let found = sources
                        .iter()
                        .find_map(|s| Some((*s, self.value(*s, *what, inside)?)));
                    let (value, by) = match found {
                        Some((source, value)) => (value, self.basis(source, *what, inside)),
                        None => match self.unmade.get(&(n, of.name.as_str(), *what as usize)) {
                            Some(found) => *found,
                            None => continue,
                        },
                    };
                    basis = by;
                    value * constraint.factor
                }
                None => {
                    // Nothing is what is written when nothing is said.
                    let says = matches!(
                        constraint.what,
                        Q::Left | Q::Top | Q::BeginPad | Q::EndPad | Q::AlignOff
                    ) || constraint.what.is_margin();
                    if constraint.value == 0. && constraint.relation == Relation::Equal {
                        self.level(n, constraint)?;
                        continue;
                    }
                    if constraint.value == 0. && !says {
                        // A size of none is one until another is given.
                        if matches!(constraint.what, Q::Width | Q::Height) {
                            for k in self.targets(n, &constraint.of)? {
                                if self.values[k].get(constraint.what).is_none() {
                                    self.values[k].set(constraint.what, 0., Basis::Itself);
                                }
                            }
                        }
                        continue;
                    }
                    constraint.value
                }
            };
            if !value.is_finite() {
                continue;
            }
            let value = value.clamp(-1e9, 1e9);
            let value = match constraint.what.is_size_of_text() {
                true => value.min(self.cap),
                false => value,
            };
            let about = self.targets(n, &constraint.of)?;
            if about.is_empty() && !constraint.of.name.is_empty() {
                let key = (n, constraint.of.name.as_str(), constraint.what as usize);
                self.unmade.insert(key, (value, basis));
            }
            for k in about {
                if bounds && self.way(k) == Way::Space {
                    continue;
                }
                let now = self.values[k].get(constraint.what);
                let (new, basis) = match (constraint.relation, now) {
                    // How large a text may be next to another is seen to
                    // when both are known.
                    (Relation::AtMost | Relation::AtLeast, _)
                        if constraint.what.is_size_of_text() =>
                    {
                        continue;
                    }
                    (Relation::AtMost, Some(now)) if now <= value => continue,
                    (Relation::AtLeast, Some(now)) if now >= value => continue,
                    (Relation::None, Some(_))
                        if own
                            && constraint.what.is_length()
                            && !self.values[k].is_own(constraint.what) =>
                    {
                        continue;
                    }
                    _ => (value, basis),
                };
                self.values[k].set(constraint.what, new, basis);
                if own {
                    self.values[k].own |= 1 << constraint.what as usize;
                }
                if constraint.relation == Relation::AtMost && constraint.what == Q::Height {
                    self.keep_shape(n, k);
                }
            }
        }
        Ok(())
    }

    fn solve(&mut self) -> Done {
        if self.sized_by_text() {
            // The largest text with which all of it fits.
            let (mut least, mut most) = (LEAST_SIZE, USUAL_SIZE);
            self.cap = most;
            if !self.fits_at_cap()? {
                while most - least > 1. {
                    self.cap = ((least + most) / 2.).floor();
                    match self.fits_at_cap()? {
                        true => least = self.cap,
                        false => most = self.cap,
                    }
                }
                self.cap = least;
                self.fits_at_cap()?;
            }
            return Ok(());
        }
        self.whole()?;
        if self.grow()? {
            self.whole()?;
        }
        Ok(())
    }

    /// Whether some length comes from the size of text.
    fn sized_by_text(&self) -> bool {
        self.walk.made.iter().any(|m| {
            m.constraints.iter().any(|c| {
                let from = c
                    .from
                    .as_ref()
                    .is_some_and(|(what, _)| what.is_size_of_text());
                from && c.what.is_length()
            })
        })
    }

    fn fits_at_cap(&mut self) -> Result<bool, LayoutError> {
        self.growth.fill(1.);
        self.whole()?;
        let growing = self.grow_to_cap()?;
        self.whole()?;
        for n in growing {
            let [_, _, w, h] = self.rects[n];
            if self.overflows || !self.fits(n, self.cap, (w, h))? {
                return Ok(false);
            }
        }
        Ok(!self.overflows)
    }

    /// Places everything afresh.
    fn whole(&mut self) -> Done {
        self.values.fill(Values::default());
        self.overflows = false;
        self.place(0, [0., 0., self.size.0, self.size.1])
    }

    /// Makes the shapes higher whose text does not fit at the size it has
    /// and that a rule lets grow without end.
    fn grow_to_cap(&mut self) -> Result<Vec<usize>, LayoutError> {
        let mut growing = Vec::new();
        for n in 0..self.walk.made.len() {
            let grows = self.walk.made[n].rules.iter().any(|r| {
                r.what == Q::Height && r.value == Some(f64::INFINITY) && r.of.reach == Reach::Itself
            });
            if grows && self.way(n) == Way::Text {
                self.growth[n] = self.growth_for(n, self.cap)?;
                growing.push(n);
            }
        }
        self.share_growth()?;
        Ok(growing)
    }

    fn growth_for(&mut self, n: usize, size: f64) -> Result<f64, LayoutError> {
        let [_, _, w, h] = self.rects[n];
        let (mut least, mut most) = (0., MOST_GROWTH / GROWTH);
        if self.fits(n, size, (w, h))? {
            return Ok(1.);
        }
        while most - least > 1. {
            let middle: f64 = ((least + most) / 2f64).floor();
            match self.fits(n, size, (w, h * (1. + middle * GROWTH)))? {
                true => most = middle,
                false => least = middle,
            }
        }
        Ok(1. + most * GROWTH)
    }

    /// Shapes said to be of one height grow alike.
    fn share_growth(&mut self) -> Done {
        for n in 0..self.walk.made.len() {
            for at in 0..self.walk.made[n].constraints.len() {
                let constraint = self.walk.made[n].constraints[at];
                if constraint.what == Q::Height && constraint.relation == Relation::Equal {
                    let all = self.targets(n, &constraint.of)?;
                    let most = all.iter().map(|k| self.growth[*k]).fold(1., f64::max);
                    all.into_iter().for_each(|k| self.growth[k] = most);
                }
            }
        }
        Ok(())
    }

    /// Makes shapes higher that rules let grow before, or once, their text
    /// is as small as those let it be. Whether any did.
    fn grow(&mut self) -> Result<bool, LayoutError> {
        for n in 0..self.walk.made.len() {
            if self.way(n) != Way::Text {
                continue;
            }
            // The size text may go down to first, how high the shape may
            // then be, and whether it may go on growing after.
            let mut first = None;
            let mut factor = None;
            let mut endless = false;
            for rule in &self.walk.made[n].rules {
                match (rule.what, rule.of.reach) {
                    (Q::FirstSize, Reach::Itself) if first.is_none() => first = rule.value,
                    (Q::Height, Reach::Itself) => {
                        endless |= rule.value == Some(f64::INFINITY);
                        factor = factor.or(rule.factor);
                    }
                    _ => {}
                }
            }
            if !endless && factor.is_none() {
                continue;
            }
            let first = first.unwrap_or(LEAST_SIZE).clamp(1., USUAL_SIZE);
            let [_, _, w, h] = self.rects[n];
            if self.fits(n, first, (w, h))? {
                continue;
            }
            let share = self.walk.made[n].constraints.iter().find_map(|c| {
                let own = c.what == Q::Height && c.of.reach == Reach::Itself;
                (own && c.from.is_some()).then_some(c.factor)
            });
            if let Some((to, from)) = factor
                .zip(share)
                .filter(|(to, from)| to > from && *from > 0.)
            {
                let mut step = 1;
                while step <= 32 {
                    let growth = 1. + (to - from) / from * f64::from(step) / 32.;
                    if self.fits(n, first, (w, h * growth))? {
                        self.growth[n] = growth;
                        break;
                    }
                    step += 1;
                }
                if step <= 32 {
                    continue;
                }
            }
            if endless {
                // As large as its words allow, and as high as that takes.
                let mut size = first;
                loop {
                    let growth = self.growth_for(n, size)?;
                    if growth < MOST_GROWTH {
                        self.growth[n] = growth;
                        break;
                    }
                    if size <= LEAST_SIZE {
                        break;
                    }
                    size -= 1.;
                }
            }
        }
        self.share_growth()?;
        Ok(self.growth.iter().any(|g| *g != 1.))
    }

    /// Gives what is in `n`, `wide` by `high`, its numbers.
    fn prepare(&mut self, n: usize, (wide, high): (f64, f64), children: &[usize]) -> Done {
        self.sized(n, wide, high);
        self.constrain(n, false)?;
        if children.is_empty() {
            return Ok(());
        }
        // What refers to a number given further on has it now.
        self.constrain(n, false)?;
        self.sized(n, wide, high);
        for &k in children {
            self.constrain(k, true)?;
            if self.growth[k] != 1. && !self.values[k].grown {
                let grown = self.value(k, Q::Height, false).unwrap_or(high) * self.growth[k];
                let basis = self.values[k].basis(Q::Height);
                self.values[k].set(Q::Height, grown, basis);
                self.hold(k)?;
                self.values[k].grown = true;
            }
        }
        Ok(())
    }

    /// Gives the frames among `children`, which stand in a row, a column
    /// or rows, the sizes of what is in them.
    fn measure(&mut self, n: usize, children: &[usize], along: Option<Q>) -> Done {
        let mut any = false;
        for &k in children {
            any |= self.measure_frame(k, along)?;
        }
        if any {
            self.constrain_by(n, false, true)?;
        }
        Ok(())
    }

    fn measure_frame(&mut self, k: usize, main: Option<Q>) -> Result<bool, LayoutError> {
        let way = self.way(k);
        let is_frame = self.shape(k).is_none_or(|s| s.form.is_none());
        let held = self.children(k);
        let applies = matches!(way, Way::Line | Way::Composite) && is_frame && !held.is_empty();
        if !applies || self.number(k, "ar").is_some() {
            return Ok(false);
        }
        self.spend(held.len() + 1)?;
        let own = [Q::Width, Q::Height].map(|what| self.values[k].get(what));
        let bases = [Q::Width, Q::Height].map(|what| self.basis(k, what, false));
        let size = self.extent(k);
        self.prepare(k, size, &held)?;
        let is_down = matches!(self.param(k, "linDir"), Some("fromT" | "fromB"));
        let (content, by_text) = if way == Way::Line {
            self.measure(k, &held, Some(if is_down { Q::Height } else { Q::Width }))?;
            let size = |c: &usize| {
                let (mut w, mut h) = self.extent(*c);
                // What is between shapes makes the row no higher.
                if matches!(self.way(*c), Way::Space | Way::Connector) {
                    let said = |what: Q| self.values[*c].get(what).is_some();
                    if is_down && !said(Q::Width) {
                        w = 0.;
                    }
                    if !is_down && !said(Q::Height) {
                        h = 0.;
                    }
                }
                (w, h)
            };
            let sizes: Vec<(f64, f64)> = held.iter().map(size).collect();
            let [l, t, r, b] = bounds(&in_a_row(&sizes, is_down));
            ([r - l, b - t], self.any_by_text(&held))
        } else {
            let [l, t, r, b] = bounds(&self.composed(&held));
            ([r - l, b - t], self.any_by_text(&held))
        };
        let grows = |what: Q| {
            let mut rules = self.walk.made[k].rules.iter();
            rules.any(|r| r.what == what && r.value == Some(f64::INFINITY))
        };
        for (side, what) in [Q::Width, Q::Height].into_iter().enumerate() {
            let along = (side == 1) == is_down;
            let new = match own[side] {
                None => content[side],
                Some(own) if way == Way::Composite => match main.is_none_or(|a| a == what) {
                    true => content[side],
                    false => own,
                },
                Some(own) if !along || grows(what) => own.max(content[side]),
                Some(own) => own,
            };
            let basis = match by_text && side == 1 {
                true => Basis::Text,
                false => bases[side],
            };
            self.values[k].set(what, new, basis);
        }
        Ok(true)
    }

    fn any_by_text(&self, children: &[usize]) -> bool {
        let by_text = |k: &usize| self.values[*k].basis(Q::Height) == Basis::Text;
        children.iter().any(by_text)
    }

    /// Puts `n` where `rect` is and all that is in it in their places.
    fn place(&mut self, n: usize, rect: [f64; 4]) -> Done {
        let [x, y, w, h] = rect;
        self.rects[n] = rect;
        self.sized(n, w, h);
        let children = self.children(n);
        if children.is_empty() && self.walk.made[n].constraints.is_empty() {
            return Ok(());
        }
        let ratio = self.number(n, "ar").filter(|r| *r > 0.);
        let (mut left, mut top, mut wide, mut high) = (x, y, w, h);
        if let Some(ratio) = ratio.filter(|_| self.way(n) == Way::Composite) {
            wide = w.min(h * ratio);
            high = wide / ratio;
            left += (w - wide) / 2.;
            top += (h - high) / 2.;
        }
        self.prepare(n, (wide, high), &children)?;
        if children.is_empty() {
            return Ok(());
        }
        let frame = [left, top, wide, high];
        match self.way(n) {
            Way::Line => self.line(n, frame, &children),
            Way::Snake => self.snake(n, frame, &children),
            Way::Cycle => self.cycle(n, frame, &children),
            Way::HierarchyRoot | Way::HierarchyChildren => self.hierarchy(n, frame),
            Way::Pyramid => self.pyramid(n, frame, &children),
            _ => self.composite(n, frame, &children),
        }
    }

    fn sized(&mut self, n: usize, w: f64, h: f64) {
        self.values[n].set(Q::Width, w, Basis::Width);
        self.values[n].set(Q::Height, h, Basis::Height);
    }

    /// Keeps a shape no higher than it says it may be.
    fn hold(&mut self, k: usize) -> Done {
        for at in 0..self.walk.made[k].constraints.len() {
            let c = self.walk.made[k].constraints[at];
            if c.relation != Relation::AtMost || c.what != Q::Height || c.of.reach != Reach::Itself
            {
                continue;
            }
            let Some((what, of)) = c.from.as_ref().filter(|f| f.1.reach == Reach::Itself) else {
                continue;
            };
            debug_assert!(of.reach == Reach::Itself);
            let most = self.value(k, *what, false).map(|v| v * c.factor);
            if let Some(most) = most.filter(|m| self.value(k, Q::Height, false) > Some(*m)) {
                let basis = self.basis(k, *what, false);
                self.values[k].set(Q::Height, most, basis);
            }
        }
        Ok(())
    }

    pub fn extent(&self, k: usize) -> (f64, f64) {
        let of = |what| self.value(k, what, false).unwrap_or(0.);
        let made = &self.walk.made[k];
        let is_frame = matches!(self.way(k), Way::Line | Way::Snake | Way::Composite);
        let has_form = made.shape.is_some_and(|s| s.form.is_some());
        let of = |what| match self.values[k].get(what) {
            None if is_frame && !has_form && made.children.is_empty() => 0.,
            _ => of(what),
        };
        let custom = self.custom(k);
        (
            of(Q::Width) * custom.scale.0,
            of(Q::Height) * custom.scale.1,
        )
    }

    pub fn custom(&self, n: usize) -> Custom {
        let made = &self.walk.made[n];
        if self.walk.model.customs.is_empty() {
            return Custom::default();
        }
        let key = (made.node.name.clone(), self.walk.id_of(made.at).to_owned());
        self.walk
            .model
            .customs
            .get(&key)
            .cloned()
            .unwrap_or_default()
    }

    /// Makes `n` and all in it smaller by `by`.
    fn scale(&mut self, n: usize, by: f64, side: Option<Basis>) -> Done {
        if by == 1. {
            return Ok(());
        }
        let mut k = n;
        loop {
            self.values[k].scale(by, side);
            k += 1;
            let inside = self.walk.made.get(k).and_then(|m| m.parent);
            if inside.is_none_or(|parent| parent < n) {
                break;
            }
        }
        self.spend(k - n)
    }

    /// Where the numbers of shapes have them in their frame.
    fn composed(&self, children: &[usize]) -> Vec<[f64; 4]> {
        let mut places = Vec::with_capacity(children.len());
        for &k in children {
            let of = |what| self.values[k].get(what);
            let off = |what| self.values[k].get(what).unwrap_or(0.);
            let (mut wide, mut high) = self.extent(k);
            // Between two sides that are said, when no size is.
            if let (None, Some(l), Some(r)) = (of(Q::Width), of(Q::Left), of(Q::Right)) {
                wide = r - l;
            }
            if let (None, Some(t), Some(b)) = (of(Q::Height), of(Q::Top), of(Q::Bottom)) {
                high = b - t;
            }
            let held = |from: Q, to: Q, long: Q| {
                let (from, to) = (of(from)?, of(to)?);
                of(long).is_none().then_some((from, to))
            };
            let across = held(Q::Left, Q::Right, Q::Width);
            let down = held(Q::Top, Q::Bottom, Q::Height);
            if across.is_some() {
                wide += off(Q::RightOff) - off(Q::LeftOff);
            }
            if down.is_some() {
                high += off(Q::BottomOff) - off(Q::TopOff);
            }
            wide = (wide + off(Q::WidthOff)).max(0.);
            high = (high + off(Q::HeightOff)).max(0.);
            let side = |near: Q, far: Q, middle: Q, long: f64| {
                let from_near = of(near).filter(|v| *v != 0.);
                let from_far = || of(far).map(|f| f - long);
                let from_middle = || of(middle).map(|m| m - long / 2.);
                from_near
                    .or_else(from_middle)
                    .or_else(from_far)
                    .unwrap_or(0.)
            };
            let left = match across {
                Some((from, _)) => from,
                None => side(Q::Left, Q::Right, Q::CenterX, wide) + off(Q::RightOff),
            };
            let top = match down {
                Some((from, _)) => from,
                None => side(Q::Top, Q::Bottom, Q::CenterY, high) + off(Q::BottomOff),
            };
            let left = left + off(Q::LeftOff) + off(Q::CenterXOff);
            let top = top + off(Q::TopOff) + off(Q::CenterYOff);
            places.push([left, top, wide, high]);
        }
        places
    }

    fn composite(&mut self, n: usize, [x, y, w, h]: [f64; 4], children: &[usize]) -> Done {
        let places = self.composed(children);
        let [l, t, r, b] = bounds(&places);
        self.overflows |= b - t > h * (1. + 1e-6) && self.any_by_text(children);
        // What does not fill its frame stands in the middle of it.
        let across = match self.param(n, "horzAlign") {
            Some("none") => 0.,
            Some("l") => -l,
            Some("r") => w - r,
            _ => (w - (r - l)) / 2. - l,
        };
        let down = match self.param(n, "vertAlign") {
            Some("none") => 0.,
            Some("t") => -t,
            Some("b") => h - b,
            _ => (h - (b - t)) / 2. - t,
        };
        for (&k, [l, t, wide, high]) in children.iter().zip(places) {
            self.place(k, [x + across + l, y + down + t, wide, high])?;
        }
        Ok(())
    }

    fn line(&mut self, n: usize, [x, y, w, h]: [f64; 4], children: &[usize]) -> Done {
        let way = self.param(n, "linDir").unwrap_or("fromL");
        let is_down = matches!(way, "fromT" | "fromB");
        // Along the line and across it.
        let turned = |(a, b): (f64, f64)| if is_down { (b, a) } else { (a, b) };
        let (room, side) = turned((w, h));
        let (along, across, main) = match is_down {
            true => (Q::Height, Q::Width, Basis::Height),
            false => (Q::Width, Q::Height, Basis::Width),
        };
        self.measure(n, children, Some(along))?;
        let all = self.param(n, "fallback") == Some("2D");
        let span = |placer: &Self, count: &dyn Fn(usize) -> f64| {
            let sizes = children
                .iter()
                .map(|k| (count(*k) * placer.extent_by(*k, along), 0.));
            let [l, _, r, _] = bounds(&in_a_row(&sizes.collect::<Vec<_>>(), false));
            r - l
        };
        // What the size of a text gives does not shrink with the rest.
        let fixed: Vec<usize> = children
            .iter()
            .copied()
            .filter(|k| !all && self.values[*k].basis(along) == Basis::Text)
            .collect();
        let is_fixed = |k: usize| fixed.contains(&k);
        let stays = span(self, &|k| f64::from(is_fixed(k)));
        let long = span(self, &|k| f64::from(!is_fixed(k)));
        let mut wide = 0f64;
        for &k in children {
            let is_gap = matches!(self.way(k), Way::Connector | Way::Space);
            let shrinks =
                all || matches!(self.values[k].basis(across), b if b == main || b == Basis::Itself);
            if !is_gap && shrinks {
                wide = wide.max(self.extent_by(k, across));
            }
        }
        let fit = |has: f64, takes: f64| if takes > 0. { has.max(0.) / takes } else { 1. };
        let most = fit(room - stays, long).min(fit(side, wide));
        self.overflows |= stays > room * (1. + 1e-6);
        let is_gap = |k: usize| matches!(self.way(k), Way::Connector | Way::Space);
        let other = if is_down { Basis::Width } else { Basis::Height };
        let wide = children
            .iter()
            .filter(|k| !all && !is_gap(**k) && self.values[**k].basis(across) == other);
        let wide = wide.map(|k| self.extent_by(*k, across)).fold(0., f64::max);
        let narrower = share(fit(side, wide));
        if narrower < 1. - 1e-6 {
            for &k in children {
                self.scale(k, narrower, Some(other))?;
            }
        }
        // What rounding makes too long is not.
        let by = share(if most > 1. - 1e-6 { 1. } else { most });
        for &k in children {
            // Its length shrinks whatever that goes by.
            let long = self.values[k].get(along).filter(|_| !is_fixed(k));
            let basis = self.values[k].basis(along);
            self.scale(k, by, (!all).then_some(main))?;
            if let Some(long) = long.filter(|_| !all) {
                self.values[k].set(along, long * by, basis);
            }
        }
        let sizes: Vec<(f64, f64)> = children.iter().map(|k| turned(self.extent(*k))).collect();
        let backwards = matches!(way, "fromR" | "fromB");
        let mut places = in_a_row(&sizes, false);
        let [l, _, r, _] = bounds(&places);
        if backwards {
            for place in &mut places {
                place[0] = l + r - place[0] - place[2];
            }
        }
        let align = |key: &str| self.param(n, key);
        let (first, cross, node) = match is_down {
            true => ("vertAlign", "horzAlign", "nodeHorzAlign"),
            false => ("horzAlign", "vertAlign", "nodeVertAlign"),
        };
        let aligned = |how: Option<&str>, slack: f64| match how {
            Some("l" | "t") => 0.,
            Some("r" | "b") => slack,
            _ => slack / 2.,
        };
        let is_gap = |k: usize| matches!(self.way(k), Way::Connector | Way::Space);
        let widest = children.iter().zip(&sizes).filter(|(k, _)| !is_gap(**k));
        let widest = widest.map(|(_, s)| s.1).fold(0., f64::max);
        let start = aligned(align(first), room - (r - l)) - l;
        let across = aligned(align(cross), side - widest);
        for (&k, (place, (_, wide))) in children.iter().zip(places.iter().zip(&sizes)) {
            let off = across + aligned(self.param(n, node), widest - wide);
            let (at, long) = (start + place[0], place[2]);
            let rect = match is_down {
                true => [x + off, y + at, *wide, long],
                false => [x + at, y + off, long, *wide],
            };
            self.place(k, rect)?;
        }
        Ok(())
    }

    fn extent_by(&self, k: usize, what: Q) -> f64 {
        let (w, h) = self.extent(k);
        if what == Q::Width { w } else { h }
    }

    fn snake(&mut self, n: usize, [x, y, w, h]: [f64; 4], children: &[usize]) -> Done {
        self.measure(n, children, None)?;
        let is_down = self.param(n, "flowDir") == Some("col");
        let turned = |(a, b): (f64, f64)| if is_down { (b, a) } else { (a, b) };
        let (room, side) = turned((w, h));
        // Each shape with what stands between it and the next.
        let mut units: Vec<(usize, (f64, f64), f64)> = Vec::new();
        let mut gaps = Vec::new();
        for &k in children {
            let size = turned(self.extent(k));
            if matches!(self.way(k), Way::Space | Way::Connector) && self.children(k).is_empty()
                || self.way(k) == Way::Connector
            {
                gaps.push(k);
                if let Some(last) = units.last_mut() {
                    last.2 += size.0;
                }
            } else {
                units.push((k, size, 0.));
            }
        }
        let between = self.value(n, Q::Space, false).unwrap_or(0.);
        let fixed = (self.param(n, "bkpt") == Some("fixed"))
            .then(|| self.number(n, "bkPtFixedVal"))
            .flatten()
            .map(|v| v.max(1.) as usize);
        // How many stand in each row at a share of their size, and how
        // much room all take.
        let rows = |by: f64| -> (Vec<usize>, f64, f64) {
            let (mut rows, mut row) = (Vec::new(), 0);
            let (mut at, mut long, mut gap) = (0f64, 0f64, 0f64);
            for (_, (wide, _), after) in &units {
                let next = at + if row > 0 { gap } else { 0. } + wide * by;
                let full = match fixed {
                    Some(most) => row >= most,
                    None => row > 0 && next > room * (1. + 1e-9),
                };
                if full {
                    rows.push(row);
                    (row, at) = (1, wide * by);
                } else {
                    (row, at) = (row + 1, next);
                }
                long = long.max(at);
                gap = after * by;
            }
            rows.push(row);
            let (mut high, mut from) = (0., 0);
            for (i, count) in rows.iter().enumerate() {
                let tallest = units[from..from + count].iter().map(|u| u.1.1);
                high += tallest.fold(0., f64::max) * by + if i > 0 { between * by } else { 0. };
                from += count;
            }
            (rows, long, high)
        };
        if units.is_empty() {
            return Ok(());
        }
        let fits = |by: f64| {
            let (_, long, high) = rows(by);
            long <= room * (1. + 1e-9) && high <= side * (1. + 1e-9)
        };
        let mut by = 1.;
        while by > 1e-6 && !fits(by) {
            by /= 2.;
        }
        if by < 1. {
            let step = by / 512.;
            let (mut least, mut most) = (0, 512);
            while most - least > 1 {
                let middle = (least + most) / 2;
                match fits(by + step * f64::from(middle)) {
                    true => least = middle,
                    false => most = middle,
                }
            }
            by += step * f64::from(least);
        }
        self.spend(units.len() * 24)?;
        let (rows, long, high) = rows(by);
        let grows = self.param(n, "grDir").unwrap_or("tL");
        let (mut from_right, mut from_bottom) = (grows.ends_with('R'), grows.starts_with('b'));
        if is_down {
            (from_right, from_bottom) = (from_bottom, from_right);
        }
        let turns = self.param(n, "contDir") == Some("revDir");
        let centred = self.param(n, "off") == Some("ctr");
        let (left, top) = ((room - long) / 2., (side - high) / 2.);
        let mut from = 0;
        let mut down = 0.;
        for (r, count) in rows.iter().enumerate() {
            let row = &units[from..from + count];
            from += count;
            let last = row.last().map_or(0., |u| u.2);
            let wide = row.iter().map(|u| u.1.0 + u.2).sum::<f64>() - last;
            let tall = row.iter().map(|u| u.1.1).fold(0., f64::max) * by;
            let mirrored = from_right != (turns && r % 2 == 1);
            let mut at = if centred { (long - wide * by) / 2. } else { 0. };
            for (k, (wide, high), after) in row {
                let (wide, high, after) = (wide * by, high * by, after * by);
                let across = match mirrored {
                    true => long - at - wide,
                    false => at,
                };
                let off = down + (tall - high) / 2.;
                let off = match from_bottom {
                    true => side - 2. * top - off - high,
                    false => off,
                };
                self.scale(*k, by, None)?;
                let (a, b) = (left + across, top + off);
                let rect = match is_down {
                    true => [x + b, y + a, high, wide],
                    false => [x + a, y + b, wide, high],
                };
                self.place(*k, rect)?;
                at += wide + after;
            }
            down += tall + between * by;
        }
        for k in gaps {
            self.scale(k, by, None)?;
            let (wide, high) = self.extent(k);
            self.place(k, [x, y, wide, high])?;
        }
        Ok(())
    }

    fn cycle(&mut self, n: usize, [x, y, w, h]: [f64; 4], children: &[usize]) -> Done {
        let (gaps, mut around): (Vec<usize>, Vec<usize>) = children
            .iter()
            .partition(|k| self.way(**k) == Way::Connector);
        let middle = match self.param(n, "ctrShpMap") {
            Some("fNode") if !around.is_empty() => Some(around.remove(0)),
            _ => None,
        };
        let count = around.len();
        let start = self.number(n, "stAng").unwrap_or(0.);
        let span = self.number(n, "spanAng").unwrap_or(360.);
        let whole = span.abs() >= 360.;
        let parts = if whole { count } else { count.max(2) - 1 };
        let step = span / parts.max(1) as f64;
        // Which way each is from the middle, up being none.
        let ways: Vec<(f64, f64)> = (0..count)
            .map(|i| {
                let angle = (start + step * i as f64).to_radians();
                (angle.sin(), -angle.cos())
            })
            .collect();
        let sizes: Vec<(f64, f64)> = around.iter().map(|k| self.extent(*k)).collect();
        let round: Vec<bool> = around.iter().map(|k| self.is_round(*k)).collect();
        // How far from its middle to its edge a shape is some way.
        let reach = |(w, h): (f64, f64), round: bool, (dx, dy): (f64, f64)| {
            let long = dx.hypot(dy).max(1e-9);
            let (dx, dy) = (dx.abs() / long, dy.abs() / long);
            match round {
                true => (w * h / 4.) / ((h / 2. * dx).hypot(w / 2. * dy)).max(1e-9),
                false => (w / 2. / dx.max(1e-9)).min(h / 2. / dy.max(1e-9)),
            }
        };
        let apart = self.value(n, Q::SiblingSpace, false).unwrap_or(0.);
        let mut radius = self
            .value(n, Q::Diameter, false)
            .map_or(0., |d| d.abs() / 2.);
        if count > 1 {
            let last = if whole { count } else { count - 1 };
            for i in 0..last {
                let j = (i + 1) % count;
                let way = (ways[j].0 - ways[i].0, ways[j].1 - ways[i].1);
                let chord = way.0.hypot(way.1);
                if chord > 1e-6 {
                    let takes = reach(sizes[i], round[i], way) + reach(sizes[j], round[j], way);
                    radius = radius.max((takes + apart) / chord);
                }
            }
        }
        let centre = middle.map(|k| (k, self.extent(k), self.is_round(k)));
        if let Some((_, size, is_round)) = centre {
            let apart = self.value(n, Q::Space, false).unwrap_or(0.);
            for i in 0..count {
                let takes = reach(size, is_round, ways[i]) + reach(sizes[i], round[i], ways[i]);
                radius = radius.max(takes + apart);
            }
        }
        let at = |i: usize| {
            let ((dx, dy), (w, h)) = (ways[i], sizes[i]);
            [dx * radius - w / 2., dy * radius - h / 2., w, h]
        };
        let mut places: Vec<[f64; 4]> = (0..count).map(at).collect();
        if let Some((_, (w, h), _)) = centre {
            places.push([-w / 2., -h / 2., w, h]);
            around.extend(middle);
        }
        let [l, t, r, b] = bounds(&places);
        let fit = |has: f64, takes: f64| if takes > 0. { has / takes } else { 1. };
        let by = share(fit(w, r - l).min(fit(h, b - t)));
        let left = match self.param(n, "horzAlign") {
            Some("l") => 0.,
            Some("r") => w - (r - l) * by,
            _ => (w - (r - l) * by) / 2.,
        };
        let top = match self.param(n, "vertAlign") {
            Some("t") => 0.,
            Some("b") => h - (b - t) * by,
            _ => (h - (b - t) * by) / 2.,
        };
        let centre = (x + left - l * by, y + top - t * by);
        let follows = self.param(n, "rotPath") == Some("alongPath");
        for (i, &k) in around
            .iter()
            .enumerate()
            .filter(|(i, _)| follows && *i < count)
        {
            self.turned.insert(k, start + step * i as f64);
        }
        for (&k, [px, py, pw, ph]) in around.iter().zip(places) {
            self.scale(k, by, None)?;
            let rect = [centre.0 + px * by, centre.1 + py * by, pw * by, ph * by];
            self.place(k, rect)?;
        }
        for k in gaps {
            self.scale(k, by, None)?;
            let (wide, high) = self.extent(k);
            self.place(k, [centre.0, centre.1, wide, high])?;
        }
        // Where arcs between the shapes go round.
        self.values[n].set(Q::Diameter, radius * by * 2., Basis::Itself);
        self.values[n].set(Q::CenterX, centre.0, Basis::Itself);
        self.values[n].set(Q::CenterY, centre.1, Basis::Itself);
        Ok(())
    }

    pub fn is_round(&self, k: usize) -> bool {
        self.shape(k)
            .and_then(|s| s.form.as_deref())
            .is_some_and(|f| f == "ellipse")
    }

    // ---- Hierarchies -----------------------------------------------------

    /// A tree of shapes, laid out at the size it asks for and then made as
    /// small as its frame takes.
    fn hierarchy(&mut self, n: usize, [x, y, w, h]: [f64; 4]) -> Done {
        let block = match self.way(n) {
            Way::HierarchyRoot => self.under_root(n)?,
            _ => self.side_by_side(n)?,
        };
        let [l, t, r, b] = bounds(&block.solid);
        let fit = |has: f64, takes: f64| if takes > 0. { has / takes } else { 1. };
        let by = share(fit(w, r - l).min(fit(h, b - t)));
        let left = x + (w - (r - l) * by) / 2. - l * by;
        let top = y + (h - (b - t) * by) / 2. - t * by;
        // Its own numbers stay for what it is in; those in it shrink.
        let children = self.children(n);
        for k in children {
            self.scale(k, by, None)?;
        }
        for k in block.shapes {
            self.each_in(k, &mut |rect| {
                *rect = [
                    left + rect[0] * by,
                    top + rect[1] * by,
                    rect[2] * by,
                    rect[3] * by,
                ];
            });
        }
        Ok(())
    }

    /// Does `change` to the place of `n` and of all that is in it.
    fn each_in(&mut self, n: usize, change: &mut dyn FnMut(&mut [f64; 4])) {
        let mut k = n;
        loop {
            change(&mut self.rects[k]);
            k += 1;
            let inside = self.walk.made.get(k).and_then(|m| m.parent);
            if inside.is_none_or(|parent| parent < n) {
                break;
            }
        }
    }

    fn move_block(&mut self, block: &mut Block, dx: f64, dy: f64) {
        for &k in &block.shapes {
            self.each_in(k, &mut |rect| {
                rect[0] += dx;
                rect[1] += dy;
            });
        }
        for rect in block.solid.iter_mut().chain([&mut block.head]) {
            rect[0] += dx;
            rect[1] += dy;
        }
    }

    /// A shape that is no part of the tree's own frames.
    fn box_of(&mut self, k: usize) -> Result<Block, LayoutError> {
        self.constrain(k, true)?;
        let (w, h) = self.extent(k);
        self.place(k, [0., 0., w, h])?;
        // It is as large as what is in it: a frame has no edge.
        let mut solid = Vec::new();
        if self.shape(k).is_some_and(|s| s.form.is_some()) {
            solid.push(self.rects[k]);
        }
        let mut at = k + 1;
        while self
            .walk
            .made
            .get(at)
            .and_then(|m| m.parent)
            .is_some_and(|p| p >= k)
        {
            let shape = self.shape(at);
            if shape.is_some_and(|s| s.form.is_some() && !s.hidden) {
                solid.push(self.rects[at]);
            }
            at += 1;
        }
        if solid.is_empty() {
            solid.push([0., 0., w, h]);
        }
        let [l, t, r, b] = bounds(&solid);
        let head = [l, t, r - l, b - t];
        Ok(Block {
            shapes: vec![k],
            solid: vec![head],
            head,
        })
    }

    fn block(&mut self, k: usize) -> Result<Block, LayoutError> {
        self.spend(1)?;
        match self.way(k) {
            Way::HierarchyRoot => {
                self.ready(k)?;
                self.under_root(k)
            }
            Way::HierarchyChildren => {
                self.ready(k)?;
                self.side_by_side(k)
            }
            _ => self.box_of(k),
        }
    }

    fn ready(&mut self, k: usize) -> Done {
        for what in [Q::Width, Q::Height] {
            let value = self.value(k, what, false).unwrap_or(0.);
            let basis = self.basis(k, what, false);
            self.values[k].set(what, value, basis);
        }
        self.constrain(k, false)?;
        self.constrain(k, false)
    }

    /// A node with what is under it.
    fn under_root(&mut self, n: usize) -> Result<Block, LayoutError> {
        let children = self.children(n);
        let mut out = Block::default();
        let mut groups = Vec::new();
        for k in children {
            if self.way(k) == Way::Connector {
                continue;
            }
            if self.way(k) == Way::HierarchyChildren {
                let first = self.children(k);
                let first = first.iter().find(|c| self.way(**c) != Way::Connector);
                let assists = first
                    .is_some_and(|c| self.walk.kind(self.walk.made[*c].at) == PointKind::Assistant);
                let block = self.block(k)?;
                out.shapes.push(k);
                if !block.shapes.is_empty() {
                    groups.push((!assists, block));
                }
            } else {
                let block = self.block(k)?;
                if out.solid.is_empty() {
                    out = Block {
                        shapes: [out.shapes, block.shapes].concat(),
                        ..block
                    };
                } else {
                    out.shapes.extend(block.shapes);
                }
            }
        }
        // Assistants stand between a node and those under it.
        groups.sort_by_key(|(under, _)| *under);
        let align = self.param(n, "hierAlign");
        let align = align
            .filter(|a| a.starts_with(['t', 'b', 'l', 'r']))
            .unwrap_or("tCtrCh");
        let apart = self.value(n, Q::Space, false).unwrap_or(0.);
        let off = self.value(n, Q::AlignOff, false).unwrap_or(0.);
        let down = align.starts_with(['t', 'b']);
        for (_, mut block) in groups {
            let [l, t, r, b] = bounds(&out.solid);
            let [bl, bt, br, bb] = bounds(&block.solid);
            let [hx, hy, hw, hh] = out.head;
            let [cx, cy, cw, ch] = block.head;
            let (dx, dy) = if down {
                let dy = match align.starts_with('t') {
                    true => b + apart - bt,
                    false => t - apart - bb,
                };
                let dx = match &align[1..] {
                    "L" => hx + off * hw - bl,
                    "R" => hx + hw - off * hw - br,
                    _ => hx + hw / 2. - (cx + cw / 2.),
                };
                (dx, dy)
            } else {
                let dx = match align.starts_with('l') {
                    true => r + apart - bl,
                    false => l - apart - br,
                };
                let dy = match &align[1..] {
                    "T" => hy + off * hh - bt,
                    "B" => hy + hh - off * hh - bb,
                    _ => hy + hh / 2. - (cy + ch / 2.),
                };
                (dx, dy)
            };
            self.move_block(&mut block, dx, dy);
            out.solid.extend(block.solid);
        }
        Ok(out)
    }

    /// The nodes under one, each with what is under it, as close as they
    /// go.
    fn side_by_side(&mut self, n: usize) -> Result<Block, LayoutError> {
        let way = self.param(n, "linDir").unwrap_or("fromL");
        let down = matches!(way, "fromT" | "fromB");
        let backwards = matches!(way, "fromR" | "fromB");
        let apart = self.value(n, Q::SiblingSpace, false).unwrap_or(0.);
        let align = self.param(n, "chAlign");
        let pairs = self.param(n, "secLinDir").is_some();
        let children = self.children(n);
        let mut blocks = Vec::new();
        for k in children {
            if self.way(k) == Way::Connector {
                continue;
            }
            blocks.push(self.block(k)?);
        }
        if pairs {
            return self.in_pairs(n, blocks);
        }
        let mut out = Block::default();
        let mut heads = Vec::new();
        for mut block in blocks {
            // Heads in line first.
            let [hx, hy, hw, hh] = block.head;
            let (dx, dy) = match (down, align) {
                (false, Some("b")) => (0., -(hy + hh)),
                (false, _) => (0., -hy),
                (true, Some("r")) => (-(hx + hw), 0.),
                (true, _) => (-hx, 0.),
            };
            self.move_block(&mut block, dx, dy);
            if !out.solid.is_empty() {
                self.spend(out.solid.len() * block.solid.len())?;
                let need = clear(&out.solid, &block.solid, apart, down, backwards);
                match down {
                    true => self.move_block(&mut block, 0., need),
                    false => self.move_block(&mut block, need, 0.),
                }
            }
            heads.push(block.head);
            out.shapes.extend(block.shapes);
            out.solid.extend(block.solid);
        }
        // The middle of those next below is that between the first and the
        // last.
        let first = heads.first().copied().unwrap_or_default();
        let last = heads.last().copied().unwrap_or_default();
        let ends = bounds(&[first, last]);
        let middle = |a: [f64; 4], b: [f64; 4], i: usize| {
            f64::midpoint(a[i] + a[i + 2] / 2., b[i] + b[i + 2] / 2.)
        };
        let (mx, my) = (middle(first, last, 0), middle(first, last, 1));
        let half = ((ends[2] - ends[0]) / 2., (ends[3] - ends[1]) / 2.);
        out.head = [mx - half.0, my - half.1, half.0 * 2., half.1 * 2.];
        Ok(out)
    }

    /// Nodes two to a row, left and right of the line from above.
    fn in_pairs(&mut self, n: usize, blocks: Vec<Block>) -> Result<Block, LayoutError> {
        let across = self.value(n, Q::SiblingSpace, false).unwrap_or(0.);
        let below = self
            .value(n, Q::SecondSiblingSpace, false)
            .unwrap_or(across);
        let mut out = Block::default();
        let mut top = 0.;
        let mut low = 0f64;
        for (i, mut block) in blocks.into_iter().enumerate() {
            if i % 2 == 0 && i > 0 {
                top = low + below;
            }
            let [l, t, r, b] = bounds(&block.solid);
            let dx = match i % 2 {
                0 => -across / 2. - r,
                _ => across / 2. - l,
            };
            self.move_block(&mut block, dx, top - t);
            low = low.max(top + b - t);
            out.shapes.extend(block.shapes);
            out.solid.extend(block.solid);
        }
        let [_, t, _, b] = bounds(&out.solid);
        out.head = [0., t, 0., b - t];
        Ok(out)
    }

    // ---- Pyramids --------------------------------------------------------

    fn pyramid(&mut self, n: usize, [x, y, w, h]: [f64; 4], children: &[usize]) -> Done {
        let upright = self.param(n, "linDir").unwrap_or("fromB") == "fromB";
        let named = |key: &str| self.param(n, key).unwrap_or_default();
        let names = [
            named("pyraLvlNode"),
            named("pyraAcctBkgdNode"),
            named("pyraAcctTxNode"),
        ];
        let before = self.param(n, "pyraAcctPos") == Some("bef");
        let accent = self.value(n, Q::PyramidAccent, false).unwrap_or(0.);
        let wide = w * (1. - accent.clamp(0., 0.9));
        let count = children.len() as f64;
        let high = h / count;
        let left = if before { x + w - wide } else { x };
        for (i, &frame) in children.iter().enumerate() {
            let row = match upright {
                true => i,
                false => children.len() - 1 - i,
            } as f64;
            let top = y + h * i as f64 / count;
            // How wide a level is at its narrow and at its wide end.
            let (narrow, broad) = (wide * row / count, wide * (row + 1.) / count);
            self.sized(frame, w, high);
            self.rects[frame] = [x, top, w, high];
            self.constrain(frame, false)?;
            let level = [left + (wide - broad) / 2., top, broad, high];
            let held = self.children(frame);
            for k in held {
                let name = self.walk.made[k].node.name.as_str();
                let rect = if name == names[0] {
                    level
                } else if name == names[1] || name == names[2] {
                    // From the slope of the level to the side.
                    let from = left + f64::midpoint(wide, narrow);
                    match before {
                        false => [from, top, x + w - from, high],
                        true => [x, top, left + (wide - narrow) / 2. - x, high],
                    }
                } else {
                    let share = if narrow > 0. { 0.65 } else { 1. };
                    let inside = broad * share;
                    [level[0] + (broad - inside) / 2., top, inside, high]
                };
                self.place(k, rect)?;
                // How far a side leans, of the shorter side of the shape.
                let lean = wide / count / 2. / rect[2].min(rect[3]).max(1e-9);
                let is_beside = name == names[1] || name == names[2];
                let slope = match (is_beside, before) {
                    (false, _) => vec![(1, lean)],
                    (true, false) => vec![(1, 0.), (2, lean)],
                    (true, true) => vec![(1, lean), (2, 0.)],
                };
                let turn = if is_beside == upright { 180. } else { 0. };
                self.pyramids.insert(k, (slope, turn));
            }
        }
        Ok(())
    }

    // ---- What comes out ---------------------------------------------------

    fn finish(mut self) -> Result<Layout, LayoutError> {
        let count = self.walk.made.len();
        let routes = route::all(&self);
        self.put_on_routes(&routes);
        let fitted = self.fit_all()?;
        let mut shapes = Vec::with_capacity(count);
        let mut orders = vec![0; count];
        for made in &self.walk.made {
            for (order, &k) in made.children.iter().enumerate() {
                orders[k] = order;
            }
        }
        for (n, order) in orders.into_iter().enumerate() {
            shapes.push(self.shape_of(n, order, &routes, &fitted));
        }
        let mut counts = HashMap::new();
        for (n, shape) in shapes.iter_mut().enumerate() {
            if let Some(style) = &shape.style {
                let so_far = counts.entry(style.clone()).or_insert(0usize);
                // One that is not seen counts as the one before it.
                if self.shape(n).is_some_and(|s| s.hidden) {
                    shape.index = so_far.saturating_sub(1);
                } else {
                    shape.index = *so_far;
                    *so_far += 1;
                }
            }
        }
        for shape in &mut shapes {
            shape.count = shape.style.as_ref().map_or(0, |s| counts[s]);
        }
        self.give_text(&mut shapes);
        let drawn = self.in_front(&shapes);
        Ok(Layout { shapes, drawn })
    }

    /// The look of a shape the definition names none for.
    fn style_of(&self, n: usize) -> Option<String> {
        let made = &self.walk.made[n];
        let shape = made.shape?;
        let form = shape.form.as_deref()?;
        if let Some(style) = &made.node.style {
            return Some(style.clone());
        }
        let depth = self.walk.depth(made.at);
        let flat = self.param(n, "dim") == Some("1D");
        let is_line = form == "conn" && flat;
        let dimension = if is_line { "1D" } else { "2D" };
        Some(match self.walk.kind(made.at) {
            PointKind::ParTrans => format!("parChTrans{dimension}{}", depth.clamp(1, 4)),
            PointKind::SibTrans => format!("sibTrans{dimension}1"),
            PointKind::Assistant => format!("asst{}", depth.saturating_sub(1).clamp(0, 4)),
            _ => format!("node{}", depth.clamp(1, 4)),
        })
    }

    fn shape_of(
        &self,
        n: usize,
        order: usize,
        routes: &HashMap<usize, route::Route>,
        fitted: &[Option<Fitted>],
    ) -> LaidShape {
        let made = &self.walk.made[n];
        let shape = made.shape.filter(|s| s.form.is_some());
        let custom = self.custom(n);
        let emu = |r: [f64; 4]| r.map(|v| v * MM);
        let mut place = emu(self.rects[n]);
        place[0] += custom.moved.0 * place[2];
        place[1] += custom.moved.1 * place[3];
        let mut turn = shape.map_or(0., |s| s.turn);
        let mut form = match shape {
            Some(s) if !s.hidden => match (self.pyramids.get(&n), s.form.as_deref()) {
                (Some((slope, turned)), Some(name @ ("trapezoid" | "nonIsoscelesTrapezoid"))) => {
                    turn += turned;
                    Form::Shape(geometry(name, slope))
                }
                _ => s.geometry().map_or(Form::None, Form::Shape),
            },
            _ => Form::None,
        };
        // One turned by a quarter fills its place as it is seen.
        if (45. ..135.).contains(&turn.rem_euclid(180.)) {
            let [x, y, w, h] = place;
            place = [x + (w - h) / 2., y + (h - w) / 2., h, w];
        }
        // The text of a connector lies in it.
        let is_conn = made.shape.and_then(|s| s.form.as_deref()) == Some("conn");
        let above = made.parent.and_then(|p| routes.get(&p)).filter(|_| is_conn);
        // Any other way it is made as small as its place takes.
        let (sin, cos) = turn.to_radians().sin_cos();
        if shape.is_some() && turn.rem_euclid(90.).abs() > 1e-6 {
            let [x, y, w, h] = place;
            let wide = w * cos.abs() + h * sin.abs();
            let high = w * sin.abs() + h * cos.abs();
            let by = (w / wide.max(1.)).min(h / high.max(1.)).min(1.);
            place = [
                x + w * (1. - by) / 2.,
                y + h * (1. - by) / 2.,
                w * by,
                h * by,
            ];
        }
        turn += self.turned.get(&n).copied().unwrap_or(0.);
        if let Some(route) = routes.get(&n) {
            place = emu(route.place);
            turn = route.turn;
            form = route.form.clone();
        }
        let text = fitted[n].as_ref().map(|f| {
            let (place, turn) = above.map_or((place, turn), |r| (emu(r.place), r.turn));
            self.text_of(n, place, turn, above, f)
        });
        let point = self.walk.point(made.at);
        let shown = made.shows.iter().flatten();
        LaidShape {
            name: made.node.name.clone(),
            point,
            parent: made.parent,
            order,
            style: self.style_of(n),
            index: 0,
            count: 0,
            place,
            turn: turn + custom.turn,
            flips: custom.flips,
            form,
            text,
            shows: shown.filter_map(|a| self.walk.point(*a)).collect(),
            custom,
        }
    }

    /// Text over a shape that is there for its text alone goes into that
    /// shape, as Excel draws it.
    fn give_text(&self, shapes: &mut [LaidShape]) {
        for n in 0..shapes.len() {
            let is_bare = self.shape(n).is_some_and(|s| s.hidden) && shapes[n].text.is_some();
            let Some(parent) = shapes[n].parent.filter(|_| is_bare) else {
                continue;
            };
            let beside = &self.walk.made[parent].children;
            let before = beside.iter().copied().filter(|k| *k < n);
            let after = beside.iter().copied().filter(|k| *k > n);
            let takes = before.chain([parent]).chain(after).find(|k| {
                let other = &shapes[*k];
                let drawn = other.form != Form::None && other.text.is_none();
                drawn && other.shows == shapes[n].shows && !other.shows.is_empty()
            });
            if let Some(k) = takes {
                shapes[k].text = shapes[n].text.take();
            }
        }
    }

    /// The shapes with something to draw, back to front. How far one is
    /// raised counts frames too.
    fn in_front(&self, shapes: &[LaidShape]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        let mut raised = Vec::new();
        for n in 0..shapes.len() {
            match self.shape(n).map_or(0, |s| s.raise) {
                raise if raise > 0 => raised.push((n, raise as usize)),
                raise => {
                    let place = out.len() as i64 + i64::from(raise);
                    out.insert(place.max(0) as usize, n);
                }
            }
        }
        if !raised.is_empty() {
            let mut keys: Vec<(usize, bool, usize)> = Vec::with_capacity(shapes.len());
            keys.extend(
                out.iter()
                    .enumerate()
                    .map(|(at, n)| (at.max(*n), false, *n)),
            );
            keys.extend(raised.iter().map(|(n, by)| (n + by, true, *n)));
            keys.sort();
            out = keys.into_iter().map(|(.., n)| n).collect();
        }
        out.retain(|n| shapes[*n].form != Form::None || shapes[*n].text.is_some());
        out
    }

    pub fn at(&self, n: usize) -> At {
        self.walk.made[n].at
    }
}

/// Shapes one after another, those less than nothing long taking the next
/// back.
fn in_a_row(sizes: &[(f64, f64)], is_down: bool) -> Vec<[f64; 4]> {
    let mut at = 0.;
    let place = |&(w, h): &(f64, f64)| {
        let from = at;
        at += if is_down { h } else { w };
        match is_down {
            true => [0., from, w, h.max(0.)],
            false => [from, 0., w.max(0.), h],
        }
    };
    sizes.iter().map(place).collect()
}

/// How far `new` goes along so that it is `apart` from all of `there` that
/// is beside it.
fn clear(there: &[[f64; 4]], new: &[[f64; 4]], apart: f64, down: bool, backwards: bool) -> f64 {
    let (along, across) = if down { (1, 0) } else { (0, 1) };
    let mut out: Option<f64> = None;
    for a in there {
        for b in new {
            let beside = a[across] < b[across] + b[across + 2] - 1e-6
                && b[across] < a[across] + a[across + 2] - 1e-6;
            if !beside {
                continue;
            }
            let need = match backwards {
                false => a[along] + a[along + 2] + apart - b[along],
                true => a[along] - apart - b[along] - b[along + 2],
            };
            out = Some(match (out, backwards) {
                (None, _) => need,
                (Some(out), false) => out.max(need),
                (Some(out), true) => out.min(need),
            });
        }
    }
    out.unwrap_or(0.)
}
