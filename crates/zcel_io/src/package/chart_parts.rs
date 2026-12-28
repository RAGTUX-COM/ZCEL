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
//! the book, keeping its layout and fill, each series' data labels,
//! trendlines, error bars and extensions, the plots' data labels and the
//! secondary value axis, as far as the new kind can have them (see
//! `Carried`). The patch is worked out from
//! the part as it is each time, so saving again over a saved file
//! changes nothing more.
//!
//! The elements are written in the order the chart schema (ECMA-376
//! part 1, `dml-chart.xsd`) gives, which Excel insists on.

use std::borrow::Cow;
use std::collections::BTreeMap;

use zcel_core::chart::{
    AxisKind, AxisOptions, Blanks, Chart, ChartForm, ChartType, Crossing, DataTable, DateUnit,
    Grouping, LabelSide, LegendPos, Plot, PlotKind, Series, Source, TickMark, of_point,
};
use zcel_core::{Book, DateSystem, SheetId};

use super::{Child, Doc, Tag, children, local, split_element};

mod details;
mod edits;
mod formats;
mod looks;
mod pivot;
pub(crate) mod places;
pub(crate) mod styles;
mod views;

pub(crate) const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The ids of the two axes the plots share.
const CATEGORY_AXIS: u32 = 500_000_001;
const VALUE_AXIS: u32 = 500_000_002;
/// And of the two a plot on the secondary axes has.
const SECONDARY_CATEGORY_AXIS: u32 = 500_000_003;
const SECONDARY_VALUE_AXIS: u32 = 500_000_004;
/// A surface's axis of its series.
const SERIES_AXIS: u32 = 500_000_005;

fn esc(text: &str) -> String {
    quick_xml::escape::escape(text).into_owned()
}

/// A number as chart parts have them.
fn num(n: f64) -> String {
    crate::numbers::text(n)
}

/// Where the chart's data comes from now, for the caches a part carries
/// beside each formula.
struct Data<'a> {
    book: &'a Book,
    sheet: SheetId,
    visible_only: bool,
    /// The chart being written, whose palette colours its series.
    chart: &'a Chart,
}

