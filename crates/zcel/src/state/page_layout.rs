//! Page Layout view: where the sheet's lines lie when it is drawn as
//! sheets of paper, each with its margins, and a gap between them.
//!
//! The normal view puts a line where the sizes of the lines before it
//! add up to. This view puts space before the first line of every page:
//! what is left of the page before, the gap, and the margin of its own.
//! [`PageAxis`] has that space for one axis, and `GridState`'s spans and
//! offsets add it in (`row_span`, `col_span`), so that drawing, hit
//! testing, scrolling and everything else placed by them follow without
//! code of their own.
//!
//! As in Excel 365: the cells keep the size the view's zoom gives them
//! and the paper is drawn larger or smaller for the scale it prints at
//! (at 50% a page is twice as wide and holds twice the columns); the
//! print area is not looked at; past the last cell the pages go on, each
//! as many default lines as fit; and with the white space hidden the
//! pages stand side by side without their margins.

use std::collections::BTreeSet;
use std::rc::Rc;

use zcel_core::print::{
    HEADER_LIMIT, HeaderFooter, HeaderPicture, HeaderSlot, POINTS_PER_INCH, PageOrder, PageSetup,
    cut_header, fits_header, header_length, join_sections, page_bands, section_from_edit,
    section_to_edit, split_sections,
};
use zcel_core::{Axis, CellRange, CellRef, MAX_COLS, MAX_ROWS, SheetId, SheetViewMode};

use super::{GridState, metrics};

/// The grey between the headers and the first sheet of paper, in pixels:
/// 21 device pixels in Excel at 175%, whatever the zoom.
pub const EDGE_GAP: f32 = 12.;

/// The grey between two sheets of paper, their outlines included: 10
/// device pixels in Excel at 175%, whatever the zoom.
pub const PAGE_GAP: f32 = 6.;

/// What stands between two pages when the white space is hidden.
pub const HIDDEN_GAP: f32 = 3.;

/// A pagination's room for rounding, in pixels.
const SLACK: f32 = 0.01;

/// What [`PageAxis::build`] lays out.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisSpec<'a> {
    /// The paper's length along the axis, in pixels at 100%, already
    /// divided by the scale the sheet prints at.
    pub paper: f32,
    /// The margins before and after the cells, as `paper`.
    pub margins: (f32, f32),
    /// The cells stand in the middle of what the margins leave.
    pub center: bool,
    /// The view's zoom.
    pub zoom: f32,
    /// One past the last line laid out by its own size; the lines after
    /// it all have the default size.
    pub end: u32,
    /// The first of the lines hidden to the end of the sheet, or `max`.
    pub shut: u32,
    /// One past the last line of the sheet.
    pub max: u32,
    /// The size of a line nobody sized: at 100%, and as drawn.
    pub default: (f32, f32),
    /// Lines that start a page whatever room is left.
    pub breaks: &'a BTreeSet<u32>,
    /// The white space is hidden: no margins, and no paper to see.
    pub hidden: bool,
}

/// One page along an axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSpan {
    /// Which page along the axis, from 0.
    pub index: usize,
    /// Its first and last line.
    pub first: u32,
    pub last: u32,
    /// Where its first line starts, in pixels from the start of the view
    /// scrolled to the first line.
    pub start: f32,
    /// What its lines take, in pixels.
    pub used: f32,
    /// The space between the paper's edge and its first line.
    pub margin: f32,
    /// The length of its paper: the sheet's, or more where one line takes
    /// more than a page has room for.
    pub paper: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Laid {
    first: u32,
    start: f32,
    used: f32,
    margin: f32,
    paper: f32,
}

/// The pages along one axis of a sheet in Page Layout view.
#[derive(Debug, Clone, PartialEq)]
pub struct PageAxis {
    /// The pages laid out line by line, in order; the first starts at
    /// line 0.
    laid: Vec<Laid>,
    /// The first line after them, where pages of `per` default lines
    /// each go on to the end of the sheet.
    tail: u32,
    per: u32,
    /// The first of those pages; the rest follow `pitch` apart.
    tail_page: Laid,
    pitch: f32,
    max: u32,
    hidden: bool,
}

impl PageAxis {
    /// Lays the lines out in pages. `size` gives a line's size at 100%
    /// and as drawn, nothing for a hidden line; it is asked for the lines
    /// before `spec.end` only.
    pub fn build(spec: &AxisSpec, size: impl Fn(u32) -> (f32, f32)) -> Self {
        let zoom = spec.zoom;
        let px = |v: f32| (v * zoom).round();
        let paper = px(spec.paper).max(1.);
        let room = (spec.paper - spec.margins.0 - spec.margins.1).max(spec.paper.min(48.));
        let margin_of = |used: f32| {
            if spec.hidden {
                return 0.;
            }
            let lead = px(spec.margins.0);
            if spec.center {
                lead + ((px(room) - used) / 2.).floor().max(0.)
            } else {
                lead
            }
        };
        // A column wider than the page has room for has a page to itself,
        // whose paper is as wide as it takes: the next page would else
        // start before the column ends.
        let paper_of = |used: f32, margin: f32, over: bool| {
            let after = if over { px(spec.margins.1) } else { 0. };
            paper.max(margin + used + after)
        };
        // Where the page after one that starts at `start` puts its paper.
        let next_paper = |before: Option<&Laid>| match before {
            None if spec.hidden => 0.,
            None => EDGE_GAP,
            Some(b) if spec.hidden => b.start + b.used + HIDDEN_GAP,
            Some(b) => b.start - b.margin + b.paper + PAGE_GAP,
        };
        let mut laid: Vec<Laid> = Vec::new();
        let push = |laid: &mut Vec<Laid>, first: u32, used: f32, over: bool| {
            let margin = margin_of(used);
            let start = next_paper(laid.last()) + margin;
            laid.push(Laid {
                first,
                start,
                used,
                margin,
                paper: paper_of(used, margin, over),
            });
        };
        let end = spec.end.min(spec.max);
        let (mut first, mut natural, mut shown, mut any) = (0, 0., 0., false);
        // Lines hidden to the end of the sheet take no room: there may be a
        // million, and they matter only where a break starts a page.
        let shut = spec.shut.min(end);
        for line in (0..shut).chain(spec.breaks.range(shut..end).copied()) {
            let (n, s) = size(line);
            let forced = spec.breaks.contains(&line);
            if line > first && (forced || (any && n > 0. && natural + n > room + SLACK)) {
                push(&mut laid, first, shown, natural > room + SLACK);
                (first, natural, shown, any) = (line, 0., 0., false);
            }
            if n > 0. {
                natural += n;
                shown += s;
                any = true;
            }
        }
        // The page the laid lines end on is filled up with default ones.
        let (d, d_shown) = (spec.default.0.max(1.), spec.default.1.max(1.));
        let per = ((room + SLACK) / d).floor().max(1.) as u32;
        let more = if any {
            (((room + SLACK - natural) / d).floor().max(0.) as u32).min(spec.max - end)
        } else {
            per.min(spec.max - end)
        };
        let tail = end + more;
        if tail > first {
            let over = natural > room + SLACK;
            push(&mut laid, first, shown + more as f32 * d_shown, over);
        }
        let used = per as f32 * d_shown;
        let margin = margin_of(used);
        let tail_page = Laid {
            first: tail,
            start: next_paper(laid.last()) + margin,
            used,
            margin,
            paper: paper_of(used, margin, d > room + SLACK),
        };
        let pitch = if spec.hidden {
            used + HIDDEN_GAP
        } else {
            tail_page.paper + PAGE_GAP
        };
        Self {
            laid,
            tail,
            per,
            tail_page,
            pitch,
            max: spec.max,
            hidden: spec.hidden,
        }
    }

