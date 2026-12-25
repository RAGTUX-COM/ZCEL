//! Page Break Preview: a sheet as the pages it prints on, and what
//! dragging a page break or an edge of the print area does to its setup.
//!
//! What is shown comes from [`page_bands`]: the ranges that print, each
//! page's cells with its number, and a line where each page ends, which
//! is manual when someone put the break there and automatic when the
//! paper did.
//!
//! Dragging is Excel's, read from Excel 365 by moving breaks through
//! `HPageBreak.Location` and `DragOff`: a break let go elsewhere is a
//! manual break there. Dragged further on than the paper holds, the
//! scale comes down to the largest whole percent at which the page
//! before the break still fits, and the automatic breaks before it stay
//! where they were, as manual ones. Dragged past the end of the print
//! area, everything from the page before it on is one page. A manual
//! break dragged off before the area's first line is removed.

use std::collections::BTreeSet;

use super::paginate::{AreaBands, page_bands, print_ranges};
use super::{PageOrder, PageSetup};
use crate::{Axis, Book, CellRange, CellRef, SheetId};

/// A line where a page ends: before row or column `at`, across the
/// lines `span` of the other axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreakLine {
    /// Rows for a break between two rows, drawn across.
    pub axis: Axis,
    pub at: u32,
    pub span: (u32, u32),
    /// Someone put it there.
    pub manual: bool,
    /// The print area it breaks, by index.
    pub area: usize,
}

/// A page's cells and the number it prints as, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageBox {
    pub number: usize,
    pub range: CellRange,
}

/// A side of a print area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

impl Edge {
    /// The axis whose lines the edge lies between: rows for the top and
    /// the bottom.
    pub const fn axis(self) -> Axis {
        match self {
            Self::Top | Self::Bottom => Axis::Rows,
            Self::Left | Self::Right => Axis::Cols,
        }
    }
}

/// What Page Break Preview shows of a sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BreakPreview {
    /// The ranges that print; everything else is greyed.
    pub areas: Vec<CellRange>,
    /// The bands of rows and columns each of them is cut into, whose
    /// product its pages are: see [`BreakPreview::pages_among`].
    bands: Vec<AreaBands>,
    over_first: bool,
    pub breaks: Vec<BreakLine>,
}

impl BreakPreview {
    /// Whether `cell` prints.
    pub fn prints(&self, cell: CellRef) -> bool {
        self.areas.iter().any(|a| a.contains(cell))
    }

    /// How many pages there are.
    pub fn page_count(&self) -> usize {
        self.bands.iter().map(|b| b.rows.len() * b.cols.len()).sum()
    }

    /// The pages with cells among the rows `rows` and the columns `cols`,
    /// each in order. Only these are made: a sheet with something in its
    /// last cell has millions.
    pub fn pages_among(&self, rows: &[u32], cols: &[u32]) -> Vec<PageBox> {
        // Which of `bands` hold one of `lines`.
        let shown = |bands: &[(u32, u32)], lines: &[u32]| {
            let mut out: Vec<usize> = Vec::new();
            for line in lines {
                let at = bands.partition_point(|b| b.1 < *line);
                if bands.get(at).is_some_and(|b| b.0 <= *line) && out.last() != Some(&at) {
                    out.push(at);
                }
            }
            out
        };
        let mut before = 0;
        let mut out = Vec::new();
        for area in &self.bands {
            let (down, across) = (area.rows.len(), area.cols.len());
            for r in shown(&area.rows, rows) {
                for c in shown(&area.cols, cols) {
                    let place = if self.over_first {
                        r * across + c
                    } else {
                        c * down + r
                    };
                    let (rows, cols) = (area.rows[r], area.cols[c]);
                    out.push(PageBox {
                        number: before + place + 1,
                        range: CellRange::new(
                            CellRef::new(rows.0, cols.0),
                            CellRef::new(rows.1, cols.1),
                        ),
                    });
                }
            }
            before += down * across;
        }
        out.sort_unstable_by_key(|p| p.number);
        out
    }
}

