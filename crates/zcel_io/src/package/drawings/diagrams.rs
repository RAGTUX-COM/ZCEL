//! SmartArt: the parts a diagram is saved in, read for the engine of
//! [`zcel_core::diagram`] and written from what it makes.
//!
//! A diagram's frame names four parts: its data, the definition of its
//! layout, its colours and its style. The data names a fifth, the drawing
//! made of the rest, which is all other programs show until the diagram is
//! edited. A change here is made to the data, laid out afresh and written
//! as a new drawing, which is then read back: what is shown is what is
//! saved.

mod data;
mod definition;
mod looks;
mod own;
mod picture;
#[cfg(test)]
mod tests;

use zcel_core::diagram::definition::Definition;
use zcel_core::diagram::{
    Form, Layout, LayoutError, LinkKind, MOST_POINTS, Model, Outline, lay_out, levelled,
};
use zcel_core::print::Measure;
use zcel_core::shape::{ObjectKind, ShapeTheme};

use super::*;
use data::Data;
pub use own::{OwnColors, OwnLayout, OwnStyle, new_diagram};

/// The relationship types of the parts, by the attribute of the frame's
/// element that names each; the drawing has none.
const RELS: [(&str, &str); 4] = [
    ("dm", "/diagramData"),
    ("lo", "/diagramLayout"),
    ("qs", "/diagramQuickStyle"),
    ("cs", "/diagramColors"),
];
const DRAWING: &str = "/diagramDrawing";
/// How far, as a share of the diagram, a shape may be from where the file
/// has it for its layout to be one zcel follows. Fonts the machine lacks
/// move shapes by some hundredths.
const NEAR: f64 = 0.06;
/// How far it may be for the diagram to be laid out anew all the same, when
/// it is sized or given a design. The boxes of some lists are as high as
/// their text, which is higher in one font than in another.
const ROUGHLY: f64 = 0.2;

/// The colours and the style Excel gives a new diagram.
const USUAL_COLORS: &str = "urn:microsoft.com/office/officeart/2005/8/colors/accent1_2";
const USUAL_STYLE: &str = "urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1";

/// What a part another diagram names too counts for, in bytes.
const SHARED: u64 = 1 << 10;

/// Whether a relationship is to a part of a diagram.
pub(super) fn is_part(kind: &str) -> bool {
    kind.ends_with(DRAWING) || RELS.iter().any(|(_, end)| kind.ends_with(end))
}

/// What a diagram's element names, unless some of it is missing.
pub(super) fn parts(drawing: &Drawing) -> Option<&Arc<Carried>> {
    match &drawing.kind {
        DrawingKind::Diagram(diagram) => {
            Some(&diagram.parts).filter(|parts| !parts.rels.is_empty())
        }
        _ => None,
    }
}

/// `xml`, the element of a diagram, declaring the `names` its drawing part
/// did and the usual ones.
pub(super) fn declared(xml: &str, names: &[(String, String)]) -> String {
    let mut root = Doc::empty_drawing().root;
    let usual = copies::with_namespaces(
        xml,
        &Tag {
            name: String::new(),
            attrs: names.to_vec(),
        },
    );
    root.attrs.retain(|(key, _)| key.starts_with("xmlns"));
    copies::with_namespaces(&usual, &root)
}

/// The lines of the diagram whose data part is `xml`.
pub(super) fn outline(xml: &str) -> Outline {
    data::read(xml).map_or_else(Vec::new, |model| model.outline())
}

/// The parts the relationships `ids` of the drawing part `part` name, each
/// with what it names; `None` when any is missing.
pub(super) fn carried(
    read: &PartsRead<'_>,
    rels: &HashMap<String, super::super::Rel>,
    part: &str,
    ids: &[String],
) -> Option<Carried> {
    let mut out = Carried::default();
    let mut done = HashMap::new();
    for id in ids {
        let rel = rels.get(id)?;
        out.rels.push(carried_rel(
            read,
            rel,
            part,
            &mut out.parts,
            &mut done,
            MOST_LINKS,
        )?);
    }
    Some(out)
}

