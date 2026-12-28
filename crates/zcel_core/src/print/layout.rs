//! What one printed page draws: fills, lines and text placed in points
//! from the page's top-left corner, for a PDF writer or a preview to put
//! down as they are. Text is measured through [`Measure`], so whoever
//! draws it decides the fonts and both sides agree on where it goes.
//!
//! The page is made of regions, one for each pairing of title rows or
//! body rows with title columns or body columns, each clipped to itself;
//! [`Region::locate`] turns a cell and an offset into a place on the page,
//! which is how anchored drawings (pictures, charts) can be placed later.

use super::header_pictures::HeaderSlot;
use super::headers::{HeaderContext, HeaderRun, RunOn, render_section, split_sections};
use super::paginate::{Geometry, Pagination, col_points, heading_sizes, row_points};
use super::{POINTS_PER_INCH, PageSetup, PrintErrors};
use crate::book::BUTTON_ROOM;
use crate::checkbox::CheckBox;
use crate::{
    Book, BorderStyle, CellRange, CellRef, CellStyle, CellValue, HAlign, NumberFormat, RefStyle,
    Rotation, SheetId, Underline, VAlign, column_name, format_general,
};

/// The font headers and footers without one of their own print in; cells
/// print in the book's default font (see [`Book::default_font`]).
pub const DEFAULT_FONT: &str = "Calibri";
pub const DEFAULT_FONT_POINTS: f32 = 11.;
/// Room left between a cell's edge and its text, in points at 100 %.
const CELL_PAD: f32 = 2.;
/// Room under text at the bottom of a cell, in points at 100 %.
const BOTTOM_PAD: f32 = 1.;
/// How far one step of indent moves text, in points at 100 %.
const INDENT_STEP: f32 = 7.5;
/// Printed gridlines and the lines round headings.
const GRIDLINE_WIDTH: f32 = 0.5;
const GRIDLINE_COLOR: u32 = 0x000000;
/// Gridlines in a picture of cells as the screen shows them: a pixel wide
/// and as grey as Excel's.
const SCREEN_GRIDLINE: (f32, u32) = (0.75, 0xe0e0e0);

/// A rectangle in points, from the page's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        Rect {
            x,
            y,
            w: (right - x).max(0.),
            h: (bottom - y).max(0.),
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// A font as a page asks for it; the drawing side finds the face.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub family: String,
    /// In points, scaling applied.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

/// How a line is broken up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dash {
    Solid,
    Dashed,
    Dotted,
    DashDot,
    DashDotDot,
}

impl Dash {
    /// The lengths of dashes and gaps, in points, for a line `width` wide.
    pub fn pattern(self, width: f32) -> &'static [f32] {
        let _ = width;
        match self {
            Self::Solid => &[],
            Self::Dashed => &[3., 1.5],
            Self::Dotted => &[0.75, 0.75],
            Self::DashDot => &[3., 1.5, 0.75, 1.5],
            Self::DashDotDot => &[3., 1.5, 0.75, 1.5, 0.75, 1.5],
        }
    }
}

/// One thing a page draws, in the order it draws them.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Fill {
        rect: Rect,
        /// `0xRRGGBB`.
        color: u32,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        width: f32,
        color: u32,
        dash: Dash,
    },
    /// One line of text, starting at `x` on the baseline `baseline`, cut
    /// off outside `clip`.
    Text {
        x: f32,
        baseline: f32,
        text: String,
        font: Font,
        color: u32,
        clip: Option<Rect>,
    },
    /// A run of straight lines, closed and filled, stroked, or both, cut
    /// off outside `clip`: what charts and sparklines are made of.
    Shape {
        points: Vec<(f32, f32)>,
        closed: bool,
        /// `0xRRGGBB`.
        fill: Option<u32>,
        /// Colour and width.
        stroke: Option<(u32, f32)>,
        clip: Rect,
    },
    /// A line of text turned `degrees` counter-clockwise about its start
    /// on the baseline, cut off outside `clip`; `bounds` is the box it
    /// takes turned, for a drawer that can only set text level to put it
    /// there.
    Turned {
        x: f32,
        baseline: f32,
        text: String,
        font: Font,
        color: u32,
        clip: Rect,
        degrees: f32,
        bounds: Rect,
    },
    /// A picture stretched over `rect`, cut off outside `clip`.
    Image {
        rect: Rect,
        picture: std::sync::Arc<crate::Picture>,
        clip: Rect,
    },
    /// A shape: marks in pixels of their own, `scale` points each, from
    /// `origin` on, cut off outside `clip`.
    Drawn {
        marks: std::sync::Arc<[crate::shape::mark::Mark]>,
        origin: (f32, f32),
        scale: f32,
        clip: Rect,
    },
}

/// Measures text in the faces the page will be drawn with.
pub trait Measure {
    /// The advance of `text` in `font`, in points.
    fn width(&self, text: &str, font: &Font) -> f32;

    /// How far the font rises above its baseline, in points.
    fn ascent(&self, font: &Font) -> f32 {
        font.size * 0.8
    }

    /// How far it reaches below, in points.
    fn descent(&self, font: &Font) -> f32 {
        font.size * 0.2
    }

    /// How far below the top of a line its baseline is, where lines are
    /// [`Self::line_height`] tall, as in the text of shapes.
    fn line_ascent(&self, font: &Font) -> f32 {
        self.ascent(font)
    }

    /// The distance from one line's baseline to the next.
    fn line_height(&self, font: &Font) -> f32 {
        font.size * 1.22
    }
    /// Whether a font of this family can be measured and drawn with;
    /// equations ask for the fonts of mathematics by name.
    fn has_family(&self, _family: &str) -> bool {
        false
    }

    /// The outlines of `text` from the origin of its baseline on, y going
    /// down, `spacing` more after each character than the font has; `None`
    /// when there are none to give.
    fn outline(
        &self,
        _text: &str,
        _font: &Font,
        _spacing: f64,
    ) -> Option<Vec<crate::shape::mark::Segment>> {
        None
    }
}

/// A measure for tests and for when no fonts can be read: every
/// character half as wide as the font is tall, a little more when bold.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApproxMeasure;

impl Measure for ApproxMeasure {
    fn width(&self, text: &str, font: &Font) -> f32 {
        let per = if font.bold { 0.55 } else { 0.5 };
        text.chars().count() as f32 * font.size * per
    }
}

/// One part of a page: rows and columns of the sheet and where each lies,
/// as `(line, start, size)` in points, with the rectangle it is clipped to.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub rows: Vec<(u32, f32, f32)>,
    pub cols: Vec<(u32, f32, f32)>,
    pub clip: Rect,
}

impl Region {
    /// Where the point `dx`, `dy` points (at 100 %) from the top-left of
    /// cell `at` lands on the page, if the cell's row and column are in
    /// this region. Offsets past the cell carry on across its neighbours
    /// at their sizes.
    pub fn locate(&self, at: CellRef, dx: f32, dy: f32, scale: f32) -> Option<(f32, f32)> {
        let x = self.cols.iter().find(|c| c.0 == at.col)?.1;
        let y = self.rows.iter().find(|r| r.0 == at.row)?.1;
        Some((x + dx * scale, y + dy * scale))
    }

    /// The rectangle `range` covers in this region, clipped to it, if it
    /// shows here at all.
    pub fn cover(&self, range: CellRange) -> Option<Rect> {
        let cols: Vec<_> = self
            .cols
            .iter()
            .filter(|c| range.contains_col(c.0))
            .collect();
        let rows: Vec<_> = self
            .rows
            .iter()
            .filter(|r| range.contains_row(r.0))
            .collect();
        let (first_col, last_col) = (cols.first()?, cols.last()?);
        let (first_row, last_row) = (rows.first()?, rows.last()?);
        let rect = Rect {
            x: first_col.1,
            y: first_row.1,
            w: last_col.1 + last_col.2 - first_col.1,
            h: last_row.1 + last_row.2 - first_row.1,
        };
        Some(rect.intersect(&self.clip))
    }

    fn col(&self, col: u32) -> Option<usize> {
        self.cols.iter().position(|c| c.0 == col)
    }

    fn row(&self, row: u32) -> Option<usize> {
        self.rows.iter().position(|r| r.0 == row)
    }
}

/// A page laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLayout {
    /// The paper, in points.
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub items: Vec<Item>,
    /// The parts of the sheet the page shows, for placing what is
    /// anchored to cells.
    pub regions: Vec<Region>,
}

/// Lays out page `index` of `pagination`. `context` gives the header
/// fields other than the page numbers, which are filled in here.
pub fn layout_page(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    pagination: &Pagination,
    index: usize,
    measure: &dyn Measure,
    context: &HeaderContext,
) -> PageLayout {
    lay_out(
        book, sheet, setup, pagination, index, measure, context, false,
    )
}

/// Lays out `range` of `sheet` alone, its corner at 0, 0 and at 100 %, for
/// a picture of it: as the screen shows it, with the sheet's gridlines
/// where no cell is filled, or as its page setup prints it, but for what a
/// page has around the cells. What stands over the cells is with them.
/// `geometry` says how wide the columns are.
pub fn layout_range(
    book: &Book,
    sheet: SheetId,
    range: CellRange,
    as_shown: bool,
    geometry: Geometry,
    measure: &dyn Measure,
) -> PageLayout {
    let mut setup = PageSetup {
        margins: super::Margins {
            left: 0.,
            right: 0.,
            top: 0.,
            bottom: 0.,
            ..Default::default()
        },
        // What reaches out of the range is cut off at its edge.
        print_area: vec![range],
        ..Default::default()
    };
    if as_shown {
        setup.gridlines = book.show_gridlines(sheet);
    } else {
        let own = book.page_setup(sheet);
        setup.gridlines = own.gridlines;
        setup.black_and_white = own.black_and_white;
        setup.draft = own.draft;
        setup.errors = own.errors;
    }
    let pagination = Pagination {
        pages: super::paginate::Pages::single(range),
        scale: 1.,
        paper: range_points(book, sheet, range, &geometry),
        geometry,
    };
    let context = HeaderContext::default();
    lay_out(
        book,
        sheet,
        &setup,
        &pagination,
        0,
        measure,
        &context,
        as_shown,
    )
}

/// How wide and tall the cells of `range` are at 100 %, in points.
pub fn range_points(
    book: &Book,
    sheet: SheetId,
    range: CellRange,
    geometry: &Geometry,
) -> (f32, f32) {
    let across = range.start.col..=range.end.col;
    let down = range.start.row..=range.end.row;
    (
        across.map(|c| col_points(book, sheet, c, geometry)).sum(),
        down.map(|r| row_points(book, sheet, r, geometry)).sum(),
    )
}