    /// Whether the white space is hidden, and so no paper drawn.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// How many pages the axis has, to the end of the sheet.
    pub fn count(&self) -> usize {
        let rest = self.max.saturating_sub(self.tail);
        self.laid.len() + rest.div_ceil(self.per) as usize
    }

    /// Page `index` of the axis, when it has one.
    pub fn page(&self, index: usize) -> Option<PageSpan> {
        if index >= self.count() {
            return None;
        }
        let (page, next) = match self.laid.get(index) {
            Some(page) => (
                *page,
                self.laid.get(index + 1).map_or(self.tail, |n| n.first),
            ),
            None => {
                let k = (index - self.laid.len()) as u32;
                let first = self.tail + k * self.per;
                let page = Laid {
                    first,
                    start: self.tail_page.start + k as f32 * self.pitch,
                    ..self.tail_page
                };
                (page, first.saturating_add(self.per).min(self.max))
            }
        };
        Some(PageSpan {
            index,
            first: page.first,
            last: next - 1,
            start: page.start,
            used: page.used,
            margin: page.margin,
            paper: page.paper,
        })
    }

    /// The index of the page `line` is on.
    pub fn index_of(&self, line: u32) -> usize {
        let line = line.min(self.max - 1);
        if line >= self.tail {
            self.laid.len() + ((line - self.tail) / self.per) as usize
        } else {
            self.laid.partition_point(|p| p.first <= line) - 1
        }
    }

    /// The page `line` is on.
    pub fn page_of(&self, line: u32) -> PageSpan {
        self.page(self.index_of(line))
            .expect("every line is on a page")
    }

    /// The space before `line` when it starts a page, else none: what is
    /// left of the page before, the gap and its own margin.
    #[cfg(test)]
    pub fn lead(&self, line: u32) -> f32 {
        let page = self.page_of(line);
        if page.first != line {
            return 0.;
        }
        match page.index.checked_sub(1).and_then(|i| self.page(i)) {
            Some(before) => page.start - before.start - before.used,
            None => page.start,
        }
    }

    /// The space shown before `line` when the view starts at it: the
    /// edge of its page and its margin, when it starts a page.
    pub fn own_lead(&self, line: u32) -> f32 {
        let page = self.page_of(line);
        if page.first != line || self.hidden {
            0.
        } else {
            EDGE_GAP + page.margin
        }
    }

    /// The space the pages put between the start of line `from` and the
    /// start of line `to`, `from` not after `to`: the leads of the pages
    /// that start after `from` and no later than `to`.
    pub fn leads_between(&self, from: u32, to: u32) -> f32 {
        let (a, b) = (self.page_of(from), self.page_of(to));
        if a.index == b.index {
            return 0.;
        }
        // From the end of `from`'s page to the start of `to`'s, less the
        // lines of the pages between.
        let mut space = b.start - a.start - a.used;
        if b.index - a.index > 1 {
            let to = b.index.min(self.laid.len());
            let laid = &self.laid[(a.index + 1).min(to)..to];
            let explicit: f32 = laid.iter().map(|p| p.used).sum();
            let uniform = (b.index - a.index - 1 - laid.len()) as f32 * self.tail_page.used;
            space -= explicit + uniform;
        }
        space
    }
}

/// The pages of a sheet in Page Layout view, along both axes.
#[derive(Debug, Clone, PartialEq)]
pub struct PageAxes {
    pub rows: PageAxis,
    pub cols: PageAxis,
    /// The factor the sheet prints at, which the paper is drawn by.
    pub scale: f32,
    /// How many pages down and across hold cells with something in them;
    /// those have numbers, and the rest say "Click to add data".
    pub data_pages: (usize, usize),
    /// Whether the pages are numbered down then over.
    pub down_first: bool,
    /// The number the first page shows.
    pub first_number: i64,
}

impl PageAxes {
    pub fn axis(&self, axis: Axis) -> &PageAxis {
        match axis {
            Axis::Rows => &self.rows,
            Axis::Cols => &self.cols,
        }
    }

    /// Which page in printing order (from 1) the page `down` pages down
    /// and `across` pages across is, when it holds data.
    pub fn ordinal(&self, down: usize, across: usize) -> Option<usize> {
        let (rows, cols) = self.data_pages;
        (down < rows && across < cols).then(|| {
            if self.down_first {
                across * rows + down + 1
            } else {
                down * cols + across + 1
            }
        })
    }

    /// How many pages hold data.
    pub fn page_count(&self) -> usize {
        self.data_pages.0 * self.data_pages.1
    }
}

/// A sheet of paper on screen, in pixels of the cell area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    /// Which page down and which across.
    pub down: usize,
    pub across: usize,
    /// The paper's left, top, width and height. With the white space
    /// hidden it is the cells'.
    pub rect: [f32; 4],
    /// The same of the block of its cells.
    pub cells: [f32; 4],
    /// Its first and last row and column.
    pub rows: (u32, u32),
    pub cols: (u32, u32),
    /// Which page it prints as, from 1, when it holds data.
    pub number: Option<usize>,
}

/// The page's margins as drawn, in pixels: from the paper's edges to
/// the cells, and to the header and the footer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperMargins {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub header: f32,
    pub footer: f32,
    /// How many times its printed size the paper is drawn: the zoom over
    /// the scale the sheet prints at.
    pub factor: f32,
}

/// A section of a page's header or footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HeaderPlace {
    pub footer: bool,
    /// Left, centre or right: 0, 1 or 2.
    pub section: usize,
    /// Which page in printing order, from 1: the first page and the
    /// even ones can have a header of their own.
    pub page: usize,
}

/// Where the picture of the section at `place` is kept.
pub fn slot_of(hf: &HeaderFooter, place: HeaderPlace) -> HeaderSlot {
    HeaderSlot {
        pages: hf.pages_of(place.page),
        footer: place.footer,
        section: place.section.min(2),
    }
}

/// What the Header & Footer tab puts into a header or footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderElement {
    Page,
    Pages,
    Date,
    Time,
    Path,
    File,
    Tab,
}

impl HeaderElement {
    /// The element as it is typed in place.
    pub fn text(self) -> &'static str {
        match self {
            Self::Page => "&[Page]",
            Self::Pages => "&[Pages]",
            Self::Date => "&[Date]",
            Self::Time => "&[Time]",
            Self::Path => "&[Path]&[File]",
            Self::File => "&[File]",
            Self::Tab => "&[Tab]",
        }
    }
}

/// The check boxes of the Header & Footer tab's Options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderOption {
    DifferentFirst,
    DifferentOddEven,
    ScaleWithDocument,
    AlignWithMargins,
}

/// A ruler along one axis: the page the active cell is on, measured
/// from where its leading margin ends. All in pixels of the cell area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ruler {
    /// Where the paper starts and ends.
    pub paper: (f32, f32),
    /// Where the leading margin ends, which is the ruler's zero, and
    /// where the trailing margin starts.
    pub zero: f32,
    pub end: f32,
    /// The pixels an inch of paper takes.
    pub inch: f32,
    /// The extent of the active cell's line.
    pub active: (f32, f32),
}

/// A margin taken hold of on a ruler: the one before the cells along
/// the axis (left or top) or the one after them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarginGrip {
    pub axis: Axis,
    pub leading: bool,
}

/// What is said when a header typed in place is cut.
const HEADER_CUT: &str =
    "A header or footer holds 255 characters, its codes among them. The rest was left out.";

/// The least a page keeps for its cells between two margins, in inches.
const MIN_ROOM: f64 = 0.5;

/// What the pages were last worked out from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct AxesKey {
    sheet: SheetId,
    revision: u64,
    resizes: u64,
    zoom: u32,
    digit: u32,
    font_row: u32,
    hidden: bool,
}

