//! Custom views in an xlsx package: the workbook's `<customWorkbookViews>`,
//! each worksheet's `<customSheetViews>`, tied to them by GUID, and the
//! hidden names `Z_<guid>_.wvu.Rows`, `.Cols`, `.PrintArea`,
//! `.PrintTitles` and `.FilterData` of each sheet, which hold what the
//! elements only have a flag for. The book owns all of these.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read};

use zcel_core::print::{absolute_range, cols_of, cols_range, parse_ranges, rows_of, rows_range};
use zcel_core::{
    Book, CellRange, CustomView, HiddenView, LineSet, SheetCustomView, SheetId, SheetVisibility,
    formula,
};

use crate::archive::Archive;
use crate::names::FileName;
use crate::package::{
    self, Doc, Tag, WORKBOOK_ORDER, WORKSHEET_ORDER, children, escape, merge_children, rewrite_zip,
    split_element,
};
use crate::{Error, layout, print};

const NAME_KINDS: [&str; 5] = ["Rows", "Cols", "PrintArea", "PrintTitles", "FilterData"];

/// The attributes of `<customWorkbookView>` the book models.
const WORKBOOK_ATTRIBUTES: [&str; 5] = [
    "name",
    "guid",
    "includePrintSettings",
    "includeHiddenRowCol",
    "activeSheetId",
];

/// The attributes of `<customSheetView>` the book models or that follow
/// from what it does.
const SHEET_ATTRIBUTES: [&str; 14] = [
    "guid",
    "scale",
    "showFormulas",
    "showGridLines",
    "showRowCol",
    "zeroValues",
    "topLeftCell",
    "fitToPage",
    "printArea",
    "filter",
    "showAutoFilter",
    "hiddenRows",
    "hiddenColumns",
    "state",
];

/// The name that holds `kind` of the view `id` (a GUID in braces).
fn wvu_name(id: &str, kind: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("Z{id}.wvu.{kind}")
}

fn on(tag: &Tag, key: &str, default: bool) -> bool {
    tag.get(key).map_or(default, |v| v == "1" || v == "true")
}

/// The attributes of `tag` that are not among `modelled`.
fn others(tag: &Tag, modelled: &[&str]) -> Vec<(String, String)> {
    tag.attrs
        .iter()
        .map(|(k, _)| k)
        .filter(|k| !modelled.contains(&k.as_str()) && !k.contains(':'))
        .filter_map(|k| Some((k.clone(), tag.get(k)?)))
        .collect()
}

// ---- Reading -----------------------------------------------------------

fn workbook_doc(archive: &Archive) -> Option<Doc> {
    Doc::parse(&archive.read_entry(&crate::names::workbook_part(archive).0)?)
}

/// The start tags of the workbook's custom views.
fn workbook_views(archive: &Archive) -> Vec<Tag> {
    workbook_doc(archive)
        .and_then(|d| d.child("customWorkbookViews").map(|c| children(&c.xml)))
        .unwrap_or_default()
        .iter()
        .filter_map(|c| Tag::parse(&c.xml))
        .filter(|t| t.get("guid").is_some())
        .collect()
}

/// Takes the names that belong to the file's custom views out of
/// `names`: [`load`] reads them, and a save writes them anew.
pub(crate) fn leave_out_names(archive: &Archive, names: &mut Vec<FileName>) {
    if !names.iter().any(|n| n.name.contains(".wvu.")) {
        return;
    }
    let own: HashSet<String> = workbook_views(archive)
        .iter()
        .filter_map(|t| t.get("guid"))
        .flat_map(|id| NAME_KINDS.map(|kind| wvu_name(&id, kind).to_lowercase()))
        .collect();
    names.retain(|n| n.sheet.is_none() || !own.contains(&n.name.to_lowercase()));
}

