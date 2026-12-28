//! Print settings in an xlsx package: each worksheet's `<printOptions>`,
//! `<pageMargins>`, `<pageSetup>`, `<headerFooter>`, `<rowBreaks>` and
//! `<colBreaks>`, the fit-to-page flag in `<sheetPr><pageSetUpPr>`, and
//! the `_xlnm.Print_Area` and `_xlnm.Print_Titles` names in the workbook.
//!
//! The book owns all of these. What they hold that the book does not
//! model stays as the file had it when a save merges into the file (see
//! [`merge_elements`]): the printer settings part `<pageSetup r:id>` binds
//! in, printer resolution, copies, custom paper dimensions, automatic
//! breaks' neighbours, and the `<legacyDrawingHF>` that holds pictures in
//! headers, which is a separate element and is never touched.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use zcel_core::print::{
    HeaderFooter, LAST_COL, LAST_ROW, Margins, Orientation, PageOrder, PageSetup, PrintComments,
    PrintErrors, absolute_range, cols_of, cols_range, parse_ranges, rows_of, rows_range,
};
use zcel_core::{Book, SheetId, formula};

use crate::Error;
use crate::archive::Archive;
use crate::package::{
    Doc, Tag, WORKBOOK_ORDER, WORKSHEET_ORDER, children, header_pictures, inner_text, local,
    merge_children, rewrite_zip, split_element,
};

/// The worksheet elements this module writes.
pub(crate) const PRINT_ELEMENTS: [&str; 6] = [
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
];

/// `<pageSetup>` attributes the book models; any others a file has stay.
const MODELLED_PAGE_SETUP: [&str; 12] = [
    "paperSize",
    "scale",
    "firstPageNumber",
    "fitToWidth",
    "fitToHeight",
    "pageOrder",
    "orientation",
    "blackAndWhite",
    "draft",
    "cellComments",
    "useFirstPageNumber",
    "errors",
];

/// `<printOptions>` attributes the book models.
const MODELLED_PRINT_OPTIONS: [&str; 4] = [
    "horizontalCentered",
    "verticalCentered",
    "headings",
    "gridLines",
];

const PRINT_AREA: &str = "_xlnm.Print_Area";
const PRINT_TITLES: &str = "_xlnm.Print_Titles";

/// How files spell the names of a print area and titles that a formula
/// gives.
pub(crate) const NAMES: [(&str, &str); 2] = [
    (PRINT_AREA, zcel_core::PRINT_AREA_NAME),
    (PRINT_TITLES, zcel_core::PRINT_TITLES_NAME),
];

/// Whether a name of the book is a sheet's print area or titles.
pub(crate) fn is_name(name: &zcel_core::DefinedName) -> bool {
    let ours = |(_, n): &(&str, &str)| n.eq_ignore_ascii_case(name.name());
    name.scope().is_some() && NAMES.iter().any(ours)
}

/// The name `def` has in the book when it is a sheet's print area or
/// titles made of anything but plain ranges of the sheet, or has a comment,
/// which only a name keeps.
pub(crate) fn name_of_formula(def: &crate::names::FileName) -> Option<&'static str> {
    let (_, name) = NAMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&def.name))?;
    let sheet = def.sheet.as_ref()?;
    let ranges = parse_ranges(&def.formula, |s: &str| s.eq_ignore_ascii_case(sheet));
    (ranges.is_none() || def.comment.is_some()).then_some(*name)
}

