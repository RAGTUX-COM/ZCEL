//! Excel's numbered chart styles written into chart parts: the style
//! part (`cs:chartStyle`) beside a chart, and the formatting the style
//! gives every element of the chart part, as Excel writes them.
//!
//! What each style writes was asked of Excel 365 for Windows: it made
//! `chart-styles.xlsx` and `chart-kinds.xlsx`
//! (`tools/oracle/windows/make-chart-styles.ps1` and
//! `make-chart-kinds.ps1`), a chart of each kind zcel makes in each style
//! of its gallery, picked from the gallery, and zcel builds those files
//! in. Restyling a part takes from the chart of the same kind and style,
//! as Excel does when a style is picked: the chart space's fill, line and text, the title's, the plot
//! area's fill, the plots' labels, gaps and drop lines, each series'
//! shape, markers, labels (and a pie's slices), each axis' line, text,
//! ticks and gridlines and whether it shows, and the legend. Series take
//! the style's look in their palette's colours: Excel's chart writes the
//! default palette's accents, which are swapped for the tone the
//! chart's palette gives each series or slice. What the chart holds that
//! a style does not set (data, titles' text, scales, formats, trendlines,
//! error bars, a pie's first angle) stays. Excel reads the style back
//! (`ChartStyle`) only from a part formatted so, with the style part
//! beside it.

use std::io::{Cursor, Read};
use std::sync::OnceLock;

use zcel_core::chart::palette::Tone;
use zcel_core::chart::styles::Gallery;
use zcel_core::chart::{Chart, ChartForm, ChartType, PlotKind};

use super::super::{Child, Doc, Rels, children, local, rels_part, split_element};
use super::{child, declared, namespaces, rebuilt};

/// The relationship and content type of a chart's style part.
pub(crate) const STYLE_REL: &str =
    "http://schemas.microsoft.com/office/2011/relationships/chartStyle";
pub(crate) const STYLE_TYPE: &str = "application/vnd.ms-office.chartstyle+xml";

/// Excel's charts of the plain kinds in each style, from
/// `make-chart-styles.ps1`, and of the others, from
/// `make-chart-kinds.ps1`.
static PLAIN: &[u8] = include_bytes!("chart-styles.xlsx");
static OTHERS: &[u8] = include_bytes!("chart-kinds.xlsx");
/// And those in three dimensions, each in the one style Excel makes it in,
/// from `make-chart-3d.ps1`.
static SOLID: &[u8] = include_bytes!("chart-3d.xlsx");

/// A chart Excel made in a style: its gallery, the style's number, its
/// chart part and its style part.
struct Template {
    /// `None` for a surface chart, and one in three dimensions, which have
    /// none here: `form` tells those apart.
    gallery: Option<Gallery>,
    form: Option<ChartForm>,
    id: u32,
    /// The kinds of its plots, by their elements' names.
    plots: Vec<String>,
    chart: Doc,
    style: String,
}

/// The style Excel makes a surface chart in. It writes no style part
/// for one, so a chart zcel reads has none: this is only its look.
pub(super) const SURFACE: u32 = 307;

/// Which of the files.
#[derive(Clone, Copy)]
enum File {
    Plain,
    Others,
    Solid,
}

/// The charts of one of the files, read when first wanted.
fn templates(file: File) -> &'static [Template] {
    static OF_PLAIN: OnceLock<Vec<Template>> = OnceLock::new();
    static OF_OTHERS: OnceLock<Vec<Template>> = OnceLock::new();
    static OF_SOLID: OnceLock<Vec<Template>> = OnceLock::new();
    let (cell, bytes) = match file {
        File::Plain => (&OF_PLAIN, PLAIN),
        File::Others => (&OF_OTHERS, OTHERS),
        File::Solid => (&OF_SOLID, SOLID),
    };
    cell.get_or_init(|| read_templates(bytes).unwrap_or_default())
}

/// The file the charts of `gallery` are in.
fn file(gallery: Gallery) -> File {
    let plain = matches!(
        gallery,
        Gallery::Column
            | Gallery::Bar
            | Gallery::Line
            | Gallery::Pie
            | Gallery::Scatter
            | Gallery::Area
    );
    if plain { File::Plain } else { File::Others }
}

