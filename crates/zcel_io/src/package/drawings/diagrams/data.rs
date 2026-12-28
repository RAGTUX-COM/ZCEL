//! The data part of a diagram (`dgm:dataModel`): its points and what ties
//! them, read and changed. A change is made to the elements it is about;
//! what zcel does not know of the others stays as the file has it.

use zcel_core::diagram::{Custom, Link, LinkKind, Model, Point, PointKind};
use zcel_core::shape::text::TextBody;

use std::collections::{HashMap, HashSet, VecDeque};

use zcel_core::diagram::definition::Definition;
use zcel_core::diagram::{Layout, Outline};

use super::super::super::{escape, shapes, unescape};
use super::super::tree::{Element, Item};
use super::definition::settings;
use crate::charts::Node;

/// The points and the connections `xml` has.
pub(super) fn read(xml: &str) -> Option<Model> {
    let root = Node::parse(xml)?;
    let root = root.child("dataModel")?;
    let mut model = Model::default();
    for pt in root.child("ptLst")?.all("pt") {
        let kind = PointKind::from_name(pt.attr("type"));
        let set = pt.child("prSet");
        if let Some(set) = set.filter(|_| kind == PointKind::Pres) {
            let said = |key: &str| set.attr(key).unwrap_or_default().to_owned();
            let key = (said("presName"), said("presAssocID"));
            let list = set.child("presLayoutVars").map(settings);
            if let Some(list) = list.filter(|l| !l.is_empty()) {
                model.settings.insert(key.clone(), list);
            }
            let custom = custom(set);
            if custom != Custom::default() {
                model.customs.insert(key, custom);
            }
        }
        model.points.push(Point {
            id: pt.attr("modelId")?.to_owned(),
            kind,
            text: match kind {
                PointKind::Pres => TextBody::default(),
                _ => pt.child("t").map(shapes::body).unwrap_or_default(),
            },
        });
    }
    for cxn in root.child("cxnLst").into_iter().flat_map(|l| l.all("cxn")) {
        let said = |key: &str| cxn.attr(key).map(str::to_owned);
        model.links.push(Link {
            kind: LinkKind::from_name(cxn.attr("type")),
            from: said("srcId").unwrap_or_default(),
            to: said("destId").unwrap_or_default(),
            order: cxn.attr("srcOrd").and_then(|v| v.parse().ok()).unwrap_or(0),
            dest_order: cxn
                .attr("destOrd")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            par: said("parTransId"),
            sib: said("sibTransId"),
        });
    }
    Some(model)
}

/// What was done by hand to a shape.
fn custom(set: &Node) -> Custom {
    let share = |key: &str| {
        let value = set.attr(key)?;
        let value = match value.strip_suffix('%') {
            Some(percent) => percent.parse::<f64>().ok()? / 100.,
            None => value.parse::<f64>().ok()? / 100_000.,
        };
        value.is_finite().then(|| value.clamp(-100., 100.))
    };
    let is_set = |key: &str| matches!(set.attr(key), Some("1" | "true" | "on"));
    let scale = |key: &str| share(key).filter(|v| *v > 0.).unwrap_or(1.);
    // It is said how far of the size the layout gave it.
    let moved = |far: &str, near: &str| share(far).unwrap_or(0.) + share(near).unwrap_or(0.);
    let turn = set.attr("custAng").and_then(|v| v.parse::<f64>().ok());
    Custom {
        scale: (scale("custScaleX"), scale("custScaleY")),
        moved: (
            moved("custLinFactX", "custLinFactNeighborX"),
            moved("custLinFactY", "custLinFactNeighborY"),
        ),
        turn: turn.map_or(0., |v| v / 60_000.),
        flips: (is_set("custFlipHor"), is_set("custFlipVert")),
        own_sizes: is_set("custT"),
    }
}

/// A data part to be changed.
pub(super) struct Data {
    root: Element,
    /// The prefix its elements have, with the colon.
    prefix: String,
}

/// Its type, its two ends: what a connection is, whatever its own id.
type Tie = (String, String, String);

fn said(e: &Element, key: &str) -> String {
    e.tag.get(key).unwrap_or_default()
}

fn tie(e: &Element) -> Tie {
    (said(e, "type"), said(e, "srcId"), said(e, "destId"))
}

