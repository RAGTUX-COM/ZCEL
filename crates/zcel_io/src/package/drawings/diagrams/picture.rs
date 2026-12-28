//! The drawing part of a diagram (`dsp:drawing`): the shapes a layout made,
//! in the colours and the style of the diagram, as Excel writes them.

use std::collections::{HashMap, HashSet};

use zcel_core::diagram::{Form, LaidParagraph, LaidShape, LaidText, Layout, Model};
use zcel_core::shape::geometry::Geometry;

use super::super::edits::{LINE, LOOK};
use super::super::tree::{Element, Item};
use super::super::{A_NS, Tag, escape, local};
use super::data::{self, Data};
use super::looks::Looks;
use crate::charts::Node;

const PROLOG: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const DGM_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const DSP_NS: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The most a drawing part may come to, in bytes. A look the file has once
/// is in every shape that has it.
const MOST_BYTES: usize = 64 << 20;
/// What a text body may hold besides how its text is fitted.
const BODY: &[&[&str]] = &[
    &["prstTxWarp"],
    &["noAutofit", "normAutofit", "spAutoFit"],
    &["scene3d"],
    &["sp3d", "flatTx"],
    &["extLst"],
];
/// What a paragraph may say of itself, as [`LOOK`] is for a shape.
const PARAGRAPH: &[&[&str]] = &[
    &["lnSpc"],
    &["spcBef"],
    &["spcAft"],
    &["buClrTx", "buClr"],
    &["buSzTx", "buSzPct", "buSzPts"],
    &["buFontTx", "buFont"],
    &["buNone", "buAutoNum", "buChar", "buBlip"],
    &["tabLst"],
    &["defRPr"],
    &["extLst"],
];
/// How far apart tabs are for text of a point, in EMU.
const TAB: f64 = 44_450.;

/// The places of the shapes of the drawing part `xml`.
pub(super) fn places(xml: &str) -> Option<Vec<[f64; 4]>> {
    let root = Node::parse(xml)?;
    let tree = root.at(&["drawing", "spTree"])?;
    let place = |sp: &Node| {
        let xfrm = sp.at(&["spPr", "xfrm"])?;
        let (off, ext) = (xfrm.child("off")?, xfrm.child("ext")?);
        let n = |e: &Node, key: &str| e.attr(key)?.parse::<f64>().ok();
        Some([n(off, "x")?, n(off, "y")?, n(ext, "cx")?, n(ext, "cy")?])
    };
    tree.all("sp").map(place).collect()
}

/// The points the shapes of the drawing part `xml` are, by their ids.
pub(super) fn points(xml: &str) -> Option<Vec<String>> {
    let root = Node::parse(xml)?;
    let shapes = root.at(&["drawing", "spTree"])?.all("sp");
    let id = |sp: &Node| sp.attr("modelId").unwrap_or_default().to_owned();
    Some(shapes.map(id).collect())
}

fn whole(value: f64) -> String {
    format!(
        "{:.0}",
        if value.is_finite() {
            value.round() + 0.
        } else {
            0.
        }
    )
}

fn angle(degrees: f64) -> String {
    whole(degrees.rem_euclid(360.) * 60_000.)
}

fn put_place(mut e: Element, [x, y, w, h]: [f64; 4], turn: f64) -> Element {
    if angle(turn) != "0" && angle(turn) != "21600000" {
        e = e.with("rot", angle(turn));
    }
    let off = Element::new("a:off")
        .with("x", whole(x))
        .with("y", whole(y));
    let ext = Element::new("a:ext")
        .with("cx", whole(w.max(0.)))
        .with("cy", whole(h.max(0.)));
    e.holding(off).holding(ext)
}

/// `e` of another part, with the names this one declares and without what
/// it does not.
fn ours(e: &Element) -> Element {
    let attrs = e.tag.attrs.iter().filter(|(k, _)| !k.starts_with("xmlns"));
    let attrs = attrs.map(|(k, v)| match k.split_once(':') {
        Some((_, name)) => (format!("r:{name}"), v.clone()),
        None => (k.clone(), v.clone()),
    });
    let items = e.items.iter().filter_map(|i| match i {
        Item::Element(e) if matches!(e.name(), "extLst" | "AlternateContent") => None,
        Item::Element(e) => Some(Item::Element(ours(e))),
        Item::Raw(raw) => Some(Item::Raw(raw.clone())),
    });
    Element {
        tag: Tag {
            name: format!("a:{}", e.name()),
            attrs: attrs.collect(),
        },
        items: items.collect(),
    }
}