fn carried_rel(
    read: &PartsRead<'_>,
    rel: &super::super::Rel,
    owner: &str,
    parts: &mut Vec<CarriedPart>,
    done: &mut HashMap<usize, usize>,
    links: usize,
) -> Option<CarriedRel> {
    let links = links.checked_sub(1)?;
    let target = if rel.external {
        CarriedTarget::External(rel.target.clone())
    } else {
        let name = rel.part(dir_of(owner));
        let index = read.archive.index_of(&name)?;
        if let Some(at) = done.get(&index) {
            CarriedTarget::Part(*at)
        } else {
            // Its bytes are shared by all that name it, what is kept of it
            // besides is not.
            if read.kept.borrow().contains_key(&index) {
                read.archive.repeat(&name, SHARED).ok()?;
            }
            let bytes = read.part(&read.kept, &name, || {
                let bytes = read.archive.stream(&name, |r| {
                    let mut bytes = Vec::new();
                    r.read_to_end(&mut bytes).ok().map(|_| bytes)
                });
                bytes.flatten().map(Arc::from)
            })?;
            let types = read.types.get_or_init(|| {
                let types = read.archive.read_entry(CONTENT_TYPES)?;
                Types::parse(&types)
            });
            let at = parts.len();
            done.insert(index, at);
            parts.push(CarriedPart {
                content_type: types.as_ref().and_then(|t| t.type_of(&name)),
                bytes,
                rels: Vec::new(),
                name: name.clone(),
            });
            let has_rels = read.archive.index_of(&rels_part(&name)).is_some();
            let rels = has_rels.then(|| read.rels(&name)).flatten();
            for rel in rels.map_or_else(Vec::new, |r| r.all()) {
                let rel = carried_rel(read, &rel, &name, parts, done, links)?;
                parts[at].rels.push(rel);
            }
            CarriedTarget::Part(at)
        }
    };
    Some(CarriedRel {
        id: rel.id.clone(),
        kind: rel.kind.clone(),
        target,
    })
}

/// Why a diagram could not be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramError {
    /// Some part of it is missing from its file, or damaged.
    Damaged,
    /// zcel does not follow its layout, so its lines can be retyped and
    /// not added to, removed or moved.
    Layout,
    /// It would have more in it than can be laid out.
    TooLarge,
    /// It would say nothing at all: it has one line at least.
    Empty,
}

/// What a diagram is laid out in: its box in EMU, and what its text is
/// measured with.
#[derive(Clone, Copy)]
struct Setting<'a> {
    size: (f64, f64),
    measure: &'a dyn Measure,
    theme: &'a ShapeTheme,
}

impl Setting<'_> {
    fn lay(
        &self,
        model: &Model,
        definition: &Definition,
        size: (f64, f64),
    ) -> Result<Layout, LayoutError> {
        lay_out(model, definition, size, self.measure, self.theme)
    }

    /// The size to lay out in what was drawn in `size`: that again, unless
    /// the diagram was made larger or smaller since.
    fn now_for(&self, size: (f64, f64)) -> (f64, f64) {
        let sized = |now: f64, was: f64| !(0.85..1.15).contains(&(now / was));
        match sized(self.size.0, size.0) || sized(self.size.1, size.1) {
            true => self.size,
            false => size,
        }
    }
}

/// The parts of a diagram taken apart.
struct Opened {
    carried: Carried,
    /// Where each is among those carried: data, layout, style, colours and
    /// drawing.
    at: [usize; 5],
}

impl Opened {
    fn new(drawing: &Drawing) -> Option<Self> {
        let DrawingKind::Diagram(diagram) = &drawing.kind else {
            return None;
        };
        let carried = Carried::clone(drawing.carried.as_ref().unwrap_or(&diagram.parts));
        let of = |end: &str| {
            let rel = carried.rels.iter().find(|r| r.kind.ends_with(end))?;
            match rel.target {
                CarriedTarget::Part(at) => Some(at),
                CarriedTarget::External(_) => None,
            }
        };
        let at = [
            of(RELS[0].1)?,
            of(RELS[1].1)?,
            of(RELS[2].1)?,
            of(RELS[3].1)?,
            of(DRAWING)?,
        ];
        Some(Self { carried, at })
    }

    fn text(&self, which: usize) -> String {
        let part = &self.carried.parts[self.at[which]];
        crate::archive::lenient(part.bytes.to_vec()).0
    }
}