/// What tells charts without a gallery here apart.
fn form(chart: &Chart) -> Option<ChartForm> {
    let own = chart.view.is_some() || chart.chart_type() == Some(ChartType::Surface);
    chart.form().filter(|_| own)
}

fn read_templates(bytes: &[u8]) -> Option<Vec<Template>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut text = |name: &str| -> Option<String> {
        let mut out = String::new();
        zip.by_name(name).ok()?.read_to_string(&mut out).ok()?;
        Some(out)
    };
    let mut out = Vec::new();
    for n in 1.. {
        let name = format!("xl/charts/chart{n}.xml");
        let Some(xml) = text(&name) else {
            break;
        };
        let chart = crate::charts::read(&xml, zcel_core::chart::OFFICE_ACCENTS)?;
        let doc = Doc::parse(&xml)?;
        let gallery = Gallery::of(&chart);
        let form = form(&chart);
        let surface = chart.chart_type() == Some(ChartType::Surface);
        let style = if gallery.is_some() || (form.is_some() && !surface) {
            let rels = Rels::parse(&text(&rels_part(&name))?)?;
            let rel = rels.all().into_iter().find(|r| r.kind == STYLE_REL)?;
            text(&rel.part("xl/charts"))?
        } else if surface && !out.iter().any(|t: &Template| t.form == form) {
            // Excel gives a surface chart no style part; the first of each
            // form is in the style it makes one in.
            String::new()
        } else {
            continue;
        };
        let plots = find(&doc.children, "chart")
            .and_then(|c| find(&children(&c.xml), "plotArea").map(|a| children(&a.xml)))?
            .iter()
            .map(|k| local(&k.name).to_owned())
            .filter(|name| name.ends_with("Chart"))
            .collect();
        out.push(Template {
            gallery,
            form,
            id: match style.is_empty() {
                false => style_id(&style)?,
                true => SURFACE,
            },
            plots,
            chart: doc,
            style,
        });
    }
    Some(out)
}

/// Excel's chart of `chart`'s gallery in style `id`; of a combination,
/// the one with the most of its kinds of plot.
fn template(chart: &Chart, id: u32) -> Option<&'static Template> {
    let gallery = Gallery::of(chart);
    let form = form(chart);
    if gallery.is_none() && form.is_none() {
        return None;
    }
    let has = |name: &str| {
        chart.plots.iter().any(|p| match &p.kind {
            PlotKind::Area { .. } => name == "areaChart",
            PlotKind::Bar { .. } => name == "barChart",
            PlotKind::Line { .. } => name == "lineChart",
            _ => false,
        })
    };
    let from = match gallery {
        _ if chart.view.is_some() => File::Solid,
        Some(gallery) => file(gallery),
        None => File::Others,
    };
    templates(from)
        .iter()
        .filter(|t| t.gallery == gallery && t.id == id && t.form == form)
        .max_by_key(|t| t.plots.iter().filter(|name| has(name)).count())
}

/// The number a style part (`cs:chartStyle`) gives its style.
pub(crate) fn style_id(xml: &str) -> Option<u32> {
    Doc::parse(xml)?.root.get("id")?.parse().ok()
}

/// Excel's style part for style `id`, as it writes it.
pub(crate) fn style_part(id: u32) -> Option<&'static str> {
    [File::Plain, File::Others, File::Solid]
        .into_iter()
        .flat_map(templates)
        .find(|t| t.id == id && !t.style.is_empty())
        .map(|t| t.style.as_str())
}

/// Excel's charts of the kinds it brought in 2016, one of each, from
/// `make-chart-ex.ps1`.
static EXTENDED: &[u8] = include_bytes!("chart-ex.xlsx");

/// The number and the part of the style Excel makes a chart of one of
/// the extended kinds in; `None` for the other kinds.
pub(crate) fn extended_style(chart: &Chart) -> Option<(u32, &'static str)> {
    static PARTS: OnceLock<Vec<(u32, String)>> = OnceLock::new();
    let PlotKind::Extended(kind) = &chart.plots.first()?.kind else {
        return None;
    };
    let parts = PARTS.get_or_init(|| {
        let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(EXTENDED)) else {
            return Vec::new();
        };
        (1..)
            .map_while(|n| {
                let mut xml = String::new();
                let mut part = zip.by_name(&format!("xl/charts/style{n}.xml")).ok()?;
                part.read_to_string(&mut xml).ok()?;
                Some((style_id(&xml)?, xml))
            })
            .collect()
    });
    let id = kind.style();
    let (_, xml) = parts.iter().find(|(n, _)| *n == id)?;
    Some((id, xml))
}