/// The drawing part of `layout`, whose shapes are the points `ids` of
/// `data`, which `model` was read from; `None` for one too large to make.
///
/// What was done by hand to the look of a shape is said of the point it
/// shows, the first of several, and of the shape's own point only when it
/// shows none, as a picture's frame does. Excel writes no more than that.
pub(super) fn write(
    layout: &Layout,
    model: &Model,
    data: &Data,
    ids: &[String],
    looks: &Looks,
) -> Option<String> {
    let points = data.points();
    let mut out = String::new();
    let tree = Element::new("dsp:spTree")
        .holding(
            Element::new("dsp:nvGrpSpPr")
                .holding(Element::new("dsp:cNvPr").with("id", "0").with("name", ""))
                .holding(Element::new("dsp:cNvGrpSpPr")),
        )
        .holding(Element::new("dsp:grpSpPr"));
    for &n in &layout.drawn {
        let shape = &layout.shapes[n];
        let own = points.get(&ids[n]).copied();
        let shown = shape.shows.first();
        let shown = shown.and_then(|n| points.get(&model.points[*n].id).copied());
        let mut sp = Element::new("dsp:sp").with("modelId", escape(&ids[n]));
        sp = sp.holding(
            Element::new("dsp:nvSpPr")
                .holding(Element::new("dsp:cNvPr").with("id", "0").with("name", ""))
                .holding(Element::new("dsp:cNvSpPr")),
        );
        let look = shape.style.as_deref().unwrap_or("node1");
        let (style, adds) = looks.of(look, shape.index, shape.count);
        let mut sppr = Element::new("dsp:spPr");
        for item in adds.iter().map(ours) {
            sppr.put(item, LOOK);
        }
        form(&mut sppr, shape);
        let changes = [shown, own].into_iter().flatten();
        let changes = changes.filter_map(|p| p.child("spPr"));
        for e in changes.flat_map(|c| c.items.iter().filter_map(Item::element)) {
            let is_apt = match shape.form {
                Form::Shape(_) => !matches!(e.name(), "xfrm" | "extLst" | "AlternateContent"),
                // A line has no inside, and no form but its own.
                Form::Line { .. } => matches!(e.name(), "ln" | "effectLst" | "effectDag"),
                Form::None => false,
            };
            if is_apt {
                sppr.put(ours(e), LOOK);
            }
        }
        if let Form::Line { heads, .. } = shape.form {
            let ln = sppr.child_or("a:ln", LOOK);
            for (has, name) in [(heads.0, "a:headEnd"), (heads.1, "a:tailEnd")] {
                if has && ln.child(local(name)).is_none() {
                    ln.put(Element::new(name).with("type", "arrow"), LINE);
                }
            }
        }
        sp = sp.holding(sppr);
        let said = |p: Option<&Element>| p.and_then(|p| p.child("style").cloned());
        let style = match said(own).or_else(|| said(shown)).as_ref() {
            Some(own) => {
                let mut own = ours(own);
                own.tag.name = "dsp:style".to_owned();
                own
            }
            None => style,
        };
        sp = sp.holding(style);
        if let Some(text) = &shape.text {
            let changes = shown.and_then(|p| p.child("t")?.child("bodyPr"));
            sp = sp.holding(body(text, shape, model, &points, changes));
            let room = put_place(Element::new("dsp:txXfrm"), text.place, text.turn);
            sp = sp.holding(room);
        }
        out.push_str(&sp.to_xml());
        if out.len() > MOST_BYTES {
            return None;
        }
    }
    let tree = Element {
        items: tree.items.into_iter().chain([Item::Raw(out)]).collect(),
        ..tree
    };
    let root = Element::new("dsp:drawing")
        .with("xmlns:dgm", DGM_NS)
        .with("xmlns:dsp", DSP_NS)
        .with("xmlns:a", A_NS)
        .with("xmlns:r", R_NS)
        .holding(tree);
    Some(PROLOG.to_owned() + &root.to_xml())
}