/// Whether a connection is of one point under another.
fn is_par_of(e: &Element) -> bool {
    LinkKind::from_name(e.tag.get("type").as_deref()) == LinkKind::ParOf
}

fn kind_of(e: &Element) -> PointKind {
    PointKind::from_name(e.tag.get("type").as_deref())
}

impl Data {
    pub fn parse(xml: &str) -> Option<Self> {
        let root = Element::parse(xml)?;
        if root.name() != "dataModel" {
            return None;
        }
        let prefix = match root.tag.name.split_once(':') {
            Some((prefix, _)) => format!("{prefix}:"),
            None => String::new(),
        };
        let mut data = Self { root, prefix };
        if !data.root.tag.has("xmlns:a") {
            data.root.tag.set("xmlns:a", super::A_NS);
        }
        data.root.child("ptLst")?;
        if data.root.child("cxnLst").is_none() {
            let list = data.named("cxnLst");
            let after = |i: &Item| i.element().is_some_and(|e| e.name() == "ptLst");
            let at = data.root.items.iter().position(after)? + 1;
            data.root.items.insert(at, Item::Element(list));
        }
        Some(data)
    }

    pub fn to_xml(&self) -> String {
        const PROLOG: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
        PROLOG.to_owned() + &self.root.to_xml()
    }

    fn named(&self, name: &str) -> Element {
        Element::new(&format!("{}{name}", self.prefix))
    }

    fn list(&self, name: &str) -> impl Iterator<Item = &Element> {
        let list = self.root.child(name).into_iter();
        list.flat_map(|l| l.items.iter().filter_map(Item::element))
    }

    fn take(&mut self, name: &str) -> Vec<Element> {
        let list = self.root.child_mut(name);
        let items = list.map(|l| std::mem::take(&mut l.items));
        let items = items.into_iter().flatten();
        items
            .filter_map(|i| match i {
                Item::Element(e) => Some(e),
                Item::Raw(_) => None,
            })
            .collect()
    }

    fn give(&mut self, name: &str, elements: Vec<Element>) {
        if let Some(list) = self.root.child_mut(name) {
            list.items = elements.into_iter().map(Item::Element).collect();
        }
    }

    /// The points by their ids.
    pub fn points(&self) -> HashMap<String, &Element> {
        let mut out = HashMap::new();
        for e in self.list("ptLst") {
            out.entry(said(e, "modelId")).or_insert(e);
        }
        out
    }

    /// Makes the nodes those of `outline`, whose levels can be, and says
    /// whether they are the nodes there were, where they were. `None` for
    /// data with no point of its own.
    pub fn set_outline(&mut self, before: &Model, outline: &Outline) -> Option<bool> {
        let doc = before.points.iter().find(|p| p.kind == PointKind::Doc)?;
        let old = before.outline();
        let is_as_it_was = old.len() == outline.len()
            && old
                .iter()
                .zip(outline)
                .all(|(a, b)| (&a.id, a.level, a.assistant) == (&b.id, b.level, b.assistant));
        let mut texts: HashMap<&str, &str> = HashMap::new();
        for entry in &old {
            texts.insert(entry.id.as_deref()?, &entry.text);
        }

        // Every line has an id of its own: one said twice is new the second
        // time.
        let mut seen = HashSet::new();
        let ids: Vec<(String, bool)> = outline
            .iter()
            .map(|entry| match &entry.id {
                Some(id) if texts.contains_key(&**id) && seen.insert(id.clone()) => {
                    (id.clone(), false)
                }
                _ => (new_id(), true),
            })
            .collect();
        let mut points = self.take("ptLst");
        for ((id, _), entry) in ids.iter().zip(outline).filter(|((_, new), _)| *new) {
            points.push(self.point(id, None, None, &entry.text));
        }
        let mut places: HashMap<String, usize> = HashMap::new();
        for (n, p) in points.iter().enumerate() {
            places.entry(said(p, "modelId")).or_insert(n);
        }
        for ((id, is_new), entry) in ids.iter().zip(outline) {
            let point = &mut points[*places.get(id)?];
            if !is_new && texts.get(&**id) != Some(&&*entry.text) {
                set_text(point, &entry.text, &self.prefix);
            }
            if (kind_of(point) == PointKind::Assistant) != entry.assistant {
                match entry.assistant {
                    true => point.tag.set("type", "asst"),
                    false => point.tag.remove("type"),
                }
            }
        }
        if !is_as_it_was {
            self.tie_nodes(&mut points, &doc.id, outline, &ids);
        }
        self.give("ptLst", points);
        Some(is_as_it_was)
    }