/// Whether an attribute value is true as files write it.
fn truthy(v: Option<String>) -> bool {
    v.is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// A sheet part's page setup, as [`read_sheet`] reads it: a chart sheet's is
/// landscape, as Excel prints one, unless it says otherwise.
pub(crate) fn read_chart_sheet(doc: &Doc) -> PageSetup {
    if local(&doc.root.name) == "chartsheet" {
        read_chart_view(doc)
    } else {
        read_sheet(doc)
    }
}

/// The page setup in a chart sheet part, or in one of its custom views.
pub(crate) fn read_chart_view(doc: &Doc) -> PageSetup {
    let mut setup = read_sheet(doc);
    let says = doc
        .child("pageSetup")
        .and_then(|c| Tag::parse(&c.xml))
        .is_some_and(|t| t.has("orientation"));
    if !says {
        setup.orientation = Orientation::Landscape;
    }
    setup
}

/// A worksheet part's page setup, without the print area and titles,
/// which live in the workbook.
pub(crate) fn read_sheet(doc: &Doc) -> PageSetup {
    let mut setup = PageSetup::default();
    let tag = |name: &str| doc.child(name).and_then(|c| Tag::parse(&c.xml));
    if let Some(pr) = doc.child("sheetPr") {
        let fit = children(&pr.xml)
            .into_iter()
            .find(|c| local(&c.name) == "pageSetUpPr")
            .and_then(|c| Tag::parse(&c.xml))
            .is_some_and(|t| truthy(t.get("fitToPage")));
        setup.fit_to_page = fit;
    }
    if let Some(t) = tag("printOptions") {
        setup.center_horizontally = truthy(t.get("horizontalCentered"));
        setup.center_vertically = truthy(t.get("verticalCentered"));
        setup.headings = truthy(t.get("headings"));
        setup.gridlines = truthy(t.get("gridLines"));
    }
    if let Some(t) = tag("pageMargins") {
        let d = Margins::default();
        let get = |k: &str, or: f64| {
            t.get(k)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.)
                .unwrap_or(or)
        };
        setup.margins = Margins {
            left: get("left", d.left),
            right: get("right", d.right),
            top: get("top", d.top),
            bottom: get("bottom", d.bottom),
            header: get("header", d.header),
            footer: get("footer", d.footer),
        };
    }
    if let Some(t) = tag("pageSetup") {
        let number = |k: &str| t.get(k).and_then(|v| v.parse::<u32>().ok());
        if let Some(p) = number("paperSize").filter(|p| *p > 0) {
            setup.paper = p;
        }
        if let Some(s) = number("scale") {
            setup.scale = s.clamp(10, 400) as u16;
        }
        if let Some(w) = number("fitToWidth") {
            setup.fit_width = w;
        }
        if let Some(h) = number("fitToHeight") {
            setup.fit_height = h;
        }
        if truthy(t.get("useFirstPageNumber")) {
            setup.first_page_number = t.get("firstPageNumber").and_then(|v| v.parse().ok());
        }
        setup.page_order = match t.get("pageOrder").as_deref() {
            Some("overThenDown") => PageOrder::OverThenDown,
            _ => PageOrder::DownThenOver,
        };
        setup.orientation = match t.get("orientation").as_deref() {
            Some("landscape") => Orientation::Landscape,
            _ => Orientation::Portrait,
        };
        setup.black_and_white = truthy(t.get("blackAndWhite"));
        setup.draft = truthy(t.get("draft"));
        setup.comments = PrintComments::from_file(&t.get("cellComments").unwrap_or_default());
        setup.errors = PrintErrors::from_file(&t.get("errors").unwrap_or_default());
    }
    if let Some(hf) = doc.child("headerFooter")
        && let Some(t) = Tag::parse(&hf.xml)
    {
        let mut h = HeaderFooter {
            different_odd_even: truthy(t.get("differentOddEven")),
            different_first: truthy(t.get("differentFirst")),
            scale_with_doc: t
                .get("scaleWithDoc")
                .is_none_or(|v| v != "0" && v != "false"),
            align_with_margins: t
                .get("alignWithMargins")
                .is_none_or(|v| v != "0" && v != "false"),
            ..HeaderFooter::default()
        };
        for child in children(&hf.xml) {
            let text = inner_text(&child.xml);
            match local(&child.name) {
                "oddHeader" => h.odd_header = text,
                "oddFooter" => h.odd_footer = text,
                "evenHeader" => h.even_header = text,
                "evenFooter" => h.even_footer = text,
                "firstHeader" => h.first_header = text,
                "firstFooter" => h.first_footer = text,
                _ => {}
            }
        }
        setup.header_footer = h;
    }
    // All the breaks, or those marked as a PivotTable's.
    let breaks = |name: &str, last: u32, marked: bool| -> std::collections::BTreeSet<u32> {
        doc.child(name)
            .map(|b| children(&b.xml))
            .unwrap_or_default()
            .iter()
            .filter_map(|brk| Tag::parse(&brk.xml))
            // Automatic breaks are where the file's printer broke pages;
            // only the ones someone put in are the sheet's.
            .filter(|t| truthy(t.get("man")) && (!marked || truthy(t.get("pt"))))
            .filter_map(|t| t.get("id")?.parse::<u32>().ok())
            // One past the last line starts no page.
            .filter(|&id| id > 0 && id <= last)
            .collect()
    };
    setup.row_breaks = breaks("rowBreaks", LAST_ROW, false);
    setup.col_breaks = breaks("colBreaks", LAST_COL, false);
    setup.pivot_row_breaks = breaks("rowBreaks", LAST_ROW, true);
    setup.pivot_col_breaks = breaks("colBreaks", LAST_COL, true);
    setup
}