/// The first lines of the bands of `axis` in print area `area`, the
/// area's own first line among them.
fn band_starts(bands: &[AreaBands], area: usize, axis: Axis) -> BTreeSet<u32> {
    let area = bands.get(area).map(|b| match axis {
        Axis::Rows => &b.rows,
        Axis::Cols => &b.cols,
    });
    area.into_iter().flatten().map(|band| band.0).collect()
}

/// The manual breaks of `setup` along `axis`.
fn manual(setup: &PageSetup, axis: Axis) -> &BTreeSet<u32> {
    match axis {
        Axis::Rows => &setup.row_breaks,
        Axis::Cols => &setup.col_breaks,
    }
}

fn manual_mut(setup: &mut PageSetup, axis: Axis) -> &mut BTreeSet<u32> {
    match axis {
        Axis::Rows => &mut setup.row_breaks,
        Axis::Cols => &mut setup.col_breaks,
    }
}

/// The first and last line of `range` along `axis`.
fn extent(range: CellRange, axis: Axis) -> (u32, u32) {
    (axis.of(range.start), axis.of(range.end))
}

/// What Page Break Preview shows of `sheet` printed with `setup`.
pub fn break_preview(book: &Book, sheet: SheetId, setup: &PageSetup) -> BreakPreview {
    if book.is_chart_sheet(sheet) {
        return BreakPreview::default();
    }
    let areas = print_ranges(book, sheet, setup);
    let bands = page_bands(book, sheet, setup).areas;
    let mut breaks = Vec::new();
    for (index, area) in areas.iter().enumerate() {
        for axis in [Axis::Rows, Axis::Cols] {
            // Fitting to a number of pages sets the breaks across aside.
            let fitted = setup.fit_to_page
                && match axis {
                    Axis::Rows => setup.fit_height > 0,
                    Axis::Cols => setup.fit_width > 0,
                };
            let first = extent(*area, axis).0;
            for at in band_starts(&bands, index, axis) {
                if at > first {
                    breaks.push(BreakLine {
                        axis,
                        at,
                        span: extent(*area, axis.other()),
                        manual: !fitted && manual(setup, axis).contains(&at),
                        area: index,
                    });
                }
            }
        }
    }
    BreakPreview {
        areas,
        bands,
        over_first: setup.page_order == PageOrder::OverThenDown,
        breaks,
    }
}

/// `setup` with its scale as a percentage rather than a number of pages
/// to fit, the pages staying as they are.
fn scaled(book: &Book, sheet: SheetId, setup: &PageSetup) -> PageSetup {
    let mut next = setup.clone();
    if setup.fit_to_page {
        let scale = page_bands(book, sheet, setup).scale;
        next.fit_to_page = false;
        next.scale = ((scale * 100.).round() as u16).clamp(10, 400);
    }
    next
}

