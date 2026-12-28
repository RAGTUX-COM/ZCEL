//! Edits that keep a chart's plots, patched into its part where the part
//! has them: series taken out or put in, a series' colour, line width or
//! markers, and the primary axes' titles, bounds, units, formats and
//! gridlines. Everything else stays as the file wrote it, the formatting
//! of what changed included (a title keeps its font, a series its
//! effects). What Excel does, and so what this follows:
//!
//! - a deleted series takes its `ser` with it; the others keep their
//!   `idx`, so their colours, and have their `order` closed up;
//! - a new series comes after the others, with the next `idx` and `order`
//!   and the look of the one before it in its own accent;
//! - a colour is a solid fill (or line) in the series' `spPr`, a theme
//!   accent written as one; a line's colour goes to its markers' outline
//!   too;
//! - an axis taken away stays in the file with its `delete` set;
//! - drop lines, high-low lines, series lines, up/down bars, the data
//!   table, data labels, trendlines and error bars come in the look of the
//!   default chart style (see [`super::details`]);
//! - a secondary category axis shown is put along the far side;
//! - an axis' bounds are `max` and `min` in its `scaling`, its unit
//!   `majorUnit`, its format a `numFmt` not linked to the source, and a
//!   title read from a cell a `strRef` in its `tx`; the secondary value
//!   axis is edited as the primary one is;
//! - a point's colour is a `dPt` holding the series' shape properties
//!   with that fill;
//! - Change Colors writes every series (and slice) without a colour of
//!   its own in the new palette's colour, as a scheme colour with its
//!   shade or tint, and a monochromatic palette writes them all again
//!   when a series is added; the chart's `c:style` follows.

use std::collections::{HashMap, HashSet};

use zcel_core::chart::palette::{self, DEFAULT_PALETTE};
use zcel_core::chart::{AxisOptions, Chart, Crossing, Plot, PlotKind, Series, Source, of_point};

use super::super::{Child, Tag, children, local};
use super::{
    Data, child, declared, details, esc, formats, looks, num, rebuilt, series_xml, styles,
    title_is, with_val,
};

/// The fill elements a shape or a line has one of.
pub(super) const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];

/// The fill of a shape or a line that has none.
const NO_FILL: &str = "<a:noFill/>";

pub(super) fn find(kids: &[Child], name: &str) -> Option<usize> {
    kids.iter().position(|k| local(&k.name) == name)
}

/// Where to put an element that comes after any of `before`: after the
/// last of them there is, else at `default`.
pub(super) fn after(kids: &[Child], before: &[&str], default: usize) -> usize {
    kids.iter()
        .rposition(|k| before.contains(&local(&k.name)))
        .map_or(default, |i| i + 1)
}

/// A solid fill of `rgb`: one of the theme's accents by name, as Excel
/// writes a colour picked from them, so it follows the theme.
pub(super) fn solid(rgb: u32, accents: &[u32; 6]) -> String {
    match accents.iter().position(|a| *a == rgb) {
        Some(i) => format!(
            r#"<a:solidFill><a:schemeClr val="accent{}"/></a:solidFill>"#,
            i + 1
        ),
        None => format!(r#"<a:solidFill><a:srgbClr val="{rgb:06X}"/></a:solidFill>"#),
    }
}

/// Whether a series has the automatic colours of `chart`'s palette.
fn automatic(s: &Series, chart: &Chart) -> bool {
    own(s.fill, chart, s.index).is_none() && own(s.line, chart, s.index).is_none()
}

/// A colour of a series' own: one that is not its automatic one.
fn own(color: Option<u32>, chart: &Chart, index: u32) -> Option<u32> {
    color.filter(|c| *c != chart.automatic_color(index))
}

/// A solid fill of a palette's colour.
pub(super) fn toned(tone: palette::Tone) -> String {
    format!("<a:solidFill>{}</a:solidFill>", tone.xml())
}

pub(super) struct Ctx<'a> {
    pub accents: &'a [u32; 6],
    decls: &'a str,
    /// The chart as the file has it, and as it is now.
    pub was: &'a Chart,
    pub chart: &'a Chart,
}

impl Ctx<'_> {
    pub(super) fn el(&self, name: &str, xml: String) -> Child {
        child(name, declared(&xml, self.decls))
    }

    /// [`Self::el`] in the default style's look, in a chart that has a
    /// style.
    fn dressed(&self, name: &str, xml: String) -> Child {
        let mut el = self.el(name, xml);
        if self.chart.style.is_some() {
            el.xml = looks::dressed(&el.xml, self.decls);
        }
        el
    }

    /// `kids` (a shape's or a line's) with their fill set to `fill` (a
    /// solid fill's element), or taken away. `at` is where a fill goes.
    fn set_fill(&self, kids: &mut Vec<Child>, fill: Option<&str>, at: usize) {
        let i = kids.iter().position(|k| FILLS.contains(&local(&k.name)));
        let at = i.unwrap_or(at);
        if let Some(i) = i {
            kids.remove(i);
        }
        if let Some(fill) = fill {
            let name = if fill == NO_FILL {
                "a:noFill"
            } else {
                "a:solidFill"
            };
            kids.insert(at, self.el(name, fill.to_owned()));
        }
    }

    /// A line's (`ln`) kids changed: its colour when `color` is given,
    /// its width when `width` is.
    fn set_line(
        &self,
        ln: Option<&str>,
        color: Option<Option<&str>>,
        width: Option<Option<f32>>,
    ) -> Option<String> {
        let xml = ln.map_or_else(|| declared("<a:ln/>", self.decls), str::to_owned);
        let mut tag = Tag::parse(&xml)?;
        let mut kids = children(&xml);
        if let Some(color) = color {
            self.set_fill(&mut kids, color, 0);
        }
        if let Some(width) = width {
            match width {
                Some(w) => tag.set("w", ((w * 12_700.).round() as i64).to_string()),
                None => tag.attrs.retain(|(k, _)| k != "w"),
            }
        }
        let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
        Some(tag.to_xml(&inner))
    }

    /// A shape's properties (`spPr`) changed in fill, line colour or
    /// width; `None` if they come out empty.
    fn set_shape(
        &self,
        sp: Option<&str>,
        fill: Option<Option<&str>>,
        line: Option<Option<&str>>,
        width: Option<Option<f32>>,
    ) -> Option<String> {
        let xml = sp.map_or_else(|| declared("<c:spPr/>", self.decls), str::to_owned);
        let mut kids = children(&xml);
        let geometry = ["xfrm", "custGeom", "prstGeom"];
        if let Some(fill) = fill {
            let at = after(&kids, &geometry, 0);
            self.set_fill(&mut kids, fill, at);
        }
        if line.is_some() || width.is_some() {
            let i = find(&kids, "ln");
            let ln = self.set_line(i.map(|i| kids[i].xml.as_str()), line, width)?;
            match i {
                Some(i) => kids[i].xml = ln,
                None => {
                    let at = after(&kids, &[&geometry[..], &FILLS[..]].concat(), 0);
                    kids.insert(at, child("a:ln", ln));
                }
            }
        }
        // A line left with nothing to say goes.
        kids.retain(|k| local(&k.name) != "ln" || !is_bare(&k.xml));
        if kids.is_empty() {
            return None;
        }
        let tag = super::super::split_element(&xml)?.0;
        let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
        Some(tag.to_xml(&inner))
    }
}

