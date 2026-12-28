//! A series' data labels, error bars and trendlines written into its
//! `ser` where they differ from what the file has, as Excel writes those
//! its Add Chart Element menu and Quick Layout add. What the file has of
//! them and the chart keeps stays as the file wrote it.

use std::collections::HashSet;
use std::fmt::Write;

use zcel_core::chart::{
    Chart, DataLabels, Datum, ErrorAmount, ErrorBars, LabelField, LabelPiece, LabelPos, Plot,
    PlotKind, Series, TrendKind, Trendline, of_point,
};

use super::super::{Child, children, local};
use super::edits::{Ctx, after, find, index_of};
use super::{esc, label_positions, looks, num, rebuilt, with_val};

/// The name of a label's place in the file (`ST_DLblPos`).
fn position_name(pos: LabelPos) -> &'static str {
    match pos {
        LabelPos::Center => "ctr",
        LabelPos::InsideEnd => "inEnd",
        LabelPos::InsideBase => "inBase",
        LabelPos::OutsideEnd => "outEnd",
        LabelPos::BestFit => "bestFit",
        LabelPos::Left => "l",
        LabelPos::Right => "r",
        LabelPos::Above => "t",
        LabelPos::Below => "b",
    }
}

/// The labels a series of `kind` shows, a place the kind has none of
/// left to the kind.
fn labels(chart: &Chart, kind: &PlotKind, s: &Series) -> Option<DataLabels> {
    if matches!(
        kind,
        PlotKind::Surface { .. } | PlotKind::Extended(_) | PlotKind::Other(_)
    ) {
        return None;
    }
    let mut labels = s.labels()?.clone();
    labels.position = labels
        .position
        .filter(|p| label_positions(kind, chart.view.is_some()).contains(&position_name(*p)));
    // Where in the file its cells are named says nothing of them.
    if let Some(cells) = &mut labels.cells {
        cells.slot = None;
    }
    Some(labels)
}

/// The colour a series is drawn in.
fn drawn(chart: &Chart, plot: &Plot, s: &Series) -> u32 {
    let own = if chart.is_lined(plot) && !s.no_line {
        s.line.or(s.fill)
    } else {
        s.fill.or(s.line)
    };
    own.unwrap_or_else(|| chart.automatic_color(s.index))
}

/// The trendlines of a series, one of no colour of its own in the
/// series'.
fn trendlines(chart: &Chart, plot: &Plot, s: &Series) -> Vec<Trendline> {
    let color = drawn(chart, plot, s);
    let colored = |t: &Trendline| Trendline {
        color: t.color.or(Some(color)),
        ..t.clone()
    };
    s.trendlines().iter().map(colored).collect()
}

/// Whether two error bars say the same; the cells custom amounts are read
/// from are patched with the other formulas.
fn same_bars(a: &ErrorBars, b: &ErrorBars) -> bool {
    let custom = |e: &ErrorBars| matches!(e.amount, ErrorAmount::Custom { .. });
    let rest = |e: &ErrorBars| ErrorBars {
        amount: ErrorAmount::StdErr,
        ..e.clone()
    };
    a == b || (custom(a) && custom(b) && rest(a) == rest(b))
}

/// Whether `new` has the labels, trendlines and error bars of `old`, each
/// a series with its plot and chart.
fn same_series(old: (&Chart, &Plot, &Series), new: (&Chart, &Plot, &Series)) -> bool {
    let bars = |s: &Series| s.error_bars().cloned().collect::<Vec<_>>();
    let (was, now) = (bars(old.2), bars(new.2));
    labels(old.0, &old.1.kind, old.2) == labels(new.0, &new.1.kind, new.2)
        && trendlines(old.0, old.1, old.2) == trendlines(new.0, new.1, new.2)
        && was.len() == now.len()
        && was.iter().zip(&now).all(|(a, b)| same_bars(a, b))
}

/// Whether two charts of the same plots have the same details.
pub(super) fn same(old: &Chart, new: &Chart) -> bool {
    old.plots.iter().zip(&new.plots).all(|(a, b)| {
        let mut pairs = a.series.iter().zip(&b.series);
        pairs.all(|(s, t)| same_series((old, a, s), (new, b, t)))
    })
}

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

