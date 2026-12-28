//! Custom views: what the workbook and each of its sheets looks like in
//! one, written as the XML .xlsx has. The two parts of a view have one
//! GUID; the rows and columns a view hides and what it prints are in hidden
//! names of the workbook, which are read as the others.

use super::super::extended::guid;
use super::super::filters::Filter;
use super::super::model::{SheetXml, attr, flag};
use super::super::reader::Bytes;
use super::sorts::Sorting;
use super::{chart_page, pane, range_of, selection, sheet_end};
use crate::rich::escape_excel;

/// What is said of custom views that could not all be kept.
pub(super) const VIEWS: &str = "custom views";

/// The settings of a workbook in a view, by their bits, with what each
/// usually is.
pub(super) const BOOK: [(u8, &str, bool); 13] = [
    (0, "minimized", false),
    (1, "showHorizontalScroll", true),
    (2, "showVerticalScroll", true),
    (3, "showSheetTabs", true),
    (4, "maximized", false),
    (5, "showFormulaBar", true),
    (6, "showStatusbar", true),
    (11, "includePrintSettings", true),
    (12, "includeHiddenRowCol", true),
    (13, "autoUpdate", false),
    (14, "changesSavedWin", false),
    (15, "onlySync", false),
    (16, "personalView", false),
];
/// Two settings of three values, with the bit each begins at: the second
/// and the first of the values are the usual ones.
pub(super) const COMMENTS: (u8, [&str; 3]) =
    (7, ["commNone", "commIndicator", "commIndAndComment"]);
pub(super) const OBJECTS: (u8, [&str; 3]) = (9, ["all", "placeholders", "none"]);

/// The settings of a sheet in a view, in the same way. Those of printing
/// that have a record of their own are not among them.
pub(super) const SHEET: [(u8, &str, bool); 14] = [
    (0, "showPageBreaks", false),
    (1, "showFormulas", false),
    (2, "showGridLines", true),
    (3, "showRowCol", true),
    (4, "outlineSymbols", true),
    (5, "zeroValues", true),
    (10, "fitToPage", false),
    (11, "printArea", false),
    (13, "filter", false),
    (14, "showAutoFilter", false),
    (19, "hiddenRows", false),
    (21, "hiddenColumns", false),
    (25, "filterUnique", false),
    (29, "showRuler", true),
];

/// `<customWorkbookView>`.
pub(super) fn book_view(r: &mut Bytes) -> Option<String> {
    let [left, right, top, bottom] = [r.i32()?, r.i32()?, r.i32()?, r.i32()?];
    let (active, tabs) = (r.u32()?, r.u32()?);
    let id = guid(r)?;
    let interval = r.u16()?;
    let flags = r.u32()?;
    let name = r.wide()?;
    let mut out = String::from("<customWorkbookView");
    out += &attr("name", escape_excel(&name, &[]));
    out += &attr("guid", id);
    for (bit, name, usual) in BOOK {
        let set = flags >> bit & 1 != 0;
        if set != usual {
            out += &attr(name, u8::from(set));
        }
    }
    if flags >> 13 & 1 != 0 {
        out += &attr("mergeInterval", interval);
    }
    for (name, start, end) in [
        ("xWindow", left, None),
        ("yWindow", top, None),
        ("windowWidth", left, Some(right)),
        ("windowHeight", top, Some(bottom)),
    ] {
        let value = end.map_or(start, |end| end.saturating_sub(start).max(0));
        // The size is always said.
        if value != 0 || end.is_some() {
            out += &attr(name, value);
        }
    }
    if tabs != 600 {
        out += &attr("tabRatio", tabs);
    }
    out += &attr("activeSheetId", active);
    for ((bit, words), name, usual) in [(COMMENTS, "showComments", 1), (OBJECTS, "showObjects", 0)]
    {
        let at = (flags >> bit & 3) as usize;
        if at != usual {
            out += &attr(name, words.get(at)?);
        }
    }
    Some(out + "/>")
}

/// A sheet in a view while its records are read.
#[derive(Default)]
struct Shown {
    attributes: String,
    pane: String,
    selections: String,
    page: SheetXml,
    filter: Option<Filter>,
    filtered: String,
    sorting: Option<Sorting>,
}

/// How a sheet looks in the custom views.
#[derive(Default)]
pub(super) struct Views {
    out: String,
    open: Option<Shown>,
    /// A view could not be read, or the sorting of a filter in one.
    pub broken: bool,
    pub unsorted: bool,
}

