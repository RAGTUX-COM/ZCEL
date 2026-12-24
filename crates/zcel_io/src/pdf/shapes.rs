//! Shapes in a PDF: their outlines, lines and text as PDF's own, in the
//! pixels the marks are in, y going down, by one change of coordinates.
//! What PDF has no plain way to say (a gradient, a pattern, a picture
//! repeated) goes in as an image cut to the outline.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use zcel_core::Picture;
use zcel_core::print::{Font, Rect};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::effect::Tint;
use zcel_core::shape::mark::{Affine, Cap, Join, Mark, Paint, Point, Segment, bounds};

use super::fonts::FontBook;
use super::images::{Data, Image};
use super::{FaceUse, num, rgb};

/// A picture and what its colours are put through.
type Tinted = (Arc<Picture>, Arc<[Tint]>);

/// What the pages of a document draw besides text, each kept once.
#[derive(Default)]
pub(super) struct Resources {
    /// Drawn as `/Im0` on.
    pub(super) pictures: Vec<Arc<Picture>>,
    /// Pictures whose colours are changed, with what they are after it.
    tinted: Vec<(Tinted, Arc<Picture>)>,
    /// Drawn as `/Sh0` on.
    pub(super) painted: Vec<Image>,
    /// Opacities in thousandths, set by `/GS500` and the like.
    pub(super) alphas: BTreeSet<u32>,
}

impl Resources {
    /// The number of `picture` among the document's.
    pub(super) fn picture(&mut self, picture: &Arc<Picture>) -> usize {
        match self.pictures.iter().position(|p| Arc::ptr_eq(p, picture)) {
            Some(index) => index,
            None => {
                self.pictures.push(Arc::clone(picture));
                self.pictures.len() - 1
            }
        }
    }

    /// The number of `picture` with its colours put through `tints`.
    fn tinted(&mut self, picture: &Arc<Picture>, tints: &Arc<[Tint]>) -> usize {
        if tints.is_empty() {
            return self.picture(picture);
        }
        let made = self
            .tinted
            .iter()
            .find(|((p, t), _)| Arc::ptr_eq(p, picture) && t == tints)
            .map(|(_, made)| made.clone());
        let made = made.unwrap_or_else(|| {
            let made =
                crate::raster::tinted(picture, tints).map_or_else(|| picture.clone(), Arc::new);
            self.tinted
                .push(((picture.clone(), tints.clone()), made.clone()));
            made
        });
        self.picture(&made)
    }

    /// Sets the opacity of what follows, if it is not whole.
    fn alpha(&mut self, out: &mut String, alpha: f32) {
        let alpha = (alpha.clamp(0., 1.) * 1000.).round() as u32;
        if alpha < 1000 {
            self.alphas.insert(alpha);
            let _ = write!(out, "/GS{alpha} gs ");
        }
    }
}

/// Where the marks of a shape go on a page.
pub(super) struct At {
    pub(super) origin: (f32, f32),
    pub(super) scale: f32,
    pub(super) clip: Rect,
    /// The page's height, PDF counting from its foot.
    pub(super) page: f32,
}

