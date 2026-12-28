//! A picture of cells, for Copy as Picture and Paste Picture: what a
//! printed page would have of them, drawn into an image.

use zcel_core::print::{Geometry, Item, PageLayout, Rect, layout_range, range_points};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::mark::{Affine, Cap, Join, Mark, Paint, Point, Segment, bounds};
use zcel_core::{Book, CellRange, SheetId};

use crate::pdf::FontBook;
use crate::raster::{self, Raster};

/// The pixels at 100% to a point.
const PX: f64 = 96. / 72.;

/// The longest side of the cells a picture is made of, in pixels at 100%.
/// A longer one would have nothing in it that can be read.
const LONGEST: f32 = 16_384.;

/// A picture of cells or of drawings, and how large it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct RangePicture {
    pub png: Vec<u8>,
    /// In pixels at 100%.
    pub size: (f32, f32),
}

/// Draws `range` of `sheet`, `dots` dots to a pixel at 100%, as the screen
/// shows it, whose columns are as `screen` says, or as it prints without
/// it; with `opaque`, on white, else with nothing
/// where nothing is. A pixel wider and taller than the cells, which is the
/// line at their right and foot, as in Excel. `None` when the cells are all
/// hidden, or more than a picture can show.
pub fn picture_of_range(
    book: &Book,
    sheet: SheetId,
    range: CellRange,
    screen: Option<Geometry>,
    dots: f64,
    opaque: bool,
) -> Option<RangePicture> {
    LaidRange::of(book, sheet, range, screen)?.picture(dots, opaque)
}

/// What a picture of cells is drawn from, to tell whether one made before
/// is still what they look like.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidRange {
    page: PageLayout,
    as_shown: bool,
    /// In pixels at 100%, as [`RangePicture::size`].
    pub size: (f32, f32),
}

impl LaidRange {
    /// Lays out cells as [`picture_of_range`] draws them.
    pub fn of(
        book: &Book,
        sheet: SheetId,
        range: CellRange,
        screen: Option<Geometry>,
    ) -> Option<Self> {
        let as_shown = screen.is_some();
        let geometry = screen.unwrap_or(Geometry::WINDOWS);
        let (w, h) = range_points(book, sheet, range, &geometry);
        let (w, h) = (w * PX as f32, h * PX as f32);
        if w <= 0. || h <= 0. || w.max(h) > LONGEST {
            return None;
        }
        let fonts = FontBook::system();
        Some(Self {
            page: layout_range(book, sheet, range, as_shown, geometry, fonts),
            as_shown,
            size: (w.round() + 1., h.round() + 1.),
        })
    }

    pub fn picture(&self, dots: f64, opaque: bool) -> Option<RangePicture> {
        let fonts = FontBook::system();
        let marks = marks(&self.page, self.as_shown, dots, self.size, fonts);
        raster::picture(&marks, dots, self.size, opaque, fonts)
    }
}

/// Images drawn apart in one picture, where they stand to each other, the
/// last in front. `None` without any.
pub fn picture_of_rasters(
    drawn: Vec<Raster>,
    dots: f64,
    opaque: bool,
    fonts: &FontBook,
) -> Option<RangePicture> {
    let marks: Vec<Mark> = drawn.into_iter().filter_map(Raster::mark).collect();
    let [l, t, r, b] = bounds(&marks)?;
    let marks: Vec<Mark> = marks
        .into_iter()
        .map(|mark| match mark {
            Mark::Fill {
                path,
                paint:
                    Paint::Picture {
                        picture,
                        to_image,
                        tiled,
                        alpha,
                        tints,
                    },
            } => Mark::Fill {
                path: Affine::translate(-l, -t).path(&path),
                paint: Paint::Picture {
                    picture,
                    to_image: Affine::translate(l, t).then(to_image),
                    tiled,
                    alpha,
                    tints,
                },
            },
            other => other,
        })
        .collect();
    let size = ((r - l) as f32, (b - t) as f32);
    raster::picture(&marks, dots, size, opaque, fonts)
}