/// `drawing`, a SmartArt diagram on `sheet` of `book`, saying `outline`.
/// Its lines keep what they are by their ids: one without is new, one
/// missing is taken out with what only it had.
pub fn with_outline(
    book: &Book,
    sheet: SheetId,
    drawing: &Drawing,
    outline: &Outline,
    measure: &dyn Measure,
) -> Result<Drawing, DiagramError> {
    let (_, (w, h)) = place_of(book, sheet, &drawing.anchor);
    let setting = Setting {
        size: (w as f64, h as f64),
        measure,
        theme: book.shape_theme(),
    };
    let opened = Opened::new(drawing).ok_or(DiagramError::Damaged)?;
    outlined(opened, drawing, outline, setting, false)
}

/// How large `anchor` makes a drawing on `sheet` of `book`, in EMU. `None`
/// for one with no width or height, as over hidden columns.
pub fn size_at(book: &Book, sheet: SheetId, anchor: &Anchor) -> Option<(f64, f64)> {
    let (_, (w, h)) = place_of(book, sheet, anchor);
    (w > 0 && h > 0).then_some((w as f64, h as f64))
}

/// `drawing`, a SmartArt diagram on `sheet` of `book` that was as large as
/// `old` says (see [`size_at`]), laid out anew in the size it now has.
/// `None` when its layout is not one zcel follows, or it is laid out in that
/// size already: its shapes stay as they are.
pub fn resized(
    book: &Book,
    sheet: SheetId,
    drawing: &Drawing,
    old: (f64, f64),
    measure: &dyn Measure,
) -> Option<Drawing> {
    let new = size_at(book, sheet, &drawing.anchor)?;
    let setting = Setting {
        size: old,
        measure,
        theme: book.shape_theme(),
    };
    let opened = Opened::new(drawing)?;
    let (xml, drawn) = (opened.text(0), opened.text(4));
    let model = data::read(&xml)?;
    let definition = definition::read(&opened.text(1))?;
    let in_size = about_size_of(&drawn, old, |size| {
        setting.lay(&model, &definition, size).ok()
    })?;
    // A little off is a screen on which cells are wider. More is a diagram
    // that was stretched and not laid out, which it is now.
    let size = |now: f64, was: f64, drawn: f64| match (0.85..1.15).contains(&(drawn / was)) {
        true => drawn * now / was,
        false => now,
    };
    let size = (size(new.0, old.0, in_size.0), size(new.1, old.1, in_size.1));
    let same = |now: f64, drawn: f64| (now / drawn - 1.).abs() < 1e-3;
    if same(size.0, in_size.0) && same(size.1, in_size.1) {
        return None;
    }
    let data = Data::parse(&xml)?;
    opened
        .laid_out(drawing, data, &definition, size, setting)
        .ok()
}

/// Whether zcel lays `drawing`, a SmartArt diagram on `sheet` of `book`,
/// out as its file has it drawn.
pub fn follows(book: &Book, sheet: SheetId, drawing: &Drawing, measure: &dyn Measure) -> bool {
    let (_, (w, h)) = place_of(book, sheet, &drawing.anchor);
    let setting = Setting {
        size: (w as f64, h as f64),
        measure,
        theme: book.shape_theme(),
    };
    let size = || {
        let opened = Opened::new(drawing)?;
        let model = data::read(&opened.text(0))?;
        let definition = definition::read(&opened.text(1))?;
        let lay = |size| setting.lay(&model, &definition, size).ok();
        size_of(&opened.text(4), setting.size, lay)
    };
    size().is_some()
}

/// What can be changed of a diagram as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Design {
    Colors(OwnColors),
    Style(OwnStyle),
    /// Whether what follows is at the left of what goes before.
    RightToLeft(bool),
    /// Another layout, whatever the one it has: see [`in_layout`].
    Layout(OwnLayout),
    /// As it is made: what was done by hand to its shapes and to the look
    /// of its text goes, and so do its colours, its style and its way.
    Reset,
}

