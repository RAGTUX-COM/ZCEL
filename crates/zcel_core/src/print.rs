//! Printing a sheet: the page setup a file stores with it (paper,
//! orientation, scaling, margins, centring, gridlines and headings, page
//! order, headers and footers, the print area, rows and columns repeated
//! on every page, manual page breaks), how that turns the sheet into pages
//! (`paginate.rs`), and what each page draws (`layout.rs`), in points from
//! the page's top-left corner, for a PDF writer or a preview to put down.
//!
//! Lengths in the setup are in inches, as files store them; everything
//! laid out is in points (72 to the inch).

mod header_pictures;
mod headers;
mod job;
mod layout;
mod objects;
mod paginate;
mod preview;

use std::collections::BTreeSet;

pub use header_pictures::{HeaderPages, HeaderPicture, HeaderPictureColor, HeaderSlot};
pub use headers::{
    HEADER_LIMIT, HeaderContext, HeaderRun, RunOn, cut_header, fits_header, header_length,
    join_sections, render_section, section_from_edit, section_to_edit, split_sections,
};
pub use job::{JobPart, PrintWhat, job_page, job_pages, part_context, print_job};
pub use layout::{
    ApproxMeasure, Dash, Font, Item, Measure, PageLayout, Rect, Region, header_pictures_at,
    layout_page, layout_range, range_points,
};
pub use paginate::{
    AreaBands, Geometry, Page, PageBands, Pages, Pagination, base_col_px, page_bands, paginate,
    paginate_with,
};
pub use preview::{
    BreakLine, BreakPreview, Edge, PageBox, break_preview, move_area_edge, move_break,
};

use crate::{CellRange, CellRef, LineEdit, MAX_COLS, MAX_ROWS, column_name};

/// Points to the inch.
pub const POINTS_PER_INCH: f32 = 72.;
/// The width of a column nobody has resized, in characters as files
/// store them: 64 pixels of a 7-pixel digit.
pub const DEFAULT_COL_CHARS: f32 = 9.140_625;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

/// The order pages are numbered and printed in when a sheet is both too
/// wide and too long for one page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageOrder {
    /// Down the first band of columns, then the next band: Excel's default.
    #[default]
    DownThenOver,
    OverThenDown,
}

/// What cells holding errors print as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintErrors {
    #[default]
    Displayed,
    Blank,
    /// `--`
    Dash,
    /// `#N/A`
    NotAvailable,
}

impl PrintErrors {
    /// The `errors` attribute of `<pageSetup>`.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Displayed => "displayed",
            Self::Blank => "blank",
            Self::Dash => "dash",
            Self::NotAvailable => "NA",
        }
    }

    pub fn from_file(name: &str) -> Self {
        match name {
            "blank" => Self::Blank,
            "dash" => Self::Dash,
            "NA" => Self::NotAvailable,
            _ => Self::Displayed,
        }
    }
}

/// Whether notes print, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintComments {
    #[default]
    None,
    AtEnd,
    AsDisplayed,
}

impl PrintComments {
    /// The `cellComments` attribute of `<pageSetup>`.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::AtEnd => "atEnd",
            Self::AsDisplayed => "asDisplayed",
        }
    }

    pub fn from_file(name: &str) -> Self {
        match name {
            "atEnd" => Self::AtEnd,
            "asDisplayed" => Self::AsDisplayed,
            _ => Self::None,
        }
    }
}

/// The page's margins, in inches: the edges of the cells, and how far the
/// header and footer sit from the top and bottom of the paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub header: f64,
    pub footer: f64,
}

impl Default for Margins {
    /// Excel's "Normal" margins.
    fn default() -> Self {
        Self {
            left: 0.7,
            right: 0.7,
            top: 0.75,
            bottom: 0.75,
            header: 0.3,
            footer: 0.3,
        }
    }
}

/// Headers and footers as files store them: each a string of text and
/// `&` codes, with `&L`, `&C` and `&R` starting its three sections (see
/// [`split_sections`]). The first page and even pages can have their own.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderFooter {
    pub odd_header: String,
    pub odd_footer: String,
    pub even_header: String,
    pub even_footer: String,
    pub first_header: String,
    pub first_footer: String,
    pub different_odd_even: bool,
    pub different_first: bool,
    /// The header and footer grow and shrink with the sheet's scaling.
    pub scale_with_doc: bool,
    /// The left and right sections line up with the page margins rather
    /// than the paper's edges.
    pub align_with_margins: bool,
    /// The pictures of its sections, which show where their text has `&G`.
    pub pictures: std::collections::BTreeMap<HeaderSlot, HeaderPicture>,
}