/// Reads every sheet's print settings into the book. `named` pairs the
/// file's sheet names with the book's sheets. Returns how many print
/// areas and titles are of no sheet of the book, which are left out. Those
/// made of a formula are names of the book ([`name_of_formula`]).
pub(crate) fn load(archive: &Archive, book: &mut Book, named: &[(String, SheetId)]) -> usize {
    let sheet_named = |name: &str| {
        named
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, s)| *s)
    };
    let mut setups: HashMap<SheetId, PageSetup> = HashMap::new();
    for (name, entry) in archive.sheet_entries().unwrap_or_default() {
        let (Some(sheet), Some(xml)) = (sheet_named(&name), archive.read_entry(&entry)) else {
            continue;
        };
        if let Some(doc) = Doc::parse(&xml) {
            let mut setup = read_chart_sheet(&doc);
            setup.header_footer.pictures = header_pictures::read(archive, &entry, &doc);
            setups.insert(sheet, setup);
        }
    }
    let mut skipped = 0;
    for def in crate::names::read_defined_names(archive).unwrap_or_default() {
        let is_area = def.name.eq_ignore_ascii_case(PRINT_AREA);
        if !is_area && !def.name.eq_ignore_ascii_case(PRINT_TITLES) {
            continue;
        }
        let Some((file_name, sheet)) = def
            .sheet
            .as_ref()
            .and_then(|n| sheet_named(n).map(|s| (n.clone(), s)))
        else {
            skipped += 1;
            continue;
        };
        let own = |s: &str| s.eq_ignore_ascii_case(&file_name);
        let Some(ranges) = parse_ranges(&def.formula, own) else {
            continue;
        };
        if name_of_formula(&def).is_some() {
            continue;
        }
        let setup = setups.entry(sheet).or_default();
        if is_area {
            setup.print_area = ranges;
        } else {
            for r in ranges {
                if let Some(rows) = rows_of(r) {
                    setup.title_rows = Some(rows);
                } else if let Some(cols) = cols_of(r) {
                    setup.title_cols = Some(cols);
                }
            }
        }
    }
    for (sheet, setup) in setups {
        book.set_page_setup(sheet, setup);
    }
    skipped
}

// ---- Writing -----------------------------------------------------------

/// A number of inches as a file writes it.
fn inches(v: f64) -> String {
    zcel_core::format_general(v)
}

/// Text as element content: `<`, `>` and `&` escaped, as Excel writes it.
fn escape(text: &str) -> String {
    quick_xml::escape::partial_escape(text).into_owned()
}