/// An element with no attributes and no content (`<a:ln/>`).
fn is_bare(xml: &str) -> bool {
    Tag::parse(xml).is_some_and(|t| t.attrs.is_empty()) && children(xml).is_empty()
}

/// The `ser` of `old` changed to show `new`'s colour, line width,
/// markers and points' colours; `None` if nothing about them changed.
/// `points` is how many points the series has.
fn patch_series(
    xml: &str,
    old: &Series,
    new: &Series,
    (was, plot): (&Plot, &Plot),
    points: u32,
    ctx: &Ctx<'_>,
) -> Option<String> {
    let lined = ctx.chart.is_lined(plot);
    let (old_auto, new_auto) = (
        ctx.was.automatic_color(old.index),
        ctx.chart.automatic_color(new.index),
    );
    let tone = toned(ctx.chart.automatic_tone(new.index));
    let palette = ctx.chart.palette != DEFAULT_PALETTE;
    let on_line = lined && !new.no_line;
    // What to paint a fill or a line (`used`: the one the series' colour
    // is drawn with) with, if that changed: a colour of its own, or the
    // palette's, written out where the file had one or the palette is not
    // the default, as Excel writes them.
    let paint = |o: Option<u32>, n: Option<u32>, used: bool| -> Option<Option<String>> {
        let own_old = o.filter(|c| *c != old_auto);
        let own_new = n.filter(|c| *c != new_auto);
        if own_old != own_new {
            return Some(match own_new {
                Some(c) => Some(solid(c, ctx.accents)),
                None if used && (o.is_some() || palette) => Some(tone.clone()),
                None => None,
            });
        }
        // Both automatic, and the palette gives another colour now.
        (own_new.is_none() && used && old_auto != new_auto).then(|| Some(tone.clone()))
    };
    let fill = paint(old.fill, new.fill, !on_line);
    let was_drawn = old.drawn_line(ctx.was.is_lined(was));
    let line = if lined && old.no_line != new.no_line {
        // The line turned off, or on again in the colour it has.
        let color = match new.line.filter(|c| *c != new_auto) {
            Some(c) => solid(c, ctx.accents),
            None => tone.clone(),
        };
        Some(Some(if new.no_line {
            NO_FILL.to_owned()
        } else {
            color
        }))
    } else {
        paint(was_drawn, new.drawn_line(lined), on_line)
    };
    let width = (old.line_width != new.line_width).then_some(new.line_width);
    let markers = (lined && old.markers != new.markers).then_some(new.markers);
    let mut kids = children(xml);
    let mut changed = false;
    if fill.is_some() || line.is_some() || width.is_some() {
        let i = find(&kids, "spPr");
        let sp = ctx.set_shape(
            i.map(|i| kids[i].xml.as_str()),
            fill.as_ref().map(Option::as_deref),
            line.as_ref().map(Option::as_deref),
            width,
        );
        // What Excel keeps of a line turned off, and of a fill until there
        // is one again.
        let sp = sp.and_then(|sp| {
            let mut now = children(&sp);
            let was = i.map(|i| children(&kids[i].xml)).unwrap_or_default();
            if let Some(Some(line)) = &line {
                if line == NO_FILL {
                    formats::keep_line_of(&was, &mut now, ctx.accents, ctx.decls);
                } else {
                    formats::forget_line(&mut now);
                }
            }
            if let Some(Some(_)) = &fill {
                formats::forget_fill(&mut now);
            }
            rebuilt(&sp, &now)
        });
        match (i, sp) {
            (Some(i), Some(sp)) => kids[i].xml = sp,
            (Some(i), None) => {
                kids.remove(i);
            }
            (None, Some(sp)) => {
                let at = after(&kids, &["idx", "order", "tx"], 0);
                kids.insert(at, child("c:spPr", sp));
            }
            (None, None) => {}
        }
        changed = true;
    }
    if lined && (markers.is_some() || fill.is_some() || line.is_some()) {
        patch_marker(
            &mut kids,
            new,
            fill.as_ref().map(Option::as_deref),
            // The points keep their outline when the line goes.
            line.as_ref()
                .map(Option::as_deref)
                .filter(|line| *line != Some(NO_FILL)),
            markers,
            ctx,
        );
        changed = true;
    }
    if matches!(plot.kind, PlotKind::Bar { .. } | PlotKind::Pie { .. }) {
        let varies = matches!(plot.kind, PlotKind::Pie { .. })
            || (plot.vary_colors && plot.series.len() == 1);
        changed |= patch_points(&mut kids, old, new, varies, points, ctx);
    }
    if matches!(plot.kind, PlotKind::Pie { .. }) {
        changed |= patch_explosion(&mut kids, old, new, ctx);
    }
    changed |= details::patch_series(&mut kids, (was, old), (plot, new), ctx);
    if !changed {
        return None;
    }
    rebuilt(xml, &kids)
}

/// The point at `i` among the `kids` of its series with the series' fill
/// in the place of its own; `None` for one with nothing else of its own.
fn in_theirs(kids: &[Child], i: usize) -> Option<String> {
    let shape = |kids: &[Child]| find(kids, "spPr").map(|at| children(&kids[at].xml));
    let filled = |k: &Child| FILLS.contains(&local(&k.name));
    let theirs = shape(kids).unwrap_or_default();
    let mut parts = children(&kids[i].xml);
    let mut own = shape(&parts)?;
    let rest = |kids: &[Child]| -> Vec<String> {
        let rest = kids
            .iter()
            .filter(|k| !filled(k) && local(&k.name) != "extLst");
        rest.map(|k| k.xml.clone()).collect()
    };
    let more = ["explosion", "marker", "pictureOptions"];
    if rest(&own) == rest(&theirs) && !more.iter().any(|name| find(&parts, name).is_some()) {
        return None;
    }
    let at = own.iter().position(filled).unwrap_or(0);
    own.retain(|k| !filled(k));
    let fill = theirs.iter().filter(|k| filled(k)).cloned();
    own.splice(at..at, fill);
    let at = find(&parts, "spPr")?;
    parts[at].xml = rebuilt(&parts[at].xml, &own)?;
    rebuilt(&kids[i].xml, &parts)
}