/// `drawing`, a SmartArt diagram on `sheet` of `book`, with `design`. What
/// was done by hand to single shapes stays.
pub fn with_design(
    book: &Book,
    sheet: SheetId,
    drawing: &Drawing,
    design: Design,
    measure: &dyn Measure,
) -> Result<Drawing, DiagramError> {
    if let Design::Layout(layout) = design {
        return in_layout(book, sheet, drawing, layout, measure);
    }
    let (_, (w, h)) = place_of(book, sheet, &drawing.anchor);
    let setting = Setting {
        size: (w as f64, h as f64),
        measure,
        theme: book.shape_theme(),
    };
    let mut opened = Opened::new(drawing).ok_or(DiagramError::Damaged)?;
    let (xml, drawn) = (opened.text(0), opened.text(4));
    let model = data::read(&xml).ok_or(DiagramError::Damaged)?;
    let definition = definition::read(&opened.text(1)).ok_or(DiagramError::Damaged)?;
    let lay = |size| setting.lay(&model, &definition, size).ok();
    let size = about_size_of(&drawn, setting.size, lay).ok_or(DiagramError::Layout)?;
    let mut data = Data::parse(&xml).ok_or(DiagramError::Damaged)?;
    let done = match design {
        Design::Colors(colors) => {
            opened.put(3, colors.definition());
            opened.carried.parts[opened.at[3]].rels.clear();
            data.name_design(["csTypeId", "csCatId"], [&colors.id(), &colors.group()])
        }
        Design::Style(style) => {
            opened.put(2, style.definition());
            opened.carried.parts[opened.at[2]].rels.clear();
            data.name_design(["qsTypeId", "qsCatId"], [&style.id(), style.group()])
        }
        Design::RightToLeft(on) => data.set_way(&definition, on),
        Design::Reset => {
            // Excel's own colours and style of a new diagram are as good.
            if data.design("csTypeId").as_deref() != Some(USUAL_COLORS) {
                let colors = OwnColors::Accent(1);
                opened.put(3, colors.definition());
                opened.carried.parts[opened.at[3]].rels.clear();
                data.name_design(["csTypeId", "csCatId"], [&colors.id(), &colors.group()]);
            }
            if data.design("qsTypeId").as_deref() != Some(USUAL_STYLE) {
                let style = OwnStyle::Plain;
                opened.put(2, style.definition());
                opened.carried.parts[opened.at[2]].rels.clear();
                data.name_design(["qsTypeId", "qsCatId"], [&style.id(), style.group()]);
            }
            data.reset(&definition::picture_places(&opened.text(1)));
            Some(())
        }
        Design::Layout(_) => None,
    };
    done.ok_or(DiagramError::Damaged)?;
    opened.laid_out(drawing, data, &definition, setting.now_for(size), setting)
}

/// `drawing`, a SmartArt diagram on `sheet` of `book`, in the layout
/// `layout`, whatever it had before. As in Excel, its lines keep their
/// levels, their looks and links and the fills and lines of their shapes,
/// and the diagram its colours, its style and its size; what was done to
/// the old layout's shapes themselves goes with those (their places, sizes
/// and turns), and so does its way from right to left.
fn in_layout(
    book: &Book,
    sheet: SheetId,
    drawing: &Drawing,
    layout: OwnLayout,
    measure: &dyn Measure,
) -> Result<Drawing, DiagramError> {
    let (_, (w, h)) = place_of(book, sheet, &drawing.anchor);
    let setting = Setting {
        size: (w as f64, h as f64),
        measure,
        theme: book.shape_theme(),
    };
    let mut opened = Opened::new(drawing).ok_or(DiagramError::Damaged)?;
    let (new, id, group) = layout.definition();
    let definition = definition::read(new).ok_or(DiagramError::Damaged)?;
    let mut data = Data::parse(&opened.text(0)).ok_or(DiagramError::Damaged)?;
    data.name_design(["loTypeId", "loCatId"], [&own::layout_id(id), group])
        .ok_or(DiagramError::Damaged)?;
    data.forget_shapes();
    opened.put(1, new.to_owned());
    opened.carried.parts[opened.at[1]].rels.clear();
    opened.laid_out(drawing, data, &definition, setting.size, setting)
}

/// What a diagram's data says it is made in. What is not zcel's own is
/// `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DesignNow {
    pub layout: Option<OwnLayout>,
    pub colors: Option<OwnColors>,
    pub style: Option<OwnStyle>,
    pub right_to_left: bool,
}

/// What `diagram` names under a relationship type that ends with `kind`.
fn part_of(diagram: &Diagram, kind: &str) -> Option<String> {
    part_in(&diagram.parts, kind)
}

