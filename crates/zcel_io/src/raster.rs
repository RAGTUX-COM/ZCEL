//! Shapes drawn into an image: the marks of `zcel_core::shape`, painted
//! with tiny-skia (which the window already builds for its icons) and the
//! outlines of the fonts printed pages are set in. The window shows shapes
//! this way, since GPUI has no turned text, no gradients of more than two
//! colours and no pictures cut to an outline; the PDF writer paints with
//! it only what PDF has no plain way to say.

use std::borrow::Cow;

use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Path, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};
use zcel_core::Picture;
use zcel_core::print::Font;
use zcel_core::shape::color::Rgba;
use zcel_core::shape::effect::Tint;
use zcel_core::shape::mark::{Affine, Cap, Join, Mark, Paint, Point, Segment, bounds};

use crate::pdf::FontBook;
use decodes::Decodes;

pub use adjust::with_effects;
pub(crate) use adjust::{Original, adjusted};
pub use guard::is_guarded;
pub use paper::{Device, Tile, page_tiles};
pub use smaller::{picture_color, smaller_picture};
pub use svg::{DrawnSvg, Fineness, draw_svg};

mod adjust;
mod decodes;
mod effects;
mod guard;
mod paper;
mod smaller;
mod svg;

/// The longest side of an image drawn, in pixels: a shape larger on screen
/// is drawn smaller and stretched.
const LONGEST: f64 = 4096.;

/// Marks drawn into an image.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    /// Where its left and top are, and how big it shows, in the pixels
    /// the marks are in.
    pub rect: [f64; 4],
    /// Red, green, blue and opacity, the colours not multiplied by it.
    pub rgba: Vec<u8>,
}

impl Raster {
    /// The image as a PNG file.
    pub fn png(self) -> Option<Vec<u8>> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(self.width, self.height, self.rgba)?
            .write_to(&mut out, image::ImageFormat::Png)
            .ok()?;
        Some(out.into_inner())
    }

    /// The image as a mark, where it was drawn; `None` for an empty one.
    pub fn mark(self) -> Option<Mark> {
        let [x, y, w, h] = self.rect;
        let picture = Picture::from_bytes(self.png()?, Some("png"))?;
        let sides = [x, y, x + w, y + h];
        Some(crate::range_picture::image(
            std::sync::Arc::new(picture),
            sides,
            sides,
        ))
    }

    /// The image as the window's renderer takes it: blue first.
    pub fn into_frame(mut self) -> image::Frame {
        for pixel in self.rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        image::Frame::new(
            image::RgbaImage::from_raw(self.width, self.height, self.rgba).unwrap_or_default(),
        )
    }
}

/// Draws `marks`, `scale` pixels to each of theirs, in an image as large
/// as they reach but not beyond `within` (left, top, right and bottom).
/// `None` when nothing of them shows there.
pub fn draw(
    marks: &[Mark],
    scale: f64,
    within: Option<[f64; 4]>,
    fonts: &FontBook,
) -> Option<Raster> {
    draw_with(marks, scale, within, fonts, &mut Decodes::of(marks))
}