/// Reads the custom views into `book`, whose `named` sheets are the
/// file's.
pub(crate) fn load(archive: &Archive, book: &mut Book, named: &[(String, SheetId)]) {
    let tags = workbook_views(archive);
    if tags.is_empty() {
        return;
    }
    let ids = package::sheet_file_ids(archive);
    let sheet_named = |name: &str| {
        let found = named.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.map(|(_, s)| *s)
    };
    let views: Vec<CustomView> = tags
        .iter()
        .map(|tag| {
            let active = tag.get("activeSheetId").and_then(|a| a.parse::<u32>().ok());
            CustomView {
                name: tag.get("name").unwrap_or_default(),
                id: tag.get("guid").unwrap_or_default(),
                print: on(tag, "includePrintSettings", true),
                hidden: on(tag, "includeHiddenRowCol", true),
                active: ids
                    .iter()
                    .find(|(_, id)| Some(*id) == active)
                    .and_then(|(name, _)| sheet_named(name)),
                other: others(tag, &WORKBOOK_ATTRIBUTES),
            }
        })
        .collect();
    // What the names hold, by sheet and lower-case name.
    let names: HashMap<(String, String), String> = crate::names::read_defined_names(archive)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.name.contains(".wvu."))
        .filter_map(|n| Some(((n.sheet?, n.name.to_lowercase()), n.formula)))
        .collect();
    let colors = layout::filter_colors(archive);
    for (name, entry) in archive.sheet_entries().unwrap_or_default() {
        let (Some(sheet), Some(xml)) = (sheet_named(&name), archive.read_entry(&entry)) else {
            continue;
        };
        let Some(doc) = Doc::parse(&xml) else {
            continue;
        };
        let chart = package::local(&doc.root.name) == "chartsheet";
        for child in doc
            .children_named("customSheetViews")
            .flat_map(|c| children(&c.xml))
        {
            let Some(doc) = Doc::parse(&child.xml) else {
                continue;
            };
            let id = doc.root.get("guid").unwrap_or_default();
            let Some(view) = views.iter().find(|v| v.id == id) else {
                continue;
            };
            let ranges = |kind: &str| {
                let key = (name.clone(), wvu_name(&id, kind).to_lowercase());
                let own = |s: &str| s.eq_ignore_ascii_case(&name);
                parse_ranges(names.get(&key)?, own)
            };
            let mut shown = layout::custom_view(&doc);
            shown.other = others(&doc.root, &SHEET_ATTRIBUTES);
            if view.print {
                let mut setup = if chart {
                    print::read_chart_view(&doc)
                } else {
                    print::read_sheet(&doc)
                };
                setup.fit_to_page = on(&doc.root, "fitToPage", false);
                // The pictures of headers are the sheet's in every view.
                setup.header_footer.pictures =
                    book.page_setup(sheet).header_footer.pictures.clone();
                setup.print_area = ranges("PrintArea").unwrap_or_default();
                for r in ranges("PrintTitles").unwrap_or_default() {
                    if let Some(rows) = rows_of(r) {
                        setup.title_rows = Some(rows);
                    } else if let Some(cols) = cols_of(r) {
                        setup.title_cols = Some(cols);
                    }
                }
                shown.print = Some(Box::new(setup));
            }
            if view.hidden {
                let lines = |kind: &str, of: fn(CellRange) -> Option<(u32, u32)>| {
                    let mut lines = LineSet::new();
                    for (first, last) in ranges(kind).unwrap_or_default().into_iter().filter_map(of)
                    {
                        lines.insert_run(first, last);
                    }
                    lines
                };
                shown.hidden = Some(HiddenView {
                    rows: lines("Rows", rows_of),
                    cols: lines("Cols", cols_of),
                    filter: doc
                        .child("autoFilter")
                        .and_then(|f| layout::table_filter(&f.xml, &colors)),
                });
            }
            book.set_sheet_custom_view(sheet, &id, shown);
        }
    }
    book.set_custom_views(views);
}

// ---- Writing -----------------------------------------------------------