/// A rectangle in points as its sides in pixels: left, top, right, bottom.
fn sides(rect: &Rect) -> [f64; 4] {
    [rect.x, rect.y, rect.right(), rect.bottom()].map(|v| f64::from(v) * PX)
}

fn corners([l, t, r, b]: [f64; 4]) -> [Point; 4] {
    [(l, t), (r, t), (r, b), (l, b)]
}

fn solid(color: u32) -> Paint {
    Paint::Solid(Rgba::solid(color))
}

fn px((x, y): (f32, f32)) -> Point {
    (f64::from(x) * PX, f64::from(y) * PX)
}

/// What a laid-out range is drawn with, in pixels at 100%.
fn marks(
    page: &PageLayout,
    as_shown: bool,
    dots: f64,
    (width, height): (f32, f32),
    fonts: &FontBook,
) -> Vec<Mark> {
    let mut out = Vec::new();
    // Charts and sparklines are many shapes with one clip: drawn together
    // and cut off once.
    let mut group: (Option<Rect>, Vec<Mark>) = (None, Vec::new());
    let flush = |group: &mut (Option<Rect>, Vec<Mark>), out: &mut Vec<Mark>| {
        if let (Some(clip), marks) = std::mem::take(group) {
            let drawn = raster::draw(&marks, dots, Some(sides(&clip)), fonts);
            out.extend(drawn.and_then(Raster::mark));
        }
    };
    for item in &page.items {
        if let Item::Shape {
            points,
            closed,
            fill,
            stroke,
            clip,
        } = item
        {
            if group.0 != Some(*clip) {
                flush(&mut group, &mut out);
                group.0 = Some(*clip);
            }
            let path = path(points.iter().map(|&p| px(p)), *closed);
            if let Some(fill) = fill {
                group.1.push(Mark::Fill {
                    path: path.clone(),
                    paint: solid(*fill),
                });
            }
            if let Some((color, width)) = stroke {
                group.1.push(line(path, *color, *width, Vec::new()));
            }
            continue;
        }
        flush(&mut group, &mut out);
        match item {
            Item::Shape { .. } => {}
            Item::Fill { rect, color } => {
                let [l, t, mut r, mut b] = sides(rect);
                if as_shown {
                    // Over the gridlines at its right and foot too, which
                    // are the cell's own.
                    r = (r + 1.).min(f64::from(width));
                    b = (b + 1.).min(f64::from(height));
                }
                out.push(Mark::Fill {
                    path: path(corners([l, t, r, b]), true),
                    paint: solid(*color),
                });
            }
            Item::Line {
                from,
                to,
                width,
                color,
                dash,
            } => {
                // In the middle of the pixel that starts at the edge.
                let half = |p: (f32, f32)| (px(p).0 + 0.5, px(p).1 + 0.5);
                let dash = dash.pattern(*width).iter();
                let dash = dash.map(|d| f64::from(*d) * PX).collect();
                out.push(line(
                    path([half(*from), half(*to)], false),
                    *color,
                    *width,
                    dash,
                ));
            }
            Item::Text {
                x,
                baseline,
                text,
                font,
                color,
                clip,
            } => out.push(words(
                text,
                font,
                *color,
                (*x, *baseline),
                0.,
                clip.as_ref(),
            )),
            Item::Turned {
                x,
                baseline,
                text,
                font,
                color,
                clip,
                degrees,
                ..
            } => out.push(words(
                text,
                font,
                *color,
                (*x, *baseline),
                *degrees,
                Some(clip),
            )),
            Item::Image {
                rect,
                picture,
                clip,
            } => {
                let shown = rect.intersect(clip);
                if shown.w <= 0. || shown.h <= 0. {
                    continue;
                }
                out.push(image(picture.clone(), sides(rect), sides(&shown)));
            }
            Item::Drawn {
                marks,
                origin,
                scale,
                clip,
            } => {
                // The shape's own pixels, and how many of ours each is.
                let (origin, scale) = (px(*origin), f64::from(*scale) * PX);
                let [l, t, r, b] = sides(clip);
                let within = [
                    (l - origin.0) / scale,
                    (t - origin.1) / scale,
                    (r - origin.0) / scale,
                    (b - origin.1) / scale,
                ];
                let drawn = raster::draw(marks, dots * scale, Some(within), fonts);
                out.extend(drawn.and_then(|mut raster| {
                    let [x, y, w, h] = raster.rect;
                    raster.rect = [
                        origin.0 + x * scale,
                        origin.1 + y * scale,
                        w * scale,
                        h * scale,
                    ];
                    raster.mark()
                }));
            }
        }
    }
    flush(&mut group, &mut out);
    out
}

