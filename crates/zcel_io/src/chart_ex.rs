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

use std::collections::HashMap;

use zcel_core::chart::{
    AxisOptions, Bins, BoxOptions, Chart, DataLabels, Datum, Extended, LabelPos, LegendPos,
    ParentLabels, Plot, PlotKind, Series, Source,
};
use zcel_core::{Book, SheetId};

use crate::charts::{Node, literal};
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
    let root = Node::parse(xml)?;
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
    // A dimension of the data: its formula, with what the file cached.
    let dimension = |data: &Node, kinds: &[&str]| -> Option<Source> {
        let dim = data.children.iter().find(|d| {
            matches!(d.name.as_str(), "strDim" | "numDim")
                && d.attr("type").is_some_and(|t| kinds.contains(&t))
        })?;
        let mut source = dim.child("f").map(&formula).unwrap_or_default();
        // The innermost level is the first.
        if let Some(level) = dim.child("lvl") {
            source.format = level.attr("formatCode").map(str::to_owned);
            for pt in level.all("pt") {
                let Some(at) = pt.attr("idx").and_then(|i| i.parse::<usize>().ok()) else {
                    continue;
                };
                // A file can claim any place.
                if at >= 1 << 20 {
                    continue;
                }
                if source.cached.len() <= at {
                    source.cached.resize(at + 1, None);
                }
                source.cached[at] = Some(match pt.text.trim().parse::<f64>() {
                    Ok(n) if dim.name == "numDim" => Datum::Number(n),
                    _ => Datum::Text(pt.text.clone()),
                });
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
                point_fills: node
                    .all("dataPt")
                    .filter_map(|p| Some((p.attr("idx")?.parse().ok()?, fill(p)?)))
                    .collect(),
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
        hidden: node
            .all("dataLabelHidden")
            .filter_map(|l| l.attr("idx")?.parse().ok())
            .collect(),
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
        axis.ticks = None;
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

fn text(source: &Source, book: &Book, sheet: SheetId) -> String {
    match &source.formula {
        Some(f) => {
            let (cells, _) = book.chart_source(sheet, source, false);
            let shown: Vec<String> = cells
                .into_iter()
                .map(|(_, t)| t)
                .filter(|t| !t.is_empty())
                .collect();
            format!(
                "<cx:tx><cx:txData><cx:f>{}</cx:f><cx:v>{}</cx:v></cx:txData></cx:tx>",
                escape(f),
                escape(&shown.join(" "))
            )
        }
        None => format!(
            "<cx:tx><cx:txData><cx:v>{}</cx:v></cx:txData></cx:tx>",
            escape(&source.input())
        ),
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
                    Datum::Number(n) => n.to_string(),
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
/// without.
fn axis(
    id: u8,
    options: &AxisOptions,
    gap: Option<f32>,
    kept: &Kept,
    book: &Book,
    sheet: SheetId,
) -> String {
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
        Some(t) => {
            let old = kept.under("title");
            format!(
                "<cx:title>{}{}</cx:title>",
                title(t, "Axis Title", book, sheet),
                old.all(&["spPr"]) + &old.all(&["txPr"])
            )
        }
        None => String::new(),
    };
    let units = match kept.all(&["units"]) {
        units if units.is_empty() && id == 2 => r#"<cx:units unit="percentage"/>"#.to_owned(),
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
        None => String::new(),
    };
    format!(
        r#"<cx:axis id="{id}"{hidden}>{scale}{named}{units}{}{}{}<cx:tickLabels/>{format}{}</cx:axis>"#,
        lines(options.gridlines, "majorGridlines"),
        lines(options.minor_gridlines, "minorGridlines"),
        kept.all(&["majorTickMarks"]) + &kept.all(&["minorTickMarks"]),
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
    let part = space.under("chart");
    let area = part.under("plotArea");
    let region = area.under("plotAreaRegion");
    let was = old.and_then(|(_, chart)| chart.plots.first());
    let same_kind = was.is_some_and(|w| w.kind == plot.kind);
    let of_kind = |name: &str| {
        let wanted = name.to_owned();
        region.0.iter().filter(move |c| {
            let id = Tag::parse(&c.xml).and_then(|t| t.get("layoutId"));
            local(&c.name) == "series" && id.as_deref() == Some(wanted.as_str())
        })
    };
    let pareto = matches!(kind, Extended::Histogram { pareto: true, .. });

    let (mut data, mut series) = (String::new(), String::new());
    for (n, s) in plot.series.iter().enumerate() {
        let along_row = s
            .values
            .as_ref()
            .and_then(|v| v.formula.as_deref())
            .is_some_and(|f| book.chart_formula_is_row(sheet, f));
        let dimension_of = |name, kind, source: &Option<Source>| match source {
            Some(source) => dimension(name, kind, source, along_row),
            None => String::new(),
        };
        let size = if kind.is_hierarchy() { "size" } else { "val" };
        data += &format!(
            r#"<cx:data id="{n}">{}{}</cx:data>"#,
            dimension_of("strDim", "cat", &s.categories),
            dimension_of("numDim", size, &s.values),
        );
        let before = of_kind(layout_id(kind)).nth(s.index as usize);
        let kept = Kept::of(before);
        let old = was.and_then(|w| w.series.iter().find(|o| o.index == s.index));
        let id = before
            .and_then(|c| Tag::parse(&c.xml)?.get("uniqueId"))
            .unwrap_or_else(|| unique_id(chart, n as u64));
        let name = match &s.name {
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
                let fill = |s: &Series| s.point_fills.iter().find(|(i, _)| i == p).map(|f| f.1);
                old.is_some_and(|old| fill(old) == fill(s))
            })
            .collect();
        for (p, rgb) in &s.point_fills {
            if !points.iter().any(|(i, _)| i == p) {
                let paint = solid(*rgb);
                points.push((*p, format!(r#"<cx:dataPt idx="{p}">{paint}</cx:dataPt>"#)));
            }
        }
        points.sort_by_key(|(p, _)| *p);
        let points: String = points.into_iter().map(|(_, xml)| xml).collect();
        let labels = match s.labels() {
            Some(labels) => data_labels(labels, kind, &kept.under("dataLabels")),
            None => String::new(),
        };
        let layout = match kept.find("layoutPr") {
            Some(old) if same_kind => old.xml.clone(),
            _ => layout(kind),
        };
        // All but boxes show their first series alone, the others kept
        // out of sight as Excel keeps them.
        let hidden = match kind {
            Extended::BoxWhisker(_) => "",
            _ if n > 0 => r#" hidden="1""#,
            _ => "",
        };
        let on_axis = if pareto {
            r#"<cx:axisId val="1"/>"#
        } else {
            ""
        };
        series += &format!(
            r#"<cx:series layoutId="{}"{hidden} uniqueId="{id}">{name}{paint}{}{points}{labels}<cx:dataId val="{n}"/>{layout}{on_axis}{}</cx:series>"#,
            layout_id(kind),
            kept.all(&["valueColors", "valueColorPositions"]),
            kept.all(&["extLst"]),
        );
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
        Kept::of(found.nth(n).copied())
    };
    let mut along = String::new();
    if kind.has_category_axis() {
        let gap = chart.category_axis.gap.unwrap_or(kind.gap());
        let kept = scaled("catScaling", 0);
        along += &axis(0, &chart.category_axis, Some(gap), &kept, book, sheet);
    }
    if kind.has_value_axis() {
        let kept = scaled("valScaling", 0);
        along += &axis(1, &chart.value_axis, None, &kept, book, sheet);
    }
    if pareto {
        let kept = scaled("valScaling", 1);
        let share = AxisOptions {
            min: chart.secondary_value_axis.min.or(Some(0.)),
            max: chart.secondary_value_axis.max.or(Some(1.)),
            ..chart.secondary_value_axis.clone()
        };
        along += &axis(2, &share, None, &kept, book, sheet);
    }

    let heading = match chart.title.as_ref().filter(|_| !chart.auto_title_deleted) {
        Some(t) => {
            let kept = part.under("title");
            format!(
                r#"<cx:title pos="t" align="ctr" overlay="{}">{}{}</cx:title>"#,
                flag(chart.title_overlay),
                title(t, "Chart Title", book, sheet),
                kept.all(&["spPr"]) + &kept.all(&["txPr"])
            )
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
            let inner = part
                .find("legend")
                .and_then(|l| Some(split_element(&l.xml)?.1.to_owned()))
                .unwrap_or_default();
            format!(r#"<cx:legend pos="{pos}" align="ctr" overlay="0">{inner}</cx:legend>"#)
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
    Some(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cx:chartSpace xmlns:a=\"{A_NS}\" xmlns:r=\"{R_NS}\" xmlns:cx=\"{CX_NS}\"{declared}><cx:chartData>{data}</cx:chartData><cx:chart>{heading}<cx:plotArea><cx:plotAreaRegion>{}{series}</cx:plotAreaRegion>{along}{}</cx:plotArea>{legend}</cx:chart>{after}</cx:chartSpace>",
        region.all(&["plotSurface"]),
        area.all(&["spPr"]) + &area.all(&["extLst"]),
    ))
}