/// The `dPt` elements of a bar or pie series' `kids` made to give each
/// point the colour it has in `new`: its own, or for points that vary
/// (slices) the palette's, written out as Excel writes them. `true` if
/// any changed.
fn patch_points(
    kids: &mut Vec<Child>,
    old: &Series,
    new: &Series,
    varies: bool,
    count: u32,
    ctx: &Ctx<'_>,
) -> bool {
    let bars = !varies || find(kids, "invertIfNegative").is_some();
    let taken = |chart: &Chart, s: &Series, p: u32| {
        if varies {
            chart.automatic_point_tone(p, count).rgb(&chart.accents)
        } else {
            s.fill
                .or(s.line)
                .unwrap_or_else(|| chart.automatic_color(s.index))
        }
    };
    let own = |chart: &Chart, s: &Series, p: u32| {
        of_point(&s.point_fills, p)
            .copied()
            .filter(|c| *c != taken(chart, s, p))
    };
    let mut points: Vec<u32> = old
        .point_fills
        .iter()
        .chain(&new.point_fills)
        .map(|(i, _)| *i)
        .collect();
    if varies {
        points.extend(0..count);
    }
    points.sort_unstable();
    points.dedup();
    // Where the points are among the others: there can be very many.
    let is = |k: &Child| local(&k.name) == "dPt";
    // After what a series starts with.
    let start = after(
        kids,
        &[
            "idx",
            "order",
            "tx",
            "spPr",
            "invertIfNegative",
            "pictureOptions",
            "explosion",
            "marker",
        ],
        0,
    );
    let start = kids.iter().position(is).unwrap_or(start);
    let mut there = HashMap::new();
    for (i, kid) in kids.iter().enumerate().filter(|(_, k)| is(k)) {
        if let Some(p) = index_of(&kid.xml) {
            there.entry(p).or_insert(i);
        }
    }
    let mut added: Vec<(u32, Child)> = Vec::new();
    let mut gone: HashSet<usize> = HashSet::new();
    let mut changed = false;
    for p in points {
        let (own_old, own_new) = (own(ctx.was, old, p), own(ctx.chart, new, p));
        let (taken_old, taken_new) = (taken(ctx.was, old, p), taken(ctx.chart, new, p));
        if own_old == own_new && (own_new.is_some() || taken_old == taken_new) {
            continue;
        }
        let fill = match own_new {
            Some(c) => Some(solid(c, ctx.accents)),
            None if varies => Some(toned(ctx.chart.automatic_point_tone(p, count))),
            None => None,
        };
        match (there.get(&p).copied(), fill) {
            (Some(i), Some(fill)) => {
                let mut parts = children(&kids[i].xml);
                let sp = find(&parts, "spPr");
                let shape = ctx.set_shape(
                    sp.map(|s| parts[s].xml.as_str()),
                    Some(Some(&fill)),
                    None,
                    None,
                );
                match (sp, shape) {
                    (Some(s), Some(shape)) => parts[s].xml = shape,
                    (None, Some(shape)) => {
                        let at = after(
                            &parts,
                            &["idx", "invertIfNegative", "marker", "bubble3D", "explosion"],
                            1,
                        );
                        parts.insert(at, child("c:spPr", shape));
                    }
                    _ => {}
                }
                if let Some(xml) = rebuilt(&kids[i].xml, &parts) {
                    kids[i].xml = xml;
                }
            }
            (None, Some(fill)) => {
                // The series' look, in the point's colour.
                let sp = find(kids, "spPr").map(|s| kids[s].xml.clone());
                let shape = ctx
                    .set_shape(sp.as_deref(), Some(Some(&fill)), None, None)
                    .unwrap_or_default();
                let invert = if bars {
                    r#"<c:invertIfNegative val="0"/>"#
                } else {
                    ""
                };
                let point = ctx.el(
                    "c:dPt",
                    format!(
                        r#"<c:dPt><c:idx val="{p}"/>{invert}<c:bubble3D val="0"/>{shape}</c:dPt>"#
                    ),
                );
                added.push((p, point));
            }
            (Some(i), None) => match in_theirs(kids, i) {
                Some(xml) => kids[i].xml = xml,
                None => _ = gone.insert(i),
            },
            (None, None) => continue,
        }
        changed = true;
    }
    if !added.is_empty() || !gone.is_empty() {
        let mut n = 0;
        let mut single: Vec<(Option<u32>, Child)> = Vec::new();
        kids.retain(|k| {
            if is(k) && !gone.contains(&n) {
                single.push((index_of(&k.xml), k.clone()));
            }
            n += 1;
            !is(k)
        });
        if !added.is_empty() {
            single.extend(added.into_iter().map(|(p, k)| (Some(p), k)));
            // In order of index.
            single.sort_by_key(|(p, _)| *p);
        }
        kids.splice(start..start, single.into_iter().map(|(_, k)| k));
    }
    changed
}

