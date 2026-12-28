//! Turning a sheet and its page setup into pages: which rows and columns
//! each page prints, at what scale, with which titles repeated.
//!
//! As in Excel: the printable part of the paper is what the margins leave;
//! each print area (or, without one, the block of used cells) is cut into
//! bands of whole columns that fit across it and bands of whole rows that
//! fit down it, a manual break always starting a new band; rows and
//! columns repeated as titles take their room on every page they are
//! printed on (every page whose band starts after them); pages run down
//! then over, or over then down. Fitting to pages finds the largest whole
//! percent, from 10 to 100, at which the bands number no more than asked;
//! as in Excel, manual breaks across an axis fitted to a number of pages
//! are ignored, and those across an axis left to take as many pages as it
//! needs still break.
//!
//! Without a print area the pages end, as in Excel, with the last one that
//! something prints on, in the order they print; blank pages before it are
//! pages like any other. A sheet with something in its last cell has
//! millions, so they are kept as their bands ([`Pages`]) and each page is
//! made when it is asked for.

use std::collections::BTreeSet;

use super::{POINTS_PER_INCH, PageOrder, PageSetup};
use crate::{Book, CellRange, SheetId};

/// A pagination's room for rounding: a line that overshoots the page by
/// less than this still fits.
const SLACK: f32 = 0.01;

/// A run of rows or columns, first and last.
type Band = (u32, u32);

/// One printed page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    /// Which print area it prints, by index (0 without one).
    pub area: usize,
    /// The rows and columns of the sheet it prints, inclusive.
    pub rows: (u32, u32),
    pub cols: (u32, u32),
    /// The title rows and columns printed before them, if any.
    pub title_rows: Option<(u32, u32)>,
    pub title_cols: Option<(u32, u32)>,
}

/// How column widths and row heights turn into printed points. Files
/// store widths in digits of the default font; what a digit is, and the
/// height of a row nobody sized, depend on the screen the spreadsheet
/// lays out on. Windows Excel (and the file format's definition) uses a
/// 7-pixel digit at 96 pixels to the inch; Excel for Mac a 6-pixel digit
/// at 72, with Calibri 11 rows 14 points high rather than 15.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// The width of a digit of the default font, in pixels.
    pub digit_px: f32,
    /// Points to the pixel.
    pub points_per_px: f32,
    /// The width of a column nobody sized, in pixels.
    pub default_col_px: f32,
    /// The height of a row nobody sized, in points, when not the book's.
    pub default_row_points: Option<f32>,
}

impl Geometry {
    /// Excel for Windows, the file format's own definition: what zcel
    /// prints with.
    pub const WINDOWS: Self = Self {
        digit_px: 7.,
        points_per_px: 0.75,
        default_col_px: 64.,
        default_row_points: None,
    };

    /// Excel for Mac with Calibri 11 as the default font, for comparing
    /// page breaks with it.
    pub const MAC: Self = Self {
        digit_px: 6.,
        points_per_px: 1.,
        default_col_px: 55.,
        default_row_points: Some(14.),
    };

    /// A width in digits, as files store it, in pixels: Excel's
    /// `Truncate(((256 * width + Truncate(128 / digit)) / 256) * digit)`.
    pub fn width_px(&self, chars: f32) -> f32 {
        let pad = (128. / self.digit_px).trunc();
        (((256. * chars + pad) / 256.) * self.digit_px).trunc()
    }
}

/// The width in pixels of a column nobody sized on a sheet whose columns
/// are `digits` wide by default (`baseColWidth`), where a digit takes
/// `digit` pixels: the digits and their padding, up to a multiple of 8.
pub fn base_col_px(digits: u32, digit: f32) -> f32 {
    let padding = 2. * (digit / 4.).ceil() + 1.;
    ((digits as f32 * digit + padding) / 8.).ceil() * 8.
}

impl Default for Geometry {
    fn default() -> Self {
        Self::WINDOWS
    }
}

