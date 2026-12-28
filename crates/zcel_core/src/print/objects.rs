//! What floats over the cells or sits inside them, on a printed page:
//! pictures, charts, shapes and sparklines, each placed by the cells it is
//! anchored to and cut off at the edge of the part of the page those
//! cells print in, so one that spans a page break shows partly on each.

use crate::chart::Face;
use std::sync::Arc;

use super::layout::{Font, Item, Measure, Rect, Region};
use super::paginate::{Geometry, col_points, row_points};
use crate::chart::{self, Align, Mark};
use crate::{
    Anchor, Book, CellRange, CellRef, DrawingKind, EMU_PER_PIXEL, Follows, Marker, SheetId,
};

/// Points to the pixel that drawings and charts are measured in.
const POINTS_PER_PIXEL: f32 = 0.75;
/// EMU to the point.
const EMU_PER_POINT: f32 = 12_700.;
/// The face chart text prints in.
const CHART_FONT: &str = "Calibri";

struct Placer<'a> {
    book: &'a Book,
    sheet: SheetId,
    geo: &'a Geometry,
    scale: f32,
    region: &'a Region,
}

impl Placer<'_> {
    /// How far line `to` starts from line `from` along an axis, in
    /// points before scaling; negative when it comes first.
    fn span(&self, from: u32, to: u32, size: &dyn Fn(u32) -> f32) -> f32 {
        if to >= from {
            (from..to).map(size).sum()
        } else {
            -(to..from).map(size).sum::<f32>()
        }
    }

    /// Where a point in the cells lands on the page, going by this
    /// region's first row and column, whether or not the point is in it.
    fn locate(&self, m: Marker) -> Option<(f32, f32)> {
        let (c0, r0) = (self.region.cols.first()?, self.region.rows.first()?);
        let col = |c: u32| col_points(self.book, self.sheet, c, self.geo);
        let row = |r: u32| row_points(self.book, self.sheet, r, self.geo);
        // An offset is a share of its cell as Excel measures the cell.
        let chars = self.book.col_width(self.sheet, m.col);
        let cell_px = chars.map_or(64., |c| (c * 7.).round()).max(1.);
        let row_px = (self.book.row_points(self.sheet, m.row) * 96. / 72.).max(1.);
        let share = |emu: i64, of: f32| (emu as f32 / EMU_PER_PIXEL as f32 / of).clamp(0., 1.);
        Some((
            c0.1 + self.scale
                * (self.span(c0.0, m.col, &col) + share(m.col_off, cell_px) * col(m.col)),
            r0.1 + self.scale
                * (self.span(r0.0, m.row, &row) + share(m.row_off, row_px) * row(m.row)),
        ))
    }

    /// Where an anchor puts its drawing on the page.
    fn rect(&self, anchor: &Anchor) -> Option<Rect> {
        let sized = |(x, y): (f32, f32), size: (i64, i64)| Rect {
            x,
            y,
            w: size.0 as f32 / EMU_PER_POINT * self.scale,
            h: size.1 as f32 / EMU_PER_POINT * self.scale,
        };
        Some(match *anchor {
            Anchor::TwoCell {
                from,
                size: Some(size),
                follows: Follows::Move,
                ..
            } => sized(self.locate(from)?, size),
            Anchor::TwoCell { from, to, .. } => {
                let (x, y) = self.locate(from)?;
                let (right, bottom) = self.locate(to)?;
                Rect {
                    x,
                    y,
                    w: (right - x).max(0.),
                    h: (bottom - y).max(0.),
                }
            }
            Anchor::OneCell { from, size } => sized(self.locate(from)?, size),
            Anchor::Absolute { pos, size } => {
                let (x, y) = self.locate(Marker::default())?;
                sized(
                    (
                        x + pos.0 as f32 / EMU_PER_POINT * self.scale,
                        y + pos.1 as f32 / EMU_PER_POINT * self.scale,
                    ),
                    size,
                )
            }
        })
    }
}

