//! Where the parts of a chart were put by hand: a title, the legend, the
//! plot area, a data label. A place is in shares of the chart, as its file
//! has it (`c:manualLayout`), so the part keeps it when the chart is made
//! larger. What Excel does with each was asked of Excel 365
//! (`chart-part-layouts.xlsx`): a title moved leaves the plot where it
//! was, a plot area with a place of its own takes its axis titles along,
//! and a legend given a size sets its entries in rows and columns that
//! fill it.

use super::Face;
use super::parts::{Part, mark_box};
use super::{Chart, Mark, PlotKind};

/// Where a part is along one side of the chart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Along {
    /// From the edge of the chart.
    At(f64),
    /// From where it would be by itself.
    By(f64),
}

impl Along {
    fn times(self, length: f64) -> Self {
        match self {
            Self::At(share) => Self::At(share * length),
            Self::By(share) => Self::By(share * length),
        }
    }

    fn from(self, automatic: f32) -> f32 {
        match self {
            Self::At(at) => at as f32,
            Self::By(by) => automatic + by as f32,
        }
    }
}

/// The place of a part, in shares of the chart's width and height (while a
/// chart is laid out, in pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: Along,
    pub y: Along,
    /// Its width and height, for the legend and the plot area.
    pub size: Option<(f64, f64)>,
    /// A plot area's place is that of all of it, the labels of its axes
    /// too, and not of what is within the axes.
    pub outer: bool,
}

/// Left, top, width and height, in pixels.
pub type Boxed = (f32, f32, f32, f32);

impl Place {
    /// At `x` and `y` from the chart's corner.
    pub const fn at(x: f64, y: f64) -> Self {
        Self {
            x: Along::At(x),
            y: Along::At(y),
            size: None,
            outer: false,
        }
    }

    fn times(&self, (w, h): (f64, f64)) -> Self {
        Self {
            x: self.x.times(w),
            y: self.y.times(h),
            size: self.size.map(|(a, b)| (a * w, b * h)),
            outer: self.outer,
        }
    }

    /// The corner of a part that by itself would have it at `automatic`.
    pub(super) fn from(&self, automatic: (f32, f32)) -> (f32, f32) {
        (self.x.from(automatic.0), self.y.from(automatic.1))
    }

    /// The box of a part with a place of its own on both sides and a size.
    pub(super) fn boxed(&self) -> Option<Boxed> {
        let (Along::At(x), Along::At(y), Some((w, h))) = (self.x, self.y, self.size) else {
            return None;
        };
        Some((x as f32, y as f32, w as f32, h as f32))
    }
}

/// Moves `mark` by `(dx, dy)`.
fn shift(mark: &mut Mark, (dx, dy): (f32, f32)) {
    match mark {
        Mark::Rect { x, y, .. } | Mark::Text { x, y, .. } | Mark::Turned { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
        Mark::Line { points, .. } | Mark::Polygon { points, .. } => {
            for (x, y) in points {
                *x += dx;
                *y += dy;
            }
        }
    }
}

impl Chart {
    /// The place `part` was given by hand.
    pub fn place(&self, part: Part) -> Option<&Place> {
        let at = self.places.iter().find(|(p, _)| *p == part)?;
        Some(&at.1)
    }

    /// Gives `part` a place, or with `None` the one it has by itself.
    pub fn set_place(&mut self, part: Part, place: Option<Place>) {
        self.places.retain(|(p, _)| *p != part);
        if let Some(place) = place {
            let at = self.places.partition_point(|(p, _)| *p < part);
            self.places.insert(at, (part, place));
        }
    }

    /// Whether `part` can be dragged: a chart of the kinds Excel 2016
    /// brought keeps its places otherwise.
    pub fn moves_part(&self, part: Part) -> bool {
        let extended = |p: &super::Plot| matches!(p.kind, PlotKind::Extended(_));
        part.moves() && !self.plots.iter().any(extended)
    }

    /// Puts `part`, drawn in the box `from` of a chart `size` pixels
    /// large, in the box `to`: what dropping it there does. `false` if
    /// it cannot be put anywhere.
    pub fn drop_part(&mut self, part: Part, from: Boxed, to: Boxed, size: (f32, f32)) -> bool {
        if !self.moves_part(part) || size.0 < 1. || size.1 < 1. {
            return false;
        }
        let share = |v: f32, of: f32| f64::from(v) / f64::from(of);
        let place = match part {
            // A label is kept beside its point: what is written is how far
            // it is from where it would be.
            Part::DataLabel { .. } | Part::TrendlineLabel { .. } => {
                let was = self.place(part).map(|p| (p.x, p.y));
                let along = |was: Option<Along>, by: f32, to: f32, of: f32| match was {
                    Some(Along::At(_)) => Along::At(share(to, of)),
                    Some(Along::By(so_far)) => Along::By(so_far + share(by, of)),
                    None => Along::By(share(by, of)),
                };
                Place {
                    x: along(was.map(|w| w.0), to.0 - from.0, to.0, size.0),
                    y: along(was.map(|w| w.1), to.1 - from.1, to.1, size.1),
                    size: None,
                    outer: false,
                }
            }
            _ => Place {
                size: part
                    .sizes()
                    .then(|| (share(to.2, size.0), share(to.3, size.1))),
                ..Place::at(share(to.0, size.0), share(to.1, size.1))
            },
        };
        self.set_place(part, Some(place));
        true
    }

    /// The chart to be laid out `size` pixels large: its places in
    /// pixels. `None` when it has none.
    pub(super) fn in_pixels(&self, (w, h): (f32, f32)) -> Option<Self> {
        if self.places.is_empty() {
            return None;
        }
        let mut chart = self.clone();
        for (_, place) in &mut chart.places {
            *place = place.times((f64::from(w), f64::from(h)));
        }
        Some(chart)
    }

    /// Moves the text of `part`, drawn last, to the place it was given;
    /// `pad` is the room round it in its box.
    pub(super) fn put_text(
        &self,
        part: Part,
        marks: &mut [Mark],
        pad: (f32, f32),
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) {
        if let Some(place) = self.place(part)
            && let Some(mark) = marks.last_mut()
            && let Some((l, t, _, _)) = mark_box(mark, measure)
        {
            let by_itself = (l - pad.0, t - pad.1);
            let (x, y) = place.from(by_itself);
            shift(mark, (x - by_itself.0, y - by_itself.1));
        }
    }
}