/// The last pages worked out, until the sheet or the view changes.
pub(super) type AxesCache = std::cell::RefCell<Option<(AxesKey, Rc<PageAxes>)>>;

/// Pixels at 100% for a length in inches.
fn inches_px(inches: f64) -> f32 {
    inches as f32 * POINTS_PER_INCH * metrics::PX_PER_POINT
}

impl GridState {
    /// Whether the sheet shown is drawn as sheets of paper.
    pub fn in_page_layout(&self) -> bool {
        self.view_mode() == SheetViewMode::PageLayout && !self.on_chart_sheet()
    }

    /// Whether the white space between the pages is hidden. It is the
    /// sheet's, kept in the file (`showWhiteSpace`).
    pub fn page_whitespace_hidden(&self) -> bool {
        !self.book.show_white_space(self.sheet)
    }

    /// Shows or hides the white space between the pages, as a click on
    /// the gap between two does.
    pub fn set_page_whitespace_hidden(&mut self, hidden: bool) {
        if self.page_whitespace_hidden() != hidden && !self.refuse_final() {
            for sheet in self.shown_together() {
                self.book.set_show_white_space(sheet, !hidden);
            }
            self.revision += 1;
            self.origin = self.clamp_origin(self.origin);
        }
    }

    /// Whether View > Ruler is ticked. It is the sheet's, kept in the
    /// file (`showRuler`).
    pub fn show_rulers(&self) -> bool {
        self.book.show_ruler(self.sheet)
    }

    pub fn set_show_rulers(&mut self, show: bool) {
        if self.show_rulers() != show && !self.refuse_final() {
            for sheet in self.shown_together() {
                self.book.set_show_ruler(sheet, show);
            }
            self.revision += 1;
        }
    }

    /// Whether the rulers are drawn: in Page Layout view with its white
    /// space, when they are not turned off.
    pub fn rulers_shown(&self) -> bool {
        self.in_page_layout() && self.show_rulers() && !self.page_whitespace_hidden()
    }

    /// The pages of the sheet shown, when it is in Page Layout view.
    pub fn page_axes(&self) -> Option<Rc<PageAxes>> {
        if !self.in_page_layout() {
            return None;
        }
        let key = AxesKey {
            sheet: self.sheet,
            revision: self.revision,
            resizes: self.resizes,
            zoom: self.zoom.to_bits(),
            digit: self.digit_width.to_bits(),
            font_row: self.font_row.to_bits(),
            hidden: self.page_whitespace_hidden(),
        };
        if let Some((kept, axes)) = &*self.page_axes.borrow()
            && *kept == key
        {
            return Some(axes.clone());
        }
        let axes = Rc::new(self.build_page_axes());
        *self.page_axes.borrow_mut() = Some((key, axes.clone()));
        Some(axes)
    }

    fn build_page_axes(&self) -> PageAxes {
        let setup = &*self.print_setup();
        let scale = page_scale(self, setup);
        let paper = setup.paper_points();
        let m = &setup.margins;
        // What the sheet prints: its cells, and what is drawn on them.
        let used = self.book.print_extent(self.sheet);
        let fitted = |pages: u32| setup.fit_to_page && pages > 0;
        let none = BTreeSet::new();
        // One past the last line that is anything but a default one, and
        // the first of the lines hidden to the end of the sheet.
        let end = |axis: Axis, breaks: &BTreeSet<u32>| {
            let cells = used.map_or(0, |r| axis.of(r.end) + 1);
            let sized = match axis {
                Axis::Rows => self
                    .book
                    .row_heights_in(self.sheet, 0..MAX_ROWS)
                    .last()
                    .map(|(r, _)| r),
                Axis::Cols => self
                    .book
                    .col_widths_in(self.sheet, 0..MAX_COLS)
                    .last()
                    .map(|(c, _)| c),
            };
            let broken = breaks.iter().next_back().copied();
            let (shut, hidden) = self.book.hidden_to_end(self.sheet, axis);
            if shut < axis.size() {
                return (axis.size(), shut);
            }
            let end = [sized, hidden, broken]
                .into_iter()
                .flatten()
                .fold(cells, |end, line| end.max(line + 1));
            (end, shut)
        };
        let px = |points: f32| points * metrics::PX_PER_POINT / scale;
        // With those the sheet's pivot tables ask for.
        let mut asked = setup.row_breaks.clone();
        asked.extend(self.book.pivot_page_breaks(self.sheet));
        let row_breaks = if fitted(setup.fit_height) {
            &none
        } else {
            &asked
        };
        let col_breaks = if fitted(setup.fit_width) {
            &none
        } else {
            &setup.col_breaks
        };
        let (row_end, row_shut) = end(Axis::Rows, row_breaks);
        let (col_end, col_shut) = end(Axis::Cols, col_breaks);
        let rows = PageAxis::build(
            &AxisSpec {
                paper: px(paper.1),
                margins: (inches_px(m.top) / scale, inches_px(m.bottom) / scale),
                center: setup.center_vertically,
                zoom: self.zoom,
                end: row_end,
                shut: row_shut,
                max: MAX_ROWS,
                default: (
                    metrics::height_px(self.book.default_row_height(self.sheet)),
                    self.default_row_height(),
                ),
                breaks: row_breaks,
                hidden: self.page_whitespace_hidden(),
            },
            |row| {
                if self.is_row_hidden(row) {
                    (0., 0.)
                } else {
                    (self.row_height_at(row, 1.), self.row_height(row))
                }
            },
        );
        let cols = PageAxis::build(
            &AxisSpec {
                paper: px(paper.0),
                // The columns start at the paper's right on a
                // right-to-left sheet, as Excel lays them out: its right
                // margin is before them and its left one after.
                margins: if self.right_to_left() {
                    (inches_px(m.right) / scale, inches_px(m.left) / scale)
                } else {
                    (inches_px(m.left) / scale, inches_px(m.right) / scale)
                },
                center: setup.center_horizontally,
                zoom: self.zoom,
                end: col_end,
                shut: col_shut,
                max: MAX_COLS,
                default: (self.col_default_at(1.), self.default_col_width()),
                breaks: col_breaks,
                hidden: self.page_whitespace_hidden(),
            },
            |col| {
                if self.is_col_hidden(col) {
                    (0., 0.)
                } else {
                    (self.col_width_at(col, 1.), self.col_width(col))
                }
            },
        );
        // The first page has a header to type in on an empty sheet too, as
        // a new book of Excel's.
        let data_pages = used.map_or((1, 1), |r| {
            (rows.index_of(r.end.row) + 1, cols.index_of(r.end.col) + 1)
        });
        PageAxes {
            rows,
            cols,
            scale,
            data_pages,
            down_first: setup.page_order == PageOrder::DownThenOver,
            first_number: i64::from(setup.first_page_number.unwrap_or(1)),
        }
    }

    /// The width a column nobody sized would have at `zoom`.
    fn col_default_at(&self, zoom: f32) -> f32 {
        (self.default_col_px() * zoom)
            .round()
            .max(Self::min_col_width(zoom))
            * self.formula_widening()
    }

    /// The space the pages of the view put between the starts of lines
    /// `lo` and `hi` of `axis`, `lo` not after `hi`; none in other views.
    pub(super) fn page_leads(&self, axis: Axis, lo: u32, hi: u32) -> f32 {
        match self.page_axes() {
            Some(axes) if lo < hi => axes.axis(axis).leads_between(lo, hi),
            _ => 0.,
        }
    }

    /// The space shown before `line` of `axis` when the view starts at
    /// it.
    pub(super) fn page_own_lead(&self, axis: Axis, line: u32) -> f32 {
        self.page_axes().map_or(0., |a| a.axis(axis).own_lead(line))
    }