/// [`layout_page`], or with `on_screen` the cells as the screen has them.
#[expect(clippy::too_many_arguments)]
fn lay_out(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    pagination: &Pagination,
    index: usize,
    measure: &dyn Measure,
    context: &HeaderContext,
    on_screen: bool,
) -> PageLayout {
    let (width, height) = pagination.paper;
    let scale = pagination.scale;
    let mut out = PageLayout {
        width,
        height,
        scale,
        items: Vec::new(),
        regions: Vec::new(),
    };
    let Some(page) = pagination.pages.get(index) else {
        return out;
    };
    let m = &setup.margins;
    let printable = Rect {
        x: m.left as f32 * POINTS_PER_INCH,
        y: m.top as f32 * POINTS_PER_INCH,
        w: width - (m.left + m.right) as f32 * POINTS_PER_INCH,
        h: height - (m.top + m.bottom) as f32 * POINTS_PER_INCH,
    };
    if book.is_chart_sheet(sheet) {
        super::objects::chart_sheet(book, sheet, printable, measure, &mut out.items);
        page_headers(setup, pagination, index, measure, context, &mut out);
        return out;
    }
    let (heading_w, heading_h) = heading_sizes(setup, page.rows.1);
    let (heading_w, heading_h) = (heading_w * scale, heading_h * scale);
    let lines = |span: Option<(u32, u32)>, size: &dyn Fn(u32) -> f32| -> Vec<(u32, f32)> {
        span.map_or_else(Vec::new, |(lo, hi)| {
            (lo..=hi)
                .map(|l| (l, size(l) * scale))
                .filter(|(_, s)| *s > 0.)
                .collect()
        })
    };
    let geo = &pagination.geometry;
    let row_size = |r: u32| row_points(book, sheet, r, geo);
    let col_size = |c: u32| col_points(book, sheet, c, geo);
    let title_rows = lines(page.title_rows, &row_size);
    let body_rows = lines(Some(page.rows), &row_size);
    let title_cols = lines(page.title_cols, &col_size);
    let body_cols = lines(Some(page.cols), &col_size);
    let total = |ls: &[(u32, f32)]| ls.iter().map(|l| l.1).sum::<f32>();
    let block_w = heading_w + total(&title_cols) + total(&body_cols);
    let block_h = heading_h + total(&title_rows) + total(&body_rows);
    let mut x0 = printable.x;
    let mut y0 = printable.y;
    if setup.center_horizontally && block_w < printable.w {
        x0 += (printable.w - block_w) / 2.;
    }
    if setup.center_vertically && block_h < printable.h {
        y0 += (printable.h - block_h) / 2.;
    }
    let place = |ls: &[(u32, f32)], from: f32| -> Vec<(u32, f32, f32)> {
        let mut at = from;
        ls.iter()
            .map(|&(l, s)| {
                let placed = (l, at, s);
                at += s;
                placed
            })
            .collect()
    };
    let title_rows = place(&title_rows, y0 + heading_h);
    let body_rows = place(&body_rows, y0 + heading_h + total_of(&title_rows));
    let title_cols = place(&title_cols, x0 + heading_w);
    let body_cols = place(&body_cols, x0 + heading_w + total_of(&title_cols));
    for rows in [&title_rows, &body_rows] {
        for cols in [&title_cols, &body_cols] {
            let (Some(r0), Some(r1), Some(c0), Some(c1)) =
                (rows.first(), rows.last(), cols.first(), cols.last())
            else {
                continue;
            };
            out.regions.push(Region {
                rows: rows.clone(),
                cols: cols.clone(),
                clip: Rect {
                    x: c0.1,
                    y: r0.1,
                    w: c1.1 + c1.2 - c0.1,
                    h: r1.1 + r1.2 - r0.1,
                },
            });
        }
    }

    let painter = Painter {
        book,
        sheet,
        setup,
        scale,
        measure,
        conditional: book.conditional_eval(sheet),
        buttons: book.printed_pivot_buttons(sheet),
        on_screen,
    };
    // Text first, to know where it runs over the gridlines between
    // cells, though it is drawn last.
    let mut texts = Vec::new();
    let mut covered = std::collections::HashSet::new();
    for region in &out.regions {
        painter.texts(region, &mut texts, &mut covered);
    }
    // On the screen a cell's fill covers the lines round it; on paper the
    // lines go over it.
    let gridlines = |items: &mut Vec<Item>| {
        if setup.gridlines && !setup.draft {
            for region in &out.regions {
                painter.gridlines(region, &covered, items);
            }
        }
    };
    if on_screen {
        gridlines(&mut out.items);
    }
    for region in &out.regions {
        painter.fills(region, &mut out.items);
    }
    if !on_screen {
        gridlines(&mut out.items);
    }
    for region in &out.regions {
        painter.borders(region, &mut out.items);
    }
    out.items.extend(texts);
    // What floats over the cells is drawn over them. Where the sheet ends
    // on the page, a shape may reach on into the room left.
    let (below, right) = pagination.pages.go_past(page.rows.1, page.cols.1);
    let ends = |past: bool, edge: f32| {
        if setup.print_area.is_empty() && !past {
            edge
        } else {
            0.
        }
    };
    let room = (
        ends(right, printable.x + printable.w),
        ends(below, printable.y + printable.h),
    );
    super::objects::objects(
        book,
        sheet,
        (&out.regions, room),
        scale,
        geo,
        measure,
        &mut out.items,
    );
    if setup.headings {
        let cols: Vec<_> = title_cols.iter().chain(&body_cols).copied().collect();
        let rows: Vec<_> = title_rows.iter().chain(&body_rows).copied().collect();
        painter.headings(
            &cols,
            &rows,
            (x0, y0),
            (heading_w, heading_h),
            &mut out.items,
        );
    }
    page_headers(setup, pagination, index, measure, context, &mut out);
    out
}

/// Adds the header and footer of page `index` to it.
fn page_headers(
    setup: &PageSetup,
    pagination: &Pagination,
    index: usize,
    measure: &dyn Measure,
    context: &HeaderContext,
    out: &mut PageLayout,
) {
    let alone = RunOn {
        first_page: setup.first_page_number.map_or(1, i64::from),
        before: 0,
        pages: pagination.pages.len() as i64,
    };
    let run_on = context.run_on.unwrap_or(alone);
    let context = HeaderContext {
        page: run_on.first_page + index as i64,
        pages: run_on.pages,
        ..context.clone()
    };
    let pictures = header_footer(
        setup,
        run_on.before + index + 1,
        &context,
        (out.width, out.height),
        out.scale,
        measure,
        &mut out.items,
    );
    // Under the cells, as Excel prints them: a watermark is one.
    let page = Rect {
        x: 0.,
        y: 0.,
        w: out.width,
        h: out.height,
    };
    let drawn = pictures.into_iter().filter_map(|(slot, rect)| {
        let picture = setup.header_footer.picture(slot)?;
        Some(Item::Drawn {
            marks: picture.marks(setup.black_and_white),
            origin: (rect.x, rect.y),
            // Of the size its marks have.
            scale: rect.w / picture.width * 0.75,
            clip: page,
        })
    });
    out.items.splice(0..0, drawn.collect::<Vec<_>>());
}

fn total_of(placed: &[(u32, f32, f32)]) -> f32 {
    placed.iter().map(|p| p.2).sum()
}

/// What draws a page's cells.
struct Painter<'a> {
    book: &'a Book,
    sheet: SheetId,
    setup: &'a PageSetup,
    scale: f32,
    measure: &'a dyn Measure,
    conditional: crate::ConditionalEval,
    /// The labels of pivot tables that print their buttons, each with
    /// whether its item is expanded.
    buttons: std::collections::HashMap<CellRef, bool>,
    /// Whether the gridlines are the screen's rather than the printer's.
    on_screen: bool,
}

