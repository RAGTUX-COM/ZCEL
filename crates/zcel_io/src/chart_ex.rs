//! The parts Excel 2016 brought for its newer kinds of chart
//! (`cx:chartSpace`: waterfall, funnel, histogram, Pareto, box and
//! whisker, treemap, sunburst), read into what zcel draws and written.
//!
//! Excel keeps what such a chart reads in hidden names of the workbook
//! (`_xlchart.v1.0`), the part naming those; it reads plain references as
//! well, which are what zcel writes. A chart that says what its part says
//! leaves the part as it is. One that was changed has the part written
//! again, the elements zcel does not read (text, lines, fills and
//! extensions) carried over from the old one.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use zcel_core::chart::{
    AxisOptions, Bins, BoxOptions, Chart, DataLabels, Datum, Extended, LabelPos, LegendPos,
    ParentLabels, Plot, PlotKind, Series, Source, TickMark, by_point, of_point,
};
use zcel_core::{Book, SheetId};

use crate::charts::{BLANKS, Node, literal};
use crate::package::{Child, Doc, Tag, children, escape, inner_text, local, split_element};

pub(crate) const CX_NS: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What the workbook's names of the kind Excel gives these charts read.
pub(crate) type Names = HashMap<String, String>;

/// The names Excel made for charts, of the `definedNames` of `workbook`.
pub(crate) fn names(workbook: &Doc) -> Names {
    workbook
        .children_named("definedNames")
        .flat_map(|names| children(&names.xml))
        .filter_map(|name| {
            let called = Tag::parse(&name.xml)?.get("name")?;
            called
                .starts_with("_xlchart.")
                .then(|| (called, inner_text(&name.xml)))
        })
        .collect()
}

/// A number written in an attribute, `auto` being none.
fn number(node: &Node, key: &str) -> Option<f64> {
    node.attr(key)?.parse().ok().filter(|n: &f64| n.is_finite())
}

fn yes(node: &Node, key: &str) -> bool {
    matches!(node.attr(key), Some("1" | "true"))
}

/// The chart an extended chart part describes. `None` if it is none zcel
/// can read.
pub(crate) fn read(xml: &str, accents: [u32; 6], names: &Names) -> Option<Chart> {
    read_within(xml, accents, names, &Cell::new(BLANKS))
}

