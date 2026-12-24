//! What a chart in three dimensions has of its own in its part: how it is
//! turned and seen (`view3D`), its floor and walls, the elements of its
//! plots (`bar3DChart`, `line3DChart`...) and the axis of its series.
//!
//! As Excel writes them: `view3D` holds `rotX`, `hPercent` (only without
//! Autoscale), `rotY`, `depthPercent` (not for lines and surfaces while
//! it is 100), `rAngAx` and `perspective` (only when it is not 30);
//! `gapDepth` is left out at 150; columns and bars one series behind
//! another are grouped `standard`, side by side `clustered`; and a plot
//! whose series have no axis of their own names a third axis `0`.

use zcel_core::chart::solid::{BarShape, View3d};
use zcel_core::chart::{Chart, Grouping, Plot, PlotKind};

use super::super::{Child, Tag, children, local};
use super::edits::{Ctx, after, find};
use super::{FROM_ABOVE, SERIES_AXIS, SERIES_AXIS_XML, is_surface, num, rebuilt, val_of, with_val};

/// The elements of `view3D`, in their order.
const ORDER: [&str; 6] = [
    "rotX",
    "hPercent",
    "rotY",
    "depthPercent",
    "rAngAx",
    "perspective",
];

/// What `view3D` says of a view, each with whether Excel leaves it out.
fn settings(view: &View3d, chart: &Chart) -> [(&'static str, String, bool); 6] {
    let whole = |v: f32| num(f64::from(v.round()));
    let short = is_surface(chart)
        || chart
            .plots
            .iter()
            .any(|p| matches!(p.kind, PlotKind::Line { .. }));
    let values = [
        (whole(view.tip), false),
        (
            view.height.map(whole).unwrap_or_default(),
            view.height.is_none(),
        ),
        (whole(view.turn), false),
        (whole(view.depth), short && view.depth == 100.),
        (u8::from(view.right_angle).to_string(), false),
        (whole(view.perspective), view.perspective == 30.),
    ];
    let mut names = ORDER.into_iter();
    values.map(|(value, silent)| (names.next().unwrap_or_default(), value, silent))
}

/// The view and the walls a chart has before its plot area, by name;
/// `None` for a flat one.
pub(super) fn chart_xml(chart: &Chart) -> Option<[(&'static str, String); 4]> {
    let mut parts = FROM_ABOVE.map(|(name, xml)| (name, xml.to_owned()));
    match &chart.view {
        Some(view) => {
            let inner: String = settings(view, chart)
                .into_iter()
                .filter(|(_, _, silent)| !silent)
                .map(|(name, value, _)| format!(r#"<c:{name} val="{value}"/>"#))
                .collect();
            parts[0].1 = format!("<c:view3D>{inner}</c:view3D>");
        }
        None if is_surface(chart) => {}
        None => return None,
    }
    Some(parts)
}

fn shape_name(shape: BarShape) -> &'static str {
    match shape {
        BarShape::Box => "box",
        BarShape::Cylinder => "cylinder",
        BarShape::Cone => "cone",
        BarShape::ConeToMax => "coneToMax",
        BarShape::Pyramid => "pyramid",
        BarShape::PyramidToMax => "pyramidToMax",
    }
}

fn gap_depth(view: &View3d) -> Option<String> {
    (view.gap_depth != 150.).then(|| num(f64::from(view.gap_depth.round())))
}

/// A plot as its element: `series` its series and what follows them,
/// `axes` the two axes it names.
pub(super) fn plot_xml(
    plot: &Plot,
    view: &View3d,
    chart: &Chart,
    vary: &str,
    series: &str,
    axes: &str,
) -> Option<String> {
    let third = if chart.has_series_axis() {
        SERIES_AXIS
    } else {
        0
    };
    let axes = format!(r#"{axes}<c:axId val="{third}"/>"#);
    let gap = gap_depth(view)
        .map(|g| format!(r#"<c:gapDepth val="{g}"/>"#))
        .unwrap_or_default();
    Some(match &plot.kind {
        PlotKind::Bar {
            horizontal,
            grouping,
            ..
        } => format!(
            r#"<c:bar3DChart><c:barDir val="{}"/><c:grouping val="{}"/>{vary}{series}<c:gapWidth val="{}"/>{gap}<c:shape val="{}"/>{axes}</c:bar3DChart>"#,
            if *horizontal { "bar" } else { "col" },
            super::grouping(
                *grouping,
                !(view.in_depth && *grouping == Grouping::Standard)
            ),
            super::edits::gap(plot).unwrap_or(150),
            shape_name(view.shape),
        ),
        PlotKind::Line { grouping, .. } => format!(
            r#"<c:line3DChart><c:grouping val="{}"/>{vary}{series}{gap}{axes}</c:line3DChart>"#,
            super::grouping(*grouping, false)
        ),
        PlotKind::Area { grouping } => format!(
            r#"<c:area3DChart><c:grouping val="{}"/>{vary}{series}{gap}{axes}</c:area3DChart>"#,
            super::grouping(*grouping, false)
        ),
        PlotKind::Pie { .. } => format!("<c:pie3DChart>{vary}{series}</c:pie3DChart>"),
        PlotKind::Surface { wireframe } => format!(
            r#"<c:surface3DChart><c:wireframe val="{}"/>{series}{axes}</c:surface3DChart>"#,
            u8::from(*wireframe)
        ),
        _ => return None,
    })
}

/// The axis of the series of a chart that has one.
pub(super) fn series_axis(chart: &Chart) -> String {
    if !(is_surface(chart) || chart.has_series_axis()) {
        return String::new();
    }
    let mut out = SERIES_AXIS_XML.to_owned();
    if chart.view.is_some_and(|v| !v.names) {
        out = out.replace(r#"<c:delete val="0"/>"#, r#"<c:delete val="1"/>"#);
    }
    // Columns have no marks on it.
    if chart
        .plots
        .iter()
        .any(|p| matches!(p.kind, PlotKind::Bar { .. }))
    {
        let mark = r#"<c:majorTickMark val="#;
        out = out.replace(&format!(r#"{mark}"out""#), &format!(r#"{mark}"none""#));
    }
    out
}

/// `kids`, those of the `chart` element, and `area`, its plot area's,
/// changed where the chart is turned or seen otherwise than it was, or
/// its columns are of another shape: each setting where it is, whatever
/// else the file says kept. `true` if anything changed.
pub(super) fn patch(kids: &mut Vec<Child>, area: &mut [Child], ctx: &Ctx<'_>) -> Option<bool> {
    let (Some(old), Some(new)) = (&ctx.was.view, &ctx.chart.view) else {
        return Some(false);
    };
    if old == new {
        return Some(false);
    }
    // The view.
    let was = settings(old, ctx.was);
    let now = settings(new, ctx.chart);
    let at = match find(kids, "view3D") {
        Some(i) => i,
        None => {
            let i = after(kids, &["title", "autoTitleDeleted", "pivotFmts"], 0);
            let xml = chart_xml(ctx.chart)?[0].1.clone();
            kids.insert(i, ctx.el("c:view3D", xml));
            i
        }
    };
    let mut parts = children(&kids[at].xml);
    for ((name, before, _), (_, value, silent)) in was.iter().zip(&now) {
        if before == value {
            continue;
        }
        let i = find(&parts, name);
        match i {
            Some(i) if value.is_empty() => {
                parts.remove(i);
            }
            Some(i) => parts[i].xml = with_val(&parts[i].xml, value),
            None if *silent => {}
            None => {
                let place = ORDER.iter().position(|o| o == name)?;
                let i = after(&parts, &ORDER[..place], 0);
                let xml = format!(r#"<c:{name} val="{value}"/>"#);
                parts.insert(i, ctx.el(&format!("c:{name}"), xml));
            }
        }
    }
    kids[at].xml = rebuilt(&kids[at].xml, &parts)
        // One with nothing in it has no content to put the settings in.
        .or_else(|| Tag::parse(&kids[at].xml).map(|t| t.to_xml(&joined(&parts))))?;

    // The gap in depth and the shape of the columns, on the plot.
    for plot in area
        .iter_mut()
        .filter(|k| local(&k.name).ends_with("3DChart"))
    {
        let mut parts = children(&plot.xml);
        if old.gap_depth != new.gap_depth
            && !matches!(local(&plot.name), "pie3DChart" | "surface3DChart")
        {
            let before = [
                "barDir",
                "grouping",
                "varyColors",
                "ser",
                "dLbls",
                "dropLines",
                "gapWidth",
            ];
            let value = num(f64::from(new.gap_depth.round()));
            set(&mut parts, "gapDepth", &value, &before, ctx);
        }
        if old.shape != new.shape && local(&plot.name) == "bar3DChart" {
            let name = shape_name(new.shape);
            // A series with a shape of its own takes it too, as Excel's do.
            for ser in parts.iter_mut().filter(|k| local(&k.name) == "ser") {
                let mut own = children(&ser.xml);
                if let Some(i) = find(&own, "shape") {
                    own[i].xml = with_val(&own[i].xml, name);
                    ser.xml = rebuilt(&ser.xml, &own)?;
                }
            }
            let before = ["ser", "dLbls", "gapWidth", "gapDepth"];
            set(&mut parts, "shape", name, &before, ctx);
        }
        plot.xml = rebuilt(&plot.xml, &parts)?;
    }
    if old.names != new.names {
        for axis in area.iter_mut().filter(|k| local(&k.name) == "serAx") {
            let mut parts = children(&axis.xml);
            let hidden = u8::from(!new.names).to_string();
            set(&mut parts, "delete", &hidden, &["axId", "scaling"], ctx);
            axis.xml = rebuilt(&axis.xml, &parts)?;
        }
    }
    Some(true)
}

fn joined(kids: &[Child]) -> String {
    kids.iter().map(|k| k.xml.as_str()).collect()
}

/// The `val` of the child `name` set, or the child put after `before`.
fn set(kids: &mut Vec<Child>, name: &str, value: &str, before: &[&str], ctx: &Ctx<'_>) {
    match find(kids, name) {
        Some(i) if val_of(&kids[i].xml).as_deref() == Some(value) => {}
        Some(i) => kids[i].xml = with_val(&kids[i].xml, value),
        None => {
            let at = after(kids, before, 0);
            let xml = format!(r#"<c:{name} val="{value}"/>"#);
            kids.insert(at, ctx.el(&format!("c:{name}"), xml));
        }
    }
}