/// A sheet's pages and how they print.
#[derive(Debug, Clone, PartialEq)]
pub struct Pagination {
    pub pages: Pages,
    /// The factor everything is drawn at.
    pub scale: f32,
    /// The paper in points, turned for the orientation.
    pub paper: (f32, f32),
    pub geometry: Geometry,
}

/// A sheet's pages in the order they print, each made when it is asked
/// for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pages {
    areas: Vec<AreaBands>,
    order: PageOrder,
    title_rows: Option<Band>,
    title_cols: Option<Band>,
    count: usize,
}

impl Pages {
    /// One page that holds all of `range`.
    pub(super) fn single(range: CellRange) -> Self {
        Self {
            areas: vec![AreaBands {
                range,
                rows: vec![(range.start.row, range.end.row)],
                cols: vec![(range.start.col, range.end.col)],
            }],
            count: 1,
            ..Self::default()
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Page `index`, counting from 0.
    pub fn get(&self, index: usize) -> Option<Page> {
        if index >= self.count {
            return None;
        }
        let mut left = index;
        for (area, bands) in self.areas.iter().enumerate() {
            let (down, across) = (bands.rows.len(), bands.cols.len());
            if left < down * across {
                let (r, c) = match self.order {
                    PageOrder::DownThenOver => (left % down, left / down),
                    PageOrder::OverThenDown => (left / across, left % across),
                };
                let (rows, cols) = (bands.rows[r], bands.cols[c]);
                return Some(Page {
                    area,
                    rows,
                    cols,
                    title_rows: titles_before(self.title_rows, rows.0),
                    title_cols: titles_before(self.title_cols, cols.0),
                });
            }
            left -= down * across;
        }
        None
    }

    pub fn iter(&self) -> impl Iterator<Item = Page> + '_ {
        (0..self.count).map_while(|i| self.get(i))
    }

    /// Whether some page prints rows after `row`, and columns after `col`.
    pub(crate) fn go_past(&self, row: u32, col: u32) -> (bool, bool) {
        let mut before = 0;
        let mut past = (false, false);
        for bands in &self.areas {
            // The first page of a band, among those of its area.
            let (row_step, col_step) = match self.order {
                PageOrder::DownThenOver => (1, bands.rows.len()),
                PageOrder::OverThenDown => (bands.cols.len(), 1),
            };
            let some = |bands: &[Band], step: usize, line: u32| {
                let next = bands.partition_point(|b| b.0 <= line);
                next < bands.len() && before + next * step < self.count
            };
            past.0 |= some(&bands.rows, row_step, row);
            past.1 |= some(&bands.cols, col_step, col);
            before += bands.rows.len() * bands.cols.len();
        }
        past
    }

    /// Ends the pages with the last that something of `sheet` prints on:
    /// the pages of its used cells, which are one area.
    fn end_with_the_last_used(&mut self, book: &Book, sheet: SheetId) {
        let [bands] = &self.areas[..] else {
            return;
        };
        let (down, across) = (bands.rows.len(), bands.cols.len());
        let last = |bands: &[Band], titles: Option<Band>, lo: u32, hi: u32| {
            let end = bands.len() - 1;
            // Titles print again on every page after them.
            let again =
                titles.is_some_and(|(t0, t1)| lo <= t1 && hi >= t0 && bands[end].0 > lo.max(t0));
            if again {
                end
            } else {
                bands.partition_point(|b| b.1 < hi).min(end)
            }
        };
        let mut count = 1;
        book.each_printed(sheet, bands.range, &mut |block| {
            let r = last(&bands.rows, self.title_rows, block.start.row, block.end.row);
            let c = last(&bands.cols, self.title_cols, block.start.col, block.end.col);
            let index = match self.order {
                PageOrder::DownThenOver => c * down + r,
                PageOrder::OverThenDown => r * across + c,
            };
            count = count.max(index + 1);
            count < self.count
        });
        self.count = count;
    }
}

/// The bands a sheet's print areas are cut into: its pages without the
/// product of the bands down and across, which on a sheet with something
/// in its last cell is millions of pages.
#[derive(Debug, Clone, PartialEq)]
pub struct PageBands {
    pub areas: Vec<AreaBands>,
    /// The factor everything is drawn at.
    pub scale: f32,
}

/// A print area and the bands of rows and of columns its pages take,
/// each its first and last line.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaBands {
    pub range: CellRange,
    pub rows: Vec<(u32, u32)>,
    pub cols: Vec<(u32, u32)>,
}