    /// The space shown before the first scrolling line of `axis`: its
    /// page's edge and margin, when the view starts at a page's first
    /// line.
    pub fn origin_lead(&self, axis: Axis) -> f32 {
        let line = axis.of(self.origin);
        self.page_axes().map_or(0., |a| a.axis(axis).own_lead(line))
    }

    /// The margins of the sheet's pages as this view draws them; none
    /// outside Page Layout view.
    pub fn paper_margins(&self) -> Option<PaperMargins> {
        let axes = self.page_axes()?;
        let m = self.page_setup().margins;
        let factor = self.zoom / axes.scale;
        let px = |inches: f64| (inches_px(inches) * factor).round();
        Some(PaperMargins {
            left: px(m.left),
            right: px(m.right),
            top: px(m.top),
            bottom: px(m.bottom),
            header: px(m.header),
            footer: px(m.footer),
            factor,
        })
    }

    /// The header or footer `place` is a section of, as the file has it.
    fn header_string(&self, sheet: SheetId, place: HeaderPlace) -> &str {
        let setup = self.book.page_setup(sheet);
        let (header, footer) = setup.header_footer.for_page(place.page);
        if place.footer { footer } else { header }
    }

    /// The section at `place` as it is edited in place: its codes as
    /// Excel shows them there (`&[Page]`).
    pub fn header_section(&self, place: HeaderPlace) -> String {
        let sections = split_sections(self.header_string(self.sheet, place));
        section_to_edit(&sections[place.section.min(2)])
    }

    /// Makes `text`, typed in place, the section at `place`: of the
    /// header or footer the page shows, which is the first page's or the
    /// even pages' own where the sheet has those. As Page Setup's
    /// changes it is no step to undo.
    #[cfg(test)]
    pub fn set_header_section(&mut self, place: HeaderPlace, text: &str) {
        self.set_header_section_on(self.sheet, place, text);
    }

    /// The same for `sheet`, which is the one the typing began on: the
    /// sheet shown may be another by the time the text is kept.
    pub fn set_header_section_on(&mut self, sheet: SheetId, place: HeaderPlace, text: &str) {
        if !self.book.contains_sheet(sheet) {
            return;
        }
        let mut sections = split_sections(self.header_string(sheet, place));
        // Excel keeps a line break as a line feed.
        let typed = section_from_edit(&text.replace("\r\n", "\n"));
        if sections[place.section.min(2)] == typed {
            return;
        }
        sections[place.section.min(2)] = typed;
        self.write_header(sheet, place, &sections);
    }

    /// Makes `sections`, in the file's codes, the whole header or footer
    /// `place` is in: what a ready-made one from the Header & Footer
    /// tab's lists does.
    pub fn set_header_sections(&mut self, place: HeaderPlace, sections: &[String; 3]) {
        self.write_header(self.sheet, place, sections);
    }

    /// The picture of the section at `place`, shown where its text has
    /// `&[Picture]`.
    pub fn header_picture(&self, place: HeaderPlace) -> Option<&HeaderPicture> {
        let hf = &self.page_setup().header_footer;
        hf.picture(slot_of(hf, place))
    }

    /// Makes `picture` the one of the section at `place` of `sheet`. As
    /// the text it is no step to undo.
    pub fn set_header_picture(
        &mut self,
        sheet: SheetId,
        place: HeaderPlace,
        picture: HeaderPicture,
    ) {
        if !self.book.contains_sheet(sheet) {
            return;
        }
        let mut setup = self.book.print_setup(sheet).into_owned();
        let slot = slot_of(&setup.header_footer, place);
        setup.header_footer.pictures.insert(slot, picture);
        self.write_header_setup(sheet, setup);
    }

    fn write_header(&mut self, sheet: SheetId, place: HeaderPlace, sections: &[String; 3]) {
        let mut sections = sections.clone();
        let whole = join_sections(&sections);
        // Excel does not open a file with a longer one.
        if !fits_header(&whole) {
            let at = place.section.min(2);
            sections[at] = String::new();
            let others = join_sections(&sections);
            let own = split_sections(&whole)[at].clone();
            let room = HEADER_LIMIT.saturating_sub(header_length(&others) + 2);
            sections[at] = cut_header(&own, room).to_owned();
        }
        let joined = join_sections(&sections);
        if joined != whole {
            self.refuse(HEADER_CUT);
        }
        if self.header_string(sheet, place) == joined {
            return;
        }
        let mut setup = self.book.print_setup(sheet).into_owned();
        let hf = &mut setup.header_footer;
        let first = hf.different_first && place.page == 1;
        let even = !first && hf.different_odd_even && place.page.is_multiple_of(2);
        let field = match (place.footer, first, even) {
            (false, true, _) => &mut hf.first_header,
            (true, true, _) => &mut hf.first_footer,
            (false, _, true) => &mut hf.even_header,
            (true, _, true) => &mut hf.even_footer,
            (false, ..) => &mut hf.odd_header,
            (true, ..) => &mut hf.odd_footer,
        };
        *field = joined;
        self.write_header_setup(sheet, setup);
    }

    fn write_header_setup(&mut self, sheet: SheetId, setup: PageSetup) {
        // Typed on the sheet shown, it goes to those grouped with it.
        if sheet == self.sheet {
            self.set_print_setup(setup);
            return;
        }
        if !self.commit() || self.refuse_final() {
            return;
        }
        self.book.change_print_setup(sheet, setup);
        self.revision += 1;
    }

    /// Whether an option of the Header & Footer tab is on.
    pub fn header_option(&self, option: HeaderOption) -> bool {
        let hf = &self.page_setup().header_footer;
        match option {
            HeaderOption::DifferentFirst => hf.different_first,
            HeaderOption::DifferentOddEven => hf.different_odd_even,
            HeaderOption::ScaleWithDocument => hf.scale_with_doc,
            HeaderOption::AlignWithMargins => hf.align_with_margins,
        }
    }

    /// Turns an option of the Header & Footer tab on or off.
    pub fn set_header_option(&mut self, option: HeaderOption, on: bool) {
        if self.header_option(option) == on {
            return;
        }
        let mut setup = self.page_setup().clone();
        let hf = &mut setup.header_footer;
        match option {
            HeaderOption::DifferentFirst => hf.different_first = on,
            HeaderOption::DifferentOddEven => hf.different_odd_even = on,
            HeaderOption::ScaleWithDocument => hf.scale_with_doc = on,
            HeaderOption::AlignWithMargins => hf.align_with_margins = on,
        }
        self.set_page_setup(setup);
    }

    /// The ruler along `axis` (columns for the one across the top), when
    /// the view shows the white space of its pages.
    pub fn ruler(&self, axis: Axis) -> Option<Ruler> {
        let axes = self.page_axes()?;
        let pages = axes.axis(axis);
        if pages.hidden() {
            return None;
        }
        let m = self.paper_margins()?;
        let line = axis.of(self.active);
        let page = pages.page_of(line);
        let (first, at, size, lead, trail) = match axis {
            Axis::Rows => (
                self.row_offset(page.first),
                self.row_offset(line),
                self.shown_row_height(line),
                m.top,
                m.bottom,
            ),
            // Counted the way the sheet runs: from the paper's right
            // edge on a right-to-left sheet, where the right margin is
            // the one before the cells.
            Axis::Cols if self.right_to_left() => (
                self.col_offset(page.first),
                self.col_offset(line),
                self.shown_col_width(line),
                m.right,
                m.left,
            ),
            Axis::Cols => (
                self.col_offset(page.first),
                self.col_offset(line),
                self.shown_col_width(line),
                m.left,
                m.right,
            ),
        };
        let from = first - page.margin;
        Some(Ruler {
            paper: (from, from + page.paper),
            zero: from + lead,
            end: from + page.paper - trail,
            inch: POINTS_PER_INCH * metrics::PX_PER_POINT * m.factor,
            active: (at, at + size),
        })
    }