/// [`read`] with room for so many more points with nothing in them.
pub(crate) fn read_within(
    xml: &str,
    accents: [u32; 6],
    names: &Names,
    blanks: &Cell<usize>,
) -> Option<Chart> {
    let mut root = Node::parse(xml)?;
    root.limit_points(blanks);
    let space = root.child("chartSpace")?;
    let part = space.child("chart")?;
    let area = part.child("plotArea")?;
    let region = area.child("plotAreaRegion")?;
    let formula = |f: &Node| -> Source {
        let text = f.text.trim();
        let mut source = Source::reading(names.get(text).map_or(text, String::as_str));
        source.slot = Some(f.slot());
        source
    };
    let written = |node: &Node| -> Option<Source> {
        let tx = node.child("tx")?;
        if let Some(f) = tx.at(&["txData", "f"]) {
            let mut source = formula(f);
            if let Some(v) = tx.at(&["txData", "v"]) {
                source.cached = literal(&v.text).cached;
            }
            return Some(source);
        }
        let text = match tx.at(&["txData", "v"]) {
            Some(v) => v.text.clone(),
            None => tx.rich_text(),
        };
        (!text.is_empty()).then(|| Source::text(text))
    };
    // A dimension of the data: its formula, with what the file cached. A
    // file can claim any place for its points, and have any number of these.
    let room = crate::charts::Room::new();
    let dimension = |data: &Node, kinds: &[&str]| -> Option<Source> {
        let dim = data.children.iter().find(|d| {
            matches!(d.name.as_str(), "strDim" | "numDim")
                && d.attr("type").is_some_and(|t| kinds.contains(&t))
        })?;
        let mut source = dim.child("f").map(formula).unwrap_or_default();
        // The innermost level is the first.
        if let Some(level) = dim.child("lvl") {
            source.format = level.attr("formatCode").map(str::to_owned);
            for pt in level.all("pt") {
                let Some(at) = pt.attr("idx").and_then(|i| i.parse::<usize>().ok()) else {
                    continue;
                };
                let value = match pt.text.trim().parse::<f64>() {
                    Ok(n) if dim.name == "numDim" => Datum::Number(n),
                    _ => Datum::Text(pt.text.clone()),
                };
                room.put(&mut source.cached, at, value);
            }
        }
        Some(source)
    };
    let data = |series: &Node| -> Option<&Node> {
        let id = series.val("dataId")?;
        space
            .child("chartData")?
            .all("data")
            .find(|d| d.attr("id") == Some(id))
    };
    let drawn: Vec<&Node> = region
        .all("series")
        .filter(|s| s.attr("layoutId") != Some("paretoLine"))
        .collect();
    let pareto = region
        .all("series")
        .any(|s| s.attr("layoutId") == Some("paretoLine") && !yes(s, "hidden"));
    let first = drawn.first()?;
    let layout = first.child("layoutPr");
    let shows = |key: &str, default: bool| {
        layout
            .and_then(|l| l.child("visibility"))
            .and_then(|v| v.attr(key))
            .map_or(default, |v| matches!(v, "1" | "true"))
    };
    let kind = match first.attr("layoutId")? {
        "waterfall" => Extended::Waterfall {
            totals: layout
                .and_then(|l| l.child("subtotals"))
                .into_iter()
                .flat_map(|s| s.all("idx"))
                .filter_map(|i| i.attr("val")?.parse().ok())
                .collect(),
            connectors: shows("connectorLines", true),
        },
        "funnel" => Extended::Funnel,
        "clusteredColumn" => Extended::Histogram {
            bins: {
                let binning = layout.and_then(|l| l.child("binning"));
                // Excel writes the size and the count as elements with a
                // `val`, where the schema has their text.
                let set = |name: &str| -> Option<f64> {
                    let node = binning?.child(name)?;
                    number(node, "val").or_else(|| node.text.trim().parse().ok())
                };
                Bins {
                    by_category: binning.is_none(),
                    width: set("binSize"),
                    count: set("binCount").map(|c| c.clamp(0., 1e6) as u32),
                    underflow: binning.and_then(|b| number(b, "underflow")),
                    overflow: binning.and_then(|b| number(b, "overflow")),
                    closed_left: binning.and_then(|b| b.attr("intervalClosed")) == Some("l"),
                }
            },
            pareto,
        },
        "boxWhisker" => Extended::BoxWhisker(BoxOptions {
            inclusive: layout
                .and_then(|l| l.child("statistics"))
                .and_then(|s| s.attr("quartileMethod"))
                == Some("inclusive"),
            mean_line: shows("meanLine", false),
            mean_marker: shows("meanMarker", true),
            inner_points: shows("nonoutliers", false),
            outliers: shows("outliers", true),
        }),
        "treemap" => Extended::Treemap {
            parents: match layout
                .and_then(|l| l.child("parentLabelLayout"))
                .and_then(|p| p.attr("val"))
            {
                Some("none") => ParentLabels::None,
                Some("banner") => ParentLabels::Banner,
                _ => ParentLabels::Overlapping,
            },
        },
        "sunburst" => Extended::Sunburst,
        other => return Some(unknown(other, accents)),
    };
    let fill = |node: &Node| {
        node.at(&["spPr", "solidFill"])
            .and_then(|f| crate::chart_look::shade(f, &accents))
            .map(|s| s.rgb)
    };
    let series = drawn
        .iter()
        .enumerate()
        .map(|(n, node)| {
            let data = data(node);
            let mut series = Series {
                index: n as u32,
                name: written(node),
                categories: data.and_then(|d| dimension(d, &["cat"])),
                values: data.and_then(|d| dimension(d, &["val", "size"])),
                fill: fill(node),
                point_fills: by_point(
                    node.all("dataPt")
                        .filter_map(|p| Some((p.attr("idx")?.parse().ok()?, fill(p)?)))
                        .collect(),
                ),
                ..Series::default()
            };
            series.set_labels(node.child("dataLabels").map(labels));
            series
        })
        .collect();
    let gap = |node: &Node| {
        let gap = number(node.child("catScaling")?, "gapWidth")? as f32;
        ((gap - kind.gap()).abs() > 1e-3).then_some(gap)
    };
    let axis = |node: &Node| {
        let scale = node.child("valScaling");
        let bound = |key: &str| scale.and_then(|s| number(s, key));
        AxisOptions {
            title: node
                .child("title")
                .map(|t| written(t).unwrap_or_else(|| Source::text("Axis Title"))),
            deleted: yes(node, "hidden") || node.child("tickLabels").is_none(),
            min: bound("min"),
            max: bound("max"),
            major_unit: bound("majorUnit"),
            gridlines: node.child("majorGridlines").is_some(),
            minor_gridlines: node.child("minorGridlines").is_some(),
            ticks: node
                .child("majorTickMarks")
                .and_then(|t| match t.attr("type") {
                    Some("in") => Some(TickMark::Inside),
                    Some("cross") => Some(TickMark::Cross),
                    Some("none") => None,
                    _ => Some(TickMark::Outside),
                }),
            format: own_format(node),
            gap: gap(node),
            ..AxisOptions::default()
        }
    };
    let category = area.all("axis").find(|a| a.child("catScaling").is_some());
    let mut values = area.all("axis").filter(|a| a.child("valScaling").is_some());
    let axes = [category, values.next(), values.next(), None];
    let title = part.child("title");
    let mut chart = Chart {
        title: title.map(|t| written(t).unwrap_or_else(|| Source::text("Chart Title"))),
        auto_title_deleted: title.is_none(),
        title_overlay: title.is_some_and(|t| yes(t, "overlay")),
        plots: vec![Plot::new(PlotKind::Extended(kind.clone()), series)],
        legend: part.child("legend").map(|l| match l.attr("pos") {
            Some("l") => LegendPos::Left,
            Some("r") => LegendPos::Right,
            Some("b") => LegendPos::Bottom,
            _ => LegendPos::Top,
        }),
        // An axis the kind has and the file leaves out is not shown; one
        // it does not have is as new, for the kind the chart may become.
        category_axis: axes[0].map_or_else(
            || AxisOptions {
                deleted: kind.has_category_axis(),
                ..AxisOptions::default()
            },
            axis,
        ),
        value_axis: axes[1].map_or_else(
            || AxisOptions {
                deleted: kind.has_value_axis(),
                gridlines: !kind.has_value_axis(),
                ..AxisOptions::default()
            },
            axis,
        ),
        secondary_value_axis: axes[2]
            .map(axis)
            .map_or_else(AxisOptions::default, |mut a| {
                // From none to all, as Excel writes every one.
                if (a.min, a.max) == (Some(0.), Some(1.)) {
                    (a.min, a.max) = (None, None);
                }
                a
            }),
        accents,
        ..Chart::default()
    };
    let look = crate::chart_look::read_extended(space, &chart, axes, &drawn);
    chart.painted = zcel_core::chart::look::Painted::new(look);
    Some(chart)
}