impl Default for HeaderFooter {
    fn default() -> Self {
        Self {
            odd_header: String::new(),
            odd_footer: String::new(),
            even_header: String::new(),
            even_footer: String::new(),
            first_header: String::new(),
            first_footer: String::new(),
            different_odd_even: false,
            different_first: false,
            scale_with_doc: true,
            align_with_margins: true,
            pictures: Default::default(),
        }
    }
}

impl HeaderFooter {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// Whether any of its headers or footers says anything.
    pub fn has_text(&self) -> bool {
        [
            &self.odd_header,
            &self.odd_footer,
            &self.even_header,
            &self.even_footer,
            &self.first_header,
            &self.first_footer,
        ]
        .into_iter()
        .any(|text| !text.trim().is_empty())
    }

    /// The header and footer of page `number` (1 for the first page
    /// printed, whatever sheet it is of and whatever number it shows).
    pub fn for_page(&self, number: usize) -> (&str, &str) {
        match self.pages_of(number) {
            HeaderPages::First => (&self.first_header, &self.first_footer),
            HeaderPages::Even => (&self.even_header, &self.even_footer),
            HeaderPages::Odd => (&self.odd_header, &self.odd_footer),
        }
    }
}

/// How a sheet prints. The default is what a sheet without print settings
/// gets: Letter, portrait, 100 %, Excel's normal margins.
#[derive(Debug, Clone, PartialEq)]
pub struct PageSetup {
    pub orientation: Orientation,
    /// The paper by the number files give it (see [`paper_size`]); 1 is
    /// Letter and 9 is A4.
    pub paper: u32,
    /// Percent, 10 to 400, used unless `fit_to_page`.
    pub scale: u16,
    /// Shrink to fit `fit_width` pages across and `fit_height` down, where
    /// 0 means as many as it takes.
    pub fit_to_page: bool,
    pub fit_width: u32,
    pub fit_height: u32,
    /// The number the first page shows, when not 1.
    pub first_page_number: Option<i32>,
    pub page_order: PageOrder,
    pub black_and_white: bool,
    pub draft: bool,
    pub comments: PrintComments,
    pub errors: PrintErrors,
    pub margins: Margins,
    pub center_horizontally: bool,
    pub center_vertically: bool,
    pub gridlines: bool,
    /// Row numbers and column letters.
    pub headings: bool,
    pub header_footer: HeaderFooter,
    /// The ranges to print, each starting its own pages; empty prints the
    /// sheet's used cells.
    pub print_area: Vec<CellRange>,
    /// Rows printed at the top of every page, as a span of rows.
    pub title_rows: Option<(u32, u32)>,
    /// Columns printed at the left of every page.
    pub title_cols: Option<(u32, u32)>,
    /// Manual page breaks: each row (column) here starts a new page.
    pub row_breaks: BTreeSet<u32>,
    pub col_breaks: BTreeSet<u32>,
    /// Those of the manual breaks a file says a PivotTable made (`pt`).
    /// Excel treats them as any other manual break and writes the mark
    /// back, and so does zcel. What a PivotTable asks for itself is
    /// [`crate::Book::pivot_page_breaks`], which no file holds.
    pub pivot_row_breaks: BTreeSet<u32>,
    pub pivot_col_breaks: BTreeSet<u32>,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            orientation: Orientation::Portrait,
            paper: 1,
            scale: 100,
            fit_to_page: false,
            fit_width: 1,
            fit_height: 1,
            first_page_number: None,
            page_order: PageOrder::DownThenOver,
            black_and_white: false,
            draft: false,
            comments: PrintComments::None,
            errors: PrintErrors::Displayed,
            margins: Margins::default(),
            center_horizontally: false,
            center_vertically: false,
            gridlines: false,
            headings: false,
            header_footer: HeaderFooter::default(),
            print_area: Vec::new(),
            title_rows: None,
            title_cols: None,
            row_breaks: BTreeSet::new(),
            col_breaks: BTreeSet::new(),
            pivot_row_breaks: BTreeSet::new(),
            pivot_col_breaks: BTreeSet::new(),
        }
    }
}