/// Whether two rectangles share any area.
fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Marks laid out in pixels, as items on the page: `origin` is where
/// their top-left corner goes and `k` the points to a pixel.
fn marks_to_items(
    marks: &[Mark],
    origin: (f32, f32),
    k: f32,
    clip: Rect,
    measure: &dyn Measure,
    items: &mut Vec<Item>,
) {
    let at = |x: f32, y: f32| (origin.0 + x * k, origin.1 + y * k);
    let underline = |mark: &Mark, width: f32, size: f32, color: u32, items: &mut Vec<Item>| {
        if let Some(ends) = mark.underline(width) {
            items.push(Item::Shape {
                points: ends.iter().map(|(x, y)| at(*x, *y)).collect(),
                closed: false,
                fill: None,
                stroke: Some((color, (size / 14.).max(1.) * k)),
                clip,
            });
        }
    };
    for mark in marks {
        match mark {
            Mark::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
            } => items.push(Item::Shape {
                points: vec![at(*x, *y), at(x + w, *y), at(x + w, y + h), at(*x, y + h)],
                closed: true,
                fill: *fill,
                stroke: stroke.map(|(color, width)| (color, width * k)),
                clip,
            }),
            Mark::Line {
                points,
                color,
                width,
            } => items.push(Item::Shape {
                points: points.iter().map(|(x, y)| at(*x, *y)).collect(),
                closed: false,
                fill: None,
                stroke: Some((*color, width * k)),
                clip,
            }),
            Mark::Polygon { points, fill } => items.push(Item::Shape {
                points: points.iter().map(|(x, y)| at(*x, *y)).collect(),
                closed: true,
                fill: Some(*fill),
                stroke: None,
                clip,
            }),
            Mark::Text {
                x,
                y,
                text,
                size,
                face,
                color,
                align,
            } => {
                let font = chart_font(size * k, *face);
                let width = measure.width(text, &font);
                underline(mark, width / k, *size, *color, items);
                let (px, py) = at(*x, *y);
                let left = match align {
                    Align::Start => px,
                    Align::Center => px - width / 2.,
                    Align::End => px - width,
                };
                // The mark's line is 1.3 of its size, the text set in its
                // middle.
                let line = size * k * 1.3;
                let (ascent, descent) = (measure.ascent(&font), measure.descent(&font));
                items.push(Item::Text {
                    x: left,
                    baseline: py + (line - ascent - descent) / 2. + ascent,
                    text: text.clone(),
                    font,
                    color: *color,
                    clip: Some(clip),
                });
            }
            Mark::Turned {
                x,
                y,
                text,
                size,
                face,
                color,
                degrees,
            } => {
                let font = chart_font(size * k, *face);
                let width = measure.width(text, &font);
                underline(mark, width / k, *size, *color, items);
                let (ascent, descent) = (measure.ascent(&font), measure.descent(&font));
                let (sin, cos) = degrees.to_radians().sin_cos();
                let (mx, my) = at(*x, *y);
                // From the middle back to where the line starts, and down
                // to its baseline.
                let below = (ascent - descent) / 2.;
                let (wide, high) = (
                    width * cos.abs() + (ascent + descent) * sin.abs(),
                    width * sin.abs() + (ascent + descent) * cos.abs(),
                );
                items.push(Item::Turned {
                    x: mx - cos * width / 2. - sin * below,
                    baseline: my - sin * width / 2. + cos * below,
                    text: text.clone(),
                    font,
                    color: *color,
                    clip,
                    degrees: -degrees,
                    bounds: Rect {
                        x: mx - wide / 2.,
                        y: my - high / 2.,
                        w: wide,
                        h: high,
                    },
                });
            }
        }
    }
}

/// The font of a chart's text of `face`, `size` points large.
fn chart_font(size: f32, face: chart::look::Face) -> Font {
    Font {
        family: face.family.map_or(CHART_FONT, |f| f.name()).to_owned(),
        size,
        bold: face.bold,
        italic: face.italic,
    }
}