    /// Puts the nodes `ids` under one another as `outline` has them, and
    /// takes out all others and what led to them.
    fn tie_nodes(
        &mut self,
        points: &mut Vec<Element>,
        doc: &str,
        outline: &Outline,
        ids: &[(String, bool)],
    ) {
        let (old, mut links): (Vec<_>, Vec<_>) =
            self.take("cxnLst").into_iter().partition(is_par_of);
        let mut ties: HashMap<String, Element> = HashMap::new();
        for e in old {
            ties.entry(said(&e, "destId")).or_insert(e);
        }
        // The line above at each level, and how many it has under it.
        let mut above: Vec<(&str, u32)> = vec![(doc, 0)];
        let mut ways = HashSet::new();
        for ((id, _), entry) in ids.iter().zip(outline) {
            above.truncate(entry.level + 1);
            let at = above.len() - 1;
            let (parent, order) = above[at];
            above[at].1 += 1;
            above.push((id, 0));
            let mut link = ties.remove(id).unwrap_or_else(|| {
                let link = self.named("cxn").with("modelId", new_id());
                link.with("srcId", "").with("destId", escape(id))
            });
            link.tag.set("srcId", escape(parent));
            link.tag.set("srcOrd", order.to_string());
            if !link.tag.has("destOrd") {
                link.tag.set("destOrd", "0");
            }
            for (key, kind) in [("parTransId", "parTrans"), ("sibTransId", "sibTrans")] {
                if !link.tag.has(key) {
                    let id = new_id();
                    let of = said(&link, "modelId");
                    points.push(self.point(&id, Some(kind), Some(&of), ""));
                    link.tag.set(key, id);
                }
                ways.insert(said(&link, key));
            }
            links.push(link);
        }
        let kept: HashSet<&str> = ids.iter().map(|(id, _)| id.as_str()).collect();
        points.retain(|p| match kind_of(p) {
            PointKind::Node | PointKind::Assistant => kept.contains(&*said(p, "modelId")),
            PointKind::ParTrans | PointKind::SibTrans => ways.contains(&said(p, "modelId")),
            PointKind::Doc | PointKind::Pres => true,
        });
        self.give("cxnLst", links);
    }

    /// A new point of a type, of the connection `of`.
    fn point(&self, id: &str, kind: Option<&str>, of: Option<&str>, text: &str) -> Element {
        let mut point = self.named("pt").with("modelId", id);
        if let Some(kind) = kind {
            point = point.with("type", kind);
        }
        if let Some(of) = of {
            point = point.with("cxnId", escape(of));
        }
        let mut point = point
            .holding(self.named("prSet"))
            .holding(self.named("spPr"));
        set_text(&mut point, text, &self.prefix);
        point
    }

    /// Says of the diagram itself which design it has: `keys` are the
    /// attributes for its id and its group.
    pub fn name_design(&mut self, keys: [&str; 2], values: [&str; 2]) -> Option<()> {
        let set = self.named("prSet");
        let points = &mut self.root.child_mut("ptLst")?.items;
        let doc = points.iter_mut().find_map(|i| match i {
            Item::Element(e) if kind_of(e) == PointKind::Doc => Some(e),
            _ => None,
        })?;
        if doc.child("prSet").is_none() {
            doc.items.insert(0, Item::Element(set));
        }
        let set = doc.child_mut("prSet")?;
        for (key, value) in keys.into_iter().zip(values) {
            set.tag.set(key, escape(value));
        }
        Some(())
    }

    /// What the diagram itself says of its design under `key`.
    pub fn design(&self, key: &str) -> Option<String> {
        let doc = self.list("ptLst").find(|e| kind_of(e) == PointKind::Doc)?;
        doc.child("prSet")?.tag.get(key).map(|v| unescape(&v))
    }