/// The sizes of a run of lines, in points, from `first`.
struct Lines {
    first: u32,
    sizes: Vec<f32>,
    /// What the lines before each one take together, and all of them last.
    before: Vec<f64>,
}

impl Lines {
    fn new(first: u32, sizes: Vec<f32>) -> Self {
        let mut before = Vec::with_capacity(sizes.len() + 1);
        let mut sum = 0.;
        before.push(sum);
        for size in &sizes {
            sum += f64::from(*size);
            before.push(sum);
        }
        Self {
            first,
            sizes,
            before,
        }
    }

    fn size(&self, line: u32) -> f32 {
        line.checked_sub(self.first)
            .and_then(|i| self.sizes.get(i as usize))
            .copied()
            .unwrap_or(0.)
    }

    /// The total size of `lo..=hi`, lines outside the run counting as
    /// nothing.
    fn total(&self, lo: u32, hi: u32) -> f32 {
        let at = |line: u32| (line.saturating_sub(self.first) as usize).min(self.sizes.len());
        (self.before[at(hi + 1)] - self.before[at(lo)]) as f32
    }
}

/// The lines of a sheet's axis from `lo` to `hi` and their sizes.
fn row_lines(book: &Book, sheet: SheetId, lo: u32, hi: u32, geo: &Geometry) -> Lines {
    let sizes = (lo..=hi).map(|r| row_points(book, sheet, r, geo));
    Lines::new(lo, sizes.collect())
}

fn col_lines(book: &Book, sheet: SheetId, lo: u32, hi: u32, geo: &Geometry) -> Lines {
    let sizes = (lo..=hi).map(|c| col_points(book, sheet, c, geo));
    Lines::new(lo, sizes.collect())
}

/// The height a row prints at before scaling, in points; nothing when it
/// is hidden.
pub(crate) fn row_points(book: &Book, sheet: SheetId, row: u32, geo: &Geometry) -> f32 {
    if book.is_row_hidden(sheet, row) {
        return 0.;
    }
    match (book.row_height(sheet, row), geo.default_row_points) {
        (None, Some(points)) => points,
        _ => book.row_points(sheet, row),
    }
}

/// The width a column prints at before scaling, in points: its width in
/// pixels of the default font's digit (see [`Geometry`]); nothing when it
/// is hidden.
pub(crate) fn col_points(book: &Book, sheet: SheetId, col: u32, geo: &Geometry) -> f32 {
    if book.is_col_hidden(sheet, col) {
        return 0.;
    }
    let px = book
        .col_width(sheet, col)
        .map_or(geo.default_col_px, |chars| geo.width_px(chars));
    px * geo.points_per_px
}

/// The room headings take: the row numbers' column and the column
/// letters' row, in points before scaling.
pub(crate) fn heading_sizes(setup: &PageSetup, last_row: u32) -> (f32, f32) {
    if !setup.headings {
        return (0., 0.);
    }
    let digits = (last_row + 1).to_string().len() as f32;
    ((digits * 7. + 18.) * 0.75, crate::DEFAULT_ROW_POINTS)
}

/// The bands `lines` from `lo` to `hi` fall into when each page holds
/// `room(first line of the page)` points, breaking before every line in
/// `breaks`.
fn bands(
    lines: &Lines,
    lo: u32,
    hi: u32,
    room: impl Fn(u32) -> f32,
    breaks: Option<&BTreeSet<u32>>,
) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut start = lo;
    let mut used = 0.;
    let mut any = false;
    for line in lo..=hi {
        let size = lines.size(line);
        let forced = breaks.is_some_and(|b| b.contains(&line));
        if line > start && (forced || (any && size > 0. && used + size > room(start) + SLACK)) {
            out.push((start, line - 1));
            start = line;
            used = 0.;
            any = false;
        }
        if size > 0. {
            used += size;
            any = true;
        }
    }
    out.push((start, hi));
    out
}