/// Whether zcel can write `chart` in style `id`.
pub(crate) fn has_style(chart: &Chart, id: u32) -> bool {
    template(chart, id).is_some()
}

// ---- The order of elements, as the schema has them -------------------------

pub(super) const CHART_SPACE: &[&str] = &[
    "date1904",
    "lang",
    "roundedCorners",
    "AlternateContent",
    "style",
    "clrMapOvr",
    "pivotSource",
    "protection",
    "chart",
    "spPr",
    "txPr",
    "externalData",
    "printSettings",
    "userShapes",
    "extLst",
];
const CHART: &[&str] = &[
    "title",
    "autoTitleDeleted",
    "pivotFmts",
    "view3D",
    "floor",
    "sideWall",
    "backWall",
    "plotArea",
    "legend",
    "plotVisOnly",
    "dispBlanksAs",
    "showDLblsOverMax",
    "extLst",
];
pub(super) const TITLE: &[&str] = &["tx", "layout", "overlay", "spPr", "txPr", "extLst"];
/// `*` stands for any name ending in what follows it.
pub(super) const PLOT_AREA: &[&str] = &["layout", "*Chart", "*Ax", "dTable", "spPr", "extLst"];
/// Every plot's, merged: no plot has two of these in another order.
const PLOT: &[&str] = &[
    "barDir",
    "scatterStyle",
    "radarStyle",
    "wireframe",
    "grouping",
    "varyColors",
    "ser",
    "dLbls",
    "dropLines",
    "hiLowLines",
    "upDownBars",
    "gapWidth",
    "overlap",
    "serLines",
    "marker",
    "smooth",
    "firstSliceAng",
    "holeSize",
    "bubble3D",
    "bubbleScale",
    "showNegBubbles",
    "sizeRepresents",
    "bandFmts",
    "axId",
    "extLst",
];
/// Every series', merged likewise.
pub(super) const SERIES: &[&str] = &[
    "idx",
    "order",
    "tx",
    "spPr",
    "invertIfNegative",
    "pictureOptions",
    "marker",
    "explosion",
    "dPt",
    "dLbls",
    "trendline",
    "errBars",
    "cat",
    "val",
    "xVal",
    "yVal",
    "bubbleSize",
    "bubble3D",
    "shape",
    "smooth",
    "extLst",
];
pub(super) const AXIS: &[&str] = &[
    "axId",
    "scaling",
    "delete",
    "axPos",
    "majorGridlines",
    "minorGridlines",
    "title",
    "numFmt",
    "majorTickMark",
    "minorTickMark",
    "tickLblPos",
    "spPr",
    "txPr",
    "crossAx",
    "crosses",
    "crossesAt",
    "crossBetween",
    "auto",
    "lblAlgn",
    "lblOffset",
    "tickLblSkip",
    "tickMarkSkip",
    "baseTimeUnit",
    "majorUnit",
    "majorTimeUnit",
    "minorUnit",
    "minorTimeUnit",
    "dispUnits",
    "noMultiLvlLbl",
    "extLst",
];
pub(super) const LABELS: &[&str] = &[
    "dLbl",
    "delete",
    "numFmt",
    "spPr",
    "txPr",
    "dLblPos",
    "showLegendKey",
    "showVal",
    "showCatName",
    "showSerName",
    "showPercent",
    "showBubbleSize",
    "separator",
    "showLeaderLines",
    "leaderLines",
    "extLst",
];
pub(super) const LEGEND: &[&str] = &[
    "legendPos",
    "legendEntry",
    "layout",
    "overlay",
    "spPr",
    "txPr",
    "extLst",
];

fn rank(order: &[&str], name: &str) -> usize {
    order
        .iter()
        .position(|o| match o.strip_prefix('*') {
            Some(end) => name.ends_with(end),
            None => *o == name,
        })
        .unwrap_or(order.len())
}

fn find<'a>(kids: &'a [Child], name: &str) -> Option<&'a Child> {
    kids.iter().find(|k| local(&k.name) == name)
}