impl Painter<'_> {
    /// A cell's look: its style with its conditional formats over it, and
    /// whether those hide its value.
    fn look(&self, at: CellRef) -> (CellStyle, bool) {
        let mut style = self.book.style_at(self.sheet, at);
        // A table's style lies under what the cell has of its own.
        if let Some(table) = self.book.table_look(self.sheet, at) {
            crate::under_table_look(&mut style, &table);
        }
        if let Some(pivot) = self.book.pivot_look(self.sheet, at) {
            crate::under_pivot_look(&mut style, &pivot);
            if !self.buttons.is_empty() {
                style.lead = self.book.printed_button_room(self.sheet, at);
            }
        }
        let mut hide = false;
        if let Some(look) = self.book.conditional_look(&self.conditional, at) {
            look.style.apply(&mut style);
            hide = look.hide_value;
        }
        (style, hide)
    }

    fn color(&self, rgb: u32) -> u32 {
        if self.setup.black_and_white { 0 } else { rgb }
    }

    fn fills(&self, region: &Region, items: &mut Vec<Item>) {
        if self.setup.black_and_white {
            return;
        }
        for &(row, y, h) in &region.rows {
            for &(col, x, w) in &region.cols {
                let at = CellRef::new(row, col);
                // A merged block is filled as its first cell is.
                let from = self.book.merge_at(self.sheet, at).map_or(at, |m| m.start);
                let look = self.look(from).0;
                if let Some(gradient) = look.gradient {
                    let cell = Rect { x, y, w, h };
                    push_gradient(items, gradient.gradient(), cell, &region.clip);
                } else if let Some(fill) = look.shown_fill() {
                    items.push(Item::Fill {
                        rect: Rect { x, y, w, h }.intersect(&region.clip),
                        color: fill.to_rgb(),
                    });
                }
                // A data bar covers its share of the cell, inset a little,
                // a gradient drawn in bands, with its outline and axis.
                if let Some(bar) = self
                    .book
                    .conditional_look(&self.conditional, at)
                    .and_then(|l| l.bar)
                {
                    let inset = 1.5 * self.scale;
                    let across = (w - 2. * inset).max(0.);
                    let rect = Rect {
                        x: x + inset + across * bar.start,
                        y: y + inset,
                        w: across * bar.length(),
                        h: (h - 2. * inset).max(0.),
                    };
                    if rect.w > 0. {
                        let bands = if bar.gradient { 8 } else { 1 };
                        for i in 0..bands {
                            let t = (i as f32 + 0.5) / bands as f32;
                            let from_base = if bar.leftward { 1. - t } else { t };
                            let band = Rect {
                                x: rect.x + rect.w * i as f32 / bands as f32,
                                w: rect.w / bands as f32,
                                ..rect
                            };
                            items.push(Item::Fill {
                                rect: band.intersect(&region.clip),
                                color: bar.tip_color().blend(bar.color, from_base).to_rgb(),
                            });
                        }
                        if let Some(border) = bar.border {
                            let (x0, y0) = (rect.x, rect.y);
                            let (x1, y1) = (rect.x + rect.w, rect.y + rect.h);
                            items.push(Item::Shape {
                                points: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
                                closed: true,
                                fill: None,
                                stroke: Some((border.to_rgb(), 0.5 * self.scale)),
                                clip: region.clip,
                            });
                        }
                    }
                    if let Some((axis, color)) = bar.axis {
                        let ax = x + inset + across * axis;
                        items.push(Item::Line {
                            from: (ax, y),
                            to: (ax, y + h),
                            width: 0.5 * self.scale,
                            color: color.to_rgb(),
                            dash: Dash::Dotted,
                        });
                    }
                }
            }
        }
    }

    /// Lines round every cell, but not inside merged blocks nor where
    /// text runs over (`covered` holds the cells whose right edge it
    /// crosses).
    fn gridlines(
        &self,
        region: &Region,
        covered: &std::collections::HashSet<CellRef>,
        items: &mut Vec<Item>,
    ) {
        let (width, color) = match self.on_screen {
            true => SCREEN_GRIDLINE,
            false => (GRIDLINE_WIDTH, GRIDLINE_COLOR),
        };
        let line = |from, to| Item::Line {
            from,
            to,
            width,
            color,
            dash: Dash::Solid,
        };
        let merged = |a: CellRef, b: CellRef| {
            self.book
                .merge_at(self.sheet, a)
                .is_some_and(|m| m.contains(b))
        };
        let clip = region.clip;
        items.push(line((clip.x, clip.y), (clip.right(), clip.y)));
        items.push(line((clip.x, clip.y), (clip.x, clip.bottom())));
        for (i, &(row, y, h)) in region.rows.iter().enumerate() {
            for (j, &(col, x, w)) in region.cols.iter().enumerate() {
                let at = CellRef::new(row, col);
                let right = region.cols.get(j + 1).map(|c| CellRef::new(row, c.0));
                if right.is_none_or(|r| !merged(at, r)) && !covered.contains(&at) {
                    items.push(line((x + w, y), (x + w, y + h)));
                }
                let below = region.rows.get(i + 1).map(|r| CellRef::new(r.0, col));
                if below.is_none_or(|b| !merged(at, b)) {
                    items.push(line((x, y + h), (x + w, y + h)));
                }
            }
        }
    }

    fn borders(&self, region: &Region, items: &mut Vec<Item>) {
        for &(row, y, h) in &region.rows {
            for &(col, x, w) in &region.cols {
                let at = CellRef::new(row, col);
                let style = self.look(at).0;
                let b = &style.borders;
                if b.is_empty() {
                    continue;
                }
                let sides = [
                    (b.top, (x, y), (x + w, y)),
                    (b.bottom, (x, y + h), (x + w, y + h)),
                    (b.left, (x, y), (x, y + h)),
                    (b.right, (x + w, y), (x + w, y + h)),
                ];
                for (border, from, to) in sides {
                    if let Some(border) = border {
                        let color = self.color(border.color.map_or(0, |c| c.to_rgb()));
                        push_border(items, border.style, color, from, to);
                    }
                }
                if let Some(d) = b.diagonal {
                    let color = self.color(d.border.color.map_or(0, |c| c.to_rgb()));
                    if d.down {
                        push_border(items, d.border.style, color, (x, y), (x + w, y + h));
                    }
                    if d.up {
                        push_border(items, d.border.style, color, (x, y + h), (x + w, y));
                    }
                }
            }
        }
    }

    /// The font of a cell's style, at the page's scale.
    fn font(&self, style: &CellStyle) -> Font {
        let default = self.book.default_font();
        Font {
            family: default.family_of(style.font_family).name().to_owned(),
            size: default.points_of(style.font_size) * self.scale,
            bold: style.bold,
            italic: style.italic,
        }
    }

    /// The pieces of `range` of a rich cell's `text`, one per run it
    /// crosses: the text, the style it prints in, how far it is raised
    /// (negative: lowered), its width and its font.
    fn rich_pieces(
        &self,
        rich: &crate::RichText,
        style: &CellStyle,
        range: std::ops::Range<usize>,
        text: &str,
    ) -> Vec<(String, CellStyle, f32, f32, Font)> {
        let mut out = Vec::new();
        for (span, run_font) in rich.spans() {
            let (a, b) = (span.start.max(range.start), span.end.min(range.end));
            if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
                continue;
            }
            let run_style = run_font.map_or(*style, |f| f.over(style));
            let mut font = self.font(&run_style);
            let rise = match run_font.map(|f| f.vert_align) {
                Some(crate::VertAlign::Superscript) => font.size * SUPERSCRIPT_RISE,
                Some(crate::VertAlign::Subscript) => -font.size * SUBSCRIPT_DROP,
                _ => 0.,
            };
            if rise != 0. {
                font.size *= SCRIPT_SCALE;
            }
            let piece = text[a..b].to_owned();
            let width = self.run_width(&piece, &font);
            out.push((piece, run_style, rise, width, font));
        }
        out
    }

    /// How wide a part of a line is. Spaces at its end count, where a
    /// measure might not.
    fn run_width(&self, text: &str, font: &Font) -> f32 {
        if text.ends_with(' ') {
            self.measure.width(&format!("{text}x"), font) - self.measure.width("x", font)
        } else {
            self.measure.width(text, font)
        }
    }

    /// The number format a cell shows in: one its conditional formats give
    /// it, else its own.
    fn format(&self, at: CellRef) -> Option<NumberFormat> {
        self.book
            .conditional_look(&self.conditional, at)
            .and_then(|look| look.number_format)
            .or_else(|| self.book.format_at(self.sheet, at).cloned())
    }

    /// What a cell prints: its value as the sheet shows it.
    fn shown(&self, at: CellRef) -> Option<CellValue> {
        if self.book.show_formulas(self.sheet) {
            return self
                .book
                .input_in_style(self.sheet, at)
                .map(|i| CellValue::Text(i.into_owned()));
        }
        if self.book.hides_zero(self.sheet, at) {
            // Not an empty cell: text beside it does not run over it.
            return Some(CellValue::Text(String::new()));
        }
        let value = self.book.get(self.sheet, at)?;
        Some(match value {
            CellValue::Number(n) if self.format(at).is_some_and(|f| f.is_text()) => {
                CellValue::Text(format_general(*n))
            }
            // Text shows inside its format's text section.
            CellValue::Text(t) => match self.format(at) {
                Some(format) => CellValue::Text(format.format_text(t)),
                None => value.clone(),
            },
            CellValue::Error(_) => match self.setup.errors {
                PrintErrors::Displayed => value.clone(),
                PrintErrors::Blank => return None,
                PrintErrors::Dash => CellValue::Text("--".to_owned()),
                PrintErrors::NotAvailable => CellValue::Text("#N/A".to_owned()),
            },
            other => other.clone(),
        })
    }

    fn texts(
        &self,
        region: &Region,
        items: &mut Vec<Item>,
        covered: &mut std::collections::HashSet<CellRef>,
    ) {
        let (Some(first_row), Some(last_row)) = (region.rows.first(), region.rows.last()) else {
            return;
        };
        let (Some(first_col), Some(last_col)) = (region.cols.first(), region.cols.last()) else {
            return;
        };
        let range = CellRange::new(
            CellRef::new(first_row.0, first_col.0),
            CellRef::new(last_row.0, last_col.0),
        );
        let mut cells: Vec<CellRef> = if self.book.show_formulas(self.sheet) {
            self.book
                .inputs_in(self.sheet, range)
                .into_iter()
                .map(|(at, _)| at)
                .collect()
        } else {
            self.book
                .values_in(self.sheet, range)
                .map(|(at, _)| at)
                .collect()
        };
        // Spilled values are the book's but no cell's input.
        {
            for area in self.book.spilled_blocks(self.sheet) {
                if let Some(part) = area.intersection(&range) {
                    for row in part.start.row..=part.end.row {
                        for col in part.start.col..=part.end.col {
                            cells.push(CellRef::new(row, col));
                        }
                    }
                }
            }
        }
        cells.sort_unstable_by_key(|c| (c.row, c.col));
        cells.dedup();
        for at in cells {
            self.text(region, at, at, items, covered);
        }
        // The labels of the pivot table's items that began on the page
        // before.
        for (at, from) in self.book.carried_pivot_labels(self.sheet, first_row.0) {
            self.text(region, at, from, items, covered);
        }
    }

    /// The box a checkbox cell shows for TRUE and FALSE.
    fn checkbox(
        &self,
        region: &Region,
        cell: Rect,
        style: &CellStyle,
        ticked: bool,
        items: &mut Vec<Item>,
    ) {
        let look = CheckBox::new((cell.w, cell.h), style, self.font(style).size, self.scale);
        let clip = cell.intersect(&region.clip);
        let place = |points: &[(f32, f32)]| {
            points
                .iter()
                .map(|(x, y)| (cell.x + x, cell.y + y))
                .collect::<Vec<_>>()
        };
        let ink = self.color(style.font_color.map_or(0, crate::Color::to_rgb));
        if !ticked {
            items.push(Item::Shape {
                points: place(&look.outline(look.line / 2.)),
                closed: true,
                fill: None,
                stroke: Some((ink, look.line)),
                clip,
            });
            return;
        }
        let ground = match style.shown_fill() {
            Some(fill) if !self.setup.black_and_white => fill.to_rgb(),
            _ => 0xFF_FFFF,
        };
        items.push(Item::Shape {
            points: place(&look.outline(0.)),
            closed: true,
            fill: Some(ink),
            stroke: None,
            clip,
        });
        items.push(Item::Shape {
            points: place(&look.tick()),
            closed: false,
            fill: None,
            stroke: Some((ground, look.line)),
            clip,
        });
    }

    /// The button that expands or collapses a pivot table's item, a box
    /// with a plus or a minus at the left of `cell`, `indent` in.
    fn drill_button(
        &self,
        region: &Region,
        cell: Rect,
        indent: f32,
        expanded: bool,
        items: &mut Vec<Item>,
    ) {
        const SIDE: f32 = 7.;
        let side = SIDE * self.scale;
        let line = 0.5 * self.scale;
        let x = cell.x + CELL_PAD * self.scale + indent;
        let y = cell.y + (cell.h - side) / 2.;
        let clip = cell.intersect(&region.clip);
        let mut stroke = |points: Vec<(f32, f32)>, closed: bool, rgb: u32| {
            items.push(Item::Shape {
                points,
                closed,
                fill: None,
                stroke: Some((self.color(rgb), line)),
                clip,
            });
        };
        let (right, bottom) = (x + side, y + side);
        let corners = vec![(x, y), (right, y), (right, bottom), (x, bottom)];
        stroke(corners, true, 0x9A_AAC4);
        let (middle, gap) = (side / 2., side / 4.);
        let (across, down) = (y + middle, x + middle);
        stroke(
            vec![(x + gap, across), (right - gap, across)],
            false,
            0x3D_4E7C,
        );
        if !expanded {
            stroke(
                vec![(down, y + gap), (down, bottom - gap)],
                false,
                0x3D_4E7C,
            );
        }
    }

    /// The text of one cell, `of`: at `at`, which is that cell but for a
    /// label repeated on another page.
    fn text(
        &self,
        region: &Region,
        at: CellRef,
        of: CellRef,
        items: &mut Vec<Item>,
        covered: &mut std::collections::HashSet<CellRef>,
    ) {
        let (Some(ri), Some(ci)) = (region.row(at.row), region.col(at.col)) else {
            return;
        };
        let merge = self.book.merge_at(self.sheet, at);
        if merge.is_some_and(|m| m.start != of) {
            return;
        }
        let (style, hidden) = self.look(of);
        let Some(value) = self.shown(of) else {
            return;
        };
        let (_, x, w) = region.cols[ci];
        let (_, y, h) = region.rows[ri];
        // The cell, or the merged block it starts, as far as it shows.
        let mut cell = Rect { x, y, w, h };
        if let Some(m) = merge
            && let Some(cover) = region.cover(m)
        {
            cell = Rect {
                x,
                y,
                w: cover.right() - x,
                h: cover.bottom() - y,
            };
        }
        // Center Across Selection centres in its cell and the empty ones
        // after it that have the same alignment.
        let mut last = ci;
        if style.h_align == HAlign::CenterAcross && merge.is_none() {
            while last + 1 < region.cols.len() {
                let next = CellRef::new(at.row, region.cols[last + 1].0);
                if self.shown(next).is_some()
                    || self.book.merge_at(self.sheet, next).is_some()
                    || self.look(next).0.h_align != HAlign::CenterAcross
                {
                    break;
                }
                last += 1;
                cell.w += region.cols[last].2;
            }
        }
        // An icon set's icon sits at the cell's left, whether or not the
        // value shows beside it.
        if let Some(icon) = self
            .book
            .conditional_look(&self.conditional, at)
            .and_then(|l| l.icon)
        {
            let (glyph, rgb) = icon.style.glyph(icon.index);
            let font = Font {
                bold: false,
                italic: false,
                ..self.font(&style)
            };
            let descent = self.measure.descent(&font);
            items.push(Item::Text {
                x: cell.x + CELL_PAD * self.scale,
                baseline: cell.bottom() - BOTTOM_PAD * self.scale - descent,
                text: glyph.to_owned(),
                font,
                color: self.color(rgb),
                clip: Some(cell.intersect(&region.clip)),
            });
        }
        if hidden {
            return;
        }
        if style.checkbox
            && let CellValue::Bool(ticked) = value
        {
            self.checkbox(region, cell, &style, ticked, items);
            return;
        }
        if let CellValue::Picture(picture) = &value {
            let Some((w, h)) = picture.image.pixel_size() else {
                return;
            };
            let size = (w as f32, h as f32);
            let [x, y, w, h] = crate::picture_place(size, (cell.w, cell.h), &style);
            items.push(Item::Image {
                rect: Rect {
                    x: cell.x + x,
                    y: cell.y + y,
                    w,
                    h,
                },
                picture: std::sync::Arc::clone(&picture.image),
                clip: cell.intersect(&region.clip),
            });
            return;
        }
        let pad = CELL_PAD * self.scale;
        let indent = f32::from(style.indent) * INDENT_STEP * self.scale;
        // The room for buttons, of which the last is the label's own.
        let lead = |px: u8| f32::from(px) * 0.75 * self.scale;
        if let Some(expanded) = self.buttons.get(&at) {
            let before = indent + lead(style.lead.saturating_sub(BUTTON_ROOM));
            self.drill_button(region, cell, before, *expanded, items);
        }
        let indent = indent + lead(style.lead);
        let room = (cell.w - 2. * pad - indent).max(0.);
        let mut font = self.font(&style);
        // A raised or lowered cell, whose runs are theirs to raise.
        let rise = match style.script {
            crate::Script::None => 0.,
            crate::Script::Superscript => font.size * SUPERSCRIPT_RISE,
            crate::Script::Subscript => -font.size * SUBSCRIPT_DROP,
        };
        if rise != 0. {
            font.size *= SCRIPT_SCALE;
        }
        let turn = style.turn();
        let system = self.book.date_system();
        let format = self.format(of);
        let format = format.as_ref();
        let rendered = match (&value, self.book.get(self.sheet, of)) {
            (CellValue::Number(n), _) => format.map(|f| f.render(*n, system)),
            (CellValue::Text(_), Some(CellValue::Text(t)))
                if !self.book.show_formulas(self.sheet) =>
            {
                format.and_then(|f| f.render_text(t))
            }
            _ => None,
        };
        let mut text = match &value {
            CellValue::Number(n) if !style.shrink && turn == Rotation::None => {
                fit_number(*n, format, system, &font, room, self.measure)
            }
            CellValue::Number(n) => {
                format.map_or_else(|| format_general(*n), |f| f.format_in(*n, system))
            }
            other => other.to_string(),
        };
        let fill = rendered
            .as_ref()
            .filter(|r| r.text == text)
            .and_then(|r| r.fill);
        let ruled = || {
            let look = self.book.conditional_look(&self.conditional, of);
            look.is_some_and(|look| look.colors_text())
        };
        let color = self.color(
            rendered
                .as_ref()
                .and_then(|r| r.color)
                .filter(|_| !ruled())
                .or(style.font_color)
                .map_or(0, |c| c.to_rgb()),
        );
        let is_text = matches!(value, CellValue::Text(_));
        let wraps = style.wraps() && is_text;
        if let Rotation::Degrees(degrees) = turn {
            let turned = Turned {
                degrees,
                cell,
                clip: region.clip,
                color,
                wraps,
            };
            self.turned(&text, &font, &style, turned, items);
            return;
        }
        if !wraps {
            text = text.replace('\n', " ");
        }
        if style.shrink && !wraps {
            let wide = self.measure.width(&text, &font);
            if wide > room && wide > 0. {
                font.size *= room / wide;
            }
        }
        // A `*x` fill repeats its character across the room the rest
        // leaves.
        if let Some((cut, c)) = fill
            && !wraps
        {
            let (left, right) = text.split_at(cut);
            let rest = self.measure.width(left, &font) + self.measure.width(right, &font);
            let one = self.measure.width(&c.to_string(), &font);
            let count = if one > 0. {
                ((room - rest) / one).floor().max(0.) as usize
            } else {
                0
            };
            text = format!("{left}{}{right}", c.to_string().repeat(count));
        }
        // Fill alignment repeats what the cell shows as many whole times
        // as fit across it.
        if style.h_align == HAlign::Fill {
            let one = self.measure.width(&text, &font);
            if one > 0. {
                text = text.repeat(((room / one).floor() as usize).max(1));
            }
        }
        let mut lines: Vec<String> = Vec::new();
        // The lines whose paragraph ends with them.
        let mut ends = Vec::new();
        if wraps {
            for paragraph in text.split('\n') {
                lines.extend(wrap(paragraph, room, &font, self.measure));
                ends.push(lines.len() - 1);
            }
        } else {
            lines.push(text.clone());
        }
        // How much wider each space of a line is drawn for it to reach
        // both edges: justified lines but a paragraph's last, and all
        // distributed ones.
        let spread = |i: usize, line: &str, wide: f32| {
            let spaces = line.matches(' ').count();
            let all = style.h_align == HAlign::Distributed;
            if wraps
                && spaces > 0
                && (all || style.h_align == HAlign::Justify && !ends.contains(&i))
            {
                ((room - wide) / spaces as f32).max(0.)
            } else {
                0.
            }
        };
        let mut align = match (style.h_align, &value) {
            (HAlign::General, CellValue::Number(_)) => HAlign::Right,
            (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => HAlign::Center,
            (HAlign::General | HAlign::Fill | HAlign::Justify, _) => HAlign::Left,
            // A distributed word with a line to itself is centred.
            (HAlign::CenterAcross | HAlign::Distributed, _) => HAlign::Center,
            (other, _) => other,
        };
        // Letters one above the other.
        if turn == Rotation::Stacked {
            lines = lines.join(" ").chars().map(String::from).collect();
            align = crate::turned::across(style.h_align, turn);
        }
        // Text too wide runs over empty neighbours in the way it is
        // aligned, as on screen; anything else is cut at the cell.
        let widest = lines
            .iter()
            .map(|l| self.measure.width(l, &font))
            .fold(0., f32::max);
        let mut clip = cell;
        for col in &region.cols[ci..last] {
            covered.insert(CellRef::new(at.row, col.0));
        }
        let spills = style.h_align != HAlign::Fill && merge.is_none();
        if !wraps && is_text && spills && widest > room {
            let free = |j: usize| {
                let c = CellRef::new(at.row, region.cols[j].0);
                self.shown(c).is_none() && self.book.merge_at(self.sheet, c).is_none()
            };
            let (mut lo, mut hi) = (ci, last);
            let needed = widest - room;
            let (left, right) = match align {
                HAlign::Right => (needed, 0.),
                HAlign::Center => (needed / 2., needed / 2.),
                _ => (0., needed),
            };
            let mut got = 0.;
            while got < right && hi + 1 < region.cols.len() && free(hi + 1) {
                hi += 1;
                got += region.cols[hi].2;
            }
            got = 0.;
            while got < left && lo > 0 && free(lo - 1) {
                lo -= 1;
                got += region.cols[lo].2;
            }
            for col in &region.cols[lo..hi] {
                covered.insert(CellRef::new(at.row, col.0));
            }
            clip.x = region.cols[lo].1;
            clip.w = region.cols[hi].1 + region.cols[hi].2 - clip.x;
        }
        let clip = clip.intersect(&region.clip);
        // A raised cell's line is as high as its font's, unraised.
        let upright = self.font(&style);
        let metrics = if rise == 0. { &font } else { &upright };
        let ascent = self.measure.ascent(metrics);
        let descent = self.measure.descent(metrics);
        let line_h = self.measure.line_height(metrics);
        let block = line_h * (lines.len() as f32 - 1.) + ascent + descent;
        let top = match style.v_align {
            VAlign::Top => cell.y + BOTTOM_PAD * self.scale,
            VAlign::Center => cell.y + (cell.h - block) / 2.,
            _ => cell.bottom() - BOTTOM_PAD * self.scale - block,
        };
        // Text in runs prints each run in its own font.
        let rich = (is_text && !self.book.show_formulas(self.sheet))
            .then(|| self.book.rich_text(self.sheet, of))
            .flatten();
        if let Some(rich) = rich {
            let mut from = 0;
            for (i, line) in lines.iter().enumerate() {
                let start = text[from..].find(line.as_str()).map_or(from, |p| from + p);
                let end = start + line.len();
                from = end;
                let pieces = self.rich_pieces(rich, &style, start..end, &text);
                let wide: f32 = pieces.iter().map(|p| p.3).sum();
                let extra = spread(i, line, wide);
                let mut x = match align {
                    HAlign::Right => cell.right() - pad - indent - wide,
                    HAlign::Center => cell.x + (cell.w - wide) / 2.,
                    _ => cell.x + pad + indent,
                };
                let baseline = top + ascent + line_h * i as f32;
                let pieces = pieces.into_iter().flat_map(|piece| {
                    if extra == 0. {
                        return vec![piece];
                    }
                    let (text, style, rise, _, font) = piece;
                    text.split_inclusive(' ')
                        .map(|w| {
                            let wide = self.run_width(w, &font) + gap(w, extra);
                            (w.to_owned(), style, rise, wide, font.clone())
                        })
                        .collect()
                });
                for (piece, run_style, rise, piece_w, piece_font) in pieces {
                    let piece_color =
                        self.color(run_style.font_color.map_or(color, |c| c.to_rgb()));
                    items.push(Item::Text {
                        x,
                        baseline: baseline - rise,
                        text: piece,
                        font: piece_font.clone(),
                        color: piece_color,
                        clip: Some(clip),
                    });
                    decorate(
                        items,
                        &run_style,
                        (x, baseline - rise, piece_w),
                        piece_font.size,
                        piece_color,
                        Some(clip),
                    );
                    x += piece_w;
                }
            }
            return;
        }
        for (i, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let wide = self.measure.width(line, &font);
            let lx = match align {
                HAlign::Right => cell.right() - pad - indent - wide,
                HAlign::Center => cell.x + (cell.w - wide) / 2.,
                _ => cell.x + pad + indent,
            };
            let baseline = top + ascent + line_h * i as f32 - rise;
            let extra = spread(i, line, wide);
            let (lx, wide, words) = if extra > 0. {
                (
                    cell.x + pad + indent,
                    room,
                    line.split_inclusive(' ').collect(),
                )
            } else {
                (lx, wide, vec![line.as_str()])
            };
            let mut x = lx;
            for word in words {
                items.push(Item::Text {
                    x,
                    baseline,
                    text: word.to_owned(),
                    font: font.clone(),
                    color,
                    clip: Some(clip),
                });
                x += self.run_width(word, &font) + gap(word, extra);
            }
            decorate(
                items,
                &style,
                // An accounting underline runs across the cell under text.
                if style.underline.is_accounting() && is_text && !wraps {
                    (cell.x + pad, baseline, cell.w - 2. * pad)
                } else {
                    (lx, baseline, wide)
                },
                font.size,
                color,
                Some(clip),
            );
        }
    }

    /// Text turned in its cell, its lines where the grid has them (see
    /// [`crate::turned`]). It runs on over its neighbours as far as its row
    /// allows. The sides of a cell with borders are printed upright.
    fn turned(&self, text: &str, font: &Font, style: &CellStyle, t: Turned, items: &mut Vec<Item>) {
        let ascent = self.measure.ascent(font);
        let descent = self.measure.descent(font);
        let high = self.measure.line_height(font).max(ascent + descent);
        let cell = crate::turned::TurnedCell {
            width: t.cell.w,
            height: t.cell.h,
            degrees: t.degrees,
            h_align: style.h_align,
            v_align: style.v_align,
            pad: CELL_PAD * self.scale,
            leans: false,
        };
        let mut lines: Vec<String> = Vec::new();
        for paragraph in text.split('\n') {
            if t.wraps {
                lines.extend(wrap(paragraph, cell.room(high), font, self.measure));
            } else {
                lines.push(paragraph.to_owned());
            }
        }
        let widths: Vec<f32> = lines
            .iter()
            .map(|line| self.measure.width(line.trim_end(), font))
            .collect();
        let angle = f32::from(t.degrees).to_radians();
        let (sin, cos) = (angle.sin(), angle.cos());
        let row = Rect {
            x: t.clip.x,
            w: t.clip.w,
            ..t.cell
        };
        let clip = row.intersect(&t.clip);
        let baseline = (high + ascent - descent) / 2.;
        let placed = cell.place(&widths, high).lines;
        for ((line, wide), (x, y)) in lines.iter().zip(widths).zip(placed) {
            let (x, y) = (t.cell.x + x, t.cell.y + y);
            // The box round the line, turned about its first corner.
            let (across, down) = (wide * cos + high * sin.abs(), wide * sin.abs() + high * cos);
            items.push(Item::Turned {
                x: x + baseline * sin,
                baseline: y + baseline * cos,
                text: line.trim_end().to_owned(),
                font: font.clone(),
                color: t.color,
                clip,
                degrees: f32::from(t.degrees),
                bounds: Rect {
                    x: x + (high * sin).min(0.),
                    y: y - (wide * sin).max(0.),
                    w: across,
                    h: down,
                },
            });
        }
    }

    /// Column letters above and row numbers beside the cells.
    fn headings(
        &self,
        cols: &[(u32, f32, f32)],
        rows: &[(u32, f32, f32)],
        (x0, y0): (f32, f32),
        (w, h): (f32, f32),
        items: &mut Vec<Item>,
    ) {
        // In the Normal style's font, as Excel prints them.
        let font = self.font(&CellStyle::default());
        let ascent = self.measure.ascent(&font);
        let descent = self.measure.descent(&font);
        // Column letters are centred, row numbers on the left, as Excel
        // prints them.
        let pad = CELL_PAD * self.scale;
        let cell = |rect: Rect, text: String, centred: bool, items: &mut Vec<Item>| {
            let wide = self.measure.width(&text, &font);
            items.push(Item::Text {
                x: if centred {
                    rect.x + (rect.w - wide) / 2.
                } else {
                    rect.x + pad
                },
                baseline: rect.y + (rect.h + ascent - descent) / 2.,
                text,
                font: font.clone(),
                color: 0,
                clip: Some(rect),
            });
            let line = |from, to| Item::Line {
                from,
                to,
                width: GRIDLINE_WIDTH,
                color: GRIDLINE_COLOR,
                dash: Dash::Solid,
            };
            items.push(line((rect.x, rect.y), (rect.right(), rect.y)));
            items.push(line((rect.x, rect.bottom()), (rect.right(), rect.bottom())));
            items.push(line((rect.x, rect.y), (rect.x, rect.bottom())));
            items.push(line((rect.right(), rect.y), (rect.right(), rect.bottom())));
        };
        cell(Rect { x: x0, y: y0, w, h }, String::new(), true, items);
        for &(col, x, cw) in cols {
            let heading = match self.book.reference_style() {
                RefStyle::A1 => column_name(col),
                RefStyle::R1C1 => (col + 1).to_string(),
            };
            cell(Rect { x, y: y0, w: cw, h }, heading, true, items);
        }
        for &(row, y, rh) in rows {
            cell(
                Rect { x: x0, y, w, h: rh },
                (row + 1).to_string(),
                false,
                items,
            );
        }
    }
}

