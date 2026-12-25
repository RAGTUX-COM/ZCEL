//! Size & Properties: how large the objects are and how they are turned,
//! and what they do when the cells under them and the sheet change; for a
//! slicer also where it is and how its buttons lie.

use zcel_core::{Anchor, Drawing, DrawingId, DrawingKind, Follows, Rules};
use zcel_io::shapes::ShapeEdit;

use super::super::slicers::SlicerMeasure;
use super::super::{GridState, Rect};
use super::{
    Control, FormatMemory, PIXELS, Row, Section, Unit, Value, What, missing, number, row, same,
};

/// The most inches a side can be, as Excel's boxes go up to.
const MOST: f64 = 2348.;

impl GridState {
    pub(super) fn size_sections(&self, memory: &FormatMemory) -> Vec<Section> {
        let drawings = self.format_drawings();
        let kind = same(drawings.iter().map(|d| std::mem::discriminant(&d.kind)));
        let mut out = Vec::new();
        if kind.is_some()
            && matches!(
                drawings[0].kind,
                DrawingKind::Slicer(_) | DrawingKind::Timeline(_)
            )
        {
            out.push(self.layout_section(&drawings));
        }
        out.push(self.size_section(&drawings, memory));
        out.push(properties_section(&drawings));
        if drawings
            .iter()
            .all(|d| matches!(d.kind, DrawingKind::Shape(_) | DrawingKind::Picture(_)))
        {
            out.push(self.text_box_section());
        }
        out
    }

    fn size_section(&self, drawings: &[&Drawing], memory: &FormatMemory) -> Section {
        let sizes: Vec<(f64, f64)> = drawings.iter().map(|d| self.own_size(d)).collect();
        let hundredth = |v: f64| (v / PIXELS * 100.).round() / 100.;
        let width = same(sizes.iter().map(|s| hundredth(s.0)));
        let height = same(sizes.iter().map(|s| hundredth(s.1)));
        let turned: Vec<Option<f64>> = drawings
            .iter()
            .map(|d| d.kind.object().map(|o| o.place.turn.rem_euclid(360.)))
            .collect();
        let scales = || {
            let sizes = drawings.iter().zip(&sizes);
            sizes.map(|(d, now)| {
                let was = self.full_size(d, memory);
                let share = |now: f64, was: f64| match was > 0. {
                    true => (now / was * 100.).round(),
                    false => 100.,
                };
                (share(now.0, was.0), share(now.1, was.1))
            })
        };
        let side = |value| number(value, Unit::Inches, (0., MOST), 0.1);
        let scale = |value| number(value, Unit::Percent, (1., 100_000.), 1.);
        let pictures = !drawings.is_empty()
            && drawings
                .iter()
                .all(|d| matches!(d.kind, DrawingKind::Picture(_)));
        let turns = turned.iter().all(Option::is_some);
        let mut rows = vec![
            row(What::Height, "Height", side(height)),
            row(What::Width, "Width", side(width)),
            row(
                What::Rotation,
                "Rotation",
                number(
                    same(turned.into_iter().map(|t| t.unwrap_or(0.))),
                    Unit::Degrees,
                    (-3600., 3600.),
                    1.,
                ),
            )
            .enabled(turns),
            row(
                What::ScaleHeight,
                "Scale Height",
                scale(same(scales().map(|s| s.1))),
            ),
            row(
                What::ScaleWidth,
                "Scale Width",
                scale(same(scales().map(|s| s.0))),
            ),
            row(
                What::KeepRatio,
                "Lock aspect ratio",
                Control::Check(rule(drawings, |r| r.keeps_ratio, false)),
            ),
            row(
                What::OfOriginal,
                "Relative to original picture size",
                Control::Check(Some(pictures && memory.of_original)),
            )
            .enabled(pictures),
        ];
        if let [drawing] = drawings
            && let Some(size) = self.original_size(drawing)
        {
            rows.push(row(What::Words, "Original size", Control::Heading));
            for (label, side) in [("Height", size.1), ("Width", size.0)] {
                rows.push(row(
                    What::Words,
                    label,
                    Control::Text(Unit::Inches.show(side / PIXELS)),
                ));
            }
            rows.push(row(What::ResetSize, "Reset", Control::Button));
        }
        Section {
            title: "Size",
            rows,
        }
    }

