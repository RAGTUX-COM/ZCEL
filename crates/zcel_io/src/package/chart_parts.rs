//! Writing charts: a whole chart part for a chart made in zcel, and the
//! changes to a chart the file had.
//!
//! A chart read from a file is patched rather than rewritten, so what
//! zcel does not model in it (fonts, effects, data labels, layouts,
//! styles and the rest) stays. The part is read again and compared with
//! the book's chart: formulas that differ are written in their places;
//! a changed title replaces only the title's text, keeping its look; a
//! legend added, moved or taken away touches only the legend; and only
//! when the plots themselves differ (the kind was changed, or a series
//! now reads text instead of cells) is the plot area written afresh from
//! the book, keeping its layout and fill. The patch is worked out from
//! the part as it is each time, so saving again over a saved file
//! changes nothing more.
//!
//! The elements are written in the order the chart schema (ECMA-376
//! part 1, `dml-chart.xsd`) gives, which Excel insists on.

use zcel_core::chart::{AxisOptions, Chart, Grouping, LegendPos, Plot, PlotKind, Series, Source};
use zcel_core::{Book, DateSystem, SheetId};

use super::{Doc, Tag, children, local, split_element};

pub(crate) const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The ids of the two axes the plots share.
const CATEGORY_AXIS: u32 = 500_000_001;
const VALUE_AXIS: u32 = 500_000_002;

fn esc(text: &str) -> String {
    quick_xml::escape::escape(text).into_owned()
}

/// A number as chart parts write them: no exponent, no needless zeros.
fn num(n: f64) -> String {
    n.to_string()
}

/// Where the chart's data comes from now, for the caches a part carries
/// beside each formula.
struct Data<'a> {
    book: &'a Book,
    sheet: SheetId,
    visible_only: bool,
}

impl Data<'_> {
    /// Each point's number, if it is one, and its text.
    fn points(&self, source: &Source, visible_only: bool) -> (Vec<(Option<f64>, String)>, String) {
        let (points, format) = self.book.chart_source(self.sheet, source, visible_only);
        let format = format.map_or_else(|| "General".to_owned(), |f| f.code().to_owned());
        (points, format)
    }

    fn str_cache(points: &[(Option<f64>, String)]) -> String {
        let mut out = format!(r#"<c:ptCount val="{}"/>"#, points.len());
        for (i, (_, text)) in points.iter().enumerate() {
            if !text.is_empty() {
                out += &format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, esc(text));
            }
        }
        out
    }

    fn num_cache(points: &[(Option<f64>, String)], format: &str) -> String {
        let mut out = format!(
            r#"<c:formatCode>{}</c:formatCode><c:ptCount val="{}"/>"#,
            esc(format),
            points.len()
        );
        for (i, (n, _)) in points.iter().enumerate() {
            if let Some(n) = n {
                out += &format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, num(*n));
            }
        }
        out
    }

    /// A text reference (`strRef`) with its cache, or text written in
    /// the chart (`strLit`).
    fn text(&self, source: &Source) -> String {
        let (points, _) = self.points(source, false);
        match &source.formula {
            Some(f) => format!(
                "<c:strRef><c:f>{}</c:f><c:strCache>{}</c:strCache></c:strRef>",
                esc(f),
                Self::str_cache(&points)
            ),
            None => format!("<c:strLit>{}</c:strLit>", Self::str_cache(&points)),
        }
    }

    /// Numbers (`numRef`, `numLit`), with their cache.
    fn numbers(&self, source: &Source) -> String {
        let (points, format) = self.points(source, self.visible_only);
        match &source.formula {
            Some(f) => format!(
                "<c:numRef><c:f>{}</c:f><c:numCache>{}</c:numCache></c:numRef>",
                esc(f),
                Self::num_cache(&points, &format)
            ),
            None => format!("<c:numLit>{}</c:numLit>", Self::num_cache(&points, &format)),
        }
    }

    /// Categories: numbers when every label is one, else text.
    fn categories(&self, source: &Source) -> String {
        let (points, _) = self.points(source, self.visible_only);
        let numeric = points.iter().any(|(n, _)| n.is_some())
            && points.iter().all(|(n, t)| n.is_some() || t.is_empty());
        match &source.formula {
            _ if numeric => self.numbers(source),
            Some(f) => format!(
                "<c:strRef><c:f>{}</c:f><c:strCache>{}</c:strCache></c:strRef>",
                esc(f),
                Self::str_cache(&points)
            ),
            None => format!("<c:strLit>{}</c:strLit>", Self::str_cache(&points)),
        }
    }

    /// A series' name: a reference to a cell, or text (`v`).
    fn series_name(&self, source: &Source) -> String {
        match &source.formula {
            Some(_) => format!("<c:tx>{}</c:tx>", self.text(source)),
            None => format!("<c:tx><c:v>{}</c:v></c:tx>", esc(&source.input())),
        }
    }
}

/// Rich text in a title, on its side when `turned`.
fn rich(text: &str, turned: bool) -> String {
    let body = if turned {
        r#"<a:bodyPr rot="-5400000" vert="horz"/>"#
    } else {
        "<a:bodyPr/>"
    };
    format!(
        "<c:rich>{body}<a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich>",
        esc(text)
    )
}