/// Superscript and subscript: the size of the font they are drawn in and
/// how far they are raised or lowered, as parts of the font's size.
const SCRIPT_SCALE: f32 = 0.7;
const SUPERSCRIPT_RISE: f32 = 0.33;
const SUBSCRIPT_DROP: f32 = 0.12;

/// Fills `cell` with `gradient` in strips of one colour each, at most a
/// point and a half wide and fewer across a wide cell.
fn push_gradient(items: &mut Vec<Item>, gradient: &crate::Gradient, cell: Rect, clip: &Rect) {
    const STRIP: f32 = 1.5;
    const MOST: f32 = 64.;
    // Strips lap over the one drawn next, so that no page shows through.
    const LAP: f32 = 0.2;
    for band in gradient.bands(cell.w, cell.h) {
        let long = if band.down { band.height } else { band.width };
        let count = if band.from.to_rgb() == band.to.to_rgb() {
            1.
        } else {
            (long / STRIP).ceil().clamp(1., MOST)
        };
        let step = long / count;
        for i in 0..count as u32 {
            let along = step * i as f32;
            let lap = if i + 1 < count as u32 { LAP } else { 0. };
            let (x, y) = (cell.x + band.x, cell.y + band.y);
            let rect = if band.down {
                Rect {
                    x,
                    y: y + along,
                    w: band.width,
                    h: step + lap,
                }
            } else {
                Rect {
                    x: x + along,
                    y,
                    w: step + lap,
                    h: band.height,
                }
            };
            let color = band.to.blend(band.from, (i as f32 + 0.5) / count);
            items.push(Item::Fill {
                rect: rect.intersect(&cell).intersect(clip),
                color: color.to_rgb(),
            });
        }
    }
}