/// The titles printed on a page whose band starts at `first`: those
/// before it.
fn titles_before(titles: Option<(u32, u32)>, first: u32) -> Option<(u32, u32)> {
    let (lo, hi) = titles?;
    (first > lo).then(|| (lo, hi.min(first - 1)))
}

/// The ranges a sheet prints: its print areas, or the block of its used
/// cells. Areas of whole rows or columns stop at the used cells.
pub(crate) fn print_ranges(book: &Book, sheet: SheetId, setup: &PageSetup) -> Vec<CellRange> {
    let used = book.print_extent(sheet);
    if setup.print_area.is_empty() {
        return used.into_iter().collect();
    }
    setup
        .print_area
        .iter()
        .filter_map(|area| {
            if !area.is_whole_rows() && !area.is_whole_columns() {
                return Some(*area);
            }
            let used = used?;
            let (r0, r1) = if area.is_whole_columns() {
                (used.start.row, used.end.row)
            } else {
                (area.start.row, area.end.row)
            };
            let (c0, c1) = if area.is_whole_rows() {
                (used.start.col, used.end.col)
            } else {
                (area.start.col, area.end.col)
            };
            Some(CellRange::new(
                crate::CellRef::new(r0, c0),
                crate::CellRef::new(r1, c1),
            ))
        })
        .collect()
}

/// A sheet's pages with `setup`.
pub fn paginate(book: &Book, sheet: SheetId, setup: &PageSetup) -> Pagination {
    paginate_with(book, sheet, setup, Geometry::default())
}

/// A sheet's pages with `setup`, its lines measured as `geometry` has
/// them.
pub fn paginate_with(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    geometry: Geometry,
) -> Pagination {
    let paper = setup.paper_points();
    // A chart sheet is a page of its own, which the chart fills.
    if book.is_chart_sheet(sheet) {
        return Pagination {
            pages: Pages {
                areas: vec![AreaBands {
                    range: CellRange::single(crate::CellRef::new(0, 0)),
                    rows: vec![(0, 0)],
                    cols: vec![(0, 0)],
                }],
                count: usize::from(book.sheet_chart(sheet).is_some()),
                ..Pages::default()
            },
            scale: 1.,
            paper,
            geometry,
        };
    }
    let PageBands { areas, scale } = page_bands_with(book, sheet, setup, geometry);
    let mut pages = Pages {
        count: areas.iter().map(|a| a.rows.len() * a.cols.len()).sum(),
        areas,
        order: setup.page_order,
        title_rows: setup.title_rows,
        title_cols: setup.title_cols,
    };
    if setup.print_area.is_empty() {
        pages.end_with_the_last_used(book, sheet);
    }
    Pagination {
        pages,
        scale,
        paper,
        geometry,
    }
}

/// What each of a sheet's print areas is cut into with `setup`, and the
/// scale: nothing for a chart sheet, which is one page.
pub fn page_bands(book: &Book, sheet: SheetId, setup: &PageSetup) -> PageBands {
    page_bands_with(book, sheet, setup, Geometry::default())
}

