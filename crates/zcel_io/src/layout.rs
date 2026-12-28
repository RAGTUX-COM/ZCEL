//! Column widths, row heights, cell number formats and styles, hidden
//! rows and columns, the AutoFilter and frozen panes from an xlsx
//! package.

use std::collections::{HashMap, HashSet};
use std::io::BufRead;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use zcel_core::{
    AutoFilter, CellRange, CellRef, CellStyle, ColWidth, Color, ColumnFilter, Condition, Criteria,
    DateGroup, DynamicKind, FilterBounds, FilterOp, Frozen, IconStyle, MAX_COLS, NoButton,
    RowHeight, SheetCustomView, SheetView, SheetVisibility, SortBy, SortCondition, SortState,
};

use crate::archive::Archive;
use crate::cells::{RowRecord, SheetRead};
use crate::package::{Doc, Tag};

/// What a worksheet says about presentation rather than content.
#[derive(Debug, Default, PartialEq)]
pub struct SheetLayout {
    /// Column widths in characters, as stored in the file.
    pub widths: Vec<(u32, ColWidth)>,
    /// Heights of the zero-based rows that have one, in points.
    pub row_heights: Vec<(u32, RowHeight)>,
    /// The height of the other rows, in points, when the sheet says.
    pub default_row_height: Option<f32>,
    /// Someone set that height (`customHeight`); otherwise it is what
    /// the default font makes it, which Excel works out again on opening.
    pub custom_default_height: bool,
    /// The width of the columns without one of their own
    /// (`defaultColWidth` and `baseColWidth`).
    pub default_col_width: zcel_core::DefaultColWidth,
    /// The width of a `<col>` nobody set the width of.
    pub plain_col_width: Option<f32>,
    /// Number format codes of cells that have one other than General.
    pub formats: Vec<(CellRef, String)>,
    /// Zero-based rows marked hidden.
    pub hidden_rows: Vec<u32>,
    /// The rows the file does not have are hidden (`zeroHeight`), and then
    /// those it has and does not hide.
    pub zero_height: bool,
    pub shown_rows: Vec<u32>,
    /// Zero-based columns marked hidden.
    pub hidden_cols: Vec<u32>,
    /// The groups of rows and of columns: each grouped line's level, the
    /// lines marked collapsed, and whether summary lines come before
    /// their groups (`<outlinePr summaryBelow="0">`, `summaryRight="0"`).
    /// The sheet's data tables.
    pub data_tables: Vec<zcel_core::DataTable>,
    /// Rows are hidden by a filter (`<sheetPr filterMode="1">`).
    pub filter_mode: bool,
    /// What Consolidate last did on the sheet, unless a source of it is
    /// in another file.
    pub consolidation: Option<zcel_core::Consolidation>,
    pub scenarios: Option<zcel_core::Scenarios>,
    pub row_levels: Vec<(u32, u8)>,
    pub collapsed_rows: Vec<u32>,
    pub summary_above: bool,
    pub col_levels: Vec<(u32, u8)>,
    pub collapsed_cols: Vec<u32>,
    pub summary_left: bool,
    /// The worksheet's AutoFilter, with the columns filtered by a list of
    /// values. Other kinds of criteria are left out; the rows they hid
    /// are still in `hidden_rows`.
    pub auto_filter: Option<AutoFilter>,
    /// Rows and columns frozen in the sheet's first view.
    pub frozen: Frozen,
    /// The first view's split into panes that scroll on their own.
    pub split: Option<zcel_core::PaneSplit>,
    /// The first view draws no gridlines.
    pub gridlines_hidden: bool,
    /// The first view shows formulas in place of values.
    pub show_formulas: bool,
    /// The first view hides zeros (`showZeros="0"`).
    pub zeros_hidden: bool,
    /// The first view shows no row and column headings.
    pub headings_hidden: bool,
    /// The first view runs from right to left (`rightToLeft="1"`).
    pub right_to_left: bool,
    /// The first view goes without rulers in Page Layout view
    /// (`showRuler="0"`), and without the white space round its pages
    /// (`showWhiteSpace="0"`).
    pub ruler_hidden: bool,
    pub white_space_hidden: bool,
    /// The first view's zoom in normal view, in percent, when it says.
    pub zoom: Option<u16>,
    /// The view the first view is in, and the zooms it keeps for Page
    /// Break Preview and Page Layout view.
    pub view_mode: zcel_core::SheetViewMode,
    pub zoom_preview: Option<u16>,
    pub zoom_layout: Option<u16>,
    /// The first view hides the outline bar (`showOutlineSymbols="0"`).
    pub outline_symbols_hidden: bool,
    /// Styles of cells that have one other than the default.
    pub styles: Vec<(CellRef, CellStyle)>,
    /// Styles whole columns and rows have (`<col style>`, `<row s>`), and
    /// their number formats. Where a cell's column or row has one, the
    /// cell's plain style and General are listed too, and so are a row's
    /// on a sheet whose columns have one.
    pub col_styles: Vec<(u32, CellStyle)>,
    pub row_styles: Vec<(u32, CellStyle)>,
    pub col_formats: Vec<(u32, String)>,
    pub row_formats: Vec<(u32, String)>,
    /// The columns, and the rows, that have a style, and those that have
    /// a number format.
    styled_cols: HashSet<u32>,
    styled_rows: HashSet<u32>,
    formatted_cols: HashSet<u32>,
    formatted_rows: HashSet<u32>,
    /// The tab's colour as the `<tabColor>` attributes name it, resolved
    /// into `tab_color` by [`read_layout`].
    pub(crate) tab_color_attrs: Option<HashMap<String, String>>,
    pub tab_color: Option<Color>,
    /// The relationship of the picture behind the cells (`<picture>`).
    pub background: Option<String>,
    /// Where the first view left the sheet: its selection and scroll.
    pub view: Option<SheetView>,
    /// Every area of the first view's selection, when it has several.
    pub view_areas: Vec<CellRange>,
    /// Filter columns holding nothing zcel reads, which are left out.
    pub skipped_filters: usize,
    /// Colour filters by column, with the `dxfId` naming the colour and
    /// whether it is the font's; resolved into the filter by [`read_layout`].
    pub(crate) color_filters: Vec<(u32, usize, bool)>,
    /// The same for the keys of remembered sorts by colour: whether it is
    /// the filter's sort, which key, the format and whether it is of fonts.
    pub(crate) color_sorts: Vec<(bool, usize, usize, bool)>,
    /// The last sort of a block of the sheet, apart from its filter's.
    pub sheet_sort: Option<SortState>,
    /// Whether the reader is inside `<autoFilter>`, whose sort is its own.
    in_filter: bool,
    /// Inside what programs that do not know a filter are to read instead
    /// of it (`<mc:Fallback>`), which is not what the filter is.
    in_fallback: bool,
}