/// The setup after the break before line `from` of `axis` in print area
/// `area` was dragged to lie before line `to`: see the module's text.
/// A `to` at or before the area's first line is off its start, one past
/// its last line off its end.
pub fn move_break(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    axis: Axis,
    area: usize,
    from: u32,
    to: u32,
) -> PageSetup {
    let Some(range) = print_ranges(book, sheet, setup).get(area).copied() else {
        return setup.clone();
    };
    let (first, last) = extent(range, axis);
    if to == from || from <= first || from > last {
        return setup.clone();
    }
    let mut next = scaled(book, sheet, setup);
    let starts = band_starts(&page_bands(book, sheet, &next).areas, area, axis);
    let was_manual = manual_mut(&mut next, axis).remove(&from);
    if to <= first {
        // Off the start: a manual break goes, and an automatic one is
        // the paper's, which stays.
        return if was_manual { next } else { setup.clone() };
    }
    let to = to.min(last + 1);
    if to <= last {
        manual_mut(&mut next, axis).insert(to);
    }
    if to < from {
        return next;
    }
    // The page that ended at the break now runs on to `to`: the breaks
    // it is dragged over go, and the scale comes down until it fits.
    manual_mut(&mut next, axis).retain(|b| *b <= from || *b >= to);
    let page_start = starts.range(..from).next_back().copied().unwrap_or(first);
    let fits = |setup: &PageSetup| {
        let starts = band_starts(&page_bands(book, sheet, setup).areas, area, axis);
        starts.range(page_start + 1..to).next().is_none()
    };
    if fits(&next) {
        return next;
    }
    // The breaks before it stay where they are at the new scale.
    for start in starts.range(first + 1..from) {
        manual_mut(&mut next, axis).insert(*start);
    }
    let with = |percent: u16| PageSetup {
        scale: percent,
        ..next.clone()
    };
    // What fits at a scale fits at every smaller one, so search.
    let (mut lo, mut hi) = (10, next.scale.clamp(10, 400));
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if fits(&with(mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    with(lo)
}

/// The setup after `edge` of print area `area` was dragged to lie before
/// line `to` (after the line before it, for the right and the bottom).
/// A sheet without a print area gets one: what it printed, with that
/// edge moved.
pub fn move_area_edge(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    area: usize,
    edge: Edge,
    to: u32,
) -> PageSetup {
    let mut areas = print_ranges(book, sheet, setup);
    let Some(range) = areas.get_mut(area) else {
        return setup.clone();
    };
    let axis = edge.axis();
    let (first, last) = extent(*range, axis);
    let size = axis.size();
    match edge {
        Edge::Left | Edge::Top => {
            range.start = axis.with(range.start, to.min(last));
        }
        Edge::Right | Edge::Bottom => {
            let end = to.clamp(first + 1, size) - 1;
            range.end = axis.with(range.end, end);
        }
    }
    let mut next = setup.clone();
    next.print_area = areas;
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet of `rows` by `cols` numbers: 50 default rows and 9 default
    /// columns fit a Letter page.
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

    /// Every page, in the order they print.
    fn pages(preview: &BreakPreview) -> Vec<PageBox> {
        let all: Vec<u32> = (0..200).collect();
        preview.pages_among(&all, &all)
    }

    #[test]
    fn a_sheet_used_to_its_last_cell_has_only_the_pages_asked_for() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let last = CellRef::new(crate::MAX_ROWS - 1, crate::MAX_COLS - 1);
        book.set_input(sheet, last, "1").unwrap();
        let setup = PageSetup::default();
        let preview = break_preview(&book, sheet, &setup);
        assert!(preview.page_count() > 30_000_000);
        let shown = preview.pages_among(&[last.row - 1, last.row], &[last.col]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].number, preview.page_count());
        assert_eq!(shown[0].range.end, last);
        // Nor does moving a break make them all.
        let moved = move_break(&book, sheet, &setup, Axis::Cols, 0, 10, 4);
        assert_eq!(moved.col_breaks, [4].into());
    }

    fn lines(preview: &BreakPreview, axis: Axis) -> Vec<(u32, bool)> {
        preview
            .breaks
            .iter()
            .filter(|b| b.axis == axis)
            .map(|b| (b.at, b.manual))
            .collect()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap();
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    #[test]
    fn a_sheet_shows_as_its_pages_numbered_down_then_over() {
        let (book, sheet) = book(120, 20);
        let mut setup = PageSetup::default();
        setup.row_breaks.insert(29);
        let preview = break_preview(&book, sheet, &setup);
        assert_eq!(preview.areas, vec![range("A1:T120")]);
        // Excel 365's pages for this sheet, but for where its printer
        // puts the automatic breaks.
        let rows = lines(&preview, Axis::Rows);
        assert_eq!(rows[0], (29, true));
        assert!(rows[1..].iter().all(|(_, manual)| !manual));
        let cols = lines(&preview, Axis::Cols);
        assert!(!cols.is_empty() && cols.iter().all(|(_, manual)| !manual));
        assert_eq!(preview.breaks[0].span, (0, 19), "across the whole area");
        let across = cols.len() + 1;
        let down = rows.len() + 1;
        assert_eq!(pages(&preview).len(), across * down);
        assert_eq!(pages(&preview)[0].range.start, CellRef::new(0, 0));
        assert_eq!(pages(&preview)[0].range.end.row, 28);
        assert_eq!(pages(&preview)[1].range.start, CellRef::new(29, 0));
        assert_eq!(pages(&preview)[down].number, down + 1);
        assert_eq!(
            pages(&preview)[down].range.start,
            CellRef::new(0, cols[0].0)
        );
        assert!(preview.prints(CellRef::new(119, 19)));
        assert!(!preview.prints(CellRef::new(120, 0)));
        // Over, then down.
        setup.page_order = crate::print::PageOrder::OverThenDown;
        let preview = break_preview(&book, sheet, &setup);
        assert_eq!(pages(&preview)[1].range.start, CellRef::new(0, cols[0].0));
    }

    #[test]
    fn each_print_area_has_its_own_pages_and_the_rest_is_greyed() {
        let (book, sheet) = book(40, 12);
        let setup = PageSetup {
            print_area: vec![range("C3:H20"), range("J5:K12")],
            ..PageSetup::default()
        };
        let preview = break_preview(&book, sheet, &setup);
        assert_eq!(preview.areas, setup.print_area);
        assert_eq!(
            pages(&preview),
            vec![
                PageBox {
                    number: 1,
                    range: range("C3:H20")
                },
                PageBox {
                    number: 2,
                    range: range("J5:K12")
                },
            ]
        );
        assert!(preview.breaks.is_empty());
        assert!(!preview.prints(CellRef::new(0, 0)));
        assert!(preview.prints(CellRef::new(4, 9)));
        // An empty sheet prints nothing.
        let empty = Book::new();
        let preview = break_preview(&empty, empty.first_sheet(), &PageSetup::default());
        assert_eq!(preview, BreakPreview::default());
    }

    #[test]
    fn a_break_fitted_away_is_not_shown_as_manual() {
        let (book, sheet) = book(120, 4);
        let mut setup = PageSetup::default();
        setup.row_breaks.insert(20);
        setup.fit_to_page = true;
        setup.fit_width = 1;
        setup.fit_height = 0;
        let preview = break_preview(&book, sheet, &setup);
        assert_eq!(lines(&preview, Axis::Rows)[0], (20, true));
        setup.fit_height = 2;
        let preview = break_preview(&book, sheet, &setup);
        assert!(lines(&preview, Axis::Rows).iter().all(|(_, m)| !m));
    }

    /// The automatic breaks of the rows of `book` with `setup`.
    fn row_starts(book: &Book, sheet: SheetId, setup: &PageSetup) -> Vec<(u32, bool)> {
        lines(&break_preview(book, sheet, setup), Axis::Rows)
    }

    #[test]
    fn a_break_dragged_back_is_manual_there_and_the_scale_stays() {
        let (book, sheet) = book(120, 4);
        let setup = PageSetup::default();
        let before = row_starts(&book, sheet, &setup);
        let per_page = before[0].0;
        let moved = move_break(&book, sheet, &setup, Axis::Rows, 0, per_page, 19);
        assert_eq!(moved.scale, 100);
        assert_eq!(moved.row_breaks, [19].into());
        // As in Excel (rows 45 and 89 there): the pages after it are
        // counted from the new break.
        let after = row_starts(&book, sheet, &moved);
        assert_eq!(after[0], (19, true));
        assert_eq!(after[1], (19 + per_page, false));
        // A manual break dragged off the top goes; an automatic one
        // does not.
        let off = move_break(&book, sheet, &moved, Axis::Rows, 0, 19, 0);
        assert_eq!(off, setup);
        let off = move_break(&book, sheet, &setup, Axis::Rows, 0, per_page, 0);
        assert_eq!(off, setup);
    }

    #[test]
    fn a_break_dragged_on_scales_the_sheet_down_to_fit_its_page() {
        let (book, sheet) = book(120, 4);
        let setup = PageSetup::default();
        let per_page = row_starts(&book, sheet, &setup)[0].0;
        // One row more than fits.
        let to = per_page + 15;
        let moved = move_break(&book, sheet, &setup, Axis::Rows, 0, per_page, to);
        assert_eq!(moved.row_breaks, [to].into());
        // Excel: 44 rows fit, and with 59 before the break the scale is
        // 75%. Here the largest whole percent at which they fit.
        let expected = (per_page * 100 / to) as u16;
        assert!(
            moved.scale == expected || moved.scale == expected + 1,
            "{} for {expected}",
            moved.scale
        );
        assert_eq!(row_starts(&book, sheet, &moved)[0], (to, true));
        let larger = PageSetup {
            scale: moved.scale + 1,
            ..moved.clone()
        };
        assert_ne!(row_starts(&book, sheet, &larger)[0].0, to);
    }

    #[test]
    fn the_breaks_before_one_dragged_on_stay_where_they_were() {
        let (book, sheet) = book(120, 4);
        let setup = PageSetup::default();
        let before = row_starts(&book, sheet, &setup);
        let (first, second) = (before[0].0, before[1].0);
        // Excel: breaks at 45 and 89, the second dragged to 95, gives
        // manual breaks at 45 and 95 and 89%.
        let moved = move_break(&book, sheet, &setup, Axis::Rows, 0, second, second + 6);
        assert_eq!(moved.row_breaks, [first, second + 6].into());
        assert!(moved.scale < 100);
        let after = row_starts(&book, sheet, &moved);
        assert_eq!(&after[..2], [(first, true), (second + 6, true)]);
    }

    #[test]
    fn a_break_dragged_off_the_end_makes_one_page_of_the_rest() {
        let (book, sheet) = book(120, 20);
        let setup = PageSetup::default();
        let cols = lines(&break_preview(&book, sheet, &setup), Axis::Cols);
        let moved = move_break(&book, sheet, &setup, Axis::Cols, 0, cols[0].0, 20);
        assert!(moved.col_breaks.is_empty());
        // Ten columns of 48 points fit the 511 across a Letter page, and
        // twenty do at 53%. (Excel on the machine asked fitted nine, its
        // columns being wider on that printer, and went to 48%.)
        assert_eq!(moved.scale, 53);
        assert!(lines(&break_preview(&book, sheet, &moved), Axis::Cols).is_empty());
        // A sheet fitted to pages keeps its scale as a percentage.
        let fitted = PageSetup {
            fit_to_page: true,
            fit_width: 1,
            fit_height: 0,
            ..PageSetup::default()
        };
        let rows = row_starts(&book, sheet, &fitted);
        let moved = move_break(&book, sheet, &fitted, Axis::Rows, 0, rows[0].0, 10);
        assert!(!moved.fit_to_page);
        assert!(moved.scale <= 100);
        assert_eq!(row_starts(&book, sheet, &moved)[0], (10, true));
    }

    #[test]
    fn an_edge_dragged_sets_the_print_area() {
        let (book, sheet) = book(40, 12);
        let setup = PageSetup::default();
        let moved = move_area_edge(&book, sheet, &setup, 0, Edge::Right, 5);
        assert_eq!(moved.print_area, vec![range("A1:E40")]);
        let moved = move_area_edge(&book, sheet, &moved, 0, Edge::Top, 2);
        assert_eq!(moved.print_area, vec![range("A3:E40")]);
        let moved = move_area_edge(&book, sheet, &moved, 0, Edge::Bottom, 60);
        assert_eq!(moved.print_area, vec![range("A3:E60")]);
        // Never past its other edge.
        let moved = move_area_edge(&book, sheet, &moved, 0, Edge::Left, 30);
        assert_eq!(moved.print_area, vec![range("E3:E60")]);
        let moved = move_area_edge(&book, sheet, &moved, 0, Edge::Bottom, 0);
        assert_eq!(moved.print_area, vec![range("E3:E3")]);
        // The second of two areas.
        let two = PageSetup {
            print_area: vec![range("A1:B2"), range("D4:E8")],
            ..PageSetup::default()
        };
        let moved = move_area_edge(&book, sheet, &two, 1, Edge::Left, 2);
        assert_eq!(moved.print_area, vec![range("A1:B2"), range("C4:E8")]);
    }
}