fn page_bands_with(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    geometry: Geometry,
) -> PageBands {
    if book.is_chart_sheet(sheet) {
        return PageBands {
            areas: Vec::new(),
            scale: 1.,
        };
    }
    let paper = setup.paper_points();
    let ranges = print_ranges(book, sheet, setup);
    let m = &setup.margins;
    let printable = (
        (paper.0 - (m.left + m.right) as f32 * POINTS_PER_INCH).max(POINTS_PER_INCH / 2.),
        (paper.1 - (m.top + m.bottom) as f32 * POINTS_PER_INCH).max(POINTS_PER_INCH / 2.),
    );
    let areas: Vec<AreaLines> = ranges
        .iter()
        .map(|r| AreaLines::new(book, sheet, setup, *r, &geometry))
        .collect();
    let scale = if setup.fit_to_page {
        fit_scale(setup, &areas, printable)
    } else {
        setup.scale_factor()
    };
    let row_breaks = pivot_breaks(book, sheet, setup);
    let breaks = Some(kept_breaks(setup, &row_breaks));
    let areas = areas.iter().map(|area| {
        let (rows, cols) = area.bands(setup, printable, scale, breaks);
        AreaBands {
            range: area.range,
            rows,
            cols,
        }
    });
    PageBands {
        areas: areas.collect(),
        scale,
    }
}

/// The manual breaks across the rows, with those the sheet's pivot tables
/// ask for after the items of a field (Field Settings).
fn pivot_breaks<'a>(
    book: &Book,
    sheet: SheetId,
    setup: &'a PageSetup,
) -> std::borrow::Cow<'a, BTreeSet<u32>> {
    let asked = book.pivot_page_breaks(sheet);
    if asked.is_empty() {
        return std::borrow::Cow::Borrowed(&setup.row_breaks);
    }
    let own = setup.row_breaks.iter().copied();
    std::borrow::Cow::Owned(own.chain(asked).collect())
}

/// The manual breaks that count: all of them, except across an axis
/// fitted to a number of pages.
fn kept_breaks<'a>(
    setup: &'a PageSetup,
    rows: &'a BTreeSet<u32>,
) -> (&'a BTreeSet<u32>, &'a BTreeSet<u32>) {
    static NONE: BTreeSet<u32> = BTreeSet::new();
    let fitted = |pages: u32| setup.fit_to_page && pages > 0;
    (
        if fitted(setup.fit_height) {
            &NONE
        } else {
            rows
        },
        if fitted(setup.fit_width) {
            &NONE
        } else {
            &setup.col_breaks
        },
    )
}

/// One print area with the sizes of its lines and of the titles.
struct AreaLines {
    range: CellRange,
    rows: Lines,
    cols: Lines,
    /// Room the headings take across and down.
    headings: (f32, f32),
}

impl AreaLines {
    fn new(
        book: &Book,
        sheet: SheetId,
        setup: &PageSetup,
        range: CellRange,
        geo: &Geometry,
    ) -> Self {
        // Titles can lie outside the area; their sizes are needed too.
        let row_lo = setup
            .title_rows
            .map_or(range.start.row, |t| t.0.min(range.start.row));
        let col_lo = setup
            .title_cols
            .map_or(range.start.col, |t| t.0.min(range.start.col));
        Self {
            range,
            rows: row_lines(book, sheet, row_lo, range.end.row, geo),
            cols: col_lines(book, sheet, col_lo, range.end.col, geo),
            headings: heading_sizes(setup, range.end.row),
        }
    }

    /// The bands of rows and of columns at `scale`.
    fn bands(
        &self,
        setup: &PageSetup,
        printable: (f32, f32),
        scale: f32,
        breaks: Option<(&BTreeSet<u32>, &BTreeSet<u32>)>,
    ) -> (Vec<Band>, Vec<Band>) {
        let r = self.range;
        let rows = bands(
            &self.rows,
            r.start.row,
            r.end.row,
            |first| {
                let titles = titles_before(setup.title_rows, first)
                    .map_or(0., |(lo, hi)| self.rows.total(lo, hi));
                printable.1 / scale - titles - self.headings.1
            },
            breaks.map(|b| b.0),
        );
        let cols = bands(
            &self.cols,
            r.start.col,
            r.end.col,
            |first| {
                let titles = titles_before(setup.title_cols, first)
                    .map_or(0., |(lo, hi)| self.cols.total(lo, hi));
                printable.0 / scale - titles - self.headings.0
            },
            breaks.map(|b| b.1),
        );
        (rows, cols)
    }
}