impl PageSetup {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    /// The paper's width and height in points, turned for the orientation.
    pub fn paper_points(&self) -> (f32, f32) {
        let (w, h) = paper_size(self.paper).map_or((8.5, 11.), |p| (p.width, p.height));
        let (w, h) = (w * POINTS_PER_INCH, h * POINTS_PER_INCH);
        match self.orientation {
            Orientation::Portrait => (w, h),
            Orientation::Landscape => (h, w),
        }
    }

    /// The scale used when the setup does not fit to pages, as a factor.
    pub fn scale_factor(&self) -> f32 {
        f32::from(self.scale.clamp(10, 400)) / 100.
    }

    /// The setup after rows or columns were inserted or deleted: the print
    /// area, titles and breaks follow the cells they named, and go when
    /// those cells go.
    pub fn after(&self, edit: &LineEdit) -> Self {
        let mut next = self.clone();
        next.print_area = self
            .print_area
            .iter()
            .filter_map(|r| edit.map_range(*r))
            .collect();
        let span = |span: Option<(u32, u32)>, axis| match span {
            Some((lo, hi)) if edit.axis == axis => edit.map_span(lo, hi),
            other => other,
        };
        next.title_rows = span(self.title_rows, crate::Axis::Rows);
        next.title_cols = span(self.title_cols, crate::Axis::Cols);
        let breaks = |breaks: &BTreeSet<u32>, axis| -> BTreeSet<u32> {
            if edit.axis != axis {
                return breaks.clone();
            }
            breaks
                .iter()
                .filter_map(|&b| edit.map_line(b))
                .filter(|&b| b > 0)
                .collect()
        };
        next.row_breaks = breaks(&self.row_breaks, crate::Axis::Rows);
        next.col_breaks = breaks(&self.col_breaks, crate::Axis::Cols);
        next.pivot_row_breaks = breaks(&self.pivot_row_breaks, crate::Axis::Rows);
        next.pivot_col_breaks = breaks(&self.pivot_col_breaks, crate::Axis::Cols);
        next
    }
}

/// A paper size a file can name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    pub code: u32,
    pub name: &'static str,
    /// In inches, portrait.
    pub width: f32,
    pub height: f32,
}

const fn inches(code: u32, name: &'static str, width: f32, height: f32) -> Paper {
    Paper {
        code,
        name,
        width,
        height,
    }
}

const fn mm(code: u32, name: &'static str, width: f32, height: f32) -> Paper {
    Paper {
        code,
        name,
        width: width / 25.4,
        height: height / 25.4,
    }
}

/// The paper sizes of the file format, by their codes (ECMA-376 part 1,
/// 18.3.1.63).
pub const PAPERS: &[Paper] = &[
    inches(1, "Letter", 8.5, 11.),
    inches(2, "Letter Small", 8.5, 11.),
    inches(3, "Tabloid", 11., 17.),
    inches(4, "Ledger", 17., 11.),
    inches(5, "Legal", 8.5, 14.),
    inches(6, "Statement", 5.5, 8.5),
    inches(7, "Executive", 7.25, 10.5),
    mm(8, "A3", 297., 420.),
    mm(9, "A4", 210., 297.),
    mm(10, "A4 Small", 210., 297.),
    mm(11, "A5", 148., 210.),
    mm(12, "B4", 250., 353.),
    mm(13, "B5", 176., 250.),
    inches(14, "Folio", 8.5, 13.),
    mm(15, "Quarto", 215., 275.),
    inches(16, "10 x 14", 10., 14.),
    inches(17, "11 x 17", 11., 17.),
    inches(18, "Note", 8.5, 11.),
    inches(19, "Envelope #9", 3.875, 8.875),
    inches(20, "Envelope #10", 4.125, 9.5),
    inches(21, "Envelope #11", 4.5, 10.375),
    inches(22, "Envelope #12", 4.75, 11.),
    inches(23, "Envelope #14", 5., 11.5),
    inches(24, "C", 17., 22.),
    inches(25, "D", 22., 34.),
    inches(26, "E", 34., 44.),
    mm(27, "Envelope DL", 110., 220.),
    mm(28, "Envelope C5", 162., 229.),
    mm(29, "Envelope C3", 324., 458.),
    mm(30, "Envelope C4", 229., 324.),
    mm(31, "Envelope C6", 114., 162.),
    mm(32, "Envelope C65", 114., 229.),
    mm(33, "Envelope B4", 250., 353.),
    mm(34, "Envelope B5", 176., 250.),
    mm(35, "Envelope B6", 176., 125.),
    mm(36, "Envelope Italy", 110., 230.),
    inches(37, "Envelope Monarch", 3.875, 7.5),
    inches(38, "Envelope 6 3/4", 3.625, 6.5),
    inches(39, "US Standard Fanfold", 14.875, 11.),
    inches(40, "German Standard Fanfold", 8.5, 12.),
    inches(41, "German Legal Fanfold", 8.5, 13.),
    mm(66, "A2", 420., 594.),
    mm(70, "A6", 105., 148.),
];