/// A title's `tx`: a reference to a cell, or its text.
fn title_text(source: &Source, data: &Data<'_>) -> String {
    match &source.formula {
        Some(_) => format!("<c:tx>{}</c:tx>", data.text(source)),
        None => format!("<c:tx>{}</c:tx>", rich(&source.input(), false)),
    }
}

fn title(source: &Source, data: &Data<'_>) -> String {
    format!(
        r#"<c:title>{}<c:overlay val="0"/></c:title>"#,
        title_text(source, data)
    )
}

fn legend_pos(pos: LegendPos) -> &'static str {
    match pos {
        LegendPos::Right => "r",
        LegendPos::Left => "l",
        LegendPos::Top => "t",
        LegendPos::Bottom => "b",
    }
}

fn legend(pos: LegendPos) -> String {
    format!(
        r#"<c:legend><c:legendPos val="{}"/><c:overlay val="0"/></c:legend>"#,
        legend_pos(pos)
    )
}

fn color(rgb: u32) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{rgb:06X}"/></a:solidFill>"#)
}

/// A series' own fill and line, if it has any.
fn shape(series: &Series) -> String {
    let fill = series.fill.map(color).unwrap_or_default();
    let line = if series.no_line || series.line.is_some() || series.line_width.is_some() {
        let width = series
            .line_width
            .map(|w| format!(r#" w="{}""#, (w * 12_700.).round() as i64))
            .unwrap_or_default();
        let paint = if series.no_line {
            "<a:noFill/>".to_owned()
        } else {
            series.line.map(color).unwrap_or_default()
        };
        format!("<a:ln{width}>{paint}</a:ln>")
    } else {
        String::new()
    };
    if fill.is_empty() && line.is_empty() {
        String::new()
    } else {
        format!("<c:spPr>{fill}{line}</c:spPr>")
    }
}

fn series_xml(plot: &Plot, series: &Series, data: &Data<'_>) -> String {
    let mut out = format!(
        r#"<c:ser><c:idx val="{0}"/><c:order val="{0}"/>"#,
        series.index
    );
    if let Some(name) = &series.name {
        out += &data.series_name(name);
    }
    out += &shape(series);
    let lined = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Scatter { .. });
    if matches!(plot.kind, PlotKind::Bar { .. }) {
        out += r#"<c:invertIfNegative val="0"/>"#;
    }
    if lined && let Some(markers) = series.markers {
        out += if markers {
            r#"<c:marker><c:symbol val="circle"/><c:size val="5"/></c:marker>"#
        } else {
            r#"<c:marker><c:symbol val="none"/></c:marker>"#
        };
    }
    for (index, fill) in &series.point_fills {
        out += &format!(
            r#"<c:dPt><c:idx val="{index}"/><c:spPr>{}</c:spPr></c:dPt>"#,
            color(*fill)
        );
    }
    let scatter = matches!(plot.kind, PlotKind::Scatter { .. });
    let (cat, val) = if scatter {
        ("xVal", "yVal")
    } else {
        ("cat", "val")
    };
    if let Some(categories) = &series.categories {
        out += &format!("<c:{cat}>{}</c:{cat}>", data.categories(categories));
    }
    if let Some(values) = &series.values {
        out += &format!("<c:{val}>{}</c:{val}>", data.numbers(values));
    }
    if lined {
        out += r#"<c:smooth val="0"/>"#;
    }
    out + "</c:ser>"
}

fn grouping(grouping: Grouping, bars: bool) -> &'static str {
    match grouping {
        Grouping::Standard if bars => "clustered",
        Grouping::Standard => "standard",
        Grouping::Stacked => "stacked",
        Grouping::PercentStacked => "percentStacked",
    }
}

fn bool_val(on: bool) -> u8 {
    u8::from(on)
}