    /// Takes out the shapes of a layout, and with them all that was done to
    /// them by hand.
    pub fn forget_shapes(&mut self) {
        let mut points = self.take("ptLst");
        points.retain(|e| kind_of(e) != PointKind::Pres);
        self.give("ptLst", points);
        let mut links = self.take("cxnLst");
        links.retain(|e| {
            let kind = LinkKind::from_name(e.tag.get("type").as_deref());
            !matches!(kind, LinkKind::PresOf | LinkKind::PresParOf)
        });
        self.give("cxnLst", links);
    }

    /// Takes off what was done by hand to the shapes and the text, as Excel
    /// does: fills, lines, places, sizes and turns, and all looks of the
    /// letters but their language and where they lead. A picture stays in the
    /// shapes named in `places`, which are there for one, and goes from any
    /// other it was put in as a fill.
    pub fn reset(&mut self, places: &HashSet<String>) {
        let mut points = self.take("ptLst");
        for point in &mut points {
            if kind_of(point) == PointKind::Doc {
                continue;
            }
            point.remove(&["style"]);
            let is_place = kind_of(point) == PointKind::Pres
                && point
                    .child("prSet")
                    .is_some_and(|set| places.contains(&said(set, "presName")));
            if let Some(set) = point.child_mut("prSet") {
                set.tag.attrs.retain(|(key, _)| !key.starts_with("cust"));
                if let Some(dir) = set
                    .child_mut("presLayoutVars")
                    .and_then(|v| v.child_mut("dir"))
                {
                    dir.tag.set("val", "norm");
                }
            }
            if let Some(look) = point.child_mut("spPr") {
                look.tag.attrs.clear();
                look.items
                    .retain(|i| is_place && i.element().is_some_and(|e| e.name() == "blipFill"));
            }
            if let Some(t) = point.child_mut("t") {
                plain(t);
            }
        }
        self.give("ptLst", points);
    }

    /// Has the diagram go from right to left, or not: a setting of its
    /// outermost shape, beside the others `definition` gives that.
    pub fn set_way(&mut self, definition: &Definition, right_to_left: bool) -> Option<()> {
        use zcel_core::diagram::definition::Item as Part;
        let name = &definition.root.name;
        let usual = definition.root.items.iter().find_map(|i| match i {
            Part::Settings(list) => Some(list.as_slice()),
            _ => None,
        });
        let mut vars = self.named("presLayoutVars");
        for (key, value) in usual.unwrap_or_default() {
            vars = vars.holding(self.named(key).with("val", escape(value)));
        }
        let dir = self.named("dir");
        let points = &mut self.root.child_mut("ptLst")?.items;
        let doc = points.iter().filter_map(Item::element);
        let doc = doc.into_iter().find(|e| kind_of(e) == PointKind::Doc)?;
        let doc = said(doc, "modelId");
        let outer = points.iter_mut().find_map(|i| match i {
            Item::Element(e) if kind_of(e) == PointKind::Pres => {
                let set = e.child_mut("prSet")?;
                (said(set, "presName") == *name && said(set, "presAssocID") == doc).then_some(set)
            }
            _ => None,
        })?;
        if outer.child("presLayoutVars").is_none() {
            outer.items.insert(0, Item::Element(vars));
        }
        let vars = outer.child_mut("presLayoutVars")?;
        if vars.child("dir").is_none() {
            // The standard has it before these.
            let late = ["hierBranch", "animOne", "animLvl", "resizeHandles"];
            let at = vars.items.iter();
            let at = at
                .take_while(|i| i.element().is_none_or(|e| !late.contains(&e.name())))
                .count();
            vars.items.insert(at, Item::Element(dir));
        }
        let way = if right_to_left { "rev" } else { "norm" };
        vars.child_mut("dir")?.tag.set("val", way);
        Some(())
    }