/// [`draw`], with the pictures unpacked by `decodes`.
fn draw_with(
    marks: &[Mark],
    scale: f64,
    within: Option<[f64; 4]>,
    fonts: &FontBook,
    decodes: &mut Decodes,
) -> Option<Raster> {
    let [mut l, mut t, mut r, mut b] = bounds(marks)?;
    if let Some(within) = within {
        l = l.max(within[0]);
        t = t.max(within[1]);
        r = r.min(within[2]);
        b = b.min(within[3]);
    }
    if !(r > l || b > t) || ![l, t, r, b].iter().all(|v| v.is_finite()) || r < l || b < t {
        return None;
    }
    let longest = (r - l).max(b - t);
    let scale = scale.min(LONGEST / longest.max(1.));
    // Whole pixels, one spare on each side for the soft edges.
    let (left, top) = ((l * scale).floor() - 1., (t * scale).floor() - 1.);
    let width = ((r * scale).ceil() + 1. - left).max(1.) as u32;
    let height = ((b * scale).ceil() + 1. - top).max(1.) as u32;
    let mut canvas = Canvas {
        pixels: Pixmap::new(width, height)?,
        to_image: Affine::scale(scale, scale).then(Affine::translate(-left, -top)),
        scale,
        smooth: true,
        dots: ScreenDots::default(),
        decodes,
        fonts,
    };
    for mark in marks {
        canvas.draw(mark);
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for pixel in canvas.pixels.pixels() {
        let c = pixel.demultiply();
        rgba.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Some(Raster {
        width,
        height,
        rect: [
            left / scale,
            top / scale,
            f64::from(width) / scale,
            f64::from(height) / scale,
        ],
        rgba,
    })
}

/// Draws `marks` into a picture of exactly `size` pixels, `dots` dots to
/// each, on white if it is `opaque`.
pub fn picture(
    marks: &[Mark],
    dots: f64,
    size: (f32, f32),
    opaque: bool,
    fonts: &FontBook,
) -> Option<crate::RangePicture> {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    // The ground, which also holds the picture open where nothing is.
    let mut all = vec![Mark::Fill {
        path: vec![
            Segment::Move((0., 0.)),
            Segment::Line((w, 0.)),
            Segment::Line((w, h)),
            Segment::Line((0., h)),
            Segment::Close,
        ],
        paint: Paint::Solid(if opaque { Rgba::WHITE } else { Rgba::CLEAR }),
    }];
    all.extend_from_slice(marks);
    let raster = draw(&all, dots, Some([0., 0., w, h]), fonts)?;
    // Without the spare dot on each side.
    let image = image::RgbaImage::from_raw(raster.width, raster.height, raster.rgba)?;
    let (width, height) = (raster.width.checked_sub(2)?, raster.height.checked_sub(2)?);
    let image = image::imageops::crop_imm(&image, 1, 1, width, height).to_image();
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(crate::RangePicture {
        png: png.into_inner(),
        size,
    })
}

/// A picture as straight RGBA samples.
struct Samples {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

struct Canvas<'a> {
    pixels: Pixmap,
    /// From the marks' pixels to the image's.
    to_image: Affine,
    scale: f64,
    /// Whether edges are softened, as on a screen. A printer has dots
    /// enough without, and makes a grey edge a row of specks.
    smooth: bool,
    dots: ScreenDots,
    decodes: &'a mut Decodes,
    fonts: &'a FontBook,
}

/// The dots of patterns, which are pixels of a screen: how many of the
/// image's pixels each is, and where the image's first pixel is among those
/// of the whole, when it is a part.
#[derive(Clone, Copy)]
struct ScreenDots {
    size: f64,
    from: (f64, f64),
}

impl Default for ScreenDots {
    fn default() -> Self {
        Self {
            size: 1.,
            from: (0., 0.),
        }
    }
}

fn transform(map: Affine) -> Transform {
    Transform::from_row(
        map.a as f32,
        map.b as f32,
        map.c as f32,
        map.d as f32,
        map.e as f32,
        map.f as f32,
    )
}

/// `segments` as a path tiny-skia draws.
pub(crate) fn path(segments: &[Segment]) -> Option<Path> {
    let mut out = PathBuilder::new();
    let at = |p: Point| (p.0 as f32, p.1 as f32);
    for segment in segments {
        match *segment {
            Segment::Move(p) => out.move_to(at(p).0, at(p).1),
            Segment::Line(p) => out.line_to(at(p).0, at(p).1),
            Segment::Cubic(p, q, r) => {
                let (p, q, r) = (at(p), at(q), at(r));
                out.cubic_to(p.0, p.1, q.0, q.1, r.0, r.1);
            }
            Segment::Close => out.close(),
        }
    }
    out.finish()
}

/// How far from the page tiny-skia is let follow a path, in pixels. It cuts
/// longer lines to the page itself, but reckons in so few digits that far
/// enough out the pieces do not meet, and it then writes outside its image
/// and ends the program.
const REACH: f32 = 32_768.;

/// Whether `path`, placed by `to`, goes further than [`REACH`].
pub(crate) fn is_far(path: &Path, to: Transform) -> bool {
    let near = |v: f32| v.abs() <= REACH;
    let bounds = path.bounds().transform(to);
    !bounds.is_some_and(|b| [b.left(), b.top(), b.right(), b.bottom()].map(near) == [true; 4])
}

/// A path and its place as they can be given to tiny-skia for an image of
/// this size: every path from a file goes through here. One that goes far
/// is cut to the image and a little around it. `None` if nothing is left.
pub(crate) fn fillable(
    path: &Path,
    to: Transform,
    (width, height): (u32, u32),
) -> Option<(Cow<'_, Path>, Transform)> {
    if !is_far(path, to) {
        return Some((Cow::Borrowed(path), to));
    }
    let map = Affine {
        a: to.sx.into(),
        b: to.ky.into(),
        c: to.kx.into(),
        d: to.sy.into(),
        e: to.tx.into(),
        f: to.ty.into(),
    };
    const AROUND: f64 = 16.;
    let (right, foot) = (f64::from(width) + AROUND, f64::from(height) + AROUND);
    let mut out = PathBuilder::new();
    let mut finish = |figure: &mut Vec<Point>| {
        // Cut at one side after another; what lies past a side runs along
        // it, so that inside the image all is as it was.
        for (across, at, keep) in [
            (true, -AROUND, 1.),
            (true, right, -1.),
            (false, -AROUND, 1.),
            (false, foot, -1.),
        ] {
            let past = |p: Point| ((if across { p.0 } else { p.1 }) - at) * keep;
            let mut cut = Vec::with_capacity(figure.len() + 4);
            let mut from = figure.last().copied().unwrap_or_default();
            for &p in figure.iter() {
                let (a, b) = (past(from), past(p));
                if (a < 0.) != (b < 0.) {
                    let part = a / (a - b);
                    let on = |from: f64, to: f64| from + (to - from) * part;
                    cut.push(if across {
                        (at, on(from.1, p.1))
                    } else {
                        (on(from.0, p.0), at)
                    });
                }
                if b >= 0. {
                    cut.push(p);
                }
                from = p;
            }
            *figure = cut;
        }
        for (i, p) in figure.drain(..).enumerate() {
            let (x, y) = (p.0 as f32, p.1 as f32);
            if i == 0 {
                out.move_to(x, y);
            } else {
                out.line_to(x, y);
            }
        }
        out.close();
    };
    let mut figure: Vec<Point> = Vec::new();
    for segment in segments(path) {
        match segment {
            Segment::Move(p) => {
                finish(&mut figure);
                figure.push(map.apply(p));
            }
            Segment::Line(p) => figure.push(map.apply(p)),
            Segment::Cubic(p, q, r) => {
                let from = figure.last().copied().unwrap_or_default();
                let (p, q, r) = (map.apply(p), map.apply(q), map.apply(r));
                // Enough chords to stay within a tenth of a pixel, but
                // for curves of a size nobody draws.
                let bend = |a: Point, b: Point, c: Point| {
                    (a.0 - 2. * b.0 + c.0).hypot(a.1 - 2. * b.1 + c.1)
                };
                let bend = bend(from, p, q).max(bend(p, q, r));
                let chords = (8. * bend).sqrt().ceil().clamp(1., f64::from(CHORDS)) as u32;
                for i in 1..=chords {
                    let t = f64::from(i) / f64::from(chords);
                    let s = 1. - t;
                    let on = |a: f64, b: f64, c: f64, d: f64| {
                        s * s * s * a + 3. * s * s * t * b + 3. * s * t * t * c + t * t * t * d
                    };
                    figure.push((on(from.0, p.0, q.0, r.0), on(from.1, p.1, q.1, r.1)));
                }
            }
            // A figure is filled as if closed, and the next one starts
            // where this did.
            Segment::Close => {
                let start = figure.first().copied();
                finish(&mut figure);
                figure.extend(start);
            }
        }
    }
    finish(&mut figure);
    Some((Cow::Owned(out.finish()?), Transform::identity()))
}

/// The most lines a curve that goes far is drawn as.
pub(crate) const CHORDS: u32 = 1024;

/// A path of tiny-skia's as ours.
pub(crate) fn segments(path: &tiny_skia::Path) -> Vec<Segment> {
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

/// How long a path is, or a little more where it bends.
pub(crate) fn length_of(segments: &[Segment]) -> f64 {
    let mut now = (0., 0.);
    let mut sum = 0.;
    let far = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1);
    for s in segments {
        match *s {
            Segment::Move(p) => now = p,
            Segment::Line(p) => {
                sum += far(now, p);
                now = p;
            }
            Segment::Cubic(p, q, r) => {
                sum += far(now, p) + far(p, q) + far(q, r);
                now = r;
            }
            Segment::Close => {}
        }
    }
    sum
}

/// The widest line, in pixels, whose curves are followed to a part of a
/// pixel. Those of a wider one would be cut in thousands of pieces each.
const WIDEST: f64 = 65_536.;

/// The most dashes and gaps of one line; with more it is drawn whole. A line
/// all round the largest image has a twentieth of them.
const DASHES: f64 = 100_000.;

/// The outline of the line a stroke draws along `segments`.
pub(crate) fn outline(
    segments: &[Segment],
    width: f64,
    dash: &[f64],
    cap: Cap,
    join: Join,
    scale: f64,
) -> Option<Path> {
    outline_from(segments, width, (dash, 0.), cap, join, scale)
}

/// The same with the dashes started so far into their pattern.
pub(crate) fn outline_from(
    segments: &[Segment],
    width: f64,
    (dash, start): (&[f64], f64),
    cap: Cap,
    join: Join,
    scale: f64,
) -> Option<Path> {
    let mut path = path(segments)?;
    let scale = scale.min(WIDEST / width);
    let pattern: f64 = dash.iter().map(|d| d.max(0.01)).sum();
    if !dash.is_empty() && length_of(segments) * dash.len() as f64 / pattern <= DASHES {
        // A dash of no length still has its round ends.
        let lengths = dash.iter().map(|d| d.max(0.01) as f32).collect();
        if let Some(dash) = StrokeDash::new(lengths, start as f32) {
            path = path.dash(&dash, scale as f32)?;
        }
    }
    path.stroke(
        &Stroke {
            width: width as f32,
            // Where Excel's arrowheads and corners stop being pointed.
            miter_limit: 8.,
            line_cap: match cap {
                Cap::Flat => LineCap::Butt,
                Cap::Round => LineCap::Round,
                Cap::Square => LineCap::Square,
            },
            line_join: match join {
                Join::Round => LineJoin::Round,
                Join::Bevel => LineJoin::Bevel,
                Join::Miter => LineJoin::Miter,
            },
            dash: None,
        },
        scale as f32,
    )
}

fn solid(color: Rgba, smooth: bool) -> tiny_skia::Paint<'static> {
    let mut paint = tiny_skia::Paint::default();
    let part = |shift: u32| (color.rgb >> shift & 0xff) as u8;
    let alpha = (color.alpha.clamp(0., 1.) * 255.).round() as u8;
    paint.set_color_rgba8(part(16), part(8), part(0), alpha);
    paint.anti_alias = smooth;
    paint
}

impl Canvas<'_> {
    fn draw(&mut self, mark: &Mark) {
        match mark {
            Mark::Fill {
                path: segments,
                paint,
            } => {
                if let Some(path) = path(segments) {
                    self.fill(&path, paint);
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
                // No line is thinner than a pixel, as in Excel.
                let width = width.max(1. / self.scale);
                if let Some(path) = outline(path, width, dash, *cap, *join, self.scale) {
                    self.fill(&path, paint);
                }
            }
            Mark::Text {
                text,
                font,
                color,
                spacing,
                place,
                clip,
            } => self.text(text, font, *color, *spacing, *place, clip.as_ref()),
            Mark::Layer { marks, effect } => {
                if let Some(drawn) = draw_with(marks, self.scale, None, self.fonts, self.decodes) {
                    self.effect(drawn, effect);
                }
            }
        }
    }

    fn fill(&mut self, path: &Path, paint: &Paint) {
        let to_image = transform(self.to_image);
        let (width, height) = (self.pixels.width(), self.pixels.height());
        let Some((path, to_image)) = fillable(path, to_image, (width, height)) else {
            return;
        };
        if let Paint::Solid(color) = paint {
            self.pixels.fill_path(
                &path,
                &solid(*color, self.smooth),
                FillRule::Winding,
                to_image,
                None,
            );
            return;
        }
        let Some(mut mask) = Mask::new(width, height) else {
            return;
        };
        mask.fill_path(&path, FillRule::Winding, self.smooth, to_image);
        let Some(back) = self.to_image.inverse() else {
            return;
        };
        if let Paint::Picture {
            picture,
            to_image,
            tiled: false,
            alpha,
            tints,
        } = paint
            && picture.format.is_metafile()
        {
            self.metafile(picture, *to_image, (*alpha, tints), &mask);
            return;
        }
        let samples = match paint {
            Paint::Picture { picture, tints, .. } => {
                match self.decodes.samples(picture, tints, self.fonts) {
                    Some(samples) => Some(samples),
                    None => return,
                }
            }
            _ => None,
        };
        let pixels = self.pixels.data_mut();
        for (i, &cover) in mask.data().iter().enumerate() {
            if cover == 0 {
                continue;
            }
            let (x, y) = (i as u32 % width, i as u32 / width);
            let at = back.apply((f64::from(x) + 0.5, f64::from(y) + 0.5));
            let color = match (paint, &samples) {
                (
                    Paint::Picture {
                        to_image,
                        tiled,
                        alpha,
                        ..
                    },
                    Some(samples),
                ) => {
                    let mut color = samples.at(to_image, at, 1. / self.scale, *tiled);
                    color[3] *= *alpha;
                    color
                }
                (Paint::Pattern { .. }, _) => {
                    // Dots are pixels of the screen, whatever the zoom.
                    let ScreenDots { size, from } = self.dots;
                    let dot = |v: u32, from: f64| (f64::from(v) + from) / size;
                    straight(paint.color_at((dot(x, from.0), dot(y, from.1))))
                }
                _ => straight(paint.color_at(at)),
            };
            over(&mut pixels[i * 4..i * 4 + 4], color, cover);
        }
    }

    /// A metafile, drawn at the size it shows in and cut to `mask`. One
    /// that cannot be drawn leaves a thin frame where it would be.
    fn metafile(
        &mut self,
        picture: &Picture,
        to_picture: Affine,
        (alpha, tints): (f32, &[Tint]),
        mask: &Mask,
    ) {
        let (width, height) = (self.pixels.width(), self.pixels.height());
        let Some(place) = to_picture.inverse().map(|p| p.then(self.to_image)) else {
            return;
        };
        let dot = dot(self.scale);
        let Some(drawn) =
            crate::metafile::draw(&picture.bytes, place, (width, height), dot, self.fonts)
        else {
            let square = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|p| place.apply(p));
            let mut frame: Vec<Segment> = square.map(Segment::Line).to_vec();
            frame[0] = Segment::Move(square[0]);
            frame.push(Segment::Close);
            if let Some(line) = outline(&frame, 1., &[4., 3.], Cap::Flat, Join::Miter, 1.)
                && let Some((line, to_image)) =
                    fillable(&line, Transform::identity(), (width, height))
            {
                let paint = solid(Rgba::solid(0x80_8080), true);
                self.pixels
                    .fill_path(&line, &paint, FillRule::Winding, to_image, None);
            }
            return;
        };
        let pixels = self.pixels.data_mut().as_chunks_mut::<4>().0;
        for ((pixel, drawn), &cover) in pixels.iter_mut().zip(drawn).zip(mask.data()) {
            if drawn[3] == 0 || cover == 0 {
                continue;
            }
            let color = if tints.is_empty() {
                let whole = f32::from(drawn[3]);
                let part = |v: u8| f32::from(v) / whole;
                [part(drawn[0]), part(drawn[1]), part(drawn[2]), whole / 255.]
            } else {
                put_through(tints, unmultiplied(drawn)).map(|v| f32::from(v) / 255.)
            };
            over(
                pixel,
                [color[0], color[1], color[2], color[3] * alpha],
                cover,
            );
        }
    }

    fn text(
        &mut self,
        text: &str,
        font: &Font,
        color: Rgba,
        spacing: f64,
        place: Affine,
        clip: Option<&[Point; 4]>,
    ) {
        if color.alpha <= 0. {
            return;
        }
        let mask = clip.and_then(|corners| {
            let size = (self.pixels.width(), self.pixels.height());
            let mut mask = Mask::new(size.0, size.1)?;
            let mut around = PathBuilder::new();
            for (i, p) in corners.iter().enumerate() {
                if i == 0 {
                    around.move_to(p.0 as f32, p.1 as f32);
                } else {
                    around.line_to(p.0 as f32, p.1 as f32);
                }
            }
            around.close();
            let around = around.finish()?;
            if let Some((around, to)) = fillable(&around, transform(self.to_image), size) {
                mask.fill_path(&around, FillRule::Winding, self.smooth, to);
            }
            Some(mask)
        });
        let paint = solid(color, self.smooth);
        for glyph in glyphs(self.fonts, text, font, spacing) {
            let to_image = transform(glyph.place.then(place).then(self.to_image));
            let size = (self.pixels.width(), self.pixels.height());
            if let Some((path, to)) = fillable(&glyph.path, to_image, size) {
                self.pixels
                    .fill_path(&path, &paint, FillRule::Winding, to, mask.as_ref());
            }
        }
    }
}