/// What a word of a spread line has after it beyond its own space.
fn gap(word: &str, extra: f32) -> f32 {
    if word.ends_with(' ') { extra } else { 0. }
}

/// Where turned text goes in its cell.
struct Turned {
    degrees: i16,
    cell: Rect,
    /// What the text may reach over, in its row.
    clip: Rect,
    color: u32,
    wraps: bool,
}

/// Underlining and strikethrough for a line of text.
fn decorate(
    items: &mut Vec<Item>,
    style: &CellStyle,
    (x, baseline, wide): (f32, f32, f32),
    size: f32,
    color: u32,
    _clip: Option<Rect>,
) {
    let width = (size * 0.06).max(0.25);
    let mut line = |y: f32| {
        items.push(Item::Line {
            from: (x, y),
            to: (x + wide, y),
            width,
            color,
            dash: Dash::Solid,
        });
    };
    match style.underline {
        Underline::None => {}
        Underline::Double => {
            line(baseline + size * 0.1);
            line(baseline + size * 0.2);
        }
        Underline::Single => line(baseline + size * 0.12),
        // The accounting underlines lie lower, as on screen.
        Underline::DoubleAccounting => {
            line(baseline + size * 0.28);
            line(baseline + size * 0.38);
        }
        Underline::SingleAccounting => line(baseline + size * 0.3),
    }
    if style.strikethrough {
        line(baseline - size * 0.28);
    }
}