    /// Position and Layout, of slicers and timelines.
    fn layout_section(&self, drawings: &[&Drawing]) -> Section {
        let place = |of: fn(&Rect) -> f32| {
            same(drawings.iter().map(|d| {
                let at = f64::from(of(&self.anchor_rect(&d.anchor)) / self.zoom());
                (at / PIXELS * 100.).round() / 100.
            }))
        };
        let slicers = drawings
            .iter()
            .all(|d| matches!(d.kind, DrawingKind::Slicer(_)));
        let locked = same(drawings.iter().map(|d| match &d.kind {
            DrawingKind::Slicer(slicer) => slicer.locked,
            _ => false,
        }));
        let measure = |what| {
            same(drawings.iter().map(|d| {
                let v = f64::from(self.slicer_measure(d.id, what).unwrap_or(0.));
                (v * 100.).round() / 100.
            }))
        };
        let free = locked != Some(true);
        let side = |value| number(value, Unit::Inches, (0., MOST), 0.1);
        let mut rows = vec![
            row(What::Words, "Position", Control::Heading),
            row(What::Across, "Horizontal", side(place(|r| r.x))).enabled(free),
            row(What::Down, "Vertical", side(place(|r| r.y))).enabled(free),
        ];
        if slicers {
            rows.extend([
                row(
                    What::SlicerLocked,
                    "Disable resizing and moving",
                    Control::Check(locked),
                ),
                row(What::Words, "Layout", Control::Heading),
                row(
                    What::SlicerColumns,
                    "Number of columns",
                    number(
                        measure(SlicerMeasure::Columns),
                        Unit::Count,
                        (1., 20_000.),
                        1.,
                    ),
                ),
                row(
                    What::ButtonHeight,
                    "Button height",
                    side(measure(SlicerMeasure::ButtonHeight)),
                ),
                row(
                    What::ButtonWidth,
                    "Button width",
                    side(measure(SlicerMeasure::ButtonWidth)),
                )
                .enabled(free),
            ]);
        } else {
            rows.extend(missing(&[(
                "Disable resizing and moving",
                Control::Check(Some(false)),
            )]));
        }
        Section {
            title: "Position and Layout",
            rows,
        }
    }

    /// The width and the height of `drawing` before it is turned, in
    /// pixels at 100%.
    pub(super) fn own_size(&self, drawing: &Drawing) -> (f64, f64) {
        let (rect, zoom) = (self.anchor_rect(&drawing.anchor), self.zoom());
        let (w, h) = (f64::from(rect.w / zoom), f64::from(rect.h / zoom));
        match drawing.kind.object().is_some_and(|o| o.place.is_sideways()) {
            true => (h, w),
            false => (w, h),
        }
    }

    /// The size of the part shown of a picture's image, in pixels at 100%.
    fn original_size(&self, drawing: &Drawing) -> Option<(f64, f64)> {
        let fill = drawing.kind.object()?.picture()?;
        let (w, h) = fill.picture.pixel_size()?;
        let [l, t, r, b] = fill.crop;
        let size = (f64::from(w) * (1. - l - r), f64::from(h) * (1. - t - b));
        (size.0 > 0. && size.1 > 0.).then_some(size)
    }

    /// What Scale is of.
    fn full_size(&self, drawing: &Drawing, memory: &FormatMemory) -> (f64, f64) {
        let original = memory.of_original.then(|| self.original_size(drawing));
        original.flatten().unwrap_or_else(|| {
            let mut sizes = memory.sizes.iter();
            sizes
                .find(|(id, _)| *id == drawing.id)
                .map_or_else(|| self.own_size(drawing), |(_, size)| *size)
        })
    }