/// A letter's outline in its font's units.
struct Glyph {
    path: Path,
    /// From its units to the line's plane, y going down.
    place: Affine,
}

/// Takes a letter's outline from its font.
struct Pen(PathBuilder);
impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// Which letter of a font to draw: by its number, as whoever shaped the
/// text found it, or by the character.
#[derive(Debug, Clone, Copy)]
pub enum Letter {
    Numbered(u32),
    Char(char),
}

/// The outline of one letter of `font` in pixels from its place on the
/// baseline, turned `degrees` clockwise, and the box it takes as left, top,
/// right and bottom. `None` when the letter has no outline, as a space has
/// none. A font without a bold or an italic face has its letters made
/// heavier or slanted, as on a page.
pub fn letter_outline(
    fonts: &FontBook,
    font: &Font,
    letter: Letter,
    degrees: f32,
) -> Option<(Vec<Segment>, [f32; 4])> {
    let glyph = match letter {
        Letter::Char(c) => glyphs(fonts, c.encode_utf8(&mut [0; 4]), font, 0.),
        Letter::Numbered(number) => {
            // How the font sets any letter tells which face it is.
            let mut run = fonts.runs("x", font);
            let mut run = run.pop()?;
            run.glyphs = vec![(u16::try_from(number).ok()?, 'x')];
            glyphs_of(fonts, vec![run], font, 0.)
        }
    }
    .pop()?;
    let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
    let turn = Affine {
        a: cos,
        b: sin,
        c: -sin,
        d: cos,
        e: 0.,
        f: 0.,
    };
    let path = glyph.place.then(turn).path(&segments(&glyph.path));
    let mut around = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let points = path.iter().flat_map(|segment| match *segment {
        Segment::Move(p) | Segment::Line(p) => vec![p],
        Segment::Cubic(a, b, p) => vec![a, b, p],
        Segment::Close => Vec::new(),
    });
    for (x, y) in points.map(|(x, y)| (x as f32, y as f32)) {
        around = [
            around[0].min(x),
            around[1].min(y),
            around[2].max(x),
            around[3].max(y),
        ];
    }
    (around[0] <= around[2]).then_some((path, around))
}

