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
//! - an axis' bounds are `max` and `min` in its `scaling`, its unit
//!   `majorUnit`, its format a `numFmt` not linked to the source.

use zcel_core::chart::{AxisOptions, Chart, Plot, PlotKind, Series, automatic_color};

use super::super::{Child, Tag, children, local};
use super::{Data, child, declared, esc, num, rebuilt, series_xml, with_val};

/// The fill elements a shape or a line has one of.
const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];

fn find(kids: &[Child], name: &str) -> Option<usize> {
    kids.iter().position(|k| local(&k.name) == name)
}

/// Where to put an element that comes after any of `before`: after the
/// last of them there is, else at `default`.
fn after(kids: &[Child], before: &[&str], default: usize) -> usize {
    kids.iter()
        .rposition(|k| before.contains(&local(&k.name)))
        .map_or(default, |i| i + 1)
}

/// A solid fill of `rgb`: one of the theme's accents by name, as Excel
/// writes a colour picked from them, so it follows the theme.
fn solid(rgb: u32, accents: &[u32; 6]) -> String {
    match accents.iter().position(|a| *a == rgb) {
        Some(i) => format!(
            r#"<a:solidFill><a:schemeClr val="accent{}"/></a:solidFill>"#,
            i + 1
        ),
        None => format!(r#"<a:solidFill><a:srgbClr val="{rgb:06X}"/></a:solidFill>"#),
    }
}

/// Whether a series has its automatic colours.
fn automatic(s: &Series, accents: &[u32; 6]) -> bool {
    own(s.fill, accents, s.index).is_none() && own(s.line, accents, s.index).is_none()
}

/// A colour of a series' own: one that is not its automatic one.
fn own(color: Option<u32>, accents: &[u32; 6], index: u32) -> Option<u32> {
    color.filter(|c| *c != automatic_color(accents, index))
}

struct Ctx<'a> {
    accents: &'a [u32; 6],
    decls: &'a str,
}