/// Puts the place and the form of `shape` into its properties.
fn form(sppr: &mut Element, shape: &LaidShape) {
    let mut xfrm = Element::new("a:xfrm");
    for (flipped, key) in [(shape.flips.0, "flipH"), (shape.flips.1, "flipV")] {
        if flipped {
            xfrm = xfrm.with(key, "1");
        }
    }
    sppr.put(put_place(xfrm, shape.place, shape.turn), LOOK);
    let geometry = match &shape.form {
        Form::Shape(Geometry::Preset { name, adjusts }) => {
            let mut list = Element::new("a:avLst");
            for (name, value) in adjusts {
                let gd = Element::new("a:gd").with("name", escape(name));
                list = list.holding(gd.with("fmla", format!("val {}", whole(*value))));
            }
            Element::new("a:prstGeom")
                .with("prst", escape(name))
                .holding(list)
        }
        Form::Line { points, arc, .. } => path(points, arc.as_ref()),
        // It is there for its text.
        Form::None | Form::Shape(Geometry::Custom(_)) => {
            sppr.put(Element::new("a:noFill"), LOOK);
            let none = Element::new("a:ln").holding(Element::new("a:noFill"));
            sppr.put(none, LOOK);
            let rect = Element::new("a:prstGeom").with("prst", "rect");
            rect.holding(Element::new("a:avLst"))
        }
    };
    sppr.put(geometry, LOOK);
}

/// A line of its own through `points`, or along an arc.
fn path(points: &[(f64, f64)], arc: Option<&[f64; 5]>) -> Element {
    let point = |(x, y): (f64, f64)| Element::new("a:pt").with("x", whole(x)).with("y", whole(y));
    let mut path = Element::new("a:path");
    if let Some([x, y, r, first, through]) = arc {
        let (sin, cos) = first.to_radians().sin_cos();
        let start = point((x + r * cos, y + r * sin));
        let arc = Element::new("a:arcTo")
            .with("wR", whole(*r))
            .with("hR", whole(*r))
            .with("stAng", angle(*first))
            .with("swAng", whole(through * 60_000.));
        path = path
            .holding(Element::new("a:moveTo").holding(start))
            .holding(arc);
    } else {
        for (n, at) in points.iter().enumerate() {
            let step = if n == 0 { "a:moveTo" } else { "a:lnTo" };
            path = path.holding(Element::new(step).holding(point(*at)));
        }
    }
    let rect = ["l", "t", "r", "b"]
        .into_iter()
        .fold(Element::new("a:rect"), |e, key| e.with(key, "0"));
    Element::new("a:custGeom")
        .holding(Element::new("a:avLst"))
        .holding(Element::new("a:gdLst"))
        .holding(Element::new("a:ahLst"))
        .holding(Element::new("a:cxnLst"))
        .holding(rect)
        .holding(Element::new("a:pathLst").holding(path))
}

fn body(
    text: &LaidText,
    shape: &LaidShape,
    model: &Model,
    points: &std::collections::HashMap<String, &Element>,
    changes: Option<&Element>,
) -> Element {
    let mut set = Element::new("a:bodyPr")
        .with("spcFirstLastPara", "0")
        .with("vert", "horz")
        .with("wrap", "square");
    for (key, value) in ["lIns", "tIns", "rIns", "bIns"]
        .into_iter()
        .zip(text.margins)
    {
        set = set.with(key, whole(value * 12_700.));
    }
    let mut set = set
        .with("numCol", "1")
        .with("spcCol", "1270")
        .with("anchor", text.anchor)
        .with("anchorCtr", if text.centered { "1" } else { "0" })
        .holding(Element::new("a:noAutofit"));
    if let Some(own) = changes.map(ours) {
        for (key, value) in own.tag.attrs {
            set.tag.set(&key, value);
        }
        for e in own.items.iter().filter_map(Item::element) {
            if !matches!(e.name(), "noAutofit" | "normAutofit" | "spAutoFit") {
                set.put(e.clone(), BODY);
            }
        }
    }
    let mut out = Element::new("dsp:txBody")
        .holding(set)
        .holding(Element::new("a:lstStyle"));
    for line in &text.paragraphs {
        let own = points
            .get(&model.points[line.point].id)
            .and_then(|p| p.child("t"))
            .and_then(|t| {
                let all = t.items.iter().filter_map(Item::element);
                all.filter(|e| e.name() == "p").nth(line.paragraph)
            });
        out = out.holding(paragraph(line, own, shape.custom.own_sizes));
    }
    if text.paragraphs.is_empty() {
        out = out.holding(Element::new("a:p"));
    }
    out
}