/// The outlines of a line of text from the origin on, as `fonts` sets it.
fn glyphs(fonts: &FontBook, text: &str, font: &Font, spacing: f64) -> Vec<Glyph> {
    glyphs_of(fonts, fonts.runs(text, font), font, spacing)
}

/// The outlines of `runs` of glyphs of `font`, one after the other.
fn glyphs_of(
    fonts: &FontBook,
    runs: Vec<crate::pdf::fonts::Run>,
    font: &Font,
    spacing: f64,
) -> Vec<Glyph> {
    let mut out = Vec::new();
    let mut x = 0.;
    for run in runs {
        let Some(index) = run.face else {
            x += f64::from(run.width) + spacing * run.glyphs.len() as f64;
            continue;
        };
        fonts.with_face(index, |face| {
            let Ok(shape) = ttf_parser::Face::parse(&face.data, face.index) else {
                return;
            };
            let k = f64::from(font.size / face.units);
            for &(id, _) in &run.glyphs {
                let id = ttf_parser::GlyphId(id);
                let mut pen = Pen(PathBuilder::new());
                shape.outline_glyph(id, &mut pen);
                let slant = if run.fake_italic { 0.2 } else { 0. };
                if let Some(mut path) = pen.0.finish() {
                    if run.fake_bold {
                        let stroke = Stroke {
                            width: face.units * 0.035,
                            ..Stroke::default()
                        };
                        if let Some(around) = path.stroke(&stroke, k as f32) {
                            let mut both = PathBuilder::new();
                            both.push_path(&path);
                            both.push_path(&around);
                            path = both.finish().unwrap_or(path);
                        }
                    }
                    out.push(Glyph {
                        path,
                        place: Affine {
                            a: k,
                            b: 0.,
                            c: slant * k,
                            d: -k,
                            e: x,
                            f: 0.,
                        },
                    });
                }
                x += f64::from(shape.glyph_hor_advance(id).unwrap_or(0)) * k + spacing;
            }
        });
    }
    out
}