/// How thick Excel prints a thin border, in points; a medium one is twice
/// and a thick one three times as thick.
const THIN: f32 = 0.96;

/// The lines a border of `style` draws from `from` to `to`.
fn push_border(
    items: &mut Vec<Item>,
    style: BorderStyle,
    color: u32,
    from: (f32, f32),
    to: (f32, f32),
) {
    let (width, dash) = match style {
        BorderStyle::Hair => (0.25, Dash::Solid),
        BorderStyle::Thin => (THIN, Dash::Solid),
        BorderStyle::Medium => (2. * THIN, Dash::Solid),
        BorderStyle::Thick => (3. * THIN, Dash::Solid),
        BorderStyle::Double => (0.5, Dash::Solid),
        BorderStyle::Dotted => (0.5, Dash::Dotted),
        BorderStyle::Dashed => (THIN, Dash::Dashed),
        BorderStyle::DashDot => (THIN, Dash::DashDot),
        BorderStyle::DashDotDot => (THIN, Dash::DashDotDot),
        BorderStyle::MediumDashed => (2. * THIN, Dash::Dashed),
        BorderStyle::MediumDashDot | BorderStyle::SlantDashDot => (2. * THIN, Dash::DashDot),
        BorderStyle::MediumDashDotDot => (2. * THIN, Dash::DashDotDot),
    };
    if style == BorderStyle::Double {
        // Two lines either side of the edge.
        let (dx, dy) = if from.1 == to.1 {
            (0., 0.75)
        } else {
            (0.75, 0.)
        };
        for sign in [-1., 1.] {
            items.push(Item::Line {
                from: (from.0 + dx * sign, from.1 + dy * sign),
                to: (to.0 + dx * sign, to.1 + dy * sign),
                width,
                color,
                dash,
            });
        }
        return;
    }
    items.push(Item::Line {
        from,
        to,
        width,
        color,
        dash,
    });
}

/// `text` broken into lines no wider than `room`: at spaces where it can
/// be, inside a word where a word is wider than the room, and at every
/// line break.
pub(crate) fn wrap(text: &str, room: f32, font: &Font, measure: &dyn Measure) -> Vec<String> {
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if measure.width(&candidate, font) <= room || candidate.is_empty() {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // A word wider than the room is broken where it overflows.
            let mut piece = String::new();
            for c in word.chars() {
                piece.push(c);
                if measure.width(&piece, font) > room && piece.chars().count() > 1 {
                    piece.pop();
                    out.push(std::mem::take(&mut piece));
                    piece.push(c);
                }
            }
            line = piece;
        }
        out.push(line);
    }
    out
}

/// A number as it prints in `room` points: General numbers drop decimal
/// places (then go to scientific notation) to fit, numbers in any other
/// format that do not fit print as `###`, as on screen.
fn fit_number(
    n: f64,
    format: Option<&NumberFormat>,
    system: crate::DateSystem,
    font: &Font,
    room: f32,
    measure: &dyn Measure,
) -> String {
    let fits = |text: &str| measure.width(text, font) <= room + 0.01;
    let general = format.is_none_or(NumberFormat::is_general);
    let text = match format {
        Some(f) => f.format_in(n, system),
        None => format_general(n),
    };
    if fits(&text) {
        return text;
    }
    if general {
        let decimals = text.split_once('.').map_or(0, |(_, f)| f.len());
        for d in (0..decimals).rev() {
            let shorter = format_general(format!("{n:.d$}").parse().unwrap_or(n));
            if fits(&shorter) {
                return shorter;
            }
        }
        for d in (0..=5).rev() {
            let code = if d == 0 {
                "0E+00".to_owned()
            } else {
                format!("0.{}E+00", "0".repeat(d))
            };
            let sci = NumberFormat::new(code).format(n);
            if fits(&sci) {
                return sci;
            }
        }
    }
    let hash = measure.width("#", font).max(0.1);
    "#".repeat((room / hash).floor().max(1.) as usize)
}

/// The header and footer of a page.
/// Where the pictures of the header and the footer of page `number` (1 for
/// the first printed one) are on the paper, in points. `scale` is what the
/// page prints at.
pub fn header_pictures_at(
    setup: &PageSetup,
    number: usize,
    context: &HeaderContext,
    paper: (f32, f32),
    scale: f32,
    measure: &dyn Measure,
) -> Vec<(HeaderSlot, Rect)> {
    if setup.header_footer.pictures.is_empty() {
        return Vec::new();
    }
    let mut items = Vec::new();
    header_footer(setup, number, context, paper, scale, measure, &mut items)
}