/// `picture` stretched over a box, showing in `shown` of it; both by their
/// sides.
pub(crate) fn image(
    picture: std::sync::Arc<zcel_core::Picture>,
    [l, t, r, b]: [f64; 4],
    shown: [f64; 4],
) -> Mark {
    Mark::Fill {
        path: path(corners(shown), true),
        paint: Paint::Picture {
            picture,
            to_image: Affine::translate(-l, -t).then(Affine::scale(1. / (r - l), 1. / (b - t))),
            tiled: false,
            alpha: 1.,
            tints: [].into(),
        },
    }
}

fn path(points: impl IntoIterator<Item = Point>, closed: bool) -> Vec<Segment> {
    let step = |(i, p): (usize, Point)| match i {
        0 => Segment::Move(p),
        _ => Segment::Line(p),
    };
    let steps = points.into_iter().enumerate().map(step);
    steps.chain(closed.then_some(Segment::Close)).collect()
}

fn line(path: Vec<Segment>, color: u32, width: f32, dash: Vec<f64>) -> Mark {
    Mark::Stroke {
        path,
        paint: solid(color),
        width: f64::from(width) * PX,
        dash,
        cap: Cap::Flat,
        join: Join::Miter,
    }
}

/// A line of text from a place in points, turned counter-clockwise.
fn words(
    text: &str,
    font: &zcel_core::print::Font,
    color: u32,
    at: (f32, f32),
    degrees: f32,
    clip: Option<&Rect>,
) -> Mark {
    let (x, y) = px(at);
    let mut font = font.clone();
    font.size *= PX as f32;
    Mark::Text {
        text: text.to_owned(),
        font,
        color: Rgba::solid(color),
        spacing: 0.,
        place: Affine::rotate(f64::from(-degrees)).then(Affine::translate(x, y)),
        clip: clip.map(|c| corners(sides(c))),
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{BorderStyle, Color, StylePatch};

    use super::*;

    const SCREEN: Geometry = Geometry::WINDOWS;

    fn cells(range: &str) -> CellRange {
        let (from, to) = range.split_once(':').unwrap_or((range, range));
        CellRange::new(from.parse().unwrap(), to.parse().unwrap())
    }

    /// The picture's size in dots and its dots' colours.
    fn dots(picture: &RangePicture) -> (u32, u32, impl Fn(u32, u32) -> [u8; 4] + use<>) {
        let image = image::load_from_memory(&picture.png).unwrap().to_rgba8();
        let (w, h) = image.dimensions();
        (w, h, move |x, y| image.get_pixel(x, y).0)
    }

    fn fill(book: &mut Book, range: &str, patch: StylePatch) {
        let sheet = book.first_sheet();
        book.set_style(sheet, cells(range), patch);
    }

    #[test]
    fn a_picture_of_cells_has_their_fills_lines_and_text() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let yellow = StylePatch {
            fill: Some(Some(Color::rgb(0xffff00))),
            ..Default::default()
        };
        fill(&mut book, "B2", yellow);
        let bordered = StylePatch {
            bottom: Some(Some(zcel_core::Border {
                style: BorderStyle::Medium,
                color: Some(Color::rgb(0xff0000)),
            })),
            ..Default::default()
        };
        fill(&mut book, "C3", bordered);
        book.set_input(sheet, "C2".parse().unwrap(), "WWW").unwrap();
        let range = cells("B2:C4");
        let take = |book: &Book, shown: bool, dots, opaque| {
            picture_of_range(book, sheet, range, shown.then_some(SCREEN), dots, opaque).unwrap()
        };
        // Two columns of 64 and three rows of 20, and the last lines.
        let screen = take(&book, true, 1., false);
        assert_eq!(screen.size, (129., 61.));
        let (w, h, at) = dots(&screen);
        assert_eq!((w, h), (129, 61));
        const GREY: [u8; 4] = [0xe0, 0xe0, 0xe0, 255];
        const YELLOW: [u8; 4] = [255, 255, 0, 255];
        // As in the metafile Excel makes: the filled cell covers the lines
        // round it, and nothing is where nothing is.
        for place in [(0, 0), (64, 10), (30, 20), (30, 10)] {
            assert_eq!(at(place.0, place.1), YELLOW, "{place:?}");
        }
        for place in [(0, 30), (100, 0), (128, 10), (30, 60)] {
            assert_eq!(at(place.0, place.1), GREY, "{place:?}");
        }
        assert_eq!(at(30, 30)[3], 0);
        assert_eq!(at(100, 40), [255, 0, 0, 255], "the border");
        let ink = |at: &dyn Fn(u32, u32) -> [u8; 4]| {
            (66..127).any(|x| (2..19).any(|y| at(x, y)[..3] == [0; 3] && at(x, y)[3] > 200))
        };
        assert!(ink(&at), "the text");
        // As a bitmap it stands on white, and is finer when asked.
        let (w, h, at) = dots(&take(&book, true, 2., true));
        assert_eq!((w, h), (258, 122));
        assert_eq!(at(60, 60), [255; 4]);
        // Printed, a sheet has gridlines only when its page setup says so.
        book.set_show_gridlines(sheet, false);
        let hidden = take(&book, true, 1., false);
        let printed = take(&book, false, 1., false);
        for picture in [&hidden, &printed] {
            assert_eq!(dots(picture).2(0, 30)[3], 0);
        }
        let mut setup = book.page_setup(sheet).clone();
        setup.gridlines = true;
        setup.black_and_white = true;
        book.set_page_setup(sheet, setup);
        let (.., at) = dots(&take(&book, false, 2., false));
        assert_eq!(at(1, 60)[..3], [0, 0, 0]);
        assert_eq!(at(60, 20)[3], 0, "no fills in black and white");
    }

    #[test]
    fn what_stands_over_the_cells_is_cut_off_at_their_edge() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let green = include_bytes!("../examples/data/dot.png").to_vec();
        let picture = zcel_core::Picture::from_bytes(green, None).unwrap();
        let marker = |col, row| zcel_core::Marker {
            col,
            row,
            ..Default::default()
        };
        let anchor = zcel_core::Anchor::TwoCell {
            from: marker(1, 1),
            to: marker(5, 5),
            follows: zcel_core::Follows::Move,
            size: None,
        };
        let kind = zcel_core::DrawingKind::picture(std::sync::Arc::new(picture));
        book.add_drawing(sheet, anchor, kind, None);
        let of = |range: &str| {
            let range = cells(range);
            picture_of_range(&book, sheet, range, Some(SCREEN), 1., true).unwrap()
        };
        let (w, _, at) = dots(&of("A1:C3"));
        assert_eq!(w, 193);
        assert_ne!(at(100, 40), [255; 4], "the picture");
        assert_eq!(at(30, 10), [255; 4]);
        let (.., at) = dots(&of("G1:H3"));
        assert_eq!(at(30, 30), [255; 4]);
        // Too many cells, and cells that are hidden, have no picture.
        let none = |range: &str| {
            let range = cells(range);
            picture_of_range(&book, sheet, range, Some(SCREEN), 1., true)
        };
        assert_eq!(none("A1:A100000"), None);
    }
}