/// A chart of a kind zcel does not know, by its name.
fn unknown(kind: &str, accents: [u32; 6]) -> Chart {
    Chart {
        plots: vec![Plot::new(PlotKind::Other(kind.to_owned()), Vec::new())],
        accents,
        ..Chart::default()
    }
}

fn own_format(node: &Node) -> Option<String> {
    let format = node.child("numFmt")?;
    let code = format.attr("formatCode")?;
    (!yes(format, "sourceLinked") && !code.eq_ignore_ascii_case("general")).then(|| code.to_owned())
}

fn labels(node: &Node) -> DataLabels {
    let shown = node.child("visibility");
    let show = |key: &str| shown.is_some_and(|s| yes(s, key));
    DataLabels {
        value: show("value"),
        category: show("categoryName"),
        series: show("seriesName"),
        percent: false,
        position: node.attr("pos").and_then(|p| {
            Some(match p {
                "ctr" => LabelPos::Center,
                "inEnd" => LabelPos::InsideEnd,
                "inBase" => LabelPos::InsideBase,
                "outEnd" => LabelPos::OutsideEnd,
                "bestFit" => LabelPos::BestFit,
                "l" => LabelPos::Left,
                "r" => LabelPos::Right,
                "t" => LabelPos::Above,
                "b" => LabelPos::Below,
                _ => return None,
            })
        }),
        separator: node.child("separator").map(|s| s.text.clone()),
        format: own_format(node),
        hidden: crate::charts::in_order(
            node.all("dataLabelHidden")
                .filter_map(|l| l.attr("idx")?.parse().ok()),
        ),
        ..DataLabels::default()
    }
}

// ---- Writing -------------------------------------------------------------

/// Whether `chart` is of a kind these parts hold.
pub(crate) fn is_extended(chart: &Chart) -> bool {
    matches!(
        chart.plots.first().map(|p| &p.kind),
        Some(PlotKind::Extended(_))
    )
}