/// Layout of every worksheet, by sheet name. Returns `None` if the package
/// cannot be read; layout is optional, so callers carry on without it.
/// `cells` holds what reading each sheet's cells found in its
/// `<sheetData>`, which the worksheet part no longer has.
pub(crate) fn read_layout(
    archive: &Archive,
    cells: &mut HashMap<String, SheetRead>,
) -> Option<HashMap<String, SheetLayout>> {
    let entries = archive.sheet_entries()?;
    let styles_xml = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let styles = style_formats(&styles_xml);
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let looks = crate::styles::cell_styles(&styles_xml, theme.as_deref());
    let palette = crate::styles::Palette::new(&styles_xml, theme.as_deref());
    let dxfs = crate::styles::dxf_filter_colors(&styles_xml, &palette);

    let mut layouts = HashMap::new();
    for (name, entry) in entries {
        let Some(xml) = archive.read_entry(&entry) else {
            continue;
        };
        let mut layout = sheet_layout(xml.as_bytes(), &styles, &looks);
        if let Some(read) = cells.remove(&name) {
            for row in &read.rows {
                layout.add_row(row, &styles, &looks);
            }
            for &(at, style) in &read.styles {
                layout.add_cell(at, style, &styles, &looks);
            }
            layout.data_tables = read.data_tables;
        }
        layout.tab_color = layout
            .tab_color_attrs
            .as_ref()
            .and_then(|a| palette.color(a));
        // Colour filters name their colour through a format.
        for (col, dxf, font) in std::mem::take(&mut layout.color_filters) {
            let color = dxfs.get(dxf).copied().flatten();
            if let Some(column) = layout
                .auto_filter
                .as_mut()
                .and_then(|a| a.columns.get_mut(&col))
            {
                column.criteria = Some(Criteria::Color { color, font });
            }
        }
        color_sorts(&mut layout, &dxfs);
        layouts.insert(name, layout);
    }
    Some(layouts)
}

impl SheetLayout {
    /// Takes in a `<row>`'s hidden flag, style, height and outline level.
    fn add_row(&mut self, row: &RowRecord, styles: &[Option<String>], looks: &[CellStyle]) {
        let index = row.row - 1;
        if row.hidden {
            self.hidden_rows.push(index);
        } else if self.zero_height {
            self.shown_rows.push(index);
        }
        if row.outline_level > 0 {
            self.row_levels.push((index, row.outline_level));
        }
        if row.collapsed {
            self.collapsed_rows.push(index);
        }
        if row.custom_format {
            // Without a style it has the plain one.
            let style = row.style.unwrap_or(0);
            let look = looks.get(style).copied().unwrap_or_default();
            if !self.styled_cols.is_empty() || !look.is_default() {
                self.row_styles.push((index, look));
                self.styled_rows.insert(index);
            }
            let lent = !self.formatted_cols.is_empty();
            let code = styles.get(style).cloned().flatten();
            if let Some(code) = code.or_else(|| lent.then(general)) {
                self.row_formats.push((index, code));
                self.formatted_rows.insert(index);
            }
        }
        if let Some(points) = row.height {
            let height = RowHeight {
                points,
                custom: row.custom_height,
            };
            self.row_heights.push((index, height));
        }
    }

    /// Takes in the number format and look of a cell with cell format
    /// `style`.
    fn add_cell(
        &mut self,
        at: CellRef,
        style: usize,
        styles: &[Option<String>],
        looks: &[CellStyle],
    ) {
        let lent = self.formatted_rows.contains(&at.row) || self.formatted_cols.contains(&at.col);
        let code = styles.get(style).cloned().flatten();
        if let Some(code) = code.or_else(|| lent.then(general)) {
            self.formats.push((at, code));
        }
        let look = looks.get(style).copied().unwrap_or_default();
        let lent = self.styled_rows.contains(&at.row) || self.styled_cols.contains(&at.col);
        if lent || !look.is_default() {
            self.styles.push((at, look));
        }
    }
}

fn general() -> String {
    "General".to_owned()
}

pub(crate) fn attributes(e: &BytesStart<'_>) -> HashMap<String, String> {
    e.attributes()
        .flatten()
        .filter_map(|a| {
            let value = a.normalized_value(XmlVersion::default()).ok()?;
            Some((a.key.as_ref().to_owned(), value.into_owned()))
        })
        .collect()
}