/// The outlines of a line of text in its own plane, as one path.
pub(crate) fn letters(fonts: &FontBook, text: &str, font: &Font, spacing: f64) -> Vec<Segment> {
    glyphs(fonts, text, font, spacing)
        .iter()
        .flat_map(|glyph| glyph.place.path(&segments(&glyph.path)))
        .collect()
}

fn straight(color: Rgba) -> [f32; 4] {
    let part = |shift: u32| (color.rgb >> shift & 0xff) as f32 / 255.;
    [part(16), part(8), part(0), color.alpha]
}

/// Puts `color`, `cover` parts in 255 of it, over a pixel whose colours
/// are multiplied by its opacity.
fn over(pixel: &mut [u8], color: [f32; 4], cover: u8) {
    let alpha = color[3].clamp(0., 1.) * f32::from(cover) / 255.;
    for (i, under) in pixel.iter_mut().enumerate() {
        let part = if i == 3 { 1. } else { color[i] };
        let mixed = part * alpha + f32::from(*under) / 255. * (1. - alpha);
        *under = (mixed * 255.).round() as u8;
    }
    // Rounding never leaves a colour above its opacity.
    let most = pixel[3];
    pixel[..3].iter_mut().for_each(|p| *p = (*p).min(most));
}

/// `picture` with its colours put through `tints`, as a PNG.
pub(crate) fn tinted(picture: &Picture, tints: &[Tint], fonts: &FontBook) -> Option<Picture> {
    let samples = decode(picture, tints, fonts)?;
    let png = Raster {
        width: samples.width,
        height: samples.height,
        rect: [0.; 4],
        rgba: samples.rgba,
    }
    .png()?;
    Picture::from_bytes(png, None)
}

/// How many pixels a metafile's hatches and thinnest lines are made of, in
/// an image of so many pixels to a 96th of an inch: one on any screen, as
/// in Excel, and more on paper, where one would hardly be seen.
fn dot(scale: f64) -> f64 {
    (scale / 1.5).round().max(1.)
}

/// `pixel`, not multiplied by its alpha, put through `tints`.
fn put_through(tints: &[Tint], pixel: [u8; 4]) -> [u8; 4] {
    tints.iter().fold(pixel, |p, tint| tint.apply(p))
}