/// What labels show, as the file's names for it.
fn shown(labels: &DataLabels) -> [(&'static str, bool); 4] {
    [
        ("showVal", labels.value),
        ("showCatName", labels.category),
        ("showSerName", labels.series),
        ("showPercent", labels.percent),
    ]
}

/// Data labels (`dLbls`) as Excel adds them to a series.
fn new_labels(labels: &DataLabels, pie: bool) -> String {
    let format = labels
        .format
        .as_ref()
        .map(|f| format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(f)))
        .unwrap_or_default();
    let position = labels
        .position
        .map(|p| format!(r#"<c:dLblPos val="{}"/>"#, position_name(p)))
        .unwrap_or_default();
    let shows: String = shown(labels)
        .iter()
        .map(|(name, on)| format!(r#"<c:{name} val="{}"/>"#, flag(*on)))
        .collect();
    let separator = labels
        .separator
        .as_ref()
        .map(|s| format!("<c:separator>{}</c:separator>", esc(s)))
        .unwrap_or_default();
    let hidden: String = labels
        .hidden
        .iter()
        .map(|i| format!(r#"<c:dLbl><c:idx val="{i}"/><c:delete val="1"/></c:dLbl>"#))
        .collect();
    let lines = looks::LEADER_LINES;
    // Only a pie's leader lines are in the format's first edition.
    let (leader, ext) = if labels.callout {
        let more = match pie {
            true => "",
            false => r#"<c15:showLeaderLines val="0"/>"#,
        };
        (
            r#"<c:showLeaderLines val="0"/>"#.to_owned(),
            looks::CALLOUT_SHAPE.to_owned() + more,
        )
    } else if pie {
        (
            format!(r#"<c:showLeaderLines val="1"/><c:leaderLines>{lines}</c:leaderLines>"#),
            String::new(),
        )
    } else {
        (
            r#"<c:showLeaderLines val="0"/>"#.to_owned(),
            format!(r#"<c15:showLeaderLines val="1"/><c15:leaderLines>{lines}</c15:leaderLines>"#),
        )
    };
    format!(
        concat!(
            r#"<c:dLbls>{hidden}{format}{look}{position}<c:showLegendKey val="0"/>{shows}"#,
            r#"<c:showBubbleSize val="0"/>{separator}{leader}<c:extLst>"#,
            r#"<c:ext uri="{{CE6537A1-D6FC-4f65-9D91-7224C49458BB}}" "#,
            r#"xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart">{ext}</c:ext>"#,
            r#"</c:extLst></c:dLbls>"#
        ),
        hidden = hidden,
        format = format,
        look = match labels.callout {
            true => looks::CALLOUTS,
            false => looks::DATA_LABELS,
        },
        position = position,
        shows = shows,
        separator = separator,
        leader = leader,
        ext = ext,
    )
}

/// A number format of the chart's own, or that of the cells, in `kids`,
/// those of labels or of one label, after the `before`.
fn set_format(kids: &mut Vec<Child>, format: Option<&str>, before: &[&str], ctx: &Ctx<'_>) {
    let was = find(kids, "numFmt");
    let code = match format {
        Some(code) => format!(r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#, esc(code)),
        // One the file has is linked again; none is that of the cells.
        None if was.is_some() => r#"<c:numFmt formatCode="General" sourceLinked="1"/>"#.to_owned(),
        None => return,
    };
    let el = ctx.el("c:numFmt", code);
    match was {
        Some(i) => kids[i] = el,
        None => {
            let at = after(kids, before, 0);
            kids.insert(at, el);
        }
    }
}

/// The labels `xml` (a series' or a plot's `dLbls`) showing what `labels`
/// do where they do, in the look they have; `reformat` when their number
/// format is another too.
fn relabelled(
    xml: &str,
    labels: &DataLabels,
    reformat: bool,
    of: Option<&Labelled<'_>>,
    ctx: &Ctx<'_>,
) -> Option<String> {
    let mut kids = children(xml);
    kids.retain(|k| local(&k.name) != "delete");
    // The labels taken away on their own, and those that are back.
    let point = |k: &Child| index_of(&k.xml).filter(|_| local(&k.name) == "dLbl");
    let deleted = |k: &Child| find(&children(&k.xml), "delete").is_some();
    let hidden = |p: u32| labels.hidden.binary_search(&p).is_ok();
    let mut there = HashSet::new();
    kids.retain(|k| match point(k) {
        Some(p) if deleted(k) != hidden(p) => false,
        p => {
            there.extend(p);
            true
        }
    });
    let gone = labels.hidden.iter().filter(|p| !there.contains(p));
    let gone: Vec<(Option<u32>, Child)> = gone
        .map(|p| {
            let xml = format!(r#"<c:dLbl><c:idx val="{p}"/><c:delete val="1"/></c:dLbl>"#);
            (Some(*p), ctx.el("c:dLbl", xml))
        })
        .collect();
    if !gone.is_empty() {
        let numbered = kids.into_iter().map(|k| (point(&k), k));
        let (mut single, rest): (Vec<_>, Vec<_>) = numbered.partition(|k| k.0.is_some());
        single.extend(gone);
        single.sort_by_key(|k| k.0);
        kids = single.into_iter().chain(rest).map(|k| k.1).collect();
    }
    // One with a look or a place of its own says what the others do, as
    // in Excel, which sets it on each.
    for k in kids.iter_mut().filter(|k| local(&k.name) == "dLbl") {
        let mut own = children(&k.xml);
        if find(&own, "delete").is_some() {
            continue;
        }
        say(&mut own, labels, reformat, ctx);
        if let Some(xml) = rebuilt(&k.xml, &own) {
            k.xml = xml;
        }
    }
    say(&mut kids, labels, reformat, ctx);
    if let Some(of) = of {
        if labels.callout && !of.was.is_some_and(|w| w.callout) {
            kids.retain(|k| !matches!(local(&k.name), "spPr" | "txPr"));
            let at = after(&kids, &["dLbl", "numFmt"], 0);
            let look = children(&format!("<c:x>{}</c:x>", looks::CALLOUTS));
            let look = look.into_iter().map(|k| ctx.el(&k.name.clone(), k.xml));
            kids.splice(at..at, look);
            extend(&mut kids, LATER, ctx, &|inner| {
                inner.retain(|k| local(&k.name) != "spPr");
                let shape = looks::CALLOUT_SHAPE.to_owned();
                inner.insert(0, super::child("c15:spPr", shape));
            });
        }
        write_words(&mut kids, labels, of, ctx);
    }
    rebuilt(xml, &kids)
}

/// Whose labels are written: the series and how many points it has, what
/// its labels were and whether they are of slices or of x and y values.
struct Labelled<'a> {
    series: &'a Series,
    points: u32,
    was: Option<&'a DataLabels>,
    pie: bool,
    by_x: bool,
}

/// What Excel 2013 added to labels and its extension's namespace.
const LATER: &str = "{CE6537A1-D6FC-4f65-9D91-7224C49458BB}";
/// The cells of a series' labels.
const LABEL_CELLS: &str = "{02D57815-91ED-43cb-92C2-25804820EDAC}";
const C15: &str = r#"xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart""#;

/// Changes what the extension `uri` of an element with the children
/// `kids` holds, which goes when that is nothing.
fn extend(kids: &mut Vec<Child>, uri: &str, ctx: &Ctx<'_>, change: &dyn Fn(&mut Vec<Child>)) {
    let list = find(kids, "extLst");
    let mut exts = list.map(|i| children(&kids[i].xml)).unwrap_or_default();
    let at = exts.iter().position(|e| e.xml.contains(uri));
    let was = at.map(|i| exts[i].xml.clone());
    let xml = was.unwrap_or_else(|| {
        let ext = format!(r#"<c:ext uri="{uri}" {C15}></c:ext>"#);
        ctx.el("c:ext", ext).xml
    });
    let mut inner = children(&xml);
    change(&mut inner);
    match (at, rebuilt(&xml, &inner)) {
        (Some(i), _) if inner.is_empty() => _ = exts.remove(i),
        (None, _) if inner.is_empty() => return,
        (Some(i), Some(xml)) => exts[i].xml = xml,
        // Before what later editions than it added.
        (None, Some(xml)) => exts.insert(0, super::child("c:ext", xml)),
        (_, None) => return,
    }
    let all: String = exts.iter().map(|e| e.xml.as_str()).collect();
    match list {
        Some(i) if exts.is_empty() => _ = kids.remove(i),
        Some(i) => kids[i].xml = rebuilt(&kids[i].xml, &exts).unwrap_or_default(),
        None => kids.push(ctx.el("c:extLst", format!("<c:extLst>{all}</c:extLst>"))),
    }
}

/// Says in the extension of labels, or of one, whether they say what cells
/// do; `None` leaves that unsaid.
fn say_cells(kids: &mut Vec<Child>, on: Option<bool>, one: bool, ctx: &Ctx<'_>) {
    extend(kids, LATER, ctx, &|inner| {
        inner.retain(|k| {
            !matches!(
                local(&k.name),
                "dlblFieldTable" | "xForSave" | "showDataLabelsRange"
            )
        });
        let Some(on) = on else { return };
        let mut at = after(inner, &["spPr", "xForSave", "layout"], 0);
        let mut add = |name: &str, xml: String| {
            inner.insert(at, super::child(name, xml));
            at += 1;
        };
        if one && on {
            add("c15:dlblFieldTable", "<c15:dlblFieldTable/>".to_owned());
            add("c15:xForSave", r#"<c15:xForSave val="1"/>"#.to_owned());
        }
        let xml = format!(r#"<c15:showDataLabelsRange val="{}"/>"#, flag(on));
        add("c15:showDataLabelsRange", xml);
    });
}

/// The text of the label of `point`: `pieces`, in the look the first run
/// of `old`, what it said, has.
fn rich(pieces: &[LabelPiece], old: Option<&str>, of: &Labelled<'_>, point: u32) -> String {
    let old = old.map(children).unwrap_or_default();
    let old = find(&old, "rich").map(|i| children(&old[i].xml));
    let old = old.unwrap_or_default();
    let kept = |kids: &[Child], name: &str| find(kids, name).map(|i| kids[i].xml.clone());
    let body = kept(&old, "bodyPr").unwrap_or_else(|| "<a:bodyPr/>".to_owned());
    let list = kept(&old, "lstStyle").unwrap_or_else(|| "<a:lstStyle/>".to_owned());
    let line = kept(&old, "p").map(|p| children(&p)).unwrap_or_default();
    let look = kept(&line, "pPr").unwrap_or_default();
    let run = line.iter().find(|k| matches!(local(&k.name), "r" | "fld"));
    let run = run.and_then(|r| kept(&children(&r.xml), "rPr"));
    let run = run.unwrap_or_else(|| r#"<a:rPr lang="en-US"/>"#.to_owned());
    let mut lines = vec![String::new()];
    for (n, piece) in pieces.iter().enumerate() {
        let (kind, shown) = match piece {
            LabelPiece::Text(text) => {
                for (n, text) in text.split('\n').enumerate() {
                    if n > 0 {
                        lines.push(String::new());
                    }
                    if let (Some(line), false) = (lines.last_mut(), text.is_empty()) {
                        *line += &format!("<a:r>{run}<a:t>{}</a:t></a:r>", esc(text));
                    }
                }
                continue;
            }
            LabelPiece::Field(field) => match (field, of.by_x) {
                (LabelField::Cells, _) => ("CELLRANGE", "CELLRANGE"),
                (LabelField::Series, _) => ("SERIESNAME", "SERIES NAME"),
                (LabelField::Category, false) => ("CATEGORYNAME", "CATEGORY NAME"),
                (LabelField::Category, true) => ("XVALUE", "X VALUE"),
                (LabelField::Value, false) => ("VALUE", "VALUE"),
                (LabelField::Value, true) => ("YVALUE", "Y VALUE"),
                (LabelField::Percent, _) => ("PERCENTAGE", "PERCENTAGE"),
            },
        };
        // Any number does that no other field of the chart has.
        let id = format!(
            "{{{:08X}-{n:04X}-4000-8000-0000{point:08X}}}",
            of.series.index
        );
        if let Some(line) = lines.last_mut() {
            *line += &format!(
                r#"<a:fld id="{id}" type="{kind}">{run}<a:pPr/><a:t>[{shown}]</a:t></a:fld>"#
            );
        }
    }
    // As Excel ends a line that ends in a field.
    if let (Some(LabelPiece::Field(_)), Some(line)) = (pieces.last(), lines.last_mut()) {
        *line += &run.replace("a:rPr", "a:endParaRPr");
    }
    let lines: String = lines
        .iter()
        .map(|line| format!("<a:p>{look}{line}</a:p>"))
        .collect();
    format!("<c:tx><c:rich>{body}{list}{lines}</c:rich></c:tx>")
}

/// The labels `kids` of a series with what `labels` have single points
/// say, and each what cells do once they say that.
fn write_words(kids: &mut Vec<Child>, labels: &DataLabels, of: &Labelled<'_>, ctx: &Ctx<'_>) {
    let from_cells = labels.from_cells && labels.cells.is_some();
    let was = of.was;
    let was_cells = was.is_some_and(|w| w.from_cells);
    if from_cells || was_cells {
        say_cells(kids, from_cells.then_some(true), false, ctx);
    }
    // One field after another, as Excel has them for each point.
    let separator = labels.separator.clone();
    let separator = separator.unwrap_or_else(|| if of.pie { "\n" } else { ", " }.to_owned());
    let mut all = Vec::new();
    for field in labels.fields() {
        if !all.is_empty() {
            all.push(LabelPiece::Text(separator.clone()));
        }
        all.push(LabelPiece::Field(field));
    }
    let own_was = |p: u32| was.and_then(|w| of_point(&w.own, p));
    let mut points: Vec<u32> = labels.own.iter().map(|(p, _)| *p).collect();
    points.extend(was.into_iter().flat_map(|w| &w.own).map(|(p, _)| *p));
    if from_cells {
        points.extend(0..of.points);
    }
    // Those written out for the cells the labels no longer say.
    points.extend(
        kids.iter()
            .filter(|k| local(&k.name) == "dLbl")
            .filter_map(|k| index_of(&k.xml)),
    );
    points.sort_unstable();
    points.dedup();
    points.retain(|p| labels.hidden.binary_search(p).is_err());
    let mut all_kids = std::mem::take(kids);
    // Each with its point, which takes reading to know.
    let mut single: Vec<(Option<u32>, Child)> = Vec::new();
    all_kids.retain(|k| {
        let one = local(&k.name) == "dLbl";
        if one {
            single.push((index_of(&k.xml), k.clone()));
        }
        !one
    });
    single.sort_by_key(|k| k.0);
    let mut single = single.into_iter().peekable();
    // One that the file has nothing of and that says what cells do, which
    // is the same for each point but for its number.
    let mut plain: Option<Numbered> = None;
    for p in points {
        while let Some((_, before)) = single.next_if(|k| k.0 < Some(p)) {
            kids.push(before);
        }
        let own = of_point(&labels.own, p);
        let there = single.next_if(|k| k.0 == Some(p)).map(|k| k.1);
        let wanted = own.or(from_cells.then_some(&all));
        // What the file says stays as it is when it says that still.
        if own.is_some() && own == own_was(p) {
            kids.extend(there);
            continue;
        }
        if there.is_none() && wanted.is_none() {
            continue;
        }
        let made = |point: u32| {
            let label = super::formats::new_label(&all_kids, point);
            told(label, (wanted, own.is_none()), of, point, ctx)
        };
        kids.extend(match there {
            Some(label) => told(label, (wanted, own.is_none()), of, p, ctx),
            None if own.is_none() => {
                if plain.is_none() {
                    plain = made(Numbered::POINT).map(|label| Numbered::new(&label));
                }
                plain.as_ref().map(|label| label.of(p))
            }
            None => made(p),
        });
    }
    kids.extend(single.map(|k| k.1));
    kids.append(&mut all_kids);
}

/// A label that is written for one point after another.
struct Numbered {
    name: String,
    /// What stands before, between and after the point's number, and
    /// whether the number before the piece is part of an id.
    pieces: Vec<(bool, String)>,
}

impl Numbered {
    /// The point it is made for, whose number is looked for in it.
    const POINT: u32 = 0xFEED_BEEF;

    fn new(label: &Child) -> Self {
        // As it is written in `idx` and in the ids of `rich`.
        let index = format!(r#"val="{}""#, Self::POINT);
        let id = format!("-0000{:08X}}}", Self::POINT);
        let mut pieces = Vec::new();
        let mut rest = label.xml.as_str();
        let mut in_id = false;
        loop {
            let next = [(&index, false), (&id, true)]
                .into_iter()
                .filter_map(|(what, is_id)| Some((rest.find(what)?, what.len(), is_id)))
                .min();
            let Some((at, long, is_id)) = next else {
                pieces.push((in_id, rest.to_owned()));
                break;
            };
            pieces.push((in_id, rest[..at].to_owned()));
            in_id = is_id;
            rest = &rest[at + long..];
        }
        Self {
            name: label.name.clone(),
            pieces,
        }
    }

    fn of(&self, point: u32) -> Child {
        let mut xml = String::new();
        for (n, (in_id, piece)) in self.pieces.iter().enumerate() {
            let _ = match (n, in_id) {
                (0, _) => Ok(()),
                (_, true) => write!(xml, "-0000{point:08X}}}"),
                (_, false) => write!(xml, r#"val="{point}""#),
            };
            xml += piece;
        }
        super::child(&self.name, xml)
    }
}

/// `label`, that of `point`, saying the pieces `wanted`, or what the others
/// say, and whether that is what cells do; `None` for one that is then one
/// of the others.
fn told(
    mut label: Child,
    (wanted, by_cells): (Option<&Vec<LabelPiece>>, bool),
    of: &Labelled<'_>,
    point: u32,
    ctx: &Ctx<'_>,
) -> Option<Child> {
    let mut parts = children(&label.xml);
    let old = find(&parts, "tx").map(|i| parts.remove(i));
    if old.is_none() && wanted.is_none() {
        return Some(label);
    }
    if let Some(pieces) = wanted {
        let old = old.as_ref().map(|k| k.xml.as_str());
        let tx = ctx.el("c:tx", rich(pieces, old, of, point));
        let to = after(&parts, &["idx", "layout"], 1);
        parts.insert(to, tx);
    }
    say_cells(&mut parts, wanted.map(|_| by_cells), true, ctx);
    // One left with nothing but what the others say is one of them.
    let bare = wanted.is_none()
        && !["layout", "spPr", "txPr"]
            .iter()
            .any(|name| find(&parts, name).is_some());
    if bare {
        return None;
    }
    if let Some(xml) = rebuilt(&label.xml, &parts) {
        label.xml = xml;
    }
    Some(label)
}

/// The cells the labels of a series say, written among the `kids` of its
/// element, or taken out of them.
fn write_cells(kids: &mut Vec<Child>, labels: Option<&DataLabels>, ctx: &Ctx<'_>) {
    let cells = labels.and_then(|l| l.cells.as_ref());
    let formula = cells.and_then(|c| c.formula.as_deref());
    extend(kids, LABEL_CELLS, ctx, &|inner| {
        inner.clear();
        let (Some(formula), Some(cells)) = (formula, cells) else {
            return;
        };
        let points: String = cells
            .cached
            .iter()
            .enumerate()
            .filter_map(|(i, text)| {
                let text = match text.as_ref()? {
                    Datum::Text(text) => esc(text),
                    Datum::Number(n) => num(*n),
                };
                Some(format!(r#"<c:pt idx="{i}"><c:v>{text}</c:v></c:pt>"#))
            })
            .collect();
        // Excel does not open a workbook where it is of no cells.
        let cache = match cells.cached.len() {
            0 => String::new(),
            count => format!(
                r#"<c15:dlblRangeCache><c:ptCount val="{count}"/>{points}</c15:dlblRangeCache>"#
            ),
        };
        let xml = format!(
            "<c15:datalabelsRange><c15:f>{}</c15:f>{cache}</c15:datalabelsRange>",
            esc(formula)
        );
        inner.push(ctx.el("c15:datalabelsRange", xml));
    });
}

/// Makes `kids`, those of a series' labels or of one of them, say what
/// `labels` do.
fn say(kids: &mut Vec<Child>, labels: &DataLabels, reformat: bool, ctx: &Ctx<'_>) {
    kids.retain(|k| local(&k.name) != "dLblPos");
    if reformat {
        let before = ["idx", "layout", "tx", "dLbl"];
        set_format(kids, labels.format.as_deref(), &before, ctx);
    }
    let before = ["idx", "layout", "tx", "dLbl", "numFmt", "spPr", "txPr"];
    let at = after(kids, &before, 0);
    if let Some(pos) = labels.position {
        let xml = format!(r#"<c:dLblPos val="{}"/>"#, position_name(pos));
        kids.insert(at, ctx.el("c:dLblPos", xml));
    }
    for (name, on) in shown(labels) {
        match find(kids, name) {
            Some(i) => kids[i].xml = with_val(&kids[i].xml, flag(on)),
            None => {
                let order = [
                    "idx",
                    "layout",
                    "tx",
                    "dLbl",
                    "numFmt",
                    "spPr",
                    "txPr",
                    "dLblPos",
                    "showLegendKey",
                    "showVal",
                    "showCatName",
                    "showSerName",
                ];
                let end = order.iter().position(|o| *o == name).unwrap_or(order.len());
                let at = after(kids, &order[..end], 0);
                let xml = format!(r#"<c:{name} val="{}"/>"#, flag(on));
                kids.insert(at, ctx.el(&format!("c:{name}"), xml));
            }
        }
    }
    kids.retain(|k| local(&k.name) != "separator");
    if let Some(text) = &labels.separator {
        let before = |k: &Child| {
            let name = local(&k.name);
            matches!(
                name,
                "idx" | "layout" | "tx" | "dLbl" | "numFmt" | "spPr" | "txPr" | "dLblPos"
            ) || (name.starts_with("show") && name != "showLeaderLines")
        };
        let at = kids.iter().rposition(before).map_or(0, |i| i + 1);
        let xml = format!("<c:separator>{}</c:separator>", esc(text));
        kids.insert(at, ctx.el("c:separator", xml));
    }
}

/// A plot's own `dLbls` with nothing shown.
fn cleared(xml: &str, ctx: &Ctx<'_>) -> Option<String> {
    relabelled(xml, &DataLabels::default(), false, None, ctx)
}

fn new_trendline(t: &Trendline, chart: &Chart, plot: &Plot, s: &Series, ctx: &Ctx<'_>) -> String {
    let mut out = "<c:trendline>".to_owned();
    if let Some(name) = &t.name {
        out += &format!("<c:name>{}</c:name>", esc(name));
    }
    let color = t.color.unwrap_or_else(|| drawn(chart, plot, s));
    let fill = if color == chart.automatic_color(s.index) {
        super::edits::toned(chart.automatic_tone(s.index))
    } else {
        super::edits::solid(color, ctx.accents)
    };
    out += &format!(
        r#"<c:spPr><a:ln w="{}" cap="rnd">{fill}{}</a:ln><a:effectLst/></c:spPr>"#,
        (t.width.unwrap_or(1.5) * 12_700.).round() as i64,
        if t.dashed {
            r#"<a:prstDash val="sysDot"/>"#
        } else {
            ""
        },
    );
    let (kind, extra) = match t.kind {
        TrendKind::Linear => ("linear", String::new()),
        TrendKind::Exponential => ("exp", String::new()),
        TrendKind::Logarithmic => ("log", String::new()),
        TrendKind::Power => ("power", String::new()),
        TrendKind::Polynomial(n) => ("poly", format!(r#"<c:order val="{n}"/>"#)),
        TrendKind::MovingAverage(n) => ("movingAvg", format!(r#"<c:period val="{n}"/>"#)),
    };
    out += &format!(r#"<c:trendlineType val="{kind}"/>{extra}"#);
    for (name, value) in [
        ("forward", Some(t.forward).filter(|v| *v != 0.)),
        ("backward", Some(t.backward).filter(|v| *v != 0.)),
        ("intercept", t.intercept),
    ] {
        if let Some(v) = value {
            out += &format!(r#"<c:{name} val="{}"/>"#, num(v));
        }
    }
    out += &format!(
        r#"<c:dispRSqr val="{}"/><c:dispEq val="{}"/>"#,
        flag(t.r_squared),
        flag(t.equation)
    );
    if t.equation || t.r_squared {
        let (code, linked) = match &t.format {
            Some(f) => (esc(f), "0"),
            None => ("General".to_owned(), "0"),
        };
        out += &format!(
            r#"<c:trendlineLbl><c:numFmt formatCode="{code}" sourceLinked="{linked}"/>{}</c:trendlineLbl>"#,
            looks::TRENDLINE_LABEL
        );
    }
    out + "</c:trendline>"
}

/// Error bars as Excel adds them; those with custom amounts are only ever
/// the file's.
fn new_bars(e: &ErrorBars, kind: &PlotKind, ctx: &Ctx<'_>) -> String {
    let direction = match kind {
        PlotKind::Bar { .. } => "",
        _ if e.along_x => r#"<c:errDir val="x"/>"#,
        _ => r#"<c:errDir val="y"/>"#,
    };
    let sides = match (e.plus, e.minus) {
        (true, false) => "plus",
        (false, true) => "minus",
        _ => "both",
    };
    let (amount, value) = match &e.amount {
        ErrorAmount::Percent(v) => ("percentage", Some(*v)),
        ErrorAmount::StdDev(v) => ("stdDev", Some(*v)),
        ErrorAmount::Fixed(v) => ("fixedVal", Some(*v)),
        ErrorAmount::StdErr | ErrorAmount::Custom { .. } => ("stdErr", None),
    };
    let value = value
        .map(|v| format!(r#"<c:val val="{}"/>"#, num(v)))
        .unwrap_or_default();
    let look = match e.color {
        None | Some(ErrorBars::COLOR) => looks::ERROR_BARS.to_owned(),
        Some(c) => format!(
            r#"<c:spPr><a:noFill/><a:ln w="{}">{}</a:ln></c:spPr>"#,
            (e.width.unwrap_or(0.75) * 12_700.).round() as i64,
            super::edits::solid(c, ctx.accents)
        ),
    };
    format!(
        r#"<c:errBars>{direction}<c:errBarType val="{sides}"/><c:errValType val="{amount}"/><c:noEndCap val="{}"/>{value}{look}</c:errBars>"#,
        flag(e.no_end_cap)
    )
}

/// `new`, a trendline or error bars written afresh, with the children
/// `names` of `old`, the one in the file whose place it takes.
fn keeping(old: Option<&Child>, new: String, names: &[&str]) -> String {
    let Some(old) = old else {
        return new;
    };
    let mut kids = children(&new);
    for kept in children(&old.xml) {
        let name = local(&kept.name);
        match find(&kids, name) {
            _ if !names.contains(&name) => {}
            Some(at) => kids[at] = kept,
            // The cells of custom error bars, which are written nowhere
            // else, before their look.
            None => {
                let at = find(&kids, "spPr").unwrap_or(kids.len());
                kids.insert(at, kept);
            }
        }
    }
    rebuilt(&new, &kids).unwrap_or(new)
}

/// A trendline with the number format `format` in its label.
fn reformatted(trendline: &str, format: Option<&str>, ctx: &Ctx<'_>) -> Option<String> {
    let mut kids = children(trendline);
    let label = find(&kids, "trendlineLbl")?;
    let mut parts = children(&kids[label].xml);
    let format = format.unwrap_or("General");
    set_format(&mut parts, Some(format), &["layout", "tx"], ctx);
    kids[label].xml = rebuilt(&kids[label].xml, &parts)?;
    rebuilt(trendline, &kids)
}

/// What a series starts with, before each of its details.
const BEFORE: [&str; 11] = [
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
];

/// The elements `name` of `kids`.
fn named(kids: &[Child], name: &str) -> Vec<Child> {
    let of = |k: &&Child| local(&k.name) == name;
    kids.iter().filter(of).cloned().collect()
}

/// Makes the elements `name` of `kids` the `wanted` ones: each given as
/// the place of the one it is among those there are, or written.
fn put(
    kids: &mut Vec<Child>,
    name: &str,
    wanted: impl Iterator<Item = Result<usize, String>>,
    ctx: &Ctx<'_>,
) {
    let there: Vec<Child> = kids
        .iter()
        .filter(|k| local(&k.name) == name)
        .cloned()
        .collect();
    kids.retain(|k| local(&k.name) != name);
    let end = BEFORE
        .iter()
        .position(|b| *b == name)
        .unwrap_or(BEFORE.len());
    let mut at = after(kids, &BEFORE[..end], 0);
    for one in wanted {
        let el = match one {
            Ok(i) => there.get(i).cloned(),
            Err(xml) => Some(ctx.el(&format!("c:{name}"), xml)),
        };
        if let Some(el) = el {
            kids.insert(at, el);
            at += 1;
        }
    }
}

/// The `kids` of a series' `ser` given the trendlines and error bars of
/// `new`; `true` if any changed.
pub(super) fn patch_series(
    kids: &mut Vec<Child>,
    (was, old): (&Plot, &Series),
    (plot, new): (&Plot, &Series),
    ctx: &Ctx<'_>,
) -> bool {
    let mut changed = false;
    let there = trendlines(ctx.was, was, old);
    let wanted = trendlines(ctx.chart, plot, new);
    if there != wanted {
        let file = named(kids, "trendline");
        let each = wanted.iter().enumerate().map(|(i, t)| {
            if there.get(i) == Some(t) {
                return Ok(i);
            }
            let xml = new_trendline(t, ctx.chart, plot, new, ctx);
            // One changed in what it is, and no other taken away, keeps
            // its look and its label's.
            let was = there.get(i).filter(|_| there.len() == wanted.len());
            let Some(was) = was else {
                return Err(xml);
            };
            let mut kept = Vec::new();
            if (was.color, was.width, was.dashed) == (t.color, t.width, t.dashed) {
                kept.push("spPr");
            }
            let says = t.equation || t.r_squared;
            if says {
                kept.push("trendlineLbl");
            }
            let xml = keeping(file.get(i), xml, &kept);
            if says && was.format != t.format {
                return Err(reformatted(&xml, t.format.as_deref(), ctx).unwrap_or(xml));
            }
            Err(xml)
        });
        put(kids, "trendline", each, ctx);
        changed = true;
    }
    let there: Vec<&ErrorBars> = old.error_bars().collect();
    let wanted: Vec<&ErrorBars> = new.error_bars().collect();
    let same = |i: usize| match (there.get(i), wanted.get(i)) {
        (Some(a), Some(b)) => same_bars(a, b),
        _ => false,
    };
    if there.len() != wanted.len() || !(0..wanted.len()).all(same) {
        let file = named(kids, "errBars");
        let each = wanted.iter().enumerate().map(|(i, e)| {
            if same(i) {
                return Ok(i);
            }
            let xml = new_bars(e, &plot.kind, ctx);
            let look = |e: &ErrorBars| (e.along_x, e.color, e.width);
            let was = there
                .get(i)
                .filter(|was| there.len() == wanted.len() && look(was) == look(e));
            Err(match was {
                Some(_) => {
                    let mut kept = vec!["spPr"];
                    if matches!(e.amount, ErrorAmount::Custom { .. }) {
                        kept.extend(["errValType", "plus", "minus"]);
                    }
                    keeping(file.get(i), xml, &kept)
                }
                None => xml,
            })
        });
        put(kids, "errBars", each, ctx);
        changed = true;
    }
    changed
}

/// Whether the series of `plot` have the labels they had, `matched` being
/// the place in `was` of each that was there.
pub(super) fn same_labels(
    was: &Plot,
    plot: &Plot,
    matched: &[Option<usize>],
    ctx: &Ctx<'_>,
) -> bool {
    plot.series.iter().zip(matched).all(|(s, j)| {
        let there = j.and_then(|j| labels(ctx.was, &was.kind, &was.series[j]));
        labels(ctx.chart, &plot.kind, s) == there
    })
}

/// The `kids` of a plot's element, whose series are those of `plot`, with
/// their data labels as `plot` has them; `matched` is as in
/// [`same_labels`], `points` is how many a series has in the cells now.
pub(super) fn patch_labels(
    kids: &mut [Child],
    was: &Plot,
    plot: &Plot,
    matched: &[Option<usize>],
    points: &dyn Fn(&Series) -> u32,
    ctx: &Ctx<'_>,
) {
    let of = |s: &Series| labels(ctx.chart, &plot.kind, s);
    let there = |k: usize| matched[k].and_then(|j| labels(ctx.was, &was.kind, &was.series[j]));
    let sers: Vec<usize> = (0..kids.len())
        .filter(|&i| local(&kids[i].name) == "ser")
        .collect();
    if sers.len() != plot.series.len() {
        return;
    }
    let pie = matches!(plot.kind, PlotKind::Pie { .. });
    for (k, s) in plot.series.iter().enumerate() {
        let ser = &mut kids[sers[k]];
        let mut parts = children(&ser.xml);
        let own = find(&parts, "dLbls");
        let was = there(k);
        let same = was == of(s);
        let labelled = Labelled {
            series: s,
            points: points(s),
            was: was.as_ref(),
            pie,
            by_x: plot.kind.has_x_values(),
        };
        match (of(s), own) {
            (None, None) => continue,
            (None, Some(i)) => {
                parts.remove(i);
            }
            (Some(_), Some(_)) if same => continue,
            // Labels deleted on their own have no look left to keep.
            (Some(labels), Some(i)) if there(k).is_some() => {
                let reformat = there(k).is_some_and(|was| was.format != labels.format);
                let xml = relabelled(&parts[i].xml, &labels, reformat, Some(&labelled), ctx);
                if let Some(xml) = xml {
                    parts[i].xml = xml;
                }
            }
            (Some(labels), _) => {
                let xml = new_labels(&labels, pie);
                // With what single ones say.
                let xml = match labels.own.is_empty() && !labels.from_cells {
                    true => xml,
                    false => {
                        let mut all = children(&ctx.el("c:dLbls", xml.clone()).xml);
                        write_words(&mut all, &labels, &labelled, ctx);
                        rebuilt(&xml, &all).unwrap_or(xml)
                    }
                };
                put(&mut parts, "dLbls", std::iter::once(Err(xml)), ctx);
            }
        }
        write_cells(&mut parts, of(s).as_ref(), ctx);
        if let Some(xml) = rebuilt(&ser.xml, &parts) {
            ser.xml = xml;
        }
    }
    // The plot's own say what every series shows, or nothing.
    if let Some(i) = find(kids, "dLbls") {
        let first = plot.series.first().and_then(of);
        // Of callouts Excel leaves it to the series.
        if first.as_ref().is_some_and(|l| l.callout) {
            let mut all = children(&kids[i].xml);
            if let Some(at) = find(&all, "showLeaderLines") {
                all[at].xml = with_val(&all[at].xml, "0");
                if let Some(xml) = rebuilt(&kids[i].xml, &all) {
                    kids[i].xml = xml;
                }
            }
            return;
        }
        let all = plot.series.iter().all(|s| of(s) == first);
        let xml = match first.filter(|_| all) {
            // Each series says which of its own are gone.
            Some(labels) => {
                let hidden = Vec::new();
                relabelled(
                    &kids[i].xml,
                    &DataLabels { hidden, ..labels },
                    false,
                    None,
                    ctx,
                )
            }
            None => cleared(&kids[i].xml, ctx),
        };
        if let Some(xml) = xml {
            kids[i].xml = xml;
        }
    }
}