/// A plot as its chart element (`barChart`, `lineChart`...); `None` for
/// a kind zcel cannot write.
fn plot_xml(plot: &Plot, data: &Data<'_>) -> Option<String> {
    let series: String = plot
        .series
        .iter()
        .map(|s| series_xml(plot, s, data))
        .collect();
    let vary = format!(r#"<c:varyColors val="{}"/>"#, bool_val(plot.vary_colors));
    let axes = format!(r#"<c:axId val="{CATEGORY_AXIS}"/><c:axId val="{VALUE_AXIS}"/>"#);
    Some(match &plot.kind {
        PlotKind::Bar {
            horizontal,
            grouping: g,
            gap,
        } => {
            let overlap = if *g == Grouping::Standard {
                String::new()
            } else {
                r#"<c:overlap val="100"/>"#.to_owned()
            };
            format!(
                r#"<c:barChart><c:barDir val="{}"/><c:grouping val="{}"/>{vary}{series}<c:gapWidth val="{}"/>{overlap}{axes}</c:barChart>"#,
                if *horizontal { "bar" } else { "col" },
                grouping(*g, true),
                (gap * 100.).round().clamp(0., 500.) as u32,
            )
        }
        PlotKind::Line {
            grouping: g,
            markers,
        } => format!(
            r#"<c:lineChart><c:grouping val="{}"/>{vary}{series}<c:marker val="{}"/>{axes}</c:lineChart>"#,
            grouping(*g, false),
            bool_val(*markers)
        ),
        PlotKind::Area { grouping: g } => format!(
            r#"<c:areaChart><c:grouping val="{}"/>{vary}{series}{axes}</c:areaChart>"#,
            grouping(*g, false)
        ),
        PlotKind::Pie { hole, first_angle } => {
            let angle = (first_angle.round() as i64).rem_euclid(360);
            if *hole > 0. {
                format!(
                    r#"<c:doughnutChart>{vary}{series}<c:firstSliceAng val="{angle}"/><c:holeSize val="{}"/></c:doughnutChart>"#,
                    (hole * 100.).round().clamp(10., 90.) as u32
                )
            } else {
                format!(
                    r#"<c:pieChart>{vary}{series}<c:firstSliceAng val="{angle}"/></c:pieChart>"#
                )
            }
        }
        PlotKind::Scatter { lines, markers } => {
            let style = match (lines, markers) {
                (true, true) => "lineMarker",
                (true, false) => "line",
                (false, _) => "marker",
            };
            format!(
                r#"<c:scatterChart><c:scatterStyle val="{style}"/>{vary}{series}{axes}</c:scatterChart>"#
            )
        }
        PlotKind::Other(_) => return None,
    })
}

/// Which side of the plot an axis is on.
#[derive(Clone, Copy)]
enum Side {
    Bottom,
    Left,
}

fn axis_common(id: u32, opts: &AxisOptions, side: Side) -> String {
    let mut out = format!(
        r#"<c:axId val="{id}"/><c:scaling><c:orientation val="{}"/>"#,
        if opts.reversed { "maxMin" } else { "minMax" }
    );
    if let Some(max) = opts.max {
        out += &format!(r#"<c:max val="{}"/>"#, num(max));
    }
    if let Some(min) = opts.min {
        out += &format!(r#"<c:min val="{}"/>"#, num(min));
    }
    out += &format!(
        r#"</c:scaling><c:delete val="{}"/><c:axPos val="{}"/>"#,
        bool_val(opts.deleted),
        match side {
            Side::Bottom => "b",
            Side::Left => "l",
        }
    );
    if opts.gridlines {
        out += "<c:majorGridlines/>";
    }
    if let Some(title) = &opts.title {
        out += &format!(
            r#"<c:title><c:tx>{}</c:tx><c:overlay val="0"/></c:title>"#,
            rich(title, matches!(side, Side::Left))
        );
    }
    out
}

fn ticks(cross: u32) -> String {
    format!(
        r#"<c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{cross}"/><c:crosses val="autoZero"/>"#
    )
}

fn category_axis(opts: &AxisOptions, side: Side) -> String {
    let format = opts
        .format
        .as_deref()
        .map(|f| format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(f)))
        .unwrap_or_default();
    format!(
        r#"<c:catAx>{}{format}{}<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx>"#,
        axis_common(CATEGORY_AXIS, opts, side),
        ticks(VALUE_AXIS)
    )
}

fn value_axis(id: u32, cross: u32, opts: &AxisOptions, side: Side, between: bool) -> String {
    let format = match &opts.format {
        Some(f) => format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(f)),
        None => r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#.to_owned(),
    };
    let unit = opts
        .major_unit
        .map(|u| format!(r#"<c:majorUnit val="{}"/>"#, num(u)))
        .unwrap_or_default();
    format!(
        r#"<c:valAx>{}{format}{}<c:crossBetween val="{}"/>{unit}</c:valAx>"#,
        axis_common(id, opts, side),
        ticks(cross),
        if between { "between" } else { "midCat" }
    )
}

/// The plot area: the plots and the axes they share, inside `layout`
/// and over `fill`, the elements of those names an earlier plot area had.
/// `None` when no plot is of a kind zcel can write.
fn plot_area(
    chart: &Chart,
    data: &Data<'_>,
    layout: Option<&str>,
    fill: Option<&str>,
) -> Option<String> {
    let plots: String = chart
        .plots
        .iter()
        .filter_map(|p| plot_xml(p, data))
        .collect();
    if plots.is_empty() {
        return None;
    }
    let kinds = || chart.plots.iter().map(|p| &p.kind);
    let axes = if kinds().all(|k| matches!(k, PlotKind::Pie { .. } | PlotKind::Other(_))) {
        String::new()
    } else if kinds().any(|k| matches!(k, PlotKind::Scatter { .. })) {
        // Two value axes, the one along the bottom standing for
        // categories.
        value_axis(
            CATEGORY_AXIS,
            VALUE_AXIS,
            &chart.category_axis,
            Side::Bottom,
            false,
        ) + &value_axis(
            VALUE_AXIS,
            CATEGORY_AXIS,
            &chart.value_axis,
            Side::Left,
            false,
        )
    } else {
        let sideways = kinds().any(|k| {
            matches!(
                k,
                PlotKind::Bar {
                    horizontal: true,
                    ..
                }
            )
        });
        let (cat_side, val_side) = if sideways {
            (Side::Left, Side::Bottom)
        } else {
            (Side::Bottom, Side::Left)
        };
        let between = !kinds().all(|k| matches!(k, PlotKind::Area { .. }));
        category_axis(&chart.category_axis, cat_side)
            + &value_axis(
                VALUE_AXIS,
                CATEGORY_AXIS,
                &chart.value_axis,
                val_side,
                between,
            )
    };
    Some(format!(
        "<c:plotArea>{}{plots}{axes}{}</c:plotArea>",
        layout.unwrap_or("<c:layout/>"),
        fill.unwrap_or_default()
    ))
}

/// A whole chart part for `chart`, on `sheet` of `book`; `None` if none
/// of its plots is of a kind zcel can write.
pub(crate) fn part(chart: &Chart, book: &Book, sheet: SheetId) -> Option<String> {
    let data = Data {
        book,
        sheet,
        visible_only: chart.visible_only,
    };
    let plot_area = plot_area(chart, &data, None, None)?;
    let title = chart
        .title
        .as_ref()
        .map(|t| title(t, &data))
        .unwrap_or_default();
    let legend = chart.legend.map(legend).unwrap_or_default();
    Some(format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<c:chartSpace xmlns:c="{c}" xmlns:a="{a}" xmlns:r="{r}">"#,
            r#"<c:date1904 val="{date1904}"/><c:roundedCorners val="0"/>"#,
            r#"<c:chart>{title}<c:autoTitleDeleted val="{deleted}"/>{plot_area}{legend}"#,
            r#"<c:plotVisOnly val="{visible}"/><c:dispBlanksAs val="gap"/></c:chart>"#,
            r#"<c:spPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill>"#,
            r#"<a:ln w="9525"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill></a:ln></c:spPr>"#,
            "</c:chartSpace>"
        ),
        c = CHART_NS,
        a = A_NS,
        r = R_NS,
        date1904 = bool_val(book.date_system() == DateSystem::From1904),
        deleted = bool_val(chart.auto_title_deleted),
        visible = bool_val(chart.visible_only),
        title = title,
        plot_area = plot_area,
        legend = legend,
    ))
}

// ---- Patching a part the file had ------------------------------------

/// What a title is, for telling whether it changed: none, read from a
/// cell (whose formula is patched where it is), or text.
#[derive(PartialEq)]
enum TitleIs {
    None,
    Cell,
    Text(String),
}

fn title_is(title: Option<&Source>) -> TitleIs {
    match title {
        None => TitleIs::None,
        Some(s) if s.formula.is_some() => TitleIs::Cell,
        Some(s) => TitleIs::Text(s.input()),
    }
}

/// `xml`, a chart part the file had, changed to show `chart`; `None` if
/// it already does, or cannot be read.
pub(crate) fn patched(xml: &str, chart: &Chart, book: &Book, sheet: SheetId) -> Option<String> {
    let was = crate::charts::read(xml, chart.accents)?;
    let same_plots = chart.same_plots(&was);

    // Formulas, in the places the part has them now.
    let mut formulas: Vec<(u32, &str)> = Vec::new();
    fn pair<'a>(formulas: &mut Vec<(u32, &'a str)>, old: Option<&Source>, new: Option<&'a Source>) {
        if let (Some(slot), Some(formula)) = (
            old.and_then(|s| s.slot),
            new.and_then(|s| s.formula.as_deref()),
        ) && old.is_some_and(|s| s.formula.is_some())
        {
            formulas.push((slot, formula));
        }
    }
    pair(&mut formulas, was.title.as_ref(), chart.title.as_ref());
    if same_plots {
        for (old, new) in was.all_series().zip(chart.all_series()) {
            pair(&mut formulas, old.name.as_ref(), new.name.as_ref());
            pair(
                &mut formulas,
                old.categories.as_ref(),
                new.categories.as_ref(),
            );
            pair(&mut formulas, old.values.as_ref(), new.values.as_ref());
        }
    }
    if was.other_formulas.len() == chart.other_formulas.len() {
        for ((slot, _), (_, formula)) in was.other_formulas.iter().zip(&chart.other_formulas) {
            formulas.push((*slot, formula));
        }
    }
    let mut out = crate::charts::with_formulas(xml, &formulas).unwrap_or_else(|| xml.to_owned());

    let title_changed = title_is(was.title.as_ref()) != title_is(chart.title.as_ref())
        || was.auto_title_deleted != chart.auto_title_deleted;
    let legend_changed = was.legend != chart.legend;
    if !same_plots || title_changed || legend_changed {
        let data = Data {
            book,
            sheet,
            visible_only: chart.visible_only,
        };
        out = restructure(
            &out,
            chart,
            &data,
            title_changed,
            legend_changed,
            !same_plots,
        )?;
    }
    (out != xml).then_some(out)
}