pub(super) fn draw(
    out: &mut String,
    marks: &[Mark],
    at: &At,
    fonts: &FontBook,
    used: &mut BTreeMap<usize, FaceUse>,
    resources: &mut Resources,
) {
    let (c, k) = (&at.clip, at.scale);
    let _ = writeln!(
        out,
        "q\n{} {} {} {} re W n\n{} 0 0 {} {} {} cm",
        num(c.x),
        num(at.page - c.y - c.h),
        num(c.w),
        num(c.h),
        fine(f64::from(k)),
        fine(f64::from(-k)),
        num(at.origin.0),
        num(at.page - at.origin.1),
    );
    for mark in marks {
        out.push_str("q ");
        match mark {
            Mark::Fill { path, paint } => {
                if let Paint::Solid(color) = paint {
                    resources.alpha(out, color.alpha);
                    let _ = write!(out, "{} rg ", rgb(color.rgb));
                    trace(out, path);
                    out.push_str("f ");
                } else {
                    trace(out, path);
                    out.push_str("W n ");
                    painted(out, path_box(path), paint, k, fonts, resources);
                }
            }
            Mark::Stroke {
                path,
                paint,
                width,
                dash,
                cap,
                join,
            } => {
                if let Paint::Solid(color) = paint {
                    resources.alpha(out, color.alpha);
                    let lengths: Vec<String> = dash.iter().map(|d| fine(*d)).collect();
                    let _ = write!(
                        out,
                        "{} RG {} w {} J {} j 8 M [{}] 0 d ",
                        rgb(color.rgb),
                        fine(*width),
                        match cap {
                            Cap::Flat => 0,
                            Cap::Round => 1,
                            Cap::Square => 2,
                        },
                        match join {
                            Join::Miter => 0,
                            Join::Round => 1,
                            Join::Bevel => 2,
                        },
                        lengths.join(" ")
                    );
                    trace(out, path);
                    out.push_str("S ");
                } else if let Some(line) =
                    crate::raster::outline(path, *width, dash, *cap, *join, 4.)
                {
                    let line = segments(&line);
                    trace(out, &line);
                    out.push_str("W n ");
                    painted(out, path_box(&line), paint, k, fonts, resources);
                }
            }
            Mark::Text {
                text,
                font,
                color,
                spacing,
                place,
                clip,
            } => {
                if let Some(corners) = clip {
                    trace(out, &around(corners));
                    out.push_str("W n ");
                }
                resources.alpha(out, color.alpha);
                set_text(out, (text, font, *color, *spacing), *place, fonts, used);
            }
            // PDF has no blur: what an effect makes goes in as an image.
            Mark::Layer { .. } => {
                let per_pixel = (f64::from(k) * 200. / 72.).max(1.);
                let mark = std::slice::from_ref(mark);
                if let Some(raster) = crate::raster::draw(mark, per_pixel, None, fonts) {
                    placed(out, &raster, resources);
                }
            }
        }
        out.push_str("Q\n");
    }
    out.push_str("Q\n");
}

/// A number with the places a matrix wants.
fn fine(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0. };
    let s = format!("{v:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_owned() }
}

fn matrix(m: &Affine) -> String {
    [m.a, m.b, m.c, m.d, m.e, m.f].map(fine).join(" ")
}

fn trace(out: &mut String, path: &[Segment]) {
    let p = |p: Point| format!("{} {}", num(p.0 as f32), num(p.1 as f32));
    for segment in path {
        let _ = match *segment {
            Segment::Move(a) => write!(out, "{} m ", p(a)),
            Segment::Line(a) => write!(out, "{} l ", p(a)),
            Segment::Cubic(a, b, c) => write!(out, "{} {} {} c ", p(a), p(b), p(c)),
            Segment::Close => write!(out, "h "),
        };
    }
}

fn around(corners: &[Point; 4]) -> [Segment; 5] {
    let [a, b, c, d] = *corners;
    [
        Segment::Move(a),
        Segment::Line(b),
        Segment::Line(c),
        Segment::Line(d),
        Segment::Close,
    ]
}

/// A path of tiny-skia's as ours.
fn segments(path: &tiny_skia::Path) -> Vec<Segment> {
    use tiny_skia::PathSegment;
    let at = |p: tiny_skia::Point| (f64::from(p.x), f64::from(p.y));
    let mut now = (0., 0.);
    path.segments()
        .map(|segment| match segment {
            PathSegment::MoveTo(p) => {
                now = at(p);
                Segment::Move(now)
            }
            PathSegment::LineTo(p) => {
                now = at(p);
                Segment::Line(now)
            }
            PathSegment::QuadTo(c, p) => {
                let (from, c, to) = (now, at(c), at(p));
                let toward = |p: Point| (p.0 + (c.0 - p.0) * 2. / 3., p.1 + (c.1 - p.1) * 2. / 3.);
                now = to;
                Segment::Cubic(toward(from), toward(to), to)
            }
            PathSegment::CubicTo(a, b, p) => {
                now = at(p);
                Segment::Cubic(at(a), at(b), now)
            }
            PathSegment::Close => Segment::Close,
        })
        .collect()
}