/// How far the slices of a pie series' `kids` are pulled out, as `new`
/// has it. `true` if that changed anything.
fn patch_explosion(kids: &mut Vec<Child>, old: &Series, new: &Series, ctx: &Ctx<'_>) -> bool {
    let (was, now) = (&old.detail, &new.detail);
    if (was.explosion, &was.exploded) == (now.explosion, &now.exploded) {
        return false;
    }
    let by = |by: u32| {
        ctx.el(
            "c:explosion",
            format!(r#"<c:explosion val="{}"/>"#, by.min(400)),
        )
    };
    let set = |kids: &mut Vec<Child>, value: Option<u32>, before: &[&str], from: usize| {
        kids.retain(|k| local(&k.name) != "explosion");
        if let Some(value) = value {
            let at = after(kids, before, from);
            kids.insert(at, by(value));
        }
    };
    let whole = Some(now.explosion).filter(|by| *by > 0);
    set(kids, whole, &["idx", "order", "tx", "spPr"], 0);
    let mut there = Vec::new();
    for kid in kids.iter_mut().filter(|k| local(&k.name) == "dPt") {
        let Some(point) = index_of(&kid.xml) else {
            continue;
        };
        there.push(point);
        let own = of_point(&now.exploded, point).copied();
        if of_point(&was.exploded, point).copied() == own {
            continue;
        }
        let mut parts = children(&kid.xml);
        set(
            &mut parts,
            own,
            &["idx", "invertIfNegative", "marker", "bubble3D"],
            1,
        );
        if let Some(xml) = rebuilt(&kid.xml, &parts) {
            kid.xml = xml;
        }
    }
    for &(point, out) in &now.exploded {
        if there.contains(&point) {
            continue;
        }
        let start = after(kids, &["idx", "order", "tx", "spPr", "explosion"], 0);
        let before = kids[start..]
            .iter()
            .take_while(|k| local(&k.name) == "dPt" && index_of(&k.xml) < Some(point));
        let at = start + before.count();
        let xml = format!(
            r#"<c:dPt><c:idx val="{point}"/><c:bubble3D val="0"/><c:explosion val="{out}"/></c:dPt>"#
        );
        kids.insert(at, ctx.el("c:dPt", xml));
    }
    true
}

/// A line or scatter series' marker: shown or not, and its colours
/// following the series' (the fill for points with no line, the outline
/// for a line's).
fn patch_marker(
    kids: &mut Vec<Child>,
    new: &Series,
    fill: Option<Option<&str>>,
    line: Option<Option<&str>>,
    markers: Option<Option<bool>>,
    ctx: &Ctx<'_>,
) {
    let i = find(kids, "marker");
    let shown = markers.flatten();
    // Only a marker being shown, or one there already, is worth writing.
    if i.is_none() && shown != Some(true) {
        return;
    }
    let xml = i.map_or_else(
        || declared("<c:marker/>", ctx.decls),
        |i| kids[i].xml.clone(),
    );
    let mut parts = children(&xml);
    if let Some(shown) = shown {
        let symbol = find(&parts, "symbol");
        let current = symbol.and_then(|s| super::val_of(&parts[s].xml));
        let want = match (shown, current.as_deref()) {
            (false, _) => Some("none"),
            (true, None | Some("none")) => Some("circle"),
            (true, Some(_)) => None,
        };
        if let Some(want) = want {
            match symbol {
                Some(s) => parts[s].xml = with_val(&parts[s].xml, want),
                None => parts.insert(
                    0,
                    ctx.el("c:symbol", format!(r#"<c:symbol val="{want}"/>"#)),
                ),
            }
            if shown {
                // The size and the look Excel makes them in.
                let made = formats::drawn_fill(ctx.chart, new.index);
                for part in children(&formats::new_marker(&made, ctx.decls)) {
                    let name = local(&part.name).to_owned();
                    if find(&parts, &name).is_none() {
                        let at = after(&parts, &["symbol", "size"], 0);
                        parts.insert(at, part);
                    }
                }
            } else {
                parts.retain(|p| !matches!(local(&p.name), "size" | "spPr"));
            }
        }
    }
    let sp = find(&parts, "spPr");
    // The points take the fill when there is no line to colour, and a
    // line's colour goes round them too, as Excel's Format Line does.
    let marker_fill = fill.filter(|_| new.no_line);
    let marker_line = line;
    if (marker_fill.is_some() || marker_line.is_some()) && (sp.is_some() || i.is_none()) {
        let shape = ctx.set_shape(
            sp.map(|s| parts[s].xml.as_str()),
            marker_fill,
            marker_line,
            None,
        );
        match (sp, shape) {
            (Some(s), Some(shape)) => parts[s].xml = shape,
            (Some(s), None) => {
                parts.remove(s);
            }
            (None, Some(shape)) => {
                let at = after(&parts, &["symbol", "size"], 0);
                parts.insert(at, child("c:spPr", shape));
            }
            (None, None) => {}
        }
    }
    let Some(marker) = rebuilt(&xml, &parts) else {
        return;
    };
    match i {
        Some(i) => kids[i].xml = marker,
        None => {
            let at = after(kids, &["idx", "order", "tx", "spPr"], 0);
            kids.insert(at, child("c:marker", marker));
        }
    }
}

/// `xml` with the colour the palette gave a series (`from`, as the file
/// has it) swapped for the one it gives another (`to`): the look of one
/// series made another's. `None` unless `xml` names `from`.
fn retoned(xml: &str, from: palette::Tone, to: palette::Tone) -> Option<String> {
    let old = from.xml();
    xml.contains(&old).then(|| xml.replace(&old, &to.xml()))
}

/// A new series in `plot`, written from the book. It takes the shape
/// properties of the series before it (`sibling`, as the file has it) in
/// its own colour from the palette, as Excel's new series takes the look
/// of the others in the chart's colours, when both have their automatic
/// colours and the same line.
fn new_series(
    plot: &Plot,
    series: &Series,
    sibling: Option<(&Series, &str)>,
    data: &Data<'_>,
    ctx: &Ctx<'_>,
) -> String {
    let xml = declared(
        &series_xml(plot, series, data, &super::Carried::default()),
        ctx.decls,
    );
    let Some((was, sibling_xml)) = sibling else {
        return xml;
    };
    if !automatic(was, ctx.was)
        || !automatic(series, ctx.chart)
        || was.no_line != series.no_line
        || was.line_width != series.line_width
    {
        return xml;
    }
    let theirs = children(sibling_xml);
    let Some(look) = find(&theirs, "spPr").and_then(|i| {
        Some((
            theirs[i].name.clone(),
            retoned(
                &theirs[i].xml,
                ctx.was.automatic_tone(was.index),
                ctx.chart.automatic_tone(series.index),
            )?,
        ))
    }) else {
        return xml;
    };
    let mut kids = children(&xml);
    match find(&kids, "spPr") {
        Some(i) => kids[i].xml = look.1,
        None => {
            let at = after(&kids, &["idx", "order", "tx"], 0);
            kids.insert(at, child(&look.0, look.1));
        }
    }
    rebuilt(&xml, &kids).unwrap_or(xml)
}

/// Whether the chart's `new` is the file's `old`: the same index, and
/// both reading their values from a place in a part or neither. A series
/// the chart added reads from no place yet, so one that takes the index
/// of a series deleted (as Excel's take the lowest free) is not taken for
/// it. (The places themselves move when a formula comes or goes.)
pub(super) fn same_series(old: &Series, new: &Series) -> bool {
    let placed = |s: &Series| s.values.as_ref().is_some_and(|v| v.slot.is_some());
    old.index == new.index && placed(old) == placed(new)
}

/// The `idx` of a `ser` or a `dPt`.
pub(super) fn index_of(xml: &str) -> Option<u32> {
    let kids = children(xml);
    super::val_of(&kids[find(&kids, "idx")?].xml)?.parse().ok()
}

/// A plot's element with its series as `plot` has them, those of `was`
/// patched where they stay, new ones written; `None` if nothing changed.
/// Says whether a series went or came, which closes up their order.
fn patch_plot(
    xml: &str,
    was: &Plot,
    plot: &Plot,
    data: &Data<'_>,
    ctx: &Ctx<'_>,
) -> Option<(String, bool)> {
    let kids = children(xml);
    let sers: Vec<(usize, Option<u32>)> = kids
        .iter()
        .enumerate()
        .filter(|(_, k)| local(&k.name) == "ser")
        .map(|(i, k)| (i, index_of(&k.xml)))
        .collect();
    // The file's series each of the chart's is, by place: the file's
    // series are read in the order they are written.
    if sers.len() != was.series.len() {
        return None;
    }
    let mut taken = vec![false; sers.len()];
    let matched: Vec<Option<usize>> = plot
        .series
        .iter()
        .map(|series| {
            let j = (0..sers.len()).find(|&j| !taken[j] && same_series(&was.series[j], series))?;
            taken[j] = true;
            Some(j)
        })
        .collect();
    let points_of = |series: &Series| {
        let values = series.values.as_ref();
        values.map_or(0, |v| data.points(v, data.visible_only).0.len() as u32)
    };
    let mut changed = false;
    let mut moved = false;
    let mut written = Vec::new();
    for (k, series) in plot.series.iter().enumerate() {
        match matched[k] {
            Some(j) => {
                let (i, _) = sers[j];
                let points = points_of(series);
                match patch_series(
                    &kids[i].xml,
                    &was.series[j],
                    series,
                    (was, plot),
                    points,
                    ctx,
                ) {
                    Some(new) => {
                        changed = true;
                        written.push(child(&kids[i].name, new));
                    }
                    None => written.push(kids[i].clone()),
                }
            }
            None => {
                changed = true;
                moved = true;
                // The look of the series before it, as the file has it,
                // if that one keeps its automatic colours.
                let sibling = k.checked_sub(1).and_then(|before| {
                    let j = matched[before]?;
                    let now = &plot.series[before];
                    automatic(now, ctx.chart)
                        .then_some((&was.series[j], kids[sers[j].0].xml.as_str()))
                });
                let xml = new_series(plot, series, sibling, data, ctx);
                // Last in order, until the order is closed up below.
                let mut parts = children(&xml);
                if let Some(i) = find(&parts, "order") {
                    parts[i].xml = with_val(&parts[i].xml, &u32::MAX.to_string());
                }
                written.push(child("c:ser", rebuilt(&xml, &parts).unwrap_or(xml)));
            }
        }
    }
    // A series of the file's that the chart no longer has goes.
    if taken.contains(&false) {
        changed = true;
        moved = true;
    }
    let labels_change = !details::same_labels(was, plot, &matched, ctx);
    if !changed && !labels_change {
        return None;
    }
    // The series stand together, after what a plot starts with.
    let first = sers.first().map(|(i, _)| *i).unwrap_or_else(|| {
        after(
            &kids,
            &[
                "barDir",
                "grouping",
                "scatterStyle",
                "radarStyle",
                "ofPieType",
                "wireframe",
                "varyColors",
            ],
            0,
        )
    });
    let mut out: Vec<Child> = kids[..first]
        .iter()
        .filter(|k| local(&k.name) != "ser")
        .cloned()
        .collect();
    out.extend(written);
    out.extend(
        kids[first..]
            .iter()
            .filter(|k| local(&k.name) != "ser")
            .cloned(),
    );
    if labels_change {
        details::patch_labels(&mut out, was, plot, &matched, &points_of, ctx);
    }
    Some((rebuilt(xml, &out)?, moved))
}

/// A plot's element with the lines and bars between its series that
/// `plot` has, those `was` had already as the file wrote them; `None` if
/// they are the same.
fn patch_lines(xml: &str, was: &Plot, plot: &Plot, ctx: &Ctx<'_>) -> Option<String> {
    let (old, new) = (&was.lines, &plot.lines);
    if old.same_as(new) && was.kind == plot.kind {
        return None;
    }
    let wanted = children(&format!(
        "<c:plot>{}</c:plot>",
        super::plot_lines(plot, ctx.chart)
    ));
    let mut kids = children(xml);
    let mut before = vec!["grouping", "varyColors", "ser", "dLbls"];
    for (name, same) in [
        ("dropLines", old.drop == new.drop),
        ("hiLowLines", old.high_low == new.high_low),
        ("upDownBars", old.up_down == new.up_down),
    ] {
        if !same {
            kids.retain(|k| local(&k.name) != name);
            if let Some(line) = wanted.iter().find(|k| local(&k.name) == name) {
                let at = after(&kids, &before, 0);
                kids.insert(at, ctx.dressed(&line.name, line.xml.clone()));
            }
        }
        before.push(name);
    }
    // How far apart bars are, and how large a doughnut's hole.
    let settings = [
        ("gapWidth", gap(was), gap(plot)),
        ("overlap", overlap(was), overlap(plot)),
        ("firstSliceAng", angle(was), angle(plot)),
        ("holeSize", hole(was), hole(plot)),
    ];
    before.push("firstSliceAng");
    for (name, old, new) in settings {
        let i = find(&kids, name);
        match (new, i) {
            _ if old == new => {}
            (None, Some(i)) => {
                kids.remove(i);
            }
            (None, None) => {}
            (Some(v), Some(i)) => kids[i].xml = with_val(&kids[i].xml, &v.to_string()),
            (Some(v), None) => {
                let at = after(&kids, &before, 0);
                kids.insert(
                    at,
                    ctx.el(&format!("c:{name}"), format!(r#"<c:{name} val="{v}"/>"#)),
                );
            }
        }
        before.push(name);
    }
    if old.series != new.series {
        kids.retain(|k| local(&k.name) != "serLines");
        if new.series && matches!(plot.kind, PlotKind::Bar { .. }) {
            let at = after(&kids, &before, 0);
            kids.insert(at, ctx.dressed("c:serLines", "<c:serLines/>".to_owned()));
        }
    }
    rebuilt(xml, &kids)
}

/// A bar plot's gap width, in the file's percent.
pub(super) fn gap(plot: &Plot) -> Option<i32> {
    match plot.kind {
        PlotKind::Bar { gap, .. } => Some((gap * 100.).round().clamp(0., 500.) as i32),
        _ => None,
    }
}

/// A bar plot's overlap, unless it is none, which goes unsaid.
pub(super) fn overlap(plot: &Plot) -> Option<i32> {
    match plot.kind {
        PlotKind::Bar { overlap, .. } => {
            Some((overlap * 100.).round().clamp(-100., 100.) as i32).filter(|o| *o != 0)
        }
        _ => None,
    }
}

/// A doughnut's hole; a pie has none.
pub(super) fn hole(plot: &Plot) -> Option<i32> {
    match plot.kind {
        PlotKind::Pie { hole, .. } if hole > 0. => {
            Some((hole * 100.).round().clamp(10., 90.) as i32)
        }
        _ => None,
    }
}

/// How far round a pie's first slice starts.
fn angle(plot: &Plot) -> Option<i32> {
    match plot.kind {
        PlotKind::Pie { first_angle, .. } => Some(first_angle.round().clamp(0., 360.) as i32),
        _ => None,
    }
}

/// Whether two plots are of one kind, but for how far apart their bars
/// are, where their first slice starts and the size of their hole, which
/// can be set where they are.
fn same_kind(a: &Plot, b: &Plot) -> bool {
    let bare = |p: &Plot| {
        let mut kind = p.kind.clone();
        match &mut kind {
            PlotKind::Bar { gap, overlap, .. } => (*gap, *overlap) = (0., 0.),
            PlotKind::Pie { hole, first_angle } => {
                *first_angle = 0.;
                if *hole > 0. {
                    *hole = 1.;
                }
            }
            _ => {}
        }
        kind
    };
    a.secondary == b.secondary && bare(a) == bare(b)
}

/// Sets each series' `order` to its place among them all, closed up: the
/// file's order kept, new series (ordered `u32::MAX` so far) last.
fn close_up_orders(plots: &mut [Child]) {
    let mut all: Vec<(usize, usize, u32)> = Vec::new();
    let parsed: Vec<Vec<Child>> = plots.iter().map(|p| children(&p.xml)).collect();
    for (p, kids) in parsed.iter().enumerate() {
        for (k, kid) in kids.iter().enumerate() {
            if local(&kid.name) != "ser" {
                continue;
            }
            let parts = children(&kid.xml);
            let order = find(&parts, "order")
                .and_then(|i| super::val_of(&parts[i].xml)?.parse().ok())
                .unwrap_or(u32::MAX);
            all.push((p, k, order));
        }
    }
    let mut sorted = all.clone();
    sorted.sort_by_key(|&(p, k, order)| (order, p, k));
    let mut parsed = parsed;
    let mut touched = vec![false; plots.len()];
    for (place, &(p, k, order)) in sorted.iter().enumerate() {
        if order == place as u32 {
            continue;
        }
        let ser = &parsed[p][k].xml;
        let mut parts = children(ser);
        if let Some(i) = find(&parts, "order") {
            parts[i].xml = with_val(&parts[i].xml, &place.to_string());
            if let Some(new) = rebuilt(ser, &parts) {
                parsed[p][k].xml = new;
                touched[p] = true;
            }
        }
    }
    for (p, plot) in plots.iter_mut().enumerate() {
        if touched[p]
            && let Some(new) = rebuilt(&plot.xml, &parsed[p])
        {
            plot.xml = new;
        }
    }
}

/// The text body of an axis title as Excel's default chart style writes
/// it, on its side when `turned`.
fn title_body(turned: bool) -> String {
    format!(
        r#"<a:bodyPr rot="{}" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/>"#,
        if turned { "-5400000" } else { "0" }
    )
}

/// The font of an axis title in Excel's default chart style.
const TITLE_FONT: &str = r#"<a:defRPr sz="1000" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr>"#;

/// What follows a new axis title's text, as Excel writes it in its
/// default chart style: no fill or line, and the font. A title without
/// them makes Excel take the chart for one of no style (`ChartStyle` and
/// `ChartColor` read 2).
pub(super) fn title_look(turned: bool) -> String {
    format!(r#"<c:overlay val="0"/>{}"#, title_text(turned))
}

/// The box and the font of such a title, and of the label of an axis'
/// units.
pub(super) fn title_text(turned: bool) -> String {
    format!(
        r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr><c:txPr>{}<a:p><a:pPr>{TITLE_FONT}</a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#,
        title_body(turned)
    )
}

/// A title's rich text with `text` in it, keeping the look of `old` (its
/// body, paragraph and first run's properties) when it had rich text, and
/// else in Excel's default style.
pub(super) fn retitled(old: Option<&str>, text: &str, turned: bool, decls: &str) -> String {
    let rich = old.and_then(|t| {
        let tx = children(t).into_iter().find(|k| local(&k.name) == "tx")?;
        children(&tx.xml)
            .into_iter()
            .find(|k| local(&k.name) == "rich")
    });
    let Some(rich) = rich else {
        let rich = format!(
            r#"<c:rich>{}<a:p><a:pPr>{TITLE_FONT}</a:pPr><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p></c:rich>"#,
            title_body(turned),
            esc(text)
        );
        return declared(&rich, decls);
    };
    let kids = children(&rich.xml);
    let keep = |name: &str| {
        kids.iter()
            .find(|k| local(&k.name) == name)
            .map(|k| k.xml.clone())
            .unwrap_or_default()
    };
    let p = kids.iter().find(|k| local(&k.name) == "p");
    let p_kids = p.map(|p| children(&p.xml)).unwrap_or_default();
    let p_pr = p_kids
        .iter()
        .find(|k| local(&k.name) == "pPr")
        .map(|k| k.xml.clone())
        .unwrap_or_default();
    let r_pr = p_kids
        .iter()
        .find(|k| local(&k.name) == "r")
        .and_then(|r| {
            children(&r.xml)
                .into_iter()
                .find(|k| local(&k.name) == "rPr")
        })
        .map(|k| k.xml)
        .unwrap_or_default();
    let prefix = |name: &str| {
        let n = &kids.first().map(|k| k.name.clone()).unwrap_or_default();
        match n.split_once(':') {
            Some((pre, _)) => format!("{pre}:{name}"),
            None => name.to_owned(),
        }
    };
    let (p_el, r_el, t_el) = (prefix("p"), prefix("r"), prefix("t"));
    let body = format!(
        "{}{}<{p_el}>{p_pr}<{r_el}>{r_pr}<{t_el}>{}</{t_el}></{r_el}></{p_el}>",
        keep("bodyPr"),
        keep("lstStyle"),
        esc(text)
    );
    let (tag, _) = super::super::split_element(&rich.xml).expect("an element");
    tag.to_xml(&body)
}

/// An axis element changed to show `new` where it differs from `old`:
/// whether it shows, its title, bounds, unit, format, tick marks and
/// gridlines, which way it runs, where it crosses and the side its labels
/// are on. `secondary` for the axes that change sides with where they
/// cross. `None` if nothing changed.
fn patch_axis(
    xml: &str,
    old: &AxisOptions,
    new: &AxisOptions,
    secondary: bool,
    data: &Data<'_>,
    ctx: &Ctx<'_>,
) -> Option<String> {
    let values = Tag::parse(xml).is_some_and(|t| local(&t.name) == "valAx");
    let mut kids = children(xml);
    let mut changed = false;
    let turned = find(&kids, "axPos")
        .and_then(|i| super::val_of(&kids[i].xml))
        .is_some_and(|p| p == "l" || p == "r");
    if values && (old.min, old.max, old.log) != (new.min, new.max, new.log) {
        let i = find(&kids, "scaling")?;
        let mut parts = children(&kids[i].xml);
        parts.retain(|p| !matches!(local(&p.name), "min" | "max"));
        if old.log != new.log {
            parts.retain(|p| local(&p.name) != "logBase");
            if new.log.is_some() {
                parts.insert(0, ctx.el("c:logBase", super::log_base(new)));
            }
        }
        let at = after(&parts, &["logBase", "orientation"], 0);
        let mut bounds = Vec::new();
        if let Some(max) = new.max {
            bounds.push(ctx.el("c:max", format!(r#"<c:max val="{}"/>"#, num(max))));
        }
        if let Some(min) = new.min {
            bounds.push(ctx.el("c:min", format!(r#"<c:min val="{}"/>"#, num(min))));
        }
        parts.splice(at..at, bounds);
        kids[i].xml = rebuilt_or_empty(&kids[i].xml, &parts)?;
        changed = true;
    }
    if old.reversed != new.reversed {
        let i = find(&kids, "scaling")?;
        let mut parts = children(&kids[i].xml);
        parts.retain(|p| local(&p.name) != "orientation");
        let way = if new.reversed { "maxMin" } else { "minMax" };
        let at = after(&parts, &["logBase"], 0);
        let xml = format!(r#"<c:orientation val="{way}"/>"#);
        parts.insert(at, ctx.el("c:orientation", xml));
        kids[i].xml = rebuilt_or_empty(&kids[i].xml, &parts)?;
        changed = true;
    }
    if old.deleted != new.deleted {
        let xml = format!(r#"<c:delete val="{}"/>"#, u8::from(new.deleted));
        match find(&kids, "delete") {
            Some(i) => kids[i].xml = with_val(&kids[i].xml, &u8::from(new.deleted).to_string()),
            None => {
                let at = after(&kids, &["axId", "scaling"], 0);
                kids.insert(at, ctx.el("c:delete", xml));
            }
        }
        // Excel drops the look of an axis that is not shown, and one shown
        // again is in the style's.
        if new.deleted {
            kids.retain(|k| !matches!(local(&k.name), "spPr" | "txPr"));
        } else if ctx.chart.style.is_some()
            && find(&kids, "spPr").is_none()
            && let Some(at) = find(&kids, "crossAx")
        {
            let name = if values { "valAx" } else { "catAx" };
            kids.splice(at..at, looks::parts(name, ctx.decls));
        }
        changed = true;
    }
    // One shown says where it crosses, wherever that is.
    let unsaid = old.deleted
        && !new.deleted
        && !kids
            .iter()
            .any(|k| matches!(local(&k.name), "crosses" | "crossesAt"));
    if (old.crosses != new.crosses || unsaid)
        && let Some(at) = find(&kids, "crossAx")
    {
        kids.retain(|k| !matches!(local(&k.name), "crosses" | "crossesAt"));
        let xml = super::crosses(new.crosses);
        let name = match new.crosses {
            Crossing::At(_) => "c:crossesAt",
            _ => "c:crosses",
        };
        // One never shown does not say where it crosses.
        if !(secondary && new.deleted && new.crosses == Crossing::Auto) {
            kids.insert(at + 1, ctx.el(name, xml));
        }
        let far = new.crosses == Crossing::Max;
        if secondary
            && (old.crosses == Crossing::Max) != far
            && let Some(i) = find(&kids, "axPos")
        {
            let side = match (super::val_of(&kids[i].xml)?.as_str(), far) {
                ("l" | "r", true) => "r",
                ("l" | "r", false) => "l",
                (_, true) => "t",
                (_, false) => "b",
            };
            kids[i].xml = with_val(&kids[i].xml, side);
        }
        changed = true;
    }
    if old.labels != new.labels {
        let side = super::label_side(new.labels);
        match find(&kids, "tickLblPos") {
            Some(i) => kids[i].xml = with_val(&kids[i].xml, side),
            None => {
                let at = kids
                    .iter()
                    .position(|k| matches!(local(&k.name), "spPr" | "txPr" | "crossAx"));
                let xml = format!(r#"<c:tickLblPos val="{side}"/>"#);
                let el = ctx.el("c:tickLblPos", xml);
                kids.insert(at.unwrap_or(kids.len()), el);
            }
        }
        changed = true;
    }
    for (name, was, shown) in [
        ("majorGridlines", old.gridlines, new.gridlines),
        ("minorGridlines", old.minor_gridlines, new.minor_gridlines),
    ] {
        if was == shown {
            continue;
        }
        kids.retain(|k| local(&k.name) != name);
        if shown {
            let before = ["axId", "scaling", "delete", "axPos", "majorGridlines"];
            let end = before
                .iter()
                .position(|b| *b == name)
                .unwrap_or(before.len());
            let at = after(&kids, &before[..end], 0);
            let name = format!("c:{name}");
            let el = ctx.dressed(&name, format!("<{name}/>"));
            kids.insert(at, el);
        }
        changed = true;
    }
    for (name, was, ticks) in [
        ("majorTickMark", old.ticks, new.ticks),
        ("minorTickMark", old.minor_ticks, new.minor_ticks),
    ] {
        let Some(ticks) = ticks.filter(|_| was != ticks) else {
            continue;
        };
        let val = super::tick_mark(ticks);
        match find(&kids, name) {
            Some(i) => kids[i].xml = with_val(&kids[i].xml, val),
            None => {
                let end = styles::AXIS.iter().position(|n| *n == name).unwrap_or(0);
                let at = after(&kids, &styles::AXIS[..end], 0);
                let xml = format!(r#"<c:{name} val="{val}"/>"#);
                kids.insert(at, ctx.el(&format!("c:{name}"), xml));
            }
        }
        changed = true;
    }
    // A title read from a cell whose formula changed in its place is
    // patched with the formulas; one typed afresh is written here.
    let retyped = |t: &Option<Source>| {
        t.as_ref()
            .is_some_and(|t| t.formula.is_some() && t.slot.is_none())
    };
    if title_is(old.title.as_ref()) != title_is(new.title.as_ref())
        || (retyped(&new.title)
            && old.title.as_ref().and_then(|t| t.formula.as_ref())
                != new.title.as_ref().and_then(|t| t.formula.as_ref()))
    {
        let i = find(&kids, "title");
        let tx = |source: &Source, old: Option<&str>| match &source.formula {
            Some(_) => ctx.el("c:tx", format!("<c:tx>{}</c:tx>", data.text(source))),
            None => {
                let rich = retitled(old, &source.input(), turned, ctx.decls);
                ctx.el("c:tx", format!("<c:tx>{rich}</c:tx>"))
            }
        };
        match (&new.title, i) {
            (None, Some(i)) => {
                kids.remove(i);
            }
            (Some(source), Some(i)) => {
                let mut parts = children(&kids[i].xml);
                let tx = tx(source, Some(&kids[i].xml));
                match find(&parts, "tx") {
                    Some(t) => parts[t] = tx,
                    None => parts.insert(0, tx),
                }
                kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
            }
            (Some(source), None) => {
                let tx = tx(source, None).xml;
                let at = after(
                    &kids,
                    &[
                        "axId",
                        "scaling",
                        "delete",
                        "axPos",
                        "majorGridlines",
                        "minorGridlines",
                    ],
                    0,
                );
                kids.insert(
                    at,
                    ctx.el(
                        "c:title",
                        format!("<c:title>{tx}{}</c:title>", title_look(turned)),
                    ),
                );
            }
            (None, None) => {}
        }
        changed = true;
    }
    if old.format != new.format {
        let fmt = match &new.format {
            Some(f) => format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(f)),
            None => r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#.to_owned(),
        };
        let fmt = ctx.el("c:numFmt", fmt);
        match find(&kids, "numFmt") {
            Some(i) => kids[i] = fmt,
            None => {
                let at = after(
                    &kids,
                    &[
                        "axId",
                        "scaling",
                        "delete",
                        "axPos",
                        "majorGridlines",
                        "minorGridlines",
                        "title",
                    ],
                    0,
                );
                kids.insert(at, fmt);
            }
        }
        changed = true;
    }
    let mut put = |name: &str, xml: Option<String>| {
        kids.retain(|k| local(&k.name) != name);
        if let Some(xml) = xml {
            let end = styles::AXIS.iter().position(|n| *n == name).unwrap_or(0);
            let at = after(&kids, &styles::AXIS[..end], kids.len());
            kids.insert(at, ctx.el(&format!("c:{name}"), xml));
        }
        changed = true;
    };
    for (name, was, unit) in [
        ("majorUnit", old.major_unit, new.major_unit),
        ("minorUnit", old.minor_unit, new.minor_unit),
    ] {
        if values && was != unit {
            put(
                name,
                unit.map(|u| format!(r#"<c:{name} val="{}"/>"#, num(u))),
            );
        }
    }
    if values && (old.units, old.units_label) != (new.units, new.units_label) {
        put("dispUnits", super::display_units(new));
    }
    let axis = match changed {
        true => rebuilt(xml, &kids),
        false => None,
    };
    if values || old.kind == new.kind {
        return axis;
    }
    super::of_kind(axis.as_deref().unwrap_or(xml), new, data, ctx.decls).or(axis)
}

/// An element rebuilt from `kids`, which may be none.
fn rebuilt_or_empty(xml: &str, kids: &[Child]) -> Option<String> {
    let (tag, _) = super::super::split_element(xml)?;
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    Some(tag.to_xml(&inner))
}

/// The secondary category (or x) axis and value axis, found as
/// `charts::read` finds them: axes the first plot with axes does not name.
pub(super) fn secondary_axes(area: &[Child], scatter: bool) -> (Option<usize>, Option<usize>) {
    let ids = |xml: &str| super::axis_ids(&children(xml));
    let primary = area
        .iter()
        .filter(|c| local(&c.name).ends_with("Chart"))
        .map(|c| ids(&c.xml))
        .find(|ids| !ids.is_empty())
        .unwrap_or_default();
    let secondary = |c: &&Child| {
        local(&c.name).ends_with("Ax")
            && ids(&c.xml).first().is_some_and(|id| !primary.contains(id))
    };
    let along = |c: &Child| {
        let kids = children(&c.xml);
        find(&kids, "axPos")
            .and_then(|p| super::val_of(&kids[p].xml))
            .is_some_and(|p| p == "b" || p == "t")
    };
    let category = |c: &Child| match local(&c.name) {
        "catAx" | "dateAx" => true,
        "valAx" => scatter && along(c),
        _ => false,
    };
    let value = |c: &Child| local(&c.name) == "valAx" && !(scatter && along(c));
    let place = |test: &dyn Fn(&Child) -> bool| {
        area.iter()
            .position(|c| !primary.is_empty() && secondary(&c) && test(c))
    };
    (place(&category), place(&value))
}

/// `xml` (the chart space's `c:style`, or the `mc:AlternateContent`
/// holding it and `c14:style`) with every chart style in it set to
/// `legacy`, and the `c14:style` beside it to 100 more, as Change Colors
/// sets them.
fn restyled(xml: &str, legacy: u32) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(at) = rest.find("style val=\"") {
        let tag_start = rest[..at].rfind('<').unwrap_or(0);
        let name = &rest[tag_start + 1..at + 5];
        let value_at = at + "style val=\"".len();
        let Some(end) = rest[value_at..].find('"') else {
            break;
        };
        out.push_str(&rest[..value_at]);
        if name == "style" || name.ends_with(":style") {
            let v = if name.starts_with("c14:") {
                legacy + 100
            } else {
                legacy
            };
            out.push_str(&v.to_string());
        } else {
            out.push_str(&rest[value_at..value_at + end]);
        }
        rest = &rest[value_at + end..];
    }
    out.push_str(rest);
    out
}

/// Which of the plot area's axes are the primary category (or x) and
/// value axes, found as `charts::read` finds them.
pub(super) fn primary_axes(area: &[Child], scatter: bool) -> (Option<usize>, Option<usize>) {
    let ids = |xml: &str| super::axis_ids(&children(xml));
    let primary = area
        .iter()
        .filter(|c| local(&c.name).ends_with("Chart"))
        .map(|c| ids(&c.xml))
        .find(|ids| !ids.is_empty())
        .unwrap_or_default();
    let is_primary = |c: &Child| {
        primary.is_empty() || ids(&c.xml).first().is_some_and(|id| primary.contains(id))
    };
    let named = |names: &[&str]| -> Vec<usize> {
        area.iter()
            .enumerate()
            .filter(|(_, c)| names.contains(&local(&c.name)) && is_primary(c))
            .map(|(i, _)| i)
            .collect()
    };
    let values = named(&["valAx"]);
    if scatter {
        let bottom = |i: &usize| {
            let kids = children(&area[*i].xml);
            find(&kids, "axPos")
                .and_then(|p| super::val_of(&kids[p].xml))
                .is_some_and(|p| p == "b" || p == "t")
        };
        (
            values.iter().copied().find(bottom),
            values.iter().copied().find(|i| !bottom(i)),
        )
    } else {
        (
            named(&["catAx", "dateAx", "serAx"]).first().copied(),
            values.first().copied(),
        )
    }
}

/// `xml`, a chart part showing `was`, with the edits that keep its plots
/// made to show `chart`; `None` if there are none, or the plots differ
/// (a new kind), which a rewrite of the plot area handles.
pub(super) fn apply(
    xml: &str,
    was: &Chart,
    chart: &Chart,
    data: &Data<'_>,
    decls: &str,
) -> Option<String> {
    let depth = |c: &Chart| c.view.map(|v| v.in_depth);
    let same_shape = depth(was) == depth(chart)
        && was.plots.len() == chart.plots.len()
        && was
            .plots
            .iter()
            .zip(&chart.plots)
            .all(|(a, b)| same_kind(a, b));
    if !same_shape {
        return None;
    }
    let ctx = Ctx {
        accents: &chart.accents,
        decls,
        was,
        chart,
    };
    let mut doc = super::super::Doc::parse(xml)?;
    let at = find(&doc.children, "chart")?;
    let mut kids = children(&doc.children[at].xml);
    let area_at = find(&kids, "plotArea")?;
    let mut area = children(&kids[area_at].xml);
    let mut changed = false;

    let plot_at: Vec<usize> = area
        .iter()
        .enumerate()
        .filter(|(_, c)| local(&c.name).ends_with("Chart"))
        .map(|(i, _)| i)
        .collect();
    if plot_at.len() != chart.plots.len() {
        return None;
    }
    let mut moved = false;
    for ((&i, old), new) in plot_at.iter().zip(&was.plots).zip(&chart.plots) {
        if let Some((xml, m)) = patch_plot(&area[i].xml, old, new, data, &ctx) {
            area[i].xml = xml;
            moved |= m;
            changed = true;
        }
        if let Some(xml) = patch_lines(&area[i].xml, old, new, &ctx) {
            area[i].xml = xml;
            changed = true;
        }
    }
    if moved {
        let mut plots: Vec<Child> = plot_at.iter().map(|&i| area[i].clone()).collect();
        close_up_orders(&mut plots);
        for (&i, plot) in plot_at.iter().zip(plots) {
            area[i] = plot;
        }
    }

    if chart.has_axes() {
        let scatter = chart.plots.first().is_some_and(|p| p.kind.has_x_values());
        let (category, value) = primary_axes(&area, scatter);
        let (far, secondary) = if chart.has_secondary_axis() {
            secondary_axes(&area, scatter)
        } else {
            (None, None)
        };
        let places = [category, value, secondary, far];
        for (n, ((i, old), new)) in places
            .into_iter()
            .zip(was.axes())
            .zip(chart.axes())
            .enumerate()
        {
            if let Some(i) = i
                && let Some(xml) = patch_axis(&area[i].xml, old, new, n >= 2, data, &ctx)
            {
                area[i].xml = xml;
                changed = true;
            }
        }
    }

    // An axis turned about has the one that crosses it at its other side.
    if chart.has_axes() {
        let scatter = chart.plots.first().is_some_and(|p| p.kind.has_x_values());
        let (category, value) = primary_axes(&area, scatter);
        let turned = |n: usize| was.axes()[n].reversed != chart.axes()[n].reversed;
        for (n, of) in [(0, value), (1, category)] {
            let Some(i) = of.filter(|_| turned(n)) else {
                continue;
            };
            let mut parts = children(&area[i].xml);
            if let Some(at) = find(&parts, "axPos") {
                let side = match super::val_of(&parts[at].xml).as_deref() {
                    Some("l") => "r",
                    Some("r") => "l",
                    Some("b") => "t",
                    _ => "b",
                };
                parts[at].xml = with_val(&parts[at].xml, side);
                area[i].xml = rebuilt(&area[i].xml, &parts)?;
            }
        }
    }

    // How it is turned: before the plot area, whose place may move.
    let area_at = {
        changed |= super::views::patch(&mut kids, &mut area, &ctx)?;
        find(&kids, "plotArea")?
    };

    if was.data_table != chart.data_table {
        let at = find(&area, "dTable");
        match (chart.data_table, at) {
            (None, Some(i)) => {
                area.remove(i);
            }
            (Some(table), Some(i)) => {
                let mut parts = children(&area[i].xml);
                if let Some(k) = find(&parts, "showKeys") {
                    let keys = u8::from(table.keys).to_string();
                    parts[k].xml = with_val(&parts[k].xml, &keys);
                }
                area[i].xml = rebuilt(&area[i].xml, &parts)?;
            }
            (Some(table), None) => {
                let at = area
                    .iter()
                    .rposition(|k| local(&k.name).ends_with("Ax"))
                    .map_or(area.len(), |i| i + 1);
                area.insert(at, ctx.dressed("c:dTable", super::data_table(table)));
            }
            (None, None) => {}
        }
        changed = true;
    }

    // A new palette sets the chart's style beside it.
    if was.palette != chart.palette {
        let legacy = palette::legacy_style(chart.palette);
        for k in doc.children.iter_mut() {
            if matches!(local(&k.name), "style" | "AlternateContent") {
                let new = restyled(&k.xml, legacy);
                if new != k.xml {
                    k.xml = new;
                    changed = true;
                }
            }
        }
    }

    let blanks = was.blanks != chart.blanks;
    if !changed && !blanks {
        return None;
    }
    kids[area_at].xml = rebuilt(&kids[area_at].xml, &area)?;
    if blanks {
        let val = super::blanks(chart.blanks);
        match find(&kids, "dispBlanksAs") {
            Some(i) => kids[i].xml = with_val(&kids[i].xml, val),
            None => {
                let at = after(&kids, &["plotArea", "legend", "plotVisOnly"], area_at + 1);
                let xml = format!(r#"<c:dispBlanksAs val="{val}"/>"#);
                kids.insert(at, ctx.el("c:dispBlanksAs", xml));
            }
        }
    }
    doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;
    Some(doc.to_xml())
}