    /// The margins with the one `grip` has hold of dragged to `pos`
    /// pixels along its ruler: to a hundredth of an inch, never off the
    /// paper, and leaving the cells half an inch.
    pub fn margin_dragged(&self, grip: MarginGrip, pos: f32) -> Option<zcel_core::print::Margins> {
        let ruler = self.ruler(grip.axis)?;
        let inches = if grip.leading {
            pos - ruler.paper.0
        } else {
            ruler.paper.1 - pos
        } / ruler.inch;
        self.margins_with(grip, (f64::from(inches) * 100.).round() / 100.)
    }

    /// The margins with the one `grip` has hold of `inches`, kept on the
    /// paper and leaving the cells half an inch.
    fn margins_with(&self, grip: MarginGrip, inches: f64) -> Option<zcel_core::print::Margins> {
        let ruler = self.ruler(grip.axis)?;
        let mut m = self.page_setup().margins;
        let paper = f64::from((ruler.paper.1 - ruler.paper.0) / ruler.inch);
        // The margin before the columns is the right one on a
        // right-to-left sheet.
        let left = grip.leading != self.right_to_left();
        let (this, other) = match (grip.axis, grip.leading) {
            (Axis::Cols, _) if left => (&mut m.left, m.right),
            (Axis::Cols, _) => (&mut m.right, m.left),
            (Axis::Rows, true) => (&mut m.top, m.bottom),
            (Axis::Rows, false) => (&mut m.bottom, m.top),
        };
        let most = (paper - other - MIN_ROOM).max(0.);
        *this = inches.clamp(0., most);
        Some(m)
    }

    /// Sets a margin to `inches`, as a screen reader does on its ruler,
    /// within what a drag can make of it.
    pub fn set_margin(&mut self, grip: MarginGrip, inches: f64) {
        if let Some(margins) = self.margins_with(grip, inches) {
            let mut setup = self.page_setup().clone();
            setup.margins = margins;
            self.set_page_setup(setup);
        }
    }

    /// Drags a margin on its ruler to `pos`. As the Page Setup dialog's
    /// margins it is no step to undo.
    pub fn drag_margin(&mut self, grip: MarginGrip, pos: f32) {
        let Some(margins) = self.margin_dragged(grip, pos) else {
            return;
        };
        // Let go where it was taken hold of, the margin stays what it is:
        // one of 0.2362 inches is not rounded to 0.24.
        let place = |r: &Ruler| if grip.leading { r.zero } else { r.end };
        if self.ruler(grip.axis).is_some_and(|r| place(&r) == pos) {
            return;
        }
        let mut setup = self.page_setup().clone();
        setup.margins = margins;
        self.set_page_setup(setup);
    }

    /// The pages of `axis` with anything in the view, each with where
    /// its paper starts in the cell area.
    fn pages_on_screen(&self, axes: &PageAxes, axis: Axis) -> Vec<(PageSpan, f32)> {
        let pages = axes.axis(axis);
        let (room, offset): (f32, &dyn Fn(u32) -> f32) = match axis {
            Axis::Rows => (self.viewport_height, &|l| self.row_offset(l)),
            Axis::Cols => (self.viewport_width, &|l| self.col_offset(l)),
        };
        let mut out = Vec::new();
        let mut index = pages.index_of(axis.of(self.origin));
        while let Some(page) = pages.page(index) {
            let from = offset(page.first) - page.margin;
            if from >= room {
                break;
            }
            out.push((page, from));
            index += 1;
        }
        out
    }

    /// The sheets of paper with anything in the view; none outside Page
    /// Layout view.
    pub fn papers(&self) -> Vec<Paper> {
        let Some(axes) = self.page_axes() else {
            return Vec::new();
        };
        let rows = self.pages_on_screen(&axes, Axis::Rows);
        let cols = self.pages_on_screen(&axes, Axis::Cols);
        let hidden = self.page_whitespace_hidden();
        let mut out = Vec::with_capacity(rows.len() * cols.len());
        for (row, top) in &rows {
            for (col, left) in &cols {
                // As drawn: from the left of the cell area, whichever way
                // the sheet runs.
                let across = |x: f32, width: f32| [self.view_x(x, width), width];
                let [cells_x, cells_w] = across(left + col.margin, col.used);
                let cells = [cells_x, top + row.margin, cells_w, row.used];
                let rect = if hidden {
                    cells
                } else {
                    let [x, width] = across(*left, col.paper);
                    [x, *top, width, row.paper]
                };
                out.push(Paper {
                    down: row.index,
                    across: col.index,
                    rect,
                    cells,
                    rows: (row.first, row.last),
                    cols: (col.first, col.last),
                    number: axes.ordinal(row.index, col.index),
                });
            }
        }
        out
    }

    /// The runs of `cols`, lines of `axis` in order, that lie on one
    /// page each: text does not run on from one page into the next.
    pub fn page_runs(&self, axis: Axis, lines: Vec<u32>) -> Vec<Vec<u32>> {
        let Some(axes) = self.page_axes() else {
            return vec![lines];
        };
        let pages = axes.axis(axis);
        let mut runs: Vec<Vec<u32>> = Vec::new();
        let mut last: Option<u32> = None;
        for line in lines {
            if last.is_none_or(|end| line > end) {
                last = Some(pages.page_of(line).last);
                runs.push(Vec::new());
            }
            runs.last_mut().expect("just pushed").push(line);
        }
        runs
    }

    /// The parts of `range` on each page it has cells on, down then
    /// across: itself, outside Page Layout view. A selection is outlined
    /// page by page, as in Excel.
    pub fn page_parts(&self, range: CellRange) -> Vec<CellRange> {
        let Some(axes) = self.page_axes() else {
            return vec![range];
        };
        let cut = |axis: &PageAxis, lo: u32, hi: u32| {
            let mut parts = Vec::new();
            let mut from = lo;
            // Parts far off screen are of no use to anyone: a whole
            // column is cut into the pages around the view only.
            while from <= hi && parts.len() < 4096 {
                let page = axis.page_of(from);
                let to = page.last.min(hi);
                parts.push((from, to));
                from = to + 1;
            }
            parts
        };
        let near = |axis: Axis, lo: u32, hi: u32| {
            let origin = axis.of(self.origin);
            let reach = 2000;
            (
                lo.max(origin.saturating_sub(reach)).min(hi),
                hi.min(origin.saturating_add(reach)).max(lo),
            )
        };
        let (r0, r1) = near(Axis::Rows, range.start.row, range.end.row);
        let (c0, c1) = near(Axis::Cols, range.start.col, range.end.col);
        let rows = cut(&axes.rows, r0, r1);
        let cols = cut(&axes.cols, c0, c1);
        let mut out = Vec::with_capacity(rows.len() * cols.len());
        for &(c0, c1) in &cols {
            for &(r0, r1) in &rows {
                out.push(CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1)));
            }
        }
        out
    }
}