impl Data<'_> {
    /// `source` as it is read: what a PivotChart's series draw is what they
    /// last read of the table, not all that is in their cells.
    fn read<'s>(&self, source: &'s Source) -> Cow<'s, Source> {
        let own = |s: &Series| {
            [&s.name, &s.categories, &s.values]
                .into_iter()
                .flatten()
                .any(|s| s == source)
        };
        if self.chart.pivot.is_none() || !self.chart.all_series().any(own) {
            return Cow::Borrowed(source);
        }
        Cow::Owned(Source {
            formula: None,
            ..source.clone()
        })
    }

    /// Each point's number, if it is one, and its text.
    fn points(&self, source: &Source, visible_only: bool) -> (Vec<(Option<f64>, String)>, String) {
        let source = &*self.read(source);
        let (points, format) = self.book.chart_source(self.sheet, source, visible_only);
        let format = format.map_or_else(|| "General".to_owned(), |f| f.code().to_owned());
        (points, format)
    }

    /// [`Data::points`] as a chart plots them.
    fn values(&self, source: &Source, visible_only: bool) -> (Vec<(Option<f64>, String)>, String) {
        let source = &*self.read(source);
        let (points, format) = self.book.chart_values(self.sheet, source, visible_only);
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
        let (points, format) = self.values(source, self.visible_only);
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

/// Rich text in the chart's title.
fn rich(text: &str) -> String {
    format!(
        "<c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich>",
        esc(text)
    )
}

/// A title's `tx`: a reference to a cell, or its text.
fn title_text(source: &Source, data: &Data<'_>) -> String {
    match &source.formula {
        Some(_) => format!("<c:tx>{}</c:tx>", data.text(source)),
        None => format!("<c:tx>{}</c:tx>", rich(&source.input())),
    }
}

/// The chart's title, if it shows one: one Excel gives a chart by itself
/// says nothing, as Excel writes it, and shows its words, or the name of
/// the only series.
fn title(data: &Data<'_>) -> Option<String> {
    let text = match &data.chart.title {
        _ if data.chart.has_automatic_title() => String::new(),
        Some(source) => title_text(source, data),
        None => return None,
    };
    Some(format!(
        r#"<c:title>{text}<c:overlay val="{}"/></c:title>"#,
        bool_val(data.chart.title_overlay)
    ))
}

/// The look (`txPr`) a title that says nothing has where the text `rich`
/// was written in it: that of its box and its first paragraph.
fn title_look(rich: &str) -> String {
    let kids = children(rich);
    let of = |name: &str| {
        kids.iter()
            .find(|k| local(&k.name) == name)
            .map(|k| k.xml.as_str())
    };
    let look = of("p")
        .and_then(|p| {
            children(p)
                .into_iter()
                .find(|k| local(&k.name) == "pPr")
                .map(|k| k.xml)
        })
        .unwrap_or_default();
    format!(
        r#"<c:txPr>{}{}<a:p>{look}<a:endParaRPr lang="en-US"/></a:p></c:txPr>"#,
        of("bodyPr").unwrap_or("<a:bodyPr/>"),
        of("lstStyle").unwrap_or("<a:lstStyle/>"),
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

fn legend(pos: LegendPos, chart: &Chart) -> String {
    let gone: String = chart.legend_hidden.iter().map(|n| gone_entry(*n)).collect();
    format!(
        r#"<c:legend><c:legendPos val="{}"/>{gone}<c:overlay val="{}"/></c:legend>"#,
        legend_pos(pos),
        bool_val(chart.legend_overlay)
    )
}

/// Entry `n` of a legend, deleted from it.
fn gone_entry(n: u32) -> String {
    format!(r#"<c:legendEntry><c:idx val="{n}"/><c:delete val="1"/></c:legendEntry>"#)
}

/// Has the entries of a legend among `parts`, what it holds, deleted as
/// `hidden` says: one that is back is as the others are.
fn delete_entries(parts: &mut Vec<Child>, hidden: &[u32], decls: &str) {
    let is_gone = |k: &Child| {
        let kids = children(&k.xml);
        edits::find(&kids, "delete")
            .is_some_and(|i| !matches!(val_of(&kids[i].xml).as_deref(), Some("0" | "false")))
    };
    parts.retain(|k| {
        let n = (local(&k.name) == "legendEntry").then(|| edits::index_of(&k.xml));
        n.is_none_or(|n| n.is_some_and(|n| is_gone(k) == hidden.binary_search(&n).is_ok()))
    });
    for n in hidden {
        let entries = parts
            .iter()
            .enumerate()
            .filter(|(_, k)| local(&k.name) == "legendEntry");
        let mut at = parts
            .iter()
            .position(|k| local(&k.name) == "legendPos")
            .map_or(0, |i| i + 1);
        let mut is_there = false;
        for (i, k) in entries {
            match edits::index_of(&k.xml) {
                Some(other) if other < *n => at = i + 1,
                other => is_there |= other == Some(*n),
            }
        }
        if !is_there {
            parts.insert(at, child("c:legendEntry", declared(&gone_entry(*n), decls)));
        }
    }
}

fn color(rgb: u32) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{rgb:06X}"/></a:solidFill>"#)
}

/// A series' own fill and line, if it has any. In a palette other than
/// the default, a series without a colour of its own is given the
/// palette's (`lined`: on its line), as Excel writes them out.
fn shape(series: &Series, lined: bool, chart: &Chart) -> String {
    let auto = chart.automatic_color(series.index);
    let palette = chart.palette != zcel_core::chart::palette::DEFAULT_PALETTE;
    let tone = || {
        format!(
            "<a:solidFill>{}</a:solidFill>",
            chart.automatic_tone(series.index).xml()
        )
    };
    let paint = |c: Option<u32>, used: bool| match c {
        Some(c) if palette && c == auto => tone(),
        Some(c) => color(c),
        None if palette && used => tone(),
        None => String::new(),
    };
    let on_line = lined && !series.no_line;
    let fill = paint(series.fill, !on_line);
    let line_paint = paint(series.line, on_line);
    let line = if series.no_line || !line_paint.is_empty() || series.line_width.is_some() {
        let width = series
            .line_width
            .map(|w| format!(r#" w="{}""#, (w * 12_700.).round() as i64))
            .unwrap_or_default();
        let paint = if series.no_line {
            "<a:noFill/>".to_owned()
        } else {
            line_paint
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

fn series_xml(plot: &Plot, series: &Series, data: &Data<'_>, carried: &Carried) -> String {
    let mut out = format!(
        r#"<c:ser><c:idx val="{0}"/><c:order val="{0}"/>"#,
        series.index
    );
    if let Some(name) = &series.name {
        out += &data.series_name(name);
    }
    let lined = data.chart.is_lined(plot);
    match carried.shapes.iter().find(|(i, _)| *i == series.index) {
        Some((_, kept)) => out += kept,
        None => out += &shape(series, lined, data.chart),
    }
    let pie = matches!(plot.kind, PlotKind::Pie { .. });
    if pie && series.detail.explosion > 0 {
        out += &format!(r#"<c:explosion val="{}"/>"#, series.detail.explosion);
    }
    let bubbles = matches!(plot.kind, PlotKind::Bubble { .. });
    if bubbles || matches!(plot.kind, PlotKind::Bar { .. }) {
        out += r#"<c:invertIfNegative val="0"/>"#;
    }
    if lined && let Some(markers) = series.markers {
        out += if markers {
            r#"<c:marker><c:symbol val="circle"/><c:size val="5"/></c:marker>"#
        } else {
            r#"<c:marker><c:symbol val="none"/></c:marker>"#
        };
    }
    // Points of their own colours; in a palette other than the default,
    // every slice of a pie (or point that varies), as Excel writes them.
    let varies = pie || (plot.vary_colors && plot.series.len() == 1);
    let chart = data.chart;
    let count = if varies && chart.palette != zcel_core::chart::palette::DEFAULT_PALETTE {
        series
            .values
            .as_ref()
            .map_or(0, |v| data.points(v, data.visible_only).0.len() as u32)
    } else {
        0
    };
    let mut points: BTreeMap<u32, String> = series
        .point_fills
        .iter()
        .map(|(i, fill)| (*i, color(*fill)))
        .collect();
    for p in 0..count {
        points.entry(p).or_insert_with(|| {
            let tone = chart.automatic_point_tone(p, count).xml();
            format!("<a:solidFill>{tone}</a:solidFill>")
        });
    }
    // And slices pulled out by themselves.
    for (p, _) in series.detail.exploded.iter().filter(|_| pie) {
        points.entry(*p).or_default();
    }
    for (index, fill) in points {
        let pulled = of_point(&series.detail.exploded, index)
            .filter(|_| pie)
            .map(|by| format!(r#"<c:explosion val="{by}"/>"#))
            .unwrap_or_default();
        let fill = match fill.is_empty() {
            true => fill,
            false => format!("<c:spPr>{fill}</c:spPr>"),
        };
        out += &format!(r#"<c:dPt><c:idx val="{index}"/>{pulled}{fill}</c:dPt>"#);
    }
    let solid = chart.view.is_some();
    let kept = carried.series_parts(series.index, &plot.kind, solid);
    out += &kept.before_data;
    let (cat, val) = if plot.kind.has_x_values() {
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
    if bubbles {
        // Bubbles all alike have sizes of 1, as Excel writes them.
        let ones = || {
            let points = series
                .values
                .as_ref()
                .map_or(0, |v| data.points(v, data.visible_only).0.len());
            Source {
                cached: vec![Some(zcel_core::chart::Datum::Number(1.)); points],
                ..Source::default()
            }
        };
        let sizes = series.sizes.clone().unwrap_or_else(ones);
        out += &format!(
            r#"<c:bubbleSize>{}</c:bubbleSize><c:bubble3D val="0"/>"#,
            data.numbers(&sizes)
        );
    }
    if plot.kind.is_lined() && !matches!(plot.kind, PlotKind::Radar { .. }) {
        out += &format!(r#"<c:smooth val="{}"/>"#, bool_val(series.smooth));
    }
    out + &kept.ext + "</c:ser>"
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

/// The fills of up and down bars in Excel's default style.
const BAR_FILLS: (Option<u32>, Option<u32>) = (Some(0xFFFFFF), Some(0x595959));

/// What a plot draws between its series, as elements after them.
fn plot_lines(plot: &Plot, chart: &Chart) -> String {
    let lines = &plot.lines;
    let mut out = String::new();
    let line_like = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Stock);
    if lines.drop && (line_like || matches!(plot.kind, PlotKind::Area { .. })) {
        out += "<c:dropLines/>";
    }
    if !line_like {
        return out;
    }
    if lines.high_low {
        out += "<c:hiLowLines/>";
    }
    if let Some(bars) = &lines.up_down {
        // Those of the style are left to it, with their edges.
        let styled = chart.style.is_some() && (bars.up, bars.down) == BAR_FILLS;
        let fill = |c: Option<u32>| {
            c.filter(|_| !styled)
                .map(|c| format!("<c:spPr>{}</c:spPr>", color(c)))
                .unwrap_or_default()
        };
        out += &format!(
            r#"<c:upDownBars><c:gapWidth val="{}"/><c:upBars>{}</c:upBars><c:downBars>{}</c:downBars></c:upDownBars>"#,
            (bars.gap * 100.).round().clamp(0., 500.) as u32,
            fill(bars.up),
            fill(bars.down),
        );
    }
    out
}

/// A plot as its chart element (`barChart`, `lineChart`...); `None` for
/// a kind zcel cannot write.
fn plot_xml(plot: &Plot, data: &Data<'_>, carried: &Carried) -> Option<String> {
    let mut series: String = plot
        .series
        .iter()
        .map(|s| series_xml(plot, s, data, carried))
        .collect();
    // The plot's own data labels come after its series, but a surface has
    // none.
    if let Some(labels) = &carried.labels[usize::from(plot.secondary)]
        && !matches!(plot.kind, PlotKind::Surface { .. })
    {
        series += &labels_for(labels, &plot.kind, data.chart.view.is_some());
    }
    series += &plot_lines(plot, data.chart);
    let vary = format!(r#"<c:varyColors val="{}"/>"#, bool_val(plot.vary_colors));
    let (cat_id, val_id) = if plot.secondary {
        (SECONDARY_CATEGORY_AXIS, SECONDARY_VALUE_AXIS)
    } else {
        (CATEGORY_AXIS, VALUE_AXIS)
    };
    let axes = format!(r#"<c:axId val="{cat_id}"/><c:axId val="{val_id}"/>"#);
    if let Some(view) = &data.chart.view {
        return views::plot_xml(plot, view, data.chart, &vary, &series, &axes);
    }
    Some(match &plot.kind {
        PlotKind::Bar {
            horizontal,
            grouping: g,
            ..
        } => {
            let overlap = edits::overlap(plot)
                .map(|o| format!(r#"<c:overlap val="{o}"/>"#))
                .unwrap_or_default();
            let lines = if plot.lines.series {
                "<c:serLines/>"
            } else {
                ""
            };
            format!(
                r#"<c:barChart><c:barDir val="{}"/><c:grouping val="{}"/>{vary}{series}<c:gapWidth val="{}"/>{overlap}{lines}{axes}</c:barChart>"#,
                if *horizontal { "bar" } else { "col" },
                grouping(*g, true),
                edits::gap(plot).unwrap_or(150),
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
            let smooth = plot.series.iter().any(|s| s.smooth);
            let style = match (lines, markers) {
                // Excel's name for smooth lines, marked or not.
                (true, _) if smooth => "smoothMarker",
                (true, true) => "lineMarker",
                (true, false) => "line",
                (false, _) => "marker",
            };
            format!(
                r#"<c:scatterChart><c:scatterStyle val="{style}"/>{vary}{series}{axes}</c:scatterChart>"#
            )
        }
        PlotKind::Bubble {
            scale,
            by_width,
            negative,
        } => format!(
            r#"<c:bubbleChart>{vary}{series}<c:bubbleScale val="{}"/><c:showNegBubbles val="{}"/>{}{axes}</c:bubbleChart>"#,
            (scale * 100.).round().clamp(0., 300.) as u32,
            bool_val(*negative),
            if *by_width {
                r#"<c:sizeRepresents val="w"/>"#
            } else {
                ""
            },
        ),
        PlotKind::Radar { markers, filled } => format!(
            r#"<c:radarChart><c:radarStyle val="{}"/>{vary}{series}{axes}</c:radarChart>"#,
            match (filled, markers) {
                (true, _) => "filled",
                (false, true) => "marker",
                (false, false) => "standard",
            }
        ),
        PlotKind::Stock => format!("<c:stockChart>{series}{axes}</c:stockChart>"),
        PlotKind::Surface { wireframe } => format!(
            r#"<c:surfaceChart><c:wireframe val="{}"/>{series}{axes}<c:axId val="{SERIES_AXIS}"/></c:surfaceChart>"#,
            bool_val(*wireframe)
        ),
        PlotKind::Extended(_) | PlotKind::Other(_) => return None,
    })
}

/// Which side of the plot an axis is on.
#[derive(Clone, Copy)]
enum Side {
    Bottom,
    Left,
}

/// An axis' title: the text written on it, or the cell it reads.
fn axis_title(source: &Source, turned: bool, data: &Data<'_>) -> String {
    let tx = match &source.formula {
        Some(_) => data.text(source),
        None => edits::retitled(None, &source.input(), turned, ""),
    };
    format!(
        "<c:title><c:tx>{tx}</c:tx>{}</c:title>",
        edits::title_look(turned)
    )
}

fn axis_common(id: u32, opts: &AxisOptions, side: Side, data: &Data<'_>) -> String {
    let mut out = format!(
        r#"<c:axId val="{id}"/><c:scaling>{}<c:orientation val="{}"/>"#,
        log_base(opts),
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
    if opts.minor_gridlines {
        out += "<c:minorGridlines/>";
    }
    if let Some(title) = &opts.title {
        out += &axis_title(title, matches!(side, Side::Left), data);
    }
    out
}

/// The base of a logarithmic axis, in its scaling.
fn log_base(opts: &AxisOptions) -> String {
    opts.log
        .map(|base| format!(r#"<c:logBase val="{}"/>"#, num(base)))
        .unwrap_or_default()
}

/// Where an axis crosses the other of its pair.
fn crosses(at: Crossing) -> String {
    match at {
        Crossing::Auto => r#"<c:crosses val="autoZero"/>"#.to_owned(),
        Crossing::Min => r#"<c:crosses val="min"/>"#.to_owned(),
        Crossing::Max => r#"<c:crosses val="max"/>"#.to_owned(),
        Crossing::At(v) => format!(r#"<c:crossesAt val="{}"/>"#, num(v)),
    }
}

fn blanks(blanks: Blanks) -> &'static str {
    match blanks {
        Blanks::Gap => "gap",
        Blanks::Zero => "zero",
        Blanks::Joined => "span",
    }
}

fn tick_mark(ticks: TickMark) -> &'static str {
    match ticks {
        TickMark::None => "none",
        TickMark::Inside => "in",
        TickMark::Outside => "out",
        TickMark::Cross => "cross",
    }
}

/// Which side of the plot the labels of an axis are on.
fn label_side(side: LabelSide) -> &'static str {
    match side {
        LabelSide::Near => "nextTo",
        LabelSide::Low => "low",
        LabelSide::High => "high",
        LabelSide::None => "none",
    }
}

fn ticks(opts: &AxisOptions, cross: u32) -> String {
    let marks = tick_mark(opts.ticks.unwrap_or(TickMark::None));
    let minor = tick_mark(opts.minor_ticks.unwrap_or(TickMark::None));
    let labels = label_side(opts.labels);
    let crosses = crosses(opts.crosses);
    format!(
        r#"<c:majorTickMark val="{marks}"/><c:minorTickMark val="{minor}"/><c:tickLblPos val="{labels}"/><c:crossAx val="{cross}"/>{crosses}"#
    )
}

fn category_axis(opts: &AxisOptions, side: Side, data: &Data<'_>) -> String {
    let format = opts
        .format
        .as_deref()
        .map(|f| format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(f)))
        // Those of the cells.
        .unwrap_or_else(|| r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#.to_owned());
    let xml = format!(
        r#"<c:catAx>{}{format}{}<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx>"#,
        axis_common(CATEGORY_AXIS, opts, side, data),
        ticks(opts, VALUE_AXIS)
    );
    of_kind(&xml, opts, data, "").unwrap_or(xml)
}

/// A category axis as one of `kind`: of dates when it is told to be or its
/// categories are.
fn of_kind(xml: &str, opts: &AxisOptions, data: &Data<'_>, decls: &str) -> Option<String> {
    let kind = opts.kind;
    let (mut tag, _) = super::split_element(xml)?;
    let unit = data
        .chart
        .date_unit(&data.book.chart_data(data.sheet, data.chart));
    let dated = kind == AxisKind::Date || (kind == AxisKind::Auto && unit.is_some());
    let name = if dated { "dateAx" } else { "catAx" };
    let own = local(&tag.name).to_owned();
    tag.name = format!("{}{name}", tag.name.strip_suffix(own.as_str())?);
    let mut kids = children(xml);
    let gone: &[&str] = match dated {
        true => &["lblAlgn", "tickLblSkip", "tickMarkSkip", "noMultiLvlLbl"],
        false => &[
            "baseTimeUnit",
            "majorUnit",
            "majorTimeUnit",
            "minorUnit",
            "minorTimeUnit",
        ],
    };
    kids.retain(|k| local(&k.name) != "auto" && !gone.contains(&local(&k.name)));
    let auto = u8::from(kind == AxisKind::Auto);
    let mut own = vec![("auto", auto.to_string())];
    if dated {
        let named = |unit: DateUnit| match unit {
            DateUnit::Days => "days".to_owned(),
            DateUnit::Months => "months".to_owned(),
            DateUnit::Years => "years".to_owned(),
        };
        own.push(("baseTimeUnit", named(unit.unwrap_or(DateUnit::Days))));
        for (size, unit, of, time) in [
            (
                "majorUnit",
                opts.major_unit,
                opts.major_time,
                "majorTimeUnit",
            ),
            (
                "minorUnit",
                opts.minor_unit,
                opts.minor_time,
                "minorTimeUnit",
            ),
        ] {
            if let Some(unit) = unit {
                own.push((size, num(unit)));
                own.extend(of.map(|of| (time, named(of))));
            }
        }
    } else {
        own.push(("lblAlgn", "ctr".to_owned()));
        own.push(("noMultiLvlLbl", "0".to_owned()));
    }
    for (name, val) in own {
        if kids.iter().any(|k| local(&k.name) == name) {
            continue;
        }
        let end = styles::AXIS.iter().position(|n| *n == name).unwrap_or(0);
        let at = edits::after(&kids, &styles::AXIS[..end], kids.len());
        let xml = declared(&format!(r#"<c:{name} val="{val}"/>"#), decls);
        kids.insert(at, child(&format!("c:{name}"), xml));
    }
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    Some(tag.to_xml(&inner))
}

/// Whether the plots on the primary or the secondary axes show each
/// category as shares of 100%.
fn percent(chart: &Chart, secondary: bool) -> bool {
    let of = |p: &Plot| p.kind.grouping() == Grouping::PercentStacked;
    chart
        .plots
        .iter()
        .any(|p| p.secondary == secondary && of(p))
}

/// A value axis' number format: its own, or the data's, which for shares
/// of 100% is a percentage.
fn value_format(opts: &AxisOptions, percent: bool) -> String {
    match &opts.format {
        Some(f) => format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(f)),
        None if percent => r#"<c:numFmt formatCode="0%" sourceLinked="1"/>"#.to_owned(),
        None => r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#.to_owned(),
    }
}

/// How far apart a value axis' marks are, and what its labels count in.
fn units(opts: &AxisOptions) -> String {
    let mut out = String::new();
    for (name, unit) in [
        ("majorUnit", opts.major_unit),
        ("minorUnit", opts.minor_unit),
    ] {
        if let Some(unit) = unit {
            out += &format!(r#"<c:{name} val="{}"/>"#, num(unit));
        }
    }
    out + &display_units(opts).unwrap_or_default()
}

/// What a value axis' labels count in, as Excel writes it with its label.
fn display_units(opts: &AxisOptions) -> Option<String> {
    let units = opts.counted_in()?;
    let named = zcel_core::chart::UNITS.iter().find(|u| u.2 == units);
    let units = match named {
        Some((name, ..)) => format!(r#"<c:builtInUnit val="{name}"/>"#),
        None => format!(r#"<c:custUnit val="{}"/>"#, num(units)),
    };
    let label = match opts.units_label {
        true => format!(
            "<c:dispUnitsLbl>{}</c:dispUnitsLbl>",
            edits::title_text(true)
        ),
        false => String::new(),
    };
    Some(format!("<c:dispUnits>{units}{label}</c:dispUnits>"))
}

fn value_axis(
    id: u32,
    cross: u32,
    opts: &AxisOptions,
    side: Side,
    between: bool,
    data: &Data<'_>,
) -> String {
    let format = value_format(opts, percent(data.chart, id == SECONDARY_VALUE_AXIS));
    let unit = units(opts);
    format!(
        r#"<c:valAx>{}{format}{}<c:crossBetween val="{}"/>{unit}</c:valAx>"#,
        axis_common(id, opts, side, data),
        ticks(opts, cross),
        if between { "between" } else { "midCat" }
    )
}

/// The axis of a surface's series ([`SERIES_AXIS`]), and of the series
/// of another chart that stand one behind another.
const SERIES_AXIS_XML: &str = r#"<c:serAx><c:axId val="500000005"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="500000002"/><c:crosses val="autoZero"/></c:serAx>"#;

/// How a surface chart is looked at, from right above, and its walls:
/// what makes Excel's surface a contour. They come before its plot area.
const FROM_ABOVE: [(&str, &str); 4] = [
    (
        "view3D",
        r#"<c:view3D><c:rotX val="90"/><c:rotY val="0"/><c:rAngAx val="0"/><c:perspective val="0"/></c:view3D>"#,
    ),
    ("floor", r#"<c:floor><c:thickness val="0"/></c:floor>"#),
    (
        "sideWall",
        r#"<c:sideWall><c:thickness val="0"/></c:sideWall>"#,
    ),
    (
        "backWall",
        r#"<c:backWall><c:thickness val="0"/></c:backWall>"#,
    ),
];

fn is_surface(chart: &Chart) -> bool {
    chart
        .plots
        .iter()
        .any(|p| matches!(p.kind, PlotKind::Surface { .. }))
}

/// The style a part is written in: the chart's own, or for a surface
/// chart, which has none, the look Excel makes one in.
fn look(chart: &Chart) -> Option<u32> {
    chart
        .style
        .or_else(|| is_surface(chart).then_some(styles::SURFACE))
}

/// The table of a chart's values, with all its borders, as Excel's.
fn data_table(table: DataTable) -> String {
    format!(
        r#"<c:dTable><c:showHorzBorder val="1"/><c:showVertBorder val="1"/><c:showOutline val="1"/><c:showKeys val="{}"/></c:dTable>"#,
        bool_val(table.keys)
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
    carried: &Carried,
) -> Option<String> {
    let plots: String = chart
        .plots
        .iter()
        .filter_map(|p| plot_xml(p, data, carried))
        .collect();
    if plots.is_empty() {
        return None;
    }
    let kinds = || chart.plots.iter().map(|p| &p.kind);
    let sideways = kinds().any(|k| {
        matches!(
            k,
            PlotKind::Bar {
                horizontal: true,
                ..
            }
        )
    });
    let scatter = kinds().any(PlotKind::has_x_values);
    let surface = is_surface(chart);
    let between = !(scatter || surface) && !kinds().all(|k| matches!(k, PlotKind::Area { .. }));
    let secondary = if chart.plots.iter().any(|p| p.secondary) {
        secondary_axes(
            scatter,
            sideways,
            between,
            carried.secondary_value_axis.as_deref(),
            chart,
            data,
        )
    } else {
        String::new()
    };
    let axes = if kinds().all(|k| matches!(k, PlotKind::Pie { .. } | PlotKind::Other(_))) {
        String::new()
    } else if scatter {
        // Two value axes, the one along the bottom standing for
        // categories.
        value_axis(
            CATEGORY_AXIS,
            VALUE_AXIS,
            &chart.category_axis,
            Side::Bottom,
            false,
            data,
        ) + &value_axis(
            VALUE_AXIS,
            CATEGORY_AXIS,
            &chart.value_axis,
            Side::Left,
            false,
            data,
        )
    } else {
        let (cat_side, val_side) = if sideways {
            (Side::Left, Side::Bottom)
        } else {
            (Side::Bottom, Side::Left)
        };
        category_axis(&chart.category_axis, cat_side, data)
            + &value_axis(
                VALUE_AXIS,
                CATEGORY_AXIS,
                &chart.value_axis,
                val_side,
                between,
                data,
            )
            + &views::series_axis(chart)
    };
    Some(format!(
        "<c:plotArea>{}{plots}{axes}{secondary}{}{}</c:plotArea>",
        layout.unwrap_or("<c:layout/>"),
        chart.data_table.map(data_table).unwrap_or_default(),
        fill.unwrap_or_default()
    ))
}

/// A whole chart part for `chart`, on `sheet` of `book`; `None` if none
/// of its plots is of a kind zcel can write.
pub(crate) fn part(chart: &Chart, book: &Book, sheet: SheetId) -> Option<String> {
    let _once = crate::charts::ReadOnce::new();
    let xml = part_alone(chart, book, sheet)?;
    let xml = pivot::dressed(&xml, chart, book).unwrap_or(xml);
    let xml = formatted(&xml, chart).unwrap_or(xml);
    Some(places::apply(&xml, chart).unwrap_or(xml))
}

/// `xml`, the part of `chart`, with what was set by hand on its parts.
fn formatted(xml: &str, chart: &Chart) -> Option<String> {
    formats::apply(xml, chart, &|xml| {
        styles::restyle(xml, chart, look(chart)?, false)
    })
}

/// `chart` with `part` put back as its style has it (Reset to Match
/// Style): what is drawn of it, and what is written. `None` when zcel
/// has no style for the chart.
pub(crate) fn reset(
    chart: &Chart,
    part: zcel_core::chart::Part,
    book: &Book,
    sheet: SheetId,
) -> Option<Chart> {
    let id = look(chart).filter(|id| styles::has_style(chart, *id))?;
    // In its style with nothing of its own: no colours set by hand.
    let mut bare = chart.clone();
    bare.formats.clear();
    for s in bare.plots.iter_mut().flat_map(|p| &mut p.series) {
        s.fill = None;
        s.line = None;
        s.point_fills.clear();
    }
    let styled = styled(&bare, id, false, book, sheet)?;
    let mut out = chart.clone();
    out.reset_part(part, &styled);
    Some(out)
}

/// [`part`] but for what it says of a PivotChart's table.
fn part_alone(chart: &Chart, book: &Book, sheet: SheetId) -> Option<String> {
    let plain = plain_part(chart, book, sheet)?;
    // In its style, as Excel writes a new chart, and then as the chart
    // is where it differs from the style's (its legend, own colours...):
    // a chart drawn as its style draws it (`styled`) keeps the style.
    let styled = look(chart)
        .and_then(|id| styles::restyle(&plain, chart, id, false))
        .unwrap_or(plain);
    let placed = placed(chart, &styled);
    Some(reconciled(&styled, &placed, book, sheet, chart.palette).unwrap_or(styled))
}

/// `chart` with its series those of the part `xml`, one by one, in the
/// places the part has them.
fn placed(chart: &Chart, xml: &str) -> Chart {
    let mut placed = chart.clone();
    if let Some(read) = crate::charts::read_like(xml, chart) {
        for (s, t) in placed
            .plots
            .iter_mut()
            .flat_map(|p| &mut p.series)
            .zip(read.all_series())
        {
            for (mine, theirs) in [
                (&mut s.name, &t.name),
                (&mut s.categories, &t.categories),
                (&mut s.values, &t.values),
                (&mut s.sizes, &t.sizes),
            ] {
                if let (Some(mine), Some(theirs)) = (mine.as_mut(), theirs) {
                    mine.slot = theirs.slot;
                }
            }
        }
    }
    placed
}

/// `chart` as its style leaves it, `read` being the chart read from a
/// part put in the style: how its series are drawn (colours, line
/// widths, markers, lines left out) and, when the style is picked for it
/// (`picked`), what it shows (data labels, the legend, which axes and
/// gridlines show). A style picked from Excel's gallery clears colours set
/// by hand; a chart of a new kind keeps its own.
fn as_styled(chart: &Chart, read: &Chart, picked: bool) -> Chart {
    let mut out = chart.clone();
    out.painted = read.painted.clone();
    if picked {
        out.legend = read.legend;
        out.title_overlay = read.title_overlay;
        out.legend_overlay = read.legend_overlay;
        out.legend_hidden.clone_from(&read.legend_hidden);
        // The gallery takes away what was set by hand.
        out.formats.clear();
    }
    for (axis, theirs) in [
        (&mut out.category_axis, &read.category_axis),
        (&mut out.value_axis, &read.value_axis),
        (&mut out.secondary_value_axis, &read.secondary_value_axis),
        (
            &mut out.secondary_category_axis,
            &read.secondary_category_axis,
        ),
    ] {
        if picked {
            axis.deleted = theirs.deleted;
            axis.gridlines = theirs.gridlines;
            axis.minor_gridlines = theirs.minor_gridlines;
        }
        axis.ticks = theirs.ticks;
        axis.minor_ticks = theirs.minor_ticks;
    }
    for (plot, theirs) in out.plots.iter_mut().zip(&read.plots) {
        plot.kind = theirs.kind.clone();
        plot.lines = theirs.lines.clone();
        for (s, t) in plot.series.iter_mut().zip(&theirs.series) {
            let auto = chart.automatic_color(s.index);
            let own = |c: Option<u32>| !picked && c.is_some_and(|c| c != auto);
            if !own(s.fill) {
                s.fill = t.fill;
            }
            if !own(s.line) {
                s.line = t.line;
            }
            if picked {
                s.point_fills.clone_from(&t.point_fills);
                s.set_labels(t.labels().cloned());
            }
            s.markers = t.markers;
            s.line_width = t.line_width;
            s.no_line = t.no_line;
        }
    }
    // What was set by hand on parts is drawn over the style's look.
    out.repaint_formats();
    out
}

/// The chart as the book has it put in the style `id` (when zcel has it
/// for the chart's kind) as `part` writes it, and as that style leaves
/// it (see [`as_styled`]): `picked` when the style is picked from the
/// gallery, else the chart's own, kept for a new kind.
pub(crate) fn styled(
    chart: &Chart,
    id: u32,
    picked: bool,
    book: &Book,
    sheet: SheetId,
) -> Option<Chart> {
    let mut chart = chart.clone();
    chart.style = Some(id);
    if picked {
        // Colours set by hand go, as the gallery takes them away.
        for s in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
            s.fill = None;
            s.line = None;
            s.point_fills.clear();
        }
    }
    let plain = plain_part(&chart, book, sheet)?;
    let xml = styles::restyle(&plain, &chart, id, picked)?;
    let read = crate::charts::read_like(&xml, &chart)?;
    Some(as_styled(&chart, &read, picked))
}

fn plain_part(chart: &Chart, book: &Book, sheet: SheetId) -> Option<String> {
    let data = Data {
        book,
        sheet,
        visible_only: chart.visible_only,
        chart,
    };
    let plot_area = plot_area(chart, &data, None, None, &Carried::default())?;
    let title = title(&data).unwrap_or_default();
    let legend = chart
        .legend
        .map(|pos| legend(pos, chart))
        .unwrap_or_default();
    Some(format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<c:chartSpace xmlns:c="{c}" xmlns:a="{a}" xmlns:r="{r}">"#,
            r#"<c:date1904 val="{date1904}"/><c:roundedCorners val="0"/>"#,
            r#"<c:chart>{title}<c:autoTitleDeleted val="{deleted}"/>{view}{plot_area}{legend}"#,
            r#"<c:plotVisOnly val="{visible}"/><c:dispBlanksAs val="{blanks}"/></c:chart>"#,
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
        blanks = blanks(chart.blanks),
        title = title,
        view = views::chart_xml(chart)
            .map(|parts| parts.map(|(_, xml)| xml).concat())
            .unwrap_or_default(),
        plot_area = plot_area,
        legend = legend,
    ))
}

// ---- What a rewritten plot area keeps ------------------------------------

/// What the plot area a part had gives the one written in its place: the
/// elements zcel keeps without drawing them, as the file wrote them.
#[derive(Default)]
struct Carried {
    /// Each series' data labels, trendlines, error bars and extensions,
    /// by its index (`idx`).
    series: Vec<(u32, Vec<super::Child>)>,
    /// The data labels of the primary plot, and of the secondary one.
    labels: [Option<String>; 2],
    /// The look (`spPr`) of each series that is drawn as it was, by its
    /// index.
    shapes: Vec<(u32, String)>,
    /// The secondary value axis, which holds its scale and look.
    secondary_value_axis: Option<String>,
}

/// What a series gets from the one it was: what goes before its data and
/// what goes at its end.
struct SeriesParts {
    before_data: String,
    ext: String,
}

/// The `val` of an empty element as written.
fn val_of(xml: &str) -> Option<String> {
    Tag::parse(xml)?.get("val")
}

/// The ids of the axes a plot's element names.
fn axis_ids(kids: &[super::Child]) -> Vec<String> {
    kids.iter()
        .filter(|k| local(&k.name) == "axId")
        .filter_map(|k| val_of(&k.xml))
        .collect()
}

impl Carried {
    fn from_plot_area(area: &[super::Child]) -> Self {
        let mut carried = Self::default();
        let plots: Vec<Vec<super::Child>> = area
            .iter()
            .filter(|c| local(&c.name).ends_with("Chart"))
            .map(|c| children(&c.xml))
            .collect();
        let primary = plots
            .iter()
            .map(|kids| axis_ids(kids))
            .find(|ids| !ids.is_empty())
            .unwrap_or_default();
        for kids in &plots {
            let ids = axis_ids(kids);
            let secondary = !ids.is_empty() && ids != primary;
            for kid in kids {
                match local(&kid.name) {
                    "ser" => {
                        let parts = children(&kid.xml);
                        let Some(index) = parts
                            .iter()
                            .find(|p| local(&p.name) == "idx")
                            .and_then(|p| val_of(&p.xml)?.parse().ok())
                        else {
                            continue;
                        };
                        let kept = parts
                            .into_iter()
                            .filter(|p| {
                                matches!(
                                    local(&p.name),
                                    "dLbls" | "trendline" | "errBars" | "extLst"
                                )
                            })
                            .collect();
                        carried.series.push((index, kept));
                    }
                    "dLbls" => {
                        let slot = &mut carried.labels[usize::from(secondary)];
                        slot.get_or_insert_with(|| kid.xml.clone());
                    }
                    _ => {}
                }
            }
            // A plot names its category (or x) axis first, then its value
            // axis.
            if secondary && carried.secondary_value_axis.is_none() {
                carried.secondary_value_axis = ids.get(1).and_then(|id| {
                    area.iter()
                        .filter(|c| local(&c.name) == "valAx")
                        .find(|c| axis_ids(&children(&c.xml)).first() == Some(id))
                        .map(|c| c.xml.clone())
                });
            }
        }
        carried
    }

    /// Keeps the look of the series that `chart` has in plots of the kind
    /// they had in `was`, with the colours and lines they had.
    fn keep_shapes(&mut self, was: &Chart, chart: &Chart, area: &[super::Child]) {
        if (was.view, was.palette, was.accents) != (chart.view, chart.palette, chart.accents) {
            return;
        }
        let look = |s: &Series| (s.fill, s.line, s.no_line, s.line_width);
        let of = |chart: &Chart, index: u32| {
            chart.plots.iter().find_map(|p| {
                let s = p.series.iter().find(|s| s.index == index)?;
                Some((std::mem::discriminant(&p.kind), look(s)))
            })
        };
        for plot in area.iter().filter(|c| local(&c.name).ends_with("Chart")) {
            for ser in children(&plot.xml) {
                let parts = children(&ser.xml);
                let Some(index) = edits::index_of(&ser.xml).filter(|_| local(&ser.name) == "ser")
                else {
                    continue;
                };
                let drawn = of(was, index);
                if drawn.is_some() && drawn == of(chart, index) {
                    let shape = parts.into_iter().find(|p| local(&p.name) == "spPr");
                    self.shapes.extend(shape.map(|p| (index, p.xml)));
                }
            }
        }
    }

    /// The parts the series of `index` keeps in a plot of `kind`, `solid`
    /// one in three dimensions, where Excel has neither trendlines nor
    /// error bars.
    fn series_parts(&self, index: u32, kind: &PlotKind, solid: bool) -> SeriesParts {
        let mut parts = SeriesParts {
            before_data: String::new(),
            ext: String::new(),
        };
        let Some((_, kept)) = self.series.iter().find(|(i, _)| *i == index) else {
            return parts;
        };
        // Excel has no trendlines on stacked plots.
        let form = ChartForm::of(&Plot::new(kind.clone(), Vec::new()));
        let trendlines = !solid && form.is_none_or(ChartForm::has_trendlines);
        let bars = !solid && form.is_none_or(ChartForm::has_error_bars);
        let mut error_bars = 0;
        for kid in kept {
            match local(&kid.name) {
                // A surface's points are not labelled.
                "dLbls" if matches!(kind, PlotKind::Surface { .. }) => {}
                "dLbls" => parts.before_data += &labels_for(&kid.xml, kind, solid),
                "trendline" if trendlines => parts.before_data += &kid.xml,
                "errBars" if bars => {
                    // A bar or line series has error bars along its values
                    // only, one set.
                    if let Some(xml) = error_bars_for(&kid.xml, kind)
                        && (error_bars == 0 || kind.has_x_values())
                    {
                        parts.before_data += &xml;
                        error_bars += 1;
                    }
                }
                "extLst" => parts.ext = ext_for(&kid.xml, kind),
                _ => {}
            }
        }
        parts
    }
}

/// The label positions a plot of `kind` allows (`ST_DLblPos`, as Excel
/// takes them). Of those in three dimensions (`solid`) only a pie does.
fn label_positions(kind: &PlotKind, solid: bool) -> &'static [&'static str] {
    match kind {
        PlotKind::Pie { .. } => match kind {
            PlotKind::Pie { hole, .. } if *hole > 0. => &[],
            _ => &["bestFit", "ctr", "inEnd", "outEnd"],
        },
        _ if solid => &[],
        PlotKind::Bar {
            grouping: Grouping::Standard,
            ..
        } => &["ctr", "inBase", "inEnd", "outEnd"],
        PlotKind::Bar { .. } => &["ctr", "inBase", "inEnd"],
        PlotKind::Line { .. }
        | PlotKind::Scatter { .. }
        | PlotKind::Bubble { .. }
        | PlotKind::Stock => &["ctr", "l", "r", "t", "b"],
        PlotKind::Area { .. }
        | PlotKind::Radar { .. }
        | PlotKind::Surface { .. }
        | PlotKind::Extended(_)
        | PlotKind::Other(_) => &[],
    }
}

/// Data labels (`dLbls`, or one `dLbl`) for a plot of `kind`: a position
/// it does not allow goes, leaving the kind's own, as Excel does.
fn labels_for(xml: &str, kind: &PlotKind, solid: bool) -> String {
    let allowed = label_positions(kind, solid);
    let kids = children(xml);
    let mut changed = false;
    let kept: Vec<super::Child> = kids
        .into_iter()
        .filter_map(|mut k| match local(&k.name) {
            "dLblPos" => {
                let ok = val_of(&k.xml).is_some_and(|v| allowed.contains(&v.as_str()));
                changed |= !ok;
                ok.then_some(k)
            }
            "dLbl" => {
                let new = labels_for(&k.xml, kind, solid);
                changed |= new != k.xml;
                k.xml = new;
                Some(k)
            }
            _ => Some(k),
        })
        .collect();
    if changed {
        rebuilt(xml, &kept).unwrap_or_else(|| xml.to_owned())
    } else {
        xml.to_owned()
    }
}

/// Error bars for a series of a plot of `kind`, `None` if it cannot have
/// them: only a scatter series has them along x. Excel names the
/// direction for every kind but bars, whose bars run along the values.
fn error_bars_for(xml: &str, kind: &PlotKind) -> Option<String> {
    let mut kids = children(xml);
    let dir = kids.iter().position(|k| local(&k.name) == "errDir");
    let along_x = dir.and_then(|i| val_of(&kids[i].xml)).as_deref() == Some("x");
    if along_x && !kind.has_x_values() {
        return None;
    }
    match (kind, dir) {
        (PlotKind::Bar { .. }, Some(i)) => {
            kids.remove(i);
        }
        (PlotKind::Bar { .. }, None) => return Some(xml.to_owned()),
        (_, Some(_)) => return Some(xml.to_owned()),
        (_, None) => {
            let name = Tag::parse(xml)?.name;
            let prefix = name.strip_suffix("errBars").unwrap_or_default();
            kids.insert(
                0,
                child(
                    &format!("{prefix}errDir"),
                    format!(r#"<{prefix}errDir val="y"/>"#),
                ),
            );
        }
    }
    rebuilt(xml, &kids)
}

/// The extension Excel keeps a bar series' fill for negative values in
/// (`c14:invertSolidFillFmt`), which only bars have.
const INVERT_FILL_EXT: &str = "{6F2FDCE9-48DA-4B69-8628-5D25D57E0C4C}";

/// A series' extensions for a series of a plot of `kind`.
fn ext_for(xml: &str, kind: &PlotKind) -> String {
    if matches!(kind, PlotKind::Bar { .. }) {
        return xml.to_owned();
    }
    let mut kids = children(xml);
    let before = kids.len();
    kids.retain(|k| {
        Tag::parse(&k.xml)
            .and_then(|t| t.get("uri"))
            .is_none_or(|uri| uri != INVERT_FILL_EXT)
    });
    match kids.len() {
        n if n == before => xml.to_owned(),
        0 => String::new(),
        _ => rebuilt(xml, &kids).unwrap_or_default(),
    }
}

/// The axes of the plots on the secondary axes: a value axis, on the side
/// facing the primary one unless told otherwise, keeping the scale and look of `carried` (the
/// secondary value axis the part had) when there is one, and a category
/// (or, for a scatter chart, x) axis it crosses, hidden unless the chart
/// shows it, as Excel makes them. What else the chart says of them is
/// patched in once the part is written ([`edits::apply`]).
fn secondary_axes(
    scatter: bool,
    sideways: bool,
    between: bool,
    carried: Option<&str>,
    chart: &Chart,
    data: &Data<'_>,
) -> String {
    let opts = &chart.secondary_value_axis;
    let hidden = chart.secondary_category_axis.deleted;
    let crossed = chart.secondary_category_axis.crosses;
    let across = |crosses: Crossing| if crosses == Crossing::Max { "r" } else { "l" };
    let up = |crosses: Crossing| if crosses == Crossing::Max { "t" } else { "b" };
    let (cat_pos, val_pos) = match sideways {
        true => (across(crossed), up(opts.crosses)),
        false => (up(crossed), across(opts.crosses)),
    };
    let cross_between = if between { "between" } else { "midCat" };
    let value = carried
        .and_then(|xml| {
            let mut kids = children(xml);
            for k in &mut kids {
                let val = match local(&k.name) {
                    "axId" => SECONDARY_VALUE_AXIS.to_string(),
                    "crossAx" => SECONDARY_CATEGORY_AXIS.to_string(),
                    "axPos" => val_pos.to_owned(),
                    "crossBetween" => cross_between.to_owned(),
                    _ => continue,
                };
                k.xml = with_val(&k.xml, &val);
            }
            rebuilt(xml, &kids)
        })
        .unwrap_or_else(|| {
            // As Excel makes one, with what the chart says of it.
            let mut scaling = log_base(opts) + r#"<c:orientation val="minMax"/>"#;
            if let Some(max) = opts.max {
                scaling += &format!(r#"<c:max val="{}"/>"#, num(max));
            }
            if let Some(min) = opts.min {
                scaling += &format!(r#"<c:min val="{}"/>"#, num(min));
            }
            let grid = if opts.gridlines {
                "<c:majorGridlines/>"
            } else {
                ""
            };
            let title = opts
                .title
                .as_ref()
                .map(|t| axis_title(t, !sideways, data))
                .unwrap_or_default();
            let format = value_format(opts, percent(data.chart, true));
            let unit = units(opts);
            format!(
                r#"<c:valAx><c:axId val="{SECONDARY_VALUE_AXIS}"/><c:scaling>{scaling}</c:scaling><c:delete val="{}"/><c:axPos val="{val_pos}"/>{grid}{title}{format}<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{SECONDARY_CATEGORY_AXIS}"/>{}<c:crossBetween val="{cross_between}"/>{unit}</c:valAx>"#,
                bool_val(opts.deleted),
                crosses(opts.crosses)
            )
        });
    // One never shown does not say where it crosses.
    let crosses = match (hidden, crossed) {
        (true, Crossing::Auto) => String::new(),
        _ => crosses(crossed),
    };
    let common = format!(
        r#"<c:axId val="{SECONDARY_CATEGORY_AXIS}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="{cat_pos}"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{SECONDARY_VALUE_AXIS}"/>{crosses}"#,
        bool_val(hidden)
    );
    let other = if scatter {
        format!(r#"<c:valAx>{common}<c:crossBetween val="midCat"/></c:valAx>"#)
    } else {
        format!(
            r#"<c:catAx>{common}<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx>"#
        )
    };
    value + &other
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

/// What a save writes for `chart` where the file has `xml`; `None` when
/// that is what it has. The file's part can be what an earlier save made
/// of it, with what was set by hand then and undone since, so the chart
/// is written into the part it was read from, and one made in zcel is
/// written whole each time. `beside` are the palette and the style the
/// file's parts name.
pub(crate) fn saved(
    xml: &str,
    chart: &Chart,
    book: &Book,
    sheet: SheetId,
    beside: (u32, Option<u32>),
) -> Option<String> {
    let _once = crate::charts::ReadOnce::new();
    let new = match chart.origin.part() {
        Some(from) => patched(&from.xml, chart, book, sheet, from.palette, from.style)
            .unwrap_or_else(|| from.xml.clone()),
        None => match part(chart, book, sheet) {
            Some(whole) => whole,
            None => return patched(xml, chart, book, sheet, beside.0, beside.1),
        },
    };
    (new != xml).then_some(new)
}

/// `xml`, a chart part the file had, changed to show `chart`; `None` if
/// it already does, or cannot be read. `palette` and `style` are the ones
/// the file's colours and style parts name for it. A chart given another
/// style, or another kind, is formatted throughout in its style (see
/// [`styles::restyle`]) once its plots are what it shows.
pub(crate) fn patched(
    xml: &str,
    chart: &Chart,
    book: &Book,
    sheet: SheetId,
    palette: u32,
    style: Option<u32>,
) -> Option<String> {
    let moved = pivot::arranged(xml, chart).filter(|_| chart.pivot.is_some());
    let (from, now) = match &moved {
        Some((xml, chart)) => (xml.as_str(), chart),
        None => (xml, chart),
    };
    let new = patched_alone(from, now, book, sheet, palette, style);
    let new = new.or_else(|| moved.is_some().then(|| from.to_owned()));
    let new = pivot::dressed(new.as_deref().unwrap_or(xml), chart, book).or(new);
    let new = formatted(new.as_deref().unwrap_or(xml), chart).or(new);
    places::apply(new.as_deref().unwrap_or(xml), chart).or(new)
}

/// [`patched`] but for what it says of a PivotChart's table.
fn patched_alone(
    xml: &str,
    chart: &Chart,
    book: &Book,
    sheet: SheetId,
    palette: u32,
    style: Option<u32>,
) -> Option<String> {
    let edited = reconciled(xml, chart, book, sheet, palette);
    // Whether points are marked is a style's to change, no other kind.
    let kinds = |c: &Chart| {
        let depth = c.view.map(|v| v.in_depth);
        c.plots
            .iter()
            .map(|p| {
                let form = ChartForm::of(p);
                let lines = form.is_some_and(|f| f.chart_type() == ChartType::Scatter)
                    && form != Some(ChartForm::Scatter);
                (
                    form.map(|f| (f.chart_type(), f.grouping(), f == ChartForm::Doughnut)),
                    lines,
                    p.secondary,
                    depth,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut new = false;
    let rekinded = crate::charts::read_like(xml, chart).is_some_and(|was| {
        // Lines made in their first style and since given markers, or
        // rid of them, are in the first style of what they are now.
        let remarked = was.form() != chart.form()
            && style == was.first_style()
            && chart.style == chart.first_style();
        // Its rows and columns switched, every series is new.
        new = chart.all_series().next().is_some()
            && !chart
                .all_series()
                .any(|s| was.all_series().any(|old| edits::same_series(old, s)));
        kinds(&was) != kinds(chart) || remarked || new
    });
    // A style given shows what it shows; a chart of a new kind keeps
    // what it showed, in its style.
    let restyled = look(chart)
        .filter(|id| {
            let other = style != Some(*id) && chart.style.is_some();
            styles::has_style(chart, *id) && (other || rekinded)
        })
        .and_then(|id| {
            let given = style != Some(id) && !rekinded;
            styles::restyle(edited.as_deref().unwrap_or(xml), chart, id, given)
        });
    match restyled {
        Some(styled) => {
            let now = if new {
                placed(chart, &styled)
            } else {
                chart.clone()
            };
            Some(reconciled(&styled, &now, book, sheet, chart.palette).unwrap_or(styled))
        }
        None => edited,
    }
}

/// `xml`, a chart part, changed to show `chart` where it does not; `None`
/// if it already does, or cannot be read. `palette` is the one the part's
/// colours part names.
fn reconciled(
    xml: &str,
    chart: &Chart,
    book: &Book,
    sheet: SheetId,
    palette: u32,
) -> Option<String> {
    let mut was = crate::charts::read_like(xml, chart)?;
    was.palette = palette;

    // Formulas, in the places the part has them now, with the sources
    // that hold them.
    let mut formulas: Vec<(u32, &str)> = Vec::new();
    let mut sources: Vec<(u32, &Source)> = Vec::new();
    type Slots<'a> = (Vec<(u32, &'a str)>, Vec<(u32, &'a Source)>);
    fn pair<'a>(slots: &mut Slots<'a>, old: Option<&Source>, new: Option<&'a Source>) {
        if let (Some(slot), Some(new)) = (old.and_then(|s| s.slot), new)
            && let Some(formula) = new.formula.as_deref()
            && old.is_some_and(|s| s.formula.is_some())
        {
            slots.0.push((slot, formula));
            slots.1.push((slot, new));
        }
    }
    let mut slots: Slots<'_> = (Vec::new(), Vec::new());
    pair(&mut slots, was.title.as_ref(), chart.title.as_ref());
    for (old, new) in was.axes().into_iter().zip(chart.axes()) {
        pair(&mut slots, old.title.as_ref(), new.title.as_ref());
    }
    // A series is the file's it was read from; one the chart added has its
    // formulas written with it below, and a plot area written afresh has
    // them all from the book.
    for new in chart.all_series() {
        let Some(old) = was.all_series().find(|s| edits::same_series(s, new)) else {
            continue;
        };
        pair(&mut slots, old.name.as_ref(), new.name.as_ref());
        pair(&mut slots, old.categories.as_ref(), new.categories.as_ref());
        pair(&mut slots, old.values.as_ref(), new.values.as_ref());
        pair(&mut slots, old.sizes.as_ref(), new.sizes.as_ref());
        fn cells(series: &Series) -> Option<&Source> {
            series.detail.labels.as_ref()?.cells.as_ref()
        }
        pair(&mut slots, cells(old), cells(new));
    }
    formulas.append(&mut slots.0);
    sources.append(&mut slots.1);
    if was.other_formulas.len() == chart.other_formulas.len() {
        for ((slot, _), (_, formula)) in was.other_formulas.iter().zip(&chart.other_formulas) {
            formulas.push((*slot, formula));
        }
    }
    let data = Data {
        book,
        sheet,
        visible_only: chart.visible_only,
        chart,
    };
    // A formula that changed has its cache filled from the cells it reads
    // now, so the part does not show what they held before.
    let names: Vec<u32> = was
        .title
        .iter()
        .chain(was.axes().into_iter().filter_map(|a| a.title.as_ref()))
        .chain(was.all_series().filter_map(|s| s.name.as_ref()))
        .filter_map(|s| s.slot)
        .collect();
    let cache = |slot: u32, numeric: bool| {
        let read;
        let source = match sources.iter().find(|(s, _)| *s == slot) {
            Some((_, source)) => *source,
            None => {
                read = Source {
                    formula: Some((*formulas.iter().find(|(s, _)| *s == slot)?.1).to_owned()),
                    ..Source::default()
                };
                &read
            }
        };
        // Names and titles read hidden cells too.
        let visible_only = chart.visible_only && !names.contains(&slot);
        Some(if numeric {
            let (points, format) = data.values(source, visible_only);
            Data::num_cache(&points, &format)
        } else {
            Data::str_cache(&data.points(source, visible_only).0)
        })
    };
    let mut out = crate::charts::with_formulas_cached(xml, &formulas, &cache)
        .unwrap_or_else(|| xml.to_owned());

    // Series taken out or put in, colours and axes, where they are; what
    // is left to differ in the plots (a new kind) rewrites the plot area.
    if let Some(edited) = edits::apply(&out, &was, chart, &data, &namespaces(&out)) {
        out = edited;
    }
    let mut now = crate::charts::read_like(&out, chart)?;
    now.palette = chart.palette;
    let same_plots = chart.same_plots(&now);

    let overlay_changed = chart.title.is_some() && was.title_overlay != chart.title_overlay;
    let title_changed = title_is(was.title.as_ref()) != title_is(chart.title.as_ref())
        || was.auto_title_deleted != chart.auto_title_deleted;
    let legend_changed = was.legend != chart.legend
        || (chart.legend.is_some()
            && (was.legend_overlay != chart.legend_overlay
                || was.legend_hidden != chart.legend_hidden));
    if !same_plots || title_changed || overlay_changed || legend_changed {
        out = restructure(
            &out,
            chart,
            &data,
            title_changed,
            legend_changed,
            !same_plots,
        )?;
        // Read only when it is another: a part with a label for each of
        // very many points is long.
        now = crate::charts::read_like(&out, chart)?;
        now.palette = chart.palette;
    }
    // Labels, trendlines and error bars the chart was given with a new
    // kind (or before it was first written) go on the plots written.
    if !same_plots || !details::same(&now, chart) {
        let placed = placed(chart, &out);
        let data = Data {
            chart: &placed,
            ..data
        };
        if let Some(edited) = edits::apply(&out, &now, &placed, &data, &namespaces(&out)) {
            out = edited;
        }
    }
    (out != xml).then_some(out)
}

/// The declarations a snippet written with `c:` and `a:` needs in `xml`,
/// a chart part: those its root does not bind so.
fn namespaces(xml: &str) -> String {
    let Some(doc) = Doc::parse(xml) else {
        return String::new();
    };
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
    decls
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
    let decls = namespaces(xml);
    let at = doc
        .children
        .iter()
        .position(|c| local(&c.name) == "chart")?;
    let mut kids = children(&doc.children[at].xml);
    let find = |kids: &[super::Child], name: &str| kids.iter().position(|k| local(&k.name) == name);
    let with_look = |xml: String| match chart.style {
        Some(_) => looks::dressed(&xml, &decls),
        None => xml,
    };

    if title_changed {
        match (&chart.title, find(&kids, "title")) {
            (_, Some(i)) if chart.has_automatic_title() => {
                let mut parts = children(&kids[i].xml);
                if let Some(tx) = find(&parts, "tx") {
                    let typed = children(&parts.remove(tx).xml)
                        .into_iter()
                        .find(|k| local(&k.name) == "rich");
                    if let (Some(rich), None) = (typed, find(&parts, "txPr")) {
                        let look = declared(&title_look(&rich.xml), &decls);
                        // Before what may follow it.
                        let at = find(&parts, "extLst").unwrap_or(parts.len());
                        parts.insert(at, child("c:txPr", look));
                    }
                    kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
                }
            }
            (None, Some(i)) => {
                kids.remove(i);
            }
            (Some(source), Some(i)) => {
                // The new text in the title as it was, keeping its look.
                let mut parts = children(&kids[i].xml);
                // Typed text has its look in its own runs; without any,
                // it is the title's `txPr`.
                let typed = parts
                    .iter()
                    .filter(|p| local(&p.name) == "tx")
                    .any(|p| children(&p.xml).iter().any(|k| local(&k.name) == "rich"));
                let tx = match typed && source.formula.is_none() {
                    true => {
                        let rich =
                            edits::retitled(Some(&kids[i].xml), &source.input(), false, &decls);
                        declared(&format!("<c:tx>{rich}</c:tx>"), &decls)
                    }
                    false => declared(&title_text(source, data), &decls),
                };
                parts.retain(|p| local(&p.name) != "tx");
                parts.insert(0, child("c:tx", tx));
                if !typed {
                    looks::style_text(&mut parts);
                }
                kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
            }
            (_, None) => {
                if let Some(title) = title(data) {
                    let title = declared(&title, &decls);
                    kids.insert(0, child("c:title", with_look(title)));
                }
            }
        }
    }
    if let Some(i) = find(&kids, "title") {
        let mut parts = children(&kids[i].xml);
        let overlay = bool_val(chart.title_overlay).to_string();
        if let Some(o) = find(&parts, "overlay")
            && val_of(&parts[o].xml).as_deref() != Some(&overlay)
        {
            parts[o].xml = with_val(&parts[o].xml, &overlay);
            kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
        }
    }
    if title_changed {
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
        let was = crate::charts::read_like(xml, chart)?;
        let mut carried = Carried::from_plot_area(&old);
        carried.keep_shapes(&was, chart, &old);
        if let Some(area) = plot_area(chart, data, layout.as_deref(), fill.as_deref(), &carried) {
            kids[i].xml = declared(&area, &decls);
            // Turned as it is when it has depth, flat when not; its walls
            // as they were if it had them.
            let turned = was.view == chart.view && is_surface(&was) == is_surface(chart);
            let parts = views::chart_xml(chart);
            let mut wanted = Vec::new();
            for (name, xml) in FROM_ABOVE {
                let there = find(&kids, name).map(|i| kids.remove(i));
                let Some(parts) = &parts else { continue };
                let xml = parts.iter().find(|p| p.0 == name).map_or(xml, |p| &p.1);
                wanted.push(match there {
                    Some(there) if name != "view3D" || turned => there,
                    _ => child(&format!("c:{name}"), declared(xml, &decls)),
                });
            }
            let i = find(&kids, "plotArea")?;
            kids.splice(i..i, wanted);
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
                delete_entries(&mut parts, &chart.legend_hidden, &decls);
                let over = bool_val(chart.legend_overlay).to_string();
                match find(&parts, "overlay") {
                    Some(o) => parts[o].xml = with_val(&parts[o].xml, &over),
                    None if chart.legend_overlay => {
                        let named = |p: &super::Child| {
                            matches!(local(&p.name), "legendPos" | "legendEntry" | "layout")
                        };
                        let at = parts.iter().rposition(named).map_or(0, |at| at + 1);
                        let xml = declared(r#"<c:overlay val="1"/>"#, &decls);
                        parts.insert(at, child("c:overlay", xml));
                    }
                    None => {}
                }
                kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
            }
            (Some(pos), None) => {
                let after = find(&kids, "plotArea").map_or(kids.len(), |i| i + 1);
                let legend = declared(&legend(pos, chart), &decls);
                kids.insert(after, child("c:legend", with_look(legend)));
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
        let mut chart = crate::charts::read(xml, zcel_core::chart::OFFICE_ACCENTS).unwrap();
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
        clear(&mut chart.category_axis.title);
        clear(&mut chart.value_axis.title);
        clear(&mut chart.secondary_value_axis.title);
        clear(&mut chart.secondary_category_axis.title);
        // Tick marks a chart leaves to its style.
        for axis in [
            &mut chart.category_axis,
            &mut chart.value_axis,
            &mut chart.secondary_value_axis,
            &mut chart.secondary_category_axis,
        ] {
            axis.ticks = None;
            axis.minor_ticks = None;
        }
        // A series' automatic colour, which a part in a style writes out,
        // is none of its own.
        let autos: Vec<u32> = chart
            .all_series()
            .map(|s| chart.automatic_color(s.index))
            .collect();
        let tones = chart.clone();
        for (s, auto) in chart
            .plots
            .iter_mut()
            .flat_map(|p| &mut p.series)
            .zip(autos)
        {
            clear(&mut s.name);
            clear(&mut s.categories);
            clear(&mut s.values);
            clear(&mut s.sizes);
            for c in [&mut s.fill, &mut s.line] {
                if *c == Some(auto) {
                    *c = None;
                }
            }
            let count = s.point_fills.len() as u32;
            s.point_fills
                .retain(|(i, c)| *c != tones.automatic_point_tone(*i, count).rgb(&tones.accents));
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
        "barChart|lineChart|areaChart|pieChart|doughnutChart|scatterChart|bubbleChart|radarChart|stockChart|surfaceChart",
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
    const BUBBLE_CHART: &[&str] = &[
        "varyColors",
        "ser",
        "dLbls",
        "bubble3D",
        "bubbleScale",
        "showNegBubbles",
        "sizeRepresents",
        "axId",
        "extLst",
    ];
    const BUBBLE_SER: &[&str] = &[
        "idx",
        "order",
        "tx",
        "spPr",
        "invertIfNegative",
        "dPt",
        "dLbls",
        "trendline",
        "errBars",
        "xVal",
        "yVal",
        "bubbleSize",
        "bubble3D",
        "extLst",
    ];
    const RADAR_CHART: &[&str] = &["radarStyle", "varyColors", "ser", "dLbls", "axId", "extLst"];
    const RADAR_SER: &[&str] = &[
        "idx", "order", "tx", "spPr", "marker", "dPt", "dLbls", "cat", "val", "extLst",
    ];
    const STOCK_CHART: &[&str] = &[
        "ser",
        "dLbls",
        "dropLines",
        "hiLowLines",
        "upDownBars",
        "axId",
        "extLst",
    ];
    const SURFACE_CHART: &[&str] = &["wireframe", "ser", "bandFmts", "axId", "extLst"];
    const SURFACE_SER: &[&str] = &["idx", "order", "tx", "spPr", "cat", "val", "extLst"];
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
                "bubbleChart" => (BUBBLE_CHART, BUBBLE_SER),
                "radarChart" => (RADAR_CHART, RADAR_SER),
                "stockChart" => (STOCK_CHART, LINE_SER),
                "surfaceChart" => (SURFACE_CHART, SURFACE_SER),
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
            let surface = node.name == "surfaceChart";
            assert!(axes == 0 || axes == if surface { 3 } else { 2 });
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
            // Which the sheet has not the prices for, and those written
            // by `chart_ex`.
            if kind == ChartType::Stock || ChartForm::from(kind).is_extended() {
                continue;
            }
            let mut chart = made(&book, kind);
            chart.set_title("Sales <2025>");
            chart.value_axis.title = Some(Source::text("Units"));
            chart.value_axis.max = Some(60.);
            chart.value_axis.major_unit = Some(20.);
            chart.value_axis.format = Some("0.0".into());
            chart.category_axis.reversed = true;
            let xml = part(&chart, &book, s()).unwrap();
            check_order(&xml);
            // The style is the style part's, beside the chart part.
            assert_eq!(chart.style, chart.first_style());
            chart.style = None;
            // Sizes of 1, for bubbles all alike.
            if kind == ChartType::Bubble {
                assert!(xml.contains("<c:bubbleSize><c:numRef>"));
            }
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
        literal.style = None;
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
        assert_eq!(patched(EXCEL, &excel(), &book(), s(), 10, None), None);
    }

    #[test]
    fn a_moved_range_is_written_in_its_place_with_the_values_it_reads() {
        let mut chart = excel();
        chart
            .set_series_input(0, SeriesPart::Values, "=Sheet1!$C$2:$C$4")
            .unwrap();
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
        let cache = r#"<c:formatCode>General</c:formatCode><c:ptCount val="3"/>"#;
        assert_eq!(
            out,
            EXCEL.replace(
                &format!("<c:f>Sheet1!$B$2:$B$4</c:f><c:numCache>{cache}"),
                &format!(
                    "<c:f>Sheet1!$C$2:$C$4</c:f><c:numCache>{cache}{}",
                    r#"<c:pt idx="0"><c:v>30</c:v></c:pt><c:pt idx="1"><c:v>-5</c:v></c:pt><c:pt idx="2"><c:v>20</c:v></c:pt>"#
                )
            ),
            "nothing else changes"
        );
        assert_eq!(patched(&out, &chart, &book(), s(), 10, None), None);
    }

    /// Excel writes `Sheet1!#REF!` for a range whose cells are gone, and
    /// caches `#REF!` for a title or name and the number 1 for values.
    #[test]
    fn a_lost_range_is_written_with_the_cache_excel_gives_it() {
        let chart = excel()
            .with_formulas(&|f| match f {
                "Sheet1!$A$1" | "Sheet1!$B$2:$B$4" => "Sheet1!#REF!".to_owned(),
                f => f.to_owned(),
            })
            .unwrap();
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
        assert!(out.contains(
            r#"<c:f>Sheet1!#REF!</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>#REF!</c:v></c:pt></c:strCache>"#
        ));
        assert!(out.contains(
            r#"<c:f>Sheet1!#REF!</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache>"#
        ));
        // A formula with no cache after it gets none.
        assert!(out.contains("<c:f>Sheet1!$B$1</c:f></c:strRef>"));
        assert_eq!(patched(&out, &chart, &book(), s(), 10, None), None);
    }

    #[test]
    fn a_new_title_and_legend_keep_their_look() {
        let mut chart = excel();
        chart.set_title("Sales & costs");
        chart.legend = Some(LegendPos::Bottom);
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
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
        assert_eq!(
            patched(&out, &chart, &book(), s(), 10, None),
            None,
            "settled"
        );

        // Taken away, then put back.
        chart.set_title("");
        chart.legend = None;
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
        check_order(&out);
        assert!(!out.contains("<c:title>"));
        assert!(out.contains(r#"<c:autoTitleDeleted val="1"/>"#));
        assert!(!out.contains("<c:legend>"));
        let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!((read.title, read.legend), (None, None));
        chart.set_title("Back");
        chart.legend = Some(LegendPos::Top);
        let again = patched(&out, &chart, &book(), s(), 10, None).unwrap();
        check_order(&again);
        let read = crate::charts::read(&again, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!(read.title_input(), "Back");
        assert_eq!(read.legend, Some(LegendPos::Top));
    }

    #[test]
    fn a_new_kind_rewrites_the_plot_area_only() {
        let mut chart = excel();
        chart.set_type(ChartType::Line);
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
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
        assert_eq!(patched(&out, &chart, &book(), s(), 10, None), None);
        chart
            .set_series_input(0, SeriesPart::Categories, "=Sheet1!$A$2:$A$3")
            .unwrap();
        let moved = patched(&out, &chart, &book(), s(), 10, None).unwrap();
        assert!(moved.contains("<c:f>Sheet1!$A$2:$A$3</c:f>"));
        assert!(moved.contains("<c:f>Sheet1!$B$2:$B$4</c:f>"));
        assert!(moved.contains("<c:f>Sheet1!$A$1</c:f>"));
    }

    /// A scatter chart's part, cut down: a series labelled above its
    /// points (one label to the right), with a trendline, error bars
    /// both ways and Excel's extensions.
    const SCATTER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:layout/><c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:dLbls><c:dLbl><c:idx val="1"/><c:dLblPos val="r"/><c:showVal val="1"/></c:dLbl><c:dLblPos val="t"/><c:showVal val="1"/></c:dLbls><c:trendline><c:trendlineType val="linear"/></c:trendline><c:errBars><c:errDir val="x"/><c:errBarType val="both"/><c:errValType val="fixedVal"/><c:val val="1"/></c:errBars><c:errBars><c:errDir val="y"/><c:errBarType val="both"/><c:errValType val="cust"/><c:plus><c:numRef><c:f>Sheet1!$C$2:$C$4</c:f></c:numRef></c:plus></c:errBars><c:xVal><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f></c:numRef></c:xVal><c:yVal><c:numRef><c:f>Sheet1!$C$2:$C$4</c:f></c:numRef></c:yVal><c:smooth val="0"/><c:extLst><c:ext uri="{6F2FDCE9-48DA-4B69-8628-5D25D57E0C4C}"><c14:invertSolidFillFmt xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"/></c:ext><c:ext uri="{C3380CC4-5D6E-409C-BE32-E72D297353CC}"><c16:uniqueId xmlns:c16="http://schemas.microsoft.com/office/drawing/2014/chart" val="{0001}"/></c:ext></c:extLst></c:ser><c:axId val="7"/><c:axId val="8"/></c:scatterChart><c:valAx><c:axId val="7"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="8"/></c:valAx><c:valAx><c:axId val="8"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="7"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;

    #[test]
    fn a_new_kind_keeps_what_it_can_have_of_labels_trendlines_and_error_bars() {
        let was = crate::charts::read(SCATTER, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        let extras = was.plots[0].series[0].extras;
        assert!(extras.labels);
        assert_eq!(
            (extras.trendlines, extras.error_bars, extras.x_error_bars),
            (1, 1, 1)
        );
        let to = |kind: ChartType| {
            let mut chart = was.clone();
            chart.set_type(kind);
            let out = patched(SCATTER, &chart, &book(), s(), 10, None).unwrap();
            check_order(&out);
            let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
            assert_eq!(
                read.plots[0].series[0].extras,
                chart.plots[0].series[0].extras
            );
            assert_eq!(
                patched(&out, &chart, &book(), s(), 10, None),
                None,
                "{kind:?} settled"
            );
            out
        };

        // Bars: the error bars along y without their direction, and no
        // position a bar's labels cannot take.
        let bars = to(ChartType::Column);
        assert_eq!(bars.matches("<c:errBars>").count(), 1);
        assert!(!bars.contains("<c:errDir"));
        assert!(bars.contains("<c:f>Sheet1!$C$2:$C$4</c:f></c:numRef></c:plus>"));
        assert!(!bars.contains("<c:dLblPos"));
        assert!(bars.contains(r#"<c:dLbl><c:idx val="1"/><c:showVal val="1"/></c:dLbl>"#));
        assert!(bars.contains("<c:trendline><c:trendlineType val=\"linear\"/></c:trendline>"));
        assert!(bars.contains("invertSolidFillFmt") && bars.contains("uniqueId"));

        // Lines: the positions above and to the right stay, and the
        // extension only bars have goes.
        let lines = to(ChartType::Line);
        assert!(lines.contains(r#"<c:dLblPos val="t"/>"#));
        assert!(lines.contains(r#"<c:dLblPos val="r"/>"#));
        assert_eq!(lines.matches("<c:errBars>").count(), 1);
        assert!(lines.contains(r#"<c:errBars><c:errDir val="y"/>"#));
        assert!(!lines.contains("invertSolidFillFmt") && lines.contains("uniqueId"));

        // A pie: labels only.
        let pie = to(ChartType::Pie);
        assert!(pie.contains("<c:dLbls>") && !pie.contains("<c:dLblPos"));
        assert!(!pie.contains("<c:trendline>") && !pie.contains("<c:errBars>"));
        assert!(!pie.contains("<c:valAx>"));
    }

    #[test]
    fn formulas_outside_the_series_follow_the_cells_across_a_new_kind() {
        let mut chart = excel();
        chart.set_type(ChartType::Line);
        assert_eq!(chart.other_formulas.len(), 1, "the error bars' range");
        // The cells the error bars read moved.
        chart.other_formulas[0].1 = "Sheet1!$E$2:$E$4".to_owned();
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
        check_order(&out);
        assert!(out.contains(
            r#"<c:errBars><c:errDir val="y"/><c:errBarType val="both"/><c:errValType val="cust"/><c:plus><c:numRef><c:f>Sheet1!$E$2:$E$4</c:f>"#
        ));
        assert!(out.contains(r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#));
        assert_eq!(patched(&out, &chart, &book(), s(), 10, None), None);
    }

    #[test]
    fn a_part_with_other_prefixes_gets_its_own_declarations() {
        let xml = EXCEL.replace("c:", "ch:").replace("xmlns:c=", "xmlns:ch=");
        let mut chart = crate::charts::read(&xml, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        chart.legend = None;
        chart.set_title("Plain");
        let out = patched(&xml, &chart, &book(), s(), 10, None).unwrap();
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

    #[test]
    fn a_palette_point_colours_and_axis_titles_from_cells_are_written_whole() {
        use zcel_core::chart::{AxisField, AxisPart};
        let book = book();
        let mut chart = made(&book, ChartType::Column);
        chart.set_palette(14);
        assert!(chart.set_point_color(0, 2, Some(0xFF0000)));
        chart
            .set_axis_input(AxisPart::Value, AxisField::Title, "=Sheet1!$C$1")
            .unwrap();
        let xml = part(&chart, &book, s()).unwrap();
        check_order(&xml);
        // Two series in Monochromatic Palette 1, as Excel shades them.
        for kept in [
            r#"<a:schemeClr val="accent1"><a:shade val="76000"/></a:schemeClr>"#,
            r#"<a:schemeClr val="accent1"><a:tint val="77000"/></a:schemeClr>"#,
            r#"<c:dPt><c:idx val="2"/><c:invertIfNegative val="0"/><c:bubble3D val="0"/><c:spPr><a:solidFill><a:srgbClr val="FF0000"/>"#,
            r#"<c:title><c:tx><c:strRef><c:f>Sheet1!$C$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>South &amp; east</c:v>"#,
        ] {
            assert!(xml.contains(kept), "{kept}");
        }
        let mut back = crate::charts::read(&xml, chart.accents).unwrap();
        strip(&mut back);
        back.palette = 14;
        assert!(chart.same_plots(&back));
        assert_eq!(
            back.axis_input(AxisPart::Value, AxisField::Title),
            "=Sheet1!$C$1"
        );
        assert_eq!(back.plots[0].series[0].point_fills, [(2, 0xFF0000)]);
        // A pie in the palette has each slice written out in its shade.
        let mut pie = made(&book, ChartType::Pie);
        pie.set_palette(14);
        let slices = part(&pie, &book, s()).unwrap();
        check_order(&slices);
        // (In the look of the style's slices: Excel's `bubble3D` before
        // the fill, a line around it after.)
        let first = slices.split("</c:ser>").next().unwrap();
        let dpts: Vec<&str> = first.split("<c:dPt>").skip(1).collect();
        assert_eq!(dpts.len(), 3);
        for (dpt, (idx, fill)) in dpts.iter().zip([
            (
                "0",
                r#"<a:solidFill><a:schemeClr val="accent1"><a:shade val="65000"/>"#,
            ),
            ("1", r#"<a:solidFill><a:schemeClr val="accent1"/>"#),
            (
                "2",
                r#"<a:solidFill><a:schemeClr val="accent1"><a:tint val="65000"/>"#,
            ),
        ]) {
            assert!(
                dpt.starts_with(&format!(r#"<c:idx val="{idx}"/>"#)),
                "{dpt}"
            );
            assert!(dpt.contains(&format!("<c:spPr>{fill}")), "{dpt}");
        }
        // A new kind keeps the title read from the cell.
        chart.set_type(ChartType::Line);
        let lines = part(&chart, &book, s()).unwrap();
        assert!(lines.contains("<c:strRef><c:f>Sheet1!$C$1</c:f>"));
        assert!(lines.contains(
            r#"cap="rnd"><a:solidFill><a:schemeClr val="accent1"><a:shade val="76000"/>"#
        ));
    }

    #[test]
    fn a_secondary_axis_written_afresh_has_its_title_bounds_unit_and_format() {
        use zcel_core::chart::{AxisField, AxisPart};
        let book = book();
        let mut chart = made(&book, ChartType::Column);
        let mut line = chart.plots[0].clone();
        line.kind = ChartType::Line.plot_kind();
        line.series = vec![line.series.remove(1)];
        line.secondary = true;
        chart.plots[0].series.truncate(1);
        chart.plots.push(line);
        let a = AxisPart::SecondaryValue;
        for (field, input) in [
            (AxisField::Title, "South"),
            (AxisField::Min, "-10"),
            (AxisField::Max, "40"),
            (AxisField::MajorUnit, "10"),
            (AxisField::Format, "0.0"),
        ] {
            chart.set_axis_input(a, field, input).unwrap();
        }
        let xml = part(&chart, &book, s()).unwrap();
        check_order(&xml);
        let back = read_back(&xml);
        for field in [
            AxisField::Title,
            AxisField::Min,
            AxisField::Max,
            AxisField::MajorUnit,
            AxisField::Format,
        ] {
            assert_eq!(back.axis_input(a, field), chart.axis_input(a, field));
        }
    }

    #[test]
    fn an_entry_deleted_from_the_legend_is_written_and_read() {
        let mut chart = excel();
        assert!(chart.legend_hidden.is_empty());
        chart.legend_hidden = vec![0, 1];
        let out = patched(EXCEL, &chart, &book(), s(), 10, None).unwrap();
        check_order(&out);
        let entry =
            |n| format!(r#"<c:legendEntry><c:idx val="{n}"/><c:delete val="1"/></c:legendEntry>"#);
        assert!(out.contains(&format!("{}{}<c:overlay", entry(0), entry(1))));
        let read = crate::charts::read(&out, zcel_core::chart::OFFICE_ACCENTS).unwrap();
        assert_eq!(read.legend_hidden, [0, 1]);
        assert_eq!(patched(&out, &chart, &book(), s(), 10, None), None);
        // One back, the other kept as it was written.
        chart.legend_hidden = vec![1];
        let back = patched(&out, &chart, &book(), s(), 10, None).unwrap();
        assert!(back.contains(&entry(1)) && !back.contains(&entry(0)));
        // A chart written anew has it too.
        let new = part(&chart, &book(), s()).unwrap();
        check_order(&new);
        assert!(new.contains(&entry(1)));
    }
}