/// `snippet`, written with `c:` and `a:`, with those prefixes declared on
/// it when the part does not bind them so.
fn declared(snippet: &str, decls: &str) -> String {
    if decls.is_empty() {
        return snippet.to_owned();
    }
    let end = snippet[1..]
        .find([' ', '/', '>'])
        .map_or(snippet.len(), |i| i + 1);
    format!("{}{decls}{}", &snippet[..end], &snippet[end..])
}

/// Sets the `val` of an empty element as written.
fn with_val(xml: &str, val: &str) -> String {
    match Tag::parse(xml) {
        Some(mut tag) => {
            tag.set("val", val);
            tag.to_xml("")
        }
        None => xml.to_owned(),
    }
}

/// An element rebuilt from its start tag and `kids`.
fn rebuilt(xml: &str, kids: &[super::Child]) -> Option<String> {
    let (tag, _) = split_element(xml)?;
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    Some(tag.to_xml(&inner))
}

fn child(name: &str, xml: String) -> super::Child {
    super::Child {
        name: name.to_owned(),
        xml,
    }
}

fn restructure(
    xml: &str,
    chart: &Chart,
    data: &Data<'_>,
    title_changed: bool,
    legend_changed: bool,
    plots_changed: bool,
) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let binds = |prefix: &str, ns: &str| {
        doc.root
            .attrs
            .iter()
            .any(|(k, v)| k == &format!("xmlns:{prefix}") && v == ns)
    };
    let mut decls = String::new();
    if !binds("c", CHART_NS) {
        decls += &format!(r#" xmlns:c="{CHART_NS}""#);
    }
    if !binds("a", A_NS) {
        decls += &format!(r#" xmlns:a="{A_NS}""#);
    }
    let at = doc
        .children
        .iter()
        .position(|c| local(&c.name) == "chart")?;
    let mut kids = children(&doc.children[at].xml);
    let find = |kids: &[super::Child], name: &str| kids.iter().position(|k| local(&k.name) == name);

    if title_changed {
        match (&chart.title, find(&kids, "title")) {
            (None, Some(i)) => {
                kids.remove(i);
            }
            (Some(source), Some(i)) => {
                // The new text in the title as it was, keeping its look.
                let mut parts = children(&kids[i].xml);
                parts.retain(|p| local(&p.name) != "tx");
                parts.insert(
                    0,
                    child("c:tx", declared(&title_text(source, data), &decls)),
                );
                kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
            }
            (Some(source), None) => {
                kids.insert(0, child("c:title", declared(&title(source, data), &decls)));
            }
            (None, None) => {}
        }
        let deleted = bool_val(chart.auto_title_deleted).to_string();
        match find(&kids, "autoTitleDeleted") {
            Some(i) => kids[i].xml = with_val(&kids[i].xml, &deleted),
            None => {
                let after = find(&kids, "title").map_or(0, |i| i + 1);
                let xml = declared(&format!(r#"<c:autoTitleDeleted val="{deleted}"/>"#), &decls);
                kids.insert(after, child("c:autoTitleDeleted", xml));
            }
        }
    }

    if plots_changed {
        let i = find(&kids, "plotArea")?;
        let old = children(&kids[i].xml);
        let keep = |name: &str| {
            old.iter()
                .find(|k| local(&k.name) == name)
                .map(|k| k.xml.clone())
        };
        let (layout, fill) = (keep("layout"), keep("spPr"));
        if let Some(area) = plot_area(chart, data, layout.as_deref(), fill.as_deref()) {
            kids[i].xml = declared(&area, &decls);
        }
    }

    if legend_changed {
        match (chart.legend, find(&kids, "legend")) {
            (None, Some(i)) => {
                kids.remove(i);
            }
            (Some(pos), Some(i)) => {
                let mut parts = children(&kids[i].xml);
                let xml = declared(
                    &format!(r#"<c:legendPos val="{}"/>"#, legend_pos(pos)),
                    &decls,
                );
                match parts.iter().position(|p| local(&p.name) == "legendPos") {
                    Some(p) => parts[p].xml = xml,
                    None => parts.insert(0, child("c:legendPos", xml)),
                }
                kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
            }
            (Some(pos), None) => {
                let after = find(&kids, "plotArea").map_or(kids.len(), |i| i + 1);
                kids.insert(after, child("c:legend", declared(&legend(pos), &decls)));
            }
            (None, None) => {}
        }
    }

    doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;
    Some(doc.to_xml())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::chart::{ChartType, Datum, SeriesPart};
    use zcel_core::{CellRange, CellRef};

    /// The sheet of a new book.
    fn s() -> SheetId {
        Book::new().first_sheet()
    }

    fn book() -> Book {
        let mut book = Book::new();
        for (at, text) in [
            ("A1", "Month"),
            ("B1", "North"),
            ("C1", "South & east"),
            ("A2", "Jan"),
            ("B2", "10"),
            ("C2", "30"),
            ("A3", "Feb"),
            ("B3", "40.5"),
            ("C3", "-5"),
            ("A4", "Mar"),
            ("B4", "50"),
            ("C4", "20"),
        ] {
            book.set_input(s(), at.parse().unwrap(), text).unwrap();
        }
        book
    }

    fn made(book: &Book, kind: ChartType) -> Chart {
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
        book.chart_from_range(s(), range, kind).unwrap()
    }

    /// The chart a part reads back as, less the caches and slots that
    /// writing adds.
    fn read_back(xml: &str) -> Chart {
        let mut chart = crate::charts::read(xml, zcel_core::chart::OFFICE_2007_ACCENTS).unwrap();
        strip(&mut chart);
        chart
    }

    fn strip(chart: &mut Chart) {
        let clear = |s: &mut Option<Source>| {
            if let Some(s) = s
                && s.formula.is_some()
            {
                s.cached.clear();
                s.slot = None;
                s.format = None;
            }
        };
        clear(&mut chart.title);
        for plot in &mut chart.plots {
            for s in &mut plot.series {
                clear(&mut s.name);
                clear(&mut s.categories);
                clear(&mut s.values);
            }
        }
    }

    /// The local names of an element's children, in order.
    fn order(xml: &str, path: &[&str]) -> Vec<String> {
        let mut node = crate::charts::Node::parse(xml).unwrap();
        for name in path {
            node = node.children.into_iter().find(|c| c.name == *name).unwrap();
        }
        node.children.into_iter().map(|c| c.name).collect()
    }

    /// Whether `names` keep to `schema`'s order (each name at or after
    /// the place of the one before; names joined by `|` share a place).
    fn ordered(names: &[String], schema: &[&str]) -> bool {
        let places: Vec<usize> = names
            .iter()
            .map(|n| {
                schema
                    .iter()
                    .position(|s| s.split('|').any(|s| s == n))
                    .unwrap_or_else(|| panic!("{n} is not in {schema:?}"))
            })
            .collect();
        places.windows(2).all(|w| w[0] <= w[1])
    }

    // The sequences of `dml-chart.xsd` that the writer produces.
    const CHART_SPACE: &[&str] = &[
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
    const PLOT_AREA: &[&str] = &[
        "layout",
        // A choice: the chart groups come in any order, then the axes.
        "barChart|lineChart|areaChart|pieChart|doughnutChart|scatterChart",
        "valAx|catAx|dateAx|serAx",
        "dTable",
        "spPr",
        "extLst",
    ];
    const BAR_CHART: &[&str] = &[
        "barDir",
        "grouping",
        "varyColors",
        "ser",
        "dLbls",
        "gapWidth",
        "overlap",
        "serLines",
        "axId",
        "extLst",
    ];
    const LINE_CHART: &[&str] = &[
        "grouping",
        "varyColors",
        "ser",
        "dLbls",
        "dropLines",
        "hiLowLines",
        "upDownBars",
        "marker",
        "smooth",
        "axId",
        "extLst",
    ];
    const AREA_CHART: &[&str] = &[
        "grouping",
        "varyColors",
        "ser",
        "dLbls",
        "dropLines",
        "axId",
        "extLst",
    ];
    const PIE_CHART: &[&str] = &[
        "varyColors",
        "ser",
        "dLbls",
        "firstSliceAng",
        "holeSize",
        "extLst",
    ];
    const SCATTER_CHART: &[&str] = &[
        "scatterStyle",
        "varyColors",
        "ser",
        "dLbls",
        "axId",
        "extLst",
    ];
    const BAR_SER: &[&str] = &[
        "idx",
        "order",
        "tx",
        "spPr",
        "invertIfNegative",
        "pictureOptions",
        "dPt",
        "dLbls",
        "trendline",
        "errBars",
        "cat",
        "val",
        "shape",
        "extLst",
    ];
    const LINE_SER: &[&str] = &[
        "idx",
        "order",
        "tx",
        "spPr",
        "marker",
        "dPt",
        "dLbls",
        "trendline",
        "errBars",
        "cat",
        "val",
        "smooth",
        "extLst",
    ];
    const AREA_SER: &[&str] = &[
        "idx",
        "order",
        "tx",
        "spPr",
        "pictureOptions",
        "dPt",
        "dLbls",
        "trendline",
        "errBars",
        "cat",
        "val",
        "extLst",
    ];
    const PIE_SER: &[&str] = &[
        "idx",
        "order",
        "tx",
        "spPr",
        "explosion",
        "dPt",
        "dLbls",
        "cat",
        "val",
        "extLst",
    ];
    const SCATTER_SER: &[&str] = &[
        "idx",
        "order",
        "tx",
        "spPr",
        "marker",
        "dPt",
        "dLbls",
        "trendline",
        "errBars",
        "xVal",
        "yVal",
        "smooth",
        "extLst",
    ];
    const CAT_AX: &[&str] = &[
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
        "auto",
        "lblAlgn",
        "lblOffset",
        "tickLblSkip",
        "tickMarkSkip",
        "noMultiLvlLbl",
        "extLst",
    ];
    const VAL_AX: &[&str] = &[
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
        "majorUnit",
        "minorUnit",
        "dispUnits",
        "extLst",
    ];
    const SCALING: &[&str] = &["logBase", "orientation", "max", "min", "extLst"];
    const TITLE: &[&str] = &["tx", "layout", "overlay", "spPr", "txPr", "extLst"];
    const LEGEND: &[&str] = &[
        "legendPos",
        "legendEntry",
        "layout",
        "overlay",
        "spPr",
        "txPr",
        "extLst",
    ];
    const NUM_CACHE: &[&str] = &["formatCode", "ptCount", "pt", "extLst"];
    const STR_CACHE: &[&str] = &["ptCount", "pt", "extLst"];

    /// Checks every element the writer makes against the schema's order.
    fn check_order(xml: &str) {
        let space = ["chartSpace"];
        assert!(ordered(&order(xml, &space), CHART_SPACE));
        let chart = ["chartSpace", "chart"];
        assert!(
            ordered(&order(xml, &chart), CHART),
            "{:?}",
            order(xml, &chart)
        );
        let area = ["chartSpace", "chart", "plotArea"];
        let names = order(xml, &area);
        assert!(ordered(&names, PLOT_AREA), "{names:?}");
        let root = crate::charts::Node::parse(xml).unwrap();
        let plot_area = root.at(&["chartSpace", "chart", "plotArea"]).unwrap();
        if let Some(title) = root.at(&["chartSpace", "chart", "title"]) {
            let names: Vec<String> = title.children.iter().map(|c| c.name.clone()).collect();
            assert!(ordered(&names, TITLE));
        }
        if let Some(legend) = root.at(&["chartSpace", "chart", "legend"]) {
            let names: Vec<String> = legend.children.iter().map(|c| c.name.clone()).collect();
            assert!(ordered(&names, LEGEND));
        }
        let names = |n: &crate::charts::Node| -> Vec<String> {
            n.children.iter().map(|c| c.name.clone()).collect()
        };
        for node in &plot_area.children {
            let (group, ser) = match node.name.as_str() {
                "barChart" => (BAR_CHART, BAR_SER),
                "lineChart" => (LINE_CHART, LINE_SER),
                "areaChart" => (AREA_CHART, AREA_SER),
                "pieChart" | "doughnutChart" => (PIE_CHART, PIE_SER),
                "scatterChart" => (SCATTER_CHART, SCATTER_SER),
                "catAx" | "valAx" => {
                    let schema = if node.name == "catAx" { CAT_AX } else { VAL_AX };
                    assert!(ordered(&names(node), schema), "{:?}", names(node));
                    assert!(ordered(&names(node.child("scaling").unwrap()), SCALING));
                    continue;
                }
                _ => continue,
            };
            assert!(ordered(&names(node), group), "{:?}", names(node));
            // Exactly two axes for the plots that have them.
            let axes = node.all("axId").count();
            assert!(axes == 0 || axes == 2);
            for s in node.all("ser") {
                assert!(ordered(&names(s), ser), "{:?}", names(s));
                for data in &s.children {
                    for r in &data.children {
                        if let Some(cache) = r.child("numCache") {
                            assert!(ordered(&names(cache), NUM_CACHE));
                        }
                        if let Some(cache) = r.child("strCache") {
                            assert!(ordered(&names(cache), STR_CACHE));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_kind_is_written_in_schema_order_and_reads_back() {
        let book = book();
        for kind in ChartType::ALL {
            let mut chart = made(&book, kind);
            chart.set_title("Sales <2025>");
            chart.value_axis.title = Some("Units".into());
            chart.value_axis.max = Some(60.);
            chart.value_axis.major_unit = Some(20.);
            chart.value_axis.format = Some("0.0".into());
            chart.category_axis.reversed = true;
            let xml = part(&chart, &book, s()).unwrap();
            check_order(&xml);
            if kind == ChartType::Pie {
                // A pie has no axes to write.
                chart.category_axis = AxisOptions::default();
                chart.value_axis = AxisOptions::default();
            }
            assert_eq!(read_back(&xml), chart, "{kind:?}");
            assert!(xml.contains("<c:roundedCorners val=\"0\"/>"));
        }
    }

    #[test]
    fn caches_hold_the_cells_as_they_are() {
        let book = book();
        let mut chart = made(&book, ChartType::Line);
        chart.plots[0].series[0].fill = Some(0x112233);
        chart.plots[0].series[0].line_width = Some(1.5);
        chart.plots[0].series[1].point_fills = vec![(2, 0xFF0000)];
        let xml = part(&chart, &book, s()).unwrap();
        check_order(&xml);
        let read = crate::charts::read(&xml, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        let south = &read.plots[0].series[1];
        assert_eq!(
            south.name.as_ref().unwrap().cached,
            [Some(Datum::Text("South & east".into()))]
        );
        assert_eq!(
            south.values.as_ref().unwrap().cached,
            [
                Some(Datum::Number(30.)),
                Some(Datum::Number(-5.)),
                Some(Datum::Number(20.))
            ]
        );
        assert_eq!(
            south.categories.as_ref().unwrap().cached[1],
            Some(Datum::Text("Feb".into()))
        );
        assert_eq!(
            read.plots[0].series[0].values.as_ref().unwrap().cached[1],
            Some(Datum::Number(40.5))
        );
        assert_eq!(read.plots[0].series[0].fill, Some(0x112233));
        assert_eq!(read.plots[0].series[0].line_width, Some(1.5));
        assert_eq!(south.point_fills, [(2, 0xFF0000)]);
        // What the chart reads is what the book reads from the cells.
        assert_eq!(book.chart_data(s(), &read), book.chart_data(s(), &chart));
        // Text written in the chart rather than read from cells.
        let mut literal = chart.clone();
        literal
            .set_series_input(0, SeriesPart::Name, "Plan")
            .unwrap();
        let xml = part(&literal, &book, s()).unwrap();
        assert!(xml.contains("<c:tx><c:v>Plan</c:v></c:tx>"));
        assert_eq!(read_back(&xml), literal);
    }

    /// A chart part as Excel writes one, cut down: formatting zcel does
    /// not model around a column chart with a title from a cell.
    const EXCEL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:date1904 val="0"/><c:lang val="en-US"/><c:roundedCorners val="0"/><c:chart><c:title><c:tx><c:strRef><c:f>Sheet1!$A$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Month</c:v></c:pt></c:strCache></c:strRef></c:tx><c:overlay val="0"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="1"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:layout><c:manualLayout><c:x val="0.1"/></c:manualLayout></c:layout><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f></c:strRef></c:tx><c:invertIfNegative val="0"/><c:dLbls><c:showVal val="1"/></c:dLbls><c:errBars><c:errDir val="y"/><c:errBarType val="both"/><c:errValType val="cust"/><c:plus><c:numRef><c:f>Sheet1!$D$2:$D$4</c:f></c:numRef></c:plus></c:errBars><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/></c:numCache></c:numRef></c:val></c:ser><c:gapWidth val="219"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="1"/></c:valAx><c:spPr><a:noFill/></c:spPr></c:plotArea><c:legend><c:legendPos val="r"/><c:overlay val="0"/><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="900"/></a:pPr></a:p></c:txPr></c:legend><c:plotVisOnly val="1"/></c:chart><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1000"/></a:pPr></a:p></c:txPr><c:printSettings><c:headerFooter/></c:printSettings></c:chartSpace>"#;

    fn excel() -> Chart {
        crate::charts::read(EXCEL, zcel_core::chart::OFFICE_ACCENTS).unwrap()
    }

    #[test]
    fn an_untouched_chart_is_left_alone() {
        assert_eq!(patched(EXCEL, &excel(), &book(), s()), None);
    }

    #[test]
    fn a_moved_range_is_written_in_its_place() {
        let mut chart = excel();
        chart
            .set_series_input(0, SeriesPart::Values, "=Sheet1!$C$2:$C$4")
            .unwrap();
        let out = patched(EXCEL, &chart, &book(), s()).unwrap();
        assert_eq!(
            out,
            EXCEL.replace("<c:f>Sheet1!$B$2:$B$4</c:f>", "<c:f>Sheet1!$C$2:$C$4</c:f>"),
            "nothing else changes"
        );
        assert_eq!(patched(&out, &chart, &book(), s()), None);
    }

    #[test]
    fn a_new_title_and_legend_keep_their_look() {
        let mut chart = excel();
        chart.set_title("Sales & costs");
        chart.legend = Some(LegendPos::Bottom);
        let out = patched(EXCEL, &chart, &book(), s()).unwrap();
        check_order(&out);
        // The title's font and the legend's stay.
        assert!(out.contains(r#"<a:defRPr sz="1400" b="1"/>"#));
        assert!(out.contains(r#"<c:legendPos val="b"/><c:overlay val="0"/><c:txPr>"#));
        assert!(out.contains("<a:t>Sales &amp; costs</a:t>"));
        assert!(!out.contains("<c:f>Sheet1!$A$1</c:f>"));
        // The plots are as they were, data labels and error bars included.
        assert!(out.contains(r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#));
        assert!(out.contains("<c:f>Sheet1!$D$2:$D$4</c:f>"));
        let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!(read.title_input(), "Sales & costs");
        assert_eq!(read.legend, Some(LegendPos::Bottom));
        assert_eq!(patched(&out, &chart, &book(), s()), None, "settled");

        // Taken away, then put back.
        chart.set_title("");
        chart.legend = None;
        let out = patched(EXCEL, &chart, &book(), s()).unwrap();
        check_order(&out);
        assert!(!out.contains("<c:title>"));
        assert!(out.contains(r#"<c:autoTitleDeleted val="1"/>"#));
        assert!(!out.contains("<c:legend>"));
        let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!((read.title, read.legend), (None, None));
        chart.set_title("Back");
        chart.legend = Some(LegendPos::Top);
        let again = patched(&out, &chart, &book(), s()).unwrap();
        check_order(&again);
        let read = crate::charts::read(&again, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!(read.title_input(), "Back");
        assert_eq!(read.legend, Some(LegendPos::Top));
    }

    #[test]
    fn a_new_kind_rewrites_the_plot_area_only() {
        let mut chart = excel();
        chart.set_type(ChartType::Line);
        let out = patched(EXCEL, &chart, &book(), s()).unwrap();
        check_order(&out);
        assert!(out.contains("<c:lineChart>") && !out.contains("<c:barChart>"));
        // The plot area's layout and fill, and all outside it, stay.
        assert!(out.contains(
            r#"<c:layout><c:manualLayout><c:x val="0.1"/></c:manualLayout></c:layout><c:lineChart>"#
        ));
        assert!(out.contains(r#"<c:spPr><a:noFill/></c:spPr></c:plotArea>"#));
        assert!(out.contains(r#"<c:printSettings><c:headerFooter/></c:printSettings>"#));
        assert!(
            out.contains("<c:f>Sheet1!$A$1</c:f>"),
            "the title from a cell"
        );
        let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert!(read.same_plots(&chart));
        assert_eq!(read.chart_type(), Some(ChartType::Line));
        // Saving again changes nothing, and a range moved afterwards is
        // patched where the new part has it.
        assert_eq!(patched(&out, &chart, &book(), s()), None);
        chart
            .set_series_input(0, SeriesPart::Categories, "=Sheet1!$A$2:$A$3")
            .unwrap();
        let moved = patched(&out, &chart, &book(), s()).unwrap();
        assert!(moved.contains("<c:f>Sheet1!$A$2:$A$3</c:f>"));
        assert!(moved.contains("<c:f>Sheet1!$B$2:$B$4</c:f>"));
        assert!(moved.contains("<c:f>Sheet1!$A$1</c:f>"));
    }

    #[test]
    fn a_part_with_other_prefixes_gets_its_own_declarations() {
        let xml = EXCEL.replace("c:", "ch:").replace("xmlns:c=", "xmlns:ch=");
        let mut chart = crate::charts::read(&xml, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        chart.legend = None;
        chart.set_title("Plain");
        let out = patched(&xml, &chart, &book(), s()).unwrap();
        assert!(out.contains(&format!(r#"<c:tx xmlns:c="{CHART_NS}">"#)));
        let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!(read.title_input(), "Plain");
        assert_eq!(read.legend, None);
    }

    #[test]
    fn numbers_are_written_plainly() {
        assert_eq!(num(60.), "60");
        assert_eq!(num(0.25), "0.25");
        assert_eq!(num(-3.5), "-3.5");
    }
}