/// The paper a file's `paperSize` names, if zcel knows it.
pub fn paper_size(code: u32) -> Option<Paper> {
    PAPERS.iter().copied().find(|p| p.code == code)
}

// ---- Ranges as the print names write them ------------------------------

/// The ranges of a print area or titles definition, `Sheet!$A$1:$B$5,
/// Sheet!$D:$D` or the same without sheet names, if every part is a
/// range. `on_sheet` says whether a sheet name a part carries is the
/// sheet's own.
pub fn parse_ranges(text: &str, on_sheet: impl Fn(&str) -> bool) -> Option<Vec<CellRange>> {
    let text = text.trim().trim_start_matches('=');
    let mut out = Vec::new();
    for part in split_top_level(text) {
        let part = part.trim();
        let range = match sheet_prefix(part) {
            Some((sheet, rest)) => {
                if !on_sheet(&sheet) {
                    return None;
                }
                rest
            }
            None => part,
        };
        // Letters alone are a name, `Tax`, though there is such a column.
        if !range.contains(':') && !range.contains(|c: char| c.is_ascii_digit()) {
            return None;
        }
        out.push(parse_range(range)?);
    }
    (!out.is_empty()).then_some(out)
}

/// A range part with its sheet name split off: `'My sheet'!$A$1` gives
/// `My sheet` and `$A$1`.
pub fn sheet_prefix(part: &str) -> Option<(String, &str)> {
    if let Some(rest) = part.strip_prefix('\'') {
        let mut name = String::new();
        let mut chars = rest.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == '\'' {
                if chars.peek().is_some_and(|(_, n)| *n == '\'') {
                    chars.next();
                    name.push('\'');
                    continue;
                }
                return rest[i + 1..].strip_prefix('!').map(|r| (name, r));
            }
            name.push(c);
        }
        return None;
    }
    let (sheet, rest) = part.rsplit_once('!')?;
    Some((sheet.to_owned(), rest))
}