    /// Makes the shapes those of `layout`, which `model`, the data as it is
    /// now, was laid out to by the definition called `definition`. Returns
    /// their ids. One that was there under the same name for the same point
    /// keeps all that was done to it.
    pub fn set_shapes(&mut self, layout: &Layout, model: &Model, definition: &str) -> Vec<String> {
        let (old, mut points): (Vec<_>, Vec<_>) = self
            .take("ptLst")
            .into_iter()
            .partition(|p| kind_of(p) == PointKind::Pres);
        let mut were: HashMap<(String, String), VecDeque<Element>> = HashMap::new();
        for e in old {
            let set = e.child("prSet");
            let of = |key: &str| set.map(|s| said(s, key)).unwrap_or_default();
            let key = (of("presName"), of("presAssocID"));
            were.entry(key).or_default().push_back(e);
        }
        let mut ids = Vec::with_capacity(layout.shapes.len());
        for shape in &layout.shapes {
            let point = shape.point.map(|n| model.points[n].id.clone());
            let key = (shape.name.clone(), point.unwrap_or_default());
            let was = were.get_mut(&key).and_then(VecDeque::pop_front);
            let mut e = was.unwrap_or_else(|| {
                let set = self
                    .named("prSet")
                    .with("presAssocID", escape(&key.1))
                    .with("presName", escape(&key.0));
                let e = self
                    .named("pt")
                    .with("modelId", new_id())
                    .with("type", "pres");
                e.holding(set).holding(self.named("spPr"))
            });
            if let Some(set) = e.child_mut("prSet") {
                match &shape.style {
                    Some(style) => {
                        set.tag.set("presStyleLbl", escape(style));
                        set.tag.set("presStyleIdx", shape.index.to_string());
                    }
                    None => {
                        set.tag.remove("presStyleLbl");
                        set.tag.remove("presStyleIdx");
                    }
                }
                set.tag.set("presStyleCnt", shape.count.to_string());
            }
            ids.push(said(&e, "modelId"));
            points.push(e);
        }
        self.give("ptLst", points);

        let (mut links, old): (Vec<_>, Vec<_>) = self.take("cxnLst").into_iter().partition(|e| {
            let kind = LinkKind::from_name(e.tag.get("type").as_deref());
            !matches!(kind, LinkKind::PresOf | LinkKind::PresParOf)
        });
        let mut were: HashMap<Tie, Element> = old.into_iter().map(|e| (tie(&e), e)).collect();
        let mut add = |kind: &str, from: &str, to: &str, orders: (usize, usize)| {
            let was = were.remove(&(kind.to_owned(), from.to_owned(), to.to_owned()));
            let mut e = was.unwrap_or_else(|| {
                let e = self
                    .named("cxn")
                    .with("modelId", new_id())
                    .with("type", kind);
                e.with("srcId", escape(from)).with("destId", escape(to))
            });
            e.tag.set("srcOrd", orders.0.to_string());
            e.tag.set("destOrd", orders.1.to_string());
            e.tag.set("presId", escape(definition));
            links.push(e);
        };
        let mut shown: HashMap<&str, usize> = HashMap::new();
        for (shape, id) in layout.shapes.iter().zip(&ids) {
            let mut shows: Vec<&str> = Vec::new();
            let mut seen = HashSet::new();
            for &n in &shape.shows {
                let point = model.points[n].id.as_str();
                if seen.insert(point) {
                    shows.push(point);
                }
            }
            // The outermost shape stands for the whole diagram.
            if let (None, true, Some(n)) = (shape.parent, shows.is_empty(), shape.point) {
                shows.push(&model.points[n].id);
            }
            for (at, point) in shows.into_iter().enumerate() {
                let times = shown.entry(point).or_insert(0);
                add("presOf", point, id, (*times, at));
                *times += 1;
            }
            if let Some(parent) = shape.parent {
                add("presParOf", &ids[parent], id, (shape.order, 0));
            }
        }
        self.give("cxnLst", links);
        ids
    }
}

/// Makes `text` what a point says, in the look its first letters had. A
/// new line in it is a break.
fn set_text(point: &mut Element, text: &str, prefix: &str) {
    if let Some(set) = point.child_mut("prSet") {
        // It says something of its own now.
        set.tag.remove("phldr");
    }
    if point.child("t").is_none() {
        let t = Element::new(&format!("{prefix}t"))
            .holding(Element::new("a:bodyPr"))
            .holding(Element::new("a:lstStyle"));
        let last = |i: &Item| i.element().is_some_and(|e| e.name() == "extLst");
        let at = point
            .items
            .iter()
            .position(last)
            .unwrap_or(point.items.len());
        point.items.insert(at, Item::Element(t));
    }
    let Some(t) = point.child_mut("t") else {
        return;
    };
    retype(t, text);
}

