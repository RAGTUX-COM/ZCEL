//! What it takes to draw an SVG, found by going over its tree as resvg does.
//!
//! Each place here stands for one in resvg 0.46: `group` for `render_group`,
//! `path` for `fill_path` and `stroke_path`, and so on. A new version of
//! resvg is to be compared with it.

use resvg::usvg::filter::{EdgeMode, Filter, Kind, LightSource};
use resvg::usvg::{ClipPath, Group, Image, ImageKind, Mask, Node, Paint, Path, Pattern, Tree};
use tiny_skia::{IntRect, NonZeroRect, Rect, Transform};

use super::Images;
use crate::metafile::edge_work;
use crate::raster::{length_of, segments};

/// How far from the image a path may go, in pixels: tiny-skia reckons in so
/// few digits that far enough out it writes outside its image and panics.
const REACH: f32 = 1_000_000.;

/// About as many nanoseconds.
const WORK: f64 = 3e9;

/// The most bytes of images held at once: resvg makes one for each group
/// that is see-through, cut or filtered, in one another.
const ROOM: f64 = (1 << 29) as f64;

/// A page of resvg's: the image itself, or a layer over it.
#[derive(Clone, Copy)]
struct Page {
    width: u32,
    height: u32,
    /// What a layer is cut to, however large what is in it.
    most: IntRect,
}

impl Page {
    fn new(width: u32, height: u32) -> Option<Self> {
        let (w, h) = (width as i32, height as i32);
        let most = IntRect::from_xywh(-2 * w, -2 * h, 5 * width, 5 * height)?;
        Some(Self {
            width,
            height,
            most,
        })
    }

    fn area(self) -> f64 {
        f64::from(self.width) * f64::from(self.height)
    }

    /// How much of the page `on` can cover.
    fn meets(self, on: Rect) -> f64 {
        let side = |from: f32, to: f32, long: u32| (to.min(long as f32) - from.max(0.)).max(0.);
        let across = side(on.left(), on.right(), self.width);
        f64::from(across) * f64::from(side(on.top(), on.bottom(), self.height))
    }
}

struct Meter<'a> {
    images: &'a Images,
    work: f64,
    held: f64,
}

/// Whether `tree`, placed by `to`, may be drawn into an image of this size.
pub(super) fn fits(tree: &Tree, to: Transform, (w, h): (u32, u32), images: &Images) -> bool {
    let mut meter = Meter {
        images,
        work: 0.,
        held: 0.,
    };
    let page = Page::new(w, h);
    page.is_some_and(|page| {
        meter
            .layer(5. * page.area(), |m| m.nodes(tree.root(), to, page))
            .is_some()
    })
}

fn is_near(on: Rect) -> bool {
    [on.left(), on.top(), on.right(), on.bottom()]
        .iter()
        .all(|v| v.abs() <= REACH)
}

fn grown(on: Rect, by: f32) -> Option<Rect> {
    Rect::from_ltrb(
        on.left() - by,
        on.top() - by,
        on.right() + by,
        on.bottom() + by,
    )
}