/// Adds the texts of a page's header and footer, and answers where their
/// pictures go.
fn header_footer(
    setup: &PageSetup,
    number: usize,
    context: &HeaderContext,
    (width, height): (f32, f32),
    scale: f32,
    measure: &dyn Measure,
    items: &mut Vec<Item>,
) -> Vec<(HeaderSlot, Rect)> {
    let mut pictures = Vec::new();
    let hf = &setup.header_footer;
    let (header, footer) = hf.for_page(number);
    let m = &setup.margins;
    let size_scale = if hf.scale_with_doc { scale } else { 1. };
    let (left, right) = if hf.align_with_margins {
        (
            m.left as f32 * POINTS_PER_INCH,
            width - m.right as f32 * POINTS_PER_INCH,
        )
    } else {
        (0.5 * POINTS_PER_INCH, width - 0.5 * POINTS_PER_INCH)
    };
    for (text, top) in [(header, true), (footer, false)] {
        if text.is_empty() {
            continue;
        }
        for (section, part) in split_sections(text).iter().enumerate() {
            if part.is_empty() {
                continue;
            }
            let slot = HeaderSlot {
                pages: hf.pages_of(number),
                footer: !top,
                section,
            };
            let picture = hf.picture(slot);
            let pictured =
                picture.map_or((0., 0.), |p| (p.width * size_scale, p.height * size_scale));
            let lines = render_section(part, context);
            let laid: Vec<Vec<(HeaderRun, Font, f32)>> = lines
                .iter()
                .map(|runs| {
                    runs.iter()
                        .map(|run| {
                            let font = Font {
                                family: run
                                    .family
                                    .clone()
                                    .unwrap_or_else(|| DEFAULT_FONT.to_owned()),
                                size: run.size.unwrap_or(DEFAULT_FONT_POINTS) * size_scale,
                                bold: run.bold,
                                italic: run.italic,
                            };
                            let wide = match run.picture {
                                true => pictured.0,
                                false => measure.width(&run.text, &font),
                            };
                            (run.clone(), font, wide)
                        })
                        .collect()
                })
                .collect();
            let heights: Vec<(f32, f32)> = laid
                .iter()
                .map(|runs| {
                    // A picture stands on the line, which is as tall as
                    // the picture where it is alone.
                    let tall = match runs.iter().any(|r| r.0.picture) {
                        true => pictured.1,
                        false => 0.,
                    };
                    if tall > 0. && runs.iter().all(|r| r.0.picture) {
                        return (tall, tall);
                    }
                    let fonts = runs.iter().filter(|r| !r.0.picture).map(|r| &r.1);
                    let fallback = Font {
                        family: DEFAULT_FONT.to_owned(),
                        size: DEFAULT_FONT_POINTS * size_scale,
                        bold: false,
                        italic: false,
                    };
                    let ascent = fonts
                        .clone()
                        .map(|f| measure.ascent(f))
                        .fold(measure.ascent(&fallback).min(0.), f32::max);
                    let line = runs
                        .iter()
                        .map(|r| measure.line_height(&r.1))
                        .fold(0., f32::max)
                        .max(measure.line_height(&fallback));
                    let ascent = ascent.max(measure.ascent(&fallback));
                    let more = (tall - ascent).max(0.);
                    (ascent + more, line + more)
                })
                .collect();
            let total: f32 = heights.iter().map(|h| h.1).sum();
            let mut y = if top {
                m.header as f32 * POINTS_PER_INCH
            } else {
                height - m.footer as f32 * POINTS_PER_INCH - total
            };
            for (runs, (ascent, line_h)) in laid.iter().zip(heights) {
                let wide: f32 = runs.iter().map(|r| r.2).sum();
                let mut x = match section {
                    0 => left,
                    1 => (width - wide) / 2.,
                    _ => right - wide,
                };
                let baseline = y + ascent;
                for (run, font, w) in runs {
                    if run.picture {
                        if picture.is_some() {
                            let rect = Rect {
                                x,
                                y: baseline - pictured.1,
                                w: pictured.0,
                                h: pictured.1,
                            };
                            pictures.push((slot, rect));
                        }
                        x += w;
                        continue;
                    }
                    let color = if setup.black_and_white {
                        0
                    } else {
                        run.color.unwrap_or(0)
                    };
                    items.push(Item::Text {
                        x,
                        baseline,
                        text: run.text.clone(),
                        font: font.clone(),
                        color,
                        clip: None,
                    });
                    let style = CellStyle {
                        underline: if run.underline {
                            Underline::Single
                        } else {
                            Underline::None
                        },
                        strikethrough: run.strike,
                        ..CellStyle::default()
                    };
                    decorate(items, &style, (x, baseline, *w), font.size, color, None);
                    x += w;
                }
                y += line_h;
            }
        }
    }
    pictures
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print::{Margins, paginate};
    use crate::{Border, Color, StylePatch};

    fn texts(layout: &PageLayout) -> Vec<(&str, f32, f32)> {
        layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text {
                    text, x, baseline, ..
                } => Some((text.as_str(), *x, *baseline)),
                _ => None,
            })
            .collect()
    }

    fn lay(book: &Book, setup: &PageSetup, index: usize) -> PageLayout {
        let sheet = book.first_sheet();
        let p = paginate(book, sheet, setup);
        let ctx = HeaderContext {
            sheet: "Sheet1".into(),
            ..HeaderContext::default()
        };
        layout_page(book, sheet, setup, &p, index, &ApproxMeasure, &ctx)
    }

    #[test]
    fn checkbox_cells_print_boxes_for_true_and_false_only() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (col, input) in (0..).zip(["TRUE", "FALSE", "word", ""]) {
            book.set_input(sheet, CellRef::new(0, col), input).unwrap();
        }
        let patch = StylePatch {
            checkbox: Some(true),
            ..StylePatch::default()
        };
        let row = CellRange::new(CellRef::new(0, 0), CellRef::new(0, 3));
        book.set_style(sheet, row, patch);
        let layout = lay(&book, &PageSetup::default(), 0);
        let words: Vec<&str> = texts(&layout).iter().map(|t| t.0).collect();
        assert_eq!(words, ["word"]);
        // A filled box with its tick, and an outline.
        let shapes: Vec<(bool, bool)> = layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Shape { closed, fill, .. } => Some((*closed, fill.is_some())),
                _ => None,
            })
            .collect();
        assert_eq!(shapes, [(true, true), (false, false), (true, false)]);
    }

    #[test]
    fn cells_land_inside_the_margins() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "Name").unwrap();
        book.set_input(sheet, CellRef::new(0, 1), "42").unwrap();
        let layout = lay(&book, &PageSetup::default(), 0);
        let t = texts(&layout);
        assert_eq!(t.len(), 2);
        // Left aligned text starts past the left margin and its padding.
        assert_eq!(t[0].0, "Name");
        assert!((t[0].1 - (0.7 * 72. + CELL_PAD)).abs() < 0.01);
        // Numbers sit on the right of their cell.
        assert_eq!(t[1].0, "42");
        let right_edge = 0.7 * 72. + 96.;
        assert!((t[1].1 + 11. - (right_edge - CELL_PAD)).abs() < 0.01);
        // Both on the bottom of the first row.
        assert!(t[0].2 > 54. && t[0].2 < 54. + 15.);
        assert_eq!(layout.regions.len(), 1);
    }

    #[test]
    fn cells_print_in_the_books_default_font() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_default_font(crate::DefaultFont {
            family: crate::FontFamily::named("Arial"),
            size: crate::FontSize::from_points(10.),
            row_points: 12.75,
        });
        book.set_input(sheet, CellRef::new(0, 0), "Plain").unwrap();
        book.set_input(sheet, CellRef::new(1, 0), "Own").unwrap();
        let _ = book.set_style(
            sheet,
            CellRange::single(CellRef::new(1, 0)),
            StylePatch {
                font_family: Some(Some(crate::FontFamily::named("Courier New"))),
                ..StylePatch::default()
            },
        );
        let layout = lay(&book, &PageSetup::default(), 0);
        let fonts: Vec<(&str, &str, f32)> = layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, font, .. } => {
                    Some((text.as_str(), font.family.as_str(), font.size))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            fonts,
            [("Plain", "Arial", 10.), ("Own", "Courier New", 10.)]
        );
    }

    #[test]
    fn titles_repeat_on_later_pages() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "Head").unwrap();
        for r in 1..100 {
            book.set_input(sheet, CellRef::new(r, 0), &r.to_string())
                .unwrap();
        }
        let setup = PageSetup {
            title_rows: Some((0, 0)),
            ..PageSetup::default()
        };
        let second = lay(&book, &setup, 1);
        assert_eq!(second.regions.len(), 2);
        let t = texts(&second);
        assert_eq!(t[0].0, "Head");
        // The first body row follows the title row.
        assert!(t[1].2 > t[0].2);
        assert_eq!(t[1].0, "45");
    }

    #[test]
    fn long_text_runs_over_empty_neighbours() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(
            sheet,
            CellRef::new(0, 0),
            "A rather long title for the report",
        )
        .unwrap();
        book.set_input(sheet, CellRef::new(0, 3), "x").unwrap();
        let layout = lay(&book, &PageSetup::default(), 0);
        let Some(Item::Text {
            clip: Some(clip), ..
        }) = layout
            .items
            .iter()
            .find(|i| matches!(i, Item::Text { text, .. } if text.starts_with("A rather")))
        else {
            panic!("no title");
        };
        // It may cover B and C, but stops at D.
        assert!((clip.w - 3. * 48.).abs() < 0.01);
    }

    #[test]
    fn wrapped_text_takes_several_lines_and_numbers_too_wide_show_hashes() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "one two three four five six")
            .unwrap();
        book.set_style(
            sheet,
            CellRange::single(CellRef::new(0, 0)),
            StylePatch {
                wrap: Some(true),
                ..StylePatch::default()
            },
        );
        book.set_row_height(sheet, 0, Some(crate::RowHeight::custom(80.)));
        book.set_input(sheet, CellRef::new(1, 0), "123456789012")
            .unwrap();
        book.set_format(
            sheet,
            CellRange::single(CellRef::new(1, 0)),
            NumberFormat::new("#,##0.00"),
        );
        let layout = lay(&book, &PageSetup::default(), 0);
        let t = texts(&layout);
        let lines: Vec<&str> = t.iter().map(|t| t.0).collect();
        assert!(lines.len() > 3, "{lines:?}");
        assert!(lines.last().unwrap().chars().all(|c| c == '#'));
    }

    #[test]
    fn fills_borders_gridlines_and_headings() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "x").unwrap();
        book.set_input(sheet, CellRef::new(1, 1), "x").unwrap();
        book.set_style(
            sheet,
            CellRange::single(CellRef::new(1, 1)),
            StylePatch {
                fill: Some(Some(Color::rgb(0xFFFF00))),
                bottom: Some(Some(Border {
                    style: BorderStyle::Thick,
                    color: Some(Color::rgb(0xFF0000)),
                })),
                ..StylePatch::default()
            },
        );
        let setup = PageSetup {
            gridlines: true,
            headings: true,
            ..PageSetup::default()
        };
        let layout = lay(&book, &setup, 0);
        assert!(layout.items.iter().any(|i| matches!(
            i,
            Item::Fill {
                color: 0xFFFF00,
                ..
            }
        )));
        assert!(layout.items.iter().any(
            |i| matches!(i, Item::Line { color: 0xFF0000, width, .. } if *width == 3. * THIN)
        ));
        let t = texts(&layout);
        for heading in ["A", "B", "1", "2"] {
            assert!(t.iter().any(|t| t.0 == heading), "{heading}");
        }
        // Columns go by number in R1C1.
        let mut r1c1 = book.clone();
        r1c1.set_reference_style(RefStyle::R1C1);
        let numbered = lay(&r1c1, &setup, 0);
        let numbered = texts(&numbered);
        assert!(!numbered.iter().any(|t| t.0 == "A" || t.0 == "B"));
        assert_eq!(numbered.iter().filter(|t| t.0 == "2").count(), 2);
        let gridlines = layout
            .items
            .iter()
            .filter(|i| matches!(i, Item::Line { color: GRIDLINE_COLOR, width, .. } if *width == GRIDLINE_WIDTH))
            .count();
        assert!(gridlines > 4);
        let bw = PageSetup {
            black_and_white: true,
            ..setup
        };
        let layout = lay(&book, &bw, 0);
        assert!(!layout.items.iter().any(|i| matches!(i, Item::Fill { .. })));
    }

    #[test]
    fn headers_and_footers_sit_in_the_margins() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "x").unwrap();
        let mut setup = PageSetup {
            margins: Margins::default(),
            ..PageSetup::default()
        };
        setup.header_footer.odd_header = "&CPage &P of &N".into();
        setup.header_footer.odd_footer = "&L&A&RRight".into();
        let layout = lay(&book, &setup, 0);
        let t = texts(&layout);
        let header = t.iter().find(|t| t.0 == "Page 1 of 1").expect("header");
        assert!(header.2 < 0.75 * 72. && header.2 > 0.3 * 72.);
        let sheet_name = t.iter().find(|t| t.0 == "Sheet1").expect("footer");
        assert!((sheet_name.1 - 0.7 * 72.).abs() < 0.01);
        assert!(sheet_name.2 > 792. - 0.75 * 72.);
        let right = t.iter().find(|t| t.0 == "Right").expect("right");
        assert!((right.1 + 5. * 5.5 - (612. - 0.7 * 72.)).abs() < 0.01);
    }

    #[test]
    fn merged_cells_centre_across_their_block() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "Mid").unwrap();
        book.merge(
            sheet,
            CellRange::new(CellRef::new(0, 0), CellRef::new(0, 3)),
        )
        .unwrap();
        book.set_style(
            sheet,
            CellRange::single(CellRef::new(0, 0)),
            StylePatch {
                h_align: Some(HAlign::Center),
                ..StylePatch::default()
            },
        );
        book.set_input(sheet, CellRef::new(1, 3), "1").unwrap();
        let layout = lay(&book, &PageSetup::default(), 0);
        let t = texts(&layout);
        let mid = t.iter().find(|t| t.0 == "Mid").unwrap();
        let centre = 0.7 * 72. + 2. * 48.;
        assert!((mid.1 + 3. * 5.5 / 2. - centre).abs() < 0.01);
    }

    #[test]
    fn filled_centred_across_underlined_and_raised_cells_print_as_on_screen() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut put = |cell: &str, text: &str, patch: StylePatch| {
            let at: CellRef = cell.parse().unwrap();
            if !text.is_empty() {
                book.set_input(sheet, at, text).unwrap();
            }
            book.set_style(sheet, CellRange::single(at), patch);
        };
        let align = |h: HAlign| StylePatch {
            h_align: Some(h),
            ..StylePatch::default()
        };
        // A letter is 5.5 wide and a column 48 (44 without its padding).
        put("A1", "ab", align(HAlign::Fill));
        for (cell, text) in [("A2", "Mid"), ("B2", ""), ("C2", "")] {
            put(cell, text, align(HAlign::CenterAcross));
        }
        let line = |u: Underline| StylePatch {
            underline: Some(u),
            ..StylePatch::default()
        };
        put("A3", "x", line(Underline::SingleAccounting));
        put("A4", "x", line(Underline::Single));
        let raised = StylePatch {
            script: Some(crate::Script::Superscript),
            ..StylePatch::default()
        };
        put("A5", "up", raised);
        put("B5", "on", StylePatch::default());
        let layout = lay(&book, &PageSetup::default(), 0);
        let t = texts(&layout);
        let left = 0.7 * 72.;
        assert!(t.iter().any(|t| t.0.starts_with("abab")), "{t:?}");
        let mid = t.iter().find(|t| t.0 == "Mid").unwrap();
        assert!((mid.1 + 1.5 * 5.5 - (left + 1.5 * 48.)).abs() < 0.01);
        let mut lines: Vec<(f32, f32)> = layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Line { from, to, .. } => Some((to.0 - from.0, from.1)),
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert!(lines[0].0 > 40. && lines[1].0 < 6., "{lines:?}");
        let baseline = |text: &str| t.iter().find(|t| t.0 == text).unwrap().2;
        assert!(baseline("up") < baseline("on"));
    }

    #[test]
    fn justified_and_distributed_lines_reach_both_edges() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        // A column takes eight letters of 5.5: two words on each line.
        for (row, align) in [(0, HAlign::Justify), (1, HAlign::Distributed)] {
            let at = CellRef::new(row, 0);
            book.set_input(sheet, at, "aa bbb ccc ddd").unwrap();
            let patch = StylePatch {
                h_align: Some(align),
                ..StylePatch::default()
            };
            book.set_style(sheet, CellRange::single(at), patch);
        }
        let layout = lay(&book, &PageSetup::default(), 0);
        let t = texts(&layout);
        let (left, right) = (0.7 * 72. + 2., 0.7 * 72. + 46.);
        let bb: Vec<f32> = t.iter().filter(|t| t.0 == "bbb").map(|t| t.1).collect();
        assert_eq!(bb.len(), 2, "{t:?}");
        assert!(bb.iter().all(|x| (x + 16.5 - right).abs() < 0.01), "{t:?}");
        // The last line of a justified paragraph stays at the left.
        assert!(
            t.iter()
                .any(|t| t.0 == "ccc ddd" && (t.1 - left).abs() < 0.01)
        );
        let dd = t.iter().find(|t| t.0 == "ddd").unwrap();
        assert!((dd.1 + 16.5 - right).abs() < 0.01);
    }

    #[test]
    fn a_gradient_prints_in_strips_from_one_colour_to_the_other() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let gradient = crate::Gradient {
            kind: crate::GradientKind::Linear { degree: 0. },
            stops: vec![(0., Color::rgb(0xFF0000)), (1., Color::rgb(0x0000FF))],
        };
        let at = CellRange::single(CellRef::new(0, 0));
        let patch = StylePatch {
            gradient: Some(Some(crate::GradientFill::of(&gradient))),
            ..StylePatch::default()
        };
        book.set_style(sheet, at, patch);
        book.set_input(sheet, CellRef::new(0, 0), "x").unwrap();
        let layout = lay(&book, &PageSetup::default(), 0);
        let fills: Vec<(Rect, u32)> = layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill { rect, color } => Some((*rect, *color)),
                _ => None,
            })
            .collect();
        assert!(fills.len() > 16, "{}", fills.len());
        let (first, last) = (fills[0], fills[fills.len() - 1]);
        assert!(first.1 >> 16 > 0xF0 && last.1 & 0xFF > 0xF0);
        assert!((last.0.right() - first.0.x - 48.).abs() < 0.01);
        // In black and white no fill prints.
        let plain = PageSetup {
            black_and_white: true,
            ..PageSetup::default()
        };
        let items = lay(&book, &plain, 0).items;
        assert!(!items.iter().any(|i| matches!(i, Item::Fill { .. })));
    }

    #[test]
    fn regions_locate_cells() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "x").unwrap();
        book.set_input(sheet, CellRef::new(3, 2), "x").unwrap();
        let layout = lay(&book, &PageSetup::default(), 0);
        let r = &layout.regions[0];
        let (x, y) = r.locate(CellRef::new(1, 1), 10., 5., layout.scale).unwrap();
        assert!((x - (0.7 * 72. + 48. + 10.)).abs() < 0.01);
        assert!((y - (0.75 * 72. + 15. + 5.)).abs() < 0.01);
        let cover = r
            .cover(CellRange::new(CellRef::new(2, 1), CellRef::new(9, 9)))
            .unwrap();
        assert!((cover.right() - r.clip.right()).abs() < 0.01);
    }

    #[test]
    fn turned_text_data_bars_and_icons_print() {
        use crate::{ConditionalRule, DataBar, IconSet, IconStyle, Rotation, Rule};
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), "Upright")
            .unwrap();
        book.set_style(
            sheet,
            CellRange::single(CellRef::new(0, 0)),
            StylePatch {
                rotation: Some(Rotation::Degrees(90)),
                ..StylePatch::default()
            },
        );
        for r in 1..4 {
            book.set_input(sheet, CellRef::new(r, 0), &(r * 10).to_string())
                .unwrap();
        }
        let range = CellRange::new(CellRef::new(1, 0), CellRef::new(3, 0));
        book.set_conditional_rules(
            sheet,
            vec![
                ConditionalRule::new(
                    vec![range],
                    Rule::DataBar(DataBar {
                        gradient: false,
                        ..DataBar::new(crate::Color::rgb(0x638EC6))
                    }),
                    StylePatch::default(),
                ),
                ConditionalRule::new(
                    vec![range],
                    Rule::IconSet(IconSet::new(IconStyle::Arrows3)),
                    StylePatch::default(),
                ),
            ],
        );
        let layout = lay(&book, &PageSetup::default(), 0);
        let turned = layout.items.iter().find_map(|i| match i {
            Item::Turned {
                text,
                degrees,
                bounds,
                ..
            } => Some((text.clone(), *degrees, *bounds)),
            _ => None,
        });
        let (text, degrees, bounds) = turned.expect("the heading is turned");
        assert_eq!((text.as_str(), degrees), ("Upright", 90.));
        assert!(bounds.h > bounds.w, "standing up: {bounds:?}");
        let bars = layout
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    Item::Fill {
                        color: 0x638EC6,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(bars, 3);
        let t = texts(&layout);
        for arrow in ["\u{2193}", "\u{2192}", "\u{2191}"] {
            assert!(t.iter().any(|t| t.0 == arrow), "{arrow}");
        }
    }

    #[test]
    fn negative_data_bars_print_left_of_a_dotted_axis_in_gradient_bands() {
        use crate::{ConditionalRule, DataBar, Rule};
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, n) in ["-40", "60"].into_iter().enumerate() {
            book.set_input(sheet, CellRef::new(r as u32, 0), n).unwrap();
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 0));
        let bar = DataBar::excel(crate::Color::rgb(0x638EC6));
        book.set_conditional_rules(
            sheet,
            vec![ConditionalRule::new(
                vec![range],
                Rule::DataBar(bar),
                StylePatch::default(),
            )],
        );
        let layout = lay(&book, &PageSetup::default(), 0);
        let axes: Vec<f32> = layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Line {
                    from,
                    to,
                    dash: Dash::Dotted,
                    color: 0,
                    ..
                } if from.0 == to.0 => Some(from.0),
                _ => None,
            })
            .collect();
        assert_eq!(axes.len(), 2, "an axis in each cell");
        let fills = |color: u32| -> Vec<Rect> {
            layout
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Fill { rect, color: c } if *c == color => Some(*rect),
                    _ => None,
                })
                .collect()
        };
        // The bands nearest the axis are the bar's own colour, nearly.
        let red = fills(0xFF0000);
        assert!(red.is_empty(), "a gradient has no band of the bare colour");
        let reds: Vec<Rect> = layout
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill { rect, color } if color >> 16 == 0xFF && color & 0xFFFF < 0xF0F0 => {
                    Some(*rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(reds.len(), 8, "eight bands");
        let right = reds.iter().map(|r| r.x + r.w).fold(0., f32::max);
        assert!(
            (right - axes[0]).abs() < 0.01,
            "the negative bar ends at the axis"
        );
    }

    #[test]
    fn general_numbers_too_wide_go_scientific_then_hashes() {
        let font = Font {
            family: "x".into(),
            size: 10.,
            bold: false,
            italic: false,
        };
        let fit = |room| {
            fit_number(
                123_456_789.,
                None,
                crate::DateSystem::From1900,
                &font,
                room,
                &ApproxMeasure,
            )
        };
        assert_eq!(fit(45.), "123456789");
        assert_eq!(fit(30.), "1E+08");
        assert_eq!(fit(12.), "##");
    }

    #[test]
    fn a_sections_colour_prints_over_the_cells() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.apply(&[(s, CellRef::new(0, 0), "5".to_owned())]);
        let all = CellRange::single(CellRef::new(0, 0));
        book.set_format(s, all, crate::NumberFormat::new("[Red]0"));
        let blue = crate::StylePatch {
            font_color: Some(Some(Color::rgb(0x0000FF))),
            ..crate::StylePatch::default()
        };
        book.set_style(s, all, blue);
        let layout = lay(&book, &PageSetup::default(), 0);
        let color = layout.items.iter().find_map(|i| match i {
            Item::Text { text, color, .. } if text == "5" => Some(*color),
            _ => None,
        });
        assert_eq!(color, Some(0xFF0000));
    }

    #[test]
    fn rich_text_prints_run_by_run() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let rich = crate::RichText {
            runs: vec![
                crate::TextRun {
                    text: "E=mc".into(),
                    font: None,
                },
                crate::TextRun {
                    text: "2".into(),
                    font: Some(crate::RunFont {
                        vert_align: crate::VertAlign::Superscript,
                        bold: true,
                        color: Some(Color::rgb(0xFF0000)),
                        ..crate::RunFont::default()
                    }),
                },
            ],
            phonetic: String::new(),
        };
        book.load_rich(s, CellRef::new(0, 0), &rich);
        let layout = lay(&book, &PageSetup::default(), 0);
        let pieces: Vec<&Item> = layout
            .items
            .iter()
            .filter(|i| matches!(i, Item::Text { text, .. } if text == "E=mc" || text == "2"))
            .collect();
        let [
            Item::Text {
                x: x1,
                baseline: b1,
                font: f1,
                ..
            },
            Item::Text {
                x: x2,
                baseline: b2,
                font: f2,
                color,
                ..
            },
        ] = pieces[..]
        else {
            panic!("two pieces: {pieces:?}");
        };
        assert!(x2 > x1, "the second run follows the first");
        assert!(b2 < b1, "raised");
        assert!(f2.bold && !f1.bold);
        assert!(f2.size < f1.size, "smaller");
        assert_eq!(*color, 0xFF0000);
    }

    #[test]
    fn wrap_breaks_long_words() {
        let font = Font {
            family: "x".into(),
            size: 10.,
            bold: false,
            italic: false,
        };
        let lines = wrap("abcdefghij kl", 20., &font, &ApproxMeasure);
        assert_eq!(lines, ["abcd", "efgh", "ij", "kl"]);
    }
}
