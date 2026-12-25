//! The Picture page: how light a picture is, how much shows through it,
//! and how it is cropped. Its sharpness and the presets of its colours are
//! shown as Excel has them and cannot be set here.

use zcel_core::shape::PictureFill;
use zcel_core::shape::effect::Tone;
use zcel_io::shapes::ShapeEdit;

use super::super::pictures::whole_box;
use super::super::{GridState, Rect};
use super::{Control, PIXELS, Section, Unit, Value, What, missing, number, row, same, slider};

/// How much lighter a picture is and with how much more contrast.
fn light(fill: &PictureFill) -> (f64, f64) {
    let tones = fill.tones.iter();
    tones
        .filter_map(|t| match t {
            Tone::Light { bright, contrast } => Some((*bright, *contrast)),
            _ => None,
        })
        .next()
        .unwrap_or((0., 0.))
}

impl GridState {
    fn picture_fills(&self) -> Vec<&PictureFill> {
        let drawings = self.format_drawings();
        drawings
            .into_iter()
            .filter_map(|d| d.kind.object()?.picture())
            .collect()
    }

    /// The box of the picture selected and that of its whole image, in
    /// pixels at 100%, when one is selected.
    fn crop_boxes(&self) -> Option<(Rect, Rect)> {
        let ids = self.selected_drawings();
        let [id] = ids[..] else { return None };
        let (_, object, own) = self.picture_box(id)?;
        let by = 1. / self.zoom();
        let own = Rect {
            x: own.x * by,
            y: own.y * by,
            w: own.w * by,
            h: own.h * by,
        };
        Some((own, whole_box(own, object.picture()?.crop)))
    }

    pub(super) fn picture_sections(&self) -> Vec<Section> {
        let fills = self.picture_fills();
        let percent =
            |of: &dyn Fn(&PictureFill) -> f64| same(fills.iter().map(|f| (of(f) * 100.).round()));
        let signed = |value| slider(value, Unit::Percent, (-100., 100.), 1.);
        let mut corrections = vec![row(What::Words, "Sharpen/Soften", Control::Heading)];
        corrections.extend(missing(&[("Sharpness", signed(Some(0.)))]));
        corrections.extend([
            row(What::Words, "Brightness/Contrast", Control::Heading),
            row(
                What::Brightness,
                "Brightness",
                signed(percent(&|f| light(f).0)),
            ),
            row(What::Contrast, "Contrast", signed(percent(&|f| light(f).1))),
            row(What::ResetCorrections, "Reset", Control::Button)
                .enabled(fills.iter().any(|f| light(f) != (0., 0.))),
        ]);
        let mut color = vec![row(What::Words, "Color Saturation", Control::Heading)];
        color.extend(missing(&[(
            "Saturation",
            slider(Some(100.), Unit::Percent, (0., 400.), 1.),
        )]));
        color.push(row(What::Words, "Color Tone", Control::Heading));
        color.extend(missing(&[(
            "Temperature",
            slider(Some(6500.), Unit::Count, (1500., 11_500.), 100.),
        )]));
        let transparency = vec![row(
            What::PictureTransparency,
            "Transparency",
            slider(
                percent(&|f| 1. - f64::from(f.alpha)),
                Unit::Percent,
                (0., 100.),
                1.,
            ),
        )];
        let boxes = self.crop_boxes();
        let of = |f: &dyn Fn(&Rect, &Rect) -> f32| {
            let v = boxes.as_ref().map(|(own, whole)| f(own, whole))?;
            Some((f64::from(v) / PIXELS * 100.).round() / 100.)
        };
        let side = |value| number(value, Unit::Inches, (0., 2348.), 0.1);
        let place = |value| number(value, Unit::Inches, (-2348., 2348.), 0.1);
        let middle = |r: &Rect| (r.x + r.w / 2., r.y + r.h / 2.);
        let mut crop = vec![
            row(What::Words, "Picture position", Control::Heading),
            row(What::ImageWidth, "Width", side(of(&|_, w| w.w))),
            row(What::ImageHeight, "Height", side(of(&|_, w| w.h))),
            row(
                What::ImageAcross,
                "Offset X",
                place(of(&|o, w| middle(w).0 - middle(o).0)),
            ),
            row(
                What::ImageDown,
                "Offset Y",
                place(of(&|o, w| middle(w).1 - middle(o).1)),
            ),
            row(What::Words, "Crop position", Control::Heading),
            row(What::CropWidth, "Width", side(of(&|o, _| o.w))),
            row(What::CropHeight, "Height", side(of(&|o, _| o.h))),
            row(What::CropLeft, "Left", place(of(&|o, _| o.x))),
            row(What::CropTop, "Top", place(of(&|o, _| o.y))),
        ];
        for row in &mut crop {
            row.enabled = boxes.is_some();
        }
        [
            ("Picture Corrections", corrections),
            ("Picture Color", color),
            ("Picture Transparency", transparency),
            ("Crop", crop),
        ]
        .map(|(title, rows)| Section { title, rows })
        .into()
    }

    pub(super) fn set_picture_format(&mut self, what: What, value: Value) -> bool {
        let v = match value {
            Value::Number(v) => v,
            Value::Press if what == What::ResetCorrections => 0.,
            _ => return false,
        };
        let share = v / 100.;
        match what {
            What::Brightness | What::Contrast | What::ResetCorrections => {
                let Some(now) = self.picture_fills().first().map(|f| light(f)) else {
                    return false;
                };
                let (bright, contrast) = match what {
                    What::Brightness => (share.clamp(-1., 1.), now.1),
                    What::Contrast => (now.0, share.clamp(-1., 1.)),
                    _ => (0., 0.),
                };
                self.edit_shapes(&[ShapeEdit::Light { bright, contrast }])
            }
            What::PictureTransparency => {
                self.edit_shapes(&[ShapeEdit::Transparency(share.clamp(0., 1.))])
            }
            _ => self.set_crop(what, (v * PIXELS) as f32),
        }
    }

    /// Moves or sizes the picture selected, or its image under it.
    fn set_crop(&mut self, what: What, v: f32) -> bool {
        let Some((mut own, mut whole)) = self.crop_boxes() else {
            return false;
        };
        let least = 1.;
        // The image is sized about its middle, the picture from its corner.
        let about = |r: &mut Rect, w: f32, h: f32| {
            (r.x, r.y) = (r.x + (r.w - w) / 2., r.y + (r.h - h) / 2.);
            (r.w, r.h) = (w, h);
        };
        match what {
            What::ImageWidth => {
                let h = whole.h;
                about(&mut whole, v.max(least), h);
            }
            What::ImageHeight => {
                let w = whole.w;
                about(&mut whole, w, v.max(least));
            }
            What::ImageAcross => whole.x = own.x + own.w / 2. + v - whole.w / 2.,
            What::ImageDown => whole.y = own.y + own.h / 2. + v - whole.h / 2.,
            What::CropWidth => own.w = v.max(least),
            What::CropHeight => own.h = v.max(least),
            What::CropLeft => own.x = v.max(0.),
            What::CropTop => own.y = v.max(0.),
            _ => return false,
        }
        let zoom = self.zoom();
        let sized = |r: Rect| Rect {
            x: r.x * zoom,
            y: r.y * zoom,
            w: r.w * zoom,
            h: r.h * zoom,
        };
        let ids = self.selected_drawings();
        let new = ids
            .first()
            .and_then(|id| self.cropped_picture(*id, sized(own), sized(whole)));
        self.put_pictures(new.into_iter().collect())
    }
}