    pub(super) fn set_size(&mut self, memory: &mut FormatMemory, what: What, value: Value) -> bool {
        let v = match (what, &value) {
            (What::OfOriginal, Value::On(on)) => {
                memory.of_original = *on;
                return false;
            }
            (What::ResetSize, _) => 100.,
            (What::SlicerLocked, Value::On(on)) => f64::from(u8::from(*on)),
            (_, Value::Number(v)) => *v,
            _ => return false,
        };
        let inches = (v.clamp(0., MOST) * PIXELS) as f32;
        match what {
            What::Height => return self.size_drawings(None, Some(inches)),
            What::Width => return self.size_drawings(Some(inches), None),
            What::Rotation => return self.edit_shapes(&[ShapeEdit::Turn(v)]),
            What::ScaleHeight | What::ScaleWidth | What::ResetSize => {
                let share = v.max(1.) / 100.;
                let sizes: Vec<(DrawingId, (f32, f32))> = self
                    .format_drawings()
                    .into_iter()
                    .map(|d| {
                        let (w, h) = self.full_size(d, memory);
                        (d.id, ((w * share) as f32, (h * share) as f32))
                    })
                    .collect();
                return self.size_each(&|id| {
                    let size = sizes.iter().find(|(i, _)| *i == id).map(|(_, s)| *s);
                    let (w, h) = size.unzip();
                    match what {
                        What::ScaleHeight => (None, h),
                        What::ScaleWidth => (w, None),
                        _ => (w, h),
                    }
                });
            }
            _ => {}
        }
        // The first of a slicer's place, for all of them together.
        let Some(first) = self.selected_drawing().cloned() else {
            return false;
        };
        // A protected sheet keeps its slicers as it keeps its shapes.
        if !self.may_change_drawings() {
            return false;
        }
        let at = self.anchor_rect(&first.anchor);
        let zoom = self.zoom();
        match what {
            What::Across => self.move_drawings(inches * zoom - at.x, 0.),
            What::Down => self.move_drawings(0., inches * zoom - at.y),
            _ => {
                let measure = match what {
                    What::SlicerColumns => SlicerMeasure::Columns,
                    What::ButtonHeight => SlicerMeasure::ButtonHeight,
                    What::ButtonWidth => SlicerMeasure::ButtonWidth,
                    _ => {
                        let revision = self.revision();
                        self.change_slicer(first.id, |s| s.locked = v != 0.);
                        return self.revision() != revision;
                    }
                };
                let revision = self.revision();
                self.set_slicer_measure(first.id, measure, v as f32);
                self.revision() != revision
            }
        }
    }
}

/// What all of `drawings` have of a rule; `none` without any.
fn rule(drawings: &[&Drawing], of: fn(&Rules) -> bool, none: bool) -> Option<bool> {
    match drawings.is_empty() {
        true => Some(none),
        false => same(drawings.iter().map(|d| of(&d.rules))),
    }
}

fn properties_section(drawings: &[&Drawing]) -> Section {
    let follows = same(drawings.iter().map(|d| match d.anchor {
        Anchor::TwoCell { follows, .. } => match follows {
            Follows::MoveAndSize => 0,
            Follows::Move => 1,
            Follows::Stay => 2,
        },
        Anchor::OneCell { .. } => 1,
        Anchor::Absolute { .. } => 2,
    }));
    let text = !drawings.is_empty()
        && drawings.iter().all(|d| {
            let shape = |o: &zcel_core::shape::Object| match &o.kind {
                zcel_core::shape::ObjectKind::Shape(shape) => super::holds_text(shape),
                _ => false,
            };
            d.kind.object().is_some_and(|o| shape(o))
        });
    let check = |what, label, of, none| -> Row {
        row(what, label, Control::Check(rule(drawings, of, none)))
    };
    let rows = vec![
        row(
            What::Follows,
            "Object positioning",
            Control::Radios(
                vec![
                    ("Move and size with cells", true),
                    ("Move but don\u{2019}t size with cells", true),
                    ("Don\u{2019}t move or size with cells", true),
                ],
                follows,
            ),
        ),
        check(What::Prints, "Print object", |r| r.prints, true),
        check(What::Locked, "Locked", |r| r.locked, true),
        check(What::TextLocked, "Lock text", |r| r.text_locked, true).enabled(text),
    ];
    Section {
        title: "Properties",
        rows,
    }
}