fn position(kids: &[Child], name: &str) -> Option<usize> {
    kids.iter().position(|k| local(&k.name) == name)
}

/// `kids` with their elements named in `names` made `from`'s (taken out
/// where `from` has none), each put where `order` has it.
pub(super) fn put(
    kids: &mut Vec<Child>,
    names: &[&str],
    from: &[Child],
    order: &[&str],
    decls: &str,
) {
    for name in names {
        kids.retain(|k| local(&k.name) != *name);
        let rank_of = rank(order, name);
        for k in from.iter().filter(|k| local(&k.name) == *name) {
            let at = kids
                .iter()
                .position(|o| rank(order, local(&o.name)) > rank_of)
                .unwrap_or(kids.len());
            kids.insert(at, child(&k.name, declared(&k.xml, decls)));
        }
    }
}

/// What a style shows rather than how it looks: written as the style has
/// them only when the style is given ([`restyle`]'s `whole`), else
/// formatted as the style's where the part and the style both have them
/// and otherwise left as the part has them.
const SHOWN: [&str; 9] = [
    "holeSize",
    "dLbls",
    "dropLines",
    "hiLowLines",
    "upDownBars",
    "delete",
    "majorGridlines",
    "minorGridlines",
    "legendPos",
];

/// [`put`], with what [`SHOWN`] names left as `kids` have it unless
/// `whole`, or only formatted when both have it.
fn put_look(
    kids: &mut Vec<Child>,
    names: &[&str],
    from: &[Child],
    order: &[&str],
    decls: &str,
    whole: bool,
) {
    for name in names {
        // Labels shown stay, in the style's look.
        if !whole && *name == "dLbls" {
            match (position(kids, name), find(from, name)) {
                (Some(i), Some(theirs))
                    if !(shows_nothing(&kids[i].xml) && shows_nothing(&theirs.xml)) =>
                {
                    let mut parts = children(&kids[i].xml);
                    put(
                        &mut parts,
                        &["spPr", "txPr"],
                        &children(&theirs.xml),
                        LABELS,
                        decls,
                    );
                    if let Some(xml) = rebuilt(&kids[i].xml, &parts) {
                        kids[i].xml = xml;
                    }
                }
                // Labels that show nothing, as Excel writes on a plot.
                (_, Some(theirs)) if shows_nothing(&theirs.xml) => {
                    put(kids, &[name], from, order, decls);
                }
                _ => {}
            }
            continue;
        }
        let shown = SHOWN.contains(name);
        let keep = matches!(*name, "delete" | "legendPos" | "holeSize");
        if !whole && shown && (keep || position(kids, name).is_none() || find(from, name).is_none())
        {
            continue;
        }
        put(kids, &[name], from, order, decls);
    }
}

/// Whether data labels (`dLbls`) show none of what labels can show.
fn shows_nothing(xml: &str) -> bool {
    children(xml).iter().all(|k| {
        let name = local(&k.name);
        !name.starts_with("show")
            || name == "showLeaderLines"
            || val_of(&k.xml).as_deref() != Some("1")
    })
}