/// `None` from any of these is too much, or too far.
impl Meter<'_> {
    fn spend(&mut self, work: f64) -> Option<()> {
        self.work += work;
        (self.work <= WORK).then_some(())
    }

    /// Goes on with so many bytes more held.
    fn layer(&mut self, bytes: f64, inside: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        self.held += bytes;
        if self.held > ROOM {
            return None;
        }
        self.spend(bytes)?;
        inside(self)?;
        self.held -= bytes;
        Some(())
    }

    fn nodes(&mut self, group: &Group, to: Transform, page: Page) -> Option<()> {
        for node in group.children() {
            self.spend(100.)?;
            match node {
                Node::Group(group) => self.group(group, to, page)?,
                Node::Path(path) => self.path(path, to, page, true)?,
                Node::Image(image) => self.image(image, to, page)?,
                Node::Text(text) => self.group(text.flattened(), to, page)?,
            }
        }
        Some(())
    }

    fn group(&mut self, group: &Group, to: Transform, page: Page) -> Option<()> {
        let to = to.pre_concat(group.transform());
        if !group.should_isolate() {
            return self.nodes(group, to, page);
        }
        let on = group.layer_bounding_box().transform(to)?;
        // A layer can be larger than what is near: it is cut.
        if !on.to_rect().left().is_finite() || on.left().abs().max(on.top().abs()) > 1e9 {
            return None;
        }
        if on.width().max(on.height()) > 1e9 {
            return None;
        }
        let on = if group.filters().is_empty() {
            let (x, y) = (on.x().floor() as i32 - 2, on.y().floor() as i32 - 2);
            let side = |v: f32| v.ceil() as u32 + 4;
            IntRect::from_xywh(x, y, side(on.width()), side(on.height()))?
        } else {
            on.to_int_rect()
        };
        let [left, top] = [
            on.left().max(page.most.left()),
            on.top().max(page.most.top()),
        ];
        let [right, foot] = [
            on.right().min(page.most.right()),
            on.bottom().min(page.most.bottom()),
        ];
        // Nothing of it is near the page: resvg passes over it.
        let Some(on) = IntRect::from_ltrb(left, top, right, foot) else {
            return Some(());
        };
        let to = Transform::from_translate(-on.x() as f32, -on.y() as f32).pre_concat(to);
        let layer = Page {
            width: on.width(),
            height: on.height(),
            most: page.most,
        };
        self.layer(4. * layer.area(), |m| {
            m.nodes(group, to, layer)?;
            for filter in group.filters() {
                m.filter(filter, to, layer)?;
            }
            if let Some(clip) = group.clip_path() {
                m.clip(clip, to, layer)?;
            }
            match group.mask() {
                Some(mask) => m.mask(mask, to, layer),
                None => Some(()),
            }
        })
    }

    fn clip(&mut self, clip: &ClipPath, to: Transform, page: Page) -> Option<()> {
        self.layer(5. * page.area(), |m| {
            m.spend(4. * page.area())?;
            m.clip_nodes(clip.root(), to.pre_concat(clip.transform()), page)?;
            clip.clip_path().map_or(Some(()), |c| m.clip(c, to, page))
        })
    }

    fn clip_nodes(&mut self, group: &Group, to: Transform, page: Page) -> Option<()> {
        for node in group.children() {
            self.spend(100.)?;
            match node {
                Node::Path(path) => self.path(path, to, page, false)?,
                Node::Text(text) => self.clip_nodes(text.flattened(), to, page)?,
                Node::Group(group) => {
                    let to = to.pre_concat(group.transform());
                    match group.clip_path() {
                        Some(clip) => self.layer(4. * page.area(), |m| {
                            m.clip_nodes(group, to, page)?;
                            m.clip(clip, to, page)
                        })?,
                        None => self.clip_nodes(group, to, page)?,
                    }
                }
                Node::Image(_) => {}
            }
        }
        Some(())
    }

    fn mask(&mut self, mask: &Mask, to: Transform, page: Page) -> Option<()> {
        self.layer(6. * page.area(), |m| {
            m.spend(8. * page.area())?;
            is_near(mask.rect().to_rect().transform(to)?).then_some(())?;
            m.nodes(mask.root(), to, page)?;
            mask.mask().map_or(Some(()), |k| m.mask(k, to, page))
        })
    }

    fn path(&mut self, path: &Path, to: Transform, page: Page, strokes: bool) -> Option<()> {
        if !path.is_visible() {
            return Some(());
        }
        let data = path.data();
        self.spend(20. * data.len() as f64)?;
        let on = data.bounds().transform(to)?;
        is_near(on).then_some(())?;
        let placed = data.clone().transform(to)?;
        let edges = edge_work(&placed, 0., page.height as f32) as f64;
        if let Some(fill) = path.fill() {
            let each = self.paint(fill.paint(), to, page)?;
            self.spend(each * page.meets(on) + 2. * edges + 500.)?;
        }
        let Some(stroke) = path.stroke().filter(|_| strokes) else {
            return Some(());
        };
        let (sx, sy) = to.get_scale();
        let scale = sx.max(sy);
        let half = stroke.width().get() * scale * 0.75;
        let outer = path.stroke_bounding_box().transform(to)?;
        is_near(grown(outer, 1.)?).then_some(())?;
        let on = grown(on, half + 1.)?;
        is_near(on).then_some(())?;
        // Each piece gets two sides and its ends or a corner, round ones in
        // several curves.
        let mut pieces = data.len() as f64;
        if let Some(dashes) = stroke.dasharray() {
            let every: f32 = dashes.iter().sum();
            let segments = segments(data);
            let count = length_of(&segments) / f64::from(every) * (dashes.len() as f64 / 2.);
            // tiny-skia measures each curve in up to so many parts.
            self.spend(20_000. * data.len() as f64)?;
            pieces += count;
        }
        if !pieces.is_finite() {
            return None;
        }
        let each = self.paint(stroke.paint(), to, page)?;
        self.layer(400. * pieces, |m| {
            m.spend(600. * pieces)?;
            m.spend(each * page.meets(on) + 6. * edges)?;
            // A dash or a corner crosses rows of its own.
            let rows = f64::from(2. * half + 2.).min(f64::from(page.height));
            m.spend(pieces * rows * 30.)
        })
    }

    /// What `paint` takes for a pixel.
    fn paint(&mut self, paint: &Paint, to: Transform, page: Page) -> Option<f64> {
        Some(match paint {
            Paint::Color(_) => 3.,
            Paint::LinearGradient(g) => 12. + g.stops().len() as f64,
            Paint::RadialGradient(g) => 20. + g.stops().len() as f64,
            Paint::Pattern(pattern) => {
                self.pattern(pattern, to, page)?;
                60.
            }
        })
    }

    fn pattern(&mut self, pattern: &Pattern, to: Transform, page: Page) -> Option<()> {
        let (sx, sy) = to.pre_concat(pattern.transform()).get_scale();
        let rect = pattern.rect();
        let side = |v: f32| v.round();
        let (w, h) = (side(rect.width() * sx), side(rect.height() * sy));
        if !(w >= 1. && h >= 1.) {
            return Some(());
        }
        if w.max(h) > REACH {
            return None;
        }
        let tile = Page {
            width: w as u32,
            height: h as u32,
            most: page.most,
        };
        self.layer(4. * tile.area(), |m| {
            m.nodes(pattern.root(), Transform::from_scale(sx, sy), tile)
        })
    }

    fn image(&mut self, image: &Image, to: Transform, page: Page) -> Option<()> {
        if !image.is_visible() {
            return Some(());
        }
        let kept = match image.kind() {
            ImageKind::SVG(tree) => {
                let own = Page::new(page.width, page.height)?;
                return self.layer(4. * page.area(), |m| {
                    m.spend(3. * page.area())?;
                    m.nodes(tree.root(), to, own)
                });
            }
            ImageKind::JPEG(d) | ImageKind::PNG(d) | ImageKind::GIF(d) | ImageKind::WEBP(d) => d,
        };
        // Those of no file are the letters of a font.
        let (w, h) = (image.size().width(), image.size().height());
        let own = f64::from(w) * f64::from(h);
        let pixels = self
            .images
            .get(&std::sync::Arc::as_ptr(kept).addr())
            .map_or(own, |p| *p as f64);
        let on = Rect::from_xywh(0., 0., w, h)?.transform(to)?;
        is_near(on).then_some(())?;
        self.layer(10. * pixels, |m| m.spend(60. * page.meets(on)))
    }

    fn filter(&mut self, filter: &Filter, to: Transform, page: Page) -> Option<()> {
        let place = |rect: NonZeroRect| {
            let on = rect.transform(to)?;
            is_near(on.to_rect()).then(|| on.to_int_rect())
        };
        let region = place(filter.rect())?;
        let (width, height) = (f64::from(region.width()), f64::from(region.height()));
        let area = width * height;
        // One of a light or of two inputs needs them all of one size, and the
        // layer may have been cut.
        let is_whole = (region.width(), region.height()) == (page.width, page.height);
        let (sx, sy) = to.get_scale();
        let first = area.max(page.area());
        // The result of each step is kept to the end.
        let results = 4. * area * filter.primitives().len() as f64;
        self.layer(results + 24. * first, |m| {
            for step in filter.primitives() {
                place(step.rect())?;
                let far = |x: f32, y: f32| (x * sx).abs().max((y * sy).abs()) > REACH;
                let each = match step.kind() {
                    Kind::Blend(_) | Kind::Composite(_) => 60.,
                    Kind::Flood(_) | Kind::Tile(_) => 60.,
                    Kind::ColorMatrix(_) | Kind::ComponentTransfer(_) => 60.,
                    Kind::Merge(merge) => 30. * (1. + merge.inputs().len() as f64),
                    Kind::Offset(offset) => {
                        if far(offset.dx(), offset.dy()) {
                            return None;
                        }
                        30.
                    }
                    Kind::GaussianBlur(blur) => {
                        if far(blur.std_dev_x().get(), blur.std_dev_y().get()) {
                            return None;
                        }
                        250.
                    }
                    Kind::DropShadow(shadow) => {
                        if far(shadow.dx(), shadow.dy())
                            || far(shadow.std_dev_x().get(), shadow.std_dev_y().get())
                        {
                            return None;
                        }
                        300.
                    }
                    Kind::ConvolveMatrix(convolve) => {
                        let matrix = convolve.matrix();
                        let (across, down) =
                            (f64::from(matrix.columns()), f64::from(matrix.rows()));
                        // To wrap round it goes a page at a time.
                        let round = match convolve.edge_mode() {
                            EdgeMode::Wrap => across / width + down / height,
                            _ => 0.,
                        };
                        60. + across * down * (12. + round)
                    }
                    Kind::Morphology(shape) => {
                        let side = |radius: f32, by: f32, most: f64| {
                            (2. * f64::from((radius * by).ceil())).min(most)
                        };
                        let across = side(shape.radius_x().get(), sx, width);
                        60. + 6. * across * side(shape.radius_y().get(), sy, height)
                    }
                    Kind::DisplacementMap(_) => {
                        is_whole.then_some(())?;
                        90.
                    }
                    Kind::Turbulence(noise) => 60. + 120. * f64::from(noise.num_octaves()),
                    Kind::DiffuseLighting(light) => {
                        is_whole.then_some(())?;
                        lit(light.light_source())
                    }
                    Kind::SpecularLighting(light) => {
                        is_whole.then_some(())?;
                        lit(light.light_source()) + 60.
                    }
                    Kind::Image(image) => {
                        let most = IntRect::from_xywh(0, 0, region.width(), region.height())?;
                        let layer = Page {
                            width: region.width(),
                            height: region.height(),
                            most,
                        };
                        let on = step.rect().transform(to)?.to_int_rect();
                        let to = Transform::from_row(sx, 0., 0., sy, on.x() as f32, on.y() as f32);
                        m.nodes(image.root(), to, layer)?;
                        30.
                    }
                };
                m.spend(each * first)?;
            }
            Some(())
        })
    }
}

fn lit(by: LightSource) -> f64 {
    match by {
        LightSource::DistantLight(_) => 60.,
        LightSource::PointLight(_) => 90.,
        LightSource::SpotLight(_) => 160.,
    }
}