/// The factor the sheet prints at: its percentage, or what fitting it
/// to pages comes to.
fn page_scale(state: &GridState, setup: &PageSetup) -> f32 {
    let scale = if setup.fit_to_page {
        page_bands(&state.book, state.sheet, setup).scale
    } else {
        setup.scale_factor()
    };
    scale.clamp(0.1, 4.)
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn spec(breaks: &BTreeSet<u32>) -> AxisSpec<'_> {
        AxisSpec {
            paper: 1000.,
            margins: (100., 50.),
            center: false,
            zoom: 1.,
            end: 0,
            shut: 10_000,
            max: 10_000,
            default: (20., 20.),
            breaks,
            hidden: false,
        }
    }

    #[test]
    fn an_empty_axis_is_pages_of_default_lines() {
        let none = BTreeSet::new();
        let axis = PageAxis::build(&spec(&none), |_| unreachable!());
        // 850 pixels of room hold 42 lines of 20.
        let first = axis.page_of(0);
        assert_eq!((first.first, first.last), (0, 41));
        assert_eq!((first.start, first.margin), (EDGE_GAP + 100., 100.));
        assert_eq!(axis.lead(0), EDGE_GAP + 100.);
        assert_eq!(axis.lead(1), 0.);
        let second = axis.page_of(42);
        assert_eq!((second.index, second.first, second.last), (1, 42, 83));
        // What the first page leaves, the gap, and the second's margin.
        assert_eq!(axis.lead(42), 1000. - 100. - 840. + PAGE_GAP + 100.);
        assert_eq!(second.start, EDGE_GAP + 1000. + PAGE_GAP + 100.);
        assert_eq!(axis.own_lead(42), EDGE_GAP + 100.);
        assert_eq!(axis.own_lead(43), 0.);
        // The last page stops at the end of the sheet.
        assert_eq!(axis.count(), 10_000usize.div_ceil(42));
        let last = axis.page_of(9_999);
        assert_eq!((last.index, last.last), (axis.count() - 1, 9_999));
        assert_eq!(axis.page(axis.count()), None);
    }

    #[test]
    fn lines_of_their_own_size_fill_pages_and_breaks_start_them() {
        let breaks = BTreeSet::from([70]);
        let spec = AxisSpec {
            end: 100,
            ..spec(&breaks)
        };
        // Lines of 100 up to line 10, of 20 after.
        let size = |line: u32| if line < 10 { (100., 100.) } else { (20., 20.) };
        let axis = PageAxis::build(&spec, size);
        let starts: Vec<u32> = (0..5).map(|i| axis.page(i).unwrap().first).collect();
        // Eight lines of 100 fit 850; then two more and 32 of 20; a
        // manual break; and the page line 99 is on fills up to line 111.
        assert_eq!(starts, [0, 8, 42, 70, 112]);
        assert_eq!(axis.page_of(69).used, 28. * 20.);
        assert_eq!(axis.page_of(99).last, 111);
        // Every lead is the page before's rest, the gap and the margin.
        for i in 1..6 {
            let (before, page) = (axis.page(i - 1).unwrap(), axis.page(i).unwrap());
            assert_eq!(
                axis.lead(page.first),
                1000. - before.used + PAGE_GAP,
                "page {i}"
            );
            assert_eq!(
                page.start - page.margin,
                before.start - before.margin + 1000. + PAGE_GAP
            );
        }
        // Leads add up between any two lines.
        let lead = |line| axis.lead(line);
        assert_eq!(axis.leads_between(0, 7), 0.);
        assert_eq!(axis.leads_between(0, 8), lead(8));
        assert_eq!(axis.leads_between(8, 8), 0.);
        assert_eq!(axis.leads_between(3, 75), lead(8) + lead(42) + lead(70));
        assert_eq!(
            axis.leads_between(60, 200),
            lead(70) + lead(112) + lead(154) + lead(196)
        );
    }

    #[test]
    fn lines_hidden_to_the_end_are_not_walked() {
        let breaks = BTreeSet::from([5, 9_000]);
        let walked = std::cell::Cell::new(0);
        let size = |line: u32| {
            walked.set(walked.get() + 1);
            if line < 60 { (20., 20.) } else { (0., 0.) }
        };
        let spec = AxisSpec {
            end: 10_000,
            ..spec(&breaks)
        };
        let slow = PageAxis::build(&spec, size);
        assert_eq!(walked.replace(0), 10_000);
        let quick = PageAxis::build(&AxisSpec { shut: 60, ..spec }, size);
        assert_eq!(walked.get(), 61, "the lines shown and the break");
        assert_eq!(quick, slow);
        assert_eq!(quick.count(), 4);

        let mut s = state();
        s.book
            .set_lines_hidden(s.sheet, Axis::Rows, 60..MAX_ROWS, true);
        let rows = s.build_page_axes().rows;
        assert_eq!(rows.count(), 2);
        assert_eq!(rows.page_of(59).last, MAX_ROWS - 1);
    }

    #[test]
    fn the_zoom_scales_the_paper_and_centring_moves_the_cells() {
        let none = BTreeSet::new();
        let half = AxisSpec {
            zoom: 0.5,
            default: (20., 10.),
            ..spec(&none)
        };
        let axis = PageAxis::build(&half, |_| unreachable!());
        assert_eq!(axis.page_of(0).paper, 500.);
        let second = axis.page(1).unwrap();
        assert_eq!((second.first, second.margin), (42, 50.));
        assert_eq!(second.start, EDGE_GAP + 500. + PAGE_GAP + 50.);

        let centred = AxisSpec {
            center: true,
            ..spec(&none)
        };
        let axis = PageAxis::build(&centred, |_| unreachable!());
        // 840 pixels of lines in 850 of room.
        assert_eq!(axis.page_of(0).margin, 105.);
    }

    #[test]
    fn a_column_wider_than_its_page_is_not_run_over_by_the_next() {
        let none = BTreeSet::new();
        let wide = AxisSpec {
            end: 3,
            ..spec(&none)
        };
        let size = |line: u32| {
            if line == 1 {
                (1500., 1500.)
            } else {
                (20., 20.)
            }
        };
        let axis = PageAxis::build(&wide, size);
        let page = axis.page_of(1);
        assert_eq!((page.first, page.last), (1, 1));
        assert_eq!(page.paper, 100. + 1500. + 50.);
        assert_eq!(axis.page_of(2).start, page.start + 1550. + PAGE_GAP + 100.);
        for line in 0..200 {
            assert!(axis.leads_between(line, line + 1) >= 0., "line {line}");
        }
        assert_eq!(axis.page_of(0).paper, 1000.);
        // Nor where the margins leave no room, or every line is that wide.
        for (margins, default) in [((5000., 50.), 20.), ((100., 50.), 1500.)] {
            let odd = AxisSpec {
                margins,
                default: (default, default),
                ..spec(&none)
            };
            let axis = PageAxis::build(&odd, |_| unreachable!());
            for line in 0..200 {
                assert!(axis.leads_between(line, line + 1) >= 0., "line {line}");
            }
        }
        // On a sheet: column B 200 characters wide.
        let mut s = state();
        s.book.set_col_width(s.sheet(), 1, Some(200.));
        s.resizes += 1;
        assert!(s.col_span(1, 2) >= s.col_width(1));
        let papers = s.papers();
        assert!(papers.iter().all(|p| p.rect[2] >= p.cells[2]));
    }

    #[test]
    fn hidden_white_space_leaves_a_line_between_pages() {
        let none = BTreeSet::new();
        let spec = AxisSpec {
            hidden: true,
            ..spec(&none)
        };
        let axis = PageAxis::build(&spec, |_| unreachable!());
        assert_eq!((axis.lead(0), axis.own_lead(0)), (0., 0.));
        assert_eq!((axis.lead(42), axis.own_lead(42)), (HIDDEN_GAP, 0.));
        assert_eq!(axis.leads_between(0, 100), 2. * HIDDEN_GAP);
    }

    /// A sheet in Page Layout view, in a view 800 by 600 pixels.
    fn state() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(119, 19), "1").unwrap();
        let mut s = GridState::new(book);
        s.set_viewport(600., 800.);
        s.set_view_mode(SheetViewMode::PageLayout);
        s
    }

    #[test]
    fn a_letter_page_holds_ten_columns_and_forty_five_rows() {
        let s = state();
        assert!(s.in_page_layout());
        let axes = s.page_axes().unwrap();
        // 8.5 inches less two margins of 0.7 are 681.6 pixels: ten
        // columns of 64; 11 inches less two of 0.75 are 912: 45 rows of
        // 20.
        assert_eq!(axes.cols.page_of(0).last, 9);
        assert_eq!(axes.rows.page_of(0).last, 44);
        assert_eq!(axes.cols.page_of(0).paper, 816.);
        assert_eq!(axes.rows.page_of(0).paper, 1056.);
        assert_eq!(axes.data_pages, (3, 2));
        assert_eq!(axes.ordinal(1, 0), Some(2));
        assert_eq!(axes.ordinal(0, 1), Some(4));
        assert_eq!(axes.ordinal(0, 2), None);
        assert_eq!(axes.page_count(), 6);
    }

    #[test]
    fn offsets_and_spans_take_the_pages_space() {
        let mut s = state();
        let (w, h) = (s.default_col_width(), s.default_row_height());
        let left = EDGE_GAP + (0.7f32 * 96.).round();
        let top = EDGE_GAP + 72.;
        // The first cell stands inside the first page's margins.
        assert_eq!((s.col_offset(0), s.row_offset(0)), (left, top));
        assert_eq!(s.col_offset(9), left + 9. * w);
        // Column K starts the second page.
        let page = 816. + PAGE_GAP;
        assert_eq!(s.col_offset(10), left + page);
        assert_eq!(s.col_span(9, 11), 2. * w + page - 10. * w);
        assert_eq!(s.col_span(11, 9), -s.col_span(9, 11));
        assert_eq!(s.row_offset(45), top + 1056. + PAGE_GAP);
        // Scrolled into a page there is no margin before the first line,
        // and at a page's first line there is its own.
        s.scroll_to(Axis::Rows, 3);
        assert_eq!(s.row_offset(3), 0.);
        assert_eq!(s.row_offset(5), 2. * h);
        s.scroll_to(Axis::Rows, 45);
        assert_eq!(s.row_offset(45), top);
        assert_eq!(s.row_offset(46), top + h);
    }

    #[test]
    fn rows_and_columns_on_screen_stop_where_the_view_ends() {
        let mut s = state();
        // 600 pixels less the top margin hold 26 rows, the last partly.
        let rows = s.rows_on_screen(600.);
        assert_eq!(rows.len(), ((600. - 84f32) / 20.).ceil() as usize);
        // Nine and a bit columns of the first page; the second page
        // starts off screen.
        assert_eq!(s.cols_on_screen(800.).len(), 10);
        s.set_viewport(600., 1000.);
        assert_eq!(s.cols_on_screen(1000.).len(), 12);
        assert_eq!(s.visible_cols(), 11);
        // The rows of a page's end, the gap and the next page's start.
        s.scroll_to(Axis::Rows, 40);
        let rows = s.rows_on_screen(600.);
        assert_eq!(rows.first().copied(), Some(40));
        // Five rows, then 1056 - 72 - 900 + 6 + 72 pixels before row 46.
        assert_eq!(s.row_offset(45), 100. + 162.);
        assert_eq!(rows.len(), 5 + ((600. - 262f32) / 20.).ceil() as usize);
    }

    #[test]
    fn revealing_a_cell_scrolls_over_the_gap() {
        let mut s = state();
        s.select(CellRef::new(50, 0), false);
        let top = s.row_offset(50);
        assert!(top >= 0. && top + s.row_height(50) <= 600., "{top}");
        s.select(CellRef::new(0, 12), false);
        let left = s.col_offset(12);
        assert!(left >= 0. && left + s.col_width(12) <= 800., "{left}");
    }

    #[test]
    fn the_print_scale_sizes_the_paper_and_not_the_cells() {
        let mut s = state();
        let w = s.default_col_width();
        let mut setup = s.page_setup().clone();
        setup.scale = 50;
        s.set_page_setup(setup);
        let axes = s.page_axes().unwrap();
        assert_eq!(s.default_col_width(), w);
        assert_eq!(axes.cols.page_of(0).paper, 1632.);
        assert_eq!(axes.cols.page_of(0).last, 20);
        assert_eq!(axes.cols.page_of(0).margin, (0.7f32 * 96. * 2.).round());
    }

    #[test]
    fn a_range_is_cut_into_the_pages_it_lies_on() {
        let s = state();
        let range = CellRange::new(CellRef::new(40, 8), CellRef::new(50, 11));
        let parts = s.page_parts(range);
        let cell = CellRef::new;
        assert_eq!(
            parts,
            [
                CellRange::new(cell(40, 8), cell(44, 9)),
                CellRange::new(cell(45, 8), cell(50, 9)),
                CellRange::new(cell(40, 10), cell(44, 11)),
                CellRange::new(cell(45, 10), cell(50, 11)),
            ]
        );
        let mut normal = state();
        normal.set_view_mode(SheetViewMode::Normal);
        assert_eq!(normal.page_parts(range), [range]);
    }

    #[test]
    fn the_papers_on_screen_lie_round_their_cells() {
        let mut s = state();
        s.set_viewport(600., 1000.);
        let papers = s.papers();
        assert_eq!(papers.len(), 2);
        let (first, second) = (papers[0], papers[1]);
        assert_eq!(first.rect, [EDGE_GAP, EDGE_GAP, 816., 1056.]);
        assert_eq!(first.cells, [EDGE_GAP + 67., EDGE_GAP + 72., 640., 900.]);
        assert_eq!((first.rows, first.cols), ((0, 44), (0, 9)));
        assert_eq!((first.number, second.number), (Some(1), Some(4)));
        assert_eq!(second.rect[0], EDGE_GAP + 816. + PAGE_GAP);
        // Scrolled into the first page, its paper starts off screen.
        s.scroll_to(Axis::Rows, 10);
        s.scroll_to(Axis::Cols, 12);
        let paper = s.papers()[0];
        assert_eq!((paper.down, paper.across), (0, 1));
        assert_eq!(paper.cells[0], -2. * 64.);
        assert_eq!(paper.rect[1], -10. * 20. - 72.);
        // Pages past the cells with something in them have no number.
        s.scroll_to(Axis::Cols, 25);
        assert_eq!(s.papers()[0].number, None);
        // Lines of one page make one run.
        assert_eq!(
            s.page_runs(Axis::Cols, vec![8, 9, 10, 11, 20]),
            [vec![8, 9], vec![10, 11], vec![20]]
        );
    }

    #[test]
    fn a_header_typed_in_place_is_written_with_excels_codes() {
        let mut s = state();
        let place = |footer, section, page| HeaderPlace {
            footer,
            section,
            page,
        };
        s.set_header_section(place(false, 1, 1), "Page &[Page] of &[Pages]");
        s.set_header_section(place(false, 0, 1), "Left");
        s.set_header_section(place(true, 2, 3), "&[Path]&[File]");
        let hf = s.page_setup().header_footer.clone();
        assert_eq!(hf.odd_header, "&LLeft&CPage &P of &N");
        assert_eq!(hf.odd_footer, "&R&Z&F");
        assert_eq!(
            s.header_section(place(false, 1, 2)),
            "Page &[Page] of &[Pages]"
        );
        // A first page of its own keeps its own header.
        let mut setup = s.page_setup().clone();
        setup.header_footer.different_first = true;
        setup.header_footer.different_odd_even = true;
        s.set_page_setup(setup);
        s.set_header_section(place(false, 1, 1), "Cover");
        s.set_header_section(place(true, 1, 2), "even");
        let hf = s.page_setup().header_footer.clone();
        assert_eq!(hf.first_header, "&CCover");
        assert_eq!(hf.even_footer, "&Ceven");
        assert_eq!(hf.odd_header, "&LLeft&CPage &P of &N");
        // Emptied, the section goes.
        s.set_header_section(place(false, 1, 1), "");
        assert_eq!(s.page_setup().header_footer.first_header, "");
    }

    /// Excel 365 opens a file whose header has 255 characters and not one
    /// with 256.
    #[test]
    fn a_header_too_long_for_a_file_is_cut() {
        let mut s = state();
        let place = |section| HeaderPlace {
            footer: false,
            section,
            page: 1,
        };
        s.set_header_section(place(0), "left");
        s.set_header_section(place(1), &"x".repeat(247));
        assert!(s.take_refusal().is_none());
        s.set_header_section(place(1), &format!("{}&[Page]", "x".repeat(246)));
        assert!(s.take_refusal().is_some());
        let header = &s.page_setup().header_footer.odd_header;
        assert_eq!(*header, format!("&Lleft&C{}", "x".repeat(246)));
        // Page Setup's is refused.
        let mut setup = s.page_setup().clone();
        setup.header_footer.odd_footer = "x".repeat(256);
        s.set_page_setup(setup);
        assert!(s.take_refusal().is_some());
        assert_eq!(s.page_setup().header_footer.odd_footer, "");
    }

    #[test]
    fn a_header_is_kept_on_the_sheet_it_was_typed_on() {
        let mut s = state();
        let first = s.sheet();
        s.add_sheet();
        assert_ne!(s.sheet(), first);
        let place = HeaderPlace {
            footer: false,
            section: 1,
            page: 1,
        };
        s.set_header_section_on(first, place, "typed");
        assert_eq!(s.page_setup().header_footer.odd_header, "");
        assert_eq!(s.book.page_setup(first).header_footer.odd_header, "&Ctyped");
    }

    /// As its gridlines, headings and view stay.
    #[test]
    fn a_workbook_marked_as_final_keeps_its_rulers() {
        let mut s = state();
        s.set_final(true);
        s.set_show_rulers(false);
        s.set_page_whitespace_hidden(true);
        assert!(s.show_rulers() && !s.page_whitespace_hidden());
    }

    #[test]
    fn a_page_with_nothing_but_a_fill_is_a_page_of_the_sheet() {
        let mut s = GridState::new(Book::new());
        s.set_viewport(600., 800.);
        s.set_view_mode(SheetViewMode::PageLayout);
        // Nothing to print: every page but the first asks for data.
        assert_eq!(s.page_axes().unwrap().page_count(), 1);
        let numbers = |s: &GridState| s.papers().iter().map(|p| p.number).collect::<Vec<_>>();
        assert_eq!(numbers(&s)[0], Some(1));
        s.scroll_to(Axis::Rows, 60);
        assert!(numbers(&s).iter().all(Option::is_none));
        // A fill prints, so its page has a number and a header.
        s.select(CellRef::new(50, 0), false);
        s.set_fill(Some(zcel_core::Color::rgb(0xFF0000)));
        let axes = s.page_axes().unwrap();
        assert_eq!((axes.data_pages, axes.page_count()), ((2, 1), 2));
    }

    #[test]
    fn a_drawing_lies_on_the_page_of_its_cells() {
        use zcel_core::{Anchor, Marker};
        let mut s = state();
        // Half a column into L, on the second page across, and half a
        // row into row 50, on the second page down.
        let half = zcel_core::EMU_PER_PIXEL * 32;
        let anchor = Anchor::OneCell {
            from: Marker::new(11, half, 49, zcel_core::EMU_PER_PIXEL * 10),
            size: (half * 2, half * 2),
        };
        let at = |s: &GridState| {
            let rect = s.drawing_rect(&anchor);
            (rect.x, rect.y)
        };
        assert_eq!(at(&s), (s.col_offset(11) + 32., s.row_offset(49) + 10.));
        // Scrolled, it stays with its cells.
        s.scroll_to(Axis::Rows, 47);
        s.scroll_to(Axis::Cols, 11);
        assert_eq!(at(&s), (s.col_offset(11) + 32., s.row_offset(49) + 10.));
        // A place on the sheet is the cell it is over; one in a margin,
        // the start of the page's first cell.
        let rect = s.anchor_rect(&anchor);
        assert_eq!(s.anchor_at(&anchor, rect), anchor);
        let in_margin = super::super::drawings::Rect {
            x: rect.x - 32. - 64. - 20.,
            ..rect
        };
        assert_eq!(
            s.anchor_at(&anchor, in_margin).from(),
            Some(Marker::new(10, 0, 49, zcel_core::EMU_PER_PIXEL * 10))
        );
    }

    #[test]
    fn the_rulers_measure_the_active_cells_page_from_its_margins() {
        let mut s = state();
        s.set_viewport(600., 1000.);
        let across = s.ruler(Axis::Cols).unwrap();
        assert_eq!(across.paper, (EDGE_GAP, EDGE_GAP + 816.));
        assert_eq!(
            (across.zero, across.end),
            (EDGE_GAP + 67., EDGE_GAP + 816. - 67.)
        );
        assert_eq!(across.inch, 96.);
        assert_eq!(across.active, (across.zero, across.zero + 64.));
        let down = s.ruler(Axis::Rows).unwrap();
        assert_eq!(
            (down.zero, down.end),
            (EDGE_GAP + 72., EDGE_GAP + 1056. - 72.)
        );
        // The active cell on the second page across: the ruler is that
        // page's.
        s.select(CellRef::new(0, 11), false);
        let across = s.ruler(Axis::Cols).unwrap();
        assert_eq!(across.zero, s.col_offset(10));
        assert_eq!(across.paper.0, s.col_offset(10) - 67.);
        assert_eq!(across.active.0, s.col_offset(11));
        // No rulers without the white space.
        s.set_page_whitespace_hidden(true);
        assert_eq!(s.ruler(Axis::Cols), None);
    }

    #[test]
    fn a_margin_dragged_on_the_ruler_is_the_pages_margin() {
        let mut s = state();
        let left = MarginGrip {
            axis: Axis::Cols,
            leading: true,
        };
        // An inch and a half from the paper's edge.
        s.drag_margin(left, EDGE_GAP + 144.);
        assert_eq!(s.page_setup().margins.left, 1.5);
        assert_eq!(s.col_offset(0), EDGE_GAP + 144.);
        // Fewer columns fit now.
        assert_eq!(s.page_axes().unwrap().cols.page_of(0).last, 8);
        let bottom = MarginGrip {
            axis: Axis::Rows,
            leading: false,
        };
        s.drag_margin(bottom, EDGE_GAP + 1056. - 48.);
        assert_eq!(s.page_setup().margins.bottom, 0.5);
        // A margin stops where the cells would have less than half an
        // inch, and at the paper's edge.
        s.drag_margin(left, EDGE_GAP + 5000.);
        assert_eq!(s.page_setup().margins.left, 8.5 - 0.7 - 0.5);
        s.drag_margin(left, -500.);
        assert_eq!(s.page_setup().margins.left, 0.);
    }

    #[test]
    fn a_margin_let_go_where_it_was_is_not_rounded() {
        let mut s = state();
        let mut setup = s.page_setup().clone();
        setup.margins.left = 0.2362;
        setup.margins.right = 0.2362;
        s.set_page_setup(setup);
        let revision = s.revision();
        for leading in [true, false] {
            let ruler = s.ruler(Axis::Cols).unwrap();
            let at = if leading { ruler.zero } else { ruler.end };
            let axis = Axis::Cols;
            s.drag_margin(MarginGrip { axis, leading }, at);
        }
        let margins = s.page_setup().margins;
        assert_eq!((margins.left, margins.right), (0.2362, 0.2362));
        assert_eq!(s.revision(), revision);
    }

    #[test]
    fn hiding_the_white_space_closes_the_pages_up() {
        let mut s = state();
        s.set_page_whitespace_hidden(true);
        let w = s.default_col_width();
        assert_eq!(s.col_offset(0), 0.);
        assert_eq!(s.col_offset(10), 10. * w + HIDDEN_GAP);
    }
}