fn part_in(parts: &Carried, kind: &str) -> Option<String> {
    let part = parts.rels.iter().find_map(|rel| match rel.target {
        CarriedTarget::Part(at) if rel.kind.ends_with(kind) => parts.parts.get(at),
        _ => None,
    })?;
    Some(crate::archive::lenient(part.bytes.to_vec()).0)
}

/// What the shapes of a diagram show.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shown {
    /// For each shape drawn, in the order of [`Diagram::object`]'s members,
    /// the lines in it by their ids: the first is what the shape is for,
    /// those after it are written under that.
    pub lines: Vec<Vec<String>>,
    /// Whether its layout is one of who is under whom, where a shape can be
    /// put above another.
    pub is_hierarchy: bool,
}

/// What the shapes of `diagram` show. This reads its parts, so it is not
/// for every frame.
pub fn shown_in(diagram: &Diagram) -> Shown {
    let made = || {
        let xml = part_of(diagram, RELS[0].1)?;
        let model = data::read(&xml)?;
        let nodes: HashSet<&str> = model
            .points
            .iter()
            .filter(|p| p.kind.is_node())
            .map(|p| p.id.as_str())
            .collect();
        let mut of: HashMap<&str, Vec<(u32, &str)>> = HashMap::new();
        for link in &model.links {
            if link.kind == LinkKind::PresOf && nodes.contains(&*link.from) {
                let place = link.dest_order;
                of.entry(&link.to).or_default().push((place, &link.from));
            }
        }
        for lines in of.values_mut() {
            lines.sort_by_key(|(place, _)| *place);
        }
        // A shape said twice shows its lines once, so that no file has them
        // told more often than it says them.
        let mut lines: Vec<Vec<String>> = picture::points(&part_of(diagram, DRAWING)?)?
            .into_iter()
            .map(|id| {
                let lines = of.remove(&*id).into_iter().flatten();
                lines.map(|(_, id)| id.to_owned()).collect()
            })
            .collect();
        // A drawing of other shapes than these says nothing of them.
        let ObjectKind::Group { members, .. } = &diagram.object.kind else {
            return None;
        };
        if members.len() != lines.len() {
            lines.clear();
        }
        let group = Data::parse(&xml)?.design("loCatId");
        Some(Shown {
            lines,
            is_hierarchy: group.as_deref() == Some("hierarchy"),
        })
    };
    made().unwrap_or_default()
}

/// The drawing part `xml` of a diagram read from a file with `parts`, as
/// Excel shows it, where that is not as the part has it.
pub(super) fn as_shown(xml: &str, parts: &Carried) -> Option<String> {
    let [data, _, style, colors] = RELS.map(|(_, kind)| kind);
    let look = |kind| part_in(parts, kind).unwrap_or_default();
    let looks = || looks::Looks::read(&look(style), &look(colors));
    picture::as_shown(xml, &part_in(parts, data)?, looks)
}

/// The design `diagram` has now.
pub fn design_of(diagram: &Diagram) -> DesignNow {
    let Some(xml) = part_of(diagram, RELS[0].1) else {
        return DesignNow::default();
    };
    let right_to_left = data::read(&xml).is_some_and(|m| {
        let mut all = m.settings.values().flatten();
        all.any(|(key, value)| key == "dir" && value == "rev")
    });
    let named = Data::parse(&xml);
    let named = |key: &str| named.as_ref().and_then(|d| d.design(key));
    let [layout, colors, style] = ["loTypeId", "csTypeId", "qsTypeId"].map(named);
    DesignNow {
        layout: OwnLayout::ALL
            .into_iter()
            .find(|l| layout.as_deref() == Some(&*own::layout_id(l.definition().1))),
        colors: OwnColors::ALL
            .into_iter()
            .find(|c| colors.as_deref() == Some(&*c.id())),
        style: OwnStyle::ALL
            .into_iter()
            .find(|s| style.as_deref() == Some(&*s.id())),
        right_to_left,
    }
}

/// Whether a diagram goes from right to left.
pub fn is_right_to_left(diagram: &Diagram) -> bool {
    design_of(diagram).right_to_left
}