/// Attributes of every element named `tag` in `xml`.
pub(crate) fn elements(xml: &str, tag: &str) -> Vec<HashMap<String, String>> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == tag => {
                out.push(attributes(&e));
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// The number format code of each cell style (`s` attribute), or `None`
/// for General and formats we cannot show.
fn style_formats(xml: &str) -> Vec<Option<String>> {
    let custom: HashMap<u32, String> = elements(xml, "numFmt")
        .into_iter()
        .filter_map(|mut a| {
            let code = crate::styles::number_codes::shown(&a.remove("formatCode")?);
            Some((a.get("numFmtId")?.parse().ok()?, code))
        })
        .collect();

    // Only `<xf>` inside `<cellXfs>` are cell styles; `<cellStyleXfs>` also
    // holds `<xf>` elements.
    let mut reader = Reader::from_str(xml);
    let mut in_cell_xfs = false;
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "cellXfs" => in_cell_xfs = true,
            Ok(Event::End(e)) if e.local_name().as_ref() == "cellXfs" => return out,
            Ok(Event::Start(e) | Event::Empty(e))
                if in_cell_xfs && e.local_name().as_ref() == "xf" =>
            {
                let id: u32 = attributes(&e)
                    .get("numFmtId")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let code = custom
                    .get(&id)
                    .cloned()
                    .or_else(|| builtin_format(id).map(str::to_owned));
                out.push(code.filter(|c| !c.eq_ignore_ascii_case("General")));
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// Format codes for the built-in format ids files refer to without
/// spelling them out, as Excel for Mac 16.114 in US English shows them
/// (checked with the oracle on every id up to 81). The ids from 23 up
/// depend on the locale Excel runs in: 27-36 and 50-58 are East Asian
/// date formats there, and 59-81 Thai ones, but in English they show as
/// the plain dates, times and numbers below.
pub(crate) fn builtin_format(id: u32) -> Option<&'static str> {
    Some(match id {
        1 | 59 => "0",
        2 | 60 => "0.00",
        3 | 61 => "#,##0",
        4 | 62 => "#,##0.00",
        5 | 63 => "\"$\"#,##0_);(\"$\"#,##0)",
        6 | 64 => "\"$\"#,##0_);[Red](\"$\"#,##0)",
        7 | 65 => "\"$\"#,##0.00_);(\"$\"#,##0.00)",
        8 | 66 => "\"$\"#,##0.00_);[Red](\"$\"#,##0.00)",
        9 | 67 => "0%",
        10 | 68 => "0.00%",
        11 => "0.00E+00",
        12 | 69 => "# ?/?",
        13 | 70 => "# ??/??",
        14 => "m/d/yyyy",
        15 | 73 => "d-mmm-yy",
        16 | 74 => "d-mmm",
        17 | 75 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 | 76 => "h:mm",
        21 | 32..=35 | 77 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        27..=31 | 36 | 50..=58 | 71 | 72 => "m/d/yy",
        37 => "#,##0_);(#,##0)",
        38 => "#,##0_);[Red](#,##0)",
        39 => "#,##0.00_);(#,##0.00)",
        40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
        42 => "_(\"$\"* #,##0_);_(\"$\"* (#,##0);_(\"$\"* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
        44 => "_(\"$\"* #,##0.00_);_(\"$\"* (#,##0.00);_(\"$\"* \"-\"??_);_(@_)",
        45 | 79 => "mm:ss",
        46 | 80 => "[h]:mm:ss",
        47 | 81 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        78 => "m/d/yy h:mm",
        // 0 and 23-26 are General.
        _ => return None,
    })
}

/// The view a `<sheetView>` is in and its zoom, in percent, in the
/// normal view, in Page Break Preview and in Page Layout view, where it
/// says: `zoomScale` is that of the view it is in, and each view has an
/// attribute for the zoom it was last given. A view other than the
/// normal one without a `zoomScale` is at 100%.
fn view_zooms(attrs: &HashMap<String, String>) -> (zcel_core::SheetViewMode, [Option<u16>; 3]) {
    use zcel_core::SheetViewMode as Mode;
    let percent = |key: &str| {
        attrs
            .get(key)
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|z| (10..=400).contains(z))
    };
    let mode = attrs
        .get("view")
        .map_or(Mode::Normal, |v| Mode::from_file(v));
    let own = |of: Mode, key: &str| match (mode == of, of) {
        (false, _) => percent(key),
        (true, Mode::Normal) => percent("zoomScale").or_else(|| percent(key)),
        (true, _) => percent("zoomScale").or_else(|| percent(key)).or(Some(100)),
    };
    let zooms = [
        own(Mode::Normal, "zoomScaleNormal"),
        own(Mode::PageBreakPreview, "zoomScaleSheetLayoutView"),
        own(Mode::PageLayout, "zoomScalePageLayoutView"),
    ];
    (mode, zooms)
}

/// Frozen panes from `<sheetViews>`, widths and groups from `<cols>`,
/// formats, styles, hidden rows and groups in `<sheetData>`, and the
/// `<autoFilter>` after it.
fn sheet_layout(
    source: impl BufRead,
    styles: &[Option<String>],
    looks: &[CellStyle],
) -> SheetLayout {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut layout = SheetLayout::default();
    let mut after_data = false;
    // Inside the custom views, whose filters are not the sheet's.
    let mut in_custom_views = false;
    // The filter column being read, by sheet column, and whether it is a
    // list of values (`<filters>`).
    let mut column: Option<OpenColumn> = None;
    // The top-left cell of the first `<sheetView>`, until its `<pane>`.
    let mut view: Option<CellRef> = None;
    let mut views = 0;
    // The first view's selection: whether we are inside it, the pane its
    // selection belongs to, its scroll position (the view's, then the
    // pane's) and the active cell and selected range found.
    let mut in_first_view = false;
    let mut pane_active: Option<String> = None;
    let mut top_left: Option<CellRef> = None;
    let mut selected: Option<(CellRef, CellRange)> = None;
    let finish_view = |layout: &mut SheetLayout,
                       views: u32,
                       top_left: Option<CellRef>,
                       selected: Option<(CellRef, CellRange)>| {
        if views > 0 {
            let (active, selection) = selected.unwrap_or_else(|| {
                let a1 = CellRef::new(0, 0);
                (a1, CellRange::single(a1))
            });
            layout.view = Some(SheetView {
                active,
                selection,
                top_left: top_left.unwrap_or(CellRef::new(0, 0)),
            });
        }
    };
    loop {
        let event = reader.read_event_into(&mut buf);
        let started = matches!(event, Ok(Event::Start(_)));
        if after_data {
            let empty = matches!(event, Ok(Event::Empty(_)));
            if let Ok(Event::Start(e) | Event::Empty(e)) = &event
                && e.local_name().as_ref() == "customSheetViews"
            {
                in_custom_views = !empty;
            }
            if in_custom_views {
                match event {
                    Ok(Event::End(e)) if e.local_name().as_ref() == "customSheetViews" => {
                        in_custom_views = false;
                    }
                    Ok(Event::Eof) | Err(_) => {
                        finish_view(&mut layout, views, top_left, selected);
                        return layout;
                    }
                    _ => {}
                }
                buf.clear();
                continue;
            }
            match event {
                Ok(Event::Start(e) | Event::Empty(e)) => {
                    let attrs = attributes(&e);
                    if e.local_name().as_ref() == "picture" {
                        layout.background = relationship(&attrs);
                    }
                    read_filter(e.local_name().as_ref(), &attrs, &mut layout, &mut column);
                    read_tools(e.local_name().as_ref(), &attrs, &mut layout);
                    if empty {
                        end_filter(e.local_name().as_ref(), &mut layout, &mut column);
                    }
                }
                Ok(Event::End(e)) => end_filter(e.local_name().as_ref(), &mut layout, &mut column),
                Ok(Event::Eof) | Err(_) => {
                    finish_view(&mut layout, views, top_left, selected);
                    return layout;
                }
                _ => {}
            }
            buf.clear();
            continue;
        }
        match event {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "sheetView" => {
                    views += 1;
                    let attrs = attributes(&e);
                    let scrolled_to = attrs.get("topLeftCell").and_then(|r| r.parse().ok());
                    view = (views == 1).then(|| scrolled_to.unwrap_or(CellRef::new(0, 0)));
                    if views == 1 {
                        in_first_view = started;
                        top_left = scrolled_to;
                        let flag = |key: &str, default: bool| {
                            attrs.get(key).map_or(default, |v| v == "1" || v == "true")
                        };
                        layout.gridlines_hidden = !flag("showGridLines", true);
                        layout.show_formulas = flag("showFormulas", false);
                        layout.zeros_hidden = !flag("showZeros", true);
                        layout.headings_hidden = !flag("showRowColHeaders", true);
                        layout.right_to_left = flag("rightToLeft", false);
                        layout.ruler_hidden = !flag("showRuler", true);
                        layout.white_space_hidden = !flag("showWhiteSpace", true);
                        let (mode, [normal, preview, page]) = view_zooms(&attrs);
                        layout.view_mode = mode;
                        layout.zoom = normal;
                        layout.zoom_preview = preview;
                        layout.zoom_layout = page;
                        layout.outline_symbols_hidden = !flag("showOutlineSymbols", true);
                    }
                }
                "pane" => {
                    let attrs = attributes(&e);
                    if let Some(scrolled_to) = view.take() {
                        layout.frozen = frozen_pane(&attrs, scrolled_to);
                        layout.split = split_pane(&attrs, scrolled_to);
                    }
                    if in_first_view {
                        pane_active = attrs
                            .get("activePane")
                            .cloned()
                            .or_else(|| Some("topLeft".to_owned()));
                        if let Some(at) = attrs.get("topLeftCell").and_then(|r| r.parse().ok()) {
                            top_left = Some(at);
                        }
                    }
                }
                // The selection of the pane that is active, else the first
                // one. Excel leaves out the top left pane's when it is A1.
                "selection" if in_first_view => {
                    let attrs = attributes(&e);
                    let pane = attrs.get("pane").map_or("topLeft", String::as_str);
                    let active_pane = pane_active.as_deref().unwrap_or("topLeft");
                    let for_active_pane = pane == active_pane;
                    let instead = selected.is_none() && active_pane != "topLeft";
                    if instead || for_active_pane {
                        let active: Option<CellRef> =
                            attrs.get("activeCell").and_then(|c| c.parse().ok());
                        // Of several areas, the one `activeCellId` counts
                        // to holds the active cell.
                        let areas: Vec<CellRange> = attrs
                            .get("sqref")
                            .map(|s| s.split_whitespace().filter_map(parse_range).collect())
                            .unwrap_or_default();
                        let id: usize = attrs
                            .get("activeCellId")
                            .and_then(|i| i.parse().ok())
                            .unwrap_or(0);
                        let range = areas.get(id).or(areas.first()).copied();
                        // One that says nothing is A1, as the active
                        // pane's own; not some other pane's cell.
                        let unsaid = pane_active
                            .as_ref()
                            .filter(|_| for_active_pane)
                            .map(|_| CellRef::new(0, 0));
                        if let Some(active) = active.or(range.map(|r| r.start)).or(unsaid) {
                            selected = Some((active, range.unwrap_or(CellRange::single(active))));
                            layout.view_areas = if areas.len() > 1 { areas } else { Vec::new() };
                        }
                    }
                }
                "tabColor" => layout.tab_color_attrs = Some(attributes(&e)),
                "sheetPr" => {
                    layout.filter_mode = attributes(&e)
                        .get("filterMode")
                        .is_some_and(|v| v == "1" || v == "true");
                }
                tag @ ("dataConsolidate" | "scenarios" | "scenario" | "inputCells" | "dataRef") => {
                    read_tools(tag, &attributes(&e), &mut layout);
                }
                "outlinePr" => {
                    let attrs = attributes(&e);
                    let off = |key: &str| {
                        matches!(attrs.get(key).map(String::as_str), Some("0" | "false"))
                    };
                    layout.summary_above = off("summaryBelow");
                    layout.summary_left = off("summaryRight");
                }
                "sheetFormatPr" => {
                    let attrs = attributes(&e);
                    layout.default_row_height = attrs
                        .get("defaultRowHeight")
                        .and_then(|h| h.parse::<f32>().ok())
                        .filter(|h| *h > 0.)
                        .map(|h| h.min(crate::line_sizes::MAX_ROW_POINTS));
                    layout.custom_default_height = col_flag(&attrs, "customHeight");
                    layout.zero_height = col_flag(&attrs, "zeroHeight");
                    layout.default_col_width = zcel_core::DefaultColWidth {
                        base: attrs
                            .get("baseColWidth")
                            .and_then(|w| w.parse::<u32>().ok())
                            .filter(|w| (1..=255).contains(w)),
                        width: attrs
                            .get("defaultColWidth")
                            .and_then(|w| w.parse::<f32>().ok())
                            .filter(|w| (0. ..=255.).contains(w)),
                    };
                }
                "col" => {
                    let attrs = attributes(&e);
                    // `sheetFormatPr` comes before the columns. One with an
                    // element for another reason has the usual width.
                    // A file may give every column a width any number of
                    // times; Excel takes none that says one twice.
                    if let Some((cols, width)) = col_widths(&attrs) {
                        let default = layout.default_col_width;
                        let sized = width.custom || width.fitted;
                        if !sized
                            && layout.plain_col_width.is_none()
                            && crate::outline::is_usual_width(default, width.chars)
                        {
                            layout.plain_col_width = Some(width.chars);
                        }
                        let usual = crate::outline::usual_width(default, None);
                        if (sized || width.chars != usual)
                            // All as wide as the default: Excel says it once.
                            && !(cols.len() == MAX_COLS as usize
                                && default.width == Some(width.chars))
                            && layout.widths.len() < MAX_COLS as usize
                        {
                            layout.widths.extend(cols.map(|col| (col, width)));
                        }
                    }
                    layout.hidden_cols.extend(hidden_cols(&attrs));
                    let level = attrs
                        .get("outlineLevel")
                        .and_then(|l| l.parse::<u8>().ok())
                        .unwrap_or(0);
                    if let Some(span) = col_span(&attrs) {
                        if level > 0 {
                            layout.col_levels.extend(span.clone().map(|c| (c, level)));
                        }
                        if col_flag(&attrs, "collapsed") {
                            layout.collapsed_cols.extend(span);
                        }
                    }
                    let style = attrs.get("style").and_then(|s| s.parse::<usize>().ok());
                    let look = style.and_then(|i| looks.get(i));
                    let look = look.filter(|l| !l.is_default());
                    let code = style.and_then(|i| styles.get(i)?.as_ref());
                    if look.is_some() || code.is_some() {
                        let bound = |key: &str| attrs.get(key).and_then(|v| v.parse::<u32>().ok());
                        if let (Some(min), Some(max)) = (bound("min"), bound("max"))
                            && min >= 1
                            && max >= min
                        {
                            // A file may say any number of times that all
                            // have one; the first counts.
                            let all = MAX_COLS as usize;
                            let cols = min - 1..max.min(MAX_COLS);
                            for (col, look) in cols.clone().zip(look.into_iter().cycle()) {
                                if layout.styled_cols.len() == all {
                                    break;
                                }
                                if layout.styled_cols.insert(col) {
                                    layout.col_styles.push((col, *look));
                                }
                            }
                            for (col, code) in cols.zip(code.into_iter().cycle()) {
                                if layout.formatted_cols.len() == all {
                                    break;
                                }
                                if layout.formatted_cols.insert(col) {
                                    layout.col_formats.push((col, code.clone()));
                                }
                            }
                        }
                    }
                }
                // A sheet without cells: `<sheetData/>` has no end.
                "sheetData" if !started => after_data = true,
                // Loading reads these with the cells and leaves them out of
                // the part; a whole worksheet part still has them.
                "row" => {
                    if let Some(row) = RowRecord::of(&e) {
                        layout.add_row(&row, styles, looks);
                    }
                }
                "c" => {
                    let attrs = attributes(&e);
                    let style = attrs.get("s").and_then(|s| s.parse::<usize>().ok());
                    let at = attrs.get("r").and_then(|r| r.parse::<CellRef>().ok());
                    if let (Some(style), Some(at)) = (style, at) {
                        layout.add_cell(at, style, styles, looks);
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == "sheetData" => after_data = true,
            Ok(Event::End(e)) if e.local_name().as_ref() == "sheetView" => in_first_view = false,
            Ok(Event::Eof) | Err(_) => {
                finish_view(&mut layout, views, top_left, selected);
                return layout;
            }
            _ => {}
        }
        buf.clear();
    }
}

/// The `r:id` among `attrs`.
fn relationship(attrs: &HashMap<String, String>) -> Option<String> {
    let id = attrs.iter().find(|(key, _)| key.ends_with(":id"));
    id.map(|(_, id)| id.clone())
}

/// A `<filterColumn>` being read.
#[derive(Debug, Default)]
struct OpenColumn {
    col: u32,
    filter: ColumnFilter,
    /// Something zcel reads was found in it.
    known: bool,
    /// The comparisons of a custom filter, and whether both must hold.
    conditions: Vec<Condition>,
    and: bool,
    /// It looks at a field of data types, which zcel does not filter by.
    of_field: bool,
    /// There is something in it, whether zcel reads it or not.
    filled: bool,
}

/// Gives the remembered sorts by colour the colours of their formats.
fn color_sorts(layout: &mut SheetLayout, dxfs: &[Option<Color>]) {
    for (of_filter, key, dxf, font) in std::mem::take(&mut layout.color_sorts) {
        let sort = if of_filter {
            layout
                .auto_filter
                .as_mut()
                .and_then(|f| f.sort_state.as_mut())
        } else {
            layout.sheet_sort.as_mut()
        };
        if let Some(key) = sort.and_then(|s| s.keys.get_mut(key)) {
            let color = dxfs.get(dxf).copied().flatten();
            key.by = SortBy::Color { color, font };
        }
    }
}

/// A `<dateGroupItem>`: its parts down to the level it names.
fn date_group(attrs: &HashMap<String, String>) -> Option<DateGroup> {
    let level = attrs.get("dateTimeGrouping")?;
    let level = DateGroup::LEVELS.iter().position(|l| l == level)?;
    let within = DateGroup::LEVELS[1..=level]
        .iter()
        .map(|part| attrs.get(*part)?.parse().ok())
        .collect::<Option<Vec<u32>>>()?;
    Some(DateGroup::new(attrs.get("year")?.parse().ok()?, within))
}

/// Takes in an element of `<dataConsolidate>` or `<scenarios>`.
fn read_tools(tag: &str, attrs: &HashMap<String, String>, layout: &mut SheetLayout) {
    match tag {
        "dataConsolidate" => {
            layout.consolidation = Some(crate::consolidate::settings(attrs));
        }
        "scenarios" => {
            layout.scenarios = Some(crate::scenarios::list(attrs));
        }
        "scenario" => {
            if let Some(s) = &mut layout.scenarios {
                s.list.push(crate::scenarios::scenario(attrs));
            }
        }
        "inputCells" => {
            let scenario = layout.scenarios.as_mut().and_then(|s| s.list.last_mut());
            if let Some(scenario) = scenario {
                scenario.cells.extend(crate::scenarios::cell(attrs));
            }
        }
        "dataRef" => {
            layout.consolidation = layout.consolidation.take().and_then(|mut c| {
                c.sources.push(crate::consolidate::source(attrs)?);
                Some(c)
            });
        }
        _ => {}
    }
}

/// Takes in an element of `<autoFilter>` or `<sortState>`.
fn read_filter(
    tag: &str,
    attrs: &HashMap<String, String>,
    layout: &mut SheetLayout,
    column: &mut Option<OpenColumn>,
) {
    let on = |key: &str| matches!(attrs.get(key).map(String::as_str), Some("1" | "true"));
    // The numbers Excel writes beside a top or dynamic filter.
    let number = |key: &str| attrs.get(key).and_then(|v| v.parse::<f64>().ok());
    let bounds = |val: &str, max: Option<&str>| {
        Some(FilterBounds {
            val: number(val)?,
            max: max.and_then(number),
        })
    };
    if tag == "Fallback" {
        layout.in_fallback = true;
    }
    if layout.in_fallback {
        return;
    }
    let around = [
        "filterColumn",
        "extLst",
        "ext",
        "AlternateContent",
        "Choice",
    ];
    if let Some(c) = column
        && !around.contains(&tag)
    {
        c.filled = true;
    }
    if attrs.contains_key("key")
        && let Some(c) = column
    {
        c.of_field = true;
    }
    match tag {
        "autoFilter" => {
            layout.in_filter = true;
            layout.auto_filter = attrs
                .get("ref")
                .and_then(|r| parse_range(r))
                .map(AutoFilter::new);
        }
        // Excel puts what older versions do not know, groups of dates among
        // it, in an extension of the column: one in the other.
        "filterColumn" if column.is_some() && !attrs.contains_key("colId") => {}
        "filterColumn" => {
            let id = attrs.get("colId").and_then(|c| c.parse::<u32>().ok());
            let first = layout.auto_filter.as_ref().map(|f| f.range.start.col);
            let col = id.zip(first).and_then(|(id, first)| first.checked_add(id));
            if let (Some(col), Some(auto)) = (col, &mut layout.auto_filter)
                && auto.range.contains_col(col)
            {
                if on("hiddenButton") {
                    auto.buttonless.insert(col, NoButton::Hidden);
                } else if matches!(
                    attrs.get("showButton").map(String::as_str),
                    Some("0" | "false")
                ) {
                    auto.buttonless.insert(col, NoButton::Merged);
                }
            }
            *column = col.map(|col| OpenColumn {
                col,
                // One without anything in it only says its button is hidden.
                ..OpenColumn::default()
            });
        }
        "filters" => {
            if let Some(c) = column {
                c.known = true;
                c.filter.blanks = on("blank");
            }
        }
        "filter" => {
            if let Some(c) = column {
                c.filter.values.extend(attrs.get("val").cloned());
                // Beside groups of dates Excel lists empty cells so.
                c.filter.blanks |= on("blank");
            }
        }
        "dateGroupItem" => {
            if let Some(c) = column {
                match date_group(attrs) {
                    Some(group) => c.filter.dates.push(group),
                    None => c.of_field = true,
                }
            }
        }
        "customFilters" => {
            if let Some(c) = column {
                c.known = true;
                c.and = on("and");
            }
        }
        "customFilter" => {
            if let Some(c) = column {
                let op = attrs
                    .get("operator")
                    .map_or(Some(FilterOp::Equal), |o| FilterOp::from_name(o));
                if let Some(op) = op {
                    c.conditions.push(Condition {
                        op,
                        value: attrs.get("val").cloned().unwrap_or_default(),
                    });
                }
            }
        }
        "top10" => {
            if let Some(c) = column {
                c.known = true;
                let count = attrs
                    .get("val")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map_or(10, |v| v.round().max(1.) as u32);
                c.filter.criteria = Some(Criteria::Top {
                    top: attrs.get("top").is_none_or(|t| t != "0" && t != "false"),
                    percent: on("percent"),
                    count,
                });
                c.filter.bounds = bounds("filterVal", None);
            }
        }
        "dynamicFilter" => {
            if let Some(c) = column
                && let Some(kind) = attrs.get("type").and_then(|t| DynamicKind::from_name(t))
            {
                c.known = true;
                c.filter.criteria = Some(Criteria::Dynamic(kind));
                c.filter.bounds = bounds("val", Some("maxVal"));
            }
        }
        "colorFilter" => {
            if let Some(c) = column {
                c.known = true;
                let font = attrs
                    .get("cellColor")
                    .is_some_and(|v| v == "0" || v == "false");
                // The colour is resolved from the format by `read_layout`.
                c.filter.criteria = Some(Criteria::Color { color: None, font });
                if let Some(dxf) = attrs.get("dxfId").and_then(|d| d.parse().ok()) {
                    layout.color_filters.push((c.col, dxf, font));
                }
            }
        }
        "iconFilter" => {
            if let Some(c) = column
                && let Some(style) = attrs.get("iconSet").and_then(|s| IconStyle::from_name(s))
            {
                c.known = true;
                c.filter.criteria = Some(Criteria::Icon {
                    style,
                    index: attrs.get("iconId").and_then(|i| i.parse().ok()),
                });
            }
        }
        "sortState" => {
            let Some(range) = attrs.get("ref").and_then(|r| parse_range(r)) else {
                return;
            };
            let sort = SortState {
                case_sensitive: on("caseSensitive"),
                left_to_right: on("columnSort"),
                method: attrs.get("sortMethod").filter(|m| *m != "none").cloned(),
                ..SortState::new(range)
            };
            match &mut layout.auto_filter {
                Some(auto) if layout.in_filter => auto.sort_state = Some(sort),
                _ => layout.sheet_sort = Some(sort),
            }
        }
        "sortCondition" => {
            let sort = match &mut layout.auto_filter {
                Some(auto) if layout.in_filter => auto.sort_state.as_mut(),
                _ => layout.sheet_sort.as_mut(),
            };
            let range = attrs.get("ref").and_then(|r| parse_range(r));
            let (Some(sort), Some(range)) = (sort, range) else {
                return;
            };
            let by = attrs.get("sortBy").map_or("value", String::as_str);
            let font = by == "fontColor";
            let by = match by {
                "cellColor" | "fontColor" => SortBy::Color { color: None, font },
                // By no icon it names no set either.
                "icon" => match attrs.get("iconSet").map(|s| IconStyle::from_name(s)) {
                    Some(Some(style)) => SortBy::Icon {
                        style,
                        index: attrs.get("iconId").and_then(|i| i.parse().ok()),
                    },
                    None => SortBy::Icon {
                        style: IconStyle::Arrows3,
                        index: None,
                    },
                    Some(None) => {
                        layout.skipped_filters += 1;
                        return;
                    }
                },
                "value" => SortBy::Value,
                _ => {
                    layout.skipped_filters += 1;
                    return;
                }
            };
            if let SortBy::Color { .. } = by
                && let Some(dxf) = attrs.get("dxfId").and_then(|d| d.parse().ok())
            {
                layout
                    .color_sorts
                    .push((layout.in_filter, sort.keys.len(), dxf, font));
            }
            sort.keys.push(SortCondition {
                range,
                descending: on("descending"),
                by,
                custom_list: attrs.get("customList").cloned(),
            });
        }
        // A sort by a field of data types.
        "richSortCondition" => layout.skipped_filters += 1,
        _ => {}
    }
}

/// Finishes an element of `<autoFilter>`: a column zcel could read joins
/// the filter; one it could not is counted.
fn end_filter(tag: &str, layout: &mut SheetLayout, column: &mut Option<OpenColumn>) {
    // A table's sort stands beside its filter and is the filter's all the
    // same: `table_filter` says so.
    if tag == "autoFilter" {
        layout.in_filter = false;
    }
    if tag == "Fallback" {
        layout.in_fallback = false;
    }
    if tag != "filterColumn" || layout.in_fallback {
        return;
    }
    let Some(mut c) = column.take() else {
        return;
    };
    if let Some(first) = c.conditions.first().cloned() {
        c.filter.criteria = Some(Criteria::Custom {
            first,
            second: c.conditions.get(1).cloned(),
            and: c.and,
        });
    }
    if !c.known || c.of_field {
        let shows_all = layout
            .auto_filter
            .as_ref()
            .is_some_and(|f| f.buttonless.contains_key(&c.col));
        if c.of_field || c.filled || !shows_all {
            layout.skipped_filters += 1;
        }
        return;
    }
    if let Some(auto) = &mut layout.auto_filter
        && auto.range.contains_col(c.col)
    {
        auto.columns.insert(c.col, c.filter);
    }
}

/// The colours the package's differential formats have, for the colour
/// filters that name them.
pub(crate) fn filter_colors(archive: &Archive) -> Vec<Option<Color>> {
    let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let palette = crate::styles::Palette::new(&styles, theme.as_deref());
    crate::styles::dxf_filter_colors(&styles, &palette)
}

/// What a `<customSheetView>` says of the sheet's look: it is a
/// `<sheetView>` with other names for some attributes.
pub(crate) fn custom_view(doc: &Doc) -> SheetCustomView {
    let mut tag = Tag {
        name: "sheetView".to_owned(),
        attrs: Vec::new(),
    };
    for (key, value) in &doc.root.attrs {
        let key = match key.as_str() {
            "scale" => "zoomScale",
            "zeroValues" => "showZeros",
            "showRowCol" => "showRowColHeaders",
            "showGridLines" | "showFormulas" | "topLeftCell" => key,
            _ => continue,
        };
        tag.attrs.push((key.to_owned(), value.clone()));
    }
    let inner: String = doc
        .children
        .iter()
        .filter(|c| matches!(crate::package::local(&c.name), "pane" | "selection"))
        .map(|c| c.xml.as_str())
        .collect();
    let from: CellRef = tag
        .get("topLeftCell")
        .and_then(|r| r.parse().ok())
        .unwrap_or(CellRef::new(0, 0));
    let read = sheet_layout(tag.to_xml(&inner).as_bytes(), &[], &[]);
    SheetCustomView {
        view: read.view.unwrap_or_default(),
        areas: read.view_areas,
        frozen: read.frozen,
        frozen_from: CellRef::new(
            if read.frozen.rows > 0 { from.row } else { 0 },
            if read.frozen.cols > 0 { from.col } else { 0 },
        ),
        // The bars are counted in lines here.
        split: read.split.map(|s| zcel_core::LineSplit {
            cols: s.x,
            rows: s.y,
            top_left: s.top_left,
            active: s.active,
        }),
        zoom: read.zoom.unwrap_or(100),
        gridlines: !read.gridlines_hidden,
        headings: !read.headings_hidden,
        zeros: !read.zeros_hidden,
        formulas: read.show_formulas,
        visibility: match doc.root.get("state").as_deref() {
            Some("hidden") => SheetVisibility::Hidden,
            Some("veryHidden") => SheetVisibility::VeryHidden,
            _ => SheetVisibility::Visible,
        },
        print: None,
        hidden: None,
        other: Vec::new(),
    }
}

/// The AutoFilter of a table part, with its sort, and the colours of its
/// colour filters taken from `dxfs`. `None` when the table shows no
/// filter buttons.
pub(crate) fn table_filter(xml: &str, dxfs: &[Option<Color>]) -> Option<AutoFilter> {
    let mut layout = SheetLayout::default();
    let mut column = None;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                read_filter(
                    e.local_name().as_ref(),
                    &attributes(&e),
                    &mut layout,
                    &mut column,
                );
            }
            Ok(Event::Empty(e)) => {
                let tag = e.local_name();
                read_filter(tag.as_ref(), &attributes(&e), &mut layout, &mut column);
                end_filter(tag.as_ref(), &mut layout, &mut column);
            }
            Ok(Event::End(e)) => end_filter(e.local_name().as_ref(), &mut layout, &mut column),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if let Some(sort) = layout.sheet_sort.take()
        && let Some(filter) = &mut layout.auto_filter
    {
        filter.sort_state = Some(sort);
        for (of_filter, ..) in &mut layout.color_sorts {
            *of_filter = true;
        }
    }
    color_sorts(&mut layout, dxfs);
    let mut filter = layout.auto_filter?;
    for (col, dxf, font) in layout.color_filters {
        let color = dxfs.get(dxf).copied().flatten();
        if let Some(column) = filter.columns.get_mut(&col) {
            column.criteria = Some(Criteria::Color { color, font });
        }
    }
    Some(filter)
}

/// `A1:D9` or `A1`.
pub(crate) fn parse_range(text: &str) -> Option<CellRange> {
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let strip = |s: &str| s.replace('$', "");
    Some(CellRange::new(
        strip(a).parse().ok()?,
        strip(b).parse().ok()?,
    ))
}

/// What a `<pane>` freezes, in a sheet view scrolled to `top_left`. Splits
/// that are not frozen can be dragged in other spreadsheets and are not
/// kept. Rows scrolled out of a view above a frozen split stay frozen (and
/// visible) here, so the split stays between the same rows.
fn frozen_pane(pane: &HashMap<String, String>, top_left: CellRef) -> Frozen {
    if !matches!(
        pane.get("state").map(String::as_str),
        Some("frozen" | "frozenSplit")
    ) {
        return Frozen::NONE;
    }
    let split = |key: &str| {
        pane.get(key)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|n| *n >= 1.)
            .map_or(0, |n| n.round() as u32)
    };
    let (rows, cols) = (split("ySplit"), split("xSplit"));
    Frozen::new(
        if rows > 0 { top_left.row + rows } else { 0 },
        if cols > 0 { top_left.col + cols } else { 0 },
    )
}

/// The split a `<pane>` that is not frozen makes, in a sheet view whose
/// top-left pane is scrolled to `top_left`.
fn split_pane(pane: &HashMap<String, String>, top_left: CellRef) -> Option<zcel_core::PaneSplit> {
    if pane.get("state").is_some_and(|s| s != "split") {
        return None;
    }
    let twips = |key: &str| {
        pane.get(key)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.)
            .map_or(0, |n| n.round().min(f64::from(u32::MAX)) as u32)
    };
    let (x, y) = (twips("xSplit"), twips("ySplit"));
    (x > 0 || y > 0).then(|| zcel_core::PaneSplit {
        x,
        y,
        top_left,
        active: pane
            .get("activePane")
            .and_then(|p| zcel_core::PaneId::from_file(p))
            .unwrap_or(zcel_core::PaneId::TopLeft),
    })
}