impl Ctx<'_> {
    fn el(&self, name: &str, xml: String) -> Child {
        child(name, declared(&xml, self.decls))
    }

    /// `kids` (a shape's or a line's) with their fill set to `rgb`, or
    /// taken away for the automatic one. `at` is where a fill goes.
    fn set_fill(&self, kids: &mut Vec<Child>, rgb: Option<u32>, at: usize) {
        let i = kids.iter().position(|k| FILLS.contains(&local(&k.name)));
        let at = i.unwrap_or(at);
        if let Some(i) = i {
            kids.remove(i);
        }
        if let Some(rgb) = rgb {
            kids.insert(at, self.el("a:solidFill", solid(rgb, self.accents)));
        }
    }

    /// A line's (`ln`) kids changed: its colour when `color` is given,
    /// its width when `width` is.
    fn set_line(
        &self,
        ln: Option<&str>,
        color: Option<Option<u32>>,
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
        fill: Option<Option<u32>>,
        line: Option<Option<u32>>,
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

/// The `ser` of `old` changed to show `new`'s colour, line width and
/// markers; `None` if nothing about them changed.
fn patch_series(
    xml: &str,
    old: &Series,
    new: &Series,
    lined: bool,
    ctx: &Ctx<'_>,
) -> Option<String> {
    let mine = |c| own(c, ctx.accents, new.index);
    let fill = (mine(old.fill) != mine(new.fill)).then_some(new.fill);
    let line = (mine(old.line) != mine(new.line)).then_some(new.line);
    let width = (lined && old.line_width != new.line_width).then_some(new.line_width);
    let markers = (lined && old.markers != new.markers).then_some(new.markers);
    if fill.is_none() && line.is_none() && width.is_none() && markers.is_none() {
        return None;
    }
    let mut kids = children(xml);
    if fill.is_some() || line.is_some() || width.is_some() {
        let i = find(&kids, "spPr");
        let sp = ctx.set_shape(i.map(|i| kids[i].xml.as_str()), fill, line, width);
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
    }
    if lined && (markers.is_some() || fill.is_some() || line.is_some()) {
        patch_marker(&mut kids, new, fill, line, markers, ctx);
    }
    rebuilt(xml, &kids)
}

/// A line or scatter series' marker: shown or not, and its colours
/// following the series' (the fill for points with no line, the outline
/// for a line's).
fn patch_marker(
    kids: &mut Vec<Child>,
    new: &Series,
    fill: Option<Option<u32>>,
    line: Option<Option<u32>>,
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
            if shown && find(&parts, "size").is_none() {
                let at = after(&parts, &["symbol"], 0);
                parts.insert(at, ctx.el("c:size", r#"<c:size val="5"/>"#.to_owned()));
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

/// Swaps the accent of the series of `from` for that of `to` in `xml`,
/// the look of one series made another's; `None` unless both are among
/// the first six, which take the accents plain.
fn reaccent(xml: &str, from: u32, to: u32) -> Option<String> {
    if from >= 6 || to >= 6 {
        return None;
    }
    let old = format!(r#"val="accent{}""#, from + 1);
    let new = format!(r#"val="accent{}""#, to + 1);
    Some(xml.replace(&old, &new))
}

/// A new series in `plot`, written from the book. It takes the shape
/// properties of the series before it (`sibling`, as the file has it) in
/// its own accent, as Excel's new series takes the look of the others,
/// when both have their automatic colours and the same line.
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
    if !automatic(was, ctx.accents)
        || !automatic(series, ctx.accents)
        || was.no_line != series.no_line
        || was.line_width != series.line_width
    {
        return xml;
    }
    let theirs = children(sibling_xml);
    let Some(look) = find(&theirs, "spPr").and_then(|i| {
        Some((
            theirs[i].name.clone(),
            reaccent(&theirs[i].xml, was.index, series.index)?,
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

/// The `ser` elements' `idx`.
fn index_of(xml: &str) -> Option<u32> {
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
    let lined = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Scatter { .. });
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
    let mut changed = false;
    let mut moved = false;
    let mut written = Vec::new();
    for (k, series) in plot.series.iter().enumerate() {
        match matched[k] {
            Some(j) => {
                let (i, _) = sers[j];
                match patch_series(&kids[i].xml, &was.series[j], series, lined, ctx) {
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
                    automatic(now, ctx.accents)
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
    if !changed {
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
    Some((rebuilt(xml, &out)?, moved))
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

/// A title's rich text with `text` in it, keeping the look of `old` (its
/// body, paragraph and first run's properties) when it had rich text.
fn retitled(old: Option<&str>, text: &str, turned: bool, decls: &str) -> String {
    let rich = old.and_then(|t| {
        let tx = children(t).into_iter().find(|k| local(&k.name) == "tx")?;
        children(&tx.xml)
            .into_iter()
            .find(|k| local(&k.name) == "rich")
    });
    let Some(rich) = rich else {
        return declared(&super::rich(text, turned), decls);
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
/// its title, bounds, unit, format and gridlines. `None` if nothing did.
fn patch_axis(xml: &str, old: &AxisOptions, new: &AxisOptions, ctx: &Ctx<'_>) -> Option<String> {
    let values = Tag::parse(xml).is_some_and(|t| local(&t.name) == "valAx");
    let mut kids = children(xml);
    let mut changed = false;
    let turned = find(&kids, "axPos")
        .and_then(|i| super::val_of(&kids[i].xml))
        .is_some_and(|p| p == "l" || p == "r");
    if values && (old.min != new.min || old.max != new.max) {
        let i = find(&kids, "scaling")?;
        let mut parts = children(&kids[i].xml);
        parts.retain(|p| !matches!(local(&p.name), "min" | "max"));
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
    if old.gridlines != new.gridlines {
        match find(&kids, "majorGridlines") {
            Some(i) if !new.gridlines => {
                kids.remove(i);
            }
            None if new.gridlines => {
                let at = after(&kids, &["axId", "scaling", "delete", "axPos"], 0);
                kids.insert(
                    at,
                    ctx.el("c:majorGridlines", "<c:majorGridlines/>".to_owned()),
                );
            }
            _ => {}
        }
        changed = true;
    }
    if old.title != new.title {
        let i = find(&kids, "title");
        match (&new.title, i) {
            (None, Some(i)) => {
                kids.remove(i);
            }
            (Some(text), Some(i)) => {
                let mut parts = children(&kids[i].xml);
                let rich = retitled(Some(&kids[i].xml), text, turned, ctx.decls);
                let tx = ctx.el("c:tx", format!("<c:tx>{rich}</c:tx>"));
                match find(&parts, "tx") {
                    Some(t) => parts[t] = tx,
                    None => parts.insert(0, tx),
                }
                kids[i].xml = rebuilt(&kids[i].xml, &parts)?;
            }
            (Some(text), None) => {
                let rich = retitled(None, text, turned, ctx.decls);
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
                        format!(r#"<c:title><c:tx>{rich}</c:tx><c:overlay val="0"/></c:title>"#),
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
    if values && old.major_unit != new.major_unit {
        let i = find(&kids, "majorUnit");
        match (new.major_unit, i) {
            (None, Some(i)) => {
                kids.remove(i);
            }
            (Some(u), i) => {
                let unit = ctx.el("c:majorUnit", format!(r#"<c:majorUnit val="{}"/>"#, num(u)));
                match i {
                    Some(i) => kids[i] = unit,
                    None => {
                        let at = after(&kids, &["crossBetween"], kids.len());
                        kids.insert(at, unit);
                    }
                }
            }
            (None, None) => {}
        }
        changed = true;
    }
    if !changed {
        return None;
    }
    rebuilt(xml, &kids)
}

/// An element rebuilt from `kids`, which may be none.
fn rebuilt_or_empty(xml: &str, kids: &[Child]) -> Option<String> {
    let (tag, _) = super::super::split_element(xml)?;
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    Some(tag.to_xml(&inner))
}

/// Which of the plot area's axes are the primary category (or x) and
/// value axes, found as `charts::read` finds them.
fn primary_axes(area: &[Child], scatter: bool) -> (Option<usize>, Option<usize>) {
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
    let same_shape = was.plots.len() == chart.plots.len()
        && was
            .plots
            .iter()
            .zip(&chart.plots)
            .all(|(a, b)| a.kind == b.kind && a.secondary == b.secondary);
    if !same_shape {
        return None;
    }
    let ctx = Ctx {
        accents: &chart.accents,
        decls,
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
    }
    if moved {
        let mut plots: Vec<Child> = plot_at.iter().map(|&i| area[i].clone()).collect();
        close_up_orders(&mut plots);
        for (&i, plot) in plot_at.iter().zip(plots) {
            area[i] = plot;
        }
    }

    if chart.has_axes() {
        let scatter = chart
            .plots
            .first()
            .is_some_and(|p| matches!(p.kind, PlotKind::Scatter { .. }));
        let (category, value) = primary_axes(&area, scatter);
        for (i, old, new) in [
            (category, &was.category_axis, &chart.category_axis),
            (value, &was.value_axis, &chart.value_axis),
        ] {
            if let Some(i) = i
                && let Some(xml) = patch_axis(&area[i].xml, old, new, &ctx)
            {
                area[i].xml = xml;
                changed = true;
            }
        }
    }

    if !changed {
        return None;
    }
    kids[area_at].xml = rebuilt(&kids[area_at].xml, &area)?;
    doc.children[at].xml = rebuilt(&doc.children[at].xml, &kids)?;
    Some(doc.to_xml())
}