/// `text` split at commas outside quotes.
fn split_top_level(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (i, c) in text.char_indices() {
        match c {
            '\'' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// `A1`, `$A$1:$B$5`, `$1:$3` (whole rows) or `$A:$C` (whole columns).
pub fn parse_range(text: &str) -> Option<CellRange> {
    let text = text.trim().replace('$', "");
    let (a, b) = text.split_once(':').unwrap_or((&text, &text));
    if let (Ok(a), Ok(b)) = (a.parse::<CellRef>(), b.parse::<CellRef>()) {
        return Some(CellRange::new(a, b));
    }
    let row = |s: &str| s.parse::<u32>().ok().filter(|r| (1..=MAX_ROWS).contains(r));
    if let (Some(a), Some(b)) = (row(a), row(b)) {
        return Some(CellRange::rows_span(a - 1, b - 1));
    }
    let col = |s: &str| {
        (!s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic()))
            .then(|| format!("{s}1").parse::<CellRef>().ok().map(|at| at.col))
            .flatten()
    };
    Some(CellRange::columns(col(a)?, col(b)?))
}

/// A range written absolutely, as the print names have it: `$A$1:$B$5`,
/// `$1:$3`, `$A:$C`.
pub fn absolute_range(range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    if range.is_whole_rows() && !range.is_whole_columns() {
        format!("${}:${}", range.start.row + 1, range.end.row + 1)
    } else if range.is_whole_columns() && !range.is_whole_rows() {
        format!(
            "${}:${}",
            column_name(range.start.col),
            column_name(range.end.col)
        )
    } else if range.is_single() {
        cell(range.start)
    } else {
        format!("{}:{}", cell(range.start), cell(range.end))
    }
}

/// Whole rows `span` as a range.
pub fn rows_range((lo, hi): (u32, u32)) -> CellRange {
    CellRange::rows_span(lo, hi)
}

/// Whole columns `span` as a range.
pub fn cols_range((lo, hi): (u32, u32)) -> CellRange {
    CellRange::columns(lo, hi)
}

/// The rows a titles range names: whole rows give their span.
pub fn rows_of(range: CellRange) -> Option<(u32, u32)> {
    (range.is_whole_rows() && !range.is_whole_columns()).then_some((range.start.row, range.end.row))
}

/// The columns a titles range names.
pub fn cols_of(range: CellRange) -> Option<(u32, u32)> {
    (range.is_whole_columns() && !range.is_whole_rows()).then_some((range.start.col, range.end.col))
}

/// The last column index, for a column break's `max`.
pub const LAST_COL: u32 = MAX_COLS - 1;
/// The last row index, for a row break's `max`.
pub const LAST_ROW: u32 = MAX_ROWS - 1;
/// The most page breaks a sheet has across its rows, and across its
/// columns: Excel 365 opens a file with 1,024 and not one with 1,025.
pub const MAX_BREAKS: usize = 1024;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    fn r(s: &str) -> CellRange {
        parse_range(s).unwrap()
    }

    #[test]
    fn ranges_parse_with_and_without_sheets() {
        let own = |s: &str| s == "Print" || s == "My 'Q' sheet";
        assert_eq!(
            parse_ranges("Print!$A$1:$B$21", own),
            Some(vec![r("A1:B21")])
        );
        assert_eq!(
            parse_ranges("'My ''Q'' sheet'!$A$1:$B$2,'My ''Q'' sheet'!$D:$E", own),
            Some(vec![r("A1:B2"), CellRange::columns(3, 4)])
        );
        assert_eq!(
            parse_ranges("Print!$1:$1", own),
            Some(vec![CellRange::rows_span(0, 0)])
        );
        assert_eq!(parse_ranges("Other!$A$1", own), None);
        assert_eq!(parse_ranges("Print!#REF!", own), None);
        assert_eq!(parse_ranges("Tax", own), None);
        assert_eq!(parse_ranges("$A$1:$C$3", own), Some(vec![r("A1:C3")]));
    }

    #[test]
    fn ranges_write_absolutely() {
        assert_eq!(absolute_range(r("A1:B21")), "$A$1:$B$21");
        assert_eq!(absolute_range(CellRange::rows_span(0, 1)), "$1:$2");
        assert_eq!(absolute_range(CellRange::columns(0, 0)), "$A:$A");
        assert_eq!(absolute_range(r("C3")), "$C$3");
    }

    #[test]
    fn papers_and_orientation() {
        let mut setup = PageSetup::default();
        assert_eq!(setup.paper_points(), (612., 792.));
        setup.paper = 9;
        let (w, h) = setup.paper_points();
        assert!((w - 595.276).abs() < 0.01 && (h - 841.89).abs() < 0.01);
        setup.orientation = Orientation::Landscape;
        assert!(setup.paper_points().0 > setup.paper_points().1);
    }

    #[test]
    fn settings_follow_inserted_and_deleted_rows() {
        let setup = PageSetup {
            print_area: vec![r("A1:B20")],
            title_rows: Some((0, 0)),
            title_cols: Some((0, 0)),
            row_breaks: [10, 15].into(),
            col_breaks: [3].into(),
            ..PageSetup::default()
        };
        let inserted = setup.after(&LineEdit::insert(Axis::Rows, 5, 2));
        assert_eq!(inserted.print_area, vec![r("A1:B22")]);
        assert_eq!(inserted.title_rows, Some((0, 0)));
        assert_eq!(inserted.row_breaks, [12, 17].into());
        assert_eq!(inserted.col_breaks, [3].into());
        let deleted = setup.after(&LineEdit::delete(Axis::Rows, 0, 1));
        assert_eq!(deleted.title_rows, None);
        assert_eq!(deleted.row_breaks, [9, 14].into());
        assert_eq!(deleted.print_area, vec![r("A1:B19")]);
        let cols = setup.after(&LineEdit::delete(Axis::Cols, 3, 1));
        assert!(cols.col_breaks.is_empty());
        assert_eq!(cols.title_cols, Some((0, 0)));
    }

    #[test]
    fn headers_and_footers_by_page() {
        let hf = HeaderFooter {
            odd_header: "odd".into(),
            even_header: "even".into(),
            first_header: "first".into(),
            different_odd_even: true,
            different_first: true,
            ..HeaderFooter::default()
        };
        assert_eq!(hf.for_page(1).0, "first");
        assert_eq!(hf.for_page(2).0, "even");
        assert_eq!(hf.for_page(3).0, "odd");
    }
}