fn paragraph(line: &LaidParagraph, own: Option<&Element>, own_sizes: bool) -> Element {
    let share = |name: &str, value: f64| {
        let share = Element::new("a:spcPct").with("val", whole(value * 100_000.));
        Element::new(name).holding(share)
    };
    let left = if line.bullet {
        line.indent * line.level.max(1) as i64
    } else {
        0
    };
    let first = if line.bullet { -line.indent } else { 0 };
    let mut set = Element::new("a:pPr")
        .with("marL", left.to_string())
        .with("lvl", line.level.min(8).to_string())
        .with("indent", first.to_string())
        .with("algn", line.align)
        .with("defTabSz", whole(line.size * TAB))
        .holding(share("a:lnSpc", line.line))
        .holding(share("a:spcBef", 0.))
        .holding(share("a:spcAft", line.after))
        .holding(match line.bullet {
            true => Element::new("a:buChar").with("char", "\u{2022}"),
            false => Element::new("a:buNone"),
        });
    // What the text itself says comes first.
    if let Some(said) = own.and_then(|p| p.child("pPr")).map(ours) {
        for (key, value) in said.tag.attrs {
            if key != "lvl" {
                set.tag.set(&key, value);
            }
        }
        for e in said.items.iter().filter_map(Item::element) {
            set.put(e.clone(), PARAGRAPH);
        }
    }
    let mut out = Element::new("a:p").holding(set);
    let size = whole(line.size * 100.);
    let sized = |look: &mut Element| {
        if !own_sizes || !look.tag.has("sz") {
            look.tag.set("sz", size.clone());
        }
        look.tag.set("kern", "1200");
    };
    let mut is_empty = true;
    for item in own
        .into_iter()
        .flat_map(|p| p.items.iter().filter_map(Item::element))
    {
        if !matches!(item.name(), "r" | "br" | "fld") {
            continue;
        }
        let mut item = ours(item);
        if item.child("rPr").is_none() {
            item.items.insert(0, Item::Element(Element::new("a:rPr")));
        }
        if let Some(look) = item.child_mut("rPr") {
            sized(look);
        }
        out = out.holding(item);
        is_empty = false;
    }
    if is_empty {
        let end = own.and_then(|p| p.child("endParaRPr")).map(ours);
        let mut end = end.unwrap_or_else(|| Element::new("a:endParaRPr").with("lang", "en-US"));
        sized(&mut end);
        out = out.holding(end);
    }
    out
}

/// The drawing part `xml` as Excel shows it. A layout can write the text of
/// a shape in another that is not seen, as a pyramid does. The drawing has
/// that text in the shape and names the letters of the shape for it; Excel
/// shows them in the colour the look of the other gives. `None` when no
/// text is written so.
pub(super) fn as_shown(xml: &str, data: &str, looks: impl FnOnce() -> Looks) -> Option<String> {
    let data = Node::parse(data)?;
    let mut parents: HashMap<&str, &str> = HashMap::new();
    let mut shows: HashMap<&str, Vec<&str>> = HashMap::new();
    for link in data.at(&["dataModel", "cxnLst"])?.all("cxn") {
        let (Some(from), Some(to)) = (link.attr("srcId"), link.attr("destId")) else {
            continue;
        };
        match link.attr("type") {
            Some("presParOf") => drop(parents.insert(to, from)),
            Some("presOf") => shows.entry(to).or_default().push(from),
            _ => {}
        }
    }
    shows.values_mut().for_each(|from| from.sort_unstable());
    let drawn: HashSet<String> = points(xml)?.into_iter().collect();
    // The looks of the texts not drawn, by the shape each may be in: the one
    // it is part of, or one beside it, that shows the same.
    let mut texts: HashMap<(&str, &[&str]), &str> = HashMap::new();
    for point in data.at(&["dataModel", "ptLst"])?.all("pt") {
        let id = point.attr("modelId").unwrap_or_default();
        let look = point.child("prSet").and_then(|p| p.attr("presStyleLbl"));
        if let (Some(look), Some(parent), Some(from)) = (look, parents.get(id), shows.get(id))
            && !drawn.contains(id)
        {
            texts.entry((parent, from)).or_insert(look);
        }
    }
    if texts.is_empty() {
        return None;
    }
    let mut root = Element::parse(xml)?;
    let mut read = None;
    let mut looks_of = Some(looks);
    let shapes = root.child_mut("spTree")?.items.iter_mut();
    for sp in shapes.filter_map(Item::element_mut) {
        let id = sp.tag.get("modelId").unwrap_or_default();
        let Some(from) = shows.get(&*id) else {
            continue;
        };
        let beside = parents.get(&*id).copied().into_iter().chain([&*id]);
        let look = beside
            .filter_map(|p| texts.get(&(p, from.as_slice())))
            .next();
        let Some(font) = look.and_then(|look| {
            let looks = read.get_or_insert_with(|| looks_of.take().map(|read| read()));
            let (style, _) = looks.as_ref()?.of(look, 0, 1);
            style.child("fontRef").cloned()
        }) else {
            continue;
        };
        if let Some(own) = sp.child_mut("style").and_then(|s| s.child_mut("fontRef")) {
            *own = font;
        }
    }
    read.map(|_| PROLOG.to_owned() + &root.to_xml())
}