impl Views {
    /// Takes the record in if it is one of a view.
    pub(super) fn record(&mut self, kind: u16, r: &mut Bytes) -> bool {
        let read = match (kind, &mut self.open) {
            (423 | 655, _) => {
                self.end();
                let attributes = if kind == 423 {
                    sheet_view(r)
                } else {
                    chart_view(r)
                };
                self.open = attributes.map(|attributes| Shown {
                    attributes,
                    ..Shown::default()
                });
                self.open.is_some()
            }
            (422 | 424 | 425 | 653 | 654 | 656, _) => {
                self.end();
                true
            }
            (_, None) => return false,
            (_, Some(shown)) => shown.record(kind, r, &mut self.unsorted).is_some(),
        };
        self.broken |= !read;
        true
    }

    fn end(&mut self) {
        let Some(shown) = self.open.take() else {
            return;
        };
        let page = &shown.page;
        self.out += "<customSheetView";
        for piece in [
            &shown.attributes,
            ">",
            &shown.pane,
            &shown.selections,
            &page.breaks(),
            &page.margins,
            &page.print_options,
            &page.page,
            &page.header_footer,
            &shown.filtered,
            "</customSheetView>",
        ] {
            self.out += piece;
        }
    }

    /// `<customSheetViews>`, or nothing without one.
    pub(super) fn xml(mut self) -> String {
        self.end();
        if self.out.is_empty() {
            return String::new();
        }
        format!("<customSheetViews>{}</customSheetViews>", self.out)
    }
}

impl Shown {
    fn record(&mut self, kind: u16, r: &mut Bytes, unsorted: &mut bool) -> Option<()> {
        match kind {
            151 => self.pane = pane(r)?,
            152 => self.selections += &selection(r)?,
            652 => self.page.page = chart_page(r)?,
            161 => {
                let range = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
                self.filter = Some(Filter::new(range_of(range)));
            }
            163..=175 => {
                if let Some(filter) = &mut self.filter {
                    filter.record(kind, *r);
                }
            }
            162 => self.filtered = self.filter.take().map(Filter::xml).unwrap_or_default(),
            530 => {
                self.sorting = Sorting::new(r);
                *unsorted |= self.sorting.is_none();
            }
            532 | super::ICON_KEY => {
                if let Some(sorting) = &mut self.sorting {
                    sorting.key(r, kind != 532);
                }
            }
            531 => {
                let done = self.sorting.take().filter(|s| !s.broken);
                *unsorted |= done.is_none();
                if let (Some(filter), Some(done)) = (&mut self.filter, done) {
                    filter.sorted(&done.xml());
                }
            }
            392..=396 | 476..=480 => sheet_end(&mut self.page, kind, r)?,
            _ => {}
        }
        Some(())
    }
}

/// The attributes of a worksheet's `<customSheetView>`.
fn sheet_view(r: &mut Bytes) -> Option<String> {
    let mut out = attr("guid", guid(r)?);
    r.u32()?;
    let (scale, color, flags) = (r.u32()?, r.u32()?, r.u32()?);
    let [top, _, left, _] = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
    if scale != 100 {
        out += &attr("scale", scale);
    }
    if color != 64 {
        out += &attr("colorId", color);
    }
    for (bit, name, usual) in SHEET {
        let set = flags >> bit & 1 != 0;
        if set != usual {
            out += &attr(name, u8::from(set));
        }
    }
    out += &state(flags >> 22);
    match flags >> 26 & 3 {
        0 => {}
        1 => out += &attr("view", "pageBreakPreview"),
        _ => out += &attr("view", "pageLayout"),
    }
    if (top, left) != (0, 0) {
        out += &attr("topLeftCell", range_of([top, top, left, left]));
    }
    Some(out)
}

/// The attributes of a chart sheet's `<customSheetView>`.
fn chart_view(r: &mut Bytes) -> Option<String> {
    let mut out = attr("guid", guid(r)?);
    r.u32()?;
    let (scale, flags) = (r.u32()?, r.u32()?);
    if scale != 100 {
        out += &attr("scale", scale);
    }
    out += &state(flags);
    out += &flag("zoomToFit", flags & 4 != 0);
    Some(out)
}

fn state(bits: u32) -> String {
    match bits & 3 {
        0 => String::new(),
        1 => attr("state", "hidden"),
        _ => attr("state", "veryHidden"),
    }
}