/// The `<pane>` and `<selection>` of a view. A split counts whole columns
/// and rows here, as a frozen one does, not twentieths of a point.
fn pane_xml(shown: &SheetCustomView) -> String {
    let view = &shown.view;
    let frozen = shown.frozen;
    // Several areas are all there, with which of them the active cell is
    // in unless it is the first.
    let selected = if shown.areas.is_empty() {
        format!(r#"activeCell="{}" sqref="{}""#, view.active, view.selection)
    } else {
        let at = shown.areas.iter().position(|a| *a == view.selection);
        let id = at.filter(|at| *at > 0);
        let id = id.map_or_else(String::new, |at| format!(r#" activeCellId="{at}""#));
        let all: Vec<String> = shown.areas.iter().map(CellRange::to_string).collect();
        let all = all.join(" ");
        format!(r#"activeCell="{}"{id} sqref="{all}""#, view.active)
    };
    let bar = |key: &str, n: u32| match n {
        0 => String::new(),
        n => format!(r#" {key}="{n}""#),
    };
    if !frozen.is_none() {
        let pane = zcel_core::PaneId::of(frozen.cols > 0, frozen.rows > 0).file_name();
        let top_left = zcel_core::CellRef::new(
            view.top_left.row.max(frozen.rows),
            view.top_left.col.max(frozen.cols),
        );
        return format!(
            r#"<pane{}{} topLeftCell="{top_left}" activePane="{pane}" state="frozen"/><selection pane="{pane}" {selected}/>"#,
            bar("xSplit", frozen.cols - shown.frozen_from.col),
            bar("ySplit", frozen.rows - shown.frozen_from.row),
        );
    }
    if let Some(split) = &shown.split {
        let pane = zcel_core::PaneId::of(
            split.active.is_right() && split.cols > 0,
            split.active.is_bottom() && split.rows > 0,
        );
        let named = match pane {
            zcel_core::PaneId::TopLeft => String::new(),
            pane => format!(r#" pane="{}""#, pane.file_name()),
        };
        return format!(
            r#"<pane{}{} topLeftCell="{}"{}/><selection{named} {selected}/>"#,
            bar("xSplit", split.cols),
            bar("ySplit", split.rows),
            view.top_left,
            named.replace("pane=", "activePane="),
        );
    }
    // Excel leaves out a selection of A1, and showing the view then leaves
    // what is selected.
    format!("<selection {selected}/>")
}

/// The `<customSheetView>` for `shown`; colour filters add their formats
/// to `dxfs`.
fn sheet_view_xml(id: &str, shown: &SheetCustomView, dxfs: &mut Vec<String>) -> String {
    let mut tag = Tag {
        name: "customSheetView".to_owned(),
        attrs: Vec::new(),
    };
    tag.set("guid", id);
    if shown.zoom != 100 {
        tag.set("scale", shown.zoom.to_string());
    }
    for (is, usual, key) in [
        (shown.formulas, false, "showFormulas"),
        (shown.gridlines, true, "showGridLines"),
        (shown.headings, true, "showRowCol"),
        (shown.zeros, true, "zeroValues"),
    ] {
        if is != usual {
            tag.set(key, if is { "1" } else { "0" });
        }
    }
    for (key, value) in &shown.other {
        tag.set(key, escape(value));
    }
    let scrolled = match &shown.split {
        Some(split) if shown.frozen.is_none() => split.top_left,
        _ if !shown.frozen.is_none() => shown.frozen_from,
        _ => shown.view.top_left,
    };
    if scrolled != zcel_core::CellRef::new(0, 0) {
        tag.set("topLeftCell", scrolled.to_string());
    }
    match shown.visibility {
        SheetVisibility::Visible => {}
        SheetVisibility::Hidden => tag.set("state", "hidden"),
        SheetVisibility::VeryHidden => tag.set("state", "veryHidden"),
    }
    let mut inner = pane_xml(shown);
    if let Some(setup) = &shown.print {
        if setup.fit_to_page {
            tag.set("fitToPage", "1");
        }
        if !setup.print_area.is_empty() {
            tag.set("printArea", "1");
        }
        let elements: HashMap<_, _> = print::sheet_elements(setup).into_iter().collect();
        // The order the schema gives them here.
        for name in PRINT_ORDER {
            inner.extend(elements.get(name).into_iter().flatten().map(String::as_str));
        }
    }
    if let Some(hidden) = &shown.hidden {
        if !hidden.rows.is_empty() {
            tag.set("hiddenRows", "1");
        }
        if !hidden.cols.is_empty() {
            tag.set("hiddenColumns", "1");
        }
        if let Some(filter) = &hidden.filter {
            if !filter.columns.is_empty() {
                tag.set("filter", "1");
            }
            tag.set("showAutoFilter", "1");
            inner.push_str(&package::filter_xml(filter, true, dxfs));
        }
    }
    tag.to_xml(&inner)
}

/// The order of what prints in a view, which is not a sheet's.
const PRINT_ORDER: [&str; 6] = [
    "rowBreaks",
    "colBreaks",
    "pageMargins",
    "printOptions",
    "pageSetup",
    "headerFooter",
];

/// The custom views of the sheet `built`, saved into its file: with what
/// the page setup of each held in `orig` that the book does not model, the
/// printer's own settings (`r:id`) above all.
pub(crate) fn merge(orig: Option<&package::Child>, built: &Doc) -> Vec<String> {
    let docs = |views: Option<&package::Child>| -> Vec<Doc> {
        let views = views.map(|v| children(&v.xml)).unwrap_or_default();
        views.iter().filter_map(|v| Doc::parse(&v.xml)).collect()
    };
    let was = docs(orig);
    let now = docs(built.child("customSheetViews"));
    if now.is_empty() {
        return Vec::new();
    }
    let views: String = now
        .iter()
        .map(|view| {
            let id = view.root.get("guid");
            let print = view.child("pageSetup").is_some();
            let was = was.iter().find(|w| print && w.root.get("guid") == id);
            let Some(was) = was else {
                let inner: String = view.children.iter().map(|c| c.xml.as_str()).collect();
                return view.root.to_xml(&inner);
            };
            let of_print = |(name, _): &(&str, Vec<String>)| PRINT_ORDER.contains(name);
            let merged = print::merge_elements(was, view).into_iter();
            let replace = merged.filter(of_print).collect();
            view.root
                .to_xml(&merge_children(&view.children, &replace, &PRINT_ORDER).concat())
        })
        .collect();
    vec![format!("<customSheetViews>{views}</customSheetViews>")]
}

/// The hidden names of `sheet`, at `index` in tab order, for `shown`.
fn sheet_names(sheet: &str, index: usize, id: &str, shown: &SheetCustomView) -> Vec<String> {
    let mut kinds: Vec<(&str, Vec<CellRange>)> = Vec::new();
    if let Some(hidden) = &shown.hidden {
        let rows = hidden.rows.runs().map(rows_range).collect();
        kinds.push(("Rows", rows));
        let cols = hidden.cols.runs().map(cols_range).collect();
        kinds.push(("Cols", cols));
        let filter = hidden.filter.iter().map(|f| f.range).collect();
        kinds.push(("FilterData", filter));
    }
    if let Some(setup) = &shown.print {
        kinds.push(("PrintArea", setup.print_area.clone()));
        let titles = setup.title_cols.map(cols_range).into_iter();
        let titles = titles.chain(setup.title_rows.map(rows_range)).collect();
        kinds.push(("PrintTitles", titles));
    }
    let sheet = formula::quote_sheet_name(sheet);
    kinds
        .into_iter()
        .filter(|(_, ranges)| !ranges.is_empty())
        .map(|(kind, ranges)| {
            let refer: Vec<String> = ranges
                .into_iter()
                .map(|r| format!("{sheet}!{}", absolute_range(r)))
                .collect();
            format!(
                r#"<definedName name="{}" localSheetId="{index}" hidden="1">{}</definedName>"#,
                wvu_name(id, kind),
                quick_xml::escape::partial_escape(refer.join(",")),
            )
        })
        .collect()
}

/// The generated package with the book's custom views. The writer names
/// its sheet parts `sheetN.xml` and numbers its sheets in tab order.
pub(crate) fn with_custom_views(generated: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let views = book.custom_views();
    if views.is_empty() {
        return Ok(generated);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(&generated[..]))
        .map_err(|e| Error::Xlsx(e.to_string()))?;
    let mut read = |name: &str| -> Result<Doc, Error> {
        let mut text = String::new();
        zip.by_name(name)
            .ok()
            .and_then(|mut e| e.read_to_string(&mut text).ok())
            .and_then(|_| Doc::parse(&text))
            .ok_or_else(|| Error::Xlsx(format!("{name} could not be read")))
    };
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut replace = |name: &str, doc: &Doc, order: &[&str], new: Vec<(&str, Vec<String>)>| {
        let new: BTreeMap<&str, Vec<String>> = new.into_iter().collect();
        let body = merge_children(&doc.children, &new, order);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(name.to_owned(), xml.into_bytes());
    };
    let inner = |doc: &Doc, name: &str| -> Vec<String> {
        doc.child(name)
            .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
            .unwrap_or_default()
    };
    let workbook = read(package::WORKBOOK)?;
    let styles = read(package::STYLES)?;
    let mut dxfs = inner(&styles, "dxfs");
    let formats = dxfs.len();
    let mut names = inner(&workbook, "definedNames");
    let sheets = book.sheet_ids();
    for (index, &sheet) in sheets.iter().enumerate() {
        let mut xml = String::new();
        for view in views {
            if let Some(shown) = book.sheet_custom_view(sheet, &view.id) {
                xml.push_str(&sheet_view_xml(&view.id, shown, &mut dxfs));
                names.extend(sheet_names(book.sheet_name(sheet), index, &view.id, shown));
            }
        }
        if !xml.is_empty() {
            let part = format!("xl/worksheets/sheet{}.xml", index + 1);
            let xml = format!("<customSheetViews>{xml}</customSheetViews>");
            let new = vec![("customSheetViews", vec![xml])];
            replace(&part, &read(&part)?, WORKSHEET_ORDER, new);
        }
    }
    if dxfs.len() > formats {
        let xml = format!(r#"<dxfs count="{}">{}</dxfs>"#, dxfs.len(), dxfs.concat());
        let new = vec![("dxfs", vec![xml])];
        replace(package::STYLES, &styles, package::STYLES_ORDER, new);
    }
    let mut new = Vec::new();
    if !names.is_empty() {
        let xml = format!("<definedNames>{}</definedNames>", names.concat());
        new.push(("definedNames", vec![xml]));
    }
    let list: String = views
        .iter()
        .map(|view| {
            let mut tag = Tag {
                name: "customWorkbookView".to_owned(),
                attrs: Vec::new(),
            };
            tag.set("name", escape(&view.name));
            tag.set("guid", escape(&view.id));
            if !view.print {
                tag.set("includePrintSettings", "0");
            }
            if !view.hidden {
                tag.set("includeHiddenRowCol", "0");
            }
            for (key, value) in &view.other {
                tag.set(key, escape(value));
            }
            // The schema wants the window's size.
            for (key, usual) in [("windowWidth", "1920"), ("windowHeight", "1032")] {
                if tag.get(key).is_none() {
                    tag.set(key, usual);
                }
            }
            let front = view
                .active
                .and_then(|s| sheets.iter().position(|t| *t == s));
            tag.set("activeSheetId", (front.unwrap_or(0) + 1).to_string());
            tag.to_xml("")
        })
        .collect();
    let list = format!("<customWorkbookViews>{list}</customWorkbookViews>");
    new.push(("customWorkbookViews", vec![list]));
    replace(package::WORKBOOK, &workbook, WORKBOOK_ORDER, new);
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// The generated `<customWorkbookViews>`, `xml`, for a file whose sheets
/// have other numbers: `renumber` gives the file's for the generated.
pub(crate) fn renumbered(xml: &str, renumber: impl Fn(u32) -> Option<u32>) -> String {
    let views: String = children(xml)
        .iter()
        .filter_map(|c| {
            let (mut tag, inner) = split_element(&c.xml)?;
            let number = tag.get("activeSheetId").and_then(|a| a.parse().ok());
            if let Some(number) = number.and_then(&renumber) {
                tag.set("activeSheetId", number.to_string());
            }
            Some(tag.to_xml(inner))
        })
        .collect();
    format!("<customWorkbookViews>{views}</customWorkbookViews>")
}