/// The drawing part `xml` with the texts that `after` has other than
/// `before` in the place of those, all else as it was. `None` when a text
/// is not found in it.
pub(super) fn retyped(xml: &str, before: &Model, after: &Model) -> Option<String> {
    let mut root = Element::parse(xml)?;
    for (old, new) in before.points.iter().zip(&after.points) {
        if old.text == new.text {
            continue;
        }
        let was: Vec<String> = old.text.plain().split('\n').map(str::to_owned).collect();
        let shown: Vec<&str> = before
            .links
            .iter()
            .filter(|l| l.kind == zcel_core::diagram::LinkKind::PresOf && l.from == old.id)
            .map(|l| l.to.as_str())
            .collect();
        // The shape said to show it, or for one whose text is drawn in
        // another the one shape that says the same.
        let shapes = root.child_mut("spTree")?.items.iter_mut();
        let shapes = shapes.filter_map(Item::element_mut);
        let mut found: Vec<(bool, &mut Element, Vec<usize>)> = shapes
            .filter_map(|sp| {
                let is_said = sp
                    .tag
                    .get("modelId")
                    .is_some_and(|id| shown.contains(&&*id));
                let body = sp.child_mut("txBody")?;
                let at = lines_saying(body, &was)?;
                Some((is_said, body, at))
            })
            .collect();
        if found.iter().any(|f| f.0) {
            found.retain(|f| f.0);
        } else if found.len() != 1 {
            return None;
        }
        for (_, body, at) in found {
            let was: Vec<Element> = at
                .iter()
                .filter_map(|n| body.items[*n].element().cloned())
                .collect();
            let new = data::retyped(&was, &new.text.plain());
            for n in at.iter().rev() {
                body.items.remove(*n);
            }
            let new = new.into_iter().map(Item::Element);
            body.items.splice(at[0]..at[0], new);
        }
    }
    Some(PROLOG.to_owned() + &root.to_xml())
}

/// Where in a text body the paragraphs are that say `text`, when they are
/// there once.
fn lines_saying(body: &Element, text: &[String]) -> Option<Vec<usize>> {
    let lines: Vec<(usize, String)> = body
        .items
        .iter()
        .enumerate()
        .filter_map(|(n, i)| Some((n, i.element().filter(|e| e.name() == "p")?)))
        .map(|(n, p)| (n, plain(p)))
        .collect();
    let whole = text.join("\n");
    let mut found = (0..lines.len()).filter_map(|from| {
        // A break in a paragraph is a line of the text as well.
        let mut said = String::new();
        for to in from..lines.len() {
            if to > from {
                said.push('\n');
            }
            said.push_str(&lines[to].1);
            if said == whole {
                return Some(lines[from..=to].iter().map(|l| l.0).collect());
            }
            if said.len() > whole.len() {
                break;
            }
        }
        None
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn plain(p: &Element) -> String {
    let mut out = String::new();
    for e in p.items.iter().filter_map(Item::element) {
        match e.name() {
            "br" => out.push('\n'),
            "r" | "fld" => {
                for item in e.child("t").into_iter().flat_map(|t| &t.items) {
                    if let Item::Raw(raw) = item {
                        out.push_str(&super::super::super::unescape(raw));
                    }
                }
            }
            _ => {}
        }
    }
    out
}