/// `pixel`, which is multiplied by its alpha, without that.
fn unmultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let part = |v: u8| (u32::from(v) * 255 / u32::from(a.max(1))).min(255) as u8;
    [part(r), part(g), part(b), a]
}

/// The most dots a picture is unpacked to. A camera's largest are within
/// it; a file of a thousand bytes can say it has many times as many, each
/// of which would take four bytes.
const MOST_DOTS: u64 = 120_000_000;

/// The dots of a picture that is not a metafile or an SVG; `None` for one
/// that cannot be read or says it is larger than any picture is.
pub(crate) fn unpacked(bytes: &[u8]) -> Option<image::DynamicImage> {
    let reader = || {
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()
    };
    // Its size first: unpacking it is what costs.
    let (width, height) = reader()?.into_dimensions().ok()?;
    if u64::from(width) * u64::from(height) > MOST_DOTS {
        return None;
    }
    reader()?.decode().ok()
}

/// How many dots [`decode`] makes of a picture; `None` for one it does not
/// read.
fn dots_of(picture: &Picture) -> Option<u64> {
    let (width, height) = if picture.format.is_metafile() {
        metafile_size(picture)
    } else {
        image::ImageReader::new(std::io::Cursor::new(&picture.bytes[..]))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?
    };
    let dots = u64::from(width) * u64::from(height);
    (dots <= MOST_DOTS).then_some(dots)
}

/// How many dots a picture has that the window can show, from what its file
/// says; `None` for one that cannot be read or says it has more than any.
pub fn picture_dots(picture: &Picture) -> Option<u64> {
    dots_of(picture)
}

/// The size a metafile is drawn at where its own is asked for.
fn metafile_size(picture: &Picture) -> (u32, u32) {
    let (width, height) = picture.pixel_size().unwrap_or((256, 256));
    (width.min(2048), height.min(2048))
}

/// The picture as the window shows it: turned as its camera was held, only
/// the first of several frames, and made smaller to have no more than
/// `most` dots. `None` for one that cannot be read, or that says it is
/// larger than any picture is.
pub fn shown_picture(picture: &Picture, most: u64) -> Option<Raster> {
    use image::ImageDecoder;
    let dots = dots_of(picture)?;
    let _room = Decodes::for_dots(dots);
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(&picture.bytes[..]))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    decoder.set_limits(image::Limits::default()).ok()?;
    let turned = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if dots > most {
        let scale = (most as f64 / dots as f64).sqrt();
        let side = |v: u32| ((f64::from(v) * scale) as u32).max(1);
        image = image.thumbnail_exact(side(image.width()), side(image.height()));
    }
    image.apply_orientation(turned);
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    Some(Raster {
        width,
        height,
        rect: [0., 0., f64::from(width), f64::from(height)],
        rgba: image.into_raw(),
    })
}

/// A picture's samples put through `tints`, those of a metafile at its own
/// size; an SVG has none.
fn decode(picture: &Picture, tints: &[Tint], fonts: &FontBook) -> Option<Samples> {
    if picture.format.is_metafile() {
        let (width, height) = metafile_size(picture);
        let place = Affine::scale(f64::from(width), f64::from(height));
        let drawn = crate::metafile::draw(&picture.bytes, place, (width, height), 1., fonts)?;
        let pixel = |p| put_through(tints, unmultiplied(p));
        return Some(Samples {
            width,
            height,
            rgba: drawn.into_iter().flat_map(pixel).collect(),
        });
    }
    let mut image = unpacked(&picture.bytes)?.into_rgba8();
    if !tints.is_empty() {
        for pixel in image.pixels_mut() {
            pixel.0 = put_through(tints, pixel.0);
        }
    }
    let (width, height) = image.dimensions();
    (width > 0 && height > 0).then(|| Samples {
        width,
        height,
        rgba: image.into_raw(),
    })
}

impl Samples {
    /// The colour around `at` in the plane `to_image` takes to the image,
    /// for a pixel `side` across there.
    fn at(&self, to_image: &Affine, at: Point, side: f64, tiled: bool) -> [f32; 4] {
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        // As many samples as the pixel covers, up to eight a side.
        let across = (to_image.a * w).hypot(to_image.b * h) * side;
        let down = (to_image.c * w).hypot(to_image.d * h) * side;
        let count = |v: f64| v.ceil().clamp(1., 8.) as u32;
        let (nx, ny) = (count(across), count(down));
        let mut sum = [0f32; 4];
        for j in 0..ny {
            for i in 0..nx {
                let shift = |i: u32, n: u32| ((f64::from(i) + 0.5) / f64::from(n) - 0.5) * side;
                let (u, v) = to_image.apply((at.0 + shift(i, nx), at.1 + shift(j, ny)));
                let color = self.sample(u * w - 0.5, v * h - 0.5, tiled);
                for (s, c) in sum.iter_mut().zip(color) {
                    *s += c;
                }
            }
        }
        let n = (nx * ny) as f32;
        let alpha = sum[3] / n;
        if alpha <= 0. {
            return [0.; 4];
        }
        [
            sum[0] / n / alpha,
            sum[1] / n / alpha,
            sum[2] / n / alpha,
            alpha,
        ]
    }