/// Left, top, right and bottom of a path.
fn path_box(path: &[Segment]) -> [f64; 4] {
    bounds(&[Mark::Fill {
        path: path.to_vec(),
        paint: Paint::Solid(Rgba::BLACK),
    }])
    .unwrap_or([0.; 4])
}

/// Paints the box `area` with what is not one colour; the outline it is
/// cut to is set already.
fn painted(
    out: &mut String,
    area: [f64; 4],
    paint: &Paint,
    scale: f32,
    fonts: &FontBook,
    resources: &mut Resources,
) {
    if let Paint::Picture {
        picture,
        to_image,
        tiled: false,
        alpha,
        tints,
    } = paint
    {
        let Some(from_image) = to_image.inverse() else {
            return;
        };
        // The image's own square has its foot at zero.
        let place = Affine::scale(1., -1.)
            .then(Affine::translate(0., 1.))
            .then(from_image);
        resources.alpha(out, *alpha);
        let index = resources.tinted(picture, tints);
        let _ = write!(out, "{} cm /Im{index} Do ", matrix(&place));
        return;
    }
    let [l, t, r, b] = area;
    let cover = Mark::Fill {
        path: around(&[(l, t), (r, t), (r, b), (l, b)]).to_vec(),
        paint: paint.clone(),
    };
    // A pattern's dots are a pixel each at every scale, as in Excel; the
    // rest is drawn at 200 to the inch.
    let per_pixel = match paint {
        Paint::Pattern { .. } => f64::from(scale) / 0.75,
        _ => (f64::from(scale) * 200. / 72.).max(1.),
    };
    if let Some(raster) = crate::raster::draw(&[cover], per_pixel, None, fonts) {
        placed(out, &raster, resources);
    }
}

/// Puts an image of marks where they are.
fn placed(out: &mut String, raster: &crate::raster::Raster, resources: &mut Resources) {
    let mut samples = Vec::with_capacity(raster.rgba.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(raster.rgba.len() / 4);
    for pixel in raster.rgba.as_chunks::<4>().0 {
        samples.extend_from_slice(&pixel[..3]);
        alpha.push(pixel[3]);
    }
    let [x, y, w, h] = raster.rect;
    let _ = write!(
        out,
        "{} 0 0 {} {} {} cm /Sh{} Do ",
        fine(w),
        fine(-h),
        fine(x),
        fine(y + h),
        resources.painted.len()
    );
    resources.painted.push(Image {
        width: raster.width,
        height: raster.height,
        space: "/DeviceRGB",
        data: Data::Raw(samples),
        alpha: alpha.iter().any(|a| *a < 255).then_some(alpha),
    });
}

/// Sets a piece of text from the origin of `place` on.
fn set_text(
    out: &mut String,
    (text, font, color, spacing): (&str, &Font, Rgba, f64),
    place: Affine,
    fonts: &FontBook,
    used: &mut BTreeMap<usize, FaceUse>,
) {
    let _ = write!(out, "BT {} rg {} Tc ", rgb(color.rgb), fine(spacing));
    let mut x = 0.;
    for run in fonts.runs(text, font) {
        let start = x;
        x += f64::from(run.width) + spacing * run.glyphs.len() as f64;
        let Some(face) = run.face else {
            continue;
        };
        let use_ = used.entry(face).or_default();
        let mut hex = String::with_capacity(run.glyphs.len() * 4);
        for &(gid, c) in &run.glyphs {
            use_.glyphs.insert(gid);
            use_.text.entry(gid).or_insert(c);
            let _ = write!(hex, "{gid:04X}");
        }
        if run.fake_bold {
            let width = num(font.size * 0.035);
            let _ = write!(out, "2 Tr {width} w {} RG ", rgb(color.rgb));
        } else {
            out.push_str("0 Tr ");
        }
        // Letters stand up from the baseline, where y goes down.
        let slant = if run.fake_italic { 0.2 } else { 0. };
        let letters = Affine {
            a: 1.,
            b: 0.,
            c: slant,
            d: -1.,
            e: start,
            f: 0.,
        };
        let _ = write!(
            out,
            "/F{face} {} Tf {} Tm <{hex}> Tj ",
            num(font.size),
            matrix(&letters.then(place))
        );
    }
    out.push_str("ET ");
}