/// Makes `text` what a text body says.
fn retype(body: &mut Element, text: &str) {
    let items = body.items.iter().filter_map(Item::element);
    let was: Vec<Element> = items.filter(|e| e.name() == "p").cloned().collect();
    body.remove(&["p"]);
    let new = retyped(&was, text).into_iter().map(Item::Element);
    body.items.extend(new);
}

/// Takes the looks off a text body.
fn plain(body: &mut Element) {
    for part in body.items.iter_mut().filter_map(Item::element_mut) {
        match part.name() {
            "bodyPr" | "lstStyle" => {
                part.tag.attrs.clear();
                part.items.clear();
            }
            "p" => {
                part.remove(&["pPr"]);
                for piece in part.items.iter_mut().filter_map(Item::element_mut) {
                    let look = match piece.name() {
                        "endParaRPr" => Some(piece),
                        _ => piece.child_mut("rPr"),
                    };
                    let Some(look) = look else {
                        continue;
                    };
                    let kept = ["lang", "altLang", "dirty"];
                    look.tag.attrs.retain(|(key, _)| {
                        kept.contains(&key.as_str()) || key.starts_with("xmlns")
                    });
                    look.items
                        .retain(|i| i.element().is_some_and(|e| e.name().starts_with("hlink")));
                }
            }
            _ => {}
        }
    }
}

/// What the letters of a text are in: a run, a field or a break by its
/// place in `pieces`, or the end of a paragraph, which has none.
struct Letters<'a> {
    text: Vec<(char, Option<usize>)>,
    pieces: Vec<&'a Element>,
}

impl<'a> Letters<'a> {
    fn of(paragraphs: &'a [Element]) -> Self {
        let mut out = Self {
            text: Vec::new(),
            pieces: Vec::new(),
        };
        for (n, p) in paragraphs.iter().enumerate() {
            if n > 0 {
                out.text.push(('\n', None));
            }
            for e in p.items.iter().filter_map(Item::element) {
                let said = match e.name() {
                    "br" => "\n".to_owned(),
                    "r" | "fld" => {
                        let items = e.child("t").into_iter().flat_map(|t| &t.items);
                        let raw = items.filter_map(|i| match i {
                            Item::Raw(raw) => Some(unescape(raw)),
                            Item::Element(_) => None,
                        });
                        raw.collect()
                    }
                    _ => continue,
                };
                let at = out.pieces.len();
                out.pieces.push(e);
                out.text.extend(said.chars().map(|c| (c, Some(at))));
            }
        }
        out
    }
}