/// Adds a chart sheet's chart to its page, filling `page`, the part of
/// the paper within the margins, as Excel prints one.
pub(super) fn chart_sheet(
    book: &Book,
    sheet: SheetId,
    page: Rect,
    measure: &dyn Measure,
    items: &mut Vec<Item>,
) {
    if let Some(DrawingKind::Chart(chart)) = book.sheet_chart(sheet).map(|d| &d.kind) {
        chart_items(
            book,
            sheet,
            chart,
            page,
            POINTS_PER_PIXEL,
            page,
            measure,
            items,
        );
    }
}

/// Adds `chart` laid out in `rect`, `k` points to the pixel, cut off at
/// `clip`.
#[allow(clippy::too_many_arguments)]
fn chart_items(
    book: &Book,
    sheet: SheetId,
    chart: &chart::Chart,
    rect: Rect,
    k: f32,
    clip: Rect,
    measure: &dyn Measure,
    items: &mut Vec<Item>,
) {
    let data = book.chart_data(sheet, chart);
    let text = |text: &str, size: f32, face: Face| {
        let font = chart_font(size * POINTS_PER_PIXEL, face);
        measure.width(text, &font) / POINTS_PER_PIXEL
    };
    let marks = chart::layout(chart, &data, (rect.w / k, rect.h / k), &text);
    marks_to_items(&marks, (rect.x, rect.y), k, clip, measure, items);
}