/// The scale that fits every area into the pages asked for: the largest
/// whole percent from 10 to 100 that does.
fn fit_scale(setup: &PageSetup, areas: &[AreaLines], printable: (f32, f32)) -> f32 {
    let fits = |percent: u32| {
        let scale = percent as f32 / 100.;
        areas.iter().all(|a| {
            let (rows, cols) = a.bands(
                setup,
                printable,
                scale,
                Some(kept_breaks(setup, &setup.row_breaks)),
            );
            (setup.fit_width == 0 || cols.len() as u32 <= setup.fit_width)
                && (setup.fit_height == 0 || rows.len() as u32 <= setup.fit_height)
        })
    };
    if fits(100) {
        return 1.;
    }
    // Fewer pages never come of a larger scale, so search.
    let (mut lo, mut hi) = (10, 100);
    if !fits(lo) {
        return 0.1;
    }
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo as f32 / 100.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print::Orientation;
    use crate::{CellRef, RowHeight};

    /// A sheet with `rows` rows and `cols` columns of numbers.
    fn book(rows: u32, cols: u32) -> (Book, SheetId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for r in 0..rows {
            for c in 0..cols {
                book.set_input(sheet, CellRef::new(r, c), "1").unwrap();
            }
        }
        (book, sheet)
    }

    /// Every block that prints is looked at for the lines of it that show,
    /// and a million of them can be hidden.
    #[test]
    fn many_formatted_columns_of_hidden_rows_are_paged_without_waiting() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..2000 {
            let at = CellRef::new(500_000 + row, 0);
            book.set_input(sheet, at, "1").unwrap();
        }
        for col in 0..300 {
            let ends = (CellRef::new(1, col), CellRef::new(499_999 + col, col));
            let fill = crate::StylePatch {
                fill: Some(Some(crate::Color::rgb(col))),
                ..Default::default()
            };
            book.set_style(sheet, crate::CellRange::new(ends.0, ends.1), fill);
        }
        book.set_lines_hidden(sheet, crate::Axis::Rows, 1..600_000, true);
        let started = std::time::Instant::now();
        assert_eq!(paginate(&book, sheet, &PageSetup::default()).pages.count, 1);
        // A fraction of a second, and a minute when each block's rows are
        // gone through one by one.
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }

    #[test]
    fn titles_longer_than_a_page_are_not_summed_line_by_line() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let last = CellRef::new(299_999, 0);
        book.set_input(sheet, last, "1").unwrap();
        let setup = PageSetup {
            title_rows: Some((0, 299_999)),
            ..PageSetup::default()
        };
        // A page of 45 rows, then one for each row, the titles leaving
        // none of them room: summing them for each would take minutes.
        let started = std::time::Instant::now();
        let bands = page_bands(&book, sheet, &setup);
        assert_eq!(bands.areas[0].rows.len(), 1 + 300_000 - 45);
        assert!(started.elapsed().as_secs() < 20);
    }

    #[test]
    fn a_letter_page_holds_what_its_margins_leave() {
        // Letter portrait with Normal margins: 792 - 108 = 684 points down,
        // 45 rows of 15 points; 612 - 100.8 = 511.2 across, 10 columns of
        // 48 points.
        let (book, sheet) = book(100, 12);
        let p = paginate(&book, sheet, &PageSetup::default());
        assert_eq!(p.scale, 1.);
        let firsts: Vec<(u32, u32)> = p.pages.iter().map(|p| (p.rows.0, p.cols.0)).collect();
        assert_eq!(
            firsts,
            [(0, 0), (45, 0), (90, 0), (0, 10), (45, 10), (90, 10)]
        );
        assert_eq!(p.pages.get(0).unwrap().rows, (0, 44));
        assert_eq!(p.pages.get(0).unwrap().cols, (0, 9));
        assert_eq!(p.pages.get(2).unwrap().rows, (90, 99));
    }

    #[test]
    fn page_order_over_then_down() {
        let (book, sheet) = book(100, 12);
        let setup = PageSetup {
            page_order: PageOrder::OverThenDown,
            ..PageSetup::default()
        };
        let firsts: Vec<(u32, u32)> = paginate(&book, sheet, &setup)
            .pages
            .iter()
            .map(|p| (p.rows.0, p.cols.0))
            .collect();
        assert_eq!(firsts[..3], [(0, 0), (0, 10), (45, 0)]);
    }

    #[test]
    fn scaling_landscape_and_breaks() {
        let (book, sheet) = book(100, 12);
        let mut setup = PageSetup {
            scale: 50,
            ..PageSetup::default()
        };
        let p = paginate(&book, sheet, &setup);
        assert_eq!(p.pages.len(), 2);
        assert_eq!(p.pages.get(0).unwrap().rows, (0, 90));
        setup.scale = 100;
        setup.orientation = Orientation::Landscape;
        setup.row_breaks = [20].into();
        let p = paginate(&book, sheet, &setup);
        assert_eq!(p.pages.get(0).unwrap().rows, (0, 19));
        // Landscape: 612 - 108 = 504 down, 33 rows; 792 - 100.8 = 691.2
        // across, 14 columns.
        assert_eq!(p.pages.get(1).unwrap().rows, (20, 52));
        assert_eq!(p.pages.get(0).unwrap().cols, (0, 11));
    }

    #[test]
    fn titles_repeat_and_take_their_room() {
        let (book, sheet) = book(100, 2);
        let setup = PageSetup {
            title_rows: Some((0, 1)),
            ..PageSetup::default()
        };
        let p = paginate(&book, sheet, &setup);
        assert_eq!(p.pages.get(0).unwrap().title_rows, None);
        assert_eq!(p.pages.get(0).unwrap().rows, (0, 44));
        assert_eq!(p.pages.get(1).unwrap().title_rows, Some((0, 1)));
        // Two title rows leave room for 43.
        assert_eq!(p.pages.get(1).unwrap().rows, (45, 87));
    }

    #[test]
    fn fit_to_one_page_wide() {
        let (book, sheet) = book(100, 20);
        let setup = PageSetup {
            fit_to_page: true,
            fit_width: 1,
            fit_height: 0,
            row_breaks: [10].into(),
            ..PageSetup::default()
        };
        let p = paginate(&book, sheet, &setup);
        // 20 columns of 48 points into 511.2: 53 %.
        assert_eq!(p.scale, 0.53);
        assert!(p.pages.iter().all(|p| p.cols == (0, 19)));
        // Rows are not fitted, so their break still counts.
        assert_eq!(p.pages.get(0).unwrap().rows, (0, 9));
        let one = PageSetup {
            fit_height: 1,
            ..setup
        };
        let p = paginate(&book, sheet, &one);
        // Fitted down too: the break no longer counts.
        assert_eq!(p.pages.len(), 1);
        // 100 rows of 15 points into 684: 45 %.
        assert_eq!(p.scale, 0.45);
    }

    #[test]
    fn hidden_and_tall_rows() {
        let (mut book, sheet) = book(60, 1);
        book.set_lines_hidden(sheet, crate::Axis::Rows, 0..10, true);
        book.set_row_height(sheet, 30, Some(RowHeight::custom(700.)));
        let p = paginate(&book, sheet, &PageSetup::default());
        // Rows 10 to 29 fit, 30 is taller than a page and has one to
        // itself.
        assert_eq!(p.pages.get(0).unwrap().rows, (0, 29));
        assert_eq!(p.pages.get(1).unwrap().rows, (30, 30));
        assert_eq!(p.pages.get(2).unwrap().rows, (31, 59));
    }

    #[test]
    fn print_areas_print_apart() {
        let (book, sheet) = book(10, 10);
        let setup = PageSetup {
            print_area: vec![
                crate::print::parse_range("A1:B2").unwrap(),
                crate::print::parse_range("D4:E5").unwrap(),
                CellRange::columns(7, 7),
            ],
            ..PageSetup::default()
        };
        let p = paginate(&book, sheet, &setup);
        assert_eq!(p.pages.len(), 3);
        assert_eq!(
            (p.pages.get(1).unwrap().rows, p.pages.get(1).unwrap().cols),
            ((3, 4), (3, 4))
        );
        // A whole column stops at the used rows.
        assert_eq!(
            (p.pages.get(2).unwrap().rows, p.pages.get(2).unwrap().cols),
            ((0, 9), (7, 7))
        );
    }

    #[test]
    fn an_empty_sheet_prints_nothing() {
        let book = Book::new();
        let p = paginate(&book, book.first_sheet(), &PageSetup::default());
        assert!(p.pages.is_empty());
    }

    /// Counted from the PDF files Excel 365 made of these sheets, five
    /// bands of rows by three of columns.
    #[test]
    fn the_pages_end_with_the_last_that_something_prints_on() {
        use crate::{Axis, CellRange, Color, StylePatch};
        let at = |a: &str| crate::print::parse_range(a).unwrap();
        let count = |setup: PageSetup, change: &dyn Fn(&mut Book, SheetId)| {
            let mut book = Book::new();
            let sheet = book.first_sheet();
            for cell in ["A1", "A200", "Z1"] {
                book.set_input(sheet, at(cell).start, "1").unwrap();
            }
            change(&mut book, sheet);
            paginate(&book, sheet, &setup).pages.len()
        };
        let plain = PageSetup::default;
        let fill = |on: CellRange| {
            move |book: &mut Book, sheet: SheetId| {
                let patch = StylePatch {
                    fill: Some(Some(Color::rgb(0xFF_0000))),
                    ..StylePatch::default()
                };
                book.set_style(sheet, on, patch);
            }
        };
        let nothing = |_: &mut Book, _: SheetId| {};
        assert_eq!(count(plain(), &nothing), 11);
        let over = PageSetup {
            page_order: PageOrder::OverThenDown,
            ..plain()
        };
        assert_eq!(count(over, &nothing), 13);
        let area = PageSetup {
            print_area: vec![at("A1:Z200")],
            ..plain()
        };
        assert_eq!(count(area, &nothing), 15, "a print area prints whole");
        let titles = PageSetup {
            title_rows: Some((0, 0)),
            ..plain()
        };
        assert_eq!(count(titles, &nothing), 15, "Z1 is on every page below it");
        let titles = PageSetup {
            title_cols: Some((0, 0)),
            ..plain()
        };
        // All of them, as in Excel, whose columns there took one band more.
        assert_eq!(count(titles, &nothing), 15, "A200 is on the last");
        assert_eq!(count(plain(), &fill(at("Z120"))), 13);
        assert_eq!(count(plain(), &fill(CellRange::columns(25, 25))), 15);
        assert_eq!(count(plain(), &fill(CellRange::columns(33, 33))), 20);
        assert_eq!(count(plain(), &fill(at("120:120"))), 11);
        assert_eq!(count(plain(), &fill(at("300:300"))), 11);
        assert_eq!(
            count(plain(), &|book, sheet| {
                book.set_input(sheet, at("Z120").start, "=\"\"").unwrap();
            }),
            13
        );
        assert_eq!(
            count(plain(), &|book, sheet| {
                book.set_lines_hidden(sheet, Axis::Cols, 25..26, true);
            }),
            5
        );
    }

    #[test]
    fn a_sheet_used_to_its_last_cell_gives_its_pages_one_at_a_time() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let last = CellRef::new(crate::MAX_ROWS - 1, crate::MAX_COLS - 1);
        for at in [CellRef::new(0, 0), last] {
            book.set_input(sheet, at, "1").unwrap();
        }
        let p = paginate(&book, sheet, &PageSetup::default());
        assert!(p.pages.len() > 30_000_000);
        let end = p.pages.get(p.pages.len() - 1).unwrap();
        assert_eq!((end.rows.1, end.cols.1), (last.row, last.col));
        assert_eq!(p.pages.get(p.pages.len()), None);
        assert_eq!(p.pages.go_past(0, last.col), (true, false));
        assert_eq!(p.pages.go_past(last.row, 0), (false, true));
    }
}