/// The worksheet elements for `setup`, by name; an empty list for one the
/// setup has no need of.
pub(crate) fn sheet_elements(setup: &PageSetup) -> Vec<(&'static str, Vec<String>)> {
    let mut out: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut options = String::new();
    for (on, key) in [
        (setup.center_horizontally, "horizontalCentered"),
        (setup.center_vertically, "verticalCentered"),
        (setup.headings, "headings"),
        (setup.gridlines, "gridLines"),
    ] {
        if on {
            options.push_str(&format!(r#" {key}="1""#));
        }
    }
    out.push((
        "printOptions",
        if options.is_empty() {
            Vec::new()
        } else {
            vec![format!("<printOptions{options}/>")]
        },
    ));
    let m = &setup.margins;
    out.push((
        "pageMargins",
        vec![format!(
            r#"<pageMargins left="{}" right="{}" top="{}" bottom="{}" header="{}" footer="{}"/>"#,
            inches(m.left),
            inches(m.right),
            inches(m.top),
            inches(m.bottom),
            inches(m.header),
            inches(m.footer)
        )],
    ));
    let mut attrs = String::new();
    let mut push = |k: &str, v: String| attrs.push_str(&format!(r#" {k}="{v}""#));
    if setup.paper != 1 {
        push("paperSize", setup.paper.to_string());
    }
    if setup.scale != 100 {
        push("scale", setup.scale.to_string());
    }
    if let Some(n) = setup.first_page_number {
        push("firstPageNumber", n.to_string());
    }
    if setup.fit_width != 1 {
        push("fitToWidth", setup.fit_width.to_string());
    }
    if setup.fit_height != 1 {
        push("fitToHeight", setup.fit_height.to_string());
    }
    if setup.page_order == PageOrder::OverThenDown {
        push("pageOrder", "overThenDown".to_owned());
    }
    if setup.orientation == Orientation::Landscape {
        push("orientation", "landscape".to_owned());
    }
    if setup.black_and_white {
        push("blackAndWhite", "1".to_owned());
    }
    if setup.draft {
        push("draft", "1".to_owned());
    }
    if setup.comments != PrintComments::None {
        push("cellComments", setup.comments.file_name().to_owned());
    }
    if setup.first_page_number.is_some() {
        push("useFirstPageNumber", "1".to_owned());
    }
    if setup.errors != PrintErrors::Displayed {
        push("errors", setup.errors.file_name().to_owned());
    }
    out.push((
        "pageSetup",
        if attrs.is_empty() {
            Vec::new()
        } else {
            vec![format!("<pageSetup{attrs}/>")]
        },
    ));
    let h = &setup.header_footer;
    out.push((
        "headerFooter",
        if h.is_empty() {
            Vec::new()
        } else {
            let mut attrs = String::new();
            for (on, key) in [
                (h.different_odd_even, "differentOddEven"),
                (h.different_first, "differentFirst"),
            ] {
                if on {
                    attrs.push_str(&format!(r#" {key}="1""#));
                }
            }
            for (on, key) in [
                (h.scale_with_doc, "scaleWithDoc"),
                (h.align_with_margins, "alignWithMargins"),
            ] {
                if !on {
                    attrs.push_str(&format!(r#" {key}="0""#));
                }
            }
            let mut inner = String::new();
            for (text, key) in [
                (&h.odd_header, "oddHeader"),
                (&h.odd_footer, "oddFooter"),
                (&h.even_header, "evenHeader"),
                (&h.even_footer, "evenFooter"),
                (&h.first_header, "firstHeader"),
                (&h.first_footer, "firstFooter"),
            ] {
                if !text.is_empty() {
                    inner.push_str(&format!("<{key}>{}</{key}>", escape(text)));
                }
            }
            vec![if inner.is_empty() {
                format!("<headerFooter{attrs}/>")
            } else {
                format!("<headerFooter{attrs}>{inner}</headerFooter>")
            }]
        },
    ));
    for (name, breaks, marked, max) in [
        (
            "rowBreaks",
            &setup.row_breaks,
            &setup.pivot_row_breaks,
            LAST_COL,
        ),
        (
            "colBreaks",
            &setup.col_breaks,
            &setup.pivot_col_breaks,
            LAST_ROW,
        ),
    ] {
        out.push((
            name,
            if breaks.is_empty() {
                Vec::new()
            } else {
                let brks: String = breaks
                    .iter()
                    .map(|id| {
                        let pivot = if marked.contains(id) {
                            r#" pt="1""#
                        } else {
                            ""
                        };
                        format!(r#"<brk id="{id}" max="{max}" man="1"{pivot}/>"#)
                    })
                    .collect();
                vec![format!(
                    r#"<{name} count="{n}" manualBreakCount="{n}">{brks}</{name}>"#,
                    n = breaks.len()
                )]
            },
        ));
    }
    out
}

/// The `<definedName>` elements a sheet's print area and titles need.
/// `index` is the sheet's place in tab order, its `localSheetId`.
fn defined_names(book: &Book, sheet: SheetId, index: usize) -> Vec<String> {
    let setup = book.page_setup(sheet);
    let quoted = formula::quote_sheet_name(book.sheet_name(sheet));
    let refer = |ranges: &[zcel_core::CellRange]| {
        ranges
            .iter()
            .map(|r| format!("{quoted}!{}", absolute_range(*r)))
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut out = Vec::new();
    for (file, name) in NAMES {
        let is = |n: &&zcel_core::DefinedName| {
            n.scope() == Some(sheet) && n.name().eq_ignore_ascii_case(name)
        };
        let Some(name) = book.names().iter().find(is) else {
            continue;
        };
        let comment = name.comment().map_or_else(String::new, |c| {
            format!(r#" comment="{}""#, quick_xml::escape::escape(c))
        });
        let hidden = if name.hidden() { r#" hidden="1""# } else { "" };
        out.push(format!(
            r#"<definedName name="{file}"{comment} localSheetId="{index}"{hidden}>{}</definedName>"#,
            escape(&crate::definition_in_file(book, name))
        ));
    }
    let named = |name: &str| book.name_formula(name, Some(sheet)).is_some();
    if !setup.print_area.is_empty() && !named(zcel_core::PRINT_AREA_NAME) {
        out.push(format!(
            r#"<definedName name="{PRINT_AREA}" localSheetId="{index}">{}</definedName>"#,
            escape(&refer(&setup.print_area))
        ));
    }
    let titles: Vec<zcel_core::CellRange> = setup
        .title_cols
        .map(cols_range)
        .into_iter()
        .chain(setup.title_rows.map(rows_range))
        .collect();
    if !titles.is_empty() && !named(zcel_core::PRINT_TITLES_NAME) {
        out.push(format!(
            r#"<definedName name="{PRINT_TITLES}" localSheetId="{index}">{}</definedName>"#,
            escape(&refer(&titles))
        ));
    }
    out
}

/// The generated package with every sheet's print settings written in.
/// The writer names its sheet parts `sheetN.xml` in tab order.
pub(crate) fn with_print_settings(generated: &[u8], book: &Book) -> Result<Vec<u8>, Error> {
    let sheets = book.sheet_ids();
    let plain = |s| book.page_setup(s).is_default() && defined_names(book, s, 0).is_empty();
    if sheets.iter().all(|&s| plain(s)) {
        return Ok(generated.to_vec());
    }
    let zip_error = |e: zip::result::ZipError| Error::Xlsx(e.to_string());
    let mut zip = zip::ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let read = |zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str| -> Option<String> {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).ok()?, &mut text).ok()?;
        Some(text)
    };
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    for (index, &sheet) in sheets.iter().enumerate() {
        let setup = book.page_setup(sheet);
        names.extend(defined_names(book, sheet, index));
        if setup.is_default() {
            continue;
        }
        let part = format!("xl/worksheets/sheet{}.xml", index + 1);
        let Some(doc) = read(&mut zip, &part).and_then(|x| Doc::parse(&x)) else {
            continue;
        };
        let mut replace: BTreeMap<&str, Vec<String>> = sheet_elements(setup).into_iter().collect();
        let pr = sheet_pr_with_fit(
            doc.child("sheetPr").map(|c| c.xml.as_str()),
            setup.fit_to_page,
        );
        replace.insert("sheetPr", pr.into_iter().collect());
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(part, xml.into_bytes());
    }
    if !names.is_empty() {
        let workbook = read(&mut zip, "xl/workbook.xml")
            .and_then(|x| Doc::parse(&x))
            .ok_or_else(|| Error::Xlsx("xl/workbook.xml could not be read".into()))?;
        let mut all: Vec<String> = workbook
            .child("definedNames")
            .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
            .unwrap_or_default();
        all.extend(names);
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "definedNames",
            vec![format!("<definedNames>{}</definedNames>", all.concat())],
        );
        let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
        let xml = format!(
            "{}{}",
            workbook.prolog,
            workbook.root.to_xml(&body.concat())
        );
        replaced.insert("xl/workbook.xml".to_owned(), xml.into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// A `<sheetPr>` (as written, or none) with the fit-to-page flag set or
/// cleared on its `<pageSetUpPr>`; `None` when nothing is left of it.
fn sheet_pr_with_fit(xml: Option<&str>, fit: bool) -> Option<String> {
    let (tag, inner) = match xml.and_then(split_element) {
        Some((tag, inner)) => (tag, inner.to_owned()),
        None if fit => (
            Tag {
                name: "sheetPr".to_owned(),
                attrs: Vec::new(),
            },
            String::new(),
        ),
        None => return None,
    };
    let inner = with_fit_to_page(&inner, fit);
    if inner.is_empty() && tag.attrs.is_empty() {
        return None;
    }
    Some(tag.to_xml(&inner))
}

/// The children of a `<sheetPr>` with `fitToPage` on its `<pageSetUpPr>`
/// as asked, the element added after `<tabColor>` and `<outlinePr>` or
/// dropped when nothing else is on it.
pub(crate) fn with_fit_to_page(inner: &str, fit: bool) -> String {
    let kids = children(&format!("<sheetPr>{inner}</sheetPr>"));
    let mut out = Vec::new();
    let mut done = false;
    for kid in &kids {
        if local(&kid.name) != "pageSetUpPr" {
            out.push(kid.xml.clone());
            continue;
        }
        done = true;
        let Some((mut tag, rest)) = split_element(&kid.xml) else {
            out.push(kid.xml.clone());
            continue;
        };
        if fit {
            tag.set("fitToPage", "1");
        } else {
            tag.attrs.retain(|(k, _)| k != "fitToPage");
        }
        if !tag.attrs.is_empty() || !rest.is_empty() {
            out.push(tag.to_xml(rest));
        }
    }
    if fit && !done {
        let at = kids
            .iter()
            .position(|k| !matches!(local(&k.name), "tabColor" | "outlinePr"))
            .unwrap_or(kids.len());
        out.insert(at, r#"<pageSetUpPr fitToPage="1"/>"#.to_owned());
    }
    out.concat()
}

/// The print elements for a sheet saved into its file: the generated
/// sheet's, with what the original's held that the book does not model
/// (the printer settings `r:id`, resolution, copies, paper dimensions,
/// `gridLinesSet`) carried over. `orig` and `built` are the original and
/// generated worksheet parts.
pub(crate) fn merge_elements(orig: &Doc, built: &Doc) -> Vec<(&'static str, Vec<String>)> {
    let keep = |name: &str, modelled: &[&str]| -> Vec<(String, String)> {
        orig.child(name)
            .and_then(|c| Tag::parse(&c.xml))
            .map(|t| {
                t.attrs
                    .into_iter()
                    .filter(|(k, _)| !modelled.contains(&k.as_str()))
                    .collect()
            })
            .unwrap_or_default()
    };
    PRINT_ELEMENTS
        .iter()
        .map(|&name| {
            let generated: Vec<String> =
                built.children_named(name).map(|c| c.xml.clone()).collect();
            let carried = match name {
                "pageSetup" => keep(name, &MODELLED_PAGE_SETUP),
                "printOptions" => keep(name, &MODELLED_PRINT_OPTIONS),
                _ => Vec::new(),
            };
            if carried.is_empty() {
                return (name, generated);
            }
            let (mut tag, inner) = match generated.first().and_then(|g| split_element(g)) {
                Some((tag, inner)) => (tag, inner.to_owned()),
                None => (
                    Tag {
                        name: name.to_owned(),
                        attrs: Vec::new(),
                    },
                    String::new(),
                ),
            };
            for (k, v) in carried {
                if !tag.attrs.iter().any(|(have, _)| *have == k) {
                    tag.attrs.push((k, v));
                }
            }
            (name, vec![tag.to_xml(&inner)])
        })
        .collect()
}

/// Whether a built-in name is one the book writes itself.
pub(crate) fn is_print_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(PRINT_AREA) || name.eq_ignore_ascii_case(PRINT_TITLES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::CellRange;
    use zcel_core::print::parse_range;

    const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetPr><tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetData/><printOptions horizontalCentered="1" gridLines="1" gridLinesSet="0"/><pageMargins left="0.25" right="0.25" top="1" bottom="1" header="0.5" footer="0.5"/><pageSetup paperSize="9" scale="75" firstPageNumber="3" fitToWidth="2" fitToHeight="0" pageOrder="overThenDown" orientation="landscape" useFirstPageNumber="1" errors="dash" horizontalDpi="600" verticalDpi="600" r:id="rId1"/><headerFooter differentFirst="1" alignWithMargins="0"><oddHeader>&amp;LLeft&amp;CPage &amp;P of &amp;N</oddHeader><oddFooter>&amp;R&amp;D</oddFooter><firstHeader>&amp;CCover</firstHeader></headerFooter><rowBreaks count="2" manualBreakCount="1"><brk id="10" max="16383" man="1"/><brk id="40" max="16383"/></rowBreaks><colBreaks count="1" manualBreakCount="1"><brk id="4" max="1048575" man="1"/></colBreaks><legacyDrawingHF r:id="rId2"/></worksheet>"#;

    #[test]
    fn a_break_past_the_last_line_is_not_read() {
        let brk = |id: u32| format!(r#"<brk id="{id}" man="1"/>"#);
        let ids = [
            0,
            7,
            LAST_COL,
            LAST_COL + 1,
            LAST_ROW,
            LAST_ROW + 1,
            u32::MAX,
        ];
        let brks: String = ids.into_iter().map(brk).collect();
        let xml = format!(
            "<worksheet><rowBreaks>{brks}</rowBreaks><colBreaks>{brks}</colBreaks></worksheet>"
        );
        let setup = read_sheet(&Doc::parse(&xml).unwrap());
        assert_eq!(
            setup.row_breaks,
            [7, LAST_COL, LAST_COL + 1, LAST_ROW].into()
        );
        assert_eq!(setup.col_breaks, [7, LAST_COL].into());
    }

    #[test]
    fn a_sheets_settings_read_in_full() {
        let doc = Doc::parse(SHEET).unwrap();
        let s = read_sheet(&doc);
        assert!(s.fit_to_page);
        assert!(s.center_horizontally && s.gridlines && !s.headings);
        assert_eq!(s.margins.left, 0.25);
        assert_eq!(s.margins.top, 1.);
        assert_eq!(s.paper, 9);
        assert_eq!(s.scale, 75);
        assert_eq!(s.first_page_number, Some(3));
        assert_eq!((s.fit_width, s.fit_height), (2, 0));
        assert_eq!(s.page_order, PageOrder::OverThenDown);
        assert_eq!(s.orientation, Orientation::Landscape);
        assert_eq!(s.errors, PrintErrors::Dash);
        let h = &s.header_footer;
        assert_eq!(h.odd_header, "&LLeft&CPage &P of &N");
        assert_eq!(h.odd_footer, "&R&D");
        assert_eq!(h.first_header, "&CCover");
        assert!(h.different_first && !h.align_with_margins && h.scale_with_doc);
        assert_eq!(s.row_breaks, [10].into());
        assert_eq!(s.col_breaks, [4].into());
    }

    #[test]
    fn what_is_read_is_written_the_same() {
        let doc = Doc::parse(SHEET).unwrap();
        let setup = read_sheet(&doc);
        let elements: Vec<String> = sheet_elements(&setup)
            .into_iter()
            .flat_map(|(_, e)| e)
            .collect();
        let sheet = format!(
            "<worksheet><sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr><sheetData/>{}</worksheet>",
            elements.concat()
        );
        let again = read_sheet(&Doc::parse(&sheet).unwrap());
        assert_eq!(again, setup);
    }

    #[test]
    fn a_save_into_the_file_keeps_what_the_book_does_not_model() {
        let orig = Doc::parse(SHEET).unwrap();
        let mut setup = read_sheet(&orig);
        setup.orientation = Orientation::Portrait;
        setup.gridlines = false;
        let elements: String = sheet_elements(&setup)
            .into_iter()
            .flat_map(|(_, e)| e)
            .collect();
        let built = Doc::parse(&format!("<worksheet><sheetData/>{elements}</worksheet>")).unwrap();
        let merged: HashMap<&str, Vec<String>> =
            merge_elements(&orig, &built).into_iter().collect();
        let page = &merged["pageSetup"][0];
        assert!(page.contains(r#"r:id="rId1""#), "{page}");
        assert!(page.contains(r#"horizontalDpi="600""#));
        assert!(!page.contains("landscape"));
        let options = &merged["printOptions"][0];
        assert!(options.contains(r#"gridLinesSet="0""#));
        assert!(!options.contains("gridLines=\"1\""));
        // A setup back at the defaults keeps the printer settings bound.
        let plain = Doc::parse("<worksheet><sheetData/></worksheet>").unwrap();
        let merged: HashMap<&str, Vec<String>> =
            merge_elements(&orig, &plain).into_iter().collect();
        assert_eq!(
            merged["pageSetup"],
            [r#"<pageSetup horizontalDpi="600" verticalDpi="600" r:id="rId1"/>"#]
        );
        assert!(merged["rowBreaks"].is_empty());
    }

    #[test]
    fn fit_to_page_lives_in_sheet_properties() {
        assert_eq!(
            with_fit_to_page(r#"<tabColor rgb="FFFF0000"/>"#, true),
            r#"<tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/>"#
        );
        assert_eq!(
            with_fit_to_page(
                r#"<tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/>"#,
                false
            ),
            r#"<tabColor rgb="FFFF0000"/>"#
        );
        assert_eq!(
            with_fit_to_page(r#"<pageSetUpPr autoPageBreaks="0" fitToPage="1"/>"#, false),
            r#"<pageSetUpPr autoPageBreaks="0"/>"#
        );
        assert_eq!(sheet_pr_with_fit(None, false), None);
        assert_eq!(
            sheet_pr_with_fit(None, true).as_deref(),
            Some(r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>"#)
        );
    }

    #[test]
    fn print_names_name_the_sheet() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.rename_sheet(sheet, "My Sheet").unwrap();
        book.set_page_setup(
            sheet,
            PageSetup {
                print_area: vec![parse_range("A1:B5").unwrap(), parse_range("D1:E5").unwrap()],
                title_rows: Some((0, 0)),
                title_cols: Some((0, 1)),
                ..PageSetup::default()
            },
        );
        let names = defined_names(&book, sheet, 0);
        assert_eq!(
            names,
            [
                r#"<definedName name="_xlnm.Print_Area" localSheetId="0">'My Sheet'!$A$1:$B$5,'My Sheet'!$D$1:$E$5</definedName>"#,
                r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">'My Sheet'!$A:$B,'My Sheet'!$1:$1</definedName>"#,
            ]
        );
        let _ = CellRange::single(zcel_core::CellRef::new(0, 0));
    }
}