/// `drawing`, whose parts are `opened`, saying `outline`. One that `is_new`
/// has no shapes yet to compare a layout with.
fn outlined(
    mut opened: Opened,
    drawing: &Drawing,
    outline: &Outline,
    setting: Setting<'_>,
    is_new: bool,
) -> Result<Drawing, DiagramError> {
    let (xml, drawn) = (opened.text(0), opened.text(4));
    let mut data = Data::parse(&xml).ok_or(DiagramError::Damaged)?;
    let before = data::read(&xml).ok_or(DiagramError::Damaged)?;
    if outline.is_empty() {
        return Err(DiagramError::Empty);
    }
    // The diagram's own point is one of them.
    if outline.len() >= MOST_POINTS {
        return Err(DiagramError::TooLarge);
    }
    let outline = levelled(outline.clone());
    let same = data
        .set_outline(&before, &outline)
        .ok_or(DiagramError::Damaged)?;
    let after = data::read(&data.to_xml()).ok_or(DiagramError::Damaged)?;
    let definition = definition::read(&opened.text(1)).ok_or(DiagramError::Damaged)?;

    let lay = |model: &Model, size: (f64, f64)| setting.lay(model, &definition, size);
    let mut drawn_in = size_of(&drawn, setting.size, |size| lay(&before, size).ok());
    if is_new {
        drawn_in = Some(setting.size);
    } else if drawn_in.is_none() && !same {
        // Lines can only be placed by a layout. One that makes the same
        // shapes in somewhat other places, as it does in a font this
        // computer lacks, is better than none.
        let count = picture::places(&drawn).map(|p| p.len());
        let layout = lay(&before, setting.size).ok();
        if count.is_some() && layout.map(|l| l.drawn.len()) == count {
            drawn_in = Some(setting.size);
        }
    }
    if let Some(size) = drawn_in {
        let size = setting.now_for(size);
        return opened.laid_out(drawing, data, &definition, size, setting);
    }
    if !same {
        return Err(DiagramError::Layout);
    }
    let new = picture::retyped(&drawn, &before, &after).ok_or(DiagramError::Layout)?;
    let new_data = data.to_xml();
    opened.let_go(&xml, &new_data);
    opened.put(0, new_data);
    opened.put(4, new);
    opened
        .finish(drawing, after.outline())
        .ok_or(DiagramError::Damaged)
}

impl Opened {
    /// `drawing` with `data`, laid out in `size`.
    fn laid_out(
        mut self,
        drawing: &Drawing,
        mut data: Data,
        definition: &Definition,
        size: (f64, f64),
        setting: Setting<'_>,
    ) -> Result<Drawing, DiagramError> {
        let model = data::read(&data.to_xml()).ok_or(DiagramError::Damaged)?;
        let layout = setting.lay(&model, definition, size);
        let layout = layout.map_err(|e| match e {
            LayoutError::Empty => DiagramError::Damaged,
            LayoutError::TooLarge => DiagramError::TooLarge,
        })?;
        let ids = data.set_shapes(&layout, &model, &definition.id);
        let looks = looks::Looks::read(&self.text(2), &self.text(3));
        let new = picture::write(&layout, &model, &data, &ids, &looks);
        let new = new.ok_or(DiagramError::TooLarge)?;
        let new_data = data.to_xml();
        self.let_go(&self.text(0), &new_data);
        self.put(0, new_data);
        self.name_from_data(&new).ok_or(DiagramError::Damaged)?;
        self.put(4, new);
        self.finish(drawing, model.outline())
            .ok_or(DiagramError::Damaged)
    }

    fn put(&mut self, which: usize, xml: String) {
        self.carried.parts[self.at[which]].bytes = xml.into_bytes().into();
    }

    /// Takes from what the data names what only points it no longer has
    /// did: `was` named it, and `now` does not.
    fn let_go(&mut self, was: &str, now: &str) {
        let now: HashSet<String> = relationship_ids(now).into_iter().collect();
        let mut gone: HashSet<String> = relationship_ids(was).into_iter().collect();
        gone.retain(|id| !now.contains(id));
        let rels = &mut self.carried.parts[self.at[0]].rels;
        rels.retain(|r| !gone.contains(&r.id));
    }

    /// Has the drawing name what the data names, a picture in a shape or
    /// where a text leads, as far as the drawing `xml`, made of the data,
    /// says so.
    fn name_from_data(&mut self, xml: &str) -> Option<()> {
        let data = &self.carried.parts[self.at[0]];
        let rels: Option<Vec<CarriedRel>> = relationship_ids(xml)
            .into_iter()
            .collect::<HashSet<_>>()
            .into_iter()
            .filter(|id| !id.is_empty())
            .map(|id| data.rels.iter().find(|r| r.id == id).cloned())
            .collect();
        self.carried.parts[self.at[4]].rels = rels?;
        Some(())
    }