/// Whether a `<col>` element's attribute is on.
fn col_flag(col: &HashMap<String, String>, key: &str) -> bool {
    matches!(col.get(key).map(String::as_str), Some("1" | "true"))
}

/// The zero-based columns a `<col>` element covers, `min` to `max`
/// inclusive as the file counts them from 1.
fn col_span(col: &HashMap<String, String>) -> Option<std::ops::Range<u32>> {
    let number = |key: &str| col.get(key).and_then(|v| v.parse::<f64>().ok());
    let (min, max) = (number("min")? as u32, number("max")? as u32);
    (min != 0 && max >= min).then(|| min - 1..max.min(MAX_COLS))
}

/// The zero-based columns and width (in characters) a `<col>` element
/// says, as Excel reads it: whether someone set the width (`customWidth`)
/// or not. A column with a width of nothing is hidden and has none of its
/// own, and shown again takes the default.
fn col_widths(col: &HashMap<String, String>) -> Option<(std::ops::Range<u32>, ColWidth)> {
    let width = col.get("width").and_then(|v| v.parse::<f32>().ok())?;
    let width = ColWidth {
        chars: width.clamp(0., crate::line_sizes::MAX_COL_CHARS),
        fitted: col_flag(col, "bestFit"),
        custom: col_flag(col, "customWidth"),
    };
    (width.chars > 0. && width.chars.is_finite()).then_some((col_span(col)?, width))
}