/// Whether `xml`, a part of these, holds a chart of the kind `chart` is.
pub(crate) fn is_of_kind(xml: &str, chart: &Chart) -> bool {
    match chart.plots.first().map(|p| &p.kind) {
        Some(PlotKind::Extended(kind)) => {
            xml.contains(&format!(r#"layoutId="{}""#, layout_id(kind)))
        }
        _ => false,
    }
}

/// What of a chart its part says: neither where in the file it says it,
/// nor what the cells it reads held.
fn said(chart: &Chart) -> Chart {
    fn bare(source: &mut Option<Source>) {
        if let Some(s) = source {
            s.slot = None;
            s.format = None;
            if s.formula.is_some() {
                s.cached.clear();
            }
        }
    }
    let plain = Chart::default();
    let mut out = Chart {
        accents: plain.accents,
        palette: plain.palette,
        style: None,
        visible_only: true,
        blanks: plain.blanks,
        other_formulas: Vec::new(),
        ..chart.clone()
    };
    bare(&mut out.title);
    for axis in [
        &mut out.category_axis,
        &mut out.value_axis,
        &mut out.secondary_value_axis,
        &mut out.secondary_category_axis,
    ] {
        bare(&mut axis.title);
        axis.ticks = axis.ticks.filter(|t| *t != TickMark::None);
    }
    if let Some(PlotKind::Extended(kind)) = chart.plots.first().map(|p| &p.kind) {
        if !kind.has_category_axis() {
            out.category_axis = AxisOptions::default();
        }
        if !kind.has_value_axis() {
            out.value_axis = AxisOptions::default();
        }
        if !matches!(kind, Extended::Histogram { pareto: true, .. }) {
            out.secondary_value_axis = AxisOptions::default();
        }
    }
    out.secondary_category_axis = AxisOptions::default();
    for s in out.plots.iter_mut().flat_map(|p| &mut p.series) {
        bare(&mut s.name);
        bare(&mut s.categories);
        bare(&mut s.values);
    }
    out
}

/// The part `xml` as `chart` now has it: `None` when it says the same.
pub(crate) fn patched(
    xml: &str,
    chart: &Chart,
    book: &Book,
    sheet: SheetId,
    names: &Names,
) -> Option<String> {
    let old = read(xml, chart.accents, names)?;
    if said(&old) == said(chart) {
        return None;
    }
    write(chart, book, sheet, Some((xml, &old)))
}

/// The part of a new chart.
pub(crate) fn part(chart: &Chart, book: &Book, sheet: SheetId) -> Option<String> {
    write(chart, book, sheet, None)
}

/// The elements under one of a part as it was, to carry over.
#[derive(Default)]
struct Kept(Vec<Child>);

impl Kept {
    fn of(element: Option<&Child>) -> Self {
        Self(element.map(|e| children(&e.xml)).unwrap_or_default())
    }

    fn find(&self, name: &str) -> Option<&Child> {
        self.0.iter().find(|c| local(&c.name) == name)
    }

    fn under(&self, name: &str) -> Self {
        Self::of(self.find(name))
    }

    /// Every element called one of `names`, as written.
    fn all(&self, names: &[&str]) -> String {
        self.0
            .iter()
            .filter(|c| names.contains(&local(&c.name)))
            .map(|c| c.xml.as_str())
            .collect()
    }
}

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

/// The words `source` shows: its own, or those of the cells it reads.
fn shown(source: &Source, book: &Book, sheet: SheetId) -> String {
    if source.formula.is_none() {
        return source.input();
    }
    let (cells, _) = book.chart_source(sheet, source, false);
    let words: Vec<String> = cells
        .into_iter()
        .map(|(_, t)| t)
        .filter(|t| !t.is_empty())
        .collect();
    words.join(" ")
}

fn text(source: &Source, book: &Book, sheet: SheetId) -> String {
    let words = escape(&shown(source, book, sheet));
    match &source.formula {
        Some(f) => format!(
            "<cx:tx><cx:txData><cx:f>{}</cx:f><cx:v>{words}</cx:v></cx:txData></cx:tx>",
            escape(f)
        ),
        None => format!("<cx:tx><cx:txData><cx:v>{words}</cx:v></cx:txData></cx:tx>"),
    }
}

/// A title: one that says what Excel's new ones do is written empty, as
/// Excel writes it, and shows its words in the reader's language.
fn title(source: &Source, new: &str, book: &Book, sheet: SheetId) -> String {
    if source.formula.is_none() && source.input() == new {
        return String::new();
    }
    text(source, book, sheet)
}

/// One dimension of a series' data, `along_row` where the values run
/// along a row.
fn dimension(name: &str, kind: &str, source: &Source, along_row: bool) -> String {
    let Some(f) = &source.formula else {
        // Written in the chart: its values stand in for cells.
        let points: String = source
            .cached
            .iter()
            .enumerate()
            .filter_map(|(n, d)| {
                let text = match d.as_ref()? {
                    Datum::Number(n) => crate::numbers::text(*n),
                    Datum::Text(t) => escape(t),
                };
                Some(format!(r#"<cx:pt idx="{n}">{text}</cx:pt>"#))
            })
            .collect();
        let count = source.cached.len();
        return format!(
            r#"<cx:{name} type="{kind}"><cx:lvl ptCount="{count}">{points}</cx:lvl></cx:{name}>"#
        );
    };
    let row = if along_row { r#" dir="row""# } else { "" };
    format!(
        r#"<cx:{name} type="{kind}"><cx:f{row}>{}</cx:f></cx:{name}>"#,
        escape(f)
    )
}

/// `xml`, an element of text (`txPr` or `rich`), saying `text`: in the
/// look of its first run, as Excel leaves a title typed over. One with no
/// words in it stays as it is.
fn relettered(xml: &str, text: &str) -> String {
    let first = |kids: &[Child], name: &str| kids.iter().position(|k| local(&k.name) == name);
    let set = |element: &mut Child, kids: &[Child]| {
        let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
        if let Some((tag, _)) = split_element(&element.xml) {
            element.xml = tag.to_xml(&inner);
        }
    };
    let mut kids = children(xml);
    let Some(p) = first(&kids, "p") else {
        return xml.to_owned();
    };
    let mut parts = children(&kids[p].xml);
    let Some(r) = first(&parts, "r") else {
        return xml.to_owned();
    };
    let mut run = children(&parts[r].xml);
    let Some(t) = first(&run, "t") else {
        return xml.to_owned();
    };
    if let Some((tag, _)) = split_element(&run[t].xml) {
        run[t].xml = tag.to_xml(&escape(text));
    }
    set(&mut parts[r], &run);
    let mut at = 0;
    parts.retain(|k| {
        at += 1;
        at - 1 == r || !matches!(local(&k.name), "r" | "br" | "fld")
    });
    set(&mut kids[p], &parts);
    let mut at = 0;
    kids.retain(|k| {
        at += 1;
        at - 1 == p || local(&k.name) != "p"
    });
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    split_element(xml).map_or_else(|| xml.to_owned(), |(tag, _)| tag.to_xml(&inner))
}

/// The inside of a title that says `source` where it said something else,
/// with the look `old` had: its shape, and the letters of its text.
fn retitled(source: &Source, new: &str, old: &Kept, book: &Book, sheet: SheetId) -> String {
    let words = shown(source, book, sheet);
    let rich = old
        .under("tx")
        .find("rich")
        .filter(|_| source.formula.is_none())
        .map(|rich| format!("<cx:tx>{}</cx:tx>", relettered(&rich.xml, &words)));
    let look = old.find("txPr").map(|look| relettered(&look.xml, &words));
    format!(
        "{}{}{}{}",
        rich.unwrap_or_else(|| title(source, new, book, sheet)),
        old.all(&["spPr"]),
        look.unwrap_or_default(),
        old.all(&["extLst"]),
    )
}

/// The start tag of `old`, or one called `name`, with `set` in it.
fn tagged(old: Option<&Child>, name: &str, set: &[(&str, &str)]) -> Tag {
    let mut tag = old.and_then(|c| Tag::parse(&c.xml)).unwrap_or_else(|| Tag {
        name: name.to_owned(),
        attrs: Vec::new(),
    });
    for (key, value) in set {
        tag.set(key, *value);
    }
    tag
}

fn solid(rgb: u32) -> String {
    format!(r#"<cx:spPr><a:solidFill><a:srgbClr val="{rgb:06X}"/></a:solidFill></cx:spPr>"#)
}

/// An id for a series, made from what it reads so that the same chart is
/// written the same.
fn unique_id(chart: &Chart, n: u64) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut take = |text: &str| {
        for b in text.bytes() {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for s in chart.all_series() {
        for source in [&s.name, &s.categories, &s.values].into_iter().flatten() {
            take(&source.input());
        }
    }
    format!(
        "{{{n:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}",
        hash >> 48,
        (hash >> 36) & 0xfff,
        (hash >> 24) & 0xfff,
        hash & 0xffff_ffff_ffff
    )
}

fn layout_id(kind: &Extended) -> &'static str {
    match kind {
        Extended::Waterfall { .. } => "waterfall",
        Extended::Funnel => "funnel",
        Extended::Histogram { .. } => "clusteredColumn",
        Extended::BoxWhisker(_) => "boxWhisker",
        Extended::Treemap { .. } => "treemap",
        Extended::Sunburst => "sunburst",
    }
}

fn layout(kind: &Extended) -> String {
    let inner = match kind {
        Extended::Waterfall { totals, connectors } => {
            let lines = flag(*connectors);
            let totals: String = totals
                .iter()
                .map(|t| format!(r#"<cx:idx val="{t}"/>"#))
                .collect();
            format!(
                r#"<cx:visibility connectorLines="{lines}"/><cx:subtotals>{totals}</cx:subtotals>"#
            )
        }
        Extended::Histogram { bins, .. } if bins.by_category => "<cx:aggregation/>".to_owned(),
        Extended::Histogram { bins, .. } => {
            let side = if bins.closed_left { "l" } else { "r" };
            let mut tag = format!(r#"<cx:binning intervalClosed="{side}""#);
            for (name, end) in [("underflow", bins.underflow), ("overflow", bins.overflow)] {
                if let Some(end) = end {
                    tag += &format!(r#" {name}="{end}""#);
                }
            }
            match (bins.width, bins.count) {
                (Some(width), _) => tag + &format!(r#"><cx:binSize val="{width}"/></cx:binning>"#),
                (_, Some(count)) => tag + &format!(r#"><cx:binCount val="{count}"/></cx:binning>"#),
                _ => tag + "/>",
            }
        }
        Extended::BoxWhisker(o) => format!(
            r#"<cx:visibility meanLine="{}" meanMarker="{}" nonoutliers="{}" outliers="{}"/><cx:statistics quartileMethod="{}"/>"#,
            flag(o.mean_line),
            flag(o.mean_marker),
            flag(o.inner_points),
            flag(o.outliers),
            if o.inclusive {
                "inclusive"
            } else {
                "exclusive"
            }
        ),
        Extended::Treemap { parents } => format!(
            r#"<cx:parentLabelLayout val="{}"/>"#,
            match parents {
                ParentLabels::None => "none",
                ParentLabels::Banner => "banner",
                ParentLabels::Overlapping => "overlapping",
            }
        ),
        Extended::Funnel | Extended::Sunburst => return String::new(),
    };
    format!("<cx:layoutPr>{inner}</cx:layoutPr>")
}

fn data_labels(labels: &DataLabels, kind: &Extended, kept: &Kept) -> String {
    let pos = match (labels.position, kind) {
        (Some(LabelPos::Center), _) => "ctr",
        (Some(LabelPos::InsideEnd), _) => "inEnd",
        (Some(LabelPos::InsideBase), _) => "inBase",
        (Some(LabelPos::OutsideEnd), _) => "outEnd",
        (Some(LabelPos::BestFit), _) => "bestFit",
        (Some(LabelPos::Left), _) => "l",
        (Some(LabelPos::Right), _) => "r",
        (Some(LabelPos::Above), _) => "t",
        (Some(LabelPos::Below), _) => "b",
        // As Excel labels each.
        (None, Extended::Waterfall { .. }) => "outEnd",
        (None, Extended::Treemap { .. }) => "inEnd",
        (None, Extended::Sunburst) => "ctr",
        (None, _) => "",
    };
    let pos = match pos {
        "" => String::new(),
        pos => format!(r#" pos="{pos}""#),
    };
    let format = match &labels.format {
        Some(f) => format!(
            r#"<cx:numFmt formatCode="{}" sourceLinked="0"/>"#,
            escape(f)
        ),
        None => String::new(),
    };
    let separator = match &labels.separator {
        Some(s) => format!("<cx:separator>{}</cx:separator>", escape(s)),
        None => String::new(),
    };
    format!(
        r#"<cx:dataLabels{pos}>{format}{}<cx:visibility seriesName="{}" categoryName="{}" value="{}"/>{separator}{}{}{}</cx:dataLabels>"#,
        kept.all(&["spPr"]) + &kept.all(&["txPr"]),
        flag(labels.series),
        flag(labels.category),
        flag(labels.value),
        kept.all(&["dataLabel"]),
        kept.all(&["dataLabelHidden"]),
        kept.all(&["extLst"]),
    )
}

/// An axis: the scaling of one of categories with `gap`, of values
/// without. `was` is the element it had, if any, and what that said.
fn axis(
    id: u8,
    options: &AxisOptions,
    gap: Option<f32>,
    was: Option<(&Child, &AxisOptions)>,
    book: &Book,
    sheet: SheetId,
) -> String {
    let same_format = was.is_some_and(|(_, old)| old.format == options.format);
    let same_title = was.is_some_and(|(_, old)| old.title == options.title);
    let element = was.map(|(element, _)| element);
    let kept = &Kept::of(element);
    let id = element
        .and_then(|c| Tag::parse(&c.xml)?.get("id"))
        .unwrap_or_else(|| id.to_string());
    let hidden = if options.deleted {
        r#" hidden="1""#
    } else {
        ""
    };
    let scale = match gap {
        Some(gap) => format!(r#"<cx:catScaling gapWidth="{gap}"/>"#),
        None => {
            let mut tag = "<cx:valScaling".to_owned();
            for (name, bound) in [
                ("max", options.max),
                ("min", options.min),
                ("majorUnit", options.major_unit),
            ] {
                if let Some(bound) = bound {
                    tag += &format!(r#" {name}="{bound}""#);
                }
            }
            tag + "/>"
        }
    };
    let named = match &options.title {
        // One that says what it did stays word for word.
        Some(_) if same_title => kept.all(&["title"]),
        Some(t) => {
            let inner = retitled(t, "Axis Title", &kept.under("title"), book, sheet);
            tagged(kept.find("title"), "cx:title", &[]).to_xml(&inner)
        }
        None => String::new(),
    };
    // A Pareto's second axis is of shares.
    let share = element.is_none() && id == "2";
    let units = match kept.all(&["units"]) {
        units if units.is_empty() && share => r#"<cx:units unit="percentage"/>"#.to_owned(),
        units => units,
    };
    let lines = |on: bool, name: &str| match (on, kept.find(name)) {
        (false, _) => String::new(),
        (true, Some(old)) => old.xml.clone(),
        (true, None) => format!("<cx:{name}/>"),
    };
    let format = match &options.format {
        Some(f) => format!(
            r#"<cx:numFmt formatCode="{}" sourceLinked="0"/>"#,
            escape(f)
        ),
        None => kept
            .find("numFmt")
            .filter(|old| Tag::parse(&old.xml).is_some_and(|t| t.get("sourceLinked").is_some()))
            .filter(|_| same_format)
            .map(|old| old.xml.clone())
            .unwrap_or_default(),
    };
    let ticks = match kept.all(&["tickLabels"]) {
        ticks if ticks.is_empty() => "<cx:tickLabels/>".to_owned(),
        ticks => ticks,
    };
    let marks = match (options.ticks, was) {
        (now, Some((_, old))) if now == old.ticks => kept.all(&["majorTickMarks"]),
        (None | Some(TickMark::None), _) => String::new(),
        (Some(ticks), _) => format!(
            r#"<cx:majorTickMarks type="{}"/>"#,
            match ticks {
                TickMark::Inside => "in",
                TickMark::Cross => "cross",
                _ => "out",
            }
        ),
    };
    format!(
        r#"<cx:axis id="{id}"{hidden}>{scale}{named}{units}{}{}{}{ticks}{format}{}</cx:axis>"#,
        lines(options.gridlines, "majorGridlines"),
        lines(options.minor_gridlines, "minorGridlines"),
        marks + &kept.all(&["minorTickMarks"]),
        kept.all(&["spPr"]) + &kept.all(&["txPr"]) + &kept.all(&["extLst"]),
    )
}

/// The part that says `chart`, with what `old`, the part it had and the
/// chart read from that, says besides.
fn write(
    chart: &Chart,
    book: &Book,
    sheet: SheetId,
    old: Option<(&str, &Chart)>,
) -> Option<String> {
    let plot = chart.plots.first()?;
    let PlotKind::Extended(kind) = &plot.kind else {
        return None;
    };
    let doc = old.and_then(|(xml, _)| Doc::parse(xml));
    let space = Kept(doc.as_ref().map(|d| d.children.clone()).unwrap_or_default());
    // What the chart says, and what the old part said.
    let now = said(chart);
    let before = old.map(|(_, chart)| said(chart));
    let part = space.under("chart");
    let area = part.under("plotArea");
    let region = area.under("plotAreaRegion");
    let was = before.as_ref().and_then(|chart| chart.plots.first());
    let same_kind = was.is_some_and(|w| w.kind == plot.kind);
    // Its series and what they read stay word for word when they say the
    // same.
    let same_plot = was.is_some() && was == now.plots.first();
    let of_kind = |name: &str| {
        let wanted = name.to_owned();
        region.0.iter().filter(move |c| {
            let id = Tag::parse(&c.xml).and_then(|t| t.get("layoutId"));
            local(&c.name) == "series" && id.as_deref() == Some(wanted.as_str())
        })
    };
    let pareto = matches!(kind, Extended::Histogram { pareto: true, .. });

    let (mut data, mut series) = (String::new(), String::new());
    let old_data = space.under("chartData");
    for (n, s) in now.plots.iter().flat_map(|p| &p.series).enumerate() {
        let along_row = s
            .values
            .as_ref()
            .and_then(|v| v.formula.as_deref())
            .is_some_and(|f| book.chart_formula_is_row(sheet, f));
        let before = of_kind(layout_id(kind)).nth(s.index as usize);
        let kept = Kept::of(before);
        let old = was
            .filter(|_| before.is_some())
            .and_then(|w| w.series.iter().find(|o| o.index == s.index));
        // A dimension that reads what it did keeps what it cached.
        let read = kept
            .find("dataId")
            .and_then(|c| Tag::parse(&c.xml)?.get("val"));
        let cached = Kept::of(old_data.0.iter().find(|c| {
            local(&c.name) == "data"
                && read.is_some()
                && Tag::parse(&c.xml).and_then(|t| t.get("id")) == read
        }));
        let dimension_of = |name, kind, source: &Option<Source>, same: bool| match source {
            Some(_) if same && cached.find(name).is_some() => cached.all(&[name]),
            Some(source) => dimension(name, kind, source, along_row),
            None => String::new(),
        };
        let size = if kind.is_hierarchy() { "size" } else { "val" };
        let same = |of: fn(&Series) -> &Option<Source>| old.is_some_and(|old| of(old) == of(s));
        data += &format!(
            r#"<cx:data id="{n}">{}{}{}</cx:data>"#,
            dimension_of("strDim", "cat", &s.categories, same(|s| &s.categories)),
            dimension_of("numDim", size, &s.values, same(|s| &s.values)),
            cached.all(&["extLst"]),
        );
        let id = before
            .and_then(|c| Tag::parse(&c.xml)?.get("uniqueId"))
            .unwrap_or_else(|| unique_id(chart, n as u64));
        let name = match &s.name {
            Some(_) if same(|s| &s.name) => kept.all(&["tx"]),
            Some(name) => text(name, book, sheet),
            None => String::new(),
        };
        let paint = match (s.fill, old) {
            (fill, Some(old)) if fill == old.fill => kept.all(&["spPr"]),
            (Some(rgb), _) => solid(rgb),
            (None, _) => String::new(),
        };
        // Points as they were, but for those whose colour changed.
        let mut points: Vec<(u32, String)> = kept
            .0
            .iter()
            .filter(|c| local(&c.name) == "dataPt")
            .filter_map(|c| Some((Tag::parse(&c.xml)?.get("idx")?.parse().ok()?, c.xml.clone())))
            .filter(|(p, _)| {
                let fill = |s: &Series| of_point(&s.point_fills, *p).copied();
                old.is_some_and(|old| fill(old) == fill(s))
            })
            .collect();
        let said: HashSet<u32> = points.iter().map(|(p, _)| *p).collect();
        for (p, rgb) in &s.point_fills {
            if !said.contains(p) {
                let paint = solid(*rgb);
                points.push((*p, format!(r#"<cx:dataPt idx="{p}">{paint}</cx:dataPt>"#)));
            }
        }
        points.sort_by_key(|(p, _)| *p);
        let points: String = points.into_iter().map(|(_, xml)| xml).collect();
        let labels = match s.labels() {
            Some(_) if same_kind && old.is_some_and(|old| old.labels() == s.labels()) => {
                kept.all(&["dataLabels"])
            }
            Some(labels) => data_labels(labels, kind, &kept.under("dataLabels")),
            None => String::new(),
        };
        let layout = match kept.find("layoutPr") {
            Some(old) if same_kind => old.xml.clone(),
            _ => layout(kind),
        };
        // All but boxes show their first series alone, the others kept
        // out of sight as Excel keeps them.
        let mut tag = tagged(
            before,
            "cx:series",
            &[("layoutId", layout_id(kind)), ("uniqueId", &id)],
        );
        if n > 0 && !matches!(kind, Extended::BoxWhisker(_)) {
            tag.set("hidden", "1");
        } else if n == 0 {
            tag.remove("hidden");
        }
        let on_axis = match kept.all(&["axisId"]) {
            on if !on.is_empty() => on,
            _ if pareto => r#"<cx:axisId val="1"/>"#.to_owned(),
            _ => String::new(),
        };
        series += &tag.to_xml(&format!(
            r#"{name}{paint}{}{points}{labels}<cx:dataId val="{n}"/>{layout}{on_axis}{}"#,
            kept.all(&["valueColors", "valueColorPositions"]),
            kept.all(&["extLst"]),
        ));
    }
    if pareto {
        series += &match of_kind("paretoLine").next() {
            Some(line) => line.xml.clone(),
            None => format!(
                r#"<cx:series layoutId="paretoLine" ownerIdx="0" uniqueId="{}"><cx:axisId val="2"/></cx:series>"#,
                unique_id(chart, plot.series.len() as u64)
            ),
        };
    }

    // The old axes by what they are along.
    let axes: Vec<&Child> = area.0.iter().filter(|c| local(&c.name) == "axis").collect();
    let scaled = |scaling: &str, n: usize| {
        let mut found = axes
            .iter()
            .filter(|c| children(&c.xml).iter().any(|k| local(&k.name) == scaling));
        found.nth(n).copied()
    };
    // Which of an axis are as they were, by where the chart has them.
    let same_axis = |of: fn(&Chart) -> &AxisOptions| {
        same_kind && before.as_ref().is_some_and(|old| of(old) == of(&now))
    };
    let mut along = String::new();
    if kind.has_category_axis() {
        fn of(chart: &Chart) -> &AxisOptions {
            &chart.category_axis
        }
        let gap = now.category_axis.gap.unwrap_or(kind.gap());
        let had = scaled("catScaling", 0);
        along += &match had {
            _ if same_axis(of) => had.map(|c| c.xml.clone()).unwrap_or_default(),
            _ => {
                let was = had.zip(before.as_ref().map(of));
                axis(0, of(&now), Some(gap), was, book, sheet)
            }
        };
    }
    if kind.has_value_axis() {
        fn of(chart: &Chart) -> &AxisOptions {
            &chart.value_axis
        }
        let had = scaled("valScaling", 0);
        along += &match had {
            _ if same_axis(of) => had.map(|c| c.xml.clone()).unwrap_or_default(),
            _ => {
                let was = had.zip(before.as_ref().map(of));
                axis(1, of(&now), None, was, book, sheet)
            }
        };
    }
    if pareto {
        fn of(chart: &Chart) -> &AxisOptions {
            &chart.secondary_value_axis
        }
        let had = scaled("valScaling", 1);
        let share = AxisOptions {
            min: of(&now).min.or(Some(0.)),
            max: of(&now).max.or(Some(1.)),
            ..of(&now).clone()
        };
        along += &match had {
            _ if same_axis(of) => had.map(|c| c.xml.clone()).unwrap_or_default(),
            _ => {
                let was = had.zip(before.as_ref().map(of));
                axis(2, &share, None, was, book, sheet)
            }
        };
    }

    let heading = match now.title.as_ref().filter(|_| !now.auto_title_deleted) {
        Some(t) => {
            let kept = part.find("title");
            let same = before.as_ref().is_some_and(|old| old.title == now.title);
            let inner = match kept.and_then(|k| Some(split_element(&k.xml)?.1.to_owned())) {
                Some(inner) if same => inner,
                _ => retitled(t, "Chart Title", &Kept::of(kept), book, sheet),
            };
            let mut tag = match kept {
                Some(_) => tagged(kept, "cx:title", &[]),
                None => tagged(None, "cx:title", &[("pos", "t"), ("align", "ctr")]),
            };
            // Left unsaid where it was and is not over the plot.
            if now.title_overlay || kept.is_none() || tag.get("overlay").is_some() {
                tag.set("overlay", flag(now.title_overlay));
            }
            tag.to_xml(&inner)
        }
        None => String::new(),
    };
    let legend = match chart.legend {
        Some(pos) => {
            let pos = match pos {
                LegendPos::Left => "l",
                LegendPos::Right => "r",
                LegendPos::Top => "t",
                LegendPos::Bottom => "b",
            };
            let kept = part.find("legend");
            let same = before.as_ref().is_some_and(|old| old.legend == now.legend);
            match kept {
                Some(old) if same => old.xml.clone(),
                Some(old) => {
                    let inner = split_element(&old.xml).map_or("", |(_, inner)| inner);
                    tagged(kept, "cx:legend", &[("pos", pos)]).to_xml(inner)
                }
                None => {
                    format!(r#"<cx:legend pos="{pos}" align="ctr" overlay="0"></cx:legend>"#)
                }
            }
        }
        None => String::new(),
    };
    // The namespaces the part declared, for what is carried over.
    let declared: String = doc
        .iter()
        .flat_map(|d| &d.root.attrs)
        .filter(|(key, _)| !matches!(key.as_str(), "xmlns:cx" | "xmlns:a" | "xmlns:r"))
        .map(|(key, value)| format!(r#" {key}="{}""#, escape(value)))
        .collect();
    let after = [
        "spPr",
        "txPr",
        "clrMapOvr",
        "fmtOvrs",
        "printSettings",
        "extLst",
    ]
    .map(|name| space.all(&[name]))
    .concat();
    // What the series read, and the series.
    let data = match space.find("chartData") {
        Some(old) if same_plot => old.xml.clone(),
        _ => format!(
            "<cx:chartData>{}{data}{}</cx:chartData>",
            old_data.all(&["externalData"]),
            old_data.all(&["extLst"])
        ),
    };
    let region = match area.find("plotAreaRegion") {
        Some(old) if same_plot => old.xml.clone(),
        _ => format!(
            "<cx:plotAreaRegion>{}{series}{}</cx:plotAreaRegion>",
            region.all(&["plotSurface"]),
            region.all(&["extLst"])
        ),
    };
    Some(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cx:chartSpace xmlns:a=\"{A_NS}\" xmlns:r=\"{R_NS}\" xmlns:cx=\"{CX_NS}\"{declared}>{data}<cx:chart>{heading}<cx:plotArea>{region}{along}{}</cx:plotArea>{legend}{}</cx:chart>{after}</cx:chartSpace>",
        area.all(&["spPr"]) + &area.all(&["extLst"]),
        part.all(&["extLst"]),
    ))
}