/// Adds the sheet's sparklines and drawings to a page whose regions are
/// laid out. `room` is how far right and down a shape may reach past the
/// last cells: the page's edge where the sheet ends on it.
pub(super) fn objects(
    book: &Book,
    sheet: SheetId,
    (regions, room): (&[Region], (f32, f32)),
    scale: f32,
    geo: &Geometry,
    measure: &dyn Measure,
    items: &mut Vec<Item>,
) {
    let k = POINTS_PER_PIXEL * scale;
    // Sparklines, in the cells that print.
    if let Some(sparklines) = book.sparklines(sheet).filter(|s| !s.is_empty()) {
        for region in regions {
            let (Some(r0), Some(r1), Some(c0), Some(c1)) = (
                region.rows.first(),
                region.rows.last(),
                region.cols.first(),
                region.cols.last(),
            ) else {
                continue;
            };
            let shown = CellRange::new(CellRef::new(r0.0, c0.0), CellRef::new(r1.0, c1.0));
            for (group, sparkline) in sparklines.in_range(shown) {
                let Some(cell) = region.cover(CellRange::single(sparkline.at)) else {
                    continue;
                };
                let (Some(col), Some(row)) = (
                    region.cols.iter().find(|c| c.0 == sparkline.at.col),
                    region.rows.iter().find(|r| r.0 == sparkline.at.row),
                ) else {
                    continue;
                };
                let values = book.sparkline_values(sheet, group, sparkline);
                let dates = book.sparkline_dates(sheet, group);
                let shared = book.sparkline_group_range(sheet, group);
                let marks = crate::sparkline_layout(
                    group,
                    &values,
                    dates.as_deref(),
                    shared,
                    (col.2 / k, row.2 / k),
                );
                marks_to_items(&marks, (col.1, row.1), k, cell, measure, items);
            }
        }
    }
    // Drawings, back to front, in every part of the page they reach.
    for drawing in book.drawings(sheet) {
        let prints = match &drawing.kind {
            DrawingKind::Control(control) => control.prints,
            _ => drawing.rules.prints,
        };
        if !prints {
            continue;
        }
        for region in regions {
            let placer = Placer {
                book,
                sheet,
                geo,
                scale,
                region,
            };
            // A drawing that starts well past this part, or ends before
            // it, is not worth measuring up to.
            let (Some(first), Some(last)) = (region.rows.first(), region.rows.last()) else {
                continue;
            };
            if let Anchor::TwoCell { from, to, .. } = drawing.anchor
                && (from.row > last.0 || (to.row < first.0 && to.row >= from.row))
            {
                continue;
            }
            let Some(rect) = placer.rect(&drawing.anchor) else {
                continue;
            };
            // A line across or down has a box with no height or width, and
            // a turned shape reaches out of its box.
            if drawing.kind.has_marks() {
                let clip = Rect {
                    w: (room.0 - region.clip.x).max(region.clip.w),
                    h: (room.1 - region.clip.y).max(region.clip.h),
                    ..region.clip
                };
                let size = (f64::from(rect.w / k), f64::from(rect.h / k));
                let marks = book
                    .drawing_marks(sheet, drawing, size, measure)
                    .unwrap_or_default();
                let shows = crate::shape::mark::bounds(&marks).is_some_and(|[l, t, r, b]| {
                    let at = |v: f64, from: f32| from + v as f32 * k;
                    let (x, y) = (at(l, rect.x), at(t, rect.y));
                    overlap(
                        &Rect {
                            x,
                            y,
                            w: at(r, rect.x) - x,
                            h: at(b, rect.y) - y,
                        },
                        &clip,
                    )
                });
                if shows {
                    items.push(Item::Drawn {
                        marks: marks.into(),
                        origin: (rect.x, rect.y),
                        scale: k,
                        clip,
                    });
                }
                continue;
            }
            if rect.w <= 0. || rect.h <= 0. || !overlap(&rect, &region.clip) {
                continue;
            }
            match &drawing.kind {
                DrawingKind::Picture(object) => {
                    items.extend(object.plain_picture().map(|picture| Item::Image {
                        rect,
                        picture: Arc::clone(picture),
                        clip: region.clip,
                    }));
                }
                DrawingKind::Chart(c) => {
                    chart_items(book, sheet, c, rect, k, region.clip, measure, items);
                }
                DrawingKind::Slicer(slicer) => {
                    let text = |text: &str, size: f32, face: Face| {
                        let font = chart_font(size * POINTS_PER_PIXEL, face);
                        measure.width(text, &font) / POINTS_PER_PIXEL
                    };
                    let shown = book.slicer_items(&slicer.cache, &[]);
                    let look = crate::slicer_look(slicer.style.as_deref(), book.theme());
                    let size = (rect.w / k, rect.h / k);
                    let marks = crate::slicer_marks(slicer, &shown, &look, size, &text);
                    marks_to_items(&marks, (rect.x, rect.y), k, region.clip, measure, items);
                }
                // A linked picture whose file is not there prints as the
                // box Excel shows for it.
                DrawingKind::Other(kind) if &**kind == "pic" => {
                    let (r, b) = (rect.x + rect.w, rect.y + rect.h);
                    items.push(Item::Shape {
                        points: vec![(rect.x, rect.y), (r, rect.y), (r, b), (rect.x, b)],
                        closed: true,
                        fill: Some(0x00FF_FFFF),
                        stroke: Some((0x0080_8080, k)),
                        clip: region.clip,
                    });
                }
                DrawingKind::Timeline(timeline) => {
                    let Some(shown) = book.timeline_shown(&timeline.cache) else {
                        continue;
                    };
                    let text = |text: &str, size: f32, face: Face| {
                        let font = chart_font(size * POINTS_PER_PIXEL, face);
                        measure.width(text, &font) / POINTS_PER_PIXEL
                    };
                    let look = crate::timeline_look(timeline.style.as_deref(), book.theme());
                    let size = (rect.w / k, rect.h / k);
                    let marks = crate::timeline_marks(timeline, &shown, &look, size, &text);
                    // What does not fit in its height is cut off.
                    let bottom = (rect.y + rect.h + k).min(region.clip.y + region.clip.h);
                    let clip = Rect {
                        h: (bottom - region.clip.y).max(0.),
                        ..region.clip
                    };
                    marks_to_items(&marks, (rect.x, rect.y), k, clip, measure, items);
                }
                DrawingKind::Shape(_)
                | DrawingKind::Diagram(_)
                | DrawingKind::Control(_)
                | DrawingKind::Embedded(_)
                | DrawingKind::Signature(_)
                | DrawingKind::Other(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::{ApproxMeasure, layout_page};
    use super::super::paginate::paginate;
    use super::super::{HeaderContext, PageSetup};
    use super::*;
    use crate::chart::{Chart, Plot, PlotKind, Series, Source};
    use crate::{Picture, Sparkline, SparklineGroup, SparklineKind};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn pages(book: &Book) -> Vec<Vec<Item>> {
        let sheet = book.first_sheet();
        let setup = PageSetup::default();
        let pagination = paginate(book, sheet, &setup);
        (0..pagination.pages.len())
            .map(|i| {
                layout_page(
                    book,
                    sheet,
                    &setup,
                    &pagination,
                    i,
                    &ApproxMeasure,
                    &HeaderContext::default(),
                )
                .items
            })
            .collect()
    }

    fn picture() -> Arc<Picture> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend([0, 0, 0, 3, 0, 0, 0, 2]);
        Arc::new(Picture::from_bytes(bytes, None).unwrap())
    }

    #[test]
    fn a_picture_prints_where_its_cells_do() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "x").unwrap();
        book.set_input(sheet, at("D8"), "y").unwrap();
        // 96 by 48 pixels with its corner at C3: 72 by 36 points.
        book.add_drawing(
            sheet,
            Anchor::OneCell {
                from: Marker::new(2, 0, 2, 0),
                size: (96 * EMU_PER_PIXEL, 48 * EMU_PER_PIXEL),
            },
            DrawingKind::picture(picture()),
            None,
        );
        let pages = pages(&book);
        let images: Vec<&Rect> = pages[0]
            .iter()
            .filter_map(|i| match i {
                Item::Image { rect, .. } => Some(rect),
                _ => None,
            })
            .collect();
        assert_eq!(images.len(), 1);
        let rect = images[0];
        assert!((rect.w - 72.).abs() < 0.01 && (rect.h - 36.).abs() < 0.01);
        // Left margin 0.7 in, two default columns of 48 pt; top margin
        // 0.75 in, two rows of 15 pt.
        assert!((rect.x - (0.7 * 72. + 96.)).abs() < 0.01, "{rect:?}");
        assert!((rect.y - (0.75 * 72. + 30.)).abs() < 0.01, "{rect:?}");
    }

    #[test]
    fn a_signature_line_prints_its_signer_unless_it_is_not_to() {
        use crate::signature::{SignatureLine, SignatureSetup};
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "x").unwrap();
        let setup = SignatureSetup {
            signer: "Ada Example".to_owned(),
            ..SignatureSetup::default()
        };
        let anchor = Anchor::OneCell {
            from: Marker::new(1, 0, 1, 0),
            size: (256 * EMU_PER_PIXEL, 128 * EMU_PER_PIXEL),
        };
        let kind = DrawingKind::Signature(Arc::new(SignatureLine::new(setup)));
        let id = book.add_drawing(sheet, anchor, kind, None).unwrap();
        let said = |book: &Book| {
            let marks = pages(book)[0].clone().into_iter().find_map(|i| match i {
                Item::Drawn { marks, .. } => Some(marks),
                _ => None,
            })?;
            let is_signer = |m: &crate::shape::mark::Mark| matches!(m, crate::shape::mark::Mark::Text { text, .. } if text == "Ada Example");
            Some(marks.iter().any(is_signer))
        };
        assert_eq!(said(&book), Some(true));
        let mut drawing = book.drawing(sheet, id).unwrap().clone();
        drawing.rules.prints = false;
        book.set_drawing(sheet, drawing);
        assert_eq!(said(&book), None);
    }

    #[test]
    fn a_drawing_across_a_page_break_shows_on_both_pages() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), "x").unwrap();
        book.set_input(sheet, at("A120"), "y").unwrap();
        let setup = PageSetup::default();
        let pagination = paginate(&book, sheet, &setup);
        assert!(pagination.pages.len() >= 2);
        let last = pagination.pages.get(0).unwrap().rows.1;
        book.add_drawing(
            sheet,
            Anchor::TwoCell {
                from: Marker::new(0, 0, last - 2, 0),
                to: Marker::new(2, 0, last + 4, 0),
                follows: Follows::MoveAndSize,
                size: None,
            },
            DrawingKind::picture(picture()),
            None,
        );
        let pages = pages(&book);
        let image = |items: &[Item]| {
            items.iter().find_map(|i| match i {
                Item::Image { rect, clip, .. } => Some((*rect, *clip)),
                _ => None,
            })
        };
        let (first, clip) = image(&pages[0]).expect("on the first page");
        assert!((first.h - 6. * 15.).abs() < 0.01);
        assert!(
            first.y + first.h > clip.y + clip.h,
            "it runs off the page's cells"
        );
        let (second, clip) = image(&pages[1]).expect("and on the second");
        assert!(second.y < clip.y, "the part above the break is cut off");
        assert!((second.y + second.h - (clip.y + 3. * 15.)).abs() < 0.01);
        assert!(pages.get(2).is_none_or(|p| image(p).is_none()));
    }

    #[test]
    fn charts_and_sparklines_print_as_shapes_and_text() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, text) in [("A1", "Jan"), ("A2", "Feb"), ("B1", "3"), ("B2", "5")] {
            book.set_input(sheet, at(cell), text).unwrap();
        }
        let source = |f: &str| {
            Some(Source {
                formula: Some(f.to_owned()),
                ..Source::default()
            })
        };
        let chart = Chart {
            plots: vec![Plot {
                kind: PlotKind::Bar {
                    horizontal: false,
                    grouping: Default::default(),
                    gap: 1.5,
                    overlap: 0.,
                },
                series: vec![Series {
                    categories: source("Sheet1!A1:A2"),
                    values: source("Sheet1!B1:B2"),
                    ..Series::default()
                }],
                vary_colors: false,
                secondary: false,
                lines: Default::default(),
            }],
            ..Chart::default()
        };
        book.add_drawing(
            sheet,
            Anchor::TwoCell {
                from: Marker::new(3, 0, 1, 0),
                to: Marker::new(8, 0, 14, 0),
                follows: Follows::MoveAndSize,
                size: None,
            },
            DrawingKind::Chart(chart.into()),
            None,
        );
        book.add_sparkline_group(
            sheet,
            SparklineGroup {
                sparklines: vec![Sparkline {
                    at: at("C1"),
                    formula: "Sheet1!B1:B2".to_owned(),
                }],
                ..SparklineGroup::new(SparklineKind::Column)
            },
        );
        let items = pages(&book).remove(0);
        let bars = items
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    Item::Shape {
                        fill: Some(0x4472C4),
                        closed: true,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(bars, 2, "the chart's two columns");
        let spark = items
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    Item::Shape {
                        fill: Some(0x376092),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(spark, 2, "the sparkline's two");
        assert!(items.iter().any(
            |i| matches!(i, Item::Text { text, font, .. } if text == "Feb" && font.family == CHART_FONT)
        ));
        // The chart's frame is five columns by thirteen rows.
        let frame = items.iter().find_map(|i| match i {
            Item::Shape {
                points,
                fill: Some(0xFFFFFF),
                ..
            } => Some(points.clone()),
            _ => None,
        });
        let frame = frame.expect("the chart's background");
        assert!((frame[2].0 - frame[0].0 - 5. * 48.).abs() < 0.01);
        assert!((frame[2].1 - frame[0].1 - 13. * 15.).abs() < 0.01);
    }
}