    /// `drawing` with these parts, showing what they say.
    fn finish(self, drawing: &Drawing, outline: Outline) -> Option<Drawing> {
        let drawn = &self.carried.parts[self.at[4]];
        let xml = self.text(4);
        let looks = || looks::Looks::read(&self.text(2), &self.text(3));
        let shown = picture::as_shown(&xml, &self.text(0), looks);
        let object =
            super::super::shapes::read_diagram(shown.as_deref().unwrap_or(&xml), &mut |id| {
                let rel = drawn.rels.iter().find(|r| r.id == id)?;
                let CarriedTarget::Part(at) = rel.target else {
                    return None;
                };
                let part = self.carried.parts.get(at)?;
                let extension = part.name.rsplit('.').next();
                Picture::from_bytes(part.bytes.to_vec(), extension).map(Arc::new)
            })?;
        let (xml, was) = drawing.source.as_ref()?;
        let names = match &drawing.kind {
            DrawingKind::Diagram(diagram) => Arc::clone(&diagram.names),
            _ => Arc::default(),
        };
        let xml = match drawing.carried {
            Some(_) => Arc::clone(xml),
            None => declared(xml, &names).into(),
        };
        let parts = Arc::new(self.carried);
        Some(Drawing {
            kind: DrawingKind::Diagram(Arc::new(Diagram {
                object: Arc::new(object),
                outline,
                parts: Arc::clone(&parts),
                names,
            })),
            source: Some((xml, *was)),
            carried: Some(parts),
            ..drawing.clone()
        })
    }
}

/// The size the drawing part `drawn` was made in, if a layout by `lay` in
/// that size is what it has. It is about `size`, which comes from the cells
/// the diagram is over: Excel's are wider on some screens than on others.
fn size_of(
    drawn: &str,
    mut size: (f64, f64),
    lay: impl Fn((f64, f64)) -> Option<Layout>,
) -> Option<(f64, f64)> {
    let places = picture::places(drawn)?;
    let first = size;
    for _ in 0..3 {
        let layout = lay(size)?;
        if is_near(&layout, &places, size, NEAR) {
            return Some(size);
        }
        // What a layout makes is in the middle, or fills its box.
        let ours: Vec<[f64; 4]> = layout
            .drawn
            .iter()
            .map(|n| layout.shapes[*n].place)
            .collect();
        let by = |i: usize| {
            let sum = |all: &[[f64; 4]]| {
                let from = all.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min);
                let to = all.iter().map(|p| p[i] + p[i + 2]).fold(0., f64::max);
                from + to
            };
            let by = sum(&places) / sum(&ours);
            if by.is_finite() { by } else { 1. }
        };
        size = (size.0 * by(0), size.1 * by(1));
        let sane = |now: f64, was: f64| (0.2..5.).contains(&(now / was));
        if !sane(size.0, first.0) || !sane(size.1, first.1) {
            return None;
        }
    }
    None
}

/// [`size_of`], or `size` where the layout is roughly what `drawn` has.
fn about_size_of(
    drawn: &str,
    size: (f64, f64),
    lay: impl Fn((f64, f64)) -> Option<Layout>,
) -> Option<(f64, f64)> {
    size_of(drawn, size, &lay).or_else(|| {
        let places = picture::places(drawn)?;
        is_near(&lay(size)?, &places, size, ROUGHLY).then_some(size)
    })
}

/// Whether the shapes of `layout` are where `places` has them, but for a
/// share `most` of its size.
fn is_near(layout: &Layout, places: &[[f64; 4]], (w, h): (f64, f64), most: f64) -> bool {
    layout.drawn.len() == places.len()
        && layout.drawn.iter().zip(places).all(|(n, theirs)| {
            let shape = &layout.shapes[*n];
            let far = |i: usize, long: f64| (shape.place[i] - theirs[i]).abs() / long.max(1.);
            let flat = matches!(shape.form, Form::Line { .. });
            far(0, w).max(far(2, w)) < most && far(1, h).max(far(3, h)) < most || flat
        })
}