/// The zero-based columns a `<col>` element hides. Hiding every column
/// from one to the last is common, so the span is not capped.
fn hidden_cols(col: &HashMap<String, String>) -> Vec<u32> {
    let width = col.get("width").and_then(|v| v.parse::<f64>().ok());
    if !col_flag(col, "hidden") && width.is_none_or(|w| w > 0.) {
        return Vec::new();
    }
    col_span(col).into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: &str = r#"<styleSheet>
        <numFmts><numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00"/></numFmts>
        <cellStyleXfs><xf numFmtId="10"/></cellStyleXfs>
        <cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="14"/><xf numFmtId="12"/><xf numFmtId="49"/></cellXfs>
        </styleSheet>"#;

    #[test]
    fn maps_cell_styles_to_format_codes() {
        assert_eq!(
            style_formats(STYLES),
            [
                None,
                Some("\"$\"#,##0.00".into()),
                Some("m/d/yyyy".into()),
                Some("# ?/?".into()),
                Some("@".into())
            ]
        );
    }

    #[test]
    fn builtin_ids_show_as_excel_shows_them() {
        // What Excel 16.114 (US English) displayed for 1234.567, 0 and
        // the serial 45000.6 in cells with these ids.
        let shows =
            |id: u32, n: f64| zcel_core::NumberFormat::new(builtin_format(id).unwrap()).format(n);
        assert_eq!(shows(5, 1234.567), "$1,235 ");
        assert_eq!(shows(5, -1234.567), "($1,235)");
        assert_eq!(shows(8, 0.), "$0.00 ");
        assert_eq!(shows(27, 45000.6), "3/15/23");
        assert_eq!(shows(27, 0.), "1/0/00");
        assert_eq!(shows(33, 1234.567), "13:36:29");
        assert_eq!(shows(41, 0.).trim(), "-");
        assert_eq!(shows(42, 1234.567).trim(), "$1,235");
        assert_eq!(shows(44, 0.).trim(), "$-");
        assert_eq!(shows(47, 1234.567), "36:28.8");
        assert_eq!(shows(49, 1234.567), "1234.567");
        assert_eq!(shows(62, 45000.6), "45,000.60");
        assert_eq!(shows(78, 1234.567), "5/18/03 13:36");
        assert_eq!(builtin_format(23), None, "general");
        assert_eq!(shows(12, 0.5), " 1/2");
        assert_eq!(shows(13, 1.25), "1  1/4 ");
    }

    #[test]
    fn a_sort_by_a_field_of_a_data_type_is_counted() {
        let sheet = |sort: &str| {
            let xml = format!(
                r#"<worksheet><sheetData></sheetData><autoFilter ref="A1:B9"><sortState ref="A2:B9">{sort}</sortState></autoFilter></worksheet>"#
            );
            sheet_layout(xml.as_bytes(), &[], &[]).skipped_filters
        };
        assert_eq!(sheet(r#"<sortCondition ref="A2:A9"/>"#), 0);
        let rich = r#"<xlrd2:richSortCondition ref="A2:A9" richSortKey="Price"/>"#;
        assert_eq!(sheet(rich), 1);
    }

    #[test]
    fn reads_custom_widths_and_cell_formats() {
        let xml = r#"<worksheet><cols>
            <col min="1" max="1" width="20.7109375" customWidth="1"/>
            <col min="3" max="4" width="9.140625" customWidth="1"/>
            <col min="5" max="5" width="30" style="2"/>
            <col min="7" max="7" width="0" hidden="1" customWidth="1"/>
            <col min="8" max="8" width="13.5" hidden="1" customWidth="1"/>
            <col min="20" max="16384" width="0" hidden="1" customWidth="1"/>
            <col min="16382" max="16384" width="12" bestFit="1" customWidth="1"/>
            </cols><sheetData>
            <row r="1"><c r="A1" s="1"><v>5</v></c><c r="B1"><v>1</v></c><c r="C1" s="3"/></row>
            <row r="2"><c r="B2" s="2"/></row>
            </sheetData>
            <cols><col min="9" max="9" width="50" customWidth="1"/></cols></worksheet>"#;
        let styles = style_formats(STYLES);
        let layout = sheet_layout(xml.as_bytes(), &styles, &[]);
        let custom = ColWidth::custom;
        let said = ColWidth {
            custom: false,
            ..custom(30.)
        };
        assert_eq!(
            layout.widths,
            [
                (0, custom(20.710_938)),
                (2, custom(9.140_625)),
                (3, custom(9.140_625)),
                (4, said),
                (7, custom(13.5)),
                (16_381, ColWidth::fitted(12.)),
                (16_382, ColWidth::fitted(12.)),
                (16_383, ColWidth::fitted(12.)),
            ],
            "a hidden column keeps a width it has; a zero width is none"
        );
        let mut hidden = layout.hidden_cols.clone();
        assert_eq!(hidden.drain(..2).collect::<Vec<_>>(), [6, 7]);
        assert_eq!(hidden.len(), (MAX_COLS - 19) as usize, "T to the end");
        assert_eq!((hidden[0], hidden[hidden.len() - 1]), (19, MAX_COLS - 1));
        let a1: CellRef = "A1".parse().unwrap();
        let b2: CellRef = "B2".parse().unwrap();
        assert_eq!(
            layout.formats,
            [
                (a1, "\"$\"#,##0.00".to_owned()),
                ("C1".parse().unwrap(), "# ?/?".to_owned()),
                (b2, "m/d/yyyy".to_owned())
            ]
        );
        assert_eq!(layout.frozen, Frozen::NONE);
    }

    #[test]
    fn reads_split_panes_from_the_first_view() {
        let layout = |views: &str| {
            let xml =
                format!("<worksheet><sheetViews>{views}</sheetViews><sheetData/></worksheet>");
            sheet_layout(xml.as_bytes(), &[], &[])
        };
        let split = layout(
            r#"<sheetView topLeftCell="B3" workbookViewId="0"><pane xSplit="3000" ySplit="4500" topLeftCell="F20" activePane="bottomRight"/><selection pane="bottomRight" activeCell="G22" sqref="G22"/></sheetView>"#,
        );
        assert_eq!(
            split.split,
            Some(zcel_core::PaneSplit {
                x: 3000,
                y: 4500,
                top_left: "B3".parse().unwrap(),
                active: zcel_core::PaneId::BottomRight,
            })
        );
        let view = split.view.unwrap();
        assert_eq!(view.top_left, "F20".parse().unwrap());
        assert_eq!(view.active, "G22".parse().unwrap());
        // Excel leaves out a pane's A1.
        let unsaid = layout(
            r#"<sheetView><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection activeCell="C1" sqref="C1"/><selection pane="bottomLeft"/></sheetView>"#,
        );
        assert_eq!(unsaid.view.unwrap().active, "A1".parse().unwrap());
        let frozen =
            layout(r#"<sheetView><pane ySplit="1" topLeftCell="A2" state="frozen"/></sheetView>"#);
        assert_eq!(frozen.split, None);
    }

    #[test]
    fn reads_frozen_panes_from_the_first_view() {
        let frozen = |views: &str| {
            let xml =
                format!("<worksheet><sheetViews>{views}</sheetViews><sheetData/></worksheet>");
            sheet_layout(xml.as_bytes(), &[], &[]).frozen
        };
        assert_eq!(
            frozen(
                r#"<sheetView workbookViewId="0"><pane xSplit="2" ySplit="1" topLeftCell="C2" activePane="bottomRight" state="frozen"/></sheetView>"#
            ),
            Frozen::new(1, 2)
        );
        assert_eq!(
            frozen(
                r#"<sheetView topLeftCell="A5"><pane ySplit="3" topLeftCell="A40" activePane="bottomLeft" state="frozen"/></sheetView>"#
            ),
            Frozen::new(7, 0),
            "the split stays below the same row"
        );
        assert_eq!(
            frozen(r#"<sheetView><pane xSplit="2400" ySplit="1800" state="split"/></sheetView>"#),
            Frozen::NONE,
            "draggable splits are not frozen"
        );
        assert_eq!(
            frozen(
                r#"<sheetView><selection activeCell="B2"/></sheetView><sheetView><pane ySplit="1" state="frozen"/></sheetView>"#
            ),
            Frozen::NONE,
            "only the first view counts"
        );
    }

    #[test]
    fn reads_gridlines_and_show_formulas_from_the_first_view() {
        let view = |views: &str| {
            let xml =
                format!("<worksheet><sheetViews>{views}</sheetViews><sheetData/></worksheet>");
            let layout = sheet_layout(xml.as_bytes(), &[], &[]);
            (layout.gridlines_hidden, layout.show_formulas)
        };
        assert_eq!(view(r#"<sheetView workbookViewId="0"/>"#), (false, false));
        assert_eq!(
            view(r#"<sheetView showGridLines="0" showFormulas="1" workbookViewId="0"/>"#),
            (true, true)
        );
        assert_eq!(
            view(r#"<sheetView showGridLines="true"/><sheetView showGridLines="0"/>"#),
            (false, false),
            "only the first view counts"
        );
    }

    #[test]
    fn reads_row_heights_and_the_sheet_default() {
        // As Excel writes them: a sheet default, a row someone resized, a
        // row fitted to its wrapped text, and a hidden row.
        let xml = r#"<worksheet>
            <sheetFormatPr baseColWidth="10" defaultRowHeight="18" customHeight="1"/>
            <sheetData>
            <row r="1" spans="1:2" ht="18" customHeight="1"><c r="A1"/></row>
            <row r="18" spans="1:2" ht="39.75" customHeight="1"/>
            <row r="20" ht="30"/>
            <row r="21" ht="15" hidden="1" customHeight="1"/>
            <row r="22"/>
            </sheetData></worksheet>"#;
        let layout = sheet_layout(xml.as_bytes(), &[], &[]);
        assert_eq!(layout.default_row_height, Some(18.));
        assert!(layout.custom_default_height);
        assert_eq!(
            layout.row_heights,
            [
                (0, RowHeight::custom(18.)),
                (17, RowHeight::custom(39.75)),
                (19, RowHeight::fitted(30.)),
                (20, RowHeight::custom(15.)),
            ]
        );
        assert_eq!(layout.hidden_rows, [20]);
        let plain = sheet_layout(
            r#"<worksheet><sheetFormatPr defaultRowHeight="15"/><sheetData/></worksheet>"#
                .as_bytes(),
            &[],
            &[],
        );
        assert_eq!(plain.default_row_height, Some(15.));
        assert!(!plain.custom_default_height);
        assert!(plain.row_heights.is_empty());
        // The columns' default: Excel for Mac writes both, Excel for
        // Windows neither unless someone set the Standard Width.
        assert_eq!(
            layout.default_col_width,
            zcel_core::DefaultColWidth {
                base: Some(10),
                width: None
            }
        );
        let both = sheet_layout(
            r#"<worksheet><sheetFormatPr baseColWidth="10" defaultColWidth="8.83203125" defaultRowHeight="15"/><sheetData/></worksheet>"#
                .as_bytes(),
            &[],
            &[],
        );
        assert_eq!(both.default_col_width.width, Some(8.832_031));
        assert_eq!(
            plain.default_col_width,
            zcel_core::DefaultColWidth::default()
        );
    }

    #[test]
    fn reads_hidden_rows_and_list_filters() {
        // As Excel writes them: a list filter with blanks, a custom filter
        // we cannot show, and a hidden row outside the filter.
        let xml = r#"<worksheet><sheetData>
            <row r="1"><c r="B1"/></row>
            <row r="3" spans="2:3" hidden="1"><c r="B3"/></row>
            <row r="4" hidden="true"/>
            <row r="20" hidden="1"/>
            </sheetData>
            <autoFilter ref="B1:D9">
              <filterColumn colId="0"><filters blank="1"><filter val="East"/><filter val="North &amp; up"/></filters></filterColumn>
              <filterColumn colId="2"><customFilters><customFilter operator="greaterThan" val="5"/></customFilters></filterColumn>
              <filterColumn colId="1"><filters><filter val="7"/></filters></filterColumn>
            </autoFilter>
            <mergeCells count="1"><mergeCell ref="F1:G1"/></mergeCells></worksheet>"#;
        let layout = sheet_layout(xml.as_bytes(), &[], &[]);
        assert_eq!(layout.hidden_rows, [2, 3, 19]);
        let filter = layout.auto_filter.unwrap();
        assert_eq!(filter.range.to_string(), "B1:D9");
        let columns: Vec<_> = filter.columns.into_iter().collect();
        assert_eq!(
            columns,
            [
                (
                    1,
                    ColumnFilter {
                        dates: Vec::new(),
                        values: vec!["East".into(), "North & up".into()],
                        blanks: true,
                        criteria: None,
                        bounds: None,
                    }
                ),
                (
                    2,
                    ColumnFilter {
                        dates: Vec::new(),
                        values: vec!["7".into()],
                        blanks: false,
                        criteria: None,
                        bounds: None,
                    }
                ),
                (
                    3,
                    ColumnFilter::by(Criteria::Custom {
                        first: Condition {
                            op: FilterOp::GreaterThan,
                            value: "5".into(),
                        },
                        second: None,
                        and: false,
                    })
                ),
            ]
        );
    }
}