    /// Between the four samples around a place, multiplied by opacity.
    fn sample(&self, x: f64, y: f64, tiled: bool) -> [f32; 4] {
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        if !tiled && (x < -0.51 || y < -0.51 || x > w as f64 - 0.49 || y > h as f64 - 0.49) {
            return [0.; 4];
        }
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let pixel = |dx: i64, dy: i64| {
            let wrap = |v: i64, n: i64| {
                if tiled {
                    v.rem_euclid(n)
                } else {
                    v.clamp(0, n - 1)
                }
            };
            let (px, py) = (wrap(x0 as i64 + dx, w), wrap(y0 as i64 + dy, h));
            let at = ((py * w + px) * 4) as usize;
            let c = &self.rgba[at..at + 4];
            let alpha = f32::from(c[3]) / 255.;
            [
                f32::from(c[0]) / 255. * alpha,
                f32::from(c[1]) / 255. * alpha,
                f32::from(c[2]) / 255. * alpha,
                alpha,
            ]
        };
        let corners = [
            (pixel(0, 0), (1. - fx) * (1. - fy)),
            (pixel(1, 0), fx * (1. - fy)),
            (pixel(0, 1), (1. - fx) * fy),
            (pixel(1, 1), fx * fy),
        ];
        let mut out = [0f32; 4];
        for (color, share) in corners {
            for (o, c) in out.iter_mut().zip(color) {
                *o += c * share;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    /// A bitmap of one colour, `side` dots each way, in a thousand bytes:
    /// its lines are left out, which the format allows.
    pub(super) fn bare_bitmap(side: u32) -> Vec<u8> {
        let mut out = b"BM".to_vec();
        let start = 14 + 40 + 1024u32;
        out.extend((start + 2).to_le_bytes());
        out.extend([0; 4]);
        out.extend(start.to_le_bytes());
        out.extend(40u32.to_le_bytes());
        out.extend(side.to_le_bytes());
        out.extend(side.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(8u16.to_le_bytes());
        // Run-length encoded, two bytes of it.
        out.extend(1u32.to_le_bytes());
        out.extend(2u32.to_le_bytes());
        out.extend([0; 8]);
        out.extend(256u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend([0x40; 1024]);
        // The end of the bitmap.
        out.extend([0, 1]);
        out
    }

    /// A picture that says it is larger than any is, in a file that is
    /// small, is not unpacked: it would take a gigabyte.
    #[test]
    fn a_picture_of_too_many_dots_is_not_unpacked() {
        let small = super::unpacked(&bare_bitmap(4)).unwrap();
        assert_eq!((small.width(), small.height()), (4, 4));
        assert!(super::unpacked(&bare_bitmap(12_000)).is_none());
        assert!(super::unpacked(b"no picture").is_none());
    }

    use std::sync::Arc;

    use super::*;

    const RED: Paint = Paint::Solid(Rgba::solid(0xff0000));

    fn square(paint: Paint) -> Mark {
        Mark::Fill {
            path: vec![
                Segment::Move((10., 10.)),
                Segment::Line((20., 10.)),
                Segment::Line((20., 20.)),
                Segment::Line((10., 20.)),
                Segment::Close,
            ],
            paint,
        }
    }

    #[test]
    fn an_image_is_never_larger_than_it_may_be() {
        for (size, scale) in [(1e3, 1e6), (1e7, 300. / 72.), (1e15, 1.), (1e-9, 1.)] {
            let path = vec![
                Segment::Move((0., 0.)),
                Segment::Line((size, 0.)),
                Segment::Line((size, size)),
                Segment::Close,
            ];
            let mark = Mark::Fill { path, paint: RED };
            let made = draw(&[mark], scale, None, FontBook::system()).unwrap();
            let most = LONGEST as u32 + 2;
            assert!(made.width <= most && made.height <= most, "{size} {scale}");
        }
    }

    /// Curves and a pen as a damaged picture had them.
    #[test]
    fn a_pen_wider_than_any_page_makes_no_endless_outline() {
        let mut path = vec![Segment::Move((1.66e-7, 2.74e-5))];
        for _ in 0..20 {
            path.extend([
                Segment::Cubic((1.89e-7, 1.06e-6), (2.13e-7, 1.11e-7), (3.53e-7, 1.67e-7)),
                Segment::Cubic((2.02e-7, 2.2e-7), (7.46e-8, 3.02e-9), (3.41e-7, -2.11e-5)),
            ]);
        }
        let made = outline(&path, 779., &[], Cap::Flat, Join::Miter, 4.7e8);
        let steps = made.map_or(0, |line| line.len());
        assert!(steps < 20_000, "{steps}");
    }

    #[test]
    fn a_line_too_long_for_its_dashes_is_drawn_whole() {
        let line = |length: f64| {
            let path = [Segment::Move((0., 5.)), Segment::Line((length, 5.))];
            outline(&path, 1., &[4., 3.], Cap::Flat, Join::Miter, 1.)
        };
        assert!(line(700.).unwrap().len() > 400, "a hundred dashes");
        assert!(line(1e6).unwrap().len() < 20);
    }

    /// Lines as a damaged picture had them, which ended the program.
    #[test]
    fn a_path_that_goes_far_off_the_page_is_cut_to_it() {
        let far = [
            (-155716020.0, -646313100.0),
            (-154716000.0, -647313150.0),
            (175737310.0, 624803800.0),
            (-302603620.0, 1179194600.0),
            (-373788860.0, -428229660.0),
        ];
        let through = [
            (155716020.0, 646313200.0),
            (0.82088155, 48.21408),
            (351959420.0, -64696824.0),
            (351966100.0, -64545644.0),
            (6695.797, 151226.48),
            (-174730620.0, -625652540.0),
            (-173737310.0, -626803800.0),
            (1000000.0, -1000000.0),
            (156716020.0, 645313150.0),
        ];
        let mut marks = Vec::new();
        for figure in [&far[..], &through[..]] {
            for (i, &p) in figure.iter().enumerate() {
                marks.push(match i {
                    0 => Segment::Move(p),
                    _ => Segment::Line(p),
                });
            }
            marks.push(Segment::Close);
        }
        let made = path(&marks).unwrap();
        assert!(is_far(&made, Transform::identity()));
        let (cut, to) = fillable(&made, Transform::identity(), (202, 152)).unwrap();
        assert!(!is_far(&cut, to));
        let mut mask = Mask::new(202, 152).unwrap();
        mask.fill_path(&cut, FillRule::Winding, true, to);
        // And as a shape of a workbook's.
        let mark = Mark::Fill {
            path: marks,
            paint: RED,
        };
        draw(&[mark], 1., Some([0., 0., 200., 150.]), FontBook::system()).unwrap();
    }

    #[test]
    fn what_shows_of_a_far_path_is_what_showed_of_it() {
        let size = (100, 80);
        let covered = |p: &Path| {
            let (p, to) = fillable(p, Transform::identity(), size).unwrap();
            let mut mask = Mask::new(size.0, size.1).unwrap();
            mask.fill_path(&p, FillRule::EvenOdd, true, to);
            mask.data().to_vec()
        };
        // A ring round a hole, with one more figure that only goes far.
        let ring = |mut out: Vec<Segment>| {
            for r in [30., 15.] {
                let k = r * 0.5523;
                out.extend([
                    Segment::Move((50. + r, 40.)),
                    Segment::Cubic((50. + r, 40. + k), (50. + k, 40. + r), (50., 40. + r)),
                    Segment::Cubic((50. - k, 40. + r), (50. - r, 40. + k), (50. - r, 40.)),
                    Segment::Cubic((50. - r, 40. - k), (50. - k, 40. - r), (50., 40. - r)),
                    Segment::Cubic((50. + k, 40. - r), (50. + r, 40. - k), (50. + r, 40.)),
                    Segment::Close,
                ]);
            }
            path(&out).unwrap()
        };
        let near = covered(&ring(Vec::new()));
        let far = covered(&ring(vec![
            Segment::Move((-1e6, -50.)),
            Segment::Line((1e6, -50.)),
            Segment::Line((0., -1e6)),
            Segment::Close,
        ]));
        assert_eq!(near[40 * 100 + 50], 0, "the hole");
        assert_eq!(near[40 * 100 + 72], 255);
        let apart = near.iter().zip(&far).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(apart.unwrap() <= 40, "{apart:?}");
    }

    fn pixel(raster: &Raster, x: f64, y: f64) -> [u8; 4] {
        let k = f64::from(raster.width) / raster.rect[2];
        let (px, py) = (
            ((x - raster.rect[0]) * k) as usize,
            ((y - raster.rect[1]) * k) as usize,
        );
        let at = (py * raster.width as usize + px) * 4;
        raster.rgba[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn marks_are_drawn_where_they_are() {
        let fonts = FontBook::with_database(fontdb::Database::new());
        let raster = draw(&[square(RED)], 2., None, &fonts).unwrap();
        assert_eq!(raster.rect, [9.5, 9.5, 11., 11.]);
        assert_eq!(pixel(&raster, 15., 15.), [255, 0, 0, 255]);
        assert_eq!(pixel(&raster, 9.6, 15.), [0; 4]);
        let part = draw(&[square(RED)], 1., Some([0., 0., 15., 50.]), &fonts).unwrap();
        assert_eq!(part.width, 7);
        assert!(draw(&[square(RED)], 1., Some([30., 0., 50., 50.]), &fonts).is_none());
        // Nothing is drawn larger than an image can be.
        let huge = draw(&[square(RED)], 1e6, None, &fonts).unwrap();
        assert!(f64::from(huge.width) <= LONGEST + 3.);
    }

    #[test]
    fn a_picture_is_put_through_its_map_and_repeated() {
        // Two pixels: green, then blue half clear.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(2, 1, vec![0, 255, 0, 255, 0, 0, 255, 128])
            .unwrap()
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let picture = Arc::new(Picture::from_bytes(png.into_inner(), None).unwrap());
        let paint = |tiled| Paint::Picture {
            picture: picture.clone(),
            to_image: Affine::translate(-10., -10.).then(Affine::scale(0.2, 0.1)),
            tiled,
            alpha: 1.,
            tints: Arc::new([]),
        };
        let fonts = FontBook::with_database(fontdb::Database::new());
        let once = draw(&[square(paint(false))], 1., None, &fonts).unwrap();
        assert_eq!(pixel(&once, 10.5, 15.), [0, 255, 0, 255]);
        assert_eq!(pixel(&once, 14.5, 15.), [0, 0, 255, 128]);
        assert_eq!(pixel(&once, 18., 15.), [0; 4]);
        let tiled = draw(&[square(paint(true))], 1., None, &fonts).unwrap();
        let [_, green, _, _] = pixel(&tiled, 16.2, 15.);
        assert!(green > 230, "the first pixel again");
    }

    #[test]
    fn lines_are_dashed_and_no_thinner_than_a_pixel() {
        let line = |width, dash| Mark::Stroke {
            path: vec![Segment::Move((0., 5.5)), Segment::Line((40., 5.5))],
            paint: RED,
            width,
            dash,
            cap: Cap::Flat,
            join: Join::Round,
        };
        let fonts = FontBook::with_database(fontdb::Database::new());
        let thin = draw(&[line(0.1, vec![])], 1., None, &fonts).unwrap();
        assert_eq!(pixel(&thin, 20.5, 5.5), [255, 0, 0, 255]);
        let dashed = draw(&[line(1., vec![10., 10.])], 1., None, &fonts).unwrap();
        assert_eq!(pixel(&dashed, 5.5, 5.5), [255, 0, 0, 255]);
        assert_eq!(pixel(&dashed, 15.5, 5.5), [0; 4]);
    }
}