/// `xml` with every `accent{from}` scheme colour in it made `tone`, the
/// changes it had (a style's shade or transparency) kept after the
/// tone's own.
fn recolored(xml: &str, from: u32, tone: &Tone) -> String {
    let needle = format!(r#"<a:schemeClr val="accent{from}""#);
    let full = tone.xml();
    let (open, changes) = match full.strip_suffix("</a:schemeClr>") {
        Some(rest) => match rest.find('>') {
            Some(i) => (&rest[..=i], &rest[i + 1..]),
            None => (rest, ""),
        },
        None => (full.trim_end_matches("/>"), ""),
    };
    let open = open.trim_end_matches('>');
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(at) = rest.find(&needle) {
        out.push_str(&rest[..at]);
        let after = &rest[at + needle.len()..];
        if let Some(tail) = after.strip_prefix("/>") {
            out.push_str(&full);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix('>') {
            out.push_str(open);
            out.push('>');
            out.push_str(changes);
            rest = tail;
        } else {
            out.push_str(&needle);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn val_of(xml: &str) -> Option<String> {
    super::val_of(xml)
}

/// How many points a series' values have, by their cache.
fn point_count(series: &[Child]) -> Option<u32> {
    let values = find(series, "val").or_else(|| find(series, "yVal"))?;
    let at = values.xml.find("ptCount val=\"")? + "ptCount val=\"".len();
    let len = values.xml[at..].find('"')?;
    values.xml[at..at + len].parse().ok()
}

/// A title's look made the style's: its overlay, fill and text, and the
/// paragraphs of text written in it.
pub(super) fn restyle_title(title: &str, from: &[Child], decls: &str) -> Option<String> {
    let mut kids = children(title);
    put(&mut kids, &["overlay", "spPr", "txPr"], from, TITLE, decls);
    // Text written in the title has the style's body and paragraph look.
    let look = find(from, "txPr").map(|t| children(&t.xml));
    if let (Some(look), Some(tx)) = (look, position(&kids, "tx")) {
        let body = find(&look, "bodyPr");
        let para = find(&look, "p").and_then(|p| find(&children(&p.xml), "pPr").cloned());
        let mut tx_kids = children(&kids[tx].xml);
        if let Some(rich) = position(&tx_kids, "rich") {
            let mut parts = children(&tx_kids[rich].xml);
            for part in parts.iter_mut() {
                match local(&part.name) {
                    "bodyPr" => {
                        if let Some(body) = body {
                            *part = child(&body.name, declared(&body.xml, decls));
                        }
                    }
                    "p" => {
                        let Some(para) = &para else { continue };
                        let mut p = children(&part.xml);
                        p.retain(|k| local(&k.name) != "pPr");
                        p.insert(0, child(&para.name, declared(&para.xml, decls)));
                        part.xml = rebuilt(&part.xml, &p)?;
                    }
                    _ => {}
                }
            }
            tx_kids[rich].xml = rebuilt(&tx_kids[rich].xml, &parts)?;
            kids[tx].xml = rebuilt(&kids[tx].xml, &tx_kids)?;
        }
    }
    rebuilt(title, &kids)
}

/// Whether a series' `marker` marks its points.
fn marks(marker: &str) -> bool {
    find(&children(marker), "symbol")
        .and_then(|s| val_of(&s.xml))
        .is_some_and(|symbol| symbol != "none")
}

/// A series of index `index` given the look of `from`, Excel's series of
/// index `from_index` in the style, in the colours `chart` gives it.
fn restyle_series(
    xml: &str,
    from: &[Child],
    from_index: u32,
    chart: &Chart,
    pie: bool,
    decls: &str,
    whole: bool,
) -> Option<String> {
    let mut kids = children(xml);
    let index: u32 = find(&kids, "idx")
        .and_then(|k| val_of(&k.xml))
        .and_then(|v| v.parse().ok())?;
    let tone = chart.automatic_tone(index);
    let mut look: Vec<Child> = from
        .iter()
        .filter(|k| local(&k.name) != "dPt")
        .map(|k| child(&k.name, recolored(&k.xml, from_index % 6 + 1, &tone)))
        .collect();
    if pie {
        // Each slice in the palette's colour for it, in the look of the
        // style's slice of the same place in its round.
        let slices: Vec<&Child> = from.iter().filter(|k| local(&k.name) == "dPt").collect();
        let count = point_count(&kids).unwrap_or(slices.len() as u32);
        if !slices.is_empty() {
            for p in 0..count {
                let n = (p as usize) % slices.len();
                let tone = chart.automatic_point_tone(p, count);
                let mut parts = children(&slices[n].xml);
                parts.retain(|k| local(&k.name) != "extLst");
                for part in parts.iter_mut() {
                    if local(&part.name) == "idx" {
                        part.xml = super::with_val(&part.xml, &p.to_string());
                    }
                }
                let slice = rebuilt(&slices[n].xml, &parts)?;
                look.push(child(
                    &slices[n].name,
                    recolored(&slice, n as u32 + 1, &tone),
                ));
            }
        }
    }
    // Points a style picked marks or does not are; one kept follows what
    // the chart has.
    if !whole
        && let (Some(own), Some(theirs)) = (find(&kids, "marker"), find(&look, "marker"))
        && marks(&own.xml) != marks(&theirs.xml)
    {
        look.retain(|k| local(&k.name) != "marker");
        look.push(own.clone());
    }
    let names: &[&str] = if pie {
        &["spPr", "explosion", "dPt", "dLbls"]
    } else {
        &["spPr", "invertIfNegative", "marker", "dPt", "dLbls"]
    };
    put_look(&mut kids, names, &look, SERIES, decls, whole);
    rebuilt(xml, &kids)
}

/// `xml`, a chart part showing `chart`, formatted throughout in style
/// `id` as Excel formats a chart of its kind given that style; `None` if
/// zcel has no such style for the chart's kind or the part cannot be
/// read. `whole` when the style is given to the chart: it then also shows
/// what the style shows ([`SHOWN`], the legend); else (a chart written
/// afresh or of a new kind in the style it has) what shows stays.
pub(crate) fn restyle(xml: &str, chart: &Chart, id: u32, whole: bool) -> Option<String> {
    let template = template(chart, id)?;
    let excel = &template.chart;
    let decls = namespaces(xml);
    let decls = decls.as_str();
    let mut doc = Doc::parse(xml)?;
    put(
        &mut doc.children,
        &["AlternateContent", "style", "spPr", "txPr"],
        &excel.children,
        CHART_SPACE,
        decls,
    );
    let at = position(&doc.children, "chart")?;
    let mut kids = children(&doc.children[at].xml);
    let theirs = children(&find(&excel.children, "chart")?.xml);

    if let (Some(i), Some(title)) = (position(&kids, "title"), find(&theirs, "title")) {
        kids[i].xml = restyle_title(&kids[i].xml, &children(&title.xml), decls)?;
    }

    let mut area = children(&kids[position(&kids, "plotArea")?].xml);
    let their_area = children(&find(&theirs, "plotArea")?.xml);
    put(&mut area, &["spPr"], &their_area, PLOT_AREA, decls);
    if super::is_surface(chart) || chart.view.is_some() {
        let walls = ["floor", "sideWall", "backWall"];
        put(&mut kids, &walls, &theirs, CHART, decls);
    }
    let pie = chart
        .plots
        .first()
        .is_some_and(|p| matches!(p.kind, PlotKind::Pie { .. }));
    for plot in area
        .iter_mut()
        .filter(|k| local(&k.name).ends_with("Chart"))
    {
        let Some(their_plot) = find(&their_area, local(&plot.name)) else {
            continue;
        };
        let their_plot = children(&their_plot.xml);
        let mut parts = children(&plot.xml);
        put_look(
            &mut parts,
            &[
                "scatterStyle",
                "dLbls",
                "dropLines",
                "hiLowLines",
                "upDownBars",
                "gapWidth",
                "overlap",
                "marker",
                "smooth",
                "holeSize",
                "bandFmts",
            ],
            &their_plot,
            PLOT,
            decls,
            whole,
        );
        let lines = ["dropLines", "hiLowLines", "upDownBars", "serLines"];
        super::looks::dress(&mut parts, &lines, decls);
        let their_series: Vec<Vec<Child>> = their_plot
            .iter()
            .filter(|k| local(&k.name) == "ser")
            .map(|k| children(&k.xml))
            .collect();
        if !their_series.is_empty() {
            for (place, part) in parts
                .iter_mut()
                .filter(|k| local(&k.name) == "ser")
                .enumerate()
            {
                let index: u32 = find(&children(&part.xml), "idx")
                    .and_then(|k| val_of(&k.xml))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                // By its colour, or in a combination, whose plots have
                // series further on, by its place in the plot.
                let from = if template.plots.len() > 1 {
                    place
                } else {
                    index as usize
                } % their_series.len();
                let from_index = find(&their_series[from], "idx")
                    .and_then(|k| val_of(&k.xml))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(from as u32);
                part.xml = restyle_series(
                    &part.xml,
                    &their_series[from],
                    from_index,
                    chart,
                    pie,
                    decls,
                    whole,
                )?;
            }
        }
        plot.xml = rebuilt(&plot.xml, &parts)?;
    }
    // Each axis as Excel's on the same side: the first there as its first,
    // the secondary one as its second, which is not shown.
    let side = |axis: &Child| {
        let pos = find(&children(&axis.xml), "axPos").and_then(|p| val_of(&p.xml));
        (local(&axis.name).to_owned(), pos)
    };
    let their_axes: Vec<&Child> = their_area
        .iter()
        .filter(|k| local(&k.name).ends_with("Ax"))
        .collect();
    let mut seen: Vec<(String, Option<String>)> = Vec::new();
    for axis in area.iter_mut().filter(|k| local(&k.name).ends_with("Ax")) {
        let place = side(axis);
        let nth = seen.iter().filter(|s| **s == place).count();
        seen.push(place.clone());
        let Some(theirs) = their_axes.iter().filter(|t| side(t) == place).nth(nth) else {
            continue;
        };
        let mut parts = children(&axis.xml);
        // A format of the axis' own stays; without one, the style's.
        if position(&parts, "numFmt").is_none() {
            put(&mut parts, &["numFmt"], &children(&theirs.xml), AXIS, decls);
        }
        put_look(
            &mut parts,
            &[
                "delete",
                "majorGridlines",
                "minorGridlines",
                "majorTickMark",
                "minorTickMark",
                "tickLblPos",
                "spPr",
                "txPr",
            ],
            &children(&theirs.xml),
            AXIS,
            decls,
            whole,
        );
        super::looks::dress(&mut parts, &["majorGridlines", "minorGridlines"], decls);
        axis.xml = rebuilt(&axis.xml, &parts)?;
    }
    super::looks::dress(&mut area, &["dTable"], decls);
    let area_at = position(&kids, "plotArea")?;
    kids[area_at].xml = rebuilt(&kids[area_at].xml, &area)?;

    // The legend as the style has it: where, how it looks, or none.
    match (position(&kids, "legend"), find(&theirs, "legend")) {
        (Some(i), Some(legend)) => {
            let mut parts = children(&kids[i].xml);
            put_look(
                &mut parts,
                &["legendPos", "overlay", "spPr", "txPr"],
                &children(&legend.xml),
                LEGEND,
                decls,
                whole,
            );
            kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
        }
        (None, Some(_)) | (Some(_), None) if whole => {
            put(&mut kids, &["legend"], &theirs, CHART, decls);
        }
        _ => {}
    }
    // What the style has no look for: a legend on a chart whose kind Excel
    // makes without one.
    super::looks::dress(&mut kids, &["legend"], decls);
    put(&mut kids, &["showDLblsOverMax"], &theirs, CHART, decls);
    doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;
    let out = doc.to_xml();
    split_element(&out)?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excels_charts_give_each_gallery_its_styles() {
        let mut want = Vec::new();
        for gallery in Gallery::ALL {
            want.extend(gallery.styles().iter().map(|id| (gallery, *id)));
        }
        for (gallery, id) in &want {
            let made = templates(file(*gallery))
                .iter()
                .filter(|t| t.gallery == Some(*gallery) && t.id == *id)
                .count();
            // A combination is of columns with a line, and with an area.
            let wanted = if *gallery == Gallery::Combo { 2 } else { 1 };
            assert_eq!(made, wanted, "{gallery:?} {id}");
        }
        for (_, id) in want {
            let part = style_part(id).unwrap();
            assert_eq!(style_id(part), Some(id));
            assert!(part.contains("cs:chartStyle"));
        }
    }

    #[test]
    fn a_style_recolours_its_series_in_the_tone_the_palette_gives_them() {
        use zcel_core::chart::palette::{Scheme, Tone};
        let tone = Tone {
            lum_mod: Some(60_000),
            ..Tone::plain(Scheme::Accent(2))
        };
        let xml = r#"<a:solidFill><a:schemeClr val="accent1"><a:alpha val="85000"/></a:schemeClr></a:solidFill><a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln><a:schemeClr val="accent10"/>"#;
        assert_eq!(
            recolored(xml, 1, &tone),
            r#"<a:solidFill><a:schemeClr val="accent3"><a:lumMod val="60000"/><a:alpha val="85000"/></a:schemeClr></a:solidFill><a:ln><a:solidFill><a:schemeClr val="accent3"><a:lumMod val="60000"/></a:schemeClr></a:solidFill></a:ln><a:schemeClr val="accent10"/>"#
        );
        let plain = Tone::plain(Scheme::Accent(1));
        assert_eq!(
            recolored(
                r#"<a:schemeClr val="accent1"><a:shade val="76000"/></a:schemeClr>"#,
                1,
                &plain
            ),
            r#"<a:schemeClr val="accent2"><a:shade val="76000"/></a:schemeClr>"#
        );
    }
}