/// Paragraphs that say `text` in the place of `was`. The words at its start
/// and its end that are there already stay as they are, each in its look;
/// what is between has the look of what it is typed over, or after.
pub(super) fn retyped(was: &[Element], text: &str) -> Vec<Element> {
    let old = Letters::of(was);
    let new: Vec<char> = text.chars().collect();
    if new.is_empty() || old.text.is_empty() {
        return vec![paragraph(was.first(), text)];
    }
    let is_gap = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let most = old.text.len().min(new.len());
    let mut start = (0..most).take_while(|n| old.text[*n].0 == new[*n]).count();
    // Whole words: letters that happen to be alike are not kept.
    let (old_at, new_at) = (
        |n: usize| old.text.get(n).map(|l| l.0),
        |n: usize| new.get(n).copied(),
    );
    while start > 0
        && !is_gap(old_at(start - 1))
        && !(is_gap(old_at(start)) && is_gap(new_at(start)))
    {
        start -= 1;
    }
    let mut end = (0..most - start)
        .take_while(|n| old.text[old.text.len() - 1 - n].0 == new[new.len() - 1 - n])
        .count();
    let before = |all: usize, end: usize| (all - end).checked_sub(1);
    while end > 0
        && !is_gap(old_at(old.text.len() - end))
        && !(is_gap(before(old.text.len(), end).and_then(old_at))
            && is_gap(before(new.len(), end).and_then(new_at)))
    {
        end -= 1;
    }
    let last = old.text.len() - end;
    let near = old.text[start..last]
        .iter()
        .chain(old.text[..start].iter().rev());
    let near = near.chain(&old.text[last..]).find_map(|l| l.1);
    let Some(near) = near else {
        return vec![paragraph(was.first(), text)];
    };
    let mut long = vec![0; old.pieces.len()];
    old.text
        .iter()
        .filter_map(|l| l.1)
        .for_each(|n| long[n] += 1);
    // Each letter with its piece, and whether that is what it was in.
    let mut letters: Vec<(char, Option<usize>, bool)> = Vec::with_capacity(new.len());
    letters.extend(old.text[..start].iter().map(|l| (l.0, l.1, true)));
    letters.extend(
        new[start..new.len() - end]
            .iter()
            .map(|c| (*c, Some(near), false)),
    );
    letters.extend(old.text[last..].iter().map(|l| (l.0, l.1, true)));

    let set = |n: usize| was[n].child("pPr").cloned();
    let finish = |mut p: Element, n: usize| {
        p.items
            .extend(was[n].child("endParaRPr").cloned().map(Item::Element));
        p
    };
    let begin = |n: usize| {
        let mut p = Element::new("a:p");
        p.items.extend(set(n).map(Item::Element));
        p
    };
    // Which of the paragraphs there were the letters are in: those whose
    // end was typed over are one with the first of them.
    let ends = |letters: &[(char, Option<usize>)]| letters.iter().filter(|l| l.1.is_none()).count();
    let skipped = ends(&old.text[start..last]);
    let kept_first = ends(&old.text[..start]);
    let (mut out, mut p, mut n) = (Vec::new(), begin(0), 0);
    let mut at = 0;
    while at < letters.len() {
        let (letter, piece, _) = letters[at];
        let Some(piece) = piece else {
            out.push(finish(p, n));
            n += 1;
            if n == kept_first + 1 {
                n += skipped;
            }
            p = begin(n);
            at += 1;
            continue;
        };
        let source = old.pieces[piece];
        let look = source.child("rPr").cloned();
        if letter == '\n' {
            let mut br = Element::new("a:br");
            br.items.extend(look.map(Item::Element));
            p = p.holding(br);
            at += 1;
            continue;
        }
        let same = letters[at..]
            .iter()
            .take_while(|l| l.1 == Some(piece) && l.0 != '\n');
        let same: Vec<_> = same.collect();
        let said: String = same.iter().map(|l| l.0).collect();
        at += same.len();
        if same.iter().all(|l| l.2) && same.len() == long[piece] {
            p = p.holding(source.clone());
        } else {
            let look = look.unwrap_or_else(|| Element::new("a:rPr"));
            p = p.holding(run(&look, &said));
        }
    }
    let last_one = was.len() - 1;
    out.push(finish(p, last_one));
    out
}

/// A paragraph that says `text` in the look of `was`.
fn paragraph(was: Option<&Element>, text: &str) -> Element {
    let mut p = Element::new("a:p");
    let runs = was
        .into_iter()
        .flat_map(|p| p.items.iter().filter_map(Item::element));
    let look = runs
        .filter(|e| matches!(e.name(), "r" | "fld" | "br"))
        .find_map(|e| e.child("rPr").cloned());
    let end = was.and_then(|p| p.child("endParaRPr")).cloned();
    if let Some(set) = was.and_then(|p| p.child("pPr")) {
        p = p.holding(set.clone());
    }
    let look = look.or_else(|| {
        let mut e = end.clone()?;
        e.tag.name = "a:rPr".to_owned();
        Some(e)
    });
    let look = look.unwrap_or_else(|| Element::new("a:rPr").with("lang", "en-US"));
    if text.is_empty() {
        let mut end = look;
        end.tag.name = "a:endParaRPr".to_owned();
        return p.holding(end);
    }
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            p = p.holding(Element::new("a:br").holding(look.clone()));
        }
        if !line.is_empty() {
            p = p.holding(run(&look, line));
        }
    }
    match end {
        Some(end) => p.holding(end),
        None => p,
    }
}

fn run(look: &Element, text: &str) -> Element {
    // What XML cannot hold is not text a person typed.
    let text: String = text
        .chars()
        .filter(|c| *c == '\t' || !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}'))
        .collect();
    let mut t = Element::new("a:t");
    t.items.push(Item::Raw(escape(&text)));
    Element::new("a:r").holding(look.clone()).holding(t)
}

/// A new id as files write them.
pub(super) fn new_id() -> String {
    zcel_core::new_guid()
}
